import { useState, useMemo } from "react";
import {
  TreeView,
  Timer,
  Lightning,
  CaretDown,
  Copy,
  ArrowsOutSimple,
  Sparkle,
  CircleNotch,
  WarningCircle,
  Lightbulb,
  CheckCircle,
  Play,
} from "@phosphor-icons/react";
import { toast } from "sonner";
import { useStore } from "@/lib/store";
import { aiExplainPlan, executeQuery } from "@/lib/commands";
import { highlightSql } from "@/lib/sql-highlight";
import type { ExplainResult, AiExplainPlanResponse } from "@/lib/types";

interface QueryPlanViewerProps {
  result: ExplainResult;
  sql: string;
  onClose: () => void;
  onApplySql?: (sql: string) => void;
}

interface PlanNode {
  "Node Type": string;
  "Relation Name"?: string;
  "Alias"?: string;
  "Startup Cost"?: number;
  "Total Cost"?: number;
  "Plan Rows"?: number;
  "Plan Width"?: number;
  "Actual Startup Time"?: number;
  "Actual Total Time"?: number;
  "Actual Rows"?: number;
  "Actual Loops"?: number;
  "Shared Hit Blocks"?: number;
  "Shared Read Blocks"?: number;
  "Filter"?: string;
  "Join Filter"?: string;
  "Index Cond"?: string;
  "Hash Cond"?: string;
  "Merge Cond"?: string;
  "Sort Key"?: string[];
  "Index Name"?: string;
  "Scan Direction"?: string;
  "Strategy"?: string;
  "Output"?: string[];
  "Rows Removed by Filter"?: number;
  Plans?: PlanNode[];
  [key: string]: unknown;
}

function parsePlan(json: string): PlanNode | null {
  try {
    const parsed = JSON.parse(json);
    const arr = Array.isArray(parsed) ? parsed : [parsed];
    return arr[0]?.Plan ?? arr[0] ?? null;
  } catch {
    return null;
  }
}

function getMaxTime(node: PlanNode): number {
  let max = node["Actual Total Time"] ?? node["Total Cost"] ?? 0;
  if (node.Plans) {
    for (const child of node.Plans) {
      max = Math.max(max, getMaxTime(child));
    }
  }
  return max;
}

function NodeRow({ node, depth, maxTime }: { node: PlanNode; depth: number; maxTime: number }) {
  const [expanded, setExpanded] = useState(true);
  const hasChildren = node.Plans && node.Plans.length > 0;
  const actualTime = node["Actual Total Time"] ?? 0;
  const estimatedCost = node["Total Cost"] ?? 0;
  const timeRatio = maxTime > 0 ? (actualTime || estimatedCost) / maxTime : 0;
  const rows = node["Actual Rows"] ?? node["Plan Rows"] ?? 0;
  const loops = node["Actual Loops"] ?? 1;
  const relation = node["Relation Name"] || node["Alias"] || "";
  const filter = node["Filter"] || node["Index Cond"] || node["Hash Cond"] || node["Join Filter"] || node["Merge Cond"] || "";
  const indexName = node["Index Name"] || "";
  const removedRows = node["Rows Removed by Filter"] ?? 0;

  const barColor = timeRatio > 0.7 ? "bg-bad" : timeRatio > 0.3 ? "bg-warning" : "bg-ok";

  return (
    <div>
      <div
        className="flex items-center gap-1 h-8 hover:bg-hover rounded px-1 cursor-default group"
        style={{ paddingLeft: `${depth * 20 + 4}px` }}
      >
        {hasChildren ? (
          <button
            onClick={() => setExpanded(!expanded)}
            className="shrink-0 p-0.5 text-text-3 hover:text-accent transition-colors"
          >
            <CaretDown
              size={10}
              weight="bold"
              className={`transition-transform ${expanded ? "" : "-rotate-90"}`}
            />
          </button>
        ) : (
          <span className="w-4 shrink-0" />
        )}

        <span className="text-[12px] font-semibold text-text whitespace-nowrap">
          {node["Node Type"]}
        </span>

        {relation && (
          <span className="text-[11px] text-accent font-medium whitespace-nowrap">
            {relation}
          </span>
        )}
        {indexName && (
          <span className="text-[11px] text-info font-mono whitespace-nowrap">
            [{indexName}]
          </span>
        )}

        {filter && (
          <span className="text-[10px] text-text-3 font-mono truncate max-w-[200px]" title={filter}>
            {filter}
          </span>
        )}

        <div className="flex-1" />

        <div className="flex items-center gap-3 shrink-0">
          {removedRows > 0 && (
            <span className="text-[10px] text-warning tabular" title="Rows removed by filter">
              -{removedRows.toLocaleString()}
            </span>
          )}
          <span className="text-[10px] text-text-3 tabular w-14 text-right" title={`${rows} rows × ${loops} loops`}>
            {rows.toLocaleString()} r
          </span>
          <div className="w-16 h-1.5 bg-panel-2 rounded-full overflow-hidden" title={`${actualTime > 0 ? actualTime.toFixed(2) + "ms" : "cost " + estimatedCost.toFixed(1)}`}>
            <div className={`h-full rounded-full ${barColor} transition-all`} style={{ width: `${Math.max(timeRatio * 100, 2)}%` }} />
          </div>
          <span className="text-[10px] text-text-4 tabular w-16 text-right font-mono">
            {actualTime > 0 ? `${actualTime.toFixed(2)}ms` : `$${estimatedCost.toFixed(0)}`}
          </span>
        </div>
      </div>

      {expanded && hasChildren && node.Plans!.map((child, i) => (
        <NodeRow key={i} node={child} depth={depth + 1} maxTime={maxTime} />
      ))}
    </div>
  );
}

