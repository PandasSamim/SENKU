//! Logical schema objects: tables, columns, constraints, views, indexes.

use crate::error::{Result, SenkuError};
use crate::value::Value;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

/// SQL data types supported by SenkuDB, including Oracle and MySQL aliases.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DataType {
    Int,
    BigInt,
    SmallInt,
    Float,
    Decimal(u8, u8),
    Varchar(Option<u32>),
    Char(u32),
    Text,
    Bool,
    Date,
    Timestamp,
    Blob,
    Unknown(String),
}

impl DataType {
    /// Parse Oracle-style (`VARCHAR2`, `NUMBER`) and MySQL-style (`VARCHAR`,
    /// `INT`) spellings.
    pub fn parse(raw: &str) -> Self {
        let s = raw.trim().to_ascii_uppercase();
        let (base, args) = match s.find('(') {
            Some(i) => {
                let base = s[..i].trim().to_string();
                let args = s[i + 1..].trim_end_matches(')').to_string();
                (base, Some(args))
            }
            None => (s, None),
        };
        let nums: Vec<u32> = args
            .as_deref()
            .map(|a| a.split(',').filter_map(|x| x.trim().parse().ok()).collect())
            .unwrap_or_default();
        match base.as_str() {
            "INT" | "INTEGER" | "INT4" | "PLS_INTEGER" | "BINARY_INTEGER" => DataType::Int,
            "BIGINT" | "INT8" => DataType::BigInt,
            "SMALLINT" | "INT2" => DataType::SmallInt,
            "NUMBER" | "NUMERIC" | "DECIMAL" | "DEC" => {
                if base == "NUMBER" && nums.is_empty() {
                    DataType::Decimal(38, 0)
                } else {
                    DataType::Decimal(
                        nums.first().copied().unwrap_or(38) as u8,
                        nums.get(1).copied().unwrap_or(0) as u8,
                    )
                }
            }
            "FLOAT" | "REAL" | "DOUBLE" | "DOUBLE PRECISION" | "BINARY_FLOAT" | "BINARY_DOUBLE" => {
                DataType::Float
            }
            "VARCHAR" | "VARCHAR2" | "NVARCHAR" | "NVARCHAR2" | "CHARACTER VARYING" => {
                DataType::Varchar(nums.first().copied())
            }
            "CHAR" | "NCHAR" => DataType::Char(nums.first().copied().unwrap_or(1)),
            "TEXT" | "CLOB" | "LONGTEXT" | "MEDIUMTEXT" | "TINYTEXT" | "NCLOB" => DataType::Text,
            "BOOL" | "BOOLEAN" => DataType::Bool,
            "DATE" => DataType::Date,
            "TIMESTAMP" | "DATETIME" | "TIMESTAMPTZ" => DataType::Timestamp,
            "BLOB" | "BINARY" | "VARBINARY" | "RAW" | "BYTEA" => DataType::Blob,
            other => DataType::Unknown(other.to_string()),
        }
    }

    pub fn is_integer(&self) -> bool {
        matches!(self, DataType::Int | DataType::BigInt | DataType::SmallInt)
    }

    pub fn is_numeric(&self) -> bool {
        matches!(
            self,
            DataType::Int
                | DataType::BigInt
                | DataType::SmallInt
                | DataType::Float
                | DataType::Decimal(_, _)
        )
    }

    pub fn is_text(&self) -> bool {
        matches!(
            self,
            DataType::Varchar(_) | DataType::Char(_) | DataType::Text
        )
    }

