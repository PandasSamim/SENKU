//! Headless checks for the storage and B+tree visualizer.

use senku_studio::session::Session;
use senku_studio::views::storage::{chain_live_rows, layout_tree, page_fill_ratio};
use senku_studio::LaunchOptions;
use senkudb_core::index::{BTreeInspection, BTreeNodeInspection};
use senkudb_core::storage::page::PageInspection;
use senkudb_core::value::Value;

fn bootstrap(dir: &std::path::Path) -> Session {
    let (session, warning) = Session::bootstrap(&LaunchOptions {
        db_path: dir.join("studio.db"),
        ephemeral: false,
    });
    assert!(warning.is_none(), "{:?}", warning);
    session
}

fn node(id: u32, level: u32, leaf: bool, keys: &[i64], children: &[u32]) -> BTreeNodeInspection {
    BTreeNodeInspection {
        node_id: id,
        level,
        is_leaf: leaf,
        keys: keys.iter().map(|k| Value::Int(*k)).collect(),
        children: children.to_vec(),
        entry_counts: vec![keys.len()],
        next_leaf: if leaf { Some(id + 1) } else { None },
        serialized_bytes: 128,
        capacity_bytes: 4064,
        free_bytes: 3936,
        occupancy_pct: keys.len() as f64 * 12.5,
    }
}

#[test]
fn lays_out_a_btree_level_by_level() {
    let tree = BTreeInspection {
        order: 8,
        height: 2,
        root_page: 1,
        node_count: 3,
        leaf_count: 2,
        max_levels: 2,
        nodes: vec![
            node(1, 0, false, &[50], &[2, 3]),
            node(2, 1, true, &[10, 20], &[]),
            node(3, 1, true, &[60, 70], &[]),
        ],
        levels: vec![vec![1], vec![2, 3]],
    };
    let layout = layout_tree(&tree);
    assert_eq!(layout.nodes.len(), 3);
    assert_eq!(layout.edges.len(), 2);
    let root = layout.nodes.iter().find(|n| n.node_id == 1).unwrap();
    let leaf_a = layout.nodes.iter().find(|n| n.node_id == 2).unwrap();
    let leaf_b = layout.nodes.iter().find(|n| n.node_id == 3).unwrap();
    assert_eq!(root.level, 0);
    assert_eq!(leaf_a.level, 1);
    assert!(leaf_a.y > root.y);
    assert!(leaf_b.x > leaf_a.x);
    assert!(layout.width > 0.0);
    assert!(layout.height > 0.0);
}

#[test]
fn empty_tree_has_no_geometry() {
    let tree = BTreeInspection {
        order: 8,
        height: 0,
        root_page: 0,
        node_count: 0,
        leaf_count: 0,
        max_levels: 0,
        nodes: vec![],
        levels: vec![],
    };
    let layout = layout_tree(&tree);
    assert!(layout.nodes.is_empty());
    assert!(layout.edges.is_empty());
}

#[test]
fn computes_page_fill_ratio_and_chain_totals() {
    let page = PageInspection {
        page_id: 3,
        page_type: "data".into(),
        lsn: 7,
        next_page: 4,
        slot_count: 2,
        live_records: 1,
        free_space: 100,
        free_start: 40,
        free_end: 140,
        used_bytes: 300,
        fragmentation_bytes: 10,
        slots: vec![],
    };
    let ratio = page_fill_ratio(&page);
    assert!((ratio - 0.75).abs() < 1e-9);
    assert_eq!(chain_live_rows(&[page.clone()]), 1);
}

#[test]
fn inspects_pages_and_chains_of_a_live_database() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = bootstrap(dir.path());
    let schema = session
        .db
        .catalog
        .table("students")
        .expect("students table")
        .clone();
    assert!(schema.first_page > 0);
    let chain = session
        .db
        .storage
        .inspect_chain(schema.first_page)
        .expect("chain must load");
    assert!(!chain.is_empty());
    assert!(chain_live_rows(&chain) >= 4);
    let page = session.db.storage.inspect_page(schema.first_page).unwrap();
    assert_eq!(page.page_id, schema.first_page);
    assert_eq!(page.page_type, "data");
    assert!(!page.slots.is_empty());
}

#[test]
fn exposes_index_inspection_with_a_btree() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = bootstrap(dir.path());
    let names = session.db.index_names();
    assert!(names.iter().any(|n| n == "idx_students_dept"));
    let inspection = session
        .db
        .inspect_index("idx_students_dept")
        .expect("index must be materializable");
    assert_eq!(inspection.table, "students");
    assert_eq!(inspection.kind, "btree");
    assert!(inspection.entries > 0);
    match inspection.details {
        senkudb_core::index::IndexDetails::BTree(tree) => {
            assert!(tree.node_count >= 1);
            assert!(tree.height >= 1);
            let layout = layout_tree(&tree);
            assert!(!layout.nodes.is_empty());
        }
        other => panic!("unexpected index details {other:?}"),
    }
}
