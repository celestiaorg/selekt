import { useState, useEffect, useRef, useCallback } from "react";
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
  Rows,
  TreeStructure,
  Copy,
  Eraser,
  ArrowsClockwise,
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
import { ContextMenu, CtxItem, CtxSeparator } from "./ContextMenu";
import { ConfirmDialog } from "./ConfirmDialog";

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
  const activeTabId = useStore((s) => s.activeTabId);

  const [search, setSearch] = useState("");
  const [refreshing, setRefreshing] = useState(false);
  const [open, setOpen] = useState<Set<string>>(new Set(["tables", "views"]));
  const [switchingDb, setSwitchingDb] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [ctxMenu, setCtxMenu] = useState<{ x: number; y: number; key: string; name: string; tableType: string; functionArgs?: string } | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [renameValue, setRenameValue] = useState("");
  const [confirm, setConfirm] = useState<{
    title: string;
    message: string;
    confirmLabel: string;
    showCascade: boolean;
    onConfirm: (cascade: boolean) => void;
    items?: string[];
  } | null>(null);

  type ObjType = "BASE TABLE" | "VIEW" | "FUNCTION";
  function selKey(type: ObjType, name: string, args?: string) {
    return type === "FUNCTION" ? `FN:${name}(${args ?? ""})` : `${type === "VIEW" ? "VIEW" : "TABLE"}:${name}`;
  }
  function parseKey(key: string): { type: ObjType; name: string; args?: string } {
    if (key.startsWith("FN:")) {
      const body = key.slice(3);
      const paren = body.indexOf("(");
      return { type: "FUNCTION", name: body.slice(0, paren), args: body.slice(paren + 1, -1) };
    }
    if (key.startsWith("VIEW:")) return { type: "VIEW", name: key.slice(5) };
    return { type: "BASE TABLE", name: key.slice(6) };
  }

  function handleSelect(e: React.MouseEvent, key: string) {
    if (e.metaKey || e.ctrlKey) {
      setSelected((prev) => {
        const next = new Set(prev);
        if (next.has(key)) next.delete(key);
        else next.add(key);
        return next;
      });
    } else {
      setSelected(new Set([key]));
    }
  }

  function handleRowContextMenu(e: React.MouseEvent, key: string, name: string, tableType: string, functionArgs?: string) {
    e.preventDefault();
    if (!selected.has(key)) {
      setSelected(new Set([key]));
    }
    setCtxMenu({ x: e.clientX, y: e.clientY, key, name, tableType, functionArgs });
  }

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape" && selected.size > 0) {
        setSelected(new Set());
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selected.size]);

  useEffect(() => {
    if (!activeTabId) return;
    const tab = allTabs.find((t) => t.id === activeTabId);
    if (!tab?.table || tab.schema !== schema) return;
    const tableInfo = tables.find((t) => t.name === tab.table);
    if (!tableInfo) return;
    const type: ObjType = tableInfo.table_type === "VIEW" ? "VIEW" : "BASE TABLE";
    const key = selKey(type, tab.table);
    setSelected((prev) => (prev.size === 1 && prev.has(key)) ? prev : new Set([key]));
  }, [activeTabId]); // eslint-disable-line react-hooks/exhaustive-deps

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

  const isSqlite = conn?.db_type === "sqlite";
  function tbl(name: string) {
    return isSqlite ? qi(name) : `${qi(schema)}.${qi(name)}`;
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

  async function handleRefresh() {
    setRefreshing(true);
    await refreshSidebarData();
    setRefreshing(false);
  }

  function handleDropTable(names: string[]) {
    if (!connId || names.length === 0) return;
    const single = names.length === 1;
    setConfirm({
      title: single ? `Drop table "${names[0]}"` : `Drop ${names.length} tables`,
      message: single
        ? `This permanently deletes "${names[0]}" and all its data. This cannot be undone.`
        : `This permanently deletes these tables and all their data. This cannot be undone.`,
      confirmLabel: single ? "Drop Table" : `Drop ${names.length} Tables`,
      showCascade: !isSqlite,
      items: single ? undefined : names,
      onConfirm: async (cascade) => {
        setConfirm(null);
        const suffix = !isSqlite && cascade ? " CASCADE" : "";
        let dropped = 0;
        for (const name of names) {
          try {
            await executeQuery(connId, `DROP TABLE ${tbl(name)}${suffix}`);
            allTabs
              .filter((t) => t.schema === schema && t.table === name)
              .forEach((t) => removeTab(t.id));
            dropped++;
          } catch (e) {
            toast.error(`${name}: ${String(e)}`);
          }
        }
        if (dropped > 0) {
          toast.success(dropped === 1 ? `Table "${names[0]}" dropped` : `${dropped} tables dropped`);
          await refreshSidebarData();
        }
        setSelected(new Set());
      },
    });
  }

  function handleTruncateTable(names: string[]) {
    if (!connId || names.length === 0) return;
    const single = names.length === 1;
    setConfirm({
      title: single ? `Truncate table "${names[0]}"` : `Truncate ${names.length} tables`,
      message: single
        ? `This deletes all rows in "${names[0]}" but keeps the table structure.`
        : `This deletes all rows in these tables but keeps their structure.`,
      confirmLabel: single ? "Truncate" : `Truncate ${names.length} Tables`,
      showCascade: !isSqlite,
      items: single ? undefined : names,
      onConfirm: async (cascade) => {
        setConfirm(null);
        let truncated = 0;
        for (const name of names) {
          try {
            const sql = isSqlite
              ? `DELETE FROM ${qi(name)}`
              : `TRUNCATE TABLE ${qi(schema)}.${qi(name)}${cascade ? " CASCADE" : ""}`;
            await executeQuery(connId, sql);
            truncated++;
          } catch (e) {
            toast.error(`${name}: ${String(e)}`);
          }
        }
        if (truncated > 0) {
          toast.success(truncated === 1 ? `Table "${names[0]}" truncated` : `${truncated} tables truncated`);
          await refreshSidebarData();
        }
        setSelected(new Set());
      },
    });
  }

  async function handleRenameTable(oldName: string, newName: string) {
    if (!connId || !newName.trim() || newName.trim() === oldName) {
      setRenaming(null);
      return;
    }
    try {
      await executeQuery(
        connId,
        `ALTER TABLE ${tbl(oldName)} RENAME TO ${qi(newName.trim())}`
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

  function handleDropFunction(fns: { name: string; args: string }[]) {
    if (!connId || fns.length === 0) return;
    const single = fns.length === 1;
    const displays = fns.map((f) => `${f.name}(${f.args})`);
    setConfirm({
      title: single ? `Drop function "${fns[0].name}"` : `Drop ${fns.length} functions`,
      message: single
        ? `This permanently removes "${displays[0]}". This cannot be undone.`
        : `This permanently removes these functions. This cannot be undone.`,
      confirmLabel: single ? "Drop Function" : `Drop ${fns.length} Functions`,
      showCascade: true,
      items: single ? undefined : displays,
      onConfirm: async (cascade) => {
        setConfirm(null);
        const suffix = cascade ? " CASCADE" : "";
        let dropped = 0;
        for (const f of fns) {
          try {
            await executeQuery(connId, `DROP FUNCTION ${tbl(f.name)}(${f.args})${suffix}`);
            dropped++;
          } catch (e) {
            toast.error(`${f.name}: ${String(e)}`);
          }
        }
        if (dropped > 0) {
          toast.success(dropped === 1 ? `Function "${displays[0]}" dropped` : `${dropped} functions dropped`);
          await refreshSidebarData();
        }
        setSelected(new Set());
      },
    });
  }

  function handleDropView(names: string[]) {
    if (!connId || names.length === 0) return;
    const single = names.length === 1;
    setConfirm({
      title: single ? `Drop view "${names[0]}"` : `Drop ${names.length} views`,
      message: single
        ? `This permanently removes "${names[0]}". This cannot be undone.`
        : `This permanently removes these views. This cannot be undone.`,
      confirmLabel: single ? "Drop View" : `Drop ${names.length} Views`,
      showCascade: !isSqlite,
      items: single ? undefined : names,
      onConfirm: async (cascade) => {
        setConfirm(null);
        const suffix = !isSqlite && cascade ? " CASCADE" : "";
        let dropped = 0;
        for (const name of names) {
          try {
            await executeQuery(connId, `DROP VIEW ${tbl(name)}${suffix}`);
            allTabs
              .filter((t) => t.schema === schema && t.table === name)
              .forEach((t) => removeTab(t.id));
            dropped++;
          } catch (e) {
            toast.error(`${name}: ${String(e)}`);
          }
        }
        if (dropped > 0) {
          toast.success(dropped === 1 ? `View "${names[0]}" dropped` : `${dropped} views dropped`);
          await refreshSidebarData();
        }
        setSelected(new Set());
      },
    });
  }

  const closeCtx = useCallback(() => setCtxMenu(null), []);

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
        {conn?.db_type !== "sqlite" && databases.length > 1 && (
          <DatabasePicker
            databases={databases}
            value={conn?.database ?? ""}
            onChange={handleSwitchDatabase}
            disabled={switchingDb}
          />
        )}
        {conn?.db_type !== "sqlite" && (
          <SchemaPicker
            schemas={schemas.filter((s) => !s.is_system).map((s) => s.name)}
            value={schema}
            onChange={setSchema}
          />
        )}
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
              {ft.map((t) => {
                const key = selKey("BASE TABLE", t.name);
                return renaming === t.name ? (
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
                    selected={selected.has(key)}
                    meta={
                      t.row_count_estimate != null && t.row_count_estimate >= 0
                        ? t.row_count_estimate > 999
                          ? `${(t.row_count_estimate / 1000).toFixed(1)}k`
                          : String(t.row_count_estimate)
                        : undefined
                    }
                    onClick={(e) => {
                      handleSelect(e, key);
                      if (!e.metaKey && !e.ctrlKey) openTab(t.name, "content");
                    }}
                    onAlt={() => openTab(t.name, "structure")}
                    onContextMenu={(e) => handleRowContextMenu(e, key, t.name, "BASE TABLE")}
                  />
                );
              })}
              {ft.length === 0 && <Empty />}
            </Section>

            <Section
              title="Views"
              count={fv.length}
              isOpen={open.has("views")}
              onToggle={() => toggle("views")}
              accent="text-type-bool"
            >
              {fv.map((v) => {
                const key = selKey("VIEW", v.name);
                return (
                  <Row
                    key={v.name}
                    icon={<Eye size={13} weight="duotone" className="text-type-bool" />}
                    name={v.name}
                    selected={selected.has(key)}
                    onClick={(e) => {
                      handleSelect(e, key);
                      if (!e.metaKey && !e.ctrlKey) openTab(v.name, "content");
                    }}
                    onAlt={() => openTab(v.name, "structure")}
                    onContextMenu={(e) => handleRowContextMenu(e, key, v.name, "VIEW")}
                  />
                );
              })}
              {fv.length === 0 && <Empty />}
            </Section>

            {conn?.db_type !== "sqlite" && (
              <Section
                title="Functions"
                count={ff.length}
                isOpen={open.has("functions")}
                onToggle={() => toggle("functions")}
                accent="text-ok"
              >
                {ff.map((f) => {
                  const key = selKey("FUNCTION", f.name, f.arguments);
                  const isSel = selected.has(key);
                  return (
                    <div
                      key={f.name + f.arguments}
                      className={`group relative flex items-center gap-2.5 h-7 pl-6 pr-3 mx-2 rounded transition-colors cursor-default ${
                        isSel ? "bg-accent-soft" : "hover:bg-hover"
                      }`}
                      title={`${f.name}(${f.arguments}) → ${f.return_type}`}
                      onClick={(e) => handleSelect(e, key)}
                      onContextMenu={(e) => handleRowContextMenu(e, key, f.name, "FUNCTION", f.arguments)}
                    >
                      <FnIcon size={13} weight="duotone" className="text-ok shrink-0" />
                      <span className={`text-[12.5px] font-medium truncate ${isSel ? "text-accent" : "text-text"}`}>{f.name}</span>
                    </div>
                  );
                })}
                {ff.length === 0 && <Empty />}
              </Section>
            )}
          </div>
        )}
      </div>

      <div className="shrink-0 flex justify-end px-3 py-2 border-t border-line-soft">
        <button
          onClick={handleRefresh}
          disabled={refreshing}
          type="button"
          className="flex items-center gap-1.5 h-6 px-2 rounded text-[10px] tracking-wider uppercase font-semibold text-text-4 hover:text-accent hover:bg-accent-soft transition-colors disabled:opacity-50"
          title="Refresh schema"
        >
          <ArrowsClockwise size={11} weight="bold" className={refreshing ? "animate-spin" : ""} />
          Refresh
        </button>
      </div>

      {ctxMenu && (() => {
        const sel = Array.from(selected);
        const multi = sel.length > 1;
        const parsed = sel.map(parseKey);
        const selTables = parsed.filter((p) => p.type === "BASE TABLE").map((p) => p.name);
        const selViews = parsed.filter((p) => p.type === "VIEW").map((p) => p.name);
        const selFns = parsed.filter((p) => p.type === "FUNCTION").map((p) => ({ name: p.name, args: p.args ?? "" }));

        if (multi) {
          return (
            <ContextMenu x={ctxMenu.x} y={ctxMenu.y} onClose={closeCtx}>
              {selTables.length > 0 && (
                <CtxItem
                  icon={<Eraser size={14} />}
                  danger
                  onClick={() => { setCtxMenu(null); handleTruncateTable(selTables); }}
                >
                  Truncate {selTables.length} {selTables.length === 1 ? "Table" : "Tables"}
                </CtxItem>
              )}
              {selTables.length > 0 && (
                <CtxItem
                  icon={<Trash size={14} />}
                  danger
                  onClick={() => { setCtxMenu(null); handleDropTable(selTables); }}
                >
                  Drop {selTables.length} {selTables.length === 1 ? "Table" : "Tables"}
                </CtxItem>
              )}
              {selViews.length > 0 && (
                <>
                  {selTables.length > 0 && <CtxSeparator />}
                  <CtxItem
                    icon={<Trash size={14} />}
                    danger
                    onClick={() => { setCtxMenu(null); handleDropView(selViews); }}
                  >
                    Drop {selViews.length} {selViews.length === 1 ? "View" : "Views"}
                  </CtxItem>
                </>
              )}
              {selFns.length > 0 && (
                <>
                  {(selTables.length > 0 || selViews.length > 0) && <CtxSeparator />}
                  <CtxItem
                    icon={<Trash size={14} />}
                    danger
                    onClick={() => { setCtxMenu(null); handleDropFunction(selFns); }}
                  >
                    Drop {selFns.length} {selFns.length === 1 ? "Function" : "Functions"}
                  </CtxItem>
                </>
              )}
            </ContextMenu>
          );
        }

        if (ctxMenu.tableType === "FUNCTION") {
          return (
            <ContextMenu x={ctxMenu.x} y={ctxMenu.y} onClose={closeCtx}>
              <CtxItem
                icon={<Copy size={14} />}
                onClick={() => {
                  const sig = `${ctxMenu.name}(${ctxMenu.functionArgs ?? ""})`;
                  navigator.clipboard.writeText(sig);
                  toast.success("Copied to clipboard");
                  setCtxMenu(null);
                }}
              >
                Copy Signature
              </CtxItem>
              <CtxSeparator />
              <CtxItem
                icon={<Trash size={14} />}
                danger
                onClick={() => {
                  setCtxMenu(null);
                  handleDropFunction([{ name: ctxMenu.name, args: ctxMenu.functionArgs ?? "" }]);
                }}
              >
                Drop Function
              </CtxItem>
            </ContextMenu>
          );
        }

        return (
          <ContextMenu x={ctxMenu.x} y={ctxMenu.y} onClose={closeCtx}>
            <CtxItem
              icon={<Rows size={14} />}
              onClick={() => {
                openTab(ctxMenu.name, "content");
                setCtxMenu(null);
              }}
            >
              View Data
            </CtxItem>
            <CtxItem
              icon={<TreeStructure size={14} />}
              onClick={() => {
                openTab(ctxMenu.name, "structure");
                setCtxMenu(null);
              }}
            >
              View Structure
            </CtxItem>
            <CtxSeparator />
            <CtxItem
              icon={<PencilSimple size={14} />}
              onClick={() => {
                setRenaming(ctxMenu.name);
                setRenameValue(ctxMenu.name);
                setCtxMenu(null);
              }}
            >
              Rename
            </CtxItem>
            {ctxMenu.tableType === "BASE TABLE" && (
              <CtxItem
                icon={<Eraser size={14} />}
                danger
                onClick={() => {
                  setCtxMenu(null);
                  handleTruncateTable([ctxMenu.name]);
                }}
              >
                Truncate
              </CtxItem>
            )}
            <CtxItem
              icon={<Trash size={14} />}
              danger
              onClick={() => {
                const name = ctxMenu.name;
                const type = ctxMenu.tableType;
                setCtxMenu(null);
                if (type === "VIEW") {
                  handleDropView([name]);
                } else {
                  handleDropTable([name]);
                }
              }}
            >
              Drop {ctxMenu.tableType === "VIEW" ? "View" : "Table"}
            </CtxItem>
          </ContextMenu>
        );
      })()}

      {confirm && (
        <ConfirmDialog
          title={confirm.title}
          message={confirm.message}
          confirmLabel={confirm.confirmLabel}
          showCascade={confirm.showCascade}
          items={confirm.items}
          onConfirm={confirm.onConfirm}
          onCancel={() => setConfirm(null)}
        />
      )}
    </div>
  );
}

/* ---------- subcomponents ---------- */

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
  selected,
  onClick,
  onAlt,
  onContextMenu,
}: {
  icon: React.ReactNode;
  name: string;
  meta?: string;
  selected?: boolean;
  onClick: (e: React.MouseEvent) => void;
  onAlt: () => void;
  onContextMenu?: (e: React.MouseEvent) => void;
}) {
  return (
    <div
      className={`group relative flex items-center gap-2.5 h-7 pl-6 pr-3 mx-2 rounded transition-colors ${
        selected ? "bg-accent-soft" : "hover:bg-hover"
      }`}
      onContextMenu={onContextMenu}
    >
      <div className="shrink-0">{icon}</div>
      <button
        onClick={onClick}
        className={`flex-1 min-w-0 text-left text-[12.5px] font-medium truncate transition-colors ${
          selected ? "text-accent" : "text-text hover:text-accent"
        }`}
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
