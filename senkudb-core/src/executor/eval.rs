//! Scalar and aggregate expression evaluation with SQL three-valued logic.

use super::query::execute_query;
use super::types::Scope;
use super::Database;
use crate::catalog::DataType;
use crate::error::{Result, SenkuError};
use crate::sql::map_data_type;
use crate::value::Value as DbValue;
use sqlparser::ast::{
    BinaryOperator, CaseWhen, DuplicateTreatment, Expr, Function, FunctionArg, FunctionArgExpr,
    FunctionArguments, InTarget, UnaryOperator, Value as SqlValue,
};
use std::cmp::Ordering;

/// Which aggregate a function name denotes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aggregate {
    Count,
    Sum,
    Avg,
    Min,
    Max,
}

pub fn aggregate_kind(name: &str) -> Option<Aggregate> {
    match name.to_ascii_uppercase().as_str() {
        "COUNT" => Some(Aggregate::Count),
        "SUM" => Some(Aggregate::Sum),
        "AVG" => Some(Aggregate::Avg),
        "MIN" => Some(Aggregate::Min),
        "MAX" => Some(Aggregate::Max),
        _ => None,
    }
}

fn is_aggregate_function(f: &Function) -> bool {
    aggregate_kind(&f.name.to_string()).is_some()
}

/// True when an expression contains an aggregate function.
pub fn contains_aggregate(expr: &Expr) -> bool {
    match expr {
        Expr::Function(f) => {
            if is_aggregate_function(f) {
                return true;
            }
            function_args(f)
                .iter()
                .any(|a| matches!(a, FunctionArgExpr::Expr(e) if contains_aggregate(e)))
        }
        Expr::BinaryOp { left, right, .. } => contains_aggregate(left) || contains_aggregate(right),
        Expr::UnaryOp { expr, .. } => contains_aggregate(expr),
        Expr::Nested(e) => contains_aggregate(e),
        Expr::Between {
            expr, low, high, ..
        } => contains_aggregate(expr) || contains_aggregate(low) || contains_aggregate(high),
        Expr::Like { expr, pattern, .. } => contains_aggregate(expr) || contains_aggregate(pattern),
        Expr::In { expr, target, .. } => {
            contains_aggregate(expr)
                || match target {
                    InTarget::List(list) => list.iter().any(contains_aggregate),
                    _ => false,
                }
        }
        Expr::Case {
            operand,
            conditions,
            else_result,
            ..
        } => {
            operand.as_deref().map(contains_aggregate).unwrap_or(false)
                || conditions
                    .iter()
                    .any(|c| contains_aggregate(&c.condition) || contains_aggregate(&c.result))
                || else_result
                    .as_deref()
                    .map(contains_aggregate)
                    .unwrap_or(false)
        }
        Expr::Cast { expr, .. } => contains_aggregate(expr),
        Expr::IsNull(e)
        | Expr::IsNotNull(e)
        | Expr::IsTrue(e)
        | Expr::IsFalse(e)
        | Expr::IsUnknown(e) => contains_aggregate(e),
        _ => false,
    }
}

fn function_args(f: &Function) -> Vec<FunctionArgExpr> {
    match &f.args {
        FunctionArguments::None => Vec::new(),
        FunctionArguments::Subquery(_) => Vec::new(),
        FunctionArguments::List(list) => list
            .args
            .iter()
            .filter_map(|a| match a {
                FunctionArg::Unnamed(e) => Some(e.clone()),
                FunctionArg::Named { arg, .. } => Some(arg.clone()),
                _ => None,
            })
            .collect(),
    }
}

fn aggregate_is_distinct(f: &Function) -> bool {
    match &f.args {
        FunctionArguments::List(list) => {
            list.duplicate_treatment == Some(DuplicateTreatment::Distinct)
        }
        _ => false,
    }
}

