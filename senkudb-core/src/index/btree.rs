//! Multilevel B+tree index.
//!
//! Internal nodes hold separator keys and child pointers; leaves hold keys,
//! RID lists (secondary indexes can have duplicates) and a sibling link used
//! for range scans.  Splits propagate upward and grow the tree by one level
//! when the root splits, so the structure stays height-balanced.
//!
//! Node ids double as hypothetical page ids, and the inspection API exposes
//! every level, keys, children, occupancy and free bytes for visualisation.

use super::types::*;
use crate::error::{Result, SenkuError};
use crate::storage::Rid;
use crate::value::Value;
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::ops::Bound;

/// A B+tree node.
#[derive(Clone, Debug, Serialize)]
pub struct BTreeNode {
    pub id: u32,
    pub leaf: bool,
    pub keys: Vec<Value>,
    pub children: Vec<u32>,
    pub rids: Vec<Vec<Rid>>,
    pub next_leaf: u32,
}

/// Multilevel B+tree.
#[derive(Clone, Debug)]
pub struct BTreeIndex {
    pub meta: IndexMeta,
    pub order: usize,
    nodes: HashMap<u32, BTreeNode>,
    root: u32,
    next_id: u32,
    entry_count: usize,
}

fn lower_bound(keys: &[Value], key: &Value) -> usize {
    keys.partition_point(|k| k < key)
}

fn upper_bound(keys: &[Value], key: &Value) -> usize {
    keys.partition_point(|k| k <= key)
}

impl BTreeIndex {
    pub fn new(meta: IndexMeta, order: usize) -> Self {
        BTreeIndex {
            meta,
            order: order.max(3),
            nodes: HashMap::new(),
            root: 0,
            next_id: 1,
            entry_count: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.entry_count
    }

    pub fn is_empty(&self) -> bool {
        self.entry_count == 0
    }

    pub fn height(&self) -> u32 {
        if self.root == 0 {
            return 0;
        }
        let mut h = 1;
        let mut cur = self.root;
        loop {
            let node = self.nodes.get(&cur).unwrap();
            if node.leaf {
                return h;
            }
            cur = node.children[0];
            h += 1;
        }
    }

    pub fn root_page(&self) -> u32 {
        self.root
    }

    fn new_node(&mut self, leaf: bool) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.nodes.insert(
            id,
            BTreeNode {
                id,
                leaf,
                keys: Vec::new(),
                children: Vec::new(),
                rids: Vec::new(),
                next_leaf: 0,
            },
        );
        id
    }

    fn over_capacity(&self, id: u32) -> bool {
        let node = self.nodes.get(&id).unwrap();
        node.keys.len() > self.order || node_bytes(node) > BTREE_NODE_CAPACITY
    }

    fn leftmost_leaf(&self) -> u32 {
        let mut cur = self.root;
        while cur != 0 {
            let node = self.nodes.get(&cur).unwrap();
            if node.leaf {
                return cur;
            }
            cur = node.children[0];
        }
        0
    }

    /// Insert a key/RID pair. Unique indexes reject duplicate keys.
    pub fn insert(&mut self, key: Value, rid: Rid) -> Result<bool> {
        if node_bytes(&key) > BTREE_NODE_CAPACITY / 2 {
            return Err(SenkuError::Index("B+tree key is too large".into()));
        }
        if self.root == 0 {
            let id = self.new_node(true);
            self.root = id;
        }
        let mut path: Vec<(u32, usize)> = Vec::new();
        let mut cur = self.root;
        loop {
            let node = self.nodes.get(&cur).unwrap();
            if node.leaf {
                break;
            }
            let idx = upper_bound(&node.keys, &key);
            path.push((cur, idx));
            cur = node.children[idx];
        }
        let leaf = self.nodes.get_mut(&cur).unwrap();
        let pos = lower_bound(&leaf.keys, &key);
        if self.meta.unique && leaf.keys.get(pos) == Some(&key) {
            return Err(SenkuError::Constraint(format!(
                "duplicate key {} for unique index {}",
                key, self.meta.name
            )));
        }
        let insert_at = leaf.keys[pos..]
            .iter()
            .position(|k| *k != key)
            .map(|off| pos + off)
            .unwrap_or(leaf.keys.len());
        leaf.keys.insert(insert_at, key);
        leaf.rids.insert(insert_at, vec![rid]);
        self.entry_count += 1;

        let mut cur = cur;
        let mut split = if self.over_capacity(cur) {
            Some(self.split_node(cur))
        } else {
            None
        };
        while let Some((sep, right)) = split {
            if let Some((parent_id, child_idx)) = path.pop() {
                {
                    let parent = self.nodes.get_mut(&parent_id).unwrap();
                    parent.keys.insert(child_idx, sep);
                    parent.children.insert(child_idx + 1, right);
                }
                if self.over_capacity(parent_id) {
                    cur = parent_id;
                    split = Some(self.split_node(parent_id));
                } else {
                    split = None;
                }
            } else {
                let new_root = self.new_node(false);
                let node = self.nodes.get_mut(&new_root).unwrap();
                node.keys.push(sep);
                node.children.push(cur);
                node.children.push(right);
                self.root = new_root;
                split = None;
            }
        }
        Ok(true)
    }

