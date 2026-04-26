import { useState, useRef, useEffect, useCallback } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  ArrowLineDown,
  Copy,
  Sparkle,
  CircleNotch,
  ArrowUUpLeft,
  PaperPlaneRight,
  X,
  Database,
  CaretDown,
  CaretRight,
  Play,
  Warning,
  ArrowsOut,
  ChartBar,
} from "@phosphor-icons/react";
import { AiChart } from "./AiChart";
import { useStore } from "@/lib/store";
import {
  aiAssistStream,
  executeQuery,
  aiTabName,
  type AiStreamEvent,
  chatGetActiveSession,
  chatCreateSession,
  chatGetMessages,
  chatSaveMessage,
  chatUpdateMessage,
  chatArchiveSession,
} from "@/lib/commands";
import type { AiMessage, ChatMessageRow } from "@/lib/types";
import { AiIcon } from "@/lib/icons";
import { toast } from "sonner";

let _typewriteRaf = 0;

/**
 * Typewrite SQL into the editor character-by-character via store updates.
 * Returns a promise that resolves when the animation completes.
 */
function typewriteToEditor(sql: string): Promise<void> {
  cancelAnimationFrame(_typewriteRaf);

  return new Promise((resolve) => {
    let revealed = 0;
    const len = sql.length;
    const charsPerFrame = Math.max(1, Math.ceil(len / 20));

    function tick() {
      revealed = Math.min(revealed + charsPerFrame, len);
      useStore.getState().setQueryText(sql.slice(0, revealed));
      if (revealed < len) {
        _typewriteRaf = requestAnimationFrame(tick);
      } else {
        resolve();
      }
    }
    _typewriteRaf = requestAnimationFrame(tick);
  });
}

/**
 * Resolve the query tab the AI should write into.
 * 1. Active tab is an AI-managed query tab → reuse it.
 * 2. Otherwise find any existing AI-managed query tab → switch to it.
 * 3. Otherwise create a new AI-managed query tab.
 */
function resolveAiQueryTab(): void {
  const store = useStore.getState();
  const active = store.tabs.find((t) => t.id === store.activeTabId);

  if (active?.type === "query" && active.aiManaged) return;

  const existing = store.tabs.find((t) => t.type === "query" && t.aiManaged);
  if (existing) {
    store.setActiveTab(existing.id);
    return;
  }

  const id = `query-ai-${Date.now()}`;
  store.addTab({ id, type: "query", title: "SQL Query", query: "", aiManaged: true });
}

function handleUiAction(action: string, params: Record<string, unknown>) {
  const store = useStore.getState();
  const schema = (params.schema as string) || store.selectedSchema || "public";

  switch (action) {
    case "open_table": {
      const table = params.table as string;
      if (!table) return;
      store.addTab({
        id: `content-${schema}-${table}`,
        type: "content",
        title: table,
        schema,
        table,
      });
      break;
    }
    case "open_table_structure": {
      const table = params.table as string;
      if (!table) return;
      store.addTab({
        id: `structure-${schema}-${table}`,
        type: "structure",
        title: `${table} (structure)`,
        schema,
        table,
      });
      break;
    }
    case "create_query_tab": {
      const sql = (params.sql as string) || "";
      const title = (params.title as string) || "SQL Query";
      const id = `query-ai-${Date.now()}`;
      store.addTab({ id, type: "query", title, query: sql, aiManaged: true });
      break;
    }
    case "set_editor_sql": {
      const sql = params.sql as string;
      if (!sql) return;
      resolveAiQueryTab();
      typewriteToEditor(sql);
      break;
    }
    case "run_sql": {
      const sql = params.sql as string;
      if (!sql) return;
      resolveAiQueryTab();
      const connId = store.activeConnectionId;
      if (!connId) return;
      typewriteToEditor(sql).then(() => {
        const s = useStore.getState();
        s.setQueryError(null);
        s.setQueryLoading(true);
        executeQuery(connId, sql)
          .then((result) => {
            const st = useStore.getState();
            st.setQueryResult(result);
            st.setQueryLoading(false);
            const tabId = st.activeTabId;
            const aiSettings = st.aiSettings;
            if (tabId && sql.trim().length >= 15 && (aiSettings.apiKey || aiSettings.provider === "ollama")) {
              aiTabName({
                sql: sql.trim(),
                provider: aiSettings.provider,
                api_key: aiSettings.apiKey,
                base_url: aiSettings.baseUrl || undefined,
              })
                .then((name) => {
                  if (name && name.length > 0 && name.length < 50) {
                    const cur = useStore.getState();
                    if (cur.activeTabId === tabId) {
                      cur.updateTab(tabId, { title: name });
                    }
                  }
                })
                .catch(() => {});
            }
          })
          .catch((err) => {
            useStore.getState().setQueryError(String(err));
            useStore.getState().setQueryLoading(false);
          });
      });
      break;
    }
    case "switch_tab": {
      const title = (params.title as string || "").toLowerCase();
      if (!title) return;
      const match = store.tabs.find((t) =>
        t.title.toLowerCase().includes(title) ||
        (t.table && t.table.toLowerCase().includes(title))
      );
      if (match) {
        store.setActiveTab(match.id);
      }
      break;
    }
    case "switch_schema": {
      const schemaName = params.schema as string;
      if (schemaName) {
        store.setSelectedSchema(schemaName);
      }
      break;
    }
    case "copy_results": {
      const qr = store.queryResult;
      if (!qr || qr.columns.length === 0) {
        toast("No results to copy");
        break;
      }
      const header = qr.columns.map((c) => c.name).join("\t");
      const rows = qr.rows.map((r) => r.map((v) => v ?? "NULL").join("\t")).join("\n");
      navigator.clipboard.writeText(`${header}\n${rows}`);
      toast.success(`Copied ${qr.row_count} rows to clipboard`);
      break;
    }
    case "show_chart": {
      break;
    }
    case "filter_table": {
      const table = params.table as string;
      const filterVal = (params.filter as string) ?? "";
      if (!table) return;
      store.addTab({
        id: `content-${schema}-${table}`,
        type: "content",
        title: table,
        schema,
        table,
      });
      const key = `${schema}.${table}`;
      const existing = store.tableViewStates[key];
      store.setTableViewState(key, {
        sortCol: existing?.sortCol ?? null,
        sortDir: existing?.sortDir ?? "ASC",
        offset: 0,
        filter: filterVal,
        data: null,
        total: existing?.total ?? 0,
      });
      store.bumpTableView(key);
      break;
    }
    case "sort_table": {
      const table = params.table as string;
      const column = params.column as string;
      const direction = ((params.direction as string) || "ASC").toUpperCase() as "ASC" | "DESC";
      if (!table || !column) return;
      store.addTab({
        id: `content-${schema}-${table}`,
        type: "content",
        title: table,
        schema,
        table,
      });
      const key = `${schema}.${table}`;
      const existing = store.tableViewStates[key];
      store.setTableViewState(key, {
        sortCol: column,
        sortDir: direction,
        offset: 0,
        filter: existing?.filter ?? "",
        data: null,
        total: existing?.total ?? 0,
      });
      store.bumpTableView(key);
      break;
    }
  }
}

