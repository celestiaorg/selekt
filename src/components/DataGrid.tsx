import { useState, useEffect, useCallback, useRef } from "react";
import {
  CaretUp,
  CaretDown,
  CaretLeft,
  CaretRight,
  CircleNotch,
  Funnel,
  ArrowsClockwise,
  Copy,
} from "@phosphor-icons/react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  Panel,
  Group as PanelGroup,
  Separator as PanelResizeHandle,
} from "react-resizable-panels";
import { useStore } from "@/lib/store";
import { getTableData, getRowCount, getColumns } from "@/lib/commands";
import type { QueryResult } from "@/lib/types";
import { CellDetail } from "./CellDetail";
import { toast } from "sonner";

const PAGE = 1000;

export function DataGrid({ schema, table }: { schema: string; table: string }) {
  const connId = useStore((s) => s.activeConnectionId);
  const setGridSelection = useStore((s) => s.setGridSelection);
  const tableViewStates = useStore((s) => s.tableViewStates);
  const setTableViewState = useStore((s) => s.setTableViewState);
  const viewVersion = useStore((s) => s.tableViewVersion[`${schema}.${table}`] ?? 0);
  const tableKey = `${schema}.${table}`;
  const saved = tableViewStates[tableKey];

  const [data, setData] = useState<QueryResult | null>(saved?.data ?? null);
  const [total, setTotal] = useState(saved?.total ?? 0);
  const [off, setOff] = useState(saved?.offset ?? 0);
  const [loading, setLoading] = useState(false);
  const [sortCol, setSortCol] = useState<string | null>(saved?.sortCol ?? null);
  const [sortDir, setSortDir] = useState<"ASC" | "DESC">(saved?.sortDir ?? "ASC");
  const [filter, setFilter] = useState(saved?.filter ?? "");
  const [filterInput, setFilterInput] = useState(saved?.filter ?? "");
  const [showFilter, setShowFilter] = useState(!!saved?.filter);
  const [sel, setSel] = useState<{ r: number; c: number } | null>(null);
  const [inspecting, setInspecting] = useState<{
    value: string | null;
    column: string;
    typeName: string;
  } | null>(null);

  const [defaultSortReady, setDefaultSortReady] = useState(!!saved);
  const [needsLoad, setNeedsLoad] = useState(!saved?.data);

  useEffect(() => {
    setGridSelection(null);
    setSel(null);

    const s = tableViewStates[`${schema}.${table}`];
    if (s) {
      setData(s.data);
      setTotal(s.total);
      setOff(s.offset);
      setSortCol(s.sortCol);
      setSortDir(s.sortDir);
      setFilter(s.filter);
      setFilterInput(s.filter);
      setShowFilter(!!s.filter);
      setDefaultSortReady(true);
      setNeedsLoad(!s.data);
      return;
    }

    setData(null);
    setTotal(0);
    setOff(0);
    setFilter("");
    setFilterInput("");
    setDefaultSortReady(false);
    setNeedsLoad(true);

    if (!connId) return;
    let cancelled = false;

    getColumns(connId, schema, table).then((cols) => {
      if (cancelled) return;
      const pk = cols.find((c) => c.is_primary_key);
      const defaultCol = pk?.name ?? cols[0]?.name ?? null;
      setSortCol(defaultCol);
      setSortDir("ASC");
      setDefaultSortReady(true);
    }).catch(() => {
      if (cancelled) return;
      setSortCol(null);
      setSortDir("ASC");
      setDefaultSortReady(true);
    });

    return () => { cancelled = true; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [connId, schema, table, setGridSelection]);

  const load = useCallback(async () => {
    if (!connId || !defaultSortReady) return;
    setLoading(true);
    try {
      const [r, cnt] = await Promise.all([
        getTableData(connId, {
          schema,
          table,
          offset: off,
          limit: PAGE,
          sort_column: sortCol ?? undefined,
          sort_direction: sortDir,
          filter: filter || undefined,
        }),
        getRowCount(connId, schema, table),
      ]);
      setData(r);
      setTotal(cnt);
      setNeedsLoad(false);
    } catch (e) {
      toast.error(`${e}`);
    } finally {
      setLoading(false);
    }
  }, [connId, schema, table, off, sortCol, sortDir, filter, defaultSortReady]);

  useEffect(() => {
    if (needsLoad) load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [load, needsLoad]);

  useEffect(() => {
    if (!defaultSortReady) return;
    setTableViewState(tableKey, { sortCol, sortDir, offset: off, filter, data, total });
  }, [tableKey, sortCol, sortDir, off, filter, data, total, defaultSortReady, setTableViewState]);

  useEffect(() => {
    if (viewVersion === 0) return;
    const s = tableViewStates[tableKey];
    if (!s) return;
    setSortCol(s.sortCol);
    setSortDir(s.sortDir);
    setOff(s.offset);
    setFilter(s.filter);
    setFilterInput(s.filter);
    setShowFilter(!!s.filter);
    setNeedsLoad(true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [viewVersion]);

  function sort(col: string) {
    if (sortCol === col) {
      setSortDir((d) => (d === "ASC" ? "DESC" : "ASC"));
    } else {
      setSortCol(col);
      setSortDir("ASC");
    }
    setOff(0);
    setNeedsLoad(true);
  }
  function applyFilter() {
    setFilter(filterInput);
    setOff(0);
    setNeedsLoad(true);
  }
  function copy(v: string | null) {
    navigator.clipboard.writeText(v ?? "NULL");
    toast.success("Copied");
  }

  const page = Math.floor(off / PAGE) + 1;
  const pages = Math.max(1, Math.ceil(total / PAGE));

  return (
    <div className="h-full flex flex-col bg-panel overflow-hidden">
      {/* Toolbar */}
      <div className="shrink-0 flex items-center gap-1.5 px-5 h-10 border-b border-line-soft bg-panel relative z-20">
        <ToolbarBtn
          onClick={() => load()}
          icon={
            <ArrowsClockwise
              size={13}
              className={loading ? "animate-spin" : ""}
            />
          }
          title="Refresh"
        />
        <ToolbarBtn
          onClick={() => setShowFilter(!showFilter)}
          icon={<Funnel size={13} weight={filter ? "fill" : "regular"} />}
          title="Filter"
          active={showFilter || !!filter}
        />

        <div className="ml-4 flex items-baseline gap-2 label-eyebrow text-text-3">
          <span className="text-text font-mono text-[12px] tabular font-semibold tracking-normal">
            {total.toLocaleString()}
          </span>
          <span>ROWS</span>
        </div>

        <div className="ml-auto flex items-center gap-4 min-w-0">
          {data && (
            <span className="font-mono text-[10px] text-text-4 tabular tracking-wider shrink-0">
              {data.execution_time_ms}MS
            </span>
          )}
          <span className="font-mono text-[10px] text-text-4 tabular tracking-wider truncate">
            {schema}.{table}
          </span>
        </div>
      </div>

      {showFilter && (
        <div className="shrink-0 flex items-center gap-3 px-5 h-9 border-b border-line-soft bg-panel relative z-20">
          <span className="font-semibold text-accent text-[11px] tracking-wider shrink-0">
            WHERE
          </span>
          <input
            value={filterInput}
            onChange={(e) => setFilterInput(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && applyFilter()}
            placeholder="name ILIKE '%john%' AND age > 25"
            className="flex-1 min-w-0 h-7 px-3 rounded bg-inset border border-line-soft font-mono text-[12px] text-text focus:border-line-strong focus:bg-bg transition-colors placeholder:text-text-4"
          />
          <button
            onClick={applyFilter}
            className="shrink-0 h-7 px-3 rounded bg-accent text-bg text-[10px] font-bold tracking-wider hover:bg-accent-bright transition-colors"
          >
            APPLY
          </button>
          {filter && (
            <button
              onClick={() => {
                setFilter("");
                setFilterInput("");
                setOff(0);
                setNeedsLoad(true);
              }}
              className="shrink-0 h-7 px-3 rounded text-text-3 text-[10px] tracking-wider hover:bg-hover hover:text-text transition-colors"
            >
              CLEAR
            </button>
          )}
        </div>
      )}

      {/* Table + Cell Detail */}
      <div className="flex-1 overflow-hidden min-h-0">
        {loading && !data ? (
          <div className="flex items-center justify-center h-full bg-bg">
            <CircleNotch size={18} className="animate-spin text-accent" />
          </div>
        ) : data && data.columns.length > 0 ? (
          <PanelGroup orientation="vertical" id={`pg-grid-${tableKey}`}>
            <Panel minSize="20%">
              <VirtualTable
                data={data}
                off={off}
                sel={sel}
                sortCol={sortCol}
                sortDir={sortDir}
                onSort={sort}
                onSelect={(ri, ci, row) => {
                  setSel({ r: ri, c: ci });
                  const colNames = data.columns;
                  const rowObj: Record<string, string | null> = {};
                  row.forEach((v, idx) => { rowObj[colNames[idx].name] = v; });
                  setGridSelection({
                    column: colNames[ci].name,
                    value: row[ci],
                    row: rowObj,
                  });
                }}
                onCopy={copy}
                onInspect={(ri, ci) => {
                  setInspecting({
                    value: data.rows[ri][ci],
                    column: data.columns[ci].name,
                    typeName: data.columns[ci].type_name,
                  });
                }}
              />
            </Panel>
            {inspecting && (
              <>
                <PanelResizeHandle className="h-[3px] bg-transparent cursor-row-resize" />
                <Panel defaultSize="40%" minSize="15%">
                  <CellDetail
                    value={inspecting.value}
                    column={inspecting.column}
                    typeName={inspecting.typeName}
                    onClose={() => setInspecting(null)}
                  />
                </Panel>
              </>
            )}
          </PanelGroup>
        ) : (
          <div className="flex flex-col items-center justify-center h-full bg-bg text-text-3 gap-2">
            <span className="text-[11px] tracking-wider uppercase">
              {filter ? "NO ROWS MATCH FILTER" : "TABLE IS EMPTY"}
            </span>
          </div>
        )}
      </div>

      {/* Pagination */}
      <div className="shrink-0 flex items-center justify-between px-5 h-9 border-t border-line-soft bg-panel">
        <span className="font-mono text-[11px] tabular text-text-3">
          {(off + 1).toLocaleString()}
          <span className="text-text-4 mx-1.5">–</span>
          {Math.min(off + PAGE, total).toLocaleString()}
          <span className="text-text-4 mx-2.5">/</span>
          {total.toLocaleString()}
        </span>
        <div className="flex items-center gap-1.5">
          <button
            onClick={() => { setOff(Math.max(0, off - PAGE)); setNeedsLoad(true); }}
            disabled={off === 0}
            className="p-1.5 rounded text-text-3 hover:text-accent hover:bg-hover disabled:opacity-20 disabled:hover:bg-transparent disabled:hover:text-text-3 transition-colors"
          >
            <CaretLeft size={12} weight="bold" />
          </button>
          <span className="px-3 font-mono text-[11px] tabular text-text">
            <span className="text-accent font-semibold">{page}</span>
            <span className="text-text-4 mx-1.5">/</span>
            <span>{pages}</span>
          </span>
          <button
            onClick={() => { setOff(Math.min((pages - 1) * PAGE, off + PAGE)); setNeedsLoad(true); }}
            disabled={off + PAGE >= total}
            className="p-1.5 rounded text-text-3 hover:text-accent hover:bg-hover disabled:opacity-20 disabled:hover:bg-transparent disabled:hover:text-text-3 transition-colors"
          >
            <CaretRight size={12} weight="bold" />
          </button>
        </div>
      </div>
    </div>
  );
}

const ROW_HEIGHT = 32;
const HEADER_HEIGHT = 36;

function VirtualTable({
  data,
  off,
  sel,
  sortCol,
  sortDir,
  onSort,
  onSelect,
  onCopy,
  onInspect,
}: {
  data: QueryResult;
  off: number;
  sel: { r: number; c: number } | null;
  sortCol: string | null;
  sortDir: "ASC" | "DESC";
  onSort: (col: string) => void;
  onSelect: (ri: number, ci: number, row: (string | null)[]) => void;
  onCopy: (v: string | null) => void;
  onInspect: (ri: number, ci: number) => void;
}) {
  const scrollRef = useRef<HTMLDivElement>(null);

  const virtualizer = useVirtualizer({
    count: data.rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 10,
  });

  return (
    <div ref={scrollRef} className="h-full overflow-auto bg-bg">
      <table className="w-full border-collapse selectable">
        <thead className="sticky top-0 z-10">
          <tr>
            <th className="w-14 px-4 text-right text-text-4 font-normal bg-panel border-b border-r border-line-soft text-[10px] tracking-wider tabular" style={{ height: HEADER_HEIGHT }}>
              #
            </th>
            {data.columns.map((col, i) => {
              const isLast = i === data.columns.length - 1;
              return (
                <th
                  key={col.name}
                  onClick={() => onSort(col.name)}
                  className={`px-6 text-left bg-panel border-b ${
                    isLast ? "" : "border-r"
                  } border-line-soft cursor-pointer hover:bg-hover select-none whitespace-nowrap transition-colors min-w-[160px]`}
                  style={{ height: HEADER_HEIGHT }}
                >
                  <div className="flex items-baseline gap-3 pr-4">
                    <span className="font-mono font-semibold text-[12px] text-text">
                      {col.name}
                    </span>
                    <span className="font-mono text-[10px] text-text-3 lowercase tracking-wider">
                      {col.type_name}
                    </span>
                    {sortCol === col.name && (
                      <span className="text-accent ml-auto">
                        {sortDir === "ASC" ? (
                          <CaretUp size={9} weight="bold" />
                        ) : (
                          <CaretDown size={9} weight="bold" />
                        )}
                      </span>
                    )}
                  </div>
                </th>
              );
            })}
          </tr>
        </thead>
        <tbody>
          {virtualizer.getVirtualItems().length > 0 && (
            <tr style={{ height: virtualizer.getVirtualItems()[0].start }}>
              <td colSpan={data.columns.length + 1} />
            </tr>
          )}
          {virtualizer.getVirtualItems().map((vRow) => {
            const ri = vRow.index;
            const row = data.rows[ri];
            return (
              <tr
                key={ri}
                data-index={ri}
                className={`border-b border-line-soft hover:bg-accent-soft/40 transition-colors ${ri % 2 === 1 ? "bg-white/[0.02]" : ""}`}
                style={{ height: ROW_HEIGHT }}
              >
                <td className="w-14 px-4 text-right text-text-4 tabular text-[10px] border-r border-line-soft select-none">
                  {off + ri + 1}
                </td>
                {row.map((cell, ci) => {
                  const selected = sel?.r === ri && sel?.c === ci;
                  const isLast = ci === row.length - 1;
                  return (
                    <td
                      key={ci}
                      onClick={() => onSelect(ri, ci, row)}
                      onDoubleClick={() => onInspect(ri, ci)}
                      className={`relative px-6 transition-colors cursor-default ${
                        isLast ? "" : "border-r border-line-soft"
                      } ${selected ? "bg-accent-medium" : ""}`}
                      title={cell ?? "NULL"}
                      style={{ height: ROW_HEIGHT }}
                    >
                      <span
                        className={`block max-w-[360px] truncate font-mono text-[12px] pr-3 ${
                          selected ? "text-accent-bright" : cell === null ? "text-text-4 italic" : "text-text"
                        }`}
                      >
                        {cell ?? "NULL"}
                      </span>
                      {selected && (
                        <button
                          onClick={(e) => {
                            e.stopPropagation();
                            onCopy(cell);
                          }}
                          className="absolute right-2 top-1/2 -translate-y-1/2 p-1 rounded text-accent hover:bg-accent/20 transition-colors"
                          title="Copy"
                        >
                          <Copy size={11} />
                        </button>
                      )}
                    </td>
                  );
                })}
              </tr>
            );
          })}
          {virtualizer.getVirtualItems().length > 0 && (
            <tr style={{ height: virtualizer.getTotalSize() - (virtualizer.getVirtualItems()[virtualizer.getVirtualItems().length - 1]?.end ?? 0) }}>
              <td colSpan={data.columns.length + 1} />
            </tr>
          )}
        </tbody>
      </table>
    </div>
  );
}

function ToolbarBtn({
  onClick,
  icon,
  title,
  active,
}: {
  onClick: () => void;
  icon: React.ReactNode;
  title: string;
  active?: boolean;
}) {
  return (
    <button
      onClick={onClick}
      title={title}
      className={`p-1.5 rounded transition-colors ${
        active
          ? "text-accent bg-accent-soft"
          : "text-text-3 hover:text-text hover:bg-hover"
      }`}
    >
      {icon}
    </button>
  );
}
