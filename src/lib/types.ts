export interface ConnectionConfig {
  id: string;
  name: string;
  host: string;
  port: number;
  database: string;
  user: string;
  password: string;
  ssl_mode: string;
  color?: string;
  db_type: "postgres" | "sqlite";
  file_path?: string;
}

export interface QueryResult {
  columns: ColumnInfo[];
  rows: (string | null)[][];
  row_count: number;
  execution_time_ms: number;
  is_mutation: boolean;
  affected_rows: number | null;
}

export interface ColumnInfo {
  name: string;
  type_name: string;
}

export interface TableInfo {
  schema: string;
  name: string;
  table_type: string;
  row_count_estimate: number | null;
}

export interface ColumnDetail {
  name: string;
  type_name: string;
  nullable: boolean;
  default_value: string | null;
  is_primary_key: boolean;
  max_length: number | null;
  ordinal_position: number;
}

export interface IndexInfo {
  name: string;
  columns: string;
  is_unique: boolean;
  is_primary: boolean;
  index_type: string;
  definition: string;
}

export interface ConstraintInfo {
  name: string;
  constraint_type: string;
  columns: string;
  foreign_table: string | null;
  foreign_columns: string | null;
  definition: string | null;
}

export interface FunctionInfo {
  schema: string;
  name: string;
  return_type: string;
  arguments: string;
  function_type: string;
}

export interface SchemaInfo {
  name: string;
  is_system: boolean;
}

export interface AiRequest {
  prompt: string;
  schema_context: string;
  current_query?: string;
  error_message?: string;
  query_result_preview?: string;
  active_view?: string;
  active_table?: string;
  active_schema?: string;
  conversation_history?: { role: string; content: string }[];
  connection_id?: string;
  provider: string;
  api_key: string;
  model?: string;
  base_url?: string;
  db_type?: string;
}

export interface TableDataRequest {
  schema: string;
  table: string;
  offset: number;
  limit: number;
  sort_column?: string;
  sort_direction?: string;
  filter?: string;
}

export interface ServerActivity {
  pid: number;
  database: string | null;
  user: string | null;
  application_name: string | null;
  client_addr: string | null;
  state: string | null;
  wait_event_type: string | null;
  wait_event: string | null;
  query: string | null;
  query_start: string | null;
  state_change: string | null;
  backend_start: string | null;
  duration_ms: number | null;
  backend_type: string | null;
}

export type TabType = "content" | "structure" | "query" | "chart" | "activity";

export interface Tab {
  id: string;
  type: TabType;
  title: string;
  schema?: string;
  table?: string;
  query?: string;
  queryResult?: QueryResult | null;
  queryError?: string | null;
  suggestedFix?: { original: string; fixed: string; explanation: string } | null;
  chartData?: ChartSpec | null;
  aiManaged?: boolean;
}

export interface ChartSpec {
  chart_type: "bar" | "line" | "area" | "pie" | "scatter";
  title: string;
  data: Record<string, unknown>[];
  x_key: string;
  y_key: string;
  series?: { key: string; label: string }[];
}

export interface AiMessage {
  id: string;
  role: "user" | "assistant";
  content: string;
  sql?: string | null;
  toolCalls?: { name: string; input: string }[];
  toolResults?: { name: string; summary: string }[];
  charts?: ChartSpec[];
  thinking?: boolean;
  toolLimitHit?: boolean;
  timestamp: number;
}

export interface UpdateCellRequest {
  schema: string;
  table: string;
  pk_columns: string[];
  pk_values: (string | null)[];
  column: string;
  value: string | null;
}

export interface InsertRowRequest {
  schema: string;
  table: string;
  columns: string[];
  values: (string | null)[];
}

export interface DeleteRowRequest {
  schema: string;
  table: string;
  pk_columns: string[];
  pk_values: (string | null)[];
}

export interface ForeignKeyDetail {
  column_name: string;
  foreign_schema: string;
  foreign_table: string;
  foreign_column: string;
  constraint_name: string;
}

export interface EditChange {
  pk_values: (string | null)[];
  changes: Record<string, string | null>;
}

export interface InsertChange {
  columns: string[];
  values: (string | null)[];
}

export interface DeleteChange {
  pk_values: (string | null)[];
}

export interface ApplyChangesRequest {
  schema: string;
  table: string;
  pk_columns: string[];
  edits: EditChange[];
  inserts: InsertChange[];
  deletes: DeleteChange[];
}

export interface ApplyChangesResult {
  deleted: number;
  updated: number;
  inserted: number;
}

export interface AiSettings {
  provider: string;
  apiKey: string;
  model: string;
  baseUrl: string;
}

export interface QueryHistoryRow {
  id: string;
  connection_id: string;
  database: string;
  sql: string;
  execution_time_ms: number;
  row_count: number;
  is_error: boolean;
  error_message: string | null;
  created_at: string;
}

export interface SavedQueryRow {
  id: string;
  connection_id: string;
  name: string;
  sql: string;
  database: string | null;
  created_at: string;
  updated_at: string;
}

export interface ChatSession {
  id: string;
  connection_id: string;
  title: string | null;
  created_at: string;
  updated_at: string;
  is_archived: boolean;
  message_count: number;
}

export interface ChatMessageRow {
  id: string;
  session_id: string;
  role: string;
  content: string;
  sql: string | null;
  tool_calls: string | null;
  tool_results: string | null;
  chart_data: string | null;
  created_at: string;
  sort_order: number;
}
