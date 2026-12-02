# Selekt — Agent Guidelines

## Architecture

Tauri v2 desktop app: Rust backend (`src-tauri/`) + React/TypeScript frontend (`src/`).
State management via Zustand (`src/lib/store.ts`). Styling via Tailwind v4 with CSS custom properties for theming (`src/index.css`).

## Checks

`.github/workflows/ci.yml` runs per area, only when that area changes: the Rust app (`cargo fmt --check`, `clippy -D warnings`, `cargo test` in `src-tauri/`), the frontend (`src/`), the landing page (`src-web/`) and the docs (`src-docs/`). The JS areas run Prettier, ESLint and their build. Run `pnpm format` and `pnpm lint` before committing TypeScript changes.

## SQL Syntax Highlighting

**Always use the built-in highlighter** at `src/lib/sql-highlight.tsx` when displaying SQL anywhere in the app — history panels, chat messages, previews, diffs, tooltips, etc.

- `highlightSql(sql)` — returns `React.ReactNode[]` with themed spans. Use inside `<pre>` or `<code>` blocks.
- `formatSql(sql)` — pretty-prints SQL via `sql-formatter` (PostgreSQL dialect, uppercase keywords).
- `formatAndHighlightSql(sql)` — formats then highlights, returns an array of highlighted lines.

Do **not** spin up CodeMirror instances for read-only SQL display. The regex highlighter is fast enough for hundreds of entries and stays consistent with the theme variables.

## SQL Autocompletion

The custom SQL completion source lives at `src/lib/sql-completion.ts`. It provides schema-aware table/column completions from `store.completionSchema`. Extend it there rather than adding a second completion source.

## CodeMirror Theme

The editor theme is defined in `src/lib/cm-theme.ts`. Colors reference CSS custom properties (`--color-accent`, `--color-text-*`, etc.) so they follow the active theme. Don't hardcode hex values in editor styling.

## Tauri Commands

Backend commands are thin wrappers in `src-tauri/src/commands/` (grouped by area). Database work goes behind a method on `DbConn` in `src-tauri/src/db/mod.rs` that matches exhaustively on the backend, with implementations in `db/postgres.rs` and `db/sqlite.rs` and SQL quoting helpers in `db/sql.rs`. Don't branch on the backend in handlers. TypeScript wrappers go in `src/lib/commands.ts` with matching types in `src/lib/types.ts`. Register new commands in `src-tauri/src/lib.rs`.

## AI Providers

Features in `src-tauri/src/ai/features.rs` build a `Turn` and call `ai::run`; they never branch on the provider. Each provider is a row in `PROVIDERS` (`ai/mod.rs`) with a `Protocol`, and unknown ids fall back to OpenAI-compatible. To add a provider that speaks an existing protocol, add a row. For a new protocol, add a variant plus one file (like `ai/codex.rs`) with `run` and a status check, and handle the variant in `run` and `provider_status`.

DB tools are defined once in `ai/tools.rs` (MCP shape, with the OpenAI form derived from it) and run by `tools::execute`. CLI agents reach them through `mcp_server.rs`, limited to the turn's `Toolset`.

## Local Persistence

App-level data (chat history, query history, saved queries) uses SQLite via `src-tauri/src/app_db.rs`. Connection details live in the `connection` table; passwords live in the OS keychain (service `com.selekt.desktop`, key `conn:<id>`). On Linux without a Secret Service they fall back to a `0600` `secrets.json` beside the app database; go through `keychain_store` / `keychain_get` / `keychain_delete` in `commands/storage.rs` rather than calling `keyring` directly. On startup, any passwords left in the old `connection.password` column are moved to the keychain and the column is dropped. Workspace state (open tabs, editor text) persists per-connection via `src/lib/workspace.ts`.

AI chat turns are recorded for every provider through `src-tauri/src/recorder.rs` (prompt + `<context>`, thinking, text, tool calls, full tool results, in stream order) so any chat can be rebuilt from `llm_message` / `llm_message_content`. New providers feed the recorder; they don't write messages themselves. Replays choose what to send: `history_to_openai` rebuilds messages as sent, `with_transcript` (fresh provider sessions) drops thinking and stale context.

## Component Patterns

- Icons: `@phosphor-icons/react` (duotone weight for object icons, bold for actions).
- Toasts: `sonner` via `toast.success()` / `toast.error()`.
- Panels: `react-resizable-panels` for split views.
- Modals/slide-overs: `createPortal` to `document.body` with `animate-slide-in-right` or `animate-scale-in` classes.
- Destructive actions: `window.confirm()` before DROP/TRUNCATE/DELETE/clear operations.
