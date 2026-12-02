import type { CSSProperties, ReactNode } from "react";
import { Reveal } from "./Reveal";

const TOOLS: [string, ReactNode][] = [
  ["SSH tunnels & SSL", "Reach PostgreSQL behind a bastion host, or over SSL."],
  [
    "Full object browser",
    "Tables, views, materialized views, partitions, functions, triggers, sequences, enums, extensions, roles, RLS policies.",
  ],
  [
    "Inline data editing",
    <>
      Edit, insert, and delete rows in the grid, then apply as one batch. Copy rows as <code>INSERT</code>.
    </>,
  ],
  [
    "Query plan visualizer",
    <>
      <code>EXPLAIN ANALYZE</code> as a readable tree, plus an AI read of where the time goes.
    </>,
  ],
  ["ER diagram", "A zoomable map of your tables and foreign keys."],
  ["Schema diff", "Compare two connections and get the SQL that brings the target in line."],
  ["Import & export", "Load CSV or JSON into a table. Export tables or results as CSV, JSON, or SQL."],
  ["Multi-statement results", "Run a script and get one result tab per statement."],
  ["LISTEN / NOTIFY monitor", "Subscribe to channels and watch notifications arrive live."],
  ["Active sessions", "See what’s running on the server right now."],
  [
    "History & snippets",
    <>
      Every query is saved. Saved queries take <code>{"${placeholders}"}</code> you fill in at run time.
    </>,
  ],
  [
    "Keyboard-first",
    <>
      Command palette on{" "}
      <kbd>
        <kbd>⌘</kbd>
        <kbd>P</kbd>
      </kbd>
      , a cheatsheet on{" "}
      <kbd>
        <kbd>⌘</kbd>
        <kbd>/</kbd>
      </kbd>
      , and shortcuts for everything else.
    </>,
  ],
];

export function Toolbox() {
  return (
    <section className="features" id="toolbox">
      <div className="container">
        <Reveal>
          <div className="section-label">The rest of the toolbox</div>
          <h2 className="section-title">Everything you&rsquo;d expect from a serious SQL client</h2>
        </Reveal>

        <Reveal className="toolbox-grid">
          {TOOLS.map(([title, desc], i) => (
            <div key={title} className="feature-card" style={{ "--i": i } as CSSProperties}>
              <div className="feature-num">{String(i + 1).padStart(2, "0")}</div>
              <div className="feature-title">{title}</div>
              <div className="feature-desc">{desc}</div>
            </div>
          ))}
        </Reveal>
      </div>
    </section>
  );
}
