import { useState, useEffect, useRef } from "react";
import { createPortal } from "react-dom";
import { X, ArrowSquareOut, ArrowClockwise, CircleNotch } from "@phosphor-icons/react";
import { PROVIDERS, type ModelRef } from "@/lib/ai-providers";
import { ModelPicker, ProviderIcon } from "@/components/ModelPicker";
import { useStore } from "@/lib/store";
import type { AiCredentials, AiSettings, ProviderStatus } from "@/lib/types";
import { toast } from "sonner";
import { themes } from "@/lib/themes";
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
  const statuses = useStore((st) => st.providerStatuses);
  const loadProviders = useStore((st) => st.loadProviders);

  useEffect(() => loadProviders(), [loadProviders]);

  // The OpenAI-compatible status follows the draft key/URL; on close it goes
  // back to the saved ones.
  const probed = useRef<AiCredentials>({ apiKey: aiSettings.apiKey, baseUrl: aiSettings.baseUrl });
  function probe(c: AiCredentials, force = false) {
    if (!force && c.apiKey === probed.current.apiKey && c.baseUrl === probed.current.baseUrl) return;
    probed.current = c;
    loadProviders(["openai"], c);
  }
  useEffect(
    () => () => {
      const { apiKey, baseUrl } = useStore.getState().aiSettings;
      probe({ apiKey, baseUrl });
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [],
  );
  const draftCreds = { apiKey: s.apiKey, baseUrl: s.baseUrl };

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

  return createPortal(
    <div className="fixed inset-0 z-50 flex justify-end">
      <div className="absolute inset-0 bg-bg/70 backdrop-blur-sm" onClick={() => setSettingsOpen(false)} />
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
              <ThemePicker value={activeConnection.color || "amber"} onChange={updateColor} />
            </section>
          )}

          <section className={activeConnection ? "pt-2 border-t border-line-strong/50" : ""}>
            <div className="label-eyebrow text-text-3 mb-1.5">Default Model</div>
            <ModelPicker
              value={{ provider: s.provider, model: s.model }}
              onChange={(ref: ModelRef) => setS({ ...s, ...ref })}
              credentials={draftCreds}
              className="w-full h-9 flex items-center px-1.5 rounded bg-inset border border-line-soft text-body text-text"
            />
            <p className="mt-1 text-tiny text-text-4 italic">
              Used by quick actions and new chats. Switch models per chat from the composer.
            </p>
          </section>

          <section className="pt-2 border-t border-line-strong/50">
            <div className="flex items-center justify-between mb-3">
              <span className="label-eyebrow text-text-3">Providers</span>
              <button
                type="button"
                onClick={() => {
                  loadProviders(PROVIDERS.filter((p) => p.id !== "openai").map((p) => p.id));
                  probe(draftCreds, true);
                }}
                className="inline-flex items-center gap-1 text-small text-text-3 hover:text-text transition-colors"
              >
                <ArrowClockwise size={12} /> Refresh
              </button>
            </div>
            <ul className="space-y-2.5">
              {PROVIDERS.map((p) => (
                <ProviderRow
                  key={p.id}
                  id={p.id}
                  label={p.label}
                  install={p.install}
                  status={statuses[p.id]}
                  loading={p.id in statuses && !statuses[p.id]}
                />
              ))}
            </ul>

            <div className="space-y-3 mt-4">
              <Field
                label="OpenAI-compatible Base URL"
                hint="OpenAI, OpenRouter, Ollama (http://localhost:11434/v1), LM Studio, vLLM, …"
              >
                <input
                  value={s.baseUrl}
                  onChange={(e) => setS({ ...s, baseUrl: e.target.value })}
                  onBlur={() => probe(draftCreds)}
                  placeholder="https://api.openai.com/v1"
                  className={inp}
                />
              </Field>
              <Field label="API Key">
                <input
                  type="password"
                  value={s.apiKey}
                  onChange={(e) => setS({ ...s, apiKey: e.target.value })}
                  onBlur={() => probe(draftCreds)}
                  placeholder="sk-…"
                  className={inp}
                />
              </Field>
            </div>
          </section>

          <section className="pt-2 border-t border-line-strong/50">
            <div className="label-eyebrow text-text-3 mb-3">Editor</div>
            <div className="flex items-center justify-between gap-4">
              <div className="min-w-0">
                <div className="text-body text-text font-medium">Auto-run generated queries</div>
                <p className="text-small text-text-3 mt-0.5">
                  Execute read-only queries from the Generate bar automatically
                </p>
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
                <div className="text-body text-text font-medium">AI autocomplete</div>
                <p className="text-small text-text-3 mt-0.5">
                  Suggest ghost text after a typing pause (Tab accepts, Esc dismisses). Each suggestion uses AI tokens.
                </p>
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
            <p className="text-body text-text-2 leading-relaxed">
              Selekt is a local-first database client for PostgreSQL and SQLite. Your credentials, queries, and AI
              settings never leave this machine. AI requests are sent directly from your device to your chosen provider.
            </p>
          </section>
        </div>

        {/* FOOTER */}
        <div className="shrink-0 flex items-center justify-end gap-2 px-5 h-14 border-t border-line-strong/50 bg-inset">
          <button
            onClick={() => setSettingsOpen(false)}
            className="h-8 px-3 rounded text-tiny tracking-wider uppercase font-semibold text-text-3 hover:text-text hover:bg-hover transition-colors"
          >
            Cancel
          </button>
          <button
            onClick={save}
            className="h-8 px-4 rounded bg-accent text-bg text-tiny tracking-wider uppercase font-bold transition-colors hover:bg-accent-bright"
          >
            Save Settings
          </button>
        </div>
      </aside>
    </div>,
    document.body,
  );
}

