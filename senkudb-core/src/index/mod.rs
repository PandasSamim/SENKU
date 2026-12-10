//! Indexing engine.
//!
//! Four physical organisations are provided behind one [`Index`] façade:
//! unordered heap, sequential, hash, and multilevel B+tree.  Each index can be
//! primary or secondary and dense or sparse; the B+tree exposes a full
//! read-only tree inspection for visualisation.

pub mod btree;
pub mod hash;
pub mod sequential;
pub mod types;
pub mod unordered;

pub use btree::BTreeIndex;
pub use hash::HashIndex;
pub use sequential::SequentialIndex;
pub use types::{
    hash_value, BTreeInspection, BTreeNodeInspection, Density, IndexDetails, IndexEntryView,
    IndexInspection, IndexKind, IndexMeta, IndexMode,
};
pub use unordered::UnorderedHeapIndex;

use crate::error::Result;
use crate::storage::Rid;
use crate::value::Value;
use std::ops::Bound;

/// Unified index facade.
#[derive(Clone, Debug)]
pub enum Index {
    Unordered(UnorderedHeapIndex),
    Sequential(SequentialIndex),
    Hash(HashIndex),
    BTree(BTreeIndex),
}

impl Index {
    /// Build an index from metadata.
    pub fn create(meta: IndexMeta, btree_order: usize) -> Result<Self> {
        let idx = match meta.kind {
            IndexKind::Heap => Index::Unordered(UnorderedHeapIndex::new(meta)),
            IndexKind::Sequential => Index::Sequential(SequentialIndex::new(meta)),
            IndexKind::Hash => Index::Hash(HashIndex::new(meta)),
            IndexKind::BTree => Index::BTree(BTreeIndex::new(meta, btree_order)),
        };
        Ok(idx)
    }

    pub fn meta(&self) -> &IndexMeta {
        match self {
            Index::Unordered(i) => &i.meta,
            Index::Sequential(i) => &i.meta,
            Index::Hash(i) => &i.meta,
            Index::BTree(i) => &i.meta,
        }
    }

    pub fn name(&self) -> &str {
        &self.meta().name
    }

