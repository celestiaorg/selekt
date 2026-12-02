import { useEffect, useMemo, useRef, useState } from "react";
import { ArrowsClockwise, CornersOut, MagnifyingGlassMinus, MagnifyingGlassPlus } from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import { getColumns, getSchemaForeignKeys, getTables } from "@/lib/commands";
import type { ColumnDetail, ForeignKeyDetail } from "@/lib/types";

const BOX_W = 240;
const HEADER_H = 28;
const ROW_H = 20;
const GAP_X = 90;
const GAP_Y = 60;
const PAD = 40;
const MIN_ZOOM = 0.2;
const MAX_ZOOM = 3;

interface ErTable {
  name: string;
  columns: ColumnDetail[];
  fks: ForeignKeyDetail[];
}

type Pos = Record<string, { x: number; y: number }>;

const boxHeight = (t: ErTable) => HEADER_H + t.columns.length * ROW_H + 6;

function gridLayout(tables: ErTable[]): Pos {
  const perRow = Math.max(1, Math.ceil(Math.sqrt(tables.length)));
  const pos: Pos = {};
  let y = PAD;
  for (let i = 0; i < tables.length; i += perRow) {
    const row = tables.slice(i, i + perRow);
    row.forEach((t, j) => (pos[t.name] = { x: PAD + j * (BOX_W + GAP_X), y }));
    y += Math.max(...row.map(boxHeight)) + GAP_Y;
  }
  return pos;
}

