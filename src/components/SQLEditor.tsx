import { useCallback, useMemo, useEffect, useRef, useState } from "react";
import CodeMirror, { type ReactCodeMirrorRef } from "@uiw/react-codemirror";
import { sql, PostgreSQL } from "@codemirror/lang-sql";
import { keymap, EditorView } from "@codemirror/view";
import { Prec } from "@codemirror/state";
import { acceptCompletion, autocompletion } from "@codemirror/autocomplete";
import { aiExtension, ghostTextExtension } from "@/lib/codemirror-ai";
import { createSqlCompletionSource } from "@/lib/sql-completion";
import {
  Play,
  CircleNotch,
  Rows,
  CheckCircle,
  XCircle,
  Sparkle,
  ClockCounterClockwise,
  X,
  ArrowRight,
  Translate,
  Copy,
  ArrowsOutSimple,
  TreeView,
  DownloadSimple,
  CaretDown,
} from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import { highlightSql } from "@/lib/sql-highlight";
import {
  executeQuery,
  explainQuery,
  aiQuickFix,
  aiTabName,
  aiInlineEdit,
  aiGenerateSql,
  historyRecord,
  aiCompleteSql,
  historyList,
  savedQueryList,
  savedQueryCreate,
  getAppSetting,
  setAppSetting,
} from "@/lib/commands";
import { executeMulti } from "@/lib/commands";
import { countStatements } from "@/lib/sql-statements";
import type { QueryResult } from "@/lib/types";
import { cmTheme } from "@/lib/cm-theme";
import { CellDetail } from "./CellDetail";
import { QueryPlanViewer } from "./QueryPlanViewer";
import { ExportDialog } from "./ExportDialog";
import { ContextMenu, CtxItem } from "./ContextMenu";
import { Panel, Group as PanelGroup, Separator as PanelResizeHandle } from "react-resizable-panels";
import { AiIcon } from "@/lib/icons";
import { toast } from "sonner";
import { aiConfigured } from "@/lib/ai-providers";

const NL_STATUS_POOL = [
  "Checking column types",
  "Sampling rows",
  "Looking at indexes",
  "Inspecting foreign keys",
  "Running EXPLAIN in my head",
  "Picking the right JOIN",
  "Avoiding SELECT *",
  "Choosing the grain",
  "Adding the WHERE clause",
  "Wiring up the CTE",
  "Double-checking NULLs",
];

function pickRandom(pool: string[], exclude?: string) {
  const filtered = exclude ? pool.filter((s) => s !== exclude) : pool;
  return filtered[Math.floor(Math.random() * filtered.length)];
}

function csvEscape(value: string, delim: string): string {
  if (value.includes(delim) || value.includes('"') || value.includes("\n") || value.includes("\r")) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}

function resultToDelimited(result: QueryResult, delim: string): string {
  const lines = [result.columns.map((c) => csvEscape(c.name, delim)).join(delim)];
  for (const row of result.rows) {
    lines.push(row.map((v) => csvEscape(v ?? "", delim)).join(delim));
  }
  return lines.join("\n");
}

function resultToJson(result: QueryResult): string {
  const objs = result.rows.map((row) => {
    const obj: Record<string, string | null> = {};
    result.columns.forEach((c, i) => {
      obj[c.name] = row[i] ?? null;
    });
    return obj;
  });
  return JSON.stringify(objs, null, 2);
}

const normalizeSql = (sql: string) =>
  sql
    .trim()
    .replace(/;+\s*$/, "")
    .replace(/\s+/g, " ")
    .toLowerCase();

async function suggestSavingFrequentQuery(connId: string, database: string, sql: string, title: string | undefined) {
  const norm = normalizeSql(sql);
  const history = await historyList(connId, null, 500, 0);
  if (history.filter((h) => !h.is_error && normalizeSql(h.sql) === norm).length < 5) return;
  const saved = await savedQueryList(connId);
  if (saved.some((q) => normalizeSql(q.sql) === norm)) return;
  const suggested: string[] = JSON.parse((await getAppSetting("save_suggested_queries")) || "[]");
  if (suggested.includes(norm)) return;
  await setAppSetting("save_suggested_queries", JSON.stringify([...suggested, norm].slice(-500)));
  const name = title && title !== "SQL Query" ? title : sql.trim().replace(/\s+/g, " ").slice(0, 40);
  toast("You run this often — save it?", {
    description: name,
    duration: 10000,
    action: {
      label: "Save",
      onClick: () =>
        savedQueryCreate(connId, name, sql.trim(), database || null)
          .then(() => toast.success("Saved query"))
          .catch((e) => toast.error(String(e))),
    },
  });
}

