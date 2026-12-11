//! Sequential (sorted) index: entries kept in key order for range scans.

use super::types::*;
use super::unordered::in_bounds;
use crate::error::{Result, SenkuError};
use crate::storage::Rid;
use crate::value::Value;
use std::ops::Bound;

/// Sorted index backed by a `Vec`; binary search for point and range access.
#[derive(Clone, Debug)]
pub struct SequentialIndex {
    pub meta: IndexMeta,
    pub entries: Vec<(Value, Rid)>,
}

impl SequentialIndex {
    pub fn new(meta: IndexMeta) -> Self {
        SequentialIndex {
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

    /// Insert keeping the array sorted. Duplicate keys are appended after
    /// existing equal keys, preserving page/slot order.
    pub fn insert(&mut self, key: Value, rid: Rid) -> Result<bool> {
        let pos = self.entries.partition_point(|(k, _)| *k < key);
        if self.meta.unique {
            if let Some((k, _)) = self.entries.get(pos) {
                if *k == key {
                    return Err(SenkuError::Constraint(format!(
                        "duplicate key {} for unique index {}",
                        key, self.meta.name
                    )));
                }
            }
        }
        let insert_at = self.entries[pos..]
            .iter()
            .position(|(k, _)| *k != key)
            .map(|off| pos + off)
            .unwrap_or(self.entries.len());
        self.entries.insert(insert_at, (key, rid));
        Ok(true)
    }

    pub fn delete(&mut self, key: &Value, rid: Rid) -> bool {
        if let Some(pos) = self.entries.iter().position(|(k, r)| k == key && *r == rid) {
            self.entries.remove(pos);
            true
        } else {
            false
        }
    }

    pub fn delete_rid(&mut self, rid: Rid) -> bool {
        if let Some(pos) = self.entries.iter().position(|(_, r)| *r == rid) {
            self.entries.remove(pos);
            true
        } else {
            false
        }
    }

    pub fn lookup(&self, key: &Value) -> Vec<Rid> {
        let start = self.entries.partition_point(|(k, _)| *k < *key);
        self.entries[start..]
            .iter()
            .take_while(|(k, _)| k == key)
            .map(|(_, r)| *r)
            .collect()
    }

    pub fn range(&self, lo: &Bound<Value>, hi: &Bound<Value>) -> Vec<(Value, Rid)> {
        self.entries
            .iter()
            .filter(|(k, _)| in_bounds(k, lo, hi))
            .cloned()
            .collect()
    }

    pub fn scan_all(&self) -> Vec<(Value, Rid)> {
        self.entries.clone()
    }

    pub fn inspect(&self) -> IndexDetails {
        let view = |entries: &[(Value, Rid)]| -> Vec<IndexEntryView> {
            entries
                .iter()
                .map(|(k, r)| IndexEntryView {
                    key: k.clone(),
                    rid: *r,
                })
                .collect()
        };
        let sample_len = self.entries.len().min(32);
        IndexDetails::Sequential {
            first_key: self.entries.first().map(|(k, _)| k.clone()),
            last_key: self.entries.last().map(|(k, _)| k.clone()),
            entries: view(&self.entries),
            sample: view(&self.entries[..sample_len]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maintains_sort_order_and_ranges() {
        let mut i = SequentialIndex::new(IndexMeta::new("s", IndexKind::Sequential));
        for (k, slot) in [(5, 0), (1, 1), (3, 2), (3, 3), (9, 4)] {
            i.insert(Value::Int(k), Rid::new(1, slot)).unwrap();
        }
        let keys: Vec<i64> = i.entries.iter().map(|(k, _)| k.as_i64().unwrap()).collect();
        assert_eq!(keys, vec![1, 3, 3, 5, 9]);
        assert_eq!(i.lookup(&Value::Int(3)).len(), 2);
        let r = i.range(
            &Bound::Included(Value::Int(3)),
            &Bound::Excluded(Value::Int(9)),
        );
        assert_eq!(r.len(), 3);
        assert_eq!(i.inspect_entries_count(), 5);
    }

    #[test]
    fn unique_rejects_existing() {
        let mut i = SequentialIndex::new(IndexMeta::new("u", IndexKind::Sequential).unique(true));
        i.insert(Value::Text("a".into()), Rid::new(1, 0)).unwrap();
        assert!(i.insert(Value::Text("a".into()), Rid::new(1, 1)).is_err());
    }

    impl SequentialIndex {
        fn inspect_entries_count(&self) -> usize {
            match self.inspect() {
                IndexDetails::Sequential { entries, .. } => entries.len(),
                _ => 0,
            }
        }
    }
}
