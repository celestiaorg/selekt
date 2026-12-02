---
name: Feature Gap Analysis
overview: Comprehensive feature gap analysis for Selekt, covering missing standard DB GUI features that every serious tool ships, and AI enhancements that would make the app feel magical.
todos: []
isProject: false
---

# Selekt -- Feature Gap Analysis

## What Already Exists (for context)

Selekt is already a solid foundation: Postgres + SQLite connections with SSL, schema browser (tables/views/functions), SQL editor with CodeMirror + schema-aware completion, inline data grid with CRUD + batch apply, query history + saved queries, export to CSV/JSON, active sessions monitor, and a full AI assistant panel with streaming tool-use (Claude CLI, Anthropic, OpenAI, Gemini, Ollama), inline SQL generation (Cmd+I), inline editing (Cmd+K), NL table filtering, AI charts, quick-fix on errors, and an MCP server. That's a strong start.

Here's what's missing.

---

## Part 1 -- Missing Standard DB GUI Features

These are table-stakes features that DataGrip, TablePlus, DBeaver, and Postico all ship. Grouped by priority.

### Tier 1: Users will notice these are missing immediately

- **Data Import** -- No CSV, JSON, or SQL file import. Every competitor has this. Users need to bulk-load data without writing `COPY` commands by hand.
- **EXPLAIN / Query Plan Visualizer** -- No `EXPLAIN ANALYZE` integration. The app runs queries but can't show execution plans. A visual tree/flamegraph of the plan is expected in any serious SQL tool.
- **SSH Tunnel Connections** -- No SSH tunneling. Most production Postgres instances sit behind a bastion host. Without this, the app is unusable for a large class of real-world setups.
- **Missing Object Types in Sidebar** -- The sidebar shows tables, views, and functions. Missing: **triggers**, **sequences**, **enums/custom types**, **extensions**, **materialized views** (with refresh action). These are core Postgres objects.
- **JSONB Viewer/Editor** -- No special handling for JSON/JSONB columns. Users get raw text. A collapsible tree viewer with syntax highlighting is standard.

### Tier 2: Power users will hit these within a week

- **Backup / Restore** -- No `pg_dump` / `pg_restore` integration. Even a simple "Export schema as SQL" would cover the 80% case.
- **Roles & Permissions Browser** -- No visibility into database roles, grants, or row-level security policies. Admins need this.
- **Multi-Statement Results** -- Running `SELECT 1; SELECT 2;` should show two result sets. Currently unclear if this is supported.
- **Copy Row as INSERT/UPDATE** -- Right-clicking a row should offer "Copy as INSERT statement". Extremely common workflow for debugging and data migration.
- **Table/Database Statistics** -- Table size on disk, index usage, dead tuples, cache hit ratio. Postgres exposes all of this in `pg_stat_*` views. A "Stats" tab next to Structure would be valuable.
- **Find & Replace in Editor** -- Standard Cmd+F / Cmd+H within the SQL editor (CodeMirror supports this but it may need explicit keybinding).
- **Connection Groups / Folders** -- No way to organize connections (e.g., "Production", "Staging", "Local"). Gets messy after 5+ connections.

### Tier 3: Nice-to-have polish

- **ER Diagram / Schema Visualization** -- Visual entity-relationship diagram. Mermaid or D3-based, showing FK relationships between tables.
- **Schema Diff** -- Compare schemas between two connections or two points in time.
- **LISTEN/NOTIFY Monitor** -- Postgres pub/sub debugging tool. Niche but beloved by those who use it.
- **Keyboard Shortcut Cheatsheet** -- The app has many shortcuts (Cmd+T, Cmd+P, Cmd+Shift+A, etc.) but no discoverable reference.
- **SQL Snippets / Templates** -- Beyond saved queries: parameterized templates like `SELECT * FROM $table WHERE $column = $value`.
- **Pinned / Favorite Tables** -- Quick access to frequently used tables without scrolling the sidebar.
- **Materialized View Refresh** -- One-click `REFRESH MATERIALIZED VIEW` from the sidebar context menu.
- **Table Partitioning Visibility** -- Show partition hierarchies in the sidebar.

---

## Part 2 -- Missing AI Enhancements

These would take Selekt from "has an AI chat panel" to "this app feels like it reads my mind." Grouped by impact.

