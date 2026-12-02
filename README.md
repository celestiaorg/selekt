# Selekt

A beautiful PostgreSQL desktop client with built-in AI assistance. Built with Tauri, React, and TypeScript.

## Features

- **Connection Manager** — Save and manage multiple PostgreSQL connections with SSL support
- **Schema Browser** — Browse tables, views, and functions with a tree sidebar
- **Data Grid** — View table data with sorting, filtering, and pagination
- **Table Structure** — Inspect columns, indexes, and constraints
- **SQL Editor** — Write queries with syntax highlighting, autocompletion, and keyboard shortcuts
- **AI Assistant** — Get help writing, explaining, and optimizing SQL queries (supports OpenAI, Anthropic, Ollama)

## Requirements

- [Rust](https://www.rust-lang.org/tools/install) (1.77+)
- [Node.js](https://nodejs.org/) (18+)
- PostgreSQL database to connect to

## Development

```bash
npm install
npm run tauri dev
```

## Build

```bash
npm run tauri build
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

Releases are built by `.github/workflows/release-linux.yml`: push a `v*` tag for a draft release, or run it by hand for build artifacts.

## AI Setup

1. Open the app and click the gear icon
2. Choose your AI provider (OpenAI, Anthropic, or Ollama)
3. Enter your API key
4. The AI assistant automatically knows your database schema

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
