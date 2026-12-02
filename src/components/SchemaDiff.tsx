import { useEffect, useRef, useState } from "react";
import { Copy, GitDiff, PencilSimple } from "@phosphor-icons/react";
import { toast } from "sonner";
import { Select } from "./Select";
import { useStore } from "@/lib/store";
import {
  connectDb,
  disconnectDb,
  getColumns,
  getConnectionPassword,
  getConstraints,
  getIndexes,
  getSchemas,
  getTables,
  startSshTunnel,
  stopSshTunnel,
} from "@/lib/commands";
import { highlightSql } from "@/lib/sql-highlight";
import { diffSchemas, type ChangeKind, type SchemaDiff as Diff, type SchemaSnapshot } from "@/lib/schema-diff";
import type { ConnectionConfig } from "@/lib/types";
import { uuidv7 } from "@/lib/uuid";

interface Side {
  connId: string;
  schema: string;
}

const KIND_STYLE: Record<ChangeKind, string> = {
  added: "text-ok",
  removed: "text-bad",
  changed: "text-warn",
};
const KIND_GLYPH: Record<ChangeKind, string> = { added: "+", removed: "−", changed: "~" };

async function loadSnapshot(connectionId: string, schema: string): Promise<SchemaSnapshot> {
  const tables = (await getTables(connectionId, schema)).filter((t) => t.table_type === "BASE TABLE");
  return {
    schema,
    tables: await Promise.all(
      tables.map(async (t) => {
        const [columns, indexes, constraints] = await Promise.all([
          getColumns(connectionId, schema, t.name),
          getIndexes(connectionId, schema, t.name),
          getConstraints(connectionId, schema, t.name),
        ]);
        return { name: t.name, columns, indexes, constraints };
      }),
    ),
  };
}

