import { useEffect } from "react";
import { createPortal } from "react-dom";
import { X } from "@phosphor-icons/react";
import { useStore } from "@/lib/store";

const SHORTCUTS: { group: string; items: [keys: string, label: string][] }[] = [
  {
    group: "Global",
    items: [
      ["⌘P", "Command palette"],
      ["⌘/", "Keyboard shortcuts (outside the editor)"],
      ["⇧⌘/", "Keyboard shortcuts (anywhere)"],
      ["⌘,", "Settings"],
      ["⌘N", "New window"],
      ["⌘T", "New query tab"],
      ["⌘W", "Close tab"],
      ["⌘← / ⌘→", "Previous / next tab (outside text fields)"],
      ["⌘L", "Toggle AI panel"],
      ["⌘Y", "Toggle query history"],
      ["⇧⌘A", "Active sessions (PostgreSQL)"],
    ],
  },
  {
    group: "SQL Editor",
    items: [
      ["⌘↵", "Run query (or selection)"],
      ["⌘I", "Generate SQL from natural language"],
      ["⌘K", "AI inline edit of line / selection"],
      ["⌘Y", "Accept AI inline edit"],
      ["⇧⌘Y", "Reject AI inline edit"],
      ["Tab", "Accept autocomplete / AI ghost text"],
      ["Esc", "Dismiss AI ghost text / close popups"],
      ["⌃Space", "Trigger autocomplete"],
      ["⌘/", "Toggle line comment"],
      ["⌘F", "Find"],
      ["⌘D", "Select next occurrence"],
      ["⌥↑ / ⌥↓", "Move line up / down"],
      ["⇧⌥↑ / ⇧⌥↓", "Copy line up / down"],
      ["⇧⌘K", "Delete line"],
      ["⌘] / ⌘[", "Indent / dedent"],
      ["⌘Z / ⇧⌘Z", "Undo / redo"],
    ],
  },
  {
    group: "Prompts & Palette",
    items: [
      ["↵", "Submit (Generate bar, ⌘K input, palette)"],
      ["Esc", "Close (Generate bar, ⌘K input, palette, panels)"],
      ["↑ / ↓ / Tab", "Move through palette results"],
    ],
  },
  {
    group: "Data & Sidebar",
    items: [
      ["⌘F", "Toggle table filter"],
      ["⌘-click", "Add row / sidebar item to selection"],
      ["⇧-click", "Select a range of rows"],
      ["Esc", "Clear sidebar selection"],
    ],
  },
  {
    group: "Connection Form",
    items: [
      ["↵", "Test connection"],
      ["⌘↵", "Save & connect"],
    ],
  },
];

export function ShortcutsModal() {
  const open = useStore((s) => s.shortcutsOpen);
  const setOpen = useStore((s) => s.setShortcutsOpen);

  useEffect(() => {
    if (!open) return;
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") setOpen(false);
    }
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [open, setOpen]);

  if (!open) return null;

  return createPortal(
    <div
      className="fixed inset-0 z-50 flex items-start justify-center pt-[8vh] px-4"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) setOpen(false);
      }}
    >
      <div className="absolute inset-0 bg-bg/70 backdrop-blur-md pointer-events-none" />
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Keyboard shortcuts"
        className="relative w-full max-w-[720px] max-h-[80vh] flex flex-col rounded-md border border-line bg-panel shadow-[0_24px_72px_rgba(0,0,0,0.55)] animate-scale-in overflow-hidden"
      >
        <div className="shrink-0 flex items-center justify-between px-5 h-11 border-b border-line-soft bg-inset">
          <span className="label-eyebrow text-accent/80">KEYBOARD SHORTCUTS</span>
          <button
            onClick={() => setOpen(false)}
            className="p-1.5 rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
            aria-label="Close"
          >
            <X size={13} />
          </button>
        </div>
        <div className="overflow-y-auto px-5 py-4 grid grid-cols-2 gap-x-8 gap-y-5">
          {SHORTCUTS.map((g) => (
            <section key={g.group}>
              <div className="label-eyebrow text-text-3 mb-2">{g.group}</div>
              {g.items.map(([keys, label]) => (
                <div key={g.group + keys + label} className="flex items-center justify-between gap-3 h-7">
                  <span className="text-[12px] text-text-2 truncate">{label}</span>
                  <kbd className="shrink-0 text-[11px] text-text-3 bg-panel-2 border border-line rounded px-1.5 py-px">
                    {keys}
                  </kbd>
                </div>
              ))}
            </section>
          ))}
        </div>
      </div>
    </div>,
    document.body,
  );
}
