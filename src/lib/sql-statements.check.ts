// Run: node src/lib/sql-statements.check.ts
import { countStatements } from "./sql-statements.ts";

const cases: [string, number][] = [
  ["SELECT 1", 1],
  ["SELECT 1;", 1],
  ["SELECT 1; SELECT 2;", 2],
  ["SELECT 1;\n-- trailing comment", 1],
  ["SELECT ';' AS semi", 1],
  ['SELECT 1 AS ";"', 1],
  ["/* a; b */ SELECT 1", 1],
  ["CREATE FUNCTION f() RETURNS int AS $$ SELECT 1; SELECT 2; $$ LANGUAGE sql", 1],
  ["DO $body$ BEGIN PERFORM 1; END $body$; SELECT 2", 2],
  ["SELECT $1; SELECT 'it''s; fine'", 2],
];
for (const [sql, want] of cases) {
  const got = countStatements(sql);
  if (got !== want) throw new Error(`countStatements(${JSON.stringify(sql)}) = ${got}, want ${want}`);
}
console.log(`ok (${cases.length} cases)`);
