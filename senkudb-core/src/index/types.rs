//! Shared index metadata and inspection DTOs.

use crate::storage::page::{PageInspection, PAGE_SIZE};
use crate::storage::Rid;
use crate::value::Value;
use serde::{Deserialize, Serialize};

/// Physical index organisation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IndexKind {
    Heap,
    Sequential,
    Hash,
    BTree,
}

impl IndexKind {
    pub fn label(self) -> &'static str {
        match self {
            IndexKind::Heap => "heap",
            IndexKind::Sequential => "sequential",
            IndexKind::Hash => "hash",
            IndexKind::BTree => "btree",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "heap" | "unordered" | "unordered_heap" => Some(IndexKind::Heap),
            "sequential" | "sorted" => Some(IndexKind::Sequential),
            "hash" => Some(IndexKind::Hash),
            "btree" | "b+tree" | "b_tree" => Some(IndexKind::BTree),
            _ => None,
        }
    }
}

/// Index role: primary key lookup or secondary access path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IndexMode {
    Primary,
    Secondary,
}

impl IndexMode {
    pub fn label(self) -> &'static str {
        match self {
            IndexMode::Primary => "primary",
            IndexMode::Secondary => "secondary",
        }
    }
}

/// Dense indexes carry one entry per record; sparse indexes carry one entry
/// per storage block (page) and point at the block anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Density {
    Dense,
    Sparse,
}

impl Density {
    pub fn label(self) -> &'static str {
        match self {
            Density::Dense => "dense",
            Density::Sparse => "sparse",
        }
    }
}

/// Metadata shared by all index implementations.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IndexMeta {
    pub name: String,
    pub table: String,
    pub columns: Vec<String>,
    pub kind: IndexKind,
    pub mode: IndexMode,
    pub density: Density,
    pub unique: bool,
}

impl IndexMeta {
    pub fn new(name: impl Into<String>, kind: IndexKind) -> Self {
        IndexMeta {
            name: name.into(),
            table: String::new(),
            columns: Vec::new(),
            kind,
            mode: IndexMode::Secondary,
            density: Density::Dense,
            unique: false,
        }
    }

    pub fn primary(mut self) -> Self {
        self.mode = IndexMode::Primary;
        self.unique = true;
        self
    }

    pub fn secondary(mut self) -> Self {
        self.mode = IndexMode::Secondary;
        self
    }

    pub fn sparse(mut self) -> Self {
        self.density = Density::Sparse;
        self
    }

    pub fn dense(mut self) -> Self {
        self.density = Density::Dense;
        self
    }

    pub fn unique(mut self, unique: bool) -> Self {
        self.unique = unique;
        self
    }

    pub fn on_table(mut self, table: impl Into<String>) -> Self {
        self.table = table.into();
        self
    }

    pub fn on_columns(mut self, cols: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.columns = cols.into_iter().map(Into::into).collect();
        self
    }
}

/// A single (key, RID) index entry rendered for inspection.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IndexEntryView {
    pub key: Value,
    pub rid: Rid,
}

/// B+tree node rendered for read-only inspection / GUI visualisation.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BTreeNodeInspection {
    /// Stable node id (also used as the hypothetical on-disk page id).
    pub node_id: u32,
    pub level: u32,
    pub is_leaf: bool,
    pub keys: Vec<Value>,
    pub children: Vec<u32>,
    pub entry_counts: Vec<usize>,
    pub next_leaf: Option<u32>,
    pub serialized_bytes: usize,
    pub capacity_bytes: usize,
    pub free_bytes: usize,
    pub occupancy_pct: f64,
}

/// Full B+tree inspection payload.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BTreeInspection {
    pub order: usize,
    pub height: u32,
    pub root_page: u32,
    pub node_count: usize,
    pub leaf_count: usize,
    pub max_levels: u32,
    pub nodes: Vec<BTreeNodeInspection>,
    pub levels: Vec<Vec<u32>>,
}

/// Index-specific inspection details.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum IndexDetails {
    Heap {
        entries: Vec<IndexEntryView>,
        unordered: bool,
    },
    Sequential {
        first_key: Option<Value>,
        last_key: Option<Value>,
        entries: Vec<IndexEntryView>,
        sample: Vec<IndexEntryView>,
    },
    Hash {
        buckets: usize,
        empty_buckets: usize,
        max_bucket_len: usize,
        load_factor: f64,
        bucket_sizes: Vec<usize>,
        sample: Vec<IndexEntryView>,
    },
    BTree(BTreeInspection),
}

/// Unified, read-only index description.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IndexInspection {
    pub name: String,
    pub table: String,
    pub columns: Vec<String>,
    pub kind: String,
    pub mode: String,
    pub density: String,
    pub unique: bool,
    pub entries: usize,
    pub page_layout: Option<PageInspection>,
    pub details: IndexDetails,
}

/// Synthetic page capacity used when reasoning about B+tree nodes.
pub const BTREE_NODE_CAPACITY: usize = PAGE_SIZE - crate::storage::page::HEADER_SIZE;

/// Compute a stable hash of a SQL value.
pub fn hash_value(value: &Value) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

/// Byte footprint of a serialized tree node.
pub fn node_bytes<T: Serialize>(node: &T) -> usize {
    bincode::serialize(node).map(|b| b.len()).unwrap_or(0)
}
