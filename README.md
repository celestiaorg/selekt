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
