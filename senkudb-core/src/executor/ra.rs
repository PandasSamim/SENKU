//! Direct relational-algebra execution.
//!
//! Accepted spellings (ASCII and Unicode):
//!
//! * `SELECT[predicate](relation)` or `σ[predicate](relation)`
//! * `PROJECT[a,b](relation)` or `π[a,b](relation)`
//! * `RENAME[a,b](relation)` or `ρ[a,b](relation)`
//! * `A UNION B` / `A ∪ B`
//! * `A DIFF B` / `A MINUS B` / `A − B`
//! * `A PRODUCT B` / `A × B`
//! * `A JOIN B`, `A JOIN[predicate] B` or `A ⨝ B`

use super::eval::eval_expr;
use super::{query, Column, Database, QueryResult, ResultSet, Scope};
use crate::error::{Result, SenkuError};
use crate::sql::parse_expr;
use crate::value::Value;

#[derive(Clone, Debug)]
enum RaExpr {
    Relation(String),
    Select(Box<RaExpr>, String),
    Project(Vec<String>, Box<RaExpr>),
    Rename(Vec<String>, Box<RaExpr>),
    Union(Box<RaExpr>, Box<RaExpr>),
    Difference(Box<RaExpr>, Box<RaExpr>),
    Product(Box<RaExpr>, Box<RaExpr>),
    Join(Box<RaExpr>, Box<RaExpr>, Option<String>),
}

/// True when the text begins with a relational-algebra operator.
pub fn looks_like_ra(sql: &str) -> bool {
    let trimmed = sql.trim_start();
    let upper = trimmed.to_ascii_uppercase();
    let ascii =
        |kw: &str| upper.starts_with(kw) && trimmed[kw.len()..].trim_start().starts_with('[');
    if ascii("SELECT")
        || ascii("PROJECT")
        || ascii("RENAME")
        || trimmed.starts_with('σ')
        || trimmed.starts_with('π')
        || trimmed.starts_with('ρ')
    {
        return true;
    }
    let first = upper.split_whitespace().next().unwrap_or("");
    let sql_lead = [
        "SELECT", "INSERT", "UPDATE", "DELETE", "CREATE", "DROP", "ALTER", "BEGIN", "START",
        "COMMIT", "ROLLBACK", "TRUNCATE", "SHOW", "DESCRIBE", "DESC", "WITH", "GRANT", "REVOKE",
        "VALUES", "EXPLAIN", "SET",
    ];
    if sql_lead.contains(&first) {
        return false;
    }
    if has_binary_operator(&upper) {
        return true;
    }
    // A bare relation name, e.g. `students`.
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(c) if c.is_alphabetic() || c == '_' => {
            chars.all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        }
        _ => false,
    }
}

/// True when the text contains a relational-algebra set/join operator.
fn has_binary_operator(upper: &str) -> bool {
    for keyword in ["UNION", "DIFF", "MINUS", "PRODUCT", "JOIN"] {
        if contains_operator(upper, keyword) {
            return true;
        }
    }
    upper.contains('∪')
        || upper.contains('×')
        || upper.contains('⨝')
        || upper.contains('⋈')
        || upper.contains('−')
        || upper.contains('∖')
}

/// True when `keyword` appears as a standalone operator, optionally followed
/// by a bracketed condition such as `JOIN[students.id=courses.id]`.
fn contains_operator(upper: &str, keyword: &str) -> bool {
    let mut from = 0usize;
    while let Some(offset) = upper[from..].find(keyword) {
        let at = from + offset;
        let end = at + keyword.len();
        let before_ok = at == 0
            || !upper[at - 1..at]
                .chars()
                .next()
                .map(|c| c.is_alphanumeric() || c == '_')
                .unwrap_or(false);
        let after = &upper[end..];
        let after_ok = after.starts_with('[')
            || after
                .chars()
                .next()
                .map(|c| c.is_whitespace())
                .unwrap_or(false);
        if before_ok && after_ok {
            return true;
        }
        from = end;
    }
    false
}

