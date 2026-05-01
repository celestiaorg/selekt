import { useState, useEffect } from "react";
import { createPortal } from "react-dom";
import { X } from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import type { AiSettings } from "@/lib/types";
import { toast } from "sonner";
import { themes } from "@/lib/themes";

export function SettingsModal() {
  const setSettingsOpen = useStore((s) => s.setSettingsOpen);
  const aiSettings = useStore((s) => s.aiSettings);
  const setAiSettings = useStore((s) => s.setAiSettings);
  const activeConnection = useStore((s) => s.activeConnection);
  const updateColor = useStore((s) => s.updateActiveConnectionColor);
  const nlAutoRun = useStore((s) => s.nlAutoRun);
  const setNlAutoRun = useStore((s) => s.setNlAutoRun);
  const [s, setS] = useState<AiSettings>({ ...aiSettings });
  const [autoRun, setAutoRun] = useState(nlAutoRun);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") setSettingsOpen(false);
    }
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [setSettingsOpen]);

  function save() {
    setAiSettings(s);
    localStorage.setItem("selekt_ai_settings", JSON.stringify(s));
    setNlAutoRun(autoRun);
    localStorage.setItem("selekt_nl_auto_run", String(autoRun));
    setSettingsOpen(false);
    toast.success("Settings saved");
  }

  return createPortal(
    <div className="fixed inset-0 z-50 flex justify-end">
      <div
        className="absolute inset-0 bg-bg/70 backdrop-blur-sm"
        onClick={() => setSettingsOpen(false)}
      />
      <aside className="relative w-full max-w-[440px] h-full flex flex-col bg-panel border-l border-line shadow-[-24px_0_60px_rgba(0,0,0,0.55)] animate-slide-in-right overflow-hidden">
        <div className="grain" />

        {/* HEADER */}
        <div className="shrink-0 flex items-center justify-between px-5 h-12 border-b border-line-soft bg-inset">
          <div className="flex items-center gap-2">
            <span className="label-eyebrow text-accent/80">SETTINGS</span>
          </div>
          <button
            onClick={() => setSettingsOpen(false)}
            className="p-1.5 rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
            aria-label="Close settings"
          >
            <X size={13} />
          </button>
        </div>

        {/* BODY */}
        <div className="flex-1 overflow-auto px-5 py-5 space-y-6">
          {activeConnection && (
            <section>
              <div className="label-eyebrow text-text-3 mb-3">— Connection Color</div>
              <ThemePicker
                value={activeConnection.color || "amber"}
                onChange={updateColor}
              />
            </section>
          )}

          <section className={activeConnection ? "pt-2 border-t border-line-soft" : ""}>
            <div className="label-eyebrow text-text-3 mb-3 mt-4">— SQL Editor</div>
            <Field label="Auto-run generated queries" hint="Automatically execute read-only queries from the Generate bar">
              <button
                type="button"
                onClick={() => setAutoRun(!autoRun)}
                className={`relative w-9 h-5 rounded-full transition-colors ${
                  autoRun ? "bg-accent" : "bg-line-strong"
                }`}
              >
                <span
                  className={`absolute top-0.5 left-0.5 w-4 h-4 rounded-full bg-white shadow transition-transform ${
                    autoRun ? "translate-x-4" : "translate-x-0"
                  }`}
                />
              </button>
            </Field>
          </section>

          <section className="pt-2 border-t border-line-soft">
            <div className="label-eyebrow text-text-3 mb-3 mt-4">— AI Provider</div>

            <div className="space-y-3">
              <Field label="Provider">
                <ProviderToggle
                  value={s.provider}
                  onChange={(v) => setS({ ...s, provider: v })}
                />
              </Field>

              {s.provider !== "ollama" && (
                <Field label="API Key">
                  <input
                    type="password"
                    value={s.apiKey}
                    onChange={(e) => setS({ ...s, apiKey: e.target.value })}
                    placeholder={
                      s.provider === "openai"
                        ? "sk-…"
                        : s.provider === "anthropic"
                          ? "sk-ant-…"
                          : "AIza…"
                    }
                    className={inp}
                  />
                </Field>
              )}

              <Field label="Model" hint="Leave empty for default">
                <input
                  value={s.model}
                  onChange={(e) => setS({ ...s, model: e.target.value })}
                  placeholder={
                    s.provider === "openai"
                      ? "gpt-4o"
                      : s.provider === "anthropic"
                        ? "claude-sonnet-4-20250514"
                        : s.provider === "gemini"
                          ? "gemini-2.5-flash"
                          : "llama3"
                  }
                  className={inp}
                />
              </Field>

              {(s.provider === "ollama" || s.provider === "openai") && (
                <Field
                  label="Base URL"
                  hint={
                    s.provider === "ollama"
                      ? "Default: http://localhost:11434"
                      : "Override for OpenAI-compatible APIs"
                  }
                >
                  <input
                    value={s.baseUrl}
                    onChange={(e) => setS({ ...s, baseUrl: e.target.value })}
                    placeholder={
                      s.provider === "ollama"
                        ? "http://localhost:11434"
                        : "https://api.openai.com/v1"
                    }
                    className={inp}
                  />
                </Field>
              )}
            </div>
          </section>

          <section className="pt-2 border-t border-line-soft">
            <div className="label-eyebrow text-text-3 mb-2 mt-4">— About</div>
            <p className="text-[11px] text-text-3 leading-relaxed">
              Selekt is a local-first database client for PostgreSQL and SQLite. Your credentials,
              queries, and AI settings never leave this machine. AI requests
              are sent directly from your device to your chosen provider.
            </p>
          </section>
        </div>

        {/* FOOTER */}
        <div className="shrink-0 flex items-center justify-end gap-2 px-5 h-14 border-t border-line-soft bg-inset">
          <button
            onClick={() => setSettingsOpen(false)}
            className="h-8 px-3 rounded text-[10px] tracking-wider uppercase font-semibold text-text-3 hover:text-text hover:bg-hover transition-colors"
          >
            Cancel
          </button>
          <button
            onClick={save}
            className="h-8 px-4 rounded bg-accent text-bg text-[10px] tracking-wider uppercase font-bold transition-colors hover:bg-accent-bright"
          >
            Save Settings
          </button>
        </div>
      </aside>
    </div>,
    document.body
  );
}

