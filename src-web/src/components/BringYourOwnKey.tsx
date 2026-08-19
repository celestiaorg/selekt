import { Reveal } from "./Reveal";

const PROVIDERS = [
  { name: "OpenAI", icon: "/images/openai.svg" },
  { name: "Anthropic", icon: "/images/anthropic.svg" },
  { name: "Gemini", icon: "/images/gemini.svg" },
  { name: "Mistral", icon: "/images/mistral.svg" },
  { name: "DeepSeek", icon: "/images/deepseek.svg" },
  { name: "Ollama", icon: "/images/ollama.svg" },
] as const;

export function BringYourOwnKey() {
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
          <div className="section-label">Bring Your Own Key</div>
          <h2
            className="section-title"
            style={{
              textAlign: "center",
              marginInline: "auto",
              marginBottom: 20,
            }}
          >
            Your API key. Your model. Your choice.
          </h2>
          <p
            style={{
              color: "var(--text-2)",
              fontSize: 15,
              lineHeight: 1.7,
            }}
          >
            Selekt doesn&rsquo;t route through a proxy or charge for AI usage.
            Plug in your own API key, run locally with Ollama, or use your
            existing Claude subscription. Choose your model, set a custom base
            URL if needed. No account with us required.
          </p>

          <div
            style={{
              display: "inline-flex",
              alignItems: "center",
              gap: 10,
              marginTop: 32,
              padding: "12px 24px",
              background: "var(--accent-soft)",
              border: "1px solid rgba(245, 177, 61, 0.15)",
              borderRadius: 8,
            }}
          >
            <img
              src="/images/anthropic.svg"
              alt=""
              style={{
                width: 18,
                height: 18,
                filter: "brightness(0) invert(0.85)",
              }}
            />
            <span
              style={{
                fontFamily: "var(--font-mono)",
                fontSize: 13,
                color: "var(--accent)",
                fontWeight: 500,
              }}
            >
              Claude Code subscribers&mdash;use your existing plan, no extra API
              costs
            </span>
          </div>

          <div
            style={{
              display: "flex",
              justifyContent: "center",
              alignItems: "center",
              gap: 40,
              marginTop: 32,
              flexWrap: "wrap",
            }}
          >
            {PROVIDERS.map((p) => (
              <div
                key={p.name}
                style={{
                  display: "flex",
                  alignItems: "center",
                  gap: 8,
                  opacity: 0.45,
                }}
              >
                <img
                  src={p.icon}
                  alt={p.name}
                  style={{
                    width: 20,
                    height: 20,
                    filter: "brightness(0) invert(0.7)",
                  }}
                />
                <span
                  style={{
                    fontFamily: "var(--font-mono)",
                    fontSize: 13,
                    color: "var(--text-3)",
                    fontWeight: 500,
                  }}
                >
                  {p.name}
                </span>
              </div>
            ))}
            <div
              style={{
                display: "flex",
                alignItems: "center",
                gap: 8,
                opacity: 0.45,
              }}
            >
              <span
                style={{
                  fontFamily: "var(--font-mono)",
                  fontSize: 13,
                  color: "var(--text-3)",
                  fontWeight: 500,
                }}
              >
                + any OpenAI-compatible API
              </span>
            </div>
          </div>
        </Reveal>
      </div>
    </section>
  );
}
