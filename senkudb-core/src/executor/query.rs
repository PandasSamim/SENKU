//! SELECT planning and execution: FROM/joins, WHERE, GROUP BY, HAVING,
//! aggregates, DISTINCT, set operations, ORDER BY and LIMIT.

use super::eval::{contains_aggregate, eval_expr, eval_with_agg};
use super::types::{Column, ResultSet, Scope};
use super::Database;
use crate::error::{Result, SenkuError};
use crate::sql::parse_query;
use crate::storage::heap_scan;
use crate::value::Value;
use indexmap::IndexMap;
use sqlparser::ast::{
    Distinct, Expr, GroupByExpr, JoinConstraint, JoinOperator, LimitClause, ObjectName, OrderBy,
    OrderByExpr, OrderByKind, OrderBySort, Query, Select, SelectItem, SetExpr, SetOperator,
    SetQuantifier, TableAlias, TableFactor, TableWithJoins,
};
use std::cmp::Ordering;

/// Execute a query, optionally with a correlated outer row.
pub fn execute_query(db: &mut Database, query: &Query, outer: Option<&Scope>) -> Result<ResultSet> {
    db.enter_query()?;
    let result = execute_query_inner(db, query, outer);
    db.exit_query();
    result
}

fn execute_query_inner(
    db: &mut Database,
    query: &Query,
    outer: Option<&Scope>,
) -> Result<ResultSet> {
    let mut rs = match query.body.as_ref() {
        SetExpr::Select(select) => execute_select(db, select, outer, query.order_by.as_ref())?,
        SetExpr::Query(q) => execute_query(db, q, outer)?,
        SetExpr::SetOperation {
            left,
            op,
            set_quantifier,
            right,
        } => {
            let l = execute_set_expr(db, left, outer)?;
            let r = execute_set_expr(db, right, outer)?;
            let all = matches!(set_quantifier, SetQuantifier::All);
            match op {
                SetOperator::Union => l.union(&r, all)?,
                SetOperator::Except | SetOperator::Minus => l.difference(&r)?,
                SetOperator::Intersect => l.intersect(&r)?,
            }
        }
        SetExpr::Values(values) => {
            let mut rows = Vec::new();
            let mut width = 0;
            for row in &values.rows {
                let mut out = Vec::new();
                for e in &row.content {
                    out.push(eval_expr(db, e, &Scope::default())?);
                }
                width = width.max(out.len());
                rows.push(out);
            }
            let columns = (1..=width)
                .map(|i| Column::new(format!("column{i}")))
                .collect();
            ResultSet::with_columns(columns, rows)
        }
        other => return Err(SenkuError::Sql(format!("unsupported query body: {other}"))),
    };

    if !matches!(query.body.as_ref(), SetExpr::Select(_)) {
        apply_order_by(db, query, &mut rs)?;
    }
    apply_limit(db, query, &mut rs)?;
    Ok(rs)
}

fn execute_set_expr(db: &mut Database, expr: &SetExpr, outer: Option<&Scope>) -> Result<ResultSet> {
    match expr {
        SetExpr::Select(select) => execute_select(db, select, outer, None),
        SetExpr::Query(q) => execute_query(db, q, outer),
        SetExpr::SetOperation {
            left,
            op,
            set_quantifier,
            right,
        } => {
            let l = execute_set_expr(db, left, outer)?;
            let r = execute_set_expr(db, right, outer)?;
            let all = matches!(set_quantifier, SetQuantifier::All);
            match op {
                SetOperator::Union => l.union(&r, all),
                SetOperator::Except | SetOperator::Minus => l.difference(&r),
                SetOperator::Intersect => l.intersect(&r),
            }
        }
        SetExpr::Values(values) => {
            let mut rows = Vec::new();
            let mut width = 0;
            for row in &values.rows {
                let mut out = Vec::new();
                for e in &row.content {
                    out.push(eval_expr(db, e, &Scope::default())?);
                }
                width = width.max(out.len());
                rows.push(out);
            }
            let columns = (1..=width)
                .map(|i| Column::new(format!("column{i}")))
                .collect();
            Ok(ResultSet::with_columns(columns, rows))
        }
        other => Err(SenkuError::Sql(format!(
            "unsupported set expression: {other}"
        ))),
    }
}

