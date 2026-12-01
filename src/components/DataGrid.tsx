import { useState, useEffect, useCallback, useRef, useMemo } from "react";
import { createPortal } from "react-dom";
import { ContextMenu, CtxItem, CtxSeparator } from "./ContextMenu";
import {
  CaretUp,
  CaretDown,
  CaretLeft,
  CaretRight,
  CircleNotch,
  Funnel,
  ArrowsClockwise,
  Copy,
  Plus,
  Trash,
  Link,
  ArrowSquareOut,
  ArrowsOutSimple,
  FloppyDisk,
  X,
  Warning,
  PencilSimple,
  Empty,
  ArrowUUpLeft,
  CaretDoubleRight,
  UploadSimple,
  DownloadSimple,
  ClipboardText,
} from "@phosphor-icons/react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  Panel,
  Group as PanelGroup,
  Separator as PanelResizeHandle,
} from "react-resizable-panels";
import { useStore } from "@/lib/store";
import {
  getTableData,
  getRowCount,
  getColumns,
  getForeignKeys,
  applyChanges,
  executeQuery,
  exportQueryResults,
  isSqlWhereClause,
  aiResolveFilter,
  aiGenerateSql,
} from "@/lib/commands";
import { handleUiAction } from "./AiPanel";
import type { QueryResult, ColumnDetail, ForeignKeyDetail } from "@/lib/types";
import { CellDetail } from "./CellDetail";
import { ImportDialog } from "./ImportDialog";
import { ExportDialog } from "./ExportDialog";
import { AiIcon } from "@/lib/icons";
import { formatSql, formatAndHighlightSql } from "@/lib/sql-highlight";
import { toast } from "sonner";

const PAGE = 1000;

// Module-level cache so column details and FK info survive tab switches
const _colCache = new Map<string, ColumnDetail[]>();
const _fkCache = new Map<string, Record<string, ForeignKeyDetail>>();

// ─── Pending change types ───────────────────────────────────────────────

interface PendingEdit {
  ri: number;
  pkValues: (string | null)[];
  changes: Record<string, string | null>;
}

interface PendingInsert {
  id: string;
  values: Record<string, string>;
}

// ─── Helpers ────────────────────────────────────────────────────────────

function qi(s: string) {
  return `"${s.replace(/"/g, '""')}"`;
}
function esc(s: string) {
  return `'${s.replace(/'/g, "''")}'`;
}

function buildSqlPreview(
  schema: string,
  table: string,
  pkCols: string[],
  edits: PendingEdit[],
  inserts: PendingInsert[],
  deletes: Set<number>,
  data: QueryResult,
  getPkValues: (row: (string | null)[]) => (string | null)[],
  sqlite?: boolean,
): string {
  const tbl = sqlite ? qi(table) : `${qi(schema)}.${qi(table)}`;
  const lines: string[] = ["BEGIN;", ""];

  for (const ri of deletes) {
    const row = data.rows[ri];
    if (!row) continue;
    const pks = getPkValues(row);
    const where = pkCols
      .map((col, i) => {
        const v = pks[i];
        return v === null ? `${qi(col)} IS NULL` : `${qi(col)} = ${esc(v)}`;
      })
      .join(" AND ");
    lines.push(`DELETE FROM ${tbl} WHERE ${where};`);
  }

  for (const edit of edits) {
    if (deletes.has(edit.ri)) continue;
    const setParts = Object.entries(edit.changes).map(([col, val]) =>
      val === null ? `${qi(col)} = NULL` : `${qi(col)} = ${esc(val)}`,
    );
    const where = pkCols
      .map((col, i) => {
        const v = edit.pkValues[i];
        return v === null ? `${qi(col)} IS NULL` : `${qi(col)} = ${esc(v)}`;
      })
      .join(" AND ");
    lines.push(`UPDATE ${tbl} SET ${setParts.join(", ")} WHERE ${where};`);
  }

  for (const ins of inserts) {
    const cols = Object.keys(ins.values).filter((k) => ins.values[k] !== "");
    if (cols.length === 0) {
      lines.push(`INSERT INTO ${tbl} DEFAULT VALUES;`);
    } else {
      const vals = cols.map((k) => {
        const v = ins.values[k];
        return v.toLowerCase() === "null" ? "NULL" : esc(v);
      });
      lines.push(
        `INSERT INTO ${tbl} (${cols.map(qi).join(", ")}) VALUES (${vals.join(", ")});`,
      );
    }
  }

  lines.push("", "COMMIT;");
  return lines.join("\n");
}

// ─── DataGrid ───────────────────────────────────────────────────────────

