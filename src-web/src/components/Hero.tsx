import { Wordmark } from "./Wordmark";
import { DownloadIcon, GitHubIcon } from "./icons";

const GITHUB_URL = "https://github.com/joshcrawmer4/selekt";

const ROTATING_WORDS = ["SQL", "English", "queries", "charts", "data"];

export function Hero() {
  return (
    <section className="hero">
      <div className="hero-glow" />
      <div className="container">
        <Wordmark className="hero-wordmark" />

        <img src="/images/selekt-icon.png" alt="" className="hero-icon" />

        <h1 className="hero-headline">
          The database client for people who{" "}
          <em>think in</em>{" "}
          <span className="hero-rotate">
            {ROTATING_WORDS.map((word) => (
              <span key={word} className="hero-rotate-word">
                {word}
              </span>
            ))}
          </span>
        </h1>

        <p className="hero-sub">
          Agentic AI. Built with Rust. Free and open source.
        </p>

        <div className="hero-actions">
          <a href="#download" className="btn-primary">
            <DownloadIcon />
            Download for Mac
          </a>
          <a
            href={GITHUB_URL}
            className="btn-secondary"
            target="_blank"
            rel="noopener"
          >
            <GitHubIcon />
            View on GitHub
          </a>
        </div>

        <p className="hero-meta">
          macOS &mdash; Supports PostgreSQL &amp; SQLite
        </p>
      </div>
    </section>
  );
}
