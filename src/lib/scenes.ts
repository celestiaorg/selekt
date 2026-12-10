// Dev-only screenshot scenes, driven by scripts/screenshots.sh through the
// `/__scene` endpoint in vite.config.ts. Each scene connects to the demo DB
// (docker, :5555), runs real queries, and returns the PNG to write: a bare name
// goes to the landing page images, a path is relative to the repo. Scenes with
// a `crop` return its window rect too, and the script cuts that region out at
// full resolution instead of framing the whole window.
// AI responses are canned so shots are deterministic and need no agent.
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import { EditorSelection } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { useStore } from "./store";
import {
  connectDb,
  disconnectDb,
  historyClear,
  historyRecord,
  savedQueryCreate,
  savedQueryList,
  devInvokeHook,
  executeQuery,
  getCompletionSchema,
  getDatabases,
  getFunctions,
  getSchemaContext,
  getSchemas,
  getTables,
  reportDelete,
  reportList,
  saveStoredConnection,
} from "./commands";
import { showAiEditInput } from "./codemirror-ai/commands";
import type { AiMessage, ConnectionConfig, QueryResult, Tab } from "./types";

const DEMO: ConnectionConfig = {
  id: "selekt-demo",
  name: "Demo",
  host: "localhost",
  port: 5555,
  database: "selekt_demo",
  user: "demo",
  password: "demo",
  ssl_mode: "disable",
  db_type: "postgres",
};

const REVENUE_SQL = `SELECT c.name, c.email, c.plan, COUNT(o.id) AS orders, SUM(o.total) AS revenue
FROM customers c
LEFT JOIN orders o ON o.customer_id = c.id
GROUP BY c.id, c.name, c.email, c.plan
ORDER BY revenue DESC NULLS LAST;`;

const SALES = `FROM orders o
JOIN customers c ON c.id = o.customer_id
WHERE o.created_at >= {{from}} AND o.created_at < {{to}}::date + 1
  AND ({{plan}} IS NULL OR c.plan = {{plan}})`;
const SALES_ITEMS = SALES.replace(
  "FROM orders o",
  "FROM order_items oi\nJOIN products p ON p.id = oi.product_id\nJOIN orders o ON o.id = oi.order_id",
);
const monthly = (select: string, where = "\n  AND o.status <> 'cancelled'") =>
  `SELECT date_trunc('month', o.created_at)::date AS month, ${select}\n${SALES}${where}\nGROUP BY 1\nORDER BY 1`;

/** What the assistant would send to create_report for "a sales dashboard for the last 12 months". */
const SALES_REPORT = {
  title: "Sales overview",
  filters: [
    { name: "from", label: "From", type: "date", default: "2025-05-01" },
    { name: "to", label: "To", type: "date", default: "2026-04-30" },
    { name: "plan", label: "Plan", type: "select", options_sql: "SELECT DISTINCT plan FROM customers ORDER BY 1" },
  ],
  blocks: [
    {
      type: "kpi",
      title: "Revenue",
      format: "currency",
      x_key: "month",
      value_key: "revenue",
      target_key: "target",
      compare_label: "vs last month",
      sql: monthly("SUM(o.total) AS revenue, 20000 AS target"),
    },
    {
      type: "kpi",
      title: "Orders",
      format: "integer",
      x_key: "month",
      compare_label: "vs last month",
      sql: monthly("COUNT(*) AS orders"),
    },
    {
      type: "kpi",
      title: "Avg order value",
      format: "currency",
      x_key: "month",
      compare_label: "vs last month",
      sql: monthly("AVG(o.total) AS avg_order"),
    },
    {
      type: "kpi",
      title: "Cancellation rate",
      format: "percent",
      x_key: "month",
      compare_label: "vs last month",
      lower_is_better: true,
      sql: monthly("AVG((o.status = 'cancelled')::int) AS cancel_rate", ""),
    },
    {
      type: "chart",
      chart_type: "combo",
      width: "two_thirds",
      title: "Revenue and orders by month",
      format: "currency",
      x_key: "month",
      series: [
        { key: "revenue", label: "Revenue", type: "bar" },
        { key: "orders", label: "Orders", type: "line" },
      ],
      sql: `SELECT to_char(date_trunc('month', o.created_at), 'Mon') AS month, SUM(o.total) AS revenue, COUNT(*) AS orders\n${SALES}\n  AND o.status <> 'cancelled'\nGROUP BY date_trunc('month', o.created_at)\nORDER BY date_trunc('month', o.created_at)`,
    },
    {
      type: "chart",
      chart_type: "horizontal_bar",
      width: "third",
      title: "Revenue by category",
      format: "currency",
      x_key: "category",
      y_key: "revenue",
      sql: `SELECT p.category, SUM(oi.quantity * oi.unit_price) AS revenue\n${SALES_ITEMS}\n  AND o.status <> 'cancelled'\nGROUP BY 1\nORDER BY 2 DESC`,
    },
    {
      type: "map",
      mode: "countries",
      width: "two_thirds",
      title: "Revenue by country",
      region_key: "country",
      value_key: "revenue",
      format: "currency",
      sql: `SELECT c.country, SUM(o.total) AS revenue\n${SALES}\n  AND o.status <> 'cancelled'\nGROUP BY 1`,
    },
    {
      type: "table",
      width: "third",
      title: "Top customers",
      column_formats: { orders: "integer", revenue: "currency" },
      sql: `SELECT c.name AS customer, COUNT(*) AS orders, SUM(o.total) AS revenue\n${SALES}\n  AND o.status <> 'cancelled'\nGROUP BY c.id, c.name\nORDER BY revenue DESC\nLIMIT 12`,
    },
    {
      type: "heatmap",
      title: "Revenue by category and month",
      format: "compact",
      row_key: "category",
      column_key: "month",
      value_key: "revenue",
      sql: `SELECT p.category, to_char(date_trunc('month', o.created_at), 'Mon YY') AS month, SUM(oi.quantity * oi.unit_price) AS revenue\n${SALES_ITEMS}\n  AND o.status <> 'cancelled'\nGROUP BY 1, date_trunc('month', o.created_at)\nORDER BY date_trunc('month', o.created_at), 1`,
    },
  ],
};

