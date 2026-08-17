mod adapter;
mod agent;
mod commands;
mod db;
mod fs;
mod knowledge_core;
mod logger;
mod secrets;
mod wiki;

use db::AppState;
use log::LevelFilter;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, RwLock};
use tauri::Manager;
use tokio::sync::Notify;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 早期初始化日志器（用 temp_dir），保证启动期间所有日志宏生效。
    // dev=Debug 全量输出，prod=Info 仅信息级以上。
    let default_level = if cfg!(debug_assertions) {
        LevelFilter::Debug
    } else {
        LevelFilter::Info
    };
    logger::DualLogger::init_early(default_level);
    log::info!("[boot] personal-os starting (level={})", default_level);

    tauri::Builder::default()
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            // 切换日志目录到正式位置（app_data_dir/logs）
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
            // 切换日志到 app_data_dir/logs/
            logger::set_log_dir(&app_dir.join("logs"));

            let db_path = app_dir.join("personal-os.db");
            log::info!("[boot] db path: {}", db_path.display());

            let conn = rusqlite::Connection::open(&db_path).map_err(|e| {
                let msg = format!(
                    "无法打开数据库 {}: {}。请检查文件权限和磁盘空间。",
                    db_path.display(),
                    e
                );
                log::error!("[boot] {}", msg);
                msg
            })?;
            db::init_database(&conn).map_err(|e| {
                let msg = format!("数据库初始化失败: {}", e);
                log::error!("[boot] {}", msg);
                msg
            })?;
            log::info!("[boot] database initialized");

            // 存量明文密钥 → OS 钥匙串的一次性迁移（幂等；keyring 不可用时保留明文重试）。
            secrets::migrate_legacy_secrets(&conn);

            let sentinel_on = conn
                .query_row(
                    "SELECT value FROM settings WHERE key='sentinel_enabled'",
                    [],
                    |r| r.get::<_, String>(0),
                )
                .map(|v| v == "true" || v == "1")
                .unwrap_or(false);

            // ── flowix-core 知识库（T1）：Markdown 真源 + 可重建 index.db ──
            let knowledge_dir = app_dir.join("knowledge");
            if let Err(e) = std::fs::create_dir_all(&knowledge_dir) {
                log::error!(
                    "[boot] cannot create knowledge dir {}: {}",
                    knowledge_dir.display(),
                    e
                );
            }
            let mut kb_memo_file = flowix_core::memo_file::MemoFile::new(knowledge_dir.clone());
            if let Err(e) =
                crate::knowledge_core::ensure_default_notebook(&knowledge_dir, &kb_memo_file)
            {
                log::error!("[boot] ensure default knowledge notebook failed: {}", e);
            }
            kb_memo_file
                .set_current_notebook(Some(crate::knowledge_core::DEFAULT_NOTEBOOK_ID.to_string()));
            let knowledge = Arc::new(RwLock::new(kb_memo_file));

            app.manage(AppState {
                db: std::sync::Mutex::new(conn),
                sentinel_dirty: Arc::new(AtomicBool::new(false)),
                sentinel_notify: Arc::new(Notify::new()),
                sentinel_enabled: Arc::new(AtomicBool::new(sentinel_on)),
                mcp_manager: Arc::new(std::sync::Mutex::new(agent::mcp::McpServerManager::new())),
                // 飞书 Client：构造时仅创建 reqwest::Client（30s 超时），不发任何网络请求。
                // 使用 tokio::sync::Mutex 允许 dispatch 跨 await 持有锁（FeishuClient 方法均为 async）。
                feishu_client: Arc::new(tokio::sync::Mutex::new(
                    adapter::feishu::FeishuClient::new().map_err(|e| {
                        let msg = format!("FeishuClient init failed: {}", e);
                        log::error!("[boot] {}", msg);
                        msg
                    })?,
                )),
                knowledge,
                agent_cancel: Arc::new(AtomicBool::new(false)),
                agent_inbox: Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new())),
            });

            agent::sentinel::start_sentinel_watcher(app.handle().clone());
            app.state::<AppState>().mark_sentinel_dirty();

            // 启动 Dream 记忆整合引擎后台 watcher（U5）。
            // 默认 dream_enabled=false，watcher 会持续 tick 但跳过实际整合，
            // 用户开启后立即生效（每 tick 重新读 DB 配置）。
            agent::dream::start_dream_watcher(app.handle().clone());

            {
                let h = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let st = h.state::<AppState>();
                    if let Err(e) = crate::commands::knowledge::rebuild_kb_index_impl(&st) {
                        log::warn!("[boot] KB rebuild failed: {}", e);
                    }
                });
            }

            // 启动时从 settings 读取 mcp_servers_config 并自动重连已配置的 server。
            // 失败时仅记录日志，不阻塞应用启动。
            {
                let h = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let st = h.state::<AppState>();
                    agent::mcp::auto_connect_from_config(&st).await;
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::projects::get_projects,
            commands::projects::create_project,
            commands::projects::update_project,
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
            commands::projects::get_due_subs,
            commands::projects::get_completion_trend,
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
            commands::skills::reorder_skills_in_category,
            commands::skills::debug_skills_state,
            commands::skills::get_sops,
            commands::skills::get_sop,
            commands::skills::create_sop,
            commands::skills::update_sop,
            commands::skills::delete_sop,
            commands::skills::generate_sop_from_skill,
            commands::bookmarks::get_bookmarks,
            commands::chat::agent_cancel,
            commands::chat::agent_steer,
            commands::bookmarks::get_bookmark,
            commands::bookmarks::get_archived_bookmarks,
            commands::bookmarks::get_favorite_bookmarks,
            commands::bookmarks::create_bookmark,
            commands::bookmarks::delete_bookmark,
            commands::bookmarks::update_bookmark,
            commands::bookmarks::update_bookmark_notes,
            commands::bookmarks::toggle_bookmark_favorite,
            commands::bookmarks::toggle_bookmark_archived,
            commands::bookmarks::search_bookmarks,
            commands::bookmarks::ai_tag_bookmark,
            commands::bookmarks::ai_summarize_bookmark,
            commands::bookmarks::open_external_url,
            commands::dashboard::get_dashboard_sections,
            commands::dashboard::create_dashboard_section,
            commands::dashboard::update_dashboard_section,
            commands::dashboard::delete_dashboard_section,
            commands::dashboard::reorder_dashboard_sections,
            commands::dashboard::get_dashboard_cards,
            commands::dashboard::create_dashboard_card,
            commands::dashboard::update_dashboard_card,
            commands::dashboard::delete_dashboard_card,
            commands::dashboard::reorder_dashboard_cards,
            commands::dashboard::complete_pomodoro,
            commands::dashboard::get_pomodoro_stats,
            commands::dashboard::get_pomodoro_today,
            commands::dashboard::get_focus_seconds,
            commands::dashboard::get_countdowns,
            commands::dashboard::create_countdown,
            commands::dashboard::update_countdown,
            commands::dashboard::delete_countdown,
            commands::dashboard::get_dashboard_week_tasks,
            commands::dashboard::get_project_recent_subs,
            commands::reviews::get_reviews,
            commands::reviews::upsert_review,
            commands::reviews::generate_daily_review,
            commands::system::get_setting,
            commands::system::set_setting,
            commands::system::get_context,
            commands::memory::list_learnings,
            commands::memory::get_learning,
            commands::memory::create_learning,
            commands::memory::update_learning,
            commands::memory::delete_learning,
            commands::memory::list_decisions,
            commands::memory::get_decision,
            commands::memory::create_decision,
            commands::memory::update_decision,
            commands::memory::delete_decision,
            commands::memory::list_strategy_docs,
            commands::memory::get_strategy_doc,
            commands::memory::create_strategy_doc,
            commands::memory::update_strategy_doc,
            commands::memory::delete_strategy_doc,
            commands::wiki::wiki_get_index,
            commands::wiki::wiki_ingest,
            commands::wiki::wiki_lint,
            commands::search::global_search,
            commands::system::git_status,
            commands::system::git_commit_push,
            commands::system::list_ai_providers,
            commands::system::get_provider_config,
            commands::system::set_provider_config,
            commands::system::test_provider_connection,
            commands::system::get_feishu_config,
            commands::system::set_feishu_config,
            commands::system::test_feishu_connection,
            commands::system::get_log_file_path,
            commands::chat::chat_execute,
            commands::chat::list_chat_messages,
            commands::chat::clear_chat_messages,
            commands::concierge::concierge_plan,
            commands::concierge::create_project_from_plan,
            commands::knowledge::rebuild_kb_index,
            commands::knowledge::search_kb,
            knowledge_core::kb_note_create,
            knowledge_core::kb_note_read,
            knowledge_core::kb_note_update,
            knowledge_core::kb_note_delete,
            knowledge_core::kb_note_rebuild_index,
            knowledge_core::kb_note_search,
            fs::read_directory_tree,
            fs::read_text_file,
            fs::write_text_file,
            fs::create_directory,
            fs::delete_file,
            fs::rename_file,
            agent::sentinel::get_health_scores,
            agent::sentinel::get_risk_findings,
            agent::sentinel::dismiss_finding,
            agent::sentinel::rescan_sentinel,
            agent::sentinel::get_sentinel_enabled,
            agent::sentinel::set_sentinel_enabled,
            agent::sentinel::get_sentinel_report,
            agent::sentinel::apply_sentinel_suggestion,
            agent::dream::trigger_dream,
            agent::dream::get_dream_status,
            agent::dream::get_dream_config,
            agent::dream::set_dream_config,
            commands::mcp::mcp_list_servers,
            commands::mcp::mcp_start_server,
            commands::mcp::mcp_stop_server,
            commands::mcp::mcp_get_tools,
            commands::mcp::mcp_call_tool,
            commands::mcp::mcp_get_config,
            commands::mcp::mcp_set_config,
            commands::mcp::mcp_remove_server,
            commands::system::get_cost_summary,
            commands::system::get_tool_call_stats,
            commands::system::get_model_pricing_config,
            commands::system::set_model_pricing_config,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            log::error!("[boot] tauri run failed: {}", e);
            std::process::exit(1);
        });
}
