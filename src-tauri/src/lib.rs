mod ai;
mod app_db;
mod commands;
mod db;
pub mod mcp_server;
mod recorder;
mod report;
mod types;
mod update;

use app_db::AppDb;
use db::create_db_manager;
use tauri::Manager;

/// Running `ssh -L` processes keyed by the backend connection id that uses them.
/// Children are spawned with `kill_on_drop`, so removing an entry stops its tunnel.
#[derive(Default)]
pub struct SshTunnels(
    pub std::sync::Mutex<std::collections::HashMap<String, tokio::process::Child>>,
);

/// Shared state for the MCP server address and conversation registry.
pub struct McpServerState {
    pub addr: std::net::SocketAddr,
    pub conversations: mcp_server::ConversationMapHandle,
}

#[cfg(target_os = "macos")]
fn create_new_window(app: &tauri::AppHandle) {
    let label = format!(
        "selekt-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
    );
    let _ =
        tauri::webview::WebviewWindowBuilder::new(app, &label, tauri::WebviewUrl::App("/".into()))
            .title("Selekt")
            .inner_size(1280.0, 800.0)
            .min_inner_size(900.0, 600.0)
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true)
            .zoom_hotkeys_enabled(true)
            .build();
}

/// Dev-only, for scripts/screenshots.sh (requires SELEKT_SCREENSHOTS). `staged`: invisible,
/// click-through, floating above other windows so WebKit keeps rendering. `revealed`: opaque but
/// behind every other window, for an instant `screencapture -l`. Neither activates the app.
#[tauri::command]
fn capture_window_mode(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    mode: String,
) -> Result<(), String> {
    if std::env::var_os("SELEKT_SCREENSHOTS").is_none() {
        return Err("capture_window_mode requires SELEKT_SCREENSHOTS".into());
    }
    #[cfg(all(target_os = "macos", debug_assertions))]
    {
        use std::ffi::{c_void, CStr};
        #[link(name = "objc")]
        extern "C" {
            fn sel_registerName(name: *const std::ffi::c_char) -> *const c_void;
            fn objc_msgSend();
        }
        unsafe fn send<A: Copy>(obj: *mut c_void, sel: &CStr, arg: A) {
            let f: extern "C" fn(*mut c_void, *const c_void, A) =
                std::mem::transmute(objc_msgSend as *const ());
            f(obj, sel_registerName(sel.as_ptr()), arg)
        }

        app.set_activation_policy(tauri::ActivationPolicy::Accessory)
            .map_err(|e| e.to_string())?;
        // Capture on a Retina display when there is one, so docs crops are 2x.
        if window.scale_factor().map_err(|e| e.to_string())? < 2.0 {
            let monitors = window.available_monitors().map_err(|e| e.to_string())?;
            if let Some(m) = monitors.iter().find(|m| m.scale_factor() >= 2.0) {
                window
                    .set_position(*m.position())
                    .map_err(|e| e.to_string())?;
            }
        }
        let ns = window.ns_window().map_err(|e| e.to_string())? as usize;
        let reveal = match mode.as_str() {
            "staged" => false,
            "revealed" => true,
            _ => return Err(format!("unknown mode {mode}")),
        };
        let (tx, rx) = std::sync::mpsc::channel();
        window
            .run_on_main_thread(move || unsafe {
                let ns = ns as *mut c_void;
                send(ns, c"setIgnoresMouseEvents:", true);
                if reveal {
                    send(ns, c"setLevel:", 0isize); // NSNormalWindowLevel
                    send(ns, c"orderBack:", std::ptr::null_mut::<c_void>());
                    send(ns, c"setAlphaValue:", 1.0f64);
                } else {
                    send(ns, c"setAlphaValue:", 0.0f64);
                    send(ns, c"setLevel:", 3isize); // NSFloatingWindowLevel
                    send(ns, c"orderFrontRegardless", std::ptr::null_mut::<c_void>());
                }
                let _ = tx.send(());
            })
            .map_err(|e| e.to_string())?;
        rx.recv().map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(all(target_os = "macos", debug_assertions)))]
    {
        let _ = (app, window, mode);
        Err("capture_window_mode is only available in macOS dev builds".into())
    }
}

