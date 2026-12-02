import { Reveal } from "./Reveal";
import { AppleIcon, LinuxIcon } from "./icons";

const RELEASES_URL = "https://github.com/celestiaorg/selekt/releases/latest";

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
          Free, open source, and built for developers who care about their tools. Download for your platform and start
          querying in seconds.
        </p>

        <div className="download-buttons">
          <a href={RELEASES_URL} className="btn-primary">
            <AppleIcon />
            Download for macOS
          </a>
          <a href={RELEASES_URL} className="btn-secondary">
            <LinuxIcon />
            Download for Linux
          </a>
        </div>
      </Reveal>
    </section>
  );
}
