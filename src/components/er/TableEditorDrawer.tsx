import { useEffect, useState } from "react";
import type { ColumnInfo, TableInfo } from "../../lib/types";

interface TableEditorDrawerProps {
  table: TableInfo;
  tableNames: string[];
  onClose: () => void;
  onApply: (
    updated: TableInfo,
    originalName: string,
    columnRenames: Record<string, string>,
  ) => void;
  onDelete: (name: string) => void;
}

const TYPE_PRESETS = [
  "INT",
  "VARCHAR(100)",
  "DECIMAL(10,2)",
  "DATE",
  "TEXT",
  "BOOLEAN",
] as const;

const inputCls =
  "w-full rounded-md border border-neutral-800 bg-black px-2 py-1.5 text-xs text-neutral-100 focus:border-emerald-600 focus:outline-none";
const chipBase =
  "rounded border px-1.5 py-0.5 font-mono text-[10px] font-semibold";
const iconBtnCls =
  "rounded border border-neutral-800 px-1.5 py-1 text-[10px] leading-none text-neutral-400 hover:text-neutral-100 disabled:opacity-30";

function uniqueIndexName(tableName: string, columnName: string): string {
  return `uk_${tableName}_${columnName}`.slice(0, 64);
}

function nextColumnName(columns: ColumnInfo[]): string {
  let n = 1;
  while (columns.some((c) => c.name === `col_${n}`)) n += 1;
  return `col_${n}`;
}

/**
 * Keeps primaryKey/indexes/columnKey synchronized with column flags:
 * PK columns rebuild the PRIMARY index, single-column unique indexes
 * map to columnKey "UNI" (unless PK), dangling index columns drop out.
 */
function syncTableMeta(table: TableInfo): TableInfo {
  const columns = table.columns.map((c, i) => ({
    ...c,
    ordinalPosition: i + 1,
  }));
  const names = new Set(columns.map((c) => c.name));
  const primaryKey = columns
    .filter((c) => c.columnKey.toUpperCase() === "PRI")
    .map((c) => c.name);
  const indexes = table.indexes
    .filter((i) => i.indexName !== "PRIMARY")
    .map((i) => ({
      ...i,
      columns: i.columns.filter((c) => names.has(c)),
    }))
    .filter((i) => i.columns.length > 0);
  if (primaryKey.length > 0) {
    indexes.unshift({
      indexName: "PRIMARY",
      columns: primaryKey,
      unique: true,
      indexType: "BTREE",
    });
  }
  const synced = columns.map((c) => {
    if (c.columnKey.toUpperCase() === "PRI") return c;
    const hasUq = indexes.some(
      (i) => i.unique && i.columns.length === 1 && i.columns[0] === c.name,
    );
    if (hasUq) return { ...c, columnKey: "UNI" };
    return {
      ...c,
      columnKey: c.columnKey.toUpperCase() === "UNI" ? "" : c.columnKey,
    };
  });
  return { ...table, columns: synced, primaryKey, indexes };
}

