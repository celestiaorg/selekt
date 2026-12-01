import { useState, useEffect, useCallback, useRef } from "react";
import {
  Key,
  CircleNotch,
  Plus,
  Trash,
  PencilSimple,
  ArrowsClockwise,
  Check,
  X,
  CaretDown,
  Sparkle,
} from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import {
  getColumns,
  getIndexes,
  getConstraints,
  executeQuery,
  getTables,
  getFunctions,
  getCompletionSchema,
  getSchemaContext,
} from "@/lib/commands";
import type { ColumnDetail, IndexInfo, ConstraintInfo } from "@/lib/types";
import { toast } from "sonner";
import { highlightSql } from "@/lib/sql-highlight";
import { ContextMenu, CtxItem } from "./ContextMenu";
import { aiActions } from "@/lib/ai-actions";

type StructureTab = "columns" | "indexes" | "constraints" | "stats" | "policies";

const PG_TYPES = [
  "integer",
  "bigint",
  "smallint",
  "serial",
  "bigserial",
  "numeric",
  "real",
  "double precision",
  "boolean",
  "text",
  "varchar",
  "char",
  "uuid",
  "json",
  "jsonb",
  "date",
  "timestamp",
  "timestamptz",
  "time",
  "interval",
  "bytea",
  "inet",
  "cidr",
  "macaddr",
  "money",
  "oid",
  "xml",
  "point",
  "line",
  "lseg",
  "box",
  "path",
  "polygon",
  "circle",
  "tsquery",
  "tsvector",
  "int4range",
  "int8range",
  "numrange",
  "tsrange",
  "tstzrange",
  "daterange",
  "integer[]",
  "text[]",
  "boolean[]",
  "jsonb[]",
];

const SQLITE_TYPES = [
  "INTEGER",
  "REAL",
  "TEXT",
  "BLOB",
  "NUMERIC",
];

const INDEX_TYPES = ["btree", "hash", "gin", "gist", "spgist", "brin"];

function qi(identifier: string) {
  return `"${identifier.replace(/"/g, '""')}"`;
}

