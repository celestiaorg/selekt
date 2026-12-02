import { useState, useRef, useEffect, useCallback, useMemo } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  Copy,
  Sparkle,
  CircleNotch,
  Plus,
  ClockCounterClockwise,
  Trash,
  PaperPlaneRight,
  X,
  Database,
  CaretDown,
  CaretRight,
  Play,
  ArrowsOut,
  Paperclip,
  FileText,
  FloppyDisk,
  Notebook,
  GitFork,
} from "@phosphor-icons/react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { Block } from "./ReportView";
import { openReportTab, useStore, type Chat } from "@/lib/store";
import {
  aiAssistStream,
  executeQuery,
  aiTabName,
  aiChatTitle,
  chatUpdateSessionTitle,
  readAttachment,
  type AiStreamEvent,
  type AttachmentFile,
  chatListSessions,
  chatCreateSession,
  chatGetMessages,
  chatArchiveSession,
  chatSetSessionModel,
  chatDeleteSession,
  chatForkSession,
} from "@/lib/commands";
import type { AiMessage, ChatSession, LlmContentBlock, LlmMessageWithContents } from "@/lib/types";
import { AiIcon } from "@/lib/icons";
import { highlightSql } from "@/lib/sql-highlight";
import { toast } from "sonner";
import { aiConfigured, modelRefKey, parseModelRef, type ModelRef } from "@/lib/ai-providers";
import { ModelPicker } from "@/components/ModelPicker";
import { ScrambleTitle } from "@/components/TabBar";
import { uuidv7 } from "@/lib/uuid";

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/**
 * Build the model-facing context block for attached files. The full file
 * contents are sent to the model even though the chat bubble only shows chips.
 */
function buildAttachmentContext(attachments: AttachmentFile[]): string {
  if (attachments.length === 0) return "";
  return attachments
    .map((a) => {
      const note = a.truncated ? " (truncated)" : "";
      return `\n\n[Attached file: ${a.name} (${formatBytes(a.bytes)})${note}]\n\`\`\`\n${a.content}\n\`\`\``;
    })
    .join("");
}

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

