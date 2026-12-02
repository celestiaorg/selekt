import { invoke as tauriInvoke, Channel, type InvokeArgs, type InvokeOptions } from "@tauri-apps/api/core";
import { WebviewWindow } from "@tauri-apps/api/webviewWindow";
import type {
  ConnectionConfig,
  ProviderStatus,
  QueryResult,
  TableInfo,
  ColumnDetail,
  IndexInfo,
  ConstraintInfo,
  FunctionInfo,
  SchemaInfo,
  AiRequest,
  TableDataRequest,
  UpdateCellRequest,
  InsertRowRequest,
  DeleteRowRequest,
  ForeignKeyDetail,
  ApplyChangesRequest,
  ApplyChangesResult,
  ServerActivity,
  QueryHistoryRow,
  SavedQueryRow,
  ReportRow,
  ReportSummary,
  ChatSession,
  LlmMessageWithContents,
} from "./types";

/** Dev only: screenshot scenes (src/lib/scenes.ts) answer some commands with canned data. */
export const devInvokeHook: { fn?: (cmd: string, args?: InvokeArgs) => Promise<unknown> | undefined } = {};

function invoke<T>(cmd: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  const canned = import.meta.env.DEV ? (devInvokeHook.fn?.(cmd, args) as Promise<T> | undefined) : undefined;
  return canned ?? tauriInvoke<T>(cmd, args, options);
}

export const isMac = navigator.userAgent.includes("Mac");

export function createNewWindow() {
  new WebviewWindow(`selekt-${Date.now()}`, {
    url: "/",
    title: "Selekt",
    width: 1280,
    height: 800,
    minWidth: 900,
    minHeight: 600,
    titleBarStyle: "overlay",
    hiddenTitle: true,
  });
}

export async function testConnection(config: ConnectionConfig): Promise<string> {
  return invoke("test_connection", { config });
}

export async function connectDb(config: ConnectionConfig): Promise<boolean> {
  return invoke("connect_db", { config });
}

export async function disconnectDb(connectionId: string): Promise<boolean> {
  return invoke("disconnect_db", { connectionId });
}

export async function getDatabases(connectionId: string): Promise<string[]> {
  return invoke("get_databases", { connectionId });
}

export async function switchDatabase(config: ConnectionConfig): Promise<boolean> {
  return invoke("switch_database", { config });
}

export async function getSchemas(connectionId: string): Promise<SchemaInfo[]> {
  return invoke("get_schemas", { connectionId });
}

export async function getTables(connectionId: string, schema: string): Promise<TableInfo[]> {
  return invoke("get_tables", { connectionId, schema });
}

export async function getColumns(
  connectionId: string,
  schema: string,
  table: string
): Promise<ColumnDetail[]> {
  return invoke("get_columns", { connectionId, schema, table });
}

export async function getIndexes(
  connectionId: string,
  schema: string,
  table: string
): Promise<IndexInfo[]> {
  return invoke("get_indexes", { connectionId, schema, table });
}

export async function getConstraints(
  connectionId: string,
  schema: string,
  table: string
): Promise<ConstraintInfo[]> {
  return invoke("get_constraints", { connectionId, schema, table });
}

export async function getFunctions(
  connectionId: string,
  schema: string
): Promise<FunctionInfo[]> {
  return invoke("get_functions", { connectionId, schema });
}

export async function executeQuery(
  connectionId: string,
  sql: string
): Promise<QueryResult> {
  return invoke("execute_query", { connectionId, sql });
}

export async function exportQueryResults(
  connectionId: string,
  sql: string,
  format: string,
  delimiter?: string,
  includeHeader?: boolean,
): Promise<string> {
  return invoke("export_query_results", { connectionId, sql, format, delimiter: delimiter ?? null, includeHeader: includeHeader ?? null });
}

export async function getTableData(
  connectionId: string,
  request: TableDataRequest
): Promise<QueryResult> {
  return invoke("get_table_data", { connectionId, request });
}

