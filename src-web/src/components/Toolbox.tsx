import { Reveal } from "./Reveal";

const TOOLS = [
  ["SSH tunnels & SSL", "Reach databases behind a bastion host. PostgreSQL and SQLite."],
  [
    "Full object browser",
    "Tables, views, materialized views, partitions, functions, triggers, sequences, enums, extensions, roles, RLS policies.",
  ],
  ["Inline data editing", "Edit, insert, and delete rows in the grid, then apply as one batch. Copy rows as INSERT."],
  ["Query plan visualizer", "EXPLAIN ANALYZE as a readable tree, plus an AI read of where the time goes."],
  ["ER diagram", "A zoomable map of your tables and foreign keys."],
  ["Schema diff", "Compare two connections and get the SQL that brings the target in line."],
  ["Import & export", "Load CSV or JSON into a table. Export tables or results as CSV, JSON, or SQL."],
  ["Multi-statement results", "Run a script and get one result tab per statement."],
  ["LISTEN / NOTIFY monitor", "Subscribe to channels and watch notifications arrive live."],
  ["Active sessions", "See what’s running on the server right now."],
  ["History & snippets", "Every query is saved. Saved queries take ${placeholders} you fill in at run time."],
  ["Keyboard-first", "Command palette on ⌘P, a cheatsheet on ⌘/, and shortcuts for everything else."],
] as const;

export function Toolbox() {
  return (
    <section className="features" id="toolbox">
      <div className="container">
        <Reveal>
          <div className="section-label">The rest of the toolbox</div>
          <h2 className="section-title">Everything you&rsquo;d expect from a serious SQL client</h2>
        </Reveal>

        <Reveal className="toolbox-grid">
          {TOOLS.map(([title, desc]) => (
            <div key={title} className="toolbox-item">
              <div className="toolbox-title">{title}</div>
              <div className="toolbox-desc">{desc}</div>
            </div>
          ))}
        </Reveal>
      </div>
    </section>
  );
}