fn execute_select(
    db: &mut Database,
    select: &Select,
    outer: Option<&Scope>,
    order_by: Option<&OrderBy>,
) -> Result<ResultSet> {
    let mut source = build_from(db, select, outer)?;

    if let Some(predicate) = &select.selection {
        let mut kept = Vec::new();
        let rows = std::mem::take(&mut source.rows);
        for row in rows {
            let scope = Scope::for_row(&source, &row, outer);
            if eval_expr(db, predicate, &scope)?.is_true() {
                kept.push(row);
            }
        }
        source.rows = kept;
    }

    let group_exprs: Vec<Expr> = match &select.group_by {
        GroupByExpr::Expressions(exprs, _) => exprs.clone(),
        GroupByExpr::All(_) => Vec::new(),
    };
    let projection_has_agg = select.projection.iter().any(|item| match item {
        SelectItem::UnnamedExpr(e) | SelectItem::ExprWithAlias { expr: e, .. } => {
            contains_aggregate(e)
        }
        _ => false,
    });
    let having_has_agg = select
        .having
        .as_ref()
        .map(contains_aggregate)
        .unwrap_or(false);
    let grouped = !group_exprs.is_empty() || projection_has_agg || having_has_agg;

    let columns = projection_columns(&select.projection, &source.columns);
    let order_exprs: Vec<OrderByExpr> = match order_by {
        Some(ob) => match &ob.kind {
            OrderByKind::Expressions(exprs) => exprs.clone(),
            OrderByKind::All(_) => Vec::new(),
        },
        None => Vec::new(),
    };

    let mut keyed: Vec<(Vec<Value>, Vec<Value>)> = Vec::new();
    if grouped {
        let mut groups: IndexMap<Vec<Value>, Vec<Vec<Value>>> = IndexMap::new();
        if group_exprs.is_empty() {
            groups.insert(Vec::new(), source.rows.clone());
        } else {
            for row in &source.rows {
                let scope = Scope::for_row(&source, row, outer);
                let mut key = Vec::with_capacity(group_exprs.len());
                for e in &group_exprs {
                    key.push(eval_expr(db, e, &scope)?);
                }
                groups.entry(key).or_default().push(row.clone());
            }
        }
        for (_key, group_rows) in groups {
            let representative = group_rows
                .first()
                .cloned()
                .unwrap_or_else(|| vec![Value::Null; source.columns.len()]);
            let scope = Scope::for_row(&source, &representative, outer);
            if let Some(having) = &select.having {
                if !eval_with_agg(db, having, &scope, Some(&group_rows))?.is_true() {
                    continue;
                }
            }
            let out_row = project_row(
                db,
                &select.projection,
                &source,
                &representative,
                Some(&group_rows),
                outer,
            )?;
            let keys = if order_exprs.is_empty() {
                Vec::new()
            } else {
                order_keys(
                    db,
                    &order_exprs,
                    &columns,
                    &out_row,
                    &scope,
                    Some(&group_rows),
                )?
            };
            keyed.push((keys, out_row));
        }
    } else {
        if select.having.is_some() {
            return Err(SenkuError::Sql(
                "HAVING requires GROUP BY or an aggregate".into(),
            ));
        }
        for row in &source.rows {
            let out_row = project_row(db, &select.projection, &source, row, None, outer)?;
            let keys = if order_exprs.is_empty() {
                Vec::new()
            } else {
                let scope = Scope::for_row(&source, row, outer);
                order_keys(db, &order_exprs, &columns, &out_row, &scope, None)?
            };
            keyed.push((keys, out_row));
        }
    }

    if matches!(
        select.distinct,
        Some(Distinct::Distinct) | Some(Distinct::On(_))
    ) {
        let mut seen = std::collections::HashSet::new();
        keyed.retain(|(_, row)| seen.insert(row.clone()));
    }
    if !order_exprs.is_empty() {
        sort_keyed(&order_exprs, &mut keyed);
    }
    let rows = keyed.into_iter().map(|(_, row)| row).collect();
    Ok(ResultSet::with_columns(columns, rows))
}

