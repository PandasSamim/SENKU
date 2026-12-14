import { useEffect, useState, type ReactNode } from "react";
import type {
  ColumnInfo,
  ErModel,
  ForeignKeyInfo,
  ReferentialAction,
  RelationshipType,
} from "../../lib/types";

interface AddRelationshipModalProps {
  model: ErModel;
  onClose: () => void;
  onCreate: (fk: ForeignKeyInfo, autoColumn: ColumnInfo | null) => void;
}

const REL_TYPES: RelationshipType[] = ["1:1", "1:N", "ISA"];
const RULES: ReferentialAction[] = [
  "CASCADE",
  "RESTRICT",
  "SET NULL",
  "NO ACTION",
];

const fieldCls =
  "w-full rounded-md border border-neutral-800 bg-black px-2 py-1.5 text-xs text-neutral-200 focus:border-emerald-600 focus:outline-none disabled:opacity-50";

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="block">
      <span className="mb-1 block text-[11px] font-medium uppercase tracking-wide text-neutral-400">
        {label}
      </span>
      {children}
    </label>
  );
}

function preferredColumn(tableName: string, model: ErModel): string {
  const t = model.tables.find((x) => x.name === tableName);
  return t?.primaryKey[0] ?? t?.columns[0]?.name ?? "";
}