fn truth(v: &DbValue) -> Option<bool> {
    match v {
        DbValue::Null => None,
        DbValue::Bool(b) => Some(*b),
        DbValue::Int(i) => Some(*i != 0),
        DbValue::Float(f) => Some(*f != 0.0),
        DbValue::Text(s) => Some(!s.is_empty() && !s.eq_ignore_ascii_case("false")),
    }
}

fn numeric_pair(a: &DbValue, b: &DbValue) -> Option<(f64, f64)> {
    match (a, b) {
        (DbValue::Int(_) | DbValue::Float(_), DbValue::Int(_) | DbValue::Float(_)) => {
            Some((a.as_f64()?, b.as_f64()?))
        }
        (DbValue::Int(_) | DbValue::Float(_), DbValue::Text(s)) => {
            Some((a.as_f64()?, s.trim().parse().ok()?))
        }
        (DbValue::Text(s), DbValue::Int(_) | DbValue::Float(_)) => {
            Some((s.trim().parse().ok()?, b.as_f64()?))
        }
        _ => None,
    }
}

fn sql_cmp(a: &DbValue, b: &DbValue) -> Ordering {
    if let Some((x, y)) = numeric_pair(a, b) {
        return x.partial_cmp(&y).unwrap_or(Ordering::Equal);
    }
    a.cmp(b)
}

fn literal(v: &SqlValue) -> Result<DbValue> {
    let value = match v {
        SqlValue::Number(s, _) => {
            if s.contains('.') || s.contains('e') || s.contains('E') {
                DbValue::Float(
                    s.parse()
                        .map_err(|_| SenkuError::Sql(format!("invalid number {s}")))?,
                )
            } else {
                match s.parse::<i64>() {
                    Ok(i) => DbValue::Int(i),
                    Err(_) => DbValue::Float(
                        s.parse()
                            .map_err(|_| SenkuError::Sql(format!("invalid number {s}")))?,
                    ),
                }
            }
        }
        SqlValue::SingleQuotedString(s)
        | SqlValue::DoubleQuotedString(s)
        | SqlValue::NationalStringLiteral(s)
        | SqlValue::EscapedStringLiteral(s)
        | SqlValue::UnicodeStringLiteral(s)
        | SqlValue::HexStringLiteral(s) => DbValue::Text(s.clone()),
        SqlValue::Boolean(b) => DbValue::Bool(*b),
        SqlValue::Null => DbValue::Null,
        other => DbValue::Text(other.to_string()),
    };
    Ok(value)
}

fn ident_parts(expr: &Expr) -> Option<Vec<String>> {
    match expr {
        Expr::Identifier(i) => Some(vec![i.value.clone()]),
        Expr::CompoundIdentifier(parts) => Some(parts.iter().map(|p| p.value.clone()).collect()),
        _ => None,
    }
}

/// Evaluate an expression against one row.
pub fn eval_expr(db: &mut Database, expr: &Expr, scope: &Scope) -> Result<DbValue> {
    eval_with_agg(db, expr, scope, None)
}

