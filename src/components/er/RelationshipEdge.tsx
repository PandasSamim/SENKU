import { useState } from "react";
import {
  BaseEdge,
  EdgeLabelRenderer,
  getSmoothStepPath,
  type EdgeProps,
} from "@xyflow/react";
import type { ErEdge } from "../../lib/er/layout";

export default function RelationshipEdge(props: EdgeProps<ErEdge>) {
  const {
    id,
    sourceX,
    sourceY,
    targetX,
    targetY,
    sourcePosition,
    targetPosition,
    data,
    selected,
  } = props;
  const [hovered, setHovered] = useState(false);
  const centerX = (sourceX + targetX) / 2 + (data?.centerOffset ?? 0);
  const [edgePath, labelX, labelY] = getSmoothStepPath({
    sourceX,
    sourceY,
    sourcePosition,
    targetX,
    targetY,
    targetPosition,
    borderRadius: 6,
    centerX,
  });
  const active = Boolean(selected) || hovered;
  const stroke = active ? "#d4d4d4" : "#a3a3a3";
  const relType = data?.relationshipType ?? "1:N";

  return (
    <>
      <BaseEdge
        id={id}
        path={edgePath}
        style={{
          stroke,
          strokeWidth: active ? 2 : 1.5,
          strokeDasharray: "5 4",
        }}
      />
      {/* Parent/PK end: double tick || */}
      <path
        d={`M ${sourceX + 2} ${sourceY - 6} V ${sourceY + 6} M ${
          sourceX + 6
        } ${sourceY - 6} V ${sourceY + 6}`}
        fill="none"
        stroke={stroke}
        strokeWidth={1.5}
        pointerEvents="none"
      />
      {relType === "1:N" ? (
        /* Child/FK end: crow's foot + tick |< */
        <path
          d={`M ${targetX - 18} ${targetY - 6} V ${targetY + 6} M ${
            targetX - 14
          } ${targetY} L ${targetX} ${targetY - 7} M ${
            targetX - 14
          } ${targetY} L ${targetX} ${targetY} M ${targetX - 14} ${targetY} L ${
            targetX
          } ${targetY + 7}`}
          fill="none"
          stroke={stroke}
          strokeWidth={1.5}
          pointerEvents="none"
        />
      ) : (
        /* 1:1 / ISA child end: double tick || */
        <path
          d={`M ${targetX - 6} ${targetY - 6} V ${targetY + 6} M ${
            targetX - 2
          } ${targetY - 6} V ${targetY + 6}`}
          fill="none"
          stroke={stroke}
          strokeWidth={1.5}
          pointerEvents="none"
        />
      )}
      <path
        d={edgePath}
        fill="none"
        stroke="transparent"
        strokeWidth={16}
        style={{ pointerEvents: "stroke" }}
        onMouseEnter={() => setHovered(true)}
        onMouseLeave={() => setHovered(false)}
      />
      <EdgeLabelRenderer>
        {relType === "ISA" && !active && (
          <div
            className="pointer-events-none absolute flex items-center gap-1 rounded-full border border-amber-500/60 bg-amber-500/15 px-1.5 py-0.5 font-mono text-[9px] font-semibold text-amber-300"
            style={{
              transform: `translate(-50%,-50%) translate(${labelX}px,${labelY}px)`,
            }}
          >
            <svg width="8" height="8" viewBox="0 0 10 10" aria-hidden="true">
              <polygon points="5,1 9,9 1,9" fill="currentColor" />
            </svg>
            ISA
          </div>
        )}
        {active && data && (
          <div
            className="pointer-events-none absolute whitespace-nowrap rounded-md border border-neutral-700 bg-[#111111] px-2 py-1 font-mono text-[11px] text-neutral-100 shadow-lg"
            style={{
              transform: `translate(-50%,-50%) translate(${labelX}px,${labelY}px)`,
            }}
          >
            {`${data.table}.${data.column} → ${data.referencedTable}.${data.referencedColumn}`}
            <span className="text-neutral-500">{` · ${data.constraintName}`}</span>
            {data.onDelete && (
              <span className="text-neutral-500">{` · ON DELETE ${data.onDelete} / ON UPDATE ${data.onUpdate}`}</span>
            )}
          </div>
        )}
      </EdgeLabelRenderer>
    </>
  );
}