function rowToAiMsg(row: ChatMessageRow): AiMessage {
  return {
    id: row.id,
    role: row.role as "user" | "assistant",
    content: row.content,
    sql: row.sql,
    toolCalls: row.tool_calls ? JSON.parse(row.tool_calls) : undefined,
    toolResults: row.tool_results ? JSON.parse(row.tool_results) : undefined,
    charts: row.chart_data ? (() => { const p = JSON.parse(row.chart_data); return Array.isArray(p) ? p : [p]; })() : undefined,
    timestamp: new Date(row.created_at).getTime(),
  };
}

function aiMsgToRow(msg: AiMessage, sessionId: string, sortOrder: number): ChatMessageRow {
  return {
    id: msg.id,
    session_id: sessionId,
    role: msg.role,
    content: msg.content,
    sql: msg.sql ?? null,
    tool_calls: msg.toolCalls?.length ? JSON.stringify(msg.toolCalls) : null,
    tool_results: msg.toolResults?.length ? JSON.stringify(msg.toolResults) : null,
    chart_data: msg.charts?.length ? JSON.stringify(msg.charts) : null,
    created_at: new Date(msg.timestamp).toISOString(),
    sort_order: sortOrder,
  };
}

export function AiPanel() {
  const messages = useStore((s) => s.aiMessages);
  const addMsg = useStore((s) => s.addAiMessage);
  const setMessages = useStore((s) => s.setAiMessages);
  const updateMsg = useStore((s) => s.updateAiMessage);
  const clearMsgs = useStore((s) => s.clearAiMessages);
  const busy = useStore((s) => s.aiLoading);
  const setBusy = useStore((s) => s.setAiLoading);
  const settings = useStore((s) => s.aiSettings);
  const connId = useStore((s) => s.activeConnectionId);
  const ctx = useStore((s) => s.schemaContext);
  const queryText = useStore((s) => s.queryText);
  const setQueryText = useStore((s) => s.setQueryText);
  const queryErr = useStore((s) => s.queryError);
  const queryResult = useStore((s) => s.queryResult);
  const setSettingsOpen = useStore((s) => s.setSettingsOpen);
  const setAiPanelOpen = useStore((s) => s.setAiPanelOpen);
  const gridSelection = useStore((s) => s.gridSelection);
  const chatSessionId = useStore((s) => s.chatSessionId);
  const setChatSessionId = useStore((s) => s.setChatSessionId);
  const selectedSchema = useStore((s) => s.selectedSchema);
  const activeTab = useStore((s) => {
    const tab = s.tabs.find((t) => t.id === s.activeTabId);
    return tab ?? null;
  });

  const [input, setInput] = useState("");
  const scrollRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const [activeUserIdx, setActiveUserIdx] = useState(-1);
  const userMessages = messages.filter((m) => m.role === "user");

  // Load or create chat session on mount
  useEffect(() => {
    if (!connId) return;
    let cancelled = false;
    (async () => {
      try {
        let session = await chatGetActiveSession(connId);
        if (!session) {
          session = await chatCreateSession(connId);
        }
        if (cancelled) return;
        setChatSessionId(session.id);
        if (session.message_count > 0) {
          const rows = await chatGetMessages(session.id);
          if (cancelled) return;
          setMessages(rows.map(rowToAiMsg));
        }
      } catch (e) {
        console.warn("[PostGraph] Failed to load chat session:", e);
      }
    })();
    return () => { cancelled = true; };
  }, [connId, setChatSessionId, setMessages]);

  useEffect(() => {
    inputRef.current?.focus();
    scrollRef.current?.scrollTo({ top: 9e9 });
  }, []);

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    function onScroll() {
      if (!el) return;
      const userDivs = el.querySelectorAll("[data-user-msg]");
      if (userDivs.length === 0) return;
      const scrollTop = el.scrollTop;
      const containerRect = el.getBoundingClientRect();
      let bestIdx = 0;
      for (let i = 0; i < userDivs.length; i++) {
        const rect = userDivs[i].getBoundingClientRect();
        if (rect.top <= containerRect.top + 40) bestIdx = i;
      }
      if (scrollTop + el.clientHeight >= el.scrollHeight - 10) {
        bestIdx = userDivs.length - 1;
      }
      setActiveUserIdx(bestIdx);
    }
    el.addEventListener("scroll", onScroll, { passive: true });
    onScroll();
    return () => el.removeEventListener("scroll", onScroll);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [userMessages.length]);

  const scrollToBottom = useCallback(() => {
    scrollRef.current?.scrollTo({ top: 9e9 });
  }, []);

  const scrollToLatestUserMsg = useCallback(() => {
    if (!scrollRef.current) return;
    const userDivs = scrollRef.current.querySelectorAll("[data-user-msg]");
    const last = userDivs[userDivs.length - 1];
    if (last) {
      last.scrollIntoView({ block: "start" });
    }
  }, []);

  const askAI = useCallback(
    async (prompt: string) => {
      if (!prompt.trim() || busy) return;
      if (!settings.apiKey && settings.provider !== "ollama") {
        toast.error("Set your AI provider in Settings first");
        setSettingsOpen(true);
        return;
      }

      const sessionId = chatSessionId;
      const msgCount = messages.length;

      const userMsg: AiMessage = { id: crypto.randomUUID(), role: "user", content: prompt, timestamp: Date.now() };
      addMsg(userMsg);
      setInput("");
      setBusy(true);
      setTimeout(scrollToLatestUserMsg, 0);

      const assistantId = crypto.randomUUID();
      const assistantMsg: AiMessage = { id: assistantId, role: "assistant", content: "", timestamp: Date.now() };
      addMsg(assistantMsg);

      const resultPreview = buildResultPreview();
      const selectionContext = buildSelectionContext();

      let accumulated = "";
      let finalSql: string | null = null;
      let finalToolCalls: { name: string; input: string }[] = [];
      let finalToolResults: { name: string; summary: string }[] = [];

      try {
        const enrichedPrompt = selectionContext
          ? `${prompt}\n\n[Currently selected cell: column "${selectionContext.column}", value: ${selectionContext.value === null ? "NULL" : `"${selectionContext.value}"`}. Full row: ${JSON.stringify(selectionContext.row)}]`
          : prompt;
        await aiAssistStream(
          {
            prompt: enrichedPrompt,
            schema_context: ctx,
            current_query: queryText || undefined,
            error_message: queryErr || undefined,
            query_result_preview: resultPreview || undefined,
            active_view: activeTab?.type ?? undefined,
            active_table: activeTab?.table
              ? `${activeTab.schema ?? ""}.${activeTab.table}`
              : undefined,
            active_schema: selectedSchema || undefined,
            conversation_history: messages
              .filter((m) => m.content)
              .map((m) => ({ role: m.role, content: m.content })),
            connection_id: connId || undefined,
            provider: settings.provider,
            api_key: settings.apiKey,
            model: settings.model || undefined,
            base_url: settings.baseUrl || undefined,
          },
          (event: AiStreamEvent) => {
            const scroll = () => scrollRef.current?.scrollTo({ top: 9e9 });
            if (event.event === "Delta") {
              accumulated += event.data.content;
              updateMsg(assistantId, { content: accumulated, thinking: false });
              scroll();
            } else if (event.event === "Done") {
              finalSql = event.data.sql;
              accumulated = event.data.content;
              updateMsg(assistantId, { content: event.data.content, sql: event.data.sql, thinking: false });
            } else if (event.event === "Error") {
              accumulated = `Error: ${event.data.message}`;
              updateMsg(assistantId, { content: accumulated, thinking: false });
            } else if (event.event === "ToolCall") {
              const current = useStore.getState().aiMessages.find((m) => m.id === assistantId);
              finalToolCalls = [...(current?.toolCalls ?? []), { name: event.data.name, input: event.data.input }];
              updateMsg(assistantId, { content: accumulated, toolCalls: finalToolCalls });
              scroll();
            } else if (event.event === "ToolResult") {
              const current = useStore.getState().aiMessages.find((m) => m.id === assistantId);
              finalToolResults = [...(current?.toolResults ?? []), { name: event.data.name, summary: event.data.summary }];
              updateMsg(assistantId, { content: accumulated, toolResults: finalToolResults });
              scroll();
            } else if (event.event === "UiAction") {
              const actionParams = JSON.parse(event.data.params);
              if (event.data.action === "show_chart") {
                const current = useStore.getState().aiMessages.find((m) => m.id === assistantId);
                const charts = [...(current?.charts ?? []), actionParams as import("@/lib/types").ChartSpec];
                updateMsg(assistantId, { content: accumulated, charts });
                scroll();
              } else {
                handleUiAction(event.data.action, actionParams);
              }
            } else if (event.event === "Thinking") {
              updateMsg(assistantId, { content: accumulated, thinking: true });
              scroll();
            }
          },
        );
      } catch (e) {
        console.error("[Selekt AI] Stream error:", e);
        accumulated = accumulated || `Error: ${e}`;
        updateMsg(assistantId, { content: accumulated, thinking: false });
      } finally {
        setBusy(false);
        setTimeout(scrollToBottom, 50);

        if (sessionId) {
          const finalMsg = useStore.getState().aiMessages.find((m) => m.id === assistantId);
          chatSaveMessage(aiMsgToRow(userMsg, sessionId, msgCount))
            .then(() => chatSaveMessage({
              ...aiMsgToRow(assistantMsg, sessionId, msgCount + 1),
              content: accumulated,
              sql: finalSql,
              tool_calls: finalToolCalls.length ? JSON.stringify(finalToolCalls) : null,
              tool_results: finalToolResults.length ? JSON.stringify(finalToolResults) : null,
              chart_data: finalMsg?.charts?.length ? JSON.stringify(finalMsg.charts) : null,
            }))
            .catch(() => {});
        }
      }
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [busy, settings, ctx, queryText, queryErr, queryResult, messages, activeTab, addMsg, updateMsg, setBusy, setSettingsOpen, scrollToBottom, chatSessionId]
  );

  function buildSelectionContext() {
    const sel = useStore.getState().gridSelection;
    const tab = useStore.getState().tabs.find((t) => t.id === useStore.getState().activeTabId);
    if (!sel || tab?.type !== "content") return null;
    return sel;
  }

  function buildResultPreview(): string | undefined {
    if (!queryResult || queryResult.columns.length === 0) return undefined;
    const cols = queryResult.columns.map((c) => c.name).join(" | ");
    const rows = queryResult.rows.slice(0, 10).map((r) => r.map((v) => v ?? "NULL").join(" | ")).join("\n");
    return `${cols}\n${rows}${queryResult.row_count > 10 ? `\n... (${queryResult.row_count} total rows)` : ""}`;
  }

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      askAI(input.trim());
    }
  };

  async function handleClearChat() {
    if (chatSessionId && connId) {
      chatArchiveSession(chatSessionId).catch(() => {});
      try {
        const newSession = await chatCreateSession(connId);
        setChatSessionId(newSession.id);
      } catch {
        setChatSessionId(null);
      }
    }
    clearMsgs();
  }

  const contextActions = getContextActions(activeTab?.type ?? null, !!queryErr, !!queryResult);

  return (
    <div className="h-full flex flex-col bg-panel border-l border-line">
      {/* Header */}
      <div className="shrink-0 flex items-center justify-between px-4 h-9 border-b border-line-soft bg-inset">
        <div className="flex items-center gap-2 label-eyebrow text-accent/80">
          <AiIcon size={10} weight="fill" />
          AI ASSISTANT
        </div>
        <div className="flex items-center gap-2">
          {messages.length > 0 && (
            <button
              onClick={handleClearChat}
              className="flex items-center gap-1.5 text-text-4 hover:text-accent transition-colors text-[10px] tracking-wider"
              title="New chat"
            >
              <ArrowUUpLeft size={10} />
            </button>
          )}
          <button
            onClick={() => setAiPanelOpen(false)}
            className="text-text-4 hover:text-text transition-colors"
            title="Close AI panel"
          >
            <X size={12} />
          </button>
        </div>
      </div>

      {/* Context actions */}
      {contextActions.length > 0 && messages.length === 0 && (
        <div className="shrink-0 px-3 py-2.5 border-b border-line-soft space-y-1">
          {contextActions.map((action) => (
            <button
              key={action.label}
              onClick={() => askAI(action.prompt)}
              className="w-full flex items-center gap-2.5 px-2.5 h-7 rounded text-left text-[12px] text-text-3 hover:text-text hover:bg-hover transition-colors"
            >
              <Sparkle size={10} weight="fill" className="text-accent shrink-0" />
              <span className="truncate">{action.label}</span>
            </button>
          ))}
        </div>
      )}

      {/* Conversation + minimap */}
      <div className="flex-1 min-h-0 relative">
        <div ref={scrollRef} className="h-full overflow-y-auto">
          {messages.length === 0 ? (
            <div className="flex flex-col items-center justify-center h-full text-text-4 gap-3 px-6">
              <AiIcon size={20} weight="fill" className="text-accent/40" />
              <p className="text-[11px] text-center leading-relaxed">
                Ask about your database, write queries, debug errors.
              </p>
            </div>
          ) : (
            <div className="px-4 py-4 space-y-4">
              {messages.map((m, i) => {
                const isStreaming = busy && m.role === "assistant" && i === messages.length - 1;
                return (
                  <ConversationEntry
                    key={m.id}
                    message={m}
                    isFirstInTurn={m.role === "user" && i > 0}
                    streaming={isStreaming}
                    onInsert={(sql) => {
                      setQueryText(sql);
                      toast.success("Inserted into editor");
                    }}
                    onCopy={(sql) => {
                      navigator.clipboard.writeText(sql);
                      toast.success("Copied");
                    }}
                    onRun={(sql) => {
                      handleUiAction("run_sql", { sql });
                    }}
                  />
                );
              })}
              {busy && messages[messages.length - 1]?.content === "" && (
                <div className="flex items-center gap-2 text-text-3 text-[12px] pl-4">
                  <CircleNotch size={12} className="animate-spin text-accent" />
                  <span>thinking</span>
                </div>
              )}
            </div>
          )}
        </div>

        {userMessages.length > 1 && (
          <ChatMinimap
            userMessages={userMessages}
            activeIdx={activeUserIdx}
            scrollRef={scrollRef}
          />
        )}
      </div>

      {/* Input */}
      <div className="shrink-0 border-t border-line-soft bg-inset">
        <div className="flex items-end gap-2 px-3 py-2.5">
          <textarea
            ref={inputRef}
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={onKeyDown}
            placeholder="Ask anything..."
            rows={1}
            className="flex-1 min-h-[28px] max-h-[120px] resize-none bg-transparent border-0 outline-none text-[13px] text-text placeholder:text-text-4 caret-accent leading-relaxed"
            style={{ fieldSizing: "content" } as React.CSSProperties}
            spellCheck={false}
          />
          <button
            onClick={() => askAI(input.trim())}
            disabled={busy || !input.trim()}
            className="shrink-0 p-1.5 rounded text-accent hover:bg-accent-soft disabled:opacity-25 disabled:hover:bg-transparent transition-colors"
          >
            {busy ? (
              <CircleNotch size={14} className="animate-spin" />
            ) : (
              <PaperPlaneRight size={14} weight="fill" />
            )}
          </button>
        </div>
        <div className="flex items-center justify-between px-3 pb-2 text-text-4 text-[10px] tracking-wider">
          <span>
            {settings.provider === "openai"
              ? "OPENAI"
              : settings.provider === "anthropic"
                ? "ANTHROPIC"
                : "OLLAMA"}
            {settings.model ? ` · ${settings.model.toUpperCase()}` : ""}
          </span>
          <span>Enter to send</span>
        </div>
      </div>
    </div>
  );
}

