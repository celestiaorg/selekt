<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" alt="Selekt icon" width="128" height="128">
</p>

<h1 align="center">Selekt</h1>

<p align="center">A native PostgreSQL and SQLite desktop client with an AI assistant that acts on your database. Built with Tauri, Rust, React, and TypeScript.</p>

## Features

- **Connections**: PostgreSQL (with SSL or a managed SSH tunnel) and SQLite files; passwords stay in the OS keychain
- **Schema browser**: Every object in your database, with right-click actions and table creation
- **Data grid**: Sort, filter (including plain-English filters), edit, import, and export rows
- **SQL editor**: Autocomplete, multi-statement scripts, query plans, snippets, history, and saved queries with placeholders
- **Database tools**: ER diagrams, schema diff, active sessions, LISTEN/NOTIFY monitor, backup and restore
- **AI assistant**: Multi-chat panel that runs queries, opens tables, applies filters, and draws charts through Selekt's built-in MCP server
- **AI in the editor**: Generate with `⌘I`, rewrite a selection with `⌘K`, ghost-text completions, and one-click error fixes
- **Reports**: Dashboards from a prompt: KPIs, charts, tables, and maps with filters, saved per connection

## Requirements

- [Rust](https://www.rust-lang.org/tools/install) (1.94+)
- [Node.js](https://nodejs.org/) (20.19+) and [pnpm](https://pnpm.io/)
- Optional, for AI features: a coding agent CLI (Claude Code, Codex, OpenCode, Antigravity, or Grok Build) or any OpenAI-compatible API

## Development

```bash
pnpm install
pnpm tauri dev
```

## Build

```bash
pnpm tauri build
```

### macOS

Open `Selekt_<version>_universal.dmg` and drag Selekt to Applications. It runs on Apple Silicon and Intel. If the release wasn't notarized, macOS says the app is damaged; clear the quarantine flag once:

```bash
xattr -dr com.apple.quarantine /Applications/Selekt.app
```

### Linux

Install the release package for your distro (x86_64 or arm64). Releases are built on Ubuntu 24.04, so they need glibc 2.39 or newer: Ubuntu 24.04, Debian 13, Fedora 40, Arch, or later.

```bash
sudo apt install ./Selekt_<version>_amd64.deb              # Debian, Ubuntu
sudo dnf install ./Selekt-<version>-1.x86_64.rpm           # Fedora
sudo pacman -U ./selekt-<version>-1-x86_64.pkg.tar.zst     # Arch Linux
```

Anywhere else, run the `.AppImage`. Check downloads with `sha256sum --check --ignore-missing SHA256SUMS`.

Saved passwords go to the Secret Service keyring (GNOME Keyring or KWallet). Without one, Selekt keeps them in `secrets.json` next to its database, readable only by you. A password moves to the keyring the next time you save it while one is running.

Building on Linux needs the WebKitGTK and D-Bus headers:

```bash
sudo apt-get install libwebkit2gtk-4.1-dev librsvg2-dev patchelf libdbus-1-dev   # Debian, Ubuntu
sudo pacman -S --needed base-devel webkit2gtk-4.1 librsvg dbus                     # Arch Linux
```

## Releasing

The version lives in `src-tauri/Cargo.toml` only. `scripts/version.sh` prints it, and `scripts/version.sh X.Y.Z` sets it (with `Cargo.lock`). Commit the bump, then tag it:

```bash
scripts/version.sh 0.2.0
git commit -am "chore: release v0.2.0"
git tag v0.2.0 && git push origin main v0.2.0
```

`.github/workflows/release.yml` builds the macOS and Linux packages and opens a draft release. It fails if the tag doesn't match the version. Run it by hand to get build artifacts without a release. Its header lists the secrets that turn on macOS signing and notarization, and the required `TAURI_SIGNING_PRIVATE_KEY` that signs updates. The macOS app and the AppImages update themselves from the release's `latest.json`; the distro packages update through their package manager.

## AI Setup

Selekt has no AI service of its own. Open **Settings** (`⌘,`) → **Providers** and either:

- Sign in to a coding agent you already have installed (`claude auth login`, `codex login`, `opencode auth login`, `agy`, or `grok login`), then click **Refresh**, or
- Enter an OpenAI-compatible base URL and API key (OpenAI, Anthropic, Gemini, OpenRouter, Ollama, LM Studio, vLLM, …)

Agents run in an empty scratch folder and reach your database only through Selekt's MCP server. See [`src-docs/src/pages/ai/providers.mdx`](src-docs/src/pages/ai/providers.mdx) for details.

## Website & docs

The landing page lives in `src-web/` (`pnpm web:dev`) and the user docs in `src-docs/` ([Vocs](https://vocs.dev), `pnpm docs:dev`, pages in `src-docs/src/pages/`). On every push to `main` that touches either, `.github/workflows/pages.yml` publishes the landing page at the GitHub Pages root and the docs under `/docs`. Enable it once in the repo's **Settings → Pages → Source: GitHub Actions**.

## Screenshots

The landing page images in `src-web/public/images/` and the docs images in `src-docs/src/images/` (scenes named `docs-*`) are generated from the real app:

```bash
pnpm screenshots                 # every scene
pnpm screenshots ai-panel cmd-k  # just these
```

The script (`scripts/screenshots.sh`) starts a demo Postgres in Docker (`selekt-demo-db` on port 5555, seeded from `src-web/public/seed.sql`). It then launches `pnpm tauri dev` against a throwaway app DB (with `SELEKT_SCREENSHOTS=1`) and drives each scene. Finally it captures the window with `screencapture` and frames it at 1x. Requirements: macOS, Docker, and Screen Recording permission for the app you run it from (System Settings → Privacy & Security → Screen & System Audio Recording). Quit any `tauri dev` running from the same checkout first. The app never takes focus: it launches without activating, renders in an invisible click-through window, and becomes visible behind your other windows only for the instant of each capture. `scripts/frame-window.swift` then repaints the traffic lights (inactive windows draw them grey) and adds the window shadow.

Scenes live in `src/lib/scenes.ts`, which loads only in dev. The script calls `GET /__scene?name=<scene>` (a Vite middleware in `vite.config.ts`). That request returns once the app has rendered the scene. AI output is canned through `devInvokeHook` in `src/lib/commands.ts`, so shots are deterministic and need no agent. To add a scene, add an entry to `scenes` with its output `file` and a `run()` that opens tabs, runs real queries with `executeQuery`, and sets store state. Make `run()` wait for the rendered result with `waitFor`. A `file` with a path (like the `docs-*` scenes) is written relative to the repo root. A `crop()` returning a window rect cuts that region out at full resolution instead of framing the whole window; the app moves itself to a Retina display when one is attached, so crops come out at 2x. Some docs scenes create their own data in the demo database (a `staging` schema for Schema Diff, `checkout` and `analyst` roles with live sessions for Active Sessions); every scene drops it again before it runs. The report scenes save a real report through the `create_report` tool (via the dev-only `dev_run_tool` command, which needs `SELEKT_SCREENSHOTS`), so every block query runs against the demo database. Docs pages import the images (`import shot from "../../images/x.png"`) so they pick up the docs base path.