// eslint-disable-next-line react-refresh/only-export-components
export function handleUiAction(action: string, params: Record<string, unknown>) {
  const store = useStore.getState();
  const defaultSchema = store.activeConnection?.db_type === "sqlite" ? "main" : "public";
  const schema = (params.schema as string) || store.selectedSchema || defaultSchema;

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
            if (tabId && sql.trim().length >= 15 && aiConfigured(aiSettings)) {
              aiTabName({
                sql: sql.trim(),
                provider: aiSettings.provider,
                api_key: aiSettings.apiKey || "",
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
      const title = ((params.title as string) || "").toLowerCase();
      if (!title) return;
      const match = store.tabs.find(
        (t) => t.title.toLowerCase().includes(title) || (t.table && t.table.toLowerCase().includes(title)),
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

function dbMsgToAiMsg(row: LlmMessageWithContents): AiMessage {
  const blocks: LlmContentBlock[] = row.contents
    .map((c) => {
      const parsed = JSON.parse(c.content || "{}");
      switch (c.content_type) {
        case "text":
          return { type: "text" as const, text: parsed.text ?? "" };
        case "thinking":
          return { type: "thinking" as const, thinking: parsed.thinking ?? "", signature: parsed.signature };
        case "tool_use":
          return {
            type: "tool_use" as const,
            id: parsed.id ?? "",
            name: parsed.name ?? "",
            input: typeof parsed.input === "string" ? parsed.input : JSON.stringify(parsed.input ?? {}),
          };
        case "tool_result":
          return {
            type: "tool_result" as const,
            toolUseId: parsed.toolUseId ?? "",
            content: parsed.content ?? "",
            isError: parsed.isError,
          };
        default:
          return { type: "text" as const, text: "" };
      }
    })
    .filter((b) => {
      if (b.type === "text") return b.text.length > 0;
      return true;
    });
  return {
    id: row.uid,
    role: row.role as "user" | "assistant",
    blocks,
    modelId: row.model_id || undefined,
    inputTokens: row.input_tokens || undefined,
    outputTokens: row.output_tokens || undefined,
    timestamp: new Date(row.created_at).getTime(),
    durationMs: row.duration_ms ?? undefined,
  };
}

let restoringFor: string | null = null;

function createSession(connId: string): Promise<ChatSession> {
  const { provider, model } = useStore.getState().aiSettings;
  return chatCreateSession(connId, model ? modelRefKey({ provider, model }) : null);
}

/** Opens a new chat holding `chatId`'s history through the end of its `turn`-th prompt. */
async function forkChat(chatId: string, turn: number) {
  try {
    const rows = await chatGetMessages(chatId);
    let end = 0,
      prompts = 0;
    for (const r of rows) {
      if (r.role === "user" && r.contents.some((c) => c.content_type === "text") && ++prompts > turn) break;
      end++;
    }
    const s = await chatForkSession(chatId, rows[end - 1].uid);
    useStore.getState().openChat(s.id, {
      messages: mergeToolResultMessages(rows.slice(0, end).map(dbMsgToAiMsg)),
      model: sessionModel(s),
      title: s.title,
    });
  } catch (e) {
    toast.error(`Couldn't fork chat: ${e}`);
  }
}

function sessionModel(s: ChatSession): ModelRef | null {
  return s.model_id ? parseModelRef(s.model_id) : null;
}

/** First few words of the prompt, until the AI title arrives. */
function promptTitle(prompt: string): string {
  const text = prompt.trim().replace(/\s+/g, " ");
  const short = text.split(" ").slice(0, 8).join(" ").slice(0, 60).trimEnd();
  return short.length < text.length ? `${short}…` : short;
}

function saveChatTitle(id: string, title: string) {
  useStore.getState().patchChat(id, { title });
  chatUpdateSessionTitle(id, title).catch((e) => toast.error(`Couldn't save chat title: ${e}`));
}

export function AiPanel() {
  const connId = useStore((s) => s.activeConnectionId);
  const chats = useStore((s) => s.chats);
  const chatOrder = useStore((s) => s.chatOrder);
  const activeId = useStore((s) => s.chatSessionId);
  const setActive = useStore((s) => s.setChatSessionId);
  const openChat = useStore((s) => s.openChat);
  const closeChat = useStore((s) => s.closeChat);
  const setAiPanelOpen = useStore((s) => s.setAiPanelOpen);
  const [renaming, setRenaming] = useState<string | null>(null);

  const newChat = useCallback(async () => {
    if (!connId) return;
    try {
      const s = await createSession(connId);
      openChat(s.id, { model: sessionModel(s) });
    } catch (e) {
      toast.error(`Couldn't start a chat: ${e}`);
    }
  }, [connId, openChat]);

  // Restore open (unarchived) chats once per connection; the store keeps them
  // across panel toggles so in-flight streams aren't clobbered.
  useEffect(() => {
    if (!connId || restoringFor === connId || useStore.getState().chatOrder.length > 0) return;
    restoringFor = connId;
    (async () => {
      try {
        const open = (await chatListSessions(connId)).filter((s) => !s.is_archived);
        if (open.length === 0) open.push(await createSession(connId));
        const loaded = await Promise.all(
          open.map(async (s) =>
            s.message_count > 0 ? mergeToolResultMessages((await chatGetMessages(s.id)).map(dbMsgToAiMsg)) : [],
          ),
        );
        const st = useStore.getState();
        if (st.activeConnectionId !== connId || st.chatOrder.length > 0) return;
        const byCreated = open
          .map((s, i) => ({ s, messages: loaded[i] }))
          .sort((a, b) => a.s.created_at.localeCompare(b.s.created_at));
        for (const { s, messages } of byCreated) openChat(s.id, { messages, model: sessionModel(s), title: s.title });
        setActive(open[0].id);
      } catch (e) {
        console.warn("[Selekt] Failed to load chat sessions:", e);
      }
    })().finally(() => {
      restoringFor = null;
    });
  }, [connId, openChat, setActive]);

  async function handleClose(id: string) {
    const empty = useStore.getState().chats[id]?.messages.length === 0;
    (empty ? chatDeleteSession(id) : chatArchiveSession(id)).catch(() => {});
    closeChat(id);
    if (useStore.getState().chatOrder.length === 0) await newChat();
  }

  return (
    <div className="h-full flex flex-col bg-panel border-l border-line">
      <div className="shrink-0 flex items-stretch h-10 pl-2 pr-3 pt-2 gap-1 bg-inset shadow-[inset_0_-1px_0_var(--color-line-soft)]">
        <div className="flex-1 min-w-0 flex items-stretch gap-1 overflow-x-auto scrollbar-none">
          {chatOrder.map((id) => {
            const chat = chats[id];
            const active = id === activeId;
            const title = chat.title || "New chat";
            return (
              <div
                key={id}
                ref={active ? (el) => el?.scrollIntoView({ block: "nearest", inline: "nearest" }) : undefined}
                className={`group flex items-center gap-2 pl-3 pr-1.5 shrink-0 rounded-t-lg transition-colors cursor-pointer ${
                  active ? "tab-active bg-panel text-text" : "text-text-4 hover:text-text-2 hover:bg-panel/40"
                }`}
                onClick={() => setActive(id)}
                onAuxClick={(e) => {
                  if (e.button === 1) handleClose(id);
                }}
                title={title}
              >
                {chat.busy ? (
                  <CircleNotch size={12} className="animate-spin text-accent shrink-0" />
                ) : (
                  <AiIcon
                    size={12}
                    weight={active ? "fill" : "regular"}
                    className={`shrink-0 ${active ? "text-accent" : ""}`}
                  />
                )}
                {renaming === id ? (
                  <input
                    autoFocus
                    defaultValue={chat.title ?? ""}
                    aria-label="Chat title"
                    onFocus={(e) => e.currentTarget.select()}
                    onClick={(e) => e.stopPropagation()}
                    onKeyDown={(e) => {
                      if (e.key === "Escape") e.currentTarget.value = chat.title ?? "";
                      if (e.key === "Enter" || e.key === "Escape") e.currentTarget.blur();
                    }}
                    onBlur={(e) => {
                      const t = e.currentTarget.value.trim();
                      if (t && t !== chat.title) saveChatTitle(id, t);
                      setRenaming(null);
                    }}
                    className="text-body w-[140px] font-medium bg-transparent outline-none border-b border-accent"
                  />
                ) : (
                  <span className="text-body max-w-[140px] truncate font-medium" onDoubleClick={() => setRenaming(id)}>
                    <ScrambleTitle title={title} />
                  </span>
                )}
                <button
                  type="button"
                  aria-label={`Close ${title}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    handleClose(id);
                  }}
                  className={`ml-0.5 p-1 rounded text-text-3 hover:text-text hover:bg-active transition-all ${
                    active ? "" : "opacity-0 group-hover:opacity-100"
                  }`}
                >
                  <X size={10} weight="bold" />
                </button>
              </div>
            );
          })}
          <button
            type="button"
            onClick={newChat}
            className="self-center ml-1 p-1.5 rounded text-text-4 hover:text-accent hover:bg-panel/50 transition-colors"
            title="New chat"
          >
            <Plus size={12} weight="bold" />
          </button>
        </div>
        {connId && <ChatHistoryMenu connId={connId} />}
        <button
          onClick={() => setAiPanelOpen(false)}
          className="self-center shrink-0 ml-1.5 text-text-4 hover:text-text transition-colors"
          title="Close AI panel"
        >
          <X size={12} />
        </button>
      </div>
      {activeId && chats[activeId] && <ChatView key={activeId} chatId={activeId} />}
    </div>
  );
}

function ChatHistoryMenu({ connId }: { connId: string }) {
  const openChat = useStore((s) => s.openChat);
  const [sessions, setSessions] = useState<ChatSession[] | null>(null);

  async function toggle() {
    if (sessions) return setSessions(null);
    try {
      setSessions((await chatListSessions(connId)).filter((s) => s.is_archived && s.message_count > 0));
    } catch (e) {
      toast.error(`Couldn't load chat history: ${e}`);
    }
  }

  async function reopen(s: ChatSession) {
    setSessions(null);
    try {
      const messages = mergeToolResultMessages((await chatGetMessages(s.id)).map(dbMsgToAiMsg));
      await chatArchiveSession(s.id, false);
      openChat(s.id, { messages, model: sessionModel(s), title: s.title });
    } catch (e) {
      toast.error(`Couldn't reopen chat: ${e}`);
    }
  }

  async function remove(s: ChatSession) {
    if (!window.confirm(`Delete "${s.title || "Untitled chat"}"? This can't be undone.`)) return;
    try {
      await chatDeleteSession(s.id);
      setSessions((prev) => prev?.filter((x) => x.id !== s.id) ?? null);
    } catch (e) {
      toast.error(`Delete failed: ${e}`);
    }
  }

  return (
    <div className="relative self-center shrink-0 ml-1">
      <button
        type="button"
        onClick={toggle}
        className={`p-1.5 rounded transition-colors ${sessions ? "text-accent bg-panel/50" : "text-text-4 hover:text-accent hover:bg-panel/50"}`}
        title="Chat history"
      >
        <ClockCounterClockwise size={12} weight="bold" />
      </button>
      {sessions && (
        <>
          <div className="fixed inset-0 z-40" onClick={() => setSessions(null)} />
          <div className="absolute right-0 top-full mt-1 z-50 w-72 rounded border border-line bg-panel-2 shadow-[0_12px_32px_rgba(0,0,0,0.5)] overflow-hidden animate-fade-in">
            <div className="px-2.5 py-1.5 label-eyebrow text-text-4 border-b border-line-soft">Closed chats</div>
            <div className="max-h-80 overflow-y-auto py-0.5">
              {sessions.length === 0 ? (
                <p className="px-2.5 py-3 text-small text-text-4 text-center">No closed chats yet</p>
              ) : (
                sessions.map((s) => (
                  <div
                    key={s.id}
                    onClick={() => reopen(s)}
                    className="group/row flex items-start gap-2 px-2.5 py-1.5 cursor-pointer text-text-2 hover:text-text hover:bg-hover transition-colors"
                  >
                    <div className="flex-1 min-w-0">
                      <div className="text-small leading-snug line-clamp-2 break-words">
                        {s.title || "Untitled chat"}
                      </div>
                      <div className="text-tiny text-text-4 mt-0.5">
                        {new Date(s.updated_at).toLocaleString(undefined, {
                          month: "short",
                          day: "numeric",
                          hour: "numeric",
                          minute: "2-digit",
                        })}
                        {" · "}
                        {s.message_count} messages
                      </div>
                    </div>
                    <button
                      type="button"
                      aria-label="Delete chat"
                      onClick={(e) => {
                        e.stopPropagation();
                        remove(s);
                      }}
                      className="shrink-0 p-1 rounded text-text-4 hover:text-bad hover:bg-active opacity-0 group-hover/row:opacity-100 transition-all"
                    >
                      <Trash size={11} />
                    </button>
                  </div>
                ))
              )}
            </div>
          </div>
        </>
      )}
    </div>
  );
}

const NO_CHAT: Chat = { messages: [], busy: false, model: null, draft: "", title: null };

function ChatView({ chatId }: { chatId: string }) {
  const chat = useStore((s) => s.chats[chatId]) ?? NO_CHAT;
  const messages = chat.messages;
  const busy = chat.busy;
  const chatModel = chat.model;
  const addAiMessage = useStore((s) => s.addAiMessage);
  const updateAiMessage = useStore((s) => s.updateAiMessage);
  const patchChat = useStore((s) => s.patchChat);
  const addMsg = useCallback((m: AiMessage) => addAiMessage(chatId, m), [addAiMessage, chatId]);
  const updateMsg = useCallback(
    (id: string, p: Partial<AiMessage>) => updateAiMessage(chatId, id, p),
    [updateAiMessage, chatId],
  );
  const setBusy = useCallback((b: boolean) => patchChat(chatId, { busy: b }), [patchChat, chatId]);
  const setChatModel = useCallback(
    (model: ModelRef) => {
      patchChat(chatId, { model });
      chatSetSessionModel(chatId, modelRefKey(model)).catch((e) => toast.error(`Couldn't save chat model: ${e}`));
    },
    [patchChat, chatId],
  );
  const defaultSettings = useStore((s) => s.aiSettings);
  const settings = useMemo(
    () => (chatModel ? { ...defaultSettings, ...chatModel } : defaultSettings),
    [chatModel, defaultSettings],
  );
  const connId = useStore((s) => s.activeConnectionId);
  const conn = useStore((s) => s.activeConnection);
  const ctx = useStore((s) => s.schemaContext);
  const queryText = useStore((s) => s.queryText);
  const setQueryText = useStore((s) => s.setQueryText);
  const queryErr = useStore((s) => s.queryError);
  const queryResult = useStore((s) => s.queryResult);
  const setSettingsOpen = useStore((s) => s.setSettingsOpen);
  const gridSelection = useStore((s) => s.gridSelection);
  const selectedSchema = useStore((s) => s.selectedSchema);
  const activeTab = useStore((s) => {
    const tab = s.tabs.find((t) => t.id === s.activeTabId);
    return tab ?? null;
  });

  const input = chat.draft;
  const setInput = useCallback((draft: string) => patchChat(chatId, { draft }), [patchChat, chatId]);
  const scrollRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const [activeUserIdx, setActiveUserIdx] = useState(-1);
  const pinnedRef = useRef(true);
  const [showJumpBtn, setShowJumpBtn] = useState(false);
  const [attachments, setAttachments] = useState<AttachmentFile[]>([]);
  const attachmentsRef = useRef<AttachmentFile[]>([]);
  attachmentsRef.current = attachments;
  const [dragActive, setDragActive] = useState(false);
  const userMessages = messages.filter((m) => m.role === "user");

  const addAttachments = useCallback(async (paths: string[]) => {
    for (const path of paths) {
      if (attachmentsRef.current.some((a) => a.path === path)) continue;
      try {
        const file = await readAttachment(path);
        setAttachments((prev) => (prev.some((a) => a.path === file.path) ? prev : [...prev, file]));
        if (file.truncated) {
          toast(`${file.name} was truncated to fit the context window`);
        }
      } catch (e) {
        const name = path.split(/[\\/]/).pop() || path;
        toast.error(`${name}: ${e}`);
      }
    }
  }, []);

  const removeAttachment = useCallback((path: string) => {
    setAttachments((prev) => prev.filter((a) => a.path !== path));
  }, []);

  const handleBrowseFiles = useCallback(async () => {
    const selected = await open({ multiple: true, title: "Attach files" });
    if (!selected) return;
    const paths = Array.isArray(selected) ? selected : [selected];
    addAttachments(paths.filter((p): p is string => typeof p === "string"));
  }, [addAttachments]);

  // Native (Tauri) file drag-and-drop. The OS drop is captured by the webview,
  // so we listen to Tauri's drag-drop events and only react when the cursor is
  // over this panel's bounds.
  useEffect(() => {
    const isInsidePanel = (pos?: { x: number; y: number }) => {
      const el = rootRef.current;
      if (!el || !pos) return false;
      const r = el.getBoundingClientRect();
      const dpr = window.devicePixelRatio || 1;
      const x = pos.x / dpr;
      const y = pos.y / dpr;
      return x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
    };

    let unlisten: (() => void) | undefined;
    let cancelled = false;
    (async () => {
      const un = await getCurrentWebview().onDragDropEvent((event) => {
        const payload = event.payload;
        if (payload.type === "enter" || payload.type === "over") {
          setDragActive(isInsidePanel(payload.position));
        } else if (payload.type === "leave") {
          setDragActive(false);
        } else if (payload.type === "drop") {
          const inside = isInsidePanel(payload.position);
          setDragActive(false);
          if (inside && payload.paths.length > 0) {
            addAttachments(payload.paths);
          }
        }
      });
      if (cancelled) un();
      else unlisten = un;
    })();
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [addAttachments]);

  useEffect(() => {
    inputRef.current?.focus();
    scrollRef.current?.scrollTo({ top: 9e9 });
  }, []);

  // Track whether user has scrolled away from bottom
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    function handleScroll() {
      if (!el) return;
      const atBottom = el.scrollTop + el.clientHeight >= el.scrollHeight - 30;
      pinnedRef.current = atBottom;
      setShowJumpBtn(!atBottom && el.scrollHeight > el.clientHeight);
    }
    el.addEventListener("scroll", handleScroll, { passive: true });
    return () => el.removeEventListener("scroll", handleScroll);
  }, []);

  // Minimap: track which user message is in view
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    function onScroll() {
      if (!el) return;
      const userDivs = el.querySelectorAll("[data-user-msg]");
      if (userDivs.length === 0) return;
      const containerRect = el.getBoundingClientRect();
      let bestIdx = 0;
      for (let i = 0; i < userDivs.length; i++) {
        const rect = userDivs[i].getBoundingClientRect();
        if (rect.top <= containerRect.top + 40) bestIdx = i;
      }
      if (el.scrollTop + el.clientHeight >= el.scrollHeight - 10) {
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
    pinnedRef.current = true;
    setShowJumpBtn(false);
    scrollRef.current?.scrollTo({ top: 9e9, behavior: "smooth" });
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
      const attached = attachmentsRef.current;
      if ((!prompt.trim() && attached.length === 0) || busy) return;
      if (!prompt.trim()) {
        prompt = attached.length === 1 ? `Take a look at ${attached[0].name}.` : "Take a look at the attached files.";
      }
      if (!aiConfigured(settings)) {
        toast.error("Set your AI provider in Settings first");
        setSettingsOpen(true);
        return;
      }

      const sessionId = chatId;

      const userMsg: AiMessage = {
        id: uuidv7(),
        role: "user",
        blocks: [{ type: "text", text: prompt }],
        attachments:
          attached.length > 0
            ? attached.map((a) => ({ name: a.name, bytes: a.bytes, truncated: a.truncated }))
            : undefined,
        timestamp: Date.now(),
      };
      addMsg(userMsg);
      const initialTitle = useStore.getState().chats[chatId]?.title ? null : promptTitle(prompt);
      if (initialTitle) {
        saveChatTitle(chatId, initialTitle);
        aiChatTitle({
          message: prompt,
          provider: settings.provider,
          api_key: settings.apiKey || "",
          model: settings.model || undefined,
          base_url: settings.baseUrl || undefined,
        })
          .then((t) => {
            // Skip if the user renamed the chat while the title was generating.
            if (t && useStore.getState().chats[chatId]?.title === initialTitle) saveChatTitle(chatId, t);
          })
          .catch((e) => console.warn("[Selekt AI] Chat title failed:", e));
      }
      setInput("");
      setAttachments([]);
      setBusy(true);
      setTimeout(scrollToLatestUserMsg, 0);

      const assistantId = uuidv7();
      const assistantMsg: AiMessage = { id: assistantId, role: "assistant", blocks: [], timestamp: Date.now() };
      addMsg(assistantMsg);

      const resultPreview = buildResultPreview();
      const selectionContext = buildSelectionContext();
      const structureCtx = useStore.getState().structureViewContext;

      let blocks: import("@/lib/types").LlmContentBlock[] = [];
      let toolCalls: { name: string; input: string }[] = [];
      let toolResults: { name: string; summary: string }[] = [];

      try {
        let enrichedPrompt = prompt;
        if (selectionContext) {
          enrichedPrompt += `\n\n[Currently selected cell: column "${selectionContext.column}", value: ${selectionContext.value === null ? "NULL" : `"${selectionContext.value}"`}. Full row: ${JSON.stringify(selectionContext.row)}]`;
        }
        if (structureCtx) {
          enrichedPrompt += `\n\n[Current view:\n${structureCtx}]`;
        }
        enrichedPrompt += buildAttachmentContext(attached);
        await aiAssistStream(
          {
            prompt: enrichedPrompt,
            schema_context: ctx,
            current_query: queryText || undefined,
            error_message: queryErr || undefined,
            query_result_preview: resultPreview || undefined,
            active_view:
              activeTab?.type === "object_detail" ? `${activeTab.objectKind}_detail` : (activeTab?.type ?? undefined),
            active_table:
              activeTab?.type === "object_detail"
                ? `${activeTab.objectKind}: ${activeTab.schema ?? ""}.${activeTab.objectName ?? ""}`
                : activeTab?.table
                  ? `${activeTab.schema ?? ""}.${activeTab.table}`
                  : undefined,
            active_schema: selectedSchema || undefined,
            session_id: sessionId || undefined,
            connection_id: connId || undefined,
            provider: settings.provider,
            api_key: settings.apiKey || "",
            model: settings.model || undefined,
            base_url: settings.baseUrl || undefined,
            db_type: conn?.db_type || "postgres",
          },
          (event: AiStreamEvent) => {
            const scroll = () => {
              if (pinnedRef.current) scrollRef.current?.scrollTo({ top: 9e9 });
            };
            if (event.event === "Delta") {
              const last = blocks[blocks.length - 1];
              if (last && last.type === "text") {
                last.text += event.data.content;
              } else {
                blocks.push({ type: "text", text: event.data.content });
              }
              updateMsg(assistantId, { blocks: [...blocks], thinking: false });
              scroll();
            } else if (event.event === "Done") {
              updateMsg(assistantId, { blocks: [...blocks], thinking: false });
            } else if (event.event === "Error") {
              blocks = [{ type: "text", text: `Error: ${event.data.message}` }];
              updateMsg(assistantId, { blocks: [...blocks], thinking: false });
            } else if (event.event === "ToolCall") {
              toolCalls.push({ name: event.data.name, input: event.data.input });
              blocks.push({
                type: "tool_use",
                id: `tc-${toolCalls.length}`,
                name: event.data.name,
                input: event.data.input,
              });
              updateMsg(assistantId, { blocks: [...blocks] });
              scroll();
            } else if (event.event === "ToolResult") {
              const lastTc = toolCalls[toolCalls.length - 1];
              toolResults.push({ name: event.data.name, summary: event.data.summary });
              blocks.push({
                type: "tool_result",
                toolUseId: `tc-${toolCalls.length}`,
                content: event.data.summary,
                isError: false,
              });
              updateMsg(assistantId, { blocks: [...blocks] });
              scroll();
            } else if (event.event === "UiAction") {
              const actionParams = JSON.parse(event.data.params);
              if (event.data.action === "show_widget") {
                const current = useStore.getState().chats[chatId]?.messages.find((m) => m.id === assistantId);
                const widgets = [...(current?.widgets ?? []), actionParams as import("@/lib/types").ReportBlock];
                updateMsg(assistantId, { widgets });
                scroll();
              } else if (event.data.action === "show_report") {
                const report = actionParams as { id: string; title: string };
                const current = useStore.getState().chats[chatId]?.messages.find((m) => m.id === assistantId);
                const reports = [...(current?.reports ?? []).filter((r) => r.id !== report.id), report];
                updateMsg(assistantId, { reports });
                openReportTab(report.id, report.title);
                scroll();
              } else {
                handleUiAction(event.data.action, actionParams);
              }
            } else if (event.event === "Thinking") {
              updateMsg(assistantId, { thinking: true });
              scroll();
            } else if (event.event === "ToolLimitReached") {
              blocks.push({
                type: "text",
                text:
                  "\n\n---\n\nReached the tool-use limit after " +
                  event.data.rounds +
                  " rounds. Click **Continue** to keep going.",
              });
              updateMsg(assistantId, { blocks: [...blocks], thinking: false, toolLimitHit: true });
              scroll();
            }
          },
        );
      } catch (e) {
        console.error("[Selekt AI] Stream error:", e);
        if (blocks.length === 0) {
          blocks = [{ type: "text", text: `Error: ${e}` }];
        }
        updateMsg(assistantId, { blocks: [...blocks], thinking: false });
      } finally {
        updateMsg(assistantId, { durationMs: Date.now() - assistantMsg.timestamp });
        setBusy(false);
        if (pinnedRef.current) setTimeout(scrollToBottom, 50);
      }
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [
      busy,
      settings,
      ctx,
      queryText,
      queryErr,
      queryResult,
      messages,
      activeTab,
      addMsg,
      updateMsg,
      setBusy,
      setSettingsOpen,
      scrollToBottom,
      chatId,
    ],
  );

  const pendingPrompt = useStore((s) => s.aiPendingPrompt);
  useEffect(() => {
    if (!pendingPrompt || busy) return;
    useStore.setState({ aiPendingPrompt: null });
    // eslint-disable-next-line react-hooks/set-state-in-effect
    askAI(pendingPrompt);
  }, [pendingPrompt, busy, askAI]);

  function buildSelectionContext() {
    const sel = useStore.getState().gridSelection;
    const tab = useStore.getState().tabs.find((t) => t.id === useStore.getState().activeTabId);
    if (!sel || tab?.type !== "content") return null;
    return sel;
  }

  function buildResultPreview(): string | undefined {
    if (!queryResult || queryResult.columns.length === 0) return undefined;
    const cols = queryResult.columns.map((c) => c.name).join(" | ");
    const rows = queryResult.rows
      .slice(0, 10)
      .map((r) => r.map((v) => v ?? "NULL").join(" | "))
      .join("\n");
    return `${cols}\n${rows}${queryResult.row_count > 10 ? `\n... (${queryResult.row_count} total rows)` : ""}`;
  }

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      askAI(input.trim());
    }
  };

  const contextActions = getContextActions(activeTab?.type ?? null, !!queryErr, !!queryResult);

  return (
    <div ref={rootRef} className="relative flex-1 min-h-0 flex flex-col">
      {/* Drag-and-drop overlay */}
      {dragActive && (
        <div className="absolute inset-0 z-50 flex items-center justify-center bg-accent-soft/80 backdrop-blur-[2px] pointer-events-none">
          <div className="flex flex-col items-center gap-2 px-6 py-5 rounded-lg border-2 border-dashed border-accent">
            <Paperclip size={22} weight="bold" className="text-accent" />
            <p className="text-body font-semibold text-accent tracking-wide">Drop files to attach</p>
          </div>
        </div>
      )}
      {/* Context actions */}
      {contextActions.length > 0 && messages.length === 0 && (
        <div className="shrink-0 px-3 py-2.5 border-b border-line-soft space-y-1">
          {contextActions.map((action) => (
            <button
              key={action.label}
              onClick={() => askAI(action.prompt)}
              className="w-full flex items-center gap-2.5 px-2.5 h-7 rounded text-left text-body text-text-3 hover:text-text hover:bg-hover transition-colors"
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
              <p className="text-small text-center leading-relaxed">
                Ask about your database, write queries, debug errors.
              </p>
            </div>
          ) : (
            <div className="px-4 py-4 space-y-4">
              {/* One wrapper per turn so each sticky user message unsticks when its turn scrolls past */}
              {messages
                .reduce<{ m: (typeof messages)[number]; i: number }[][]>((turns, m, i) => {
                  if (m.role === "user" || turns.length === 0) turns.push([]);
                  turns[turns.length - 1].push({ m, i });
                  return turns;
                }, [])
                .map((turn) => (
                  <div key={turn[0].m.id} className="space-y-4">
                    {turn.map(({ m, i }) => {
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
                          onContinue={
                            m.toolLimitHit && !busy ? () => askAI("Continue from where you left off.") : undefined
                          }
                          onFork={
                            busy
                              ? undefined
                              : () => forkChat(chatId, messages.slice(0, i).filter((p) => p.role === "user").length)
                          }
                        />
                      );
                    })}
                  </div>
                ))}
              {busy &&
                messages[messages.length - 1]?.blocks.length === 0 &&
                !messages[messages.length - 1]?.thinking && (
                  <div className="flex items-center gap-2 text-text-3 text-body pl-4">
                    <CircleNotch size={12} className="animate-spin text-accent" />
                    <span>thinking</span>
                  </div>
                )}
            </div>
          )}
        </div>

        {userMessages.length > 1 && (
          <ChatMinimap userMessages={userMessages} activeIdx={activeUserIdx} scrollRef={scrollRef} />
        )}

        {showJumpBtn && messages.length > 0 && (
          <button
            onClick={scrollToBottom}
            className="absolute bottom-3 left-4 z-30 flex items-center gap-1.5 h-7 px-3.5 rounded bg-accent text-bg text-tiny font-bold tracking-wider shadow-[0_4px_16px_rgba(0,0,0,0.4)] hover:bg-accent-bright transition-colors"
          >
            <CaretDown size={10} weight="bold" />
            LATEST
          </button>
        )}
      </div>

      {/* Input */}
      <div className="shrink-0 border-t border-line-soft bg-inset">
        {attachments.length > 0 && (
          <div className="flex flex-wrap gap-1.5 px-3 pt-2.5">
            {attachments.map((a) => (
              <div
                key={a.path}
                className="group/att flex items-center gap-1.5 h-6 pl-2 pr-1 rounded border border-line-soft bg-panel text-small text-text-2 max-w-[200px]"
                title={`${a.name} · ${formatBytes(a.bytes)}${a.truncated ? " (truncated)" : ""}`}
              >
                <FileText size={11} weight="duotone" className="text-accent shrink-0" />
                <span className="truncate">{a.name}</span>
                <span className="text-text-4 shrink-0">{formatBytes(a.bytes)}</span>
                <button
                  onClick={() => removeAttachment(a.path)}
                  className="shrink-0 p-0.5 rounded text-text-4 hover:text-text hover:bg-hover transition-colors"
                  title="Remove"
                >
                  <X size={10} weight="bold" />
                </button>
              </div>
            ))}
          </div>
        )}
        <div className="flex items-end gap-2 px-3 py-2.5">
          <button
            onClick={handleBrowseFiles}
            className="shrink-0 p-1.5 rounded text-text-4 hover:text-accent hover:bg-accent-soft transition-colors"
            title="Attach files"
          >
            <Paperclip size={14} />
          </button>
          {/* Invisible mirror sets the row height so the textarea grows with its text */}
          <div className="flex-1 min-w-0 grid">
            <div
              aria-hidden
              className="invisible [grid-area:1/1] max-h-[120px] overflow-hidden py-[3px] whitespace-pre-wrap break-words text-body-lg leading-[20px]"
            >
              {input + " "}
            </div>
            <textarea
              ref={inputRef}
              value={input}
              onChange={(e) => setInput(e.target.value)}
              onKeyDown={onKeyDown}
              placeholder="Ask anything, or drop files..."
              rows={1}
              className="[grid-area:1/1] max-h-[120px] py-[3px] resize-none bg-transparent border-0 outline-none text-body-lg leading-[20px] text-text placeholder:text-text-4 caret-accent"
              spellCheck={false}
            />
          </div>
          <button
            onClick={() => askAI(input.trim())}
            disabled={busy || (!input.trim() && attachments.length === 0)}
            className="shrink-0 p-1.5 rounded text-accent hover:bg-accent-soft disabled:opacity-25 disabled:hover:bg-transparent transition-colors"
          >
            {busy ? <CircleNotch size={14} className="animate-spin" /> : <PaperPlaneRight size={14} weight="fill" />}
          </button>
        </div>
        <div className="flex items-center justify-between px-3 pb-2 text-text-4 text-tiny tracking-wider">
          <ModelPicker
            value={{ provider: settings.provider, model: settings.model }}
            onChange={setChatModel}
            placement="up"
            className="min-w-0 -ml-1.5"
          />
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
    actions.push({
      label: "Suggest indexes",
      prompt: "Suggest indexes for the table I'm viewing based on its structure",
    });
    actions.push({
      label: "Review this schema",
      prompt: "Review the schema design of this table and suggest improvements",
    });
  }

  return actions;
}

function formatDuration(ms: number): string {
  const s = Math.max(1, Math.round(ms / 1000));
  return s < 60 ? `${s}s` : `${Math.floor(s / 60)}m ${s % 60}s`;
}

const DESTRUCTIVE_RE = /^\s*(DROP|TRUNCATE|DELETE\s+FROM|ALTER\s+TABLE\s+\S+\s+DROP)\b/i;

function ConversationEntry({
  message,
  isFirstInTurn,
  streaming,
  onInsert,
  onCopy,
  onRun,
  onContinue,
  onFork,
}: {
  message: import("@/lib/types").AiMessage;
  isFirstInTurn?: boolean;
  streaming?: boolean;
  onInsert: (sql: string) => void;
  onCopy: (sql: string) => void;
  onRun: (sql: string) => void;
  onContinue?: () => void;
  onFork?: () => void;
}) {
  const { role, blocks, thinking, widgets, reports } = message;

  if (role === "user") {
    const userText = blocks
      .filter((b): b is import("@/lib/types").LlmContentBlock & { type: "text" } => b.type === "text")
      .map((b) => b.text)
      .join("\n");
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
          <div className="text-body text-accent flex gap-2.5 leading-relaxed selectable">
            <span className="text-accent/60 shrink-0 mt-px">›</span>
            <span className="break-words">{userText}</span>
          </div>
          {message.attachments && message.attachments.length > 0 && (
            <div className="flex flex-wrap gap-1.5 mt-1.5 pl-[18px]">
              {message.attachments.map((a, ai) => (
                <div
                  key={ai}
                  className="flex items-center gap-1.5 h-5.5 px-2 rounded border border-line-soft bg-inset text-tiny text-text-3 max-w-[180px]"
                  title={`${a.name}${a.truncated ? " (truncated)" : ""}`}
                >
                  <FileText size={10} weight="duotone" className="text-accent/70 shrink-0" />
                  <span className="truncate">{a.name}</span>
                </div>
              ))}
            </div>
          )}
        </div>
      </>
    );
  }

  // Build a lookup of tool_result blocks by their toolUseId for association with tool_use blocks
  const toolResultMap = new Map<string, { content: string; isError?: boolean }>();
  for (const b of blocks) {
    if (b.type === "tool_result") {
      toolResultMap.set(b.toolUseId, { content: b.content, isError: b.isError });
    }
  }

  return (
    <div className="space-y-2.5">
      {blocks.map((block, bi) => {
        if (block.type === "text") {
          const isLastText = streaming && bi === blocks.length - 1;
          return (
            <div key={bi} className="font-sans text-body text-text-2 leading-[1.65] break-words">
              {isLastText ? <StreamingText text={block.text} /> : <Fmt content={block.text} />}
            </div>
          );
        }
        if (block.type === "tool_use") {
          const result = toolResultMap.get(block.id);
          return (
            <ToolCallBlock
              key={bi}
              name={block.name}
              input={block.input}
              result={result ? { name: block.name, summary: result.content } : undefined}
            />
          );
        }
        // tool_result and thinking blocks: tool_result is displayed via tool_use, thinking is hidden
        return null;
      })}
      {thinking && (
        <div className="flex items-center gap-2 text-small text-text-4 py-1">
          <CircleNotch size={11} className="animate-spin text-accent/60" />
          <span>Analyzing results&#x2026;</span>
        </div>
      )}
      {widgets?.map((w, wi) => (
        <Block
          key={wi}
          block={w}
          action={
            <button
              onClick={() => {
                const store = useStore.getState();
                const id = `widget-${message.id}-${wi}`;
                if (store.tabs.some((t) => t.id === id)) store.setActiveTab(id);
                else store.addTab({ id, type: "chart", title: w.title || "Widget", widget: w });
              }}
              className="flex items-center gap-1 px-2 h-5.5 rounded text-text-3 hover:text-text hover:bg-hover transition-colors text-tiny tracking-wider uppercase"
              title="Open in tab"
            >
              <ArrowsOut size={10} /> Expand
            </button>
          }
        />
      ))}
      {reports?.map((r) => (
        <button
          key={r.id}
          onClick={() => openReportTab(r.id, r.title)}
          className="w-full flex items-center gap-2 px-3 h-9 rounded border border-line bg-inset hover:bg-hover transition-colors text-left"
        >
          <Notebook size={14} weight="duotone" className="text-accent shrink-0" />
          <span className="text-body text-text truncate flex-1">{r.title}</span>
          <span className="text-tiny text-text-4 uppercase tracking-wider">Open report</span>
        </button>
      ))}
      {!streaming && blocks.some((b) => b.type === "text" && b.text.trim()) && (
        <div className="flex items-center gap-1.5 text-tiny text-text-4">
          {message.durationMs != null && <span>completed in {formatDuration(message.durationMs)}</span>}
          <button
            onClick={() => {
              navigator.clipboard.writeText(blocks.flatMap((b) => (b.type === "text" ? [b.text] : [])).join("\n\n"));
              toast.success("Copied");
            }}
            className="p-1 rounded text-text-4 hover:text-text hover:bg-hover transition-colors"
            title="Copy reply as Markdown"
            aria-label="Copy reply as Markdown"
          >
            <Copy size={12} />
          </button>
          {onFork && (
            <button
              onClick={onFork}
              className="p-1 rounded text-text-4 hover:text-text hover:bg-hover transition-colors"
              title="Fork chat from here"
              aria-label="Fork chat from here"
            >
              <GitFork size={12} />
            </button>
          )}
        </div>
      )}
      {onContinue && (
        <button
          onClick={onContinue}
          className="flex items-center gap-2 h-8 px-4 rounded border border-accent/30 bg-accent-soft text-accent text-small font-semibold tracking-wider hover:bg-accent-medium transition-colors"
        >
          <Play size={10} weight="fill" /> Continue
        </button>
      )}
    </div>
  );
}

function formatToolSummary(name: string, input: string): { label: string; detail: string } {
  let parsed: Record<string, unknown> = {};
  try {
    parsed = JSON.parse(input);
  } catch {
    /* raw string is fine */
  }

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
      return {
        label: "Filter table",
        detail: `${[schema, table].filter(Boolean).join(".")}${parsed.filter ? ` — ${truncate(parsed.filter as string, 40)}` : " (cleared)"}`,
      };
    case "sort_table":
      return {
        label: "Sort table",
        detail: `${[schema, table].filter(Boolean).join(".")} by ${parsed.column ?? "?"} ${parsed.direction ?? "ASC"}`,
      };
    case "export_csv":
      return { label: "Export CSV", detail: sql ? truncate(sql.replace(/\s+/g, " ").trim(), 60) : "" };
    case "export_json":
      return { label: "Export JSON", detail: sql ? truncate(sql.replace(/\s+/g, " ").trim(), 60) : "" };
    case "copy_results":
      return { label: "Copy results", detail: "to clipboard" };
    case "create_report":
      return { label: "Create report", detail: (parsed.title as string) || "" };
    case "edit_report": {
      const ops = Array.isArray(parsed.ops) ? parsed.ops.length : 0;
      return { label: "Edit report", detail: `${ops} change${ops === 1 ? "" : "s"}` };
    }
    case "get_report":
      return { label: parsed.report_id ? "Read report" : "List reports", detail: "" };
    case "show_chart":
    case "query_chart":
      return { label: "Show chart", detail: (parsed.title as string) || "" };
    case "show_widget":
      return {
        label: `Show ${String((parsed.type === "chart" && parsed.chart_type) || parsed.type || "widget").replace(/_/g, " ")}`,
        detail: (parsed.title as string) || "",
      };
    default:
      return { label: name.replace(/_/g, " "), detail: truncate(input, 60) };
  }
}

function extractToolSql(input: string): string | null {
  try {
    const parsed = JSON.parse(input);
    if (typeof parsed.sql === "string") return parsed.sql.trim();
  } catch {
    /* not json */
  }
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
        className="w-full flex items-center gap-2 px-2.5 h-7 text-left text-small text-text-3 hover:text-text hover:bg-hover/50 transition-colors"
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
              <pre className="selectable px-2.5 py-2 font-mono text-tiny text-text leading-relaxed whitespace-pre-wrap overflow-x-auto">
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
            <pre className="selectable px-2.5 py-2 font-mono text-tiny text-text-3 leading-relaxed whitespace-pre-wrap">
              {input}
            </pre>
          )}
          {result && (
            <div className="relative group/res">
              <pre className="selectable px-2.5 py-2 font-mono text-tiny text-ok/80 leading-relaxed whitespace-pre-wrap border-t border-line-soft">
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
      speedRef.current = gap > 200 ? Math.ceil(gap / 15) : Math.max(1, Math.ceil(gap / 30));
    }
    prevLenRef.current = text.length;
  }, [text]);

  useEffect(() => {
    function tick() {
      const target = targetRef.current.length;
      if (revealedRef.current < target) {
        revealedRef.current = Math.min(revealedRef.current + speedRef.current, target);
        setRevealed(revealedRef.current);
      }
      rafRef.current = requestAnimationFrame(tick);
    }
    rafRef.current = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(rafRef.current);
  }, []);

  const display = targetRef.current.slice(0, revealed);

  return <Fmt content={display} />;
}

/**
 * Merge tool_result "user" messages back into the preceding assistant message.
 * The DB stores tool results as separate user messages (matching the Anthropic API),
 * but for display we want them associated with the assistant's tool_use blocks.
 */
function mergeToolResultMessages(messages: AiMessage[]): AiMessage[] {
  const result: AiMessage[] = [];
  for (const msg of messages) {
    const isToolResultOnly =
      msg.role === "user" && msg.blocks.length > 0 && msg.blocks.every((b) => b.type === "tool_result");
    if (isToolResultOnly && result.length > 0) {
      const prev = result[result.length - 1];
      if (prev.role === "assistant") {
        prev.blocks = [...prev.blocks, ...msg.blocks];
        continue;
      }
    }
    result.push({ ...msg });
  }
  return result;
}

function getBlockText(msg: AiMessage): string {
  return msg.blocks
    .filter((b): b is { type: "text"; text: string } => b.type === "text")
    .map((b) => b.text)
    .join("\n");
}

function truncate(s: string, max: number): string {
  return s.length > max ? s.slice(0, max) + "..." : s;
}

export function Fmt({ content }: { content: string }) {
  return (
    <div className="ai-prose selectable">
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        components={{
          pre({ children }) {
            return (
              <pre className="my-2 p-2.5 rounded border border-line bg-inset font-mono text-small overflow-x-auto leading-relaxed text-text">
                {children}
              </pre>
            );
          },
          code({ children, className }) {
            const isBlock = className?.startsWith("language-");
            if (isBlock) return <code>{children}</code>;
            return (
              <code className="px-[4px] py-[1px] mx-[1px] rounded bg-accent-soft text-accent font-mono text-small">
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
            title={getBlockText(m).slice(0, 80)}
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
                onClick={() => {
                  jumpTo(i);
                  setHovered(false);
                }}
                className={`w-full text-left px-2.5 py-1.5 text-small leading-snug transition-colors flex items-start gap-2 ${
                  i === activeIdx ? "text-accent bg-accent-soft" : "text-text-2 hover:text-text hover:bg-hover"
                }`}
              >
                <span className="shrink-0 text-tiny text-text-4 tabular w-4 text-right mt-px">{i + 1}</span>
                <span className="line-clamp-2 break-words">{getBlockText(m)}</span>
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
