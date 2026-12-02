import { useEffect, useRef } from "react";
import { Wordmark } from "./Wordmark";

const GITHUB_URL = "https://github.com/joshcrawmer4/selekt";

export function Navbar() {
  const navRef = useRef<HTMLElement>(null);

  useEffect(() => {
    const nav = navRef.current;
    if (!nav) return;

    function onScroll() {
      if (window.scrollY > 40) {
        nav!.style.background = "rgba(15, 14, 12, 0.95)";
        nav!.style.borderBottomColor = "var(--line)";
      } else {
        nav!.style.background = "rgba(15, 14, 12, 0.8)";
        nav!.style.borderBottomColor = "var(--line-soft)";
      }
    }

    window.addEventListener("scroll", onScroll, { passive: true });
    return () => window.removeEventListener("scroll", onScroll);
  }, []);

  return (
    <nav ref={navRef} className="nav">
      <div className="nav-brand">
        <img src="images/selekt-icon.png" alt="Selekt" className="nav-icon" />
        <Wordmark className="nav-wordmark" />
      </div>
      <div className="nav-links">
        <a href="#features" className="nav-link">
          Features
        </a>
        <a href="#ai" className="nav-link">
          AI
        </a>
        <a href="#toolbox" className="nav-link">
          Toolbox
        </a>
        <a href="docs/" className="nav-link">
          Docs
        </a>
        <a
          href={GITHUB_URL}
          className="nav-link"
          target="_blank"
          rel="noopener"
        >
          GitHub
        </a>
        <a href="#download" className="nav-cta">
          Download
        </a>
      </div>
    </nav>
  );
}
