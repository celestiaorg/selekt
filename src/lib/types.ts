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
  ssh_config?: SshConfig;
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
  parent_table?: string | null;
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
  session_id?: string;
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

export type TabType =
  | "content"
  | "structure"
  | "query"
  | "chart"
  | "activity"
  | "object_detail"
  | "erd"
  | "schema-diff"
  | "notify"
  | "report"
  | "reports";

export type ObjectKind = "function" | "trigger" | "sequence" | "enum" | "extension" | "role";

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
  widget?: ReportBlock;
  reportId?: string;
  reportRev?: number;
  aiManaged?: boolean;
  objectKind?: ObjectKind;
  objectName?: string;
  objectMeta?: Record<string, unknown>;
}

export interface ChartSeries {
  key: string;
  label: string;
  type?: "bar" | "line" | "area";
}

export interface ChartSpec {
  chart_type: "bar" | "horizontal_bar" | "line" | "area" | "pie" | "scatter" | "combo" | "funnel";
  title: string;
  data: Record<string, unknown>[];
  x_key: string;
  y_key: string;
  series?: ChartSeries[];
  stacked?: boolean;
  format?: string;
}

export type ReportWidth = "full" | "two_thirds" | "half" | "third" | "quarter";

export interface ReportFilter {
  name: string;
  label?: string;
  type: "date" | "text" | "number" | "select";
  default?: string;
  options?: string[];
  options_sql?: string;
}

/** Agent-authored block plus the rows from its last run. */
export interface ReportBlock {
  id?: string;
  type: "markdown" | "kpi" | "chart" | "table" | "pivot" | "heatmap" | "map";
  width?: ReportWidth;
  title?: string;
  text?: string;
  sql?: string;
  format?: string;
  value_key?: string;
  compare_key?: string;
  compare_label?: string;
  target_key?: string;
  lower_is_better?: boolean;
  chart_type?: ChartSpec["chart_type"];
  x_key?: string;
  y_key?: string;
  series?: ChartSeries[];
  stacked?: boolean;
  column_formats?: Record<string, string>;
  row_key?: string;
  column_key?: string;
  mode?: "countries" | "points";
  region_key?: string;
  lat_key?: string;
  lng_key?: string;
  label_key?: string;
  columns?: string[];
  rows?: (string | null)[][];
  total_rows?: number;
  error?: string;
}

export interface ReportRow {
  id: string;
  connection_id: string;
  title: string;
  filter_values: Record<string, string>;
  result: { blocks?: ReportBlock[]; filters?: ReportFilter[]; refreshed_at?: string };
  created_at: string;
  updated_at: string;
}

export interface ReportSummary {
  id: string;
  connection_id: string;
  title: string;
  created_at: string;
  updated_at: string;
}

export type LlmContentBlock =
  | { type: "text"; text: string }
  | { type: "thinking"; thinking: string; signature?: string }
  | { type: "tool_use"; id: string; name: string; input: string }
  | { type: "tool_result"; toolUseId: string; content: string; isError?: boolean };

export interface AiAttachmentMeta {
  name: string;
  bytes: number;
  truncated?: boolean;
}

export interface AiMessage {
  id: string;
  role: "user" | "assistant";
  blocks: LlmContentBlock[];
  modelId?: string;
  inputTokens?: number;
  outputTokens?: number;
  widgets?: ReportBlock[];
  reports?: { id: string; title: string }[];
  thinking?: boolean;
  toolLimitHit?: boolean;
  attachments?: AiAttachmentMeta[];
  timestamp: number;
  durationMs?: number;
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

export interface ProviderStatus {
  installed: boolean;
  connected: boolean;
  path?: string;
  detail?: string;
  login: string;
  models: { value: string; label: string }[];
}

export interface AiSettings {
  provider: string;
  apiKey: string;
  model: string;
  baseUrl: string;
  autocomplete?: boolean;
}

export type AiCredentials = Pick<AiSettings, "apiKey" | "baseUrl">;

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
  /** `<provider>/<model>`; `null` only for chats from before models were saved. */
  model_id: string | null;
}

export interface LlmMessageContentRow {
  uid: string;
  message_uid: string;
  idx: number;
  content_type: string;
  content: string;
}

export interface LlmMessageWithContents {
  uid: string;
  idx: number;
  role: string;
  model_id: string;
  input_tokens: number;
  output_tokens: number;
  contents: LlmMessageContentRow[];
  created_at: string;
  duration_ms: number | null;
}

// ── Schema Objects ──

export interface TriggerInfo {
  name: string;
  table_name: string;
  event: string;
  timing: string;
  definition: string;
}

export interface SequenceInfo {
  name: string;
  data_type: string;
  start_value: string | null;
  current_value: string | null;
  increment: string | null;
  min_value: string | null;
  max_value: string | null;
}

export interface EnumInfo {
  name: string;
  values: string[];
}

export interface ExtensionInfo {
  name: string;
  version: string;
  description: string;
}

// ── Query Plan ──

export interface ExplainResult {
  plan_json: string;
  execution_time_ms: number;
  planning_time_ms: number;
  total_cost: number;
  node_type: string;
}

export interface AiExplainPlanRequest {
  sql: string;
  plan_json: string;
  schema_context: string;
  provider: string;
  api_key: string;
  model?: string;
  base_url?: string;
}

export interface AiExplainPlanResponse {
  summary: string;
  bottlenecks: string[];
  suggestions: AiPlanSuggestion[];
}

export interface AiPlanSuggestion {
  description: string;
  sql?: string | null;
}

// ── Data Import ──

export interface ImportRequest {
  schema: string;
  table: string;
  file_path: string;
  format: string;
  has_header: boolean;
  delimiter?: string;
  on_conflict: string;
}

export interface ImportResult {
  rows_imported: number;
  rows_skipped: number;
  errors: string[];
}

// ── SSH Config ──

export interface SshConfig {
  enabled: boolean;
  host: string;
  port: number;
  user: string;
  auth_method: string;
  password?: string;
  key_path?: string;
}

export interface RoleInfo {
  name: string;
  is_superuser: boolean;
  can_login: boolean;
  can_create_db: boolean;
  can_create_role: boolean;
  is_replication: boolean;
  connection_limit: number;
  valid_until: string | null;
  member_of: string[];
  config: string | null;
}

export interface PgNotification {
  listen_id: string;
  channel: string;
  payload: string;
  pid: number;
}
