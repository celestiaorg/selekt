import { useState, useRef, useEffect } from "react";
import {
  GearSix,
  SignOut,
  MagnifyingGlass,
  Pulse,
  ClockCounterClockwise,
  ArrowsLeftRight,
  DownloadSimple,
  UploadSimple,
  Database,
} from "@phosphor-icons/react";
import { AiIcon } from "@/lib/icons";
import { useStore } from "@/lib/store";
import { disconnectDb, getConnectionPassword, isMac, pgDumpBackup, pgRestoreBackup } from "@/lib/commands";
import { saveWorkspace } from "@/lib/workspace";
import { toast } from "sonner";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import wordmarkSvg from "@/assets/selekt-wordmark.svg";

export function Toolbar() {
  const conn = useStore((s) => s.activeConnection);
  const setConn = useStore((s) => s.setActiveConnection);
  const setSettingsOpen = useStore((s) => s.setSettingsOpen);
  const setCommandOpen = useStore((s) => s.setCommandOpen);
  const addTab = useStore((s) => s.addTab);
  const aiPanelOpen = useStore((s) => s.aiPanelOpen);
  const toggleAiPanel = useStore((s) => s.toggleAiPanel);
  const toggleHistory = useStore((s) => s.toggleHistory);
  const toggleSidebarsSwapped = useStore((s) => s.toggleSidebarsSwapped);

  async function handleDisconnect() {
    if (conn) {
      const s = useStore.getState();
      const tabs = s.tabs.map(({ queryResult, queryError, suggestedFix, ...rest }) =>
        rest.id === s.activeTabId && rest.type === "query" ? { ...rest, query: s.queryText } : rest,
      );
      saveWorkspace(conn.id, {
        tabs,
        activeTabId: s.activeTabId,
        queryText: s.queryText,
        selectedSchema: s.selectedSchema,
        aiPanelOpen: s.aiPanelOpen,
        sidebarsSwapped: s.sidebarsSwapped,
      });
      try {
        await disconnectDb(conn.id);
      } catch {
        /* ignore */
      }
      setConn(null);
      toast.success("Disconnected");
    }
  }

  return (
    <div
      className="drag-region h-11 shrink-0 flex items-center bg-panel border-b border-line-soft relative"
      onMouseDown={(e) => {
        if ((e.target as HTMLElement).closest(".no-drag")) return;
        getCurrentWindow().startDragging();
      }}
    >
      <div className="grain" />

      {/* macOS traffic light gutter */}
      {isMac && <div className="w-[78px] shrink-0" />}

      {/* Brand mark + connection identity */}
      {conn && (
        <div className="flex items-center gap-5 mr-auto min-w-0 pl-5 pr-5">
          <BrandMark />
          <span className="text-line-strong shrink-0">/</span>
          <div className="flex items-center gap-3.5 min-w-0">
            <span className="w-1.5 h-1.5 rounded-full shrink-0 shadow-[0_0_8px_currentColor] bg-accent text-accent" />
            <span className="text-body font-semibold text-text truncate tracking-tight">{conn.name}</span>
            <span className="font-mono text-small text-text-3 truncate tabular">
              {conn.db_type === "sqlite"
                ? (conn.file_path ?? conn.database)
                : `${conn.user}@${conn.host}:${conn.port}/${conn.database}`}
            </span>
            {conn.db_type !== "sqlite" && conn.ssl_mode !== "disable" && (
              <span className="text-tiny tracking-wider uppercase text-ok px-2 py-px rounded bg-ok-soft border border-ok/20 shrink-0">
                SSL
              </span>
            )}
          </div>
        </div>
      )}

      {!conn && (
        <div className="flex items-center mr-auto pl-5">
          <BrandMark />
        </div>
      )}

      {/* Actions */}
      <div className="no-drag flex items-center gap-2 pr-5 shrink-0">
        <button
          onClick={() => setCommandOpen(true)}
          className="group flex items-center gap-2.5 h-7 pl-3 pr-2.5 rounded border border-line-soft bg-inset hover:border-line-strong hover:bg-hover transition-all"
          title="Open command palette"
        >
          <MagnifyingGlass size={12} className="text-text-3 group-hover:text-accent transition-colors" />
          <span className="text-small text-text-3 group-hover:text-text-2 transition-colors">Search</span>
          <kbd className="text-small text-text-3 bg-panel-2 border border-line rounded px-1.5 py-px">⌘P</kbd>
        </button>

        <button
          onClick={toggleAiPanel}
          className={`group flex items-center gap-2 h-7 px-2.5 rounded border transition-all ${
            aiPanelOpen
              ? "border-accent/40 bg-accent-soft text-accent"
              : "border-line-soft bg-inset hover:border-line-strong hover:bg-hover text-text-3 hover:text-accent"
          }`}
          title="Toggle AI panel (⌘L)"
        >
          <AiIcon size={12} weight="fill" />
          <span className="text-small">AI</span>
          <kbd className="text-small text-text-3 bg-panel-2 border border-line rounded px-1.5 py-px">⌘L</kbd>
        </button>

        <IconBtn onClick={toggleSidebarsSwapped} icon={<ArrowsLeftRight size={14} />} title="Swap sidebars" />

        <IconBtn onClick={toggleHistory} icon={<ClockCounterClockwise size={14} />} title="Query History (⌘Y)" />

        {conn?.db_type !== "sqlite" && (
          <IconBtn
            onClick={() => addTab({ id: "activity", type: "activity", title: "Active Sessions" })}
            icon={<Pulse size={14} />}
            title="Active Sessions (Shift+Cmd+A)"
          />
        )}

        {conn?.db_type !== "sqlite" && <BackupMenu conn={conn!} />}

        <div className="w-px h-4 bg-line-soft mx-1" />

        <IconBtn onClick={() => setSettingsOpen(true)} icon={<GearSix size={14} />} title="Settings" />
        {conn && <IconBtn onClick={handleDisconnect} icon={<SignOut size={14} />} title="Disconnect" danger />}
      </div>
    </div>
  );
}

