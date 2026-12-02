import { useState, useEffect, useLayoutEffect, useRef } from "react";
import {
  Plus,
  Trash,
  PencilSimple,
  CircleNotch,
  PlugsConnected,
  CaretRight,
  CaretDown,
  FolderSimple,
} from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import {
  connectDb,
  getDatabases,
  getSchemas,
  getTables,
  getFunctions,
  getSchemaContext,
  getCompletionSchema,
  saveStoredConnection,
  deleteStoredConnection,
  getConnectionPassword,
  startSshTunnel,
  stopSshTunnel,
  getConnectionGroups,
  setConnectionGroup,
} from "@/lib/commands";
import { ConnectionForm, ConnectionErrorBox } from "./ConnectionForm";
import type { ConnectionConfig } from "@/lib/types";
import { toast } from "sonner";
import { getCurrentWindow } from "@tauri-apps/api/window";
import wordmarkSvg from "@/assets/selekt-wordmark.svg";
import { getTheme } from "@/lib/themes";

export function ConnectionManager() {
  const savedConnections = useStore((s) => s.savedConnections);
  const setSavedConnections = useStore((s) => s.setSavedConnections);
  const setActiveConnection = useStore((s) => s.setActiveConnection);
  const setSchemas = useStore((s) => s.setSchemas);
  const setTables = useStore((s) => s.setTables);
  const setFunctions = useStore((s) => s.setFunctions);
  const setSchemaContext = useStore((s) => s.setSchemaContext);
  const setCompletionSchema = useStore((s) => s.setCompletionSchema);
  const setSelectedSchema = useStore((s) => s.setSelectedSchema);
  const setDatabases = useStore((s) => s.setDatabases);

  const [showForm, setShowForm] = useState(false);
  const [editingConnection, setEditingConnection] =
    useState<ConnectionConfig | null>(null);
  const [connectingId, setConnectingId] = useState<string | null>(null);
  const [connectError, setConnectError] = useState<{ config: ConnectionConfig; error: string } | null>(null);
  const [groups, setGroups] = useState<Record<string, string>>({});
  const [collapsedGroups, setCollapsedGroups] = useState<Set<string>>(new Set());
  const listRef = useRef<HTMLDivElement>(null);

  function updateScrollFade() {
    const el = listRef.current;
    const mask = el?.parentElement;
    if (!el || !mask) return;
    mask.toggleAttribute("data-fade-top", el.scrollTop > 0);
    mask.toggleAttribute("data-fade-bottom", el.scrollTop + el.clientHeight < el.scrollHeight - 1);
  }

  useLayoutEffect(updateScrollFade);
  useEffect(() => {
    window.addEventListener("resize", updateScrollFade);
    return () => window.removeEventListener("resize", updateScrollFade);
  }, []);

  useEffect(() => {
    getConnectionGroups().then(setGroups).catch((e) => toast.error(`Couldn't load connection groups: ${e}`));
  }, []);

  function updateGroup(connId: string, group: string) {
    group = group.trim();
    const next = { ...groups };
    if (group) next[connId] = group;
    else delete next[connId];
    setGroups(next);
    setConnectionGroup(connId, group).catch((e) => toast.error(`Couldn't save connection group: ${e}`));
  }

  function toggleGroupCollapse(name: string) {
    setCollapsedGroups((prev) => {
      const next = new Set(prev);
      if (next.has(name)) next.delete(name);
      else next.add(name);
      return next;
    });
  }

  async function persistConnection(config: ConnectionConfig): Promise<boolean> {
    try {
      await saveStoredConnection(
        {
          id: config.id,
          name: config.name,
          host: config.host,
          port: config.port,
          database: config.database,
          username: config.user,
          ssl_mode: config.ssl_mode,
          color: config.color ?? null,
          db_type: config.db_type,
          file_path: config.file_path ?? null,
          ssh_config: config.ssh_config ?? null,
        },
        config.password || null,
      );
    } catch (e) {
      toast.error(`Couldn't save connection: ${e}`);
      return false;
    }
    const existing = savedConnections.findIndex((c) => c.id === config.id);
    if (existing >= 0) {
      const updated = [...savedConnections];
      updated[existing] = config;
      setSavedConnections(updated);
    } else {
      setSavedConnections([...savedConnections, config]);
    }
    return true;
  }

  async function handleSaveOnly(config: ConnectionConfig) {
    if (!(await persistConnection(config))) return;
    setShowForm(false);
    setEditingConnection(null);
    toast.success("Connection saved");
  }

  async function handleSaveAndConnect(config: ConnectionConfig) {
    if (!(await persistConnection(config))) return;
    await handleConnect(config);
  }

  async function handleDelete(id: string) {
    await deleteStoredConnection(id);
    setSavedConnections(savedConnections.filter((c) => c.id !== id));
  }

  async function handleConnect(config: ConnectionConfig) {
    setConnectingId(config.id);
    setConnectError(null);
    try {
      const connConfig = { ...config };
      if (!connConfig.password && connConfig.db_type !== "sqlite") {
        try {
          connConfig.password = await getConnectionPassword(connConfig.id);
        } catch {
          // no stored password
        }
      }

      if (connConfig.ssh_config?.enabled && connConfig.db_type !== "sqlite") {
        const localPort = await startSshTunnel(
          connConfig.id,
          connConfig.id,
          connConfig.ssh_config,
          connConfig.host,
          connConfig.port,
        );
        connConfig.host = "127.0.0.1";
        connConfig.port = localPort;
      }

      await connectDb(connConfig);
      setActiveConnection(config);
      setShowForm(false);
      setEditingConnection(null);

      if (config.db_type !== "sqlite") {
        getDatabases(config.id).then(setDatabases).catch(() => {});
      }

      const schemas = await getSchemas(config.id);
      setSchemas(schemas);

      const restoredSchema = useStore.getState().selectedSchema;
      const defaultSchema = config.db_type === "sqlite"
        ? "main"
        : (schemas.some((s) => s.name === restoredSchema)
          ? restoredSchema
          : schemas.find((s) => s.name === "public")
            ? "public"
            : schemas.filter((s) => !s.is_system)[0]?.name ||
              schemas[0]?.name ||
              "public");
      setSelectedSchema(defaultSchema);

      const [tables, functions, completionSchema] = await Promise.all([
        getTables(config.id, defaultSchema),
        getFunctions(config.id, defaultSchema),
        getCompletionSchema(config.id, defaultSchema),
      ]);
      setTables(tables);
      setFunctions(functions);
      setCompletionSchema(completionSchema);

      getSchemaContext(config.id).then(setSchemaContext).catch(() => {});

      toast.success(`Connected to ${config.name}`);
    } catch (e) {
      stopSshTunnel(config.id).catch(() => {});
      toast.error(String(e));
      setConnectError({ config, error: String(e) });
    } finally {
      setConnectingId(null);
    }
  }

  if (showForm || editingConnection) {
    return (
      <ConnectionForm
        connectError={connectError}
        initial={editingConnection ?? undefined}
        onSave={handleSaveOnly}
        onSaveAndConnect={handleSaveAndConnect}
        onCancel={() => {
          setShowForm(false);
          setEditingConnection(null);
        }}
      />
    );
  }

  return (
    <div className="h-full flex flex-col bg-bg relative">
      <div className="grain" />
      <div
        className="drag-region h-12 shrink-0"
        onMouseDown={() => getCurrentWindow().startDragging()}
      />

      <div className="flex-1 min-h-0 flex items-center justify-center px-8 pt-2 pb-8">
        <div className="flex gap-14 animate-fade-in max-w-[960px] w-full h-full max-h-[680px]">
          {/* Left column — brand + action */}
          <div className="w-[260px] shrink-0 flex flex-col">
            <div className="relative h-[48px] mb-4 w-fit">
              <img
                src={wordmarkSvg}
                alt=""
                className="h-full"
                draggable={false}
              />
            </div>
            <h1 className="font-display font-bold text-[22px] leading-[1.3] tracking-tight text-text whitespace-nowrap">
              A database client
            </h1>
            <h1 className="font-display font-bold text-[22px] leading-[1.3] tracking-tight text-accent accent-glow">
              with intelligence.
            </h1>

            <div className="mt-6 flex flex-col gap-2">
              <ShortcutHint keys="⌘L" label="Ask anything" />
              <ShortcutHint keys="⌘I" label="Generate SQL" />
              <ShortcutHint keys="⌘K" label="Edit selection with AI" />
              <ShortcutHint keys="⌘F" label="Filter in natural language" />
            </div>

            <p className="mt-auto pt-10 text-body text-text-4 leading-relaxed">
              Pick a connection to begin,
              <br />
              or add a new one.
            </p>

            <button
              onClick={() => setShowForm(true)}
              type="button"
              className="group mt-5 flex items-center justify-center gap-2.5 h-10 rounded border border-dashed border-line hover:border-accent bg-panel/40 hover:bg-accent-soft transition-all text-small text-text-3 hover:text-accent"
            >
              <Plus size={13} weight="bold" />
              <span className="tracking-wider uppercase">New Connection</span>
            </button>

            {savedConnections.length === 0 && (
              <div className="mt-6 px-4 py-4 rounded border border-line bg-panel-2/40">
                <div className="label-eyebrow text-accent/80 mb-2">— Getting Started</div>
                <p className="text-small text-text-2 leading-relaxed">
                  Add a PostgreSQL or SQLite connection to begin. Credentials
                  are stored locally and never leave this machine.
                </p>
              </div>
            )}
          </div>

          {/* Right column — connections list */}
          <div className="flex-1 min-w-0 max-w-[640px] flex flex-col min-h-0">
            {connectError && (
              <div className="mb-4 shrink-0">
                <ConnectionErrorBox key={connectError.error} error={connectError.error} getConfig={() => connectError.config} />
              </div>
            )}
            {savedConnections.length > 0 && (
              <div className="flex flex-col min-h-0">
                {(() => {
                  const grouped = new Map<string, ConnectionConfig[]>();
                  const ungrouped: ConnectionConfig[] = [];
                  for (const conn of savedConnections) {
                    const g = groups[conn.id];
                    if (g) {
                      if (!grouped.has(g)) grouped.set(g, []);
                      grouped.get(g)!.push(conn);
                    } else {
                      ungrouped.push(conn);
                    }
                  }
                  const groupNames = Array.from(grouped.keys()).sort();
                  return (
                    <div
                      className="group/fade relative flex flex-col min-h-0 -mr-1"
                      style={{ "--fade-offset": groupNames.length > 0 ? "54px" : "24px" } as React.CSSProperties}
                    >
                      <div ref={listRef} onScroll={updateScrollFade} className="overflow-y-auto overscroll-none min-h-0 pr-1">
                        <div className="sticky top-0 z-30 h-[24px] px-1 bg-bg label-eyebrow text-text-3">
                          Saved Connections <span className="text-text-4 tabular">({savedConnections.length})</span>
                        </div>
                        {groupNames.map((gName) => {
                          const conns = grouped.get(gName)!;
                          const collapsed = collapsedGroups.has(gName);
                          return (
                            <div key={gName} className={collapsed ? "" : "pb-4"}>
                              <button
                                onClick={() => toggleGroupCollapse(gName)}
                                className="sticky top-[24px] z-20 flex items-center gap-2 w-full h-[30px] pb-[6px] px-1 bg-bg text-left"
                              >
                                <CaretDown
                                  size={9}
                                  weight="bold"
                                  className={`text-text-3 transition-transform ${collapsed ? "-rotate-90" : ""}`}
                                />
                                <FolderSimple size={11} weight="duotone" className="text-text-3" />
                                <span className="text-tiny tracking-wider uppercase text-text-3 font-semibold">
                                  {gName} <span className="text-text-4 font-normal tabular">({conns.length})</span>
                                </span>
                              </button>
                              {!collapsed && (
                                <div className="rounded border border-line bg-panel overflow-hidden">
                                  {conns.map((conn, idx) => (
                                    <ConnectionRow
                                      key={conn.id}
                                      conn={conn}
                                      color={getTheme(conn.color || "").colors.accent}
                                      isLast={idx === conns.length - 1}
                                      isConnecting={connectingId === conn.id}
                                      disabled={connectingId !== null}
                                      onConnect={() => handleConnect(conn)}
                                      onEdit={() => setEditingConnection(conn)}
                                      onDelete={() => handleDelete(conn.id)}
                                      group={gName}
                                      onGroupChange={(g) => updateGroup(conn.id, g)}
                                      allGroups={groupNames}
                                    />
                                  ))}
                                </div>
                              )}
                            </div>
                          );
                        })}
                        {ungrouped.length > 0 && (
                          <div>
                            {groupNames.length > 0 && (
                              <div className="sticky top-[24px] z-20 flex items-center gap-2 h-[30px] pb-[6px] px-1 bg-bg">
                                <span className="text-tiny tracking-wider uppercase text-text-4 font-semibold">
                                  Ungrouped <span className="font-normal tabular">({ungrouped.length})</span>
                                </span>
                              </div>
                            )}
                            <div className="rounded border border-line bg-panel overflow-hidden">
                              {ungrouped.map((conn, idx) => (
                                <ConnectionRow
                                  key={conn.id}
                                  conn={conn}
                                  color={getTheme(conn.color || "").colors.accent}
                                  isLast={idx === ungrouped.length - 1}
                                  isConnecting={connectingId === conn.id}
                                  disabled={connectingId !== null}
                                  onConnect={() => handleConnect(conn)}
                                  onEdit={() => setEditingConnection(conn)}
                                  onDelete={() => handleDelete(conn.id)}
                                  group=""
                                  onGroupChange={(g) => updateGroup(conn.id, g)}
                                  allGroups={groupNames}
                                />
                              ))}
                            </div>
                          </div>
                        )}
                      </div>
                      <div className="pointer-events-none absolute inset-x-0 top-(--fade-offset) h-8 bg-linear-to-b from-bg/60 to-transparent opacity-0 transition-opacity group-data-fade-top/fade:opacity-100" />
                      <div className="pointer-events-none absolute inset-x-0 bottom-0 h-8 bg-linear-to-t from-bg/60 to-transparent opacity-0 transition-opacity group-data-fade-bottom/fade:opacity-100" />
                    </div>
                  );
                })()}
              </div>
            )}
          </div>
        </div>
      </div>

    </div>
  );
}

