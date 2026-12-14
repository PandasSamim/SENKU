import { Fragment, memo, useEffect, useState } from "react";
import {
  Handle,
  Position,
  useUpdateNodeInternals,
  type NodeProps,
} from "@xyflow/react";
import type { ErNode } from "../../lib/er/layout";

function engineBadgeCls(engine: string | null): string {
  switch (engine?.toLowerCase()) {
    case "innodb":
      return "border-emerald-800 bg-emerald-950 text-emerald-300";
    case "myisam":
      return "border-amber-800 bg-amber-950 text-amber-300";
    case "memory":
      return "border-rose-800 bg-rose-950 text-rose-300";
    default:
      return "border-neutral-700 bg-neutral-800 text-neutral-300";
  }
}

/** Crisp vector key (lucide-style paths, stroke = currentColor). */
function KeyIcon({ className }: { className?: string }) {
  return (
    <svg aria-hidden="true" className={className ?? "h-3.5 w-3.5"} viewBox="0 0 24 24"
      fill="none" stroke="currentColor" strokeWidth={1.75} strokeLinecap="round" strokeLinejoin="round">
      <circle cx={7.5} cy={15.5} r={4.5} />
      <path d="m10.8 12.2 9.2-9.2" />
      <path d="M16 8l3 3" />
      <path d="M13 11l2.5 2.5" />
    </svg>
  );
}

/** Violet outline diamond for unique indexes. */
function UniqueIcon() {
  return (
    <svg aria-hidden="true" className="h-3 w-3" viewBox="0 0 24 24" fill="none"
      stroke="currentColor" strokeWidth={1.75} strokeLinejoin="round">
      <path d="M12 3l7 9-7 9-7-9z" />
    </svg>
  );
}

/** Neutral list/index-tree icon for standard indexes. */
function IndexIcon() {
  return (
    <svg aria-hidden="true" className="h-3 w-3" viewBox="0 0 24 24" fill="none"
      stroke="currentColor" strokeWidth={1.75} strokeLinecap="round">
      <path d="M9 6h11M9 12h11M9 18h11" />
      <circle cx={4.5} cy={6} r={1.25} fill="currentColor" stroke="none" />
      <circle cx={4.5} cy={12} r={1.25} fill="currentColor" stroke="none" />
      <circle cx={4.5} cy={18} r={1.25} fill="currentColor" stroke="none" />
    </svg>
  );
}

/** Tiny filled triangle chevron (collapsed = right, expanded = down). */
function ChevronIcon({ open }: { open: boolean }) {
  return (
    <svg aria-hidden="true" className="h-2.5 w-2.5" viewBox="0 0 10 10" fill="currentColor">
      <path d={open ? "M1 3l4 4 4-4z" : "M3 1l4 4-4 4z"} />
    </svg>
  );
}

