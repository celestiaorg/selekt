use std::time::Instant;

use tauri::{AppHandle, State};

use super::conn;
use crate::db::sql::{escape_literal, quote_ident};
use crate::db::SharedDbManager;
use crate::types::*;

// ─── Server Activity ───

#[tauri::command]
pub async fn get_server_activity(
    db: State<'_, SharedDbManager>,
    connection_id: String,
) -> Result<Vec<ServerActivity>, String> {
    conn(&db, &connection_id).await?.get_server_activity().await
}

#[tauri::command]
pub async fn cancel_backend(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    pid: i32,
) -> Result<bool, String> {
    conn(&db, &connection_id)
        .await
        .map_err(|_| "cancel_backend is only supported for PostgreSQL connections".to_string())?
        .cancel_backend(pid)
        .await
}

#[tauri::command]
pub async fn terminate_backend(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    pid: i32,
) -> Result<bool, String> {
    conn(&db, &connection_id)
        .await
        .map_err(|_| "terminate_backend is only supported for PostgreSQL connections".to_string())?
        .terminate_backend(pid)
        .await
}

// ─── Data Export ───

#[tauri::command]
pub async fn export_query_results(
    app: AppHandle,
    db: State<'_, SharedDbManager>,
    connection_id: String,
    sql: String,
    format: String,
    delimiter: Option<String>,
    include_header: Option<bool>,
) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;

    let (columns, all_rows) = conn(&db, &connection_id).await?.export_rows(&sql).await?;
    if all_rows.is_empty() {
        return Err("Query returned no rows to export".to_string());
    }

    let (content, ext, filter_name) = match format.as_str() {
        "json" => {
            let json_rows: Vec<serde_json::Value> = all_rows
                .iter()
                .map(|row| {
                    let mut obj = serde_json::Map::new();
                    for (i, col) in columns.iter().enumerate() {
                        obj.insert(col.clone(), serde_json::Value::String(row[i].clone()));
                    }
                    serde_json::Value::Object(obj)
                })
                .collect();
            let content = serde_json::to_string_pretty(&json_rows).map_err(|e| e.to_string())?;
            (content, "json", "JSON")
        }
        "sql" => {
            let col_list = columns
                .iter()
                .map(|c| quote_ident(c))
                .collect::<Vec<_>>()
                .join(", ");
            let table_name = sql
                .split_whitespace()
                .skip_while(|w| w.to_uppercase() != "FROM")
                .nth(1)
                .unwrap_or("table_name");
            let mut inserts = String::new();
            for row in &all_rows {
                let values: Vec<String> = row
                    .iter()
                    .map(|v| {
                        if v == "NULL" || v.is_empty() {
                            "NULL".to_string()
                        } else {
                            escape_literal(v)
                        }
                    })
                    .collect();
                inserts.push_str(&format!(
                    "INSERT INTO {} ({}) VALUES ({});\n",
                    table_name,
                    col_list,
                    values.join(", ")
                ));
            }
            (inserts, "sql", "SQL")
        }
        _ => {
            let delim = delimiter.as_deref().unwrap_or(",");
            let header = include_header.unwrap_or(true);
            let mut csv = String::new();
            if header {
                csv.push_str(&columns.join(delim));
                csv.push('\n');
            }
            for row in &all_rows {
                let line: Vec<String> = row
                    .iter()
                    .map(|v| {
                        if v.contains(delim)
                            || v.contains('"')
                            || v.contains('\n')
                            || v.contains('\r')
                        {
                            format!("\"{}\"", v.replace('"', "\"\""))
                        } else {
                            v.clone()
                        }
                    })
                    .collect();
                csv.push_str(&line.join(delim));
                csv.push('\n');
            }
            let ext = if delim == "\t" { "tsv" } else { "csv" };
            (csv, ext, "CSV")
        }
    };

    let file_path = app
        .dialog()
        .file()
        .set_title(format!("Export as {}", filter_name))
        .add_filter(filter_name, &[ext])
        .set_file_name(format!("export.{}", ext))
        .blocking_save_file();

    match file_path {
        Some(path) => {
            std::fs::write(path.as_path().unwrap(), &content).map_err(|e| e.to_string())?;
            Ok(format!(
                "Exported {} rows as {} ({} bytes)",
                all_rows.len(),
                filter_name,
                content.len()
            ))
        }
        None => Ok("Export cancelled by user".to_string()),
    }
}

// ── Backup / Restore (pg_dump / pg_restore) ──────────────────────────