    /// Coerce and validate a value against this column type.
    pub fn coerce(&self, value: Value) -> Result<Value> {
        if value.is_null() {
            return Ok(value);
        }
        match self {
            DataType::Int | DataType::BigInt | DataType::SmallInt => {
                match &value {
                    Value::Int(_) => Ok(value.clone()),
                    Value::Float(f) if f.fract() == 0.0 => Ok(Value::Int(*f as i64)),
                    Value::Bool(b) => Ok(Value::Int(if *b { 1 } else { 0 })),
                    Value::Text(s) => s.trim().parse::<i64>().map(Value::Int).map_err(|_| {
                        SenkuError::Constraint(format!("'{s}' is not a valid integer"))
                    }),
                    Value::Float(f) => Err(SenkuError::Constraint(format!(
                        "{f} has a fractional part and cannot be stored as INTEGER"
                    ))),
                    _ => Err(SenkuError::Constraint(format!(
                        "cannot store {value} as INTEGER"
                    ))),
                }
            }
            DataType::Float => value
                .as_f64()
                .map(Value::Float)
                .ok_or_else(|| SenkuError::Constraint(format!("cannot store {value} as FLOAT"))),
            DataType::Decimal(_, scale) => {
                if match &value {
                    Value::Int(_) => true,
                    Value::Float(f) => {
                        let factor = 10f64.powi(*scale as i32);
                        (f * factor).round() / factor == *f
                    }
                    _ => false,
                } {
                    Ok(value)
                } else {
                    value.as_f64().map(Value::Float).ok_or_else(|| {
                        SenkuError::Constraint(format!("cannot store {value} as NUMBER"))
                    })
                }
            }
            DataType::Varchar(max) => {
                let text = match value {
                    Value::Text(s) => s,
                    other => other.to_string(),
                };
                if let Some(limit) = max {
                    if text.chars().count() > *limit as usize {
                        return Err(SenkuError::Constraint(format!(
                            "value too long for VARCHAR({limit})"
                        )));
                    }
                }
                Ok(Value::Text(text))
            }
            DataType::Char(limit) => {
                let text = match value {
                    Value::Text(s) => s,
                    other => other.to_string(),
                };
                if text.chars().count() > *limit as usize {
                    return Err(SenkuError::Constraint(format!(
                        "value too long for CHAR({limit})"
                    )));
                }
                Ok(Value::Text(text))
            }
            DataType::Text => Ok(Value::Text(match value {
                Value::Text(s) => s,
                other => other.to_string(),
            })),
            DataType::Bool => match value {
                Value::Bool(_) => Ok(value),
                Value::Int(i) => Ok(Value::Bool(i != 0)),
                Value::Text(s) => match s.to_ascii_lowercase().as_str() {
                    "true" | "t" | "yes" | "1" => Ok(Value::Bool(true)),
                    "false" | "f" | "no" | "0" => Ok(Value::Bool(false)),
                    _ => Err(SenkuError::Constraint(format!(
                        "'{s}' is not a valid BOOLEAN"
                    ))),
                },
                other => Err(SenkuError::Constraint(format!(
                    "cannot store {other} as BOOLEAN"
                ))),
            },
            DataType::Date | DataType::Timestamp => Ok(Value::Text(match value {
                Value::Text(s) => s,
                other => other.to_string(),
            })),
            DataType::Blob => Ok(Value::Text(match value {
                Value::Text(s) => s,
                other => other.to_string(),
            })),
            DataType::Unknown(t) => Err(SenkuError::Constraint(format!("unknown data type {t}"))),
        }
    }
}

impl std::fmt::Display for DataType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DataType::Int => write!(f, "INT"),
            DataType::BigInt => write!(f, "BIGINT"),
            DataType::SmallInt => write!(f, "SMALLINT"),
            DataType::Float => write!(f, "FLOAT"),
            DataType::Decimal(p, s) => write!(f, "NUMBER({p},{s})"),
            DataType::Varchar(None) => write!(f, "VARCHAR2"),
            DataType::Varchar(Some(n)) => write!(f, "VARCHAR2({n})"),
            DataType::Char(n) => write!(f, "CHAR({n})"),
            DataType::Text => write!(f, "TEXT"),
            DataType::Bool => write!(f, "BOOLEAN"),
            DataType::Date => write!(f, "DATE"),
            DataType::Timestamp => write!(f, "TIMESTAMP"),
            DataType::Blob => write!(f, "BLOB"),
            DataType::Unknown(t) => write!(f, "{t}"),
        }
    }
}

/// Column definition in the logical layer.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ColumnDef {
    pub name: String,
    pub data_type: DataType,
    pub nullable: bool,
    pub default: Option<String>,
    pub ordinal: usize,
}

impl ColumnDef {
    pub fn new(name: impl Into<String>, data_type: DataType, ordinal: usize) -> Self {
        ColumnDef {
            name: name.into(),
            data_type,
            nullable: true,
            default: None,
            ordinal,
        }
    }
}

/// Kind of a table in the logical layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TableType {
    Table,
    /// Subclass in an ISA hierarchy (PK doubles as FK to the parent).
    Child,
    /// Weak entity (PK contains the owner's key plus a partial key).
    Weak,
}

impl TableType {
    pub fn label(self) -> &'static str {
        match self {
            TableType::Table => "TABLE",
            TableType::Child => "ISA_CHILD",
            TableType::Weak => "WEAK_ENTITY",
        }
    }
}

/// A base or derived table.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TableSchema {
    pub name: String,
    pub owner: String,
    pub columns: Vec<ColumnDef>,
    pub first_page: u32,
    pub table_type: TableType,
    pub parent: Option<String>,
    pub created_at: String,
}

impl TableSchema {
    pub fn column(&self, name: &str) -> Option<&ColumnDef> {
        self.columns
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name))
    }

    pub fn column_index(&self, name: &str) -> Option<usize> {
        self.columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(name))
    }

    pub fn column_names(&self) -> Vec<String> {
        self.columns.iter().map(|c| c.name.clone()).collect()
    }
}

/// Constraint kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConstraintKind {
    PrimaryKey,
    ForeignKey,
    Unique,
    NotNull,
    Check,
}

