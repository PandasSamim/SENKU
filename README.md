# DB Architect

**DB Architect** is a lightweight native desktop application for designing,
reverse-engineering, and forward-engineering MySQL database schemas —
built with **Tauri v2 (Rust)** and **React + TypeScript + Tailwind CSS**.
It opens directly into a full-screen, pure-black ER diagram workspace and
works entirely against a live local MySQL server — no mock data, ever.

## Features

- **MySQL Reverse Engineering** — connect to any reachable MySQL server
  (default `localhost:3306`); `INFORMATION_SCHEMA` is introspected for
  tables, storage engines, columns, keys, checks, indexes, triggers,
  and foreign keys with their `ON DELETE`/`ON UPDATE` rules.
- **Interactive Crow's Foot ER canvas** — Workbench-style table cards
  (collapsible, with gold key / crimson diamond / hollow diamond row
  markers, CHECK badges, and expandable Indexes/Triggers footers),
  dashed orthogonal relationship lines with `||` / `|<` cardinalities
  and an amber `ISA` badge for specialization links, ELK auto-layout,
  blueprint grid, and edge-attached collapsing.
- **Visual ER/EER Designer** — add tables/columns (types, PK/NN/UQ/AI,
  CHECK expressions), rename/delete with automatic FK-reference updates,
  toggle Weak Entities (dashed double outline), and create
  relationships (`1:1`, `1:N`, `ISA`, existing or auto-created FK columns)
  from the toolbar modal or by clicking edges.
- **Forward Engineering** — a pure-Rust DDL compiler topologically sorts
  tables (parents first, cycles deferred to `ALTER TABLE … ADD CONSTRAINT`),
  emitting clean `CREATE TABLE` scripts previewed in a modal with
  Copy / Download `.sql` / **Execute on Active DB**.
- **Pure-Black UI & Print Export** — `#000000` canvas theme throughout,
  with **Dark** and **B&W Print** PNG/SVG exports (print variants render
  white cards, black ink, and sharp Crow's Foot markers for crisp
  black-and-white printing).

## Tech Stack

| Layer | Technology |
| --- | --- |
| Desktop shell | Tauri v2 (Rust backend, WebView2) |
| Database | MySQL via `sqlx` (connection pooling, `INFORMATION_SCHEMA`) |
| DDL compiler | Pure-Rust topological sorter + emitter (`forward_engineer.rs`) |
| Frontend | React 19, TypeScript, Vite, Tailwind CSS v4 |
| ER canvas | React Flow (`@xyflow/react` v13) + `elkjs` auto-layout |
| Export | `html-to-image` (PNG/SVG, dark & print themes) |

## Local Development

Prerequisites: Node 18+, Rust (MSVC toolchain on Windows), WebView2
(standard on Windows 11), and a reachable MySQL 8+/9 server.

```powershell
npm install
npm run tauri dev
```

Enter your MySQL credentials in the top bar (kept in memory only),
click **Connect**, pick a database, then **Open** to reverse-engineer
its schema onto the canvas. Credentials are never written to disk.

## Production Build

```powershell
npm run build
npm run tauri build
```

Installers are generated under
`src-tauri/target/release/bundle/` (`msi/` and `nsis/`), alongside the
standalone release binary in `src-tauri/target/release/`.

## Project Layout

- `src/` — React UI: `App` shell, `ConnectionBar`, `lib/api.ts` (typed
  Tauri calls), `lib/er/layout.ts` (ELK layout + channel routing),
  `components/er/` (canvas, table node/edge, editor drawer,
  relationship + forward-engineer modals)
- `src-tauri/src/db.rs` — MySQL pool + connection/query commands
- `src-tauri/src/introspect.rs` — `INFORMATION_SCHEMA` reverse engineering
- `src-tauri/src/forward_engineer.rs` — topological DDL compiler
- `src-tauri/src/lib.rs` — Tauri builder / command registration
