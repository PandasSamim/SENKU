# Clean-room behavioural specification: MySQL 8.4 client workflows

This document records the behaviour SenkuDB and SenkuStudio reproduce. It was
written from black-box observation of the locally installed MySQL 8.4.9 client
(`mysql.exe --version`, `mysql.exe --help`) and from the publicly documented
MySQL wire and SQL behaviour. No MySQL source code, SQL text, manual prose,
logos or other copyrighted assets were copied into this repository.

## 1. Connection lifecycle

- The client opens a TCP connection to port 3306 by default, or a named pipe /
  Unix socket when configured.
- The server sends an initial handshake packet containing protocol version,
  server version, connection id, capability flags, character-set id, status
  flags and a 20-byte authentication challenge.
- The client answers with its capability flags, maximum packet size, character
  set, username, authentication response and optional database name.
- Authentication is a challenge/response exchange. MySQL 8.4 defaults to
  `caching_sha2_password`; a successful fast path completes in one round trip,
  otherwise the client requests the server's RSA public key and sends the
  password encrypted.
- After the server sends `OK`, the session owns one connection id, one current
  database (possibly `NULL`), one transaction state, and session variables
  such as `autocommit`, `sql_mode` and the active character set.
- `COM_QUIT` closes the session; the server releases locks and rolls back an
  unfinished transaction.
- On a broken connection the interactive client reports the error, discards
  the in-flight statement, and offers reconnection; the server never promises
  exactly-once execution across a reconnect.

SenkuDB is an in-process embedded engine: it keeps the same logical lifecycle
(a session, a signed-in user, a current database, a transaction state) without
a network handshake, but stores no plaintext passwords and has no server
process to lose.

## 2. Session authentication and identity

- Login is `mysql -u <user> -p [database]`; the password prompt is hidden.
- The `mysql.user` catalogue defines accounts; `CURRENT_USER()` returns the
  authenticated account, while `USER()` returns the client-supplied identity.
- Privileges are checked per statement and per object. A refused statement
  returns error 1142 (`SELECT command denied...`) and does not partially apply.
- `SHOW GRANTS FOR <user>` returns one row per grantee/grant description.

SenkuDB equivalents: `SYS_USERS`, `SYS_GRANTS`, `SYS_PRIVILEGES`, `GRANT`,
`REVOKE`, `CURRENT_USER()`, `SESSION_USER()` and the same denial semantics.

## 3. Database switching

- `USE db` changes the session's current database. It does not open or close a
  connection and does not affect an open transaction.
- `SELECT DATABASE()` returns the current database name, or `NULL`.
- An unqualified table name is resolved in the current database first.
- `CREATE DATABASE name` creates an empty schema and fails if it exists unless
  `IF NOT EXISTS` is given.
- `DROP DATABASE name` removes the schema and all its objects; it fails while
  the database is the session's current database in some client workflows, and
  it is destructive and non-transactional for InnoDB metadata in MySQL.

SenkuDB maps each database to its own page file plus catalog sidecar; `USE`
switches the active file in the session, `SHOW DATABASES` lists sibling files,
and `CREATE/DROP DATABASE` manage those files.

File layout used by SenkuDB:

| File | Content |
|---|---|
| `<name>.senkudb` | 4 KB slotted pages of one database. |
| `<name>.senkudb.wal` | Write-ahead log with before/after page images. |
| `<name>.senkudb.catalog` | JSON catalog: tables, columns, constraints, views, indexes, users, grants. |

`USE` is refused inside an open transaction (the session is pinned to the
database it started the transaction in), and the active database cannot be
dropped while it is open.

## 4. System metadata queries

Exact result shapes reproduced by SenkuDB:

| Statement | Result columns |
|---|---|
| `SHOW DATABASES` | `Database` |
| `SHOW TABLES` | `Tables_in_<database>` |
| `SHOW VIEWS` | `View` (MySQL exposes views through `SHOW FULL TABLES`) |
| `DESCRIBE t` / `DESC t` | `Field`, `Type`, `Null`, `Key`, `Default`, `Extra` |
| `SHOW INDEX FROM t` | `Table`, `Non_unique`, `Key_name`, `Seq_in_index`, `Column_name`, `Collation`, `Cardinality`, `Index_type` |
| `SHOW CREATE TABLE t` | `Table`, `Create Table` |
| `SHOW COLUMNS FROM t` | same shape as `DESCRIBE` |

