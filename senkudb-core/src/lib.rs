//! SenkuDB core engine.
//!
//! Layered architecture:
//! * [`storage`] – 4 KiB slotted pages, heap files, and the write-ahead log.
//! * [`index`] – heap/sequential/hash/B+tree indexes.
//! * [`catalog`] – three-layer catalog (physical, logical, users/views).
//! * [`sql`] / [`executor`] – parsing and relational execution.
//! * [`theory`] – normalization theory.

pub mod error;
pub mod value;

pub mod catalog;
pub mod executor;
pub mod index;
pub mod sql;
pub mod storage;
pub mod theory;

pub use error::{Result, SenkuError};
pub use value::Value;