/// Evaluate an expression with an optional aggregate group (representative row
/// in `scope`, all group rows in `group`).
pub fn eval_with_agg(
    db: &mut Database,
    expr: &Expr,
    scope: &Scope,
    group: Option<&[Vec<DbValue>]>,
) -> Result<DbValue> {
    match expr {
        Expr::Value(v) => literal(&v.value),
        Expr::Identifier(_) | Expr::CompoundIdentifier(_) => {
            let parts = ident_parts(expr).unwrap();
            scope.lookup(&parts)
        }
        Expr::Nested(inner) => eval_with_agg(db, inner, scope, group),
        Expr::UnaryOp { op, expr } => {
            let v = eval_with_agg(db, expr, scope, group)?;
            if v.is_null() {
                return Ok(DbValue::Null);
            }
            match op {
                UnaryOperator::Not => Ok(DbValue::Bool(!truth(&v).unwrap_or(false))),
                UnaryOperator::Minus => match v {
                    DbValue::Int(i) => Ok(DbValue::Int(-i)),
                    DbValue::Float(f) => Ok(DbValue::Float(-f)),
                    other => Err(SenkuError::Sql(format!(
                        "cannot negate {}",
                        other.type_name()
                    ))),
                },
                UnaryOperator::Plus => Ok(v),
                other => Err(SenkuError::Sql(format!(
                    "unsupported unary operator {other}"
                ))),
            }
        }
        Expr::BinaryOp { left, op, right } => eval_binary(db, left, op, right, scope, group),
        Expr::IsNull(inner) => Ok(DbValue::Bool(
            eval_with_agg(db, inner, scope, group)?.is_null(),
        )),
        Expr::IsNotNull(inner) => Ok(DbValue::Bool(
            !eval_with_agg(db, inner, scope, group)?.is_null(),
        )),
        Expr::IsTrue(inner) => Ok(DbValue::Bool(
            truth(&eval_with_agg(db, inner, scope, group)?) == Some(true),
        )),
        Expr::IsFalse(inner) => Ok(DbValue::Bool(
            truth(&eval_with_agg(db, inner, scope, group)?) == Some(false),
        )),
        Expr::IsUnknown(inner) => Ok(DbValue::Bool(
            truth(&eval_with_agg(db, inner, scope, group)?).is_none(),
        )),
        Expr::Between {
            expr: inner,
            negated,
            low,
            high,
        } => {
            let v = eval_with_agg(db, inner, scope, group)?;
            let lo = eval_with_agg(db, low, scope, group)?;
            let hi = eval_with_agg(db, high, scope, group)?;
            if v.is_null() || lo.is_null() || hi.is_null() {
                return Ok(DbValue::Null);
            }
            let inside =
                sql_cmp(&v, &lo) != Ordering::Less && sql_cmp(&v, &hi) != Ordering::Greater;
            Ok(DbValue::Bool(if *negated { !inside } else { inside }))
        }
        Expr::Like {
            expr: inner,
            negated,
            pattern,
            escape_char,
            ..
        } => {
            let v = eval_with_agg(db, inner, scope, group)?;
            let p = eval_with_agg(db, pattern, scope, group)?;
            let escape = match escape_char {
                Some(e) => {
                    let text = eval_with_agg(db, e, scope, group)?.to_string();
                    text.chars().next().unwrap_or('\\')
                }
                None => '\\',
            };
            match (v, p) {
                (DbValue::Null, _) | (_, DbValue::Null) => Ok(DbValue::Null),
                (v, DbValue::Text(pattern)) => {
                    let text = v.to_string();
                    let matched = like_match(&text, &pattern, escape);
                    Ok(DbValue::Bool(if *negated { !matched } else { matched }))
                }
                _ => Err(SenkuError::Sql("LIKE pattern must be text".into())),
            }
        }
        Expr::In {
            expr: inner,
            target,
            negated,
            ..
        } => {
            let v = eval_with_agg(db, inner, scope, group)?;
            if v.is_null() {
                return Ok(DbValue::Null);
            }
            let candidates = match target {
                InTarget::List(items) => {
                    let mut out = Vec::with_capacity(items.len());
                    for item in items {
                        out.push(eval_with_agg(db, item, scope, group)?);
                    }
                    out
                }
                InTarget::Subquery(q) => {
                    let rs = execute_query(db, q, Some(scope))?;
                    rs.rows.iter().map(|r| r[0].clone()).collect()
                }
                other => return Err(SenkuError::Sql(format!("unsupported IN target: {other}"))),
            };
            let mut saw_null = false;
            for candidate in candidates {
                if candidate.is_null() {
                    saw_null = true;
                } else if sql_cmp(&v, &candidate) == Ordering::Equal {
                    return Ok(DbValue::Bool(!*negated));
                }
            }
            if saw_null {
                Ok(DbValue::Null)
            } else {
                Ok(DbValue::Bool(*negated))
            }
        }
        Expr::Exists { subquery, negated } => {
            let rs = execute_query(db, subquery, Some(scope))?;
            let exists = !rs.rows.is_empty();
            Ok(DbValue::Bool(if *negated { !exists } else { exists }))
        }
        Expr::Subquery(q) => {
            let rs = execute_query(db, q, Some(scope))?;
            if rs.rows.len() > 1 {
                return Err(SenkuError::Sql(
                    "scalar subquery returned more than one row".into(),
                ));
            }
            Ok(rs
                .rows
                .first()
                .and_then(|r| r.first().cloned())
                .unwrap_or(DbValue::Null))
        }
        Expr::AnyOp {
            left,
            compare_op,
            right,
            ..
        }
        | Expr::AllOp {
            left,
            compare_op,
            right,
        } => {
            let is_all = matches!(expr, Expr::AllOp { .. });
            let lhs = eval_with_agg(db, left, scope, group)?;
            let rs = match right.as_ref() {
                Expr::Subquery(q) => execute_query(db, q, Some(scope))?,
                other => {
                    return Err(SenkuError::Sql(format!(
                        "ANY/ALL requires a subquery, got {other}"
                    )))
                }
            };
            let values: Vec<DbValue> = rs.rows.iter().map(|r| r[0].clone()).collect();
            if values.is_empty() {
                return Ok(DbValue::Bool(is_all));
            }
            if lhs.is_null() {
                return Ok(DbValue::Null);
            }
            let mut saw_null = false;
            for rhs in values {
                if rhs.is_null() {
                    saw_null = true;
                    continue;
                }
                let ord = sql_cmp(&lhs, &rhs);
                let ok = compare_ordering(compare_op, ord)?;
                if is_all && !ok {
                    return Ok(DbValue::Bool(false));
                }
                if !is_all && ok {
                    return Ok(DbValue::Bool(true));
                }
            }
            if saw_null {
                Ok(DbValue::Null)
            } else {
                Ok(DbValue::Bool(is_all))
            }
        }
        Expr::Case {
            operand,
            conditions,
            else_result,
            ..
        } => eval_case(
            db,
            operand.as_deref(),
            conditions,
            else_result.as_deref(),
            scope,
            group,
        ),
        Expr::Cast {
            expr, data_type, ..
        } => {
            let v = eval_with_agg(db, expr, scope, group)?;
            let dt = map_data_type(data_type);
            dt.coerce(v)
        }
        Expr::Substring {
            expr,
            substring_from,
            substring_for,
            ..
        } => {
            let text = eval_with_agg(db, expr, scope, group)?;
            if text.is_null() {
                return Ok(DbValue::Null);
            }
            let chars: Vec<char> = text.to_string().chars().collect();
            let start = match substring_from {
                Some(from) => {
                    let v = eval_with_agg(db, from, scope, group)?;
                    v.as_i64().unwrap_or(1)
                }
                None => 1,
            };
            let start = if start >= 1 { start as usize - 1 } else { 0 };
            let len = match substring_for {
                Some(to) => {
                    let v = eval_with_agg(db, to, scope, group)?;
                    v.as_i64().unwrap_or(0).max(0) as usize
                }
                None => chars.len().saturating_sub(start),
            };
            Ok(DbValue::Text(
                chars.iter().skip(start).take(len).collect::<String>(),
            ))
        }
        Expr::Function(f) => eval_function(db, f, scope, group),
        other => Err(SenkuError::Sql(format!("unsupported expression: {other}"))),
    }
}

