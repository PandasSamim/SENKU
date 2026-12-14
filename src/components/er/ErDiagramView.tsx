import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  getNodesBounds,
  ReactFlowProvider,
  useReactFlow,
  useViewportStore,
  type NodeChangeset,
} from "@xyflow/react";
import { invoke } from "@tauri-apps/api/core";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { writeFile, writeTextFile } from "@tauri-apps/plugin-fs";
import ErCanvas from "./ErCanvas";
import TableEditorDrawer from "./TableEditorDrawer";
import AddRelationshipModal from "./AddRelationshipModal";
import ForwardEngineerModal from "./ForwardEngineerModal";
import { executeSql, introspectSchema } from "../../lib/api";
import {
  layoutSchema,
  type ErEdge,
  type ErNode,
} from "../../lib/er/layout";
import type {
  ColumnInfo,
  ErModel,
  ForeignKeyInfo,
  SchemaSnapshot,
  TableInfo,
} from "../../lib/types";

interface ErDiagramViewProps {
  connected: boolean;
  database: string;
  schema: SchemaSnapshot | null;
  onSchemaLoaded: (schema: SchemaSnapshot | null) => void;
}

function errMsg(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/** Next free new_table_N name (new_table_1, new_table_2, ...). */
function nextTableName(tables: TableInfo[]): string {
  let n = 1;
  while (tables.some((t) => t.name === `new_table_${n}`)) n += 1;
  return `new_table_${n}`;
}

function makeNewTable(tables: TableInfo[]): TableInfo {
  return {
    name: nextTableName(tables),
    engine: "InnoDB",
    columns: [
      {
        name: "id",
        columnType: "int",
        isNullable: false,
        columnKey: "PRI",
        extra: "",
        ordinalPosition: 1,
        checks: [],
      },
    ],
    primaryKey: ["id"],
    indexes: [
      { indexName: "PRIMARY", columns: ["id"], unique: true, indexType: "BTREE" },
    ],
    triggers: [],
  };
}

const toolbarBtnCls =
  "flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-md px-2.5 py-1.5 text-xs font-medium text-neutral-300 hover:bg-white/5 disabled:cursor-not-allowed disabled:opacity-40";
const toolbarPrimaryCls = `${toolbarBtnCls} bg-emerald-600 text-white hover:bg-emerald-500`;

function ToolbarIcon({ d }: { d: string }) {
  return (
    <svg
      aria-hidden="true"
      className="h-3.5 w-3.5 shrink-0"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={2}
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d={d} />
    </svg>
  );
}

const ICONS = {
  plus: "M12 5v14M5 12h14",
  link: "M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71 M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71",
  open: "M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2z",
  save: "M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z M17 21v-8H7v8 M7 3v5h8",
  forward: "M6 4l14 8-14 8z",
  layout: "M3 3h7v7H3z M14 3h7v7h-7z M14 14h7v7h-7z M3 14h7v7H3z",
};

export default function ErDiagramView(props: ErDiagramViewProps) {
  return (
    <ReactFlowProvider>
      <ErDiagramViewInner {...props} />
    </ReactFlowProvider>
  );
}

function ErDiagramViewInner({
  connected,
  database,
  schema,
  onSchemaLoaded,
}: ErDiagramViewProps) {
  const { getNodes, fitView } = useReactFlow();
  const zoom = useViewportStore((s) => s.transform[2]);
  const [nodes, setNodes] = useState<ErNode[]>([]);
  const [edges, setEdges] = useState<ErEdge[]>([]);
  const [layoutKey, setLayoutKey] = useState(0);
  const [loading, setLoading] = useState(false);
  const [layouting, setLayouting] = useState(false);
  const [exporting, setExporting] = useState<"png" | "svg" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<{ text: string; ok: boolean } | null>(
    null,
  );

  // Success toasts auto-dismiss after 4s; errors/cancellations stay
  // until manually closed. Escape dismisses the status banner.
  useEffect(() => {
    if (!status?.ok) return;
    const t = window.setTimeout(() => setStatus(null), 4000);
    return () => window.clearTimeout(t);
  }, [status]);

  useEffect(() => {
    if (!status) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setStatus(null);
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [status]);
  const [saveMenu, setSaveMenu] = useState<{ top: number; left: number } | null>(null);
  const saveButtonRef = useRef<HTMLButtonElement>(null);
  const saveMenuRef = useRef<HTMLDivElement>(null);

  // Close the floating Save popover on outside click, Escape, resize, or scroll
  // (its fixed position is measured from the button, so scrolling must dismiss it).
  useEffect(() => {
    if (!saveMenu) return;
    const close = () => setSaveMenu(null);
    const onMouseDown = (e: MouseEvent) => {
      const t = e.target as Node;
      if (saveMenuRef.current?.contains(t) || saveButtonRef.current?.contains(t)) return;
      close();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    document.addEventListener("mousedown", onMouseDown);
    document.addEventListener("keydown", onKey);
    window.addEventListener("resize", close);
    window.addEventListener("scroll", close, true);
    return () => {
      document.removeEventListener("mousedown", onMouseDown);
      document.removeEventListener("keydown", onKey);
      window.removeEventListener("resize", close);
      window.removeEventListener("scroll", close, true);
    };
  }, [saveMenu !== null]);

  function toggleSaveMenu() {
    if (saveMenu) {
      setSaveMenu(null);
      return;
    }
    const rect = saveButtonRef.current?.getBoundingClientRect();
    if (!rect) return;
    setSaveMenu({
      top: rect.bottom + 6,
      left: Math.min(rect.left, Math.max(0, window.innerWidth - 180)),
    });
  }
  // Draft EER model, synced from the loaded schema prop.
  const [model, setModel] = useState<ErModel | null>(schema);
  useEffect(() => {
    setModel(schema);
  }, [schema]);
  const [selectedTableName, setSelectedTableName] = useState<string | null>(
    null,
  );
  const [showRelModal, setShowRelModal] = useState(false);
  const [selectedEdgeId, setSelectedEdgeId] = useState<string | null>(null);
  const [showForwardModal, setShowForwardModal] = useState(false);
  const [forwardSql, setForwardSql] = useState("");
  const [forwardBusy, setForwardBusy] = useState(false);
  const wrapperRef = useRef<HTMLDivElement>(null);

  async function applyLayout(snap: SchemaSnapshot) {
    setLayouting(true);
    try {
      const graph = await layoutSchema(snap);
      setNodes(graph.nodes);
      setEdges(graph.edges);
      setLayoutKey((k) => k + 1);
    } catch (e) {
      setError(`Layout failed: ${errMsg(e)}`);
    } finally {
      setLayouting(false);
    }
  }

  // Rebuild positions when returning to this tab with a retained schema.
  useEffect(() => {
    if (schema) {
      void applyLayout(schema);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  function handleNewTable() {
    const current: ErModel = model ?? {
      database: database.trim(),
      tables: [],
      foreignKeys: [],
    };
    const next: ErModel = {
      ...current,
      tables: [...current.tables, makeNewTable(current.tables)],
    };
    setModel(next);
    onSchemaLoaded(next);
    void applyLayout(next);
  }

  function handleApplyTable(
    updated: TableInfo,
    originalName: string,
    columnRenames: Record<string, string>,
  ) {
    const base: ErModel = model ?? {
      database: database.trim(),
      tables: [],
      foreignKeys: [],
    };
    const tables = base.tables.map((t) =>
      t.name === originalName ? updated : t,
    );
    const foreignKeys = base.foreignKeys.map((fk) => {
      const next = { ...fk };
      if (next.table === originalName) next.table = updated.name;
      if (next.referencedTable === originalName)
        next.referencedTable = updated.name;
      for (const [from, to] of Object.entries(columnRenames)) {
        if (next.table === updated.name && next.column === from)
          next.column = to;
        if (
          next.referencedTable === updated.name &&
          next.referencedColumn === from
        )
          next.referencedColumn = to;
      }
      return next;
    });
    const nextModel: ErModel = {
      database: base.database,
      tables,
      foreignKeys,
    };
    setModel(nextModel);
    setSelectedTableName(updated.name);
    onSchemaLoaded(nextModel);
    void applyLayout(nextModel);
  }

  function handleDeleteTable(name: string) {
    if (!model) return;
    const nextModel: ErModel = {
      ...model,
      tables: model.tables.filter((t) => t.name !== name),
      foreignKeys: model.foreignKeys.filter(
        (fk) => fk.table !== name && fk.referencedTable !== name,
      ),
    };
    setModel(nextModel);
    setSelectedTableName(null);
    onSchemaLoaded(nextModel);
    void applyLayout(nextModel);
  }

  function handleCreateRelationship(
    fk: ForeignKeyInfo,
    autoColumn: ColumnInfo | null,
  ) {
    if (!model) return;
    const tables = model.tables.map((t) => {
      if (t.name !== fk.table || !autoColumn) return t;
      const isUnique = fk.relationshipType !== "1:N";
      const primaryKey =
        isUnique && !t.primaryKey.includes(autoColumn.name)
          ? [...t.primaryKey, autoColumn.name]
          : t.primaryKey;
      const indexes = [
        ...t.indexes.filter((i) => i.indexName !== "PRIMARY"),
        {
          indexName: `fk_${t.name}_${autoColumn.name}`,
          columns: [autoColumn.name],
          unique: isUnique,
          indexType: "BTREE",
        },
      ];
      if (primaryKey.length > 0) {
        indexes.unshift({
          indexName: "PRIMARY",
          columns: primaryKey,
          unique: true,
          indexType: "BTREE",
        });
      }
      return {
        ...t,
        columns: [...t.columns, autoColumn],
        primaryKey,
        indexes,
      };
    });
    const nextModel: ErModel = {
      ...model,
      tables,
      foreignKeys: [...model.foreignKeys, fk],
    };
    setModel(nextModel);
    setShowRelModal(false);
    onSchemaLoaded(nextModel);
    void applyLayout(nextModel);
  }

  function handleDeleteRelationship(data: {
    constraintName: string;
    table: string;
  }) {
    if (!model) return;
    const nextModel: ErModel = {
      ...model,
      foreignKeys: model.foreignKeys.filter(
        (fk) =>
          !(
            fk.constraintName === data.constraintName &&
            fk.table === data.table
          ),
      ),
    };
    setModel(nextModel);
    setSelectedEdgeId(null);
    onSchemaLoaded(nextModel);
    void applyLayout(nextModel);
  }

  async function handleForwardEngineer() {
    if (!model) return;
    setForwardBusy(true);
    setError(null);
    try {
      const sql = await invoke<string>("forward_engineer_ddl", { model });
      setForwardSql(sql);
      setShowForwardModal(true);
    } catch (e) {
      setError(`Forward engineer failed: ${errMsg(e)}`);
    } finally {
      setForwardBusy(false);
    }
  }

  async function handleExecuteDdl(sql: string): Promise<number> {
    const statements = sql
      .split(";\n")
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    for (const s of statements) {
      await executeSql(`${s};`);
    }
    return statements.length;
  }

  async function handleLoad() {
    if (database.trim() === "") {
      setError("Select a database first, then click Load Schema.");
      return;
    }
    setLoading(true);
    setError(null);
    setStatus(null);
    try {
      const snap = await introspectSchema(database.trim());
      onSchemaLoaded(snap);
      setSelectedTableName(null);
      setSelectedEdgeId(null);
      await applyLayout(snap);
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setLoading(false);
    }
  }

  function handleNodesChange(changes: NodeChangeset<ErNode>) {
    setNodes((nds) => changes.applyTo(nds));
  }

  async function handleExport(kind: "png" | "svg", theme: "dark" | "print") {
    const wrapper = wrapperRef.current;
    if (!wrapper || nodes.length === 0 || exporting) return;
    const viewportEl =
      wrapper.querySelector<HTMLElement>(".react-flow__viewport");
    if (!viewportEl) return;

    setExporting(kind);
    setError(null);
    setStatus(null);
    wrapper.classList.add("er-exporting");
    if (theme === "print") wrapper.classList.add("er-export-print");
    try {
      const nodes = getNodes();
      if (nodes.length === 0) return;

      const padding = 60;
      const bounds = getNodesBounds(nodes);
      const imageWidth = Math.ceil(bounds.width + padding * 2);
      const imageHeight = Math.ceil(bounds.height + padding * 2);
      const translateX = -bounds.x + padding;
      const translateY = -bounds.y + padding;

      const { toPng, toSvg } = await import("html-to-image");
      const exportOptions = {
        backgroundColor: theme === "print" ? "#ffffff" : "#000000",
        width: imageWidth,
        height: imageHeight,
        style: {
          width: `${imageWidth}px`,
          height: `${imageHeight}px`,
          transform: `translate(${translateX}px,${translateY}px) scale(1)`,
          transformOrigin: "0 0",
          backgroundImage:
            theme === "print"
              ? "none"
              : "linear-gradient(to right, #1a1a1a 1px, transparent 1px), linear-gradient(to bottom, #1a1a1a 1px, transparent 1px), linear-gradient(to right, rgba(38,38,38,0.6) 1px, transparent 1px), linear-gradient(to bottom, rgba(38,38,38,0.6) 1px, transparent 1px)",
          backgroundSize:
            theme === "print"
              ? "auto"
              : "24px 24px, 24px 24px, 120px 120px, 120px 120px",
        },
      };
      const dataUrl =
        kind === "png"
          ? await toPng(viewportEl, { ...exportOptions, pixelRatio: 2 })
          : await toSvg(viewportEl, exportOptions);

      // Capture done: stop hiding canvas chrome before the modal dialog.
      wrapper.classList.remove("er-exporting");
      wrapper.classList.remove("er-export-print");

      const path = await saveDialog({
        defaultPath: `er-diagram-${schema?.database ?? "schema"}${theme === "print" ? "-bw-print" : ""}.${kind}`,
        filters: [
          {
            name: kind === "png" ? "PNG Image" : "SVG Image",
            extensions: [kind],
          },
        ],
      });
      if (!path) {
        setStatus({ text: "Export cancelled — no file written.", ok: false });
        return;
      }

      if (kind === "png") {
        const bytes = new Uint8Array(
          await (await fetch(dataUrl)).arrayBuffer(),
        );
        await writeFile(path, bytes);
      } else {
        const svgText = await (await fetch(dataUrl)).text();
        await writeTextFile(path, svgText);
      }
      setStatus({ text: `Saved ${kind.toUpperCase()}: ${path}`, ok: true });
    } catch (e) {
      setError(`Export failed: ${errMsg(e)}`);
    } finally {
      wrapper.classList.remove("er-exporting");
      wrapper.classList.remove("er-export-print");
      setExporting(null);
      setSaveMenu(null);
    }
  }

  const selectedTableInfo =
    model?.tables.find((t) => t.name === selectedTableName) ?? null;
  const selectedEdgeData =
    edges.find((e) => e.id === selectedEdgeId)?.data ?? null;

  return (
    <section className="flex h-full flex-col bg-black">
      <div className="flex flex-wrap items-center gap-1.5 border-b border-neutral-800 bg-[#090909] px-3 py-1.5">
        <button
          type="button"
          className={toolbarPrimaryCls}
          disabled={!connected || loading || layouting}
          onClick={() => void handleLoad()}
        >
          <ToolbarIcon d={ICONS.open} /> {loading ? "Loading…" : "Open"}
        </button>
        <button
          type="button"
          className={toolbarBtnCls}
          disabled={loading || layouting || (!connected && schema === null)}
          onClick={handleNewTable}
          title="Add a blank table to the model"
        >
          <ToolbarIcon d={ICONS.plus} /> New Table
        </button>
        <button
          type="button"
          className={toolbarBtnCls}
          disabled={!model || loading || layouting}
          onClick={() => setShowRelModal(true)}
          title="Add a relationship"
        >
          <ToolbarIcon d={ICONS.link} /> Add Relationship
        </button>
        <div className="relative">
          <button
            ref={saveButtonRef}
            type="button"
            className={toolbarBtnCls}
            disabled={nodes.length === 0 || exporting !== null}
            onClick={toggleSaveMenu}
          >
            <ToolbarIcon d={ICONS.save} /> Save{" "}
            <span className="text-[9px]">▾</span>
          </button>
          {saveMenu &&
            createPortal(
              <div
                ref={saveMenuRef}
                className="fixed z-50 min-w-[190px] rounded-md border border-neutral-800 bg-[#111111] p-1 shadow-xl"
                style={{ top: saveMenu.top, left: saveMenu.left }}
              >
                <p className="px-2 pb-0.5 pt-1 text-[9px] font-semibold uppercase tracking-wide text-neutral-500">
                  Dark
                </p>
                <button
                  type="button"
                  className={`${toolbarBtnCls} w-full text-left`}
                  onClick={() => {
                    setSaveMenu(null);
                    void handleExport("png", "dark");
                  }}
                >
                  Export PNG (Dark)
                </button>
                <button
                  type="button"
                  className={`${toolbarBtnCls} w-full text-left`}
                  onClick={() => {
                    setSaveMenu(null);
                    void handleExport("svg", "dark");
                  }}
                >
                  Export SVG (Dark)
                </button>
                <div className="mx-2 my-1 border-t border-neutral-800" />
                <p className="px-2 pb-0.5 pt-1 text-[9px] font-semibold uppercase tracking-wide text-neutral-500">
                  B&W Print
                </p>
                <button
                  type="button"
                  className={`${toolbarBtnCls} w-full text-left`}
                  onClick={() => {
                    setSaveMenu(null);
                    void handleExport("png", "print");
                  }}
                >
                  Export PNG (B&W Print)
                </button>
                <button
                  type="button"
                  className={`${toolbarBtnCls} w-full text-left`}
                  onClick={() => {
                    setSaveMenu(null);
                    void handleExport("svg", "print");
                  }}
                >
                  Export SVG (B&W Print)
                </button>
              </div>,
              document.body,
            )}
        </div>
        <button
          type="button"
          className={toolbarBtnCls}
          disabled={!model || loading || layouting || forwardBusy}
          onClick={() => void handleForwardEngineer()}
          title="Generate CREATE TABLE DDL from the draft model"
        >
          <ToolbarIcon d={ICONS.forward} />{" "}
          {forwardBusy ? "Generating…" : "Forward Engineer"}
        </button>
        <button
          type="button"
          className={`${toolbarBtnCls} min-w-14 justify-center font-mono`}
          title="Fit view"
          disabled={nodes.length === 0}
          onClick={() => void fitView({ padding: 0.25, duration: 250 })}
        >
          {Math.round(zoom * 100)}%
        </button>
        <button
          type="button"
          className={toolbarBtnCls}
          disabled={!schema || loading || layouting}
          onClick={() => schema && void applyLayout(schema)}
        >
          <ToolbarIcon d={ICONS.layout} />{" "}
          {layouting ? "Laying out…" : "Auto-layout"}
        </button>
        <span className="ml-auto flex items-center gap-3">
          {schema && (
            <span className="whitespace-nowrap text-[11px] text-neutral-400">
              {schema.database ? `${schema.database}: ` : ""}
              {schema.tables.length} table(s) ·{" "}
              {schema.foreignKeys.length} FK column(s)
            </span>
          )}
          <span
            title="Crow's foot notation"
            className="flex items-center gap-1.5 rounded-full border border-neutral-800 bg-black px-2.5 py-1 text-[11px] font-medium text-neutral-300"
          >
            <svg
              width="18"
              height="10"
              viewBox="0 0 18 10"
              fill="none"
              stroke="currentColor"
              strokeWidth={1.5}
              className="text-neutral-400"
            >
              <path d="M1 1v8M5 1v8M9 5h8M9 5l8-4M9 5l8 4" />
            </svg>
            Crow's Foot
          </span>
        </span>
      </div>

      <div className="flex min-h-0 flex-1 flex-col">
        {error && (
          <div className="m-4 mb-0 flex items-start gap-3 whitespace-pre-wrap break-words rounded-md border border-red-900 bg-red-950/50 px-4 py-3 font-mono text-sm text-red-300">
            <span className="min-w-0 flex-1">{error}</span>
            <button
              type="button"
              aria-label="Dismiss"
              onClick={() => setError(null)}
              className="shrink-0 rounded px-1 leading-none text-current opacity-70 hover:opacity-100"
            >
              ✕
            </button>
          </div>
        )}

        {status && (
          <div
            className={`m-4 mb-0 flex items-start gap-3 whitespace-pre-wrap break-words rounded-md border px-4 py-3 text-sm ${
              status.ok
                ? "border-emerald-900 bg-emerald-950/50 text-emerald-300"
                : "border-neutral-800 bg-[#111111] text-neutral-300"
            }`}
          >
            <span className="min-w-0 flex-1">{status.text}</span>
            <button
              type="button"
              aria-label="Dismiss"
              onClick={() => setStatus(null)}
              className="shrink-0 rounded px-1 leading-none text-current opacity-70 hover:opacity-100"
            >
              ✕
            </button>
          </div>
        )}

        {loading ? (
          <div className="flex flex-1 items-center justify-center px-4 text-center text-sm text-neutral-400">
            Loading schema from INFORMATION_SCHEMA…
          </div>
        ) : !connected && schema === null ? (
          <div className="flex flex-1 items-center justify-center px-4 text-center text-sm text-neutral-500">
            Connect to MySQL first, then load a schema to draw its ER diagram.
          </div>
        ) : !schema ? (
          <div className="flex flex-1 items-center justify-center px-4 text-center text-sm text-neutral-500">
            Select a database and click “Open” to reverse-engineer its tables
            and foreign keys.
          </div>
        ) : schema.tables.length === 0 ? (
          <div className="flex flex-1 items-center justify-center px-4 text-center text-sm text-neutral-500">
            No base tables found in “{schema.database}”.
          </div>
        ) : (
          <div ref={wrapperRef} className="relative min-h-0 flex-1">
            <ErCanvas
              nodes={nodes}
              edges={edges}
              layoutKey={layoutKey}
              onNodesChange={handleNodesChange}
              onTableSelect={(name) => setSelectedTableName(name || null)}
              onRelationshipSelect={(id) => setSelectedEdgeId(id || null)}
            />
          </div>
        )}
      </div>

      {selectedTableInfo && (
        <TableEditorDrawer
          key={selectedTableInfo.name}
          table={selectedTableInfo}
          tableNames={model?.tables.map((t) => t.name) ?? []}
          onClose={() => setSelectedTableName(null)}
          onApply={handleApplyTable}
          onDelete={handleDeleteTable}
        />
      )}

      {showRelModal && model && (
        <AddRelationshipModal
          model={model}
          onClose={() => setShowRelModal(false)}
          onCreate={handleCreateRelationship}
        />
      )}

      {showForwardModal && (
        <ForwardEngineerModal
          sql={forwardSql}
          database={model?.database ?? database}
          connected={connected}
          onClose={() => setShowForwardModal(false)}
          onExecute={handleExecuteDdl}
        />
      )}

      {selectedEdgeData && (
        <div className="fixed bottom-5 left-1/2 z-40 flex -translate-x-1/2 items-center gap-3 rounded-full border border-neutral-800 bg-[#111111] py-1.5 pl-4 pr-1.5 shadow-2xl">
          <span className="font-mono text-[11px] text-neutral-300">
            {selectedEdgeData.table}.{selectedEdgeData.column} →{" "}
            {selectedEdgeData.referencedTable}.
            {selectedEdgeData.referencedColumn}
            <span className="text-neutral-500">
              {" "}
              · {selectedEdgeData.constraintName}
            </span>
          </span>
          <button
            type="button"
            className="rounded-full bg-red-600 px-3 py-1 text-[11px] font-medium text-white hover:bg-red-500"
            onClick={() => handleDeleteRelationship(selectedEdgeData)}
          >
            Delete relationship
          </button>
          <button
            type="button"
            aria-label="Dismiss"
            className="rounded-full px-2 py-1 text-neutral-400 hover:text-neutral-100"
            onClick={() => setSelectedEdgeId(null)}
          >
            ✕
          </button>
        </div>
      )}
    </section>
  );
}
