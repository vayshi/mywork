mod adapter;
mod agent;
mod commands;
mod db;
mod fs;

use db::AppState;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::Manager;
use tokio::sync::Notify;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let default_level = if cfg!(debug_assertions) {
        "debug"
    } else {
        "info"
    };
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(default_level))
        .format_timestamp_secs()
        .try_init()
        .ok();

    tauri::Builder::default()
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let app_dir = match app.path().app_data_dir() {
                Ok(d) => d,
                Err(e) => {
                    log::error!(
                        "Failed to resolve app data dir: {}. Falling back to current dir.",
                        e
                    );
                    std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
                }
            };
            if let Err(e) = std::fs::create_dir_all(&app_dir) {
                log::error!("Cannot create data dir {}: {}", app_dir.display(), e);
            }
            let db_path = app_dir.join("personal-os.db");

            let conn = match rusqlite::Connection::open(&db_path) {
                Ok(c) => c,
                Err(e) => {
                    log::error!(
                        "Failed to open SQLite database at {}: {}. Using in-memory fallback.",
                        db_path.display(),
                        e
                    );
                    rusqlite::Connection::open_in_memory()
                        .expect("in-memory SQLite should never fail")
                }
            };
            if let Err(e) = db::init_database(&conn) {
                log::error!("Failed to initialize database tables: {}", e);
            }

            let sentinel_on = conn
                .query_row(
                    "SELECT value FROM settings WHERE key='sentinel_enabled'",
                    [],
                    |r| r.get::<_, String>(0),
                )
                .map(|v| v == "true" || v == "1")
                .unwrap_or(false);

            app.manage(AppState {
                db: std::sync::Mutex::new(conn),
                sentinel_dirty: Arc::new(AtomicBool::new(false)),
                sentinel_notify: Arc::new(Notify::new()),
                sentinel_enabled: Arc::new(AtomicBool::new(sentinel_on)),
            });

            agent::start_sentinel_watcher(app.handle().clone());
            app.state::<AppState>().mark_sentinel_dirty();

            {
                let h = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let st = h.state::<AppState>();
                    let _ = crate::commands::knowledge::rebuild_kb_index_impl(&st);
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::projects::get_projects,
            commands::projects::create_project,
            commands::projects::delete_project,
            commands::projects::get_project_progress,
            commands::projects::get_phases,
            commands::projects::create_phase,
            commands::projects::update_phase,
            commands::projects::delete_phase,
            commands::projects::get_task_mains,
            commands::projects::create_task_main,
            commands::projects::update_task_main,
            commands::projects::delete_task_main,
            commands::projects::get_task_subs,
            commands::projects::create_task_sub,
            commands::projects::toggle_task_sub,
            commands::projects::update_task_sub,
            commands::projects::delete_task_sub,
            commands::projects::bulk_toggle_task_subs,
            commands::projects::move_task_sub,
            commands::projects::get_kanban_cards,
            commands::projects::get_selectable_task_subs,
            commands::projects::create_kanban_card,
            commands::projects::move_kanban_card,
            commands::projects::delete_kanban_card,
            commands::projects::create_task_relation,
            commands::projects::get_task_relations,
            commands::projects::delete_task_relation,
            commands::projects::get_gantt_data,
            commands::projects::get_task_activity,
            commands::projects::get_due_tasks,
            commands::skills::get_skills,
            commands::skills::upsert_skill,
            commands::skills::scan_skills_directory,
            commands::skills::translate_skill_excerpts,
            commands::skills::get_skill_categories,
            commands::skills::create_skill_category,
            commands::skills::update_skill_category,
            commands::skills::delete_skill_category,
            commands::skills::move_skill_category,
            commands::skills::reorder_skill_categories,
            commands::skills::debug_skills_state,
            commands::bookmarks::get_bookmarks,
            commands::bookmarks::create_bookmark,
            commands::bookmarks::delete_bookmark,
            commands::bookmarks::update_bookmark,
            commands::bookmarks::open_external_url,
            commands::dashboard::get_dashboard_sections,
            commands::dashboard::create_dashboard_section,
            commands::dashboard::update_dashboard_section,
            commands::dashboard::delete_dashboard_section,
            commands::dashboard::get_dashboard_cards,
            commands::dashboard::create_dashboard_card,
            commands::dashboard::update_dashboard_card,
            commands::dashboard::delete_dashboard_card,
            commands::dashboard::complete_pomodoro,
            commands::dashboard::get_pomodoro_stats,
            commands::dashboard::get_focus_seconds,
            commands::dashboard::get_countdowns,
            commands::dashboard::create_countdown,
            commands::dashboard::update_countdown,
            commands::dashboard::delete_countdown,
            commands::dashboard::get_dashboard_week_tasks,
            commands::reviews::get_reviews,
            commands::reviews::upsert_review,
            commands::reviews::generate_daily_review,
            commands::system::get_setting,
            commands::system::set_setting,
            commands::search::global_search,
            commands::system::detect_cli_tool,
            commands::system::git_status,
            commands::system::git_commit_push,
            commands::chat::chat_execute,
            commands::concierge::concierge_plan,
            commands::concierge::create_project_from_plan,
            commands::knowledge::rebuild_kb_index,
            commands::knowledge::search_kb,
            fs::read_directory_tree,
            fs::read_text_file,
            fs::write_text_file,
            fs::create_directory,
            fs::delete_file,
            fs::rename_file,
            agent::get_health_scores,
            agent::get_risk_findings,
            agent::dismiss_finding,
            agent::rescan_sentinel,
            agent::get_sentinel_enabled,
            agent::set_sentinel_enabled,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Personal OS");
}
