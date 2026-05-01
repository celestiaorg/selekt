import { useState, useRef, useEffect } from "react";
import {
  X,
  Plus,
  Trash,
  Key,
  CaretDown,
  CircleNotch,
  Table,
} from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import {
  executeQuery,
  getTables,
  getFunctions,
  getCompletionSchema,
  getSchemaContext,
} from "@/lib/commands";
import { toast } from "sonner";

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
  "money",
  "integer[]",
  "text[]",
  "boolean[]",
  "jsonb[]",
];

const SQLITE_TYPES = ["INTEGER", "REAL", "TEXT", "BLOB", "NUMERIC"];

interface ColumnDef {
  id: string;
  name: string;
  type: string;
  nullable: boolean;
  defaultVal: string;
  isPk: boolean;
}

function qi(identifier: string) {
  return `"${identifier.replace(/"/g, '""')}"`;
}

let _colId = 0;
function newCol(): ColumnDef {
  return {
    id: `col-${++_colId}`,
    name: "",
    type: "text",
    nullable: true,
    defaultVal: "",
    isPk: false,
  };
}

export function CreateTableDialog({ onClose }: { onClose: () => void }) {
  const connId = useStore((s) => s.activeConnectionId);
  const isSqlite = useStore((s) => s.activeConnection?.db_type === "sqlite");
  const schema = useStore((s) => s.selectedSchema);
  const setTables = useStore((s) => s.setTables);
  const setFunctions = useStore((s) => s.setFunctions);
  const setCompletionSchema = useStore((s) => s.setCompletionSchema);
  const setSchemaContext = useStore((s) => s.setSchemaContext);
  const addTab = useStore((s) => s.addTab);

  const [tableName, setTableName] = useState("");
  const [columns, setColumns] = useState<ColumnDef[]>([
    { ...newCol(), name: "id", type: "bigserial", isPk: true, nullable: false },
  ]);
  const [busy, setBusy] = useState(false);
  const backdropRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  function addColumn() {
    setColumns((p) => [...p, newCol()]);
  }

  function removeColumn(id: string) {
    setColumns((p) => p.filter((c) => c.id !== id));
  }

  function updateColumn(id: string, patch: Partial<ColumnDef>) {
    setColumns((p) => p.map((c) => (c.id === id ? { ...c, ...patch } : c)));
  }

  function togglePk(id: string) {
    setColumns((p) =>
      p.map((c) =>
        c.id === id
          ? { ...c, isPk: !c.isPk, nullable: c.isPk ? c.nullable : false }
          : c
      )
    );
  }

  async function submit() {
    if (!connId) return;
    if (!tableName.trim()) {
      toast.error("Table name is required");
      return;
    }
    const validCols = columns.filter((c) => c.name.trim());
    if (validCols.length === 0) {
      toast.error("Add at least one column");
      return;
    }

    const colDefs = validCols.map((c) => {
      let def = `  ${qi(c.name.trim())} ${c.type}`;
      if (!c.nullable) def += " NOT NULL";
      if (c.defaultVal.trim()) def += ` DEFAULT ${c.defaultVal.trim()}`;
      return def;
    });

    const pkCols = validCols.filter((c) => c.isPk);
    if (pkCols.length > 0) {
      colDefs.push(
        `  PRIMARY KEY (${pkCols.map((c) => qi(c.name.trim())).join(", ")})`
      );
    }

    const tblRef = isSqlite ? qi(tableName.trim()) : `${qi(schema)}.${qi(tableName.trim())}`;
    const sql = `CREATE TABLE ${tblRef} (\n${colDefs.join(",\n")}\n)`;

    setBusy(true);
    try {
      await executeQuery(connId, sql);
      toast.success(`Table "${tableName.trim()}" created`);

      const [t, f, cs] = await Promise.all([
        getTables(connId, schema),
        getFunctions(connId, schema),
        getCompletionSchema(connId, schema),
      ]);
      setTables(t);
      setFunctions(f);
      setCompletionSchema(cs);
      getSchemaContext(connId).then(setSchemaContext).catch(() => {});

      addTab({
        id: `structure-${schema}-${tableName.trim()}`,
        type: "structure",
        title: tableName.trim(),
        schema,
        table: tableName.trim(),
      });

      onClose();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div
      ref={backdropRef}
      onClick={(e) => e.target === backdropRef.current && onClose()}
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/50"
    >
      <div className="w-[720px] max-h-[85vh] flex flex-col bg-panel border border-line rounded-lg shadow-[0_24px_64px_rgba(0,0,0,0.6)] animate-scale-in overflow-hidden">
        {/* Header */}
        <div className="flex items-center justify-between px-5 h-12 border-b border-line-soft shrink-0">
          <div className="flex items-center gap-3">
            <Table size={15} weight="duotone" className="text-info" />
            <span className="text-[13px] font-semibold text-text">
              Create Table
            </span>
            <span className="text-[11px] text-text-3">
              in {schema}
            </span>
          </div>
          <button
            onClick={onClose}
            className="p-1.5 rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
          >
            <X size={14} weight="bold" />
          </button>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-auto p-5 space-y-5">
          {/* Table name */}
          <div>
            <label className="block text-[10px] tracking-wider text-text-3 uppercase mb-1.5">
              Table Name
            </label>
            <input
              autoFocus
              value={tableName}
              onChange={(e) => setTableName(e.target.value)}
              placeholder="my_table"
              className="w-72 font-mono text-[13px] bg-inset border border-line-soft rounded px-3 h-8 text-text placeholder:text-text-4 focus:border-accent transition-colors"
              onKeyDown={(e) => e.key === "Enter" && submit()}
            />
          </div>

          {/* Columns */}
          <div>
            <div className="flex items-center justify-between mb-2">
              <label className="text-[10px] tracking-wider text-text-3 uppercase">
                Columns
              </label>
              <button
                onClick={addColumn}
                className="flex items-center gap-1.5 h-6 px-2.5 rounded bg-accent-soft text-accent text-[11px] font-semibold hover:bg-accent-medium transition-colors"
              >
                <Plus size={10} weight="bold" />
                Add
              </button>
            </div>

            <div className="space-y-1.5">
              {/* Header */}
              <div className="grid grid-cols-[28px_1fr_1fr_70px_1fr_28px] gap-2 px-1">
                <div />
                <span className="text-[9px] tracking-wider text-text-4 uppercase">
                  Name
                </span>
                <span className="text-[9px] tracking-wider text-text-4 uppercase">
                  Type
                </span>
                <span className="text-[9px] tracking-wider text-text-4 uppercase">
                  Null
                </span>
                <span className="text-[9px] tracking-wider text-text-4 uppercase">
                  Default
                </span>
                <div />
              </div>

              {columns.map((col) => (
                <div
                  key={col.id}
                  className="grid grid-cols-[28px_1fr_1fr_70px_1fr_28px] gap-2 items-center px-1"
                >
                  <button
                    onClick={() => togglePk(col.id)}
                    className={`w-7 h-7 flex items-center justify-center rounded transition-colors ${
                      col.isPk
                        ? "text-accent bg-accent-soft"
                        : "text-text-4 hover:text-text-3 hover:bg-hover"
                    }`}
                    title={col.isPk ? "Remove from primary key" : "Add to primary key"}
                  >
                    <Key size={12} weight={col.isPk ? "fill" : "regular"} />
                  </button>
                  <input
                    value={col.name}
                    onChange={(e) =>
                      updateColumn(col.id, { name: e.target.value })
                    }
                    placeholder="column_name"
                    className="font-mono text-[12px] bg-inset border border-line-soft rounded px-2 h-7 text-text placeholder:text-text-4 focus:border-accent transition-colors"
                  />
                  <MiniTypeSelect
                    value={col.type}
                    onChange={(v) => updateColumn(col.id, { type: v })}
                    isSqlite={isSqlite}
                  />
                  <button
                    onClick={() =>
                      updateColumn(col.id, { nullable: !col.nullable })
                    }
                    className={`text-[10px] h-7 rounded border transition-colors ${
                      col.nullable
                        ? "text-text-3 border-line-soft hover:border-line-strong"
                        : "text-bad font-semibold border-bad/30 bg-bad-soft"
                    }`}
                  >
                    {col.nullable ? "yes" : "NOT NULL"}
                  </button>
                  <input
                    value={col.defaultVal}
                    onChange={(e) =>
                      updateColumn(col.id, { defaultVal: e.target.value })
                    }
                    placeholder="none"
                    className="font-mono text-[12px] bg-inset border border-line-soft rounded px-2 h-7 text-text-2 placeholder:text-text-4 focus:border-accent transition-colors"
                  />
                  <button
                    onClick={() => removeColumn(col.id)}
                    className="w-7 h-7 flex items-center justify-center rounded text-text-4 hover:text-bad hover:bg-bad-soft transition-colors"
                    title="Remove column"
                  >
                    <Trash size={12} weight="bold" />
                  </button>
                </div>
              ))}
            </div>
          </div>
        </div>

        {/* Footer */}
        <div className="flex items-center justify-between px-5 h-14 border-t border-line-soft shrink-0">
          <span className="text-[10px] text-text-4">
            {columns.filter((c) => c.name.trim()).length} column
            {columns.filter((c) => c.name.trim()).length !== 1 ? "s" : ""} defined
          </span>
          <div className="flex items-center gap-2">
            <button
              onClick={onClose}
              className="h-8 px-4 rounded text-text-3 hover:text-text hover:bg-hover transition-colors text-[12px]"
            >
              Cancel
            </button>
            <button
              onClick={submit}
              disabled={busy}
              className="h-8 px-5 rounded bg-accent text-bg text-[12px] font-semibold hover:bg-accent-bright transition-colors disabled:opacity-50"
            >
              {busy ? (
                <CircleNotch size={14} className="animate-spin" />
              ) : (
                "Create Table"
              )}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}

/* Mini type selector for the column grid */
function MiniTypeSelect({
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
      if (ref.current && !ref.current.contains(e.target as Node))
        setOpen(false);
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
        className="w-full flex items-center justify-between gap-1 font-mono text-[12px] bg-inset border border-line-soft rounded px-2 h-7 text-info hover:border-line-strong transition-colors"
      >
        <span className="truncate">{value}</span>
        <CaretDown size={9} weight="bold" className="text-text-4 shrink-0" />
      </button>
      {open && (
        <div className="absolute z-50 left-0 w-48 mt-1 rounded border border-line bg-panel-2 shadow-[0_18px_44px_rgba(0,0,0,0.45)] overflow-hidden animate-scale-in">
          <div className="p-1.5">
            <input
              autoFocus
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              placeholder="filter..."
              className="w-full h-6 px-2 rounded bg-inset border border-line-soft font-mono text-[11px] text-text placeholder:text-text-4 focus:border-accent transition-colors"
            />
          </div>
          <div className="max-h-40 overflow-y-auto py-0.5">
            {filtered.map((t) => (
              <button
                key={t}
                onClick={() => {
                  onChange(t);
                  setOpen(false);
                  setFilter("");
                }}
                className={`w-full text-left px-3 h-6 font-mono text-[11px] transition-colors ${
                  t === value
                    ? "text-accent bg-accent-soft"
                    : "text-text-2 hover:bg-hover"
                }`}
              >
                {t}
              </button>
            ))}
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
              placeholder="custom type..."
              className="w-full h-6 px-2 rounded bg-inset border border-line-soft font-mono text-[11px] text-accent placeholder:text-text-4 focus:border-accent transition-colors"
            />
          </div>
        </div>
      )}
    </div>
  );
}
