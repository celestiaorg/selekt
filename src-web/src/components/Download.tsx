import { useEffect, useState } from "react";
import { Reveal } from "./Reveal";
import { AppleIcon, LinuxIcon } from "./icons";

const DOWNLOADS = "https://github.com/celestiaorg/selekt/releases/latest/download";
const LINUX_ARCHES = [
  { arch: "amd64", label: "x64" },
  { arch: "arm64", label: "arm64" },
];
const LINUX_FORMATS = ["deb", "rpm", "AppImage", "pkg.tar.zst"];

const ua = navigator.userAgent;
const linuxFormat = /Fedora|Red Hat|CentOS|SUSE|Mageia/i.test(ua) ? "rpm" : "deb";

type UADataNavigator = Navigator & {
  userAgentData?: { getHighEntropyValues(hints: string[]): Promise<{ architecture?: string }> };
};

export function Download() {
  const [linuxArch, setLinuxArch] = useState(/aarch64|arm64|armv8/i.test(ua) ? "arm64" : "amd64");
  // Chromium freezes the UA to x86_64, so ask Client Hints for the real arch.
  useEffect(() => {
    (navigator as UADataNavigator).userAgentData
      ?.getHighEntropyValues(["architecture"])
      .then(({ architecture }) => architecture === "arm" && setLinuxArch("arm64"));
  }, []);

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
          <a href={`${DOWNLOADS}/Selekt-macos-universal.dmg`} className="btn-primary">
            <AppleIcon />
            Download for macOS
          </a>
          <a href={`${DOWNLOADS}/Selekt-linux-${linuxArch}.${linuxFormat}`} className="btn-secondary">
            <LinuxIcon />
            Download .{linuxFormat} for Linux
          </a>
        </div>
        <dl className="download-other">
          {LINUX_ARCHES.map(({ arch, label }) => (
            <div key={arch}>
              <dt>Linux {label}</dt>
              <dd>
                {LINUX_FORMATS.map((f) => (
                  <a key={f} href={`${DOWNLOADS}/Selekt-linux-${arch}.${f}`}>
                    .{f}
                  </a>
                ))}
              </dd>
            </div>
          ))}
        </dl>
      </Reveal>
    </section>
  );
}
