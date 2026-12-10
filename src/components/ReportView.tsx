import { lazy, Suspense, useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import {
  ArrowClockwise,
  CaretDown,
  CaretUp,
  ChartBar,
  CircleNotch,
  GlobeHemisphereWest,
  GridFour,
  Notebook,
  Table,
  Trash,
  Warning,
} from "@phosphor-icons/react";
import { Line, LineChart, ResponsiveContainer } from "recharts";
import { toast } from "sonner";
import type { ReportBlock, ReportFilter, ReportRow, ReportSummary, ReportWidth } from "@/lib/types";
import { reportDelete, reportGet, reportList, reportRun } from "@/lib/commands";
import { compareCells, formatNumber, toNumber } from "@/lib/number-format";
import { highlightSql } from "@/lib/sql-highlight";
import { openReportTab, useStore } from "@/lib/store";
import { AiChart } from "./AiChart";
import { Fmt } from "./AiPanel";
import { Select } from "./Select";
import { DatePicker } from "./DatePicker";

const ReportMap = lazy(() => import("./ReportMap"));

// Container-query spans so layout follows the tab's width, not the window's.
const SPAN: Record<ReportWidth, string> = {
  full: "col-span-12",
  two_thirds: "col-span-12 @4xl:col-span-8",
  half: "col-span-12 @2xl:col-span-6",
  third: "col-span-12 @2xl:col-span-6 @4xl:col-span-4",
  quarter: "col-span-6 @4xl:col-span-3",
};

function colIndex(block: ReportBlock, key?: string) {
  return key ? (block.columns ?? []).indexOf(key) : -1;
}

/** Rows shown when the block hit the server-side row limit, so its result is incomplete. */
function partialRows(block: ReportBlock) {
  const shown = block.rows?.length ?? 0;
  return (block.total_rows ?? 0) > shown ? shown : null;
}

function PartialNote({ shown, className }: { shown: number; className: string }) {
  return <div className={`text-tiny text-warn ${className}`}>Partial: only the first {shown} rows were used</div>;
}

function Card({
  title,
  icon,
  sql,
  fill,
  partial,
  action,
  children,
}: {
  title?: string;
  icon: ReactNode;
  sql?: string;
  fill?: boolean;
  partial?: number | null;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className={`rounded border border-line bg-inset overflow-hidden flex flex-col ${fill ? "h-full" : ""}`}>
      <div className="shrink-0 flex items-center justify-between gap-2 px-3 h-8 bg-panel-2 border-b border-line-soft">
        <span className="label-eyebrow text-accent/80 flex items-center gap-2 truncate">
          {icon} {title}
        </span>
        {action}
      </div>
      <div className="flex-1 min-h-0">{children}</div>
      {partial != null && (
        <PartialNote shown={partial} className="shrink-0 px-3 h-7 flex items-center border-t border-line-soft" />
      )}
      {sql && (
        <details className="shrink-0 border-t border-line-soft">
          <summary className="px-3 h-7 flex items-center text-tiny text-text-4 hover:text-text-2 cursor-pointer select-none uppercase tracking-wider">
            SQL
          </summary>
          <pre className="px-3 pb-3 font-mono text-small whitespace-pre-wrap selectable">{highlightSql(sql)}</pre>
        </details>
      )}
    </section>
  );
}

function Kpi({ block }: { block: ReportBlock }) {
  const rows = block.rows ?? [];
  const cols = block.columns ?? [];
  const cur = rows[rows.length - 1] ?? [];
  let vi = colIndex(block, block.value_key);
  if (vi < 0) vi = cols.findIndex((c, i) => c !== block.x_key && toNumber(cur[i]) !== null);
  const value = toNumber(cur[vi]);
  const ci = colIndex(block, block.compare_key);
  const trend = !!block.x_key && rows.length > 1;
  const previous = ci >= 0 ? toNumber(cur[ci]) : trend ? toNumber(rows[rows.length - 2][vi]) : null;
  const delta = value !== null && previous ? (value - previous) / Math.abs(previous) : null;
  const good = delta !== null && (block.lower_is_better ? delta < 0 : delta > 0);
  const ti = colIndex(block, block.target_key);
  const target = ti >= 0 ? toNumber(cur[ti]) : null;
  const progress = value !== null && target ? value / target : null;
  const xi = colIndex(block, block.x_key);
  const partial = partialRows(block);

  return (
    <div className="h-full rounded border border-line bg-inset p-4 flex flex-col gap-1 min-h-[112px]">
      <span className="label-eyebrow text-text-3 truncate">{block.title}</span>
      <span className="text-[26px] leading-tight font-semibold text-text tabular truncate">
        {value === null ? "—" : formatNumber(value, block.format)}
      </span>
      {delta !== null && (
        <span className={`text-small font-mono ${delta === 0 ? "text-text-3" : good ? "text-ok" : "text-bad"}`}>
          {delta > 0 ? "▲" : delta < 0 ? "▼" : "■"} {formatNumber(Math.abs(delta), "percent")}
          <span className="text-text-4"> {block.compare_label ?? "vs previous"}</span>
        </span>
      )}
      {progress !== null && (
        <div className="mt-1">
          <div className="h-1.5 rounded bg-panel-2 overflow-hidden">
            <div className="h-full bg-accent" style={{ width: `${Math.min(progress, 1) * 100}%` }} />
          </div>
          <span className="text-tiny text-text-4 font-mono">
            {formatNumber(progress, "percent")} of {formatNumber(target, block.format)}
          </span>
        </div>
      )}
      {trend && xi >= 0 && (
        <div className="h-10 mt-auto -mx-1">
          <ResponsiveContainer width="100%" height="100%">
            <LineChart data={rows.map((r) => ({ x: r[xi], y: toNumber(r[vi]) }))}>
              <Line
                type="monotone"
                dataKey="y"
                stroke="var(--color-accent)"
                strokeWidth={1.5}
                dot={false}
                isAnimationActive={false}
              />
            </LineChart>
          </ResponsiveContainer>
        </div>
      )}
      {partial !== null && <PartialNote shown={partial} className="mt-1" />}
    </div>
  );
}

function DataTable({ block }: { block: ReportBlock }) {
  const cols = block.columns ?? [];
  const formats = block.column_formats ?? {};
  const [sort, setSort] = useState<{ col: number; desc: boolean } | null>(null);
  const rows = useMemo(() => {
    const all = block.rows ?? [];
    if (!sort) return all;
    const dir = sort.desc ? -1 : 1;
    return [...all].sort((a, b) => {
      const av = a[sort.col];
      const bv = b[sort.col];
      return av === null || bv === null ? compareCells(av, bv) : dir * compareCells(av, bv);
    });
  }, [block.rows, sort]);
  const cycle = (col: number) =>
    setSort((s) => (s?.col !== col ? { col, desc: false } : s.desc ? null : { col, desc: true }));
  return (
    <div className="max-h-[480px] overflow-auto">
      <table className="w-full border-collapse font-mono text-small selectable">
        <thead className="sticky top-0 bg-panel">
          <tr>
            {cols.map((c, i) => {
              const on = sort?.col === i;
              return (
                <th
                  key={i}
                  aria-sort={on ? (sort.desc ? "descending" : "ascending") : "none"}
                  className="font-medium px-0 h-7 border-b border-line-soft whitespace-nowrap"
                >
                  <button
                    type="button"
                    onClick={() => cycle(i)}
                    className={`w-full h-7 px-3 flex items-center gap-1.5 hover:text-text transition-colors ${formats[c] ? "justify-end" : ""} ${on ? "text-text" : "text-text-3"}`}
                  >
                    {c}
                    {on && (
                      <span className="text-accent shrink-0">
                        {sort.desc ? <CaretDown size={9} weight="bold" /> : <CaretUp size={9} weight="bold" />}
                      </span>
                    )}
                  </button>
                </th>
              );
            })}
          </tr>
        </thead>
        <tbody>
          {rows.map((row, ri) => (
            <tr key={ri} className="border-b border-line-soft last:border-0 hover:bg-hover">
              {row.map((v, ci) => (
                <td
                  key={ci}
                  className={`px-3 py-1 whitespace-nowrap ${v === null ? "text-text-4 italic" : "text-text"} ${formats[cols[ci]] ? "text-right tabular" : ""}`}
                >
                  {v === null ? "NULL" : formats[cols[ci]] ? formatNumber(v, formats[cols[ci]]) : v}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
      {rows.length === 0 && <div className="p-3 text-small text-text-4">No rows</div>}
    </div>
  );
}

function Pivot({ block, heatmap }: { block: ReportBlock; heatmap: boolean }) {
  const rows = block.rows ?? [];
  const ri = colIndex(block, block.row_key ?? block.columns?.[0]);
  const ci = colIndex(block, block.column_key ?? block.columns?.[1]);
  const vi = colIndex(block, block.value_key ?? block.columns?.[2]);
  const rowKeys = [...new Set(rows.map((r) => r[ri] ?? "NULL"))];
  const colKeys = [...new Set(rows.map((r) => r[ci] ?? "NULL"))];
  const cells = new Map<string, number>();
  for (const r of rows) {
    const k = `${r[ri] ?? "NULL"}\u0000${r[ci] ?? "NULL"}`;
    cells.set(k, (cells.get(k) ?? 0) + (toNumber(r[vi]) ?? 0));
  }
  const all = [...cells.values()];
  const min = Math.min(...all);
  const max = Math.max(...all);
  const shade = (v: number) =>
    `color-mix(in srgb, var(--color-accent) ${max === min ? 50 : Math.round(8 + (72 * (v - min)) / (max - min))}%, transparent)`;
  const sum = (pick: (k: string) => boolean) => [...cells].reduce((t, [k, v]) => (pick(k) ? t + v : t), 0);
  const fmt = (v: number) => formatNumber(v, block.format);
  const th = "font-medium text-text-3 px-3 h-7 border-b border-line-soft whitespace-nowrap";

  return (
    <div className="max-h-[480px] overflow-auto">
      <table className="w-full border-collapse font-mono text-small selectable">
        <thead className="sticky top-0 bg-panel">
          <tr>
            <th className={`${th} text-left`}>{block.row_key}</th>
            {colKeys.map((c) => (
              <th key={c} className={`${th} text-right`}>
                {c}
              </th>
            ))}
            {!heatmap && <th className={`${th} text-right text-text-2`}>Total</th>}
          </tr>
        </thead>
        <tbody>
          {rowKeys.map((r) => (
            <tr key={r} className="border-b border-line-soft">
              <td className="px-3 py-1 text-text-2 whitespace-nowrap">{r}</td>
              {colKeys.map((c) => {
                const v = cells.get(`${r}\u0000${c}`);
                return (
                  <td
                    key={c}
                    className="px-3 py-1 text-right tabular text-text whitespace-nowrap"
                    style={heatmap && v !== undefined ? { background: shade(v) } : undefined}
                  >
                    {v === undefined ? "" : fmt(v)}
                  </td>
                );
              })}
              {!heatmap && (
                <td className="px-3 py-1 text-right tabular text-text-2 whitespace-nowrap">
                  {fmt(sum((k) => k.startsWith(`${r}\u0000`)))}
                </td>
              )}
            </tr>
          ))}
          {!heatmap && (
            <tr className="bg-panel">
              <td className="px-3 py-1 text-text-2">Total</td>
              {colKeys.map((c) => (
                <td key={c} className="px-3 py-1 text-right tabular text-text-2">
                  {fmt(sum((k) => k.endsWith(`\u0000${c}`)))}
                </td>
              ))}
              <td className="px-3 py-1 text-right tabular text-text">{fmt(sum(() => true))}</td>
            </tr>
          )}
        </tbody>
      </table>
    </div>
  );
}

export function Block({ block, action }: { block: ReportBlock; action?: ReactNode }) {
  if (block.type === "markdown") return <Fmt content={block.text ?? ""} />;
  if (block.error) {
    return (
      <Card
        icon={<Warning size={10} weight="fill" />}
        title={block.title || "Query failed"}
        sql={block.sql}
        fill
        action={action}
      >
        <div className="p-3 font-mono text-small text-bad whitespace-pre-wrap">{block.error}</div>
      </Card>
    );
  }
  if (block.type === "kpi") return <Kpi block={block} />;
  if (block.type === "table") {
    return (
      <Card
        icon={<Table size={10} weight="fill" />}
        title={block.title || "Results"}
        sql={block.sql}
        fill
        partial={partialRows(block)}
        action={action}
      >
        <DataTable block={block} />
      </Card>
    );
  }
  if (block.type === "pivot" || block.type === "heatmap") {
    return (
      <Card
        icon={<GridFour size={10} weight="fill" />}
        title={block.title}
        sql={block.sql}
        fill
        partial={partialRows(block)}
        action={action}
      >
        <Pivot block={block} heatmap={block.type === "heatmap"} />
      </Card>
    );
  }
  if (block.type === "map") {
    return (
      <Card
        icon={<GlobeHemisphereWest size={10} weight="fill" />}
        title={block.title}
        sql={block.sql}
        fill
        partial={partialRows(block)}
        action={action}
      >
        <div className="p-3 h-96">
          <Suspense fallback={null}>
            <ReportMap block={block} />
          </Suspense>
        </div>
      </Card>
    );
  }
  const cols = block.columns ?? [];
  const data = (block.rows ?? []).map((r) => Object.fromEntries(cols.map((c, i) => [c, r[i]])));
  return (
    <Card
      icon={<ChartBar size={10} weight="fill" />}
      title={block.title}
      sql={block.sql}
      fill
      partial={partialRows(block)}
      action={action}
    >
      <div className="p-3 h-72">
        {data.length ? (
          <AiChart
            spec={{
              chart_type: block.chart_type ?? "bar",
              title: block.title ?? "",
              data,
              x_key: block.x_key ?? cols[0],
              y_key: block.y_key ?? cols[1],
              series: block.series,
              stacked: block.stacked,
              format: block.format,
            }}
          />
        ) : (
          <div className="h-full flex items-center justify-center text-small text-text-4">No rows</div>
        )}
      </div>
    </Card>
  );
}

function FilterInput({
  filter,
  value,
  onChange,
  onCommit,
}: {
  filter: ReportFilter;
  value: string;
  onChange: (v: string) => void;
  onCommit: (v: string) => void;
}) {
  if (filter.type === "select") {
    return (
      <Select
        value={value}
        onChange={onCommit}
        options={[{ value: "", label: "All" }, ...(filter.options ?? [])]}
        placeholder="All"
        className="form-input w-44"
        ariaLabel={filter.label ?? filter.name}
      />
    );
  }
  if (filter.type === "date") {
    return (
      <DatePicker
        value={value}
        onChange={onCommit}
        className="form-input w-40"
        ariaLabel={filter.label ?? filter.name}
      />
    );
  }
  return (
    <input
      type={filter.type === "number" ? "number" : "text"}
      value={value}
      aria-label={filter.label ?? filter.name}
      onChange={(e) => onChange(e.target.value)}
      onBlur={(e) => onCommit(e.target.value)}
      onKeyDown={(e) => e.key === "Enter" && onCommit(e.currentTarget.value)}
      className="form-input w-40"
    />
  );
}

export function ReportView({ reportId, rev }: { reportId: string; rev?: number }) {
  const [report, setReport] = useState<ReportRow | null>(null);
  const [values, setValues] = useState<Record<string, string>>({});
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    reportGet(reportId)
      .then((r) => {
        if (cancelled) return;
        setReport(r);
        setValues(r.filter_values ?? {});
      })
      .catch((e) => !cancelled && setError(String(e)));
    return () => {
      cancelled = true;
    };
  }, [reportId, rev]);

  const run = useCallback(
    (next: Record<string, string>) => {
      setRunning(true);
      reportRun(reportId, next)
        .then((r) => {
          setReport(r);
          setValues(r.filter_values ?? {});
        })
        .catch((e) => toast.error(`Refresh failed: ${e}`))
        .finally(() => setRunning(false));
    },
    [reportId],
  );

  if (error) return <div className="p-6 text-small text-bad">{error}</div>;
  if (!report) return null;

  const filters = report.result.filters ?? [];
  const valueOf = (f: ReportFilter) => values[f.name] ?? f.default ?? "";
  const commit = (f: ReportFilter, v: string) => {
    const next = { ...values, [f.name]: v };
    setValues(next);
    if (v !== (report.filter_values?.[f.name] ?? f.default ?? "")) run(next);
  };

  return (
    <div className="h-full flex flex-col bg-bg overflow-hidden">
      <div className="shrink-0 flex items-center gap-3 px-5 h-10 border-b border-line-soft bg-panel">
        <h1 className="text-body font-semibold text-text truncate">{report.title}</h1>
        <span className="text-tiny text-text-4 font-mono shrink-0">
          {report.result.refreshed_at ? `Updated ${new Date(report.result.refreshed_at).toLocaleString()}` : ""}
        </span>
        <button
          onClick={() => run(values)}
          disabled={running}
          className="ml-auto flex items-center gap-1.5 h-7 px-2.5 rounded border border-line text-small text-text-2 hover:text-text hover:bg-hover transition-colors disabled:opacity-50"
        >
          {running ? <CircleNotch size={12} className="animate-spin" /> : <ArrowClockwise size={12} weight="bold" />}
          Refresh
        </button>
      </div>
      {filters.length > 0 && (
        <div className="shrink-0 flex flex-wrap items-center gap-x-4 gap-y-1.5 px-5 py-1.5 min-h-10 border-b border-line-soft bg-panel">
          {filters.map((f) => (
            <label key={f.name} className="flex items-center gap-2">
              <span className="label-eyebrow text-text-3">{f.label ?? f.name}</span>
              <FilterInput
                filter={f}
                value={valueOf(f)}
                onChange={(v) => setValues((s) => ({ ...s, [f.name]: v }))}
                onCommit={(v) => commit(f, v)}
              />
            </label>
          ))}
        </div>
      )}
      <div className="flex-1 min-h-0 overflow-auto">
        <div className="max-w-[1400px] mx-auto px-6 py-5 flex flex-col gap-4">
          <div className={`@container transition-opacity ${running ? "opacity-60" : ""}`}>
            <div className="grid grid-cols-12 gap-4">
              {(report.result.blocks ?? []).map((b, i) => (
                <div key={b.id ?? i} className={SPAN[b.width ?? (b.type === "kpi" ? "quarter" : "full")] ?? SPAN.full}>
                  <Block block={b} />
                </div>
              ))}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

export function ReportsList() {
  const connectionId = useStore((s) => s.activeConnectionId);
  const [reports, setReports] = useState<ReportSummary[] | null>(null);

  useEffect(() => {
    if (connectionId)
      reportList(connectionId)
        .then(setReports)
        .catch((e) => toast.error(String(e)));
  }, [connectionId]);

  const remove = async (r: ReportSummary) => {
    if (!window.confirm(`Delete report "${r.title}"?`)) return;
    try {
      await reportDelete(r.id);
      setReports((list) => list?.filter((x) => x.id !== r.id) ?? null);
      const tabId = `report-${r.id}`;
      if (useStore.getState().tabs.some((t) => t.id === tabId)) useStore.getState().removeTab(tabId);
    } catch (e) {
      toast.error(`Delete failed: ${e}`);
    }
  };

  return (
    <div className="h-full overflow-auto bg-bg">
      <div className="max-w-3xl mx-auto px-6 py-5 flex flex-col gap-2">
        <h1 className="text-body-lg font-semibold text-text mb-2">Reports</h1>
        {reports?.length === 0 && (
          <p className="text-small text-text-3">
            No reports yet. Ask the AI assistant to build one, e.g. "make a sales report for the last 90 days".
          </p>
        )}
        {reports?.map((r) => (
          <div
            key={r.id}
            className="group flex items-center gap-3 px-3 h-10 rounded border border-line bg-inset hover:bg-hover transition-colors"
          >
            <button
              onClick={() => openReportTab(r.id, r.title)}
              className="flex-1 min-w-0 flex items-center gap-2 text-left h-full"
            >
              <Notebook size={14} weight="duotone" className="text-accent shrink-0" />
              <span className="text-body text-text truncate">{r.title}</span>
              <span className="ml-auto text-tiny text-text-4 font-mono shrink-0">
                {new Date(r.updated_at).toLocaleDateString()}
              </span>
            </button>
            <button
              onClick={() => remove(r)}
              className="p-1 rounded text-text-4 hover:text-bad opacity-0 group-hover:opacity-100 focus:opacity-100 transition"
              title="Delete report"
              aria-label={`Delete report ${r.title}`}
            >
              <Trash size={13} />
            </button>
          </div>
        ))}
      </div>
    </div>
  );
}
