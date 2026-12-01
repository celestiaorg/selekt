const NON_CODE = /--[^\n]*|\/\*[\s\S]*?\*\/|'(?:[^']|'')*'|"(?:[^"]|"")*"|\$([A-Za-z_]\w*)?\$[\s\S]*?\$\1\$/g;

/** Counts top-level statements, ignoring semicolons inside strings, comments and dollar-quoted bodies. */
export function countStatements(sql: string): number {
  return sql
    .replace(NON_CODE, (m) => (m[0] === "-" || m[0] === "/" ? " " : " x "))
    .split(";")
    .filter((s) => s.trim()).length;
}
