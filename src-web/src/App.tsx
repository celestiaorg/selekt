import { Navbar } from "./components/Navbar";
import { Hero } from "./components/Hero";
import { Showcase } from "./components/Showcase";
import { BringYourOwnAgent } from "./components/BringYourOwnAgent";
import { Toolbox } from "./components/Toolbox";
import { Download } from "./components/Download";
import { Footer } from "./components/Footer";

export default function App() {
  return (
    <>
      <Navbar />
      <main>
        <Hero />
        <section className="container story" id="features">
          <div>
            <p className="label">Inside Selekt</p>
            <h2>
              From question to <em>dashboard.</em>
            </h2>
            <ol>
              <li>
                <h3>Ask about your data</h3>
                <p>
                  “How much revenue did each plan bring in last month?” Your AI agent reads the schema, joins the right
                  tables, and runs the query inside Selekt.
                </p>
              </li>
              <li>
                <h3>Check the SQL</h3>
                <p>
                  See the query alongside its results. Edit it yourself or ask the agent to exclude refunds and review
                  the diff before accepting.
                </p>
              </li>
              <li id="reports">
                <h3>Keep the answer fresh</h3>
                <p>
                  Ask for a sales dashboard with monthly trends and a plan filter. Selekt saves it with your connection
                  so you can refresh it next month.
                </p>
              </li>
            </ol>
          </div>
          <Showcase
            image="reports-ai"
            alt="Sales dashboard with revenue, order totals, monthly trends and the AI conversation that created it"
          />
        </section>
        <BringYourOwnAgent />
        <Toolbox />
        <Download />
      </main>
      <Footer />
    </>
  );
}
