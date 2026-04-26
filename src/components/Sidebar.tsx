import { useState, useEffect, useRef } from "react";
import {
  Table,
  Eye,
  Function as FnIcon,
  CaretDown,
  MagnifyingGlass,
  CircleNotch,
  Check,
  Database,
  Plus,
  Trash,
  PencilSimple,
} from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import {
  getTables,
  getFunctions,
  getCompletionSchema,
  switchDatabase,
  getSchemas,
  getDatabases,
  getSchemaContext,
  executeQuery,
} from "@/lib/commands";
import { toast } from "sonner";

export function Sidebar({
  onCreateTable,
}: {
  onCreateTable?: () => void;
}) {
  const connId = useStore((s) => s.activeConnectionId);
  const conn = useStore((s) => s.activeConnection);
  const databases = useStore((s) => s.databases);
  const setDatabases = useStore((s) => s.setDatabases);
  const updateActiveConnectionDatabase = useStore((s) => s.updateActiveConnectionDatabase);
  const schemas = useStore((s) => s.schemas);
  const setSchemas = useStore((s) => s.setSchemas);
  const schema = useStore((s) => s.selectedSchema);
  const setSchema = useStore((s) => s.setSelectedSchema);
  const tables = useStore((s) => s.tables);
  const setTables = useStore((s) => s.setTables);
  const functions = useStore((s) => s.functions);
  const setFunctions = useStore((s) => s.setFunctions);
  const loading = useStore((s) => s.sidebarLoading);
  const setLoading = useStore((s) => s.setSidebarLoading);
  const setCompletionSchema = useStore((s) => s.setCompletionSchema);
  const setSchemaContext = useStore((s) => s.setSchemaContext);
  const addTab = useStore((s) => s.addTab);
  const removeTab = useStore((s) => s.removeTab);
  const allTabs = useStore((s) => s.tabs);

  const [search, setSearch] = useState("");
  const [open, setOpen] = useState<Set<string>>(new Set(["tables", "views"]));
  const [switchingDb, setSwitchingDb] = useState(false);
  const [ctxMenu, setCtxMenu] = useState<{ name: string; x: number; y: number; tableType: string } | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [renameValue, setRenameValue] = useState("");

  async function handleSwitchDatabase(dbName: string) {
    if (!conn || dbName === conn.database) return;
    setSwitchingDb(true);
    setLoading(true);
    try {
      const updatedConfig = { ...conn, database: dbName };
      await switchDatabase(updatedConfig);
      updateActiveConnectionDatabase(dbName);

      getDatabases(conn.id).then(setDatabases).catch(() => {});

      const newSchemas = await getSchemas(conn.id);
      setSchemas(newSchemas);

      const defaultSchema = newSchemas.find((s) => s.name === "public")
        ? "public"
        : newSchemas.filter((s) => !s.is_system)[0]?.name ||
          newSchemas[0]?.name ||
          "public";
      setSchema(defaultSchema);

      const [t, f, cs] = await Promise.all([
        getTables(conn.id, defaultSchema),
        getFunctions(conn.id, defaultSchema),
        getCompletionSchema(conn.id, defaultSchema),
      ]);
      setTables(t);
      setFunctions(f);
      setCompletionSchema(cs);

      getSchemaContext(conn.id).then(setSchemaContext).catch(() => {});
      toast.success(`Switched to ${dbName}`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSwitchingDb(false);
      setLoading(false);
    }
  }

  function qi(identifier: string) {
    return `"${identifier.replace(/"/g, '""')}"`;
  }

  async function refreshSidebarData() {
    if (!connId) return;
    try {
      const [t, f, cs] = await Promise.all([
        getTables(connId, schema),
        getFunctions(connId, schema),
        getCompletionSchema(connId, schema),
      ]);
      setTables(t);
      setFunctions(f);
      setCompletionSchema(cs);
      getSchemaContext(connId).then(setSchemaContext).catch(() => {});
    } catch { /* best effort */ }
  }

  async function handleDropTable(name: string) {
    if (!connId) return;
    const confirmed = window.confirm(
      `Drop table "${schema}"."${name}"? This permanently deletes all data and cannot be undone.`
    );
    if (!confirmed) return;
    try {
      await executeQuery(connId, `DROP TABLE ${qi(schema)}.${qi(name)}`);
      toast.success(`Table "${name}" dropped`);
      allTabs
        .filter((t) => t.schema === schema && t.table === name)
        .forEach((t) => removeTab(t.id));
      await refreshSidebarData();
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function handleTruncateTable(name: string) {
    if (!connId) return;
    const confirmed = window.confirm(
      `Truncate table "${schema}"."${name}"? This deletes all rows but keeps the table structure.`
    );
    if (!confirmed) return;
    try {
      await executeQuery(connId, `TRUNCATE TABLE ${qi(schema)}.${qi(name)}`);
      toast.success(`Table "${name}" truncated`);
      await refreshSidebarData();
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function handleRenameTable(oldName: string, newName: string) {
    if (!connId || !newName.trim() || newName.trim() === oldName) {
      setRenaming(null);
      return;
    }
    try {
      await executeQuery(
        connId,
        `ALTER TABLE ${qi(schema)}.${qi(oldName)} RENAME TO ${qi(newName.trim())}`
      );
      toast.success(`Table renamed to "${newName.trim()}"`);
      allTabs
        .filter((t) => t.schema === schema && t.table === oldName)
        .forEach((t) => removeTab(t.id));
      setRenaming(null);
      await refreshSidebarData();
    } catch (e) {
      toast.error(String(e));
      setRenaming(null);
    }
  }

  function handleContextMenu(e: React.MouseEvent, name: string, tableType: string) {
    e.preventDefault();
    setCtxMenu({ name, x: e.clientX, y: e.clientY, tableType });
  }

  useEffect(() => {
    function closeCtx() { setCtxMenu(null); }
    if (ctxMenu) {
      window.addEventListener("click", closeCtx);
      window.addEventListener("contextmenu", closeCtx);
    }
    return () => {
      window.removeEventListener("click", closeCtx);
      window.removeEventListener("contextmenu", closeCtx);
    };
  }, [ctxMenu]);

  useEffect(() => {
    if (!connId || !schema) return;
    let cancelled = false;
    setLoading(true);
    Promise.all([
      getTables(connId, schema),
      getFunctions(connId, schema),
      getCompletionSchema(connId, schema),
    ])
      .then(([t, f, cs]) => {
        if (cancelled) return;
        setTables(t);
        setFunctions(f);
        setCompletionSchema(cs);
      })
      .catch(() => {})
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [connId, schema]);

  const toggle = (k: string) =>
    setOpen((p) => {
      const n = new Set(p);
      if (n.has(k)) n.delete(k);
      else n.add(k);
      return n;
    });

  const openTab = (name: string, type: "content" | "structure") =>
    addTab({
      id: `${type}-${schema}-${name}`,
      type,
      title: name,
      schema,
      table: name,
    });

  const q = search.toLowerCase();
  const base = tables.filter((t) => t.table_type === "BASE TABLE");
  const views = tables.filter((t) => t.table_type === "VIEW");
  const ft = q ? base.filter((t) => t.name.toLowerCase().includes(q)) : base;
  const fv = q ? views.filter((t) => t.name.toLowerCase().includes(q)) : views;
  const ff = q ? functions.filter((f) => f.name.toLowerCase().includes(q)) : functions;

  return (
    <div className="h-full flex flex-col bg-panel border-r border-line-soft">
      {/* Header strip — database + schema picker + filter */}
      <div className="px-4 pt-3.5 pb-3 space-y-2.5">
        {databases.length > 1 && (
          <DatabasePicker
            databases={databases}
            value={conn?.database ?? ""}
            onChange={handleSwitchDatabase}
            disabled={switchingDb}
          />
        )}
        <SchemaPicker
          schemas={schemas.filter((s) => !s.is_system).map((s) => s.name)}
          value={schema}
          onChange={setSchema}
        />
        <div className="relative">
          <MagnifyingGlass
            size={12}
            className="absolute left-3 top-1/2 -translate-y-1/2 text-text-4"
          />
          <input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="filter…"
            className="w-full h-7 pl-8 pr-3 rounded bg-inset border border-line-soft font-mono text-[12px] text-text placeholder:text-text-4 focus:border-line-strong transition-colors"
          />
        </div>
      </div>

      <div className="h-px bg-line-soft" />

      {/* Object tree */}
      <div className="flex-1 overflow-auto">
        {loading ? (
          <div className="flex justify-center py-12">
            <CircleNotch size={16} className="animate-spin text-accent" />
          </div>
        ) : (
          <div className="py-1.5">
            <Section
              title="Tables"
              count={ft.length}
              isOpen={open.has("tables")}
              onToggle={() => toggle("tables")}
              accent="text-info"
              action={
                onCreateTable ? (
                  <button
                    onClick={(e) => {
                      e.stopPropagation();
                      onCreateTable();
                    }}
                    className="p-0.5 rounded text-text-4 hover:text-accent hover:bg-accent-soft transition-colors"
                    title="Create table"
                  >
                    <Plus size={11} weight="bold" />
                  </button>
                ) : undefined
              }
            >
              {ft.map((t) =>
                renaming === t.name ? (
                  <div
                    key={t.name}
                    className="flex items-center gap-2 h-7 pl-6 pr-3 mx-2"
                  >
                    <Table size={13} weight="duotone" className="text-info shrink-0" />
                    <input
                      autoFocus
                      value={renameValue}
                      onChange={(e) => setRenameValue(e.target.value)}
                      onBlur={() => handleRenameTable(t.name, renameValue)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") handleRenameTable(t.name, renameValue);
                        if (e.key === "Escape") setRenaming(null);
                      }}
                      className="flex-1 min-w-0 font-mono text-[12px] bg-inset border border-accent/50 rounded px-1.5 h-5.5 text-text focus:border-accent transition-colors"
                    />
                  </div>
                ) : (
                  <Row
                    key={t.name}
                    icon={<Table size={13} weight="duotone" className="text-info" />}
                    name={t.name}
                    meta={
                      t.row_count_estimate != null && t.row_count_estimate >= 0
                        ? t.row_count_estimate > 999
                          ? `${(t.row_count_estimate / 1000).toFixed(1)}k`
                          : String(t.row_count_estimate)
                        : undefined
                    }
                    onClick={() => openTab(t.name, "content")}
                    onAlt={() => openTab(t.name, "structure")}
                    onContextMenu={(e) => handleContextMenu(e, t.name, "BASE TABLE")}
                  />
                )
              )}
              {ft.length === 0 && <Empty />}
            </Section>

            <Section
              title="Views"
              count={fv.length}
              isOpen={open.has("views")}
              onToggle={() => toggle("views")}
              accent="text-type-bool"
            >
              {fv.map((v) => (
                <Row
                  key={v.name}
                  icon={<Eye size={13} weight="duotone" className="text-type-bool" />}
                  name={v.name}
                  onClick={() => openTab(v.name, "content")}
                  onAlt={() => openTab(v.name, "structure")}
                  onContextMenu={(e) => handleContextMenu(e, v.name, "VIEW")}
                />
              ))}
              {fv.length === 0 && <Empty />}
            </Section>

            <Section
              title="Functions"
              count={ff.length}
              isOpen={open.has("functions")}
              onToggle={() => toggle("functions")}
              accent="text-ok"
            >
              {ff.map((f) => (
                <div
                  key={f.name + f.arguments}
                  className="group relative flex items-center gap-2.5 h-7 pl-6 pr-3 mx-2 rounded hover:bg-hover transition-colors cursor-default"
                  title={`${f.name}(${f.arguments}) → ${f.return_type}`}
                >
                  <FnIcon size={13} weight="duotone" className="text-ok shrink-0" />
                  <span className="text-[12.5px] font-medium truncate text-text">{f.name}</span>
                </div>
              ))}
              {ff.length === 0 && <Empty />}
            </Section>
          </div>
        )}
      </div>

      {/* Context menu */}
      {ctxMenu && (
        <div
          className="fixed z-50 min-w-[160px] rounded border border-line bg-panel-2 shadow-[0_18px_44px_rgba(0,0,0,0.45)] overflow-hidden animate-scale-in py-1"
          style={{ left: ctxMenu.x, top: ctxMenu.y }}
        >
          <CtxItem
            onClick={() => {
              openTab(ctxMenu.name, "content");
              setCtxMenu(null);
            }}
          >
            View Data
          </CtxItem>
          <CtxItem
            onClick={() => {
              openTab(ctxMenu.name, "structure");
              setCtxMenu(null);
            }}
          >
            View Structure
          </CtxItem>
          <div className="h-px bg-line-soft my-1" />
          <CtxItem
            onClick={() => {
              setRenaming(ctxMenu.name);
              setRenameValue(ctxMenu.name);
              setCtxMenu(null);
            }}
          >
            <PencilSimple size={11} weight="bold" className="inline mr-2" />
            Rename
          </CtxItem>
          {ctxMenu.tableType === "BASE TABLE" && (
            <CtxItem
              onClick={() => {
                handleTruncateTable(ctxMenu.name);
                setCtxMenu(null);
              }}
              className="text-warn"
            >
              Truncate
            </CtxItem>
          )}
          <CtxItem
            onClick={() => {
              if (ctxMenu.tableType === "VIEW") {
                if (!connId) return;
                const confirmed = window.confirm(
                  `Drop view "${schema}"."${ctxMenu.name}"?`
                );
                if (!confirmed) { setCtxMenu(null); return; }
                executeQuery(connId, `DROP VIEW ${qi(schema)}.${qi(ctxMenu.name)}`)
                  .then(() => {
                    toast.success(`View "${ctxMenu.name}" dropped`);
                    allTabs
                      .filter((t) => t.schema === schema && t.table === ctxMenu.name)
                      .forEach((t) => removeTab(t.id));
                    refreshSidebarData();
                  })
                  .catch((e) => toast.error(String(e)));
              } else {
                handleDropTable(ctxMenu.name);
              }
              setCtxMenu(null);
            }}
            className="text-bad"
          >
            <Trash size={11} weight="bold" className="inline mr-2" />
            Drop
          </CtxItem>
        </div>
      )}
    </div>
  );
}

/* ---------- subcomponents ---------- */

function CtxItem({
  children,
  onClick,
  className,
}: {
  children: React.ReactNode;
  onClick: () => void;
  className?: string;
}) {
  return (
    <button
      onClick={onClick}
      className={`w-full text-left px-3 h-7 text-[11px] hover:bg-hover transition-colors ${className || "text-text"}`}
    >
      {children}
    </button>
  );
}

function DatabasePicker({
  databases,
  value,
  onChange,
  disabled,
}: {
  databases: string[];
  value: string;
  onChange: (v: string) => void;
  disabled?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    function onClickOutside(e: MouseEvent) {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    }
    if (open) document.addEventListener("mousedown", onClickOutside);
    return () => document.removeEventListener("mousedown", onClickOutside);
  }, [open]);

  return (
    <div ref={ref} className="relative">
      <button
        onClick={() => !disabled && setOpen((o) => !o)}
        disabled={disabled}
        className="w-full flex items-center justify-between gap-3 h-7 pl-3 pr-2.5 rounded bg-panel-2 border border-line hover:border-line-strong transition-colors disabled:opacity-50"
      >
        <div className="flex items-center gap-3 min-w-0">
          <Database size={11} weight="bold" className="text-text-3 shrink-0" />
          <span className="label-eyebrow text-text-3 shrink-0">DB</span>
          <span className="text-[12px] font-semibold text-accent truncate">
            {value}
          </span>
        </div>
        <CaretDown
          size={10}
          weight="bold"
          className={`shrink-0 text-text-3 transition-transform ${open ? "rotate-180" : ""}`}
        />
      </button>
      {open && (
        <div className="absolute z-30 left-0 right-0 mt-1 rounded border border-line bg-panel-2 shadow-[0_18px_44px_rgba(0,0,0,0.45)] overflow-hidden animate-scale-in">
          <div className="max-h-72 overflow-y-auto py-1">
            {databases.map((d) => (
              <button
                key={d}
                onClick={() => {
                  onChange(d);
                  setOpen(false);
                }}
                className={`w-full flex items-center justify-between gap-3 px-3.5 h-7 text-[12px] transition-colors ${
                  d === value
                    ? "text-accent bg-accent-soft"
                    : "text-text hover:bg-hover"
                }`}
              >
                <span className="truncate">{d}</span>
                {d === value && <Check size={11} weight="bold" className="shrink-0" />}
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

function SchemaPicker({
  schemas,
  value,
  onChange,
}: {
  schemas: string[];
  value: string;
  onChange: (v: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    function onClickOutside(e: MouseEvent) {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    }
    if (open) document.addEventListener("mousedown", onClickOutside);
    return () => document.removeEventListener("mousedown", onClickOutside);
  }, [open]);

  return (
    <div ref={ref} className="relative">
      <button
        onClick={() => setOpen((o) => !o)}
        className="w-full flex items-center justify-between gap-3 h-7 pl-3 pr-2.5 rounded bg-panel-2 border border-line hover:border-line-strong transition-colors"
      >
        <div className="flex items-center gap-3 min-w-0">
          <span className="label-eyebrow text-text-3 shrink-0">SCHEMA</span>
          <span className="text-[12px] font-semibold text-accent truncate">
            {value}
          </span>
        </div>
        <CaretDown
          size={10}
          weight="bold"
          className={`shrink-0 text-text-3 transition-transform ${open ? "rotate-180" : ""}`}
        />
      </button>
      {open && (
        <div className="absolute z-30 left-0 right-0 mt-1 rounded border border-line bg-panel-2 shadow-[0_18px_44px_rgba(0,0,0,0.45)] overflow-hidden animate-scale-in">
          <div className="max-h-72 overflow-y-auto py-1">
            {schemas.map((s) => (
              <button
                key={s}
                onClick={() => {
                  onChange(s);
                  setOpen(false);
                }}
                className={`w-full flex items-center justify-between gap-3 px-3.5 h-7 text-[12px] transition-colors ${
                  s === value
                    ? "text-accent bg-accent-soft"
                    : "text-text hover:bg-hover"
                }`}
              >
                <span className="truncate">{s}</span>
                {s === value && <Check size={11} weight="bold" className="shrink-0" />}
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

function Section({
  title,
  count,
  isOpen,
  onToggle,
  children,
  accent,
  action,
}: {
  title: string;
  count: number;
  isOpen: boolean;
  onToggle: () => void;
  children: React.ReactNode;
  accent: string;
  action?: React.ReactNode;
}) {
  return (
    <div className="mb-1.5">
      <div className="flex items-center h-6 px-4 group">
        <button
          onClick={onToggle}
          className="flex-1 flex items-center gap-2.5 label-eyebrow hover:text-text-2 transition-colors"
        >
          <CaretDown
            size={9}
            weight="bold"
            className={`transition-transform ${isOpen ? "" : "-rotate-90"} ${accent}`}
          />
          <span>{title}</span>
          <span className="ml-auto pl-3 font-normal tabular text-text-4">{count}</span>
        </button>
        {action && (
          <span className="ml-1 opacity-0 group-hover:opacity-100 transition-opacity">
            {action}
          </span>
        )}
      </div>
      {isOpen && children}
    </div>
  );
}

function Row({
  icon,
  name,
  meta,
  onClick,
  onAlt,
  onContextMenu,
}: {
  icon: React.ReactNode;
  name: string;
  meta?: string;
  onClick: () => void;
  onAlt: () => void;
  onContextMenu?: (e: React.MouseEvent) => void;
}) {
  return (
    <div
      className="group relative flex items-center gap-2.5 h-7 pl-6 pr-3 mx-2 rounded hover:bg-hover transition-colors"
      onContextMenu={onContextMenu}
    >
      <div className="shrink-0">{icon}</div>
      <button
        onClick={onClick}
        className="flex-1 min-w-0 text-left text-[12.5px] font-medium truncate text-text hover:text-accent transition-colors"
      >
        {name}
      </button>
      {meta && (
        <span className="font-mono text-[10px] text-text-4 tabular shrink-0 pl-2">
          {meta}
        </span>
      )}
      <button
        onClick={onAlt}
        className="shrink-0 opacity-0 group-hover:opacity-100 text-[9px] tracking-wider font-semibold text-text-3 hover:text-accent uppercase transition-all pl-1"
        title="Open structure"
      >
        DDL
      </button>
    </div>
  );
}

function Empty() {
  return <div className="py-2 pl-6 pr-3 mx-2 text-text-4 text-[11px] italic">— none —</div>;
}