/// Dev-only, for screenshot scenes (requires SELEKT_SCREENSHOTS): run an AI tool such as
/// create_report directly, so a scene gets real results without an agent. Returns the tool result.
#[tauri::command]
async fn dev_run_tool(
    app: tauri::AppHandle,
    connection_id: String,
    name: String,
    input: serde_json::Value,
) -> Result<String, String> {
    if std::env::var_os("SELEKT_SCREENSHOTS").is_none() {
        return Err("dev_run_tool requires SELEKT_SCREENSHOTS".into());
    }
    ai::tools::execute(
        &app,
        &connection_id,
        ai::tools::Toolset::Full,
        &name,
        &input,
        None,
    )
    .await
}

/// When set, the binary acts as ssh's `SSH_ASKPASS` helper: print the password and exit.
pub const ASKPASS_ENV: &str = "SELEKT_SSH_ASKPASS_PASSWORD";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let db_manager = create_db_manager();

    let screenshots = std::env::var_os("SELEKT_SCREENSHOTS").is_some();
    let mut window_state = tauri_plugin_window_state::Builder::new()
        .with_state_flags(tauri_plugin_window_state::StateFlags::all());
    if screenshots {
        // Keep the user's saved window geometry out of screenshot runs.
        window_state = window_state.with_denylist(&["main"]);
    }

    #[allow(unused_mut)]
    let mut app = tauri::Builder::default()
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(window_state.build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Debug)
                        .targets([tauri_plugin_log::Target::new(
                            tauri_plugin_log::TargetKind::Stdout,
                        )])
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
            commands::storage::init_secrets_file(
                db_path.with_file_name("secrets.json"),
                app.handle().clone(),
            );
            let app_db = AppDb::open(&db_path).expect("Failed to open/migrate app database");
            commands::storage::move_passwords_to_keychain(&app_db);
            app.manage(app_db);

            let (addr, conversations) =
                tauri::async_runtime::block_on(mcp_server::start_mcp_server())
                    .expect("Failed to start MCP server");
            log::info!("[MCP] Server listening on {}", addr);
            app.manage(McpServerState {
                addr,
                conversations,
            });

            if !cfg!(debug_assertions) {
                tauri::async_runtime::spawn(update::check(app.handle().clone(), false));
            }

            // Native menu bar is macOS-only; elsewhere the frontend handles these shortcuts.
            #[cfg(target_os = "macos")]
            {
                use tauri::menu::{AboutMetadata, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
                use tauri::Emitter;

                let new_window = MenuItemBuilder::new("New Window")
                    .id("new-window")
                    .accelerator("CmdOrCtrl+N")
                    .build(app)?;

                let check_updates = MenuItemBuilder::new("Check for Updates...")
                    .id("check-updates")
                    .build(app)?;

                let settings = MenuItemBuilder::new("Settings...")
                    .id("settings")
                    .accelerator("CmdOrCtrl+,")
                    .build(app)?;

                let app_menu = SubmenuBuilder::new(app, "Selekt")
                    .about(Some(AboutMetadata {
                        name: Some("Selekt".into()),
                        version: Some(env!("CARGO_PKG_VERSION").into()),
                        short_version: Some(String::new()),
                        credits: Some("A database client with intelligence".into()),
                        icon: app.default_window_icon().cloned(),
                        ..Default::default()
                    }))
                    .item(&check_updates)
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

                window_menu.set_as_windows_menu_for_nsapp()?;

                app.on_menu_event(move |app, event| match event.id().0.as_ref() {
                    "new-window" => create_new_window(app),
                    "check-updates" => {
                        tauri::async_runtime::spawn(update::check(app.clone(), true));
                    }
                    "settings" => {
                        for (label, w) in app.webview_windows() {
                            if w.is_focused().unwrap_or(false) {
                                let _ = app.emit_to(&label, "menu-settings", ());
                                break;
                            }
                        }
                    }
                    _ => {}
                });
            }

            Ok(())
        })
        .manage(db_manager)
        .manage(SshTunnels::default())
        .invoke_handler(tauri::generate_handler![
            capture_window_mode,
            dev_run_tool,
            commands::connection::test_connection,
            commands::connection::connect_db,
            commands::connection::disconnect_db,
            commands::connection::get_databases,
            commands::connection::switch_database,
            commands::schema::get_schemas,
            commands::schema::get_tables,
            commands::schema::get_columns,
            commands::schema::get_indexes,
            commands::schema::get_constraints,
            commands::schema::get_functions,
            commands::query::execute_query,
            commands::query::get_table_data,
            commands::query::get_row_count,
            commands::query::update_cell,
            commands::query::insert_row,
            commands::query::delete_row,
            commands::schema::get_foreign_keys,
            commands::query::apply_changes,
            commands::ai::ai_assist_stream,
            commands::ai::ai_quick_fix,
            commands::ai::ai_tab_name,
            commands::ai::ai_chat_title,
            commands::ai::ai_inline_edit,
            commands::ai::ai_generate_sql,
            commands::schema::get_schema_context,
            commands::schema::get_completion_schema,
            commands::storage::chat_create_session,
            commands::storage::chat_fork_session,
            commands::storage::chat_get_active_session,
            commands::storage::chat_list_sessions,
            commands::storage::chat_set_session_model,
            commands::storage::chat_archive_session,
            commands::storage::chat_delete_session,
            commands::storage::chat_update_session_title,
            commands::storage::chat_get_messages,
            commands::query::is_sql_where_clause,
            commands::ai::ai_resolve_filter,
            commands::ops::export_query_results,
            commands::ops::get_server_activity,
            commands::ops::cancel_backend,
            commands::ops::terminate_backend,
            commands::storage::history_record,
            commands::storage::history_list,
            commands::storage::history_clear,
            commands::storage::history_delete,
            commands::storage::saved_query_create,
            commands::storage::saved_query_list,
            commands::storage::saved_query_update,
            commands::storage::saved_query_delete,
            commands::storage::report_list,
            commands::storage::report_get,
            commands::storage::report_run,
            commands::storage::report_delete,
            commands::ai::provider_status,
            commands::storage::list_saved_connections,
            commands::storage::save_stored_connection,
            commands::storage::delete_stored_connection,
            commands::storage::get_connection_password,
            commands::storage::connection_groups,
            commands::storage::set_connection_group,
            commands::storage::get_app_setting,
            commands::storage::set_app_setting,
            commands::storage::get_workspace_state,
            commands::storage::save_workspace_state,
            commands::storage::set_secret,
            commands::storage::get_secret,
            commands::storage::delete_secret,
            commands::schema::get_triggers,
            commands::schema::get_sequences,
            commands::schema::get_enums,
            commands::schema::get_extensions,
            commands::query::explain_query,
            commands::ai::ai_explain_plan,
            commands::ops::import_data,
            commands::ops::start_ssh_tunnel,
            commands::schema::get_roles,
            commands::ops::pg_dump_backup,
            commands::ops::pg_restore_backup,
            commands::ai::read_attachment,
            commands::schema::get_schema_foreign_keys,
            commands::query::execute_multi,
            commands::ops::notify_listen,
            commands::ops::notify_unlisten,
            commands::ops::notify_stop,
            commands::ai::ai_complete_sql,
            commands::ai::ai_troubleshoot_connection,
            commands::ops::save_text_file,
            commands::ops::stop_ssh_tunnel,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    // scripts/screenshots.sh: a Prohibited app never activates, so launching doesn't steal focus.
    // capture_window_mode then shows the window without activating. Must be set before launch.
    #[cfg(all(target_os = "macos", debug_assertions))]
    if screenshots {
        app.set_activation_policy(tauri::ActivationPolicy::Prohibited);
    }

    app.run(|app, event| {
        if let tauri::RunEvent::Exit = event {
            app.state::<SshTunnels>().0.lock().unwrap().clear();
        }
    });
}
