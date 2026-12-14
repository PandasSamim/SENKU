interface ConnectionBarProps {
  host: string;
  port: string;
  user: string;
  password: string;
  database: string;
  databases: string[];
  connected: boolean;
  busy: boolean;
  onHostChange: (value: string) => void;
  onPortChange: (value: string) => void;
  onUserChange: (value: string) => void;
  onPasswordChange: (value: string) => void;
  onDatabaseChange: (value: string) => void;
  onConnect: () => void;
}

const inputCls =
  "w-full rounded-md border border-neutral-800 bg-black px-2.5 py-1.5 text-sm text-neutral-100 placeholder:text-neutral-600 focus:border-emerald-600 focus:outline-none";
const labelCls =
  "mb-1 block text-[11px] font-medium uppercase tracking-wide text-neutral-400";

export default function ConnectionBar(props: ConnectionBarProps) {
  const {
    host,
    port,
    user,
    password,
    database,
    databases,
    connected,
    busy,
    onHostChange,
    onPortChange,
    onUserChange,
    onPasswordChange,
    onDatabaseChange,
    onConnect,
  } = props;

  return (
    <header className="border-b border-neutral-800 bg-[#090909]">
      <form
        className="flex flex-wrap items-end gap-2 px-4 py-3 xl:flex-nowrap"
        onSubmit={(e) => {
          e.preventDefault();
          onConnect();
        }}
      >
        <div className="mr-1 flex items-center gap-2 pb-1.5">
          <span
            className={`h-2.5 w-2.5 rounded-full ${
              connected ? "bg-emerald-500" : "bg-neutral-600"
            }`}
            title={connected ? "Connected" : "Not connected"}
          />
          <div className="leading-tight">
            <div className="text-sm font-semibold text-neutral-100">
              DB Architect
            </div>
            <div className="text-[11px] text-neutral-500">
              RDBMS Lab · MySQL
            </div>
          </div>
        </div>

        <label className="min-w-[110px] flex-1 xl:w-40 xl:flex-none">
          <span className={labelCls}>Host</span>
          <input
            className={inputCls}
            value={host}
            onChange={(e) => onHostChange(e.target.value)}
            placeholder="localhost"
            autoComplete="off"
            spellCheck={false}
          />
        </label>

        <label className="w-20 shrink-0">
          <span className={labelCls}>Port</span>
          <input
            className={inputCls}
            value={port}
            onChange={(e) => onPortChange(e.target.value)}
            placeholder="3306"
            inputMode="numeric"
            autoComplete="off"
            spellCheck={false}
          />
        </label>

        <label className="min-w-[90px] flex-1 xl:w-36 xl:flex-none">
          <span className={labelCls}>User</span>
          <input
            className={inputCls}
            value={user}
            onChange={(e) => onUserChange(e.target.value)}
            placeholder="root"
            autoComplete="off"
            spellCheck={false}
          />
        </label>

        <label className="min-w-[110px] flex-1 xl:w-44 xl:flex-none">
          <span className={labelCls}>Password</span>
          <input
            className={inputCls}
            type="password"
            value={password}
            onChange={(e) => onPasswordChange(e.target.value)}
            placeholder="••••••••"
            autoComplete="off"
          />
        </label>

        <label className="min-w-[130px] flex-1 xl:w-48 xl:flex-none">
          <span className={labelCls}>Database</span>
          {databases.length > 0 ? (
            <select
              className={inputCls}
              value={database}
              onChange={(e) => onDatabaseChange(e.target.value)}
            >
              <option value="">(no database)</option>
              {databases.map((db) => (
                <option key={db} value={db}>
                  {db}
                </option>
              ))}
            </select>
          ) : (
            <input
              className={inputCls}
              value={database}
              onChange={(e) => onDatabaseChange(e.target.value)}
              placeholder="Database (optional)"
              autoComplete="off"
              spellCheck={false}
            />
          )}
        </label>

        <button
          type="submit"
          disabled={busy}
          className="shrink-0 rounded-md bg-emerald-600 px-4 py-1.5 text-sm font-medium text-white hover:bg-emerald-500 disabled:cursor-wait disabled:opacity-60"
        >
          {busy ? "Connecting…" : connected ? "Reconnect" : "Connect"}
        </button>
      </form>
    </header>
  );
}
