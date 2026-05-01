import { useState, useEffect, useCallback, useRef } from "react";
import {
  ArrowsClockwise,
  CircleNotch,
  XCircle,
  Skull,
  Copy,
  CaretDown,
  CaretRight,
  Timer,
} from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import { getServerActivity, cancelBackend, terminateBackend } from "@/lib/commands";
import type { ServerActivity } from "@/lib/types";
import { toast } from "sonner";

const AUTO_INTERVALS = [
  { label: "Off", ms: 0 },
  { label: "2s", ms: 2000 },
  { label: "5s", ms: 5000 },
  { label: "10s", ms: 10000 },
  { label: "30s", ms: 30000 },
];

const STATE_COLORS: Record<string, string> = {
  active: "text-ok",
  idle: "text-text-3",
  "idle in transaction": "text-warn",
  "idle in transaction (aborted)": "text-bad",
  "fastpath function call": "text-info",
  disabled: "text-text-4",
};

function formatDuration(ms: number): string {
  if (ms < 1000) return `${ms}ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(1)}s`;
  if (ms < 3_600_000) {
    const m = Math.floor(ms / 60_000);
    const s = Math.floor((ms % 60_000) / 1000);
    return `${m}m ${s}s`;
  }
  const h = Math.floor(ms / 3_600_000);
  const m = Math.floor((ms % 3_600_000) / 60_000);
  return `${h}h ${m}m`;
}

function formatTimestamp(ts: string | null): string {
  if (!ts) return "\u2014";
  try {
    const d = new Date(ts);
    return d.toLocaleTimeString(undefined, { hour12: false, hour: "2-digit", minute: "2-digit", second: "2-digit" });
  } catch {
    return ts;
  }
}