fn compare_ordering(op: &BinaryOperator, ord: Ordering) -> Result<bool> {
    Ok(match op {
        BinaryOperator::Eq => ord == Ordering::Equal,
        BinaryOperator::NotEq => ord != Ordering::Equal,
        BinaryOperator::Lt => ord == Ordering::Less,
        BinaryOperator::LtEq => ord != Ordering::Greater,
        BinaryOperator::Gt => ord == Ordering::Greater,
        BinaryOperator::GtEq => ord != Ordering::Less,
        other => {
            return Err(SenkuError::Sql(format!(
                "operator {other} is not valid in ANY/ALL"
            )))
        }
    })
}

fn eval_binary(
    db: &mut Database,
    left: &Expr,
    op: &BinaryOperator,
    right: &Expr,
    scope: &Scope,
    group: Option<&[Vec<DbValue>]>,
) -> Result<DbValue> {
    // Short-circuit three-valued logic first.
    match op {
        BinaryOperator::And => {
            let l = eval_with_agg(db, left, scope, group)?;
            if truth(&l) == Some(false) {
                return Ok(DbValue::Bool(false));
            }
            let r = eval_with_agg(db, right, scope, group)?;
            return Ok(match (truth(&l), truth(&r)) {
                (Some(true), Some(true)) => DbValue::Bool(true),
                (_, Some(false)) => DbValue::Bool(false),
                _ => DbValue::Null,
            });
        }
        BinaryOperator::Or => {
            let l = eval_with_agg(db, left, scope, group)?;
            if truth(&l) == Some(true) {
                return Ok(DbValue::Bool(true));
            }
            let r = eval_with_agg(db, right, scope, group)?;
            return Ok(match (truth(&l), truth(&r)) {
                (_, Some(true)) => DbValue::Bool(true),
                (Some(false), Some(false)) => DbValue::Bool(false),
                _ => DbValue::Null,
            });
        }
        _ => {}
    }

    let l = eval_with_agg(db, left, scope, group)?;
    let r = eval_with_agg(db, right, scope, group)?;

    match op {
        BinaryOperator::Eq
        | BinaryOperator::NotEq
        | BinaryOperator::Lt
        | BinaryOperator::LtEq
        | BinaryOperator::Gt
        | BinaryOperator::GtEq => {
            if l.is_null() || r.is_null() {
                return Ok(DbValue::Null);
            }
            let ord = sql_cmp(&l, &r);
            Ok(DbValue::Bool(compare_ordering(op, ord)?))
        }
        BinaryOperator::StringConcat => {
            if l.is_null() || r.is_null() {
                Ok(DbValue::Null)
            } else {
                Ok(DbValue::Text(format!("{l}{r}")))
            }
        }
        BinaryOperator::Plus
        | BinaryOperator::Minus
        | BinaryOperator::Multiply
        | BinaryOperator::Divide
        | BinaryOperator::Modulo => {
            if l.is_null() || r.is_null() {
                return Ok(DbValue::Null);
            }
            let ints = matches!((&l, &r), (DbValue::Int(_), DbValue::Int(_)));
            let x = l
                .as_f64()
                .ok_or_else(|| SenkuError::Sql(format!("{} is not numeric", l.type_name())))?;
            let y = r
                .as_f64()
                .ok_or_else(|| SenkuError::Sql(format!("{} is not numeric", r.type_name())))?;
            let result = match op {
                BinaryOperator::Plus => x + y,
                BinaryOperator::Minus => x - y,
                BinaryOperator::Multiply => x * y,
                BinaryOperator::Divide => {
                    if y == 0.0 {
                        return Err(SenkuError::Sql("division by zero".into()));
                    }
                    x / y
                }
                BinaryOperator::Modulo => {
                    if y == 0.0 {
                        return Err(SenkuError::Sql("modulo by zero".into()));
                    }
                    x % y
                }
                _ => unreachable!(),
            };
            if ints && !matches!(op, BinaryOperator::Divide) {
                Ok(DbValue::Int(result as i64))
            } else {
                Ok(DbValue::Float(result))
            }
        }
        other => Err(SenkuError::Sql(format!(
            "unsupported binary operator {other}"
        ))),
    }
}

