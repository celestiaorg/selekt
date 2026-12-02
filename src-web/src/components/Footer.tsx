import { Wordmark } from "./Wordmark";

const GITHUB_URL = "https://github.com/joshcrawmer4/selekt";

const LINKS = [
  { label: "Docs", href: "docs/" },
  { label: "GitHub", href: GITHUB_URL },
  { label: "Releases", href: `${GITHUB_URL}/releases` },
  { label: "Issues", href: `${GITHUB_URL}/issues` },
  { label: "License", href: `${GITHUB_URL}/blob/main/LICENSE` },
] as const;

export function Footer() {
  return (
    <footer className="footer">
      <div className="container">
        <div className="footer-inner">
          <div className="footer-left">
            <Wordmark className="footer-wordmark" />
            <span className="footer-copy">&copy; 2026 Selekt</span>
          </div>
          <div className="footer-links">
            {LINKS.map((l) => (
              <a
                key={l.label}
                href={l.href}
                className="footer-link"
                target="_blank"
                rel="noopener"
              >
                {l.label}
              </a>
            ))}
          </div>
        </div>
      </div>
    </footer>
  );
}
