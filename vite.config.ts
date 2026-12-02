import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import path from "path";

const host = process.env.TAURI_DEV_HOST;
const screenshots = !!process.env.SELEKT_SCREENSHOTS;

/** Screenshot runs only (SELEKT_SCREENSHOTS): `GET /__scene?name=X` asks the app
 * (src/lib/scenes.ts) to render a screenshot scene and responds once it has, with its output file. */
function scenes(): Plugin {
  return {
    name: "selekt-scenes",
    apply: "serve",
    configureServer(server) {
      const pending = new Map<string, (r: { result?: string; error?: string }) => void>();
      server.ws.on("selekt:scene-done", (r: { id: string; result?: string; error?: string }) => pending.get(r.id)?.(r));
      server.middlewares.use("/__scene", (req, res) => {
        if (server.ws.clients.size === 0) {
          res.statusCode = 503;
          return res.end("app not connected");
        }
        const id = crypto.randomUUID();
        const timer = setTimeout(() => pending.get(id)?.({ error: "timed out" }), 60_000);
        pending.set(id, (r) => {
          clearTimeout(timer);
          pending.delete(id);
          res.statusCode = r.error ? 500 : 200;
          res.end(r.error ?? r.result ?? "");
        });
        const name = new URL(req.url ?? "", "http://localhost").searchParams.get("name");
        server.ws.send("selekt:scene", { id, name });
      });
    },
  };
}

export default defineConfig(async () => ({
  plugins: [react(), tailwindcss(), screenshots && scenes()],
  define: { "import.meta.env.SELEKT_SCREENSHOTS": JSON.stringify(screenshots) },
  resolve: {
    alias: {
      "@": path.resolve(__dirname, "./src"),
    },
  },
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
}));