function ShortcutHint({ keys, label }: { keys: string; label: string }) {
  return (
    <div className="flex items-center gap-2.5">
      <kbd className="text-small text-accent bg-accent-soft border border-accent/30 rounded px-1.5 py-px min-w-[32px] text-center">
        {keys}
      </kbd>
      <span className="text-body text-text-4">{label}</span>
    </div>
  );
}

function ConnectionRow({
  conn,
  color,
  isLast,
  isConnecting,
  disabled,
  onConnect,
  onEdit,
  onDelete,
  group,
  onGroupChange,
  allGroups,
}: {
  conn: ConnectionConfig;
  color: string;
  isLast: boolean;
  isConnecting: boolean;
  disabled: boolean;
  onConnect: () => void;
  onEdit: () => void;
  onDelete: () => void;
  group: string;
  onGroupChange: (group: string) => void;
  allGroups: string[];
}) {
  const [showGroupInput, setShowGroupInput] = useState(false);
  const [groupInput, setGroupInput] = useState("");

  return (
    <div
      className={`group relative flex items-center hover:bg-accent-soft/30 transition-colors ${
        !isLast ? "border-b border-line-soft" : ""
      }`}
    >
      <button
        onClick={onConnect}
        disabled={disabled}
        className="flex-1 min-w-0 flex items-center gap-4 px-4 py-3 text-left disabled:opacity-50 disabled:cursor-wait"
      >
        <div
          className="w-2 h-2 rounded-full shrink-0 shadow-[0_0_12px_currentColor]"
          style={{ backgroundColor: color, color }}
        />
        <div className="flex-1 min-w-0">
          <div className="flex items-center gap-2 min-w-0">
            <span className="font-display font-semibold text-body-lg text-text truncate">
              {conn.name}
            </span>
            {conn.db_type === "sqlite" && (
              <span className="shrink-0 px-1.5 rounded-sm border border-line text-[10px] leading-4 tracking-wider uppercase text-text-4">
                SQLite
              </span>
            )}
          </div>
          <div
            className="mt-1 font-mono text-tiny text-text-4 truncate tabular"
            title={conn.db_type === "sqlite" ? conn.file_path ?? conn.database : undefined}
          >
            {conn.db_type === "sqlite" ? (
              (conn.file_path ?? conn.database).replace(/^\/(Users|home)\/[^/]+/, "~")
            ) : (
              <>
                {conn.user}@{conn.host}:{conn.port}/{conn.database}
                {conn.ssl_mode !== "disable" && (
                  <span className="ml-2 text-ok">[SSL]</span>
                )}
              </>
            )}
          </div>
        </div>

        {isConnecting ? (
          <CircleNotch size={14} className="animate-spin text-accent shrink-0" />
        ) : (
          <span className="flex items-center gap-1.5 text-tiny tracking-wider uppercase text-text-4 group-hover:text-accent transition-colors shrink-0">
            <PlugsConnected size={11} weight="bold" />
            Connect
            <CaretRight
              size={9}
              weight="bold"
              className="group-hover:translate-x-0.5 transition-transform"
            />
          </span>
        )}
      </button>

      {!isConnecting && (
        <div className="shrink-0 flex items-center gap-0 px-2 opacity-0 group-hover:opacity-100 transition-opacity">
          <div className="relative">
            <button
              onClick={(e) => {
                e.stopPropagation();
                setShowGroupInput(!showGroupInput);
                setGroupInput(group);
              }}
              className={`p-1.5 rounded transition-colors ${group ? "text-accent hover:text-accent-bright" : "text-text-3 hover:text-text"} hover:bg-active`}
              title={group ? `Group: ${group}` : "Assign to group"}
              type="button"
            >
              <FolderSimple size={12} weight={group ? "fill" : "regular"} />
            </button>
            {showGroupInput && (
              <div
                className="absolute right-0 top-full mt-1 z-30 w-48 rounded border border-line bg-panel-2 shadow-[0_12px_32px_rgba(0,0,0,0.5)] overflow-hidden animate-scale-in"
                onClick={(e) => e.stopPropagation()}
              >
                <div className="p-2">
                  <input
                    autoFocus
                    value={groupInput}
                    onChange={(e) => setGroupInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        onGroupChange(groupInput.trim());
                        setShowGroupInput(false);
                      }
                      if (e.key === "Escape") setShowGroupInput(false);
                    }}
                    placeholder="Group name..."
                    className="w-full h-7 px-2 rounded bg-inset border border-line-soft font-mono text-small text-text placeholder:text-text-4 focus:border-accent transition-colors"
                  />
                </div>
                {allGroups.length > 0 && (
                  <div className="border-t border-line-soft max-h-32 overflow-auto">
                    {allGroups.map((g) => (
                      <button
                        key={g}
                        onClick={() => {
                          onGroupChange(g);
                          setShowGroupInput(false);
                        }}
                        className={`w-full text-left px-3 py-1.5 text-small hover:bg-hover transition-colors ${
                          g === group ? "text-accent" : "text-text-2"
                        }`}
                      >
                        {g}
                      </button>
                    ))}
                  </div>
                )}
                {group && (
                  <div className="border-t border-line-soft">
                    <button
                      onClick={() => {
                        onGroupChange("");
                        setShowGroupInput(false);
                      }}
                      className="w-full text-left px-3 py-1.5 text-small text-text-3 hover:text-bad hover:bg-bad-soft transition-colors"
                    >
                      Remove from group
                    </button>
                  </div>
                )}
              </div>
            )}
          </div>
          <button
            onClick={(e) => {
              e.stopPropagation();
              onEdit();
            }}
            className="p-1.5 rounded text-text-3 hover:text-text hover:bg-active transition-colors"
            title="Edit"
            type="button"
          >
            <PencilSimple size={12} />
          </button>
          <button
            onClick={(e) => {
              e.stopPropagation();
              onDelete();
            }}
            className="p-1.5 rounded text-text-3 hover:text-bad hover:bg-bad-soft transition-colors"
            title="Delete"
            type="button"
          >
            <Trash size={12} />
          </button>
        </div>
      )}
    </div>
  );
}
