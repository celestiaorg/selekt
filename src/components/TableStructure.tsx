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
  ArrowRight,
  Sparkle,
} from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import { SubTab } from "./TabBar";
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
import { Select } from "./Select";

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
      <div className="shrink-0 flex items-center gap-1 px-3 h-10 border-b border-line-soft bg-panel">
        <SubTab
          label="Columns"
          count={cols.length}
          active={tab === "columns"}
          onClick={() => setTab("columns")}
        />
        <SubTab
          label="Indexes"
          count={idxs.length}
          active={tab === "indexes"}
          onClick={() => setTab("indexes")}
        />
        <SubTab
          label="Constraints"
          count={cons.length}
          active={tab === "constraints"}
          onClick={() => setTab("constraints")}
        />
        {!isSqlite && (
          <SubTab
            label="Stats"
            active={tab === "stats"}
            onClick={() => setTab("stats")}
          />
        )}
        {!isSqlite && (
          <SubTab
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
                        <ColumnTypeSelect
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

  const tblRef = isSqlite ? qi(table) : `${qi(schema)}.${qi(table)}`;
  const sql =
    `ALTER TABLE ${tblRef} ADD COLUMN ${qi(name.trim() || "…")} ${type || "…"}` +
    (nullable ? "" : " NOT NULL") +
    (defaultVal.trim() ? ` DEFAULT ${defaultVal.trim()}` : "");
  const canSubmit = !!name.trim() && !!type.trim();

  function submit() {
    if (canSubmit) onDone(sql, `Column "${name.trim()}" added`);
  }

  return (
    <div
      ref={ref}
      className="border-t border-line-soft bg-panel p-4 animate-fade-in space-y-4"
      onKeyDown={(e) => e.key === "Escape" && onDone("", "")}
    >
      <div className="flex items-center gap-2">
        <Plus size={12} weight="bold" className="text-accent" />
        <span className="text-body font-semibold text-text">Add Column</span>
      </div>

      <div className="flex items-end gap-3">
        <div className="flex-1 max-w-xs">
          <FieldGroup label="Name">
            <input
              autoFocus
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="column_name"
              spellCheck={false}
              className="form-input w-full"
              onKeyDown={(e) => e.key === "Enter" && submit()}
            />
          </FieldGroup>
        </div>
        <div className="w-48">
          <FieldGroup label="Type">
            <ColumnTypeSelect value={type} onChange={setType} isSqlite={isSqlite} />
          </FieldGroup>
        </div>
        <div className="flex-1 max-w-xs">
          <FieldGroup label="Default">
            <input
              value={defaultVal}
              onChange={(e) => setDefaultVal(e.target.value)}
              placeholder="none"
              spellCheck={false}
              className="form-input w-full"
              onKeyDown={(e) => e.key === "Enter" && submit()}
            />
          </FieldGroup>
        </div>
        <FieldGroup label="Not null">
          <Switch checked={!nullable} onChange={(v) => setNullable(!v)} label="Not null" />
        </FieldGroup>
      </div>

      <div className="flex items-center gap-3">
        <pre className="flex-1 min-w-0 truncate px-3 h-7 leading-7 rounded border border-line-soft bg-inset font-mono text-small text-text">
          {highlightSql(sql)}
        </pre>
        <button
          onClick={() => onDone("", "")}
          className="h-7 px-2 rounded text-text-3 hover:text-text hover:bg-hover transition-colors text-small"
        >
          Cancel
        </button>
        <button
          onClick={submit}
          disabled={!canSubmit}
          className="h-7 px-3 rounded bg-accent text-bg text-small font-semibold hover:bg-accent-bright transition-colors disabled:opacity-40 disabled:pointer-events-none"
        >
          Add Column
        </button>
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
  const [customName, setCustomName] = useState<string | null>(null);
  const [slots, setSlots] = useState<string[]>([""]);
  const selectedCols = slots.filter(Boolean);
  const [unique, setUnique] = useState(false);
  const [method, setMethod] = useState("btree");
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    ref.current?.scrollIntoView({ behavior: "smooth" });
  }, []);

  const name =
    customName ??
    [unique ? "uq" : "idx", table, ...selectedCols].join("_").slice(0, 63);
  const tblRef = isSqlite ? qi(table) : `${qi(schema)}.${qi(table)}`;
  const using = isSqlite || method === "btree" ? "" : ` USING ${method}`;
  const sql = `CREATE ${unique ? "UNIQUE " : ""}INDEX ${qi(name.trim() || "…")} ON ${tblRef}${using} (${
    selectedCols.length ? selectedCols.map(qi).join(", ") : "…"
  })`;
  const canSubmit = !!name.trim() && selectedCols.length > 0;

  function submit() {
    if (!canSubmit) {
      toast.error(name.trim() ? "Select at least one column" : "Index name is required");
      return;
    }
    onDone(sql, `Index "${name.trim()}" created`);
  }

  return (
    <div
      ref={ref}
      className="border-t border-line-soft bg-panel p-4 animate-fade-in space-y-4"
      onKeyDown={(e) => e.key === "Escape" && onDone("", "")}
    >
      <div className="flex items-center gap-2">
        <Plus size={12} weight="bold" className="text-accent" />
        <span className="text-body font-semibold text-text">Add Index</span>
      </div>

      <div className="flex items-end gap-3">
        <div className="flex-1 max-w-md">
          <FieldGroup label="Name">
            <input
              autoFocus
              value={name}
              onChange={(e) => setCustomName(e.target.value)}
              className="form-input w-full"
              spellCheck={false}
              onKeyDown={(e) => e.key === "Enter" && submit()}
            />
          </FieldGroup>
        </div>
        {!isSqlite && (
          <FieldGroup label="Method">
            <Select value={method} onChange={setMethod} options={INDEX_TYPES} mono className="form-input w-28" />
          </FieldGroup>
        )}
        <FieldGroup label="Unique">
          <Switch checked={unique} onChange={setUnique} label="Unique" />
        </FieldGroup>
      </div>

      <FieldGroup label="Columns">
        <ColumnListPicker columns={columns} value={slots} onChange={setSlots} />
      </FieldGroup>

      <div className="flex items-center gap-3">
        <pre className="flex-1 min-w-0 truncate px-3 h-7 leading-7 rounded border border-line-soft bg-inset font-mono text-small text-text">
          {highlightSql(sql)}
        </pre>
        <button
          onClick={() => onDone("", "")}
          className="h-7 px-2 rounded text-text-3 hover:text-text hover:bg-hover transition-colors text-small"
        >
          Cancel
        </button>
        <button
          onClick={submit}
          disabled={!canSubmit}
          className="h-7 px-3 rounded bg-accent text-bg text-small font-semibold hover:bg-accent-bright transition-colors disabled:opacity-40 disabled:pointer-events-none"
        >
          Create Index
        </button>
      </div>
    </div>
  );
}

