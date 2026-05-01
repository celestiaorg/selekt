mod app_db;
mod commands;
mod db;
mod sqlite;
mod types;

use app_db::AppDb;
use db::create_db_manager;
use tauri::{Emitter, Manager};
use tauri::menu::{AboutMetadata, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::webview::WebviewWindowBuilder;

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
        .build();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let db_manager = create_db_manager();

    tauri::Builder::default()
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(tauri_plugin_window_state::StateFlags::all())
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Debug)
                        .target(tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout))
                        .build(),
                )?;
            }

            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let db_path = data_dir.join("postgraph.db");
            let app_db = AppDb::open(&db_path)
                .expect("Failed to open app database");
            app.manage(app_db);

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
            commands::ai_inline_edit,
            commands::ai_generate_sql,
            commands::get_schema_context,
            commands::get_completion_schema,
            commands::chat_create_session,
            commands::chat_get_active_session,
            commands::chat_list_sessions,
            commands::chat_archive_session,
            commands::chat_delete_session,
            commands::chat_update_session_title,
            commands::chat_get_messages,
            commands::chat_save_message,
            commands::chat_update_message,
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
