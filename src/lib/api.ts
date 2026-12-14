import { invoke } from "@tauri-apps/api/core";
import type {
  ConnectArgs,
  ConnectionInfo,
  ExecuteResult,
  SchemaSnapshot,
} from "./types";

/** Calls `connect_mysql` in Rust; stores the live pool in Tauri state. */
export async function connectMysql(args: ConnectArgs): Promise<ConnectionInfo> {
  return invoke<ConnectionInfo>("connect_mysql", {
    host: args.host,
    port: args.port,
    user: args.user,
    password: args.password,
    database: args.database,
  });
}

/** Calls `list_databases` in Rust (`SHOW DATABASES;`). */
export async function listDatabases(): Promise<string[]> {
  return invoke<string[]>("list_databases");
}

/** Calls `execute_sql` in Rust against the active connection. */
export async function executeSql(query: string): Promise<ExecuteResult> {
  return invoke<ExecuteResult>("execute_sql", { query });
}

/** Calls `introspect_schema` in Rust (INFORMATION_SCHEMA snapshot). */
export async function introspectSchema(
  database: string,
): Promise<SchemaSnapshot> {
  return invoke<SchemaSnapshot>("introspect_schema", { database });
}
