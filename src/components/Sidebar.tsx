import { useState, useEffect, useRef, useCallback } from "react";
import { createPortal } from "react-dom";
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
  Lightning,
  Hash,
  ListBullets,
  PuzzlePiece,
  UserCircle,
  DownloadSimple,
  UploadSimple,
  X,
  Stack,
  PushPin,
  PushPinSlash,
  Graph,
  GitDiff,
  Notebook,
  Sparkle,
} from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import {
  getTables,
  getFunctions,
  getTriggers,
  getSequences,
  getEnums,
  getExtensions,
  getRoles,
  getCompletionSchema,
  switchDatabase,
  getSchemas,
  getDatabases,
  getSchemaContext,
  executeQuery,
  getAppSetting,
  setAppSetting,
} from "@/lib/commands";
import type { TableInfo } from "@/lib/types";
import { toast } from "sonner";
import { ContextMenu, CtxItem, CtxSeparator } from "./ContextMenu";
import { ConfirmDialog } from "./ConfirmDialog";
import { ImportDialog } from "./ImportDialog";
import { ExportDialog } from "./ExportDialog";
import { aiActions, promptText } from "@/lib/ai-actions";
import { loadWorkspace, saveWorkspace, workspaceTabs } from "@/lib/workspace";

export function Sidebar({ onCreateTable }: { onCreateTable?: () => void }) {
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
  const triggers = useStore((s) => s.triggers);
  const setTriggers = useStore((s) => s.setTriggers);
  const sequences = useStore((s) => s.sequences);
  const setSequences = useStore((s) => s.setSequences);
  const enums = useStore((s) => s.enums);
  const setEnums = useStore((s) => s.setEnums);
  const extensions = useStore((s) => s.extensions);
  const setExtensions = useStore((s) => s.setExtensions);
  const loading = useStore((s) => s.sidebarLoading);
  const setLoading = useStore((s) => s.setSidebarLoading);
  const [roles, setRoles] = useState<import("@/lib/types").RoleInfo[]>([]);
  const setCompletionSchema = useStore((s) => s.setCompletionSchema);
  const setSchemaContext = useStore((s) => s.setSchemaContext);
  const addTab = useStore((s) => s.addTab);
  const removeTab = useStore((s) => s.removeTab);
  const allTabs = useStore((s) => s.tabs);
  const activeTabId = useStore((s) => s.activeTabId);

  const [search, setSearch] = useState("");
  const [refreshing, setRefreshing] = useState(false);
  const [open, setOpen] = useState<Set<string>>(new Set(["pinned", "tables", "views", "matviews"]));
  const [switchingDb, setSwitchingDb] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [ctxMenu, setCtxMenu] = useState<{
    x: number;
    y: number;
    key: string;
    name: string;
    tableType: string;
    functionArgs?: string;
  } | null>(null);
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
  const [importTarget, setImportTarget] = useState<string | null>(null);
  const [exportTarget, setExportTarget] = useState<string | null>(null);
  const [duplicateTarget, setDuplicateTarget] = useState<string | null>(null);
  const [openParts, setOpenParts] = useState<Set<string>>(new Set());
  const [pins, setPins] = useState<[string, string][]>([]);

  type ObjType = "BASE TABLE" | "VIEW" | "MATERIALIZED VIEW" | "FUNCTION";
  function objType(tableType: string): ObjType {
    return tableType === "VIEW" || tableType === "MATERIALIZED VIEW" ? tableType : "BASE TABLE";
  }
  function selKey(type: ObjType, name: string, args?: string) {
    if (type === "FUNCTION") return `FN:${name}(${args ?? ""})`;
    return `${type === "VIEW" ? "VIEW" : type === "MATERIALIZED VIEW" ? "MATVIEW" : "TABLE"}:${name}`;
  }
  function parseKey(key: string): { type: ObjType; name: string; args?: string } {
    if (key.startsWith("FN:")) {
      const body = key.slice(3);
      const paren = body.indexOf("(");
      return { type: "FUNCTION", name: body.slice(0, paren), args: body.slice(paren + 1, -1) };
    }
    if (key.startsWith("VIEW:")) return { type: "VIEW", name: key.slice(5) };
    if (key.startsWith("MATVIEW:")) return { type: "MATERIALIZED VIEW", name: key.slice(8) };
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

  function handleRowContextMenu(
    e: React.MouseEvent,
    key: string,
    name: string,
    tableType: string,
    functionArgs?: string,
  ) {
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
    if (!tab) return;

    if (tab.type === "object_detail" && tab.objectKind && tab.objectName && tab.schema === schema) {
      const kindToPrefix: Record<string, string> = {
        function: "FN:",
        trigger: "TRIGGER:",
        sequence: "SEQ:",
        enum: "ENUM:",
        extension: "EXT:",
        role: "ROLE:",
      };
      const prefix = kindToPrefix[tab.objectKind];
      if (prefix) {
        const key = `${prefix}${tab.objectName}`;
        setSelected((prev) => (prev.size === 1 && prev.has(key) ? prev : new Set([key])));
      }
      return;
    }

    if (!tab.table || tab.schema !== schema) return;
    const tableInfo = tables.find((t) => t.name === tab.table);
    if (!tableInfo) return;
    const key = selKey(objType(tableInfo.table_type), tab.table);
    setSelected((prev) => (prev.size === 1 && prev.has(key) ? prev : new Set([key])));
  }, [activeTabId]); // eslint-disable-line react-hooks/exhaustive-deps

  async function handleSwitchDatabase(dbName: string) {
    if (!conn || dbName === conn.database) return;
    setSwitchingDb(true);
    setLoading(true);
    try {
      saveWorkspace(useStore.getState());
      await switchDatabase(conn.id, dbName);
      const [saved, newSchemas] = await Promise.all([loadWorkspace(conn.id, dbName), getSchemas(conn.id)]);
      const defaultSchema = newSchemas.some((s) => s.name === saved?.selectedSchema)
        ? saved!.selectedSchema
        : newSchemas.find((s) => s.name === "public")
          ? "public"
          : newSchemas.filter((s) => !s.is_system)[0]?.name || newSchemas[0]?.name || "public";
      useStore.setState({
        ...workspaceTabs(saved),
        queryResult: null,
        queryError: null,
        schemas: newSchemas,
        selectedSchema: defaultSchema,
      });
      updateActiveConnectionDatabase(dbName);

      getDatabases(conn.id)
        .then(setDatabases)
        .catch(() => {});

      const [t, f, cs] = await Promise.all([
        getTables(conn.id, defaultSchema),
        getFunctions(conn.id, defaultSchema),
        getCompletionSchema(conn.id, defaultSchema),
      ]);
      setTables(t);
      setFunctions(f);
      setCompletionSchema(cs);

      getSchemaContext(conn.id)
        .then(setSchemaContext)
        .catch(() => {});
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

  async function handleCreateDatabase() {
    const name = await promptText("New database", "database name", "", "Create");
    if (!connId || !name) return;
    try {
      await executeQuery(connId, `CREATE DATABASE ${qi(name)}`);
      setDatabases(await getDatabases(connId));
      await handleSwitchDatabase(name);
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function handleCreateSchema() {
    const name = await promptText("New schema", "schema name", "", "Create");
    if (!connId || !name) return;
    try {
      await executeQuery(connId, `CREATE SCHEMA ${qi(name)}`);
      setSchemas(await getSchemas(connId));
      setSchema(name);
      toast.success(`Schema "${name}" created`);
    } catch (e) {
      toast.error(String(e));
    }
  }

  const isSqlite = conn?.db_type === "sqlite";
  function tbl(name: string) {
    return isSqlite ? qi(name) : `${qi(schema)}.${qi(name)}`;
  }

  async function refreshSidebarData() {
    if (!connId) return;
    try {
      const [t, f, cs, tr, seq, en, ext] = await Promise.all([
        getTables(connId, schema),
        getFunctions(connId, schema),
        getCompletionSchema(connId, schema),
        getTriggers(connId, schema),
        getSequences(connId, schema),
        getEnums(connId, schema),
        getExtensions(connId),
      ]);
      setTables(t);
      setFunctions(f);
      setCompletionSchema(cs);
      setTriggers(tr);
      setSequences(seq);
      setEnums(en);
      setExtensions(ext);
      getRoles(connId)
        .then(setRoles)
        .catch(() => {});
      getSchemaContext(connId)
        .then(setSchemaContext)
        .catch(() => {});
    } catch {
      /* best effort */
    }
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
            allTabs.filter((t) => t.schema === schema && t.table === name).forEach((t) => removeTab(t.id));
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
      await executeQuery(connId, `ALTER TABLE ${tbl(oldName)} RENAME TO ${qi(newName.trim())}`);
      toast.success(`Table renamed to "${newName.trim()}"`);
      allTabs.filter((t) => t.schema === schema && t.table === oldName).forEach((t) => removeTab(t.id));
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

  function handleDropView(names: string[], materialized = false) {
    if (!connId || names.length === 0) return;
    const single = names.length === 1;
    const noun = materialized ? "materialized view" : "view";
    const Noun = materialized ? "Materialized View" : "View";
    setConfirm({
      title: single ? `Drop ${noun} "${names[0]}"` : `Drop ${names.length} ${noun}s`,
      message: single
        ? `This permanently removes "${names[0]}". This cannot be undone.`
        : `This permanently removes these ${noun}s. This cannot be undone.`,
      confirmLabel: single ? `Drop ${Noun}` : `Drop ${names.length} ${Noun}s`,
      showCascade: !isSqlite,
      items: single ? undefined : names,
      onConfirm: async (cascade) => {
        setConfirm(null);
        const suffix = !isSqlite && cascade ? " CASCADE" : "";
        let dropped = 0;
        for (const name of names) {
          try {
            await executeQuery(connId, `DROP ${materialized ? "MATERIALIZED VIEW" : "VIEW"} ${tbl(name)}${suffix}`);
            allTabs.filter((t) => t.schema === schema && t.table === name).forEach((t) => removeTab(t.id));
            dropped++;
          } catch (e) {
            toast.error(`${name}: ${String(e)}`);
          }
        }
        if (dropped > 0) {
          toast.success(dropped === 1 ? `${Noun} "${names[0]}" dropped` : `${dropped} ${noun}s dropped`);
          await refreshSidebarData();
        }
        setSelected(new Set());
      },
    });
  }

  function handleRefreshMatview(name: string) {
    if (!connId) return;
    toast.promise(executeQuery(connId, `REFRESH MATERIALIZED VIEW ${tbl(name)}`).then(refreshSidebarData), {
      loading: `Refreshing "${name}"…`,
      success: `Materialized view "${name}" refreshed`,
      error: (e) => String(e),
    });
  }

  useEffect(() => {
    setPins([]);
    if (!connId) return;
    let cancelled = false;
    getAppSetting(`pinned_tables:${connId}`)
      .then((raw) => {
        if (!cancelled && raw)
          try {
            setPins(JSON.parse(raw));
          } catch {
            /* ignore corrupt setting */
          }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [connId]);

  const isPinned = (name: string) => pins.some(([s, n]) => s === schema && n === name);

  function togglePin(name: string) {
    if (!connId) return;
    const next: [string, string][] = isPinned(name)
      ? pins.filter(([s, n]) => !(s === schema && n === name))
      : [...pins, [schema, name]];
    setPins(next);
    setAppSetting(`pinned_tables:${connId}`, JSON.stringify(next)).catch((e) => toast.error(String(e)));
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
      getTriggers(connId, schema),
      getSequences(connId, schema),
      getEnums(connId, schema),
      getExtensions(connId),
    ])
      .then(([t, f, cs, tr, seq, en, ext]) => {
        if (cancelled) return;
        setTables(t);
        setFunctions(f);
        setCompletionSchema(cs);
        setTriggers(tr);
        setSequences(seq);
        setEnums(en);
        setExtensions(ext);
        getRoles(connId!)
          .then(setRoles)
          .catch(() => {});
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
  const matchQ = (t: TableInfo) => !q || t.name.toLowerCase().includes(q);
  const ft = tables.filter((t) => t.table_type === "BASE TABLE" && matchQ(t));
  const fv = tables.filter((t) => t.table_type === "VIEW" && matchQ(t));
  const fmv = tables.filter((t) => t.table_type === "MATERIALIZED VIEW" && matchQ(t));
  const fpin = isSqlite ? [] : tables.filter((t) => isPinned(t.name) && matchQ(t));
  const ftNames = new Set(ft.map((t) => t.name));
  const partitions = new Map<string, TableInfo[]>();
  for (const t of ft) {
    if (t.parent_table && ftNames.has(t.parent_table)) {
      partitions.set(t.parent_table, [...(partitions.get(t.parent_table) ?? []), t]);
    }
  }
  const rootTables = ft.filter((t) => !t.parent_table || !ftNames.has(t.parent_table));
  const ff = q ? functions.filter((f) => f.name.toLowerCase().includes(q)) : functions;
  const ftr = q ? triggers.filter((t) => t.name.toLowerCase().includes(q)) : triggers;
  const fseq = q ? sequences.filter((s) => s.name.toLowerCase().includes(q)) : sequences;
  const fen = q ? enums.filter((e) => e.name.toLowerCase().includes(q)) : enums;
  const fro = q ? roles.filter((r) => r.name.toLowerCase().includes(q)) : roles;

  function renderObj(t: TableInfo, depth = 0, tree = true): React.ReactNode {
    const type = objType(t.table_type);
    const key = selKey(type, t.name);
    const icon =
      type === "VIEW" ? (
        <Eye size={13} weight="duotone" className="text-type-bool" />
      ) : type === "MATERIALIZED VIEW" ? (
        <Stack size={13} weight="duotone" className="text-type-number" />
      ) : (
        <Table size={13} weight="duotone" className="text-info" />
      );
    if (tree && renaming === t.name) {
      return (
        <div key={t.name} className="flex items-center gap-2 h-7 pr-3 mx-2" style={{ paddingLeft: 24 + depth * 14 }}>
          <span className="shrink-0">{icon}</span>
          <input
            autoFocus
            value={renameValue}
            onChange={(e) => setRenameValue(e.target.value)}
            onBlur={() => handleRenameTable(t.name, renameValue)}
            onKeyDown={(e) => {
              if (e.key === "Enter") handleRenameTable(t.name, renameValue);
              if (e.key === "Escape") setRenaming(null);
            }}
            className="flex-1 min-w-0 font-mono text-body bg-inset border border-accent/50 rounded px-1.5 h-5.5 text-text focus:border-accent transition-colors"
          />
        </div>
      );
    }
    const kids = tree ? partitions.get(t.name) : undefined;
    const expanded = openParts.has(t.name);
    const est = t.row_count_estimate;
    return (
      <div key={t.name}>
        <Row
          icon={icon}
          name={t.name}
          depth={depth}
          selected={selected.has(key)}
          meta={
            type !== "VIEW" && est != null && est >= 0
              ? est > 999
                ? `${(est / 1000).toFixed(1)}k`
                : String(est)
              : undefined
          }
          expanded={kids ? expanded : undefined}
          onToggleExpand={
            kids
              ? () =>
                  setOpenParts((p) => {
                    const n = new Set(p);
                    if (n.has(t.name)) n.delete(t.name);
                    else n.add(t.name);
                    return n;
                  })
              : undefined
          }
          onClick={(e) => {
            handleSelect(e, key);
            if (!e.metaKey && !e.ctrlKey) openTab(t.name, "content");
          }}
          onAlt={() => openTab(t.name, "structure")}
          onContextMenu={(e) => handleRowContextMenu(e, key, t.name, type)}
        />
        {kids && expanded && kids.map((c) => renderObj(c, depth + 1))}
      </div>
    );
  }

  return (
    <div className="h-full flex flex-col bg-panel border-r border-line-soft">
      {/* Header strip — database + schema picker + filter */}
      <div className="px-4 pt-3.5 pb-3 space-y-2.5">
        {conn?.db_type !== "sqlite" && (
          <DatabasePicker
            databases={databases}
            value={conn?.database ?? ""}
            onChange={handleSwitchDatabase}
            onCreate={handleCreateDatabase}
            disabled={switchingDb}
          />
        )}
        {conn?.db_type !== "sqlite" && (
          <SchemaPicker
            schemas={schemas.filter((s) => !s.is_system).map((s) => s.name)}
            value={schema}
            onChange={setSchema}
            onCreate={handleCreateSchema}
          />
        )}
        <div className="relative">
          <MagnifyingGlass size={12} className="absolute left-3 top-1/2 -translate-y-1/2 text-text-4" />
          <input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="filter…"
            className="w-full h-7 pl-8 pr-3 rounded bg-inset border border-line-soft font-mono text-body text-text placeholder:text-text-4 focus:border-line-strong transition-colors"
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
            {fpin.length > 0 && (
              <Section
                title="Pinned"
                count={fpin.length}
                isOpen={open.has("pinned")}
                onToggle={() => toggle("pinned")}
                accent="text-accent"
              >
                {fpin.map((t) => renderObj(t, 0, false))}
              </Section>
            )}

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
              {rootTables.map((t) => renderObj(t))}
              {ft.length === 0 && <Empty />}
            </Section>

            <Section
              title="Views"
              count={fv.length}
              isOpen={open.has("views")}
              onToggle={() => toggle("views")}
              accent="text-type-bool"
            >
              {fv.map((v) => renderObj(v))}
              {fv.length === 0 && <Empty />}
            </Section>

            {!isSqlite && (
              <Section
                title="Materialized Views"
                count={fmv.length}
                isOpen={open.has("matviews")}
                onToggle={() => toggle("matviews")}
                accent="text-type-number"
              >
                {fmv.map((v) => renderObj(v))}
                {fmv.length === 0 && <Empty />}
              </Section>
            )}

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
                      onClick={(e) => {
                        handleSelect(e, key);
                        if (!e.metaKey && !e.ctrlKey) {
                          addTab({
                            id: `fn-${schema}-${f.name}`,
                            type: "object_detail",
                            title: f.name,
                            schema,
                            objectKind: "function",
                            objectName: f.name,
                          });
                        }
                      }}
                      onContextMenu={(e) => handleRowContextMenu(e, key, f.name, "FUNCTION", f.arguments)}
                    >
                      <FnIcon size={13} weight="duotone" className="text-ok shrink-0" />
                      <span className={`text-body font-medium truncate ${isSel ? "text-accent" : "text-text"}`}>
                        {f.name}
                      </span>
                    </div>
                  );
                })}
                {ff.length === 0 && <Empty />}
              </Section>
            )}

            {ftr.length > 0 && (
              <Section
                title="Triggers"
                count={ftr.length}
                isOpen={open.has("triggers")}
                onToggle={() => toggle("triggers")}
                accent="text-warning"
              >
                {ftr.map((t) => {
                  const key = `TRIGGER:${t.name}`;
                  const isSel = selected.has(key);
                  return (
                    <div
                      key={t.name + t.table_name}
                      className={`group relative flex items-center gap-2.5 h-7 pl-6 pr-3 mx-2 rounded transition-colors cursor-pointer ${
                        isSel ? "bg-accent-soft" : "hover:bg-hover"
                      }`}
                      title={`${t.timing} ${t.event} ON ${t.table_name}`}
                      onClick={() => {
                        setSelected(new Set([key]));
                        addTab({
                          id: `trigger-${schema}-${t.name}`,
                          type: "object_detail",
                          title: t.name,
                          schema,
                          objectKind: "trigger",
                          objectName: t.name,
                        });
                      }}
                    >
                      <Lightning size={13} weight="duotone" className="text-warning shrink-0" />
                      <span className={`text-body font-medium truncate ${isSel ? "text-accent" : "text-text"}`}>
                        {t.name}
                      </span>
                      <span className="ml-auto font-mono text-tiny text-text-4 truncate max-w-[80px]">
                        {t.table_name}
                      </span>
                    </div>
                  );
                })}
              </Section>
            )}

            {fseq.length > 0 && conn?.db_type !== "sqlite" && (
              <Section
                title="Sequences"
                count={fseq.length}
                isOpen={open.has("sequences")}
                onToggle={() => toggle("sequences")}
                accent="text-type-number"
              >
                {fseq.map((s) => {
                  const key = `SEQ:${s.name}`;
                  const isSel = selected.has(key);
                  return (
                    <div
                      key={s.name}
                      className={`group relative flex items-center gap-2.5 h-7 pl-6 pr-3 mx-2 rounded transition-colors cursor-pointer ${
                        isSel ? "bg-accent-soft" : "hover:bg-hover"
                      }`}
                      title={`${s.data_type} | current: ${s.current_value ?? "?"} | increment: ${s.increment ?? "1"}`}
                      onClick={() => {
                        setSelected(new Set([key]));
                        addTab({
                          id: `seq-${schema}-${s.name}`,
                          type: "object_detail",
                          title: s.name,
                          schema,
                          objectKind: "sequence",
                          objectName: s.name,
                        });
                      }}
                    >
                      <Hash size={13} weight="duotone" className="text-type-number shrink-0" />
                      <span className={`text-body font-medium truncate ${isSel ? "text-accent" : "text-text"}`}>
                        {s.name}
                      </span>
                      {s.current_value && (
                        <span className="ml-auto font-mono text-tiny text-text-4 tabular shrink-0">
                          {s.current_value}
                        </span>
                      )}
                    </div>
                  );
                })}
              </Section>
            )}

            {fen.length > 0 && conn?.db_type !== "sqlite" && (
              <Section
                title="Enums"
                count={fen.length}
                isOpen={open.has("enums")}
                onToggle={() => toggle("enums")}
                accent="text-type-string"
              >
                {fen.map((e) => {
                  const key = `ENUM:${e.name}`;
                  const isSel = selected.has(key);
                  return (
                    <div
                      key={e.name}
                      className={`group relative flex items-center gap-2.5 h-7 pl-6 pr-3 mx-2 rounded transition-colors cursor-pointer ${
                        isSel ? "bg-accent-soft" : "hover:bg-hover"
                      }`}
                      title={e.values.join(", ")}
                      onClick={() => {
                        setSelected(new Set([key]));
                        addTab({
                          id: `enum-${schema}-${e.name}`,
                          type: "object_detail",
                          title: e.name,
                          schema,
                          objectKind: "enum",
                          objectName: e.name,
                        });
                      }}
                    >
                      <ListBullets size={13} weight="duotone" className="text-type-string shrink-0" />
                      <span className={`text-body font-medium truncate ${isSel ? "text-accent" : "text-text"}`}>
                        {e.name}
                      </span>
                      <span className="ml-auto font-mono text-tiny text-text-4 shrink-0">{e.values.length}</span>
                    </div>
                  );
                })}
              </Section>
            )}

            {extensions.length > 0 && conn?.db_type !== "sqlite" && (
              <Section
                title="Extensions"
                count={extensions.length}
                isOpen={open.has("extensions")}
                onToggle={() => toggle("extensions")}
                accent="text-accent"
              >
                {extensions.map((ext) => {
                  const key = `EXT:${ext.name}`;
                  const isSel = selected.has(key);
                  return (
                    <div
                      key={ext.name}
                      className={`group relative flex items-center gap-2.5 h-7 pl-6 pr-3 mx-2 rounded transition-colors cursor-pointer ${
                        isSel ? "bg-accent-soft" : "hover:bg-hover"
                      }`}
                      title={ext.description || ext.name}
                      onClick={() => {
                        setSelected(new Set([key]));
                        addTab({
                          id: `ext-${ext.name}`,
                          type: "object_detail",
                          title: ext.name,
                          schema,
                          objectKind: "extension",
                          objectName: ext.name,
                        });
                      }}
                    >
                      <PuzzlePiece size={13} weight="duotone" className="text-accent shrink-0" />
                      <span className={`text-body font-medium truncate ${isSel ? "text-accent" : "text-text"}`}>
                        {ext.name}
                      </span>
                      <span className="ml-auto font-mono text-tiny text-text-4 shrink-0">v{ext.version}</span>
                    </div>
                  );
                })}
              </Section>
            )}

            {fro.length > 0 && conn?.db_type !== "sqlite" && (
              <Section
                title="Roles"
                count={fro.length}
                isOpen={open.has("roles")}
                onToggle={() => toggle("roles")}
                accent="text-info"
              >
                {fro.map((r) => {
                  const key = `ROLE:${r.name}`;
                  const isSel = selected.has(key);
                  return (
                    <div
                      key={r.name}
                      className={`group relative flex items-center gap-2.5 h-7 pl-6 pr-3 mx-2 rounded transition-colors cursor-pointer ${
                        isSel ? "bg-accent-soft" : "hover:bg-hover"
                      }`}
                      title={`${r.can_login ? "LOGIN" : "NOLOGIN"}${r.is_superuser ? " SUPERUSER" : ""}`}
                      onClick={() => {
                        setSelected(new Set([key]));
                        addTab({
                          id: `role-${r.name}`,
                          type: "object_detail",
                          title: r.name,
                          schema,
                          objectKind: "role",
                          objectName: r.name,
                        });
                      }}
                    >
                      <UserCircle
                        size={13}
                        weight="duotone"
                        className={`shrink-0 ${r.is_superuser ? "text-warning" : r.can_login ? "text-info" : "text-text-4"}`}
                      />
                      <span className={`text-body font-medium truncate ${isSel ? "text-accent" : "text-text"}`}>
                        {r.name}
                      </span>
                      <div className="ml-auto flex items-center gap-1">
                        {r.is_superuser && (
                          <span className="text-tiny tracking-wider uppercase text-warning bg-warning/10 px-1.5 py-px rounded font-semibold">
                            su
                          </span>
                        )}
                        {r.can_login && !r.is_superuser && (
                          <span className="text-tiny tracking-wider uppercase text-info bg-info/10 px-1.5 py-px rounded font-semibold">
                            login
                          </span>
                        )}
                      </div>
                    </div>
                  );
                })}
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
          className="flex items-center gap-1.5 h-6 px-2 rounded text-tiny tracking-wider uppercase font-semibold text-text-4 hover:text-accent hover:bg-accent-soft transition-colors disabled:opacity-50"
          title="Refresh schema"
        >
          <ArrowsClockwise size={11} weight="bold" className={refreshing ? "animate-spin" : ""} />
          Refresh
        </button>
      </div>

      {ctxMenu &&
        (() => {
          const sel = Array.from(selected);
          const multi = sel.length > 1;
          const parsed = sel.map(parseKey);
          const selTables = parsed.filter((p) => p.type === "BASE TABLE").map((p) => p.name);
          const selViews = parsed.filter((p) => p.type === "VIEW").map((p) => p.name);
          const selMatviews = parsed.filter((p) => p.type === "MATERIALIZED VIEW").map((p) => p.name);
          const selFns = parsed.filter((p) => p.type === "FUNCTION").map((p) => ({ name: p.name, args: p.args ?? "" }));

          if (multi) {
            return (
              <ContextMenu x={ctxMenu.x} y={ctxMenu.y} onClose={closeCtx}>
                {selTables.length > 0 && (
                  <CtxItem
                    icon={<Eraser size={14} />}
                    danger
                    onClick={() => {
                      setCtxMenu(null);
                      handleTruncateTable(selTables);
                    }}
                  >
                    Truncate {selTables.length} {selTables.length === 1 ? "Table" : "Tables"}
                  </CtxItem>
                )}
                {selTables.length > 0 && (
                  <CtxItem
                    icon={<Trash size={14} />}
                    danger
                    onClick={() => {
                      setCtxMenu(null);
                      handleDropTable(selTables);
                    }}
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
                      onClick={() => {
                        setCtxMenu(null);
                        handleDropView(selViews);
                      }}
                    >
                      Drop {selViews.length} {selViews.length === 1 ? "View" : "Views"}
                    </CtxItem>
                  </>
                )}
                {selMatviews.length > 0 && (
                  <>
                    {(selTables.length > 0 || selViews.length > 0) && <CtxSeparator />}
                    <CtxItem
                      icon={<Trash size={14} />}
                      danger
                      onClick={() => {
                        setCtxMenu(null);
                        handleDropView(selMatviews, true);
                      }}
                    >
                      Drop {selMatviews.length} {selMatviews.length === 1 ? "Materialized View" : "Materialized Views"}
                    </CtxItem>
                  </>
                )}
                {selFns.length > 0 && (
                  <>
                    {(selTables.length > 0 || selViews.length > 0 || selMatviews.length > 0) && <CtxSeparator />}
                    <CtxItem
                      icon={<Trash size={14} />}
                      danger
                      onClick={() => {
                        setCtxMenu(null);
                        handleDropFunction(selFns);
                      }}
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
              {ctxMenu.tableType === "BASE TABLE" && (
                <CtxItem
                  icon={<DownloadSimple size={14} />}
                  onClick={() => {
                    setImportTarget(ctxMenu.name);
                    setCtxMenu(null);
                  }}
                >
                  Import Data
                </CtxItem>
              )}
              <CtxItem
                icon={<UploadSimple size={14} />}
                onClick={() => {
                  setExportTarget(ctxMenu.name);
                  setCtxMenu(null);
                }}
              >
                Export Data
              </CtxItem>
              {!isSqlite && (
                <CtxItem
                  icon={isPinned(ctxMenu.name) ? <PushPinSlash size={14} /> : <PushPin size={14} />}
                  onClick={() => {
                    togglePin(ctxMenu.name);
                    setCtxMenu(null);
                  }}
                >
                  {isPinned(ctxMenu.name) ? "Unpin" : "Pin"}
                </CtxItem>
              )}
              <CtxSeparator />
              {ctxMenu.tableType === "MATERIALIZED VIEW" ? (
                <CtxItem
                  icon={<ArrowsClockwise size={14} />}
                  accent
                  onClick={() => {
                    setCtxMenu(null);
                    handleRefreshMatview(ctxMenu.name);
                  }}
                >
                  Refresh Materialized View
                </CtxItem>
              ) : (
                <>
                  <CtxItem
                    icon={<Copy size={14} />}
                    onClick={() => {
                      setDuplicateTarget(ctxMenu.name);
                      setCtxMenu(null);
                    }}
                  >
                    Duplicate
                  </CtxItem>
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
                </>
              )}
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
                  if (type === "VIEW" || type === "MATERIALIZED VIEW") {
                    handleDropView([name], type === "MATERIALIZED VIEW");
                  } else {
                    handleDropTable([name]);
                  }
                }}
              >
                Drop{" "}
                {ctxMenu.tableType === "VIEW"
                  ? "View"
                  : ctxMenu.tableType === "MATERIALIZED VIEW"
                    ? "Materialized View"
                    : "Table"}
              </CtxItem>
              <CtxSeparator />
              <CtxItem
                icon={<Sparkle size={14} />}
                accent
                onClick={() => {
                  setCtxMenu(null);
                  aiActions.explainTable(schema, ctxMenu.name);
                }}
              >
                Explain this table
              </CtxItem>
              <CtxItem
                icon={<Sparkle size={14} />}
                accent
                onClick={() => {
                  setCtxMenu(null);
                  aiActions.profileTable(schema, ctxMenu.name);
                }}
              >
                Profile data
              </CtxItem>
              {ctxMenu.tableType === "BASE TABLE" && (
                <CtxItem
                  icon={<Sparkle size={14} />}
                  accent
                  onClick={async () => {
                    const name = ctxMenu.name;
                    setCtxMenu(null);
                    const n = parseInt(
                      (await promptText(`Generate test data for ${name}`, "Number of rows", "20")) ?? "",
                      10,
                    );
                    if (n > 0) aiActions.generateTestData(schema, name, n);
                  }}
                >
                  Generate test data…
                </CtxItem>
              )}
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

      {importTarget && (
        <ImportDialog
          schema={schema}
          table={importTarget}
          onClose={() => setImportTarget(null)}
          onComplete={() => {
            setImportTarget(null);
            refreshSidebarData();
          }}
        />
      )}

      {exportTarget && <ExportDialog schema={schema} table={exportTarget} onClose={() => setExportTarget(null)} />}

      {duplicateTarget && (
        <DuplicateTableDialog
          schema={schema}
          table={duplicateTarget}
          isSqlite={!!isSqlite}
          onClose={() => setDuplicateTarget(null)}
          onDone={async () => {
            setDuplicateTarget(null);
            await refreshSidebarData();
          }}
        />
      )}
    </div>
  );
}

/* ---------- subcomponents ---------- */

function DuplicateTableDialog({
  schema,
  table,
  isSqlite,
  onClose,
  onDone,
}: {
  schema: string;
  table: string;
  isSqlite: boolean;
  onClose: () => void;
  onDone: () => void;
}) {
  const connId = useStore((s) => s.activeConnectionId);
  function qi(identifier: string) {
    return `"${identifier.replace(/"/g, '""')}"`;
  }
  const [newName, setNewName] = useState(`${table}_copy`);
  const [includeData, setIncludeData] = useState(false);
  const [busy, setBusy] = useState(false);

  async function handleDuplicate() {
    if (!connId || !newName.trim()) return;
    setBusy(true);
    try {
      const src = isSqlite ? qi(table) : `${qi(schema)}.${qi(table)}`;
      const dst = isSqlite ? qi(newName.trim()) : `${qi(schema)}.${qi(newName.trim())}`;

      if (isSqlite) {
        await executeQuery(connId, `CREATE TABLE ${dst} AS SELECT * FROM ${src}${includeData ? "" : " WHERE 0"}`);
      } else {
        await executeQuery(connId, `CREATE TABLE ${dst} (LIKE ${src} INCLUDING ALL)`);
        if (includeData) {
          await executeQuery(connId, `INSERT INTO ${dst} SELECT * FROM ${src}`);
        }
      }
      toast.success(`Table duplicated as "${newName.trim()}"`);
      onDone();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  }

  return createPortal(
    <div className="fixed inset-0 z-50 flex items-center justify-center">
      <div className="absolute inset-0 bg-black/60" onClick={onClose} />
      <div className="relative bg-panel border border-line rounded-lg shadow-[0_32px_80px_rgba(0,0,0,0.5)] w-[400px] animate-scale-in">
        <div className="flex items-center justify-between px-5 py-4 border-b border-line-soft">
          <h2 className="text-[14px] font-semibold text-text">Duplicate Table</h2>
          <button
            onClick={onClose}
            className="p-1.5 rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
          >
            <X size={14} weight="bold" />
          </button>
        </div>
        <div className="px-5 py-4 space-y-4">
          <div>
            <label className="label-eyebrow text-text-3 mb-1.5 block">Source</label>
            <div className="h-9 px-3 flex items-center rounded bg-inset border border-line-soft font-mono text-body text-text-3">
              {isSqlite ? table : `${schema}.${table}`}
            </div>
          </div>
          <div>
            <label className="label-eyebrow text-text-3 mb-1.5 block">New Table Name</label>
            <input
              autoFocus
              value={newName}
              onChange={(e) => setNewName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") handleDuplicate();
              }}
              className="w-full h-9 px-3 rounded bg-inset border border-line-soft font-mono text-body text-text placeholder:text-text-4 focus:border-accent transition-colors"
            />
          </div>
          <div>
            <label className="label-eyebrow text-text-3 mb-1.5 block">Options</label>
            <button
              onClick={() => setIncludeData(!includeData)}
              className={`w-full h-9 rounded text-tiny tracking-wider uppercase font-semibold transition-all border ${
                includeData
                  ? "bg-accent-soft text-accent border-accent/30"
                  : "bg-inset text-text-3 border-line-soft hover:border-line-strong"
              }`}
            >
              {includeData ? "Structure + Data" : "Structure Only"}
            </button>
          </div>
        </div>
        <div className="flex justify-end gap-2 px-5 py-3 border-t border-line-soft">
          <button
            onClick={onClose}
            className="h-8 px-4 rounded border border-line-soft bg-panel hover:bg-hover text-text-2 text-tiny tracking-wider uppercase font-semibold transition-all"
          >
            Cancel
          </button>
          <button
            onClick={handleDuplicate}
            disabled={busy || !newName.trim()}
            className="flex items-center gap-2 h-8 px-4 rounded bg-accent text-bg text-tiny font-bold tracking-wider uppercase transition-all disabled:opacity-25 hover:bg-accent-bright"
          >
            {busy ? <CircleNotch size={12} className="animate-spin" /> : <Copy size={12} weight="bold" />}
            Duplicate
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}

function DatabasePicker({
  databases,
  value,
  onChange,
  onCreate,
  disabled,
}: {
  databases: string[];
  value: string;
  onChange: (v: string) => void;
  onCreate: () => void;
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
          <span className="text-body font-semibold text-accent truncate">{value}</span>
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
                className={`w-full flex items-center justify-between gap-3 px-3.5 h-7 text-body transition-colors ${
                  d === value ? "text-accent bg-accent-soft" : "text-text hover:bg-hover"
                }`}
              >
                <span className="truncate">{d}</span>
                {d === value && <Check size={11} weight="bold" className="shrink-0" />}
              </button>
            ))}
          </div>
          <button
            onClick={() => {
              setOpen(false);
              onCreate();
            }}
            className="w-full flex items-center gap-2 px-3.5 h-7 border-t border-line-soft text-body text-text-2 hover:bg-hover hover:text-text transition-colors"
          >
            <Plus size={11} weight="bold" className="shrink-0" />
            New database…
          </button>
        </div>
      )}
    </div>
  );
}

function SchemaPicker({
  schemas,
  value,
  onChange,
  onCreate,
}: {
  schemas: string[];
  value: string;
  onChange: (v: string) => void;
  onCreate: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [ctx, setCtx] = useState<{ x: number; y: number } | null>(null);
  const closeCtx = useCallback(() => setCtx(null), []);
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
        onContextMenu={(e) => {
          e.preventDefault();
          setCtx({ x: e.clientX, y: e.clientY });
        }}
        className="w-full flex items-center justify-between gap-3 h-7 pl-3 pr-2.5 rounded bg-panel-2 border border-line hover:border-line-strong transition-colors"
      >
        <div className="flex items-center gap-3 min-w-0">
          <span className="label-eyebrow text-text-3 shrink-0">SCHEMA</span>
          <span className="text-body font-semibold text-accent truncate">{value}</span>
        </div>
        <CaretDown
          size={10}
          weight="bold"
          className={`shrink-0 text-text-3 transition-transform ${open ? "rotate-180" : ""}`}
        />
      </button>
      {ctx && (
        <ContextMenu x={ctx.x} y={ctx.y} onClose={closeCtx}>
          <CtxItem
            icon={<Graph size={14} />}
            onClick={() => {
              useStore.getState().addTab({ id: `erd-${value}`, type: "erd", title: `ERD: ${value}`, schema: value });
              setCtx(null);
            }}
          >
            ER Diagram
          </CtxItem>
          <CtxItem
            icon={<GitDiff size={14} />}
            onClick={() => {
              useStore.getState().addTab({ id: "schema-diff", type: "schema-diff", title: "Schema Diff" });
              setCtx(null);
            }}
          >
            Schema Diff
          </CtxItem>
          <CtxItem
            icon={<Notebook size={14} />}
            onClick={() => {
              useStore.getState().addTab({ id: "reports", type: "reports", title: "Reports" });
              setCtx(null);
            }}
          >
            Reports
          </CtxItem>
        </ContextMenu>
      )}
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
                className={`w-full flex items-center justify-between gap-3 px-3.5 h-7 text-body transition-colors ${
                  s === value ? "text-accent bg-accent-soft" : "text-text hover:bg-hover"
                }`}
              >
                <span className="truncate">{s}</span>
                {s === value && <Check size={11} weight="bold" className="shrink-0" />}
              </button>
            ))}
          </div>
          <button
            onClick={() => {
              setOpen(false);
              onCreate();
            }}
            className="w-full flex items-center gap-2 px-3.5 h-7 border-t border-line-soft text-body text-text-2 hover:bg-hover hover:text-text transition-colors"
          >
            <Plus size={11} weight="bold" className="shrink-0" />
            New schema…
          </button>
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
        {action && <span className="ml-1 opacity-0 group-hover:opacity-100 transition-opacity">{action}</span>}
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
  depth = 0,
  expanded,
  onToggleExpand,
  onClick,
  onAlt,
  onContextMenu,
}: {
  icon: React.ReactNode;
  name: string;
  meta?: string;
  selected?: boolean;
  depth?: number;
  expanded?: boolean;
  onToggleExpand?: () => void;
  onClick: (e: React.MouseEvent) => void;
  onAlt: () => void;
  onContextMenu?: (e: React.MouseEvent) => void;
}) {
  return (
    <div
      className={`group relative flex items-center gap-2.5 h-7 pr-3 mx-2 rounded transition-colors ${
        selected ? "bg-accent-soft" : "hover:bg-hover"
      }`}
      style={{ paddingLeft: 24 + depth * 14 }}
      onContextMenu={onContextMenu}
    >
      {onToggleExpand && (
        <button
          onClick={onToggleExpand}
          className="absolute p-0.5 rounded text-text-4 hover:text-text-2"
          style={{ left: 6 + depth * 14 }}
          title={expanded ? "Hide partitions" : "Show partitions"}
        >
          <CaretDown size={9} weight="bold" className={`transition-transform ${expanded ? "" : "-rotate-90"}`} />
        </button>
      )}
      <div className="shrink-0">{icon}</div>
      <button
        onClick={onClick}
        className={`flex-1 min-w-0 text-left text-body font-medium truncate transition-colors ${
          selected ? "text-accent" : "text-text hover:text-accent"
        }`}
      >
        {name}
      </button>
      {meta && <span className="font-mono text-tiny text-text-4 tabular shrink-0 pl-2">{meta}</span>}
      <button
        onClick={onAlt}
        className="shrink-0 opacity-0 group-hover:opacity-100 text-tiny tracking-wider font-semibold text-text-3 hover:text-accent uppercase transition-all pl-1"
        title="Open structure"
      >
        DDL
      </button>
    </div>
  );
}

function Empty() {
  return <div className="py-2 pl-6 pr-3 mx-2 text-text-4 text-small italic">— none —</div>;
}
