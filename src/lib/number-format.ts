export function toNumber(v: unknown): number | null {
  if (typeof v === "number") return Number.isFinite(v) ? v : null;
  if (typeof v !== "string" || v.trim() === "") return null;
  const n = Number(v);
  return Number.isFinite(n) ? n : null;
}

/**
 * Format with a report format string: number | integer | compact | percent | currency | currency:EUR.
 * Non-numeric values pass through unchanged.
 */
export function formatNumber(v: unknown, format?: string, compact = false): string {
  const n = toNumber(v);
  if (n === null) return v == null ? "" : String(v);
  const [kind, code] = (format ?? "number").split(":");
  const opts: Intl.NumberFormatOptions =
    kind === "integer"
      ? { maximumFractionDigits: 0 }
      : kind === "percent"
        ? { style: "percent", maximumFractionDigits: 1 }
        : kind === "currency"
          ? { style: "currency", currency: (code || "USD").toUpperCase() }
          : kind === "compact"
            ? { notation: "compact", maximumFractionDigits: 1 }
            : { maximumFractionDigits: 2 };
  if (compact) Object.assign(opts, { notation: "compact", minimumFractionDigits: 0, maximumFractionDigits: 1 });
  try {
    return new Intl.NumberFormat(undefined, opts).format(n);
  } catch {
    return n.toLocaleString();
  }
}

const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

/** Numbers compare numerically, text naturally ("item 2" < "item 10"), NULLs always last. */
export function compareCells(a: string | null, b: string | null): number {
  if (a === null || b === null) return a === b ? 0 : a === null ? 1 : -1;
  const na = toNumber(a);
  const nb = toNumber(b);
  return na !== null && nb !== null ? na - nb : collator.compare(a, b);
}