export function ErDiagram({ schema }: { schema: string }) {
  const connectionId = useStore((s) => s.activeConnectionId);
  const [tables, setTables] = useState<ErTable[]>([]);
  const [pos, setPos] = useState<Pos>({});
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [reload, setReload] = useState(0);
  const drag = useRef<{ name: string; dx: number; dy: number } | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const zoomRef = useRef(1);
  const [zoom, setZoom] = useState(1);

  function zoomTo(next: number, anchorX?: number, anchorY?: number) {
    const el = scrollRef.current;
    if (!el) return;
    const prev = zoomRef.current;
    const z = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, next));
    const ax = anchorX ?? el.clientWidth / 2;
    const ay = anchorY ?? el.clientHeight / 2;
    const cx = (el.scrollLeft + ax) / prev;
    const cy = (el.scrollTop + ay) / prev;
    zoomRef.current = z;
    setZoom(z);
    requestAnimationFrame(() => {
      el.scrollLeft = cx * z - ax;
      el.scrollTop = cy * z - ay;
    });
  }

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    // Trackpad pinch arrives as ctrl+wheel; React's onWheel is passive and can't preventDefault.
    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) return;
      e.preventDefault();
      const r = el.getBoundingClientRect();
      zoomTo(zoomRef.current * Math.exp(-e.deltaY * 0.01), e.clientX - r.left, e.clientY - r.top);
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);

  useEffect(() => {
    if (!connectionId) return;
    let cancelled = false;
    setLoading(true);
    setError(null);
    (async () => {
      const [all, fks] = await Promise.all([
        getTables(connectionId, schema),
        getSchemaForeignKeys(connectionId, schema),
      ]);
      const base = all.filter((t) => t.table_type === "BASE TABLE");
      const cols = await Promise.all(base.map((t) => getColumns(connectionId, schema, t.name)));
      if (cancelled) return;
      const next = base.map((t, i) => ({ name: t.name, columns: cols[i], fks: fks[t.name] ?? [] }));
      setTables(next);
      setPos(gridLayout(next));
    })()
      .catch((e) => !cancelled && setError(String(e)))
      .finally(() => !cancelled && setLoading(false));
    return () => {
      cancelled = true;
    };
  }, [connectionId, schema, reload]);

  const byName = useMemo(() => new Map(tables.map((t) => [t.name, t])), [tables]);

  const size = useMemo(() => {
    let w = 0;
    let h = 0;
    for (const t of tables) {
      const p = pos[t.name];
      if (!p) continue;
      w = Math.max(w, p.x + BOX_W + PAD);
      h = Math.max(h, p.y + boxHeight(t) + PAD);
    }
    return { w, h };
  }, [tables, pos]);

  const edges = useMemo(() => {
    const out: { key: string; d: string }[] = [];
    const rowY = (t: ErTable, col: string) => {
      const i = Math.max(
        0,
        t.columns.findIndex((c) => c.name === col),
      );
      return pos[t.name].y + HEADER_H + i * ROW_H + ROW_H / 2;
    };
    for (const t of tables) {
      for (const fk of t.fks) {
        const target = fk.foreign_schema === schema ? byName.get(fk.foreign_table) : undefined;
        if (!target || !pos[t.name] || !pos[target.name]) continue;
        const a = pos[t.name];
        const b = pos[target.name];
        const y1 = rowY(t, fk.column_name);
        const y2 = rowY(target, fk.foreign_column);
        let d: string;
        if (target === t) {
          const x = a.x + BOX_W;
          d = `M ${x} ${y1} C ${x + 50} ${y1}, ${x + 50} ${y2}, ${x} ${y2}`;
        } else {
          const rightward = b.x + BOX_W / 2 > a.x + BOX_W / 2;
          const x1 = rightward ? a.x + BOX_W : a.x;
          const x2 = rightward ? b.x : b.x + BOX_W;
          const bend = Math.max(40, Math.abs(x2 - x1) / 2) * (rightward ? 1 : -1);
          d = `M ${x1} ${y1} C ${x1 + bend} ${y1}, ${x2 - bend} ${y2}, ${x2} ${y2}`;
        }
        out.push({ key: `${t.name}.${fk.constraint_name}.${fk.column_name}`, d });
      }
    }
    return out;
  }, [tables, pos, byName, schema]);

  function onPointerMove(e: React.PointerEvent<SVGSVGElement>) {
    const d = drag.current;
    if (!d) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const x = Math.max(0, (e.clientX - rect.left) / zoom - d.dx);
    const y = Math.max(0, (e.clientY - rect.top) / zoom - d.dy);
    setPos((p) => ({ ...p, [d.name]: { x, y } }));
  }

  function startDrag(e: React.PointerEvent, name: string) {
    const svg = (e.currentTarget as SVGElement).ownerSVGElement!;
    const rect = svg.getBoundingClientRect();
    drag.current = {
      name,
      dx: (e.clientX - rect.left) / zoom - pos[name].x,
      dy: (e.clientY - rect.top) / zoom - pos[name].y,
    };
    svg.setPointerCapture(e.pointerId);
  }

  return (
    <div className="h-full flex flex-col bg-inset">
      <div className="shrink-0 flex items-center gap-3 px-4 h-9 border-b border-line-soft bg-panel">
        <span className="text-body text-text-2 font-medium">ER Diagram</span>
        <span className="text-small text-text-4">
          {schema} · {tables.length} tables
        </span>
        <div className="ml-auto flex items-center gap-0.5">
          <button
            onClick={() => zoomTo(zoomRef.current / 1.25)}
            className="flex items-center justify-center h-6 w-6 rounded text-text-3 hover:text-accent hover:bg-accent-soft transition-colors"
            title="Zoom out (⌘-scroll or pinch)"
            aria-label="Zoom out"
          >
            <MagnifyingGlassMinus size={13} weight="bold" />
          </button>
          <button
            onClick={() => zoomTo(1)}
            className="h-6 min-w-12 px-1 rounded text-small tabular text-text-3 hover:text-accent hover:bg-accent-soft transition-colors"
            title="Reset to 100%"
          >
            {Math.round(zoom * 100)}%
          </button>
          <button
            onClick={() => zoomTo(zoomRef.current * 1.25)}
            className="flex items-center justify-center h-6 w-6 rounded text-text-3 hover:text-accent hover:bg-accent-soft transition-colors"
            title="Zoom in (⌘-scroll or pinch)"
            aria-label="Zoom in"
          >
            <MagnifyingGlassPlus size={13} weight="bold" />
          </button>
          <button
            onClick={() => {
              const el = scrollRef.current;
              if (!el || !size.w || !size.h) return;
              zoomTo(Math.min(1, el.clientWidth / size.w, el.clientHeight / size.h), 0, 0);
              requestAnimationFrame(() => el.scrollTo(0, 0));
            }}
            className="flex items-center justify-center h-6 w-6 rounded text-text-3 hover:text-accent hover:bg-accent-soft transition-colors"
            title="Fit to window"
            aria-label="Fit to window"
          >
            <CornersOut size={13} weight="bold" />
          </button>
        </div>
        <button
          onClick={() => setReload((r) => r + 1)}
          className="flex items-center gap-1.5 h-6 px-2 rounded text-small text-text-3 hover:text-accent hover:bg-accent-soft transition-colors"
          title="Reload and reset layout"
        >
          <ArrowsClockwise size={12} weight="bold" className={loading ? "animate-spin" : ""} />
          Reload
        </button>
      </div>
      <div ref={scrollRef} className="flex-1 min-h-0 overflow-auto">
        {error ? (
          <div className="p-4 text-body text-bad">{error}</div>
        ) : !loading && tables.length === 0 ? (
          <div className="p-4 text-body text-text-3">No tables in {schema}.</div>
        ) : (
          <svg
            width={size.w * zoom}
            height={size.h * zoom}
            viewBox={`0 0 ${size.w} ${size.h}`}
            className="select-none"
            onPointerMove={onPointerMove}
            onPointerUp={() => (drag.current = null)}
            style={{ fontFamily: "var(--font-mono)", fontSize: 11 }}
          >
            <defs>
              <marker
                id="erd-arrow"
                viewBox="0 0 10 10"
                refX="9"
                refY="5"
                markerWidth="7"
                markerHeight="7"
                orient="auto-start-reverse"
              >
                <path d="M 0 0 L 10 5 L 0 10 z" fill="var(--color-accent)" />
              </marker>
            </defs>
            {edges.map((e) => (
              <path
                key={e.key}
                d={e.d}
                fill="none"
                stroke="var(--color-accent)"
                strokeOpacity={0.6}
                strokeWidth={1.5}
                markerEnd="url(#erd-arrow)"
              />
            ))}
            {tables.map((t) => {
              const p = pos[t.name];
              if (!p) return null;
              const fkCols = new Set(t.fks.map((f) => f.column_name));
              return (
                <g key={t.name} transform={`translate(${p.x} ${p.y})`}>
                  <rect
                    width={BOX_W}
                    height={boxHeight(t)}
                    rx={4}
                    fill="var(--color-panel)"
                    stroke="var(--color-line-strong)"
                  />
                  <g onPointerDown={(e) => startDrag(e, t.name)} style={{ cursor: "move" }}>
                    <rect width={BOX_W} height={HEADER_H} rx={4} fill="var(--color-panel-2)" />
                    <text x={10} y={HEADER_H / 2 + 4} fill="var(--color-accent)" fontWeight={600} fontSize={12}>
                      {t.name}
                    </text>
                  </g>
                  <line x1={0} x2={BOX_W} y1={HEADER_H} y2={HEADER_H} stroke="var(--color-line)" />
                  {t.columns.map((c, i) => {
                    const y = HEADER_H + i * ROW_H + ROW_H / 2 + 4;
                    const tag = c.is_primary_key ? "PK" : fkCols.has(c.name) ? "FK" : "";
                    return (
                      <g key={c.name}>
                        <text
                          x={10}
                          y={y}
                          fill={c.is_primary_key ? "var(--color-warn)" : "var(--color-info)"}
                          fontSize={9}
                          fontWeight={700}
                        >
                          {tag}
                        </text>
                        <text x={32} y={y} fill="var(--color-text)">
                          {c.name}
                          {!c.nullable && !c.is_primary_key && <tspan fill="var(--color-text-4)"> *</tspan>}
                        </text>
                        <text x={BOX_W - 10} y={y} textAnchor="end" fill="var(--color-text-4)">
                          {c.type_name.length > 16 ? `${c.type_name.slice(0, 15)}…` : c.type_name}
                        </text>
                      </g>
                    );
                  })}
                </g>
              );
            })}
          </svg>
        )}
      </div>
    </div>
  );
}
