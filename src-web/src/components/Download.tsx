import { Reveal } from "./Reveal";
import { AppleIcon, WindowsIcon } from "./icons";

const RELEASES_URL = "https://github.com/joshcrawmer4/selekt/releases/latest";

export function Download() {
  return (
    <section className="download" id="download">
      <div className="download-glow" />
      <Reveal className="container">
        <img
          src="images/selekt-icon.png"
          alt=""
          style={{
            width: 72,
            height: 72,
            margin: "0 auto 24px",
            filter: "drop-shadow(0 6px 20px rgba(245, 177, 61, 0.15))",
          }}
        />
        <h2 className="download-title">
          Ready to{" "}
          <em
            style={{
              fontStyle: "normal",
              color: "var(--accent)",
              textShadow: "0 0 30px var(--accent-glow)",
            }}
          >
            selekt
          </em>
          ?
        </h2>
        <p className="download-sub">
          Free, open source, and built for developers who care about their
          tools. Download for your platform and start querying in seconds.
        </p>

        <div className="download-buttons">
          <a href={RELEASES_URL} className="dl-btn">
            <AppleIcon />
            <div className="dl-btn-label">
              <span className="dl-btn-small">Download for</span>
              <span className="dl-btn-os">macOS</span>
            </div>
          </a>

          {/* TODO: uncomment when Windows/Linux builds are ready
          <a href="#" className="dl-btn">
            <WindowsIcon />
            <div className="dl-btn-label">
              <span className="dl-btn-small">Download for</span>
              <span className="dl-btn-os">Windows</span>
            </div>
          </a>

          <a href="#" className="dl-btn">
            <img
              src="images/linux.svg"
              alt=""
              style={{
                width: 20,
                height: 20,
                filter: "brightness(0) invert(0.85)",
              }}
            />
            <div className="dl-btn-label">
              <span className="dl-btn-small">Download for</span>
              <span className="dl-btn-os">Linux</span>
            </div>
          </a>
          */}
        </div>

        <p
          style={{
            fontFamily: "var(--font-mono)",
            fontSize: 12,
            color: "var(--text-4)",
            letterSpacing: "0.04em",
          }}
        >
          v0.1.0 &middot; MIT License &middot; ~15 MB
        </p>
      </Reveal>
    </section>
  );
}