/// Evaluate ORDER BY expressions for one output row. Output aliases and
/// positions win; otherwise the expression is evaluated over the source row.
fn order_keys(
    db: &mut Database,
    exprs: &[OrderByExpr],
    columns: &[Column],
    out_row: &[Value],
    scope: &Scope,
    group: Option<&[Vec<Value>]>,
) -> Result<Vec<Value>> {
    let mut keys = Vec::with_capacity(exprs.len());
    for ob in exprs {
        if let Expr::Value(v) = &ob.expr {
            if let sqlparser::ast::Value::Number(n, _) = &v.value {
                if let Ok(idx) = n.parse::<usize>() {
                    if idx >= 1 && idx <= out_row.len() {
                        keys.push(out_row[idx - 1].clone());
                        continue;
                    }
                }
            }
        }
        let direct = match &ob.expr {
            Expr::Identifier(i) => Some(i.value.as_str()),
            Expr::CompoundIdentifier(parts) => parts.last().map(|p| p.value.as_str()),
            _ => None,
        };
        if let Some(name) = direct {
            if let Some(i) = columns
                .iter()
                .position(|c| c.name.eq_ignore_ascii_case(name))
            {
                keys.push(out_row[i].clone());
                continue;
            }
        }
        keys.push(eval_with_agg(db, &ob.expr, scope, group)?);
    }
    Ok(keys)
}

fn sort_keyed(exprs: &[OrderByExpr], keyed: &mut [(Vec<Value>, Vec<Value>)]) {
    let options: Vec<(bool, bool)> = exprs
        .iter()
        .map(|ob| {
            let desc = matches!(ob.options.sort, Some(OrderBySort::Desc));
            let nulls_first = ob.options.nulls_first.unwrap_or(desc);
            (desc, nulls_first)
        })
        .collect();
    keyed.sort_by(|(a, _), (b, _)| {
        for (i, (desc, nulls_first)) in options.iter().enumerate() {
            let av = a.get(i).unwrap_or(&Value::Null);
            let bv = b.get(i).unwrap_or(&Value::Null);
            let cmp = match (av.is_null(), bv.is_null()) {
                (true, true) => Ordering::Equal,
                (true, false) => {
                    if *nulls_first {
                        Ordering::Less
                    } else {
                        Ordering::Greater
                    }
                }
                (false, true) => {
                    if *nulls_first {
                        Ordering::Greater
                    } else {
                        Ordering::Less
                    }
                }
                (false, false) => av.cmp(bv),
            };
            let cmp = if *desc { cmp.reverse() } else { cmp };
            if cmp != Ordering::Equal {
                return cmp;
            }
        }
        Ordering::Equal
    });
}

fn build_from(db: &mut Database, select: &Select, outer: Option<&Scope>) -> Result<ResultSet> {
    if select.from.is_empty() {
        return Ok(ResultSet::with_columns(Vec::new(), vec![Vec::new()]));
    }
    let mut result: Option<ResultSet> = None;
    for twj in &select.from {
        let rs = table_with_joins(db, twj, outer)?;
        result = Some(match result {
            None => rs,
            Some(left) => left.cross(&rs),
        });
    }
    Ok(result.unwrap_or_default())
}

fn table_with_joins(
    db: &mut Database,
    twj: &TableWithJoins,
    outer: Option<&Scope>,
) -> Result<ResultSet> {
    let mut left = table_factor(db, &twj.relation, outer)?;
    for join in &twj.joins {
        let right = table_factor(db, &join.relation, outer)?;
        left = apply_join(db, left, right, &join.join_operator, outer)?;
    }
    Ok(left)
}

fn table_factor(
    db: &mut Database,
    factor: &TableFactor,
    outer: Option<&Scope>,
) -> Result<ResultSet> {
    match factor {
        TableFactor::Table { name, alias, .. } => {
            let table = crate::sql::object_name(name);
            let rs = scan_relation(db, &table, outer)?;
            Ok(alias_result(rs, alias.as_ref(), &table))
        }
        TableFactor::Derived {
            subquery, alias, ..
        } => {
            let rs = execute_query(db, subquery, outer)?;
            Ok(alias_result(rs, alias.as_ref(), "derived"))
        }
        TableFactor::NestedJoin {
            table_with_joins: inner,
            alias,
        } => {
            let rs = table_with_joins(db, inner, outer)?;
            Ok(alias_result(rs, alias.as_ref(), "nested"))
        }
        other => Err(SenkuError::Sql(format!("unsupported FROM item: {other}"))),
    }
}

fn alias_result(mut rs: ResultSet, alias: Option<&TableAlias>, fallback: &str) -> ResultSet {
    let qualifier = alias
        .map(|a| a.name.value.to_ascii_lowercase())
        .unwrap_or_else(|| fallback.to_ascii_lowercase());
    if let Some(a) = alias {
        if !a.columns.is_empty() {
            if a.columns.len() != rs.columns.len() {
                return rs;
            }
            for (c, def) in rs.columns.iter_mut().zip(a.columns.iter()) {
                c.name = def.name.value.clone();
            }
        }
    }
    for c in &mut rs.columns {
        c.qualifier = Some(qualifier.clone());
    }
    rs
}

