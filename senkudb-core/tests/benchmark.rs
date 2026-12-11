//! Reproducible performance guard: 10,000 indexed rows, point lookups and an
//! equi-join must stay well below the 50 ms interactive budget.
//!
//! Run with `cargo test --release -p senkudb-core --test benchmark -- --nocapture`
//! to see the measured numbers on an optimised build.

use senkudb_core::executor::Database;
use std::time::Instant;

#[test]
#[ignore = "performance guard: run with --release"]
fn ten_thousand_indexed_rows_stay_under_fifty_ms() {
    let mut db = Database::ephemeral();
    db.execute("CREATE TABLE bench (id INT PRIMARY KEY, score INT, label VARCHAR(40))")
        .expect("create bench");
    db.execute("CREATE TABLE scores (score INT PRIMARY KEY, bucket VARCHAR(20))")
        .expect("create scores");

    db.begin().expect("begin");
    for chunk in (0..10_000).collect::<Vec<_>>().chunks(500) {
        let values = chunk
            .iter()
            .map(|id| format!("({id}, {}, 'row-{id}')", id % 97))
            .collect::<Vec<_>>()
            .join(", ");
        db.execute(&format!("INSERT INTO bench VALUES {values}"))
            .expect("insert bench chunk");
    }
    for score in 0..97 {
        db.execute(&format!("INSERT INTO scores VALUES ({score}, 'b{score}')"))
            .expect("insert score");
    }
    db.commit().expect("commit");

    db.execute("CREATE INDEX idx_bench_id ON bench (id)")
        .expect("index id");
    db.execute("CREATE INDEX idx_bench_score ON bench (score)")
        .expect("index score");

    // Warm the cache and the index cache.
    db.execute("SELECT id FROM bench WHERE id = 1")
        .expect("warm-up lookup");

    let mut worst_lookup = 0u128;
    for step in 0..200 {
        let id = (step * 47) % 10_000;
        let started = Instant::now();
        let result = db
            .execute(&format!("SELECT id, label FROM bench WHERE id = {id}"))
            .expect("indexed lookup");
        worst_lookup = worst_lookup.max(started.elapsed().as_micros());
        let (_, rows) = result[0].rows().expect("rows");
        assert_eq!(rows.len(), 1, "lookup {id} returned {} rows", rows.len());
        assert_eq!(rows[0][0].to_string(), id.to_string());
    }

    let started = Instant::now();
    let full_scan = db
        .execute("SELECT COUNT(*) FROM bench")
        .expect("full scan");
    let full_scan_time = started.elapsed().as_micros();
    let _ = full_scan;

    let started = Instant::now();
    let range = db
        .execute("SELECT COUNT(*) FROM bench WHERE id BETWEEN 1 AND 1000")
        .expect("index range");
    let range_time = started.elapsed().as_micros();
    let _ = range;

    let started = Instant::now();
    let joined = db
        .execute(
            "SELECT b.id, s.bucket FROM bench b JOIN scores s ON b.score = s.score \
             WHERE b.id BETWEEN 1 AND 1000",
        )
        .expect("hash join");
    let join_time = started.elapsed().as_micros();
    let (_, join_rows) = joined[0].rows().expect("join rows");
    assert_eq!(join_rows.len(), 1000, "the hash join lost rows");

    let started = Instant::now();
    let grouped = db
        .execute("SELECT score, COUNT(*) AS n FROM bench GROUP BY score")
        .expect("group by");
    let group_time = started.elapsed().as_micros();
    let (_, group_rows) = grouped[0].rows().expect("group rows");
    assert_eq!(group_rows.len(), 97, "aggregation bucket count");

    println!(
        "10k benchmark: worst point lookup {:.3} ms | full scan {:.3} ms | index range {:.3} ms | join {:.3} ms | group {:.3} ms",
        worst_lookup as f64 / 1000.0,
        full_scan_time as f64 / 1000.0,
        range_time as f64 / 1000.0,
        join_time as f64 / 1000.0,
        group_time as f64 / 1000.0
    );
    assert!(
        worst_lookup < 50_000,
        "point lookup exceeded 50 ms: {:.3} ms",
        worst_lookup as f64 / 1000.0
    );
    assert!(
        join_time < 50_000,
        "join exceeded 50 ms: {:.3} ms",
        join_time as f64 / 1000.0
    );
    assert!(
        group_time < 50_000,
        "aggregation exceeded 50 ms: {:.3} ms",
        group_time as f64 / 1000.0
    );
}
