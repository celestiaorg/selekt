import { useCallback, useMemo, useEffect, useRef, useState } from "react";
import CodeMirror from "@uiw/react-codemirror";
import { sql, PostgreSQL } from "@codemirror/lang-sql";
import { keymap } from "@codemirror/view";
import { Prec } from "@codemirror/state";
import {
  acceptCompletion,
  autocompletion,
} from "@codemirror/autocomplete";
import { createSqlCompletionSource } from "@/lib/sql-completion";
import {
  Play,
  CircleNotch,
  Rows,
  CheckCircle,
  XCircle,
  Sparkle,
} from "@phosphor-icons/react";
import { useStore } from "@/lib/store";
import { executeQuery, aiQuickFix, aiTabName } from "@/lib/commands";
import { cmTheme } from "@/lib/cm-theme";
import { CellDetail } from "./CellDetail";
import {
  Panel,
  Group as PanelGroup,
  Separator as PanelResizeHandle,
} from "react-resizable-panels";
import { AiIcon } from "@/lib/icons";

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

  const sqlExt = useMemo(() => sql({ dialect: PostgreSQL }), []);

  const sqlCompletion = useMemo(
    () =>
      autocompletion({
        override: [createSqlCompletionSource(completionSchema)],
        activateOnTyping: true,
      }),
    [completionSchema]
  );

  const run = useCallback(async () => {
    if (!connId || !text.trim()) return;
    setBusy(true);
    setError(null);
    setSuggestedFix(null);
    setInspecting(null);
    try {
      const queryResult = await executeQuery(connId, text);
      setResult(queryResult);

      const trimmed = text.trim();
      if (
        activeTabId &&
        trimmed.length >= 15 &&
        trimmed !== lastNamedQueryRef.current &&
        (settings.apiKey || settings.provider === "ollama")
      ) {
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
            api_key: settings.apiKey,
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

      if (settings.apiKey || settings.provider === "ollama") {
        fixAbortRef.current?.abort();
        const abort = new AbortController();
        fixAbortRef.current = abort;
        aiQuickFix({
          query: text,
          error: errStr,
          schema_context: schemaContext,
          provider: settings.provider,
          api_key: settings.apiKey,
          base_url: settings.baseUrl || undefined,
        })
          .then((fix) => {
            if (!abort.signal.aborted) {
              setSuggestedFix({ original: text, fixed: fix.fixed_sql, explanation: fix.explanation });
            }
          })
          .catch((e) => console.warn("[Selekt] auto-fix failed:", e));
      }
    } finally {
      setBusy(false);
    }
  }, [connId, text, setBusy, setError, setResult, setSuggestedFix, settings, schemaContext, activeTabId, updateTab]);

  useEffect(() => {
    setSuggestedFix(null);
  }, [text, setSuggestedFix]);


  const runRef = useRef(run);
  runRef.current = run;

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
        ])
      ),
    []
  );

  const tabCompletion = Prec.highest(
    keymap.of([{
      key: "Tab",
      run: (view) => {
        if (!acceptCompletion(view)) return false;
        view.dispatch(view.state.replaceSelection(" "));
        return true;
      },
    }])
  );

  return (
    <div className="h-full flex flex-col bg-bg">
      {/* Editor toolbar */}
      <div className="shrink-0 flex items-center gap-3 px-5 h-10 border-b border-line-soft bg-panel">
        <button
          onClick={run}
          disabled={busy || !text.trim()}
          className="flex items-center gap-2 h-7 px-4 rounded bg-accent text-bg text-[11px] font-bold tracking-wider transition-all disabled:opacity-25 active:scale-[0.97] hover:bg-accent-bright"
        >
          {busy ? (
            <CircleNotch size={12} className="animate-spin" />
          ) : (
            <Play size={11} weight="fill" />
          )}
          RUN
        </button>
        <kbd className="text-[11px] text-text-3 bg-panel-2 border border-line rounded px-1.5 py-px">
          ⌘↵
        </kbd>

        <div className="flex-1" />

        <button
          onClick={() => setAiPanelOpen(true)}
          className="group flex items-center gap-2 h-7 px-3 rounded text-text-3 hover:text-accent hover:bg-accent-soft transition-all text-[11px]"
          title="Open AI panel"
        >
          <AiIcon size={12} weight="fill" /> Ask AI
          <kbd className="text-[11px] text-text-3 bg-panel-2 border border-line rounded px-1.5 py-px group-hover:text-accent group-hover:border-accent/30 transition-colors">
            ⌘L
          </kbd>
        </button>
      </div>

      <PanelGroup orientation="vertical" id="pg-editor">
        <Panel defaultSize="55%" minSize="20%">
          <CodeMirror
            value={text}
            onChange={setText}
            theme="none"
            extensions={[sqlExt, sqlCompletion, ...cmTheme, km, tabCompletion]}
            className="h-full overflow-auto"
            basicSetup={{
              lineNumbers: true,
              highlightActiveLineGutter: true,
              highlightActiveLine: true,
              foldGutter: true,
              bracketMatching: true,
              autocompletion: false,
            }}
          />
        </Panel>
        <PanelResizeHandle className="h-[3px] bg-transparent cursor-row-resize" />
        <Panel defaultSize="45%" minSize="15%">
          <div className="h-full flex flex-col bg-bg">
            {(result || error) && (
              <div className="shrink-0 flex items-center gap-4 px-5 h-9 border-b border-line-soft bg-panel">
                {error ? (
                  <span className="flex items-center gap-2 text-bad text-[11px] tracking-wider font-semibold uppercase">
                    <XCircle size={12} weight="fill" /> Error
                  </span>
                ) : result?.is_mutation ? (
                  <span className="flex items-center gap-2 text-ok text-[11px] tracking-wider font-semibold uppercase">
                    <CheckCircle size={12} weight="fill" />
                    {result.affected_rows ?? 0} rows affected
                  </span>
                ) : (
                  <span className="flex items-baseline gap-2 label-eyebrow text-text-3">
                    <Rows size={12} className="text-accent self-center" />
                    <span className="text-text font-semibold tabular tracking-normal">
                      {result?.row_count ?? 0}
                    </span>
                    <span>ROWS</span>
                  </span>
                )}
                {result && (
                  <span className="font-mono text-[10px] text-text-4 tabular tracking-wider ml-auto">
                    {result.execution_time_ms}MS
                  </span>
                )}
              </div>
            )}

            <div className="flex-1 overflow-hidden min-h-0">
              {error ? (
                <div className="h-full overflow-auto p-5 space-y-3">
                  <div className="border-l-2 border-bad pl-4 py-1">
                    <pre className="selectable font-mono text-[12px] text-bad whitespace-pre-wrap leading-relaxed">
                      {error}
                    </pre>
                  </div>
                  {suggestedFix && (
                    <div className="flex items-start gap-3 px-4 py-3 rounded border border-accent/20 bg-accent-faint animate-fade-in">
                      <Sparkle size={14} weight="fill" className="text-accent shrink-0 mt-0.5" />
                      <div className="flex-1 min-w-0">
                        <p className="text-[12px] text-text-2 leading-relaxed">
                          {suggestedFix.explanation}
                        </p>
                      </div>
                      <div className="flex items-center gap-2 shrink-0">
                        <button
                          onClick={() => {
                            setAiPanelOpen(true);
                          }}
                          className="text-[10px] tracking-wider uppercase text-text-3 hover:text-accent transition-colors px-2 h-6 rounded hover:bg-accent-soft"
                        >
                          Ask AI
                        </button>
                        <button
                          onClick={() => {
                            setText(suggestedFix.fixed);
                            setSuggestedFix(null);
                            setError(null);
                          }}
                          className="text-[10px] tracking-wider uppercase font-semibold text-bg bg-accent hover:bg-accent-bright transition-colors px-3 h-6 rounded"
                        >
                          Apply fix
                        </button>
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
                                    <span className="font-mono font-semibold text-[12px] text-text">
                                      {c.name}
                                    </span>
                                    <span className="font-mono text-[10px] text-text-3 lowercase tracking-wider">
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
                                    className={`px-6 h-8 cursor-default ${
                                      isLast ? "" : "border-r border-line-soft"
                                    }`}
                                    title={cell ?? "NULL"}
                                  >
                                    <span
                                      className={`block max-w-[340px] truncate font-mono text-[12px] pr-3 ${
                                        cell === null ? "text-text-4 italic" : "text-text"
                                      }`}
                                    >
                                      {cell ?? "NULL"}
                                    </span>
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
                </PanelGroup>
              ) : result?.is_mutation ? (
                <div className="flex items-center justify-center h-full text-ok gap-2 text-[12px]">
                  <CheckCircle size={16} weight="fill" /> Query executed
                </div>
              ) : (
                <div className="flex flex-col items-center justify-center h-full text-text-3 gap-3 text-[11px] tracking-wider uppercase">
                  {busy ? (
                    <>
                      <CircleNotch size={16} className="animate-spin text-accent" />
                      <span>Running</span>
                    </>
                  ) : (
                    <span>Press <kbd className="text-[12px] text-text-3 bg-panel-2 border border-line rounded px-1.5 py-px">⌘↵</kbd> to run</span>
                  )}
                </div>
              )}
            </div>
          </div>
        </Panel>
      </PanelGroup>
    </div>
  );
}