`information_schema` exposes the same facts relationally. SenkuDB ships the
equivalent `SYS_TABLES`, `SYS_COLUMNS`, `SYS_CONSTRAINTS`, `SYS_VIEWS`,
`SYS_INDEXES`, `SYS_USERS` and `SYS_GRANTS` relations.

## 5. CLI prompt ergonomics

- Prompt: `mysql>` for a new statement, `    ->` for continuation lines, with
  the current database shown as `mysql [db]>` in recent clients.
- Statements end with `;`, `\g` (execute) or `\G` (execute vertically).
- `Ctrl+C` cancels the current input buffer; `Ctrl+D` exits at an empty prompt.
- Command history persists in `~/.mysql_history` (or `%USERPROFILE%` on
  Windows); duplicate and whitespace-only entries are suppressed.
- Local commands begin with `\` in MySQL (`\?`, `\q`, `\s`, `\u db`, `\. file`)
  and with `.` in SenkuDB; both clients also accept `SOURCE file.sql`.
- Batch mode (`-B`, non-tty stdin) suppresses the prompt and history, emits
  one row per line with tab separators, and uses `\N` for `NULL`.
- `-e "SQL"` executes one statement and exits; `-f` continues after errors.
- `SOURCE`/`\.` streams a script statement by statement, echoes errors with
  file and line context, and stops unless `--force` is active.
- Timing is opt-in (`--verbose`/`\s`); SenkuDB prints `Time: <n> ms` after each
  statement when timing is enabled.
- Exit status is 0 on success and non-zero on a SQL or connection error.

## 6. Result formatting

- Interactive mode renders an ASCII box table with a header rule and aligned
  columns; `--vertical` prints one `name: value` pair per line.
- `--batch` prints tab-separated fields, one row per line, no decoration.
- `--csv <path>` exports the last result set with a header row, RFC 4180
  quoting and a trailing newline.
- Large results stream row by row; the client does not require the full result
  in memory in batch mode.
- SenkuDB uses the same table/CSV rules and adds `--csv`, `.csv`, `SOURCE` and
  an execution timer.

## 7. Visual SQL studio workflow

The reference workflow implemented by SenkuStudio:

1. A left schema explorer lists databases, tables, columns, indexes, views and
   users; tables expand in place and show primary/foreign-key badges.
2. A tabbed editor keeps one monospace buffer per query, with line numbers,
   syntax highlighting and `Ctrl+Enter` to run the active tab.
3. Execution reports state in a non-blocking status bar: running, elapsed time,
   affected rows or the error code/message. Statements run on a background
   worker thread; the window keeps painting while the engine works, and the
   schema tree is reloaded from disk when the worker finishes.
4. Results appear in a bordered grid with sticky headers, zebra rows, click-to-
   sort columns, row-count and timing pills, and CSV/XLSX export.
5. Scrolling is virtualized: only the visible row range is painted, so large
   result sets remain responsive.
6. Storage and index inspectors expose page occupancy and B+tree levels, and
   the ER, normalization and workbook views operate on the same live session.

## 8. Compatibility matrix

| Area | MySQL 8.4 behaviour | SenkuDB implementation |
|---|---|---|
| Connection | TCP handshake + auth plugin | In-process session, no network |
| Databases | `CREATE/DROP/USE`, `SHOW DATABASES` | File-backed databases, same statements |
| Metadata | `SHOW`, `DESCRIBE`, `information_schema` | `SHOW`, `DESCRIBE`, `SYS_*` catalogues |
| DML | INSERT/UPDATE/DELETE/SELECT | Same, including multi-row VALUES |
| Joins | nested-loop + hash + sort-merge | hash equi-join, nested-loop fallback |
| Index access | cost-based choice of index vs scan | rule-based indexed equality/range lookup plus predicate pushdown |
| Transactions | InnoDB WAL + rollback | 4 KB WAL pages + before-image rollback |
| CLI | `mysql` REPL, batch, `SOURCE` | `senkudb` REPL, batch, `SOURCE` |
| Studio | Workbench-style tabs and grid | Native egui studio, virtualized grid |
