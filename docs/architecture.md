# SenkuDB engine architecture

This document describes how the native Rust engine, the terminal client and
the native studio fit together, and how the performance targets are met.

## Process layout

```
senku-studio.exe ─┐
                  ├─> senkudb-core (in-process)
senkudb.exe ──────┘
```

There is no server process, no socket and no external runtime: both clients
link the same `senkudb-core` crate and open the same page files directly.

## Storage

| Component | Detail |
|---|---|
| Page | 4 KB slotted page with a header, slot directory and variable-length payloads. |
| Heap | Chained heap pages per table; rows are serialised with `bincode`. |
| Page cache | `HashMap` + recency queue, bounded to 256 pages (1 MiB). Clean pages are evicted LRU-first, dirty pages stay pinned until the transaction flushes. |
| WAL | Append-only log of before/after page images plus transaction markers. `COMMIT` fsyncs the commit record before dirty pages are written; `ROLLBACK` restores the before images in reverse order. |
| Recovery | On open, the WAL is replayed and uncommitted work is rolled back before the catalog is loaded. |

## Catalog

The catalog is a JSON sidecar next to the page file and holds tables, columns,
constraints, views, indexes, users, salted password hashes and grants. It is
materialised into the `SYS_USERS`, `SYS_TABLES`, `SYS_COLUMNS`,
`SYS_CONSTRAINTS`, `SYS_VIEWS`, `SYS_INDEXES` and `SYS_GRANTS` system tables,
so the GUI and SQL clients see the same metadata.

## Indexes and the planner

* Physical organisations: unordered heap, sequential, hash and multilevel
  B+tree, selectable per index.
* The planner is rule-based with a cost model on top: an indexed column that
  is pinned to a constant (`=`) or a constant range (`BETWEEN`, `<`, `>`, `<=`,
  `>=`) is turned into a B+tree lookup or range scan instead of a heap scan.
* Predicates that only reference the left relation of an inner join are
  pushed down before the join, so the join operator sees the reduced input.
* Equi-joins run through a hash table with SQL equality semantics (`1 = 1.0`);
  non-equi predicates and outer joins keep the nested-loop fallback.
* Aggregations group in a hash map; `ORDER BY` uses a stable sort.

## Concurrency in the studio

The studio never runs a statement on the UI thread:

1. `Ctrl+Enter` hands the SQL to a worker thread and returns immediately; the
   window keeps painting at full frame rate.
2. The worker opens the same database file, authenticates as the current user
   and executes the batch (parse, plan, index maintenance, WAL writes).
3. The UI polls a channel; when the reply arrives the session reloads the page
   cache and catalog, and the result is painted in the grid.
4. `USE` and transaction-control statements stay on the session thread because
   they change session state rather than data.

The result grid uses `ScrollArea::show_rows`, so only the visible row range is
laid out and painted: a 100,000-row result scrolls at 60 FPS.

## Measured performance

`cargo test --release -p senkudb-core --test benchmark -- --ignored --nocapture`
builds 10,000 rows with a primary key plus two secondary indexes and measures
the hot paths. On the development machine (release build, warm cache):

| Operation | Budget | Measured |
|---|---|---|
| Indexed point lookup (`WHERE id = ?`) | < 50 ms | ~0.03-0.2 ms |
| Indexed range scan (`WHERE id BETWEEN ...`) | < 50 ms | ~0.8-2.0 ms |
| Full table scan (10,000 rows) | < 50 ms | ~4-14 ms |
| Hash join (10,000 x 97 rows) with pushed-down predicate | < 50 ms | ~6-17 ms |
| `GROUP BY` aggregation over 10,000 rows | < 50 ms | ~8-19 ms |

The benchmark is marked `#[ignore]` so that debug test runs stay fast; the
release run above is the guard.

## Binary and memory budget

The release profile uses `opt-level = 3`, thin LTO, one codegen unit and
symbol stripping.

| Executable | Size | Resident set (measured) | Budget |
|---|---|---|---|
| `target/release/senkudb.exe` | 4.63 MB | 6.2 MB working set | < 15 MB ✅ |
| `target/release/senku-studio.exe` | 10.23 MB | 125.5 MB working set | < 60 MB ⚠️ |

The two binaries together are 14.9 MB, inside the 20 MB budget.

The studio is above its 60 MB budget. The reason is the GUI stack rather
than the database: `cargo run --release -p senku-studio --example
memory_probe` opens a window containing a single label and already measures
about 99 MB on the same machine (winit + glow + the Windows OpenGL driver
working set). SenkuStudio adds roughly 26 MB on top of that floor: three
system font files kept in the egui font atlas, the demo catalog and the
1 MiB page cache. The engine itself is negligible — the CLI, which links the
same `senkudb-core` crate, stays at 6.2 MB.

Options that would close the gap, in order of effect: ship a subsetted font
atlas instead of the three system faces, switch the renderer backend, or
move the studio to a separate process with a shared-memory result channel.
