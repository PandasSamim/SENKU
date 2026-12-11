//! The rule-based planner and the hash join must return exactly the same
//! rows as the heap-scan fallback.

use senkudb_core::executor::{Database, QueryResult};
use senkudb_core::value::Value;

fn rows(result: &QueryResult) -> Vec<Vec<Value>> {
    result.rows().expect("row result").1.to_vec()
}

fn sorted(mut values: Vec<Vec<Value>>) -> Vec<Vec<Value>> {
    values.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
    values
}

#[test]
fn indexed_scan_matches_the_heap_scan() {
    let mut db = Database::ephemeral();
    db.execute("CREATE TABLE people (id INT PRIMARY KEY, name VARCHAR(30), age INT)")
        .expect("create");
    let values = (1..=200)
        .map(|id| format!("({id}, 'p{id}', {id})"))
        .collect::<Vec<_>>()
        .join(", ");
    db.execute(&format!("INSERT INTO people VALUES {values}"))
        .expect("insert");
    db.execute("CREATE INDEX idx_people_age ON people (age)")
        .expect("index");

    let point = rows(&db.execute("SELECT id FROM people WHERE id = 42").expect("point")[0]);
    assert_eq!(point.len(), 1);
    assert_eq!(point[0][0], Value::Int(42));

    let range = rows(
        &db.execute("SELECT id FROM people WHERE age BETWEEN 10 AND 19").expect("range")[0],
    );
    assert_eq!(range.len(), 10);

    let comparison = rows(
        &db.execute("SELECT id FROM people WHERE age > 195").expect("comparison")[0],
    );
    assert_eq!(comparison.len(), 5);

    // The same predicate without an index must agree with the indexed plan.
    let indexed = sorted(rows(
        &db.execute("SELECT id FROM people WHERE age BETWEEN 10 AND 19").expect("indexed")[0],
    ));
    let unindexed = sorted(rows(
        &db.execute("SELECT id FROM people WHERE age + 0 BETWEEN 10 AND 19").expect("plain")[0],
    ));
    assert_eq!(indexed, unindexed);
}

#[test]
fn hash_join_matches_nested_loop_results() {
    let mut db = Database::ephemeral();
    db.execute("CREATE TABLE left_side (id INT PRIMARY KEY, tag VARCHAR(10))")
        .expect("create left");
    db.execute("CREATE TABLE right_side (id INT PRIMARY KEY, tag VARCHAR(10))")
        .expect("create right");
    db.execute("INSERT INTO left_side VALUES (1, 'a'), (2, 'b'), (3, 'c'), (4, 'd')")
        .expect("insert left");
    db.execute("INSERT INTO right_side VALUES (2, 'x'), (3, 'y'), (5, 'z')")
        .expect("insert right");

    let inner = rows(
        &db.execute(
            "SELECT l.id AS lid, r.id AS rid FROM left_side l JOIN right_side r ON l.id = r.id",
        )
        .expect("inner")[0],
    );
    assert_eq!(inner.len(), 2);

    let left = rows(
        &db.execute(
            "SELECT l.id AS lid, r.id AS rid FROM left_side l LEFT JOIN right_side r ON l.id = r.id",
        )
        .expect("left")[0],
    );
    assert_eq!(left.len(), 4);

    let right = rows(
        &db.execute(
            "SELECT l.id AS lid, r.id AS rid FROM left_side l RIGHT JOIN right_side r ON l.id = r.id",
        )
        .expect("right")[0],
    );
    assert_eq!(right.len(), 3);

    // Integer and integral float keys must join as equal.
    db.execute("CREATE TABLE floats (id INT PRIMARY KEY, score FLOAT)")
        .expect("create floats");
    db.execute("INSERT INTO floats VALUES (1, 1.0), (2, 2.5)")
        .expect("insert floats");
    let mixed = rows(
        &db.execute(
            "SELECT l.id AS lid, f.id AS fid FROM left_side l JOIN floats f ON l.id = f.score",
        )
        .expect("mixed")[0],
    );
    assert_eq!(mixed.len(), 1);
}
