mod app_db;
mod commands;
mod db;
mod types;

use app_db::AppDb;
use db::create_db_manager;
use tauri::Manager;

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
            commands::ai_assist_stream,
            commands::ai_quick_fix,
            commands::ai_tab_name,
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
            commands::export_query_results,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
