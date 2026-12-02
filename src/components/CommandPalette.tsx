import { useState, useRef, useEffect, useMemo, useCallback, createElement } from "react";
import { createPortal } from "react-dom";
import type { Icon } from "@phosphor-icons/react";
import {
  CaretRight,
  Table as TableIcon,
  Eye,
  Function as FnIcon,
  Plus,
  GearSix,
  SignOut,
  Sparkle,
  Pulse,
  ClockCounterClockwise,
  Graph,
  Notebook,
  GitDiff,
  Broadcast,
  Keyboard,
} from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import { disconnectDb } from "@/lib/commands";
import { saveWorkspace } from "@/lib/workspace";
import { AiIcon } from "@/lib/icons";
import { toast } from "sonner";
import { aiActions, promptText } from "@/lib/ai-actions";
import { uuidv7 } from "@/lib/uuid";

type ResultKind = "ai" | "table" | "view" | "function" | "command" | "prompt";

interface ResultItem {
  id: string;
  kind: ResultKind;
  label: string;
  hint?: string;
  icon?: Icon;
  run: () => void;
}

const PROMPT_LIBRARY: { label: string; expand: string }[] = [
  { label: "Write a SELECT query for...", expand: "Write a SELECT query for " },
  { label: "Explain my current query", expand: "Explain my current query" },
  { label: "Optimize my current query", expand: "Optimize my current query" },
  { label: "Fix the error in my query", expand: "Fix the error in my query" },
  { label: "Suggest a JOIN between tables", expand: "Suggest a JOIN between " },
];

