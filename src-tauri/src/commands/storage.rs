use tauri::State;

use crate::app_db::{AppDb, LlmMessageWithContents};

// ── Chat persistence commands ──────────────────────────────────────────

#[tauri::command]
pub async fn chat_create_session(
    app_db: State<'_, AppDb>,
    connection_id: String,
    model_id: Option<String>,
) -> Result<crate::app_db::ChatSession, String> {
    let id = uuid::Uuid::now_v7().to_string();
    app_db.create_session(&id, &connection_id, model_id.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_fork_session(
    app_db: State<'_, AppDb>,
    session_id: String,
    message_uid: String,
) -> Result<crate::app_db::ChatSession, String> {
    let id = uuid::Uuid::now_v7().to_string();
    app_db.fork_session(&id, &session_id, &message_uid).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_get_active_session(
    app_db: State<'_, AppDb>,
    connection_id: String,
) -> Result<Option<crate::app_db::ChatSession>, String> {
    app_db.get_active_session(&connection_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_list_sessions(
    app_db: State<'_, AppDb>,
    connection_id: String,
) -> Result<Vec<crate::app_db::ChatSession>, String> {
    app_db.list_sessions(&connection_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_set_session_model(
    app_db: State<'_, AppDb>,
    session_id: String,
    model_id: String,
) -> Result<(), String> {
    app_db.set_session_model(&session_id, &model_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_archive_session(
    app_db: State<'_, AppDb>,
    session_id: String,
    archived: bool,
) -> Result<(), String> {
    app_db.archive_session(&session_id, archived).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_delete_session(
    app_db: State<'_, AppDb>,
    session_id: String,
) -> Result<(), String> {
    app_db.delete_session(&session_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_update_session_title(
    app_db: State<'_, AppDb>,
    session_id: String,
    title: String,
) -> Result<(), String> {
    app_db.update_session_title(&session_id, &title).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_get_messages(
    app_db: State<'_, AppDb>,
    session_id: String,
) -> Result<Vec<LlmMessageWithContents>, String> {
    app_db.load_thread_messages(&session_id).map_err(|e| e.to_string())
}

// ── Query History ──────────────────────────────────────────────────────

#[tauri::command]
pub async fn history_record(
    app_db: State<'_, AppDb>,
    connection_id: String,
    database: String,
    sql: String,
    execution_time_ms: i64,
    row_count: i64,
    is_error: bool,
    error_message: Option<String>,
) -> Result<(), String> {
    let id = uuid::Uuid::now_v7().to_string();
    app_db
        .record_history(
            &id,
            &connection_id,
            &database,
            &sql,
            execution_time_ms,
            row_count,
            is_error,
            error_message.as_deref(),
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn history_list(
    app_db: State<'_, AppDb>,
    connection_id: String,
    search: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<Vec<crate::app_db::QueryHistoryRow>, String> {
    app_db
        .list_history(
            &connection_id,
            search.as_deref(),
            limit.unwrap_or(200),
            offset.unwrap_or(0),
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn history_clear(
    app_db: State<'_, AppDb>,
    connection_id: String,
) -> Result<i64, String> {
    app_db.clear_history(&connection_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn history_delete(
    app_db: State<'_, AppDb>,
    id: String,
) -> Result<(), String> {
    app_db.delete_history_entry(&id).map_err(|e| e.to_string())
}

// ── Saved Queries ──────────────────────────────────────────────────────

#[tauri::command]
pub async fn saved_query_create(
    app_db: State<'_, AppDb>,
    connection_id: String,
    name: String,
    sql: String,
    database: Option<String>,
) -> Result<crate::app_db::SavedQueryRow, String> {
    let id = uuid::Uuid::now_v7().to_string();
    app_db
        .save_query(&id, &connection_id, &name, &sql, database.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn saved_query_list(
    app_db: State<'_, AppDb>,
    connection_id: String,
) -> Result<Vec<crate::app_db::SavedQueryRow>, String> {
    app_db.list_saved_queries(&connection_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn saved_query_update(
    app_db: State<'_, AppDb>,
    id: String,
    name: String,
    sql: String,
) -> Result<(), String> {
    app_db.update_saved_query(&id, &name, &sql).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn saved_query_delete(
    app_db: State<'_, AppDb>,
    id: String,
) -> Result<(), String> {
    app_db.delete_saved_query(&id).map_err(|e| e.to_string())
}

// ── Reports ────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn report_list(
    app_db: State<'_, AppDb>,
    connection_id: String,
) -> Result<Vec<crate::app_db::ReportSummary>, String> {
    app_db.list_reports(&connection_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn report_get(
    app_db: State<'_, AppDb>,
    id: String,
) -> Result<crate::app_db::ReportRow, String> {
    app_db.get_report(&id).map_err(|e| e.to_string())?.ok_or_else(|| "Report not found".into())
}

#[tauri::command]
pub async fn report_run(
    app_db: State<'_, AppDb>,
    db: State<'_, crate::db::SharedDbManager>,
    id: String,
    filter_values: serde_json::Value,
) -> Result<crate::app_db::ReportRow, String> {
    for _ in 0..crate::report::REPORT_SAVE_ATTEMPTS {
        let report = app_db.get_report(&id).map_err(|e| e.to_string())?.ok_or("Report not found")?;
        db.lock().await.get_conn(&report.connection_id)?;
        let (result, _) = crate::report::run_report(&db, &report.connection_id, &report.spec, &filter_values).await;
        if app_db
            .update_report_if_unchanged(&report, &report.title, &report.spec, &filter_values, &result)
            .map_err(|e| e.to_string())?
        {
            return app_db.get_report(&id).map_err(|e| e.to_string())?.ok_or_else(|| "Report not found".into());
        }
    }
    Err(crate::report::REPORT_BUSY.into())
}

#[tauri::command]
pub async fn report_delete(app_db: State<'_, AppDb>, id: String) -> Result<(), String> {
    app_db.delete_report(&id).map_err(|e| e.to_string())
}

// ── Persistent Storage Commands ──────────────────────────────────────────

#[tauri::command]
pub async fn list_saved_connections(
    app_db: State<'_, AppDb>,
) -> Result<Vec<crate::app_db::StoredConnection>, String> {
    app_db.list_connections().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_stored_connection(
    app_db: State<'_, AppDb>,
    connection: crate::app_db::StoredConnection,
    password: Option<String>,
) -> Result<(), String> {
    if let Some(pw) = password {
        keychain_store(&format!("conn:{}", connection.id), &pw)?;
    }
    if let Some(pw) = connection.ssh_config.as_ref().and_then(|s| s.password.as_deref()).filter(|p| !p.is_empty()) {
        keychain_store(&format!("ssh:{}", connection.id), pw)?;
    }
    app_db.save_connection(&connection).map_err(|e| e.to_string())
}

/// Stores a secret and confirms it reads back through a fresh entry, so a
/// non-persistent backend never counts as success.
fn keychain_store(key: &str, value: &str) -> Result<(), String> {
    keyring::Entry::new("com.selekt.desktop", key)
        .and_then(|e| e.set_password(value))
        .map_err(|e| format!("Keychain error: {e}"))?;
    match keyring::Entry::new("com.selekt.desktop", key).and_then(|e| e.get_password()) {
        Ok(got) if got == value => Ok(()),
        _ => Err("Keychain did not keep the password".to_string()),
    }
}

/// Moves passwords from the legacy column into the keychain, then drops the column.
/// If any move fails the column stays (unread by the app) and the move retries next launch.
pub fn move_passwords_to_keychain(app_db: &AppDb) {
    let Ok(rows) = app_db.legacy_passwords() else { return };
    match rows.iter().try_for_each(|(id, pw)| keychain_store(&format!("conn:{id}"), pw)) {
        Ok(()) => if let Err(e) = app_db.drop_password_column() {
            log::error!("[DB] Failed to drop connections.password: {e}");
        },
        Err(e) => log::error!("[DB] Keeping connections.password until keychain works: {e}"),
    }
}

#[tauri::command]
pub async fn delete_stored_connection(
    app_db: State<'_, AppDb>,
    id: String,
) -> Result<(), String> {
    app_db.delete_connection(&id).map_err(|e| e.to_string())?;

    for key in [format!("conn:{id}"), format!("ssh:{id}")] {
        if let Ok(entry) = keyring::Entry::new("com.selekt.desktop", &key) {
            let _ = entry.delete_credential();
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn get_connection_password(id: String) -> Result<String, String> {
    let entry = keyring::Entry::new("com.selekt.desktop", &format!("conn:{id}"))
        .map_err(|e| format!("Keychain error: {e}"))?;
    match entry.get_password() {
        Ok(pw) => Ok(pw),
        Err(keyring::Error::NoEntry) => Err("No password stored".to_string()),
        Err(e) => Err(format!("Keychain error: {e}")),
    }
}

#[tauri::command]
pub async fn connection_groups(
    app_db: State<'_, AppDb>,
) -> Result<std::collections::HashMap<String, String>, String> {
    app_db.connection_groups().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_connection_group(
    app_db: State<'_, AppDb>,
    connection_id: String,
    group: String,
) -> Result<(), String> {
    app_db.set_connection_group(&connection_id, &group).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_app_setting(
    app_db: State<'_, AppDb>,
    key: String,
) -> Result<Option<String>, String> {
    app_db.get_setting(&key).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_app_setting(
    app_db: State<'_, AppDb>,
    key: String,
    value: String,
) -> Result<(), String> {
    app_db.set_setting(&key, &value).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_workspace_state(
    app_db: State<'_, AppDb>,
    connection_id: String,
) -> Result<Option<String>, String> {
    app_db.get_workspace(&connection_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_workspace_state(
    app_db: State<'_, AppDb>,
    connection_id: String,
    state: String,
) -> Result<(), String> {
    app_db.save_workspace(&connection_id, &state).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_secret(
    key: String,
    value: String,
) -> Result<(), String> {
    let entry = keyring::Entry::new("com.selekt.desktop", &key)
        .map_err(|e| format!("Keychain error: {}", e))?;
    entry.set_password(&value)
        .map_err(|e| format!("Keychain set error: {}", e))
}

#[tauri::command]
pub async fn get_secret(
    key: String,
) -> Result<Option<String>, String> {
    let entry = keyring::Entry::new("com.selekt.desktop", &key)
        .map_err(|e| format!("Keychain error: {}", e))?;
    match entry.get_password() {
        Ok(pw) => Ok(Some(pw)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("Keychain get error: {}", e)),
    }
}

#[tauri::command]
pub async fn delete_secret(
    key: String,
) -> Result<(), String> {
    if let Ok(entry) = keyring::Entry::new("com.selekt.desktop", &key) {
        let _ = entry.delete_credential();
    }
    Ok(())
}
