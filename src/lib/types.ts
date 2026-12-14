export interface ConnectArgs {
  host: string;
  port: number;
  user: string;
  password: string;
  database: string | null;
}

export interface ConnectionInfo {
  serverVersion: string;
  currentDatabase: string | null;
  host: string;
  port: number;
}

export type RowValue =
  | string
  | number
  | boolean
  | null
  | RowValue[]
  | { [key: string]: RowValue };

export interface ExecuteResult {
  columns: string[];
  rows: RowValue[][];
  affectedRows: number;
  lastInsertId: number | null;
  elapsedMs: number;
  isSelect: boolean;
}

export interface CheckConstraintInfo {
  constraintName: string;
  checkClause: string;
}

export interface ColumnInfo {
  name: string;
  columnType: string;
  isNullable: boolean;
  columnKey: string;
  extra: string;
  ordinalPosition: number;
  checks: CheckConstraintInfo[];
}

export interface IndexInfo {
  indexName: string;
  columns: string[];
  unique: boolean;
  indexType: string;
}

export interface TriggerInfo {
  triggerName: string;
  timing: string;
  event: string;
  actionStatement: string;
}

export interface TableInfo {
  name: string;
  engine: string | null;
  columns: ColumnInfo[];
  primaryKey: string[];
  indexes: IndexInfo[];
  triggers: TriggerInfo[];
  /** Weak entity (EER): identifying FK + partial key, rendered double/dashed. */
  isWeak?: boolean;
}

export type RelationshipType = "1:1" | "1:N" | "ISA";
export type ReferentialAction =
  | "CASCADE"
  | "RESTRICT"
  | "SET NULL"
  | "NO ACTION";

export interface ForeignKeyInfo {
  constraintName: string;
  table: string;
  column: string;
  referencedTable: string;
  referencedColumn: string;
  deleteRule: string;
  updateRule: string;
  ordinalPosition: number;
  relationshipType?: RelationshipType;
  onDelete?: ReferentialAction;
  onUpdate?: ReferentialAction;
}

export interface SchemaSnapshot {
  database: string;
  tables: TableInfo[];
  foreignKeys: ForeignKeyInfo[];
}

/**
 * Draft, in-memory EER model edited on the canvas. Structurally mirrors
 * SchemaSnapshot so an introspected schema can seed it and layoutSchema()
 * can render it unchanged, but it is mutable local draft state.
 */
export interface ErModel {
  database: string;
  tables: TableInfo[];
  foreignKeys: ForeignKeyInfo[];
}
