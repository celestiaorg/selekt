import type { AiSettings, ProviderStatus } from "./types";
import claudeIcon from "@/assets/providers/claude.svg?raw";
import codexIcon from "@/assets/providers/codex.svg?raw";
import opencodeIcon from "@/assets/providers/opencode.svg?raw";
import antigravityIcon from "@/assets/providers/antigravity.svg?raw";
import cursorIcon from "@/assets/providers/cursor.svg?raw";
import genericIcon from "@/assets/providers/generic.svg?raw";

export interface ProviderOption {
  id: string;
  label: string;
  install?: string;
  /** Brand mark SVG markup, filled with `currentColor`. */
  icon: string;
}

/** A model on a provider; `model` is empty only until the user picks one. */
export interface ModelRef {
  provider: string;
  model: string;
}

/** `<provider>/<model>`. Model ids may themselves contain `/`. */
export function modelRefKey(ref: ModelRef): string {
  return `${ref.provider}/${ref.model}`;
}

export function parseModelRef(key: string): ModelRef {
  const i = key.indexOf("/");
  return { provider: key.slice(0, i), model: key.slice(i + 1) };
}

/** Coding-agent CLIs (the user's own sign-in), then the OpenAI-compatible API. */
export const PROVIDERS: ProviderOption[] = [
  { id: "claude-code", label: "Claude Code", install: "https://code.claude.com/docs/en/quickstart", icon: claudeIcon },
  { id: "codex", label: "Codex", install: "https://developers.openai.com/codex/cli", icon: codexIcon },
  { id: "opencode", label: "OpenCode", install: "https://opencode.ai/docs", icon: opencodeIcon },
  { id: "antigravity", label: "Antigravity", install: "https://antigravity.google", icon: antigravityIcon },
  // Grok Build is the renamed Cursor CLI and still uses Cursor's logo.
  { id: "grok", label: "Grok Build", install: "https://x.ai/cli", icon: cursorIcon },
  { id: "openai", label: "OpenAI-compatible", icon: genericIcon },
];

export function isAgentProvider(id: string): boolean {
  return id !== "openai" && PROVIDERS.some((p) => p.id === id);
}

export function providerLabel(id: string): string {
  return PROVIDERS.find((p) => p.id === id)?.label ?? id;
}

export function modelLabel(statuses: Record<string, ProviderStatus | undefined>, ref: ModelRef): string {
  if (!ref.model) return "Choose a model";
  return statuses[ref.provider]?.models.find((m) => m.value === ref.model)?.label ?? ref.model;
}

/** Whether AI features can run with these settings. */
export function aiConfigured(s: AiSettings): boolean {
  return !!s.model && (isAgentProvider(s.provider) || (s.provider === "openai" && !!(s.apiKey || s.baseUrl)));
}

/** Map providers removed from Selekt onto their current equivalent. */
export function migrateAiSettings(s: AiSettings): AiSettings {
  switch (s.provider) {
    case "anthropic":
      return { ...s, provider: "openai", baseUrl: "https://api.anthropic.com/v1", model: s.model || "claude-sonnet-5" };
    case "gemini":
      return {
        ...s,
        provider: "openai",
        baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
        model: s.model || "gemini-2.5-flash",
      };
    case "ollama":
      return {
        ...s,
        provider: "openai",
        baseUrl: `${(s.baseUrl || "http://localhost:11434").replace(/\/$/, "")}/v1`,
        model: s.model || "llama3",
      };
    case "cursor":
      return { ...s, provider: "grok" };
    case "claude-cli":
      return { ...s, provider: "claude-code" };
    default:
      return s;
  }
}
