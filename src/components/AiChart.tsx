import {
  ResponsiveContainer,
  ComposedChart,
  Bar,
  Line,
  Area,
  FunnelChart,
  Funnel,
  LabelList,
  PieChart,
  Pie,
  ScatterChart,
  Scatter,
  XAxis,
  YAxis,
  CartesianGrid,
  Tooltip,
  Legend,
  type PieLabelRenderProps,
} from "recharts";
import type { ChartSeries, ChartSpec } from "@/lib/types";
import { formatNumber } from "@/lib/number-format";

export type { ChartSpec };

const PALETTE = ["var(--color-accent)", "#6db3c9", "#7dba6a", "#c779b5", "#d4956a", "#e8584d", "#a89e8a", "#f0b440"];

// Dates, or timestamps as rendered by the backend (optional fraction and zone).
const DATE_LABEL = /^\d{4}-\d{2}-\d{2}(?:[ T]\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?(?: ?(?:UTC|Z|[+-]\d{2}(?::?\d{2})?))?)?$/;
const MIDNIGHT_LABEL = /^\d{4}-\d{2}-\d{2}(?:[ T]00:00(?::00(?:\.0+)?)?(?: ?(?:UTC|Z|[+-]\d{2}(?::?\d{2})?))?)?$/;

function formatAxisValue(v: unknown): string {
  if (typeof v !== "number") return String(v ?? "");
  if (Math.abs(v) >= 1_000_000) return `${(v / 1_000_000).toFixed(1)}M`;
  if (Math.abs(v) >= 1_000) return `${(v / 1_000).toFixed(1)}K`;
  return v.toLocaleString();
}

export function ChartTooltip({
  active,
  payload,
  label,
  format,
  plainKeys,
  formatLabel,
}: {
  active?: boolean;
  payload?: { name: string; value: number; color: string; dataKey?: unknown }[];
  label?: string;
  format?: string;
  plainKeys?: Set<string>;
  formatLabel?: (v: unknown) => string;
}) {
  if (!active || !payload?.length) return null;
  return (
    <div
      style={{
        background: "var(--color-panel)",
        border: "1px solid var(--color-line)",
        borderRadius: 6,
        padding: "8px 12px",
        boxShadow: "0 8px 24px rgba(0,0,0,0.4)",
      }}
    >
      {label && (
        <div style={{ fontFamily: "var(--font-mono)", fontSize: 12, color: "var(--color-text-2)", marginBottom: 4 }}>
          {formatLabel ? formatLabel(label) : label}
        </div>
      )}
      {payload.map((p, i) => (
        <div
          key={i}
          style={{
            fontFamily: "var(--font-mono)",
            fontSize: 12,
            color: "var(--color-text)",
            display: "flex",
            alignItems: "center",
            gap: 8,
          }}
        >
          <span style={{ width: 8, height: 8, borderRadius: 2, background: p.color, flexShrink: 0 }} />
          <span style={{ color: "var(--color-text-3)" }}>{p.name}</span>
          <span style={{ marginLeft: "auto", fontWeight: 600 }}>
            {format && !plainKeys?.has(String(p.dataKey)) ? formatNumber(p.value, format) : formatAxisValue(p.value)}
          </span>
        </div>
      ))}
    </div>
  );
}

function seriesKind(chartType: ChartSpec["chart_type"], s: ChartSeries, i: number): "bar" | "line" | "area" {
  if (chartType === "combo") return s.type ?? (i === 0 ? "bar" : "line");
  return chartType === "line" ? "line" : chartType === "area" ? "area" : "bar";
}

