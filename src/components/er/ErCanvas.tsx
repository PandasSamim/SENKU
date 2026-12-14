import { useEffect } from "react";
import {
  Background,
  BackgroundVariant,
  Controls,
  ReactFlow,
  useReactFlow,
  type NodeChangeset,
} from "@xyflow/react";
import type { ErEdge, ErNode } from "../../lib/er/layout";
import TableNode from "./TableNode";
import RelationshipEdge from "./RelationshipEdge";

const nodeTypes = { table: TableNode };
const edgeTypes = { smoothstep: RelationshipEdge };

export interface ErCanvasProps {
  nodes: ErNode[];
  edges: ErEdge[];
  layoutKey: number;
  onNodesChange: (changes: NodeChangeset<ErNode>) => void;
  /** Fired with the clicked node id (= table name), or "" for pane clicks. */
  onTableSelect?: (tableName: string) => void;
  /** Fired with the clicked edge id, or "" for pane clicks. */
  onRelationshipSelect?: (edgeId: string) => void;
}

export default function ErCanvas({ nodes, edges, layoutKey, onNodesChange, onTableSelect, onRelationshipSelect }: ErCanvasProps) {
  const rf = useReactFlow();

  // Re-fit only when a fresh layout is applied, not on every drag update.
  useEffect(() => {
    if (layoutKey > 0 && nodes.length > 0) {
      const t = requestAnimationFrame(() => {
        void rf.fitView({ padding: 0.25, duration: 250 });
      });
      return () => cancelAnimationFrame(t);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [layoutKey]);

  return (
    <ReactFlow
      nodes={nodes}
      edges={edges}
      onNodesChange={onNodesChange}
      nodeTypes={nodeTypes}
      edgeTypes={edgeTypes}
      className="dark"
      fitView
      fitViewOptions={{ padding: 0.25 }}
      minZoom={0.1}
      maxZoom={2.5}
      nodesConnectable={false}
      deleteKeyCode={null}
      onNodeClick={(_e, node) => {
        onTableSelect?.(node.id);
        onRelationshipSelect?.("");
      }}
      onEdgeClick={(_e, edge) => onRelationshipSelect?.(edge.id)}
      onPaneClick={() => {
        onTableSelect?.("");
        onRelationshipSelect?.("");
      }}
      style={{ backgroundColor: "#000000" }}
    >
      <Background
        variant={BackgroundVariant.Lines}
        gap={24}
        size={1}
        color="#1a1a1a"
      />
      <Background
        variant={BackgroundVariant.Lines}
        gap={120}
        size={1}
        color="#262626"
      />
      <Controls showInteractive={false} position="bottom-left" />
    </ReactFlow>
  );
}