export default function TableEditorDrawer({
  table,
  tableNames,
  onClose,
  onApply,
  onDelete,
}: TableEditorDrawerProps) {
  const [draft, setDraft] = useState<TableInfo>(table);
  const [renames, setRenames] = useState<Record<string, string>>({});
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [entered, setEntered] = useState(false);

  useEffect(() => {
    const r = requestAnimationFrame(() => setEntered(true));
    return () => cancelAnimationFrame(r);
  }, []);

  function patchColumn(index: number, patch: Partial<ColumnInfo>) {
    setDraft((prev) =>
      syncTableMeta({
        ...prev,
        columns: prev.columns.map((c, i) =>
          i === index ? { ...c, ...patch } : c,
        ),
      }),
    );
  }

  function renameColumn(index: number, nextName: string) {
    const oldName = draft.columns[index].name;
    if (oldName !== nextName) {
      setRenames((r) => ({ ...r, [oldName]: nextName }));
    }
    setDraft(
      syncTableMeta({
        ...draft,
        columns: draft.columns.map((c, i) => {
          const renamed: ColumnInfo =
            i === index ? { ...c, name: nextName } : c;
          return {
            ...renamed,
            checks: renamed.checks.map((chk) => ({
              ...chk,
              checkClause: chk.checkClause
                .split(`\`${oldName}\``)
                .join(`\`${nextName}\``),
            })),
          };
        }),
        indexes: draft.indexes.map((idx) => ({
          ...idx,
          columns: idx.columns.map((cn) =>
            cn === oldName ? nextName : cn,
          ),
        })),
      }),
    );
  }

  function togglePk(index: number, col: ColumnInfo) {
    const on = col.columnKey.toUpperCase() !== "PRI";
    patchColumn(index, { columnKey: on ? "PRI" : "" });
  }

  function hasUniqueSingle(col: ColumnInfo): boolean {
    return draft.indexes.some(
      (i) =>
        i.unique && i.columns.length === 1 && i.columns[0] === col.name,
    );
  }

  function toggleUq(col: ColumnInfo) {
    const existing = draft.indexes.find(
      (i) =>
        i.unique && i.columns.length === 1 && i.columns[0] === col.name,
    );
    setDraft((prev) =>
      syncTableMeta({
        ...prev,
        indexes: existing
          ? prev.indexes.filter((i) => i !== existing)
          : [
              ...prev.indexes,
              {
                indexName: uniqueIndexName(prev.name, col.name),
                columns: [col.name],
                unique: true,
                indexType: "BTREE",
              },
            ],
      }),
    );
  }

  function toggleAi(index: number, col: ColumnInfo) {
    const hasAi = col.extra.toLowerCase().includes("auto_increment");
    const extra = hasAi
      ? col.extra.replace(/\s*auto_increment/gi, "").trim()
      : `${col.extra} auto_increment`.trim();
    patchColumn(index, { extra });
  }

  function setCheck(index: number, col: ColumnInfo, value: string) {
    patchColumn(index, {
      checks:
        value.trim() === ""
          ? []
          : [
              {
                constraintName:
                  col.checks[0]?.constraintName ??
                  `chk_${draft.name}_${col.name}`,
                checkClause: value,
              },
            ],
    });
  }

  function moveColumn(index: number, dir: -1 | 1) {
    const j = index + dir;
    if (j < 0 || j >= draft.columns.length) return;
    const columns = [...draft.columns];
    [columns[index], columns[j]] = [columns[j], columns[index]];
    setDraft((prev) => syncTableMeta({ ...prev, columns }));
  }

  function deleteColumn(index: number) {
    setDraft((prev) =>
      syncTableMeta({
        ...prev,
        columns: prev.columns.filter((_, i) => i !== index),
      }),
    );
  }

  function addColumn() {
    const col: ColumnInfo = {
      name: nextColumnName(draft.columns),
      columnType: "VARCHAR(100)",
      isNullable: true,
      columnKey: "",
      extra: "",
      ordinalPosition: draft.columns.length + 1,
      checks: [],
    };
    setDraft((prev) =>
      syncTableMeta({ ...prev, columns: [...prev.columns, col] }),
    );
  }

  const names = draft.columns.map((c) => c.name);
  const invalid =
    draft.name.trim() === "" ||
    (draft.name !== table.name && tableNames.includes(draft.name)) ||
    names.some((n) => n.trim() === "") ||
    draft.columns.some((c) => c.columnType.trim() === "") ||
    new Set(names).size !== names.length;

  const chipCls = (active: boolean, activeCls: string) =>
    `${chipBase} ${
      active
        ? activeCls
        : "border-neutral-800 bg-black text-neutral-500 hover:border-neutral-700 hover:text-neutral-300"
    }`;

  return (
    <aside
      className={`fixed inset-y-0 right-0 z-40 flex w-full max-w-[380px] sm:w-[380px] flex-col border-l border-neutral-800 bg-[#090909] shadow-2xl transition-transform duration-200 ${
        entered ? "translate-x-0" : "translate-x-full"
      }`}
    >
      <div className="flex items-center justify-between border-b border-neutral-800 px-4 py-3">
        <div className="min-w-0">
          <p className="text-[11px] font-medium uppercase tracking-wide text-neutral-500">
            Edit Table
          </p>
          <h2 className="truncate text-sm font-semibold text-neutral-100">
            {table.name}
          </h2>
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label="Close editor"
          className="shrink-0 rounded-md px-2 py-1 text-neutral-400 hover:bg-white/5 hover:text-neutral-100"
        >
          ✕
        </button>
      </div>

      <div className="flex-1 space-y-4 overflow-y-auto p-3">
        <label className="block">
          <span className="mb-1 block text-[11px] font-medium uppercase tracking-wide text-neutral-400">
            Table name
          </span>
          <input
            className={inputCls}
            value={draft.name}
            onChange={(e) =>
              setDraft((prev) => ({ ...prev, name: e.target.value }))
            }
            spellCheck={false}
          />
        </label>

        <label className="flex cursor-pointer items-center gap-2 text-xs text-neutral-300">
          <input
            type="checkbox"
            className="h-3.5 w-3.5 accent-amber-400"
            checked={draft.isWeak ?? false}
            onChange={(e) =>
              setDraft((prev) => ({ ...prev, isWeak: e.target.checked }))
            }
          />
          Weak Entity (double dashed outline)
        </label>

        <div>
          <div className="mb-2 flex items-center justify-between">
            <h3 className="text-[11px] font-medium uppercase tracking-wide text-neutral-400">
              Columns ({draft.columns.length})
            </h3>
            <button
              type="button"
              onClick={addColumn}
              className="rounded-md border border-neutral-800 px-2 py-1 text-[11px] font-medium text-neutral-300 hover:bg-white/5"
            >
              + Add column
            </button>
          </div>

          <div className="space-y-2">
            {draft.columns.map((col, i) => {
              const preset = TYPE_PRESETS.find(
                (p) => p === col.columnType.toUpperCase(),
              );
              const isPk = col.columnKey.toUpperCase() === "PRI";
              const hasUq =
                col.columnKey.toUpperCase() === "UNI" || hasUniqueSingle(col);
              const isAi = col.extra
                .toLowerCase()
                .includes("auto_increment");
              return (
                <div
                  key={i}
                  className="space-y-2 rounded-md border border-neutral-800 bg-[#111111] p-2"
                >
                  <div className="flex items-center gap-1.5">
                    <input
                      className={`${inputCls} min-w-0 flex-1`}
                      value={col.name}
                      onChange={(e) => renameColumn(i, e.target.value)}
                      spellCheck={false}
                      aria-label="Column name"
                    />
                    <select
                      className="w-32 shrink-0 rounded-md border border-neutral-800 bg-black px-1.5 py-1.5 text-xs text-neutral-200 focus:border-emerald-600 focus:outline-none"
                      value={preset ?? "__custom__"}
                      onChange={(e) => {
                        if (e.target.value === "__custom__") {
                          // Seed a non-preset initial value so the derived
                          // "__custom__" select state sticks and the text
                          // input below mounts; then focus it.
                          patchColumn(i, { columnType: "VARCHAR(50)" });
                          requestAnimationFrame(() => {
                            const el = document.getElementById(
                              `custom-type-${i}`,
                            ) as HTMLInputElement | null;
                            el?.focus();
                            el?.select();
                          });
                        } else {
                          patchColumn(i, { columnType: e.target.value });
                        }
                      }}
                      aria-label="Column type"
                    >
                      {TYPE_PRESETS.map((p) => (
                        <option key={p} value={p}>
                          {p}
                        </option>
                      ))}
                      <option value="__custom__">Custom…</option>
                    </select>
                    <div className="flex shrink-0 gap-0.5">
                      <button
                        type="button"
                        className={iconBtnCls}
                        disabled={i === 0}
                        onClick={() => moveColumn(i, -1)}
                        title="Move up"
                      >
                        ↑
                      </button>
                      <button
                        type="button"
                        className={iconBtnCls}
                        disabled={i === draft.columns.length - 1}
                        onClick={() => moveColumn(i, 1)}
                        title="Move down"
                      >
                        ↓
                      </button>
                      <button
                        type="button"
                        className={iconBtnCls}
                        disabled={draft.columns.length <= 1}
                        onClick={() => deleteColumn(i)}
                        title="Delete column"
                      >
                        ✕
                      </button>
                    </div>
                  </div>

                  {!preset && (
                    <input
                      id={`custom-type-${i}`}
                      className={inputCls}
                      value={col.columnType}
                      onChange={(e) =>
                        patchColumn(i, { columnType: e.target.value })
                      }
                      placeholder="Custom type e.g. BIGINT UNSIGNED"
                      spellCheck={false}
                      aria-label="Custom column type"
                    />
                  )}

                  <div className="flex flex-wrap gap-1">
                    <button
                      type="button"
                      aria-pressed={isPk}
                      className={chipCls(
                        isPk,
                        "border-amber-500/70 bg-amber-950/50 text-amber-300",
                      )}
                      onClick={() => togglePk(i, col)}
                    >
                      PK
                    </button>
                    <button
                      type="button"
                      aria-pressed={!col.isNullable}
                      className={chipCls(
                        !col.isNullable,
                        "border-cyan-500/70 bg-cyan-950/50 text-cyan-300",
                      )}
                      onClick={() =>
                        patchColumn(i, { isNullable: !col.isNullable })
                      }
                    >
                      NN
                    </button>
                    <button
                      type="button"
                      aria-pressed={hasUq}
                      className={chipCls(
                        hasUq,
                        "border-violet-500/70 bg-violet-950/50 text-violet-300",
                      )}
                      onClick={() => toggleUq(col)}
                    >
                      UQ
                    </button>
                    <button
                      type="button"
                      aria-pressed={isAi}
                      className={chipCls(
                        isAi,
                        "border-emerald-500/70 bg-emerald-950/50 text-emerald-300",
                      )}
                      onClick={() => toggleAi(i, col)}
                    >
                      AI
                    </button>
                  </div>

                  <input
                    className={inputCls}
                    value={col.checks[0]?.checkClause ?? ""}
                    onChange={(e) => setCheck(i, col, e.target.value)}
                    placeholder="CHECK (col >= 0) — optional"
                    spellCheck={false}
                  />
                </div>
              );
            })}
          </div>
        </div>
      </div>

      <div className="flex items-center gap-2 border-t border-neutral-800 p-3">
        <button
          type="button"
          className={
            confirmDelete
              ? "rounded-md bg-red-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-red-500"
              : "rounded-md border border-red-900 px-3 py-1.5 text-xs font-medium text-red-300 hover:bg-red-950/50"
          }
          onClick={() => {
            if (confirmDelete) onDelete(table.name);
            else setConfirmDelete(true);
          }}
        >
          {confirmDelete ? "Confirm delete?" : "Delete table"}
        </button>
        <span className="ml-auto flex gap-2">
          <button
            type="button"
            className="rounded-md px-3 py-1.5 text-xs font-medium text-neutral-300 hover:bg-white/5"
            onClick={onClose}
          >
            Cancel
          </button>
          <button
            type="button"
            className="rounded-md bg-emerald-600 px-3.5 py-1.5 text-xs font-medium text-white hover:bg-emerald-500 disabled:cursor-not-allowed disabled:opacity-40"
            disabled={invalid}
            onClick={() => onApply(draft, table.name, renames)}
          >
            Apply
          </button>
        </span>
      </div>
    </aside>
  );
}