function ProviderToggle({
  value,
  onChange,
}: {
  value: string;
  onChange: (v: string) => void;
}) {
  const options = [
    { value: "openai", label: "OpenAI" },
    { value: "anthropic", label: "Anthropic" },
    { value: "gemini", label: "Gemini" },
    { value: "ollama", label: "Ollama" },
  ];
  return (
    <div className="grid grid-cols-4 gap-1.5">
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          onClick={() => onChange(o.value)}
          className={`h-8 rounded text-[10px] tracking-wider uppercase font-semibold transition-all border ${
            value === o.value
              ? "bg-accent-soft text-accent border-accent/30"
              : "bg-inset text-text-3 border-line-soft hover:border-line-strong hover:text-text"
          }`}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

const inp =
  "w-full h-9 px-3 rounded bg-inset border border-line-soft font-mono text-[12px] text-text placeholder:text-text-4 focus:border-accent focus:bg-bg transition-colors";

function ThemePicker({
  value,
  onChange,
}: {
  value: string;
  onChange: (id: string) => void;
}) {
  return (
    <div className="grid grid-cols-3 gap-2">
      {themes.map((theme) => {
        const active = value === theme.id;
        return (
          <button
            key={theme.id}
            type="button"
            onClick={() => onChange(theme.id)}
            className={`group relative flex flex-col items-center gap-1.5 rounded-md p-2.5 transition-all border ${
              active
                ? "bg-accent-soft border-accent/30"
                : "bg-inset border-line-soft hover:border-line-strong"
            }`}
          >
            <div
              className="w-5 h-5 rounded-full ring-1 ring-inset ring-white/10 transition-transform group-hover:scale-110"
              style={{ backgroundColor: theme.colors.accent }}
            />
            <span
              className={`text-[9px] tracking-wider uppercase font-semibold transition-colors ${
                active ? "text-accent" : "text-text-3 group-hover:text-text-2"
              }`}
            >
              {theme.name}
            </span>
          </button>
        );
      })}
    </div>
  );
}

function Field({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: string;
  children: React.ReactNode;
}) {
  return (
    <div>
      <div className="label-eyebrow text-text-3 mb-1.5">{label}</div>
      {children}
      {hint && (
        <p className="mt-1 text-[10px] text-text-4 italic">{hint}</p>
      )}
    </div>
  );
}
