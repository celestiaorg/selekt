mod agents;
mod app_db;
mod commands;
mod db;
pub mod mcp_server;
mod recorder;
mod sqlite;
mod types;

use app_db::AppDb;
use db::create_db_manager;
use tauri::{Emitter, Manager};
use tauri::menu::{AboutMetadata, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::webview::WebviewWindowBuilder;

/// Running `ssh -L` processes keyed by the backend connection id that uses them.
/// Children are spawned with `kill_on_drop`, so removing an entry stops its tunnel.
#[derive(Default)]
pub struct SshTunnels(pub std::sync::Mutex<std::collections::HashMap<String, tokio::process::Child>>);

/// Shared state for the MCP server address and conversation registry.
pub struct McpServerState {
    pub addr: std::net::SocketAddr,
    pub conversations: mcp_server::ConversationMapHandle,
}


fn create_new_window(app: &tauri::AppHandle) {
    let label = format!("selekt-{}", std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis());
    let _ = WebviewWindowBuilder::new(app, &label, tauri::WebviewUrl::App("/".into()))
        .title("Selekt")
        .inner_size(1280.0, 800.0)
        .min_inner_size(900.0, 600.0)
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .zoom_hotkeys_enabled(true)
        .build();
}

/// When set, the binary acts as ssh's `SSH_ASKPASS` helper: print the password and exit.
pub const ASKPASS_ENV: &str = "SELEKT_SSH_ASKPASS_PASSWORD";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let db_manager = create_db_manager();
    let db_for_mcp = db_manager.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(tauri_plugin_window_state::StateFlags::all())
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .setup(move |app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Debug)
                        .targets([
                            tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout),
                        ])
                        .build(),
                )?;
            }

            let db_path = match std::env::var_os("SELEKT_DB_PATH") {
                Some(p) => std::path::PathBuf::from(p),
                None => app.path().app_data_dir()?.join("selekt.db"),
            };
            if let Some(dir) = db_path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let app_db = AppDb::open(&db_path)
                .expect("Failed to open/migrate app database");
            commands::move_passwords_to_keychain(&app_db);
            app.manage(app_db);

            let (addr, conversations) = tauri::async_runtime::block_on(
                mcp_server::start_mcp_server(db_for_mcp)
            ).expect("Failed to start MCP server");
            log::info!("[MCP] Server listening on {}", addr);
            app.manage(McpServerState { addr, conversations });

            let new_window = MenuItemBuilder::new("New Window")
                .id("new-window")
                .accelerator("CmdOrCtrl+N")
                .build(app)?;

            let settings = MenuItemBuilder::new("Settings...")
                .id("settings")
                .accelerator("CmdOrCtrl+,")
                .build(app)?;

            let app_menu = SubmenuBuilder::new(app, "Selekt")
                .about(Some(AboutMetadata {
                    name: Some("Selekt".into()),
                    version: Some(env!("CARGO_PKG_VERSION").into()),
                    short_version: None,
                    comments: Some("A database client with intelligence".into()),
                    ..Default::default()
                }))
                .separator()
                .item(&settings)
                .separator()
                .hide()
                .hide_others()
                .show_all()
                .separator()
                .quit()
                .build()?;

            let file_menu = SubmenuBuilder::new(app, "File")
                .item(&new_window)
                .separator()
                .close_window()
                .build()?;

            let edit_menu = SubmenuBuilder::new(app, "Edit")
                .undo()
                .redo()
                .separator()
                .cut()
                .copy()
                .paste()
                .select_all()
                .build()?;

            let window_menu = SubmenuBuilder::new(app, "Window")
                .minimize()
                .separator()
                .close_window()
                .build()?;

            let menu = MenuBuilder::new(app)
                .item(&app_menu)
                .item(&file_menu)
                .item(&edit_menu)
                .item(&window_menu)
                .build()?;
            app.set_menu(menu)?;

            #[cfg(target_os = "macos")]
            window_menu.set_as_windows_menu_for_nsapp()?;

            app.on_menu_event(move |app, event| {
                match event.id().0.as_ref() {
                    "new-window" => create_new_window(app),
                    "settings" => {
                        for (label, w) in app.webview_windows() {
                            if w.is_focused().unwrap_or(false) {
                                let _ = app.emit_to(&label, "menu-settings", ());
                                break;
                            }
                        }
                    }
                    _ => {}
                }
            });

            Ok(())
        })
        .manage(db_manager)
        .manage(SshTunnels::default())
        .invoke_handler(tauri::generate_handler![
            commands::test_connection,
            commands::connect_db,
            commands::disconnect_db,
            commands::get_databases,
            commands::switch_database,
            commands::get_schemas,
            commands::get_tables,
            commands::get_columns,
            commands::get_indexes,
            commands::get_constraints,
            commands::get_functions,
            commands::execute_query,
            commands::get_table_data,
            commands::get_row_count,
            commands::update_cell,
            commands::insert_row,
            commands::delete_row,
            commands::get_foreign_keys,
            commands::apply_changes,
            commands::ai_assist_stream,
            commands::ai_quick_fix,
            commands::ai_tab_name,
            commands::ai_chat_title,
            commands::ai_inline_edit,
            commands::ai_generate_sql,
            commands::get_schema_context,
            commands::get_completion_schema,
            commands::chat_create_session,
            commands::chat_fork_session,
            commands::chat_get_active_session,
            commands::chat_list_sessions,
            commands::chat_set_session_model,
            commands::chat_archive_session,
            commands::chat_delete_session,
            commands::chat_update_session_title,
            commands::chat_get_messages,
            commands::is_sql_where_clause,
            commands::ai_resolve_filter,
            commands::export_query_results,
            commands::get_server_activity,
            commands::cancel_backend,
            commands::terminate_backend,
            commands::history_record,
            commands::history_list,
            commands::history_clear,
            commands::history_delete,
            commands::saved_query_create,
            commands::saved_query_list,
            commands::saved_query_update,
            commands::saved_query_delete,
            commands::report_list,
            commands::report_get,
            commands::report_run,
            commands::report_delete,
            commands::provider_status,
            commands::list_saved_connections,
            commands::save_stored_connection,
            commands::delete_stored_connection,
            commands::get_connection_password,
            commands::connection_groups,
            commands::set_connection_group,
            commands::get_app_setting,
            commands::set_app_setting,
            commands::get_workspace_state,
            commands::save_workspace_state,
            commands::set_secret,
            commands::get_secret,
            commands::delete_secret,
            commands::get_triggers,
            commands::get_sequences,
            commands::get_enums,
            commands::get_extensions,
            commands::explain_query,
            commands::ai_explain_plan,
            commands::import_data,
            commands::start_ssh_tunnel,
            commands::get_roles,
            commands::pg_dump_backup,
            commands::pg_restore_backup,
            commands::read_attachment,
            commands::get_schema_foreign_keys,
            commands::execute_multi,
            commands::notify_listen,
            commands::notify_unlisten,
            commands::notify_stop,
            commands::ai_complete_sql,
            commands::ai_troubleshoot_connection,
            commands::save_text_file,
            commands::stop_ssh_tunnel,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app.state::<SshTunnels>().0.lock().unwrap().clear();
            }
        });
}