/** Saves SALES_REPORT through the real create_report tool, so every block query runs against the demo DB. */
async function createSalesReport() {
  for (const r of await reportList(DEMO.id)) await reportDelete(r.id);
  const result = await invoke<string>("dev_run_tool", {
    connectionId: DEMO.id,
    name: "create_report",
    input: SALES_REPORT,
  });
  const id = result.match(/report_id: ([\w-]+)/)?.[1];
  if (!id) throw new Error(`create_report failed: ${result}`);
  if (result.includes("ERROR")) throw new Error(result);
  return { id, result };
}

async function openSalesReport() {
  const { id, result } = await createSalesReport();
  const tab: Tab = { id: `report-${id}`, type: "report", title: SALES_REPORT.title, reportId: id };
  openTabs([tab], tab);
  await waitFor(
    "report blocks",
    () =>
      byText("span", "Top customers") &&
      el("[data-map] svg path") &&
      document.querySelectorAll(".recharts-surface").length >= 6,
  );
  await sleep(1200); // chart entry animations
  return { id, result };
}

// ── Canned IPC while a scene runs: no workspace I/O, a signed-in Claude Code ─
const canned: Record<string, (args: Record<string, unknown>) => unknown> = {
  get_workspace_state: () => null,
  save_workspace_state: () => null,
  provider_status: ({ provider }) =>
    provider === "claude-code"
      ? { installed: true, connected: true, login: "", models: [{ value: "sonnet", label: "Sonnet (latest)" }] }
      : { installed: false, connected: false, login: "", models: [] },
};

let active = false;
devInvokeHook.fn = (cmd, args) =>
  active && canned[cmd] ? Promise.resolve(canned[cmd]((args ?? {}) as Record<string, unknown>)) : undefined;

// ── Helpers ───────────────────────────────────────────────────────────────
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const store = () => useStore.getState();

async function waitFor<T>(what: string, fn: () => T | null | undefined | false, ms = 15000): Promise<T> {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(50)) {
    const v = fn();
    if (v) return v;
  }
  throw new Error(`timed out waiting for ${what}`);
}

const el = <T extends HTMLElement = HTMLElement>(sel: string) => document.querySelector<T>(sel);

function byText(sel: string, text: string) {
  return [...document.querySelectorAll<HTMLElement>(sel)].find((e) => e.textContent?.trim().startsWith(text));
}

function type(input: HTMLInputElement, value: string) {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, value);
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

type Rect = { x: number; y: number; w: number; h: number };

const slideOver = (maxH = innerHeight): Rect => {
  const r = around([el("aside")]);
  return { ...r, h: Math.min(r.h, maxH) };
};

/** Union of the elements' boxes, grown by `pad` and clamped to the window (minus its rounded right corners). */
function around(els: (Element | null | undefined)[], pad = 0): Rect {
  const rs = els.filter((e): e is Element => !!e).map((e) => e.getBoundingClientRect());
  if (!rs.length) throw new Error("nothing to crop");
  const x = Math.max(0, Math.min(...rs.map((r) => r.left)) - pad);
  const y = Math.max(0, Math.min(...rs.map((r) => r.top)) - pad);
  const right = Math.min(innerWidth - 10, Math.max(...rs.map((r) => r.right)) + pad);
  const bottom = Math.min(innerHeight, Math.max(...rs.map((r) => r.bottom)) + pad);
  return { x, y, w: right - x, h: bottom - y };
}

function rightClick(target: Element) {
  const r = target.getBoundingClientRect();
  target.dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.left + 60, clientY: r.bottom - 2 }),
  );
}

/** Pick `value` in the `Select` dropdown labelled `label`. */
async function choose(label: string, value: string) {
  (await waitFor(label, () => el(`button[aria-label="${label}"]`))).click();
  const option = () =>
    [...document.querySelectorAll<HTMLElement>('[role="option"]')].find((o) => o.textContent?.trim() === value);
  (await waitFor(`${label}: ${value}`, option)).click();
}

/** The area right of the sidebar and below the toolbar. */
async function mainArea(): Promise<Rect> {
  const x = (await sidebar()).getBoundingClientRect().right;
  return { x, y: 36, w: innerWidth - 10 - x, h: innerHeight - 36 };
}

const pressEnter = (target: HTMLElement) =>
  target.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));

// Sessions, roles, and the staging schema the docs scenes create; dropped before every scene.
const SCENE_APPS = ["checkout-api", "metabase", "billing-worker", "psql"];
const SESSION_COUNT = 5;

async function resetDemoDb() {
  for (let n = 1; n <= SESSION_COUNT; n++) await disconnectDb(`scene-session-${n}`).catch(() => {});
  await executeQuery(
    DEMO.id,
    `SELECT pg_terminate_backend(pid) FROM pg_stat_activity
     WHERE pid <> pg_backend_pid()
       AND (usename IN ('checkout', 'analyst') OR application_name = ANY('{${SCENE_APPS.join(",")}}'))`,
  );
  await executeQuery(DEMO.id, "DROP SCHEMA IF EXISTS staging CASCADE");
  await executeQuery(DEMO.id, "DROP SCHEMA IF EXISTS reporting CASCADE");
  await executeQuery(
    DEMO.id,
    `DO $$ BEGIN
       IF EXISTS (SELECT FROM pg_roles WHERE rolname = 'checkout') THEN
         DROP OWNED BY checkout, analyst;
         DROP ROLE checkout, analyst;
       END IF;
     END $$`,
  );
}