export function ActiveSessions() {
  const connId = useStore((s) => s.activeConnectionId);
  const [sessions, setSessions] = useState<ServerActivity[]>([]);
  const [loading, setLoading] = useState(true);
  const [autoIdx, setAutoIdx] = useState(2); // default 5s
  const [expanded, setExpanded] = useState<Set<number>>(new Set());
  const [filter, setFilter] = useState<"all" | "active" | "idle" | "idle_tx">("all");
  const timerRef = useRef<ReturnType<typeof setInterval> | null>(null);
  const lastRefresh = useRef<number>(0);

  const load = useCallback(async () => {
    if (!connId) return;
    try {
      const data = await getServerActivity(connId);
      setSessions(data);
      lastRefresh.current = Date.now();
    } catch (e) {
      toast.error(`${e}`);
    } finally {
      setLoading(false);
    }
  }, [connId]);

  useEffect(() => {
    load();
  }, [load]);

  useEffect(() => {
    if (timerRef.current) clearInterval(timerRef.current);
    const ms = AUTO_INTERVALS[autoIdx].ms;
    if (ms > 0) {
      timerRef.current = setInterval(load, ms);
    }
    return () => {
      if (timerRef.current) clearInterval(timerRef.current);
    };
  }, [autoIdx, load]);

  async function handleCancel(pid: number) {
    if (!connId) return;
    try {
      const ok = await cancelBackend(connId, pid);
      toast.success(ok ? `Cancelled query on PID ${pid}` : `Cancel signal sent to PID ${pid} (backend may have already finished)`);
      load();
    } catch (e) {
      toast.error(`${e}`);
    }
  }

  async function handleTerminate(pid: number) {
    if (!connId) return;
    const confirmed = window.confirm(
      `Terminate backend PID ${pid}? This will forcibly close the connection and may leave transactions in an inconsistent state.`
    );
    if (!confirmed) return;
    try {
      const ok = await terminateBackend(connId, pid);
      toast.success(ok ? `Terminated PID ${pid}` : `Terminate signal sent to PID ${pid}`);
      load();
    } catch (e) {
      toast.error(`${e}`);
    }
  }

  function toggleExpand(pid: number) {
    setExpanded((prev) => {
      const next = new Set(prev);
      if (next.has(pid)) next.delete(pid);
      else next.add(pid);
      return next;
    });
  }

  function copyQuery(q: string) {
    navigator.clipboard.writeText(q);
    toast.success("Copied query");
  }

  const filtered = sessions.filter((s) => {
    if (filter === "all") return true;
    if (filter === "active") return s.state === "active";
    if (filter === "idle") return s.state === "idle";
    if (filter === "idle_tx") return s.state?.startsWith("idle in transaction");
    return true;
  });

  const activeCount = sessions.filter((s) => s.state === "active").length;
  const idleCount = sessions.filter((s) => s.state === "idle").length;
  const idleTxCount = sessions.filter((s) => s.state?.startsWith("idle in transaction")).length;

  return (
    <div className="h-full flex flex-col bg-panel overflow-hidden">
      {/* Toolbar */}
      <div className="shrink-0 flex items-center gap-1.5 px-5 h-10 border-b border-line-soft bg-panel relative z-20">
        <button
          onClick={load}
          className="p-1.5 rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
          title="Refresh"
        >
          <ArrowsClockwise size={13} className={loading ? "animate-spin" : ""} />
        </button>

        {/* Auto-refresh picker */}
        <div className="flex items-center gap-1.5 ml-1">
          <Timer size={12} className="text-text-4" />
          <div className="flex items-center rounded border border-line-soft overflow-hidden">
            {AUTO_INTERVALS.map((iv, i) => (
              <button
                key={iv.label}
                onClick={() => setAutoIdx(i)}
                className={`h-6 px-2.5 text-[11px] tracking-wider uppercase font-semibold transition-colors ${
                  autoIdx === i
                    ? "bg-accent-soft text-accent"
                    : "text-text-4 hover:text-text-3 hover:bg-hover"
                }`}
              >
                {iv.label}
              </button>
            ))}
          </div>
        </div>

        <div className="w-px h-4 bg-line-soft mx-2" />

        {/* Filter chips */}
        <div className="flex items-center gap-1">
          <FilterChip
            label={`All ${sessions.length}`}
            active={filter === "all"}
            onClick={() => setFilter("all")}
          />
          <FilterChip
            label={`Active ${activeCount}`}
            active={filter === "active"}
            onClick={() => setFilter("active")}
            tint="text-ok"
          />
          <FilterChip
            label={`Idle ${idleCount}`}
            active={filter === "idle"}
            onClick={() => setFilter("idle")}
          />
          {idleTxCount > 0 && (
            <FilterChip
              label={`Idle in Tx ${idleTxCount}`}
              active={filter === "idle_tx"}
              onClick={() => setFilter("idle_tx")}
              tint="text-warn"
            />
          )}
        </div>

        <div className="ml-auto font-mono text-[11px] text-text-4 tabular tracking-wider shrink-0">
          pg_stat_activity
        </div>
      </div>

      {/* Table */}
      <div className="flex-1 overflow-auto bg-bg">
        {loading && sessions.length === 0 ? (
          <div className="flex items-center justify-center h-full bg-bg">
            <CircleNotch size={18} className="animate-spin text-accent" />
          </div>
        ) : filtered.length === 0 ? (
          <div className="flex flex-col items-center justify-center h-full bg-bg text-text-3 gap-2">
            <span className="text-[12px] tracking-wider uppercase">
              No sessions match filter
            </span>
          </div>
        ) : (
          <table className="w-full border-collapse selectable">
            <thead className="sticky top-0 z-10">
              <tr>
                <Th w="w-8" />
                <Th w="w-16">PID</Th>
                <Th>State</Th>
                <Th>Duration</Th>
                <Th>Database</Th>
                <Th>User</Th>
                <Th>Application</Th>
                <Th>Client</Th>
                <Th>Wait</Th>
                <Th>Query</Th>
                <Th w="w-24" last>Actions</Th>
              </tr>
            </thead>
            <tbody>
              {filtered.map((s) => {
                const isExpanded = expanded.has(s.pid);
                const stateColor = STATE_COLORS[s.state ?? ""] ?? "text-text-3";
                const isActive = s.state === "active";
                const isIdleTx = s.state?.startsWith("idle in transaction") ?? false;
                const hasQuery = !!s.query && s.query !== "";

                return (
                  <SessionRow
                    key={s.pid}
                    session={s}
                    stateColor={stateColor}
                    isActive={isActive}
                    isIdleTx={isIdleTx}
                    hasQuery={hasQuery}
                    isExpanded={isExpanded}
                    onToggle={() => toggleExpand(s.pid)}
                    onCancel={() => handleCancel(s.pid)}
                    onTerminate={() => handleTerminate(s.pid)}
                    onCopyQuery={() => s.query && copyQuery(s.query)}
                  />
                );
              })}
            </tbody>
          </table>
        )}
      </div>

      {/* Footer */}
      <div className="shrink-0 flex items-center justify-between px-5 h-9 border-t border-line-soft bg-panel">
        <span className="font-mono text-[11px] tabular text-text-3">
          {sessions.length} backends
          {activeCount > 0 && (
            <span className="text-ok ml-3">{activeCount} active</span>
          )}
          {idleTxCount > 0 && (
            <span className="text-warn ml-3">{idleTxCount} idle in tx</span>
          )}
        </span>
        {AUTO_INTERVALS[autoIdx].ms > 0 && (
          <span className="font-mono text-[11px] text-text-4 tabular tracking-wider">
            auto-refresh {AUTO_INTERVALS[autoIdx].label}
          </span>
        )}
      </div>
    </div>
  );
}