### Tier 1: Wow-factor features

- **AI Query Plan Explainer** -- Run `EXPLAIN ANALYZE`, then have the AI interpret the plan in plain English: "This query is slow because of a sequential scan on `orders` (2.3M rows). Adding an index on `orders.customer_id` would make the join use an index lookup instead." Pair with a one-click "Apply suggestion" that generates the `CREATE INDEX` DDL.
- **Smart Schema Recommendations** -- AI analyzes the schema and suggests: missing indexes (based on query history + FK patterns), normalization issues, columns that should have constraints, unused indexes to drop. A "Health Check" panel.
- **AI Data Profiling** -- Select a table, get an instant AI-generated profile: column distributions, null percentages, outliers, likely PII columns (emails, SSNs, phone numbers), data quality issues. Think "pandas profiling" but conversational.
- **Contextual "Explain This"** -- Hover or right-click any table, column, constraint, or function and get an AI-generated explanation: "This column likely stores the UTC timestamp when the user's subscription was last renewed, based on naming and the FK to `subscriptions`."
- **AI-Powered Autocomplete (Copilot-style)** -- Ghost-text completion in the SQL editor that predicts the next clause based on schema context + query history. Not just column names -- full `WHERE` clauses, `JOIN` conditions, subqueries. The current completion is schema-aware token matching; this would be LLM-powered predictive text.

### Tier 2: Daily workflow magic

- **Test Data Generator** -- "Generate 1000 realistic rows for `users`" -- AI reads constraints, FKs, column names/types, and produces contextually appropriate fake data (real-looking names, valid emails, dates in range, FK references that exist). One-click insert.
- **AI Migration Writer** -- Describe a schema change in English ("add a `status` enum to orders with values pending, shipped, delivered, and backfill existing rows based on `shipped_at`") and get a reviewed, reversible migration script with `UP` and `DOWN`.
- **Natural Language Table Explorer** -- Beyond the current NL filter: type "show me customers who signed up this month and haven't placed an order" directly in the data grid search bar, and the AI writes + runs the full query (with joins across tables), displaying results inline. The current `ai_resolve_filter` only generates a `WHERE` clause for a single table.
- **Smart Error Recovery** -- When a query fails, don't just show the error. AI should automatically: (1) explain the error, (2) show the fix, (3) offer a one-click "Apply fix and re-run" button. The current `ai_quick_fix` is a good start but should be more prominent and automatic (toast with inline action, not requiring opening the AI panel).
- **Query History Intelligence** -- AI analyzes query history to surface: "You run this query 12 times a day -- want to save it?" or "These 3 queries always run together -- want to combine them into a saved workflow?"

### Tier 3: Delight features

- **AI-Generated Documentation** -- One-click "Document this schema" that produces markdown docs for every table, column, relationship, and constraint. Exportable. Keeps a living doc that updates as the schema changes.
- **Anomaly Alerts** -- AI monitors table data and flags anomalies: "The `orders` table grew by 340% today compared to the 30-day average" or "`null` rate in `email` column jumped from 0.1% to 23%."
- **Voice-to-SQL** -- Speak a query, see it materialize in the editor. macOS speech APIs are accessible from Tauri. Great for demos and accessibility.
- **AI Connection Troubleshooter** -- When a connection fails, AI reads the error + connection params and gives specific, actionable advice ("Your SSL mode is `verify-full` but you haven't provided a CA certificate. Either add the cert path or switch to `require` mode.").
- **Smart Clipboard** -- Copy a table name from Slack/docs, switch to Selekt, and the AI auto-suggests "Open table `orders`?" in a toast. Clipboard watching + context inference.
- **Semantic Search Across All Data** -- "Find any row mentioning 'refund' across all tables" -- AI picks likely text columns, builds `UNION` queries with `ILIKE`, returns unified results.

---

## Priority Recommendation

If building next, the highest-impact batch would be:

1. **Data Import** (CSV/JSON) -- unblocks real workflows
2. **EXPLAIN visualizer + AI explainer** -- the killer combo of standard + AI
3. **SSH Tunneling** -- unblocks production users
4. **Missing sidebar objects** (triggers, sequences, enums, extensions)
5. **AI Copilot autocomplete** -- the single most "magical" feeling feature
6. **JSONB viewer** -- small effort, big quality-of-life improvement
