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

## AI Setup

1. Open the app and click the gear icon
2. Choose your AI provider (OpenAI, Anthropic, or Ollama)
3. Enter your API key
4. The AI assistant automatically knows your database schema
