//! SQL front-end: dialect normalisation, parsing and type mapping.
//!
//! The parser is `sqlparser` with the generic dialect. Oracle-style
//! (`VARCHAR2`, `NUMBER`, `MINUS`) and MySQL-style (`VARCHAR`, `INT`, `EXCEPT`)
//! constructs are accepted; unknown `Custom` types are interpreted through
//! [`DataType::parse`].

use crate::catalog::DataType;
use crate::error::{Result, SenkuError};
use sqlparser::ast::{
    CharacterLength, DataType as SqlDataType, ExactNumberInfo, Expr, Ident, ObjectName, Query,
    Statement,
};
use sqlparser::dialect::GenericDialect;
use sqlparser::parser::Parser;

/// Parse one or more SQL statements.
pub fn parse_statements(sql: &str) -> Result<Vec<Statement>> {
    let trimmed = sql.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let dialect = GenericDialect {};
    Parser::parse_sql(&dialect, trimmed).map_err(|e| SenkuError::Parse(e.to_string()))
}

/// Parse a single statement.
pub fn parse_statement(sql: &str) -> Result<Statement> {
    let mut stmts = parse_statements(sql)?;
    if stmts.len() != 1 {
        return Err(SenkuError::Parse(format!(
            "expected exactly one statement, got {}",
            stmts.len()
        )));
    }
    Ok(stmts.remove(0))
}

/// Parse a bare expression by wrapping it in `SELECT 1 WHERE <expr>`.
pub fn parse_expr(fragment: &str) -> Result<Expr> {
    let sql = format!("SELECT 1 WHERE {fragment}");
    let stmt = parse_statement(&sql)?;
    if let Statement::Query(q) = stmt {
        if let sqlparser::ast::SetExpr::Select(select) = *q.body {
            if let Some(expr) = select.selection {
                return Ok(expr);
            }
        }
    }
    Err(SenkuError::Parse(format!(
        "could not parse expression '{fragment}'"
    )))
}

/// Parse a SELECT/query fragment.
pub fn parse_query(sql: &str) -> Result<Query> {
    match parse_statement(sql)? {
        Statement::Query(q) => Ok(*q),
        other => Err(SenkuError::Parse(format!(
            "expected a query, got {}",
            statement_kind(&other)
        ))),
    }
}

/// Lower-cased object name (last identifier).
pub fn object_name(name: &ObjectName) -> String {
    name.0
        .last()
        .and_then(|i| i.as_ident())
        .map(|i| i.value.to_ascii_lowercase())
        .unwrap_or_default()
}

/// Text of an identifier without quotes.
pub fn ident_name(ident: &Ident) -> String {
    ident.value.clone()
}

/// Render an expression for catalog display.
pub fn expr_text(expr: &Expr) -> String {
    expr.to_string()
}

/// Human-readable statement kind for messages.
pub fn statement_kind(stmt: &Statement) -> &'static str {
    match stmt {
        Statement::Query(_) => "SELECT",
        Statement::Insert(_) => "INSERT",
        Statement::Update(_) => "UPDATE",
        Statement::Delete(_) => "DELETE",
        Statement::CreateTable(_) => "CREATE TABLE",
        Statement::CreateView { .. } => "CREATE VIEW",
        Statement::CreateIndex(_) => "CREATE INDEX",
        Statement::AlterTable(_) => "ALTER TABLE",
        Statement::Drop { .. } => "DROP",
        Statement::StartTransaction { .. } => "BEGIN",
        Statement::Commit { .. } => "COMMIT",
        Statement::Rollback { .. } => "ROLLBACK",
        _ => "STATEMENT",
    }
}

fn length_of(len: &Option<CharacterLength>) -> Option<u32> {
    match len {
        Some(CharacterLength::IntegerLength { length, .. }) => Some(*length as u32),
        Some(CharacterLength::Max) => None,
        None => None,
    }
}