/// Scan a base table, view or system table.
pub fn scan_relation(db: &mut Database, name: &str, outer: Option<&Scope>) -> Result<ResultSet> {
    if db.catalog.table_exists(name) {
        db.check_select(name)?;
        return scan_base_table(db, name);
    }
    if let Some(view) = db.catalog.view(name).cloned() {
        db.check_select(name)?;
        let query = parse_query(&view.sql)?;
        let rs = execute_query(db, &query, outer)?;
        let mut columns = rs.columns.clone();
        if !view.columns.is_empty() && view.columns.len() == columns.len() {
            for (c, n) in columns.iter_mut().zip(view.columns.iter()) {
                c.name = n.clone();
            }
        }
        return Ok(ResultSet::with_columns(columns, rs.rows));
    }
    if crate::catalog::Catalog::is_system_table(name) {
        let sys = db
            .catalog
            .system_table(name)
            .ok_or_else(|| SenkuError::NotFound(format!("system table '{name}'")))?;
        return Ok(ResultSet::new(sys.columns, sys.rows));
    }
    Err(SenkuError::Sql(format!(
        "table or view '{name}' does not exist"
    )))
}

/// Scan a base table into a bare (unqualified) result set.
pub fn scan_base_table(db: &mut Database, name: &str) -> Result<ResultSet> {
    let schema = db.catalog.require_table(name)?.clone();
    let columns: Vec<Column> = schema
        .columns
        .iter()
        .map(|c| Column::new(c.name.clone()))
        .collect();
    let mut rs = ResultSet::empty(columns);
    if schema.first_page == 0 {
        return Ok(rs);
    }
    for (_rid, bytes) in heap_scan(&mut db.storage, schema.first_page)? {
        let row: Vec<Value> = bincode::deserialize(&bytes)?;
        if row.len() != schema.columns.len() {
            return Err(SenkuError::Corrupt(format!(
                "row width {} does not match {} columns of '{}'",
                row.len(),
                schema.columns.len(),
                schema.name
            )));
        }
        rs.rows.push(row);
    }
    Ok(rs)
}

fn join_kind(op: &JoinOperator) -> (&'static str, JoinConstraint) {
    match op {
        JoinOperator::Join(c) | JoinOperator::Inner(c) => ("inner", c.clone()),
        JoinOperator::Left(c) | JoinOperator::LeftOuter(c) => ("left", c.clone()),
        JoinOperator::Right(c) | JoinOperator::RightOuter(c) => ("right", c.clone()),
        JoinOperator::FullOuter(c) => ("full", c.clone()),
        JoinOperator::CrossJoin(c) => ("cross", c.clone()),
        JoinOperator::Semi(c) => ("inner", c.clone()),
        JoinOperator::LeftSemi(c) => ("left", c.clone()),
        JoinOperator::RightSemi(c) => ("right", c.clone()),
        _ => ("inner", JoinConstraint::None),
    }
}

