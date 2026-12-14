import { lazy, Suspense, useEffect, useState } from "react";
import ConnectionBar from "./components/ConnectionBar";
import { connectMysql, listDatabases } from "./lib/api";
import type { SchemaSnapshot } from "./lib/types";

function errMsg(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

// ELK + xyflow are only needed for the ER diagram; keep them out of the
// initial bundle.
const ErDiagramView = lazy(
  () => import("./components/er/ErDiagramView"),
);

export default function App() {
  const [host, setHost] = useState("localhost");
  const [port, setPort] = useState("3306");
  const [user, setUser] = useState("root");
  const [password, setPassword] = useState("");
  const [database, setDatabase] = useState("");
  const [databases, setDatabases] = useState<string[]>([]);

  const [connected, setConnected] = useState(false);
  const [serverVersion, setServerVersion] = useState<string | null>(null);
  const [connBusy, setConnBusy] = useState(false);

  const [schema, setSchema] = useState<SchemaSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);

  // Suppress the WebView2/Chromium default right-click menu app-wide
  // (canvas right-clicks remain available for panning/controls).
  useEffect(() => {
    const handleContextMenu = (e: MouseEvent) => e.preventDefault();
    window.addEventListener("contextmenu", handleContextMenu);
    return () => window.removeEventListener("contextmenu", handleContextMenu);
  }, []);

  async function handleConnect() {
    const portNum = Number(port);
    if (!Number.isInteger(portNum) || portNum < 1 || portNum > 65535) {
      setError("Port must be an integer between 1 and 65535.");
      return;
    }
    setConnBusy(true);
    setError(null);
    try {
      const info = await connectMysql({
        host: host.trim(),
        port: portNum,
        user,
        password,
        database: database.trim() === "" ? null : database.trim(),
      });
      setConnected(true);
      setServerVersion(info.serverVersion);
      if (info.currentDatabase) {
        setDatabase(info.currentDatabase);
      }
      try {
        setDatabases(await listDatabases());
      } catch (e) {
        setError(`Connected, but listing databases failed: ${errMsg(e)}`);
      }
    } catch (e) {
      setConnected(false);
      setServerVersion(null);
      setError(errMsg(e));
    } finally {
      setConnBusy(false);
    }
  }

  function handleDatabaseChange(value: string) {
    setDatabase(value);
    setSchema(null);
  }

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-black text-neutral-200">
      <ConnectionBar
        host={host}
        port={port}
        user={user}
        password={password}
        database={database}
        databases={databases}
        connected={connected}
        busy={connBusy}
        onHostChange={setHost}
        onPortChange={setPort}
        onUserChange={setUser}
        onPasswordChange={setPassword}
        onDatabaseChange={handleDatabaseChange}
        onConnect={handleConnect}
      />

      <div className="min-h-0 flex-1">
        <Suspense
          fallback={
            <div className="flex h-full items-center justify-center text-sm text-neutral-400">
              Loading ER editor…
            </div>
          }
        >
          <ErDiagramView
            connected={connected}
            database={database}
            schema={schema}
            onSchemaLoaded={setSchema}
          />
        </Suspense>
      </div>

      <footer className="flex items-center gap-4 overflow-hidden border-t border-neutral-800 bg-[#090909] px-4 py-1.5 text-xs text-neutral-400">
        <span className="flex min-w-0 items-center gap-2">
          <span
            className={`h-2 w-2 shrink-0 rounded-full ${
              connected ? "bg-emerald-500" : "bg-neutral-600"
            }`}
          />
          <span className="truncate">
            {connected
              ? `${host.trim()}:${port} · ${database.trim() || "(no database)"}`
              : "Not connected"}
          </span>
        </span>
        {serverVersion && (
          <span className="min-w-0 truncate">MySQL {serverVersion}</span>
        )}
        {error && (
          <span className="ml-auto max-w-[60%] truncate text-red-300" title={error}>
            {error}
          </span>
        )}
      </footer>
    </div>
  );
}