fn exact_info(info: &ExactNumberInfo) -> (u8, u8) {
    match info {
        ExactNumberInfo::None => (38, 0),
        ExactNumberInfo::Precision(p) => (*p as u8, 0),
        ExactNumberInfo::PrecisionAndScale(p, s) => (*p as u8, *s as u8),
    }
}

/// Convert a parser data type into the catalog type system, including Oracle
/// and MySQL aliases that arrive as `DataType::Custom`.
pub fn map_data_type(dt: &SqlDataType) -> DataType {
    match dt {
        SqlDataType::Int(_) | SqlDataType::Integer(_) | SqlDataType::Int4(_) => DataType::Int,
        SqlDataType::BigInt(_) | SqlDataType::Int8(_) => DataType::BigInt,
        SqlDataType::SmallInt(_) | SqlDataType::Int2(_) => DataType::SmallInt,
        SqlDataType::Decimal(info) | SqlDataType::Numeric(info) | SqlDataType::Dec(info) => {
            let (p, s) = exact_info(info);
            DataType::Decimal(p, s)
        }
        SqlDataType::Float(_)
        | SqlDataType::Real
        | SqlDataType::Double(_)
        | SqlDataType::DoublePrecision => DataType::Float,
        SqlDataType::Varchar(len) => DataType::Varchar(length_of(len)),
        SqlDataType::Char(len) => DataType::Char(length_of(len).unwrap_or(1)),
        SqlDataType::Text | SqlDataType::String(_) | SqlDataType::Clob(_) => DataType::Text,
        SqlDataType::Boolean | SqlDataType::Bool => DataType::Bool,
        SqlDataType::Date => DataType::Date,
        SqlDataType::Timestamp(_, _) | SqlDataType::Datetime(_) => DataType::Timestamp,
        SqlDataType::Blob(_) | SqlDataType::Binary(_) | SqlDataType::Varbinary(_) => DataType::Blob,
        SqlDataType::Custom(name, args) => {
            let base = object_name(name).to_ascii_uppercase();
            if args.is_empty() {
                DataType::parse(&base)
            } else {
                let rendered: Vec<String> = args.iter().map(|a| a.to_string()).collect();
                DataType::parse(&format!("{base}({})", rendered.join(",")))
            }
        }
        other => DataType::parse(&other.to_string()),
    }
}

/// Strip a trailing statement terminator.
pub fn trim_sql(sql: &str) -> &str {
    sql.trim().trim_end_matches(';').trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multiple_statements() {
        let stmts = parse_statements("SELECT 1; SELECT 2;").unwrap();
        assert_eq!(stmts.len(), 2);
    }

    #[test]
    fn maps_oracle_and_mysql_types() {
        let stmt = parse_statement(
            "CREATE TABLE t (a VARCHAR2(20), b NUMBER(8,2), c VARCHAR(5), d INT, e NUMBER)",
        )
        .unwrap();
        let Statement::CreateTable(ct) = stmt else {
            panic!("not create table");
        };
        let types: Vec<String> = ct
            .columns
            .iter()
            .map(|c| map_data_type(&c.data_type).to_string())
            .collect();
        assert_eq!(
            types,
            vec![
                "VARCHAR2(20)",
                "NUMBER(8,2)",
                "VARCHAR2(5)",
                "INT",
                "NUMBER(38,0)"
            ]
        );
    }

    #[test]
    fn understands_minus_and_except() {
        let a = parse_query("SELECT 1 MINUS SELECT 2").unwrap();
        let b = parse_query("SELECT 1 EXCEPT SELECT 2").unwrap();
        assert!(matches!(
            *a.body,
            sqlparser::ast::SetExpr::SetOperation { .. }
        ));
        assert!(matches!(
            *b.body,
            sqlparser::ast::SetExpr::SetOperation { .. }
        ));
    }

    #[test]
    fn parses_all_and_some() {
        let q = parse_query("SELECT * FROM t WHERE a > ALL (SELECT b FROM u)").unwrap();
        let Statement::Query(_) = Statement::Query(Box::new(q.clone())) else {
            unreachable!()
        };
        let sql = q.to_string();
        assert!(sql.contains("ALL"));
    }
}