const CON_TYPES = [
  { id: "UNIQUE", label: "Unique", suffix: "key" },
  { id: "FOREIGN KEY", label: "Foreign key", suffix: "fkey" },
  { id: "CHECK", label: "Check", suffix: "check" },
] as const;

const FK_ACTIONS = ["NO ACTION", "RESTRICT", "CASCADE", "SET NULL", "SET DEFAULT"];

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
  const tablesInSchema = useStore((s) => s.completionSchema);
  const refSchema = useStore((s) => s.selectedSchema);
  const [conType, setConType] = useState<(typeof CON_TYPES)[number]["id"]>("UNIQUE");
  const [customName, setCustomName] = useState<string | null>(null);
  const [slots, setSlots] = useState<string[]>([""]);
  const [checkExpr, setCheckExpr] = useState("");
  const [fkTable, setFkTable] = useState("");
  const [pairs, setPairs] = useState<[string, string][]>([["", ""]]);
  const [onDelete, setOnDelete] = useState("NO ACTION");
  const [onUpdate, setOnUpdate] = useState("NO ACTION");
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    ref.current?.scrollIntoView({ behavior: "smooth" });
  }, []);

  const isFk = conType === "FOREIGN KEY";
  const localCols = isFk ? pairs.map((p) => p[0]).filter(Boolean) : conType === "UNIQUE" ? slots.filter(Boolean) : [];
  const refTableCols = tablesInSchema[fkTable] ?? [];
  const suffix = CON_TYPES.find((t) => t.id === conType)!.suffix;
  const name = customName ?? [table, ...localCols, suffix].join("_").slice(0, 63);

  const tableRef = isSqlite ? qi(table) : `${qi(schema)}.${qi(table)}`;
  const refTableRef = fkTable in tablesInSchema && !isSqlite ? `${qi(refSchema)}.${qi(fkTable)}` : fkTable;
  const list = (cols: string[]) => (cols.length ? cols.map(qi).join(", ") : "…");
  const fkComplete = !!fkTable && pairs.every(([l, r]) => l && r);
  const body =
    conType === "UNIQUE"
      ? `UNIQUE (${list(localCols)})`
      : conType === "CHECK"
        ? `CHECK (${checkExpr.trim() || "…"})`
        : `FOREIGN KEY (${list(localCols)}) REFERENCES ${refTableRef || "…"} (${list(pairs.map((p) => p[1]).filter(Boolean))})` +
          (onDelete !== "NO ACTION" ? ` ON DELETE ${onDelete}` : "") +
          (onUpdate !== "NO ACTION" ? ` ON UPDATE ${onUpdate}` : "");
  const sql = `ALTER TABLE ${tableRef} ADD CONSTRAINT ${qi(name.trim() || "…")} ${body}`;
  const canSubmit =
    !!name.trim() &&
    (conType === "CHECK" ? !!checkExpr.trim() : isFk ? fkComplete : localCols.length > 0);

  function submit() {
    if (canSubmit) onDone(sql, `Constraint "${name.trim()}" added`);
  }

  function guessRefCol(local: string, cols: string[]) {
    return cols.includes(local) ? local : cols.includes("id") && pairs.length === 1 ? "id" : "";
  }

  function setPair(i: number, side: 0 | 1, v: string) {
    setPairs((p) =>
      p.map((pair, j) => {
        if (j !== i) return pair;
        const next: [string, string] = side === 0 ? [v, pair[1]] : [pair[0], v];
        if (side === 0 && !pair[1]) next[1] = guessRefCol(v, refTableCols);
        return next;
      })
    );
  }

  function pickRefTable(t: string) {
    setFkTable(t);
    const cols = tablesInSchema[t] ?? [];
    setPairs((p) => p.map(([l]) => [l, guessRefCol(l, cols)]));
  }

  return (
    <div
      ref={ref}
      className="border-t border-line-soft bg-panel p-4 animate-fade-in space-y-4"
      onKeyDown={(e) => e.key === "Escape" && onDone("", "")}
    >
      <div className="flex items-center gap-2">
        <Plus size={12} weight="bold" className="text-accent" />
        <span className="text-body font-semibold text-text">Add Constraint</span>
      </div>

      <div className="flex items-end gap-3">
        <FieldGroup label="Type">
          <Select
            value={conType}
            onChange={(v) => setConType(v as typeof conType)}
            options={CON_TYPES.map((t) => ({ value: t.id, label: t.label }))}
            className="form-input w-32"
          />
        </FieldGroup>
        <div className="flex-1 max-w-md">
          <FieldGroup label="Name">
            <input
              value={name}
              onChange={(e) => setCustomName(e.target.value)}
              className="form-input w-full"
              spellCheck={false}
              onKeyDown={(e) => e.key === "Enter" && submit()}
            />
          </FieldGroup>
        </div>
      </div>

      {conType === "UNIQUE" && (
        <FieldGroup label="Columns">
          <ColumnListPicker columns={columns} value={slots} onChange={setSlots} />
        </FieldGroup>
      )}

      {conType === "CHECK" && (
        <FieldGroup label="Expression">
          <input
            autoFocus
            value={checkExpr}
            onChange={(e) => setCheckExpr(e.target.value)}
            placeholder="price > 0"
            spellCheck={false}
            className="form-input w-full max-w-xl"
            onKeyDown={(e) => e.key === "Enter" && submit()}
          />
        </FieldGroup>
      )}

      {isFk && (
        <>
          <div className="flex items-end gap-3">
            <div className="w-64">
              <FieldGroup label="References table">
                <Select
                  value={fkTable}
                  onChange={pickRefTable}
                  options={Object.keys(tablesInSchema).sort()}
                  placeholder="Select table…"
                  allowCustom
                  mono
                />
              </FieldGroup>
            </div>
            <FieldGroup label="On delete">
              <Select value={onDelete} onChange={setOnDelete} options={FK_ACTIONS} mono className="form-input w-32" />
            </FieldGroup>
            <FieldGroup label="On update">
              <Select value={onUpdate} onChange={setOnUpdate} options={FK_ACTIONS} mono className="form-input w-32" />
            </FieldGroup>
          </div>

          <FieldGroup label="Columns">
            <div className="space-y-1.5 max-w-2xl">
              {pairs.map(([local, remote], i) => (
                <div key={i} className="flex items-center gap-2">
                  <div className="flex-1 min-w-0">
                    <Select
                      value={local}
                      onChange={(v) => setPair(i, 0, v)}
                      options={columns.map((c) => c.name).filter((c) => c === local || !localCols.includes(c))}
                      placeholder={`${table} column…`}
                      ariaLabel={`Local column ${i + 1}`}
                      mono
                    />
                  </div>
                  <ArrowRight size={12} weight="bold" className="shrink-0 text-text-4" />
                  <div className="flex-1 min-w-0">
                    <Select
                      value={remote}
                      onChange={(v) => setPair(i, 1, v)}
                      options={refTableCols}
                      placeholder={fkTable ? `${fkTable} column…` : "Pick a table first"}
                      ariaLabel={`Referenced column ${i + 1}`}
                      allowCustom
                      mono
                    />
                  </div>
                  <button
                    type="button"
                    onClick={() => setPairs((p) => (p.length > 1 ? p.filter((_, j) => j !== i) : [["", ""]]))}
                    aria-label="Remove column pair"
                    className="h-7 w-7 grid place-items-center rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
                  >
                    <X size={12} weight="bold" />
                  </button>
                </div>
              ))}
              {pairs.length < columns.length && (
                <button
                  type="button"
                  onClick={() => setPairs((p) => [...p, ["", ""]])}
                  disabled={!pairs[pairs.length - 1].every(Boolean)}
                  className="inline-flex items-center gap-1.5 h-7 px-2 rounded text-small text-text-3 hover:text-text hover:bg-hover transition-colors disabled:opacity-40 disabled:pointer-events-none"
                >
                  <Plus size={12} weight="bold" />
                  Add column
                </button>
              )}
            </div>
          </FieldGroup>
        </>
      )}

      <div className="flex items-center gap-3">
        <pre className="flex-1 min-w-0 truncate px-3 h-7 leading-7 rounded border border-line-soft bg-inset font-mono text-small text-text">
          {highlightSql(sql)}
        </pre>
        <button
          onClick={() => onDone("", "")}
          className="h-7 px-2 rounded text-text-3 hover:text-text hover:bg-hover transition-colors text-small"
        >
          Cancel
        </button>
        <button
          onClick={submit}
          disabled={!canSubmit}
          className="h-7 px-3 rounded bg-accent text-bg text-small font-semibold hover:bg-accent-bright transition-colors disabled:opacity-40 disabled:pointer-events-none"
        >
          Add Constraint
        </button>
      </div>
    </div>
  );
}

