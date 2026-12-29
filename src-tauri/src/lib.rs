pub mod chunker;
pub mod cleaner;
pub mod commands;
pub mod db;
pub mod detect;
pub mod engine;
pub mod error;
pub mod files;
pub mod markdown;
pub mod models;
pub mod packager;
pub mod pipeline;
pub mod state;
pub mod tokenizer;

use tauri::Manager;

use crate::db::Database;
use crate::state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = env_logger::try_init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;
            let resource_root = app.path().resource_dir().ok();
            let db_path = data_dir.join("md_forge.db");
            let db = Database::open(&db_path)
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;
            let _ = std::fs::create_dir_all(data_dir.join("assets"));
            let _ = std::fs::create_dir_all(data_dir.join("tessdata"));
            app.manage(AppState::new(db, data_dir, resource_root));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_dashboard_stats,
            commands::get_settings,
            commands::save_settings,
            commands::get_engine_info,
            commands::get_ocr_status,
            commands::clear_ocr_cache,
            commands::open_user_tessdata_dir,
            commands::get_document_asset_data_url,
            commands::open_source_document,
            commands::inspect_paths,
            commands::start_batch_convert,
            commands::cancel_batch_job,
            commands::retry_pdf_page_ocr,
            commands::list_documents,
            commands::get_document,
            commands::save_document_markdown,
            commands::export_markdown_file,
            commands::delete_document,
            commands::analyze_markdown,
            commands::preview_context_pack,
            commands::export_context_pack,
            commands::list_context_packs,
            commands::delete_context_pack,
            commands::clear_history,
            commands::clear_all_data,
            commands::reveal_path,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|err| {
            eprintln!("Fatal MD Forge runtime error: {err}");
        });
}
