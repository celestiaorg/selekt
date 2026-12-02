import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Broadcast, Trash, X } from "@phosphor-icons/react";
import { toast } from "sonner";
import { useStore } from "@/lib/store";
import { notifyListen, notifyStop, notifyUnlisten } from "@/lib/commands";
import type { PgNotification } from "@/lib/types";
import { uuidv7 } from "@/lib/uuid";

const MAX_LOG = 1000;

type Entry = PgNotification & { time: Date; seq: number };

const TH =
  "px-4 h-9 text-left bg-panel border-b border-line-soft whitespace-nowrap text-small tracking-wider uppercase text-text-3 font-semibold";

export function NotifyMonitor() {
  const connId = useStore((s) => s.activeConnectionId);
  const [listenId] = useState(() => uuidv7());
  const [input, setInput] = useState("");
  const [channels, setChannels] = useState<string[]>([]);
  const [log, setLog] = useState<Entry[]>([]);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let seq = 0;
    const unlisten = listen<PgNotification>("pg-notification", (e) => {
      if (e.payload.listen_id !== listenId) return;
      const entry = { ...e.payload, time: new Date(), seq: seq++ };
      setLog((l) => [entry, ...l].slice(0, MAX_LOG));
    });
    return () => {
      unlisten.then((f) => f());
      notifyStop(listenId).catch(() => {});
    };
  }, [listenId]);

  const typed = () => input.split(/[\s,]+/).filter(Boolean);

  async function run(fn: () => Promise<void>) {
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  }

  const doListen = () =>
    run(async () => {
      const names = typed().filter((n) => !channels.includes(n));
      if (!connId || names.length === 0) return;
      await notifyListen(connId, listenId, names);
      setChannels((c) => [...c, ...names]);
      setInput("");
    });

  const doUnlisten = (names: string[]) =>
    run(async () => {
      const targets = names.filter((n) => channels.includes(n));
      if (targets.length === 0) return;
      await notifyUnlisten(listenId, targets);
      setChannels((c) => c.filter((n) => !targets.includes(n)));
      setInput("");
    });

  const btn = "h-7 px-3 rounded text-small transition-colors disabled:opacity-40";

  return (
    <div className="h-full flex flex-col bg-panel overflow-hidden">
      <div className="shrink-0 flex items-center gap-2 px-5 h-10 border-b border-line-soft bg-panel">
        <Broadcast size={13} className="text-accent" />
        <input
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && doListen()}
          placeholder="Channel names (comma or space separated)"
          aria-label="Channel names"
          className="flex-1 min-w-0 h-7 px-2.5 rounded border border-line-soft bg-bg text-body font-mono text-text placeholder:text-text-4 outline-none focus:border-accent"
        />
        <button
          onClick={doListen}
          disabled={busy || !input.trim()}
          className={`${btn} font-semibold text-bg bg-accent hover:bg-accent-bright`}
        >
          Listen
        </button>
        <button
          onClick={() => doUnlisten(input.trim() ? typed() : channels)}
          disabled={busy || channels.length === 0}
          className={`${btn} text-text-3 hover:text-text hover:bg-hover`}
          title="Unlisten typed channels, or all when empty"
        >
          Unlisten
        </button>
        <button
          onClick={() => setLog([])}
          disabled={log.length === 0}
          className="p-1.5 rounded text-text-3 hover:text-text hover:bg-hover transition-colors disabled:opacity-40"
          title="Clear log"
          aria-label="Clear log"
        >
          <Trash size={13} />
        </button>
      </div>

      {channels.length > 0 && (
        <div className="shrink-0 flex flex-wrap items-center gap-1.5 px-5 py-2 border-b border-line-soft">
          {channels.map((ch) => (
            <span
              key={ch}
              className="flex items-center gap-1 h-6 pl-2.5 pr-1 rounded bg-accent-soft text-accent font-mono text-small"
            >
              {ch}
              <button
                onClick={() => doUnlisten([ch])}
                disabled={busy}
                className="p-0.5 rounded hover:bg-hover"
                aria-label={`Unlisten ${ch}`}
              >
                <X size={10} weight="bold" />
              </button>
            </span>
          ))}
        </div>
      )}

      <div className="flex-1 overflow-auto bg-bg">
        {log.length === 0 ? (
          <div className="flex items-center justify-center h-full text-body tracking-wider uppercase text-text-3">
            {channels.length ? "Waiting for notifications…" : "Listen on a channel to start"}
          </div>
        ) : (
          <table className="w-full border-collapse selectable">
            <thead className="sticky top-0 z-10">
              <tr>
                <th className={`${TH} border-r w-28`}>Time</th>
                <th className={`${TH} border-r`}>Channel</th>
                <th className={`${TH} border-r`}>Payload</th>
                <th className={`${TH} w-20`}>PID</th>
              </tr>
            </thead>
            <tbody>
              {log.map((n) => (
                <tr key={n.seq} className="border-b border-line-soft align-top hover:bg-hover">
                  <td className="px-4 py-1.5 font-mono text-small text-text-3 tabular whitespace-nowrap">
                    {n.time.toLocaleTimeString()}
                  </td>
                  <td className="px-4 py-1.5 font-mono text-body text-accent whitespace-nowrap">{n.channel}</td>
                  <td className="px-4 py-1.5 font-mono text-body text-text whitespace-pre-wrap break-all">
                    {n.payload}
                  </td>
                  <td className="px-4 py-1.5 font-mono text-small text-text-3 tabular">{n.pid}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      <div className="shrink-0 flex items-center px-5 h-9 border-t border-line-soft bg-panel font-mono text-small tabular text-text-3">
        {log.length} notifications · {channels.length} channels
      </div>
    </div>
  );
}