// `dumping contents of table "public.orders"` → `Dumping orders`
function shortProgress(line: string) {
  const s = line
    .replace(/^dumping contents of table /, "Dumping ")
    .replace(/^processing data for table /, "Loading ")
    .replace("user-defined ", "")
    .replace(/"(?:public\.)?([^"]*)"/g, "$1");
  return s.charAt(0).toUpperCase() + s.slice(1);
}

function BackupMenu({ conn }: { conn: import("@/lib/types").ConnectionConfig }) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    function onClick(e: MouseEvent) {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    }
    document.addEventListener("mousedown", onClick);
    return () => document.removeEventListener("mousedown", onClick);
  }, [open]);

  async function getPassword() {
    try {
      return await getConnectionPassword(conn.id);
    } catch {
      return conn.password || "";
    }
  }

  async function withProgress(label: string, task: (pw: string) => Promise<string>) {
    setOpen(false);
    setBusy(true);
    const id = `pg-tool-${Date.now()}`;
    const unlisten = await listen<string>("pg-tool-progress", ({ payload }) =>
      toast.loading(label, { id, description: shortProgress(payload), classNames: { description: "truncate" } }),
    );
    try {
      toast.success(await task(await getPassword()), { id, description: undefined });
    } catch (e) {
      toast.error(String(e), { id, description: undefined });
    } finally {
      unlisten();
      setBusy(false);
    }
  }

  const handleBackup = (format: string, schemaOnly: boolean) =>
    withProgress(`Backing up ${conn.database}…`, (pw) =>
      pgDumpBackup(conn.host, conn.port, conn.database, conn.user, pw, format, schemaOnly),
    );

  const handleRestore = () =>
    withProgress(`Restoring into ${conn.database}…`, (pw) =>
      pgRestoreBackup(conn.host, conn.port, conn.database, conn.user, pw),
    );

  return (
    <div ref={ref} className="relative">
      <button
        onClick={() => setOpen(!open)}
        disabled={busy}
        title="Backup / Restore"
        className={`p-1.5 rounded transition-colors ${
          open ? "text-accent bg-accent-soft" : "text-text-3 hover:text-text hover:bg-hover"
        } ${busy ? "opacity-50" : ""}`}
      >
        <Database size={14} />
      </button>
      {open && (
        <div className="absolute right-0 top-full mt-1 z-50 min-w-52 whitespace-nowrap will-change-transform rounded border border-line bg-panel-2 shadow-[0_12px_36px_rgba(0,0,0,0.5)] overflow-hidden animate-scale-in">
          <div className="px-3 py-2 border-b border-line-soft">
            <span className="text-tiny tracking-wider uppercase text-text-3 font-semibold">Backup</span>
          </div>
          <button
            onClick={() => handleBackup("plain", false)}
            className="w-full flex items-center gap-2.5 px-3 py-2 text-small text-text-2 hover:bg-hover hover:text-text transition-colors"
          >
            <DownloadSimple size={12} /> Export as SQL
          </button>
          <button
            onClick={() => handleBackup("custom", false)}
            className="w-full flex items-center gap-2.5 px-3 py-2 text-small text-text-2 hover:bg-hover hover:text-text transition-colors"
          >
            <DownloadSimple size={12} /> Export Compressed (.dump)
          </button>
          <button
            onClick={() => handleBackup("plain", true)}
            className="w-full flex items-center gap-2.5 px-3 py-2 text-small text-text-3 hover:bg-hover hover:text-text transition-colors"
          >
            <DownloadSimple size={12} /> Schema Only (SQL)
          </button>
          <div className="px-3 py-2 border-t border-line-soft">
            <span className="text-tiny tracking-wider uppercase text-text-3 font-semibold">Restore</span>
          </div>
          <button
            onClick={handleRestore}
            className="w-full flex items-center gap-2.5 px-3 py-2 text-small text-text-2 hover:bg-hover hover:text-text transition-colors"
          >
            <UploadSimple size={12} /> Restore from File
          </button>
        </div>
      )}
    </div>
  );
}

function BrandMark() {
  return <img src={wordmarkSvg} alt="Selekt" className="h-[14px] shrink-0" draggable={false} />;
}

function IconBtn({
  onClick,
  icon,
  title,
  danger,
}: {
  onClick: () => void;
  icon: React.ReactNode;
  title: string;
  danger?: boolean;
}) {
  return (
    <button
      onClick={onClick}
      title={title}
      className={`p-1.5 rounded transition-colors ${
        danger ? "text-text-3 hover:text-bad hover:bg-bad-soft" : "text-text-3 hover:text-text hover:bg-hover"
      }`}
    >
      {icon}
    </button>
  );
}