function SessionRow({
  session: s,
  stateColor,
  isActive,
  isIdleTx,
  hasQuery,
  isExpanded,
  onToggle,
  onCancel,
  onTerminate,
  onCopyQuery,
}: {
  session: ServerActivity;
  stateColor: string;
  isActive: boolean;
  isIdleTx: boolean;
  hasQuery: boolean;
  isExpanded: boolean;
  onToggle: () => void;
  onCancel: () => void;
  onTerminate: () => void;
  onCopyQuery: () => void;
}) {
  return (
    <>
      <tr className="border-b border-line-soft hover:bg-accent-soft/40 transition-colors group">
        {/* Expand toggle */}
        <td className="w-8 text-center cursor-pointer" onClick={onToggle}>
          {hasQuery ? (
            isExpanded ? (
              <CaretDown size={11} weight="bold" className="text-text-3 inline" />
            ) : (
              <CaretRight size={11} weight="bold" className="text-text-3 inline" />
            )
          ) : null}
        </td>
        {/* PID */}
        <td className="px-4 h-8 font-mono text-[12px] text-text tabular">
          {s.pid}
        </td>
        {/* State */}
        <td className="px-4 h-8">
          <div className="flex items-center gap-2">
            <span className={`w-1.5 h-1.5 rounded-full shrink-0 ${
              isActive ? "bg-ok shadow-[0_0_6px_var(--color-ok)] animate-pulse" :
              isIdleTx ? "bg-warn" :
              s.state === "idle" ? "bg-text-4" :
              "bg-text-4"
            }`} />
            <span className={`text-[12px] font-semibold tracking-wider uppercase ${stateColor}`}>
              {s.state ?? "unknown"}
            </span>
          </div>
        </td>
        {/* Duration */}
        <td className="px-4 h-8 font-mono text-[12px] tabular">
          {isActive && s.duration_ms != null ? (
            <span className={s.duration_ms > 30000 ? "text-bad font-semibold" : s.duration_ms > 5000 ? "text-warn" : "text-text"}>
              {formatDuration(s.duration_ms)}
            </span>
          ) : (
            <span className="text-text-4">&mdash;</span>
          )}
        </td>
        {/* Database */}
        <td className="px-4 h-8 font-mono text-[12px] text-info truncate max-w-[120px]">
          {s.database ?? <span className="text-text-4">&mdash;</span>}
        </td>
        {/* User */}
        <td className="px-4 h-8 font-mono text-[12px] text-text truncate max-w-[100px]">
          {s.user ?? <span className="text-text-4">&mdash;</span>}
        </td>
        {/* Application */}
        <td className="px-4 h-8 text-[12px] text-text-2 truncate max-w-[140px]">
          {s.application_name || <span className="text-text-4">&mdash;</span>}
        </td>
        {/* Client */}
        <td className="px-4 h-8 font-mono text-[12px] text-text-3 tabular truncate max-w-[120px]">
          {s.client_addr || <span className="text-text-4">local</span>}
        </td>
        {/* Wait */}
        <td className="px-4 h-8 text-[12px] truncate max-w-[120px]">
          {s.wait_event ? (
            <span className="text-text-2" title={`${s.wait_event_type}: ${s.wait_event}`}>
              {s.wait_event}
            </span>
          ) : (
            <span className="text-text-4">&mdash;</span>
          )}
        </td>
        {/* Query preview */}
        <td className="px-4 h-8 font-mono text-[12px] text-text-2 truncate max-w-[300px] cursor-pointer" onClick={onToggle}>
          {s.query ? (
            <span className="opacity-80">{s.query.slice(0, 100)}</span>
          ) : (
            <span className="text-text-4">&mdash;</span>
          )}
        </td>
        {/* Actions */}
        <td className="px-4 h-8">
          <div className="flex items-center justify-end gap-1 opacity-0 group-hover:opacity-100 transition-opacity">
            {hasQuery && (
              <button
                onClick={onCopyQuery}
                className="p-1 rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
                title="Copy query"
              >
                <Copy size={13} />
              </button>
            )}
            {(isActive || isIdleTx) && (
              <button
                onClick={onCancel}
                className="p-1.5 rounded text-text-3 hover:text-warn hover:bg-warn-soft transition-colors"
                title="Cancel query (pg_cancel_backend)"
              >
                <XCircle size={14} weight="bold" />
              </button>
            )}
            <button
              onClick={onTerminate}
              className="p-1.5 rounded text-text-3 hover:text-bad hover:bg-bad-soft transition-colors"
              title="Terminate backend (pg_terminate_backend)"
            >
              <Skull size={14} weight="bold" />
            </button>
          </div>
        </td>
      </tr>

      {/* Expanded query view */}
      {isExpanded && hasQuery && (
        <tr className="border-b border-line-soft bg-inset">
          <td colSpan={11} className="px-8 py-3">
            <div className="flex items-start gap-3">
              <pre className="flex-1 font-mono text-[12px] text-text whitespace-pre-wrap leading-relaxed break-all">
                {s.query}
              </pre>
              <button
                onClick={onCopyQuery}
                className="shrink-0 p-1.5 rounded text-text-3 hover:text-accent hover:bg-accent-soft transition-colors"
                title="Copy query"
              >
                <Copy size={12} />
              </button>
            </div>
            <div className="flex gap-6 mt-2 text-[11px] text-text-4 font-mono tabular tracking-wider">
              {s.query_start && (
                <span>Started {formatTimestamp(s.query_start)}</span>
              )}
              {s.backend_start && (
                <span>Backend since {formatTimestamp(s.backend_start)}</span>
              )}
              {s.backend_type && (
                <span>{s.backend_type}</span>
              )}
            </div>
          </td>
        </tr>
      )}
    </>
  );
}