#[tauri::command]
pub async fn pg_dump_backup(
    app: AppHandle,
    host: String,
    port: u16,
    database: String,
    user: String,
    password: String,
    format: String,
    schema_only: bool,
) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;

    let (ext, fmt_flag) = match format.as_str() {
        "custom" => ("dump", "custom"),
        "tar" => ("tar", "tar"),
        "plain" => ("sql", "plain"),
        _ => ("sql", "plain"),
    };

    let file_path = app
        .dialog()
        .file()
        .set_title("Save Backup")
        .add_filter("Backup", &[ext])
        .set_file_name(format!("{}.{}", database, ext))
        .blocking_save_file();

    let path = match file_path {
        Some(p) => p.as_path().unwrap().to_path_buf(),
        None => return Ok("Backup cancelled".to_string()),
    };

    let mut cmd = tokio::process::Command::new(pg_bin("pg_dump"));
    cmd.arg("--host")
        .arg(&host)
        .arg("--port")
        .arg(port.to_string())
        .arg("--username")
        .arg(&user)
        .arg("--format")
        .arg(fmt_flag)
        .arg("--file")
        .arg(&path)
        .arg("--no-password");

    // Verbose plain dumps embed timestamps and OIDs, so they would stop being diffable.
    if fmt_flag != "plain" {
        cmd.arg("--verbose");
    }
    if schema_only {
        cmd.arg("--schema-only");
    }

    cmd.arg(&database);
    cmd.env("PGPASSWORD", &password);

    run_with_progress(&app, cmd, "pg_dump").await?;
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    Ok(format!("Backup saved ({} bytes)", size))
}

#[tauri::command]
pub async fn pg_restore_backup(
    app: AppHandle,
    host: String,
    port: u16,
    database: String,
    user: String,
    password: String,
) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;

    let file_path = app
        .dialog()
        .file()
        .set_title("Select Backup File")
        .add_filter("Backup", &["dump", "tar", "sql", "backup"])
        .add_filter("All Files", &["*"])
        .blocking_pick_file();

    let path = match file_path {
        Some(p) => p.as_path().unwrap().to_path_buf(),
        None => return Ok("Restore cancelled".to_string()),
    };

    let is_sql = path.extension().is_some_and(|e| e == "sql");
    let name = if is_sql { "psql" } else { "pg_restore" };
    let mut cmd = tokio::process::Command::new(pg_bin(name));
    cmd.arg("--host")
        .arg(&host)
        .arg("--port")
        .arg(port.to_string())
        .arg("--username")
        .arg(&user)
        .arg("--dbname")
        .arg(&database)
        .arg("--no-password");
    if is_sql {
        cmd.arg("--file").arg(&path);
    } else {
        cmd.arg("--verbose").arg(&path);
    }
    cmd.env("PGPASSWORD", &password);

    run_with_progress(&app, cmd, name).await?;
    Ok("Restore completed successfully".to_string())
}

/// Runs a pg tool, sending each stderr line (its `--verbose` progress) to the frontend as
/// `pg-tool-progress`. On failure, returns the error, detail and hint lines, or else the last few
/// stderr lines. `LC_ALL=C` keeps those tags untranslated.
async fn run_with_progress(
    app: &AppHandle,
    mut cmd: tokio::process::Command,
    name: &str,
) -> Result<(), String> {
    use tauri::Emitter;
    use tokio::io::AsyncBufReadExt;

    let _ = app.emit("pg-tool-progress", "Starting…");
    let mut child = cmd
        .env("LC_ALL", "C")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to run {name}: {e}. Is {name} installed?"))?;

    let prefix = format!("{name}: ");
    let mut problems = Vec::new();
    let mut tail = std::collections::VecDeque::new();
    let mut lines = tokio::io::BufReader::new(child.stderr.take().unwrap()).split(b'\n');
    while let Ok(Some(raw)) = lines.next_segment().await {
        let line = String::from_utf8_lossy(&raw).trim_end().to_string();
        if tail.len() == 5 {
            tail.pop_front();
        }
        tail.push_back(line.clone());
        match line.strip_prefix(&prefix) {
            Some(msg)
                if !["error:", "detail:", "hint:", "warning:"]
                    .iter()
                    .any(|l| msg.starts_with(l)) =>
            {
                let _ = app.emit("pg-tool-progress", msg);
            }
            _ => problems.push(line),
        }
    }
    drop(lines);

    let status = child
        .wait()
        .await
        .map_err(|e| format!("{name} error: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        if problems.is_empty() {
            problems = tail.into();
        }
        Err(format!("{name} failed: {}", problems.join("\n").trim()))
    }
}

// ── Data Import ───────────────────────────────────────────────────────