async function connect() {
  await getCurrentWindow().setSize(new LogicalSize(1280, 800));
  // Leave and re-enter the database view so every component starts fresh.
  store().setActiveConnection(null);
  // History, saved queries, and reports belong to a saved connection. No password, so the keychain is never touched.
  await saveStoredConnection({
    id: DEMO.id,
    name: DEMO.name,
    host: DEMO.host,
    port: DEMO.port,
    database: DEMO.database,
    username: DEMO.user,
    ssl_mode: DEMO.ssl_mode,
    color: null,
    db_type: DEMO.db_type,
    file_path: null,
  });
  await connectDb(DEMO);
  await resetDemoDb();
  const s = store();
  s.setAiSettings({ provider: "claude-code", model: "sonnet", apiKey: "", baseUrl: "" });
  s.setActiveConnection(DEMO);
  useStore.setState({
    suggestedFix: null,
    tableViewStates: {},
    providerStatuses: {},
    commandOpen: false,
    settingsOpen: false,
    historyOpen: false,
    aiPanelOpen: false,
    shortcutsOpen: false,
  });
  s.loadProviders();
  s.setSchemas(await getSchemas(DEMO.id));
  s.setSelectedSchema("public");
  const [dbs, tables, functions, completion, context] = await Promise.all([
    getDatabases(DEMO.id),
    getTables(DEMO.id, "public"),
    getFunctions(DEMO.id, "public"),
    getCompletionSchema(DEMO.id, "public"),
    getSchemaContext(DEMO.id),
  ]);
  s.setDatabases(dbs);
  s.setTables(tables);
  s.setFunctions(functions);
  s.setCompletionSchema(completion);
  s.setSchemaContext(context);
  await waitFor("sidebar", () => byText("button", "Tables"));
  if (!byText("button, div", "customer_revenue")) {
    byText("button", "Functions")?.click();
    await waitFor("functions section", () => byText("button, div", "customer_revenue"));
  }
}

/** Move a resizable split by `steps` × 5% (negative shrinks the first panel). */
async function nudgeSplit(groupId: string, steps: number) {
  const sep = await waitFor(`${groupId} separator`, () => el(`#${groupId} > [data-separator]`));
  const key = steps < 0 ? "ArrowUp" : "ArrowDown";
  for (let i = 0; i < Math.abs(steps); i++) {
    sep.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
  }
}

function openTabs(tabs: Tab[], active: Tab) {
  useStore.setState({
    tabs,
    activeTabId: active.id,
    queryText: active.query ?? "",
    queryResult: null,
    queryError: null,
  });
}

async function queryTab(title: string, sql: string, extraTabs: Tab[] = []): Promise<QueryResult | null> {
  const tab: Tab = { id: `query-${title}`, type: "query", title, query: sql };
  openTabs([...extraTabs, tab], tab);
  if (!sql) return null;
  try {
    const result = await executeQuery(DEMO.id, sql);
    store().setQueryResult(result);
    return result;
  } catch (e) {
    store().setQueryError(String(e));
    return null;
  }
}

const ordersTab: Tab = {
  id: "content-public-orders",
  type: "content",
  title: "orders",
  schema: "public",
  table: "orders",
};

/** Opens the AI panel on a single chat holding `messages`. */
function showChat(title: string, messages: AiMessage[]) {
  useStore.setState({
    chats: { "scene-chat": { messages, busy: false, model: null, draft: "", title } },
    chatOrder: ["scene-chat"],
    chatSessionId: "scene-chat",
  });
  store().setAiPanelOpen(true);
}

const editorView = () =>
  waitFor("editor", () => {
    const dom = el(".cm-editor");
    return dom && EditorView.findFromDOM(dom);
  });

// ── Scenes ────────────────────────────────────────────────────────────────
type Scene = { file: string; run: () => Promise<void>; crop?: () => Rect | Promise<Rect> };