function ProviderRow({
  id,
  label,
  install,
  status,
  loading,
}: {
  id: string;
  label: string;
  install?: string;
  status?: ProviderStatus;
  loading: boolean;
}) {
  const dot = loading
    ? null
    : status?.connected
      ? "bg-green-400"
      : status?.installed
        ? "bg-amber-400"
        : "bg-line-strong";
  const detail = loading
    ? "Checking…"
    : !status
      ? ""
      : status.connected
        ? [status.detail, status.models.length ? `${status.models.length} models` : ""].filter(Boolean).join(" · ")
        : status.installed
          ? status.detail
          : "Not installed";
  return (
    <li className="flex items-start gap-2.5">
      <span className="mt-[5px] w-2 h-2 shrink-0 flex items-center justify-center">
        {dot ? (
          <span className={`w-2 h-2 rounded-full ${dot}`} />
        ) : (
          <CircleNotch size={10} className="animate-spin text-text-3" />
        )}
      </span>
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2 text-body text-text font-medium">
          <ProviderIcon provider={id} className="text-text-2" />
          {label}
        </div>
        {detail && <p className="text-small text-text-3 break-words">{detail}</p>}
      </div>
      {status && !status.installed && install && (
        <button
          type="button"
          onClick={() => shellOpen(install)}
          className="shrink-0 inline-flex items-center gap-1 text-small text-accent hover:text-accent-bright"
        >
          Install <ArrowSquareOut size={11} />
        </button>
      )}
    </li>
  );
}

const inp =
  "w-full h-9 px-3 rounded bg-inset border border-line-soft font-mono text-body text-text placeholder:text-text-4 focus:border-accent focus:bg-bg transition-colors";

function ThemePicker({ value, onChange }: { value: string; onChange: (id: string) => void }) {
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
              active ? "bg-accent-soft border-accent/30" : "bg-inset border-line-soft hover:border-line-strong"
            }`}
          >
            <div
              className="w-5 h-5 rounded-full ring-1 ring-inset ring-white/10 transition-transform group-hover:scale-110"
              style={{ backgroundColor: theme.colors.accent }}
            />
            <span
              className={`text-tiny tracking-wider uppercase font-semibold transition-colors ${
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

function Field({ label, hint, children }: { label: string; hint?: string; children: React.ReactNode }) {
  return (
    <div>
      <div className="label-eyebrow text-text-3 mb-1.5">{label}</div>
      {children}
      {hint && <p className="mt-1 text-tiny text-text-4 italic">{hint}</p>}
    </div>
  );
}
