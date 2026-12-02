use tauri::State;

use super::conn;
use crate::db::SharedDbManager;
use crate::types::{ConnectionConfig, DbKind};

#[tauri::command]
pub async fn test_connection(config: ConnectionConfig) -> Result<String, String> {
    crate::db::test_connection(&config).await
}

#[tauri::command]
pub async fn connect_db(
    db: State<'_, SharedDbManager>,
    config: ConnectionConfig,
) -> Result<bool, String> {
    let mut manager = db.lock().await;
    manager.connect(&config).await?;
    Ok(true)
}

#[tauri::command]
pub async fn disconnect_db(
    db: State<'_, SharedDbManager>,
    tunnels: State<'_, crate::SshTunnels>,
    connection_id: String,
) -> Result<bool, String> {
    let mut manager = db.lock().await;
    manager.disconnect(&connection_id);
    tunnels.0.lock().unwrap().remove(&connection_id);
    Ok(true)
}

#[tauri::command]
pub async fn get_databases(
    db: State<'_, SharedDbManager>,
    connection_id: String,
) -> Result<Vec<String>, String> {
    conn(&db, &connection_id).await?.get_databases().await
}

#[tauri::command]
pub async fn switch_database(
    db: State<'_, SharedDbManager>,
    config: ConnectionConfig,
) -> Result<bool, String> {
    match config.db_type {
        DbKind::Sqlite => return Err("Database switching is not supported for SQLite".to_string()),
        DbKind::Postgres => {}
    }
    let mut manager = db.lock().await;
    manager.disconnect(&config.id);
    manager.connect(&config).await?;
    Ok(true)
}
