import type { ColumnDetail, ConstraintInfo, IndexInfo } from "./types";

export interface TableSnapshot {
  name: string;
  columns: ColumnDetail[];
  indexes: IndexInfo[];
  constraints: ConstraintInfo[];
}

export interface SchemaSnapshot {
  schema: string;
  tables: TableSnapshot[];
}

export type ChangeKind = "added" | "removed" | "changed";

export interface Change {
  kind: ChangeKind;
  object: "column" | "index" | "constraint";
  name: string;
  /** Description in the target (what it is now). */
  from?: string;
  /** Description in the source (what it should become). */
  to?: string;
}

export interface TableDiff {
  table: string;
  kind: ChangeKind;
  changes: Change[];
}

export interface SchemaDiff {
  tables: TableDiff[];
  sql: string;
}

const qi = (s: string) => `"${s.replace(/"/g, '""')}"`;
const unq = (s: string) => (s.startsWith('"') ? s.slice(1, -1).replace(/""/g, '"') : s);
const IDENT = String.raw`(?:"(?:[^"]|"")+"|[^\s."(]+)`;

// simplify: information_schema reports enums/arrays as "USER-DEFINED"/"ARRAY" and drops numeric precision;
// generated DDL for those columns needs a manual touch-up. Upgrade path: return format_type() from get_columns.
export function columnType(c: ColumnDetail): string {
  if (c.default_value?.startsWith("nextval(")) {
    const serial = { integer: "serial", bigint: "bigserial", smallint: "smallserial" }[c.type_name];
    if (serial) return serial;
  }
  return c.max_length && /char/i.test(c.type_name) ? `${c.type_name}(${c.max_length})` : c.type_name;
}

const describeColumn = (c: ColumnDetail) => `${columnType(c)}${c.nullable ? "" : " NOT NULL"}`;

function columnDdl(c: ColumnDetail): string {
  const def = c.default_value && !c.default_value.startsWith("nextval(") ? ` DEFAULT ${c.default_value}` : "";
  return `${qi(c.name)} ${describeColumn(c)}${def}`;
}

function constraintDef(c: ConstraintInfo): string {
  return c.definition ?? `${c.constraint_type} (${c.columns})`;
}

/** Removes `schema.` from `REFERENCES schema.table` when it names `schema`, optionally re-pointing it at `to`. */
function requalifyRefs(def: string, schema: string, to?: string): string {
  const stripped = def.replace(new RegExp(String.raw`REFERENCES (${IDENT})\.`, "g"), (m, s) =>
    unq(s) === schema ? "REFERENCES " : m,
  );
  // simplify: unqualified refs are assumed to live in the diffed schema; FKs into another search_path schema get re-pointed.
  return to
    ? stripped.replace(new RegExp(String.raw`REFERENCES (${IDENT})\(`, "g"), `REFERENCES ${qi(to)}.$1(`)
    : stripped;
}

function indexDef(def: string, to?: string): string {
  return def.replace(
    new RegExp(String.raw` ON (ONLY )?${IDENT}\.`),
    (_m, only = "") => ` ON ${only}${to ? `${qi(to)}.` : ""}`,
  );
}

function ownIndexes(t: TableSnapshot): IndexInfo[] {
  const names = new Set(t.constraints.map((c) => c.name));
  return t.indexes.filter((i) => !i.is_primary && !names.has(i.name));
}

function byName<T extends { name: string }>(items: T[]): Map<string, T> {
  return new Map(items.map((i) => [i.name, i]));
}

function diffNamed<T extends { name: string }>(
  src: T[],
  tgt: T[],
  srcKey: (x: T) => string,
  tgtKey: (x: T) => string,
  cb: (kind: ChangeKind, name: string, s?: T, t?: T) => void,
) {
  const s = byName(src);
  const t = byName(tgt);
  for (const [name, a] of s) {
    const b = t.get(name);
    if (!b) cb("added", name, a);
    else if (srcKey(a) !== tgtKey(b)) cb("changed", name, a, b);
  }
  for (const [name, b] of t) if (!s.has(name)) cb("removed", name, undefined, b);
}