function AiInsight({ result, sql, planJson, onApplySql }: { result: AiExplainPlanResponse | null; sql: string; planJson: string; onApplySql?: (sql: string) => void }) {
  const settings = useStore((s) => s.aiSettings);
  const schemaContext = useStore((s) => s.schemaContext);
  const [loading, setLoading] = useState(false);
  const [data, setData] = useState<AiExplainPlanResponse | null>(result);
  const [copiedIdx, setCopiedIdx] = useState<number | null>(null);
  const [applyingIdx, setApplyingIdx] = useState<number | null>(null);
  const [appliedIdx, setAppliedIdx] = useState<Set<number>>(new Set());

  const aiEnabled = !!(settings.apiKey || settings.provider === "ollama" || settings.provider === "claude-cli");

  async function analyze() {
    if (!aiEnabled) {
      toast.error("Configure an AI provider in Settings first");
      return;
    }
    setLoading(true);
    try {
      const res = await aiExplainPlan({
        sql,
        plan_json: planJson,
        schema_context: schemaContext,
        provider: settings.provider,
        api_key: settings.apiKey || "",
        model: settings.model || undefined,
        base_url: settings.baseUrl || undefined,
      });
      setData(res);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setLoading(false);
    }
  }

  const connId = useStore((s) => s.activeConnectionId);

  function copySql(s: string, idx: number) {
    navigator.clipboard.writeText(s);
    setCopiedIdx(idx);
    setTimeout(() => setCopiedIdx(null), 1500);
  }

  async function applySql(sqlToRun: string, idx: number) {
    if (!connId) return;
    setApplyingIdx(idx);
    try {
      await executeQuery(connId, sqlToRun);
      setAppliedIdx((prev) => new Set(prev).add(idx));
      toast.success("Applied successfully");
      onApplySql?.(sqlToRun);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setApplyingIdx(null);
    }
  }

  if (!data && !loading) {
    return (
      <div className="flex flex-col items-center justify-center py-8 gap-3">
        <button
          onClick={analyze}
          disabled={!aiEnabled}
          className="flex items-center gap-2 h-8 px-5 rounded bg-accent text-bg text-[11px] font-bold tracking-wider uppercase transition-all disabled:opacity-25 hover:bg-accent-bright active:scale-[0.97]"
        >
          <Sparkle size={13} weight="fill" />
          Analyze with AI
        </button>
        {!aiEnabled && (
          <p className="text-[10px] text-text-4">Configure an AI provider in Settings</p>
        )}
      </div>
    );
  }

  if (loading) {
    return (
      <div className="flex flex-col items-center justify-center py-8 gap-2">
        <CircleNotch size={16} className="animate-spin text-accent" />
        <span className="text-[11px] text-text-3">Analyzing query plan...</span>
      </div>
    );
  }

  if (!data) return null;

  return (
    <div className="space-y-4 animate-fade-in">
      {/* Summary */}
      <div className="px-4 py-3 bg-panel rounded-md border border-line-soft">
        <div className="flex items-center gap-2 mb-2">
          <Sparkle size={12} weight="fill" className="text-accent shrink-0" />
          <span className="text-[10px] tracking-wider uppercase text-accent font-semibold">Summary</span>
        </div>
        <p className="text-[12px] text-text leading-relaxed">{data.summary}</p>
      </div>

      {/* Bottlenecks */}
      {data.bottlenecks.length > 0 && (
        <div className="px-4 py-3 bg-bad/5 rounded-md border border-bad/20">
          <div className="flex items-center gap-2 mb-2">
            <WarningCircle size={12} weight="fill" className="text-bad shrink-0" />
            <span className="text-[10px] tracking-wider uppercase text-bad font-semibold">Bottlenecks</span>
          </div>
          <ul className="space-y-1.5">
            {data.bottlenecks.map((b, i) => (
              <li key={i} className="flex items-start gap-2 text-[12px] text-text leading-relaxed">
                <span className="text-bad mt-1 shrink-0">-</span>
                {b}
              </li>
            ))}
          </ul>
        </div>
      )}

      {/* Suggestions */}
      {data.suggestions.length > 0 && (
        <div className="px-4 py-3 bg-ok/5 rounded-md border border-ok/20">
          <div className="flex items-center gap-2 mb-2">
            <Lightbulb size={12} weight="fill" className="text-ok shrink-0" />
            <span className="text-[10px] tracking-wider uppercase text-ok font-semibold">Suggestions</span>
          </div>
          <ul className="space-y-3">
            {data.suggestions.map((s, i) => (
              <li key={i}>
                <p className="text-[12px] text-text leading-relaxed">{s.description}</p>
                {s.sql && (
                  <div className="mt-1.5">
                    <div className="relative group">
                      <pre className="p-2.5 rounded-t bg-inset border border-line-soft border-b-0 font-mono text-[11px] leading-relaxed overflow-x-auto">
                        {highlightSql(s.sql)}
                      </pre>
                      <button
                        onClick={() => copySql(s.sql!, i)}
                        className="absolute top-1.5 right-1.5 opacity-0 group-hover:opacity-100 flex items-center gap-1 h-5 px-2 rounded bg-panel border border-line-soft text-text-3 hover:text-accent text-[9px] tracking-wider uppercase transition-all"
                      >
                        {copiedIdx === i ? <CheckCircle size={9} className="text-ok" /> : <Copy size={9} />}
                        {copiedIdx === i ? "Copied" : "Copy"}
                      </button>
                    </div>
                    <button
                      onClick={() => applySql(s.sql!, i)}
                      disabled={applyingIdx === i || appliedIdx.has(i)}
                      className={`w-full flex items-center justify-center gap-2 h-7 rounded-b border border-line-soft text-[10px] font-bold tracking-wider uppercase transition-all ${
                        appliedIdx.has(i)
                          ? "bg-ok/10 text-ok border-ok/30"
                          : "bg-panel hover:bg-accent-soft text-text-2 hover:text-accent hover:border-accent/30"
                      } disabled:cursor-default`}
                    >
                      {applyingIdx === i ? (
                        <CircleNotch size={11} className="animate-spin" />
                      ) : appliedIdx.has(i) ? (
                        <CheckCircle size={11} weight="fill" />
                      ) : (
                        <Play size={11} weight="fill" />
                      )}
                      {appliedIdx.has(i) ? "Applied" : "Apply"}
                    </button>
                  </div>
                )}
              </li>
            ))}
          </ul>
        </div>
      )}

      {data.bottlenecks.length === 0 && data.suggestions.length === 0 && (
        <div className="flex items-center gap-2 px-4 py-3 bg-ok/5 rounded-md border border-ok/20">
          <CheckCircle size={13} weight="fill" className="text-ok" />
          <span className="text-[12px] text-ok font-medium">This query plan looks efficient.</span>
        </div>
      )}

      {/* Re-analyze */}
      <div className="flex justify-center pt-1">
        <button
          onClick={analyze}
          disabled={loading}
          className="flex items-center gap-1.5 h-6 px-3 rounded text-text-3 hover:text-accent hover:bg-accent-soft text-[10px] tracking-wider uppercase transition-all"
        >
          <ArrowsOutSimple size={10} />
          Re-analyze
        </button>
      </div>
    </div>
  );
}

