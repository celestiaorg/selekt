import { format } from "sql-formatter";

// ─── SQL Formatter ──────────────────────────────────────────────────────

export function formatSql(sql: string): string {
  try {
    return format(sql, {
      language: "postgresql",
      keywordCase: "upper",
      tabWidth: 2,
      linesBetweenQueries: 1,
    });
  } catch {
    return sql;
  }
}

// ─── SQL Syntax Highlighting ────────────────────────────────────────────

const SQL_KEYWORDS = new Set([
  "SELECT",
  "FROM",
  "WHERE",
  "AND",
  "OR",
  "NOT",
  "IN",
  "AS",
  "ON",
  "JOIN",
  "LEFT",
  "RIGHT",
  "INNER",
  "OUTER",
  "FULL",
  "CROSS",
  "GROUP",
  "BY",
  "ORDER",
  "HAVING",
  "LIMIT",
  "OFFSET",
  "UNION",
  "ALL",
  "INSERT",
  "INTO",
  "VALUES",
  "UPDATE",
  "SET",
  "DELETE",
  "CREATE",
  "ALTER",
  "DROP",
  "TABLE",
  "INDEX",
  "VIEW",
  "SCHEMA",
  "PRIMARY",
  "KEY",
  "FOREIGN",
  "REFERENCES",
  "CONSTRAINT",
  "UNIQUE",
  "CHECK",
  "DEFAULT",
  "NULL",
  "EXISTS",
  "BETWEEN",
  "LIKE",
  "ILIKE",
  "SIMILAR",
  "IS",
  "CASE",
  "WHEN",
  "THEN",
  "ELSE",
  "END",
  "DISTINCT",
  "ASC",
  "DESC",
  "CASCADE",
  "RESTRICT",
  "TRUNCATE",
  "BEGIN",
  "COMMIT",
  "ROLLBACK",
  "SAVEPOINT",
  "WITH",
  "RECURSIVE",
  "RETURNING",
  "EXPLAIN",
  "ANALYZE",
  "USING",
  "GRANT",
  "REVOKE",
  "FETCH",
  "FIRST",
  "LAST",
  "NULLS",
  "OVER",
  "PARTITION",
  "FILTER",
  "LATERAL",
  "MATERIALIZED",
  "CONCURRENTLY",
  "TRUE",
  "FALSE",
  "IF",
  "THEN",
  "ELSIF",
  "LOOP",
  "RAISE",
  "PERFORM",
  "INTERVAL",
  "CURRENT_DATE",
  "CURRENT_TIMESTAMP",
  "CURRENT_TIME",
  "LOCALTIME",
  "LOCALTIMESTAMP",
  "NOW",
  // Types (highlighted as keywords)
  "BOOLEAN",
  "INTEGER",
  "BIGINT",
  "SMALLINT",
  "SERIAL",
  "BIGSERIAL",
  "TEXT",
  "VARCHAR",
  "CHAR",
  "NUMERIC",
  "REAL",
  "FLOAT",
  "DOUBLE",
  "PRECISION",
  "TIMESTAMP",
  "TIMESTAMPTZ",
  "DATE",
  "TIME",
  "UUID",
  "JSON",
  "JSONB",
  "BYTEA",
  "INET",
  "CIDR",
  "MONEY",
]);

const SQL_FUNCTIONS = new Set([
  "COUNT",
  "SUM",
  "AVG",
  "MIN",
  "MAX",
  "COALESCE",
  "NULLIF",
  "CAST",
  "EXTRACT",
  "ROW_NUMBER",
  "RANK",
  "DENSE_RANK",
  "NTILE",
  "LAG",
  "LEAD",
  "FIRST_VALUE",
  "LAST_VALUE",
  "NTH_VALUE",
  "STRING_AGG",
  "ARRAY_AGG",
  "JSON_AGG",
  "JSONB_AGG",
  "JSON_BUILD_OBJECT",
  "JSONB_BUILD_OBJECT",
  "JSON_EXTRACT_PATH_TEXT",
  "JSONB_EXTRACT_PATH_TEXT",
  "DATE_TRUNC",
  "DATE_PART",
  "AGE",
  "MAKE_INTERVAL",
  "TO_CHAR",
  "TO_DATE",
  "TO_TIMESTAMP",
  "TO_NUMBER",
  "UPPER",
  "LOWER",
  "INITCAP",
  "LENGTH",
  "TRIM",
  "LTRIM",
  "RTRIM",
  "LEFT",
  "RIGHT",
  "SUBSTRING",
  "REPLACE",
  "TRANSLATE",
  "CONCAT",
  "CONCAT_WS",
  "FORMAT",
  "REGEXP_MATCH",
  "REGEXP_REPLACE",
  "SPLIT_PART",
  "POSITION",
  "STRPOS",
  "OVERLAY",
  "ABS",
  "CEIL",
  "CEILING",
  "FLOOR",
  "ROUND",
  "TRUNC",
  "MOD",
  "POWER",
  "SQRT",
  "LOG",
  "LN",
  "EXP",
  "SIGN",
  "GREATEST",
  "LEAST",
  "RANDOM",
  "GENERATE_SERIES",
  "UNNEST",
  "ARRAY_LENGTH",
  "PG_SIZE_PRETTY",
  "PG_TOTAL_RELATION_SIZE",
  "PG_DATABASE_SIZE",
  "ENCODE",
  "DECODE",
  "MD5",
  "SHA256",
  "NEXTVAL",
  "CURRVAL",
  "SETVAL",
  "EXISTS",
  "ANY",
  "SOME",
]);

