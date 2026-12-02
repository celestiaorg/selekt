import { defineConfig } from "vocs/config";

const baseUrl = process.env.DOCS_URL ?? "http://localhost:5175";
const basePath = new URL(baseUrl).pathname.replace(/\/$/, "");
const github = "https://github.com/joshcrawmer4/selekt";

export default defineConfig({
  title: "Selekt Docs",
  description:
    "User docs for Selekt: a PostgreSQL and SQLite desktop client with an AI assistant that acts on your database.",
  baseUrl,
  basePath,
  renderStrategy: "full-static",
  accentColor: "#f5b13d",
  colorScheme: "dark",
  iconUrl: `${basePath}/selekt-icon.png`,
  logoUrl: `${basePath}/selekt-icon.png`,
  codeHighlight: { themes: { light: "github-light", dark: "github-dark" } },
  topNav: [
    { text: "Product", link: process.env.SITE_URL ?? "/" },
    { text: "Download", link: `${github}/releases/latest` },
  ],
  socials: [{ icon: "github", link: github }],
  sidebar: [
    {
      text: "Start",
      items: [
        { text: "Introduction", link: "/" },
        { text: "Install", link: "/getting-started/install" },
        { text: "Connect to a database", link: "/getting-started/connect" },
      ],
    },
    {
      text: "Guides",
      items: [
        { text: "Schema browser", link: "/guides/browse" },
        { text: "Table data", link: "/guides/data" },
        { text: "SQL editor", link: "/guides/editor" },
        { text: "History & saved queries", link: "/guides/history" },
        { text: "Database tools", link: "/guides/tools" },
      ],
    },
    {
      text: "AI",
      items: [
        { text: "Providers", link: "/ai/providers" },
        { text: "AI assistant", link: "/ai/assistant" },
        { text: "Reports", link: "/ai/reports" },
        { text: "AI in the editor", link: "/ai/editor" },
        { text: "One-click actions", link: "/ai/actions" },
      ],
    },
    {
      text: "Reference",
      items: [
        { text: "Settings & themes", link: "/reference/settings" },
        { text: "Keyboard shortcuts", link: "/reference/shortcuts" },
        { text: "Troubleshooting", link: "/reference/troubleshooting" },
      ],
    },
  ],
});
