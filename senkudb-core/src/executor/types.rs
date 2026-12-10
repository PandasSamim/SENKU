//! Result sets, columns, scopes and query result types.

use crate::error::{Result, SenkuError};
use crate::value::Value;
use serde::{Deserialize, Serialize};

/// A projected column: display name plus optional table qualifier.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Column {
    pub name: String,
    pub qualifier: Option<String>,
}

impl Column {
    pub fn new(name: impl Into<String>) -> Self {
        Column {
            name: name.into(),
            qualifier: None,
        }
    }

    pub fn qualified(name: impl Into<String>, qualifier: impl Into<String>) -> Self {
        Column {
            name: name.into(),
            qualifier: Some(qualifier.into()),
        }
    }

    pub fn label(&self) -> String {
        self.name.clone()
    }
}

/// A materialized relation with named columns.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ResultSet {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Value>>,
}

impl ResultSet {
    pub fn new(columns: Vec<String>, rows: Vec<Vec<Value>>) -> Self {
        ResultSet {
            columns: columns.into_iter().map(Column::new).collect(),
            rows,
        }
    }

    pub fn with_columns(columns: Vec<Column>, rows: Vec<Vec<Value>>) -> Self {
        ResultSet { columns, rows }
    }

    pub fn empty(columns: Vec<Column>) -> Self {
        ResultSet {
            columns,
            rows: Vec::new(),
        }
    }

    pub fn labels(&self) -> Vec<String> {
        self.columns.iter().map(|c| c.label()).collect()
    }

    pub fn find_column(&self, name: &str) -> Result<usize> {
        let matches: Vec<usize> = self
            .columns
            .iter()
            .enumerate()
            .filter(|(_, c)| c.name.eq_ignore_ascii_case(name))
            .map(|(i, _)| i)
            .collect();
        match matches.len() {
            0 => Err(SenkuError::Sql(format!("unknown column '{name}'"))),
            1 => Ok(matches[0]),
            _ => Err(SenkuError::Sql(format!("ambiguous column '{name}'"))),
        }
    }

    pub fn find_qualified(&self, qualifier: &str, name: &str) -> Result<usize> {
        let matches: Vec<usize> = self
            .columns
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                c.name.eq_ignore_ascii_case(name)
                    && c.qualifier
                        .as_deref()
                        .map(|q| q.eq_ignore_ascii_case(qualifier))
                        .unwrap_or(false)
            })
            .map(|(i, _)| i)
            .collect();
        match matches.len() {
            0 => Err(SenkuError::Sql(format!(
                "unknown column '{qualifier}.{name}'"
            ))),
            1 => Ok(matches[0]),
            _ => Err(SenkuError::Sql(format!(
                "ambiguous column '{qualifier}.{name}'"
            ))),
        }
    }

    /// Remove duplicate rows, preserving first occurrence order.
    pub fn dedupe(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.rows.retain(|r| seen.insert(r.clone()));
    }

    pub fn cross(&self, other: &ResultSet) -> ResultSet {
        let mut columns = self.columns.clone();
        columns.extend(other.columns.clone());
        let mut rows = Vec::with_capacity(self.rows.len() * other.rows.len());
        for l in &self.rows {
            for r in &other.rows {
                let mut row = l.clone();
                row.extend(r.iter().cloned());
                rows.push(row);
            }
        }
        ResultSet::with_columns(columns, rows)
    }

    pub fn union(&self, other: &ResultSet, all: bool) -> Result<ResultSet> {
        if self.columns.len() != other.columns.len() {
            return Err(SenkuError::Sql(
                "set operation requires the same number of columns".into(),
            ));
        }
        let mut rows = self.rows.clone();
        rows.extend(other.rows.iter().cloned());
        let mut rs = ResultSet::with_columns(self.columns.clone(), rows);
        if !all {
            rs.dedupe();
        }
        Ok(rs)
    }

    pub fn difference(&self, other: &ResultSet) -> Result<ResultSet> {
        if self.columns.len() != other.columns.len() {
            return Err(SenkuError::Sql(
                "set operation requires the same number of columns".into(),
            ));
        }
        let other_set: std::collections::HashSet<&Vec<Value>> = other.rows.iter().collect();
        let rows: Vec<Vec<Value>> = self
            .rows
            .iter()
            .filter(|r| !other_set.contains(r))
            .cloned()
            .collect();
        Ok(ResultSet::with_columns(self.columns.clone(), rows))
    }

    pub fn intersect(&self, other: &ResultSet) -> Result<ResultSet> {
        if self.columns.len() != other.columns.len() {
            return Err(SenkuError::Sql(
                "set operation requires the same number of columns".into(),
            ));
        }
        let other_set: std::collections::HashSet<&Vec<Value>> = other.rows.iter().collect();
        let mut seen = std::collections::HashSet::new();
        let rows: Vec<Vec<Value>> = self
            .rows
            .iter()
            .filter(|r| other_set.contains(r) && seen.insert((*r).clone()))
            .cloned()
            .collect();
        Ok(ResultSet::with_columns(self.columns.clone(), rows))
    }
}

