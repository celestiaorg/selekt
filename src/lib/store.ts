import { create } from "zustand";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type {
  ConnectionConfig,
  Tab,
  TableInfo,
  SchemaInfo,
  FunctionInfo,
  TriggerInfo,
  SequenceInfo,
  EnumInfo,
  ExtensionInfo,
  QueryResult,
  AiMessage,
  AiSettings,
  AiCredentials,
  ProviderStatus,
} from "./types";
import { PROVIDERS, type ModelRef } from "./ai-providers";
import { providerStatus } from "./commands";
import { loadWorkspace } from "./workspace";
import { applyTheme, DEFAULT_THEME } from "./themes";

export interface Chat {
  messages: AiMessage[];
  busy: boolean;
  /** The composer's model; `null` follows the default in settings. */
  model: ModelRef | null;
  /** Unsent composer text. */
  draft: string;
  title: string | null;
}

const emptyChat = (): Chat => ({ messages: [], busy: false, model: null, draft: "", title: null });

interface TableViewState {
  sortCol: string | null;
  sortDir: "ASC" | "DESC";
  offset: number;
  filter: string;
  data: QueryResult | null;
  total: number;
  columnWidths?: Record<number, number>;
  // NL filter
  nlFilterInput?: string;
  nlQuery?: string | null;
  nlExplanation?: string | null;
  nlData?: QueryResult | null;
  nlShowSql?: boolean;
}

interface AppState {
  // View state
  view: "connections" | "database";
  setView: (view: "connections" | "database") => void;

  // Connection management
  savedConnections: ConnectionConfig[];
  setSavedConnections: (connections: ConnectionConfig[]) => void;
  activeConnectionId: string | null;
  activeConnection: ConnectionConfig | null;
  setActiveConnection: (config: ConnectionConfig | null) => void;
  updateActiveConnectionColor: (color: string) => void;
  updateActiveConnectionDatabase: (database: string) => void;

  // Database browser
  databases: string[];
  setDatabases: (databases: string[]) => void;

  // Schema browser
  schemas: SchemaInfo[];
  setSchemas: (schemas: SchemaInfo[]) => void;
  selectedSchema: string;
  setSelectedSchema: (schema: string) => void;
  tables: TableInfo[];
  setTables: (tables: TableInfo[]) => void;
  functions: FunctionInfo[];
  setFunctions: (functions: FunctionInfo[]) => void;
  triggers: TriggerInfo[];
  setTriggers: (triggers: TriggerInfo[]) => void;
  sequences: SequenceInfo[];
  setSequences: (sequences: SequenceInfo[]) => void;
  enums: EnumInfo[];
  setEnums: (enums: EnumInfo[]) => void;
  extensions: ExtensionInfo[];
  setExtensions: (extensions: ExtensionInfo[]) => void;
  sidebarLoading: boolean;
  setSidebarLoading: (loading: boolean) => void;

  // Tabs
  tabs: Tab[];
  activeTabId: string | null;
  addTab: (tab: Tab) => void;
  removeTab: (id: string) => void;
  setActiveTab: (id: string) => void;
  updateTab: (id: string, updates: Partial<Tab>) => void;

  // Editor completion schema (table → columns)
  completionSchema: Record<string, string[]>;
  setCompletionSchema: (schema: Record<string, string[]>) => void;

  // Query editor
  queryText: string;
  setQueryText: (text: string) => void;
  queryResult: QueryResult | null;
  setQueryResult: (result: QueryResult | null) => void;
  queryLoading: boolean;
  setQueryLoading: (loading: boolean) => void;
  queryError: string | null;
  setQueryError: (error: string | null) => void;

  // Command palette
  commandOpen: boolean;
  setCommandOpen: (open: boolean) => void;
  toggleCommand: () => void;

  // AI panel
  aiPanelOpen: boolean;
  setAiPanelOpen: (open: boolean) => void;
  toggleAiPanel: () => void;

