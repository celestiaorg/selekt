use serde::{Deserialize, Serialize};

pub use crate::db::DbKind;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionConfig {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub database: String,
    pub user: String,
    pub password: String,
    pub ssl_mode: String,
    pub color: Option<String>,
    #[serde(default)]
    pub db_type: DbKind,
    pub file_path: Option<String>,
    #[serde(default)]
    pub ssh_config: Option<SshConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryResult {
    pub columns: Vec<ColumnInfo>,
    pub rows: Vec<Vec<Option<String>>>,
    pub row_count: usize,
    pub execution_time_ms: u128,
    pub is_mutation: bool,
    pub affected_rows: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnInfo {
    pub name: String,
    pub type_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableInfo {
    pub schema: String,
    pub name: String,
    pub table_type: String,
    pub row_count_estimate: Option<i64>,
    pub parent_table: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnDetail {
    pub name: String,
    pub type_name: String,
    pub nullable: bool,
    pub default_value: Option<String>,
    pub is_primary_key: bool,
    pub max_length: Option<i32>,
    pub ordinal_position: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexInfo {
    pub name: String,
    pub columns: String,
    pub is_unique: bool,
    pub is_primary: bool,
    pub index_type: String,
    pub definition: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConstraintInfo {
    pub name: String,
    pub constraint_type: String,
    pub columns: String,
    pub foreign_table: Option<String>,
    pub foreign_columns: Option<String>,
    pub definition: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionInfo {
    pub schema: String,
    pub name: String,
    pub return_type: String,
    pub arguments: String,
    pub function_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaInfo {
    pub name: String,
    pub is_system: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiRequest {
    pub prompt: String,
    pub schema_context: String,
    pub current_query: Option<String>,
    pub error_message: Option<String>,
    pub query_result_preview: Option<String>,
    pub active_view: Option<String>,
    pub active_table: Option<String>,
    pub active_schema: Option<String>,
    pub session_id: Option<String>,
    pub connection_id: Option<String>,
    pub provider: String,
    pub api_key: String,
    pub model: Option<String>,
    pub base_url: Option<String>,
    #[serde(default)]
    pub db_type: DbKind,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", content = "data")]
pub enum AiStreamEvent {
    Delta {
        content: String,
    },
    Done {
        content: String,
        sql: Option<String>,
    },
    Error {
        message: String,
    },
    ToolCall {
        name: String,
        input: String,
    },
    ToolResult {
        name: String,
        summary: String,
    },
    UiAction {
        action: String,
        params: String,
    },
    Thinking,
    ToolLimitReached {
        rounds: usize,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiQuickFixRequest {
    pub query: String,
    pub error: String,
    pub schema_context: String,
    pub provider: String,
    pub api_key: String,
    pub model: Option<String>,
    pub base_url: Option<String>,
    #[serde(default)]
    pub db_type: DbKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiQuickFixResponse {
    pub fixed_sql: String,
    pub explanation: String,
}

// ─── AI Explain Plan ───

#[derive(Debug, Clone, Deserialize)]
pub struct AiExplainPlanRequest {
    pub sql: String,
    pub plan_json: String,
    pub schema_context: String,
    pub provider: String,
    pub api_key: String,
    pub model: Option<String>,
    pub base_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiExplainPlanResponse {
    pub summary: String,
    pub bottlenecks: Vec<String>,
    pub suggestions: Vec<AiPlanSuggestion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiPlanSuggestion {
    pub description: String,
    pub sql: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiChatTitleRequest {
    pub message: String,
    pub provider: String,
    pub api_key: String,
    pub model: Option<String>,
    pub base_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiTabNameRequest {
    pub sql: String,
    pub provider: String,
    pub api_key: String,
    pub model: Option<String>,
    pub base_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableDataRequest {
    pub schema: String,
    pub table: String,
    pub offset: i64,
    pub limit: i64,
    pub sort_column: Option<String>,
    pub sort_direction: Option<String>,
    pub filter: Option<String>,
}

// ─── Data Manipulation ───

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateCellRequest {
    pub schema: String,
    pub table: String,
    pub pk_columns: Vec<String>,
    pub pk_values: Vec<Option<String>>,
    pub column: String,
    pub value: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InsertRowRequest {
    pub schema: String,
    pub table: String,
    pub columns: Vec<String>,
    pub values: Vec<Option<String>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeleteRowRequest {
    pub schema: String,
    pub table: String,
    pub pk_columns: Vec<String>,
    pub pk_values: Vec<Option<String>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ForeignKeyDetail {
    pub column_name: String,
    pub foreign_schema: String,
    pub foreign_table: String,
    pub foreign_column: String,
    pub constraint_name: String,
}

// ─── Batched / Staged Changes ───

#[derive(Debug, Clone, Deserialize)]
pub struct ApplyChangesRequest {
    pub schema: String,
    pub table: String,
    pub pk_columns: Vec<String>,
    pub edits: Vec<EditChange>,
    pub inserts: Vec<InsertChange>,
    pub deletes: Vec<DeleteChange>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EditChange {
    pub pk_values: Vec<Option<String>>,
    pub changes: std::collections::HashMap<String, Option<String>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InsertChange {
    pub columns: Vec<String>,
    pub values: Vec<Option<String>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeleteChange {
    pub pk_values: Vec<Option<String>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApplyChangesResult {
    pub deleted: u64,
    pub updated: u64,
    pub inserted: u64,
}

// ─── AI Natural-Language Filter ───

#[derive(Debug, Clone, Deserialize)]
pub struct AiFilterRequest {
    pub connection_id: String,
    pub schema: String,
    pub table: String,
    pub natural_language: String,
    pub provider: String,
    pub api_key: String,
    pub model: Option<String>,
    pub base_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiFilterResponse {
    pub sql: String,
    #[serde(default)]
    pub explanation: String,
}

// ─── AI Generate SQL (NL → SQL prompt bar) ───

#[derive(Debug, Clone, Deserialize)]
pub struct AiGenerateSqlRequest {
    pub prompt: String,
    pub current_sql: Option<String>,
    pub connection_id: String,
    pub provider: String,
    pub api_key: String,
    pub model: Option<String>,
    pub base_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiGenerateSqlResponse {
    pub sql: String,
    #[serde(default)]
    pub explanation: String,
}

// ─── AI Inline Edit ───

#[derive(Debug, Clone, Deserialize)]
pub struct AiInlineEditRequest {
    pub prompt: String,
    pub selection: String,
    pub code_before: String,
    pub code_after: String,
    pub schema_context: String,
    pub provider: String,
    pub api_key: String,
    pub model: Option<String>,
    pub base_url: Option<String>,
    #[serde(default)]
    pub db_type: DbKind,
}

// ─── Schema Objects (Sidebar) ───

#[derive(Debug, Clone, Serialize)]
pub struct TriggerInfo {
    pub name: String,
    pub table_name: String,
    pub event: String,
    pub timing: String,
    pub definition: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SequenceInfo {
    pub name: String,
    pub data_type: String,
    pub start_value: Option<String>,
    pub current_value: Option<String>,
    pub increment: Option<String>,
    pub min_value: Option<String>,
    pub max_value: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EnumInfo {
    pub name: String,
    pub values: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtensionInfo {
    pub name: String,
    pub version: String,
    pub description: String,
}

// ─── Query Plan ───

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExplainResult {
    pub plan_json: String,
    pub execution_time_ms: f64,
    pub planning_time_ms: f64,
    pub total_cost: f64,
    pub node_type: String,
}

// ─── Data Import ───

#[derive(Debug, Clone, Deserialize)]
pub struct ImportRequest {
    pub schema: String,
    pub table: String,
    pub file_path: String,
    pub format: String,
    pub has_header: bool,
    pub delimiter: Option<String>,
    pub on_conflict: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportResult {
    pub rows_imported: u64,
    pub rows_skipped: u64,
    pub errors: Vec<String>,
}

// ─── SSH Tunnel ───

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SshConfig {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub auth_method: String,
    pub password: Option<String>,
    pub key_path: Option<String>,
}

// ─── Roles ───

#[derive(Debug, Clone, Serialize)]
pub struct RoleInfo {
    pub name: String,
    pub is_superuser: bool,
    pub can_login: bool,
    pub can_create_db: bool,
    pub can_create_role: bool,
    pub is_replication: bool,
    pub connection_limit: i32,
    pub valid_until: Option<String>,
    pub member_of: Vec<String>,
    pub config: Option<String>,
}

// ─── Server Activity ───

#[derive(Debug, Clone, Serialize)]
pub struct ServerActivity {
    pub pid: i32,
    pub database: Option<String>,
    pub user: Option<String>,
    pub application_name: Option<String>,
    pub client_addr: Option<String>,
    pub state: Option<String>,
    pub wait_event_type: Option<String>,
    pub wait_event: Option<String>,
    pub query: Option<String>,
    pub query_start: Option<String>,
    pub state_change: Option<String>,
    pub backend_start: Option<String>,
    pub duration_ms: Option<i64>,
    pub backend_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiCompleteSqlRequest {
    pub prefix: String,
    pub suffix: String,
    pub schema_context: String,
    pub provider: String,
    pub api_key: String,
    pub model: Option<String>,
    pub base_url: Option<String>,
    #[serde(default)]
    pub db_type: DbKind,
}