fn apply_join(
    db: &mut Database,
    left: ResultSet,
    right: ResultSet,
    operator: &JoinOperator,
    outer: Option<&Scope>,
) -> Result<ResultSet> {
    let (kind, constraint) = join_kind(operator);
    if matches!(kind, "cross") || matches!(constraint, JoinConstraint::None) {
        return Ok(left.cross(&right));
    }

    let using: Vec<String> = match &constraint {
        JoinConstraint::Using(names) | JoinConstraint::UsingAlias(names, _) => {
            names.iter().map(crate::sql::object_name).collect()
        }
        JoinConstraint::Natural => {
            let mut names = Vec::new();
            for lc in &left.columns {
                if right
                    .columns
                    .iter()
                    .any(|rc| rc.name.eq_ignore_ascii_case(&lc.name))
                {
                    names.push(lc.name.clone());
                }
            }
            names
        }
        _ => Vec::new(),
    };

    let merged = !using.is_empty();
    let mut out_columns = left.columns.clone();
    if merged {
        for c in &right.columns {
            if !using.iter().any(|u| u.eq_ignore_ascii_case(&c.name)) {
                out_columns.push(c.clone());
            }
        }
    } else {
        out_columns.extend(right.columns.clone());
    }
    // Output qualifiers are dropped for the combined relation, but resolution
    // during ON evaluation uses the unmerged column list.
    let mut out_rows: Vec<Vec<Value>> = Vec::new();
    let mut left_matched = vec![false; left.rows.len()];
    let mut right_matched = vec![false; right.rows.len()];

    for (li, lrow) in left.rows.iter().enumerate() {
        for (ri, rrow) in right.rows.iter().enumerate() {
            let matched = match &constraint {
                JoinConstraint::On(expr) => {
                    let mut columns = left.columns.clone();
                    columns.extend(right.columns.clone());
                    let mut values = lrow.clone();
                    values.extend(rrow.iter().cloned());
                    let scope = Scope::new(columns, values).with_outer(outer.cloned());
                    eval_expr(db, expr, &scope)?.is_true()
                }
                JoinConstraint::Using(_)
                | JoinConstraint::UsingAlias(_, _)
                | JoinConstraint::Natural => using.iter().all(|name| {
                    let lv = left
                        .columns
                        .iter()
                        .position(|c| c.name.eq_ignore_ascii_case(name))
                        .map(|i| &lrow[i]);
                    let rv = right
                        .columns
                        .iter()
                        .position(|c| c.name.eq_ignore_ascii_case(name))
                        .map(|i| &rrow[i]);
                    match (lv, rv) {
                        (Some(a), Some(b)) => a == b,
                        _ => false,
                    }
                }),
                _ => true,
            };
            if matched {
                left_matched[li] = true;
                right_matched[ri] = true;
                out_rows.push(merge_row(lrow, rrow, &left, &right, &using, false));
            }
        }
    }

    if kind == "left" || kind == "full" {
        for (li, lrow) in left.rows.iter().enumerate() {
            if !left_matched[li] {
                let nulls = vec![Value::Null; right.columns.len()];
                out_rows.push(merge_row(lrow, &nulls, &left, &right, &using, false));
            }
        }
    }
    if kind == "right" || kind == "full" {
        for (ri, rrow) in right.rows.iter().enumerate() {
            if !right_matched[ri] {
                let nulls = vec![Value::Null; left.columns.len()];
                out_rows.push(merge_row(&nulls, rrow, &left, &right, &using, true));
            }
        }
    }

    Ok(ResultSet::with_columns(out_columns, out_rows))
}

fn merge_row(
    lrow: &[Value],
    rrow: &[Value],
    left: &ResultSet,
    right: &ResultSet,
    using: &[String],
    prefer_right: bool,
) -> Vec<Value> {
    let mut out = Vec::with_capacity(lrow.len() + rrow.len());
    if using.is_empty() {
        out.extend_from_slice(lrow);
        out.extend_from_slice(rrow);
        return out;
    }
    for (i, c) in left.columns.iter().enumerate() {
        if using.iter().any(|u| u.eq_ignore_ascii_case(&c.name)) {
            let rv = right
                .columns
                .iter()
                .position(|rc| rc.name.eq_ignore_ascii_case(&c.name))
                .map(|j| rrow[j].clone())
                .unwrap_or(Value::Null);
            let lv = lrow[i].clone();
            out.push(if prefer_right && lv.is_null() { rv } else { lv });
        } else {
            out.push(lrow[i].clone());
        }
    }
    for (j, c) in right.columns.iter().enumerate() {
        if !using.iter().any(|u| u.eq_ignore_ascii_case(&c.name)) {
            out.push(rrow[j].clone());
        }
    }
    out
}

fn projection_columns(items: &[SelectItem], source: &[Column]) -> Vec<Column> {
    let mut out = Vec::new();
    for item in items {
        match item {
            SelectItem::Wildcard(_) => {
                for c in source {
                    out.push(Column::new(c.name.clone()));
                }
            }
            SelectItem::QualifiedWildcard(
                sqlparser::ast::SelectItemQualifiedWildcardKind::ObjectName(name),
                _,
            ) => {
                let qual = crate::sql::object_name(name);
                for c in source {
                    if c.qualifier
                        .as_deref()
                        .map(|q| q.eq_ignore_ascii_case(&qual))
                        .unwrap_or(false)
                    {
                        out.push(Column::new(c.name.clone()));
                    }
                }
            }
            SelectItem::QualifiedWildcard(_, _) => {}
            SelectItem::UnnamedExpr(e) => out.push(Column::new(expr_label(e))),
            SelectItem::ExprWithAlias { alias, .. } => out.push(Column::new(alias.value.clone())),
            SelectItem::ExprWithAliases { aliases, .. } => {
                for alias in aliases {
                    out.push(Column::new(alias.value.clone()));
                }
            }
        }
    }
    out
}

