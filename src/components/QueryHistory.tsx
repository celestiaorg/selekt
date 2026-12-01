import { useState, useEffect, useRef, useCallback } from "react";
import { createPortal } from "react-dom";
import {
  X,
  ClockCounterClockwise,
  FloppyDisk,
  Trash,
  Play,
  Copy,
  PencilSimple,
  Check,
  MagnifyingGlass,
  XCircle,
  CheckCircle,
  CaretDown,
  Plus,
} from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import {
  historyList,
  historyClear,
  historyDelete,
  savedQueryCreate,
  savedQueryList,
  savedQueryUpdate,
  savedQueryDelete,
  executeQuery,
} from "@/lib/commands";
import type { QueryHistoryRow, SavedQueryRow } from "@/lib/types";
import { highlightSql } from "@/lib/sql-highlight";
import { toast } from "sonner";

type Tab = "history" | "saved";

export function QueryHistory() {
  const open = useStore((s) => s.historyOpen);
  const setOpen = useStore((s) => s.setHistoryOpen);
  const connId = useStore((s) => s.activeConnectionId);
  const conn = useStore((s) => s.activeConnection);
  const setText = useStore((s) => s.setQueryText);
  const addTab = useStore((s) => s.addTab);

  const [tab, setTab] = useState<Tab>("history");
  const [history, setHistory] = useState<QueryHistoryRow[]>([]);
  const [saved, setSaved] = useState<SavedQueryRow[]>([]);
  const [search, setSearch] = useState("");
  const [loading, setLoading] = useState(false);
  const [snippet, setSnippet] = useState<{ sql: string; run: boolean } | null>(null);
  const searchTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const loadHistory = useCallback(
    async (q?: string) => {
      if (!connId) return;
      setLoading(true);
      try {
        const rows = await historyList(connId, q || null, 200, 0);
        setHistory(rows);
      } catch (e) {
        console.warn("[Selekt] history load failed:", e);
      } finally {
        setLoading(false);
      }
    },
    [connId],
  );

  const loadSaved = useCallback(async () => {
    if (!connId) return;
    try {
      const rows = await savedQueryList(connId);
      setSaved(rows);
    } catch (e) {
      console.warn("[Selekt] saved queries load failed:", e);
    }
  }, [connId]);

  useEffect(() => {
    if (!open || !connId) return;
    loadHistory();
    loadSaved();
  }, [open, connId, loadHistory, loadSaved]);

  useEffect(() => {
    if (!open) return;
    function onKey(e: KeyboardEvent) {
      if (e.key !== "Escape") return;
      if (snippet) setSnippet(null);
      else setOpen(false);
    }
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [open, setOpen, snippet]);

  function onSearchChange(val: string) {
    setSearch(val);
    if (searchTimer.current) clearTimeout(searchTimer.current);
    searchTimer.current = setTimeout(() => {
      loadHistory(val);
    }, 250);
  }

  function loadIntoEditor(sql: string) {
    const store = useStore.getState();
    const activeTab = store.tabs.find((t) => t.id === store.activeTabId);
    if (!activeTab || activeTab.type !== "query") {
      addTab({
        id: `query-${crypto.randomUUID()}`,
        type: "query",
        title: "SQL Query",
        query: sql,
      });
    } else {
      setText(sql);
    }
    setOpen(false);
  }

  async function runQuery(sql: string) {
    loadIntoEditor(sql);
    if (!connId) return;
    try {
      const result = await executeQuery(connId, sql);
      useStore.getState().setQueryResult(result);
      useStore.getState().setQueryError(null);
    } catch (e) {
      useStore.getState().setQueryError(String(e));
      useStore.getState().setQueryResult(null);
    }
  }

  function openSaved(sql: string, run: boolean) {
    if (placeholderNames(sql).length > 0) setSnippet({ sql, run });
    else if (run) runQuery(sql);
    else loadIntoEditor(sql);
  }

  function copySql(sql: string) {
    navigator.clipboard.writeText(sql);
    toast.success("Copied to clipboard");
  }

  async function handleClearHistory() {
    if (!connId) return;
    const confirmed = window.confirm("Clear all query history for this connection?");
    if (!confirmed) return;
    try {
      const count = await historyClear(connId);
      setHistory([]);
      toast.success(`Cleared ${count} entries`);
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function handleDeleteEntry(id: string) {
    try {
      await historyDelete(id);
      setHistory((prev) => prev.filter((h) => h.id !== id));
    } catch (e) {
      toast.error(String(e));
    }
  }

  const [savingHistoryId, setSavingHistoryId] = useState<string | null>(null);
  const [saveName, setSaveName] = useState("");

  async function commitSaveFromHistory(entry: QueryHistoryRow) {
    if (!connId || !saveName.trim()) return;
    try {
      const row = await savedQueryCreate(connId, saveName.trim(), entry.sql, entry.database || null);
      setSaved((prev) => [row, ...prev]);
      setSavingHistoryId(null);
      setSaveName("");
      toast.success("Query saved");
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function handleDeleteSaved(id: string) {
    try {
      await savedQueryDelete(id);
      setSaved((prev) => prev.filter((s) => s.id !== id));
      toast.success("Deleted");
    } catch (e) {
      toast.error(String(e));
    }
  }

  if (!open) return null;

  return createPortal(
    <div className="fixed inset-0 z-50 flex justify-end">
      <div
        className="absolute inset-0 bg-bg/70 backdrop-blur-sm"
        onClick={() => setOpen(false)}
      />
      <aside className="relative w-full max-w-[540px] h-full flex flex-col bg-panel border-l border-line shadow-[-24px_0_60px_rgba(0,0,0,0.55)] animate-slide-in-right overflow-hidden">
        <div className="grain" />

        {/* Header */}
        <div className="shrink-0 flex items-center justify-between px-5 h-12 border-b border-line-soft bg-inset">
          <div className="flex items-center gap-3">
            <span className="label-eyebrow text-accent/80">QUERY LIBRARY</span>
            {conn && (
              <span className="font-mono text-[10px] text-text-4 truncate">
                {conn.name}
              </span>
            )}
          </div>
          <button
            onClick={() => setOpen(false)}
            className="p-1.5 rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
          >
            <X size={13} />
          </button>
        </div>

        {/* Tab strip */}
        <div className="shrink-0 flex items-center gap-0 px-5 h-10 border-b border-line-soft bg-panel">
          <TabBtn
            label="History"
            icon={<ClockCounterClockwise size={12} weight="bold" />}
            active={tab === "history"}
            onClick={() => setTab("history")}
            count={history.length}
          />
          <TabBtn
            label="Saved"
            icon={<FloppyDisk size={12} weight="bold" />}
            active={tab === "saved"}
            onClick={() => setTab("saved")}
            count={saved.length}
          />

          <div className="ml-auto flex items-center gap-2">
            {tab === "history" && history.length > 0 && (
              <button
                onClick={handleClearHistory}
                className="text-[10px] tracking-wider uppercase text-text-4 hover:text-bad transition-colors px-2 h-6 rounded hover:bg-bad-soft"
              >
                Clear all
              </button>
            )}
            {tab === "saved" && (
              <SaveCurrentButton connId={connId} onSaved={(row) => setSaved((p) => [row, ...p])} />
            )}
          </div>
        </div>

        {snippet && (
          <SnippetForm
            key={snippet.sql}
            sql={snippet.sql}
            run={snippet.run}
            onCancel={() => setSnippet(null)}
            onSubmit={(sql) => {
              setSnippet(null);
              if (snippet.run) runQuery(sql);
              else loadIntoEditor(sql);
            }}
          />
        )}

        {/* Search (history tab) */}
        {tab === "history" && (
          <div className="shrink-0 px-5 py-2.5 border-b border-line-soft">
            <div className="relative">
              <MagnifyingGlass
                size={12}
                className="absolute left-3 top-1/2 -translate-y-1/2 text-text-4"
              />
              <input
                value={search}
                onChange={(e) => onSearchChange(e.target.value)}
                placeholder="Search history..."
                className="w-full h-7 pl-8 pr-3 rounded bg-inset border border-line-soft font-mono text-[12px] text-text placeholder:text-text-4 focus:border-line-strong transition-colors"
              />
            </div>
          </div>
        )}

        {/* Content */}
        <div className="flex-1 overflow-auto min-h-0">
          {tab === "history" ? (
            history.length === 0 ? (
              <EmptyState
                label={search ? "No matching queries" : "No query history yet"}
                sub="Run queries and they'll appear here"
              />
            ) : (
              <div className="py-1">
                {history.map((entry) => (
                  <HistoryEntry
                    key={entry.id}
                    entry={entry}
                    onLoad={() => loadIntoEditor(entry.sql)}
                    onRun={() => runQuery(entry.sql)}
                    onCopy={() => copySql(entry.sql)}
                    saving={savingHistoryId === entry.id}
                    saveName={saveName}
                    onSaveStart={() => {
                      setSavingHistoryId(entry.id);
                      setSaveName(sqlPreview(entry.sql, 40));
                    }}
                    onSaveNameChange={setSaveName}
                    onSaveCommit={() => commitSaveFromHistory(entry)}
                    onSaveCancel={() => { setSavingHistoryId(null); setSaveName(""); }}
                    onDelete={() => handleDeleteEntry(entry.id)}
                  />
                ))}
              </div>
            )
          ) : saved.length === 0 ? (
            <EmptyState
              label="No saved queries"
              sub="Save queries from history or the editor. Use ${name} for template placeholders."
            />
          ) : (
            <div className="py-1">
              {saved.map((entry) => (
                <SavedEntry
                  key={entry.id}
                  entry={entry}
                  onLoad={() => openSaved(entry.sql, false)}
                  onEdit={() => loadIntoEditor(entry.sql)}
                  onRun={() => openSaved(entry.sql, true)}
                  onCopy={() => copySql(entry.sql)}
                  onUpdate={(name, sql) =>
                    savedQueryUpdate(entry.id, name, sql).then(() => loadSaved())
                  }
                  onDelete={() => handleDeleteSaved(entry.id)}
                />
              ))}
            </div>
          )}
        </div>
      </aside>
    </div>,
    document.body,
  );
}

function TabBtn({
  label,
  icon,
  active,
  onClick,
  count,
}: {
  label: string;
  icon: React.ReactNode;
  active: boolean;
  onClick: () => void;
  count: number;
}) {
  return (
    <button
      onClick={onClick}
      className={`flex items-center gap-2 h-10 px-4 text-[11px] tracking-wider uppercase font-semibold border-b-2 transition-colors ${
        active
          ? "text-accent border-accent"
          : "text-text-3 border-transparent hover:text-text-2"
      }`}
    >
      {icon}
      {label}
      <span
        className={`ml-1 tabular text-[10px] font-normal ${
          active ? "text-accent/70" : "text-text-4"
        }`}
      >
        {count}
      </span>
    </button>
  );
}

function HistoryEntry({
  entry,
  onLoad,
  onRun,
  onCopy,
  saving,
  saveName,
  onSaveStart,
  onSaveNameChange,
  onSaveCommit,
  onSaveCancel,
  onDelete,
}: {
  entry: QueryHistoryRow;
  onLoad: () => void;
  onRun: () => void;
  onCopy: () => void;
  saving: boolean;
  saveName: string;
  onSaveStart: () => void;
  onSaveNameChange: (v: string) => void;
  onSaveCommit: () => void;
  onSaveCancel: () => void;
  onDelete: () => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const preview = sqlPreview(entry.sql, 120);
  const isLong = entry.sql.length > 120;

  return (
    <div className="group border-b border-line-soft hover:bg-hover/50 transition-colors">
      <div className="px-5 py-2.5">
        {/* Meta row */}
        <div className="flex items-center gap-3 mb-1.5">
          {entry.is_error ? (
            <XCircle size={11} weight="fill" className="text-bad shrink-0" />
          ) : (
            <CheckCircle size={11} weight="fill" className="text-ok shrink-0" />
          )}
          <span className="font-mono text-[10px] text-text-4 tabular tracking-wider">
            {formatTimestamp(entry.created_at)}
          </span>
          {!entry.is_error && (
            <>
              <span className="font-mono text-[10px] text-text-4 tabular">
                {entry.row_count} rows
              </span>
              <span className="font-mono text-[10px] text-text-4 tabular">
                {entry.execution_time_ms}ms
              </span>
            </>
          )}
          {entry.database && (
            <span className="font-mono text-[10px] text-text-4 truncate ml-auto">
              {entry.database}
            </span>
          )}
        </div>

        {/* SQL preview */}
        <button
          onClick={onLoad}
          className="w-full text-left"
        >
          <pre className="font-mono text-[12px] text-text leading-relaxed whitespace-pre-wrap break-all">
            {highlightSql(expanded ? entry.sql : preview)}
          </pre>
        </button>

        {entry.is_error && entry.error_message && (
          <div className="mt-1.5 font-mono text-[11px] text-bad/80 truncate">
            {entry.error_message}
          </div>
        )}

        {/* Inline save name input */}
        {saving && (
          <div className="flex items-center gap-1.5 mt-2 animate-fade-in">
            <FloppyDisk size={11} className="text-accent shrink-0" />
            <input
              autoFocus
              value={saveName}
              onChange={(e) => onSaveNameChange(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") onSaveCommit();
                if (e.key === "Escape") onSaveCancel();
              }}
              placeholder="Query name..."
              className="flex-1 min-w-0 font-mono text-[12px] bg-inset border border-accent/50 rounded px-2 h-6 text-text placeholder:text-text-4 focus:border-accent transition-colors"
            />
            <button
              onClick={onSaveCommit}
              className="h-6 px-2.5 rounded bg-accent text-bg text-[10px] font-bold tracking-wider hover:bg-accent-bright transition-colors"
            >
              Save
            </button>
            <button
              onClick={onSaveCancel}
              className="p-1 rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
            >
              <X size={11} weight="bold" />
            </button>
          </div>
        )}

        {/* Actions */}
        {!saving && (
          <div className="flex items-center gap-1 mt-2 opacity-0 group-hover:opacity-100 transition-opacity">
            {isLong && (
              <SmBtn onClick={() => setExpanded(!expanded)}>
                <CaretDown
                  size={10}
                  weight="bold"
                  className={`transition-transform ${expanded ? "rotate-180" : ""}`}
                />
                {expanded ? "Less" : "More"}
              </SmBtn>
            )}
            <SmBtn onClick={onLoad}>
              <PencilSimple size={10} weight="bold" />
              Edit
            </SmBtn>
            <SmBtn onClick={onRun}>
              <Play size={10} weight="fill" />
              Run
            </SmBtn>
            <SmBtn onClick={onCopy}>
              <Copy size={10} />
              Copy
            </SmBtn>
            <SmBtn onClick={onSaveStart}>
              <FloppyDisk size={10} />
              Save
            </SmBtn>
            <div className="ml-auto">
              <SmBtn onClick={onDelete} danger>
                <Trash size={10} />
              </SmBtn>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

function SavedEntry({
  entry,
  onLoad,
  onEdit,
  onRun,
  onCopy,
  onUpdate,
  onDelete,
}: {
  entry: SavedQueryRow;
  onLoad: () => void;
  onEdit: () => void;
  onRun: () => void;
  onCopy: () => void;
  onUpdate: (name: string, sql: string) => Promise<void>;
  onDelete: () => void;
}) {
  const [editing, setEditing] = useState(false);
  const [editName, setEditName] = useState(entry.name);
  const preview = sqlPreview(entry.sql, 160);

  async function save() {
    if (!editName.trim()) return;
    try {
      await onUpdate(editName.trim(), entry.sql);
      setEditing(false);
      toast.success("Updated");
    } catch (e) {
      toast.error(String(e));
    }
  }

  return (
    <div className="group border-b border-line-soft hover:bg-hover/50 transition-colors">
      <div className="px-5 py-2.5">
        {/* Name */}
        <div className="flex items-center gap-2 mb-1.5">
          <FloppyDisk size={11} weight="duotone" className="text-accent shrink-0" />
          {editing ? (
            <div className="flex items-center gap-1.5 flex-1 min-w-0">
              <input
                autoFocus
                value={editName}
                onChange={(e) => setEditName(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") save();
                  if (e.key === "Escape") setEditing(false);
                }}
                className="flex-1 min-w-0 font-mono text-[12px] bg-inset border border-accent/50 rounded px-1.5 h-5.5 text-text focus:border-accent transition-colors"
              />
              <button onClick={save} className="p-0.5 text-ok hover:bg-ok-soft rounded">
                <Check size={11} weight="bold" />
              </button>
              <button
                onClick={() => setEditing(false)}
                className="p-0.5 text-text-3 hover:bg-hover rounded"
              >
                <X size={11} weight="bold" />
              </button>
            </div>
          ) : (
            <span className="text-[12px] font-semibold text-text truncate flex-1 min-w-0">
              {entry.name}
            </span>
          )}
          <span className="font-mono text-[10px] text-text-4 tabular tracking-wider shrink-0">
            {formatTimestamp(entry.updated_at)}
          </span>
        </div>

        {/* SQL preview */}
        <button onClick={onLoad} className="w-full text-left">
          <pre className="font-mono text-[12px] text-text-2 leading-relaxed whitespace-pre-wrap break-all">
            {highlightSql(preview)}
          </pre>
        </button>

        {/* Actions */}
        <div className="flex items-center gap-1 mt-2 opacity-0 group-hover:opacity-100 transition-opacity">
          <SmBtn onClick={onEdit}>
            <PencilSimple size={10} weight="bold" />
            Edit
          </SmBtn>
          <SmBtn onClick={onRun}>
            <Play size={10} weight="fill" />
            Run
          </SmBtn>
          <SmBtn onClick={onCopy}>
            <Copy size={10} />
            Copy
          </SmBtn>
          <SmBtn
            onClick={() => {
              setEditName(entry.name);
              setEditing(true);
            }}
          >
            <PencilSimple size={10} />
            Rename
          </SmBtn>
          <div className="ml-auto">
            <SmBtn onClick={onDelete} danger>
              <Trash size={10} />
            </SmBtn>
          </div>
        </div>
      </div>
    </div>
  );
}

function SaveCurrentButton({
  connId,
  onSaved,
}: {
  connId: string | null;
  onSaved: (row: SavedQueryRow) => void;
}) {
  const queryText = useStore((s) => s.queryText);
  const conn = useStore((s) => s.activeConnection);
  const [naming, setNaming] = useState(false);
  const [name, setName] = useState("");

  async function commit() {
    if (!connId || !name.trim() || !queryText.trim()) return;
    try {
      const row = await savedQueryCreate(connId, name.trim(), queryText.trim(), conn?.database ?? null);
      onSaved(row);
      setNaming(false);
      setName("");
      toast.success("Query saved");
    } catch (e) {
      toast.error(String(e));
    }
  }

  if (naming) {
    return (
      <div className="flex items-center gap-1.5">
        <input
          autoFocus
          value={name}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") commit();
            if (e.key === "Escape") { setNaming(false); setName(""); }
          }}
          placeholder="Query name..."
          className="w-36 font-mono text-[11px] bg-inset border border-accent/50 rounded px-2 h-6 text-text placeholder:text-text-4 focus:border-accent transition-colors"
        />
        <button
          onClick={commit}
          className="h-6 px-2 rounded bg-accent text-bg text-[10px] font-bold tracking-wider hover:bg-accent-bright transition-colors"
        >
          Save
        </button>
        <button
          onClick={() => { setNaming(false); setName(""); }}
          className="p-0.5 rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
        >
          <X size={10} weight="bold" />
        </button>
      </div>
    );
  }

  return (
    <button
      onClick={() => {
        if (!queryText.trim()) {
          toast.error("No query to save");
          return;
        }
        setName(sqlPreview(queryText.trim(), 40));
        setNaming(true);
      }}
      className="flex items-center gap-1.5 h-6 px-2.5 rounded bg-accent-soft text-accent text-[10px] font-semibold tracking-wider uppercase hover:bg-accent-medium transition-colors"
    >
      <Plus size={10} weight="bold" />
      Save Current
    </button>
  );
}

function SmBtn({
  onClick,
  children,
  danger,
}: {
  onClick: () => void;
  children: React.ReactNode;
  danger?: boolean;
}) {
  return (
    <button
      onClick={(e) => {
        e.stopPropagation();
        onClick();
      }}
      className={`flex items-center gap-1 h-5.5 px-2 rounded text-[10px] tracking-wider uppercase transition-colors ${
        danger
          ? "text-text-4 hover:text-bad hover:bg-bad-soft"
          : "text-text-3 hover:text-accent hover:bg-accent-soft"
      }`}
    >
      {children}
    </button>
  );
}

function EmptyState({ label, sub }: { label: string; sub: string }) {
  return (
    <div className="flex flex-col items-center justify-center h-full text-text-3 gap-2 py-20">
      <ClockCounterClockwise size={24} className="text-text-4 mb-2" />
      <span className="text-[12px] font-semibold">{label}</span>
      <span className="text-[11px] text-text-4">{sub}</span>
    </div>
  );
}

function sqlPreview(sql: string, maxLen: number): string {
  const oneLine = sql.replace(/\s+/g, " ").trim();
  if (oneLine.length <= maxLen) return oneLine;
  return oneLine.slice(0, maxLen) + "...";
}

function formatTimestamp(ts: string): string {
  try {
    const d = new Date(ts + "Z");
    const now = new Date();
    const diffMs = now.getTime() - d.getTime();
    const diffMin = Math.floor(diffMs / 60_000);
    if (diffMin < 1) return "just now";
    if (diffMin < 60) return `${diffMin}m ago`;
    const diffHr = Math.floor(diffMin / 60);
    if (diffHr < 24) return `${diffHr}h ago`;
    const diffDays = Math.floor(diffHr / 24);
    if (diffDays < 7) return `${diffDays}d ago`;
    return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
  } catch {
    return ts;
  }
}

const PLACEHOLDER_RE = /\$\{(\w+)\}/g;

function placeholderNames(sql: string): string[] {
  return [...new Set(Array.from(sql.matchAll(PLACEHOLDER_RE), (m) => m[1]))];
}

function SnippetForm({
  sql,
  run,
  onSubmit,
  onCancel,
}: {
  sql: string;
  run: boolean;
  onSubmit: (sql: string) => void;
  onCancel: () => void;
}) {
  const names = placeholderNames(sql);
  const [values, setValues] = useState<Record<string, string>>({});
  const filled = sql.replace(PLACEHOLDER_RE, (_, n: string) => values[n] ?? "");

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        onSubmit(filled);
      }}
      className="shrink-0 px-5 py-3 border-b border-accent/20 bg-accent-faint space-y-2 animate-fade-in"
    >
      <div className="label-eyebrow text-accent/80">Fill in placeholders</div>
      {names.map((n, i) => (
        <label key={n} className="flex items-center gap-3">
          <span className="w-28 shrink-0 font-mono text-[11px] text-text-2 truncate">{n}</span>
          <input
            autoFocus={i === 0}
            value={values[n] ?? ""}
            onChange={(e) => setValues((v) => ({ ...v, [n]: e.target.value }))}
            className="flex-1 min-w-0 h-7 px-2 rounded bg-inset border border-line-soft font-mono text-[12px] text-text focus:border-accent transition-colors"
          />
        </label>
      ))}
      <p className="text-[10px] text-warn leading-relaxed">
        Values are inserted as raw SQL, not escaped. Quote strings yourself, e.g. 'abc'.
      </p>
      <pre className="max-h-32 overflow-auto font-mono text-[11px] text-text-2 leading-relaxed whitespace-pre-wrap break-all bg-inset border border-line-soft rounded px-2 py-1.5">
        {highlightSql(filled)}
      </pre>
      <div className="flex items-center justify-end gap-2">
        <button
          type="button"
          onClick={onCancel}
          className="h-6 px-3 rounded text-[10px] tracking-wider uppercase font-semibold text-text-3 hover:text-text hover:bg-hover transition-colors"
        >
          Cancel
        </button>
        <button
          type="submit"
          className="h-6 px-3 rounded bg-accent text-bg text-[10px] tracking-wider uppercase font-bold hover:bg-accent-bright transition-colors"
        >
          {run ? "Run" : "Insert"}
        </button>
      </div>
    </form>
  );
}
