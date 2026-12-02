import type { CSSProperties } from "react";
import { Reveal } from "./Reveal";

const FEATURES = [
  {
    title: "Agentic AI",
    desc: "The assistant doesn’t just write SQL — it runs queries, opens tables, applies filters, draws charts, and navigates your schema through Selekt’s built-in MCP server. It acts on your database, not just talks about it.",
  },
  {
    title: "AI Reports",
    desc: "Ask for a dashboard and the assistant builds one: KPIs, charts, tables, heatmaps, and maps under a row of filters, saved per connection. Queries run in Selekt, so result rows never reach the model and big tables cost no tokens.",
  },
  {
    title: "Natural Language Filters",
    desc: "Type English in any table’s filter bar. “Shipped orders over $200” becomes a WHERE clause against your actual schema. Ask something that spans tables and Selekt writes the full query in a new tab.",
  },
  {
    title: "Cmd+I to Generate",
    desc: "Open the prompt bar in the editor, describe what you need in plain English, and AI generates the full query. Optionally auto-runs read-only queries.",
  },
  {
    title: "Cmd+K to Edit",
    desc: "Select SQL, hit Cmd+K, describe your change. AI rewrites the selection inline and shows a diff you can accept or reject with a keystroke.",
  },
  {
    title: "AI Quick Fix",
    desc: "Query fails? Selekt reads the error and your schema, explains what went wrong, and shows the corrected SQL right under it. Apply & run in one click.",
  },
  {
    title: "Ghost-Text Autocomplete",
    desc: "Opt-in, Copilot-style completions in the SQL editor. AI predicts the rest of the clause from your schema — joins, WHERE conditions, whole subqueries. Tab to accept.",
  },
  {
    title: "One-Click AI Actions",
    desc: "Right-click a table to explain it, profile its data, or generate realistic test rows. Run a schema health check, write an UP/DOWN migration, or document a whole schema.",
  },
  {
    title: "Free & Open Source",
    desc: "MIT licensed. No subscriptions, no seat limits, no feature gates. Use the coding agent you already have for the AI features, or use Selekt as a straight SQL client.",
  },
] as const;

export function Features() {
  return (
    <section className="features" id="features">
      <div className="container">
        <Reveal>
          <div className="section-label">What sets Selekt apart</div>
          <h2 className="section-title">AI-native, Rust-fast, actually free</h2>
        </Reveal>

        <Reveal className="features-grid">
          {FEATURES.map((f, i) => (
            <div
              key={f.title}
              className="feature-card"
              style={{ "--i": i } as CSSProperties}
            >
              <div className="feature-num">{String(i + 1).padStart(2, "0")}</div>
              <div className="feature-title">{f.title}</div>
              <div className="feature-desc">{f.desc}</div>
            </div>
          ))}
        </Reveal>
      </div>
    </section>
  );
}
