import { Wordmark } from "./Wordmark";
import { DownloadIcon } from "./icons";

export function Navbar() {
  return (
    <header>
      <nav className="container">
        <a className="brand" href="#">
          <img src="images/selekt-icon.png" alt="Selekt" width="52" height="52" />
          <Wordmark className="nav-wordmark" />
        </a>
        <div className="nav-links">
          <a href="#features">Features</a>
          <a href="#agents">AI agents</a>
          <a href="#toolbox">Toolbox</a>
          <a href="docs/">Docs</a>
          <a href="https://github.com/celestiaorg/selekt" target="_blank" rel="noopener">
            GitHub
          </a>
        </div>
        <a href="#download" className="button nav-cta">
          <DownloadIcon /> Download
        </a>
      </nav>
    </header>
  );
}
