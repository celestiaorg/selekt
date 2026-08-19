import { Reveal } from "./Reveal";

export function TechStack() {
  return (
    <section className="features" style={{ padding: "80px 0" }}>
      <div className="container">
        <Reveal style={{ textAlign: "center" }}>
          <div className="section-label">Under the Hood</div>
          <h2
            className="section-title"
            style={{ textAlign: "center", marginInline: "auto" }}
          >
            Serious foundations
          </h2>
        </Reveal>

        <Reveal
          className="code-block"
          style={{ maxWidth: 680, margin: "0 auto" }}
        >
          <span className="cm">-- selekt.toml</span>
          <br />
          <span className="kw">runtime</span>{" "}
          <span className="op">=</span>{" "}
          <span className="str">&quot;Tauri v2&quot;</span>
          <br />
          <span className="kw">backend</span>{" "}
          <span className="op">=</span>{" "}
          <span className="str">&quot;Rust&quot;</span>
          <br />
          <span className="kw">frontend</span>{" "}
          <span className="op">=</span>{" "}
          <span className="str">&quot;React + TypeScript&quot;</span>
          <br />
          <span className="kw">styling</span>{" "}
          <span className="op">=</span>{" "}
          <span className="str">&quot;Tailwind CSS&quot;</span>
          <br />
          <span className="kw">editor</span>{" "}
          <span className="op">=</span>{" "}
          <span className="str">&quot;CodeMirror&quot;</span>
          <br />
          <span className="kw">state</span>{" "}
          <span className="op">=</span>{" "}
          <span className="str">&quot;Zustand&quot;</span>
          <br />
          <span className="kw">local_db</span>{" "}
          <span className="op">=</span>{" "}
          <span className="str">&quot;SQLite&quot;</span>
          <br />
          <br />
          <span className="cm">
            -- Native desktop app. No Electron. Small binary.
          </span>
          <br />
          <span className="cm">-- Queries execute in Rust.</span>
        </Reveal>
      </div>
    </section>
  );
}
