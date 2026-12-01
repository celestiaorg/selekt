import { useState, useEffect } from "react";
import { createPortal } from "react-dom";
import { X, ArrowSquareOut, Check } from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import type { AiSettings } from "@/lib/types";
import { toast } from "sonner";
import { themes } from "@/lib/themes";
import { invoke } from "@tauri-apps/api/core";
import { open as shellOpen } from "@tauri-apps/plugin-shell";
import { setAppSetting, setSecret } from "@/lib/commands";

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

  async function save() {
    setAiSettings(s);
    setNlAutoRun(autoRun);

    const { apiKey, ...settingsWithoutKey } = s;
    await setAppSetting("ai_settings", JSON.stringify(settingsWithoutKey));
    if (apiKey) {
      await setSecret("ai:api_key", apiKey);
    }
    await setAppSetting("nl_auto_run", String(autoRun));

    setSettingsOpen(false);
    toast.success("Settings saved");
  }

  const isApiProvider = s.provider !== "claude-cli" && s.provider !== "ollama";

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
          <span className="label-eyebrow text-accent/80">SETTINGS</span>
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
              <div className="label-eyebrow text-text-3 mb-3">Connection Color</div>
              <ThemePicker
                value={activeConnection.color || "amber"}
                onChange={updateColor}
              />
            </section>
          )}

          <section className={activeConnection ? "pt-2 border-t border-line-strong/50" : ""}>
            <div className="label-eyebrow text-text-3 mb-3">AI Provider</div>

            {/* Claude Code — featured option */}
            <ClaudeCodeOption
              selected={s.provider === "claude-cli"}
              onSelect={() => setS({ ...s, provider: "claude-cli" })}
            />

            {/* Divider */}
            <div className="flex items-center gap-3 my-4">
              <div className="flex-1 border-t border-line-strong/50" />
              <span className="text-[10px] tracking-wider uppercase text-text-3 font-medium">or use an API key</span>
              <div className="flex-1 border-t border-line-strong/50" />
            </div>

            {/* API providers */}
            <div className="grid grid-cols-4 gap-1.5 mb-3">
              {(
                [
                  { value: "anthropic", label: "Anthropic" },
                  { value: "openai", label: "OpenAI" },
                  { value: "gemini", label: "Gemini" },
                  { value: "ollama", label: "Ollama" },
                ] as const
              ).map((o) => (
                <button
                  key={o.value}
                  type="button"
                  onClick={() => setS({ ...s, provider: o.value })}
                  className={`h-8 rounded text-[10px] tracking-wider uppercase font-semibold transition-all border ${
                    s.provider === o.value
                      ? "bg-accent-soft text-accent border-accent/30"
                      : "bg-inset text-text-3 border-line-soft hover:border-line-strong hover:text-text"
                  }`}
                >
                  {o.label}
                </button>
              ))}
            </div>

            {/* Provider-specific config */}
            {s.provider !== "claude-cli" && (
              <div className="space-y-3">
                {isApiProvider && (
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

                <Field label="Model" hint={s.provider === "anthropic" ? undefined : "Leave empty for default"}>
                  {s.provider === "anthropic" ? (
                    <ModelSelect
                      value={s.model}
                      onChange={(v) => setS({ ...s, model: v })}
                      models={CLAUDE_MODELS}
                      defaultValue={DEFAULT_CLAUDE_MODEL}
                    />
                  ) : (
                    <input
                      value={s.model}
                      onChange={(e) => setS({ ...s, model: e.target.value })}
                      placeholder={
                        s.provider === "openai"
                          ? "gpt-4o"
                          : s.provider === "gemini"
                            ? "gemini-2.5-flash"
                            : "llama3"
                      }
                      className={inp}
                    />
                  )}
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
            )}

            {s.provider === "claude-cli" && (
              <Field label="Model">
                <ModelSelect
                  value={s.model}
                  onChange={(v) => setS({ ...s, model: v })}
                  models={CLAUDE_MODELS}
                  defaultValue={DEFAULT_CLAUDE_MODEL}
                />
              </Field>
            )}
          </section>

          <section className="pt-2 border-t border-line-strong/50">
            <div className="label-eyebrow text-text-3 mb-3">Editor</div>
            <div className="flex items-center justify-between gap-4">
              <div className="min-w-0">
                <div className="text-[12px] text-text font-medium">Auto-run generated queries</div>
                <p className="text-[11px] text-text-3 mt-0.5">Execute read-only queries from the Generate bar automatically</p>
              </div>
              <button
                type="button"
                onClick={() => setAutoRun(!autoRun)}
                className={`relative shrink-0 w-[36px] h-[20px] rounded-full transition-colors ${
                  autoRun ? "bg-accent" : "bg-line-strong"
                }`}
              >
                <span
                  className={`absolute top-[2px] left-[2px] w-[16px] h-[16px] rounded-full bg-white shadow-sm transition-transform ${
                    autoRun ? "translate-x-[16px]" : "translate-x-0"
                  }`}
                />
              </button>
            </div>
            <div className="flex items-center justify-between gap-4 mt-4">
              <div className="min-w-0">
                <div className="text-[12px] text-text font-medium">AI autocomplete</div>
                <p className="text-[11px] text-text-3 mt-0.5">Suggest ghost text after a typing pause (Tab accepts, Esc dismisses). Each suggestion uses AI tokens.</p>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={!!s.autocomplete}
                aria-label="AI autocomplete"
                onClick={() => setS({ ...s, autocomplete: !s.autocomplete })}
                className={`relative shrink-0 w-[36px] h-[20px] rounded-full transition-colors ${
                  s.autocomplete ? "bg-accent" : "bg-line-strong"
                }`}
              >
                <span
                  className={`absolute top-[2px] left-[2px] w-[16px] h-[16px] rounded-full bg-white shadow-sm transition-transform ${
                    s.autocomplete ? "translate-x-[16px]" : "translate-x-0"
                  }`}
                />
              </button>
            </div>
          </section>

          <section className="pt-2 border-t border-line-strong/50">
            <div className="label-eyebrow text-text-3 mb-2">About</div>
            <p className="text-[12px] text-text-2 leading-relaxed">
              Selekt is a local-first database client for PostgreSQL and SQLite. Your credentials,
              queries, and AI settings never leave this machine. AI requests
              are sent directly from your device to your chosen provider.
            </p>
          </section>
        </div>

        {/* FOOTER */}
        <div className="shrink-0 flex items-center justify-end gap-2 px-5 h-14 border-t border-line-strong/50 bg-inset">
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

function ClaudeCodeOption({
  selected,
  onSelect,
}: {
  selected: boolean;
  onSelect: () => void;
}) {
  const [status, setStatus] = useState<"checking" | "ready" | "not-installed" | "not-authed" | "error">("checking");
  const [email, setEmail] = useState("");

  useEffect(() => {
    invoke<{ installed: boolean; authenticated: boolean; email?: string }>("check_claude_cli_status")
      .then((res) => {
        if (!res.installed) setStatus("not-installed");
        else if (!res.authenticated) setStatus("not-authed");
        else {
          setStatus("ready");
          if (res.email) setEmail(res.email);
        }
      })
      .catch(() => setStatus("error"));
  }, []);

  const available = status === "ready";
  const Wrapper = available ? "button" : "div";

  return (
    <Wrapper
      {...(available ? { type: "button" as const, onClick: onSelect } : {})}
      className={`w-full text-left rounded-lg px-4 py-3.5 transition-all border ${
        selected
          ? "bg-accent-soft/40 border-accent/30"
          : available
            ? "bg-inset border-line-soft hover:border-line-strong cursor-pointer"
            : "bg-bg/50 border-line-soft/50"
      }`}
    >
      <div className={`flex items-center justify-between gap-3 ${!available && status !== "checking" ? "opacity-70" : ""}`}>
        <div className="min-w-0">
          <div className="flex items-center gap-2.5">
            <span className="text-[13px] font-semibold text-text">Claude Code</span>
            {available && (
              <span className="text-[10px] tracking-wider uppercase font-semibold text-green-400">Ready</span>
            )}
          </div>

          {status === "checking" && (
            <p className="text-[12px] text-text-2 mt-1">Checking installation...</p>
          )}
          {status === "ready" && (
            <p className="text-[12px] text-text-2 mt-1">
              {email ? `Signed in as ${email}` : "Uses your Claude subscription"} — no API key needed
            </p>
          )}
          {status === "not-installed" && (
            <div className="mt-1.5">
              <p className="text-[12px] text-text-2">Not installed</p>
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  shellOpen("https://code.claude.com/docs/en/quickstart");
                }}
                className="inline-flex items-center gap-1.5 text-[12px] text-accent hover:text-accent-bright transition-colors mt-1 opacity-100"
              >
                Install Claude Code <ArrowSquareOut size={12} />
              </button>
            </div>
          )}
          {status === "not-authed" && (
            <p className="text-[12px] text-text-2 mt-1">
              Run <code className="px-1.5 py-0.5 bg-bg rounded font-mono text-[11px]">claude auth login</code> in your terminal
            </p>
          )}
          {status === "error" && (
            <p className="text-[12px] text-text-2 mt-1">Could not detect Claude Code</p>
          )}
        </div>

        {selected && (
          <div className="shrink-0 w-5 h-5 rounded-full bg-accent flex items-center justify-center">
            <Check size={11} weight="bold" className="text-bg" />
          </div>
        )}
      </div>
    </Wrapper>
  );
}