    /// Split `id`, return `(separator, right_sibling_id)`.
    fn split_node(&mut self, id: u32) -> (Value, u32) {
        let leaf = self.nodes.get(&id).unwrap().leaf;
        let mid = self.nodes.get(&id).unwrap().keys.len() / 2;
        let right_id = self.new_node(leaf);
        let sep;
        if leaf {
            let (right_keys, right_rids, next_leaf) = {
                let node = self.nodes.get_mut(&id).unwrap();
                let rk = node.keys.split_off(mid);
                let rr = node.rids.split_off(mid);
                let next = node.next_leaf;
                node.next_leaf = right_id;
                (rk, rr, next)
            };
            sep = right_keys.first().cloned().unwrap_or(Value::Null);
            let node = self.nodes.get_mut(&right_id).unwrap();
            node.keys = right_keys;
            node.rids = right_rids;
            node.next_leaf = next_leaf;
        } else {
            let (right_keys, right_children) = {
                let node = self.nodes.get_mut(&id).unwrap();
                let rk = node.keys.split_off(mid);
                let rc = node.children.split_off(mid + 1);
                (rk, rc)
            };
            sep = right_keys[0].clone();
            let node = self.nodes.get_mut(&right_id).unwrap();
            node.keys = right_keys[1..].to_vec();
            node.children = right_children;
        }
        (sep, right_id)
    }

    pub fn lookup(&self, key: &Value) -> Vec<Rid> {
        if self.root == 0 {
            return Vec::new();
        }
        let mut cur = self.root;
        loop {
            let node = self.nodes.get(&cur).unwrap();
            if node.leaf {
                break;
            }
            cur = node.children[upper_bound(&node.keys, key)];
        }
        let node = self.nodes.get(&cur).unwrap();
        let start = lower_bound(&node.keys, key);
        let mut out = Vec::new();
        for (k, rids) in node.keys[start..].iter().zip(node.rids[start..].iter()) {
            if k != key {
                break;
            }
            out.extend_from_slice(rids);
        }
        out
    }

    pub fn range(&self, lo: &Bound<Value>, hi: &Bound<Value>) -> Vec<(Value, Rid)> {
        if self.root == 0 {
            return Vec::new();
        }
        let mut cur = self.root;
        let start_idx;
        loop {
            let node = self.nodes.get(&cur).unwrap();
            if node.leaf {
                start_idx = match lo {
                    Bound::Unbounded => 0,
                    Bound::Included(v) => lower_bound(&node.keys, v),
                    Bound::Excluded(v) => upper_bound(&node.keys, v),
                };
                break;
            }
            let idx = match lo {
                Bound::Unbounded => 0,
                Bound::Included(v) | Bound::Excluded(v) => upper_bound(&node.keys, v),
            };
            cur = node.children[idx];
        }

        let mut out = Vec::new();
        let mut leaf_id = cur;
        let mut idx = start_idx;
        while leaf_id != 0 {
            let (next, keys_len) = {
                let node = self.nodes.get(&leaf_id).unwrap();
                let mut i = idx;
                while i < node.keys.len() {
                    let key = &node.keys[i];
                    if !super::unordered::in_bounds(key, lo, hi) {
                        if exceeds_high(key, hi) {
                            return out;
                        }
                        i += 1;
                        continue;
                    }
                    for rid in &node.rids[i] {
                        out.push((key.clone(), *rid));
                    }
                    i += 1;
                }
                (node.next_leaf, node.keys.len())
            };
            let _ = keys_len;
            leaf_id = next;
            idx = 0;
        }
        out
    }

