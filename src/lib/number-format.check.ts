// Run: node src/lib/number-format.check.ts
import assert from "node:assert/strict";
import { compareCells, formatNumber, toNumber } from "./number-format.ts";

const fmt = (v: number, f?: string, compact?: boolean) =>
  new Intl.NumberFormat(
    undefined,
    f === "percent"
      ? { style: "percent", maximumFractionDigits: 1 }
      : compact
        ? { notation: "compact", maximumFractionDigits: 1 }
        : { maximumFractionDigits: 2 },
  ).format(v);

assert.equal(toNumber(" 12.5 "), 12.5);
assert.equal(toNumber(""), null);
assert.equal(toNumber("abc"), null);
assert.equal(toNumber(Infinity), null);
assert.equal(formatNumber("0.125", "percent"), fmt(0.125, "percent"));
assert.equal(formatNumber(1234.567), fmt(1234.567));
assert.equal(formatNumber(1_500_000, "number", true), fmt(1_500_000, "number", true));
assert.match(formatNumber(9.5, "currency:eur"), /€/);
assert.equal(formatNumber(3, "currency:NOPE"), (3).toLocaleString());
assert.equal(formatNumber("north", "currency"), "north");
assert.equal(formatNumber(null), "");
assert.doesNotMatch(formatNumber(0, "currency", true), /\.0/);
assert.doesNotMatch(formatNumber(40_000, "currency", true), /\.0/);
const sorted = ["10", null, "9", "-2.5"].sort(compareCells);
assert.deepEqual(sorted, ["-2.5", "9", "10", null]);
assert.deepEqual(["item 10", "Item 2", "item 1"].sort(compareCells), ["item 1", "Item 2", "item 10"]);
assert.deepEqual(["2026-02-01", "2025-12-31"].sort(compareCells), ["2025-12-31", "2026-02-01"]);
console.log("number-format: ok");