export function CommandPalette() {
  const open = useStore((s) => s.commandOpen);
  const setOpen = useStore((s) => s.setCommandOpen);

  const tables = useStore((s) => s.tables);
  const functions = useStore((s) => s.functions);
  const schema = useStore((s) => s.selectedSchema);
  const addTab = useStore((s) => s.addTab);
  const setSettingsOpen = useStore((s) => s.setSettingsOpen);
  const setActiveConnection = useStore((s) => s.setActiveConnection);
  const conn = useStore((s) => s.activeConnection);
  const setAiPanelOpen = useStore((s) => s.setAiPanelOpen);
  const setHistoryOpen = useStore((s) => s.setHistoryOpen);

  const [input, setInput] = useState("");
  const [active, setActive] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const itemRefs = useRef<(HTMLButtonElement | null)[]>([]);

  useEffect(() => {
    if (open) {
      // eslint-disable-next-line react-hooks/set-state-in-effect
      setInput("");
      setActive(0);
      const t = window.setTimeout(() => inputRef.current?.focus(), 30);
      return () => window.clearTimeout(t);
    }
  }, [open]);

  const handleDisconnect = useCallback(async () => {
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
      });
      try {
        await disconnectDb(conn.id);
      } catch {
        /* ignore */
      }
      setActiveConnection(null);
      setOpen(false);
      toast.success("Disconnected");
    }
  }, [conn, setActiveConnection, setOpen]);

  const newQueryTab = useCallback(() => {
    addTab({ id: `query-${uuidv7()}`, type: "query", title: "SQL Query" });
    setOpen(false);
  }, [addTab, setOpen]);

  const onChangeInput = useCallback((v: string) => {
    setInput(v);
    setActive(0);
  }, []);

  const results: ResultItem[] = useMemo(() => {
    const q = input.trim().toLowerCase();
    const items: ResultItem[] = [];

    const matchTables = tables
      .filter((t) => t.table_type === "BASE TABLE" && (!q || t.name.toLowerCase().includes(q)))
      .slice(0, 6);
    const matchViews = tables
      .filter((t) => t.table_type === "VIEW" && (!q || t.name.toLowerCase().includes(q)))
      .slice(0, 4);
    const matchFns = functions.filter((f) => !q || f.name.toLowerCase().includes(q)).slice(0, 4);

    matchTables.forEach((t) =>
      items.push({
        id: `tbl-${t.name}`,
        kind: "table",
        label: t.name,
        hint: schema,
        run: () => {
          addTab({
            id: `content-${schema}-${t.name}`,
            type: "content",
            title: t.name,
            schema,
            table: t.name,
          });
          setOpen(false);
        },
      }),
    );
    matchViews.forEach((v) =>
      items.push({
        id: `view-${v.name}`,
        kind: "view",
        label: v.name,
        hint: schema,
        run: () => {
          addTab({
            id: `content-${schema}-${v.name}`,
            type: "content",
            title: v.name,
            schema,
            table: v.name,
          });
          setOpen(false);
        },
      }),
    );
    matchFns.forEach((f) =>
      items.push({
        id: `fn-${f.name}-${f.arguments}`,
        kind: "function",
        label: f.name,
        hint: f.return_type,
        run: () => setOpen(false),
      }),
    );

    const commands: ResultItem[] = [
      {
        id: "cmd-ai-panel",
        kind: "command",
        label: "Open AI Panel",
        hint: "⌘L",
        icon: AiIcon,
        run: () => {
          setAiPanelOpen(true);
          setOpen(false);
        },
      },
      {
        id: "cmd-new-query",
        kind: "command",
        label: "New Query",
        hint: "⌘T",
        icon: Plus,
        run: newQueryTab,
      },
      {
        id: "cmd-query-history",
        kind: "command",
        label: "Query History",
        hint: "⌘Y",
        icon: ClockCounterClockwise,
        run: () => {
          setHistoryOpen(true);
          setOpen(false);
        },
      },
      ...(conn?.db_type !== "sqlite"
        ? [
            {
              id: "cmd-active-sessions",
              kind: "command" as const,
              label: "Active Sessions",
              hint: "⇧⌘A",
              icon: Pulse,
              run: () => {
                addTab({
                  id: "activity",
                  type: "activity",
                  title: "Active Sessions",
                });
                setOpen(false);
              },
            },
            {
              id: "cmd-notify-monitor",
              kind: "command" as const,
              label: "LISTEN/NOTIFY Monitor",
              icon: Broadcast,
              run: () => {
                addTab({ id: "notify", type: "notify", title: "Notifications" });
                setOpen(false);
              },
            },
          ]
        : []),
      {
        id: "cmd-erd",
        kind: "command",
        label: "ER Diagram",
        hint: schema,
        icon: Graph,
        run: () => {
          addTab({ id: `erd-${schema}`, type: "erd", title: `ERD: ${schema}`, schema });
          setOpen(false);
        },
      },
      {
        id: "cmd-reports",
        kind: "command",
        label: "Reports",
        icon: Notebook,
        run: () => {
          addTab({ id: "reports", type: "reports", title: "Reports" });
          setOpen(false);
        },
      },
      {
        id: "cmd-schema-diff",
        kind: "command",
        label: "Schema Diff",
        icon: GitDiff,
        run: () => {
          addTab({ id: "schema-diff", type: "schema-diff", title: "Schema Diff" });
          setOpen(false);
        },
      },
      {
        id: "cmd-shortcuts",
        kind: "command",
        label: "Keyboard Shortcuts",
        hint: "⌘/",
        icon: Keyboard,
        run: () => {
          useStore.getState().setShortcutsOpen(true);
          setOpen(false);
        },
      },
      {
        id: "cmd-settings",
        kind: "command",
        label: "Open Settings",
        hint: "⌘,",
        icon: GearSix,
        run: () => {
          setSettingsOpen(true);
          setOpen(false);
        },
      },
      {
        id: "cmd-disconnect",
        kind: "command",
        label: "Disconnect",
        hint: conn?.name ?? "",
        icon: SignOut,
        run: handleDisconnect,
      },
      ...(
        [
          ["schema-health", "AI: Schema health check", () => aiActions.schemaHealthCheck(schema)],
          [
            "migration",
            "AI: Write migration…",
            async () => {
              const d = await promptText("Describe the migration", "e.g. add soft delete to orders");
              if (d) aiActions.writeMigration(d);
            },
          ],
          ["document-schema", "AI: Document schema", () => aiActions.documentSchema(schema)],
          [
            "search-data",
            "AI: Search all data…",
            async () => {
              const term = await promptText(`Search all data in ${schema}`, "Search term");
              if (term) aiActions.searchAllData(schema, term);
            },
          ],
        ] as const
      ).map(([id, label, action]): ResultItem => ({
        id: `cmd-ai-${id}`,
        kind: "command",
        label,
        icon: Sparkle,
        run: () => {
          setOpen(false);
          action();
        },
      })),
    ];
    commands.filter((c) => !q || c.label.toLowerCase().includes(q)).forEach((c) => items.push(c));

    return items;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [input, tables, functions, schema, conn]);

  useEffect(() => {
    itemRefs.current[active]?.scrollIntoView({ block: "nearest" });
  }, [active]);

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      setOpen(false);
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      setActive((a) => Math.min(a + 1, results.length - 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((a) => Math.max(a - 1, 0));
    } else if (e.key === "Enter") {
      e.preventDefault();
      results[active]?.run();
    } else if (e.key === "Tab") {
      e.preventDefault();
      setActive((a) => (a + 1) % Math.max(1, results.length));
    } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "t") {
      e.preventDefault();
      newQueryTab();
    } else if ((e.metaKey || e.ctrlKey) && e.key === ",") {
      e.preventDefault();
      setSettingsOpen(true);
      setOpen(false);
    }
  };

  if (!open) return null;

  return createPortal(
    <div
      className="fixed inset-0 z-50 flex items-start justify-center pt-[12vh] px-4"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) setOpen(false);
      }}
    >
      <div className="absolute inset-0 bg-bg/70 backdrop-blur-md" />

      <div
        className="relative w-full max-w-[680px] max-h-[68vh] flex flex-col rounded-md border border-line bg-panel shadow-[0_24px_72px_rgba(0,0,0,0.55)] animate-scale-in overflow-hidden"
        onKeyDown={onKeyDown}
      >
        <div className="grain" />

        <div className="flex items-center justify-between px-4 h-7 bg-inset border-b border-line-soft">
          <div className="flex items-center gap-2.5 label-eyebrow text-accent/80">
            <span className="w-1.5 h-1.5 rounded-full bg-accent animate-pulse" />
            SELEKT · COMMAND
          </div>
          <div className="flex items-center gap-4 text-text-4 text-tiny tabular tracking-wider">
            <span>esc</span>
            <span>↵ run</span>
          </div>
        </div>

        <div className="relative flex items-center px-6 h-14 border-b border-line">
          <span className="text-accent text-base mr-4 select-none">›</span>
          <input
            ref={inputRef}
            value={input}
            onChange={(e) => onChangeInput(e.target.value)}
            placeholder="Search tables, views, commands..."
            className="flex-1 min-w-0 bg-transparent border-0 outline-none text-[15px] text-text placeholder:text-text-4 caret-accent"
            spellCheck={false}
            autoComplete="off"
          />
        </div>

        <div className="overflow-y-auto max-h-[50vh] py-2">
          {results.length === 0 ? (
            <div className="px-6 py-12 text-center text-text-3 text-body">No matches found.</div>
          ) : (
            <SectionedList items={results} activeIndex={active} setActive={setActive} itemRefs={itemRefs} />
          )}
        </div>
      </div>
    </div>,
    document.body,
  );
}

