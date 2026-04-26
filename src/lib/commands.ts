import { invoke, Channel } from "@tauri-apps/api/core";
import type {
  ConnectionConfig,
  QueryResult,
  TableInfo,
  ColumnDetail,
  IndexInfo,
  ConstraintInfo,
  FunctionInfo,
  SchemaInfo,
  AiRequest,
  TableDataRequest,
  ChatSession,
  ChatMessageRow,
} from "./types";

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
  format: string
): Promise<string> {
  return invoke("export_query_results", { connectionId, sql, format });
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

export type AiStreamEvent =
  | { event: "Delta"; data: { content: string } }
  | { event: "Done"; data: { content: string; sql: string | null } }
  | { event: "Error"; data: { message: string } }
  | { event: "ToolCall"; data: { name: string; input: string } }
  | { event: "ToolResult"; data: { name: string; summary: string } }
  | { event: "UiAction"; data: { action: string; params: string } }
  | { event: "Thinking"; data: null };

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
}

export interface AiQuickFixResponse {
  fixed_sql: string;
  explanation: string;
}

export async function aiQuickFix(request: AiQuickFixRequest): Promise<AiQuickFixResponse> {
  return invoke("ai_quick_fix", { request });
}

export interface AiTabNameRequest {
  sql: string;
  provider: string;
  api_key: string;
  model?: string;
  base_url?: string;
}

export async function aiTabName(request: AiTabNameRequest): Promise<string> {
  return invoke("ai_tab_name", { request });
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

// ── Chat persistence ───────────────────────────────────────────────────

export async function chatCreateSession(connectionId: string): Promise<ChatSession> {
  return invoke("chat_create_session", { connectionId });
}

export async function chatGetActiveSession(connectionId: string): Promise<ChatSession | null> {
  return invoke("chat_get_active_session", { connectionId });
}

export async function chatListSessions(connectionId: string): Promise<ChatSession[]> {
  return invoke("chat_list_sessions", { connectionId });
}

export async function chatArchiveSession(sessionId: string): Promise<void> {
  return invoke("chat_archive_session", { sessionId });
}

export async function chatDeleteSession(sessionId: string): Promise<void> {
  return invoke("chat_delete_session", { sessionId });
}

export async function chatUpdateSessionTitle(sessionId: string, title: string): Promise<void> {
  return invoke("chat_update_session_title", { sessionId, title });
}

export async function chatGetMessages(sessionId: string): Promise<ChatMessageRow[]> {
  return invoke("chat_get_messages", { sessionId });
}

export async function chatSaveMessage(message: ChatMessageRow): Promise<void> {
  return invoke("chat_save_message", { message });
}

export async function chatUpdateMessage(
  messageId: string,
  content: string,
  sql?: string | null,
  toolCalls?: string | null,
  toolResults?: string | null,
): Promise<void> {
  return invoke("chat_update_message", { messageId, content, sql, toolCalls, toolResults });
}