function getContextActions(
  tabType: string | null,
  hasError: boolean,
  hasResult: boolean,
): { label: string; prompt: string }[] {
  const actions: { label: string; prompt: string }[] = [];

  if (tabType === "query" && hasError) {
    actions.push({ label: "Fix this error", prompt: "Fix the error in my current query" });
    actions.push({ label: "Explain what went wrong", prompt: "Explain the error in my current query" });
  } else if (tabType === "query" && hasResult) {
    actions.push({ label: "Explain this query", prompt: "Explain my current query" });
    actions.push({ label: "Optimize this query", prompt: "Optimize my current query for better performance" });
  } else if (tabType === "query") {
    actions.push({ label: "Write a SELECT query", prompt: "Write a SELECT query for " });
    actions.push({ label: "Suggest a JOIN", prompt: "Suggest a JOIN between " });
  }

  if (tabType === "content") {
    actions.push({ label: "Write a query for this table", prompt: "Write a useful query for the table I'm viewing" });
    actions.push({ label: "Suggest indexes", prompt: "Suggest indexes for the table I'm currently viewing" });
  }

  if (tabType === "structure") {
    actions.push({ label: "Suggest indexes", prompt: "Suggest indexes for the table I'm viewing based on its structure" });
    actions.push({ label: "Review this schema", prompt: "Review the schema design of this table and suggest improvements" });
  }

  return actions;
}

