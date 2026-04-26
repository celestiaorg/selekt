import type {
  CompletionContext,
  CompletionResult,
  Completion,
} from "@codemirror/autocomplete";

type SchemaMap = Record<string, string[]>;

interface TableRef {
  table: string;
  alias?: string;
}

type Clause =
  | "select"
  | "from"
  | "join"
  | "where"
  | "on"
  | "order_by"
  | "group_by"
  | "having"
  | "set"
  | "into"
  | "update"
  | "returning"
  | "values"
  | "general";

const PG_KEYWORDS = [
  "SELECT",
  "FROM",
  "WHERE",
  "JOIN",
  "LEFT",
  "RIGHT",
  "INNER",
  "OUTER",
  "FULL",
  "CROSS",
  "ON",
  "USING",
  "AND",
  "OR",
  "NOT",
  "IN",
  "EXISTS",
  "BETWEEN",
  "LIKE",
  "ILIKE",
  "SIMILAR",
  "IS",
  "NULL",
  "AS",
  "ORDER",
  "BY",
  "GROUP",
  "HAVING",
  "LIMIT",
  "OFFSET",
  "FETCH",
  "DISTINCT",
  "ALL",
  "UNION",
  "EXCEPT",
  "INTERSECT",
  "WITH",
  "RECURSIVE",
  "INTO",
  "VALUES",
  "SET",
  "RETURNING",
  "CASCADE",
  "RESTRICT",
  "ASC",
  "DESC",
  "NULLS",
  "FIRST",
  "LAST",
  "CASE",
  "WHEN",
  "THEN",
  "ELSE",
  "END",
  "TRUE",
  "FALSE",
  "DEFAULT",
  "INSERT",
  "UPDATE",
  "DELETE",
  "CREATE",
  "ALTER",
  "DROP",
  "TRUNCATE",
  "TABLE",
  "INDEX",
  "VIEW",
  "SCHEMA",
  "DATABASE",
  "SEQUENCE",
  "TRIGGER",
  "FUNCTION",
  "PROCEDURE",
  "TYPE",
  "EXTENSION",
  "MATERIALIZED",
  "PRIMARY",
  "KEY",
  "FOREIGN",
  "REFERENCES",
  "UNIQUE",
  "CHECK",
  "CONSTRAINT",
  "IF",
  "SERIAL",
  "BIGSERIAL",
  "SMALLSERIAL",
  "TEXT",
  "INTEGER",
  "INT",
  "BIGINT",
  "SMALLINT",
  "BOOLEAN",
  "BOOL",
  "TIMESTAMP",
  "TIMESTAMPTZ",
  "DATE",
  "TIME",
  "INTERVAL",
  "JSONB",
  "JSON",
  "UUID",
  "NUMERIC",
  "DECIMAL",
  "REAL",
  "DOUBLE",
  "PRECISION",
  "VARCHAR",
  "CHAR",
  "BYTEA",
  "ARRAY",
  "COUNT",
  "SUM",
  "AVG",
  "MIN",
  "MAX",
  "COALESCE",
  "NULLIF",
  "GREATEST",
  "LEAST",
  "CAST",
  "EXTRACT",
  "NOW",
  "CURRENT_TIMESTAMP",
  "CURRENT_DATE",
  "CURRENT_TIME",
  "ARRAY_AGG",
  "STRING_AGG",
  "JSON_AGG",
  "JSONB_AGG",
  "ROW_NUMBER",
  "RANK",
  "DENSE_RANK",
  "LAG",
  "LEAD",
  "FIRST_VALUE",
  "LAST_VALUE",
  "OVER",
  "PARTITION",
  "WINDOW",
  "FILTER",
  "UPPER",
  "LOWER",
  "LENGTH",
  "SUBSTRING",
  "TRIM",
  "REPLACE",
  "CONCAT",
  "CONCAT_WS",
  "TO_CHAR",
  "TO_DATE",
  "TO_TIMESTAMP",
  "TO_NUMBER",
  "GENERATE_SERIES",
  "UNNEST",
  "LATERAL",
  "BEGIN",
  "COMMIT",
  "ROLLBACK",
  "SAVEPOINT",
  "EXPLAIN",
  "ANALYZE",
  "VERBOSE",
  "COPY",
  "GRANT",
  "REVOKE",
  "PERFORM",
  "RAISE",
  "NOTICE",
  "EXCEPTION",
];

const KEYWORD_SET = new Set(PG_KEYWORDS);

function stripLiterals(sql: string): string {
  return sql.replace(/'(?:[^'\\]|\\.)*'/g, "''").replace(/--[^\n]*/g, "");
}

function detectClause(stmtBefore: string): Clause {
  const cleaned = stripLiterals(stmtBefore);

  const patterns: [RegExp, Clause][] = [
    [/\bORDER\s+BY\b/gi, "order_by"],
    [/\bGROUP\s+BY\b/gi, "group_by"],
    [/\bPARTITION\s+BY\b/gi, "group_by"],
    [/\bHAVING\b/gi, "having"],
    [/\bWHERE\b/gi, "where"],
    [/\bRETURNING\b/gi, "returning"],
    [/\bVALUES\b/gi, "values"],
    [/\bSET\b/gi, "set"],
    [/\bON\b/gi, "on"],
    [/\b(?:LEFT|RIGHT|INNER|OUTER|FULL|CROSS)\s+JOIN\b/gi, "join"],
    [/\bJOIN\b/gi, "join"],
    [/\bFROM\b/gi, "from"],
    [/\bINTO\b/gi, "into"],
    [/\bUPDATE\b/gi, "update"],
    [/\bSELECT\b/gi, "select"],
  ];

  let latest = -1;
  let result: Clause = "general";

  for (const [re, clause] of patterns) {
    re.lastIndex = 0;
    let m;
    while ((m = re.exec(cleaned)) !== null) {
      const end = m.index + m[0].length;
      if (end > latest) {
        latest = end;
        result = clause;
      }
    }
  }

  return result;
}