const scenes: Record<string, Scene> = {
  hero: {
    file: "hero-screenshot.png",
    run: async () => {
      await queryTab("Customer revenue by plan", REVENUE_SQL);
    },
  },

  "ai-panel": {
    file: "ai-panel-screenshot.png",
    run: async () => {
      const sql = `SELECT c.id, c.name, c.email, c.plan, c.created_at
FROM customers c
WHERE c.created_at >= DATE '2026-01-01'
  AND NOT EXISTS (
    SELECT 1 FROM orders o WHERE o.customer_id = c.id
  )
ORDER BY c.created_at DESC;`;
      const result = await queryTab("New customers without orders", sql, [ordersTab]);
      if (!result) throw new Error("ai-panel query failed");
      const col = (name: string) => result.columns.findIndex((c) => c.name === name);
      const date = (v: string | null) =>
        v ? new Date(v.replace(" ", "T")).toLocaleDateString("en-US", { month: "short", day: "numeric" }) : "";
      const rows = result.rows.map(
        (r) => `| ${r[col("name")]} | ${r[col("email")]} | ${r[col("plan")]} | ${date(r[col("created_at")])} |`,
      );
      const now = Date.now();
      showChat("Customers without orders", [
        {
          id: "scene-user",
          role: "user",
          blocks: [{ type: "text", text: "Show me customers who signed up this year but haven't placed any orders" }],
          timestamp: now,
        },
        {
          id: "scene-assistant",
          role: "assistant",
          modelId: "sonnet",
          timestamp: now,
          blocks: [
            { type: "tool_use", id: "tc-0", name: "run_readonly_query", input: JSON.stringify({ sql }) },
            { type: "tool_result", toolUseId: "tc-0", content: `${result.row_count} rows` },
            {
              type: "text",
              text: [
                `${result.row_count} customers signed up this year with zero orders:`,
                "",
                "| Name | Email | Plan | Signed up |",
                "|---|---|---|---|",
                ...rows,
                "",
                "Three are on the free plan, which is expected. Quinn Harper is on `pro` with no orders: paying, but not converting. A good candidate for re-engagement outreach.",
                "",
                "Worth checking next: days since signup for each, to separate a normal onboarding window from a stalled account.",
              ].join("\n"),
            },
          ],
        },
      ]);
      await waitFor("AI panel", () => byText("td", "Quinn Harper"));
    },
  },

  "cmd-i": {
    file: "cmd-i-generate.png",
    run: async () => {
      const prompt = "top 5 customers by revenue";
      canned.ai_generate_sql = () => ({
        sql: `SELECT
    c.id AS customer_id,
    c.name,
    c.email,
    c.company,
    SUM(oi.quantity * oi.unit_price) AS total_revenue
FROM customers c
JOIN orders o ON o.customer_id = c.id
JOIN order_items oi ON oi.order_id = o.id
GROUP BY c.id, c.name, c.email, c.company
ORDER BY total_revenue DESC
LIMIT 5;`,
        explanation:
          "Joins customers to orders and order_items, sums quantity × unit_price per customer, and returns the top 5 by total revenue.",
      });
      await queryTab("SQL Query", "");
      (await waitFor("Generate button", () => el('button[title^="Generate SQL"]'))).click();
      const input = await waitFor("generate bar", () =>
        el<HTMLInputElement>('input[placeholder^="Describe the query"]'),
      );
      type(input, prompt);
      pressEnter(input);
      await waitFor("generated results", () => store().queryResult);
      // Show the prompt that produced it, as it looks right after submitting.
      type(await waitFor("enabled input", () => !input.disabled && input), prompt);
      const title = store().tabs[0].title;
      await waitFor("tab title animation", () => byText("span.truncate", title), 30000);
    },
  },

  "cmd-k": {
    file: "cmd-k-post-gen.png",
    run: async () => {
      canned.ai_inline_edit = () => `LEFT JOIN orders o ON o.customer_id = c.id
GROUP BY c.id, c.name, c.email, c.plan
HAVING SUM(o.total) > 500
ORDER BY revenue DESC NULLS LAST;`;
      await queryTab("Customer revenue by plan", REVENUE_SQL);
      const view = await editorView();
      const doc = view.state.doc;
      view.dispatch({ selection: EditorSelection.range(doc.line(3).from, doc.line(5).to) });
      view.focus();
      showAiEditInput(view);
      const input = await waitFor("inline edit input", () => el<HTMLInputElement>(".cm-ai-input"));
      type(input, "having revenue > 500");
      await sleep(100); // typing re-renders the widget; submit from the live one
      pressEnter(el(".cm-ai-input")!);
      await waitFor("inline diff", () => el(".cm-ai-new-code"));
    },
  },

  "ghost-text": {
    file: "ghost-text.png",
    run: async () => {
      canned.ai_complete_sql = () => `orders o ON o.customer_id = c.id
WHERE o.status = 'shipped'
GROUP BY c.name, c.plan
ORDER BY revenue DESC;`;
      store().setAiSettings({ ...store().aiSettings, autocomplete: true });
      await queryTab("SQL Query", "");
      const view = await editorView();
      const sql = `SELECT c.name, c.plan, SUM(o.total) AS revenue
FROM customers c
JOIN `;
      view.dispatch({ changes: { from: 0, insert: sql }, selection: { anchor: sql.length } });
      view.focus();
      await waitFor("ghost text", () => el(".cm-ghost-text"));
    },
  },

  "nl-filter": {
    file: "nl-filter.png",
    run: async () => {
      const sql = "SELECT * FROM public.orders WHERE status = 'shipped' AND total > 200";
      const nlData = await executeQuery(DEMO.id, sql);
      store().setTableViewState("public.orders", {
        sortCol: null,
        sortDir: "ASC",
        offset: 0,
        filter: "",
        data: null,
        total: nlData.row_count,
        nlFilterInput: "shipped orders over $200",
        nlQuery: sql,
        nlExplanation: "Returns all orders with a status of 'shipped' and a total greater than $200.",
        nlData,
        nlShowSql: false,
      });
      openTabs([ordersTab], ordersTab);
      await waitFor("filtered grid", () => byText("td, div", "shipped"));
    },
  },

  "quick-fix": {
    file: "ai-quick-fix-2.png",
    run: async () => {
      const broken = REVENUE_SQL.replace("c.plan, COUNT", "c.plans, COUNT");
      await queryTab("SQL Query", broken);
      await sleep(100); // the editor clears any fix when its text changes
      store().setSuggestedFix({
        original: broken,
        fixed: REVENUE_SQL,
        explanation:
          "The customers table has a plan column, not plans. Selecting c.plan also matches the GROUP BY clause.",
      });
      await waitFor("suggested fix", () => byText("span", "Suggested fix"));
      await nudgeSplit("pg-editor", -5);
    },
  },

  "ai-actions": {
    file: "ai-actions.png",
    run: async () => {
      openTabs([ordersTab], ordersTab);
      const row = await waitFor(
        "orders row",
        () =>
          [...document.querySelectorAll("button")].find(
            (b) => b.textContent?.trim() === "orders" && b.parentElement?.classList.contains("group"),
          )?.parentElement,
      );
      rightClick(row);
      await menu();
    },
  },

  "er-diagram": {
    file: "er-diagram.png",
    run: async () => {
      const tab: Tab = { id: "erd-public", type: "erd", title: "ERD: public", schema: "public" };
      openTabs([tab], tab);
      await waitFor("diagram", () => byText("div, span", "order_items"));
      await sleep(800);
    },
  },

  "query-plan": {
    file: "query-plan.png",
    run: async () => {
      await queryTab(
        "Revenue by category",
        `SELECT p.category, SUM(oi.quantity * oi.unit_price) AS revenue
FROM order_items oi
JOIN products p ON p.id = oi.product_id
JOIN orders o ON o.id = oi.order_id
WHERE o.status <> 'cancelled'
GROUP BY p.category
ORDER BY revenue DESC;`,
      );
      (await waitFor("Explain button", () => el('button[title="Explain Analyze"]'))).click();
      await waitFor(
        "plan",
        () => !el('button[title="Explain Analyze"] .animate-spin') && byText("div, span", "Hash Join"),
      );
      await nudgeSplit("pg-editor", -4);
      await nudgeSplit("pg-query-result", -4);
    },
  },

  reports: {
    file: "reports.png",
    run: async () => {
      await openSalesReport();
    },
  },

  "reports-ai": {
    file: "reports-ai.png",
    run: async () => {
      const { id, result } = await openSalesReport();
      const now = Date.now();
      showChat("Sales dashboard", [
        {
          id: "scene-user",
          role: "user",
          blocks: [
            {
              type: "text",
              text: "Build a sales dashboard for the last 12 months: revenue, orders, where our customers are, and top customers. Let me filter by plan.",
            },
          ],
          timestamp: now,
        },
        {
          id: "scene-assistant",
          role: "assistant",
          modelId: "sonnet",
          timestamp: now,
          durationMs: 41000,
          reports: [{ id, title: SALES_REPORT.title }],
          blocks: [
            { type: "tool_use", id: "tc-0", name: "create_report", input: JSON.stringify(SALES_REPORT) },
            { type: "tool_result", toolUseId: "tc-0", content: result },
            {
              type: "text",
              text: [
                "Saved **Sales overview** and opened it in a tab. All 9 blocks ran without errors:",
                "",
                "- **KPIs**: revenue against a $20k monthly target, orders, average order value, and cancellation rate, each with a trend line and the change vs last month",
                "- **Revenue and orders by month**, plus **revenue by category**",
                "- **Revenue by country** on a map, next to the **top customers**",
                "- **Category × month heatmap** to spot seasonal products",
                "",
                "The date range and **Plan** filters apply to every block. I only saw row counts and column names, so ask me to adjust anything that looks off.",
              ].join("\n"),
            },
          ],
        },
      ]);
      await waitFor("Open report link", () => byText("span", "Open report"));
    },
  },
};