const DESTRUCTIVE_RE = /^\s*(DROP|TRUNCATE|DELETE\s+FROM|ALTER\s+TABLE\s+\S+\s+DROP)\b/i;

function ConversationEntry({
  message,
  isFirstInTurn,
  streaming,
  onInsert,
  onCopy,
  onRun,
}: {
  message: import("@/lib/types").AiMessage;
  isFirstInTurn?: boolean;
  streaming?: boolean;
  onInsert: (sql: string) => void;
  onCopy: (sql: string) => void;
  onRun: (sql: string) => void;
}) {
  const { role, content, sql, toolCalls, toolResults, thinking, charts } = message;
  const isDestructive = sql ? DESTRUCTIVE_RE.test(sql) : false;

  if (role === "user") {
    return (
      <>
        {isFirstInTurn && (
          <div className="-mx-4 flex items-center gap-3 px-4 pt-2 pb-1">
            <div className="flex-1 h-px bg-line-soft" />
            <div className="h-1 w-1 rounded-full bg-line-strong" />
            <div className="flex-1 h-px bg-line-soft" />
          </div>
        )}
        <div data-user-msg className="sticky top-0 z-10 -mx-4 px-4 py-2.5 bg-panel">
          <div className="text-[12px] text-accent flex gap-2.5 leading-relaxed selectable">
            <span className="text-accent/60 shrink-0 mt-px">›</span>
            <span className="break-words">{content}</span>
          </div>
        </div>
      </>
    );
  }

  return (
    <div className="space-y-2.5">
      {/* Tool calls */}
      {toolCalls && toolCalls.length > 0 && (
        <div className="space-y-1">
          {toolCalls.map((tc, i) => (
            <ToolCallBlock
              key={i}
              name={tc.name}
              input={tc.input}
              result={toolResults?.[i]}
            />
          ))}
        </div>
      )}
      {thinking && (
        <div className="flex items-center gap-2 text-[11px] text-text-4 py-1">
          <CircleNotch size={11} className="animate-spin text-accent/60" />
          <span>Analyzing results&#x2026;</span>
        </div>
      )}
      {content && (
        <div className="font-sans text-[12px] text-text-2 leading-[1.65] break-words">
          {streaming ? <StreamingText text={content} /> : <Fmt content={content} />}
        </div>
      )}
      {sql && !isDestructive && (
        <div className="rounded border border-line bg-inset overflow-hidden">
          <div className="flex items-center justify-between px-3 h-8 bg-panel-2 border-b border-line-soft gap-2">
            <span className="label-eyebrow text-accent/80 flex items-center gap-2">
              <Sparkle size={9} weight="fill" /> SQL
            </span>
            <div className="flex items-center gap-1 shrink-0">
              <button
                onClick={() => onCopy(sql)}
                className="flex items-center gap-1 px-2 h-5.5 rounded text-text-3 hover:text-text hover:bg-hover transition-colors text-[10px] tracking-wider uppercase"
              >
                <Copy size={10} /> Copy
              </button>
              <button
                onClick={() => onInsert(sql)}
                className="flex items-center gap-1 px-2.5 h-5.5 rounded bg-accent text-bg font-semibold transition-colors hover:bg-accent-bright text-[10px] tracking-wider uppercase"
              >
                <ArrowLineDown size={10} weight="bold" /> Insert
              </button>
            </div>
          </div>
          <pre className="selectable p-3 font-mono text-[11px] leading-relaxed overflow-x-auto text-text">
            {sql}
          </pre>
        </div>
      )}
      {sql && isDestructive && (
        <div className="rounded border border-warn/30 overflow-hidden">
          <pre className="selectable px-3 py-2.5 font-mono text-[11px] leading-relaxed overflow-x-auto text-text bg-warn/[0.04]">
            {sql}
          </pre>
          <div className="flex items-center gap-2 px-3 py-2 border-t border-warn/20 bg-panel-2">
            <button
              onClick={() => onRun(sql)}
              className="flex items-center gap-1.5 px-3 h-7 rounded bg-warn text-bg font-semibold transition-colors hover:brightness-110 text-[11px] tracking-wider uppercase"
            >
              <Play size={10} weight="fill" /> Confirm &amp; Run
            </button>
            <button
              onClick={() => onCopy(sql)}
              className="flex items-center gap-1.5 px-3 h-7 rounded text-text-3 hover:text-text hover:bg-hover transition-colors text-[11px] tracking-wider uppercase border border-line"
            >
              <Copy size={10} /> Copy
            </button>
          </div>
        </div>
      )}
      {charts?.map((ch, ci) => (
        <div key={ci} className="rounded border border-line bg-inset overflow-hidden">
          <div className="flex items-center justify-between px-3 h-8 bg-panel-2 border-b border-line-soft">
            <span className="label-eyebrow text-accent/80 flex items-center gap-2">
              <ChartBar size={10} weight="fill" /> {ch.title}
            </span>
            <button
              onClick={() => {
                const store = useStore.getState();
                const id = `chart-${message.id}-${ci}`;
                const existing = store.tabs.find((t) => t.id === id);
                if (existing) {
                  store.setActiveTab(id);
                } else {
                  store.addTab({
                    id,
                    type: "chart" as import("@/lib/types").TabType,
                    title: ch.title,
                    chartData: ch,
                  });
                }
              }}
              className="flex items-center gap-1 px-2 h-5.5 rounded text-text-3 hover:text-text hover:bg-hover transition-colors text-[10px] tracking-wider uppercase"
              title="Open in tab"
            >
              <ArrowsOut size={10} /> Expand
            </button>
          </div>
          <div className="p-2">
            <AiChart spec={ch} height={200} />
          </div>
        </div>
      ))}
    </div>
  );
}