export async function getRowCount(
  connectionId: string,
  schema: string,
  table: string
): Promise<number> {
  return invoke("get_row_count", { connectionId, schema, table });
}

// ── Data Manipulation ──────────────────────────────────────────────────

export async function updateCell(
  connectionId: string,
  request: UpdateCellRequest,
): Promise<void> {
  return invoke("update_cell", { connectionId, request });
}

export async function insertRow(
  connectionId: string,
  request: InsertRowRequest,
): Promise<void> {
  return invoke("insert_row", { connectionId, request });
}

export async function deleteRow(
  connectionId: string,
  request: DeleteRowRequest,
): Promise<number> {
  return invoke("delete_row", { connectionId, request });
}

export async function getForeignKeys(
  connectionId: string,
  schema: string,
  table: string,
): Promise<ForeignKeyDetail[]> {
  return invoke("get_foreign_keys", { connectionId, schema, table });
}

export async function applyChanges(
  connectionId: string,
  request: ApplyChangesRequest,
): Promise<ApplyChangesResult> {
  return invoke("apply_changes", { connectionId, request });
}

// ── Server Activity ────────────────────────────────────────────────────

export async function getServerActivity(connectionId: string): Promise<ServerActivity[]> {
  return invoke("get_server_activity", { connectionId });
}

export async function cancelBackend(connectionId: string, pid: number): Promise<boolean> {
  return invoke("cancel_backend", { connectionId, pid });
}

export async function terminateBackend(connectionId: string, pid: number): Promise<boolean> {
  return invoke("terminate_backend", { connectionId, pid });
}

export type AiStreamEvent =
  | { event: "Delta"; data: { content: string } }
  | { event: "Done"; data: { content: string; sql: string | null } }
  | { event: "Error"; data: { message: string } }
  | { event: "ToolCall"; data: { name: string; input: string } }
  | { event: "ToolResult"; data: { name: string; summary: string } }
  | { event: "UiAction"; data: { action: string; params: string } }
  | { event: "Thinking"; data: null }
  | { event: "ToolLimitReached"; data: { rounds: number } };

export async function aiAssistStream(
  request: AiRequest,
  onEvent: (event: AiStreamEvent) => void,
): Promise<void> {
  const channel = new Channel<AiStreamEvent>();
  channel.onmessage = onEvent;
  return invoke("ai_assist_stream", { onEvent: channel, request });
}

export interface AiQuickFixRequest {
  query: string;
  error: string;
  schema_context: string;
  provider: string;
  api_key: string;
  model?: string;
  base_url?: string;
  db_type?: string;
}

export interface AiQuickFixResponse {
  fixed_sql: string;
  explanation: string;
}

export interface AiFilterRequest {
  connection_id: string;
  schema: string;
  table: string;
  natural_language: string;
  provider: string;
  api_key: string;
  model?: string;
  base_url?: string;
}

export interface AiFilterResponse {
  sql: string;
  explanation: string;
}

export async function isSqlWhereClause(input: string): Promise<boolean> {
  return invoke("is_sql_where_clause", { input });
}

export async function aiResolveFilter(request: AiFilterRequest): Promise<AiFilterResponse> {
  return invoke("ai_resolve_filter", { request });
}

export async function aiQuickFix(request: AiQuickFixRequest): Promise<AiQuickFixResponse> {
  return invoke("ai_quick_fix", { request });
}

export interface AttachmentFile {
  name: string;
  path: string;
  content: string;
  bytes: number;
  truncated: boolean;
}

export async function readAttachment(path: string): Promise<AttachmentFile> {
  return invoke("read_attachment", { path });
}

export interface AiTabNameRequest {
  sql: string;
  provider: string;
  api_key: string;
  model?: string;
  base_url?: string;
}

export async function aiChatTitle(request: Omit<AiTabNameRequest, "sql"> & { message: string }): Promise<string> {
  return invoke("ai_chat_title", { request });
}

