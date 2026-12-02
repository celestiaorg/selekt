import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { CaretDown, Check, MagnifyingGlass } from "@phosphor-icons/react";

export type SelectOption = string | { value: string; label: string };

const norm = (o: SelectOption) => (typeof o === "string" ? { value: o, label: o } : o);

/**
 * Form dropdown sharing the ModelPicker menu look. Shows a search box for long
 * lists; with `allowCustom`, Enter on unmatched text picks the typed value.
 */
export function Select({
  value,
  onChange,
  options,
  placeholder = "Select…",
  allowCustom = false,
  mono = false,
  className = "form-input w-full",
  ariaLabel,
}: {
  value: string;
  onChange: (v: string) => void;
  options: SelectOption[];
  placeholder?: string;
  allowCustom?: boolean;
  mono?: boolean;
  className?: string;
  ariaLabel?: string;
}) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const [pos, setPos] = useState<React.CSSProperties>({});
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  const all = options.map(norm);
  const searchable = allowCustom || all.length > 8;
  const q = query.trim().toLowerCase();
  const rows = q ? all.filter((o) => `${o.label} ${o.value}`.toLowerCase().includes(q)) : all;
  const typed = query.trim();
  const custom = allowCustom && typed && !all.some((o) => o.value === typed);
  const count = rows.length + (custom ? 1 : 0);
  const current = all.find((o) => o.value === value);

  useEffect(() => {
    if (!open) return;
    function onDown(e: MouseEvent) {
      const t = e.target as Node;
      if (!triggerRef.current?.contains(t) && !menuRef.current?.contains(t)) setOpen(false);
    }
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  }, [open]);

  useEffect(() => {
    listRef.current?.querySelector('[data-active="true"]')?.scrollIntoView({ block: "nearest" });
  }, [active, open]);

  function toggle() {
    if (!open) {
      const r = triggerRef.current!.getBoundingClientRect();
      const margin = 8;
      const width = Math.min(Math.max(r.width, 200), window.innerWidth - 2 * margin);
      const left = Math.min(Math.max(r.left, margin), window.innerWidth - width - margin);
      const below = window.innerHeight - r.bottom - margin - 4;
      const above = r.top - margin - 4;
      const up = below < 200 && above > below;
      const maxHeight = Math.min(300, up ? above : below);
      setPos(
        up
          ? { left, width, maxHeight, bottom: window.innerHeight - r.top + 4 }
          : { left, width, maxHeight, top: r.bottom + 4 },
      );
      setQuery("");
      setActive(
        Math.max(
          0,
          all.findIndex((o) => o.value === value),
        ),
      );
      requestAnimationFrame(() => menuRef.current?.querySelector<HTMLElement>("input, [role=listbox]")?.focus());
    }
    setOpen(!open);
  }

  function pick(v: string) {
    onChange(v);
    setOpen(false);
    triggerRef.current?.focus();
  }

  function onKeyDown(e: React.KeyboardEvent) {
    if (e.key === "Escape") {
      e.stopPropagation();
      e.nativeEvent.stopImmediatePropagation();
      setOpen(false);
      triggerRef.current?.focus();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (count) setActive((a) => (a + (e.key === "ArrowDown" ? 1 : count - 1)) % count);
    } else if (e.key === "Enter") {
      e.preventDefault();
      e.stopPropagation();
      if (rows[active]) pick(rows[active].value);
      else if (custom) pick(typed);
    } else if (e.key === "Tab") {
      setOpen(false);
    }
  }

  const rowClass = (on: boolean) =>
    `w-full flex items-center gap-2 px-3 py-1.5 text-left text-body transition-colors ${mono ? "font-mono" : ""} ${
      on ? "bg-hover text-text" : "text-text-2 hover:bg-hover hover:text-text"
    }`;

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={ariaLabel}
        onClick={toggle}
        onKeyDown={(e) => {
          if (!open && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
            e.preventDefault();
            toggle();
          }
        }}
        className={`${className} inline-flex items-center justify-between gap-2 text-left hover:border-line-strong ${mono ? "font-mono" : "font-sans"}`}
      >
        <span className={`truncate ${current || (allowCustom && value) ? "" : "text-text-4"}`}>
          {current?.label ?? (allowCustom && value ? value : placeholder)}
        </span>
        <CaretDown size={10} weight="bold" className="shrink-0 text-text-4" />
      </button>

      {open &&
        createPortal(
          <div
            ref={menuRef}
            style={pos}
            onKeyDown={onKeyDown}
            className="fixed z-[70] flex flex-col rounded-lg border border-line bg-panel shadow-[0_12px_40px_rgba(0,0,0,0.5)] animate-scale-in"
          >
            {searchable && (
              <div className="shrink-0 flex items-center gap-2 px-3 h-9 border-b border-line-soft text-text-3">
                <MagnifyingGlass size={12} />
                <input
                  value={query}
                  onChange={(e) => {
                    setQuery(e.target.value);
                    setActive(0);
                  }}
                  placeholder={allowCustom ? "Search or type a custom value" : "Search"}
                  aria-label="Search options"
                  spellCheck={false}
                  className={`flex-1 bg-transparent outline-none text-body text-text placeholder:text-text-4 ${mono ? "font-mono" : ""}`}
                />
              </div>
            )}
            <div ref={listRef} role="listbox" tabIndex={-1} className="flex-1 min-h-0 overflow-auto py-1 outline-none">
              {rows.map((o, i) => (
                <button
                  key={o.value}
                  type="button"
                  role="option"
                  aria-selected={o.value === value}
                  data-active={i === active}
                  onMouseEnter={() => setActive(i)}
                  onClick={() => pick(o.value)}
                  className={rowClass(i === active)}
                >
                  <span className="flex-1 truncate">{o.label}</span>
                  {o.value === value && <Check size={12} weight="bold" className="shrink-0 text-accent" />}
                </button>
              ))}
              {custom && (
                <button
                  type="button"
                  data-active={active === rows.length}
                  onMouseEnter={() => setActive(rows.length)}
                  onClick={() => pick(typed)}
                  className={rowClass(active === rows.length)}
                >
                  Use “{typed}”
                </button>
              )}
              {count === 0 && <p className="px-3 py-2 text-small text-text-3">No matches</p>}
            </div>
          </div>,
          document.body,
        )}
    </>
  );
}