const SQL_KEYWORDS = new Set([
  "SELECT","FROM","WHERE","AND","OR","NOT","IN","AS","ON","JOIN","LEFT","RIGHT","INNER","OUTER",
  "FULL","CROSS","GROUP","BY","ORDER","HAVING","LIMIT","OFFSET","UNION","ALL","INSERT","INTO",
  "VALUES","UPDATE","SET","DELETE","CREATE","ALTER","DROP","TABLE","INDEX","VIEW","SCHEMA",
  "PRIMARY","KEY","FOREIGN","REFERENCES","CONSTRAINT","UNIQUE","CHECK","DEFAULT","NULL","NOT",
  "EXISTS","BETWEEN","LIKE","ILIKE","IS","CASE","WHEN","THEN","ELSE","END","DISTINCT","COUNT",
  "SUM","AVG","MIN","MAX","ASC","DESC","CASCADE","TRUNCATE","BEGIN","COMMIT","ROLLBACK",
  "WITH","RECURSIVE","RETURNING","EXPLAIN","ANALYZE","USING","GRANT","REVOKE","BOOLEAN",
  "INTEGER","TEXT","VARCHAR","BIGINT","SERIAL","TIMESTAMP","DATE","NUMERIC","FLOAT","DOUBLE",
  "COALESCE","NULLIF","CAST","TRUE","FALSE","LATERAL","MATERIALIZED","CONCURRENTLY",
]);