/** Diffs two schema snapshots and produces DDL that makes `target` match `source`. */
export function diffSchemas(source: SchemaSnapshot, target: SchemaSnapshot): SchemaDiff {
  const ts = target.schema;
  const tbl = (name: string) => `${qi(ts)}.${qi(name)}`;
  const srcTables = byName(source.tables);
  const tgtTables = byName(target.tables);

  const tables: TableDiff[] = [];
  const dropConstraints: string[] = [];
  const dropIndexes: string[] = [];
  const dropTables: string[] = [];
  const createTables: string[] = [];
  const alterColumns: string[] = [];
  const addConstraints: string[] = [];
  const addForeignKeys: string[] = [];
  const createIndexes: string[] = [];

  const addConstraint = (table: string, c: ConstraintInfo) =>
    (c.constraint_type === "FOREIGN KEY" ? addForeignKeys : addConstraints).push(
      `ALTER TABLE ${tbl(table)} ADD CONSTRAINT ${qi(c.name)} ${requalifyRefs(constraintDef(c), source.schema, ts)};`,
    );
  const createIndex = (i: IndexInfo) => createIndexes.push(`${indexDef(i.definition, ts)};`);

  for (const [name, s] of srcTables) {
    const t = tgtTables.get(name);
    if (!t) {
      createTables.push(`CREATE TABLE ${tbl(name)} (\n${s.columns.map((c) => `  ${columnDdl(c)}`).join(",\n")}\n);`);
      s.constraints.forEach((c) => addConstraint(name, c));
      ownIndexes(s).forEach(createIndex);
      tables.push({
        table: name,
        kind: "added",
        changes: s.columns.map((c) => ({ kind: "added", object: "column", name: c.name, to: describeColumn(c) })),
      });
      continue;
    }

    const changes: Change[] = [];
    diffNamed(s.columns, t.columns, describeColumn, describeColumn, (kind, col, a, b) => {
      changes.push({ kind, object: "column", name: col, from: b && describeColumn(b), to: a && describeColumn(a) });
      const alter = `ALTER TABLE ${tbl(name)}`;
      if (kind === "added") {
        alterColumns.push(`${alter} ADD COLUMN ${columnDdl(a!)};`);
      } else if (kind === "removed") {
        alterColumns.push(`${alter} DROP COLUMN ${qi(col)};`);
      } else {
        const type = columnType(a!);
        if (type !== columnType(b!)) {
          const castType = { serial: "integer", bigserial: "bigint", smallserial: "smallint" }[type] ?? type;
          alterColumns.push(`${alter} ALTER COLUMN ${qi(col)} TYPE ${castType} USING ${qi(col)}::${castType};`);
        }
        if (a!.nullable !== b!.nullable) {
          alterColumns.push(`${alter} ALTER COLUMN ${qi(col)} ${a!.nullable ? "DROP" : "SET"} NOT NULL;`);
        }
      }
    });

    const cKey = (schema: string) => (c: ConstraintInfo) =>
      `${c.constraint_type} ${requalifyRefs(constraintDef(c), schema)}`;
    diffNamed(s.constraints, t.constraints, cKey(source.schema), cKey(ts), (kind, con, a, b) => {
      changes.push({ kind, object: "constraint", name: con, from: b && constraintDef(b), to: a && constraintDef(a) });
      if (b) dropConstraints.push(`ALTER TABLE ${tbl(name)} DROP CONSTRAINT ${qi(con)};`);
      if (a) addConstraint(name, a);
    });

    const iKey = (i: IndexInfo) => indexDef(i.definition);
    diffNamed(ownIndexes(s), ownIndexes(t), iKey, iKey, (kind, idx, a, b) => {
      changes.push({ kind, object: "index", name: idx, from: b?.definition, to: a?.definition });
      if (b) dropIndexes.push(`DROP INDEX ${qi(ts)}.${qi(idx)};`);
      if (a) createIndex(a);
    });

    if (changes.length) tables.push({ table: name, kind: "changed", changes });
  }

  const removed = [...tgtTables.keys()].filter((n) => !srcTables.has(n));
  for (const name of removed) tables.push({ table: name, kind: "removed", changes: [] });
  if (removed.length) dropTables.push(`DROP TABLE ${removed.map(tbl).join(", ")};`);

  const sql = [
    ...dropConstraints,
    ...dropIndexes,
    ...dropTables,
    ...createTables,
    ...alterColumns,
    ...addConstraints,
    ...addForeignKeys,
    ...createIndexes,
  ].join("\n\n");

  return { tables: tables.sort((a, b) => a.table.localeCompare(b.table)), sql };
}
