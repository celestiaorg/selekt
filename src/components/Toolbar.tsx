import { GearSix, SignOut, MagnifyingGlass, Pulse, ClockCounterClockwise } from "@phosphor-icons/react";
import { AiIcon } from "@/lib/icons";
import { useStore } from "@/lib/store";
import { disconnectDb } from "@/lib/commands";
import { saveWorkspace } from "@/lib/workspace";
import { toast } from "sonner";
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

  async function handleDisconnect() {
    if (conn) {
      const s = useStore.getState();
      const tabs = s.tabs.map(({ queryResult, queryError, suggestedFix, ...rest }) =>
        rest.id === s.activeTabId && rest.type === "query"
          ? { ...rest, query: s.queryText }
          : rest
      );
      saveWorkspace(conn.id, {
        tabs,
        activeTabId: s.activeTabId,
        queryText: s.queryText,
        selectedSchema: s.selectedSchema,
        aiPanelOpen: s.aiPanelOpen,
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
      <div className="w-[78px] shrink-0" />

      {/* Brand mark + connection identity */}
      {conn && (
        <div className="flex items-center gap-5 mr-auto min-w-0 pl-5 pr-5">
          <BrandMark />
          <span className="text-line-strong shrink-0">/</span>
          <div className="flex items-center gap-3.5 min-w-0">
            <span
              className="w-1.5 h-1.5 rounded-full shrink-0 shadow-[0_0_8px_currentColor] bg-accent text-accent"
            />
            <span className="text-[12px] font-semibold text-text truncate tracking-tight">
              {conn.name}
            </span>
            <span className="font-mono text-[11px] text-text-3 truncate tabular">
              {conn.db_type === "sqlite"
                ? conn.file_path ?? conn.database
                : `${conn.user}@${conn.host}:${conn.port}/${conn.database}`}
            </span>
            {conn.db_type !== "sqlite" && conn.ssl_mode !== "disable" && (
              <span className="text-[9px] tracking-wider uppercase text-ok px-2 py-px rounded bg-ok-soft border border-ok/20 shrink-0">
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
          <span className="text-[11px] text-text-3 group-hover:text-text-2 transition-colors">
            Search
          </span>
          <kbd className="text-[11px] text-text-3 bg-panel-2 border border-line rounded px-1.5 py-px">
            ⌘P
          </kbd>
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
          <span className="text-[11px]">AI</span>
          <kbd className="text-[11px] text-text-3 bg-panel-2 border border-line rounded px-1.5 py-px">
            ⌘L
          </kbd>
        </button>

        <IconBtn
          onClick={toggleHistory}
          icon={<ClockCounterClockwise size={14} />}
          title="Query History (⌘Y)"
        />

        {conn?.db_type !== "sqlite" && (
          <IconBtn
            onClick={() =>
              addTab({ id: "activity", type: "activity", title: "Active Sessions" })
            }
            icon={<Pulse size={14} />}
            title="Active Sessions (⇧⌘A)"
          />
        )}

        <div className="w-px h-4 bg-line-soft mx-1" />

        <IconBtn
          onClick={() => setSettingsOpen(true)}
          icon={<GearSix size={14} />}
          title="Settings"
        />
        {conn && (
          <IconBtn
            onClick={handleDisconnect}
            icon={<SignOut size={14} />}
            title="Disconnect"
            danger
          />
        )}
      </div>
    </div>
  );
}

function BrandMark() {
  return (
    <img src={wordmarkSvg} alt="Selekt" className="h-[14px] shrink-0" draggable={false} />
  );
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
        danger
          ? "text-text-3 hover:text-bad hover:bg-bad-soft"
          : "text-text-3 hover:text-text hover:bg-hover"
      }`}
    >
      {icon}
    </button>
  );
}
