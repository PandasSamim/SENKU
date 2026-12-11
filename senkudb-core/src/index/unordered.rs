//! Unordered (heap) index: a flat entry list used for exhaustive scans.

use super::types::*;
use crate::error::{Result, SenkuError};
use crate::storage::Rid;
use crate::value::Value;
use std::ops::Bound;

/// Unordered index. Lookups scan the entry list; inserts are O(1).
#[derive(Clone, Debug)]
pub struct UnorderedHeapIndex {
    pub meta: IndexMeta,
    pub entries: Vec<(Value, Rid)>,
}

impl UnorderedHeapIndex {
    pub fn new(meta: IndexMeta) -> Self {
        UnorderedHeapIndex {
            meta,
            entries: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn insert(&mut self, key: Value, rid: Rid) -> Result<bool> {
        if self.meta.unique && self.entries.iter().any(|(k, _)| *k == key) {
            return Err(SenkuError::Constraint(format!(
                "duplicate key {} for primary/unique index {}",
                key, self.meta.name
            )));
        }
        self.entries.push((key, rid));
        Ok(true)
    }

    pub fn delete(&mut self, key: &Value, rid: Rid) -> bool {
        if let Some(pos) = self.entries.iter().position(|(k, r)| k == key && *r == rid) {
            self.entries.swap_remove(pos);
            true
        } else {
            false
        }
    }

    pub fn delete_rid(&mut self, rid: Rid) -> bool {
        if let Some(pos) = self.entries.iter().position(|(_, r)| *r == rid) {
            self.entries.swap_remove(pos);
            true
        } else {
            false
        }
    }

    pub fn lookup(&self, key: &Value) -> Vec<Rid> {
        self.entries
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, r)| *r)
            .collect()
    }

    pub fn range(&self, lo: &Bound<Value>, hi: &Bound<Value>) -> Vec<(Value, Rid)> {
        let mut out: Vec<(Value, Rid)> = self
            .entries
            .iter()
            .filter(|(k, _)| in_bounds(k, lo, hi))
            .cloned()
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    pub fn scan_all(&self) -> Vec<(Value, Rid)> {
        self.entries.clone()
    }

    pub fn inspect(&self) -> IndexDetails {
        IndexDetails::Heap {
            entries: self
                .entries
                .iter()
                .map(|(k, r)| IndexEntryView {
                    key: k.clone(),
                    rid: *r,
                })
                .collect(),
            unordered: true,
        }
    }
}

/// Bound check helper shared by all index types.
pub fn in_bounds(key: &Value, lo: &Bound<Value>, hi: &Bound<Value>) -> bool {
    let lower_ok = match lo {
        Bound::Included(v) => key >= v,
        Bound::Excluded(v) => key > v,
        Bound::Unbounded => true,
    };
    if !lower_ok {
        return false;
    }
    match hi {
        Bound::Included(v) => key <= v,
        Bound::Excluded(v) => key < v,
        Bound::Unbounded => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idx() -> UnorderedHeapIndex {
        UnorderedHeapIndex::new(IndexMeta::new("h", IndexKind::Heap).on_table("t"))
    }

    #[test]
    fn lookup_range_and_delete() {
        let mut i = idx();
        i.insert(Value::Int(2), Rid::new(1, 0)).unwrap();
        i.insert(Value::Int(1), Rid::new(1, 1)).unwrap();
        i.insert(Value::Int(2), Rid::new(2, 0)).unwrap();
        assert_eq!(i.lookup(&Value::Int(2)).len(), 2);
        assert_eq!(i.len(), 3);
        let r = i.range(
            &Bound::Included(Value::Int(1)),
            &Bound::Excluded(Value::Int(2)),
        );
        assert_eq!(r.len(), 1);
        assert!(i.delete(&Value::Int(1), Rid::new(1, 1)));
        assert!(i.lookup(&Value::Int(1)).is_empty());
        assert!(i.delete_rid(Rid::new(2, 0)));
        assert_eq!(i.len(), 1);
    }

    #[test]
    fn unique_rejects_duplicates() {
        let mut i = UnorderedHeapIndex::new(IndexMeta::new("pk", IndexKind::Heap).primary());
        i.insert(Value::Int(1), Rid::new(1, 0)).unwrap();
        assert!(i.insert(Value::Int(1), Rid::new(1, 1)).is_err());
    }
}