fn expr_label(expr: &Expr) -> String {
    match expr {
        Expr::Identifier(i) => i.value.clone(),
        Expr::CompoundIdentifier(parts) => parts
            .last()
            .map(|p| p.value.clone())
            .unwrap_or_else(|| expr.to_string()),
        Expr::Function(f) => f.name.to_string(),
        _ => expr.to_string(),
    }
}

fn project_row(
    db: &mut Database,
    items: &[SelectItem],
    source: &ResultSet,
    row: &[Value],
    group: Option<&[Vec<Value>]>,
    outer: Option<&Scope>,
) -> Result<Vec<Value>> {
    let scope = Scope::for_row(source, row, outer);
    let mut out = Vec::new();
    for item in items {
        match item {
            SelectItem::Wildcard(_) => {
                out.extend_from_slice(row);
            }
            SelectItem::QualifiedWildcard(
                sqlparser::ast::SelectItemQualifiedWildcardKind::ObjectName(name),
                _,
            ) => {
                let qual = crate::sql::object_name(name);
                for (i, c) in source.columns.iter().enumerate() {
                    if c.qualifier
                        .as_deref()
                        .map(|q| q.eq_ignore_ascii_case(&qual))
                        .unwrap_or(false)
                    {
                        out.push(row[i].clone());
                    }
                }
            }
            SelectItem::QualifiedWildcard(_, _) => {}
            SelectItem::UnnamedExpr(e) => {
                out.push(eval_with_agg(db, e, &scope, group)?);
            }
            SelectItem::ExprWithAlias { expr, .. } => {
                out.push(eval_with_agg(db, expr, &scope, group)?);
            }
            SelectItem::ExprWithAliases { expr, aliases } => {
                let value = eval_with_agg(db, expr, &scope, group)?;
                for _ in aliases {
                    out.push(value.clone());
                }
            }
        }
    }
    Ok(out)
}

fn apply_order_by(db: &mut Database, query: &Query, rs: &mut ResultSet) -> Result<()> {
    let Some(order_by) = &query.order_by else {
        return Ok(());
    };
    let exprs = match &order_by.kind {
        OrderByKind::Expressions(exprs) => exprs.clone(),
        OrderByKind::All(_) => return Ok(()),
    };
    let mut keyed: Vec<(Vec<Value>, Vec<Value>)> = Vec::with_capacity(rs.rows.len());
    for row in &rs.rows {
        let scope = Scope::new(rs.columns.clone(), row.clone());
        let keys = order_keys(db, &exprs, &rs.columns, row, &scope, None)?;
        keyed.push((keys, row.clone()));
    }
    sort_keyed(&exprs, &mut keyed);
    rs.rows = keyed.into_iter().map(|(_, row)| row).collect();
    Ok(())
}

fn apply_limit(db: &mut Database, query: &Query, rs: &mut ResultSet) -> Result<()> {
    let Some(clause) = &query.limit_clause else {
        return Ok(());
    };
    let (limit_expr, offset_expr) = match clause {
        LimitClause::LimitOffset { limit, offset, .. } => {
            (limit.as_ref(), offset.as_ref().map(|o| &o.value))
        }
        LimitClause::OffsetCommaLimit { offset, limit } => (Some(limit), Some(offset)),
    };
    let limit = match limit_expr {
        Some(e) => {
            let v = eval_expr(db, e, &Scope::default())?;
            v.as_i64()
                .ok_or_else(|| SenkuError::Sql("LIMIT must be an integer".into()))?
                .max(0) as usize
        }
        None => usize::MAX,
    };
    let offset = match offset_expr {
        Some(e) => {
            let v = eval_expr(db, e, &Scope::default())?;
            v.as_i64()
                .ok_or_else(|| SenkuError::Sql("OFFSET must be an integer".into()))?
                .max(0) as usize
        }
        None => 0,
    };
    rs.rows = rs.rows.iter().skip(offset).take(limit).cloned().collect();
    Ok(())
}

/// Convenience for resolving a possibly qualified relation name.
pub fn relation_name(name: &ObjectName) -> String {
    crate::sql::object_name(name)
}
