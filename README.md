# SenkuDB · SenkuStudio

A small relational database written from scratch in Rust, with a native
graphical workspace that links the database engine **directly** into the
process. No server, no browser, no external runtime: the GUI talks to the very
same `senkudb-core` crate that the terminal client uses.

```
SenkuStudio (eframe / egui, native GPU)
        │  in-process calls
        ▼
senkudb-core ── storage (paged heap + WAL) ── index (B+tree, hash, sequential)
        │       catalog (schemas, constraints, views, users, grants)
        │       executor (SQL, relational algebra, transactions)
        │       theory (closures, candidate keys, normal forms, decomposition)
        ▼
senkudb-cli (REPL and script runner)
```

## Crates

| Crate | Purpose |
| ----- | ------- |
| `senkudb-core` | The database engine: storage manager, catalog, SQL executor, relational algebra, theory helpers. |
| `senkudb-cli` | `senkudb` – terminal client with a REPL, script runner, CSV export and timing. |
| `senku-studio` | `senku-studio` – the native GUI workspace (eframe / egui) and the practical workbook. |

## Build and run

```bash
cargo build --release                 # workspace
cargo run -p senku-studio             # GUI, database file "senkustudio.db"
cargo run -p senku-studio -- --ephemeral   # GUI with a throw-away database
cargo run -p senku-studio -- --db data/senku.db
cargo run -p senkudb-cli -- --help    # terminal client
```

The release binary is written to `target/release/senku-studio.exe` on Windows
and `target/release/senku-studio` elsewhere. The release profile uses
`opt-level = 3`, thin LTO, one codegen unit and symbol stripping.

### Terminal client

```bash
cargo run -p senkudb-cli -- --db data/senku.db        # open a database
cargo run -p senkudb-cli -- -e "SHOW TABLES"           # one-shot statement
cargo run -p senkudb-cli -- script.sql                 # run a script
cargo run -p senkudb-cli -- --csv out.csv script.sql   # export the last result set
```

The REPL keeps a persistent history, prints ASCII tables with an execution
timer, and understands `SOURCE <file.sql>` (also `.read <file>`),
`.databases`, `.use <database>`, `.tables`, `.views`, `.describe <table>` and
`.csv <file>`.

### Performance

| Area | Implementation |
| ---- | -------------- |
| Storage | 4 KB slotted pages, 1 MiB LRU page cache, WAL transactions with before/after images. |
| Planner | Rule-based B+tree access paths for indexed equality and range predicates, predicate pushdown for inner joins, hash equi-joins. |
| Studio | Statements run on a background worker; the result grid is virtualized and paints only the visible rows. |
| Databases | `CREATE DATABASE`, `USE`, `SHOW DATABASES` and `DROP DATABASE` over one file per database. |

Benchmark (10,000 indexed rows, release build):

```bash
cargo test --release -p senkudb-core --test benchmark -- --ignored --nocapture
```

Measured on the development machine: 10,000-row database, worst indexed point
lookup ~0.03-0.2 ms, indexed range scan ~0.8-2.0 ms, full scan ~4-14 ms,
hash join ~6-17 ms and `GROUP BY` ~8-19 ms — all far below the 50 ms budget.
Release binaries are 4.63 MB (`senkudb.exe`) and 10.23 MB
(`senku-studio.exe`), 14.9 MB together; the CLI stays at 6.2 MB resident.
The studio measures 125.5 MB resident, of which about 99 MB is the
eframe/egui + OpenGL floor measured with `cargo run --release -p senku-studio
--example memory_probe`; see [`docs/architecture.md`](docs/architecture.md)
for the breakdown.

See [`docs/architecture.md`](docs/architecture.md) for the engine design and
[`docs/mysql-behavior.md`](docs/mysql-behavior.md) for the clean-room
behavioural specification of the MySQL client workflows that SenkuDB and
SenkuStudio reproduce.

### Launch options

| Option | Meaning |
| ------ | ------- |
| `--db <path>` | Database file to open; created on first use. Default `senkustudio.db`. |
| `--ephemeral` | Run against a throw-away database that disappears on exit. |
| `-h`, `--help` | Print the usage banner. |

A fresh or empty database is seeded automatically with the demo schema
(`departments`, `students`, `courses`, `enrollments`, the view
`v_student_results` and the index `idx_students_dept`) and the two demo
accounts:

| Account | Password | Role | Rights |
| ------- | -------- | ---- | ------ |
| `admin` | `admin` | DBA | Owner of every demo object, full rights. |
| `alice` | `alice` | USER | `SELECT` on the five demo relations only. |

Use the user switcher in the top bar to move between them and watch the
privilege checks fire.

## The workspace

| View | What it does |
| ---- | ------------ |
| **Data Dictionary** | Live tables, columns, constraints, views and indexes with the external / conceptual / physical layers and the three-layer architecture map. |
| **SQL Editor** | Multi-tab editor with syntax highlighting, `Ctrl+Enter` execution, statement timing, sortable result grid and CSV / XLSX import and export. |
| **ER Designer** | Drag-and-drop canvas with strong and weak entities, key, partial, multivalued and derived attributes, relationships with cardinality, ISA hierarchies and one-click `CREATE TABLE` generation and execution. |
| **Algebra & Calculus** | Visual builder and symbolic input for selection, projection, union, difference and join, translation of domain and tuple calculus into SQL and step-by-step intermediate results. |
| **Normalization** | Functional dependency analyser with closures, candidate keys, minimal cover, 2NF / 3NF / BCNF classification and decomposition SQL. |
| **Storage & B+Tree** | Page map, slot inspector, heap chain and a live B+tree canvas with the fill ratios of heap pages and index leaves. |
| **Practical Workbook** | The fourteen labs below, with runnable SQL tasks, tool instructions and the result of every attempt. |

