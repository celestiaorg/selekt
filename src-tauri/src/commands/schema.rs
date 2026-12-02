use std::collections::HashMap;

use tauri::State;

use super::conn;
use crate::db::SharedDbManager;
use crate::types::*;

#[tauri::command]
pub async fn get_schemas(
    db: State<'_, SharedDbManager>,
    connection_id: String,
) -> Result<Vec<SchemaInfo>, String> {
    conn(&db, &connection_id).await?.get_schemas().await
}

#[tauri::command]
pub async fn get_tables(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
) -> Result<Vec<TableInfo>, String> {
    conn(&db, &connection_id).await?.get_tables(&schema).await
}

#[tauri::command]
pub async fn get_columns(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
    table: String,
) -> Result<Vec<ColumnDetail>, String> {
    conn(&db, &connection_id)
        .await?
        .get_columns(&schema, &table)
        .await
}

#[tauri::command]
pub async fn get_indexes(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
    table: String,
) -> Result<Vec<IndexInfo>, String> {
    conn(&db, &connection_id)
        .await?
        .get_indexes(&schema, &table)
        .await
}

#[tauri::command]
pub async fn get_constraints(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
    table: String,
) -> Result<Vec<ConstraintInfo>, String> {
    conn(&db, &connection_id)
        .await?
        .get_constraints(&schema, &table)
        .await
}

#[tauri::command]
pub async fn get_functions(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
) -> Result<Vec<FunctionInfo>, String> {
    conn(&db, &connection_id)
        .await?
        .get_functions(&schema)
        .await
}

#[tauri::command]
pub async fn get_foreign_keys(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
    table: String,
) -> Result<Vec<ForeignKeyDetail>, String> {
    conn(&db, &connection_id)
        .await?
        .get_foreign_keys(&schema, &table)
        .await
}

/// All FK edges in a schema in one round trip, keyed by the referencing table.
#[tauri::command]
pub async fn get_schema_foreign_keys(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
) -> Result<HashMap<String, Vec<ForeignKeyDetail>>, String> {
    conn(&db, &connection_id)
        .await?
        .get_schema_foreign_keys(&schema)
        .await
}

#[tauri::command]
pub async fn get_completion_schema(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
) -> Result<HashMap<String, Vec<String>>, String> {
    conn(&db, &connection_id)
        .await?
        .get_completion_schema(&schema)
        .await
}

/// Compact table listing for the main AI chat: table names, column names with
/// PK/FK annotations, and row estimates. The AI uses describe_table for details.
#[tauri::command]
pub async fn get_schema_context(
    db: State<'_, SharedDbManager>,
    connection_id: String,
) -> Result<String, String> {
    conn(&db, &connection_id).await?.get_schema_context().await
}

#[tauri::command]
pub async fn get_triggers(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
) -> Result<Vec<TriggerInfo>, String> {
    conn(&db, &connection_id).await?.get_triggers(&schema).await
}

#[tauri::command]
pub async fn get_sequences(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
) -> Result<Vec<SequenceInfo>, String> {
    conn(&db, &connection_id)
        .await?
        .get_sequences(&schema)
        .await
}

#[tauri::command]
pub async fn get_enums(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
) -> Result<Vec<EnumInfo>, String> {
    conn(&db, &connection_id).await?.get_enums(&schema).await
}

#[tauri::command]
pub async fn get_extensions(
    db: State<'_, SharedDbManager>,
    connection_id: String,
) -> Result<Vec<ExtensionInfo>, String> {
    conn(&db, &connection_id).await?.get_extensions().await
}

#[tauri::command]
pub async fn get_roles(
    db: State<'_, SharedDbManager>,
    connection_id: String,
) -> Result<Vec<RoleInfo>, String> {
    conn(&db, &connection_id).await?.get_roles().await
}