function ColumnTypeSelect({
  value,
  onChange,
  isSqlite,
}: {
  value: string;
  onChange: (v: string) => void;
  isSqlite?: boolean;
}) {
  return (
    <Select
      value={value}
      onChange={onChange}
      options={isSqlite ? SQLITE_TYPES : PG_TYPES}
      placeholder="select type"
      allowCustom
      mono
    />
  );
}

function Switch({
  checked,
  onChange,
  label,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  label: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className={`relative block my-1 w-[36px] h-[20px] rounded-full transition-colors ${
        checked ? "bg-accent" : "bg-line-strong"
      }`}
    >
      <span
        className={`absolute top-[2px] left-[2px] w-[16px] h-[16px] rounded-full bg-white shadow-sm transition-transform ${
          checked ? "translate-x-[16px]" : "translate-x-0"
        }`}
      />
    </button>
  );
}

function ColumnListPicker({
  columns,
  value,
  onChange,
}: {
  columns: ColumnDetail[];
  value: string[];
  onChange: (v: string[]) => void;
}) {
  return (
    <div className="space-y-1.5 max-w-md">
      {value.map((col, i) => (
        <div key={i} className="flex items-center gap-2">
          <span className="w-4 text-right text-tiny text-text-4 tabular-nums">{i + 1}</span>
          <div className="flex-1 min-w-0">
            <Select
              value={col}
              onChange={(v) => onChange(value.map((c, j) => (j === i ? v : c)))}
              options={columns.filter((c) => c.name === col || !value.includes(c.name)).map((c) => c.name)}
              placeholder="Select column…"
              ariaLabel={`Column ${i + 1}`}
              mono
            />
          </div>
          <button
            type="button"
            onClick={() => onChange(value.length > 1 ? value.filter((_, j) => j !== i) : [""])}
            aria-label="Remove column"
            className="h-7 w-7 grid place-items-center rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
          >
            <X size={12} weight="bold" />
          </button>
        </div>
      ))}
      {value.length < columns.length && (
        <button
          type="button"
          onClick={() => onChange([...value, ""])}
          disabled={!value[value.length - 1]}
          className="ml-6 inline-flex items-center gap-1.5 h-7 px-2 rounded text-small text-text-3 hover:text-text hover:bg-hover transition-colors disabled:opacity-40 disabled:pointer-events-none"
        >
          <Plus size={12} weight="bold" />
          Add column
        </button>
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