/*
  Regex groups:
  1: single-quoted string
  2: double-quoted identifier
  3: single-line comment
  4: number (int, float, scientific)
  5: word/identifier
  6: operators (=, <>, !=, >=, <=, ::, ->>, ->, etc.)
  7: punctuation (parens, comma, semicolon, dot, asterisk)
*/
const SQL_TOKEN_RE =
  /('(?:[^'\\]|\\.)*')|("(?:[^"\\]|\\.)*")|(--[^\n]*)|((?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)|(\b[A-Za-z_]\w*\b)|(::|->>|->|<>|[<>=!]{1,2})|([;,().*])/gi;

export function highlightSql(sql: string): React.ReactNode[] {
  const nodes: React.ReactNode[] = [];
  let last = 0;
  let match: RegExpExecArray | null;
  const re = new RegExp(SQL_TOKEN_RE.source, "gi");

  while ((match = re.exec(sql)) !== null) {
    if (match.index > last) {
      nodes.push(sql.slice(last, match.index));
    }

    const [full, str, quoted, comment, num, word, operator, punct] = match;

    if (str) {
      // String literal
      nodes.push(
        <span key={match.index} style={{ color: "#cfa45e" }}>
          {full}
        </span>,
      );
    } else if (quoted) {
      // Quoted identifier ("table_name")
      nodes.push(
        <span key={match.index} style={{ color: "var(--color-syntax-key)" }}>
          {full}
        </span>,
      );
    } else if (comment) {
      // Comment
      nodes.push(
        <span key={match.index} style={{ color: "var(--color-text-4)", fontStyle: "italic" }}>
          {full}
        </span>,
      );
    } else if (num) {
      // Number
      nodes.push(
        <span key={match.index} style={{ color: "var(--color-syntax-number)" }}>
          {full}
        </span>,
      );
    } else if (word) {
      const upper = word.toUpperCase();

      // Check if this word is followed by '(' → function call
      const nextCharIdx = match.index + full.length;
      const restAfter = sql.slice(nextCharIdx).match(/^\s*\(/);
      const isCallSite = !!restAfter;

      if (upper === "TRUE" || upper === "FALSE") {
        nodes.push(
          <span key={match.index} style={{ color: "var(--color-syntax-bool)" }}>
            {full}
          </span>,
        );
      } else if (upper === "NULL") {
        nodes.push(
          <span key={match.index} style={{ color: "var(--color-syntax-null)", fontStyle: "italic" }}>
            {full}
          </span>,
        );
      } else if (SQL_FUNCTIONS.has(upper) && isCallSite) {
        // Function call — accent-bright
        nodes.push(
          <span key={match.index} style={{ color: "var(--color-accent-bright)" }}>
            {full}
          </span>,
        );
      } else if (SQL_KEYWORDS.has(upper)) {
        // Keyword
        nodes.push(
          <span key={match.index} style={{ color: "var(--color-accent)", fontWeight: 600 }}>
            {full}
          </span>,
        );
      } else if (isCallSite) {
        // Unknown function call (user-defined, etc.)
        nodes.push(
          <span key={match.index} style={{ color: "var(--color-accent-bright)" }}>
            {full}
          </span>,
        );
      } else {
        // Plain identifier
        nodes.push(full);
      }
    } else if (operator) {
      // Operator (::, ->, =, <>, etc.)
      nodes.push(
        <span key={match.index} style={{ color: "var(--color-text-2)" }}>
          {full}
        </span>,
      );
    } else if (punct) {
      // Punctuation
      nodes.push(
        <span key={match.index} style={{ color: "var(--color-text-3)" }}>
          {full}
        </span>,
      );
    } else {
      nodes.push(full);
    }

    last = match.index + full.length;
  }

  if (last < sql.length) {
    nodes.push(sql.slice(last));
  }

  return nodes;
}

/**
 * Format + highlight a SQL string, returning an array of highlighted lines.
 */
export function formatAndHighlightSql(sql: string): React.ReactNode[][] {
  const formatted = formatSql(sql);
  return formatted.split("\n").map((line, i) => highlightSql(line));
}
