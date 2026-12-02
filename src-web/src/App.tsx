import { Navbar } from "./components/Navbar";
import { Hero } from "./components/Hero";
import { Showcase } from "./components/Showcase";
import { FeatureShowcase } from "./components/FeatureShowcase";
import { Themes } from "./components/Themes";
import { BringYourOwnAgent } from "./components/BringYourOwnAgent";
import { Toolbox } from "./components/Toolbox";
import { Download } from "./components/Download";
import { Footer } from "./components/Footer";
import { Divider } from "./components/Divider";
import { Reveal } from "./components/Reveal";

export default function App() {
  return (
    <>
      <Navbar />
      <Hero />
      <Showcase />
      <Divider />
      <BringYourOwnAgent />
      <Divider />

      <section id="features" style={{ padding: "80px 0" }}>
        <div className="container">
          <Reveal>
            <div className="section-label">What sets Selekt apart</div>
            <h2 className="section-title" style={{ maxWidth: "none" }}>
              AI-native, Rust-fast, free
            </h2>
          </Reveal>
          <FeatureShowcase
            label="Agentic AI"
            title="Let it drive the app"
            description="Not just a chat window. Selekt&#8217;s AI runs queries, opens tables, applies filters, generates charts and reports, and navigates your schema. Ask a question and watch the answer appear in your workspace."
            imageSrc="images/ai-panel-screenshot.png"
            imageAlt="Selekt AI assistant finding customers with no orders, showing generated SQL, formatted results table, and analysis"
            imageFrom="right"
            imageStyle={{ top: -85, right: -50 }}
          />
        </div>
      </section>

      <section id="reports" style={{ padding: "40px 0" }}>
        <div className="container">
          <FeatureShowcase
            label="Reports"
            title="Dashboards from a prompt"
            description="Ask for a report and the assistant builds a saved dashboard: KPIs with targets and trends, charts, tables, heatmaps, and maps on a grid, with filters on top. Ask for changes and it edits the report in place. Queries run inside Selekt, so your rows never pass through the model."
            reversed
            imageSrc="images/reports.png"
            imageAlt="A Selekt sales report with revenue, order, and cancellation KPIs, a revenue and orders chart by month, revenue by category, and a revenue map"
            imageFrom="left"
            imageStyle={{ top: -60, left: -320 }}
          />
        </div>
      </section>

      <section style={{ padding: "40px 0" }}>
        <div className="container">
          <FeatureShowcase
            label="Cmd+K to Edit"
            title="Edit SQL with a prompt"
            description={
              <>
                Select SQL, hit{" "}
                <kbd>
                  <kbd>⌘</kbd>
                  <kbd>K</kbd>
                </kbd>
                , describe your change. AI rewrites the selection inline and shows a diff with new lines highlighted in
                green. Accept or reject with a keystroke.
              </>
            }
            imageSrc="images/cmd-k-post-gen.png"
            imageAlt="Cmd+K inline edit showing a HAVING clause added with green diff highlighting and accept/reject buttons"
            imageFrom="right"
            imageStyle={{ top: "-15%", right: -344 }}
            compactDescription
          />
        </div>
      </section>

      <section style={{ padding: "40px 0" }}>
        <div className="container">
          <FeatureShowcase
            label="Cmd+I to Generate"
            title="Describe it, generate it"
            description={
              <>
                Hit{" "}
                <kbd>
                  <kbd>⌘</kbd>
                  <kbd>I</kbd>
                </kbd>{" "}
                to open a prompt bar right in the editor. Describe what you need in plain English and AI generates the
                full query. Read-only queries can auto-run so you see results instantly.
              </>
            }
            reversed
            imageSrc="images/cmd-i-generate.png"
            imageAlt="Cmd+I generate bar with natural language prompt"
            imageFrom="right"
            imageStyle={{ top: "-15%", right: -344 }}
            compactDescription
          />
        </div>
      </section>

      <section style={{ padding: "40px 0" }}>
        <div className="container">
          <FeatureShowcase
            label="Natural Language Filters"
            title="Filter in plain English"
            description={
              <>
                Type &ldquo;shipped orders over $200&rdquo; in the filter bar and AI resolves it to a proper{" "}
                <code>WHERE</code>
                clause. The generated SQL is shown inline so you can verify exactly what&#8217;s running. Or just type
                raw SQL; the bar accepts both. Ask something that spans tables and Selekt writes the full query in a new
                tab.
              </>
            }
            imageSrc="images/nl-filter.png"
            imageAlt="Natural language filter showing 'shipped orders over $200' resolved to SQL with 2 matching rows"
            imageFrom="left"
            imageStyle={{ top: "-5%", left: -248 }}
          />
        </div>
      </section>

      <section style={{ padding: "40px 0" }}>
        <div className="container">
          <FeatureShowcase
            label="AI Quick Fix"
            title="Errors fixed in one click"
            description="When a query fails, Selekt reads the error and your schema, explains what went wrong, and shows the corrected SQL right below it. Apply & run in one click. No more copy-pasting error messages into a chat window."
            reversed
            imageSrc="images/ai-quick-fix-2.png"
            imageAlt="AI quick fix showing a column name error with an Apply Fix button"
            imageFrom="left"
            imageStyle={{ top: -260, left: -280 }}
          />
        </div>
      </section>

      <section style={{ padding: "40px 0" }}>
        <div className="container">
          <FeatureShowcase
            label="Ghost-Text Autocomplete"
            title="Autocomplete that knows your schema"
            description={
              <>
                Opt-in, Copilot-style completions in the SQL editor. AI predicts the rest of the clause from your
                schema: joins, <code>WHERE</code> conditions, whole subqueries. <kbd>Tab</kbd> to accept.
              </>
            }
            imageSrc="images/ghost-text.png"
            imageAlt="SQL editor with a grey ghost-text suggestion completing a JOIN, WHERE, GROUP BY, and ORDER BY"
            imageFrom="right"
            imageStyle={{ top: "-15%", right: -344 }}
            compactDescription
          />
        </div>
      </section>

      <section style={{ padding: "40px 0" }}>
        <div className="container">
          <FeatureShowcase
            label="One-Click AI Actions"
            title="Answers on right-click"
            description={
              <>
                Right-click a table to explain it, profile its data, or generate realistic test rows. From the command
                palette, run a schema health check, write an <code>UP</code>/<code>DOWN</code> migration, or document a
                whole schema.
              </>
            }
            reversed
            imageSrc="images/ai-actions.png"
            imageAlt="A table's context menu in the sidebar with Explain this table, Profile data, and Generate test data actions"
            imageFrom="left"
            imageStyle={{ top: -150, left: -40 }}
          />
        </div>
      </section>

      <Divider />
      <Toolbox />
      <Divider />
      <Themes />
      <Divider />
      <Download />
      <Footer />
    </>
  );
}
