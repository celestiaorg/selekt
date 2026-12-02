import { Navbar } from "./components/Navbar";
import { Hero } from "./components/Hero";
import { Showcase } from "./components/Showcase";
import { Features } from "./components/Features";
import { FeatureShowcase } from "./components/FeatureShowcase";
import { Themes } from "./components/Themes";
import { TechStack } from "./components/TechStack";
import { BringYourOwnAgent } from "./components/BringYourOwnAgent";
import { Toolbox } from "./components/Toolbox";
import { Download } from "./components/Download";
import { Footer } from "./components/Footer";
import { Divider } from "./components/Divider";

export default function App() {
  return (
    <>
      <Navbar />
      <Hero />
      <Showcase />
      <Divider />

      <Features />
      <Divider />

      <section id="ai" style={{ padding: "80px 0" }}>
        <div className="container">
          <FeatureShowcase
            label="AI Assistant"
            title="AI that acts"
            description="Not just a chat window. Selekt&#8217;s AI drives the app&#8201;&#8212;&#8201;it runs queries, opens tables, applies filters, generates charts, and navigates your schema. Ask a question and watch the answer appear in your workspace."
            detail={
              <>
                Runs queries and shows results directly in the editor
                <br />
                Opens tables, switches schemas, applies filters
                <br />
                Generates charts from results
              </>
            }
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
            description="Ask for a report and the assistant builds a saved dashboard: KPIs, charts, tables, heatmaps, and maps on a grid, with filters on top. Queries run inside Selekt, so your rows never pass through the model."
            detail={
              <>
                KPIs with targets, trends, and change vs last period
                <br />
                Date, number, text, and dropdown filters
                <br />
                Ask for changes and it edits the report in place
              </>
            }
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
            label="Cmd+I to Generate"
            title="Describe it, generate it"
            description={
              <>
                Hit <code>Cmd+I</code> to open a prompt bar right in the
                editor. Describe what you need in plain English and AI generates
                the full query. Read-only queries can auto-run so you see
                results instantly.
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
            label="Cmd+K to Edit"
            title="Edit SQL with a prompt"
            description={
              <>
                Select SQL, hit <code>Cmd+K</code>, describe your change. AI
                rewrites the selection inline and shows a diff with new lines
                highlighted in green. Accept or reject with a keystroke.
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
            label="Natural Language Filters"
            title="Filter in plain English"
            description={
              <>
                Type &ldquo;shipped orders over $200&rdquo; in the filter bar
                and AI resolves it to a proper WHERE clause. The generated SQL is
                shown inline so you can verify exactly what&#8217;s running. Or
                just type raw SQL; the bar accepts both.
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

      <Divider />
      <Toolbox />
      <Divider />
      <Themes />
      <Divider />
      <TechStack />
      <Divider />
      <BringYourOwnAgent />
      <Divider />
      <Download />
      <Footer />
    </>
  );
}