/// Execute a relational-algebra expression.
pub fn execute(db: &mut Database, sql: &str) -> Result<QueryResult> {
    let mut parser = RaParser::new(sql);
    let expr = parser.parse_expr()?;
    parser.skip_ws();
    if !parser.at_end() {
        return Err(SenkuError::Parse(format!(
            "unexpected relational-algebra input near '{}'",
            parser.remaining()
        )));
    }
    let rs = eval(db, &expr)?;
    let rows = rs.rows.len();
    Ok(QueryResult::from_set(rs, format!("{rows} row(s)")))
}

fn eval(db: &mut Database, expr: &RaExpr) -> Result<ResultSet> {
    match expr {
        RaExpr::Relation(name) => {
            let mut rs = query::scan_relation(db, name, None)?;
            for c in &mut rs.columns {
                c.qualifier = Some(name.to_ascii_lowercase());
            }
            Ok(rs)
        }
        RaExpr::Select(inner, predicate) => {
            let source = eval(db, inner)?;
            let expr = parse_expr(predicate)?;
            let mut rows = Vec::new();
            for row in &source.rows {
                let scope = Scope::new(source.columns.clone(), row.clone());
                if eval_expr(db, &expr, &scope)?.is_true() {
                    rows.push(row.clone());
                }
            }
            Ok(ResultSet::with_columns(source.columns, rows))
        }
        RaExpr::Project(columns, inner) => {
            let source = eval(db, inner)?;
            let mut indexes = Vec::with_capacity(columns.len());
            let mut out_columns = Vec::with_capacity(columns.len());
            for requested in columns {
                let short = requested.rsplit('.').next().unwrap_or(requested).trim();
                let idx = source
                    .columns
                    .iter()
                    .position(|c| c.name.eq_ignore_ascii_case(short))
                    .ok_or_else(|| {
                        SenkuError::Sql(format!("unknown column '{requested}' in PROJECT"))
                    })?;
                indexes.push(idx);
                out_columns.push(Column::new(short.to_string()));
            }
            let mut rows = Vec::with_capacity(source.rows.len());
            for row in &source.rows {
                rows.push(indexes.iter().map(|i| row[*i].clone()).collect());
            }
            let mut rs = ResultSet::with_columns(out_columns, rows);
            rs.dedupe();
            Ok(rs)
        }
        RaExpr::Rename(columns, inner) => {
            let mut source = eval(db, inner)?;
            if columns.len() != source.columns.len() {
                return Err(SenkuError::Sql(format!(
                    "RENAME expects {} names, got {}",
                    source.columns.len(),
                    columns.len()
                )));
            }
            for (c, name) in source.columns.iter_mut().zip(columns.iter()) {
                c.name = name.clone();
            }
            Ok(source)
        }
        RaExpr::Union(left, right) => {
            let l = eval(db, left)?;
            let r = eval(db, right)?;
            l.union(&r, false)
        }
        RaExpr::Difference(left, right) => {
            let l = eval(db, left)?;
            let r = eval(db, right)?;
            l.difference(&r)
        }
        RaExpr::Product(left, right) => {
            let l = eval(db, left)?;
            let r = eval(db, right)?;
            Ok(l.cross(&r))
        }
        RaExpr::Join(left, right, condition) => {
            let l = eval(db, left)?;
            let r = eval(db, right)?;
            match condition {
                Some(text) => {
                    let expr = parse_expr(text)?;
                    let combined = l.cross(&r);
                    let mut rows = Vec::new();
                    for row in &combined.rows {
                        let scope = Scope::new(combined.columns.clone(), row.clone());
                        if eval_expr(db, &expr, &scope)?.is_true() {
                            rows.push(row.clone());
                        }
                    }
                    Ok(ResultSet::with_columns(combined.columns, rows))
                }
                None => Ok(natural_join(&l, &r)),
            }
        }
    }
}