export function QueryPlanViewer({ result, sql, onClose, onApplySql }: QueryPlanViewerProps) {
  const rootNode = useMemo(() => parsePlan(result.plan_json), [result.plan_json]);
  const maxTime = useMemo(() => rootNode ? getMaxTime(rootNode) : 1, [rootNode]);
  const [tab, setTab] = useState<"plan" | "ai">("plan");

  function copyPlan() {
    navigator.clipboard.writeText(result.plan_json);
    toast.success("Plan JSON copied");
  }

  if (!rootNode) {
    return (
      <div className="h-full flex flex-col bg-inset border-t border-line animate-fade-in">
        <div className="shrink-0 flex items-center gap-3 px-4 h-9 border-b border-line-soft bg-panel">
          <TreeView size={12} className="text-accent" />
          <span className="font-semibold text-[12px] text-text">Query Plan</span>
          <div className="ml-auto">
            <button onClick={onClose} className="p-1 rounded text-text-3 hover:text-text hover:bg-hover transition-colors">
              <ArrowsOutSimple size={12} />
            </button>
          </div>
        </div>
        <div className="flex-1 p-4">
          <pre className="font-mono text-[11px] text-text-3 whitespace-pre-wrap">{result.plan_json}</pre>
        </div>
      </div>
    );
  }

  return (
    <div className="h-full flex flex-col bg-inset border-t border-line animate-fade-in">
      {/* Header */}
      <div className="shrink-0 flex items-center gap-3 px-4 h-9 border-b border-line-soft bg-panel">
        <TreeView size={12} className="text-accent" />
        <span className="font-semibold text-[12px] text-text">Query Plan</span>

        {result.execution_time_ms > 0 && (
          <div className="flex items-center gap-1.5 text-[10px] text-text-3">
            <Timer size={10} />
            <span className="tabular">{result.execution_time_ms.toFixed(2)}ms exec</span>
          </div>
        )}
        {result.planning_time_ms > 0 && (
          <div className="flex items-center gap-1.5 text-[10px] text-text-4">
            <Lightning size={10} />
            <span className="tabular">{result.planning_time_ms.toFixed(2)}ms plan</span>
          </div>
        )}

        {/* Tabs */}
        <div className="flex items-center border border-line-soft rounded overflow-hidden ml-3">
          <button
            onClick={() => setTab("plan")}
            className={`flex items-center gap-1 h-5 px-2.5 text-[9px] tracking-wider uppercase font-semibold transition-colors ${
              tab === "plan" ? "bg-accent-soft text-accent" : "text-text-4 hover:text-text"
            }`}
          >
            <TreeView size={10} /> Plan
          </button>
          <button
            onClick={() => setTab("ai")}
            className={`flex items-center gap-1 h-5 px-2.5 text-[9px] tracking-wider uppercase font-semibold transition-colors ${
              tab === "ai" ? "bg-accent-soft text-accent" : "text-text-4 hover:text-text"
            }`}
          >
            <Sparkle size={10} weight="fill" /> AI Insight
          </button>
        </div>

        <div className="ml-auto flex items-center gap-1.5">
          <button
            onClick={copyPlan}
            className="flex items-center gap-1.5 h-6 px-2.5 rounded text-text-3 hover:text-text hover:bg-hover transition-colors text-[10px] tracking-wider uppercase"
          >
            <Copy size={11} /> JSON
          </button>
          <button
            onClick={onClose}
            className="p-1 rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
            title="Close"
          >
            <ArrowsOutSimple size={12} />
          </button>
        </div>
      </div>

      {/* Body */}
      <div className="flex-1 overflow-auto min-h-0">
        {tab === "plan" ? (
          <div className="px-2 py-1">
            <NodeRow node={rootNode} depth={0} maxTime={maxTime} />
          </div>
        ) : (
          <div className="p-3">
            <AiInsight result={null} sql={sql} planJson={result.plan_json} onApplySql={onApplySql} />
          </div>
        )}
      </div>
    </div>
  );
}