## The 14-lab practical workbook

The workbook lives in [`senku-studio/labs/`](senku-studio/labs/README.md) as
Markdown and is rendered inside the GUI. Every SQL task runs against the live
database; the tool tasks are carried out in the matching workspace view.

| # | Lab | Topic |
| --: | --- | ----- |
| 01 | [Data Definition and Manipulation](senku-studio/labs/lab-01-ddl-dml.md) | DDL / DML |
| 02 | [Constraints and Referential Integrity](senku-studio/labs/lab-02-constraints.md) | Integrity |
| 03 | [Joins Across Relations](senku-studio/labs/lab-03-joins.md) | Joins |
| 04 | [Aggregation and Grouping](senku-studio/labs/lab-04-aggregation.md) | Aggregation |
| 05 | [Subqueries and Set Operations](senku-studio/labs/lab-05-subqueries.md) | Subqueries |
| 06 | [Views and Derived Relations](senku-studio/labs/lab-06-views.md) | Views |
| 07 | [Indexes and Access Paths](senku-studio/labs/lab-07-indexes.md) | Indexes |
| 08 | [Transactions and Atomicity](senku-studio/labs/lab-08-transactions.md) | Transactions |
| 09 | [Users, Roles and Privileges](senku-studio/labs/lab-09-privileges.md) | Security |
| 10 | [ER Design to Relational Schema](senku-studio/labs/lab-10-er-design.md) | ER modelling |
| 11 | [Normalization and Functional Dependencies](senku-studio/labs/lab-11-normalization.md) | Normalization |
| 12 | [Relational Algebra and Calculus](senku-studio/labs/lab-12-relational-algebra.md) | RA / RC |
| 13 | [Storage, Pages and B+Tree Indexing](senku-studio/labs/lab-13-storage.md) | Storage |
| 14 | [CSV and Excel Data Bridge](senku-studio/labs/lab-14-spreadsheet-bridge.md) | Data bridge |

The pages are generated from `senku-studio/src/workbook.rs`, which is the
single source of truth:

```bash
cargo run -p senku-studio --example generate_workbook   # publish the Markdown
cargo run -p senku-studio --example verify_workbook     # run all 91 statements
```

`senku-studio/labs/data/lab_students.csv` is the sample sheet used by lab 14.

## SQL surface

`CREATE TABLE` (with `IF NOT EXISTS`, `INHERITS`, `WEAK OF`, primary keys,
foreign keys with `ON DELETE` / `ON UPDATE` actions, `UNIQUE`, `NOT NULL` and
`CHECK`), `CREATE VIEW` (`OR REPLACE`), `CREATE INDEX` (`BTREE`, `HASH`,
`HEAP`, `SEQUENTIAL`), `ALTER TABLE` (add, drop, modify, rename column, rename
table), `DROP`, `TRUNCATE`, `INSERT`, `UPDATE`, `DELETE`, `SELECT` with joins,
`GROUP BY` / `HAVING`, subqueries, `UNION` / `UNION ALL` / `INTERSECT` /
`EXCEPT`, `ORDER BY`, `LIMIT`, `DISTINCT`, `CASE`, `LIKE`, `IN`, `EXISTS`,
scalar functions (`UPPER`, `LOWER`, `LENGTH`, `ABS`, `COALESCE`, `CONCAT`,
`SUBSTR`), aggregates (`COUNT`, `SUM`, `AVG`, `MIN`, `MAX`),
`START TRANSACTION` / `COMMIT` / `ROLLBACK`, `GRANT` / `REVOKE`,
`SHOW TABLES`, `SHOW VIEWS`, `DESCRIBE`, and the system catalog tables
`SYS_USERS`, `SYS_TABLES`, `SYS_COLUMNS`, `SYS_CONSTRAINTS`, `SYS_VIEWS`,
`SYS_INDEXES` and `SYS_GRANTS`.

Relational algebra can be executed directly, in ASCII or Unicode:

```
SELECT[grade >= 9](enrollments)
PROJECT[student_id, course_id](enrollments)
students JOIN[students.dept_id=departments.dept_id] departments
PROJECT[course_id](enrollments) UNION PROJECT[course_id](courses)
```

## Tests

```bash
cargo test --workspace          # engine, CLI and studio test suites
cargo clippy --workspace         # lint pass
cargo fmt --all                 # formatting
```

The studio tests are headless: they bootstrap a session against a temporary
database, so the GUI can be verified without opening a window.

## Repository layout

```
senkudb-core/       engine: storage, catalog, executor, index, theory
senkudb-cli/        terminal client
senku-studio/       native GUI workspace
  src/workbook.rs   the fourteen labs, published as Markdown
  src/views/        one module per workspace view
  labs/             the published workbook pages and the sample CSV
  examples/         generate_workbook, verify_workbook
```

## Licence

MIT.