    pub fn len(&self) -> usize {
        match self {
            Index::Unordered(i) => i.len(),
            Index::Sequential(i) => i.len(),
            Index::Hash(i) => i.len(),
            Index::BTree(i) => i.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Insert a key/RID pair. Sparse indexes keep only the first entry per
    /// storage page. Returns `false` when the entry was intentionally skipped.
    pub fn insert(&mut self, key: Value, rid: Rid) -> Result<bool> {
        if self.meta().density == Density::Sparse
            && self
                .scan_all()
                .iter()
                .any(|(_, r)| r.page_id == rid.page_id)
        {
            return Ok(false);
        }
        match self {
            Index::Unordered(i) => i.insert(key, rid),
            Index::Sequential(i) => i.insert(key, rid),
            Index::Hash(i) => i.insert(key, rid),
            Index::BTree(i) => i.insert(key, rid),
        }
    }

    pub fn delete(&mut self, key: &Value, rid: Rid) -> bool {
        if self.meta().density == Density::Sparse {
            let anchor = self
                .scan_all()
                .into_iter()
                .find(|(_, r)| r.page_id == rid.page_id);
            if let Some((k, r)) = anchor {
                return self.delete_inner(&k, r);
            }
        }
        self.delete_inner(key, rid)
    }

    fn delete_inner(&mut self, key: &Value, rid: Rid) -> bool {
        match self {
            Index::Unordered(i) => i.delete(key, rid),
            Index::Sequential(i) => i.delete(key, rid),
            Index::Hash(i) => i.delete(key, rid),
            Index::BTree(i) => i.delete(key, rid),
        }
    }

    pub fn delete_rid(&mut self, rid: Rid) -> bool {
        match self {
            Index::Unordered(i) => i.delete_rid(rid),
            Index::Sequential(i) => i.delete_rid(rid),
            Index::Hash(i) => i.delete_rid(rid),
            Index::BTree(i) => i.delete_rid(rid),
        }
    }

    pub fn lookup(&self, key: &Value) -> Vec<Rid> {
        match self {
            Index::Unordered(i) => i.lookup(key),
            Index::Sequential(i) => i.lookup(key),
            Index::Hash(i) => i.lookup(key),
            Index::BTree(i) => i.lookup(key),
        }
    }

    pub fn range(&self, lo: &Bound<Value>, hi: &Bound<Value>) -> Vec<(Value, Rid)> {
        match self {
            Index::Unordered(i) => i.range(lo, hi),
            Index::Sequential(i) => i.range(lo, hi),
            Index::Hash(i) => i.range(lo, hi),
            Index::BTree(i) => i.range(lo, hi),
        }
    }

    pub fn scan_all(&self) -> Vec<(Value, Rid)> {
        match self {
            Index::Unordered(i) => i.scan_all(),
            Index::Sequential(i) => i.scan_all(),
            Index::Hash(i) => i.scan_all(),
            Index::BTree(i) => i.scan_all(),
        }
    }

    /// First page reached by an equality lookup (sparse index helper).
    pub fn locate_page(&self, key: &Value) -> Option<u32> {
        self.lookup(key).first().map(|r| r.page_id)
    }

    /// B+tree read-only tree inspection; `None` for other organisations.
    pub fn inspect_tree(&self) -> Option<BTreeInspection> {
        match self {
            Index::BTree(i) => Some(i.inspect_tree()),
            _ => None,
        }
    }

    pub fn height(&self) -> Option<u32> {
        match self {
            Index::BTree(i) => Some(i.height()),
            _ => None,
        }
    }

    /// Build a read-only inspection payload.
    pub fn inspect(&self) -> IndexInspection {
        let meta = self.meta();
        let details = match self {
            Index::Unordered(i) => i.inspect(),
            Index::Sequential(i) => i.inspect(),
            Index::Hash(i) => i.inspect(),
            Index::BTree(i) => i.inspect(),
        };
        IndexInspection {
            name: meta.name.clone(),
            table: meta.table.clone(),
            columns: meta.columns.clone(),
            kind: meta.kind.label().into(),
            mode: meta.mode.label().into(),
            density: meta.density.label().into(),
            unique: meta.unique,
            entries: self.len(),
            page_layout: None,
            details,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(kind: IndexKind) -> IndexMeta {
        IndexMeta::new("ix", kind)
            .on_table("t")
            .on_columns(["col"])
            .secondary()
    }

    #[test]
    fn every_organisation_roundtrips_entries() {
        for kind in [
            IndexKind::Heap,
            IndexKind::Sequential,
            IndexKind::Hash,
            IndexKind::BTree,
        ] {
            let mut idx = Index::create(meta(kind), 6).unwrap();
            for n in 0..60 {
                idx.insert(Value::Int(n), Rid::new(1, n as u16)).unwrap();
            }
            assert_eq!(idx.len(), 60, "{kind:?}");
            for n in [0, 17, 59] {
                assert_eq!(idx.lookup(&Value::Int(n)).len(), 1, "{kind:?}");
            }
            let r = idx.range(
                &Bound::Included(Value::Int(10)),
                &Bound::Included(Value::Int(19)),
            );
            assert_eq!(r.len(), 10, "{kind:?}");
            let insp = idx.inspect();
            assert_eq!(insp.kind, kind.label());
            assert!(insp.entries >= 60);
            assert!(idx.delete(&Value::Int(10), Rid::new(1, 10)));
            assert!(idx.lookup(&Value::Int(10)).is_empty());
        }
    }

    #[test]
    fn sparse_index_keeps_one_entry_per_page() {
        let mut idx = Index::create(
            IndexMeta::new("sp", IndexKind::BTree).sparse().secondary(),
            5,
        )
        .unwrap();
        for slot in 0..10 {
            idx.insert(Value::Int(slot as i64), Rid::new(1, slot))
                .unwrap();
            idx.insert(Value::Int(100 + slot as i64), Rid::new(2, slot))
                .unwrap();
        }
        assert_eq!(idx.len(), 2);
        assert_eq!(idx.locate_page(&Value::Int(0)), Some(1));
        assert_eq!(idx.locate_page(&Value::Int(100)), Some(2));
    }

    #[test]
    fn btree_inspection_is_exposed_on_facade() {
        let mut idx = Index::create(IndexMeta::new("pk", IndexKind::BTree).primary(), 4).unwrap();
        for n in 0..100 {
            idx.insert(Value::Int(n), Rid::new(1, n as u16)).unwrap();
        }
        let tree = idx.inspect_tree().unwrap();
        assert!(tree.height >= 3);
        assert_eq!(tree.leaf_count > 1, true);
        assert_eq!(
            tree.nodes.iter().filter(|n| n.is_leaf).count(),
            tree.leaf_count
        );
    }
}
