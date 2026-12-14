import type { Edge, Node } from "@xyflow/react";
import ELK from "elkjs/lib/elk.bundled.js";
import type {
  RelationshipType,
  SchemaSnapshot,
  TableInfo,
} from "../types";

export type TableNodeData = {
  table: TableInfo;
  foreignKeyColumns: string[];
};
export type ErNode = Node<TableNodeData>;

export type TableEdgeData = {
  constraintName: string;
  centerOffset: number;
  table: string;
  column: string;
  referencedTable: string;
  referencedColumn: string;
  deleteRule: string;
  updateRule: string;
  relationshipType: RelationshipType;
  onDelete: string;
  onUpdate: string;
};
export type ErEdge = Edge<TableEdgeData>;

export const NODE_WIDTH = 240;
// Must roughly match TableNode rendering: header + one 27px row per column.
const HEADER_HEIGHT = 38;
const ROW_HEIGHT = 27;

export function estimateNodeHeight(table: TableInfo): number {
  const rows = Math.max(1, table.columns.length);
  const footers = 24 + (table.triggers.length > 0 ? 24 : 0);
  return HEADER_HEIGHT + rows * ROW_HEIGHT + footers + 2;
}

export function buildGraph(schema: SchemaSnapshot): {
  nodes: ErNode[];
  edges: ErEdge[];
} {
  const fkColumnsByTable = new Map<string, Set<string>>();
  for (const fk of schema.foreignKeys) {
    let set = fkColumnsByTable.get(fk.table);
    if (!set) {
      set = new Set<string>();
      fkColumnsByTable.set(fk.table, set);
    }
    set.add(fk.column);
  }

  const nodes: ErNode[] = schema.tables.map((table) => {
    const fkSet = fkColumnsByTable.get(table.name);
    return {
      id: table.name,
      type: "table",
      position: { x: 0, y: 0 },
      data: {
        table,
        foreignKeyColumns: fkSet
          ? table.columns
              .map((c) => c.name)
              .filter((name) => fkSet.has(name))
          : [],
      },
    };
  });

  const tableNames = new Set(schema.tables.map((t) => t.name));
  const tableByName = new Map(schema.tables.map((t) => [t.name, t] as const));
  const edges: ErEdge[] = schema.foreignKeys
    .filter(
      (fk) =>
        tableNames.has(fk.table) && tableNames.has(fk.referencedTable),
    )
    .map((fk) => {
      const child = tableByName.get(fk.table);
      const relationshipType: RelationshipType =
        fk.relationshipType ??
        (child?.primaryKey.includes(fk.column) ? "1:1" : "1:N");
      return {
        id: `fk:${fk.constraintName}:${fk.table}.${fk.column}->${fk.referencedTable}.${fk.referencedColumn}`,
        source: fk.referencedTable,
        target: fk.table,
        sourceHandle: `col-${fk.referencedColumn}-right`,
        targetHandle: `col-${fk.column}-left`,
        type: "smoothstep",
        data: {
          constraintName: fk.constraintName,
          centerOffset: 0,
          table: fk.table,
          column: fk.column,
          referencedTable: fk.referencedTable,
          referencedColumn: fk.referencedColumn,
          deleteRule: fk.deleteRule,
          updateRule: fk.updateRule,
          relationshipType,
          onDelete: (fk.onDelete ?? fk.deleteRule).toUpperCase(),
          onUpdate: (fk.onUpdate ?? fk.updateRule).toUpperCase(),
        },
      };
    });

  return { nodes, edges };
}

function fallbackPositions(nodes: ErNode[]): ErNode[] {
  if (nodes.length === 0) return nodes;
  const cols = Math.min(4, Math.ceil(Math.sqrt(nodes.length)) || 1);
  const rowHeights: number[] = [];
  nodes.forEach((node, i) => {
    const row = Math.floor(i / cols);
    const h = estimateNodeHeight(node.data.table);
    rowHeights[row] = Math.max(rowHeights[row] ?? 0, h);
  });
  const rowOffsets: number[] = [];
  let acc = 0;
  for (const h of rowHeights) {
    rowOffsets.push(acc);
    acc += h + 64;
  }
  return nodes.map((node, i) => ({
    ...node,
    position: {
      x: (i % cols) * (NODE_WIDTH + 64),
      y: rowOffsets[Math.floor(i / cols)] ?? 0,
    },
  }));
}