const SQL_TOKEN_RE = /('(?:[^'\\]|\\.)*')|(--.*)|((?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)|(\b[A-Za-z_]\w*\b)|([<>=!]+|[;,().*])/gi;

function highlightSql(sql: string): React.ReactNode[] {
  const nodes: React.ReactNode[] = [];
  let last = 0;
  let match: RegExpExecArray | null;
  SQL_TOKEN_RE.lastIndex = 0;

  while ((match = SQL_TOKEN_RE.exec(sql)) !== null) {
    if (match.index > last) nodes.push(sql.slice(last, match.index));
    const [full, str, comment, num, word] = match;

    if (str) {
      nodes.push(<span key={match.index} style={{ color: "#cfa45e" }}>{full}</span>);
    } else if (comment) {
      nodes.push(<span key={match.index} style={{ color: "#5e5749", fontStyle: "italic" }}>{full}</span>);
    } else if (num) {
      nodes.push(<span key={match.index} style={{ color: "var(--color-syntax-number)" }}>{full}</span>);
    } else if (word && SQL_KEYWORDS.has(word.toUpperCase())) {
      nodes.push(<span key={match.index} style={{ color: "var(--color-accent)", fontWeight: 600 }}>{full}</span>);
    } else {
      nodes.push(full);
    }
    last = match.index + full.length;
  }
  if (last < sql.length) nodes.push(sql.slice(last));
  return nodes;
}

