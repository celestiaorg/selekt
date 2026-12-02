import { Reveal } from "./Reveal";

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
    <section style={{ padding: "80px 0" }}>
      <div className="container">
        <Reveal
          style={{
            maxWidth: 680,
            margin: "0 auto",
            textAlign: "center",
          }}
        >
          <div className="section-label">Bring Your Own Agent</div>
          <h2
            className="section-title"
            style={{
              textAlign: "center",
              marginInline: "auto",
              marginBottom: 20,
            }}
          >
            The AI you already pay for.
          </h2>
          <p
            style={{
              color: "var(--text-2)",
              fontSize: 15,
              lineHeight: 1.7,
            }}
          >
            Selekt runs AI through the coding-agent CLI you&rsquo;re already
            signed in to. Your subscription, your models, no extra API bill.
            Pick a provider and model per chat. Selekt doesn&rsquo;t proxy
            anything or charge for AI, and you don&rsquo;t need an account with
            us.
          </p>

          <div
            style={{
              display: "flex",
              justifyContent: "center",
              alignItems: "center",
              gap: 36,
              marginTop: 36,
              flexWrap: "wrap",
            }}
          >
            {AGENTS.map((p) => (
              <div
                key={p.name}
                style={{ display: "flex", alignItems: "center", gap: 8 }}
              >
                <img
                  src={p.icon}
                  alt=""
                  style={{
                    width: 20,
                    height: 20,
                    filter: "brightness(0) invert(0.85)",
                  }}
                />
                <span
                  style={{
                    fontFamily: "var(--font-mono)",
                    fontSize: 13,
                    color: "var(--text-2)",
                    fontWeight: 500,
                  }}
                >
                  {p.name}
                </span>
              </div>
            ))}
          </div>

          <p
            style={{
              marginTop: 24,
              fontFamily: "var(--font-mono)",
              fontSize: 13,
              color: "var(--text-3)",
            }}
          >
            Or any OpenAI-compatible API
          </p>
        </Reveal>
      </div>
    </section>
  );
}
