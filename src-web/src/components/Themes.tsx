import { Reveal } from "./Reveal";

const SWATCHES: readonly { color: string; name: string; active?: boolean }[] = [
  { color: "#d48a96", name: "Rose" },
  { color: "#d4956a", name: "Copper" },
  { color: "#f5b13d", name: "Amber", active: true },
  { color: "#8bba6a", name: "Sage" },
  { color: "#5bbaa7", name: "Teal" },
  { color: "#8ab4d6", name: "Ice" },
  { color: "#a890d4", name: "Lavender" },
  { color: "#d47ab5", name: "Orchid" },
  { color: "#a0998f", name: "Slate" },
];

export function Themes() {
  return (
    <Reveal as="section" className="themes-section">
      <div className="container">
        <div className="section-label">Personalize</div>
        <h2
          className="section-title"
          style={{ textAlign: "center", marginInline: "auto" }}
        >
          Choose your accent
        </h2>
        <p
          style={{
            color: "var(--text-2)",
            maxWidth: 480,
            margin: "0 auto",
            fontSize: 15,
            lineHeight: 1.7,
          }}
        >
          Nine carefully tuned accent palettes, each with matching syntax
          highlighting, selection colors, and glow effects. All on the same warm
          dark canvas.
        </p>

        <div className="theme-swatches">
          {SWATCHES.map((s) => (
            <div key={s.name} className="theme-swatch-wrapper">
              <div
                className="theme-swatch"
                style={{
                  background: s.color,
                  borderColor: s.active
                    ? "var(--accent-bright)"
                    : "transparent",
                }}
              />
              <span className="theme-swatch-name">{s.name}</span>
            </div>
          ))}
        </div>
      </div>
    </Reveal>
  );
}