function extractTableRefs(sql: string, knownTables: Set<string>): TableRef[] {
  const cleaned = stripLiterals(sql);
  const refs: TableRef[] = [];
  const seen = new Set<string>();

  const pattern =
    /\b(?:FROM|JOIN|UPDATE)\s+(\w+)(?:\s+(?:AS\s+)?(\w+))?/gi;
  let m;
  while ((m = pattern.exec(cleaned)) !== null) {
    const table = m[1];
    if (!knownTables.has(table)) continue;

    const candidate = m[2];
    const alias =
      candidate && !KEYWORD_SET.has(candidate.toUpperCase())
        ? candidate
        : undefined;
    const key = `${table}:${alias ?? ""}`;
    if (!seen.has(key)) {
      seen.add(key);
      refs.push({ table, alias });
    }
  }

  return refs;
}

function resolveRef(
  ref: string,
  sql: string,
  schema: SchemaMap,
  knownTables: Set<string>
): string | null {
  const lower = ref.toLowerCase();
  for (const t of Object.keys(schema)) {
    if (t.toLowerCase() === lower) return t;
  }
  for (const r of extractTableRefs(sql, knownTables)) {
    if (r.alias?.toLowerCase() === lower) return r.table;
  }
  return null;
}

// ---------------------------------------------------------------------------

export function createSqlCompletionSource(schema: SchemaMap) {
  const knownTables = new Set(Object.keys(schema));

  const tableCompletions: Completion[] = Object.keys(schema).map((name) => ({
    label: name,
    type: "type",
    boost: 1,
  }));

  const keywordCompletions: Completion[] = PG_KEYWORDS.map((kw) => ({
    label: kw,
    type: "keyword",
    boost: -1,
  }));

  function columnCompletionsFor(fullStmt: string): Completion[] {
    const refs = extractTableRefs(fullStmt, knownTables);
    const out: Completion[] = [];
    const seen = new Set<string>();
    for (const ref of refs) {
      for (const col of schema[ref.table] ?? []) {
        const key = `${ref.table}.${col}`;
        if (seen.has(key)) continue;
        seen.add(key);
        out.push({
          label: col,
          type: "property",
          detail: ref.alias ?? ref.table,
          boost: 2,
        });
      }
    }
    return out;
  }

  return (context: CompletionContext): CompletionResult | null => {
    const { state, pos } = context;
    const doc = state.doc.toString();
    const before = doc.slice(0, pos);

    const stmtStart = before.lastIndexOf(";") + 1;
    const stmtBefore = before.slice(stmtStart);
    const nextSemi = doc.indexOf(";", pos);
    const fullStmt = doc.slice(stmtStart, nextSemi > -1 ? nextSemi : undefined);

    // ── dot completion: table.col / alias.col ──────────────────────────
    const dotMatch = context.matchBefore(/\w+\.\w*/);
    if (dotMatch) {
      const parts = dotMatch.text.match(/^(\w+)\.(\w*)$/);
      if (parts) {
        const refName = parts[1];
        const tableName = resolveRef(refName, fullStmt, schema, knownTables);
        if (tableName) {
          return {
            from: dotMatch.from + refName.length + 1,
            options: (schema[tableName] ?? []).map((col) => ({
              label: col,
              type: "property",
              detail: tableName,
            })),
          };
        }
      }
    }

    // ── word at cursor (may be empty) ──────────────────────────────────
    const word = context.matchBefore(/\w*/);
    if (!word) return null;

    const hasPrefix = word.text.length > 0;
    const clause = detectClause(stmtBefore);

    const wantsTables =
      clause === "from" ||
      clause === "join" ||
      clause === "update" ||
      clause === "into";

    const wantsColumns =
      clause === "select" ||
      clause === "where" ||
      clause === "on" ||
      clause === "order_by" ||
      clause === "group_by" ||
      clause === "having" ||
      clause === "set" ||
      clause === "returning";

    const cols = wantsColumns || hasPrefix ? columnCompletionsFor(fullStmt) : [];

    // No prefix and not explicitly triggered → only show in smart contexts
    if (!hasPrefix && !context.explicit) {
      if (wantsTables) return { from: word.from, options: tableCompletions };
      if (wantsColumns && cols.length > 0)
        return { from: word.from, options: cols };
      return null;
    }

    // With a prefix (or explicit Ctrl+Space): merge relevant sets,
    // ordered by relevance via boost values.
    if (wantsTables) {
      return {
        from: word.from,
        options: [...tableCompletions, ...keywordCompletions],
      };
    }
    if (wantsColumns) {
      return {
        from: word.from,
        options: [...cols, ...tableCompletions, ...keywordCompletions],
      };
    }

    // General / unknown clause
    return {
      from: word.from,
      options: [...keywordCompletions, ...tableCompletions, ...cols],
    };
  };
}