fn eval_case(
    db: &mut Database,
    operand: Option<&Expr>,
    conditions: &[CaseWhen],
    else_result: Option<&Expr>,
    scope: &Scope,
    group: Option<&[Vec<DbValue>]>,
) -> Result<DbValue> {
    let base = match operand {
        Some(e) => Some(eval_with_agg(db, e, scope, group)?),
        None => None,
    };
    for CaseWhen { condition, result } in conditions {
        let hit = match &base {
            Some(base) => {
                let candidate = eval_with_agg(db, condition, scope, group)?;
                !base.is_null()
                    && !candidate.is_null()
                    && sql_cmp(base, &candidate) == Ordering::Equal
            }
            None => truth(&eval_with_agg(db, condition, scope, group)?) == Some(true),
        };
        if hit {
            return eval_with_agg(db, result, scope, group);
        }
    }
    match else_result {
        Some(e) => eval_with_agg(db, e, scope, group),
        None => Ok(DbValue::Null),
    }
}

fn eval_function(
    db: &mut Database,
    f: &Function,
    scope: &Scope,
    group: Option<&[Vec<DbValue>]>,
) -> Result<DbValue> {
    let name = f.name.to_string().to_ascii_uppercase();
    if let Some(agg) = aggregate_kind(&name) {
        return eval_aggregate(db, agg, f, scope, group);
    }
    let args = function_args(f);
    let distinct_note = aggregate_is_distinct(f);
    let _ = distinct_note;
    let mut values: Vec<DbValue> = Vec::new();
    let mut has_wildcard = false;
    for arg in &args {
        match arg {
            FunctionArgExpr::Expr(e) => values.push(eval_with_agg(db, e, scope, group)?),
            FunctionArgExpr::Wildcard
            | FunctionArgExpr::QualifiedWildcard(_)
            | FunctionArgExpr::WildcardWithOptions(_) => has_wildcard = true,
        }
    }
    match name.as_str() {
        "UPPER" | "UCASE" => Ok(one_text(&values, |s| DbValue::Text(s.to_uppercase()))?),
        "LOWER" | "LCASE" => Ok(one_text(&values, |s| DbValue::Text(s.to_lowercase()))?),
        "LENGTH" | "CHAR_LENGTH" | "CHARACTER_LENGTH" => {
            if values.first().map(|v| v.is_null()).unwrap_or(false) {
                return Ok(DbValue::Null);
            }
            Ok(DbValue::Int(
                values
                    .first()
                    .map(|v| v.to_string().chars().count())
                    .unwrap_or(0) as i64,
            ))
        }
        "TRIM" => Ok(one_text(&values, |s| DbValue::Text(s.trim().to_string()))?),
        "LTRIM" => Ok(one_text(&values, |s| {
            DbValue::Text(s.trim_start().to_string())
        })?),
        "RTRIM" => Ok(one_text(&values, |s| {
            DbValue::Text(s.trim_end().to_string())
        })?),
        "ABS" => {
            if values.first().map(|v| v.is_null()).unwrap_or(true) {
                return Ok(DbValue::Null);
            }
            match values[0] {
                DbValue::Int(i) => Ok(DbValue::Int(i.abs())),
                DbValue::Float(x) => Ok(DbValue::Float(x.abs())),
                _ => Err(SenkuError::Sql("ABS requires a number".into())),
            }
        }
        "ROUND" => {
            if values.iter().any(|v| v.is_null()) {
                return Ok(DbValue::Null);
            }
            let x = values
                .first()
                .and_then(|v| v.as_f64())
                .ok_or_else(|| SenkuError::Sql("ROUND requires a number".into()))?;
            let scale = values.get(1).and_then(|v| v.as_i64()).unwrap_or(0);
            let factor = 10f64.powi(scale as i32);
            Ok(DbValue::Float((x * factor).round() / factor))
        }
        "CEIL" | "CEILING" => {
            let x = values.first().and_then(|v| v.as_f64());
            Ok(x.map(|x| DbValue::Int(x.ceil() as i64))
                .unwrap_or(DbValue::Null))
        }
        "FLOOR" => {
            let x = values.first().and_then(|v| v.as_f64());
            Ok(x.map(|x| DbValue::Int(x.floor() as i64))
                .unwrap_or(DbValue::Null))
        }
        "COALESCE" | "IFNULL" | "NVL" => Ok(values
            .into_iter()
            .find(|v| !v.is_null())
            .unwrap_or(DbValue::Null)),
        "NULLIF" => {
            if values.len() != 2 {
                return Err(SenkuError::Sql("NULLIF requires two arguments".into()));
            }
            if !values[0].is_null()
                && !values[1].is_null()
                && sql_cmp(&values[0], &values[1]) == Ordering::Equal
            {
                Ok(DbValue::Null)
            } else {
                Ok(values[0].clone())
            }
        }
        "CONCAT" => {
            if values.iter().any(|v| v.is_null()) {
                Ok(DbValue::Null)
            } else {
                Ok(DbValue::Text(
                    values.iter().map(|v| v.to_string()).collect::<String>(),
                ))
            }
        }
        "REPLACE" => {
            if values.len() != 3 || values.iter().any(|v| v.is_null()) {
                return Ok(DbValue::Null);
            }
            Ok(DbValue::Text(
                values[0]
                    .to_string()
                    .replace(&values[1].to_string(), &values[2].to_string()),
            ))
        }
        "SUBSTR" | "SUBSTRING" => {
            if values.iter().any(|v| v.is_null()) || values.len() < 2 {
                return Ok(DbValue::Null);
            }
            let text: Vec<char> = values[0].to_string().chars().collect();
            let start = values[1].as_i64().unwrap_or(1);
            let start = if start >= 1 { start as usize - 1 } else { 0 };
            let len = values
                .get(2)
                .and_then(|v| v.as_i64())
                .map(|n| n.max(0) as usize)
                .unwrap_or(text.len().saturating_sub(start));
            Ok(DbValue::Text(
                text.iter().skip(start).take(len).collect::<String>(),
            ))
        }
        "DATABASE" | "SCHEMA" => Ok(DbValue::Text(db.database_name().to_string())),
        "USER" | "CURRENT_USER" | "SESSION_USER" => Ok(DbValue::Text(db.user().to_string())),
        "NOW" | "CURRENT_TIMESTAMP" | "SYSDATE" => Ok(DbValue::Text(crate::catalog::now_string())),
        "CAST" => Ok(values.into_iter().next().unwrap_or(DbValue::Null)),
        "MINUS" => Err(SenkuError::Sql("MINUS is a set operator".into())),
        _ if has_wildcard => Ok(DbValue::Int(1)),
        other => Err(SenkuError::Sql(format!("unsupported function {other}"))),
    }
}

