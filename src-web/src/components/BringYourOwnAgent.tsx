// Grok Build is the renamed Cursor CLI and still uses Cursor's logo.
const AGENTS = [
  { name: "Claude Code", icon: "images/claude.svg" },
  { name: "Codex", icon: "images/codex.svg" },
  { name: "OpenCode", icon: "images/opencode.svg" },
  { name: "Antigravity", icon: "images/antigravity.svg" },
  { name: "Grok Build", icon: "images/cursor.svg" },
] as const;

export function BringYourOwnAgent() {
  return (
    <section id="agents">
      <div className="container">
        <p className="label">Optional AI</p>
        <h2>
          Bring your own <em>agent.</em>
        </h2>
        <p className="intro">
          Use the coding agent you’re already signed in to, or connect an OpenAI-compatible API. No Selekt account
          required.
        </p>
        <ul>
          {AGENTS.map(({ name, icon }) => (
            <li key={name}>
              <img src={icon} alt="" width="24" height="24" />
              {name}
            </li>
          ))}
        </ul>
        <a className="text-link" href="docs/ai/providers">
          Set up a provider →
        </a>
      </div>
    </section>
  );
}