  // Sidebar layout
  sidebarsSwapped: boolean;
  setSidebarsSwapped: (swapped: boolean) => void;
  toggleSidebarsSwapped: () => void;

  // AI chats, keyed by session id; `chatOrder` is the open-tab order
  chats: Record<string, Chat>;
  chatOrder: string[];
  /** The active chat. */
  chatSessionId: string | null;
  setChatSessionId: (id: string) => void;
  openChat: (id: string, chat?: Partial<Chat>) => void;
  closeChat: (id: string) => void;
  patchChat: (id: string, patch: Partial<Chat>) => void;
  addAiMessage: (chatId: string, message: AiMessage) => void;
  updateAiMessage: (chatId: string, id: string, patch: Partial<AiMessage>) => void;
  aiSettings: AiSettings;
  setAiSettings: (settings: AiSettings) => void;
  /** Install/sign-in state and models per provider; `undefined` while loading. */
  providerStatuses: Record<string, ProviderStatus | undefined>;
  /** Fetch provider statuses: all not yet loaded, or `ids` again. `creds`
   * overrides the saved OpenAI-compatible key and base URL. */
  loadProviders: (ids?: string[], creds?: AiCredentials) => void;
  schemaContext: string;
  setSchemaContext: (context: string) => void;

  // DataGrid per-table view state + cached data
  tableViewStates: Record<string, TableViewState>;
  setTableViewState: (key: string, state: TableViewState) => void;
  tableViewVersion: Record<string, number>;
  bumpTableView: (key: string) => void;

  // DataGrid selection context (for AI)
  gridSelection: { column: string; value: string | null; row: Record<string, string | null> } | null;
  setGridSelection: (sel: { column: string; value: string | null; row: Record<string, string | null> } | null) => void;

  // Structure view context (for AI)
  structureViewContext: string | null;
  setStructureViewContext: (ctx: string | null) => void;

  // AI auto-fix
  suggestedFix: { original: string; fixed: string; explanation: string } | null;
  setSuggestedFix: (fix: { original: string; fixed: string; explanation: string } | null) => void;

  // Preferences
  nlAutoRun: boolean;
  setNlAutoRun: (v: boolean) => void;

  // Settings
  settingsOpen: boolean;
  setSettingsOpen: (open: boolean) => void;

  // Query history panel
  historyOpen: boolean;
  setHistoryOpen: (open: boolean) => void;
  toggleHistory: () => void;

  // Keyboard shortcut cheatsheet
  shortcutsOpen: boolean;
  setShortcutsOpen: (open: boolean) => void;
  // Canned AI prompts: opens the panel and AiPanel sends the pending prompt
  aiPendingPrompt: string | null;
  askAi: (prompt: string) => void;
}

const providerProbeSeq: Record<string, number> = {};