const CLAUDE_MODELS = [
  { value: "claude-fable-5",    label: "Claude Fable 5" },
  { value: "claude-opus-5",     label: "Claude Opus 5" },
  { value: "claude-sonnet-5",   label: "Claude Sonnet 5" },
  { value: "claude-haiku-4-5",  label: "Claude Haiku 4.5" },
  { value: "claude-opus-4-8",   label: "Claude Opus 4.8" },
  { value: "claude-opus-4-7",   label: "Claude Opus 4.7" },
  { value: "claude-sonnet-4-6", label: "Claude Sonnet 4.6" },
];

const DEFAULT_CLAUDE_MODEL = "claude-sonnet-5";

function ModelSelect({
  value,
  onChange,
  models,
  defaultValue,
}: {
  value: string;
  onChange: (v: string) => void;
  models: { value: string; label: string }[];
  defaultValue: string;
}) {
  const effective = value || defaultValue;
  return (
    <select
      value={effective}
      onChange={(e) => onChange(e.target.value)}
      className={sel}
    >
      {models.map((m) => (
        <option key={m.value} value={m.value}>
          {m.label}
        </option>
      ))}
    </select>
  );
}

const inp =
  "w-full h-9 px-3 rounded bg-inset border border-line-soft font-mono text-[12px] text-text placeholder:text-text-4 focus:border-accent focus:bg-bg transition-colors";

const sel =
  "w-full h-9 px-3 rounded bg-inset border border-line-soft text-[12px] text-text focus:border-accent focus:bg-bg transition-colors appearance-none cursor-pointer";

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