export function TableStructure({
  schema,
  table,
}: {
  schema: string;
  table: string;
}) {
  const connId = useStore((s) => s.activeConnectionId);
  const isSqlite = useStore((s) => s.activeConnection?.db_type === "sqlite");
  const setTables = useStore((s) => s.setTables);
  const setFunctions = useStore((s) => s.setFunctions);
  const setCompletionSchema = useStore((s) => s.setCompletionSchema);
  const setSchemaContext = useStore((s) => s.setSchemaContext);
  const selectedSchema = useStore((s) => s.selectedSchema);
  const setStructureViewContext = useStore((s) => s.setStructureViewContext);

  const tRef = isSqlite ? qi(table) : `${qi(schema)}.${qi(table)}`;

  const [tab, setTab] = useState<StructureTab>("columns");
  const [cols, setCols] = useState<ColumnDetail[]>([]);
  const [idxs, setIdxs] = useState<IndexInfo[]>([]);
  const [cons, setCons] = useState<ConstraintInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);

  const [addColOpen, setAddColOpen] = useState(false);
  const [addIdxOpen, setAddIdxOpen] = useState(false);
  const [addConOpen, setAddConOpen] = useState(false);

  const [editingCol, setEditingCol] = useState<string | null>(null);
  const [editColName, setEditColName] = useState("");
  const [editColType, setEditColType] = useState("");
  const [editColNullable, setEditColNullable] = useState(true);
  const [editColDefault, setEditColDefault] = useState("");
  const [colCtx, setColCtx] = useState<{ x: number; y: number; column: string } | null>(null);
  const closeColCtx = useCallback(() => setColCtx(null), []);

  const reload = useCallback(async () => {
    if (!connId) return;
    setLoading(true);
    try {
      const [c, i, k] = await Promise.all([
        getColumns(connId, schema, table),
        getIndexes(connId, schema, table),
        getConstraints(connId, schema, table),
      ]);
      setCols(c);
      setIdxs(i);
      setCons(k);
    } finally {
      setLoading(false);
    }
  }, [connId, schema, table]);

  useEffect(() => {
    reload();
  }, [reload]);

  useEffect(() => {
    let ctx = `Viewing ${tab} tab for table ${schema}.${table}.\n`;
    if (tab === "columns") {
      ctx += `Columns (${cols.length}):\n`;
      ctx += cols.map((c) => `  ${c.name} ${c.type_name}${c.nullable ? "" : " NOT NULL"}${c.is_primary_key ? " PK" : ""}${c.default_value ? ` DEFAULT ${c.default_value}` : ""}`).join("\n");
    } else if (tab === "indexes") {
      ctx += `Indexes (${idxs.length}):\n`;
      ctx += idxs.map((i) => `  ${i.name} (${i.columns})${i.is_unique ? " UNIQUE" : ""} [${i.index_type}]`).join("\n");
    } else if (tab === "constraints") {
      ctx += `Constraints (${cons.length}):\n`;
      ctx += cons.map((c) => `  ${c.name} ${c.constraint_type} (${c.columns})${c.foreign_table ? ` -> ${c.foreign_table}(${c.foreign_columns})` : ""}`).join("\n");
    } else if (tab === "stats") {
      ctx += "Viewing table statistics (size, row counts, vacuum status, index usage).";
    }
    setStructureViewContext(ctx);
    return () => setStructureViewContext(null);
  }, [tab, cols, idxs, cons, schema, table, setStructureViewContext]);

  const refreshSidebar = useCallback(async () => {
    if (!connId) return;
    try {
      const [t, f, cs] = await Promise.all([
        getTables(connId, selectedSchema),
        getFunctions(connId, selectedSchema),
        getCompletionSchema(connId, selectedSchema),
      ]);
      setTables(t);
      setFunctions(f);
      setCompletionSchema(cs);
      getSchemaContext(connId).then(setSchemaContext).catch(() => {});
    } catch {
      /* sidebar refresh is best-effort */
    }
  }, [connId, selectedSchema, setTables, setFunctions, setCompletionSchema, setSchemaContext]);

  async function runDDL(sql: string, successMsg: string) {
    if (!connId) return false;
    setBusy(true);
    try {
      await executeQuery(connId, sql);
      toast.success(successMsg);
      await reload();
      await refreshSidebar();
      return true;
    } catch (e) {
      toast.error(String(e));
      return false;
    } finally {
      setBusy(false);
    }
  }

  // --- Column operations ---

  function startEditCol(c: ColumnDetail) {
    setEditingCol(c.name);
    setEditColName(c.name);
    setEditColType(c.type_name + (c.max_length ? `(${c.max_length})` : ""));
    setEditColNullable(c.nullable);
    setEditColDefault(c.default_value || "");
  }

  async function saveEditCol(original: ColumnDetail) {
    if (!connId) return;
    const stmts: string[] = [];

    const origType = original.type_name + (original.max_length ? `(${original.max_length})` : "");
    const origDefault = original.default_value || "";

    if (isSqlite) {
      if (editColType !== origType || editColNullable !== original.nullable || editColDefault !== origDefault) {
        toast.error("SQLite does not support altering column type, nullability, or default. Rename is supported.");
        return;
      }
      if (editColName !== original.name) {
        stmts.push(
          `ALTER TABLE ${tRef} RENAME COLUMN ${qi(original.name)} TO ${qi(editColName)}`
        );
      }
    } else {
      if (editColName !== original.name) {
        stmts.push(
          `ALTER TABLE ${tRef} RENAME COLUMN ${qi(original.name)} TO ${qi(editColName)}`
        );
      }
      if (editColType !== origType) {
        stmts.push(
          `ALTER TABLE ${tRef} ALTER COLUMN ${qi(editColName || original.name)} TYPE ${editColType} USING ${qi(editColName || original.name)}::${editColType}`
        );
      }
      if (editColNullable !== original.nullable) {
        stmts.push(
          `ALTER TABLE ${tRef} ALTER COLUMN ${qi(editColName || original.name)} ${editColNullable ? "DROP NOT NULL" : "SET NOT NULL"}`
        );
      }
      if (editColDefault !== origDefault) {
        if (editColDefault) {
          stmts.push(
            `ALTER TABLE ${tRef} ALTER COLUMN ${qi(editColName || original.name)} SET DEFAULT ${editColDefault}`
          );
        } else {
          stmts.push(
            `ALTER TABLE ${tRef} ALTER COLUMN ${qi(editColName || original.name)} DROP DEFAULT`
          );
        }
      }
    }

    if (stmts.length === 0) {
      setEditingCol(null);
      return;
    }

    const ok = await runDDL(stmts.join(";\n"), "Column updated");
    if (ok) setEditingCol(null);
  }

  async function dropColumn(name: string) {
    const confirmed = window.confirm(`Drop column "${name}"? This cannot be undone.`);
    if (!confirmed) return;
    await runDDL(
      `ALTER TABLE ${tRef} DROP COLUMN ${qi(name)}`,
      `Column "${name}" dropped`
    );
  }

  // --- Index operations ---

  async function dropIndex(name: string) {
    const confirmed = window.confirm(`Drop index "${name}"?`);
    if (!confirmed) return;
    const idxRef = isSqlite ? qi(name) : `${qi(schema)}.${qi(name)}`;
    await runDDL(`DROP INDEX ${idxRef}`, `Index "${name}" dropped`);
  }

  // --- Constraint operations ---

  async function dropConstraint(name: string) {
    if (isSqlite) {
      toast.error("SQLite does not support DROP CONSTRAINT. Recreate the table to modify constraints.");
      return;
    }
    const confirmed = window.confirm(`Drop constraint "${name}"?`);
    if (!confirmed) return;
    await runDDL(
      `ALTER TABLE ${tRef} DROP CONSTRAINT ${qi(name)}`,
      `Constraint "${name}" dropped`
    );
  }

  if (loading)
    return (
      <div className="flex items-center justify-center h-full bg-bg">
        <CircleNotch size={18} className="animate-spin text-accent" />
      </div>
    );

  return (
    <div className="h-full flex flex-col bg-bg">
      {busy && (
        <div className="absolute inset-0 z-50 flex items-center justify-center bg-bg/60">
          <CircleNotch size={22} className="animate-spin text-accent" />
        </div>
      )}

      {/* Tab strip */}
      <div className="shrink-0 flex items-center gap-0 px-5 h-10 border-b border-line-soft bg-panel">
        <TabBtn
          label="Columns"
          count={cols.length}
          active={tab === "columns"}
          onClick={() => setTab("columns")}
        />
        <TabBtn
          label="Indexes"
          count={idxs.length}
          active={tab === "indexes"}
          onClick={() => setTab("indexes")}
        />
        <TabBtn
          label="Constraints"
          count={cons.length}
          active={tab === "constraints"}
          onClick={() => setTab("constraints")}
        />
        {!isSqlite && (
          <TabBtn
            label="Stats"
            active={tab === "stats"}
            onClick={() => setTab("stats")}
          />
        )}
        {!isSqlite && (
          <TabBtn
            label="Policies"
            active={tab === "policies"}
            onClick={() => setTab("policies")}
          />
        )}

        <div className="ml-auto flex items-center gap-2">
          <button
            onClick={reload}
            className="p-1.5 rounded text-text-3 hover:text-accent hover:bg-accent-soft transition-colors"
            title="Refresh structure"
          >
            <ArrowsClockwise size={13} weight="bold" />
          </button>
          {tab === "columns" && (
            <button
              onClick={() => setAddColOpen(true)}
              className="flex items-center gap-1.5 h-6 px-2.5 rounded bg-accent-soft text-accent text-small font-semibold hover:bg-accent-medium transition-colors"
            >
              <Plus size={11} weight="bold" />
              Column
            </button>
          )}
          {tab === "indexes" && (
            <button
              onClick={() => setAddIdxOpen(true)}
              className="flex items-center gap-1.5 h-6 px-2.5 rounded bg-accent-soft text-accent text-small font-semibold hover:bg-accent-medium transition-colors"
            >
              <Plus size={11} weight="bold" />
              Index
            </button>
          )}
          {tab === "constraints" && (
            <button
              onClick={() => setAddConOpen(true)}
              className="flex items-center gap-1.5 h-6 px-2.5 rounded bg-accent-soft text-accent text-small font-semibold hover:bg-accent-medium transition-colors"
            >
              <Plus size={11} weight="bold" />
              Constraint
            </button>
          )}
        </div>

        <span className="font-mono text-tiny tracking-wider text-text-4 tabular truncate pl-4">
          {schema}.{table}
        </span>
      </div>

      <div className="flex-1 overflow-auto">
        {/* ----- COLUMNS TAB ----- */}
        {tab === "columns" && (
          <>
            <table className="w-full border-collapse selectable">
              <thead className="sticky top-0 z-10">
                <tr>
                  <Th w="w-14" align="right">#</Th>
                  <Th>Name</Th>
                  <Th>Type</Th>
                  <Th w="w-28">Nullable</Th>
                  <Th>Default</Th>
                  <Th w="w-20" last>Actions</Th>
                </tr>
              </thead>
              <tbody>
                {cols.map((c) =>
                  editingCol === c.name ? (
                    <tr
                      key={c.name}
                      className="border-b border-line-soft bg-accent-soft/20"
                    >
                      <Td align="right" className="text-text-4 tabular text-tiny">
                        {c.ordinal_position}
                      </Td>
                      <Td>
                        <input
                          value={editColName}
                          onChange={(e) => setEditColName(e.target.value)}
                          className="w-full font-mono text-body bg-inset border border-line-soft rounded px-2 h-7 text-text focus:border-accent transition-colors"
                        />
                      </Td>
                      <Td>
                        <TypeSelect
                          value={editColType}
                          onChange={setEditColType}
                          isSqlite={isSqlite}
                        />
                      </Td>
                      <Td>
                        <button
                          onClick={() => setEditColNullable(!editColNullable)}
                          className={`font-mono text-small px-2 py-0.5 rounded border transition-colors ${
                            editColNullable
                              ? "text-text-3 border-line-soft hover:border-line-strong"
                              : "text-bad font-semibold border-bad/30 bg-bad-soft"
                          }`}
                        >
                          {editColNullable ? "nullable" : "NOT NULL"}
                        </button>
                      </Td>
                      <Td>
                        <input
                          value={editColDefault}
                          onChange={(e) => setEditColDefault(e.target.value)}
                          placeholder="none"
                          className="w-full font-mono text-body bg-inset border border-line-soft rounded px-2 h-7 text-text placeholder:text-text-4 focus:border-accent transition-colors"
                        />
                      </Td>
                      <Td last className="text-center">
                        <div className="flex items-center justify-center gap-1">
                          <button
                            onClick={() => saveEditCol(c)}
                            className="p-1 rounded text-ok hover:bg-ok-soft transition-colors"
                            title="Save"
                          >
                            <Check size={13} weight="bold" />
                          </button>
                          <button
                            onClick={() => setEditingCol(null)}
                            className="p-1 rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
                            title="Cancel"
                          >
                            <X size={13} weight="bold" />
                          </button>
                        </div>
                      </Td>
                    </tr>
                  ) : (
                    <tr
                      key={c.name}
                      className="border-b border-line-soft hover:bg-accent-soft/40 transition-colors group"
                      onContextMenu={(e) => {
                        e.preventDefault();
                        setColCtx({ x: e.clientX, y: e.clientY, column: c.name });
                      }}
                    >
                      <Td align="right" className="text-text-4 tabular text-tiny">
                        {c.ordinal_position}
                      </Td>
                      <Td className="font-mono">
                        <span className="flex items-center gap-2.5">
                          {c.is_primary_key && (
                            <Key
                              size={11}
                              weight="fill"
                              className="text-accent shrink-0"
                            />
                          )}
                          <span
                            className={
                              c.is_primary_key
                                ? "text-accent font-semibold"
                                : "text-text"
                            }
                          >
                            {c.name}
                          </span>
                        </span>
                      </Td>
                      <Td className="font-mono">
                        <span className="text-info">{c.type_name}</span>
                        {c.max_length && (
                          <span className="text-text-4">({c.max_length})</span>
                        )}
                      </Td>
                      <Td>
                        {c.nullable ? (
                          <span className="font-mono text-small text-text-3">
                            yes
                          </span>
                        ) : (
                          <span className="font-mono text-tiny tracking-wider font-semibold text-bad uppercase">
                            Not Null
                          </span>
                        )}
                      </Td>
                      <Td className="font-mono text-text-2">
                        {c.default_value || (
                          <span className="text-text-4">&mdash;</span>
                        )}
                      </Td>
                      <Td last className="text-center">
                        <div className="flex items-center justify-center gap-1 opacity-0 group-hover:opacity-100 transition-opacity">
                          <button
                            onClick={() => startEditCol(c)}
                            className="p-1 rounded text-text-3 hover:text-accent hover:bg-accent-soft transition-colors"
                            title="Edit column"
                          >
                            <PencilSimple size={12} weight="bold" />
                          </button>
                          <button
                            onClick={() => dropColumn(c.name)}
                            className="p-1 rounded text-text-3 hover:text-bad hover:bg-bad-soft transition-colors"
                            title="Drop column"
                          >
                            <Trash size={12} weight="bold" />
                          </button>
                        </div>
                      </Td>
                    </tr>
                  )
                )}
              </tbody>
            </table>

            {addColOpen && (
              <AddColumnForm
                schema={schema}
                table={table}
                isSqlite={isSqlite}
                onDone={(sql, msg) => {
                  setAddColOpen(false);
                  if (sql) runDDL(sql, msg);
                }}
              />
            )}
          </>
        )}

        {/* ----- INDEXES TAB ----- */}
        {tab === "indexes" && (
          <>
            <table className="w-full border-collapse selectable">
              <thead className="sticky top-0 z-10">
                <tr>
                  <Th>Name</Th>
                  <Th>Columns</Th>
                  <Th w="w-24">Type</Th>
                  <Th w="w-24">Unique</Th>
                  <Th>Definition</Th>
                  <Th w="w-16" last>Actions</Th>
                </tr>
              </thead>
              <tbody>
                {idxs.map((ix) => (
                  <tr
                    key={ix.name}
                    className="border-b border-line-soft hover:bg-accent-soft/40 transition-colors group"
                  >
                    <Td className="font-mono">
                      {ix.is_primary && (
                        <Key
                          size={11}
                          weight="fill"
                          className="text-accent inline mr-2.5"
                        />
                      )}
                      <span className="text-text">{ix.name}</span>
                    </Td>
                    <Td className="font-mono text-info">{ix.columns}</Td>
                    <Td className="font-mono text-tiny tracking-wider uppercase text-text-2">
                      {ix.index_type}
                    </Td>
                    <Td>
                      {ix.is_unique ? (
                        <span className="font-mono text-tiny tracking-wider font-semibold text-ok uppercase">
                          Yes
                        </span>
                      ) : (
                        <span className="font-mono text-small text-text-4">
                          no
                        </span>
                      )}
                    </Td>
                    <Td className="font-mono text-text-2 max-w-xs truncate text-small">
                      {ix.definition}
                    </Td>
                    <Td last className="text-center">
                      <div className="flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity">
                        <button
                          onClick={() => dropIndex(ix.name)}
                          className="p-1 rounded text-text-3 hover:text-bad hover:bg-bad-soft transition-colors"
                          title="Drop index"
                        >
                          <Trash size={12} weight="bold" />
                        </button>
                      </div>
                    </Td>
                  </tr>
                ))}
              </tbody>
            </table>

            {addIdxOpen && (
              <AddIndexForm
                schema={schema}
                table={table}
                columns={cols}
                isSqlite={isSqlite}
                onDone={(sql, msg) => {
                  setAddIdxOpen(false);
                  if (sql) runDDL(sql, msg);
                }}
              />
            )}
          </>
        )}

        {/* ----- CONSTRAINTS TAB ----- */}
        {tab === "constraints" && (
          <>
            <table className="w-full border-collapse selectable">
              <thead className="sticky top-0 z-10">
                <tr>
                  <Th>Name</Th>
                  <Th w="w-36">Type</Th>
                  <Th>Columns</Th>
                  <Th>Details</Th>
                  <Th w="w-16" last>Actions</Th>
                </tr>
              </thead>
              <tbody>
                {cons.map((k) => (
                  <tr
                    key={k.name}
                    className="border-b border-line-soft hover:bg-accent-soft/40 transition-colors group"
                  >
                    <Td className="font-mono text-text">{k.name}</Td>
                    <Td>
                      <ConstraintPill type={k.constraint_type} />
                    </Td>
                    <Td className="font-mono text-info">{k.columns}</Td>
                    <Td className="font-mono text-text-2 max-w-md truncate text-small">
                      {k.foreign_table ? (
                        <span>
                          <span className="text-text-3">&rarr; </span>
                          <span className="text-text">{k.foreign_table}</span>
                          <span className="text-text-3">
                            {" "}({k.foreign_columns})
                          </span>
                        </span>
                      ) : (
                        k.definition || (
                          <span className="text-text-4">&mdash;</span>
                        )
                      )}
                    </Td>
                    <Td last className="text-center">
                      <div className="flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity">
                        <button
                          onClick={() => dropConstraint(k.name)}
                          className="p-1 rounded text-text-3 hover:text-bad hover:bg-bad-soft transition-colors"
                          title="Drop constraint"
                        >
                          <Trash size={12} weight="bold" />
                        </button>
                      </div>
                    </Td>
                  </tr>
                ))}
              </tbody>
            </table>

            {addConOpen && (
              <AddConstraintForm
                schema={schema}
                table={table}
                columns={cols}
                isSqlite={isSqlite}
                onDone={(sql, msg) => {
                  setAddConOpen(false);
                  if (sql) runDDL(sql, msg);
                }}
              />
            )}
          </>
        )}

        {/* ----- STATS TAB ----- */}
        {tab === "stats" && !isSqlite && (
          <TableStats schema={schema} table={table} />
        )}

        {tab === "policies" && !isSqlite && (
          <TablePolicies schema={schema} table={table} />
        )}
      </div>
      {colCtx && (
        <ContextMenu x={colCtx.x} y={colCtx.y} onClose={closeColCtx}>
          <CtxItem
            icon={<Sparkle size={14} />}
            accent
            onClick={() => {
              closeColCtx();
              aiActions.explainColumn(schema, table, colCtx.column);
            }}
          >
            Explain this column
          </CtxItem>
        </ContextMenu>
      )}
    </div>
  );
}