export async function aiTabName(request: AiTabNameRequest): Promise<string> {
  return invoke("ai_tab_name", { request });
}

export interface AiInlineEditRequest {
  prompt: string;
  selection: string;
  code_before: string;
  code_after: string;
  schema_context: string;
  provider: string;
  api_key: string;
  model?: string;
  base_url?: string;
  db_type?: string;
}

export async function aiInlineEdit(request: AiInlineEditRequest): Promise<string> {
  return invoke("ai_inline_edit", { request });
}

export interface AiGenerateSqlRequest {
  prompt: string;
  current_sql?: string;
  connection_id: string;
  provider: string;
  api_key: string;
  model?: string;
  base_url?: string;
}

export interface AiGenerateSqlResponse {
  sql: string;
  explanation: string;
}

export async function aiGenerateSql(request: AiGenerateSqlRequest): Promise<AiGenerateSqlResponse> {
  return invoke("ai_generate_sql", { request });
}

export async function getSchemaContext(connectionId: string): Promise<string> {
  return invoke("get_schema_context", { connectionId });
}

export async function getCompletionSchema(
  connectionId: string,
  schema: string
): Promise<Record<string, string[]>> {
  return invoke("get_completion_schema", { connectionId, schema });
}

// ── Query History ──────────────────────────────────────────────────────

export async function historyRecord(
  connectionId: string,
  database: string,
  sql: string,
  executionTimeMs: number,
  rowCount: number,
  isError: boolean,
  errorMessage?: string | null,
): Promise<void> {
  return invoke("history_record", {
    connectionId,
    database,
    sql,
    executionTimeMs,
    rowCount,
    isError,
    errorMessage: errorMessage ?? null,
  });
}

export async function historyList(
  connectionId: string,
  search?: string | null,
  limit?: number,
  offset?: number,
): Promise<QueryHistoryRow[]> {
  return invoke("history_list", {
    connectionId,
    search: search ?? null,
    limit: limit ?? 200,
    offset: offset ?? 0,
  });
}

export async function historyClear(connectionId: string): Promise<number> {
  return invoke("history_clear", { connectionId });
}

export async function historyDelete(id: string): Promise<void> {
  return invoke("history_delete", { id });
}

// ── Saved Queries ──────────────────────────────────────────────────────

export async function savedQueryCreate(
  connectionId: string,
  name: string,
  sql: string,
  database?: string | null,
): Promise<SavedQueryRow> {
  return invoke("saved_query_create", {
    connectionId,
    name,
    sql,
    database: database ?? null,
  });
}

export async function savedQueryList(connectionId: string): Promise<SavedQueryRow[]> {
  return invoke("saved_query_list", { connectionId });
}

export async function savedQueryUpdate(
  id: string,
  name: string,
  sql: string,
): Promise<void> {
  return invoke("saved_query_update", { id, name, sql });
}

export async function savedQueryDelete(id: string): Promise<void> {
  return invoke("saved_query_delete", { id });
}

// ── Reports ────────────────────────────────────────────────────────────

export async function reportList(connectionId: string): Promise<ReportSummary[]> {
  return invoke("report_list", { connectionId });
}

export async function reportGet(id: string): Promise<ReportRow> {
  return invoke("report_get", { id });
}

export async function reportRun(id: string, filterValues: Record<string, string>): Promise<ReportRow> {
  return invoke("report_run", { id, filterValues });
}

export async function reportDelete(id: string): Promise<void> {
  return invoke("report_delete", { id });
}

// ── Chat persistence ───────────────────────────────────────────────────

export async function chatCreateSession(connectionId: string, modelId: string | null): Promise<ChatSession> {
  return invoke("chat_create_session", { connectionId, modelId });
}

export async function chatForkSession(sessionId: string, messageUid: string): Promise<ChatSession> {
  return invoke("chat_fork_session", { sessionId, messageUid });
}

