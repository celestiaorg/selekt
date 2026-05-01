import { useState } from "react";
import {
  Plus,
  Trash,
  PencilSimple,
  CircleNotch,
  PlugsConnected,
  CaretRight,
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
} from "@/lib/commands";
import { ConnectionForm } from "./ConnectionForm";
import type { ConnectionConfig } from "@/lib/types";
import { toast } from "sonner";
import { getCurrentWindow } from "@tauri-apps/api/window";
import wordmarkSvg from "@/assets/selekt-wordmark-mono.svg";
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

  function persistConnections(connections: ConnectionConfig[]) {
    setSavedConnections(connections);
    localStorage.setItem("selekt_connections", JSON.stringify(connections));
  }

  function upsertConnection(config: ConnectionConfig) {
    const existing = savedConnections.findIndex((c) => c.id === config.id);
    let updated: ConnectionConfig[];
    if (existing >= 0) {
      updated = [...savedConnections];
      updated[existing] = config;
    } else {
      updated = [...savedConnections, config];
    }
    persistConnections(updated);
  }

  function handleSaveOnly(config: ConnectionConfig) {
    upsertConnection(config);
    setShowForm(false);
    setEditingConnection(null);
    toast.success("Connection saved");
  }

  async function handleSaveAndConnect(config: ConnectionConfig) {
    upsertConnection(config);
    await handleConnect(config);
  }

  function handleDelete(id: string) {
    persistConnections(savedConnections.filter((c) => c.id !== id));
  }

  async function handleConnect(config: ConnectionConfig) {
    setConnectingId(config.id);
    try {
      await connectDb(config);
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
      toast.error(String(e));
    } finally {
      setConnectingId(null);
    }
  }

  if (showForm || editingConnection) {
    return (
      <ConnectionForm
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

      <div className="flex-1 flex flex-col items-center overflow-auto px-8 py-6">
        <div className="max-w-[640px] w-full animate-fade-in">
          {/* Brand block */}
          <div className="mb-12">
            <div className="relative h-[72px] mb-5 w-fit">
              <img
                src={wordmarkSvg}
                alt=""
                className="h-full opacity-[0.04]"
                draggable={false}
                style={{ filter: "brightness(0)" }}
              />
              <img
                src={wordmarkSvg}
                alt="Selekt"
                className="absolute inset-0 h-full opacity-[0.1]"
                draggable={false}
                style={{ transform: "translate(0px, 1px)", filter: "brightness(2)" }}
              />
            </div>
            <h1 className="font-display font-bold text-[28px] leading-[1.15] tracking-tight text-text">
              A database client{" "}
              <span className="text-accent accent-glow">with intelligence.</span>
            </h1>
            <p className="text-[13px] text-text-3 mt-4 leading-relaxed">
              Pick a connection below to begin, or add a new one.
            </p>
            <p className="text-[13px] text-text-3 mt-2 leading-relaxed">
              <kbd className="text-[12px] text-accent bg-accent-soft border border-accent/30 rounded px-1.5 py-px">
                ⌘L
              </kbd>{" "}
              to ask anything.
            </p>
          </div>

          {/* Connection list */}
          {savedConnections.length > 0 && (
            <div className="mb-4">
              <div className="flex items-baseline justify-between mb-2 px-1">
                <div className="label-eyebrow text-text-3">Saved Connections</div>
                <div className="font-mono text-[10px] text-text-4 tabular tracking-wider">
                  {String(savedConnections.length).padStart(2, "0")}
                </div>
              </div>
              <div className="rounded border border-line bg-panel overflow-hidden">
                {savedConnections.map((conn, idx) => (
                  <ConnectionRow
                    key={conn.id}
                    conn={conn}
                    color={getTheme(conn.color || "").colors.accent}
                    isLast={idx === savedConnections.length - 1}
                    isConnecting={connectingId === conn.id}
                    disabled={connectingId !== null}
                    onConnect={() => handleConnect(conn)}
                    onEdit={() => setEditingConnection(conn)}
                    onDelete={() => handleDelete(conn.id)}
                  />
                ))}
              </div>
            </div>
          )}

          {/* Add new */}
          <button
            onClick={() => setShowForm(true)}
            type="button"
            className="group w-full flex items-center justify-center gap-2.5 h-12 rounded border border-dashed border-line hover:border-accent bg-panel/40 hover:bg-accent-soft transition-all text-[12px] text-text-3 hover:text-accent"
          >
            <Plus size={14} weight="bold" />
            <span className="tracking-wider uppercase">New Connection</span>
          </button>

          {savedConnections.length === 0 && (
            <div className="mt-8 px-4 py-5 rounded border border-line bg-panel-2/40">
              <div className="label-eyebrow text-accent/80 mb-2">— GETTING STARTED</div>
              <p className="text-[12px] text-text-2 leading-relaxed">
                Add a PostgreSQL or SQLite connection to begin. Your credentials
                are stored locally only and never leave this machine.
              </p>
            </div>
          )}
        </div>
      </div>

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
}: {
  conn: ConnectionConfig;
  color: string;
  isLast: boolean;
  isConnecting: boolean;
  disabled: boolean;
  onConnect: () => void;
  onEdit: () => void;
  onDelete: () => void;
}) {
  return (
    <div
      className={`group relative flex items-center hover:bg-accent-soft/30 transition-colors ${
        !isLast ? "border-b border-line-soft" : ""
      }`}
    >
      <button
        onClick={onConnect}
        disabled={disabled}
        className="flex-1 flex items-center gap-4 px-4 h-14 text-left disabled:opacity-50 disabled:cursor-wait"
      >
        <div
          className="w-2 h-2 rounded-full shrink-0 shadow-[0_0_12px_currentColor]"
          style={{ backgroundColor: color, color }}
        />
        <div className="flex-1 min-w-0">
          <div className="font-display font-semibold text-[13px] text-text truncate">
            {conn.name}
          </div>
          <div className="font-mono text-[11px] text-text-3 truncate tabular">
            {conn.db_type === "sqlite" ? (
              <>
                <span className="text-text-4">[SQLite]</span>{" "}
                {conn.file_path ?? conn.database}
              </>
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
          <span className="flex items-center gap-1.5 text-[10px] tracking-wider uppercase text-text-4 group-hover:text-accent transition-colors shrink-0">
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
        <div className="flex items-center gap-0 px-2 opacity-0 group-hover:opacity-100 transition-opacity">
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
