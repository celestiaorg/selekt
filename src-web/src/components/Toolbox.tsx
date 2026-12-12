const tools = [
  [
    "Connect and explore",
    "Open a SQLite file or connect to PostgreSQL over SSL or an SSH tunnel. Color-code your connections, browse database objects, and follow foreign keys across a zoomable ER diagram.",
  ],
  [
    "Write and tune SQL",
    "Complete table and column names from your schema. Run a script with a results tab for each statement, inspect query plans, and save queries with reusable parameters.",
  ],
  [
    "Edit and move data",
    "Filter rows, make changes in the grid, and apply them in a batch. Import CSV or JSON and export tables or results as CSV, JSON, or SQL.",
  ],
  [
    "Manage PostgreSQL",
    "Compare schemas and generate migration SQL, inspect active sessions, monitor notifications, and back up or restore a database.",
  ],
];

export function Toolbox() {
  return (
    <section className="container toolbox" id="toolbox">
      <div>
        <p className="label">Toolbox</p>
        <h2>
          Prefer to write <em>SQL?</em>
        </h2>
        <p>All the core database tools work without AI.</p>
        <a className="text-link" href="docs/">
          Read the docs →
        </a>
      </div>
      <div>
        {tools.map(([title, description]) => (
          <details key={title}>
            <summary>{title}</summary>
            <p>{description}</p>
          </details>
        ))}
      </div>
    </section>
  );
}