#[tauri::command]
pub async fn import_data(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    request: crate::types::ImportRequest,
) -> Result<crate::types::ImportResult, String> {
    let conn = conn(&db, &connection_id).await?;

    let file_content = std::fs::read_to_string(&request.file_path)
        .map_err(|e| format!("Failed to read file: {}", e))?;

    let (columns, data_rows): (Vec<String>, Vec<Vec<String>>) = match request.format.as_str() {
        "json" => {
            let parsed: Vec<serde_json::Map<String, serde_json::Value>> =
                serde_json::from_str(&file_content).map_err(|e| format!("Invalid JSON: {}", e))?;
            if parsed.is_empty() {
                return Ok(crate::types::ImportResult {
                    rows_imported: 0,
                    rows_skipped: 0,
                    errors: vec!["JSON array is empty".to_string()],
                });
            }
            let cols: Vec<String> = parsed[0].keys().cloned().collect();
            let rows: Vec<Vec<String>> = parsed
                .iter()
                .map(|obj| {
                    cols.iter()
                        .map(|c| match obj.get(c) {
                            Some(serde_json::Value::Null) => "NULL".to_string(),
                            Some(serde_json::Value::String(s)) => s.clone(),
                            Some(v) => v.to_string(),
                            None => "NULL".to_string(),
                        })
                        .collect()
                })
                .collect();
            (cols, rows)
        }
        _ => {
            let delimiter = request.delimiter.as_deref().unwrap_or(",");
            let delim_byte = delimiter.as_bytes().first().copied().unwrap_or(b',');
            let mut rdr = csv::ReaderBuilder::new()
                .delimiter(delim_byte)
                .has_headers(request.has_header)
                .from_reader(file_content.as_bytes());

            let cols: Vec<String> = if request.has_header {
                rdr.headers()
                    .map_err(|e| format!("CSV header error: {}", e))?
                    .iter()
                    .map(|h| h.to_string())
                    .collect()
            } else {
                let first = rdr.records().next();
                match first {
                    Some(Ok(rec)) => (0..rec.len())
                        .map(|i| format!("column_{}", i + 1))
                        .collect(),
                    _ => return Err("CSV file is empty".to_string()),
                }
            };

            let rows: Vec<Vec<String>> = rdr
                .records()
                .filter_map(|r| r.ok())
                .map(|rec| rec.iter().map(|f| f.to_string()).collect())
                .collect();
            (cols, rows)
        }
    };

    if data_rows.is_empty() {
        return Ok(crate::types::ImportResult {
            rows_imported: 0,
            rows_skipped: 0,
            errors: vec!["No data rows found".to_string()],
        });
    }

    conn.import_rows(&request, columns, data_rows).await
}

// ── SSH Tunnel ────────────────────────────────────────────────────────

