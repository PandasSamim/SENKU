import { useState, type ReactNode } from "react";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { writeTextFile } from "@tauri-apps/plugin-fs";

interface ForwardEngineerModalProps {
  sql: string;
  database: string;
  connected: boolean;
  onClose: () => void;
  onExecute: (sql: string) => Promise<number>;
}

const KEYWORDS = new Set([
  "CREATE TABLE",
  "ALTER TABLE",
  "ADD CONSTRAINT",
  "PRIMARY KEY",
  "UNIQUE KEY",
  "CONSTRAINT",
  "FOREIGN KEY",
  "REFERENCES",
  "ON DELETE",
  "ON UPDATE",
  "CHECK",
  "NOT NULL",
  "AUTO_INCREMENT",
  "DEFAULT NULL",
  "ENGINE",
  "CHARSET",
]);

const KEYWORD_RE =
  /(\bCREATE TABLE\b|\bALTER TABLE\b|\bADD CONSTRAINT\b|\bPRIMARY KEY\b|\bUNIQUE KEY\b|\bCONSTRAINT\b|\bFOREIGN KEY\b|\bREFERENCES\b|\bON DELETE\b|\bON UPDATE\b|\bCHECK\b|\bNOT NULL\b|\bAUTO_INCREMENT\b|\bDEFAULT NULL\b|\bENGINE\b|\bCHARSET\b)/g;

function errMsg(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

function renderSql(sql: string): ReactNode[] {
  return sql.split("\n").map((line, i) => {
    if (line.trim().startsWith("--")) {
      return (
        <div key={i} className="italic text-neutral-500">
          {line || "\u00a0"}
        </div>
      );
    }
    const parts = line.split(KEYWORD_RE);
    return (
      <div key={i}>
        {parts.map((part, j) => (
          <span
            key={j}
            className={
              KEYWORDS.has(part.trim())
                ? "font-semibold text-neutral-100"
                : undefined
            }
          >
            {part}
          </span>
        ))}
        {line === "" ? "\u00a0" : null}
      </div>
    );
  });
}

export default function ForwardEngineerModal({
  sql,
  database,
  connected,
  onClose,
  onExecute,
}: ForwardEngineerModalProps) {
  const [copied, setCopied] = useState(false);
  const [msg, setMsg] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [executing, setExecuting] = useState(false);

  async function handleCopy() {
    setErr(null);
    try {
      await navigator.clipboard.writeText(sql);
    } catch {
      const ta = document.createElement("textarea");
      ta.value = sql;
      document.body.appendChild(ta);
      ta.select();
      document.execCommand("copy");
      ta.remove();
    }
    setCopied(true);
    window.setTimeout(() => setCopied(false), 2000);
  }

  async function handleDownload() {
    setErr(null);
    setMsg(null);
    try {
      const path = await saveDialog({
        defaultPath: `forward-engineer-${database || "model"}.sql`,
        filters: [{ name: "SQL Script", extensions: ["sql"] }],
      });
      if (!path) return;
      await writeTextFile(path, sql);
      setMsg(`Saved: ${path}`);
    } catch (e) {
      setErr(errMsg(e));
    }
  }

  async function handleExecute() {
    setExecuting(true);
    setErr(null);
    setMsg(null);
    try {
      const n = await onExecute(sql);
      setMsg(
        `Executed ${n} statement(s)${database ? ` on ${database}` : ""}.`,
      );
    } catch (e) {
      setErr(errMsg(e));
    } finally {
      setExecuting(false);
    }
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60"
      onClick={onClose}
    >
      <div
        className="flex max-h-[85vh] w-[calc(100vw-2rem)] max-w-[760px] overflow-y-auto flex-col rounded-lg border border-neutral-800 bg-[#090909] shadow-2xl"
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-label="Forward engineer preview"
      >
        <div className="flex items-center justify-between border-b border-neutral-800 px-4 py-3">
          <div>
            <h2 className="text-sm font-semibold text-neutral-100">
              Forward Engineer — DDL Preview
            </h2>
            <p className="text-[11px] text-neutral-500">
              {database ? `Database: ${database} · ` : ""}
              Review before executing on the active server.
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close"
            className="shrink-0 rounded-md px-2 py-1 text-neutral-400 hover:bg-white/5 hover:text-neutral-100"
          >
            ✕
          </button>
        </div>

        <pre className="min-h-0 flex-1 overflow-auto bg-black p-4 font-mono text-[12px] leading-relaxed text-neutral-200">
          {renderSql(sql)}
        </pre>

        {msg && (
          <p className="whitespace-pre-wrap break-words border-t border-emerald-900 bg-emerald-950/40 px-4 py-2 text-xs text-emerald-300">
            {msg}
          </p>
        )}
        {err && (
          <p className="whitespace-pre-wrap break-words border-t border-red-900 bg-red-950/40 px-4 py-2 font-mono text-xs text-red-300">
            {err}
          </p>
        )}

        <div className="flex flex-wrap items-center gap-2 border-t border-neutral-800 px-4 py-3">
          <button
            type="button"
            disabled={executing}
            onClick={() => void handleCopy()}
            className="rounded-md border border-neutral-800 px-3 py-1.5 text-xs font-medium text-neutral-200 hover:bg-white/5 disabled:opacity-40"
          >
            {copied ? "Copied ✓" : "Copy SQL"}
          </button>
          <button
            type="button"
            disabled={executing}
            onClick={() => void handleDownload()}
            className="rounded-md border border-neutral-800 px-3 py-1.5 text-xs font-medium text-neutral-200 hover:bg-white/5 disabled:opacity-40"
          >
            Download .sql
          </button>
          <span className="ml-auto flex gap-2">
            <button
              type="button"
              onClick={onClose}
              className="rounded-md px-3 py-1.5 text-xs font-medium text-neutral-300 hover:bg-white/5"
            >
              Close
            </button>
            {connected && (
              <button
                type="button"
                disabled={executing}
                onClick={() => void handleExecute()}
                className="rounded-md bg-emerald-600 px-3.5 py-1.5 text-xs font-medium text-white hover:bg-emerald-500 disabled:cursor-not-allowed disabled:opacity-40"
              >
                {executing ? "Executing…" : "Execute on Active DB"}
              </button>
            )}
          </span>
        </div>
      </div>
    </div>
  );
}