function Th({
  children,
  w,
  last,
}: {
  children?: React.ReactNode;
  w?: string;
  last?: boolean;
}) {
  return (
    <th
      className={`px-4 h-9 text-left bg-panel border-b ${
        last ? "" : "border-r"
      } border-line-soft whitespace-nowrap text-[11px] tracking-wider uppercase text-text-3 font-semibold ${w ?? ""}`}
    >
      {children}
    </th>
  );
}

const CHIP_STYLES: Record<string, { active: string; inactive: string }> = {
  default: {
    active: "bg-accent-soft text-accent",
    inactive: "text-text-4 hover:text-text-2 hover:bg-hover",
  },
  "text-ok": {
    active: "bg-ok-soft text-ok",
    inactive: "text-text-4 hover:text-ok hover:bg-ok-soft",
  },
  "text-warn": {
    active: "bg-warn-soft text-warn",
    inactive: "text-text-4 hover:text-warn hover:bg-warn-soft",
  },
  "text-bad": {
    active: "bg-bad-soft text-bad",
    inactive: "text-text-4 hover:text-bad hover:bg-bad-soft",
  },
};

function FilterChip({
  label,
  active,
  onClick,
  tint,
}: {
  label: string;
  active: boolean;
  onClick: () => void;
  tint?: string;
}) {
  const styles = CHIP_STYLES[tint ?? "default"] ?? CHIP_STYLES.default;
  return (
    <button
      onClick={onClick}
      className={`h-6 px-2.5 rounded text-[11px] tracking-wider uppercase font-semibold transition-colors ${
        active ? styles.active : styles.inactive
      }`}
    >
      {label}
    </button>
  );
}