fn one_text(values: &[DbValue], f: impl Fn(&str) -> DbValue) -> Result<DbValue> {
    match values.first() {
        None => Ok(DbValue::Null),
        Some(DbValue::Null) => Ok(DbValue::Null),
        Some(v) => Ok(f(&v.to_string())),
    }
}

fn eval_aggregate(
    db: &mut Database,
    agg: Aggregate,
    f: &Function,
    scope: &Scope,
    group: Option<&[Vec<DbValue>]>,
) -> Result<DbValue> {
    let group = group
        .ok_or_else(|| SenkuError::Sql("aggregate function used outside a grouped query".into()))?;
    let args = function_args(f);
    let distinct = aggregate_is_distinct(f);
    let wildcard = args.is_empty()
        || args.iter().any(|a| {
            matches!(
                a,
                FunctionArgExpr::Wildcard | FunctionArgExpr::QualifiedWildcard(_)
            )
        });
    let mut collected: Vec<DbValue> = Vec::new();
    if wildcard && agg == Aggregate::Count {
        return Ok(DbValue::Int(group.len() as i64));
    }
    let arg = args
        .first()
        .ok_or_else(|| SenkuError::Sql(format!("{} requires an argument", f.name)))?;
    let arg_expr = match arg {
        FunctionArgExpr::Expr(e) => e,
        _ => return Err(SenkuError::Sql("aggregate requires an expression".into())),
    };
    for row in group {
        let row_scope = Scope {
            columns: scope.columns.clone(),
            values: row.clone(),
            outer: scope.outer.clone(),
        };
        let v = eval_expr(db, arg_expr, &row_scope)?;
        if !v.is_null() {
            collected.push(v);
        }
    }
    if distinct {
        let mut seen = std::collections::HashSet::new();
        collected.retain(|v| seen.insert(v.clone()));
    }
    match agg {
        Aggregate::Count => Ok(DbValue::Int(collected.len() as i64)),
        Aggregate::Sum => {
            if collected.is_empty() {
                return Ok(DbValue::Null);
            }
            let all_int = collected.iter().all(|v| matches!(v, DbValue::Int(_)));
            let total: f64 = collected.iter().filter_map(|v| v.as_f64()).sum();
            if all_int {
                Ok(DbValue::Int(total as i64))
            } else {
                Ok(DbValue::Float(total))
            }
        }
        Aggregate::Avg => {
            if collected.is_empty() {
                return Ok(DbValue::Null);
            }
            let sum: f64 = collected.iter().filter_map(|v| v.as_f64()).sum();
            Ok(DbValue::Float(sum / collected.len() as f64))
        }
        Aggregate::Min => Ok(collected
            .into_iter()
            .min_by(sql_cmp)
            .unwrap_or(DbValue::Null)),
        Aggregate::Max => Ok(collected
            .into_iter()
            .max_by(sql_cmp)
            .unwrap_or(DbValue::Null)),
    }
}