function formatToolSummary(name: string, input: string): { label: string; detail: string } {
  let parsed: Record<string, unknown> = {};
  try { parsed = JSON.parse(input); } catch { /* raw string is fine */ }

  const sql = (parsed.sql as string) ?? null;
  const table = (parsed.table as string) ?? null;
  const schema = (parsed.schema as string) ?? null;
  const title = (parsed.title as string) ?? null;

  switch (name) {
    case "run_sql":
    case "run_readonly_query":
    case "explain_query":
      return { label: "Run query", detail: sql ? truncate(sql.replace(/\s+/g, " ").trim(), 80) : input };
    case "list_databases":
      return { label: "List databases", detail: "" };
    case "list_schemas":
      return { label: "List schemas", detail: "" };
    case "list_tables":
      return { label: "List tables", detail: schema ? `in ${schema}` : "" };
    case "describe_table":
      return { label: "Describe table", detail: [schema, table].filter(Boolean).join(".") };
    case "open_table":
      return { label: "Open table", detail: [schema, table].filter(Boolean).join(".") };
    case "open_table_structure":
      return { label: "Open structure", detail: [schema, table].filter(Boolean).join(".") };
    case "set_editor_sql":
      return { label: "Write query", detail: sql ? truncate(sql.replace(/\s+/g, " ").trim(), 60) : "" };
    case "create_query_tab":
      return { label: "Open query tab", detail: title || "" };
    case "switch_tab":
      return { label: "Switch tab", detail: title || "" };
    case "switch_schema":
      return { label: "Switch schema", detail: schema || "" };
    case "filter_table":
      return { label: "Filter table", detail: `${[schema, table].filter(Boolean).join(".")}${parsed.filter ? ` — ${truncate(parsed.filter as string, 40)}` : " (cleared)"}` };
    case "sort_table":
      return { label: "Sort table", detail: `${[schema, table].filter(Boolean).join(".")} by ${parsed.column ?? "?"} ${parsed.direction ?? "ASC"}` };
    case "export_csv":
      return { label: "Export CSV", detail: sql ? truncate(sql.replace(/\s+/g, " ").trim(), 60) : "" };
    case "export_json":
      return { label: "Export JSON", detail: sql ? truncate(sql.replace(/\s+/g, " ").trim(), 60) : "" };
    case "copy_results":
      return { label: "Copy results", detail: "to clipboard" };
    case "show_chart":
    case "query_chart":
      return { label: "Show chart", detail: (parsed.title as string) || "" };
    default:
      return { label: name.replace(/_/g, " "), detail: truncate(input, 60) };
  }
}

function extractToolSql(input: string): string | null {
  try {
    const parsed = JSON.parse(input);
    if (typeof parsed.sql === "string") return parsed.sql.trim();
  } catch { /* not json */ }
  return null;
}