    pub fn delete(&mut self, key: &Value, rid: Rid) -> bool {
        if self.root == 0 {
            return false;
        }
        let mut cur = self.root;
        loop {
            let node = self.nodes.get(&cur).unwrap();
            if node.leaf {
                break;
            }
            cur = node.children[upper_bound(&node.keys, key)];
        }
        let node = self.nodes.get_mut(&cur).unwrap();
        let pos = lower_bound(&node.keys, key);
        if node.keys.get(pos) != Some(key) {
            return false;
        }
        let entry = &mut node.rids[pos];
        if let Some(ridx) = entry.iter().position(|r| *r == rid) {
            entry.remove(ridx);
            if entry.is_empty() {
                node.keys.remove(pos);
                node.rids.remove(pos);
            }
            self.entry_count -= 1;
            true
        } else {
            false
        }
    }

    pub fn delete_rid(&mut self, rid: Rid) -> bool {
        let mut leaf_id = self.leftmost_leaf();
        while leaf_id != 0 {
            let (found, next) = {
                let node = self.nodes.get_mut(&leaf_id).unwrap();
                let mut found = false;
                let mut i = 0;
                while i < node.rids.len() {
                    if let Some(pos) = node.rids[i].iter().position(|r| *r == rid) {
                        node.rids[i].remove(pos);
                        if node.rids[i].is_empty() {
                            node.keys.remove(i);
                            node.rids.remove(i);
                        }
                        found = true;
                        break;
                    }
                    i += 1;
                }
                (found, node.next_leaf)
            };
            if found {
                self.entry_count -= 1;
                return true;
            }
            leaf_id = next;
        }
        false
    }

    pub fn scan_all(&self) -> Vec<(Value, Rid)> {
        let mut out = Vec::new();
        let mut leaf_id = self.leftmost_leaf();
        while leaf_id != 0 {
            let (next, items) = {
                let node = self.nodes.get(&leaf_id).unwrap();
                let mut items = Vec::new();
                for (k, rids) in node.keys.iter().zip(node.rids.iter()) {
                    for r in rids {
                        items.push((k.clone(), *r));
                    }
                }
                (node.next_leaf, items)
            };
            out.extend(items);
            leaf_id = next;
        }
        out
    }

    /// Read-only multilevel inspection.
    pub fn inspect_tree(&self) -> BTreeInspection {
        let mut levels: Vec<Vec<u32>> = Vec::new();
        if self.root != 0 {
            levels.push(vec![self.root]);
            loop {
                let current = levels.last().unwrap();
                let mut next = Vec::new();
                let mut has_internal = false;
                for id in current {
                    let node = self.nodes.get(id).unwrap();
                    if !node.leaf {
                        has_internal = true;
                        next.extend(node.children.iter().copied());
                    }
                }
                if !has_internal || next.is_empty() {
                    break;
                }
                levels.push(next);
            }
        }

        let mut nodes = Vec::new();
        let mut leaf_count = 0;
        for (level, ids) in levels.iter().enumerate() {
            for id in ids {
                let node = self.nodes.get(id).unwrap();
                if node.leaf {
                    leaf_count += 1;
                }
                let bytes = node_bytes(node);
                nodes.push(BTreeNodeInspection {
                    node_id: *id,
                    level: level as u32,
                    is_leaf: node.leaf,
                    keys: node.keys.clone(),
                    children: node.children.clone(),
                    entry_counts: node.rids.iter().map(|r| r.len()).collect(),
                    next_leaf: if node.next_leaf != 0 {
                        Some(node.next_leaf)
                    } else {
                        None
                    },
                    serialized_bytes: bytes,
                    capacity_bytes: BTREE_NODE_CAPACITY,
                    free_bytes: BTREE_NODE_CAPACITY.saturating_sub(bytes),
                    occupancy_pct: if self.order == 0 {
                        0.0
                    } else {
                        node.keys.len() as f64 / self.order as f64 * 100.0
                    },
                });
            }
        }
        BTreeInspection {
            order: self.order,
            height: levels.len() as u32,
            root_page: self.root,
            node_count: self.nodes.len(),
            leaf_count,
            max_levels: levels.len() as u32,
            nodes,
            levels,
        }
    }