// ── Docs scenes (src-docs/src/images) ─────────────────────────────────────
const DOCS = "src-docs/src/images/";
const menu = () => waitFor("context menu", () => el(".fixed.z-\\[9999\\]"));
const sidebar = () => waitFor("sidebar", () => byText("button", "Tables")?.closest(".h-full.flex.flex-col") ?? null);
const gridRow = (i: number) =>
  waitFor(`grid row ${i}`, () => document.querySelectorAll<HTMLTableRowElement>("tbody tr[data-index]")[i]);

const docsScenes: Record<string, Scene> = {
  "docs-editor": { file: `${DOCS}editor.png`, run: scenes.hero.run },
  "docs-er-diagram": { file: `${DOCS}er-diagram.png`, run: scenes["er-diagram"].run },

  "docs-connect": {
    file: `${DOCS}connect-form.png`,
    run: async () => {
      await getCurrentWindow().setSize(new LogicalSize(1280, 1000));
      store().setActiveConnection(null);
      store().setSavedConnections([
        { ...DEMO, name: "Demo" },
        {
          ...DEMO,
          id: "scene-prod",
          name: "Production",
          host: "db.internal",
          port: 5432,
          database: "app",
          color: "rose",
        },
      ]);
      (await waitFor("New Connection", () => byText("button", "New Connection"))).click();
      const input = (ph: string, i = 0) =>
        waitFor(`input ${ph}`, () => document.querySelectorAll<HTMLInputElement>(`input[placeholder="${ph}"]`)[i]);
      type(await input("localhost"), "10.0.4.12");
      type(await input("postgres", 0), "analytics");
      type(await input("postgres", 1), "readonly");
      byText("button", "SSH Tunnel")!.click();
      type(await input("bastion.example.com"), "bastion.acme.dev");
      type(await input("ubuntu"), "deploy");
    },
    crop: () => {
      const r = around([byText("button", "Back to connections")?.parentElement], 24);
      const ssh = byText("button", "SSH Tunnel")!.parentElement!.getBoundingClientRect();
      return { ...r, h: ssh.bottom + 12 - r.y };
    },
  },

  "docs-sidebar-menu": {
    file: `${DOCS}sidebar-menu.png`,
    run: scenes["ai-actions"].run,
    crop: async () => {
      const side = await sidebar();
      const m = await menu();
      const r = around([side, m]);
      return { ...r, y: 40, h: Math.min(r.h - 40, m.getBoundingClientRect().bottom + 16 - 40) };
    },
  },

  "docs-data-edit": {
    file: `${DOCS}data-edit.png`,
    run: async () => {
      openTabs([ordersTab], ordersTab);
      const cell = (await gridRow(1)).querySelectorAll("td")[3];
      cell.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
      const input = await waitFor("cell editor", () => el<HTMLInputElement>("tbody td input"));
      type(input, "shipped");
      pressEnter(input);
      (await gridRow(3)).querySelectorAll("td")[2].click();
      (await waitFor("delete button", () => el('button[title="Mark row for deletion"]'))).click();
      (await waitFor("add row", () => el('button[title="Add row"]'))).click();
      await waitFor("changes bar", () => byText("button", "Save Changes"));
    },
    crop: mainArea,
  },

  "docs-nl-filter": {
    file: `${DOCS}nl-filter.png`,
    run: scenes["nl-filter"].run,
    crop: () => {
      const bar = byText("span", "FILTER")!.closest("div")!.parentElement!;
      const rows = document.querySelectorAll("tbody tr[data-index]");
      return around([bar, rows[Math.min(rows.length - 1, 5)]]);
    },
  },

  "docs-export": {
    file: `${DOCS}export-dialog.png`,
    run: async () => {
      openTabs([ordersTab], ordersTab);
      (await waitFor("export button", () => el('button[title="Export table"]'))).click();
      await waitFor("export dialog", () => byText("h2", "Export Data"));
    },
    crop: () => around([byText("h2", "Export Data")!.closest(".relative.bg-panel")], 24),
  },

  "docs-query-plan": {
    file: `${DOCS}query-plan.png`,
    run: async () => {
      await scenes["query-plan"].run();
      await nudgeSplit("pg-query-result", -6);
    },
    crop: () => {
      const r = around([byText("span", "Query Plan")!.parentElement!.parentElement]);
      return { ...r, h: 280 };
    },
  },

  "docs-history": {
    file: `${DOCS}history.png`,
    run: async () => {
      const entries: [string, number, number][] = [
        ["SELECT status, COUNT(*) FROM orders GROUP BY status;", 4, 5],
        [REVENUE_SQL, 12, 25],
        ["SELECT * FROM customers WHERE plan = 'pro' ORDER BY created_at DESC;", 3, 9],
        ["UPDATE products SET price = price * 1.05 WHERE category = 'Hardware';", 6, 4],
      ];
      await historyClear(DEMO.id);
      for (const [sql, ms, rows] of entries) await historyRecord(DEMO.id, DEMO.database, sql, ms, rows, false);
      if (!(await savedQueryList(DEMO.id)).length)
        await savedQueryCreate(
          DEMO.id,
          "Orders for a customer",
          "SELECT *\nFROM orders\nWHERE customer_id = ${customer_id}\n  AND created_at > ${since};",
          DEMO.database,
        );
      await queryTab("SQL Query", "");
      store().setHistoryOpen(true);
      await waitFor("history entries", () => byText("pre, code, div", "SELECT status"));
    },
    crop: () => slideOver(560),
  },

  "docs-settings": {
    file: `${DOCS}settings.png`,
    run: async () => {
      await queryTab("SQL Query", "");
      store().setSettingsOpen(true);
      await waitFor("providers", () => byText("span", "Providers"));
    },
    crop: () => slideOver(),
  },

  "docs-palette": {
    file: `${DOCS}command-palette.png`,
    run: async () => {
      await queryTab("SQL Query", "");
      store().setCommandOpen(true);
      const input = await waitFor("palette input", () => el<HTMLInputElement>(".max-w-\\[680px\\] input"));
      type(input, "AI:");
      await waitFor("AI commands", () => byText("span, div", "AI: Schema health check"));
    },
    crop: () => around([el(".max-w-\\[680px\\]")], 24),
  },

  "docs-ai-panel": {
    file: `${DOCS}ai-panel.png`,
    run: scenes["ai-panel"].run,
    crop: () => around([el('button[title="New chat"]')!.closest("[data-panel]")]),
  },

  "docs-report": { file: `${DOCS}report.png`, run: scenes.reports.run, crop: mainArea },

  "docs-report-ai": {
    file: `${DOCS}report-ai.png`,
    run: scenes["reports-ai"].run,
    crop: () => around([el("[data-user-msg] > div"), byText("span", "completed in")], 12),
  },

  "docs-report-filters": {
    file: `${DOCS}report-filters.png`,
    run: async () => {
      await openSalesReport();
      (await waitFor("From picker", () => el('button[aria-label="From"]'))).click();
      await waitFor("calendar", () => el('[role="dialog"][aria-label="From"]'));
    },
    crop: () => {
      const header = byText("h1", "Sales overview")!.parentElement!;
      return around([header, header.nextElementSibling, el('[role="dialog"][aria-label="From"]')], 16);
    },
  },

  "docs-report-kpis": {
    file: `${DOCS}report-kpis.png`,
    run: scenes.reports.run,
    crop: () => around([...el(".grid.grid-cols-12")!.children].slice(0, 4), 8),
  },

  "docs-report-map": {
    file: `${DOCS}report-map.png`,
    run: async () => {
      await openSalesReport();
      const blocks = el(".grid.grid-cols-12")!.children;
      blocks[6].scrollIntoView({ block: "center" });
      await sleep(100);
      // Hover the top market to show the tooltip.
      const paths = [...document.querySelectorAll<SVGPathElement>('[data-map] path[fill="var(--color-accent)"]')];
      const top = paths.reduce((a, b) =>
        Number(b.getAttribute("fill-opacity")) > Number(a.getAttribute("fill-opacity")) ? b : a,
      );
      const r = top.getBoundingClientRect();
      top.dispatchEvent(
        new MouseEvent("mousemove", {
          bubbles: true,
          clientX: r.left + r.width * 0.6,
          clientY: r.top + r.height * 0.6,
        }),
      );
      await waitFor("map tooltip", () => el("[data-map] > .absolute"));
    },
    crop: () => {
      const blocks = el(".grid.grid-cols-12")!.children;
      return around([blocks[6], blocks[7]], 8);
    },
  },

  "docs-report-heatmap": {
    file: `${DOCS}report-heatmap.png`,
    run: async () => {
      await openSalesReport();
      el(".grid.grid-cols-12")!.children[8].scrollIntoView({ block: "center" });
    },
    crop: () => around([el(".grid.grid-cols-12")!.children[8]], 8),
  },

  "docs-cmd-i": {
    file: `${DOCS}cmd-i.png`,
    run: scenes["cmd-i"].run,
    crop: () => {
      const r = around([el("#pg-editor")]);
      const rows = document.querySelectorAll("tbody tr");
      return { ...r, h: rows[rows.length - 1].getBoundingClientRect().bottom - r.y };
    },
  },

  "docs-cmd-k": {
    file: `${DOCS}cmd-k.png`,
    run: scenes["cmd-k"].run,
    crop: () => ({ ...around([el(".cm-editor")]), w: 760, h: 250 }),
  },

  "docs-quick-fix": {
    file: `${DOCS}quick-fix.png`,
    run: scenes["quick-fix"].run,
    crop: () => {
      const r = around([byText("span", "Suggested fix")!.closest("[data-panel]")]);
      return { ...r, w: 660, h: byText("button", "Apply & run")!.getBoundingClientRect().bottom + 24 - r.y };
    },
  },

  "docs-schema-diff": {
    file: `${DOCS}schema-diff.png`,
    run: async () => {
      // staging: public plus the next release's migration
      const statements = [
        "CREATE SCHEMA staging",
        `DO $$ DECLARE r record; BEGIN
           FOR r IN SELECT tablename FROM pg_tables WHERE schemaname = 'public' LOOP
             EXECUTE format('CREATE TABLE staging.%I (LIKE public.%I INCLUDING DEFAULTS INCLUDING CONSTRAINTS)', r.tablename, r.tablename);
           END LOOP;
           FOR r IN SELECT conname, conrelid::regclass::text AS tbl, pg_get_constraintdef(oid) AS def FROM pg_constraint
                    WHERE connamespace = 'public'::regnamespace AND contype IN ('p', 'u', 'f') ORDER BY contype = 'f' LOOP
             EXECUTE format('ALTER TABLE staging.%s ADD CONSTRAINT %I %s', r.tbl, r.conname, replace(r.def, 'REFERENCES ', 'REFERENCES staging.'));
           END LOOP;
           FOR r IN SELECT indexdef FROM pg_indexes WHERE schemaname = 'public'
                    AND indexname NOT IN (SELECT conname FROM pg_constraint WHERE connamespace = 'public'::regnamespace) LOOP
             EXECUTE replace(r.indexdef, ' ON public.', ' ON staging.');
           END LOOP;
         END $$`,
        "ALTER TABLE staging.customers ADD COLUMN deleted_at TIMESTAMP",
        "ALTER TABLE staging.customers ALTER COLUMN name TYPE VARCHAR(200)",
        "ALTER TABLE staging.orders ADD COLUMN tracking_number VARCHAR(40)",
        "DROP INDEX staging.idx_orders_status",
        "CREATE INDEX idx_orders_status_created ON staging.orders (status, created_at)",
        "ALTER TABLE staging.products ADD CONSTRAINT products_price_check CHECK (price >= 0)",
        `CREATE TABLE staging.refunds (
           id SERIAL PRIMARY KEY,
           order_id INTEGER NOT NULL REFERENCES staging.orders(id),
           amount NUMERIC(10,2) NOT NULL,
           reason TEXT,
           created_at TIMESTAMP DEFAULT now()
         )`,
      ];
      for (const sql of statements) await executeQuery(DEMO.id, sql);
      store().setSavedConnections([DEMO]);
      const tab: Tab = { id: "schema-diff", type: "schema-diff", title: "Schema Diff" };
      openTabs([tab], tab);
      await choose("Source schema", "staging");
      await choose("Target schema", "public");
      (await waitFor("Compare", () => byText("button", "Compare"))).click();
      await waitFor("diff", () => byText("span", "Migration SQL"));
    },
    crop: mainArea,
  },

  "docs-notify": {
    file: `${DOCS}notify.png`,
    run: async () => {
      const tab: Tab = { id: "notify", type: "notify", title: "Notifications" };
      openTabs([tab], tab);
      const input = await waitFor("channel input", () => el<HTMLInputElement>('input[aria-label="Channel names"]'));
      type(input, "orders inventory");
      await sleep(50);
      byText("button", "Listen")!.click();
      await waitFor("channels", () => el('button[aria-label="Unlisten inventory"]'));
      const events: [string, object][] = [
        ["orders", { id: 18, customer_id: 4, status: "pending", total: 412.0 }],
        ["inventory", { sku: "DSP-27-4K", stock: 3, threshold: 5 }],
        ["orders", { id: 18, status: "confirmed" }],
        ["orders", { id: 12, status: "shipped", carrier: "UPS" }],
        ["inventory", { sku: "KB-MX-01", stock: 0, threshold: 10 }],
        ["orders", { id: 19, customer_id: 11, status: "pending", total: 89.5 }],
      ];
      for (const [channel, payload] of events) {
        await executeQuery(DEMO.id, `SELECT pg_notify('${channel}', '${JSON.stringify(payload)}')`);
        await sleep(400);
      }
      await waitFor("notifications", () => byText("div, span", `${events.length} notifications`));
    },
    crop: async () => {
      const r = await mainArea();
      const rows = document.querySelectorAll("tbody tr");
      return { ...r, h: rows[rows.length - 1].getBoundingClientRect().bottom + 12 - r.y };
    },
  },

  "docs-structure": {
    file: `${DOCS}table-structure.png`,
    run: async () => {
      const tab: Tab = {
        id: "structure-public-orders",
        type: "structure",
        title: "orders",
        schema: "public",
        table: "orders",
      };
      openTabs([tab], tab);
      await waitFor("columns", () => byText("td, span, div", "customer_id"));
    },
    crop: async () => ({ ...(await mainArea()), h: 290 }),
  },

  "docs-cell-inspect": {
    file: `${DOCS}cell-inspect.png`,
    run: async () => {
      const tab: Tab = {
        id: "content-public-events",
        type: "content",
        title: "events",
        schema: "public",
        table: "events",
      };
      openTabs([tab], tab);
      const row = await gridRow(2);
      const col = [...document.querySelectorAll("thead th")].findIndex((th) => th.textContent?.includes("metadata"));
      rightClick(row.querySelectorAll("td")[col]);
      (await waitFor("Inspect Cell", () => byText("button", "Inspect Cell"))).click();
      await waitFor("inspector", () => el('button[title="Tree view"]'));
    },
    crop: async () => ({ ...(await mainArea()), h: 600 }),
  },

  "docs-placeholders": {
    file: `${DOCS}placeholders.png`,
    run: async () => {
      await savedQueryCreate(
        DEMO.id,
        "Orders for a customer",
        "SELECT *\nFROM orders\nWHERE customer_id = ${customer_id}\n  AND created_at > ${since};",
        DEMO.database,
      );
      await queryTab("SQL Query", "");
      store().setHistoryOpen(true);
      (await waitFor("Saved tab", () => byText("button", "Saved"))).click();
      await waitFor("saved query", () => byText("span, div", "Orders for a customer"));
      byText("button", "Run")!.click();
      const inputs = await waitFor("placeholder inputs", () => {
        const all = document.querySelectorAll<HTMLInputElement>("aside form input");
        return all.length === 2 && all;
      });
      type(inputs[0], "4");
      type(inputs[1], "'2026-01-01'");
    },
    crop: () => around([el("aside form")]),
  },

  "docs-plan-insight": {
    file: `${DOCS}plan-insight.png`,
    run: async () => {
      canned.ai_explain_plan = () => ({
        summary:
          "The query is fast at this size: three hash joins over small sequential scans, then an aggregate and sort. Time is dominated by the aggregate, not the scans.",
        bottlenecks: [
          "Sequential scan on order_items: fine at this size, but it will grow with order volume.",
          "The status filter on orders can't use an index because of the <> comparison.",
        ],
        suggestions: [
          {
            description: "Index order_items by product so the join to products stays cheap as the table grows.",
            sql: "CREATE INDEX idx_order_items_product ON order_items (product_id);",
          },
        ],
      });
      await getCurrentWindow().setSize(new LogicalSize(1280, 1000));
      await scenes["query-plan"].run();
      await nudgeSplit("pg-query-result", -6);
      (await waitFor("AI Insight tab", () => byText("button", "AI Insight"))).click();
      (await waitFor("Analyze with AI", () => byText("button", "Analyze with AI"))).click();
      await waitFor("insight", () => byText("div, p, span", "Index order_items"));
    },
    crop: () => {
      const r = around([byText("span", "Query Plan")!.parentElement!.parentElement]);
      return { ...r, h: innerHeight - r.y };
    },
  },

  "docs-backup": {
    file: `${DOCS}backup-menu.png`,
    run: async () => {
      await queryTab("SQL Query", "");
      (await waitFor("backup button", () => el('button[title="Backup / Restore"]'))).click();
      await waitFor("backup menu", () => byText("button", "Restore from File"));
    },
    crop: () => {
      const menu = byText("button", "Restore from File")!.parentElement!;
      return around([menu, el('button[title="Backup / Restore"]')], 12);
    },
  },

  "docs-shortcuts": {
    file: `${DOCS}shortcuts.png`,
    run: async () => {
      await queryTab("SQL Query", "");
      store().setShortcutsOpen(true);
      await waitFor("shortcuts", () => el('[aria-label="Keyboard shortcuts"]'));
    },
    crop: () => around([el('[aria-label="Keyboard shortcuts"]')], 16),
  },
  "docs-sessions": {
    file: `${DOCS}active-sessions.png`,
    run: async () => {
      await executeQuery(DEMO.id, "CREATE ROLE checkout LOGIN PASSWORD 'demo'");
      await executeQuery(DEMO.id, "CREATE ROLE analyst LOGIN PASSWORD 'demo'");
      await executeQuery(DEMO.id, "GRANT SELECT, UPDATE ON ALL TABLES IN SCHEMA public TO checkout");
      await executeQuery(DEMO.id, "GRANT SELECT ON ALL TABLES IN SCHEMA public TO analyst");
      // A slow report: CPU-bound, so it shows as active with no wait event.
      await executeQuery(DEMO.id, "CREATE SCHEMA reporting");
      await executeQuery(
        DEMO.id,
        `CREATE FUNCTION reporting.monthly_cohorts(since date)
         RETURNS TABLE (plan text, month timestamp, revenue numeric) LANGUAGE sql AS $$
           SELECT c.plan, date_trunc('month', o.created_at), SUM(o.total) / 20000000
           FROM orders o JOIN customers c ON c.id = o.customer_id, generate_series(1, 20000000)
           WHERE o.created_at >= since GROUP BY 1, 2 ORDER BY 2
         $$`,
      );
      await executeQuery(DEMO.id, "GRANT USAGE ON SCHEMA reporting TO analyst");
      const session = async (n: number, user: string, app: string) => {
        const id = `scene-session-${n}`;
        await connectDb({ ...DEMO, id, user, password: "demo" });
        await executeQuery(id, `SET application_name = '${app}'`);
        return id;
      };
      // Left running: they end when the next scene resets the database.
      const background = (id: string, sql: string) => void executeQuery(id, sql).catch(() => {});
      const holder = await session(1, "checkout", "checkout-api");
      await executeQuery(holder, "BEGIN");
      await executeQuery(holder, "UPDATE orders SET status = 'confirmed' WHERE id = 12");
      await executeQuery(await session(2, "analyst", "psql"), "SELECT count(*) FROM customers");
      await executeQuery(
        await session(3, "checkout", "billing-worker"),
        "SELECT id, total FROM orders WHERE status = 'delivered'",
      );
      const report = await session(4, "analyst", "metabase");
      await executeQuery(report, "SET statement_timeout = '60s'");
      background(report, "SELECT * FROM reporting.monthly_cohorts(DATE '2026-01-01')");
      await sleep(1500);
      background(await session(5, "checkout", "checkout-api"), "UPDATE orders SET status = 'cancelled' WHERE id = 12");
      await sleep(2500);
      const tab: Tab = { id: "activity", type: "activity", title: "Active Sessions" };
      openTabs([tab], tab);
      await waitFor("sessions", () => byText("td, span", "metabase"));
      // Expand the blocked update and the report to show their full queries.
      for (const text of ["transactionid", "metabase"]) {
        [...document.querySelectorAll("tbody tr")]
          .find((tr) => tr.textContent?.includes(text))!
          .querySelector("td")!
          .click();
        await sleep(100);
      }
    },
    crop: async () => {
      const r = await mainArea();
      const rows = [...document.querySelectorAll("tbody tr")].filter((tr) =>
        SCENE_APPS.some((a) => tr.textContent?.includes(a)),
      );
      return { ...r, h: rows[rows.length - 1].getBoundingClientRect().bottom + 1 - r.y };
    },
  },
};
Object.assign(scenes, docsScenes);

async function runScene(name: string): Promise<string> {
  if (name === "ping") return "ok";
  if (name === "staged" || name === "revealed") {
    await invoke("capture_window_mode", { mode: name });
    return "ok";
  }
  if (name === "list") return Object.keys(scenes).join(" ");
  const scene = scenes[name];
  if (!scene) throw new Error(`unknown scene "${name}"; have: ${Object.keys(scenes).join(", ")}`);
  active = true;
  await connect();
  await scene.run();
  await sleep(700); // let fade/scale-in animations finish
  if (!scene.crop) return scene.file;
  const r = await scene.crop();
  return [scene.file, ...[r.x, r.y, r.w, r.h].map(Math.round)].join(" ");
}

if ("__TAURI_INTERNALS__" in window && import.meta.hot) {
  const hot = import.meta.hot;
  hot.on("selekt:scene", ({ id, name }: { id: string; name: string }) => {
    runScene(name).then(
      (result) => hot.send("selekt:scene-done", { id, result }),
      (e) => hot.send("selekt:scene-done", { id, error: String(e) }),
    );
  });
}