function ToolCallBlock({
  name,
  input,
  result,
}: {
  name: string;
  input: string;
  result?: { name: string; summary: string };
}) {
  const [expanded, setExpanded] = useState(false);
  const { label, detail } = formatToolSummary(name, input);
  const querySql = extractToolSql(input);

  function copyText(text: string) {
    navigator.clipboard.writeText(text);
    toast.success("Copied");
  }

  return (
    <div className="rounded border border-line-soft bg-inset/50 overflow-hidden">
      <button
        onClick={() => setExpanded(!expanded)}
        className="w-full flex items-center gap-2 px-2.5 h-7 text-left text-[11px] text-text-3 hover:text-text hover:bg-hover/50 transition-colors"
      >
        <Database size={10} className="text-info shrink-0" />
        <span className="truncate flex-1">
          <span className="text-text-2">{label}</span>
          {detail && <span className="text-text-4 ml-1.5">{detail}</span>}
        </span>
        {expanded ? <CaretDown size={10} /> : <CaretRight size={10} />}
      </button>
      {expanded && (
        <div className="border-t border-line-soft">
          {querySql ? (
            <div className="relative group/sql">
              <pre className="selectable px-2.5 py-2 font-mono text-[10px] text-text leading-relaxed whitespace-pre-wrap overflow-x-auto">
                {highlightSql(querySql)}
              </pre>
              <button
                onClick={() => copyText(querySql)}
                className="absolute top-1.5 right-1.5 p-1 rounded text-text-4 hover:text-text hover:bg-hover opacity-0 group-hover/sql:opacity-100 transition-opacity"
                title="Copy SQL"
              >
                <Copy size={10} />
              </button>
            </div>
          ) : (
            <pre className="selectable px-2.5 py-2 font-mono text-[10px] text-text-3 leading-relaxed whitespace-pre-wrap">
              {input}
            </pre>
          )}
          {result && (
            <div className="relative group/res">
              <pre className="selectable px-2.5 py-2 font-mono text-[10px] text-ok/80 leading-relaxed whitespace-pre-wrap border-t border-line-soft">
                {result.summary}
              </pre>
              <button
                onClick={() => copyText(result.summary)}
                className="absolute top-1.5 right-1.5 p-1 rounded text-text-4 hover:text-text hover:bg-hover opacity-0 group-hover/res:opacity-100 transition-opacity"
                title="Copy result"
              >
                <Copy size={10} />
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

function StreamingText({ text }: { text: string }) {
  const [revealed, setRevealed] = useState(0);
  const revealedRef = useRef(0);
  const targetRef = useRef(text);
  const prevLenRef = useRef(0);
  const rafRef = useRef(0);
  const speedRef = useRef(2);

  targetRef.current = text;

  useEffect(() => {
    if (text.length > prevLenRef.current) {
      const gap = text.length - revealedRef.current;
      // Spread unrevealed chars over ~500ms (~30 frames) for a relaxed pace,
      // but speed up if buffer grows large to avoid falling too far behind
      speedRef.current = gap > 200
        ? Math.ceil(gap / 15)
        : Math.max(1, Math.ceil(gap / 30));
    }
    prevLenRef.current = text.length;
  }, [text]);

  useEffect(() => {
    function tick() {
      const target = targetRef.current.length;
      if (revealedRef.current < target) {
        revealedRef.current = Math.min(
          revealedRef.current + speedRef.current,
          target,
        );
        setRevealed(revealedRef.current);
      }
      rafRef.current = requestAnimationFrame(tick);
    }
    rafRef.current = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(rafRef.current);
  }, []);

  const display = targetRef.current.slice(0, revealed);

  return (
    <>
      <Fmt content={display} />
      <span className="inline-block w-[2px] h-[0.9em] bg-accent/70 align-text-bottom ml-0.5 animate-pulse" />
    </>
  );
}

function truncate(s: string, max: number): string {
  return s.length > max ? s.slice(0, max) + "..." : s;
}

function Fmt({ content }: { content: string }) {
  return (
    <div className="ai-prose selectable">
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        components={{
          pre({ children }) {
            return (
              <pre className="my-2 p-2.5 rounded border border-line bg-inset font-mono text-[11px] overflow-x-auto leading-relaxed text-text">
                {children}
              </pre>
            );
          },
          code({ children, className }) {
            const isBlock = className?.startsWith("language-");
            if (isBlock) return <code>{children}</code>;
            return (
              <code className="px-[4px] py-[1px] mx-[1px] rounded bg-accent-soft text-accent font-mono text-[11px]">
                {children}
              </code>
            );
          },
        }}
      >
        {content}
      </ReactMarkdown>
    </div>
  );
}

function ChatMinimap({
  userMessages,
  activeIdx,
  scrollRef,
}: {
  userMessages: import("@/lib/types").AiMessage[];
  activeIdx: number;
  scrollRef: React.RefObject<HTMLDivElement | null>;
}) {
  const [hovered, setHovered] = useState(false);

  function jumpTo(idx: number) {
    const el = scrollRef.current;
    if (!el) return;
    const userDivs = el.querySelectorAll("[data-user-msg]");
    userDivs[idx]?.scrollIntoView({ block: "start", behavior: "smooth" });
  }

  return (
    <div
      className="absolute right-1.5 top-0 bottom-0 z-20 flex items-center"
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
    >
      {/* Dot rail */}
      <div className="flex flex-col items-center gap-2 py-4">
        {userMessages.map((m, i) => (
          <button
            key={m.id}
            onClick={() => jumpTo(i)}
            className={`rounded-full transition-all ${
              i === activeIdx
                ? "w-2 h-2 bg-accent shadow-[0_0_6px_var(--color-accent-glow)]"
                : "w-1.5 h-1.5 bg-text-4 hover:bg-text-3"
            }`}
            title={m.content.slice(0, 80)}
          />
        ))}
      </div>

      {/* Popover on hover */}
      {hovered && (
        <div className="absolute right-5 top-1/2 -translate-y-1/2 w-52 rounded border border-line bg-panel-2 shadow-[0_12px_32px_rgba(0,0,0,0.5)] overflow-hidden animate-fade-in py-1">
          <div className="px-2.5 py-1.5 label-eyebrow text-text-4 border-b border-line-soft">
            {userMessages.length} questions
          </div>
          <div className="max-h-60 overflow-y-auto py-0.5">
            {userMessages.map((m, i) => (
              <button
                key={m.id}
                onClick={() => { jumpTo(i); setHovered(false); }}
                className={`w-full text-left px-2.5 py-1.5 text-[11px] leading-snug transition-colors flex items-start gap-2 ${
                  i === activeIdx
                    ? "text-accent bg-accent-soft"
                    : "text-text-2 hover:text-text hover:bg-hover"
                }`}
              >
                <span className="shrink-0 text-[10px] text-text-4 tabular w-4 text-right mt-px">{i + 1}</span>
                <span className="line-clamp-2 break-words">{m.content}</span>
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