export function DataGrid({ schema, table }: { schema: string; table: string }) {
  const connId = useStore((s) => s.activeConnectionId);
  const isSqlite = useStore((s) => s.activeConnection?.db_type === "sqlite");
  const setGridSelection = useStore((s) => s.setGridSelection);
  const tableViewStates = useStore((s) => s.tableViewStates);
  const setTableViewState = useStore((s) => s.setTableViewState);
  const viewVersion =
    useStore((s) => s.tableViewVersion[`${schema}.${table}`] ?? 0);
  const tableKey = `${schema}.${table}`;
  const saved = tableViewStates[tableKey];

  const [data, setData] = useState<QueryResult | null>(saved?.data ?? null);
  const [total, setTotal] = useState(saved?.total ?? 0);
  const [off, setOff] = useState(saved?.offset ?? 0);
  const [loading, setLoading] = useState(false);
  const [sortCol, setSortCol] = useState<string | null>(saved?.sortCol ?? null);
  const [sortDir, setSortDir] = useState<"ASC" | "DESC">(
    saved?.sortDir ?? "ASC",
  );
  const [filter, setFilter] = useState(saved?.filter ?? "");
  const [filterInput, setFilterInput] = useState(saved?.filter ?? "");
  const [showFilter, setShowFilter] = useState(!!saved?.filter);
  const [showImport, setShowImport] = useState(false);
  const [showExport, setShowExport] = useState(false);

  // ── Column widths (persisted per-table) ─────────────────────────────
  const colWidthsKey = connId ? `selekt_col_widths:${connId}:${tableKey}` : null;
  const [columnWidths, setColumnWidths] = useState<Record<number, number>>(() => {
    if (saved?.columnWidths && Object.keys(saved.columnWidths).length > 0) return saved.columnWidths;
    if (colWidthsKey) {
      try {
        const raw = localStorage.getItem(colWidthsKey);
        if (raw) return JSON.parse(raw);
      } catch { /* ignore */ }
    }
    return {};
  });

  const [sel, setSel] = useState<{ r: number; c: number } | null>(null);
  const [selectedRows, setSelectedRows] = useState<Set<number>>(new Set());
  const [rowCtxMenu, setRowCtxMenu] = useState<{ x: number; y: number; ri: number } | null>(null);
  const [inspecting, setInspecting] = useState<{
    value: string | null;
    column: string;
    typeName: string;
  } | null>(null);

  const [defaultSortReady, setDefaultSortReady] = useState(!!saved);
  const [needsLoad, setNeedsLoad] = useState(!saved?.data);

  // ── NL filter state ───────────────────────────────────────────────────
  const aiSettings = useStore((s) => s.aiSettings);
  const hasAi = !!(aiSettings.apiKey || aiSettings.provider === "ollama" || aiSettings.provider === "claude-cli");
  const [nlLoading, setNlLoading] = useState(false);
  const [nlQuery, setNlQuery] = useState<string | null>(saved?.nlQuery ?? null);
  const [nlExplanation, setNlExplanation] = useState<string | null>(saved?.nlExplanation ?? null);
  const [nlError, setNlError] = useState<string | null>(null);
  const [nlData, setNlData] = useState<QueryResult | null>(saved?.nlData ?? null);
  const [nlShowSql, setNlShowSql] = useState(saved?.nlShowSql ?? false);
  const isNlActive = nlData !== null;

  // ── Schema metadata (initialized from cache to avoid flicker on tab switch)
  const [columnDetails, setColumnDetails] = useState<ColumnDetail[]>(
    () => _colCache.get(`${schema}.${table}`) ?? [],
  );
  const [fkMap, setFkMap] = useState<Record<string, ForeignKeyDetail>>(
    () => _fkCache.get(`${schema}.${table}`) ?? {},
  );

  const pkCols = useMemo(
    () => columnDetails.filter((c) => c.is_primary_key).map((c) => c.name),
    [columnDetails],
  );
  const hasPk = pkCols.length > 0;
  const detailsMap = useMemo(() => {
    const m: Record<string, ColumnDetail> = {};
    for (const c of columnDetails) m[c.name] = c;
    return m;
  }, [columnDetails]);

  // ── Staged editing state ──────────────────────────────────────────────
  const [editCell, setEditCell] = useState<{ r: number; c: number } | null>(
    null,
  );
  const [editValue, setEditValue] = useState("");
  const [editIsNull, setEditIsNull] = useState(false);
  const [pendingEdits, setPendingEdits] = useState<PendingEdit[]>([]);
  const [pendingInserts, setPendingInserts] = useState<PendingInsert[]>([]);
  const [pendingDeletes, setPendingDeletes] = useState<Set<number>>(
    new Set(),
  );
  const [saving, setSaving] = useState(false);
  const [sqlPreview, setSqlPreview] = useState<string | null>(null);
  const [ctxMenu, setCtxMenu] = useState<{
    x: number;
    y: number;
    ri: number;
    ci: number;
  } | null>(null);

  const liveEdits = pendingEdits.filter((e) => !pendingDeletes.has(e.ri));
  const editCount = liveEdits.length;
  const insertCount = pendingInserts.length;
  const deleteCount = pendingDeletes.size;
  const hasPendingChanges = editCount + insertCount + deleteCount > 0;

  // ── Load column details + FK info ─────────────────────────────────────
  useEffect(() => {
    setGridSelection(null);
    setSel(null);
    setEditCell(null);
    setPendingEdits([]);
    setPendingInserts([]);
    setPendingDeletes(new Set());
    setSelectedRows(new Set());

    const s = tableViewStates[`${schema}.${table}`];
    if (s) {
      setData(s.data);
      setTotal(s.total);
      setOff(s.offset);
      setSortCol(s.sortCol);
      setSortDir(s.sortDir);
      setFilter(s.filter);
      setFilterInput(s.nlFilterInput ?? s.filter);
      setShowFilter(!!s.filter || !!s.nlData);
      setDefaultSortReady(true);
      setNeedsLoad(!s.data && !s.nlData);
      setNlQuery(s.nlQuery ?? null);
      setNlExplanation(s.nlExplanation ?? null);
      setNlData(s.nlData ?? null);
      setNlShowSql(s.nlShowSql ?? false);
      setNlError(null);
      setColumnWidths(s.columnWidths ?? {});
    } else {
      setData(null);
      setTotal(0);
      setOff(0);
      setFilter("");
      setFilterInput("");
      setDefaultSortReady(false);
      setNeedsLoad(true);
      setNlQuery(null);
      setNlExplanation(null);
      setNlData(null);
      setNlShowSql(false);
      setNlError(null);
      // Load column widths from localStorage for fresh views
      const lsKey = connId ? `selekt_col_widths:${connId}:${schema}.${table}` : null;
      if (lsKey) {
        try {
          const raw = localStorage.getItem(lsKey);
          setColumnWidths(raw ? JSON.parse(raw) : {});
        } catch { setColumnWidths({}); }
      } else {
        setColumnWidths({});
      }
    }

    if (!connId) return;
    let cancelled = false;

    getColumns(connId, schema, table)
      .then((cols) => {
        if (cancelled) return;
        setColumnDetails(cols);
        _colCache.set(`${schema}.${table}`, cols);
        if (!s) {
          const pk = cols.find((c) => c.is_primary_key);
          const defaultCol = pk?.name ?? cols[0]?.name ?? null;
          setSortCol(defaultCol);
          setSortDir("ASC");
          setDefaultSortReady(true);
        }
      })
      .catch(() => {
        if (cancelled) return;
        if (!s) {
          setSortCol(null);
          setSortDir("ASC");
          setDefaultSortReady(true);
        }
      });

    getForeignKeys(connId, schema, table)
      .then((fks) => {
        if (cancelled) return;
        const map: Record<string, ForeignKeyDetail> = {};
        for (const fk of fks) map[fk.column_name] = fk;
        setFkMap(map);
        _fkCache.set(`${schema}.${table}`, map);
      })
      .catch(() => {});

    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [connId, schema, table, setGridSelection]);

  // ── Data loading ──────────────────────────────────────────────────────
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
    setTableViewState(tableKey, {
      sortCol,
      sortDir,
      offset: off,
      filter,
      data,
      total,
      columnWidths: Object.keys(columnWidths).length > 0 ? columnWidths : undefined,
      nlFilterInput: nlData ? filterInput : undefined,
      nlQuery,
      nlExplanation,
      nlData,
      nlShowSql,
    });
  }, [
    tableKey,
    sortCol,
    sortDir,
    off,
    filter,
    data,
    total,
    columnWidths,
    defaultSortReady,
    setTableViewState,
    filterInput,
    nlQuery,
    nlExplanation,
    nlData,
    nlShowSql,
  ]);

  // Persist column widths to localStorage for cross-restart survival
  useEffect(() => {
    if (!colWidthsKey || Object.keys(columnWidths).length === 0) return;
    localStorage.setItem(colWidthsKey, JSON.stringify(columnWidths));
  }, [colWidthsKey, columnWidths]);

  useEffect(() => {
    if (viewVersion === 0) return;
    const s = tableViewStates[tableKey];
    if (!s) return;
    setSortCol(s.sortCol);
    setSortDir(s.sortDir);
    setOff(s.offset);
    setFilter(s.filter);
    setFilterInput(s.nlFilterInput ?? s.filter);
    setShowFilter(!!s.filter || !!s.nlData);
    setNlQuery(s.nlQuery ?? null);
    setNlExplanation(s.nlExplanation ?? null);
    setNlData(s.nlData ?? null);
    setNlShowSql(s.nlShowSql ?? false);
    setNlError(null);
    setColumnWidths(s.columnWidths ?? {});
    if (!s.nlData) setNeedsLoad(true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [viewVersion]);

  const closeCtxMenu = useCallback(() => setCtxMenu(null), []);
  const filterInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        setShowFilter((prev) => {
          if (!prev) {
            requestAnimationFrame(() => filterInputRef.current?.focus());
          }
          return !prev;
        });
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // ── Sorting / filtering ───────────────────────────────────────────────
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
  async function applyFilter() {
    const input = filterInput.trim();
    if (!input) return;

    // Clear any previous NL results
    setNlError(null);

    // Auto-detect: try parsing as SQL WHERE clause first
    const isSQL = await isSqlWhereClause(input);

    if (isSQL) {
      // Valid SQL — use directly as WHERE clause
      setFilter(input);
      setOff(0);
      setNlData(null);
      setNlQuery(null);
      setNlExplanation(null);
      setNeedsLoad(true);
    } else if (hasAi) {
      // Not valid SQL but AI is configured — send to AI
      await applyNlFilter(input);
    } else {
      // Not valid SQL and no AI — try as WHERE anyway (will show DB error)
      setFilter(input);
      setOff(0);
      setNlData(null);
      setNlQuery(null);
      setNlExplanation(null);
      setNeedsLoad(true);
    }
  }

  async function applyNlFilter(input: string) {
    if (!connId) return;
    setNlLoading(true);
    setNlError(null);
    setNlData(null);
    setNlQuery(null);
    setNlExplanation(null);
    const crossTable = mentionsOtherTable(input);
    try {
      if (crossTable) {
        await openNlQueryTab(input);
        return;
      }
      const resolved = await aiResolveFilter({
        connection_id: connId,
        schema,
        table,
        natural_language: input,
        provider: aiSettings.provider,
        api_key: aiSettings.apiKey || "",
        model: aiSettings.model || undefined,
        base_url: aiSettings.baseUrl || undefined,
      });
      setNlQuery(resolved.sql);
      setNlExplanation(resolved.explanation);
      const result = await executeQuery(connId, resolved.sql);
      setNlData(result);
      setTotal(result.row_count);
    } catch (e) {
      try {
        if (crossTable) throw e;
        await openNlQueryTab(input);
      } catch (err) {
        setNlError(String(err));
        toast.error(`Filter failed: ${err}`);
      }
    } finally {
      setNlLoading(false);
    }
  }

  function mentionsOtherTable(input: string) {
    return useStore.getState().tables.some((t) =>
      t.name !== table &&
      new RegExp(`\\b${t.name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\b`, "i").test(input));
  }

  async function openNlQueryTab(input: string) {
    if (!connId) return;
    const { sql, explanation } = await aiGenerateSql({
      prompt: `${input}\n\n(I'm browsing the table ${schema}.${table}; start from it and join other tables as needed.)`,
      connection_id: connId,
      provider: aiSettings.provider,
      api_key: aiSettings.apiKey || "",
      model: aiSettings.model || undefined,
      base_url: aiSettings.baseUrl || undefined,
    });
    if (!sql.trim()) throw new Error(explanation || "AI returned no SQL");
    handleUiAction("create_query_tab", { title: input.length > 40 ? `${input.slice(0, 40)}…` : input });
    handleUiAction("run_sql", { sql });
  }

  function clearNlFilter() {
    setNlData(null);
    setNlQuery(null);
    setNlExplanation(null);
    setNlError(null);
    setFilterInput("");
    setFilter("");
    setOff(0);
    setNeedsLoad(true);
  }
  function copy(v: string | null) {
    navigator.clipboard.writeText(v ?? "NULL");
    toast.success("Copied");
  }

  function buildInsertForRows(rowIndices: number[]): string {
    if (!displayData) return "";
    const cols = displayData.columns;
    const tbl = isSqlite ? qi(table) : `${qi(schema)}.${qi(table)}`;
    const colList = cols.map((c) => qi(c.name)).join(", ");
    const valuesList = rowIndices.map((ri) => {
      const row = displayData.rows[ri];
      const vals = cols.map((_, i) => row[i] === null ? "NULL" : esc(row[i]!)).join(", ");
      return `(${vals})`;
    });
    return `INSERT INTO ${tbl} (${colList})\nVALUES\n  ${valuesList.join(",\n  ")};`;
  }

  function buildUpdateForRows(rowIndices: number[]): string {
    if (!displayData) return "";
    const cols = displayData.columns;
    const tbl = isSqlite ? qi(table) : `${qi(schema)}.${qi(table)}`;
    return rowIndices.map((ri) => {
      const row = displayData.rows[ri];
      const pkValues = getPkValues(row);
      const setClauses = cols
        .filter((c) => !pkCols.includes(c.name))
        .map((c) => {
          const ci = cols.indexOf(c);
          const val = row[ci] === null ? "NULL" : esc(row[ci]!);
          return `  ${qi(c.name)} = ${val}`;
        })
        .join(",\n");
      const whereClauses = pkCols
        .map((col, i) => {
          const val = pkValues[i];
          return val === null ? `${qi(col)} IS NULL` : `${qi(col)} = ${esc(val)}`;
        })
        .join(" AND ");
      return `UPDATE ${tbl}\nSET\n${setClauses}\nWHERE ${whereClauses};`;
    }).join("\n\n");
  }

  function handleRowSelect(ri: number, e: React.MouseEvent) {
    if (e.metaKey || e.ctrlKey) {
      setSelectedRows((prev) => {
        const next = new Set(prev);
        if (next.has(ri)) next.delete(ri);
        else next.add(ri);
        return next;
      });
    } else if (e.shiftKey && selectedRows.size > 0) {
      const existing = Array.from(selectedRows);
      const anchor = existing[existing.length - 1];
      const from = Math.min(anchor, ri);
      const to = Math.max(anchor, ri);
      const next = new Set(selectedRows);
      for (let i = from; i <= to; i++) next.add(i);
      setSelectedRows(next);
    } else {
      setSelectedRows(new Set([ri]));
    }
  }

  function handleRowContextMenu(ri: number, e: React.MouseEvent) {
    e.preventDefault();
    if (!selectedRows.has(ri)) {
      setSelectedRows(new Set([ri]));
    }
    setRowCtxMenu({ x: e.clientX, y: e.clientY, ri });
  }


  // ── PK helpers ────────────────────────────────────────────────────────
  function getPkValues(row: (string | null)[]) {
    if (!data) return [];
    return pkCols.map((pk) => {
      const idx = data.columns.findIndex((c) => c.name === pk);
      return idx >= 0 ? row[idx] : null;
    });
  }

  // ── Stage a cell edit (local only) ────────────────────────────────────
  function startEdit(ri: number, ci: number) {
    if (!hasPk || !data) return;
    const colName = data.columns[ci].name;
    const existing = pendingEdits.find((e) => e.ri === ri);
    const pendingVal = existing?.changes[colName];
    const currentVal =
      pendingVal !== undefined ? pendingVal : data.rows[ri][ci];
    setEditCell({ r: ri, c: ci });
    setEditValue(currentVal ?? "");
    setEditIsNull(currentVal === null);
    setInspecting(null);
  }

  function stageEdit() {
    if (!data || !editCell || !hasPk) return;
    const { r: ri, c: ci } = editCell;
    const row = data.rows[ri];
    const colName = data.columns[ci].name;
    const newVal = editIsNull ? null : editValue;
    const originalVal = row[ci];

    setEditCell(null);

    if (newVal === originalVal) {
      // Value reverted to original — remove this column from pending edit
      setPendingEdits((prev) => {
        const existing = prev.find((e) => e.ri === ri);
        if (!existing) return prev;
        const { [colName]: _, ...rest } = existing.changes;
        if (Object.keys(rest).length === 0) {
          return prev.filter((e) => e.ri !== ri);
        }
        return prev.map((e) =>
          e.ri === ri ? { ...e, changes: rest } : e,
        );
      });
      return;
    }

    setPendingEdits((prev) => {
      const existing = prev.find((e) => e.ri === ri);
      if (existing) {
        return prev.map((e) =>
          e.ri === ri
            ? { ...e, changes: { ...e.changes, [colName]: newVal } }
            : e,
        );
      }
      return [
        ...prev,
        {
          ri,
          pkValues: getPkValues(row),
          changes: { [colName]: newVal },
        },
      ];
    });
  }

  function stageCellNull(ri: number, ci: number) {
    if (!data || !hasPk) return;
    const row = data.rows[ri];
    const colName = data.columns[ci].name;
    if (row[ci] === null) return;

    setPendingEdits((prev) => {
      const existing = prev.find((e) => e.ri === ri);
      if (existing) {
        return prev.map((e) =>
          e.ri === ri
            ? { ...e, changes: { ...e.changes, [colName]: null } }
            : e,
        );
      }
      return [
        ...prev,
        { ri, pkValues: getPkValues(row), changes: { [colName]: null } },
      ];
    });
  }

  // ── Stage insert ──────────────────────────────────────────────────────
  const [focusInsertId, setFocusInsertId] = useState<string | null>(null);

  function stageInsert() {
    const id = crypto.randomUUID();
    setPendingInserts((prev) => [...prev, { id, values: {} }]);
    setFocusInsertId(id);
  }

  function updateInsertValue(id: string, col: string, val: string) {
    setPendingInserts((prev) =>
      prev.map((ins) =>
        ins.id === id
          ? { ...ins, values: { ...ins.values, [col]: val } }
          : ins,
      ),
    );
  }

  function removeInsert(id: string) {
    setPendingInserts((prev) => prev.filter((ins) => ins.id !== id));
  }

  // ── Stage delete ──────────────────────────────────────────────────────
  function stageDelete(ri: number) {
    setPendingDeletes((prev) => {
      const next = new Set(prev);
      if (next.has(ri)) {
        next.delete(ri);
      } else {
        next.add(ri);
      }
      return next;
    });
    setPendingEdits((prev) => prev.filter((e) => e.ri !== ri));
  }

  // ── Discard all changes ───────────────────────────────────────────────
  function discardChanges() {
    setPendingEdits([]);
    setPendingInserts([]);
    setPendingDeletes(new Set());
    setEditCell(null);
    setSqlPreview(null);
  }

  // ── Save all changes ──────────────────────────────────────────────────
  async function saveChanges() {
    if (!connId || !data) return;
    setSaving(true);
    setSqlPreview(null);
    try {
      const edits = pendingEdits
        .filter((e) => !pendingDeletes.has(e.ri))
        .map((e) => ({
          pk_values: e.pkValues,
          changes: e.changes,
        }));
      const inserts = pendingInserts.map((ins) => {
        const cols = Object.keys(ins.values).filter(
          (k) => ins.values[k] !== "",
        );
        const vals = cols.map((k) => {
          const v = ins.values[k];
          return v.toLowerCase() === "null" ? null : v;
        });
        return { columns: cols, values: vals };
      });
      const deletes = [...pendingDeletes].map((ri) => ({
        pk_values: getPkValues(data.rows[ri]),
      }));

      const result = await applyChanges(connId, {
        schema,
        table,
        pk_columns: pkCols,
        edits,
        inserts,
        deletes,
      });

      const parts: string[] = [];
      if (result.deleted > 0)
        parts.push(`${result.deleted} deleted`);
      if (result.updated > 0)
        parts.push(`${result.updated} updated`);
      if (result.inserted > 0)
        parts.push(`${result.inserted} inserted`);
      toast.success(parts.join(", ") || "No changes applied");

      discardChanges();
      setNeedsLoad(true);
    } catch (e) {
      toast.error(`${e}`);
    } finally {
      setSaving(false);
    }
  }

  // ── FK navigation ─────────────────────────────────────────────────────
  function navigateFk(colName: string, value: string | null) {
    const fk = fkMap[colName];
    if (!fk || value === null) return;
    const store = useStore.getState();
    const targetKey = `${fk.foreign_schema}.${fk.foreign_table}`;
    const escapedCol = fk.foreign_column.replace(/"/g, '""');
    const escapedVal = value.replace(/'/g, "''");
    const filterStr = `"${escapedCol}" = '${escapedVal}'`;
    store.setTableViewState(targetKey, {
      sortCol: null,
      sortDir: "ASC",
      offset: 0,
      filter: filterStr,
      data: null,
      total: 0,
    });
    store.addTab({
      id: `content-${fk.foreign_schema}-${fk.foreign_table}`,
      type: "content",
      title: fk.foreign_table,
      schema: fk.foreign_schema,
      table: fk.foreign_table,
    });
    store.bumpTableView(targetKey);
  }

  // ── Insert placeholder ────────────────────────────────────────────────
  function getInsertPlaceholder(colName: string): string {
    const d = detailsMap[colName];
    if (!d) return "";
    if (d.default_value?.includes("nextval") || (isSqlite && d.is_primary_key && /integer/i.test(d.type_name))) return "auto";
    if (d.default_value) return "default";
    if (d.nullable) return "null";
    return "required";
  }

  // ── Get display value for a cell (incorporating pending edits) ────────
  function getCellDisplay(
    ri: number,
    colName: string,
    originalVal: string | null,
  ): { value: string | null; edited: boolean } {
    const edit = pendingEdits.find((e) => e.ri === ri);
    if (edit && colName in edit.changes) {
      return { value: edit.changes[colName], edited: true };
    }
    return { value: originalVal, edited: false };
  }

  // ── Summary text ──────────────────────────────────────────────────────
  function changeSummary(): string {
    const parts: string[] = [];
    if (insertCount > 0)
      parts.push(`${insertCount} new row${insertCount > 1 ? "s" : ""}`);
    if (editCount > 0)
      parts.push(
        `${editCount} edited row${editCount > 1 ? "s" : ""}`,
      );
    if (deleteCount > 0)
      parts.push(
        `${deleteCount} deletion${deleteCount > 1 ? "s" : ""}`,
      );
    return parts.join(", ");
  }

  const displayData = isNlActive ? nlData : data;
  const displayTotal = isNlActive ? (nlData?.row_count ?? 0) : total;

  const page = Math.floor(off / PAGE) + 1;
  const pages = Math.max(1, Math.ceil(displayTotal / PAGE));

  // ─── Render ───────────────────────────────────────────────────────────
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
          title="Filter (⌘F)"
          active={showFilter || !!filter}
        />
        <ToolbarBtn
          onClick={() => setShowImport(true)}
          icon={<DownloadSimple size={13} />}
          title="Import data"
        />
        <ToolbarBtn
          onClick={() => setShowExport(true)}
          icon={<UploadSimple size={13} />}
          title="Export table"
        />

        <div className="w-px h-4 bg-line-soft mx-1" />

        {hasPk && (
          <>
            <ToolbarBtn
              onClick={stageInsert}
              icon={<Plus size={13} weight="bold" />}
              title="Add row"
            />
            {sel && !pendingDeletes.has(sel.r) && (
              <ToolbarBtn
                onClick={() => stageDelete(sel.r)}
                icon={<Trash size={13} />}
                title="Mark row for deletion"
                danger
              />
            )}
          </>
        )}

        {!hasPk && columnDetails.length > 0 && (
          <span className="flex items-center gap-1.5 text-[10px] text-text-4 tracking-wider">
            <Warning size={11} className="text-warn" />
            NO PK &mdash; READ-ONLY
          </span>
        )}

        <div className="ml-4 flex items-baseline gap-2 label-eyebrow text-text-3">
          <span className="text-text font-mono text-[12px] tabular font-semibold tracking-normal">
            {displayTotal.toLocaleString()}
          </span>
          <span>ROWS</span>
          {isNlActive && (
            <span className="text-accent text-[9px] font-semibold tracking-wider ml-1">
              AI FILTER
            </span>
          )}
        </div>

        <div className="ml-auto flex items-center gap-4 min-w-0">
          {saving && (
            <CircleNotch
              size={12}
              className="animate-spin text-accent shrink-0"
            />
          )}
          {displayData && (
            <span className="font-mono text-[10px] text-text-4 tabular tracking-wider shrink-0">
              {displayData.execution_time_ms}MS
            </span>
          )}
          <span className="font-mono text-[10px] text-text-4 tabular tracking-wider truncate">
            {isSqlite ? table : `${schema}.${table}`}
          </span>
        </div>
      </div>

      {showFilter && (
        <div className="shrink-0 border-b border-line-soft bg-panel relative z-20">
          <div className="flex items-center gap-3 px-5 h-9">
            <span className="font-semibold text-accent text-[11px] tracking-wider shrink-0">
              {hasAi ? "FILTER" : "WHERE"}
            </span>

            <input
              ref={filterInputRef}
              value={filterInput}
              onChange={(e) => setFilterInput(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && applyFilter()}
              placeholder={
                hasAi
                  ? "status = 'active' \u00b7 or \u00b7 users who signed up this month"
                  : isSqlite ? "name LIKE '%john%' AND age > 25" : "name ILIKE '%john%' AND age > 25"
              }
              className="flex-1 min-w-0 h-7 px-3 rounded bg-inset border border-line-soft font-mono text-[12px] text-text focus:border-line-strong focus:bg-bg transition-colors placeholder:text-text-4"
            />

            <button
              onClick={applyFilter}
              disabled={nlLoading}
              className="shrink-0 h-7 px-3 rounded bg-accent text-bg text-[10px] font-bold tracking-wider hover:bg-accent-bright transition-colors disabled:opacity-40"
            >
              {nlLoading ? (
                <CircleNotch size={12} className="animate-spin" />
              ) : (
                "APPLY"
              )}
            </button>

            {(filter || isNlActive) && (
              <button
                onClick={isNlActive ? clearNlFilter : () => {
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

          {/* Resolved NL query bar */}
          {nlQuery && nlData && (
            <div className="flex items-center gap-2 px-5 h-8 border-t border-line-soft/50 bg-accent-soft/20">
              <AiIcon size={10} weight="fill" className="text-accent shrink-0" />
              <span className="text-[11px] text-text-2 truncate flex-1 min-w-0">
                {nlExplanation}
              </span>
              <span className="font-mono text-[10px] text-accent tabular shrink-0">
                {nlData.row_count} rows
              </span>
              <button
                onClick={() => setNlShowSql((s) => !s)}
                className="shrink-0 flex items-center gap-1 text-[10px] text-text-3 hover:text-accent tracking-wider transition-colors"
              >
                SQL
                <CaretDoubleRight
                  size={9}
                  weight="bold"
                  className={`transition-transform ${nlShowSql ? "rotate-90" : ""}`}
                />
              </button>
            </div>
          )}
          {nlShowSql && nlQuery && (
            <div className="relative group/nlsql px-5 py-2.5 border-t border-line-soft/50 bg-inset/50">
              <pre className="font-mono text-[11px] whitespace-pre leading-[1.7]">
                {formatAndHighlightSql(nlQuery).map((line, i) => (
                  <div key={i}>{line}</div>
                ))}
              </pre>
              <button
                onClick={() => {
                  navigator.clipboard.writeText(formatSql(nlQuery));
                  toast.success("SQL copied");
                }}
                className="absolute top-2 right-4 p-1.5 rounded text-text-4 hover:text-text hover:bg-hover opacity-0 group-hover/nlsql:opacity-100 transition-opacity"
                title="Copy SQL"
              >
                <Copy size={12} />
              </button>
            </div>
          )}
          {nlError && (
            <div className="flex items-center gap-2 px-5 h-8 border-t border-line-soft/50 bg-bad/5">
              <span className="text-[11px] text-bad truncate">{nlError}</span>
            </div>
          )}
        </div>
      )}

      {/* Table + Cell Detail */}
      <div className="flex-1 overflow-hidden min-h-0">
        {(loading || nlLoading) && !displayData ? (
          <div className="flex items-center justify-center h-full bg-bg">
            <CircleNotch size={18} className="animate-spin text-accent" />
          </div>
        ) : displayData && displayData.columns.length > 0 ? (
          <PanelGroup orientation="vertical" id={`pg-grid-${tableKey}`}>
            <Panel minSize="20%">
              <VirtualTable
                data={displayData}
                off={isNlActive ? 0 : off}
                sel={sel}
                sortCol={isNlActive ? null : sortCol}
                sortDir={sortDir}
                onSort={isNlActive ? () => {} : sort}
                onSelect={(ri, ci, row) => {
                  setSel({ r: ri, c: ci });
                  const colNames = displayData.columns;
                  const rowObj: Record<string, string | null> = {};
                  row.forEach((v, idx) => {
                    rowObj[colNames[idx].name] = v;
                  });
                  setGridSelection({
                    column: colNames[ci].name,
                    value: row[ci],
                    row: rowObj,
                  });
                }}
                onCopy={copy}
                onInspect={(ri, ci) => {
                  setInspecting({
                    value: displayData.rows[ri][ci],
                    column: displayData.columns[ci].name,
                    typeName: displayData.columns[ci].type_name,
                  });
                }}
                onContextMenu={(e, ri, ci) => {
                  e.preventDefault();
                  e.stopPropagation();
                  setCtxMenu({ x: e.clientX, y: e.clientY, ri, ci });
                }}
                editCell={editCell}
                editValue={editValue}
                editIsNull={editIsNull}
                onStartEdit={isNlActive ? () => {} : startEdit}
                onEditValueChange={(v) => {
                  setEditValue(v);
                  setEditIsNull(false);
                }}
                onToggleNull={() => setEditIsNull((n) => !n)}
                onSaveEdit={stageEdit}
                onCancelEdit={() => setEditCell(null)}
                fkMap={isNlActive ? {} : fkMap}
                hasPk={isNlActive ? false : hasPk}
                onNavigateFk={navigateFk}
                saving={saving}
                getCellDisplay={getCellDisplay}
                pendingDeletes={pendingDeletes}
                onToggleDelete={stageDelete}
                pendingInserts={pendingInserts}
                onInsertChange={updateInsertValue}
                onRemoveInsert={removeInsert}
                getInsertPlaceholder={getInsertPlaceholder}
                onAddInsert={stageInsert}
                focusInsertId={focusInsertId}
                clearFocusInsertId={() => setFocusInsertId(null)}
                columnWidths={columnWidths}
                onColumnWidthsChange={setColumnWidths}
                selectedRows={selectedRows}
                onRowSelect={handleRowSelect}
                onRowContextMenu={handleRowContextMenu}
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
              {isNlActive ? "NO ROWS MATCH AI FILTER" : filter ? "NO ROWS MATCH FILTER" : "TABLE IS EMPTY"}
            </span>
            {hasPk && !filter && !isNlActive && (
              <button
                onClick={stageInsert}
                className="mt-2 flex items-center gap-2 h-7 px-4 rounded bg-accent text-bg text-[10px] font-bold tracking-wider hover:bg-accent-bright transition-colors"
              >
                <Plus size={11} weight="bold" /> ADD ROW
              </button>
            )}
          </div>
        )}
      </div>

      {/* Pending changes bar */}
      {hasPendingChanges && (
        <div className="shrink-0 flex items-center gap-3 px-5 h-10 border-t border-accent/30 bg-accent-soft/30">
          <button
            onClick={discardChanges}
            className="shrink-0 h-7 px-3 rounded border border-line-soft text-text-3 text-[10px] font-semibold tracking-wider hover:text-text hover:bg-hover transition-colors"
          >
            Discard Changes
          </button>
          <span className="flex-1 text-[11px] text-text-2 tabular">
            {changeSummary()}
          </span>
          <button
            onClick={() => {
              if (!data) return;
              setSqlPreview(
                buildSqlPreview(
                  schema,
                  table,
                  pkCols,
                  pendingEdits,
                  pendingInserts,
                  pendingDeletes,
                  data,
                  getPkValues,
                  isSqlite,
                ),
              );
            }}
            className="shrink-0 h-7 px-3 rounded border border-line-soft text-text-3 text-[10px] font-semibold tracking-wider hover:text-text hover:bg-hover transition-colors"
          >
            SQL Preview
          </button>
          <button
            onClick={saveChanges}
            disabled={saving}
            className="shrink-0 h-7 px-4 rounded bg-accent text-bg text-[10px] font-bold tracking-wider hover:bg-accent-bright transition-colors disabled:opacity-40"
          >
            {saving ? "Saving\u2026" : "Save Changes"}
          </button>
        </div>
      )}

      {/* Pagination */}
      <div className="shrink-0 flex items-center justify-between px-5 h-9 border-t border-line-soft bg-panel">
        <span className="font-mono text-[11px] tabular text-text-3">
          {isNlActive ? (
            <>
              {displayTotal.toLocaleString()}
              <span className="text-text-4 ml-1.5">matching rows</span>
            </>
          ) : (
            <>
              {(off + 1).toLocaleString()}
              <span className="text-text-4 mx-1.5">&ndash;</span>
              {Math.min(off + PAGE, displayTotal).toLocaleString()}
              <span className="text-text-4 mx-2.5">/</span>
              {displayTotal.toLocaleString()}
            </>
          )}
        </span>
        {!isNlActive && (
          <div className="flex items-center gap-1.5">
            <button
              onClick={() => {
                setOff(Math.max(0, off - PAGE));
                setNeedsLoad(true);
              }}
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
              onClick={() => {
                setOff(Math.min((pages - 1) * PAGE, off + PAGE));
                setNeedsLoad(true);
              }}
              disabled={off + PAGE >= displayTotal}
              className="p-1.5 rounded text-text-3 hover:text-accent hover:bg-hover disabled:opacity-20 disabled:hover:bg-transparent disabled:hover:text-text-3 transition-colors"
            >
              <CaretRight size={12} weight="bold" />
            </button>
          </div>
        )}
      </div>

      {/* Context menu */}
      {ctxMenu && displayData && (
        <ContextMenu x={ctxMenu.x} y={ctxMenu.y} onClose={closeCtxMenu}>
          {hasPk && !isNlActive && (
            <CtxItem
              icon={<PencilSimple size={14} />}
              onClick={() => {
                startEdit(ctxMenu.ri, ctxMenu.ci);
                setCtxMenu(null);
              }}
            >
              Edit Cell
            </CtxItem>
          )}
          {hasPk && !isNlActive && displayData.rows[ctxMenu.ri][ctxMenu.ci] !== null && (
            <CtxItem
              icon={<Empty size={14} />}
              onClick={() => {
                stageCellNull(ctxMenu.ri, ctxMenu.ci);
                setCtxMenu(null);
              }}
            >
              Set NULL
            </CtxItem>
          )}
          <CtxItem
            icon={<Copy size={14} />}
            onClick={() => {
              copy(displayData.rows[ctxMenu.ri][ctxMenu.ci]);
              setCtxMenu(null);
            }}
          >
            Copy Value
          </CtxItem>
          <CtxItem
            icon={<ArrowsOutSimple size={14} />}
            onClick={() => {
              setInspecting({
                value: displayData.rows[ctxMenu.ri][ctxMenu.ci],
                column: displayData.columns[ctxMenu.ci].name,
                typeName: displayData.columns[ctxMenu.ci].type_name,
              });
              setCtxMenu(null);
            }}
          >
            Inspect Cell
          </CtxItem>
          <CtxSeparator />
          <CtxItem
            icon={<ClipboardText size={14} />}
            onClick={() => {
              const row = displayData.rows[ctxMenu.ri];
              const cols = displayData.columns;
              const tbl = isSqlite ? qi(table) : `${qi(schema)}.${qi(table)}`;
              const colList = cols.map((c) => qi(c.name)).join(", ");
              const valList = cols.map((_, i) => row[i] === null ? "NULL" : esc(row[i]!)).join(", ");
              const stmt = `INSERT INTO ${tbl} (${colList})\nVALUES (${valList});`;
              navigator.clipboard.writeText(stmt);
              toast.success("INSERT statement copied");
              setCtxMenu(null);
            }}
          >
            Copy as INSERT
          </CtxItem>
          {hasPk && (
            <CtxItem
              icon={<ClipboardText size={14} />}
              onClick={() => {
                const row = displayData.rows[ctxMenu.ri];
                const cols = displayData.columns;
                const tbl = isSqlite ? qi(table) : `${qi(schema)}.${qi(table)}`;
                const pkValues = getPkValues(row);
                const setClauses = cols
                  .filter((c) => !pkCols.includes(c.name))
                  .map((c, _i, arr) => {
                    const ci = cols.indexOf(c);
                    const val = row[ci] === null ? "NULL" : esc(row[ci]!);
                    return `  ${qi(c.name)} = ${val}`;
                  })
                  .join(",\n");
                const whereClauses = pkCols
                  .map((col, i) => {
                    const val = pkValues[i];
                    return val === null ? `${qi(col)} IS NULL` : `${qi(col)} = ${esc(val)}`;
                  })
                  .join(" AND ");
                const stmt = `UPDATE ${tbl}\nSET\n${setClauses}\nWHERE ${whereClauses};`;
                navigator.clipboard.writeText(stmt);
                toast.success("UPDATE statement copied");
                setCtxMenu(null);
              }}
            >
              Copy as UPDATE
            </CtxItem>
          )}

          {!isNlActive && fkMap[displayData.columns[ctxMenu.ci]?.name] &&
            displayData.rows[ctxMenu.ri][ctxMenu.ci] !== null && (
              <>
                <CtxSeparator />
                <CtxItem
                  icon={<ArrowSquareOut size={14} />}
                  onClick={() => {
                    navigateFk(
                      displayData.columns[ctxMenu.ci].name,
                      displayData.rows[ctxMenu.ri][ctxMenu.ci],
                    );
                    setCtxMenu(null);
                  }}
                  accent
                >
                  {fkMap[displayData.columns[ctxMenu.ci].name].foreign_table}
                </CtxItem>
              </>
            )}

          {hasPk && !isNlActive && (
            <>
              <CtxSeparator />
              <CtxItem
                icon={
                  pendingDeletes.has(ctxMenu.ri) ? (
                    <ArrowUUpLeft size={14} />
                  ) : (
                    <Trash size={14} />
                  )
                }
                onClick={() => {
                  stageDelete(ctxMenu.ri);
                  setCtxMenu(null);
                }}
                danger={!pendingDeletes.has(ctxMenu.ri)}
              >
                {pendingDeletes.has(ctxMenu.ri)
                  ? "Undo Delete"
                  : "Delete Row"}
              </CtxItem>
            </>
          )}
        </ContextMenu>
      )}

      {/* Row context menu (# column) */}
      {rowCtxMenu && displayData && (() => {
        const rows = Array.from(selectedRows).sort((a, b) => a - b);
        const count = rows.length;
        const multi = count > 1;
        return (
          <ContextMenu x={rowCtxMenu.x} y={rowCtxMenu.y} onClose={() => setRowCtxMenu(null)}>
            <CtxItem
              icon={<ClipboardText size={14} />}
              onClick={() => {
                navigator.clipboard.writeText(buildInsertForRows(rows));
                toast.success(`INSERT for ${count} row${multi ? "s" : ""} copied`);
                setRowCtxMenu(null);
              }}
            >
              Copy as INSERT{multi ? ` (${count})` : ""}
            </CtxItem>
            {hasPk && (
              <CtxItem
                icon={<ClipboardText size={14} />}
                onClick={() => {
                  navigator.clipboard.writeText(buildUpdateForRows(rows));
                  toast.success(`UPDATE for ${count} row${multi ? "s" : ""} copied`);
                  setRowCtxMenu(null);
                }}
              >
                Copy as UPDATE{multi ? ` (${count})` : ""}
              </CtxItem>
            )}
            <CtxItem
              icon={<Copy size={14} />}
              onClick={() => {
                const cols = displayData.columns;
                const header = cols.map((c) => c.name).join("\t");
                const rowData = rows.map((ri) =>
                  displayData.rows[ri].map((v) => v ?? "NULL").join("\t")
                ).join("\n");
                navigator.clipboard.writeText(`${header}\n${rowData}`);
                toast.success(`${count} row${multi ? "s" : ""} copied`);
                setRowCtxMenu(null);
              }}
            >
              Copy Row{multi ? `s (${count})` : ""}
            </CtxItem>
            {hasPk && !isNlActive && (
              <>
                <CtxSeparator />
                <CtxItem
                  icon={<Trash size={14} />}
                  danger
                  onClick={() => {
                    for (const ri of rows) {
                      if (!pendingDeletes.has(ri)) stageDelete(ri);
                    }
                    setRowCtxMenu(null);
                    setSelectedRows(new Set());
                  }}
                >
                  Delete Row{multi ? `s (${count})` : ""}
                </CtxItem>
              </>
            )}
          </ContextMenu>
        );
      })()}

      {/* Import Dialog */}
      {showImport && (
        <ImportDialog
          schema={schema}
          table={table}
          onClose={() => setShowImport(false)}
          onComplete={() => { setShowImport(false); load(); }}
        />
      )}

      {/* Export Dialog */}
      {showExport && (
        <ExportDialog
          schema={schema}
          table={table}
          onClose={() => setShowExport(false)}
        />
      )}

      {/* SQL Preview modal */}
      {sqlPreview &&
        createPortal(
          <div
            className="fixed inset-0 z-[9999] flex items-center justify-center"
            onMouseDown={() => setSqlPreview(null)}
          >
            <div className="absolute inset-0 bg-bg/70 backdrop-blur-sm" />
            <div
              className="relative w-full max-w-[640px] max-h-[70vh] flex flex-col rounded-md border border-line bg-panel shadow-[0_24px_72px_rgba(0,0,0,0.55)] overflow-hidden animate-scale-in"
              onMouseDown={(e) => e.stopPropagation()}
            >
              <div className="flex items-center justify-between px-4 h-9 border-b border-line-soft bg-inset">
                <span className="label-eyebrow text-accent/80">
                  SQL PREVIEW
                </span>
                <button
                  onClick={() => setSqlPreview(null)}
                  className="p-1 rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
                >
                  <X size={12} weight="bold" />
                </button>
              </div>
              <div className="flex-1 overflow-auto p-4">
                <pre className="font-mono text-[12px] text-text whitespace-pre-wrap leading-relaxed">
                  {sqlPreview}
                </pre>
              </div>
              <div className="flex items-center justify-end gap-2 px-4 h-11 border-t border-line-soft bg-inset">
                <button
                  onClick={() => {
                    navigator.clipboard.writeText(sqlPreview);
                    toast.success("SQL copied");
                  }}
                  className="h-7 px-3 rounded border border-line-soft text-text-3 text-[10px] tracking-wider font-semibold hover:text-text hover:bg-hover transition-colors"
                >
                  Copy
                </button>
                <button
                  onClick={() => {
                    setSqlPreview(null);
                    saveChanges();
                  }}
                  disabled={saving}
                  className="h-7 px-4 rounded bg-accent text-bg text-[10px] font-bold tracking-wider hover:bg-accent-bright transition-colors disabled:opacity-40"
                >
                  Execute
                </button>
              </div>
            </div>
          </div>,
          document.body,
        )}
    </div>
  );
}

// ─── Virtual Table ──────────────────────────────────────────────────────

const ROW_HEIGHT = 32;
const HEADER_HEIGHT = 36;
const DEFAULT_COL_WIDTH = 200;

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
  onContextMenu,
  editCell,
  editValue,
  editIsNull,
  onStartEdit,
  onEditValueChange,
  onToggleNull,
  onSaveEdit,
  onCancelEdit,
  fkMap,
  hasPk,
  onNavigateFk,
  saving,
  getCellDisplay,
  pendingDeletes,
  onToggleDelete,
  pendingInserts,
  onInsertChange,
  onRemoveInsert,
  getInsertPlaceholder,
  onAddInsert,
  focusInsertId,
  clearFocusInsertId,
  columnWidths,
  onColumnWidthsChange,
  selectedRows,
  onRowSelect,
  onRowContextMenu,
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
  onContextMenu: (e: React.MouseEvent, ri: number, ci: number) => void;
  editCell: { r: number; c: number } | null;
  editValue: string;
  editIsNull: boolean;
  onStartEdit: (r: number, c: number) => void;
  onEditValueChange: (v: string) => void;
  onToggleNull: () => void;
  onSaveEdit: () => void;
  onCancelEdit: () => void;
  fkMap: Record<string, ForeignKeyDetail>;
  hasPk: boolean;
  onNavigateFk: (col: string, val: string | null) => void;
  saving: boolean;
  getCellDisplay: (
    ri: number,
    colName: string,
    original: string | null,
  ) => { value: string | null; edited: boolean };
  pendingDeletes: Set<number>;
  onToggleDelete: (ri: number) => void;
  pendingInserts: PendingInsert[];
  onInsertChange: (id: string, col: string, val: string) => void;
  onRemoveInsert: (id: string) => void;
  getInsertPlaceholder: (col: string) => string;
  onAddInsert: () => void;
  focusInsertId: string | null;
  clearFocusInsertId: () => void;
  columnWidths: Record<number, number>;
  onColumnWidthsChange: (widths: Record<number, number>) => void;
  selectedRows: Set<number>;
  onRowSelect: (ri: number, e: React.MouseEvent) => void;
  onRowContextMenu: (ri: number, e: React.MouseEvent) => void;
}) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const editInputRef = useRef<HTMLInputElement>(null);
  const insertFocusRef = useRef<HTMLInputElement>(null);
  const thRefs = useRef<(HTMLTableCellElement | null)[]>([]);
  const resizing = useRef<{
    ci: number;
    startX: number;
    startWidth: number;
  } | null>(null);
  const justResized = useRef(false);

  const columnWidthsRef = useRef(columnWidths);
  columnWidthsRef.current = columnWidths;

  const onResizeStart = useCallback(
    (e: React.MouseEvent, ci: number) => {
      e.preventDefault();
      e.stopPropagation();
      const th = thRefs.current[ci];
      const startWidth = columnWidthsRef.current[ci] ?? th?.offsetWidth ?? DEFAULT_COL_WIDTH;
      resizing.current = { ci, startX: e.clientX, startWidth };

      const onMouseMove = (ev: MouseEvent) => {
        if (!resizing.current) return;
        const delta = ev.clientX - resizing.current.startX;
        const newWidth = Math.max(60, resizing.current.startWidth + delta);
        onColumnWidthsChange({ ...columnWidthsRef.current, [resizing.current!.ci]: newWidth });
      };
      const onMouseUp = () => {
        resizing.current = null;
        justResized.current = true;
        requestAnimationFrame(() => { justResized.current = false; });
        document.removeEventListener("mousemove", onMouseMove);
        document.removeEventListener("mouseup", onMouseUp);
        document.body.style.cursor = "";
        document.body.style.userSelect = "";
      };
      document.addEventListener("mousemove", onMouseMove);
      document.addEventListener("mouseup", onMouseUp);
      document.body.style.cursor = "col-resize";
      document.body.style.userSelect = "none";
    },
    [onColumnWidthsChange],
  );

  const totalRows = data.rows.length + pendingInserts.length + 1; // +1 for ghost row

  const virtualizer = useVirtualizer({
    count: totalRows,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 10,
  });

  useEffect(() => {
    if (editCell) {
      const t = setTimeout(() => editInputRef.current?.focus(), 20);
      return () => clearTimeout(t);
    }
  }, [editCell]);

  useEffect(() => {
    if (focusInsertId) {
      const t = setTimeout(() => {
        insertFocusRef.current?.focus();
        clearFocusInsertId();
      }, 30);
      return () => clearTimeout(t);
    }
  }, [focusInsertId, clearFocusInsertId]);

  const dataRowCount = data.rows.length;

  const tableWidth = 56 + data.columns.reduce(
    (sum, _, i) => sum + (columnWidths[i] ?? DEFAULT_COL_WIDTH),
    0,
  );

  return (
    <div ref={scrollRef} className="h-full overflow-auto bg-bg">
      <table
        className="border-collapse selectable"
        style={{
          tableLayout: "fixed",
          width: tableWidth,
          minWidth: "100%",
        }}
      >
        <thead className="sticky top-0 z-10">
          <tr>
            <th
              className="px-4 text-right text-text-4 font-normal bg-panel border-b border-r border-line-soft text-[10px] tracking-wider tabular"
              style={{ height: HEADER_HEIGHT, width: 56 }}
            >
              #
            </th>
            {data.columns.map((col, i) => {
              const fk = fkMap[col.name];
              const w = columnWidths[i];
              return (
                <th
                  key={col.name}
                  ref={(el) => { thRefs.current[i] = el; }}
                  onClick={() => { if (!justResized.current) onSort(col.name); }}
                  className="relative px-6 text-left bg-panel border-b border-r border-line-soft cursor-pointer hover:bg-hover select-none whitespace-nowrap overflow-hidden transition-colors"
                  style={{
                    height: HEADER_HEIGHT,
                    width: w ?? DEFAULT_COL_WIDTH,
                  }}
                >
                  <div className="flex items-baseline gap-3 pr-4">
                    <span className="font-mono font-semibold text-[12px] text-text truncate">
                      {col.name}
                    </span>
                    <span className="font-mono text-[10px] text-text-3 lowercase tracking-wider shrink-0">
                      {col.type_name}
                    </span>
                    {fk && (
                      <span
                        className="text-info self-center shrink-0"
                        title={`FK \u2192 ${fk.foreign_schema}.${fk.foreign_table}.${fk.foreign_column}`}
                      >
                        <Link size={9} weight="bold" />
                      </span>
                    )}
                    {sortCol === col.name && (
                      <span className="text-accent ml-auto shrink-0">
                        {sortDir === "ASC" ? (
                          <CaretUp size={9} weight="bold" />
                        ) : (
                          <CaretDown size={9} weight="bold" />
                        )}
                      </span>
                    )}
                  </div>
                  <div
                    onMouseDown={(e) => onResizeStart(e, i)}
                    className="absolute right-0 top-0 bottom-0 w-[5px] cursor-col-resize z-10 hover:bg-accent/30 active:bg-accent/50 transition-colors"
                  />
                </th>
              );
            })}
            <th className="bg-panel border-b border-line-soft" style={{ height: HEADER_HEIGHT }} />
          </tr>
        </thead>
        <tbody>
          {virtualizer.getVirtualItems().length > 0 && (
            <tr style={{ height: virtualizer.getVirtualItems()[0].start }}>
              <td colSpan={data.columns.length + 2} />
            </tr>
          )}
          {virtualizer.getVirtualItems().map((vRow) => {
            const vi = vRow.index;

            // Data row
            if (vi < dataRowCount) {
              const ri = vi;
              const row = data.rows[ri];
              const isDeleted = pendingDeletes.has(ri);
              return (
                <tr
                  key={`data-${ri}`}
                  data-index={ri}
                  className={`border-b border-line-soft transition-colors ${
                    isDeleted
                      ? "bg-bad/8 hover:bg-bad/12"
                      : selectedRows.has(ri)
                        ? "bg-accent-soft/60"
                        : ri % 2 === 1
                          ? "bg-white/[0.02] hover:bg-accent-soft/40"
                          : "hover:bg-accent-soft/40"
                  }`}
                  style={{ height: ROW_HEIGHT }}
                >
                  <td
                    className={`w-14 px-4 text-right tabular text-[10px] border-r border-line-soft select-none cursor-pointer ${
                      isDeleted ? "text-bad line-through" : selectedRows.has(ri) ? "text-accent font-semibold" : "text-text-4"
                    } hover:text-accent hover:bg-accent-soft/50`}
                    onClick={(e) => onRowSelect(ri, e)}
                    onContextMenu={(e) => onRowContextMenu(ri, e)}
                  >
                    {off + ri + 1}
                  </td>
                  {row.map((originalCell, ci) => {
                    const selected = sel?.r === ri && sel?.c === ci;
                    const isEditing =
                      editCell?.r === ri && editCell?.c === ci;
                    const colName = data.columns[ci].name;
                    const fk = fkMap[colName];
                    const { value: cell, edited } = getCellDisplay(
                      ri,
                      colName,
                      originalCell,
                    );

                    return (
                      <td
                        key={ci}
                        onClick={() => {
                          if (!isEditing) onSelect(ri, ci, row);
                        }}
                        onDoubleClick={() => {
                          if (hasPk && !isDeleted) onStartEdit(ri, ci);
                          else if (!hasPk) onInspect(ri, ci);
                        }}
                        onContextMenu={(e) => onContextMenu(e, ri, ci)}
                        className={`group/cell relative px-6 overflow-hidden transition-colors cursor-default border-r border-line-soft ${
                          isDeleted
                            ? ""
                            : edited
                              ? "bg-accent-soft/50"
                              : selected && !isEditing
                                ? "bg-accent-medium"
                                : ""
                        }`}
                        title={isEditing ? undefined : (cell ?? "NULL")}
                        style={{ height: ROW_HEIGHT }}
                      >
                        {isEditing ? (
                          <div className="flex items-center gap-1 -mx-2">
                            <input
                              ref={editInputRef}
                              value={editIsNull ? "" : editValue}
                              onChange={(e) =>
                                onEditValueChange(e.target.value)
                              }
                              disabled={editIsNull || saving}
                              placeholder={editIsNull ? "NULL" : ""}
                              onKeyDown={(e) => {
                                if (e.key === "Enter") {
                                  e.preventDefault();
                                  onSaveEdit();
                                }
                                if (e.key === "Escape") {
                                  e.preventDefault();
                                  onCancelEdit();
                                }
                              }}
                              onBlur={(e) => {
                                const related =
                                  e.relatedTarget as HTMLElement | null;
                                if (related?.dataset?.editAction)
                                  return;
                                onCancelEdit();
                              }}
                              className={`flex-1 min-w-0 font-mono text-[12px] bg-bg border border-accent rounded px-2 h-6 outline-none transition-colors ${
                                editIsNull
                                  ? "text-text-4 italic"
                                  : "text-text"
                              }`}
                            />
                            <button
                              data-edit-action="null"
                              tabIndex={-1}
                              onMouseDown={(e) => e.preventDefault()}
                              onClick={(e) => {
                                e.stopPropagation();
                                onToggleNull();
                                editInputRef.current?.focus();
                              }}
                              className={`shrink-0 text-[9px] font-bold w-5 h-5 rounded flex items-center justify-center transition-colors ${
                                editIsNull
                                  ? "text-warn bg-warn/15"
                                  : "text-text-4 hover:text-text-3 hover:bg-hover"
                              }`}
                              title={
                                editIsNull
                                  ? "Value is NULL \u2014 click to set non-null"
                                  : "Set to NULL"
                              }
                            >
                              N
                            </button>
                          </div>
                        ) : (
                          <>
                            <span
                              className={`block truncate font-mono text-[12px] ${
                                isDeleted
                                  ? "line-through text-text-4"
                                  : selected
                                    ? "text-accent-bright"
                                    : cell === null
                                      ? "text-text-4 italic"
                                      : edited
                                        ? "text-accent"
                                        : "text-text"
                              }`}
                            >
                              {cell ?? "NULL"}
                            </span>
                            {!isDeleted && (
                              <div
                                className={`absolute right-1.5 top-1/2 -translate-y-1/2 flex items-center gap-0.5 rounded bg-panel border border-line-soft px-1 py-0.5 shadow-sm transition-opacity z-[1] ${
                                  selected
                                    ? "opacity-100"
                                    : "opacity-0 group-hover/cell:opacity-100"
                                }`}
                              >
                                <CellActionBtn
                                  onClick={(e) => {
                                    e.stopPropagation();
                                    onCopy(cell);
                                  }}
                                  title="Copy"
                                >
                                  <Copy size={13} />
                                </CellActionBtn>
                                <CellActionBtn
                                  onClick={(e) => {
                                    e.stopPropagation();
                                    onInspect(ri, ci);
                                  }}
                                  title="Inspect"
                                >
                                  <ArrowsOutSimple size={13} />
                                </CellActionBtn>
                                {fk && cell !== null && (
                                  <CellActionBtn
                                    onClick={(e) => {
                                      e.stopPropagation();
                                      onNavigateFk(colName, cell);
                                    }}
                                    title={`Go to ${fk.foreign_table}`}
                                    accent
                                  >
                                    <ArrowSquareOut size={13} />
                                  </CellActionBtn>
                                )}
                              </div>
                            )}
                          </>
                        )}
                      </td>
                    );
                  })}
                  <td />
                </tr>
              );
            }

            // Pending insert row
            const insertIdx = vi - dataRowCount;
            if (insertIdx < pendingInserts.length) {
              const ins = pendingInserts[insertIdx];
              return (
                <tr
                  key={`ins-${ins.id}`}
                  className="border-b border-accent/20 bg-accent-soft/30 hover:bg-accent-soft/50 transition-colors"
                  style={{ height: ROW_HEIGHT }}
                >
                  <td className="w-14 px-2 border-r border-line-soft">
                    <div className="flex items-center justify-center">
                      <button
                        onClick={() => onRemoveInsert(ins.id)}
                        className="p-0.5 rounded text-text-3 hover:text-bad hover:bg-bad-soft transition-colors"
                        title="Remove this row"
                      >
                        <X size={11} weight="bold" />
                      </button>
                    </div>
                  </td>
                  {data.columns.map((col, ci) => {
                    const shouldFocus =
                      ci === 0 && ins.id === focusInsertId;
                    return (
                      <td
                        key={col.name}
                        className="px-2 overflow-hidden border-r border-line-soft"
                        style={{ height: ROW_HEIGHT }}
                      >
                        <input
                          ref={shouldFocus ? insertFocusRef : undefined}
                          value={ins.values[col.name] ?? ""}
                          onChange={(e) =>
                            onInsertChange(ins.id, col.name, e.target.value)
                          }
                          onKeyDown={(e) => {
                            if (e.key === "Enter") {
                              e.preventDefault();
                              (e.target as HTMLInputElement).blur();
                            }
                          }}
                          placeholder={getInsertPlaceholder(col.name)}
                          className="w-full font-mono text-[12px] text-text bg-transparent border border-transparent rounded px-2 h-6 placeholder:text-text-4 outline-none transition-colors focus:bg-bg focus:border-accent"
                        />
                      </td>
                    );
                  })}
                  <td />
                </tr>
              );
            }

            // Ghost row (click to add)
            return (
              <tr
                key="ghost"
                className="border-b border-line-soft/50 hover:bg-accent-soft/30 transition-colors cursor-pointer"
                style={{ height: ROW_HEIGHT }}
                onClick={() => {
                  if (hasPk) onAddInsert();
                }}
              >
                <td className="w-14 px-4 text-center text-text-4/40 border-r border-line-soft select-none">
                  {hasPk && <Plus size={10} weight="bold" />}
                </td>
                {data.columns.map((col, ci) => (
                    <td
                      key={col.name}
                      className="px-6 overflow-hidden border-r border-line-soft/50"
                      style={{ height: ROW_HEIGHT }}
                    >
                      <span className="font-mono text-[12px] text-text-4/30 truncate block">
                        {ci === 0 && hasPk
                          ? "click to add row"
                          : ""}
                      </span>
                    </td>
                ))}
                <td />
              </tr>
            );
          })}
          {virtualizer.getVirtualItems().length > 0 && (
            <tr
              style={{
                height:
                  virtualizer.getTotalSize() -
                  (virtualizer.getVirtualItems()[
                    virtualizer.getVirtualItems().length - 1
                  ]?.end ?? 0),
              }}
            >
              <td colSpan={data.columns.length + 2} />
            </tr>
          )}
          </tbody>
        </table>
    </div>
  );
}

// ─── Small Components ───────────────────────────────────────────────────

function CellActionBtn({
  onClick,
  title,
  children,
  accent,
}: {
  onClick: (e: React.MouseEvent) => void;
  title: string;
  children: React.ReactNode;
  accent?: boolean;
}) {
  return (
    <button
      onClick={onClick}
      className={`p-1.5 rounded transition-colors ${
        accent
          ? "text-info hover:bg-info/20"
          : "text-accent hover:bg-accent/20"
      }`}
      title={title}
    >
      {children}
    </button>
  );
}

function ToolbarBtn({
  onClick,
  icon,
  title,
  active,
  danger,
}: {
  onClick: () => void;
  icon: React.ReactNode;
  title: string;
  active?: boolean;
  danger?: boolean;
}) {
  return (
    <button
      onClick={onClick}
      title={title}
      className={`p-1.5 rounded transition-colors ${
        danger
          ? "text-text-3 hover:text-bad hover:bg-bad-soft"
          : active
            ? "text-accent bg-accent-soft"
            : "text-text-3 hover:text-text hover:bg-hover"
      }`}
    >
      {icon}
    </button>
  );
}

