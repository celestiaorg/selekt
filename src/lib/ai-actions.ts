import { createElement } from "react";
import { createRoot } from "react-dom/client";
import { useStore } from "./store";
import { PromptDialog } from "@/components/PromptDialog";

/** Imperative text prompt (window.prompt is unavailable in the macOS webview). Resolves null on cancel. */
export function promptText(
  title: string,
  placeholder = "",
  initial = "",
  submitLabel = "Ask AI",
): Promise<string | null> {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const root = createRoot(host);
  return new Promise((resolve) => {
    const onDone = (v: string | null) => {
      root.unmount();
      host.remove();
      resolve(v);
    };
    root.render(createElement(PromptDialog, { title, placeholder, initial, submitLabel, onDone }));
  });
}

const ask = (prompt: string) => useStore.getState().askAi(prompt);
const ref = (schema: string, table: string) =>
  useStore.getState().activeConnection?.db_type === "sqlite" ? `"${table}"` : `"${schema}"."${table}"`;

export const aiActions = {
  explainTable: (schema: string, table: string) =>
    ask(
      `Explain the table ${ref(schema, table)}: its likely purpose, what each column means, and how it relates to other tables. ` +
        `Infer from column names, types, constraints, foreign keys (both directions), and a small sample of rows (LIMIT 5).`,
    ),

  profileTable: (schema: string, table: string) =>
    ask(
      `Profile the data in ${ref(schema, table)}. Run aggregate SQL only (do not dump rows): row count, and per column the null %, distinct count, ` +
        `min/max (or min/max length for text), and obvious outliers. Then flag columns that likely contain PII and any data-quality issues ` +
        `(inconsistent formats, orphaned references, suspicious defaults, duplicates). Present the profile as a table followed by findings.`,
    ),

  generateTestData: (schema: string, table: string, rows: number) =>
    ask(
      `Generate ${rows} rows of realistic test data for ${ref(schema, table)}. Inspect its columns, constraints, unique keys, and foreign keys first; ` +
        `reference existing parent rows for FKs and respect NOT NULL, CHECK, and UNIQUE constraints. Show me the INSERT statements and ` +
        `DO NOT run them until I explicitly confirm.`,
    ),

  explainColumn: (schema: string, table: string, column: string) =>
    ask(
      `Explain the column "${column}" in ${ref(schema, table)}: what it likely stores, its type and constraints, any foreign keys or indexes on it, ` +
        `and what its values look like (use aggregate queries such as distinct count, null %, and the most common values).`,
    ),

  schemaHealthCheck: (schema: string) =>
    ask(
      `Run a health check on the "${schema}" schema. Look for: foreign keys without a supporting index, unused indexes ` +
        `(PostgreSQL: pg_stat_user_indexes with idx_scan = 0), duplicate/redundant indexes, tables without a primary key, missing NOT NULL / ` +
        `FK / UNIQUE constraints that the data suggests, and normalization smells. For each finding give the suggested DDL, but DO NOT apply any of it.`,
    ),

  writeMigration: (description: string) =>
    ask(
      `Write a migration for this change: ${description}\n\nInspect the relevant tables first. Return two SQL blocks labeled UP and DOWN, ` +
        `where DOWN fully reverts UP. Do not run them.`,
    ),

  documentSchema: (schema: string) =>
    ask(
      `Document every table in the "${schema}" schema as Markdown. For each table: a one-line purpose, a column table ` +
        `(name, type, nullable, default, description), primary key, foreign keys, and indexes. Start with a short overview of how the tables relate. ` +
        `Reply with the Markdown document only.`,
    ),

  searchAllData: (schema: string, term: string) =>
    ask(
      `Search all data in the "${schema}" schema for "${term}". Find the text-like columns (text, varchar, char, citext, json cast to text) ` +
        `and run UNION ALL queries using ILIKE (LIKE for SQLite) that return table name, column name, and the matching value, with a LIMIT per ` +
        `table and overall (at most 200 rows). Batch large schemas into several queries. Summarize where matches were found.`,
    ),
};
