import {
  ResponsiveContainer,
  BarChart,
  Bar,
  LineChart,
  Line,
  AreaChart,
  Area,
  PieChart,
  Pie,
  ScatterChart,
  Scatter,
  XAxis,
  YAxis,
  CartesianGrid,
  Tooltip,
  Legend,
} from "recharts";
import type { ChartSpec } from "@/lib/types";

export type { ChartSpec };

const PALETTE = [
  "var(--color-accent)",
  "#6db3c9",
  "#7dba6a",
  "#c779b5",
  "#d4956a",
  "#e8584d",
  "#a89e8a",
  "#f0b440",
];

function formatAxisValue(v: unknown): string {
  if (typeof v !== "number") return String(v ?? "");
  if (Math.abs(v) >= 1_000_000) return `${(v / 1_000_000).toFixed(1)}M`;
  if (Math.abs(v) >= 1_000) return `${(v / 1_000).toFixed(1)}K`;
  return v.toLocaleString();
}

function ChartTooltip({ active, payload, label }: {
  active?: boolean;
  payload?: { name: string; value: number; color: string }[];
  label?: string;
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
          {label}
        </div>
      )}
      {payload.map((p, i) => (
        <div key={i} style={{ fontFamily: "var(--font-mono)", fontSize: 12, color: "var(--color-text)", display: "flex", alignItems: "center", gap: 8 }}>
          <span style={{ width: 8, height: 8, borderRadius: 2, background: p.color, flexShrink: 0 }} />
          <span style={{ color: "var(--color-text-3)" }}>{p.name}</span>
          <span style={{ marginLeft: "auto", fontWeight: 600 }}>{formatAxisValue(p.value)}</span>
        </div>
      ))}
    </div>
  );
}

export function AiChart({
  spec,
  height,
}: {
  spec: ChartSpec;
  height?: number;
}) {
  const { chart_type, data, x_key, y_key, series } = spec;
  const keys = series?.length ? series : [{ key: y_key, label: y_key }];

  const numericData = data.map((d) => {
    const out: Record<string, unknown> = { ...d };
    for (const k of keys) {
      const v = out[k.key];
      if (typeof v === "string") {
        const n = Number(v);
        if (!isNaN(n)) out[k.key] = n;
      }
    }
    return out;
  });

  const hasLongLabels = numericData.some((d) => String(d[x_key] ?? "").length > 8);
  const manyItems = numericData.length > 6;
  const rotateLabels = hasLongLabels || manyItems;

  const common = {
    data: numericData,
    margin: { top: 4, right: 8, bottom: rotateLabels ? 40 : 4, left: 4 },
  };

  const axisProps = {
    tick: { fill: "var(--color-text-3)", fontSize: 11, fontFamily: "var(--font-mono)" },
    axisLine: false as const,
    tickLine: false as const,
  };

  const xAxisProps = {
    ...axisProps,
    dataKey: x_key,
    ...(rotateLabels
      ? { angle: -35, textAnchor: "end" as const, interval: 0, height: 50 }
      : {}),
  };

  const gridProps = {
    strokeDasharray: "3 3",
    stroke: "var(--color-line-soft)",
    strokeOpacity: 0.5,
    vertical: false,
  };

  const legendStyle = {
    wrapperStyle: { fontSize: 11, fontFamily: "var(--font-mono)", paddingTop: 8 },
  };

  return (
    <div style={height ? { height } : { width: "100%", height: "100%" }}>
      <ResponsiveContainer width="100%" height="100%">
        {chart_type === "bar" ? (
          <BarChart {...common}>
            <CartesianGrid {...gridProps} />
            <XAxis {...xAxisProps} />
            <YAxis {...axisProps} width={48} tickFormatter={formatAxisValue} />
            <Tooltip content={<ChartTooltip />} cursor={{ fill: "var(--color-accent)", opacity: 0.06 }} />
            {keys.length > 1 && <Legend {...legendStyle} />}
            {keys.map((k, i) => (
              <Bar
                key={k.key}
                dataKey={k.key}
                name={k.label}
                fill={PALETTE[i % PALETTE.length]}
                radius={[3, 3, 0, 0]}
                maxBarSize={48}
              />
            ))}
          </BarChart>
        ) : chart_type === "line" ? (
          <LineChart {...common}>
            <CartesianGrid {...gridProps} />
            <XAxis {...xAxisProps} />
            <YAxis {...axisProps} width={48} tickFormatter={formatAxisValue} />
            <Tooltip content={<ChartTooltip />} />
            {keys.length > 1 && <Legend {...legendStyle} />}
            {keys.map((k, i) => (
              <Line
                key={k.key}
                type="monotone"
                dataKey={k.key}
                name={k.label}
                stroke={PALETTE[i % PALETTE.length]}
                strokeWidth={2}
                dot={{ r: 2.5, fill: PALETTE[i % PALETTE.length], strokeWidth: 0 }}
                activeDot={{ r: 4, strokeWidth: 0 }}
              />
            ))}
          </LineChart>
        ) : chart_type === "area" ? (
          <AreaChart {...common}>
            <CartesianGrid {...gridProps} />
            <XAxis {...xAxisProps} />
            <YAxis {...axisProps} width={48} tickFormatter={formatAxisValue} />
            <Tooltip content={<ChartTooltip />} />
            {keys.length > 1 && <Legend {...legendStyle} />}
            {keys.map((k, i) => (
              <Area
                key={k.key}
                type="monotone"
                dataKey={k.key}
                name={k.label}
                stroke={PALETTE[i % PALETTE.length]}
                fill={PALETTE[i % PALETTE.length]}
                fillOpacity={0.12}
                strokeWidth={2}
              />
            ))}
          </AreaChart>
        ) : chart_type === "pie" ? (
          <PieChart>
            <Tooltip content={<ChartTooltip />} />
            <Pie
              data={numericData.map((d, i) => ({ ...d, fill: PALETTE[i % PALETTE.length] }))}
              dataKey={y_key}
              nameKey={x_key}
              cx="50%"
              cy="50%"
              outerRadius="75%"
              innerRadius="40%"
              strokeWidth={2}
              stroke="var(--color-inset)"
              paddingAngle={2}
              label={({ cx, cy, midAngle, outerRadius, name, percent }: any) => {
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
        ) : (
          <ScatterChart {...common}>
            <CartesianGrid {...gridProps} />
            <XAxis dataKey={x_key} {...axisProps} name={x_key} />
            <YAxis dataKey={y_key} {...axisProps} width={48} name={y_key} tickFormatter={formatAxisValue} />
            <Tooltip content={<ChartTooltip />} />
            <Scatter
              data={numericData.map((d, i) => ({ ...d, fill: PALETTE[i % PALETTE.length] }))}
              fill={PALETTE[0]}
            />
          </ScatterChart>
        )}
      </ResponsiveContainer>
    </div>
  );
}