export const useStore = create<AppState>((set, get) => ({
  view: "connections",
  setView: (view) => set({ view }),

  savedConnections: [],
  setSavedConnections: (connections) => set({ savedConnections: connections }),
  activeConnectionId: null,
  activeConnection: null,
  setActiveConnection: (config) => {
    if (!config) {
      getCurrentWindow()
        .setTitle("Selekt")
        .catch(() => {});
      applyTheme(DEFAULT_THEME);
      return set({
        activeConnection: null,
        activeConnectionId: null,
        view: "connections",
        databases: [],
        tabs: [],
        activeTabId: null,
        queryText: "",
        queryResult: null,
        queryError: null,
        chats: {},
        chatOrder: [],
        chatSessionId: null,
      });
    }

    getCurrentWindow()
      .setTitle(config.name)
      .catch(() => {});
    applyTheme(config.color || DEFAULT_THEME);

    const defaultTabs = [{ id: "query-default", type: "query" as const, title: "SQL Query", query: "" }];
    set({
      activeConnection: config,
      activeConnectionId: config.id,
      view: "database",
      tabs: defaultTabs,
      activeTabId: defaultTabs[0].id,
      queryText: "",
      queryResult: null,
      queryError: null,
      chats: {},
      chatOrder: [],
      chatSessionId: null,
      aiPanelOpen: false,
      sidebarsSwapped: false,
      selectedSchema: "public",
    });

    loadWorkspace(config.id).then((saved) => {
      if (!saved) return;
      const tabs = saved.tabs?.length ? saved.tabs : defaultTabs;
      const activeTabId = saved.activeTabId ?? tabs[0]?.id ?? null;
      const activeQueryTab = tabs.find((t) => t.id === activeTabId && t.type === "query");
      set({
        tabs,
        activeTabId,
        queryText: activeQueryTab?.query ?? saved.queryText ?? "",
        aiPanelOpen: saved.aiPanelOpen ?? false,
        sidebarsSwapped: saved.sidebarsSwapped ?? false,
        selectedSchema: saved.selectedSchema ?? "public",
      });
    });
  },
  updateActiveConnectionColor: (color: string) =>
    set((state) => {
      if (state.activeConnection) {
        applyTheme(color);
        const updated = { ...state.activeConnection, color };
        const conns = state.savedConnections.map((c) => (c.id === updated.id ? { ...c, color } : c));
        import("@/lib/commands").then(({ saveStoredConnection }) => {
          saveStoredConnection(
            {
              id: updated.id,
              name: updated.name,
              host: updated.host,
              port: updated.port,
              database: updated.database,
              username: updated.user,
              ssl_mode: updated.ssl_mode,
              color: color || null,
              db_type: updated.db_type,
              file_path: updated.file_path ?? null,
              ssh_config: updated.ssh_config ?? null,
            },
            null,
          );
        });
        return { activeConnection: updated, savedConnections: conns };
      }
      return {};
    }),
  updateActiveConnectionDatabase: (database: string) =>
    set((state) => {
      if (state.activeConnection) {
        getCurrentWindow()
          .setTitle(`${state.activeConnection.name} / ${database}`)
          .catch(() => {});
      }
      return {
        activeConnection: state.activeConnection ? { ...state.activeConnection, database } : null,
      };
    }),

  databases: [],
  setDatabases: (databases) => set({ databases }),

  schemas: [],
  setSchemas: (schemas) => set({ schemas }),
  selectedSchema: "public",
  setSelectedSchema: (schema) => set({ selectedSchema: schema }),
  tables: [],
  setTables: (tables) => set({ tables }),
  functions: [],
  setFunctions: (functions) => set({ functions }),
  triggers: [],
  setTriggers: (triggers) => set({ triggers }),
  sequences: [],
  setSequences: (sequences) => set({ sequences }),
  enums: [],
  setEnums: (enums) => set({ enums }),
  extensions: [],
  setExtensions: (extensions) => set({ extensions }),
  sidebarLoading: false,
  setSidebarLoading: (loading) => set({ sidebarLoading: loading }),

  tabs: [],
  activeTabId: null,
  addTab: (tab) =>
    set((state) => {
      const tabs = state.tabs.map((t) =>
        t.id === state.activeTabId && t.type === "query"
          ? {
              ...t,
              query: state.queryText,
              queryResult: state.queryResult,
              queryError: state.queryError,
              suggestedFix: state.suggestedFix,
            }
          : t,
      );
      if (tab.type === "query") {
        const queryCount = tabs.filter((t) => t.type === "query").length;
        const title = tab.title === "SQL Query" && queryCount > 0 ? `SQL Query ${queryCount + 1}` : tab.title;
        return {
          tabs: [...tabs, { ...tab, title, query: tab.query ?? "" }],
          activeTabId: tab.id,
          queryText: tab.query ?? "",
          queryResult: null,
          queryError: null,
          suggestedFix: null,
        };
      }

      if (tab.type !== "chart" && tabs.some((t) => t.id === tab.id)) {
        return { tabs, activeTabId: tab.id };
      }
      return {
        tabs: [...tabs, tab],
        activeTabId: tab.id,
      };
    }),
  removeTab: (id) =>
    set((state) => {
      const idx = state.tabs.findIndex((t) => t.id === id);
      const newTabs = state.tabs.filter((t) => t.id !== id);
      let newActiveId = state.activeTabId;
      const extra: Record<string, unknown> = {};

      if (state.activeTabId === id) {
        if (newTabs.length > 0) {
          newActiveId = newTabs[Math.min(idx, newTabs.length - 1)].id;
          const next = newTabs.find((t) => t.id === newActiveId);
          if (next?.type === "query") {
            extra.queryText = next.query ?? "";
            extra.queryResult = next.queryResult ?? null;
            extra.queryError = next.queryError ?? null;
            extra.suggestedFix = next.suggestedFix ?? null;
          }
        } else {
          newActiveId = null;
          extra.queryText = "";
          extra.queryResult = null;
          extra.queryError = null;
          extra.suggestedFix = null;
        }
      }
      return { tabs: newTabs, activeTabId: newActiveId, ...extra };
    }),
  setActiveTab: (id) =>
    set((state) => {
      if (id === state.activeTabId) return {};

      const tabs = state.tabs.map((t) =>
        t.id === state.activeTabId && t.type === "query"
          ? {
              ...t,
              query: state.queryText,
              queryResult: state.queryResult,
              queryError: state.queryError,
              suggestedFix: state.suggestedFix,
            }
          : t,
      );
      const target = tabs.find((t) => t.id === id);
      if (target?.type === "query") {
        return {
          tabs,
          activeTabId: id,
          queryText: target.query ?? "",
          queryResult: target.queryResult ?? null,
          queryError: target.queryError ?? null,
          suggestedFix: target.suggestedFix ?? null,
        };
      }
      return { tabs, activeTabId: id };
    }),
  updateTab: (id, updates) =>
    set((state) => ({
      tabs: state.tabs.map((t) => (t.id === id ? { ...t, ...updates } : t)),
    })),

  completionSchema: {},
  setCompletionSchema: (completionSchema) => set({ completionSchema }),

  queryText: "",
  setQueryText: (text) => set({ queryText: text }),
  queryResult: null,
  setQueryResult: (result) => set({ queryResult: result }),
  queryLoading: false,
  setQueryLoading: (loading) => set({ queryLoading: loading }),
  queryError: null,
  setQueryError: (error) => set({ queryError: error }),

  commandOpen: false,
  setCommandOpen: (open) => set({ commandOpen: open }),
  toggleCommand: () => set((s) => ({ commandOpen: !s.commandOpen })),

  aiPanelOpen: false,
  setAiPanelOpen: (open) => set({ aiPanelOpen: open }),
  toggleAiPanel: () => set((s) => ({ aiPanelOpen: !s.aiPanelOpen })),

  sidebarsSwapped: false,
  setSidebarsSwapped: (swapped) => set({ sidebarsSwapped: swapped }),
  toggleSidebarsSwapped: () => set((s) => ({ sidebarsSwapped: !s.sidebarsSwapped })),

  chats: {},
  chatOrder: [],
  chatSessionId: null,
  setChatSessionId: (id) => set({ chatSessionId: id }),
  openChat: (id, chat) =>
    set((st) => ({
      chats: { ...st.chats, [id]: { ...emptyChat(), ...chat } },
      chatOrder: st.chatOrder.includes(id) ? st.chatOrder : [...st.chatOrder, id],
      chatSessionId: id,
    })),
  closeChat: (id) =>
    set((st) => {
      const idx = st.chatOrder.indexOf(id);
      const chatOrder = st.chatOrder.filter((c) => c !== id);
      const chats = { ...st.chats };
      delete chats[id];
      const chatSessionId =
        st.chatSessionId === id ? (chatOrder[Math.min(idx, chatOrder.length - 1)] ?? null) : st.chatSessionId;
      return { chats, chatOrder, chatSessionId };
    }),
  patchChat: (id, patch) =>
    set((st) => (st.chats[id] ? { chats: { ...st.chats, [id]: { ...st.chats[id], ...patch } } } : {})),
  addAiMessage: (chatId, message) => {
    const chat = get().chats[chatId];
    if (chat) get().patchChat(chatId, { messages: [...chat.messages, message] });
  },
  updateAiMessage: (chatId, id, patch) => {
    const chat = get().chats[chatId];
    if (chat) get().patchChat(chatId, { messages: chat.messages.map((m) => (m.id === id ? { ...m, ...patch } : m)) });
  },
  aiSettings: {
    provider: "openai",
    apiKey: "",
    model: "",
    baseUrl: "",
  },
  setAiSettings: (settings) =>
    set((st) => ({
      ...(st.aiSettings.provider !== settings.provider || st.aiSettings.model !== (settings.model ?? "")
        ? { chats: Object.fromEntries(Object.entries(st.chats).map(([id, c]) => [id, { ...c, model: null }])) }
        : {}),
      aiSettings: {
        ...settings,
        apiKey: settings.apiKey ?? "",
        model: settings.model ?? "",
        baseUrl: settings.baseUrl ?? "",
      },
    })),
  providerStatuses: {},
  loadProviders: (ids, creds) => {
    const { providerStatuses } = get();
    const { apiKey, baseUrl } = creds ?? get().aiSettings;
    const todo = ids ?? PROVIDERS.map((p) => p.id).filter((id) => !(id in providerStatuses));
    for (const id of todo) {
      const seq = (providerProbeSeq[id] = (providerProbeSeq[id] ?? 0) + 1);
      set((st) => ({ providerStatuses: { ...st.providerStatuses, [id]: undefined } }));
      providerStatus(id, apiKey, baseUrl)
        .catch((e): ProviderStatus => ({
          installed: false,
          connected: false,
          detail: String(e),
          login: "",
          models: [],
        }))
        .then((status) => {
          if (providerProbeSeq[id] === seq)
            set((st) => ({ providerStatuses: { ...st.providerStatuses, [id]: status } }));
        });
    }
  },
  schemaContext: "",
  setSchemaContext: (context) => set({ schemaContext: context }),

  nlAutoRun: true,
  setNlAutoRun: (v) => set({ nlAutoRun: v }),

  tableViewStates: {},
  setTableViewState: (key, state) => set((s) => ({ tableViewStates: { ...s.tableViewStates, [key]: state } })),
  tableViewVersion: {},
  bumpTableView: (key) =>
    set((s) => ({ tableViewVersion: { ...s.tableViewVersion, [key]: (s.tableViewVersion[key] ?? 0) + 1 } })),

  gridSelection: null,
  setGridSelection: (sel) => set({ gridSelection: sel }),

  structureViewContext: null,
  setStructureViewContext: (ctx) => set({ structureViewContext: ctx }),

  suggestedFix: null,
  setSuggestedFix: (fix) => set({ suggestedFix: fix }),

  settingsOpen: false,
  setSettingsOpen: (open) => set({ settingsOpen: open }),

  historyOpen: false,
  setHistoryOpen: (open) => set({ historyOpen: open }),
  toggleHistory: () => set((s) => ({ historyOpen: !s.historyOpen })),

  shortcutsOpen: false,
  setShortcutsOpen: (open) => set({ shortcutsOpen: open }),
  aiPendingPrompt: null,
  askAi: (prompt) => set({ aiPanelOpen: true, aiPendingPrompt: prompt }),
}));

export function openReportTab(id: string, title: string) {
  const store = useStore.getState();
  const tabId = `report-${id}`;
  if (store.tabs.some((t) => t.id === tabId)) {
    store.updateTab(tabId, { title, reportRev: Date.now() });
    store.setActiveTab(tabId);
  } else {
    store.addTab({ id: tabId, type: "report", title, reportId: id });
  }
}