impl ConstraintKind {
    pub fn label(self) -> &'static str {
        match self {
            ConstraintKind::PrimaryKey => "PRIMARY KEY",
            ConstraintKind::ForeignKey => "FOREIGN KEY",
            ConstraintKind::Unique => "UNIQUE",
            ConstraintKind::NotNull => "NOT NULL",
            ConstraintKind::Check => "CHECK",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            ConstraintKind::PrimaryKey => "PK",
            ConstraintKind::ForeignKey => "FK",
            ConstraintKind::Unique => "UNIQUE",
            ConstraintKind::NotNull => "NOT NULL",
            ConstraintKind::Check => "CHECK",
        }
    }
}

/// Referential action for `ON DELETE` / `ON UPDATE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReferentialAction {
    NoAction,
    Restrict,
    Cascade,
    SetNull,
    SetDefault,
}

impl ReferentialAction {
    pub fn label(self) -> &'static str {
        match self {
            ReferentialAction::NoAction => "NO ACTION",
            ReferentialAction::Restrict => "RESTRICT",
            ReferentialAction::Cascade => "CASCADE",
            ReferentialAction::SetNull => "SET NULL",
            ReferentialAction::SetDefault => "SET DEFAULT",
        }
    }
}

/// One catalog constraint.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConstraintDef {
    pub name: String,
    pub table: String,
    pub kind: ConstraintKind,
    pub columns: Vec<String>,
    pub ref_table: Option<String>,
    pub ref_columns: Vec<String>,
    pub on_delete: ReferentialAction,
    pub on_update: ReferentialAction,
    pub check_expr: Option<String>,
}

impl ConstraintDef {
    pub fn new(table: impl Into<String>, kind: ConstraintKind, columns: Vec<String>) -> Self {
        let table = table.into();
        let name = format!(
            "{}_{}_{}",
            table,
            kind.short().to_ascii_lowercase().replace(' ', "_"),
            columns.join("_")
        );
        ConstraintDef {
            name,
            table,
            kind,
            columns,
            ref_table: None,
            ref_columns: Vec::new(),
            on_delete: ReferentialAction::NoAction,
            on_update: ReferentialAction::NoAction,
            check_expr: None,
        }
    }

    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    pub fn references(
        mut self,
        table: impl Into<String>,
        columns: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.ref_table = Some(table.into());
        self.ref_columns = columns.into_iter().map(Into::into).collect();
        self
    }

    pub fn on_delete(mut self, action: ReferentialAction) -> Self {
        self.on_delete = action;
        self
    }

    pub fn on_update(mut self, action: ReferentialAction) -> Self {
        self.on_update = action;
        self
    }

    pub fn check(mut self, expr: impl Into<String>) -> Self {
        self.check_expr = Some(expr.into());
        self
    }
}

/// Index definition stored in the logical catalog.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IndexDefinition {
    pub name: String,
    pub table: String,
    pub columns: Vec<String>,
    pub kind: crate::index::IndexKind,
    pub mode: crate::index::IndexMode,
    pub density: crate::index::Density,
    pub unique: bool,
    pub btree_order: usize,
    pub owner: String,
}

impl IndexDefinition {
    pub fn to_meta(&self) -> crate::index::IndexMeta {
        crate::index::IndexMeta {
            name: self.name.clone(),
            table: self.table.clone(),
            columns: self.columns.clone(),
            kind: self.kind,
            mode: self.mode,
            density: self.density,
            unique: self.unique,
        }
    }
}

/// A stored view: its defining SQL is re-planned on every reference so it
/// survives independent `ALTER TABLE` operations.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ViewDef {
    pub name: String,
    pub owner: String,
    pub sql: String,
    pub columns: Vec<String>,
    pub created_at: String,
}

/// Physical-layer mapping for one table.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PhysicalEntry {
    pub table: String,
    pub heap_page: u32,
    pub row_count: u64,
}

/// Current wall-clock time as epoch seconds (kept dependency-free).
pub fn now_string() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "0".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_oracle_and_mysql_types() {
        assert_eq!(
            DataType::parse("VARCHAR2(120)"),
            DataType::Varchar(Some(120))
        );
        assert_eq!(DataType::parse("NUMBER(10,2)"), DataType::Decimal(10, 2));
        assert_eq!(DataType::parse("NUMBER"), DataType::Decimal(38, 0));
        assert_eq!(DataType::parse("VARCHAR(64)"), DataType::Varchar(Some(64)));
        assert_eq!(DataType::parse("INT"), DataType::Int);
        assert!(DataType::parse("INT").is_numeric());
        assert!(matches!(DataType::parse("WHATEVER"), DataType::Unknown(_)));
    }

    #[test]
    fn coercion_enforces_lengths_and_numbers() {
        assert_eq!(
            DataType::Int.coerce(Value::Text("42".into())).unwrap(),
            Value::Int(42)
        );
        assert!(DataType::Int.coerce(Value::Text("x".into())).is_err());
        assert!(DataType::Varchar(Some(3))
            .coerce(Value::Text("abcd".into()))
            .is_err());
        assert_eq!(
            DataType::Varchar(Some(10)).coerce(Value::Int(7)).unwrap(),
            Value::Text("7".into())
        );
    }
}