function handleRowOffset(
  table: TableInfo,
  handleId: string | null | undefined,
): number {
  if (!handleId) return 0;
  const colName = handleId.replace(/^col-/, "").replace(/-(left|right)$/, "");
  const idx = table.columns.findIndex((c) => c.name === colName);
  return HEADER_HEIGHT + Math.max(0, idx) * ROW_HEIGHT;
}

/**
 * Geometric channel routing: sibling edges sharing a handle are sorted
 * by the other end's handle Y (top→bottom). Downward edges give the
 * largest centerX (outer channel) to the highest target and smaller
 * centerX (inner) to lower targets; upward edges reverse the order.
 * Channels are spaced 22px apart, centered on the natural midpoint.
 */
function assignCenterOffsets(nodes: ErNode[], edges: ErEdge[]) {
  const byId = new Map(nodes.map((n) => [n.id, n]));
  const sourceYOf = (e: ErEdge) => {
    const s = byId.get(e.source);
    return s
      ? s.position.y + handleRowOffset(s.data.table, e.sourceHandle)
      : 0;
  };
  const targetYOf = (e: ErEdge) => {
    const t = byId.get(e.target);
    return t
      ? t.position.y + handleRowOffset(t.data.table, e.targetHandle)
      : 0;
  };
  const assigned = new Set<ErEdge>();
  const assignGroup = (
    group: ErEdge[],
    anchorYOf: (e: ErEdge) => number,
    otherYOf: (e: ErEdge) => number,
  ) => {
    if (group.length < 2) return;
    const byOtherY = (a: ErEdge, b: ErEdge) =>
      otherYOf(a) - otherYOf(b) || a.id.localeCompare(b.id);
    const downward = group
      .filter((e) => otherYOf(e) >= anchorYOf(e))
      .sort(byOtherY);
    const upward = group
      .filter((e) => otherYOf(e) < anchorYOf(e))
      .sort(byOtherY);
    downward.forEach((e, i) => {
      if (e.data) {
        e.data.centerOffset = ((downward.length - 1) / 2 - i) * 22;
        assigned.add(e);
      }
    });
    upward.forEach((e, i) => {
      if (e.data) {
        e.data.centerOffset = (i - (upward.length - 1) / 2) * 22;
        assigned.add(e);
      }
    });
  };
  const groupBy = (keyOf: (e: ErEdge) => string) => {
    const groups = new Map<string, ErEdge[]>();
    for (const e of edges) {
      const k = keyOf(e);
      groups.set(k, [...(groups.get(k) ?? []), e]);
    }
    return groups.values();
  };
  for (const group of groupBy((e) => `${e.source}|${e.sourceHandle ?? ""}`)) {
    assignGroup(group, sourceYOf, targetYOf);
  }
  for (const group of groupBy((e) => `${e.target}|${e.targetHandle ?? ""}`)) {
    assignGroup(
      group.filter((e) => !assigned.has(e)),
      targetYOf,
      sourceYOf,
    );
  }
}

/** Builds nodes/edges from a schema snapshot and positions them with ELK. */
export async function layoutSchema(
  schema: SchemaSnapshot,
): Promise<{ nodes: ErNode[]; edges: ErEdge[] }> {
  const { nodes, edges } = buildGraph(schema);
  if (nodes.length === 0) return { nodes, edges };

  let positioned: ErNode[];
  try {
    const elk = new ELK();
    const result = await elk.layout({
      id: "root",
      layoutOptions: {
        "elk.algorithm": "layered",
        "elk.direction": "RIGHT",
        "elk.edgeRouting": "ORTHOGONAL",
        "elk.spacing.nodeNode": "90",
        "elk.layered.spacing.nodeNodeBetweenLayers": "180",
        "elk.layered.spacing.edgeNodeBetweenLayers": "60",
        "elk.layered.nodePlacement.strategy": "BRANDES_KOEPF",
        "elk.padding": "[top=24,left=24,bottom=24,right=24]",
      },
      children: nodes.map((node) => ({
        id: node.id,
        width: NODE_WIDTH,
        height: estimateNodeHeight(node.data.table),
      })),
      edges: edges.map((edge) => ({
        id: edge.id,
        sources: [edge.source],
        targets: [edge.target],
      })),
    });

    const positions = new Map<string, { x: number; y: number }>();
    for (const child of result.children ?? []) {
      positions.set(child.id, {
        x: child.x ?? 0,
        y: child.y ?? 0,
      });
    }
    positioned = nodes.map((node) => ({
      ...node,
      position: positions.get(node.id) ?? node.position,
    }));
  } catch {
    positioned = fallbackPositions(nodes);
  }
  assignCenterOffsets(positioned, edges);
  return { nodes: positioned, edges };
}