#[tauri::command]
pub async fn start_ssh_tunnel(
    tunnels: State<'_, crate::SshTunnels>,
    tunnel_id: String,
    connection_id: String,
    ssh_config: crate::types::SshConfig,
    target_host: String,
    target_port: u16,
) -> Result<u16, String> {
    use std::net::TcpListener;
    use tokio::io::AsyncReadExt;
    use tokio::process::Command;

    let local_port = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Failed to find free port: {}", e))?
        .local_addr()
        .map_err(|e| format!("Failed to get local address: {}", e))?
        .port();

    let mut args = vec![
        "-N".to_string(),
        "-L".to_string(),
        format!("{}:{}:{}", local_port, target_host, target_port),
        "-p".to_string(),
        ssh_config.port.to_string(),
        "-o".to_string(),
        "StrictHostKeyChecking=accept-new".to_string(),
        "-o".to_string(),
        "ExitOnForwardFailure=yes".to_string(),
        "-o".to_string(),
        "ConnectTimeout=10".to_string(),
    ];

    let mut cmd = Command::new("ssh");
    if ssh_config.auth_method == "password" {
        let password = match ssh_config.password.clone().filter(|p| !p.is_empty()) {
            Some(pw) => pw,
            None => super::storage::keychain_get(&format!("ssh:{connection_id}"))
                .ok()
                .flatten()
                .ok_or_else(|| "No SSH password stored for this connection".to_string())?,
        };
        let exe =
            std::env::current_exe().map_err(|e| format!("Failed to locate app binary: {e}"))?;
        cmd.env("SSH_ASKPASS", exe)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env(crate::ASKPASS_ENV, password);
        args.extend(
            [
                "-o",
                "PreferredAuthentications=password,keyboard-interactive",
                "-o",
                "NumberOfPasswordPrompts=1",
            ]
            .map(String::from),
        );
    } else if let Some(key_path) = ssh_config.key_path.as_ref().filter(|k| !k.is_empty()) {
        args.push("-i".to_string());
        args.push(key_path.clone());
    }
    args.push(format!("{}@{}", ssh_config.user, ssh_config.host));

    let mut child = cmd
        .args(&args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Failed to start SSH tunnel: {}", e))?;

    // ssh only listens on the forwarded port after authenticating, so poll it.
    let deadline = Instant::now() + std::time::Duration::from_secs(20);
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            let mut stderr = String::new();
            if let Some(mut pipe) = child.stderr.take() {
                let _ = pipe.read_to_string(&mut stderr).await;
            }
            return Err(format!("SSH tunnel failed ({status}): {}", stderr.trim()));
        }
        if tokio::net::TcpStream::connect(("127.0.0.1", local_port))
            .await
            .is_ok()
        {
            tunnels.0.lock().unwrap().insert(tunnel_id, child);
            return Ok(local_port);
        }
        if Instant::now() > deadline {
            let _ = child.kill().await;
            return Err("SSH tunnel timed out".to_string());
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

#[tauri::command]
pub async fn stop_ssh_tunnel(
    tunnels: State<'_, crate::SshTunnels>,
    tunnel_id: String,
) -> Result<(), String> {
    tunnels.0.lock().unwrap().remove(&tunnel_id);
    Ok(())
}

// ── LISTEN / NOTIFY ───────────────────────────────────────────────────

#[derive(Clone, serde::Serialize)]
pub struct PgNotification {
    pub listen_id: String,
    pub channel: String,
    pub payload: String,
    pub pid: i32,
}

async fn listener_client(
    db: &SharedDbManager,
    listen_id: &str,
) -> Result<std::sync::Arc<tokio_postgres::Client>, String> {
    db.lock()
        .await
        .listeners
        .get(listen_id)
        .map(|(c, _)| c.clone())
        .ok_or_else(|| "Listener is not running".to_string())
}

#[tauri::command]
pub async fn notify_listen(
    app: AppHandle,
    db: State<'_, SharedDbManager>,
    connection_id: String,
    listen_id: String,
    channels: Vec<String>,
) -> Result<(), String> {
    use tauri::Emitter;
    let config = {
        let manager = db.lock().await;
        if manager.listeners.contains_key(&listen_id) {
            None
        } else {
            Some(manager.get_config(&connection_id)?)
        }
    };
    if let Some(config) = config {
        let id = listen_id.clone();
        let (client, handle) = crate::db::pg_connect(&config, move |msg| {
            if let tokio_postgres::AsyncMessage::Notification(n) = msg {
                let _ = app.emit(
                    "pg-notification",
                    PgNotification {
                        listen_id: id.clone(),
                        channel: n.channel().to_string(),
                        payload: n.payload().to_string(),
                        pid: n.process_id(),
                    },
                );
            }
        })
        .await?;
        let mut manager = db.lock().await;
        if let Some((_, old)) = manager
            .listeners
            .insert(listen_id.clone(), (std::sync::Arc::new(client), handle))
        {
            old.abort();
        }
    }

    let client = listener_client(&db, &listen_id).await?;
    for ch in channels {
        client
            .batch_execute(&format!("LISTEN {}", quote_ident(&ch)))
            .await
            .map_err(crate::db::pg_err_str)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn notify_unlisten(
    db: State<'_, SharedDbManager>,
    listen_id: String,
    channels: Vec<String>,
) -> Result<(), String> {
    let client = listener_client(&db, &listen_id).await?;
    for ch in channels {
        client
            .batch_execute(&format!("UNLISTEN {}", quote_ident(&ch)))
            .await
            .map_err(crate::db::pg_err_str)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn notify_stop(db: State<'_, SharedDbManager>, listen_id: String) -> Result<(), String> {
    if let Some((_, handle)) = db.lock().await.listeners.remove(&listen_id) {
        handle.abort();
    }
    Ok(())
}

// ─── Save text (e.g. AI markdown) to a user-chosen file ───

#[tauri::command]
pub async fn save_text_file(
    app: AppHandle,
    content: String,
    default_name: String,
    extension: String,
) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let file_path = app
        .dialog()
        .file()
        .set_title("Save as")
        .add_filter(extension.to_uppercase(), &[extension.as_str()])
        .set_file_name(&default_name)
        .blocking_save_file();
    match file_path {
        Some(path) => {
            let p = path.into_path().map_err(|e| e.to_string())?;
            std::fs::write(p, content).map_err(|e| e.to_string())?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// The copy bundled beside the app binary (macOS release builds, see scripts/pg-tools.sh)
/// wins, unless it can't run here (it needs macOS 15); then a local install.
fn pg_bin(name: &str) -> std::path::PathBuf {
    let bundled = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join(name)));
    let runs = |p: &std::path::PathBuf| {
        std::process::Command::new(p)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    };
    bundled
        .filter(|p| p.is_file() && runs(p))
        .or_else(|| saddler::providers::discover::find_binary(name))
        .or_else(|| {
            ["/opt/homebrew/opt/libpq/bin", "/usr/local/opt/libpq/bin"]
                .map(|d| std::path::Path::new(d).join(name))
                .into_iter()
                .find(|p| p.is_file())
        })
        .unwrap_or_else(|| name.into())
}