/// SQL `LIKE` pattern matching with `%`, `_` and an escape character.
pub fn like_match(text: &str, pattern: &str, escape: char) -> bool {
    fn rec(t: &[char], p: &[char], escape: char) -> bool {
        if p.is_empty() {
            return t.is_empty();
        }
        if p[0] == escape && p.len() >= 2 {
            return !t.is_empty() && t[0] == p[1] && rec(&t[1..], &p[2..], escape);
        }
        match p[0] {
            '%' => {
                if rec(t, &p[1..], escape) {
                    return true;
                }
                !t.is_empty() && rec(&t[1..], p, escape)
            }
            '_' => !t.is_empty() && rec(&t[1..], &p[1..], escape),
            c => !t.is_empty() && t[0] == c && rec(&t[1..], &p[1..], escape),
        }
    }
    let t: Vec<char> = text.chars().collect();
    let p: Vec<char> = pattern.chars().collect();
    rec(&t, &p, escape)
}

/// Resolve a column reference against an expression (for ORDER BY helpers).
pub fn as_column_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Identifier(i) => Some(i.value.clone()),
        Expr::CompoundIdentifier(parts) => parts.last().map(|p| p.value.clone()),
        _ => None,
    }
}

/// Cast helper used by the executor for defaults and DDL expressions.
pub fn cast_to(dt: &DataType, value: DbValue) -> Result<DbValue> {
    dt.coerce(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_matches_wildcards() {
        assert!(like_match("hello", "h%o", '\\'));
        assert!(like_match("hello", "h_llo", '\\'));
        assert!(!like_match("hello", "H%", '\\'));
        assert!(like_match("a%b", "a\\%b", '\\'));
        assert!(like_match("abc", "%", '\\'));
        assert!(!like_match("abc", "ab", '\\'));
    }

    #[test]
    fn aggregate_detection() {
        let e = crate::sql::parse_expr("SUM(x) + 1").unwrap();
        assert!(contains_aggregate(&e));
        let e = crate::sql::parse_expr("x + 1").unwrap();
        assert!(!contains_aggregate(&e));
    }

    #[test]
    fn three_valued_logic() {
        // NULL AND FALSE -> FALSE ; NULL AND TRUE -> NULL
        let e = crate::sql::parse_expr("NULL AND 1 = 2").unwrap();
        let mut db = Database::ephemeral();
        let v = eval_expr(&mut db, &e, &Scope::default()).unwrap();
        assert_eq!(v, DbValue::Bool(false));
        let e = crate::sql::parse_expr("NULL AND 1 = 1").unwrap();
        let v = eval_expr(&mut db, &e, &Scope::default()).unwrap();
        assert_eq!(v, DbValue::Null);
    }
}
