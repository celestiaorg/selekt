use tauri::State;

use super::conn;
use crate::db::{get_session, SharedDbManager};
use crate::types::*;

#[tauri::command]
pub async fn execute_query(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    sql: String,
) -> Result<QueryResult, String> {
    get_session(&db, &connection_id)
        .await?
        .execute_query(&sql)
        .await
}

#[tauri::command]
pub async fn execute_multi(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    sql: String,
) -> Result<Vec<QueryResult>, String> {
    get_session(&db, &connection_id)
        .await?
        .execute_multi(&sql)
        .await
}

#[tauri::command]
pub async fn explain_query(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    sql: String,
    analyze: bool,
) -> Result<ExplainResult, String> {
    conn(&db, &connection_id)
        .await?
        .explain(&sql, analyze)
        .await
}

#[tauri::command]
pub async fn get_table_data(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    request: TableDataRequest,
) -> Result<QueryResult, String> {
    conn(&db, &connection_id)
        .await?
        .get_table_data(&request)
        .await
}

#[tauri::command]
pub async fn get_row_count(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
    table: String,
) -> Result<i64, String> {
    conn(&db, &connection_id)
        .await?
        .get_row_count(&schema, &table)
        .await
}

#[tauri::command]
pub async fn update_cell(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    request: UpdateCellRequest,
) -> Result<(), String> {
    conn(&db, &connection_id).await?.update_cell(&request).await
}

#[tauri::command]
pub async fn insert_row(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    request: InsertRowRequest,
) -> Result<(), String> {
    conn(&db, &connection_id).await?.insert_row(&request).await
}

#[tauri::command]
pub async fn delete_row(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    request: DeleteRowRequest,
) -> Result<u64, String> {
    conn(&db, &connection_id).await?.delete_row(&request).await
}

#[tauri::command]
pub async fn apply_changes(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    request: ApplyChangesRequest,
) -> Result<ApplyChangesResult, String> {
    conn(&db, &connection_id)
        .await?
        .apply_changes(&request)
        .await
}

/// Try to parse a string as a valid SQL WHERE-clause expression using the
/// PostgreSQL dialect.  Returns `true` when `sqlparser` can parse
/// `SELECT 1 WHERE <input>` without errors — meaning it's valid SQL, not
/// natural language.
#[tauri::command]
pub fn is_sql_where_clause(input: String) -> bool {
    use sqlparser::dialect::{GenericDialect, PostgreSqlDialect};
    use sqlparser::parser::Parser;

    let trimmed = input.trim();
    if trimmed.is_empty() {
        return false;
    }
    let test = format!("SELECT 1 WHERE {}", trimmed);
    Parser::parse_sql(&PostgreSqlDialect {}, &test).is_ok()
        || Parser::parse_sql(&GenericDialect {}, &test).is_ok()
}
