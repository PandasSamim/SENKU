# DB Architect — RDBMS Lab & Visual ER Modeling Studio

Lightweight native desktop app (**Tauri v2 / Rust** backend + **React + TypeScript + Tailwind CSS** frontend) that connects directly to a local MySQL server. No mock data — every query runs against the real server.

## Phases 1–2 (current): Live MySQL bridge + reverse-engineered ER diagrams

- `connect_mysql(host, port, user, password, database)` — Rust/`sqlx` pool stored in Tauri managed state, probed with `SELECT VERSION()`.
- `list_databases()` — `SHOW DATABASES;`
- `execute_sql(query)` — SELECT-like statements return columns/rows (serialized by MySQL column type); DDL/DML return affected rows + last insert id; both include execution time in ms.

UI: connection bar (host/port/user/password/database), SQL editor (`Ctrl+Enter` to run), results table, status bar. Credentials are kept in memory only — never written to disk.

**ER Diagram tab (Phase 2):** `introspect_schema(database)` reverse-engineers `INFORMATION_SCHEMA` (tables/engines, columns incl. key flags, foreign keys with `DELETE_RULE`/`UPDATE_RULE`) and renders it on an `@xyflow/react` canvas with custom table nodes (engine badge, PK/FK/UQ badges, data types), FK edges, ELK auto-layout, and PNG/SVG export of the full diagram.

## Run

Prerequisites: Node 18+, Rust (MSVC toolchain on Windows), WebView2, and a MySQL server (default `localhost:3306`).

```powershell
npm install
npm run tauri dev
```

Production build:

```powershell
npm run tauri build
```

## Project layout

- `src/` — React UI (`components/ConnectionBar`, `SqlEditor`, `ResultsTable`; `lib/api.ts` typed Tauri calls; `lib/types.ts`)
- `src-tauri/src/db.rs` — `sqlx` MySQL pool + connection/query commands
- `src-tauri/src/introspect.rs` — `INFORMATION_SCHEMA` reverse engineering
- `src/lib/er/layout.ts` — schema → xyflow graph + ELK layout
- `src/components/er/` — table node, canvas, and ER view (toolbar/export)
- `src-tauri/src/lib.rs` — Tauri builder / command registration

## Roadmap

- Phase 3: Visual ER/EER designer → forward-engineered `CREATE TABLE` DDL
- Phase 4: CSV importer, user/storage-engine inspector, view & normalization helpers