/* ============================================================
   TABLE STATS
   ============================================================ */

function TableStats({ schema, table }: { schema: string; table: string }) {
  const connId = useStore((s) => s.activeConnectionId);
  const [loading, setLoading] = useState(true);
  const [stats, setStats] = useState<Record<string, string | null>>({});
  const [indexStats, setIndexStats] = useState<{ name: string; size: string; scans: string; reads: string; fetches: string }[]>([]);

  useEffect(() => {
    if (!connId) return;
    setLoading(true);

    Promise.all([
      executeQuery(connId,
        `SELECT
          pg_size_pretty(pg_total_relation_size(c.oid)) AS total_size,
          pg_size_pretty(pg_table_size(c.oid)) AS table_size,
          pg_size_pretty(pg_indexes_size(c.oid)) AS indexes_size,
          s.n_live_tup::text AS live_rows,
          s.n_dead_tup::text AS dead_rows,
          CASE WHEN s.n_live_tup + s.n_dead_tup > 0
            THEN round(100.0 * s.n_dead_tup / (s.n_live_tup + s.n_dead_tup), 1)::text || '%'
            ELSE '0%'
          END AS dead_ratio,
          s.seq_scan::text AS seq_scans,
          s.idx_scan::text AS index_scans,
          s.n_tup_ins::text AS inserts,
          s.n_tup_upd::text AS updates,
          s.n_tup_del::text AS deletes,
          COALESCE(to_char(s.last_vacuum, 'YYYY-MM-DD HH24:MI'), 'never') AS last_vacuum,
          COALESCE(to_char(s.last_autovacuum, 'YYYY-MM-DD HH24:MI'), 'never') AS last_autovacuum,
          COALESCE(to_char(s.last_analyze, 'YYYY-MM-DD HH24:MI'), 'never') AS last_analyze,
          COALESCE(to_char(s.last_autoanalyze, 'YYYY-MM-DD HH24:MI'), 'never') AS last_autoanalyze
        FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        LEFT JOIN pg_stat_user_tables s ON s.schemaname = n.nspname AND s.relname = c.relname
        WHERE n.nspname = '${schema}' AND c.relname = '${table}'`
      ),
      executeQuery(connId,
        `SELECT
          i.indexrelname AS name,
          pg_size_pretty(pg_relation_size(i.indexrelid)) AS size,
          i.idx_scan::text AS scans,
          i.idx_tup_read::text AS reads,
          i.idx_tup_fetch::text AS fetches
        FROM pg_stat_user_indexes i
        WHERE i.schemaname = '${schema}' AND i.relname = '${table}'
        ORDER BY i.idx_scan DESC`
      ),
    ]).then(([statsRes, idxRes]) => {
      if (statsRes.rows.length > 0) {
        const r = statsRes.rows[0];
        setStats({
          totalSize: r[0], tableSize: r[1], indexesSize: r[2],
          liveRows: r[3], deadRows: r[4], deadRatio: r[5],
          seqScans: r[6], indexScans: r[7],
          inserts: r[8], updates: r[9], deletes: r[10],
          lastVacuum: r[11], lastAutovacuum: r[12],
          lastAnalyze: r[13], lastAutoanalyze: r[14],
        });
      }
      setIndexStats(
        idxRes.rows.map((r) => ({
          name: r[0] ?? "", size: r[1] ?? "0", scans: r[2] ?? "0",
          reads: r[3] ?? "0", fetches: r[4] ?? "0",
        }))
      );
    }).catch(() => {}).finally(() => setLoading(false));
  }, [connId, schema, table]);

  if (loading) {
    return (
      <div className="flex justify-center py-12">
        <CircleNotch size={16} className="animate-spin text-accent" />
      </div>
    );
  }

  return (
    <div className="selectable">
      <div className="grid grid-cols-3 gap-px bg-line-soft">
        <StatCard label="Total Size" value={stats.totalSize} />
        <StatCard label="Table Size" value={stats.tableSize} />
        <StatCard label="Indexes Size" value={stats.indexesSize} />
        <StatCard label="Live Rows" value={Number(stats.liveRows ?? 0).toLocaleString()} />
        <StatCard label="Dead Rows" value={Number(stats.deadRows ?? 0).toLocaleString()} accent={stats.deadRatio !== "0%" ? "bad" : undefined} />
        <StatCard label="Dead Ratio" value={stats.deadRatio} accent={stats.deadRatio !== "0%" && stats.deadRatio !== "0.0%" ? "bad" : undefined} />
        <StatCard label="Seq Scans" value={Number(stats.seqScans ?? 0).toLocaleString()} />
        <StatCard label="Index Scans" value={Number(stats.indexScans ?? 0).toLocaleString()} />
        <StatCard label="Inserts" value={Number(stats.inserts ?? 0).toLocaleString()} />
        <StatCard label="Updates" value={Number(stats.updates ?? 0).toLocaleString()} />
        <StatCard label="Deletes" value={Number(stats.deletes ?? 0).toLocaleString()} />
        <StatCard label="Last Vacuum" value={stats.lastVacuum} small />
        <StatCard label="Last Autovacuum" value={stats.lastAutovacuum} small />
        <StatCard label="Last Analyze" value={stats.lastAnalyze} small />
        <StatCard label="Last Autoanalyze" value={stats.lastAutoanalyze} small />
      </div>

      {indexStats.length > 0 && (
        <>
          <div className="px-4 py-2 border-t border-line-soft">
            <span className="label-eyebrow text-accent/80">Index Usage</span>
          </div>
          <table className="w-full border-collapse">
            <thead className="sticky top-0 z-10">
              <tr>
                <Th>Name</Th>
                <Th>Size</Th>
                <Th>Scans</Th>
                <Th>Rows Read</Th>
                <Th last>Rows Fetched</Th>
              </tr>
            </thead>
            <tbody>
              {indexStats.map((idx) => (
                <tr key={idx.name} className="border-b border-line-soft hover:bg-hover transition-colors">
                  <Td mono>{idx.name}</Td>
                  <Td>{idx.size}</Td>
                  <Td mono>{Number(idx.scans).toLocaleString()}</Td>
                  <Td mono>{Number(idx.reads).toLocaleString()}</Td>
                  <Td last mono>{Number(idx.fetches).toLocaleString()}</Td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}
    </div>
  );
}

function TablePolicies({ schema, table }: { schema: string; table: string }) {
  const connId = useStore((s) => s.activeConnectionId);
  const [loading, setLoading] = useState(true);
  const [rls, setRls] = useState<{ enabled: boolean; forced: boolean } | null>(null);
  const [policies, setPolicies] = useState<(string | null)[][]>([]);

  useEffect(() => {
    if (!connId) return;
    setLoading(true);
    const lit = (v: string) => `'${v.replace(/'/g, "''")}'`;
    Promise.all([
      executeQuery(connId,
        `SELECT c.relrowsecurity::text, c.relforcerowsecurity::text
        FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = ${lit(schema)} AND c.relname = ${lit(table)}`
      ),
      executeQuery(connId,
        `SELECT policyname::text, permissive, array_to_string(roles, ', '), cmd, qual, with_check
        FROM pg_policies
        WHERE schemaname = ${lit(schema)} AND tablename = ${lit(table)}
        ORDER BY policyname`
      ),
    ]).then(([rlsRes, polRes]) => {
      const r = rlsRes.rows[0];
      setRls(r ? { enabled: r[0] === "true", forced: r[1] === "true" } : null);
      setPolicies(polRes.rows);
    }).catch((e) => toast.error(String(e))).finally(() => setLoading(false));
  }, [connId, schema, table]);

  if (loading) {
    return (
      <div className="flex justify-center py-12">
        <CircleNotch size={16} className="animate-spin text-accent" />
      </div>
    );
  }

  return (
    <div className="selectable">
      <div className="grid grid-cols-2 gap-px bg-line-soft">
        <StatCard label="Row-Level Security" value={rls ? (rls.enabled ? "Enabled" : "Disabled") : null} accent={rls && !rls.enabled && policies.length > 0 ? "warn" : undefined} />
        <StatCard label="Forced For Owner" value={rls ? (rls.forced ? "Yes" : "No") : null} />
      </div>
      {policies.length === 0 ? (
        <div className="py-8 text-center text-text-4 text-body italic border-t border-line-soft">No policies defined</div>
      ) : (
        <table className="w-full border-collapse border-t border-line-soft">
          <thead className="sticky top-0 z-10">
            <tr>
              <Th>Name</Th>
              <Th>Type</Th>
              <Th>Command</Th>
              <Th>Roles</Th>
              <Th>Using</Th>
              <Th last>With Check</Th>
            </tr>
          </thead>
          <tbody>
            {policies.map((p) => (
              <tr key={p[0]} className="border-b border-line-soft hover:bg-hover transition-colors align-top">
                <Td mono>{p[0]}</Td>
                <Td>{p[1]}</Td>
                <Td mono>{p[3]}</Td>
                <Td mono>{p[2]}</Td>
                <Td mono><pre className="whitespace-pre-wrap">{p[4] ? highlightSql(p[4]) : "-"}</pre></Td>
                <Td last mono><pre className="whitespace-pre-wrap">{p[5] ? highlightSql(p[5]) : "-"}</pre></Td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

function StatCard({ label, value, accent, small }: { label: string; value: string | null | undefined; accent?: "bad" | "warn"; small?: boolean }) {
  return (
    <div className="bg-panel px-4 py-3">
      <div className="text-tiny tracking-wider uppercase text-text-4 font-semibold mb-1">{label}</div>
      <div className={`font-mono tabular ${small ? "text-small" : "text-[14px] font-semibold"} ${
        accent === "bad" ? "text-bad" : accent === "warn" ? "text-warning" : "text-text"
      }`}>
        {value ?? "-"}
      </div>
    </div>
  );
}

/* ============================================================
   INLINE FORMS
   ============================================================ */

function AddColumnForm({
  schema,
  table,
  onDone,
  isSqlite,
}: {
  schema: string;
  table: string;
  onDone: (sql: string, msg: string) => void;
  isSqlite?: boolean;
}) {
  const [name, setName] = useState("");
  const [type, setType] = useState("text");
  const [nullable, setNullable] = useState(true);
  const [defaultVal, setDefaultVal] = useState("");
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    ref.current?.scrollIntoView({ behavior: "smooth" });
  }, []);

  function submit() {
    if (!name.trim()) {
      toast.error("Column name is required");
      return;
    }
    const tblRef = isSqlite ? qi(table) : `${qi(schema)}.${qi(table)}`;
    let sql = `ALTER TABLE ${tblRef} ADD COLUMN ${qi(name.trim())} ${type}`;
    if (!nullable) sql += " NOT NULL";
    if (defaultVal.trim()) sql += ` DEFAULT ${defaultVal.trim()}`;
    onDone(sql, `Column "${name.trim()}" added`);
  }

  return (
    <div ref={ref} className="border-t border-line-soft bg-panel p-4 animate-fade-in">
      <div className="flex items-center gap-2 mb-3">
        <Plus size={12} weight="bold" className="text-accent" />
        <span className="text-body font-semibold text-text">
          Add Column
        </span>
      </div>
      <div className="grid grid-cols-[1fr_1fr_auto_1fr_auto] gap-3 items-end">
        <FieldGroup label="Name">
          <input
            autoFocus
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="column_name"
            className="form-input"
            onKeyDown={(e) => e.key === "Enter" && submit()}
          />
        </FieldGroup>
        <FieldGroup label="Type">
          <TypeSelect value={type} onChange={setType} isSqlite={isSqlite} />
        </FieldGroup>
        <FieldGroup label="Nullable">
          <button
            onClick={() => setNullable(!nullable)}
            className={`text-small px-3 h-7 rounded border transition-colors ${
              nullable
                ? "text-text-3 border-line-soft hover:border-line-strong"
                : "text-bad font-semibold border-bad/30 bg-bad-soft"
            }`}
          >
            {nullable ? "yes" : "NOT NULL"}
          </button>
        </FieldGroup>
        <FieldGroup label="Default">
          <input
            value={defaultVal}
            onChange={(e) => setDefaultVal(e.target.value)}
            placeholder="none"
            className="form-input"
            onKeyDown={(e) => e.key === "Enter" && submit()}
          />
        </FieldGroup>
        <div className="flex items-center gap-2">
          <button
            onClick={submit}
            className="h-7 px-3 rounded bg-accent text-bg text-small font-semibold hover:bg-accent-bright transition-colors"
          >
            Add
          </button>
          <button
            onClick={() => onDone("", "")}
            className="h-7 px-2 rounded text-text-3 hover:text-text hover:bg-hover transition-colors text-small"
          >
            Cancel
          </button>
        </div>
      </div>
    </div>
  );
}

function AddIndexForm({
  schema,
  table,
  columns,
  onDone,
  isSqlite,
}: {
  schema: string;
  table: string;
  columns: ColumnDetail[];
  onDone: (sql: string, msg: string) => void;
  isSqlite?: boolean;
}) {
  const [name, setName] = useState(`idx_${table}_`);
  const [selectedCols, setSelectedCols] = useState<string[]>([]);
  const [unique, setUnique] = useState(false);
  const [method, setMethod] = useState("btree");
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    ref.current?.scrollIntoView({ behavior: "smooth" });
  }, []);

  function toggleCol(col: string) {
    setSelectedCols((p) =>
      p.includes(col) ? p.filter((c) => c !== col) : [...p, col]
    );
  }

  function submit() {
    if (!name.trim()) {
      toast.error("Index name is required");
      return;
    }
    if (selectedCols.length === 0) {
      toast.error("Select at least one column");
      return;
    }
    const colList = selectedCols.map(qi).join(", ");
    const tblRef = isSqlite ? qi(table) : `${qi(schema)}.${qi(table)}`;
    const using = isSqlite ? "" : ` USING ${method}`;
    const sql = `CREATE ${unique ? "UNIQUE " : ""}INDEX ${qi(name.trim())} ON ${tblRef}${using} (${colList})`;
    onDone(sql, `Index "${name.trim()}" created`);
  }

  return (
    <div ref={ref} className="border-t border-line-soft bg-panel p-4 animate-fade-in">
      <div className="flex items-center gap-2 mb-3">
        <Plus size={12} weight="bold" className="text-accent" />
        <span className="text-body font-semibold text-text">
          Add Index
        </span>
      </div>
      <div className="grid grid-cols-[1fr_1fr_auto_auto_auto] gap-3 items-end">
        <FieldGroup label="Name">
          <input
            autoFocus
            value={name}
            onChange={(e) => setName(e.target.value)}
            className="form-input"
            onKeyDown={(e) => e.key === "Enter" && submit()}
          />
        </FieldGroup>
        <FieldGroup label="Columns">
          <div className="flex flex-wrap gap-1.5">
            {columns.map((c) => (
              <button
                key={c.name}
                onClick={() => toggleCol(c.name)}
                className={`px-2 py-0.5 rounded border font-mono text-small transition-colors ${
                  selectedCols.includes(c.name)
                    ? "text-accent border-accent/40 bg-accent-soft font-semibold"
                    : "text-text-3 border-line-soft hover:border-line-strong"
                }`}
              >
                {c.name}
              </button>
            ))}
          </div>
        </FieldGroup>
        {!isSqlite && (
          <FieldGroup label="Method">
            <select
              value={method}
              onChange={(e) => setMethod(e.target.value)}
              className="form-input bg-inset"
            >
              {INDEX_TYPES.map((t) => (
                <option key={t} value={t}>
                  {t}
                </option>
              ))}
            </select>
          </FieldGroup>
        )}
        <FieldGroup label="Unique">
          <button
            onClick={() => setUnique(!unique)}
            className={`text-small px-3 h-7 rounded border transition-colors ${
              unique
                ? "text-ok font-semibold border-ok/30 bg-ok-soft"
                : "text-text-3 border-line-soft hover:border-line-strong"
            }`}
          >
            {unique ? "UNIQUE" : "no"}
          </button>
        </FieldGroup>
        <div className="flex items-center gap-2">
          <button
            onClick={submit}
            className="h-7 px-3 rounded bg-accent text-bg text-small font-semibold hover:bg-accent-bright transition-colors"
          >
            Create
          </button>
          <button
            onClick={() => onDone("", "")}
            className="h-7 px-2 rounded text-text-3 hover:text-text hover:bg-hover transition-colors text-small"
          >
            Cancel
          </button>
        </div>
      </div>
    </div>
  );
}

function AddConstraintForm({
  schema,
  table,
  columns,
  onDone,
  isSqlite,
}: {
  schema: string;
  table: string;
  columns: ColumnDetail[];
  onDone: (sql: string, msg: string) => void;
  isSqlite?: boolean;
}) {
  const [conType, setConType] = useState<"UNIQUE" | "CHECK" | "FOREIGN KEY">(
    "UNIQUE"
  );
  const [name, setName] = useState(`${table}_`);
  const [selectedCols, setSelectedCols] = useState<string[]>([]);
  const [checkExpr, setCheckExpr] = useState("");
  const [fkTable, setFkTable] = useState("");
  const [fkColumns, setFkColumns] = useState("");
  const [onDelete, setOnDelete] = useState("NO ACTION");
  const [onUpdate, setOnUpdate] = useState("NO ACTION");
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    ref.current?.scrollIntoView({ behavior: "smooth" });
  }, []);

  function toggleCol(col: string) {
    setSelectedCols((p) =>
      p.includes(col) ? p.filter((c) => c !== col) : [...p, col]
    );
  }

  function submit() {
    if (!name.trim()) {
      toast.error("Constraint name is required");
      return;
    }
    const tableRef = isSqlite ? qi(table) : `${qi(schema)}.${qi(table)}`;
    let sql = "";

    if (conType === "UNIQUE") {
      if (selectedCols.length === 0) {
        toast.error("Select at least one column");
        return;
      }
      sql = `ALTER TABLE ${tableRef} ADD CONSTRAINT ${qi(name.trim())} UNIQUE (${selectedCols.map(qi).join(", ")})`;
    } else if (conType === "CHECK") {
      if (!checkExpr.trim()) {
        toast.error("Check expression is required");
        return;
      }
      sql = `ALTER TABLE ${tableRef} ADD CONSTRAINT ${qi(name.trim())} CHECK (${checkExpr.trim()})`;
    } else {
      if (selectedCols.length === 0 || !fkTable.trim() || !fkColumns.trim()) {
        toast.error("Columns, referenced table, and referenced columns are required");
        return;
      }
      sql = `ALTER TABLE ${tableRef} ADD CONSTRAINT ${qi(name.trim())} FOREIGN KEY (${selectedCols.map(qi).join(", ")}) REFERENCES ${fkTable.trim()} (${fkColumns.trim()}) ON DELETE ${onDelete} ON UPDATE ${onUpdate}`;
    }

    onDone(sql, `Constraint "${name.trim()}" added`);
  }

  const FK_ACTIONS = [
    "NO ACTION",
    "RESTRICT",
    "CASCADE",
    "SET NULL",
    "SET DEFAULT",
  ];

  return (
    <div ref={ref} className="border-t border-line-soft bg-panel p-4 animate-fade-in">
      <div className="flex items-center gap-2 mb-3">
        <Plus size={12} weight="bold" className="text-accent" />
        <span className="text-body font-semibold text-text">
          Add Constraint
        </span>
      </div>
      <div className="space-y-3">
        <div className="flex gap-3 items-end">
          <FieldGroup label="Type">
            <div className="flex gap-1.5">
              {(["UNIQUE", "CHECK", "FOREIGN KEY"] as const).map((t) => (
                <button
                  key={t}
                  onClick={() => setConType(t)}
                  className={`px-2.5 h-7 rounded border text-small transition-colors ${
                    conType === t
                      ? "text-accent border-accent/40 bg-accent-soft font-semibold"
                      : "text-text-3 border-line-soft hover:border-line-strong"
                  }`}
                >
                  {t}
                </button>
              ))}
            </div>
          </FieldGroup>
          <FieldGroup label="Name">
            <input
              value={name}
              onChange={(e) => setName(e.target.value)}
              className="form-input"
              onKeyDown={(e) => e.key === "Enter" && submit()}
            />
          </FieldGroup>
        </div>

        {(conType === "UNIQUE" || conType === "FOREIGN KEY") && (
          <FieldGroup label="Columns">
            <div className="flex flex-wrap gap-1.5">
              {columns.map((c) => (
                <button
                  key={c.name}
                  onClick={() => toggleCol(c.name)}
                  className={`px-2 py-0.5 rounded border font-mono text-small transition-colors ${
                    selectedCols.includes(c.name)
                      ? "text-accent border-accent/40 bg-accent-soft font-semibold"
                      : "text-text-3 border-line-soft hover:border-line-strong"
                  }`}
                >
                  {c.name}
                </button>
              ))}
            </div>
          </FieldGroup>
        )}

        {conType === "CHECK" && (
          <FieldGroup label="Expression">
            <input
              value={checkExpr}
              onChange={(e) => setCheckExpr(e.target.value)}
              placeholder='e.g. price > 0'
              className="form-input w-full"
              onKeyDown={(e) => e.key === "Enter" && submit()}
            />
          </FieldGroup>
        )}

        {conType === "FOREIGN KEY" && (
          <div className="grid grid-cols-[1fr_1fr_auto_auto] gap-3 items-end">
            <FieldGroup label="References table">
              <input
                value={fkTable}
                onChange={(e) => setFkTable(e.target.value)}
                placeholder="schema.table"
                className="form-input"
                onKeyDown={(e) => e.key === "Enter" && submit()}
              />
            </FieldGroup>
            <FieldGroup label="Referenced columns">
              <input
                value={fkColumns}
                onChange={(e) => setFkColumns(e.target.value)}
                placeholder="id"
                className="form-input"
                onKeyDown={(e) => e.key === "Enter" && submit()}
              />
            </FieldGroup>
            <FieldGroup label="On Delete">
              <select
                value={onDelete}
                onChange={(e) => setOnDelete(e.target.value)}
                className="form-input bg-inset"
              >
                {FK_ACTIONS.map((a) => (
                  <option key={a} value={a}>{a}</option>
                ))}
              </select>
            </FieldGroup>
            <FieldGroup label="On Update">
              <select
                value={onUpdate}
                onChange={(e) => setOnUpdate(e.target.value)}
                className="form-input bg-inset"
              >
                {FK_ACTIONS.map((a) => (
                  <option key={a} value={a}>{a}</option>
                ))}
              </select>
            </FieldGroup>
          </div>
        )}

        <div className="flex items-center gap-2 pt-1">
          <button
            onClick={submit}
            className="h-7 px-3 rounded bg-accent text-bg text-small font-semibold hover:bg-accent-bright transition-colors"
          >
            Add
          </button>
          <button
            onClick={() => onDone("", "")}
            className="h-7 px-2 rounded text-text-3 hover:text-text hover:bg-hover transition-colors text-small"
          >
            Cancel
          </button>
        </div>
      </div>
    </div>
  );
}

/* ============================================================
   SHARED SUBCOMPONENTS
   ============================================================ */

function TypeSelect({
  value,
  onChange,
  isSqlite,
}: {
  value: string;
  onChange: (v: string) => void;
  isSqlite?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const [filter, setFilter] = useState("");
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    function handleClick(e: MouseEvent) {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    }
    if (open) document.addEventListener("mousedown", handleClick);
    return () => document.removeEventListener("mousedown", handleClick);
  }, [open]);

  const typeList = isSqlite ? SQLITE_TYPES : PG_TYPES;
  const filtered = filter
    ? typeList.filter((t) => t.toLowerCase().includes(filter.toLowerCase()))
    : typeList;

  return (
    <div ref={ref} className="relative">
      <button
        onClick={() => setOpen(!open)}
        className="w-full flex items-center justify-between gap-2 font-mono text-body bg-inset border border-line-soft rounded px-2 h-7 text-info hover:border-line-strong transition-colors"
      >
        <span className="truncate">{value || "select type"}</span>
        <CaretDown size={10} weight="bold" className="text-text-4 shrink-0" />
      </button>
      {open && (
        <div className="absolute z-40 left-0 right-0 mt-1 rounded border border-line bg-panel-2 shadow-[0_18px_44px_rgba(0,0,0,0.45)] overflow-hidden animate-scale-in">
          <div className="p-1.5">
            <input
              autoFocus
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              placeholder="filter types..."
              className="w-full h-6 px-2 rounded bg-inset border border-line-soft font-mono text-small text-text placeholder:text-text-4 focus:border-accent transition-colors"
            />
          </div>
          <div className="max-h-48 overflow-y-auto py-0.5">
            {filtered.map((t) => (
              <button
                key={t}
                onClick={() => {
                  onChange(t);
                  setOpen(false);
                  setFilter("");
                }}
                className={`w-full text-left px-3 h-6 font-mono text-small transition-colors ${
                  t === value
                    ? "text-accent bg-accent-soft"
                    : "text-text-2 hover:bg-hover"
                }`}
              >
                {t}
              </button>
            ))}
            {filtered.length === 0 && (
              <div className="px-3 py-2 text-text-4 text-small italic">
                No match &mdash; type it directly
              </div>
            )}
          </div>
          <div className="border-t border-line-soft p-1.5">
            <input
              value={value}
              onChange={(e) => onChange(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  setOpen(false);
                  setFilter("");
                }
              }}
              placeholder="or type custom..."
              className="w-full h-6 px-2 rounded bg-inset border border-line-soft font-mono text-small text-accent placeholder:text-text-4 focus:border-accent transition-colors"
            />
          </div>
        </div>
      )}
    </div>
  );
}

function FieldGroup({
  label,
  children,
}: {
  label: string;
  children: React.ReactNode;
}) {
  return (
    <div>
      <label className="block text-tiny tracking-wider text-text-3 uppercase mb-1">
        {label}
      </label>
      {children}
    </div>
  );
}

function TabBtn({
  label,
  count,
  active,
  onClick,
}: {
  label: string;
  count?: number;
  active: boolean;
  onClick: () => void;
}) {
  return (
    <button
      onClick={onClick}
      className={`relative h-10 px-4 flex items-center gap-2 text-body transition-colors ${
        active ? "text-text" : "text-text-3 hover:text-text-2"
      }`}
    >
      {active && (
        <span className="absolute bottom-0 left-3 right-3 h-[2px] bg-accent" />
      )}
      <span>{label}</span>
      {count !== undefined && (
      <span
        className={`tabular text-tiny ${
          active ? "text-accent" : "text-text-4"
        }`}
      >
        {count}
      </span>
      )}
    </button>
  );
}

function ConstraintPill({ type }: { type: string }) {
  const styles =
    type === "PRIMARY KEY"
      ? "text-accent bg-accent-soft border-accent/25"
      : type === "FOREIGN KEY"
        ? "text-info bg-info-soft border-info/25"
        : type === "UNIQUE"
          ? "text-ok bg-ok-soft border-ok/25"
          : "text-type-bool bg-type-bool/10 border-type-bool/25";
  return (
    <span
      className={`inline-block px-2 py-[2px] rounded border text-tiny tracking-wider font-semibold uppercase ${styles}`}
    >
      {type}
    </span>
  );
}

function Th({
  children,
  w,
  align,
  last,
}: {
  children: React.ReactNode;
  w?: string;
  align?: "right" | "left";
  last?: boolean;
}) {
  return (
    <th
      className={`px-6 h-9 font-mono font-semibold text-body text-text bg-panel border-b ${
        last ? "" : "border-r"
      } border-line-soft ${align === "right" ? "text-right" : "text-left"} ${w || ""}`}
    >
      {children}
    </th>
  );
}

function Td({
  children,
  className,
  align,
  last,
  mono,
}: {
  children: React.ReactNode;
  className?: string;
  align?: "right" | "left";
  last?: boolean;
  mono?: boolean;
}) {
  return (
    <td
      className={`px-6 h-8 ${last ? "" : "border-r border-line-soft"} ${
        align === "right" ? "text-right" : "text-left"
      } ${mono ? "font-mono" : ""} ${className || ""}`}
    >
      {children}
    </td>
  );
}