    pub fn inspect(&self) -> IndexDetails {
        IndexDetails::BTree(self.inspect_tree())
    }
}

/// True when a key is beyond the upper bound (used to stop leaf scans early).
fn exceeds_high(key: &Value, hi: &Bound<Value>) -> bool {
    match hi {
        Bound::Included(v) => key > v,
        Bound::Excluded(v) => key > v,
        Bound::Unbounded => false,
    }
}

/// Walk every node, used by tests and catalog validation.
pub fn node_ids(root: u32, nodes: &HashMap<u32, BTreeNode>) -> Vec<u32> {
    let mut out = Vec::new();
    let mut q = VecDeque::new();
    if root != 0 {
        q.push_back(root);
    }
    while let Some(id) = q.pop_front() {
        out.push(id);
        if let Some(n) = nodes.get(&id) {
            for c in &n.children {
                q.push_back(*c);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(unique: bool) -> BTreeIndex {
        BTreeIndex::new(
            IndexMeta::new("bt", IndexKind::BTree)
                .unique(unique)
                .on_table("t"),
            5,
        )
    }

    #[test]
    fn grows_multilevel_and_finds_every_key() {
        let mut t = tree(true);
        for n in 0..400 {
            t.insert(Value::Int(n), Rid::new(1 + n as u32 / 100, n as u16 % 100))
                .unwrap();
        }
        assert!(
            t.height() >= 3,
            "expected multilevel tree, got {}",
            t.height()
        );
        for n in 0..400 {
            let r = t.lookup(&Value::Int(n));
            assert_eq!(r.len(), 1, "key {n}");
        }
        assert_eq!(t.len(), 400);
        let insp = t.inspect_tree();
        assert_eq!(insp.height, t.height());
        assert!(insp.node_count > 3);
        assert_eq!(insp.levels.len() as u32, insp.height);
        assert_eq!(insp.levels[0], vec![insp.root_page]);
        assert!(insp
            .nodes
            .iter()
            .any(|n| !n.is_leaf && n.children.len() >= 2));
    }

    #[test]
    fn range_scan_crosses_leaves() {
        let mut t = tree(true);
        for n in (0..200).step_by(2) {
            t.insert(Value::Int(n), Rid::new(1, n as u16)).unwrap();
        }
        let r = t.range(
            &Bound::Included(Value::Int(50)),
            &Bound::Excluded(Value::Int(100)),
        );
        assert_eq!(r.len(), 25);
        assert_eq!(r.first().unwrap().0, Value::Int(50));
        assert_eq!(r.last().unwrap().0, Value::Int(98));
        let all = t.range(&Bound::Unbounded, &Bound::Unbounded);
        assert_eq!(all.len(), 100);
    }

    #[test]
    fn duplicates_and_delete() {
        let mut t = tree(false);
        t.insert(Value::Text("k".into()), Rid::new(1, 0)).unwrap();
        t.insert(Value::Text("k".into()), Rid::new(2, 0)).unwrap();
        t.insert(Value::Text("m".into()), Rid::new(2, 1)).unwrap();
        assert_eq!(t.lookup(&Value::Text("k".into())).len(), 2);
        assert!(t.delete(&Value::Text("k".into()), Rid::new(1, 0)));
        assert_eq!(t.lookup(&Value::Text("k".into())).len(), 1);
        assert!(t.delete_rid(Rid::new(2, 1)));
        assert_eq!(t.len(), 1);
        assert_eq!(t.scan_all().len(), 1);
    }

    #[test]
    fn unique_tree_rejects_duplicate() {
        let mut t = tree(true);
        t.insert(Value::Int(7), Rid::new(1, 0)).unwrap();
        assert!(t.insert(Value::Int(7), Rid::new(1, 1)).is_err());
    }
}