fn natural_join(left: &ResultSet, right: &ResultSet) -> ResultSet {
    let common: Vec<String> = left
        .columns
        .iter()
        .filter(|lc| {
            right
                .columns
                .iter()
                .any(|rc| rc.name.eq_ignore_ascii_case(&lc.name))
        })
        .map(|c| c.name.clone())
        .collect();

    let mut columns = left.columns.clone();
    for c in &right.columns {
        if !common.iter().any(|n| n.eq_ignore_ascii_case(&c.name)) {
            columns.push(c.clone());
        }
    }

    let key_pairs: Vec<(usize, usize)> = common
        .iter()
        .filter_map(|name| {
            let li = left
                .columns
                .iter()
                .position(|c| c.name.eq_ignore_ascii_case(name))?;
            let ri = right
                .columns
                .iter()
                .position(|c| c.name.eq_ignore_ascii_case(name))?;
            Some((li, ri))
        })
        .collect();

    let mut rows = Vec::new();
    for l in &left.rows {
        for r in &right.rows {
            if key_pairs.iter().all(|(li, ri)| l[*li] == r[*ri]) {
                let mut row = l.clone();
                for (i, c) in right.columns.iter().enumerate() {
                    if !common.iter().any(|n| n.eq_ignore_ascii_case(&c.name)) {
                        row.push(r[i].clone());
                    }
                }
                rows.push(row);
            }
        }
    }
    ResultSet::with_columns(columns, rows)
}

struct RaParser {
    chars: Vec<char>,
    pos: usize,
}

impl RaParser {
    fn new(input: &str) -> Self {
        RaParser {
            chars: input.chars().collect(),
            pos: 0,
        }
    }

    fn at_end(&self) -> bool {
        self.pos >= self.chars.len()
    }

    fn remaining(&self) -> String {
        self.chars[self.pos.min(self.chars.len())..]
            .iter()
            .collect()
    }

    fn skip_ws(&mut self) {
        while !self.at_end() && self.chars[self.pos].is_whitespace() {
            self.pos += 1;
        }
    }

    fn peek_keyword(&self, keyword: &str) -> bool {
        let len = keyword.chars().count();
        if self.pos + len > self.chars.len() {
            return false;
        }
        let candidate: String = self.chars[self.pos..self.pos + len].iter().collect();
        if !candidate.eq_ignore_ascii_case(keyword) {
            return false;
        }
        let next = self.chars.get(self.pos + len);
        match next {
            Some(c) => !c.is_alphanumeric() && *c != '_',
            None => true,
        }
    }

    fn consume_keyword(&mut self, keyword: &str) -> bool {
        self.skip_ws();
        if self.peek_keyword(keyword) {
            self.pos += keyword.chars().count();
            true
        } else {
            false
        }
    }

