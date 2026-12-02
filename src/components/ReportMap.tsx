import { useState, type MouseEvent } from "react";
import { geoEqualEarth, geoPath, type ExtendedFeature, type ExtendedFeatureCollection } from "d3-geo";
import { feature } from "topojson-client";
import countries110m from "world-atlas/countries-110m.json";
import type { ReportBlock } from "@/lib/types";
import { formatNumber, toNumber } from "@/lib/number-format";
import { ChartTooltip } from "./AiChart";

interface Hover {
  key: string;
  label: string;
  value: number | string | null;
  x: number;
  y: number;
  flipX: boolean;
  flipY: boolean;
}

const W = 800;
const H = 420;
const topo = countries110m as unknown as Parameters<typeof feature>[0];
const world = feature(topo, topo.objects.countries) as unknown as ExtendedFeatureCollection<
  ExtendedFeature<null, { name: string }>
>;
const projection = geoEqualEarth().fitSize([W, H], world);
const path = geoPath(projection);
const regionNames = new Intl.DisplayNames(["en"], { type: "region" });
const ALIASES: Record<string, string> = { "united states": "united states of america" };

// simplify: matches country names, ISO alpha-2, and ISO numeric codes; alpha-3 codes and
// names that differ from Natural Earth's spelling won't match. Add a lookup table if needed.
function countryKey(raw: string): string {
  const v = raw.trim();
  if (/^\d{1,3}$/.test(v)) return v.padStart(3, "0");
  let name = v;
  if (/^[A-Za-z]{2}$/.test(v)) {
    try {
      name = regionNames.of(v.toUpperCase()) ?? v;
    } catch {
      name = v;
    }
  }
  const lower = name.toLowerCase();
  return ALIASES[lower] ?? lower;
}

export default function ReportMap({ block }: { block: ReportBlock }) {
  const [hover, setHover] = useState<Hover | null>(null);
  const cols = block.columns ?? [];
  const rows = block.rows ?? [];
  const col = (key?: string) => (key ? cols.indexOf(key) : -1);
  const vi = col(block.value_key);
  const values = rows.map((r) => (vi >= 0 ? toNumber(r[vi]) : null));
  const nums = values.filter((v): v is number => v !== null);
  const max = nums.length ? Math.max(...nums) : 0;
  const min = nums.length ? Math.min(...nums) : 0;
  const fmt = (v: number | null) => (v === null ? "" : formatNumber(v, block.format));
  const points = block.mode === "points" || (!block.region_key && block.lat_key);

  const shaded = new Map<string, { label: string; value: number | null }>();
  let unmatched = 0;
  if (!points) {
    const ri = col(block.region_key ?? cols[0]);
    const byKey = new Map(
      rows.map((r, i) => [countryKey(String(r[ri] ?? "")), { label: String(r[ri] ?? ""), value: values[i] }]),
    );
    for (const f of world.features) {
      const hit = byKey.get(String(f.id)) ?? byKey.get(f.properties.name.toLowerCase());
      if (hit) shaded.set(String(f.id), hit);
    }
    unmatched = byKey.size - shaded.size;
  }
  const intensity = (v: number | null) => (v === null || max === min ? 0.6 : 0.15 + (0.85 * (v - min)) / (max - min));

  const li = col(block.label_key);
  const lat = col(block.lat_key);
  const lng = col(block.lng_key);
  const valueName = block.value_key ?? "value";

  const track = (key: string, label: string, value: Hover["value"]) => (e: MouseEvent) => {
    const r = e.currentTarget.closest("[data-map]")!.getBoundingClientRect();
    const x = e.clientX - r.left;
    const y = e.clientY - r.top;
    setHover({ key, label, value, x, y, flipX: x > r.width - 200, flipY: y > r.height - 80 });
  };

  return (
    <div className="h-full flex flex-col">
      <div data-map className="relative flex-1 min-h-0" onMouseLeave={() => setHover(null)}>
        <svg viewBox={`0 0 ${W} ${H}`} className="w-full h-full" role="img" aria-label={block.title}>
          {world.features.map((f, i) => {
            const hit = shaded.get(String(f.id));
            const key = `c:${f.id ?? i}`;
            const active = hover?.key === key;
            return (
              <path
                key={i}
                d={path(f) ?? ""}
                stroke={active ? "var(--color-accent-bright)" : "var(--color-line-strong)"}
                strokeWidth={active ? 1.2 : 0.5}
                fill={hit ? "var(--color-accent)" : active ? "var(--color-hover)" : "var(--color-panel-2)"}
                fillOpacity={hit ? Math.min(1, intensity(hit.value) + (active ? 0.15 : 0)) : 1}
                onMouseMove={track(key, f.properties.name, hit ? hit.value : points ? null : "No data")}
              />
            );
          })}
          {points &&
            rows.map((r, i) => {
              const x = toNumber(r[lng]);
              const y = toNumber(r[lat]);
              const xy = x === null || y === null ? null : projection([x, y]);
              if (!xy || xy.some((n) => !Number.isFinite(n))) return null;
              const v = values[i];
              const radius = v === null || max <= 0 ? 4 : 3 + 12 * Math.sqrt(Math.max(v, 0) / max);
              return (
                <circle
                  key={i}
                  cx={xy[0]}
                  cy={xy[1]}
                  r={radius}
                  fill="var(--color-accent)"
                  fillOpacity={hover?.key === `p:${i}` ? 0.9 : 0.55}
                  stroke="var(--color-accent-bright)"
                  onMouseMove={track(`p:${i}`, li >= 0 && r[li] ? String(r[li]) : `${r[lat]}, ${r[lng]}`, v)}
                />
              );
            })}
        </svg>
        {hover && (
          <div
            className="absolute pointer-events-none z-10"
            style={{
              left: hover.x,
              top: hover.y,
              transform: `translate(${hover.flipX ? "calc(-100% - 12px)" : "12px"}, ${hover.flipY ? "calc(-100% - 12px)" : "12px"})`,
            }}
          >
            <ChartTooltip
              active
              label={hover.label}
              format={block.format}
              payload={
                hover.value === null
                  ? []
                  : [{ name: valueName, value: hover.value as number, color: "var(--color-accent)" }]
              }
            />
          </div>
        )}
      </div>
      <div className="shrink-0 flex items-center justify-between pt-2 text-tiny text-text-4 font-mono">
        <span>{nums.length ? `${fmt(min)} – ${fmt(max)}` : ""}</span>
        {unmatched > 0 && (
          <span>
            {unmatched} region{unmatched === 1 ? "" : "s"} not matched
          </span>
        )}
      </div>
    </div>
  );
}