export function AiChart({ spec, height }: { spec: ChartSpec; height?: number }) {
  const { chart_type, data, x_key, y_key, series, stacked, format } = spec;
  const keys = series?.length ? series : [{ key: y_key, label: y_key }];
  const fmtAxis = (v: unknown) => (format ? formatNumber(v, format, true) : formatAxisValue(v));

  const numericData = data.map((d) => {
    const out: Record<string, unknown> = { ...d };
    for (const k of [...keys, { key: y_key }]) {
      const v = out[k.key];
      if (typeof v === "string") {
        const n = Number(v);
        if (!isNaN(n)) out[k.key] = n;
      }
    }
    return out;
  });

  const horizontal = chart_type === "horizontal_bar";
  const labels = numericData.map((d) => String(d[x_key] ?? ""));
  const dateLabels = labels.length > 0 && labels.every((l) => DATE_LABEL.test(l));
  const withTime = dateLabels && !labels.every((l) => MIDNIGHT_LABEL.test(l));
  const monthly = dateLabels && !withTime && labels.every((l) => l.slice(8, 10) === "01");
  const fewItems = labels.length <= 12;
  const rotateLabels = !horizontal && !dateLabels && fewItems && labels.some((l) => l.length > 8);
  const fmtDate = (v: unknown, withYear: boolean) => {
    const s = String(v);
    const day = new Date(`${s.slice(0, 10)}T00:00:00Z`).toLocaleDateString(undefined, {
      timeZone: "UTC",
      month: "short",
      ...(monthly ? { year: "numeric" } : { day: "numeric", ...(withYear ? { year: "numeric" } : {}) }),
    });
    return withTime ? `${day} ${s.slice(11, 16)}` : day;
  };
  const fmtX = dateLabels ? (v: unknown) => fmtDate(v, false) : undefined;

  // A series far smaller than the largest (e.g. order count next to revenue) gets its own right axis.
  const peakOf = (key: string) => Math.max(0, ...numericData.map((d) => Math.abs(Number(d[key])) || 0));
  const peak = Math.max(0, ...keys.map((k) => peakOf(k.key)));
  const rightKeys = new Set(
    !horizontal && !stacked && keys.length > 1 ? keys.filter((k) => peakOf(k.key) * 20 < peak).map((k) => k.key) : [],
  );
  const tooltip = (
    <ChartTooltip
      format={format}
      plainKeys={rightKeys}
      formatLabel={dateLabels ? (v) => fmtDate(v, true) : undefined}
    />
  );

  const axisProps = {
    tick: { fill: "var(--color-text-3)", fontSize: 11, fontFamily: "var(--font-mono)" },
    axisLine: false as const,
    tickLine: false as const,
  };

  const xAxisProps = {
    ...axisProps,
    dataKey: x_key,
    tickFormatter: fmtX,
    interval: fewItems ? 0 : ("preserveStartEnd" as const),
    minTickGap: 16,
    ...(rotateLabels ? { angle: -35, textAnchor: "end" as const, height: 50 } : {}),
  };

  const legendStyle = {
    wrapperStyle: { fontSize: 11, fontFamily: "var(--font-mono)", paddingTop: 8 },
  };

  const color = (i: number) => PALETTE[i % PALETTE.length];
  const stackId = stacked ? "stack" : undefined;

  return (
    <div style={height ? { height } : { width: "100%", height: "100%" }}>
      <ResponsiveContainer width="100%" height="100%">
        {chart_type === "pie" ? (
          <PieChart>
            <Tooltip content={tooltip} />
            <Pie
              data={numericData.map((d, i) => ({ ...d, fill: color(i) }))}
              dataKey={y_key}
              nameKey={x_key}
              cx="50%"
              cy="50%"
              outerRadius="75%"
              innerRadius="40%"
              strokeWidth={2}
              stroke="var(--color-inset)"
              paddingAngle={2}
              label={({ cx, cy, midAngle = 0, outerRadius, name, percent }: PieLabelRenderProps) => {
                const RADIAN = Math.PI / 180;
                const radius = Number(outerRadius) + 16;
                const x = Number(cx) + radius * Math.cos(-midAngle * RADIAN);
                const y = Number(cy) + radius * Math.sin(-midAngle * RADIAN);
                return (
                  <text
                    x={x}
                    y={y}
                    textAnchor={x > Number(cx) ? "start" : "end"}
                    dominantBaseline="central"
                    style={{ fontSize: 11, fontFamily: "var(--font-mono)", fill: "var(--color-text-3)" }}
                  >
                    {`${name ?? ""} ${((percent ?? 0) * 100).toFixed(0)}%`}
                  </text>
                );
              }}
              labelLine={false}
            />
          </PieChart>
        ) : chart_type === "funnel" ? (
          <FunnelChart margin={{ top: 4, right: 120, bottom: 4, left: 4 }}>
            <Tooltip content={tooltip} />
            <Funnel
              data={numericData.map((d, i) => ({ ...d, fill: color(i) }))}
              dataKey={y_key}
              nameKey={x_key}
              isAnimationActive={false}
            >
              <LabelList
                position="right"
                dataKey={x_key}
                stroke="none"
                style={{ fontSize: 11, fontFamily: "var(--font-mono)", fill: "var(--color-text-3)" }}
              />
            </Funnel>
          </FunnelChart>
        ) : chart_type === "scatter" ? (
          <ScatterChart data={numericData} margin={{ top: 4, right: 8, bottom: 4, left: 4 }}>
            <CartesianGrid strokeDasharray="3 3" stroke="var(--color-line-soft)" strokeOpacity={0.5} vertical={false} />
            <XAxis dataKey={x_key} {...axisProps} name={x_key} />
            <YAxis dataKey={y_key} {...axisProps} width={56} name={y_key} tickFormatter={fmtAxis} />
            <Tooltip content={tooltip} />
            <Scatter data={numericData.map((d, i) => ({ ...d, fill: color(i) }))} fill={PALETTE[0]} />
          </ScatterChart>
        ) : (
          <ComposedChart
            data={numericData}
            layout={horizontal ? "vertical" : "horizontal"}
            margin={{ top: 4, right: 8, bottom: rotateLabels ? 40 : 4, left: 4 }}
          >
            <CartesianGrid
              strokeDasharray="3 3"
              stroke="var(--color-line-soft)"
              strokeOpacity={0.5}
              vertical={horizontal}
              horizontal={!horizontal}
            />
            {horizontal ? (
              <>
                <XAxis type="number" {...axisProps} tickFormatter={fmtAxis} />
                <YAxis type="category" dataKey={x_key} {...axisProps} width={120} interval={0} />
              </>
            ) : (
              <>
                <XAxis {...xAxisProps} />
                <YAxis {...axisProps} width={56} tickFormatter={fmtAxis} />
                {rightKeys.size > 0 && (
                  <YAxis
                    yAxisId="right"
                    orientation="right"
                    {...axisProps}
                    width={44}
                    tickFormatter={formatAxisValue}
                  />
                )}
              </>
            )}
            <Tooltip content={tooltip} cursor={{ fill: "var(--color-accent)", opacity: 0.06 }} />
            {keys.length > 1 && <Legend {...legendStyle} />}
            {keys.map((k, i) => {
              const kind = seriesKind(chart_type, k, i);
              const yAxisId = rightKeys.has(k.key) ? "right" : 0;
              const name = rightKeys.has(k.key) ? `${k.label} (right axis)` : k.label;
              if (kind === "line") {
                return (
                  <Line
                    key={k.key}
                    type="monotone"
                    dataKey={k.key}
                    name={name}
                    yAxisId={yAxisId}
                    stroke={color(i)}
                    strokeWidth={2}
                    dot={{ r: 2.5, fill: color(i), strokeWidth: 0 }}
                    activeDot={{ r: 4, strokeWidth: 0 }}
                  />
                );
              }
              if (kind === "area") {
                return (
                  <Area
                    key={k.key}
                    type="monotone"
                    dataKey={k.key}
                    name={name}
                    yAxisId={yAxisId}
                    stackId={stackId}
                    stroke={color(i)}
                    fill={color(i)}
                    fillOpacity={0.12}
                    strokeWidth={2}
                  />
                );
              }
              return (
                <Bar
                  key={k.key}
                  dataKey={k.key}
                  name={name}
                  yAxisId={yAxisId}
                  stackId={stackId}
                  fill={color(i)}
                  radius={stacked ? 0 : horizontal ? [0, 3, 3, 0] : [3, 3, 0, 0]}
                  maxBarSize={48}
                />
              );
            })}
          </ComposedChart>
        )}
      </ResponsiveContainer>
    </div>
  );
}
