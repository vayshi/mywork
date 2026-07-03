mod commands;
mod db;
mod fs;

use db::AppState;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // Resolve app data dir; log and fall back gracefully on failure
            let app_dir = match app.path().app_data_dir() {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("[Personal OS] Failed to resolve app data dir: {}. Falling back to current dir.", e);
                    std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
                }
            };
            if let Err(e) = std::fs::create_dir_all(&app_dir) {
                eprintln!("[Personal OS] Cannot create data dir {}: {}", app_dir.display(), e);
            }
            let db_path = app_dir.join("personal-os.db");

            let conn = match rusqlite::Connection::open(&db_path) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("[Personal OS] Failed to open SQLite database at {}: {}. Using in-memory fallback.", db_path.display(), e);
                    rusqlite::Connection::open_in_memory()
                        .expect("in-memory SQLite should never fail")
                }
            };
            if let Err(e) = db::init_database(&conn) {
                eprintln!("[Personal OS] Failed to initialize database tables: {}", e);
            }

            app.manage(AppState {
                db: std::sync::Mutex::new(conn),
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Projects
            commands::get_projects,
            commands::create_project,
            commands::update_project,
            commands::delete_project,
            commands::get_project_progress,
            // Task Phases
            commands::get_phases,
            commands::create_phase,
            commands::update_phase,
            commands::delete_phase,
            // Task Mains
            commands::get_task_mains,
            commands::create_task_main,
            commands::update_task_main,
            commands::delete_task_main,
            // Task Subs
            commands::get_task_subs,
            commands::create_task_sub,
            commands::toggle_task_sub,
            commands::update_task_sub,
            commands::delete_task_sub,
            // Kanban
            commands::get_kanban_cards,
            commands::create_kanban_card,
            commands::move_kanban_card,
            commands::delete_kanban_card,
            // Skills
            commands::get_skills,
            commands::upsert_skill,
            commands::scan_skills_directory,
            commands::git_clone_skills,
            // Bookmarks
            commands::get_bookmarks,
            commands::create_bookmark,
            commands::delete_bookmark,
            commands::update_bookmark,
            commands::open_external_url,
            // Reviews
            commands::get_reviews,
            commands::upsert_review,
            commands::generate_daily_review,
            // Settings
            commands::get_setting,
            commands::set_setting,
            // Global Search
            commands::global_search,
            // Backlinks
            commands::find_backlinks,
            // System / CLI / Git
            commands::detect_cli_tool,
            commands::git_status,
            commands::git_commit_push,
            // Chat / AI Agent
            commands::get_context,
            commands::chat_execute,
            // Filesystem
            fs::read_directory_tree,
            fs::read_text_file,
            fs::write_text_file,
            fs::create_directory,
            fs::delete_file,
            fs::rename_file,
            fs::parse_frontmatter,
            fs::get_app_data_dir,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Personal OS");
}