function TableNode({ id, data }: NodeProps<ErNode>) {
  const { table, foreignKeyColumns } = data;
  const fkSet = new Set(foreignKeyColumns);
  const [collapsed, setCollapsed] = useState(false);
  const [indexesOpen, setIndexesOpen] = useState(false);
  const [triggersOpen, setTriggersOpen] = useState(false);
  const updateNodeInternals = useUpdateNodeInternals();

  useEffect(() => {
    updateNodeInternals(id);
  }, [id, collapsed, indexesOpen, triggersOpen, updateNodeInternals]);

  // Freshly loaded/reloaded tables always start with drawers collapsed.
  useEffect(() => {
    setIndexesOpen(false);
    setTriggersOpen(false);
  }, [table.name]);

  return (
    <div
      className={`w-60 overflow-hidden rounded-lg bg-[#0d0d0d] shadow-lg shadow-black/40 ${
        table.isWeak
          ? "border-2 border-dashed border-amber-300 shadow-[0_0_0_4px_rgba(251,191,36,0.18),0_10px_15px_rgba(0,0,0,0.4)]"
          : "border border-neutral-800"
      }`}
    >
      <div className="relative flex items-center gap-2 border-b border-neutral-800 bg-[#161616] px-3 py-2">
        <svg aria-hidden="true" className="h-3.5 w-3.5 shrink-0 text-neutral-400" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={2}>
          <rect x={3} y={3} width={18} height={18} rx={2} />
          <path d="M3 9h18M3 15h18M9 3v18" />
        </svg>
        <span
          className="min-w-0 flex-1 truncate text-sm font-bold text-white"
          title={table.name}
        >
          {table.name}
        </span>
        <span
          className={`shrink-0 rounded border px-1.5 py-px font-mono text-[10px] font-semibold ${engineBadgeCls(
            table.engine,
          )}`}
          title="Storage engine"
        >
          {table.engine ?? "—"}
        </span>
        <button
          type="button"
          className="nodrag shrink-0 rounded px-1 text-[10px] leading-none text-neutral-300 hover:text-white"
          title={collapsed ? "Expand" : "Collapse"}
          onClick={() => setCollapsed((c) => !c)}
        >
          <ChevronIcon open={!collapsed} />
        </button>
        {collapsed &&
          table.columns.map((col) => (
            <Fragment key={col.name}>
              <Handle
                type="target"
                position={Position.Left}
                id={`col-${col.name}-left`}
                className="opacity-0 pointer-events-none"
                style={{ top: "50%" }}
                isConnectable={false}
              />
              <Handle
                type="source"
                position={Position.Right}
                id={`col-${col.name}-right`}
                className="opacity-0 pointer-events-none"
                style={{ top: "50%" }}
                isConnectable={false}
              />
            </Fragment>
          ))}
      </div>

      {!collapsed && (
        <>
          {table.columns.length === 0 ? (
            <div className="px-3 py-[3px] text-[12px] italic leading-5 text-neutral-500">
              No columns
            </div>
          ) : (
            <ul>
              {table.columns.map((col) => {
                const key = col.columnKey.toUpperCase();
                const isPk =
                  key === "PRI" || table.primaryKey.includes(col.name);
                const isFk = fkSet.has(col.name);
                const isAi = col.extra
                  .toLowerCase()
                  .includes("auto_increment");
                const checks = col.checks ?? [];
                return (
                  <li
                    key={col.name}
                    className={`relative flex items-center gap-1.5 border-b border-neutral-800 px-2 py-[3px] leading-5 hover:bg-neutral-800/70 last:border-b-0 ${
                      isFk ? "bg-red-950/40" : ""
                    }`}
                  >
                    <Handle
                      type="target"
                      position={Position.Left}
                      id={`col-${col.name}-left`}
                      className="opacity-0 !h-2 !w-2 !border-0 !bg-transparent"
                    />
                    <Handle
                      type="source"
                      position={Position.Right}
                      id={`col-${col.name}-right`}
                      className="opacity-0 !h-2 !w-2 !border-0 !bg-transparent"
                    />
                    <span className="flex w-5 shrink-0 items-center justify-center leading-none">
                      {isPk ? (
                        <span title="Primary Key" className="text-amber-400">
                          <KeyIcon />
                        </span>
                      ) : isFk ? (
                        <span title="Foreign Key" className="text-[11px] text-red-400">
                          ◆
                        </span>
                      ) : !col.isNullable ? (
                        <span title="NOT NULL" className="text-[10px] text-neutral-200">
                          ◆
                        </span>
                      ) : (
                        <span title="Nullable" className="text-[10px] text-neutral-500">
                          ◇
                        </span>
                      )}
                    </span>
                    <span
                      className="min-w-0 truncate font-mono text-[12px] text-neutral-100"
                      title={`${col.name} ${col.columnType}${col.isNullable ? "" : " NOT NULL"}${checks.length > 0 ? `\nCHECK: ${checks.map((c) => c.checkClause).join("; ")}` : ""}`}
                    >
                      {col.name}
                    </span>
                    <span className="shrink-0 font-mono text-[11px] text-neutral-400">
                      {col.columnType.toUpperCase()}
                    </span>
                    {isAi && (
                      <span
                        title="Auto increment"
                        className="shrink-0 font-mono text-[10px] text-neutral-500"
                      >
                        AI
                      </span>
                    )}
                    {checks.length > 0 && (
                      <span
                        title={checks
                          .map((c) => `${c.constraintName}: ${c.checkClause}`)
                          .join("\n")}
                        className="shrink-0 font-mono text-[10px] font-semibold text-rose-300"
                      >
                        CHK
                      </span>
                    )}
                  </li>
                );
              })}
            </ul>
          )}

          <button
            type="button"
            onClick={() => setIndexesOpen((o) => !o)}
            className="nodrag flex w-full items-center gap-1.5 border-t border-neutral-800 bg-[#111111] px-3 py-1.5 text-left text-[11px] font-medium text-neutral-400 hover:text-neutral-100"
          >
            <span className="text-[9px]"><ChevronIcon open={indexesOpen} /></span> Indexes
            <span className="text-neutral-600">({table.indexes.length})</span>
          </button>
          {indexesOpen && (
            <ul className="border-t border-neutral-800/60 bg-black/40">
              {table.indexes.length === 0 ? (
                <li className="px-3 py-1 text-[11px] italic text-neutral-500">
                  No indexes
                </li>
              ) : (
                table.indexes.map((idx) => {
                  const singleColumn =
                    idx.columns.length === 1 ? idx.columns[0] : null;
                  const label =
                    singleColumn !== null && idx.indexName === singleColumn
                      ? idx.indexName
                      : `${idx.indexName} (${idx.columns.join(", ")})`;
                  return (
                    <li
                      key={idx.indexName}
                      className="flex items-center gap-1.5 px-3 py-1 font-mono text-[11px] text-neutral-300"
                    >
                      {idx.indexName === "PRIMARY" ? (
                        <span
                          title="Primary key index"
                          className="text-amber-400"
                        >
                          <KeyIcon />
                        </span>
                      ) : idx.unique ? (
                        <span title="Unique index" className="text-violet-400">
                          <UniqueIcon />
                        </span>
                      ) : (
                        <span className="text-neutral-400"><IndexIcon /></span>
                      )}
                      <span className="truncate" title={label}>
                        {label}
                      </span>
                      {idx.unique && idx.indexName !== "PRIMARY" && (
                        <span className="shrink-0 text-[9px] font-semibold text-neutral-300">
                          UNIQUE
                        </span>
                      )}
                    </li>
                  );
                })
              )}
            </ul>
          )}

          {table.triggers.length > 0 && (
            <>
              <button
                type="button"
                onClick={() => setTriggersOpen((o) => !o)}
                className="nodrag flex w-full items-center gap-1.5 border-t border-neutral-800 bg-[#111111] px-3 py-1.5 text-left text-[11px] font-medium text-neutral-400 hover:text-neutral-100"
              >
                <span className="text-[9px]"><ChevronIcon open={triggersOpen} /></span>{" "}
                Triggers
                <span className="text-neutral-600">({table.triggers.length})</span>
              </button>
              {triggersOpen && (
                <ul className="border-t border-neutral-800/60 bg-black/40">
                  {table.triggers.map((t) => (
                    <li
                      key={t.triggerName}
                      title={t.actionStatement}
                      className="flex items-center gap-1.5 px-3 py-1 font-mono text-[11px] text-neutral-300"
                    >
                      <span className="text-rose-300">◆</span>
                      <span className="truncate">{t.triggerName}</span>
                      <span className="ml-auto shrink-0 uppercase text-neutral-500">
                        {t.timing} {t.event}
                      </span>
                    </li>
                  ))}
                </ul>
              )}
            </>
          )}
        </>
      )}
    </div>
  );
}

export default memo(TableNode);