/// A row bound to column metadata for expression evaluation.
#[derive(Clone, Debug, Default)]
pub struct Scope {
    pub columns: Vec<Column>,
    pub values: Vec<Value>,
    pub outer: Option<Box<Scope>>,
}

impl Scope {
    pub fn new(columns: Vec<Column>, values: Vec<Value>) -> Self {
        Scope {
            columns,
            values,
            outer: None,
        }
    }

    pub fn with_outer(mut self, outer: Option<Scope>) -> Self {
        self.outer = outer.map(Box::new);
        self
    }

    pub fn for_row(rs: &ResultSet, row: &[Value], outer: Option<&Scope>) -> Self {
        Scope {
            columns: rs.columns.clone(),
            values: row.to_vec(),
            outer: outer.cloned().map(Box::new),
        }
    }

    /// Resolve an identifier (`col` or `table.col`), falling back to the
    /// outer scope for correlated subqueries.
    pub fn lookup(&self, parts: &[String]) -> Result<Value> {
        if parts.is_empty() {
            return Err(SenkuError::Sql("empty column reference".into()));
        }
        let name = &parts[parts.len() - 1];
        if parts.len() >= 2 {
            let qualifier = &parts[parts.len() - 2];
            for (c, v) in self.columns.iter().zip(self.values.iter()) {
                if c.name.eq_ignore_ascii_case(name)
                    && c.qualifier
                        .as_deref()
                        .map(|q| q.eq_ignore_ascii_case(qualifier))
                        .unwrap_or(false)
                {
                    return Ok(v.clone());
                }
            }
            if let Some(outer) = &self.outer {
                return outer.lookup(parts);
            }
            return Err(SenkuError::Sql(format!(
                "unknown column '{qualifier}.{name}'"
            )));
        }
        let mut found: Option<&Value> = None;
        for (c, v) in self.columns.iter().zip(self.values.iter()) {
            if c.name.eq_ignore_ascii_case(name) {
                if found.is_some() {
                    return Err(SenkuError::Sql(format!("ambiguous column '{name}'")));
                }
                found = Some(v);
            }
        }
        if let Some(v) = found {
            return Ok(v.clone());
        }
        if let Some(outer) = &self.outer {
            return outer.lookup(parts);
        }
        Err(SenkuError::Sql(format!("unknown column '{name}'")))
    }

    /// Qualified name of every column, e.g. `t.id`, for subquery binding.
    pub fn bindings(&self) -> Vec<(String, Value)> {
        self.columns
            .iter()
            .zip(self.values.iter())
            .map(|(c, v)| {
                let name = c
                    .qualifier
                    .as_ref()
                    .map(|q| format!("{}.{}", q, c.name))
                    .unwrap_or_else(|| c.name.clone());
                (name, v.clone())
            })
            .collect()
    }
}

/// Result of executing one statement.
#[derive(Clone, Debug)]
pub enum QueryResult {
    Rows {
        columns: Vec<String>,
        rows: Vec<Vec<Value>>,
        message: String,
    },
    Command {
        message: String,
        affected: usize,
    },
}

impl QueryResult {
    pub fn from_set(rs: ResultSet, message: impl Into<String>) -> Self {
        QueryResult::Rows {
            columns: rs.labels(),
            rows: rs.rows,
            message: message.into(),
        }
    }

    pub fn command(message: impl Into<String>, affected: usize) -> Self {
        QueryResult::Command {
            message: message.into(),
            affected,
        }
    }

    pub fn rows(&self) -> Option<(&[String], &[Vec<Value>])> {
        match self {
            QueryResult::Rows { columns, rows, .. } => Some((columns, rows)),
            _ => None,
        }
    }

    pub fn is_rows(&self) -> bool {
        matches!(self, QueryResult::Rows { .. })
    }

    pub fn message(&self) -> &str {
        match self {
            QueryResult::Rows { message, .. } | QueryResult::Command { message, .. } => message,
        }
    }
}