    fn consume_char(&mut self, c: char) -> bool {
        self.skip_ws();
        if self.chars.get(self.pos) == Some(&c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect_char(&mut self, c: char) -> Result<()> {
        if self.consume_char(c) {
            Ok(())
        } else {
            Err(SenkuError::Parse(format!(
                "expected '{c}' in relational algebra near '{}'",
                self.remaining()
            )))
        }
    }

    fn bracket_body(&mut self) -> Result<String> {
        self.skip_ws();
        self.expect_char('[')?;
        let start = self.pos;
        let mut depth = 0usize;
        let mut in_quote: Option<char> = None;
        while !self.at_end() {
            let c = self.chars[self.pos];
            if let Some(q) = in_quote {
                if c == q {
                    in_quote = None;
                }
                self.pos += 1;
                continue;
            }
            match c {
                '\'' | '"' => {
                    in_quote = Some(c);
                    self.pos += 1;
                }
                '[' => {
                    depth += 1;
                    self.pos += 1;
                }
                ']' => {
                    if depth == 0 {
                        let body: String = self.chars[start..self.pos].iter().collect();
                        self.pos += 1;
                        return Ok(body);
                    }
                    depth -= 1;
                    self.pos += 1;
                }
                _ => self.pos += 1,
            }
        }
        Err(SenkuError::Parse(
            "unterminated '[' in relational algebra".into(),
        ))
    }

    fn parse_expr(&mut self) -> Result<RaExpr> {
        let mut left = self.parse_primary()?;
        loop {
            self.skip_ws();
            if self.consume_keyword("UNION") {
                let right = self.parse_primary()?;
                left = RaExpr::Union(Box::new(left), Box::new(right));
            } else if self.consume_keyword("DIFF") || self.consume_keyword("MINUS") {
                let right = self.parse_primary()?;
                left = RaExpr::Difference(Box::new(left), Box::new(right));
            } else if self.consume_keyword("PRODUCT") {
                let right = self.parse_primary()?;
                left = RaExpr::Product(Box::new(left), Box::new(right));
            } else if self.consume_keyword("JOIN") {
                self.skip_ws();
                let condition = if self.chars.get(self.pos) == Some(&'[') {
                    Some(self.bracket_body()?)
                } else {
                    None
                };
                let right = self.parse_primary()?;
                left = RaExpr::Join(Box::new(left), Box::new(right), condition);
            } else if self.consume_char('∪') {
                let right = self.parse_primary()?;
                left = RaExpr::Union(Box::new(left), Box::new(right));
            } else if self.consume_char('−') || self.consume_char('∖') {
                let right = self.parse_primary()?;
                left = RaExpr::Difference(Box::new(left), Box::new(right));
            } else if self.consume_char('×') {
                let right = self.parse_primary()?;
                left = RaExpr::Product(Box::new(left), Box::new(right));
            } else if self.consume_char('⨝') || self.consume_char('⋈') {
                let right = self.parse_primary()?;
                left = RaExpr::Join(Box::new(left), Box::new(right), None);
            } else {
                return Ok(left);
            }
        }
    }

    fn parse_primary(&mut self) -> Result<RaExpr> {
        self.skip_ws();
        if self.at_end() {
            return Err(SenkuError::Parse(
                "unexpected end of relational-algebra expression".into(),
            ));
        }
        if self.consume_keyword("SELECT") || self.consume_char('σ') {
            let predicate = self.bracket_body()?;
            self.expect_char('(')?;
            let inner = self.parse_expr()?;
            self.expect_char(')')?;
            return Ok(RaExpr::Select(Box::new(inner), predicate));
        }
        if self.consume_keyword("PROJECT") || self.consume_char('π') {
            let body = self.bracket_body()?;
            let columns = split_columns(&body);
            self.expect_char('(')?;
            let inner = self.parse_expr()?;
            self.expect_char(')')?;
            return Ok(RaExpr::Project(columns, Box::new(inner)));
        }
        if self.consume_keyword("RENAME") || self.consume_char('ρ') {
            let body = self.bracket_body()?;
            let columns = split_columns(&body);
            self.expect_char('(')?;
            let inner = self.parse_expr()?;
            self.expect_char(')')?;
            return Ok(RaExpr::Rename(columns, Box::new(inner)));
        }
        if self.consume_char('(') {
            let inner = self.parse_expr()?;
            self.expect_char(')')?;
            return Ok(inner);
        }
        let ident = self.parse_ident()?;
        Ok(RaExpr::Relation(ident))
    }

    fn parse_ident(&mut self) -> Result<String> {
        self.skip_ws();
        let start = self.pos;
        while !self.at_end() {
            let c = self.chars[self.pos];
            if c.is_alphanumeric() || c == '_' || c == '.' {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(SenkuError::Parse(format!(
                "expected a relation name near '{}'",
                self.remaining()
            )));
        }
        Ok(self.chars[start..self.pos].iter().collect())
    }
}

fn split_columns(body: &str) -> Vec<String> {
    body.split(',')
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Evaluate an RA expression against a literal set of rows (test helper).
pub fn rows_to_set(columns: Vec<String>, rows: Vec<Vec<Value>>) -> ResultSet {
    ResultSet::new(columns, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_ra_prefixes() {
        assert!(looks_like_ra("SELECT[a > 1](t)"));
        assert!(looks_like_ra("PROJECT [a] (t)"));
        assert!(looks_like_ra("π [a] (t)"));
        assert!(!looks_like_ra("SELECT * FROM t"));
    }
}
