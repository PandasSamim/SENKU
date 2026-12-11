//! Hash index: bucket-array with separate chaining and automatic rehashing.

use super::types::*;
use super::unordered::in_bounds;
use crate::error::{Result, SenkuError};
use crate::storage::Rid;
use crate::value::Value;
use std::ops::Bound;

/// Hash index with power-of-two bucket count and chained collision lists.
#[derive(Clone, Debug)]
pub struct HashIndex {
    pub meta: IndexMeta,
    buckets: Vec<Vec<(Value, Rid)>>,
    len: usize,
}

impl HashIndex {
    pub fn new(meta: IndexMeta) -> Self {
        HashIndex {
            meta,
            buckets: vec![Vec::new(); 8],
            len: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn bucket_for(&self, key: &Value) -> usize {
        (hash_value(key) as usize) & (self.buckets.len() - 1)
    }

    fn rehash(&mut self, new_size: usize) {
        let old = std::mem::replace(&mut self.buckets, vec![Vec::new(); new_size]);
        self.len = 0;
        for bucket in old {
            for (k, r) in bucket {
                let idx = self.bucket_for(&k);
                self.buckets[idx].push((k, r));
                self.len += 1;
            }
        }
    }

    pub fn insert(&mut self, key: Value, rid: Rid) -> Result<bool> {
        if self.meta.unique {
            let idx = self.bucket_for(&key);
            if self.buckets[idx].iter().any(|(k, _)| *k == key) {
                return Err(SenkuError::Constraint(format!(
                    "duplicate key {} for unique index {}",
                    key, self.meta.name
                )));
            }
        }
        if self.len + 1 > self.buckets.len() * 2 {
            let new_size = self.buckets.len() * 2;
            self.rehash(new_size);
        }
        let idx = self.bucket_for(&key);
        self.buckets[idx].push((key, rid));
        self.len += 1;
        Ok(true)
    }

    pub fn delete(&mut self, key: &Value, rid: Rid) -> bool {
        let idx = self.bucket_for(key);
        if let Some(pos) = self.buckets[idx]
            .iter()
            .position(|(k, r)| k == key && *r == rid)
        {
            self.buckets[idx].remove(pos);
            self.len -= 1;
            true
        } else {
            false
        }
    }

    pub fn delete_rid(&mut self, rid: Rid) -> bool {
        for bucket in &mut self.buckets {
            if let Some(pos) = bucket.iter().position(|(_, r)| *r == rid) {
                bucket.remove(pos);
                self.len -= 1;
                return true;
            }
        }
        false
    }

    pub fn lookup(&self, key: &Value) -> Vec<Rid> {
        self.buckets[self.bucket_for(key)]
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, r)| *r)
            .collect()
    }

    /// Range scans fall back to a full bucket walk, then sort by key.
    pub fn range(&self, lo: &Bound<Value>, hi: &Bound<Value>) -> Vec<(Value, Rid)> {
        let mut out: Vec<(Value, Rid)> = self
            .buckets
            .iter()
            .flatten()
            .filter(|(k, _)| in_bounds(k, lo, hi))
            .cloned()
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    pub fn scan_all(&self) -> Vec<(Value, Rid)> {
        self.buckets.iter().flatten().cloned().collect()
    }

    pub fn bucket_count(&self) -> usize {
        self.buckets.len()
    }

    pub fn inspect(&self) -> IndexDetails {
        let sizes: Vec<usize> = self.buckets.iter().map(|b| b.len()).collect();
        let sample = self
            .scan_all()
            .into_iter()
            .take(32)
            .map(|(k, r)| IndexEntryView { key: k, rid: r })
            .collect();
        IndexDetails::Hash {
            buckets: self.buckets.len(),
            empty_buckets: sizes.iter().filter(|s| **s == 0).count(),
            max_bucket_len: sizes.iter().copied().max().unwrap_or(0),
            load_factor: self.len as f64 / self.buckets.len() as f64,
            bucket_sizes: sizes,
            sample,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rehashes_while_growing() {
        let mut i = HashIndex::new(IndexMeta::new("h", IndexKind::Hash));
        for n in 0..500 {
            i.insert(Value::Int(n), Rid::new(1, n as u16 % 100))
                .unwrap();
        }
        assert!(i.bucket_count() >= 128);
        for n in 0..500 {
            assert_eq!(i.lookup(&Value::Int(n)).len(), 1);
        }
        assert_eq!(i.len(), 500);
        assert!(i.delete(&Value::Int(42), Rid::new(1, 42)));
        assert!(i.lookup(&Value::Int(42)).is_empty());
    }

    #[test]
    fn secondary_duplicates_and_range() {
        let mut i = HashIndex::new(IndexMeta::new("h", IndexKind::Hash));
        i.insert(Value::Int(4), Rid::new(1, 0)).unwrap();
        i.insert(Value::Int(4), Rid::new(1, 1)).unwrap();
        i.insert(Value::Int(2), Rid::new(2, 0)).unwrap();
        assert_eq!(i.lookup(&Value::Int(4)).len(), 2);
        let r = i.range(
            &Bound::Included(Value::Int(2)),
            &Bound::Included(Value::Int(4)),
        );
        assert_eq!(r.len(), 3);
        let IndexDetails::Hash {
            load_factor,
            empty_buckets,
            ..
        } = i.inspect()
        else {
            panic!("wrong details");
        };
        assert!(load_factor > 0.0 && empty_buckets < 8);
    }
}
