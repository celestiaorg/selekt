import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { CaretDown, Check, CircleNotch, MagnifyingGlass } from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import { PROVIDERS, modelLabel, providerLabel, type ModelRef } from "@/lib/ai-providers";
import type { AiCredentials } from "@/lib/types";

/** A provider's brand mark, colored with the current text color. */
export function ProviderIcon({
  provider,
  size = 13,
  className = "",
}: {
  provider: string;
  size?: number;
  className?: string;
}) {
  const svg = PROVIDERS.find((p) => p.id === provider)?.icon ?? "";
  return (
    <span
      aria-hidden
      className={`inline-flex shrink-0 [&>svg]:w-full [&>svg]:h-full ${className}`}
      style={{ width: size, height: size }}
      dangerouslySetInnerHTML={{ __html: svg }}
    />
  );
}

type Row = { provider: string; value: string; label: string };

/**
 * Two-tier model menu: providers on the left, the chosen provider's models on
 * the right. Typing searches every provider. Arrow keys move through models,
 * Left/Right switch provider, Enter picks.
 */
export function ModelPicker({
  value,
  onChange,
  placement = "down",
  className = "",
  credentials,
}: {
  value: ModelRef;
  /** OpenAI-compatible key and base URL to use instead of the saved ones. */
  credentials?: AiCredentials;
  onChange: (ref: ModelRef) => void;
  placement?: "up" | "down";
  className?: string;
}) {
  const statuses = useStore((s) => s.providerStatuses);
  const loadProviders = useStore((s) => s.loadProviders);
  const saved = useStore((s) => s.aiSettings);
  const creds = credentials ?? saved;
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [tier, setTier] = useState(value.provider);
  const [active, setActive] = useState(0);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!(value.provider in useStore.getState().providerStatuses)) loadProviders([value.provider]);
  }, [value.provider, loadProviders]);
  const menuRef = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<React.CSSProperties>({});
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    loadProviders();
    function onDown(e: MouseEvent) {
      const t = e.target as Node;
      if (!rootRef.current?.contains(t) && !menuRef.current?.contains(t)) setOpen(false);
    }
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  }, [open, loadProviders]);

  const groups = PROVIDERS.map((p) => {
    const st = statuses[p.id];
    // An endpoint without a /models listing still runs; keep it pickable.
    const usable = !!st?.connected || (p.id === "openai" && !!(creds.apiKey || creds.baseUrl));
    const rows: Row[] = (st?.models ?? []).map((m) => ({ provider: p.id, ...m }));
    return { ...p, loading: p.id in statuses && !st, usable, rows };
  }).filter((g) => g.loading || g.usable);

  const q = query.trim().toLowerCase();
  const current = groups.find((g) => g.id === tier) ?? groups[0];
  const rows: Row[] = q
    ? groups.flatMap((g) => g.rows.filter((m) => `${g.label} ${m.label} ${m.value}`.toLowerCase().includes(q)))
    : (current?.rows ?? []);
  const typed = query.trim();
  const custom = typed && !rows.some((r) => r.value === typed);

  useEffect(() => setActive(0), [query, tier]);
  useEffect(() => {
    listRef.current?.querySelector('[data-active="true"]')?.scrollIntoView({ block: "nearest" });
  }, [active]);

  function toggle() {
    if (!open) {
      setTier(value.provider);
      setQuery("");
      // Fixed and clamped to the window so a narrow panel never clips it.
      const r = rootRef.current!.getBoundingClientRect();
      const margin = 8;
      const width = Math.min(460, window.innerWidth - 2 * margin);
      const left = Math.min(Math.max(r.left, margin), window.innerWidth - width - margin);
      const room = placement === "up" ? r.top - margin - 4 : window.innerHeight - r.bottom - margin - 4;
      const height = Math.max(200, Math.min(340, room));
      setPos(
        placement === "up"
          ? { left, width, height, bottom: window.innerHeight - r.top + 4 }
          : { left, width, height, top: r.bottom + 4 },
      );
    }
    setOpen(!open);
  }

  function pick(ref: ModelRef) {
    onChange(ref);
    setOpen(false);
  }

  function onKeyDown(e: React.KeyboardEvent) {
    const count = rows.length + (custom ? 1 : 0);
    if (e.key === "Escape") {
      e.stopPropagation();
      e.nativeEvent.stopImmediatePropagation();
      setOpen(false);
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (count) setActive((a) => (a + (e.key === "ArrowDown" ? 1 : count - 1)) % count);
    } else if ((e.key === "ArrowLeft" || e.key === "ArrowRight") && !q && groups.length > 1) {
      e.preventDefault();
      const i = Math.max(
        0,
        groups.findIndex((g) => g.id === current?.id),
      );
      setTier(groups[(i + (e.key === "ArrowRight" ? 1 : groups.length - 1)) % groups.length].id);
    } else if (e.key === "Enter") {
      e.preventDefault();
      const r = rows[active];
      if (r) pick({ provider: r.provider, model: r.value });
      else if (custom) pick({ provider: current?.id ?? value.provider, model: typed });
    }
  }

  const rowClass = (on: boolean) =>
    `w-full flex items-center gap-2 px-3 py-1.5 text-left text-body transition-colors ${
      on ? "bg-hover text-text" : "text-text-2 hover:bg-hover hover:text-text"
    }`;

  return (
    <div ref={rootRef} className={`relative ${className}`} onKeyDown={open ? onKeyDown : undefined}>
      <button
        type="button"
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={toggle}
        className="inline-flex items-center gap-1.5 max-w-full min-w-0 rounded px-1.5 py-0.5 hover:bg-hover hover:text-text transition-colors"
      >
        <ProviderIcon provider={value.provider} size={12} />
        <span className="truncate">
          {providerLabel(value.provider)} · {modelLabel(statuses, value)}
        </span>
        <CaretDown size={10} weight="bold" className="shrink-0" />
      </button>

      {open &&
        createPortal(
          <div
            ref={menuRef}
            style={pos}
            className="fixed z-[60] flex flex-col rounded-lg border border-line bg-panel shadow-[0_12px_40px_rgba(0,0,0,0.5)] animate-scale-in"
          >
            <div className="shrink-0 flex items-center gap-2 px-3 h-9 border-b border-line-soft text-text-3">
              <MagnifyingGlass size={12} />
              <input
                autoFocus
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Search all models"
                aria-label="Search models"
                className="flex-1 bg-transparent outline-none text-body text-text placeholder:text-text-4"
              />
            </div>

            <div className="flex-1 min-h-0 flex">
              {!q && groups.length > 0 && (
                <div className="w-[160px] shrink-0 border-r border-line-soft overflow-auto p-1">
                  {groups.map((g) => {
                    const on = g.id === current?.id;
                    return (
                      <button
                        key={g.id}
                        type="button"
                        onClick={() => setTier(g.id)}
                        className={`w-full flex items-center gap-2 px-2.5 py-2 rounded text-left text-body transition-colors ${
                          on ? "bg-hover text-text" : "text-text-3 hover:text-text"
                        }`}
                      >
                        <ProviderIcon provider={g.id} />
                        <span className="flex-1 truncate">{g.label}</span>
                        {g.loading ? (
                          <CircleNotch size={10} className="animate-spin shrink-0" />
                        ) : (
                          g.id === value.provider && <span className="w-1.5 h-1.5 shrink-0 rounded-full bg-accent" />
                        )}
                      </button>
                    );
                  })}
                </div>
              )}

              <div ref={listRef} role="listbox" className="flex-1 min-w-0 overflow-auto py-1">
                {!q && current?.loading && (
                  <p className="px-3 py-2 text-small text-text-3">Loading {current.label} models…</p>
                )}
                {rows.map((r, i) => {
                  const selected = value.provider === r.provider && value.model === r.value;
                  const heading = q && (i === 0 || rows[i - 1].provider !== r.provider);
                  return (
                    <div key={`${r.provider}:${r.value}`}>
                      {heading && (
                        <div className="flex items-center gap-2 px-3 pt-2 pb-1 label-eyebrow text-text-4">
                          <ProviderIcon provider={r.provider} size={11} />
                          {providerLabel(r.provider)}
                        </div>
                      )}
                      <button
                        type="button"
                        role="option"
                        aria-selected={selected}
                        data-active={i === active}
                        onMouseEnter={() => setActive(i)}
                        onClick={() => pick({ provider: r.provider, model: r.value })}
                        className={rowClass(i === active)}
                      >
                        <span className="flex-1 truncate" title={r.value || undefined}>
                          {r.label}
                        </span>
                        {selected && <Check size={12} weight="bold" className="shrink-0 text-accent" />}
                      </button>
                    </div>
                  );
                })}
                {custom && (
                  <button
                    type="button"
                    data-active={active === rows.length}
                    onMouseEnter={() => setActive(rows.length)}
                    onClick={() => pick({ provider: current?.id ?? value.provider, model: typed })}
                    className={rowClass(active === rows.length)}
                  >
                    Use “{typed}” on {providerLabel(current?.id ?? value.provider)}
                  </button>
                )}
                {groups.length === 0 && !typed && (
                  <p className="px-3 py-3 text-small text-text-3">No providers connected. Set one up in Settings.</p>
                )}
              </div>
            </div>
          </div>,
          document.body,
        )}
    </div>
  );
}