export default function AddRelationshipModal({
  model,
  onClose,
  onCreate,
}: AddRelationshipModalProps) {
  const [parentTable, setParentTable] = useState(
    () => model.tables[0]?.name ?? "",
  );
  const [parentColumn, setParentColumn] = useState(() =>
    preferredColumn(model.tables[0]?.name ?? "", model),
  );
  const [childTable, setChildTable] = useState(
    () => model.tables[1]?.name ?? model.tables[0]?.name ?? "",
  );
  const [childColumn, setChildColumn] = useState(() => {
    const t = model.tables[1] ?? model.tables[0];
    return t?.columns[0]?.name ?? "";
  });
  const [relType, setRelType] = useState<RelationshipType>("1:N");
  const [onDelete, setOnDelete] = useState<ReferentialAction>("NO ACTION");
  const [onUpdate, setOnUpdate] = useState<ReferentialAction>("NO ACTION");
  const [useAuto, setUseAuto] = useState(true);

  useEffect(() => {
    setParentColumn(preferredColumn(parentTable, model));
  }, [parentTable, model]);

  useEffect(() => {
    const t = model.tables.find((x) => x.name === childTable);
    setChildColumn(t?.columns[0]?.name ?? "");
  }, [childTable, model]);

  const parent = model.tables.find((t) => t.name === parentTable);
  const child = model.tables.find((t) => t.name === childTable);
  const parentCol = parent?.columns.find((c) => c.name === parentColumn);
  const effectiveChildColumn = useAuto ? parentColumn : childColumn;

  const baseConstraint = `fk_${childTable}_${effectiveChildColumn}`.slice(0, 64);
  let constraintName = baseConstraint;
  if (model.foreignKeys.some((f) => f.constraintName === constraintName)) {
    let n = 2;
    while (
      model.foreignKeys.some(
        (f) => f.constraintName === `${baseConstraint}_${n}`,
      )
    ) {
      n += 1;
    }
    constraintName = `${baseConstraint}_${n}`;
  }

  const autoConflict = Boolean(
    useAuto &&
      child?.columns.some((c) => c.name === parentColumn) &&
      parentColumn !== "",
  );
  const duplicateFk = model.foreignKeys.some(
    (f) =>
      f.table === childTable &&
      f.column === effectiveChildColumn &&
      f.referencedTable === parentTable &&
      f.referencedColumn === parentColumn,
  );
  const invalid =
    parentTable === "" ||
    parentColumn === "" ||
    childTable === "" ||
    (!useAuto && childColumn === "") ||
    autoConflict ||
    duplicateFk ||
    constraintName === "";

  function handleCreate() {
    if (invalid || !parentCol) return;
    const fk: ForeignKeyInfo = {
      constraintName,
      table: childTable,
      column: effectiveChildColumn,
      referencedTable: parentTable,
      referencedColumn: parentColumn,
      deleteRule: onDelete,
      updateRule: onUpdate,
      ordinalPosition: 1,
      relationshipType: relType,
      onDelete,
      onUpdate,
    };
    const autoColumn: ColumnInfo | null = useAuto
      ? {
          name: parentColumn,
          columnType: parentCol.columnType,
          isNullable: relType === "1:N",
          columnKey: relType === "1:N" ? "MUL" : "PRI",
          extra: "",
          ordinalPosition: (child?.columns.length ?? 0) + 1,
          checks: [],
        }
      : null;
    onCreate(fk, autoColumn);
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60"
      onClick={onClose}
    >
      <div
        className="w-[calc(100vw-2rem)] max-w-[420px] max-h-[85vh] overflow-y-auto rounded-lg border border-neutral-800 bg-[#090909] p-4 shadow-2xl"
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-label="Add relationship"
      >
        <div className="mb-3 flex items-center justify-between">
          <h2 className="text-sm font-semibold text-neutral-100">
            Add Relationship
          </h2>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close"
            className="rounded-md px-2 py-1 text-neutral-400 hover:bg-white/5 hover:text-neutral-100"
          >
            ✕
          </button>
        </div>

        <div className="space-y-3">
          <div className="grid grid-cols-2 gap-3">
            <Field label="Parent Table">
              <select
                className={fieldCls}
                value={parentTable}
                onChange={(e) => setParentTable(e.target.value)}
              >
                {model.tables.map((t) => (
                  <option key={t.name} value={t.name}>
                    {t.name}
                  </option>
                ))}
              </select>
            </Field>
            <Field label="Parent PK Column">
              <select
                className={fieldCls}
                value={parentColumn}
                onChange={(e) => setParentColumn(e.target.value)}
                disabled={!parent}
              >
                {(parent?.columns ?? []).map((c) => (
                  <option key={c.name} value={c.name}>
                    {c.name} ({c.columnType})
                  </option>
                ))}
              </select>
            </Field>
          </div>

          <Field label="Child Table">
            <select
              className={fieldCls}
              value={childTable}
              onChange={(e) => setChildTable(e.target.value)}
            >
              {model.tables.map((t) => (
                <option key={t.name} value={t.name}>
                  {t.name}
                </option>
              ))}
            </select>
          </Field>

          <label className="flex cursor-pointer items-center gap-2 text-xs text-neutral-300">
            <input
              type="checkbox"
              className="h-3.5 w-3.5 accent-emerald-500"
              checked={useAuto}
              onChange={(e) => setUseAuto(e.target.checked)}
            />
            Auto-create FK column on child table
          </label>

          {useAuto ? (
            <p className="rounded-md border border-neutral-800 bg-black/40 px-2.5 py-2 font-mono text-[11px] text-neutral-400">
              {parentColumn || "—"}{" "}
              <span className="text-neutral-500">
                {parentCol?.columnType.toUpperCase() ?? ""}
              </span>{" "}
              <span className="text-neutral-600">
                · {relType === "1:N" ? "MUL" : "PRI"}
              </span>
              {autoConflict && (
                <span className="text-red-300">
                  {" "}
                  — child already has this column; uncheck to select it
                </span>
              )}
            </p>
          ) : (
            <Field label="Child FK Column">
              <select
                className={fieldCls}
                value={childColumn}
                onChange={(e) => setChildColumn(e.target.value)}
                disabled={!child}
              >
                {(child?.columns ?? []).map((c) => (
                  <option key={c.name} value={c.name}>
                    {c.name} ({c.columnType})
                  </option>
                ))}
              </select>
            </Field>
          )}

          <div className="grid grid-cols-3 gap-3">
            <Field label="Type">
              <select
                className={fieldCls}
                value={relType}
                onChange={(e) =>
                  setRelType(e.target.value as RelationshipType)
                }
              >
                {REL_TYPES.map((r) => (
                  <option key={r} value={r}>
                    {r}
                  </option>
                ))}
              </select>
            </Field>
            <Field label="On Delete">
              <select
                className={fieldCls}
                value={onDelete}
                onChange={(e) =>
                  setOnDelete(e.target.value as ReferentialAction)
                }
              >
                {RULES.map((r) => (
                  <option key={r} value={r}>
                    {r}
                  </option>
                ))}
              </select>
            </Field>
            <Field label="On Update">
              <select
                className={fieldCls}
                value={onUpdate}
                onChange={(e) =>
                  setOnUpdate(e.target.value as ReferentialAction)
                }
              >
                {RULES.map((r) => (
                  <option key={r} value={r}>
                    {r}
                  </option>
                ))}
              </select>
            </Field>
          </div>

          {effectiveChildColumn !== "" && parentColumn !== "" && (
            <p className="font-mono text-[11px] text-neutral-500">
              {childTable}.{effectiveChildColumn} → {parentTable}.
              {parentColumn} ({relType}) · {constraintName}
            </p>
          )}
          {duplicateFk && (
            <p className="text-[11px] text-red-300">
              This exact relationship already exists.
            </p>
          )}
        </div>

        <div className="mt-4 flex justify-end gap-2">
          <button
            type="button"
            onClick={onClose}
            className="rounded-md px-3 py-1.5 text-xs font-medium text-neutral-300 hover:bg-white/5"
          >
            Cancel
          </button>
          <button
            type="button"
            disabled={invalid}
            onClick={handleCreate}
            className="rounded-md bg-emerald-600 px-3.5 py-1.5 text-xs font-medium text-white hover:bg-emerald-500 disabled:cursor-not-allowed disabled:opacity-40"
          >
            Create relationship
          </button>
        </div>
      </div>
    </div>
  );
}