export async function chatGetActiveSession(connectionId: string): Promise<ChatSession | null> {
  return invoke("chat_get_active_session", { connectionId });
}

export async function chatListSessions(connectionId: string): Promise<ChatSession[]> {
  return invoke("chat_list_sessions", { connectionId });
}

export async function chatSetSessionModel(sessionId: string, modelId: string): Promise<void> {
  return invoke("chat_set_session_model", { sessionId, modelId });
}

export async function chatArchiveSession(sessionId: string, archived = true): Promise<void> {
  return invoke("chat_archive_session", { sessionId, archived });
}

export async function chatDeleteSession(sessionId: string): Promise<void> {
  return invoke("chat_delete_session", { sessionId });
}

export async function chatUpdateSessionTitle(sessionId: string, title: string): Promise<void> {
  return invoke("chat_update_session_title", { sessionId, title });
}

export async function chatGetMessages(sessionId: string): Promise<LlmMessageWithContents[]> {
  return invoke("chat_get_messages", { sessionId });
}

// ── Persistent storage ──────────────────────────────────────────────────

export interface StoredConnection {
  id: string;
  name: string;
  host: string;
  port: number;
  database: string;
  username: string;
  ssl_mode: string;
  color: string | null;
  db_type: string;
  file_path: string | null;
  ssh_config?: SshConfig | null;
}

export async function listSavedConnections(): Promise<StoredConnection[]> {
  return invoke("list_saved_connections");
}

export async function saveStoredConnection(
  connection: StoredConnection,
  password?: string | null,
): Promise<void> {
  return invoke("save_stored_connection", { connection, password: password ?? null });
}

export async function deleteStoredConnection(id: string): Promise<void> {
  return invoke("delete_stored_connection", { id });
}

export async function getConnectionPassword(id: string): Promise<string> {
  return invoke("get_connection_password", { id });
}

/** Connection id → group name, for grouped connections only. */
export async function getConnectionGroups(): Promise<Record<string, string>> {
  return invoke("connection_groups");
}

/** Empty `group` ungroups the connection. */
export async function setConnectionGroup(connectionId: string, group: string): Promise<void> {
  return invoke("set_connection_group", { connectionId, group });
}

export async function getAppSetting(key: string): Promise<string | null> {
  return invoke("get_app_setting", { key });
}

export async function setAppSetting(key: string, value: string): Promise<void> {
  return invoke("set_app_setting", { key, value });
}

export async function getWorkspaceState(connectionId: string): Promise<string | null> {
  return invoke("get_workspace_state", { connectionId });
}

export async function saveWorkspaceState(connectionId: string, state: string): Promise<void> {
  return invoke("save_workspace_state", { connectionId, state });
}

export async function setSecret(key: string, value: string): Promise<void> {
  return invoke("set_secret", { key, value });
}

export async function getSecret(key: string): Promise<string | null> {
  return invoke("get_secret", { key });
}

export async function deleteSecret(key: string): Promise<void> {
  return invoke("delete_secret", { key });
}

// ── Schema Objects ────────────────────────────────────────────────────

import type {
  TriggerInfo,
  SequenceInfo,
  EnumInfo,
  ExtensionInfo,
  ExplainResult,
  ImportRequest,
  ImportResult,
  SshConfig,
  AiExplainPlanRequest,
  AiExplainPlanResponse,
  RoleInfo,
} from "./types";

export async function getTriggers(
  connectionId: string,
  schema: string,
): Promise<TriggerInfo[]> {
  return invoke("get_triggers", { connectionId, schema });
}

export async function getSequences(
  connectionId: string,
  schema: string,
): Promise<SequenceInfo[]> {
  return invoke("get_sequences", { connectionId, schema });
}

export async function getEnums(
  connectionId: string,
  schema: string,
): Promise<EnumInfo[]> {
  return invoke("get_enums", { connectionId, schema });
}

export async function getExtensions(
  connectionId: string,
): Promise<ExtensionInfo[]> {
  return invoke("get_extensions", { connectionId });
}

