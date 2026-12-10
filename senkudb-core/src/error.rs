//! Unified error type for every SenkuDB layer.

use thiserror::Error;

/// Result alias used across the engine.
pub type Result<T> = std::result::Result<T, SenkuError>;

/// Errors surfaced by storage, catalog, SQL parsing and execution.
#[derive(Debug, Error)]
pub enum SenkuError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("corrupt page/file: {0}")]
    Corrupt(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("constraint violation: {0}")]
    Constraint(String),

    #[error("authentication/permission denied: {0}")]
    Auth(String),

    #[error("SQL error: {0}")]
    Sql(String),

    #[error("parse error: {0}")]
    Parse(String),

    #[error("transaction error: {0}")]
    Txn(String),

    #[error("index error: {0}")]
    Index(String),

    #[error("internal error: {0}")]
    Internal(String),
}

impl From<bincode::Error> for SenkuError {
    fn from(e: bincode::Error) -> Self {
        SenkuError::Internal(format!("serialization: {e}"))
    }
}

impl From<serde_json::Error> for SenkuError {
    fn from(e: serde_json::Error) -> Self {
        SenkuError::Internal(format!("json: {e}"))
    }
}

impl From<sqlparser::parser::ParserError> for SenkuError {
    fn from(e: sqlparser::parser::ParserError) -> Self {
        SenkuError::Parse(e.to_string())
    }
}

impl From<std::string::FromUtf8Error> for SenkuError {
    fn from(e: std::string::FromUtf8Error) -> Self {
        SenkuError::Internal(format!("utf-8: {e}"))
    }
}