function SectionedList({
  items,
  activeIndex,
  setActive,
  itemRefs,
}: {
  items: ResultItem[];
  activeIndex: number;
  setActive: (i: number) => void;
  itemRefs: React.MutableRefObject<(HTMLButtonElement | null)[]>;
}) {
  const groups: Record<string, { title: string; items: { item: ResultItem; idx: number }[] }> = {};
  const order: ResultKind[] = ["ai", "table", "view", "function", "command", "prompt"];
  const titleFor: Record<ResultKind, string> = {
    ai: "ASK AI",
    table: "TABLES",
    view: "VIEWS",
    function: "FUNCTIONS",
    command: "COMMANDS",
    prompt: "SUGGESTED PROMPTS",
  };

  items.forEach((item, idx) => {
    if (!groups[item.kind]) groups[item.kind] = { title: titleFor[item.kind], items: [] };
    groups[item.kind].items.push({ item, idx });
  });

  return (
    <>
      {order
        .filter((k) => groups[k])
        .map((k) => (
          <div key={k} className="mb-1.5">
            <div className="px-6 pt-3 pb-2 label-eyebrow">{groups[k].title}</div>
            {groups[k].items.map(({ item, idx }) => (
              <ResultRow
                key={item.id}
                item={item}
                active={idx === activeIndex}
                onHover={() => setActive(idx)}
                buttonRef={(el) => {
                  itemRefs.current[idx] = el;
                }}
              />
            ))}
          </div>
        ))}
    </>
  );
}

function ResultRow({
  item,
  active,
  onHover,
  buttonRef,
}: {
  item: ResultItem;
  active: boolean;
  onHover: () => void;
  buttonRef: (el: HTMLButtonElement | null) => void;
}) {
  const tint = tintFor(item.kind);
  const isDuotone = item.kind === "table" || item.kind === "view" || item.kind === "function";
  const weight = item.kind === "ai" ? "fill" : isDuotone ? "duotone" : "regular";
  const iconNode = createElement(item.icon ?? defaultIconFor(item.kind), {
    size: 14,
    weight,
    className: `shrink-0 ${tint}`,
  });
  return (
    <button
      ref={buttonRef}
      onMouseMove={onHover}
      onClick={item.run}
      className={`group relative w-full flex items-center gap-3.5 pl-6 pr-5 h-9 text-left transition-colors ${
        active ? "bg-accent-soft text-text" : "text-text hover:bg-hover/60"
      }`}
    >
      {active && <span className="absolute left-0 top-0 bottom-0 w-[2px] bg-accent" />}
      {iconNode}
      <span className="text-body-lg truncate flex-1 min-w-0">{item.label}</span>
      {item.hint &&
        (/[⌘⇧⌥⌃↵]/.test(item.hint) ? (
          <kbd className="text-small text-text-3 bg-panel-2 border border-line rounded px-1.5 py-px shrink-0 ml-3">
            {item.hint}
          </kbd>
        ) : (
          <span className="text-tiny text-text-4 tracking-wider uppercase tabular shrink-0 pl-3">{item.hint}</span>
        ))}
      <CaretRight
        size={10}
        weight="bold"
        className={`shrink-0 ml-2 transition-all ${
          active
            ? "text-accent translate-x-0"
            : "text-text-4 -translate-x-1 opacity-0 group-hover:opacity-100 group-hover:translate-x-0"
        }`}
      />
    </button>
  );
}

function defaultIconFor(k: ResultKind): Icon {
  switch (k) {
    case "ai":
      return AiIcon;
    case "table":
      return TableIcon;
    case "view":
      return Eye;
    case "function":
      return FnIcon;
    case "prompt":
      return Sparkle;
    case "command":
    default:
      return CaretRight;
  }
}

function tintFor(k: ResultKind) {
  switch (k) {
    case "ai":
      return "text-accent";
    case "table":
      return "text-info";
    case "view":
      return "text-type-bool";
    case "function":
      return "text-ok";
    case "prompt":
      return "text-accent";
    case "command":
    default:
      return "text-text-3";
  }
}