// ── Query Plan ────────────────────────────────────────────────────────

export async function explainQuery(
  connectionId: string,
  sql: string,
  analyze: boolean,
): Promise<ExplainResult> {
  return invoke("explain_query", { connectionId, sql, analyze });
}

export async function aiExplainPlan(
  request: AiExplainPlanRequest,
): Promise<AiExplainPlanResponse> {
  return invoke("ai_explain_plan", { request });
}

// ── Data Import ───────────────────────────────────────────────────────

export async function importData(
  connectionId: string,
  request: ImportRequest,
): Promise<ImportResult> {
  return invoke("import_data", { connectionId, request });
}

// ── SSH Tunnel ────────────────────────────────────────────────────────

/** `tunnelId` is the backend connection id the tunnel serves; `disconnectDb(tunnelId)` stops it.
 *  `connectionId` is the saved connection whose keychain SSH password to use. */
export async function startSshTunnel(
  tunnelId: string,
  connectionId: string,
  sshConfig: SshConfig,
  targetHost: string,
  targetPort: number,
): Promise<number> {
  return invoke("start_ssh_tunnel", { tunnelId, connectionId, sshConfig, targetHost, targetPort });
}

export async function stopSshTunnel(tunnelId: string): Promise<void> {
  return invoke("stop_ssh_tunnel", { tunnelId });
}

export async function getRoles(connectionId: string): Promise<RoleInfo[]> {
  return invoke("get_roles", { connectionId });
}

export async function pgDumpBackup(
  host: string,
  port: number,
  database: string,
  user: string,
  password: string,
  format: string,
  schemaOnly: boolean,
): Promise<string> {
  return invoke("pg_dump_backup", { host, port, database, user, password, format, schemaOnly });
}

export async function pgRestoreBackup(
  host: string,
  port: number,
  database: string,
  user: string,
  password: string,
): Promise<string> {
  return invoke("pg_restore_backup", { host, port, database, user, password });
}

export async function getSchemaForeignKeys(
  connectionId: string,
  schema: string,
): Promise<Record<string, ForeignKeyDetail[]>> {
  return invoke("get_schema_foreign_keys", { connectionId, schema });
}

export async function executeMulti(connectionId: string, sql: string): Promise<QueryResult[]> {
  return invoke("execute_multi", { connectionId, sql });
}

export async function notifyListen(connectionId: string, listenId: string, channels: string[]): Promise<void> {
  return invoke("notify_listen", { connectionId, listenId, channels });
}

export async function notifyUnlisten(listenId: string, channels: string[]): Promise<void> {
  return invoke("notify_unlisten", { listenId, channels });
}

export async function notifyStop(listenId: string): Promise<void> {
  return invoke("notify_stop", { listenId });
}

export interface AiCompleteSqlRequest {
  prefix: string;
  suffix: string;
  schema_context: string;
  provider: string;
  api_key: string;
  model?: string;
  base_url?: string;
  db_type?: string;
}

export async function aiCompleteSql(request: AiCompleteSqlRequest): Promise<string> {
  return invoke("ai_complete_sql", { request });
}

export async function aiTroubleshootConnection(
  error: string,
  details: string,
  settings: { provider: string; apiKey: string; model?: string; baseUrl?: string },
): Promise<string> {
  return invoke("ai_troubleshoot_connection", {
    error,
    details,
    provider: settings.provider,
    apiKey: settings.apiKey || "",
    model: settings.model || null,
    baseUrl: settings.baseUrl || null,
  });
}

export async function saveTextFile(content: string, defaultName: string, extension: string): Promise<boolean> {
  return invoke("save_text_file", { content, defaultName, extension });
}

export async function providerStatus(provider: string, apiKey: string, baseUrl: string): Promise<ProviderStatus> {
  return invoke("provider_status", { provider, apiKey: apiKey || null, baseUrl: baseUrl || null });
}
