import { useRef, useState, useEffect } from "react";
import {
  X,
  Table,
  TreeStructure,
  Terminal,
  Plus,
  ChartBar,
  Pulse,
  Broadcast,
  Function as FnIcon,
  Lightning,
  Hash,
  ListBullets,
  PuzzlePiece,
  UserCircle,
  Graph,
  GitDiff,
} from "@phosphor-icons/react";
import type { Icon } from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import type { ObjectKind } from "@/lib/types";

const ICONS: Record<string, Icon> = {
  content: Table,
  structure: TreeStructure,
  query: Terminal,
  chart: ChartBar,
  activity: Pulse,
  erd: Graph,
  "schema-diff": GitDiff,
  notify: Broadcast,
};

const OBJECT_ICONS: Record<ObjectKind, Icon> = {
  function: FnIcon,
  trigger: Lightning,
  sequence: Hash,
  enum: ListBullets,
  extension: PuzzlePiece,
  role: UserCircle,
};

const GLYPHS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!@#$%&*";
const CYCLES_PER_CHAR = 3;
const TICK_MS = 30;

function ScrambleTitle({ title }: { title: string }) {
  const prevRef = useRef(title);
  const [display, setDisplay] = useState(title);

  useEffect(() => {
    if (title === prevRef.current) return;
    prevRef.current = title;

    let resolvedCount = 0;
    let cycleCount = 0;

    const id = setInterval(() => {
      cycleCount++;
      if (cycleCount >= CYCLES_PER_CHAR) {
        resolvedCount++;
        cycleCount = 0;
      }

      if (resolvedCount >= title.length) {
        clearInterval(id);
        setDisplay(title);
        return;
      }

      let out = title.slice(0, resolvedCount);
      for (let i = resolvedCount; i < title.length; i++) {
        out += GLYPHS[Math.floor(Math.random() * GLYPHS.length)];
      }
      setDisplay(out);
    }, TICK_MS);

    return () => clearInterval(id);
  }, [title]);

  return <>{display}</>;
}

export function TabBar() {
  const tabs = useStore((s) => s.tabs);
  const activeTabId = useStore((s) => s.activeTabId);
  const setActiveTab = useStore((s) => s.setActiveTab);
  const removeTab = useStore((s) => s.removeTab);
  const addTab = useStore((s) => s.addTab);

  if (tabs.length === 0) return null;

  return (
    <div className="h-9 shrink-0 flex items-stretch bg-panel border-b border-line-soft overflow-x-auto scrollbar-none pl-2">
      {tabs.map((tab) => {
        const IconCmp = tab.type === "object_detail" && tab.objectKind
          ? OBJECT_ICONS[tab.objectKind] || Terminal
          : ICONS[tab.type] || Terminal;
        const active = tab.id === activeTabId;
        return (
          <div
            key={tab.id}
            className={`group relative flex items-center gap-2.5 pl-4 pr-3 shrink-0 transition-colors cursor-pointer ${
              active
                ? "bg-inset text-text"
                : "text-text-3 hover:text-text-2 hover:bg-panel-2"
            }`}
            onClick={() => setActiveTab(tab.id)}
          >
            {active && (
              <span className="absolute top-0 left-0 right-0 h-[2px] bg-accent" />
            )}
            <IconCmp
              size={12}
              weight={active ? "fill" : "regular"}
              className={active ? "text-accent" : ""}
            />
            <span className="text-body max-w-[200px] truncate font-medium">
              <ScrambleTitle title={tab.title} />
            </span>
            <button
              type="button"
              aria-label={`Close ${tab.title}`}
              onClick={(e) => {
                e.stopPropagation();
                removeTab(tab.id);
              }}
              className={`ml-1.5 p-1 rounded transition-all ${
                active
                  ? "text-text-3 hover:text-text hover:bg-active"
                  : "opacity-0 group-hover:opacity-100 text-text-3 hover:text-text hover:bg-active"
              }`}
            >
              <X size={10} weight="bold" />
            </button>
            {!active && (
              <span className="absolute top-2 bottom-2 right-0 w-px bg-line-soft" />
            )}
          </div>
        );
      })}
      <button
        type="button"
        aria-label="New query tab"
        onClick={() =>
          addTab({ id: `query-${Date.now()}`, type: "query", title: "SQL Query" })
        }
        className="flex items-center justify-center w-10 text-text-3 hover:text-accent hover:bg-panel-2 transition-colors"
      >
        <Plus size={12} weight="bold" />
      </button>
    </div>
  );
}
