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

The agent layer is [saddler](https://docs.rs/saddler). `ai::Ai` (managed state) builds the agent providers once (Claude Code, Codex, and the ACP agents OpenCode, Antigravity, Grok); any other provider id is an OpenAI-compatible endpoint built per request from the user's key and base URL. One-off features in `ai/features.rs` call `one_shot` (an ephemeral turn, structured output where `caps().structured_output`, else the toolset's JSON `text_hint`). Branch on `provider.caps()`, never on provider ids. Don't edit saddler from here: missing pieces get fixed upstream.

DB tools are defined once in `ai/tools.rs` and run by `tools::execute`. `SelektTools` serves them as a saddler `ToolHost`: over saddler's MCP server for agents (`mcp__selekt__<tool>`), in process for OpenAI-compatible endpoints, limited to the turn's `Toolset` through `allowed_tools`.

## Local Persistence

App-level data (chat history, query history, saved queries) uses SQLite via `src-tauri/src/app_db.rs`. Connection details live in the `connection` table; passwords live in the OS keychain (service `com.selekt.desktop`, key `conn:<id>`). On Linux without a Secret Service they fall back to a `0600` `secrets.json` beside the app database; go through `keychain_store` / `keychain_get` / `keychain_delete` in `commands/storage.rs` rather than calling `keyring` directly. On startup, any passwords left in the old `connection.password` column are moved to the keychain and the column is dropped. Workspace state (open tabs, editor text) persists per-connection via `src/lib/workspace.ts`.

Chat transcripts live in saddler's session store, in Selekt's database (tables `saddler_*`, sharing `AppDb`'s connection). Each `chat_session` row (title, connection, archived, model) has a saddler session with the same id, scoped to the connection. `ai/chat.rs` runs turns through `Sessions::run_turn`, which records every event and decides whether the provider resumes, gets the transcript injected (provider switch, fork) or rebuilds history (OpenAI-compatible). `chat_get_messages` maps the transcript back to the rows the chat UI reads. `ai/legacy.rs` copied pre-saddler chats (`llm_message`, `llm_message_content`, `chat_session_message`) once; those tables stay for one release.

## Component Patterns

- Icons: `@phosphor-icons/react` (duotone weight for object icons, bold for actions).
- Toasts: `sonner` via `toast.success()` / `toast.error()`.
- Panels: `react-resizable-panels` for split views.
- Modals/slide-overs: `createPortal` to `document.body` with `animate-slide-in-right` or `animate-scale-in` classes.
- Destructive actions: `window.confirm()` before DROP/TRUNCATE/DELETE/clear operations.