function NlLoadingStatus() {
  const [text, setText] = useState(() => pickRandom(NL_STATUS_POOL));
  useEffect(() => {
    const id = setInterval(() => {
      setText((prev) => pickRandom(NL_STATUS_POOL, prev));
    }, 2400);
    return () => clearInterval(id);
  }, []);

  return (
    <span className="flex items-center gap-2 shrink-0">
      <CircleNotch size={12} className="animate-spin text-accent" />
      <span className="text-small text-accent/70 font-mono tracking-wide animate-fade-in" key={text}>
        {text}
      </span>
    </span>
  );
}

export function SQLEditor() {
  const connId = useStore((s) => s.activeConnectionId);
  const text = useStore((s) => s.queryText);
  const setText = useStore((s) => s.setQueryText);
  const result = useStore((s) => s.queryResult);
  const setResult = useStore((s) => s.setQueryResult);
  const busy = useStore((s) => s.queryLoading);
  const setBusy = useStore((s) => s.setQueryLoading);
  const error = useStore((s) => s.queryError);
  const setError = useStore((s) => s.setQueryError);
  const setAiPanelOpen = useStore((s) => s.setAiPanelOpen);
  const completionSchema = useStore((s) => s.completionSchema);
  const suggestedFix = useStore((s) => s.suggestedFix);
  const setSuggestedFix = useStore((s) => s.setSuggestedFix);
  const settings = useStore((s) => s.aiSettings);
  const schemaContext = useStore((s) => s.schemaContext);
  const activeTabId = useStore((s) => s.activeTabId);
  const updateTab = useStore((s) => s.updateTab);
  const fixAbortRef = useRef<AbortController | null>(null);
  const tabNameCacheRef = useRef<Map<string, string>>(new Map());
  const lastNamedQueryRef = useRef("");
  const [inspecting, setInspecting] = useState<{
    value: string | null;
    column: string;
    typeName: string;
  } | null>(null);
  const [resultCtx, setResultCtx] = useState<{
    x: number;
    y: number;
    ri: number;
    ci: number;
  } | null>(null);
  const [planResult, setPlanResult] = useState<import("@/lib/types").ExplainResult | null>(null);
  const [explaining, setExplaining] = useState(false);
  const cmRef = useRef<ReactCodeMirrorRef>(null);
  const [hasSelection, setHasSelection] = useState(false);
  const [showExport, setShowExport] = useState(false);
  const [copyMenuOpen, setCopyMenuOpen] = useState(false);
  const [lastRunSql, setLastRunSql] = useState("");
  const [resultSets, setResultSets] = useState<QueryResult[]>([]);

  const sqlExt = useMemo(() => sql({ dialect: PostgreSQL }), []);

  const selectionTracker = useMemo(
    () =>
      EditorView.updateListener.of((update) => {
        if (update.selectionSet) {
          const sel = update.state.selection.main;
          setHasSelection(sel.from !== sel.to);
        }
      }),
    [],
  );

  const sqlCompletion = useMemo(
    () =>
      autocompletion({
        override: [createSqlCompletionSource(completionSchema)],
        activateOnTyping: true,
      }),
    [completionSchema],
  );

  const conn = useStore((s) => s.activeConnection);

  function getSelectedText(): string | null {
    const view = cmRef.current?.view;
    if (!view) return null;
    const sel = view.state.selection.main;
    if (sel.from === sel.to) return null;
    return view.state.sliceDoc(sel.from, sel.to).trim() || null;
  }

  const runRef = useRef<(sqlOverride?: string) => Promise<void>>(async () => {});
  const run = useCallback(
    async (sqlOverride?: string) => {
      const sqlToRun = sqlOverride ?? (getSelectedText() || text);
      if (!connId || !sqlToRun.trim()) return;
      setBusy(true);
      setError(null);
      setSuggestedFix(null);
      setInspecting(null);
      fixAbortRef.current?.abort();
      try {
        const sets = countStatements(sqlToRun) > 1 ? await executeMulti(connId, sqlToRun) : null;
        const queryResult = sets?.length
          ? (sets.find((r) => r.columns.length > 0) ?? sets[sets.length - 1])
          : await executeQuery(connId, sqlToRun);
        setResultSets(sets ?? []);
        setResult(queryResult);
        setLastRunSql(sqlToRun);

        historyRecord(
          connId,
          conn?.database ?? "",
          sqlToRun,
          queryResult.execution_time_ms,
          queryResult.row_count,
          false,
        )
          .then(() => {
            const title = useStore.getState().tabs.find((t) => t.id === activeTabId)?.title;
            return suggestSavingFrequentQuery(connId, conn?.database ?? "", sqlToRun, title);
          })
          .catch(() => {});

        const trimmed = sqlToRun.trim();
        if (activeTabId && trimmed.length >= 15 && trimmed !== lastNamedQueryRef.current && aiConfigured(settings)) {
          const hash = trimmed.slice(0, 200);
          const cached = tabNameCacheRef.current.get(hash);
          if (cached) {
            updateTab(activeTabId, { title: cached });
            lastNamedQueryRef.current = trimmed;
          } else {
            const tabId = activeTabId;
            aiTabName({
              sql: trimmed,
              provider: settings.provider,
              api_key: settings.apiKey || "",
              base_url: settings.baseUrl || undefined,
            })
              .then((name) => {
                if (name && name.length > 0 && name.length < 50) {
                  tabNameCacheRef.current.set(hash, name);
                  lastNamedQueryRef.current = trimmed;
                  const currentTabId = useStore.getState().activeTabId;
                  if (currentTabId === tabId) {
                    updateTab(tabId, { title: name });
                  }
                }
              })
              .catch((e) => console.warn("[Selekt] tab-name failed:", e));
          }
        }
      } catch (e) {
        const errStr = String(e);
        setError(errStr);
        setResult(null);

        historyRecord(connId, conn?.database ?? "", sqlToRun, 0, 0, true, errStr).catch(() => {});

        if (aiConfigured(settings)) {
          fixAbortRef.current?.abort();
          const abort = new AbortController();
          fixAbortRef.current = abort;
          aiQuickFix({
            query: sqlToRun,
            error: errStr,
            schema_context: schemaContext,
            provider: settings.provider,
            api_key: settings.apiKey || "",
            base_url: settings.baseUrl || undefined,
            db_type: useStore.getState().activeConnection?.db_type || "postgres",
          })
            .then((fix) => {
              if (abort.signal.aborted) return;
              setSuggestedFix({ original: sqlToRun, fixed: fix.fixed_sql, explanation: fix.explanation });
            })
            .catch((e) => console.warn("[Selekt] auto-fix failed:", e));
        }
      } finally {
        setBusy(false);
      }
    },
    [
      connId,
      conn,
      text,
      setBusy,
      setError,
      setResult,
      setSuggestedFix,
      settings,
      schemaContext,
      activeTabId,
      updateTab,
    ],
  );

  const runExplain = useCallback(
    async (analyze: boolean = true) => {
      if (!connId || !text.trim()) return;
      const selectedSql = getSelectedText();
      const sqlToExplain = selectedSql || text;
      setExplaining(true);
      setPlanResult(null);
      try {
        const plan = await explainQuery(connId, sqlToExplain, analyze);
        setPlanResult(plan);
      } catch (e) {
        toast.error(String(e));
      } finally {
        setExplaining(false);
      }
    },
    [connId, text],
  );

  const copyResults = useCallback((fmt: "csv" | "tsv" | "json") => {
    const r = useStore.getState().queryResult;
    if (!r || r.columns.length === 0) return;
    const text = fmt === "json" ? resultToJson(r) : resultToDelimited(r, fmt === "tsv" ? "\t" : ",");
    navigator.clipboard.writeText(text);
    toast.success(`Copied ${r.row_count} ${r.row_count === 1 ? "row" : "rows"} as ${fmt.toUpperCase()}`);
    setCopyMenuOpen(false);
  }, []);

  useEffect(() => {
    setSuggestedFix(null);
  }, [text, setSuggestedFix]);

  useEffect(() => {
    runRef.current = run;
  }, [run]);

  const km = useMemo(
    () =>
      Prec.highest(
        keymap.of([
          {
            key: "Mod-Enter",
            run: () => {
              runRef.current();
              return true;
            },
          },
        ]),
      ),
    [],
  );

  const tabCompletion = Prec.highest(
    keymap.of([
      {
        key: "Tab",
        run: (view) => {
          if (!acceptCompletion(view)) return false;
          view.dispatch(view.state.replaceSelection(" "));
          return true;
        },
      },
    ]),
  );

  const nlAutoRun = useStore((s) => s.nlAutoRun);

  // ── NL prompt bar state ──
  const [nlOpen, setNlOpen] = useState(false);
  const [nlInput, setNlInput] = useState("");
  const [nlLoading, setNlLoading] = useState(false);
  const [nlExplanation, setNlExplanation] = useState<string | null>(null);
  const nlInputRef = useRef<HTMLInputElement>(null);
  const nlAbortRef = useRef<AbortController | null>(null);

  const openNlBar = useCallback(() => {
    if (!connId) return;
    if (!aiConfigured(settings)) {
      toast.error("Configure an AI provider in Settings first");
      return;
    }
    setNlOpen(true);
    setNlExplanation(null);
    requestAnimationFrame(() => nlInputRef.current?.focus());
  }, [connId, settings]);

  const closeNlBar = useCallback(() => {
    nlAbortRef.current?.abort();
    setNlOpen(false);
    setNlInput("");
    setNlLoading(false);
    setNlExplanation(null);
  }, []);

  const submitNl = useCallback(async () => {
    const prompt = nlInput.trim();
    if (!prompt || nlLoading) return;
    setNlLoading(true);
    setNlExplanation(null);
    nlAbortRef.current?.abort();
    const abort = new AbortController();
    nlAbortRef.current = abort;

    try {
      const resp = await aiGenerateSql({
        prompt,
        current_sql: text.trim() || undefined,
        connection_id: connId!,
        provider: settings.provider,
        api_key: settings.apiKey || "",
        model: settings.model || undefined,
        base_url: settings.baseUrl || undefined,
      });
      if (abort.signal.aborted) return;
      setText(resp.sql.trim());
      setNlInput("");
      setError(null);
      setResult(null);
      setSuggestedFix(null);

      setNlExplanation(resp.explanation);
      if (resp.explanation && activeTabId) {
        updateTab(activeTabId, { title: resp.explanation });
      }

      const isMutation = /^\s*(INSERT|UPDATE|DELETE|DROP|ALTER|CREATE|TRUNCATE)\b/i.test(resp.sql);
      if (nlAutoRun && !isMutation && connId) {
        setNlLoading(false);
        setBusy(true);
        try {
          const qr = await executeQuery(connId, resp.sql);
          setResult(qr);
          historyRecord(connId, conn?.database ?? "", resp.sql, qr.execution_time_ms, qr.row_count, false).catch(
            () => {},
          );
        } catch (runErr) {
          const errStr = String(runErr);
          setError(errStr);
          historyRecord(connId, conn?.database ?? "", resp.sql, 0, 0, true, errStr).catch(() => {});
        } finally {
          setBusy(false);
        }
      }
    } catch (e) {
      if (abort.signal.aborted) return;
      toast.error(`Generation failed: ${e}`);
    } finally {
      if (!abort.signal.aborted) setNlLoading(false);
    }
  }, [
    nlInput,
    nlLoading,
    text,
    connId,
    conn,
    nlAutoRun,
    settings,
    setText,
    setError,
    setResult,
    setSuggestedFix,
    setBusy,
    closeNlBar,
  ]);

  // Cmd+I to toggle NL bar
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "i" && !e.shiftKey) {
        const tag = (e.target as HTMLElement)?.tagName;
        const inInput = tag === "INPUT" || tag === "TEXTAREA";
        if (inInput && nlOpen) {
          e.preventDefault();
          closeNlBar();
          return;
        }
        if (!inInput || !nlOpen) {
          e.preventDefault();
          if (nlOpen) closeNlBar();
          else openNlBar();
        }
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [nlOpen, openNlBar, closeNlBar]);

  const aiEnabled = aiConfigured(settings);

  const aiEdit = useMemo(() => {
    if (!aiEnabled) return [];
    const ctx = useStore.getState().schemaContext;
    return aiExtension({
      prompt: async ({ prompt, selection, codeBefore, codeAfter }) => {
        const s = useStore.getState().aiSettings;
        return aiInlineEdit({
          prompt,
          selection,
          code_before: codeBefore,
          code_after: codeAfter,
          schema_context: ctx,
          provider: s.provider,
          api_key: s.apiKey || "",
          model: s.model || undefined,
          base_url: s.baseUrl || undefined,
          db_type: useStore.getState().activeConnection?.db_type || "postgres",
        });
      },
      onError: (err) => console.warn("[Selekt] inline edit failed:", err),
      keymaps: {
        showInput: "Mod-k",
        acceptEdit: "Mod-y",
        rejectEdit: "Mod-Shift-y",
      },
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [aiEnabled]);

  const ghostEnabled = aiEnabled && !!settings.autocomplete;
  const ghostText = useMemo(() => {
    if (!ghostEnabled) return [];
    return ghostTextExtension((prefix, suffix) => {
      const s = useStore.getState();
      return aiCompleteSql({
        prefix,
        suffix,
        schema_context: s.schemaContext,
        provider: s.aiSettings.provider,
        api_key: s.aiSettings.apiKey || "",
        model: s.aiSettings.model || undefined,
        base_url: s.aiSettings.baseUrl || undefined,
        db_type: s.activeConnection?.db_type || "postgres",
      });
    });
  }, [ghostEnabled]);

  return (
    <div className="h-full flex flex-col bg-bg">
      {/* Editor toolbar */}
      <div className="@container shrink-0 flex items-center gap-3 px-5 h-10 border-b border-line-soft bg-panel whitespace-nowrap">
        <button
          onClick={() => run()}
          disabled={busy || !text.trim()}
          className="flex items-center gap-2 h-7 px-4 rounded bg-accent text-bg text-small font-bold tracking-wider transition-all disabled:opacity-25 active:scale-[0.97] hover:bg-accent-bright"
        >
          {busy ? <CircleNotch size={12} className="animate-spin" /> : <Play size={11} weight="fill" />}
          {hasSelection ? "RUN SELECTED" : "RUN"}
        </button>
        <button
          onClick={() => runExplain(true)}
          disabled={explaining || busy || !text.trim()}
          className="flex items-center gap-2 h-7 px-3 rounded border border-line-soft text-text-3 hover:text-accent hover:border-accent/30 hover:bg-accent-soft text-tiny font-bold tracking-wider transition-all disabled:opacity-25"
          title="Explain Analyze"
        >
          {explaining ? <CircleNotch size={11} className="animate-spin" /> : <TreeView size={11} />}
          EXPLAIN
        </button>
        <kbd className="text-small text-text-3 bg-panel-2 border border-line rounded px-1.5 py-px">⌘↵</kbd>

        <div className="flex-1" />

        <button
          onClick={() => useStore.getState().toggleHistory()}
          className="group flex items-center gap-2 h-7 px-3 rounded text-text-3 hover:text-text hover:bg-hover transition-all text-small"
          title="Query History (⌘Y)"
        >
          <ClockCounterClockwise size={12} /> History
        </button>

        <button
          onClick={openNlBar}
          className={`group flex items-center gap-2 h-7 px-3 rounded transition-all text-small ${
            nlOpen ? "text-accent bg-accent-soft" : "text-text-3 hover:text-accent hover:bg-accent-soft"
          }`}
          title="Generate SQL from natural language (⌘I)"
        >
          <Translate size={12} weight="fill" /> Generate
          <kbd className="hidden @2xl:inline text-small text-text-3 bg-panel-2 border border-line rounded px-1.5 py-px group-hover:text-accent group-hover:border-accent/30 transition-colors">
            ⌘I
          </kbd>
        </button>

        <button
          onClick={() => setAiPanelOpen(true)}
          className="group flex items-center gap-2 h-7 px-3 rounded text-text-3 hover:text-accent hover:bg-accent-soft transition-all text-small"
          title="Open AI panel"
        >
          <AiIcon size={12} weight="fill" /> Ask AI
          <kbd className="hidden @2xl:inline text-small text-text-3 bg-panel-2 border border-line rounded px-1.5 py-px group-hover:text-accent group-hover:border-accent/30 transition-colors">
            ⌘L
          </kbd>
        </button>
      </div>

      <PanelGroup orientation="vertical" id="pg-editor">
        <Panel defaultSize="55%" minSize="20%">
          <div className="h-full flex flex-col">
            {nlOpen && (
              <div className="shrink-0 border-b border-accent/20 bg-accent-faint animate-fade-in">
                <div className="flex items-center gap-3 px-5 h-11">
                  <Translate size={13} weight="fill" className="text-accent shrink-0" />
                  <input
                    ref={nlInputRef}
                    value={nlInput}
                    onChange={(e) => setNlInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && !e.shiftKey) {
                        e.preventDefault();
                        submitNl();
                      } else if (e.key === "Escape") {
                        e.preventDefault();
                        closeNlBar();
                      }
                    }}
                    placeholder={
                      text.trim() ? "Describe how to change this query..." : "Describe the query you want..."
                    }
                    disabled={nlLoading}
                    className="flex-1 min-w-0 bg-transparent border-0 outline-none text-body-lg text-text placeholder:text-text-4 caret-accent font-mono disabled:opacity-40"
                    autoComplete="off"
                    spellCheck
                  />
                  {nlLoading ? (
                    <NlLoadingStatus />
                  ) : nlInput.trim() ? (
                    <button
                      onClick={submitNl}
                      className="shrink-0 flex items-center gap-1.5 h-6 px-2.5 rounded bg-accent text-bg text-tiny font-bold tracking-wider hover:bg-accent-bright transition-colors"
                    >
                      <ArrowRight size={10} weight="bold" /> GENERATE
                    </button>
                  ) : null}
                  <button
                    onClick={closeNlBar}
                    className="shrink-0 p-1 rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
                    title="Close (Esc)"
                  >
                    <X size={12} />
                  </button>
                </div>
                {nlExplanation && (
                  <div className="px-5 pb-2.5 -mt-1">
                    <p className="text-small text-accent/70 leading-relaxed">{nlExplanation}</p>
                  </div>
                )}
              </div>
            )}
            <CodeMirror
              ref={cmRef}
              value={text}
              onChange={setText}
              theme="none"
              extensions={[
                sqlExt,
                sqlCompletion,
                ...cmTheme,
                km,
                ghostText,
                tabCompletion,
                selectionTracker,
                ...aiEdit,
              ]}
              className="flex-1 overflow-auto"
              basicSetup={{
                lineNumbers: true,
                highlightActiveLineGutter: true,
                highlightActiveLine: true,
                foldGutter: true,
                bracketMatching: true,
                autocompletion: false,
              }}
            />
          </div>
        </Panel>
        <PanelResizeHandle className="h-[3px] bg-transparent cursor-row-resize" />
        <Panel defaultSize="45%" minSize="15%">
          <div className="h-full flex flex-col bg-bg">
            {result && resultSets.length > 1 && resultSets.includes(result) && (
              <div className="shrink-0 flex items-center gap-1 px-3 h-8 border-b border-line-soft bg-panel overflow-x-auto">
                {resultSets.map((rs, i) => (
                  <button
                    key={i}
                    onClick={() => {
                      setInspecting(null);
                      setResult(rs);
                    }}
                    className={`shrink-0 flex items-center gap-1.5 h-6 px-2.5 rounded text-small transition-colors ${
                      rs === result ? "text-text bg-hover" : "text-text-3 hover:text-text hover:bg-hover"
                    }`}
                  >
                    Result {i + 1}
                    <span className="font-mono text-tiny text-text-4 tabular">
                      {rs.is_mutation ? `${rs.affected_rows ?? 0} affected` : `${rs.row_count} rows`}
                    </span>
                  </button>
                ))}
              </div>
            )}
            {(result || error) && (
              <div className="shrink-0 flex items-center gap-4 px-5 h-9 border-b border-line-soft bg-panel">
                {error ? (
                  <span className="flex items-center gap-2 text-bad text-small tracking-wider font-semibold uppercase">
                    <XCircle size={12} weight="fill" /> Error
                  </span>
                ) : result?.is_mutation ? (
                  <span className="flex items-center gap-2 text-ok text-small tracking-wider font-semibold uppercase">
                    <CheckCircle size={12} weight="fill" />
                    {result.affected_rows ?? 0} rows affected
                  </span>
                ) : (
                  <span className="flex items-baseline gap-2 label-eyebrow text-text-3">
                    <Rows size={12} className="text-accent self-center" />
                    <span className="text-text font-semibold tabular tracking-normal">{result?.row_count ?? 0}</span>
                    <span>ROWS</span>
                  </span>
                )}
                {result && (
                  <div className="ml-auto flex items-center gap-1">
                    <span className="font-mono text-tiny text-text-4 tabular tracking-wider mr-2">
                      {result.execution_time_ms}MS
                    </span>
                    {!result.is_mutation && result.columns.length > 0 && result.row_count > 0 && (
                      <>
                        <div className="relative">
                          <button
                            onClick={() => setCopyMenuOpen((v) => !v)}
                            className={`group flex items-center gap-2 h-7 px-3 rounded transition-all text-small ${
                              copyMenuOpen ? "text-text bg-hover" : "text-text-3 hover:text-text hover:bg-hover"
                            }`}
                            title="Copy results to clipboard"
                          >
                            <Copy size={12} /> Copy
                            <CaretDown size={10} className="opacity-50" />
                          </button>
                          {copyMenuOpen && (
                            <>
                              <div className="fixed inset-0 z-40" onClick={() => setCopyMenuOpen(false)} />
                              <div className="absolute right-0 top-full mt-1 z-50 w-36 rounded border border-line bg-panel-2 shadow-[0_12px_32px_rgba(0,0,0,0.5)] overflow-hidden animate-fade-in py-1">
                                {(
                                  [
                                    ["csv", "Copy as CSV"],
                                    ["tsv", "Copy as TSV"],
                                    ["json", "Copy as JSON"],
                                  ] as const
                                ).map(([fmt, lbl]) => (
                                  <button
                                    key={fmt}
                                    onClick={() => copyResults(fmt)}
                                    className="w-full text-left px-3 py-1.5 text-small text-text-2 hover:text-text hover:bg-hover transition-colors"
                                  >
                                    {lbl}
                                  </button>
                                ))}
                              </div>
                            </>
                          )}
                        </div>
                        <button
                          onClick={() => setShowExport(true)}
                          className="group flex items-center gap-2 h-7 px-3 rounded text-text-3 hover:text-text hover:bg-hover transition-all text-small"
                          title="Export results to file"
                        >
                          <DownloadSimple size={12} /> Export
                        </button>
                      </>
                    )}
                  </div>
                )}
              </div>
            )}

            <div className="flex-1 overflow-hidden min-h-0">
              {error ? (
                <div className="h-full overflow-auto p-5 space-y-3">
                  <div className="border-l-2 border-bad pl-4 py-1">
                    <pre className="selectable font-mono text-body text-bad whitespace-pre-wrap leading-relaxed">
                      {error}
                    </pre>
                  </div>
                  {suggestedFix && (
                    <div className="max-w-3xl rounded-md border border-accent/20 bg-accent-faint animate-fade-in overflow-hidden">
                      <div className="flex items-center gap-2 px-4 h-9 border-b border-accent/15">
                        <Sparkle size={13} weight="fill" className="text-accent" />
                        <span className="text-body font-medium text-text">Suggested fix</span>
                        <button
                          type="button"
                          aria-label="Dismiss suggested fix"
                          onClick={() => setSuggestedFix(null)}
                          className="ml-auto p-1 rounded text-text-4 hover:text-text hover:bg-hover transition-colors"
                        >
                          <X size={11} weight="bold" />
                        </button>
                      </div>
                      <div className="px-4 py-3 space-y-3">
                        <p className="font-sans text-body text-text-2 leading-relaxed">{suggestedFix.explanation}</p>
                        <pre className="selectable max-h-48 overflow-auto px-3 py-2 rounded bg-inset border border-line-soft font-mono text-body leading-relaxed whitespace-pre-wrap">
                          {highlightSql(suggestedFix.fixed)}
                        </pre>
                        <div className="flex items-center gap-2">
                          <button
                            type="button"
                            onClick={() => {
                              setText(suggestedFix.fixed);
                              runRef.current(suggestedFix.fixed);
                            }}
                            className="flex items-center gap-1.5 h-7 px-3 rounded text-small font-semibold text-bg bg-accent hover:bg-accent-bright transition-colors"
                          >
                            <Play size={11} weight="fill" /> Apply & run
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              setText(suggestedFix.fixed);
                              setSuggestedFix(null);
                              setError(null);
                            }}
                            className="h-7 px-3 rounded text-small text-text-2 hover:text-text bg-panel-2 hover:bg-hover border border-line-soft transition-colors"
                          >
                            Apply
                          </button>
                          <button
                            type="button"
                            onClick={() => setAiPanelOpen(true)}
                            className="ml-auto h-7 px-2 rounded text-small text-text-3 hover:text-accent hover:bg-accent-soft transition-colors"
                          >
                            Ask AI
                          </button>
                        </div>
                      </div>
                    </div>
                  )}
                </div>
              ) : result && result.columns.length > 0 ? (
                <PanelGroup orientation="vertical" id="pg-query-result">
                  <Panel minSize="20%">
                    <div className="h-full overflow-auto">
                      <table className="w-full border-collapse selectable">
                        <thead className="sticky top-0 z-10">
                          <tr>
                            {result.columns.map((c, i) => {
                              const isLast = i === result.columns.length - 1;
                              return (
                                <th
                                  key={c.name}
                                  className={`px-6 h-9 text-left bg-panel border-b ${
                                    isLast ? "" : "border-r"
                                  } border-line-soft whitespace-nowrap min-w-[160px]`}
                                >
                                  <div className="flex items-baseline gap-3 pr-4">
                                    <span className="font-mono font-semibold text-body text-text">{c.name}</span>
                                    <span className="font-mono text-tiny text-text-3 lowercase tracking-wider">
                                      {c.type_name}
                                    </span>
                                  </div>
                                </th>
                              );
                            })}
                          </tr>
                        </thead>
                        <tbody>
                          {result.rows.map((row, ri) => (
                            <tr
                              key={ri}
                              className="border-b border-line-soft hover:bg-accent-soft/40 transition-colors"
                            >
                              {row.map((cell, ci) => {
                                const isLast = ci === row.length - 1;
                                return (
                                  <td
                                    key={ci}
                                    onDoubleClick={() =>
                                      setInspecting({
                                        value: cell,
                                        column: result.columns[ci].name,
                                        typeName: result.columns[ci].type_name,
                                      })
                                    }
                                    onContextMenu={(e) => {
                                      e.preventDefault();
                                      setResultCtx({ x: e.clientX, y: e.clientY, ri, ci });
                                    }}
                                    className={`group/cell relative px-6 h-8 cursor-default ${
                                      isLast ? "" : "border-r border-line-soft"
                                    }`}
                                    title={cell ?? "NULL"}
                                  >
                                    <span
                                      className={`block max-w-[340px] truncate font-mono text-body pr-8 ${
                                        cell === null ? "text-text-4 italic" : "text-text"
                                      }`}
                                    >
                                      {cell ?? "NULL"}
                                    </span>
                                    <div className="absolute right-1.5 top-1/2 -translate-y-1/2 flex items-center gap-0.5 rounded bg-panel border border-line-soft px-1 py-0.5 shadow-sm opacity-0 group-hover/cell:opacity-100 transition-opacity z-[1]">
                                      <button
                                        onClick={(e) => {
                                          e.stopPropagation();
                                          navigator.clipboard.writeText(cell ?? "NULL");
                                          toast.success("Copied to clipboard");
                                        }}
                                        className="p-1.5 rounded text-accent hover:bg-accent/20 transition-colors"
                                        title="Copy"
                                      >
                                        <Copy size={13} />
                                      </button>
                                      <button
                                        onClick={(e) => {
                                          e.stopPropagation();
                                          setInspecting({
                                            value: cell,
                                            column: result.columns[ci].name,
                                            typeName: result.columns[ci].type_name,
                                          });
                                        }}
                                        className="p-1.5 rounded text-accent hover:bg-accent/20 transition-colors"
                                        title="Expand"
                                      >
                                        <ArrowsOutSimple size={13} />
                                      </button>
                                    </div>
                                  </td>
                                );
                              })}
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  </Panel>
                  {inspecting && (
                    <>
                      <PanelResizeHandle className="h-[3px] bg-transparent cursor-row-resize" />
                      <Panel defaultSize="40%" minSize="15%">
                        <CellDetail
                          value={inspecting.value}
                          column={inspecting.column}
                          typeName={inspecting.typeName}
                          onClose={() => setInspecting(null)}
                        />
                      </Panel>
                    </>
                  )}
                  {planResult && !inspecting && (
                    <>
                      <PanelResizeHandle className="h-[3px] bg-transparent cursor-row-resize" />
                      <Panel defaultSize="40%" minSize="15%">
                        <QueryPlanViewer result={planResult} sql={text} onClose={() => setPlanResult(null)} />
                      </Panel>
                    </>
                  )}
                </PanelGroup>
              ) : planResult ? (
                <QueryPlanViewer result={planResult} sql={text} onClose={() => setPlanResult(null)} />
              ) : result?.is_mutation ? (
                <div className="flex items-center justify-center h-full text-ok gap-2 text-body">
                  <CheckCircle size={16} weight="fill" /> Query executed
                </div>
              ) : (
                <div className="flex flex-col items-center justify-center h-full text-text-3 gap-3 text-small tracking-wider uppercase">
                  {busy ? (
                    <>
                      <CircleNotch size={16} className="animate-spin text-accent" />
                      <span>Running</span>
                    </>
                  ) : (
                    <span>
                      Press{" "}
                      <kbd className="text-body text-text-3 bg-panel-2 border border-line rounded px-1.5 py-px">⌘↵</kbd>{" "}
                      to run
                    </span>
                  )}
                </div>
              )}
            </div>
          </div>
        </Panel>
      </PanelGroup>

      {resultCtx && result && (
        <ContextMenu x={resultCtx.x} y={resultCtx.y} onClose={() => setResultCtx(null)}>
          <CtxItem
            icon={<Copy size={14} />}
            onClick={() => {
              navigator.clipboard.writeText(result.rows[resultCtx.ri][resultCtx.ci] ?? "NULL");
              toast.success("Copied to clipboard");
              setResultCtx(null);
            }}
          >
            Copy Value
          </CtxItem>
          <CtxItem
            icon={<ArrowsOutSimple size={14} />}
            onClick={() => {
              setInspecting({
                value: result.rows[resultCtx.ri][resultCtx.ci],
                column: result.columns[resultCtx.ci].name,
                typeName: result.columns[resultCtx.ci].type_name,
              });
              setResultCtx(null);
            }}
          >
            Expand Value
          </CtxItem>
        </ContextMenu>
      )}

      {showExport && (
        <ExportDialog sql={lastRunSql || text} label="query results" onClose={() => setShowExport(false)} />
      )}
    </div>
  );
}
