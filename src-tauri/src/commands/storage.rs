use tauri::{AppHandle, State};

use crate::app_db::{AppDb, LlmMessageWithContents};

// ── Chat persistence commands ──────────────────────────────────────────

#[tauri::command]
pub async fn chat_create_session(
    app_db: State<'_, AppDb>,
    connection_id: String,
    model_id: Option<String>,
) -> Result<crate::app_db::ChatSession, String> {
    let id = uuid::Uuid::now_v7().to_string();
    app_db
        .create_session(&id, &connection_id, model_id.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_fork_session(
    app_db: State<'_, AppDb>,
    session_id: String,
    message_uid: String,
) -> Result<crate::app_db::ChatSession, String> {
    let id = uuid::Uuid::now_v7().to_string();
    app_db
        .fork_session(&id, &session_id, &message_uid)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_get_active_session(
    app_db: State<'_, AppDb>,
    connection_id: String,
) -> Result<Option<crate::app_db::ChatSession>, String> {
    app_db
        .get_active_session(&connection_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_list_sessions(
    app_db: State<'_, AppDb>,
    connection_id: String,
) -> Result<Vec<crate::app_db::ChatSession>, String> {
    app_db
        .list_sessions(&connection_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_set_session_model(
    app_db: State<'_, AppDb>,
    session_id: String,
    model_id: String,
) -> Result<(), String> {
    app_db
        .set_session_model(&session_id, &model_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_archive_session(
    app_db: State<'_, AppDb>,
    session_id: String,
    archived: bool,
) -> Result<(), String> {
    app_db
        .archive_session(&session_id, archived)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_delete_session(
    app_db: State<'_, AppDb>,
    session_id: String,
) -> Result<(), String> {
    app_db
        .delete_session(&session_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_update_session_title(
    app_db: State<'_, AppDb>,
    session_id: String,
    title: String,
) -> Result<(), String> {
    app_db
        .update_session_title(&session_id, &title)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_get_messages(
    app_db: State<'_, AppDb>,
    session_id: String,
) -> Result<Vec<LlmMessageWithContents>, String> {
    app_db
        .load_thread_messages(&session_id)
        .map_err(|e| e.to_string())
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
pub async fn history_clear(app_db: State<'_, AppDb>, connection_id: String) -> Result<i64, String> {
    app_db
        .clear_history(&connection_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn history_delete(app_db: State<'_, AppDb>, id: String) -> Result<(), String> {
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
    app_db
        .list_saved_queries(&connection_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn saved_query_update(
    app_db: State<'_, AppDb>,
    id: String,
    name: String,
    sql: String,
) -> Result<(), String> {
    app_db
        .update_saved_query(&id, &name, &sql)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn saved_query_delete(app_db: State<'_, AppDb>, id: String) -> Result<(), String> {
    app_db.delete_saved_query(&id).map_err(|e| e.to_string())
}

// ── Reports ────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn report_list(
    app_db: State<'_, AppDb>,
    connection_id: String,
) -> Result<Vec<crate::app_db::ReportSummary>, String> {
    app_db
        .list_reports(&connection_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn report_get(
    app_db: State<'_, AppDb>,
    id: String,
) -> Result<crate::app_db::ReportRow, String> {
    app_db
        .get_report(&id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Report not found".into())
}

#[tauri::command]
pub async fn report_run(
    app_db: State<'_, AppDb>,
    db: State<'_, crate::db::SharedDbManager>,
    id: String,
    filter_values: serde_json::Value,
) -> Result<crate::app_db::ReportRow, String> {
    for _ in 0..crate::report::REPORT_SAVE_ATTEMPTS {
        let report = app_db
            .get_report(&id)
            .map_err(|e| e.to_string())?
            .ok_or("Report not found")?;
        crate::db::get_conn(&db, &report.connection_id).await?;
        let (result, _) =
            crate::report::run_report(&db, &report.connection_id, &report.spec, &filter_values)
                .await;
        if app_db
            .update_report_if_unchanged(
                &report,
                &report.title,
                &report.spec,
                &filter_values,
                &result,
            )
            .map_err(|e| e.to_string())?
        {
            return app_db
                .get_report(&id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Report not found".into());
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
    if let Some(pw) = connection
        .ssh_config
        .as_ref()
        .and_then(|s| s.password.as_deref())
        .filter(|p| !p.is_empty())
    {
        keychain_store(&format!("ssh:{}", connection.id), pw)?;
    }
    app_db
        .save_connection(&connection)
        .map_err(|e| e.to_string())
}

const KEYCHAIN_SERVICE: &str = "com.selekt.desktop";

/// Linux without a Secret Service (bare window managers, headless sessions)
/// keeps secrets in a `0600` `secrets.json` beside the app database instead,
/// like `~/.pgpass`. An entry there wins over the keychain; a later successful
/// keychain write removes it.
static SECRETS_FILE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
static SECRETS_FILE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static SECRETS_APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

pub fn init_secrets_file(path: std::path::PathBuf, app: AppHandle) {
    let _ = SECRETS_FILE.set(path);
    let _ = SECRETS_APP.set(app);
}

type SecretMap = std::collections::BTreeMap<String, String>;

fn read_secrets_file(path: &std::path::Path) -> Result<SecretMap, String> {
    match std::fs::read_to_string(path) {
        Ok(s) => serde_json::from_str(&s).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(SecretMap::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn update_secrets_file(f: impl FnOnce(&mut SecretMap) -> bool) -> Result<(), String> {
    let Some(path) = SECRETS_FILE.get() else {
        return Ok(());
    };
    let _guard = SECRETS_FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = read_secrets_file(path)?;
    if !f(&mut map) {
        return Ok(());
    }
    if map.is_empty() {
        return std::fs::remove_file(path).map_err(|e| e.to_string());
    }
    let json = serde_json::to_string_pretty(&map).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut file = opts.open(&tmp).map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut file, json.as_bytes()).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Stores a secret and confirms it reads back through a fresh entry, so a
/// non-persistent backend never counts as success.
fn keychain_store(key: &str, value: &str) -> Result<(), String> {
    let os = keyring::Entry::new(KEYCHAIN_SERVICE, key)
        .and_then(|e| e.set_password(value))
        .map_err(|e| format!("Keychain error: {e}"))
        .and_then(|()| {
            match keyring::Entry::new(KEYCHAIN_SERVICE, key).and_then(|e| e.get_password()) {
                Ok(got) if got == value => Ok(()),
                _ => Err("Keychain did not keep the password".to_string()),
            }
        });
    match os {
        Ok(()) => update_secrets_file(|m| m.remove(key).is_some()),
        Err(e) if cfg!(target_os = "linux") && SECRETS_FILE.get().is_some() => {
            update_secrets_file(|m| {
                m.insert(key.to_string(), value.to_string());
                true
            })?;
            static WARNED: std::sync::atomic::AtomicBool =
                std::sync::atomic::AtomicBool::new(false);
            let path = SECRETS_FILE
                .get()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            log::warn!("{e}; keeping secrets in {path}");
            if let Some(app) = SECRETS_APP.get() {
                if !WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    use tauri::Emitter;
                    let _ = app.emit("secrets-file-fallback", path);
                }
            }
            Ok(())
        }
        Err(e) => Err(e),
    }
}

pub(crate) fn keychain_get(key: &str) -> Result<Option<String>, String> {
    if let Some(path) = SECRETS_FILE.get() {
        let _guard = SECRETS_FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = read_secrets_file(path)?.remove(key) {
            return Ok(Some(v));
        }
    }
    match keyring::Entry::new(KEYCHAIN_SERVICE, key).and_then(|e| e.get_password()) {
        Ok(pw) => Ok(Some(pw)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("Keychain error: {e}")),
    }
}

fn keychain_delete(key: &str) {
    if let Ok(entry) = keyring::Entry::new(KEYCHAIN_SERVICE, key) {
        let _ = entry.delete_credential();
    }
    if let Err(e) = update_secrets_file(|m| m.remove(key).is_some()) {
        log::error!("Failed to remove {key} from secrets file: {e}");
    }
}

/// Moves passwords from the legacy column into the keychain, then drops the column.
/// If any move fails the column stays (unread by the app) and the move retries next launch.
pub fn move_passwords_to_keychain(app_db: &AppDb) {
    let Ok(rows) = app_db.legacy_passwords() else {
        return;
    };
    match rows
        .iter()
        .try_for_each(|(id, pw)| keychain_store(&format!("conn:{id}"), pw))
    {
        Ok(()) => {
            if let Err(e) = app_db.drop_password_column() {
                log::error!("[DB] Failed to drop connections.password: {e}");
            }
        }
        Err(e) => log::error!("[DB] Keeping connections.password until keychain works: {e}"),
    }
}

#[tauri::command]
pub async fn delete_stored_connection(app_db: State<'_, AppDb>, id: String) -> Result<(), String> {
    app_db.delete_connection(&id).map_err(|e| e.to_string())?;

    for key in [format!("conn:{id}"), format!("ssh:{id}")] {
        keychain_delete(&key);
    }
    Ok(())
}

#[tauri::command]
pub async fn get_connection_password(id: String) -> Result<String, String> {
    keychain_get(&format!("conn:{id}"))?.ok_or_else(|| "No password stored".to_string())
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
    app_db
        .set_connection_group(&connection_id, &group)
        .map_err(|e| e.to_string())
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
    database: String,
) -> Result<Option<String>, String> {
    app_db
        .get_workspace(&connection_id, &database)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_workspace_state(
    app_db: State<'_, AppDb>,
    connection_id: String,
    database: String,
    state: String,
) -> Result<(), String> {
    app_db
        .save_workspace(&connection_id, &database, &state)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_secret(key: String, value: String) -> Result<(), String> {
    keychain_store(&key, &value)
}

#[tauri::command]
pub async fn get_secret(key: String) -> Result<Option<String>, String> {
    keychain_get(&key)
}

#[tauri::command]
pub async fn delete_secret(key: String) -> Result<(), String> {
    keychain_delete(&key);
    Ok(())
}

/// Runs where no Secret Service is reachable (CI, Docker), so the keychain fails.
#[cfg(all(test, target_os = "linux"))]
mod secrets_file_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn falls_back_to_private_file_without_keyring() {
        let dir = std::env::temp_dir().join(format!("selekt-secrets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("secrets.json");
        SECRETS_FILE.set(path.clone()).unwrap();

        keychain_store("conn:a", "pw-a").unwrap();
        keychain_store("conn:b", "pw-b").unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(keychain_get("conn:a").unwrap().as_deref(), Some("pw-a"));

        keychain_store("conn:a", "pw-a2").unwrap();
        assert_eq!(keychain_get("conn:a").unwrap().as_deref(), Some("pw-a2"));

        keychain_delete("conn:a");
        keychain_delete("conn:b");
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
