import { Reveal } from "./Reveal";

const FEATURES = [
  {
    num: "01",
    title: "Agentic AI",
    desc: "The AI assistant doesn\u2019t just write SQL\u2009\u2014\u2009it runs queries, opens tables, applies filters, generates charts, and navigates your schema. It acts on your database, not just talks about it.",
  },
  {
    num: "02",
    title: "Natural Language Filters",
    desc: "Type English in any table\u2019s filter bar. \u201CShipped orders over $200\u201D becomes a WHERE clause against your actual schema. Or type raw SQL. The bar accepts both.",
  },
  {
    num: "03",
    title: "Cmd+I to Generate",
    desc: "Open the prompt bar in the editor, describe what you need in plain English, and AI generates the full query. Optionally auto-runs read-only queries.",
  },
  {
    num: "04",
    title: "Cmd+K to Edit",
    desc: "Select SQL, hit Cmd+K, describe your change. AI rewrites the selection inline and shows a diff you can accept or reject with a keystroke.",
  },
  {
    num: "05",
    title: "AI Quick Fix",
    desc: "Query fails? Selekt reads the error, understands your schema, and offers a corrected query. One click to apply and keep going.",
  },
  {
    num: "06",
    title: "Free & Open Source",
    desc: "MIT licensed. No subscriptions, no seat limits, no feature gates. Bring your own AI key for the intelligence features, or use it as a straight SQL client for free.",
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
          {FEATURES.map((f) => (
            <div key={f.num} className="feature-card">
              <div className="feature-num">{f.num}</div>
              <div className="feature-title">{f.title}</div>
              <div className="feature-desc">{f.desc}</div>
            </div>
          ))}
        </Reveal>
      </div>
    </section>
  );
}
