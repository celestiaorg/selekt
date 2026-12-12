import { useState } from "react";
import { DownloadIcon, GitHubIcon } from "./icons";
import { Showcase } from "./Showcase";

const views = [
  {
    name: "AI assistant",
    icon: "M10 3Q10 12 1 13Q10 14 10 23Q11 14 19 13Q11 12 10 3ZM19 1V7M16 4H22",
    image: "ai-panel-screenshot",
    tip: "I compared signups with orders. Four new customers haven’t bought anything yet.",
    alt: "The AI assistant finding customers with no orders, with the generated SQL and matching rows open beside the chat",
  },
  {
    name: "SQL editor",
    icon: "M7 6L1 12L7 18M17 6L23 12L17 18M14 4L10 20",
    image: "hero-screenshot",
    tip: "I sorted customers by revenue. David leads with $1,438 from a single order.",
    alt: "SQL editor and data grid showing customer revenue by plan",
  },
  {
    name: "Reports",
    icon: "M3 20V12H7V20ZM10 20V4H14V20ZM17 20V8H21V20Z",
    image: "reports",
    tip: "I grouped sales by month and category. In Selekt, you can filter the whole dashboard by plan.",
    alt: "A sales report with revenue by category, monthly trends and a map",
  },
  {
    name: "ER diagram",
    icon: "M2 3H10V9H2ZM14 15H22V21H14ZM6 9V18H14M14 3H22V9H14ZM10 6H14",
    image: "er-diagram",
    tip: "Follow the lines from customers to orders. Each one shows you which columns to join.",
    alt: "A diagram of the relationships between customers, orders and products",
  },
];

function Waves() {
  return (
    <svg className="waves" aria-hidden="true" viewBox="0 0 1440 600" preserveAspectRatio="none">
      {Array.from({ length: 72 }, (_, i) => (
        <path
          key={i}
          d={`M-5 ${110 + i * 6} C210 ${-80 + i * 13} 290 ${520 - i * 4} 720 ${365 + i * 4} S1170 ${-80 + i * 12} 1445 ${95 + i * 6}`}
          strokeWidth={1.9 - i * 0.016}
          strokeDasharray={`0.1 ${7 + i * 0.05}`}
        />
      ))}
    </svg>
  );
}

function AppPreviews() {
  const [view, setView] = useState(views[0]);

  return (
    <div id="tour">
      <div className="tour-bar">
        <div className="guide">
          <img src="images/selekt-icon.png" width="72" height="72" alt="Selekt" />
          <p role="status">{view.tip}</p>
        </div>
        <div className="views" role="group" aria-label="App previews">
          {views.map((item) => (
            <button key={item.name} type="button" aria-pressed={item === view} onClick={() => setView(item)}>
              <svg
                aria-hidden="true"
                width="17"
                height="17"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.7"
                strokeLinejoin="round"
                strokeLinecap="round"
              >
                <path d={item.icon} />
              </svg>
              {item.name}
            </button>
          ))}
        </div>
      </div>
      <Showcase image={view.image} alt={view.alt} />
    </div>
  );
}

export function Hero() {
  return (
    <section className="hero">
      <Waves />
      <div className="container">
        <a className="hero-guide" href="#tour">
          <img src="images/selekt-icon.png" alt="" width="144" height="144" />
          <span>Let me show you ↓</span>
        </a>
        <h1>
          Speak fluent <em>database.</em>
        </h1>
        <p className="intro">
          Selekt is a native desktop client for PostgreSQL and SQLite. Write SQL, ask your AI agent, and build
          dashboards in one place.
        </p>
        <div className="actions">
          <a href="#download" className="button primary">
            <DownloadIcon />
            Download Selekt
          </a>
          <a href="https://github.com/celestiaorg/selekt" className="button" target="_blank" rel="noopener">
            <GitHubIcon />
            View on GitHub
          </a>
        </div>
        <p className="platforms">Free &amp; open source · macOS and Linux</p>
        <AppPreviews />
      </div>
    </section>
  );
}