export function SchemaDiff() {
  const savedConnections = useStore((s) => s.savedConnections);
  const activeConnectionId = useStore((s) => s.activeConnectionId);
  const selectedSchema = useStore((s) => s.selectedSchema);
  const addTab = useStore((s) => s.addTab);

  const [source, setSource] = useState<Side>({ connId: activeConnectionId ?? "", schema: selectedSchema });
  const [target, setTarget] = useState<Side>({ connId: activeConnectionId ?? "", schema: "" });
  const [schemas, setSchemas] = useState<Record<string, string[]>>({});
  const [diff, setDiff] = useState<Diff | null>(null);
  const [running, setRunning] = useState(false);

  // Saved connection id -> backend connection id. Non-active connections get their own
  // backend id so the active session is never replaced.
  const opened = useRef(new Map<string, Promise<string>>());

  useEffect(() => {
    const map = opened.current;
    return () => {
      for (const [id, p] of map)
        if (id !== useStore.getState().activeConnectionId) p.then(disconnectDb).catch(() => {});
    };
  }, []);

  function ensureConnected(configId: string): Promise<string> {
    if (configId === activeConnectionId) return Promise.resolve(configId);
    let p = opened.current.get(configId);
    if (!p) {
      const saved = savedConnections.find((c) => c.id === configId);
      if (!saved) return Promise.reject(new Error("Unknown connection"));
      p = (async () => {
        const cfg: ConnectionConfig = { ...saved, id: `${saved.id}::schema-diff` };
        if (!cfg.password && cfg.db_type !== "sqlite") {
          cfg.password = await getConnectionPassword(saved.id).catch(() => "");
        }
        if (cfg.ssh_config?.enabled && cfg.db_type !== "sqlite") {
          cfg.port = await startSshTunnel(cfg.id, saved.id, cfg.ssh_config, cfg.host, cfg.port);
          cfg.host = "127.0.0.1";
        }
        await connectDb(cfg).catch((e) => {
          stopSshTunnel(cfg.id).catch(() => {});
          throw e;
        });
        return cfg.id;
      })();
      p.catch(() => opened.current.delete(configId));
      opened.current.set(configId, p);
    }
    return p;
  }

  useEffect(() => {
    for (const id of new Set([source.connId, target.connId])) {
      if (!id || schemas[id]) continue;
      ensureConnected(id)
        .then(getSchemas)
        .then((list) => setSchemas((s) => ({ ...s, [id]: list.filter((x) => !x.is_system).map((x) => x.name) })))
        .catch((e) => toast.error(`Connect failed: ${e}`));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source.connId, target.connId]);

  async function compare() {
    setRunning(true);
    try {
      const [srcId, tgtId] = await Promise.all([ensureConnected(source.connId), ensureConnected(target.connId)]);
      const [s, t] = await Promise.all([loadSnapshot(srcId, source.schema), loadSnapshot(tgtId, target.schema)]);
      setDiff(diffSchemas(s, t));
    } catch (e) {
      toast.error(`Schema diff failed: ${e}`);
    } finally {
      setRunning(false);
    }
  }

  const sidePicker = (label: string, side: Side, set: (s: Side) => void) => (
    <div className="flex items-center gap-2">
      <span className="label-eyebrow text-text-3 w-14">{label}</span>
      <Select
        value={side.connId}
        onChange={(v) => set({ connId: v, schema: "" })}
        options={savedConnections.map((c) => ({
          value: c.id,
          label: c.id === activeConnectionId ? `${c.name} (active)` : c.name,
        }))}
        ariaLabel={`${label} connection`}
        className="h-7 px-2 rounded bg-panel-2 border border-line text-body text-text min-w-40"
      />
      <Select
        value={side.schema}
        onChange={(v) => set({ ...side, schema: v })}
        options={schemas[side.connId] ?? (side.schema ? [side.schema] : [])}
        placeholder="schema…"
        ariaLabel={`${label} schema`}
        className="h-7 px-2 rounded bg-panel-2 border border-line text-body text-text min-w-32"
      />
    </div>
  );

  const same = source.connId === target.connId && source.schema === target.schema;

  return (
    <div className="h-full flex flex-col bg-inset">
      <div className="shrink-0 flex flex-wrap items-center gap-x-6 gap-y-2 px-4 py-2 border-b border-line-soft bg-panel">
        {sidePicker("Source", source, setSource)}
        <span className="text-text-4 text-small">→</span>
        {sidePicker("Target", target, setTarget)}
        <button
          onClick={compare}
          disabled={running || !source.schema || !target.schema || same}
          className="ml-auto flex items-center gap-1.5 h-7 px-3 rounded border border-line hover:border-accent bg-panel hover:bg-accent-soft text-small text-text-2 hover:text-accent transition-all disabled:opacity-50"
        >
          <GitDiff size={13} weight="bold" />
          {running ? "Comparing…" : "Compare"}
        </button>
      </div>

      {!diff ? (
        <div className="p-6 text-body text-text-3">
          Pick a source and a target, then Compare. The generated SQL changes the target to match the source.
        </div>
      ) : diff.tables.length === 0 ? (
        <div className="p-6 text-body text-ok">Schemas are identical.</div>
      ) : (
        <div className="flex-1 min-h-0 flex">
          <div className="w-1/2 min-w-0 overflow-auto p-4 space-y-3 border-r border-line-soft">
            {diff.tables.map((t) => (
              <div key={t.table} className="rounded border border-line-soft bg-panel">
                <div className={`px-3 h-7 flex items-center gap-2 text-body font-semibold ${KIND_STYLE[t.kind]}`}>
                  <span className="w-3">{KIND_GLYPH[t.kind]}</span>
                  <span>{t.table}</span>
                  <span className="ml-auto text-tiny uppercase tracking-wider text-text-4">table {t.kind}</span>
                </div>
                {t.changes.map((c) => (
                  <div
                    key={`${c.object}-${c.name}`}
                    className="px-3 py-1 border-t border-line-soft text-small font-mono flex gap-2"
                  >
                    <span className={`w-3 shrink-0 ${KIND_STYLE[c.kind]}`}>{KIND_GLYPH[c.kind]}</span>
                    <span className="text-text-4 w-16 shrink-0">{c.object}</span>
                    <span className="text-text shrink-0">{c.name}</span>
                    <span className="text-text-3 min-w-0 break-all">
                      {c.kind === "changed" ? `${c.from} → ${c.to}` : (c.to ?? c.from)}
                    </span>
                  </div>
                ))}
              </div>
            ))}
          </div>
          <div className="w-1/2 min-w-0 flex flex-col">
            <div className="shrink-0 flex items-center gap-2 px-4 h-9 border-b border-line-soft">
              <span className="text-body text-text-2 font-medium">Migration SQL</span>
              <button
                onClick={() => {
                  navigator.clipboard.writeText(diff.sql);
                  toast.success("Copied to clipboard");
                }}
                className="ml-auto flex items-center gap-1.5 h-6 px-2 rounded text-small text-text-3 hover:text-accent hover:bg-accent-soft transition-colors"
              >
                <Copy size={12} weight="bold" /> Copy
              </button>
              <button
                onClick={() =>
                  addTab({ id: `query-${uuidv7()}`, type: "query", title: "Schema Diff SQL", query: diff.sql })
                }
                className="flex items-center gap-1.5 h-6 px-2 rounded text-small text-text-3 hover:text-accent hover:bg-accent-soft transition-colors"
              >
                <PencilSimple size={12} weight="bold" /> Open in editor
              </button>
            </div>
            <pre className="flex-1 min-h-0 overflow-auto p-4 font-mono text-body text-text leading-relaxed whitespace-pre-wrap break-all">
              {highlightSql(diff.sql)}
            </pre>
          </div>
        </div>
      )}
    </div>
  );
}
