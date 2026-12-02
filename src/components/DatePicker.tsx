import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { CalendarBlank, CaretLeft, CaretRight } from "@phosphor-icons/react";

// Dates are handled as UTC midnights so "YYYY-MM-DD" never shifts with the local timezone.
const DAY = 86_400_000;
const parse = (s: string) => (/^\d{4}-\d{2}-\d{2}$/.test(s) ? new Date(`${s}T00:00:00Z`) : null);
const iso = (d: Date) => d.toISOString().slice(0, 10);
const addDays = (d: Date, n: number) => new Date(d.getTime() + n * DAY);
const monthStart = (d: Date) => new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), 1));
const fmt = (d: Date, opts: Intl.DateTimeFormatOptions) =>
  d.toLocaleDateString(undefined, { timeZone: "UTC", ...opts });

function addMonths(d: Date, n: number) {
  const first = new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + n, 1));
  const last = new Date(Date.UTC(first.getUTCFullYear(), first.getUTCMonth() + 1, 0)).getUTCDate();
  return new Date(Date.UTC(first.getUTCFullYear(), first.getUTCMonth(), Math.min(d.getUTCDate(), last)));
}

function today() {
  const n = new Date();
  return new Date(Date.UTC(n.getFullYear(), n.getMonth(), n.getDate()));
}

const WEEKDAYS = Array.from({ length: 7 }, (_, i) =>
  fmt(addDays(new Date("2023-01-01T00:00:00Z"), i), { weekday: "narrow" }),
);

/** Date field matching `Select`; value and onChange use "YYYY-MM-DD", "" means no date. */
export function DatePicker({
  value,
  onChange,
  placeholder = "Any date",
  className = "form-input w-full",
  ariaLabel,
}: {
  value: string;
  onChange: (v: string) => void;
  placeholder?: string;
  className?: string;
  ariaLabel?: string;
}) {
  const [open, setOpen] = useState(false);
  const [focus, setFocus] = useState(today);
  const [pos, setPos] = useState<React.CSSProperties>({});
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const selected = parse(value);
  const todayIso = iso(today());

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
    if (open) menuRef.current?.querySelector<HTMLElement>('[data-focus="true"]')?.focus();
  }, [open, focus]);

  function toggle() {
    if (!open) {
      const r = triggerRef.current!.getBoundingClientRect();
      const width = 252;
      const margin = 8;
      const left = Math.min(Math.max(r.left, margin), window.innerWidth - width - margin);
      const up = window.innerHeight - r.bottom < 320 && r.top > window.innerHeight - r.bottom;
      setPos(up ? { left, width, bottom: window.innerHeight - r.top + 4 } : { left, width, top: r.bottom + 4 });
      setFocus(selected ?? today());
    }
    setOpen(!open);
  }

  function close() {
    setOpen(false);
    triggerRef.current?.focus();
  }

  function pick(v: string) {
    onChange(v);
    close();
  }

  function onKeyDown(e: React.KeyboardEvent) {
    const step: Record<string, () => Date> = {
      ArrowLeft: () => addDays(focus, -1),
      ArrowRight: () => addDays(focus, 1),
      ArrowUp: () => addDays(focus, -7),
      ArrowDown: () => addDays(focus, 7),
      PageUp: () => addMonths(focus, -1),
      PageDown: () => addMonths(focus, 1),
    };
    if (e.key === "Escape") {
      e.stopPropagation();
      e.nativeEvent.stopImmediatePropagation();
      close();
    } else if (e.key === "Tab") {
      setOpen(false);
    } else if (step[e.key]) {
      e.preventDefault();
      setFocus(step[e.key]());
    }
  }

  const view = monthStart(focus);
  const gridStart = addDays(view, -view.getUTCDay());
  const days = Array.from({ length: 42 }, (_, i) => addDays(gridStart, i));
  const navClass = "p-1.5 rounded text-text-3 hover:text-text hover:bg-hover transition-colors";
  const footClass = "px-2 h-6 rounded text-small text-text-3 hover:text-text hover:bg-hover transition-colors";

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-label={ariaLabel}
        onClick={toggle}
        className={`${className} inline-flex items-center justify-between gap-2 text-left hover:border-line-strong font-sans`}
      >
        <span className={`truncate ${selected ? "" : "text-text-4"}`}>
          {selected ? fmt(selected, { month: "short", day: "numeric", year: "numeric" }) : placeholder}
        </span>
        <CalendarBlank size={12} className="shrink-0 text-text-4" />
      </button>

      {open &&
        createPortal(
          <div
            ref={menuRef}
            role="dialog"
            aria-label={ariaLabel ?? "Choose date"}
            style={pos}
            onKeyDown={onKeyDown}
            className="fixed z-[70] rounded-lg border border-line bg-panel shadow-[0_12px_40px_rgba(0,0,0,0.5)] animate-scale-in p-2"
          >
            <div className="flex items-center justify-between mb-1">
              <button
                type="button"
                aria-label="Previous month"
                onClick={() => setFocus(addMonths(focus, -1))}
                className={navClass}
              >
                <CaretLeft size={12} weight="bold" />
              </button>
              <span className="text-body font-medium text-text">{fmt(view, { month: "long", year: "numeric" })}</span>
              <button
                type="button"
                aria-label="Next month"
                onClick={() => setFocus(addMonths(focus, 1))}
                className={navClass}
              >
                <CaretRight size={12} weight="bold" />
              </button>
            </div>
            <div role="grid" className="grid grid-cols-7 gap-0.5">
              {WEEKDAYS.map((w, i) => (
                <span key={i} className="h-7 flex items-center justify-center label-eyebrow text-text-4">
                  {w}
                </span>
              ))}
              {days.map((d) => {
                const key = iso(d);
                const isSelected = key === value;
                const isFocus = key === iso(focus);
                const inMonth = d.getUTCMonth() === view.getUTCMonth();
                return (
                  <button
                    key={key}
                    type="button"
                    tabIndex={isFocus ? 0 : -1}
                    data-focus={isFocus}
                    aria-pressed={isSelected}
                    aria-label={fmt(d, { weekday: "long", month: "long", day: "numeric", year: "numeric" })}
                    onClick={() => pick(key)}
                    className={`h-8 rounded text-small tabular outline-none transition-colors focus-visible:ring-1 focus-visible:ring-accent ${
                      isSelected
                        ? "bg-accent text-bg font-semibold"
                        : key === todayIso
                          ? "text-accent ring-1 ring-inset ring-accent/40 hover:bg-hover"
                          : inMonth
                            ? "text-text hover:bg-hover"
                            : "text-text-4 hover:bg-hover"
                    }`}
                  >
                    {d.getUTCDate()}
                  </button>
                );
              })}
            </div>
            <div className="flex items-center justify-between mt-1 pt-1.5 border-t border-line-soft">
              <button type="button" onClick={() => pick("")} className={footClass}>
                Clear
              </button>
              <button type="button" onClick={() => pick(todayIso)} className={footClass}>
                Today
              </button>
            </div>
          </div>,
          document.body,
        )}
    </>
  );
}
