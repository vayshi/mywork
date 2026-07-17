// AI chat Tauri command and its slash-command dispatch helpers.
//
// `emit_text` and `extract_json` live here as module-private helpers —
// the only consumer is the chat command group, so an extra `chat_util`
// module would be over-engineering.

use crate::adapter::{build_providers, first_available_provider};
use tauri::{Emitter, Manager, State};

/// Whitelist of accepted slash commands: (name, short description).
static ALLOWED_SLASH_COMMANDS: &[(&str, &str)] = &[
    ("help", "显示帮助"),
    ("status", "查看 AI 状态"),
    ("clear", "清除聊天历史"),
    ("provider", "查看/切换 AI 提供者"),
    ("decompose", "AI 分解项目为任务"),
    ("analyze", "AI 分析文件/Skill"),
    ("context", "工作区上下文"),
    ("git", "显示 Git 状态"),
];

/// Entry point for the chat panel. Dispatches slash commands; otherwise
/// forwards the natural-language message to the first available AI CLI.
#[tauri::command]
pub async fn chat_execute(app: tauri::AppHandle, message: String) -> Result<(), String> {
    log::info!("[chat] chat_execute: start");
    let parts: Vec<&str> = message.split_whitespace().collect();
    if message.starts_with('/') {
        let main = parts.first().map(|s| &s[1..]).unwrap_or("");
        log::info!("[chat] chat_execute slash command: cmd={}", main);
        if !ALLOWED_SLASH_COMMANDS.iter().any(|(n, _)| *n == main) {
            let list = ALLOWED_SLASH_COMMANDS
                .iter()
                .map(|(n, d)| format!("/{} — {}", n, d))
                .collect::<Vec<_>>()
                .join("\n");
            emit_text(&app, &format!("Unknown: /{}\n\n{}", main, list))
                .await
                .map_err(|e| {
                    log::error!("[chat] chat_execute emit_text failed: error={}", e);
                    e
                })?;
            return Ok(());
        }
        match main {
            "clear" => {
                // 清空前端聊天显示 + DB 对话历史
                let state = app.state::<crate::db::AppState>();
                if let Ok(conn) = state.db.lock() {
                    if let Err(e) = conn.execute("DELETE FROM chat_messages", []) {
                        log::warn!("[chat] clear messages failed: {}", e);
                    }
                }
                app.emit("chat-clear", ()).map_err(|e| {
                    log::error!("[chat] chat_execute emit chat-clear failed: error={}", e);
                    e.to_string()
                })?;
                return Ok(());
            }
            "help" => {
                let cmds = ALLOWED_SLASH_COMMANDS
                    .iter()
                    .map(|(n, d)| format!("/{} — {}", n, d))
                    .collect::<Vec<_>>()
                    .join("\n");
                let provs = build_providers()
                    .iter()
                    .map(|p| {
                        format!(
                            "  {} — {}",
                            p.display_name(),
                            if p.is_available() { "OK" } else { "not found" }
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                emit_text(
                    &app,
                    &format!(
                        "Commands:\n{}\n\nAI Providers:\n{}\n/provider <name> to switch",
                        cmds, provs
                    ),
                )
                .await?;
            }
            "status" => {
                let mut s = String::from("Status:\n");
                for p in &build_providers() {
                    s.push_str(&format!(
                        "  {}: {}\n",
                        p.display_name(),
                        if p.is_available() {
                            "OK"
                        } else {
                            "not installed"
                        }
                    ));
                }
                emit_text(&app, &s).await?;
            }
            "provider" => match parts.get(1).map(|s| s.to_lowercase()).as_deref() {
                None | Some("list") => {
                    let list = build_providers()
                        .iter()
                        .map(|p| {
                            format!(
                                "  {} — {}",
                                p.display_name(),
                                if p.is_available() { "OK" } else { "not found" }
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    emit_text(
                        &app,
                        &format!("Providers:\n{}\n/provider <name> to switch", list),
                    )
                    .await?;
                }
                Some(name) => {
                    match build_providers()
                        .into_iter()
                        .find(|p| p.name().to_lowercase() == name)
                    {
                        Some(p) if p.is_available() => {
                            let state = app.state::<crate::db::AppState>();
                            if let Ok(conn) = state.db.lock() {
                                if let Err(e) = conn.execute(
                                    "INSERT INTO settings (key, value) VALUES ('active_provider', ?1) \
                                     ON CONFLICT(key) DO UPDATE SET value=?1",
                                    rusqlite::params![p.name()],
                                ) {
                                    log::warn!("[chat] save active_provider failed: {}", e);
                                }
                            }
                            emit_text(&app, &format!("Switched to {}", p.display_name())).await?
                        }
                        Some(p) => {
                            emit_text(&app, &format!("{} not available", p.display_name())).await?
                        }
                        None => {
                            emit_text(&app, &format!("Unknown: {}. /provider list", name)).await?
                        }
                    }
                }
            },
            "decompose" => {
                let desc = parts.get(1..).map(|s| s.join(" ")).unwrap_or_default();
                if desc.is_empty() {
                    emit_text(
                        &app,
                        "/decompose <description>\nExample: /decompose Build an API gateway",
                    )
                    .await?;
                } else {
                    run_decompose(&app, &desc).await?;
                }
            }
            "analyze" => {
                let target = parts.get(1..).map(|s| s.join(" ")).unwrap_or_default();
                if target.is_empty() {
                    emit_text(
                        &app,
                        "/analyze <file_path>\nExample: /analyze skills/pm-sop.md",
                    )
                    .await?;
                } else {
                    run_analyze(&app, &target).await?;
                }
            }
            "context" => {
                run_context(&app).await?;
            }
            "git" => {
                let out = std::process::Command::new("git")
                    .args(["status", "--short", "--branch"])
                    .output();
                let text = match out {
                    Ok(o) => String::from_utf8_lossy(&o.stdout).to_string(),
                    Err(e) => format!("git: {}", e),
                };
                emit_text(&app, &text).await?;
            }
            _ => {}
        }
        return Ok(());
    }
    // 非 slash 命令：走 Agent Loop（HTTP 优先，CLI 回退）
    log::info!("[chat] chat_execute agent loop dispatch");
    crate::agent::loop_runner::run(&app, &message)
        .await
        .map_err(|e| {
            log::error!("[chat] chat_execute agent loop failed: error={}", e);
            e
        })?;
    Ok(())
}

/// Stream a multi-line text payload to the frontend line by line with a
/// small inter-line delay so the UI can render progressively.
async fn emit_text(app: &tauri::AppHandle, text: &str) -> Result<(), String> {
    for line in text.lines() {
        app.emit("chat-stream", line.to_string()).map_err(|e| {
            log::error!("[chat] emit_text emit failed: error={}", e);
            e.to_string()
        })?;
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    Ok(())
}

/// Ask the AI to break a project description into a JSON plan and persist
/// the resulting phases/tasks/subs to the database.
async fn run_decompose(app: &tauri::AppHandle, desc: &str) -> Result<(), String> {
    use serde_json::Value;
    log::info!("[chat] run_decompose: start");
    // 无可用 CLI 时给出友好提示（保留旧行为，不白屏/不 panic）
    if crate::adapter::first_available_provider().is_none() {
        log::warn!("[chat] run_decompose no ai provider found");
        emit_text(
            app,
            "No AI CLI found. Install claude/codex/opencode/gemini.",
        )
        .await
        .map_err(|e| {
            log::error!("[chat] run_decompose emit no_provider failed: error={}", e);
            e
        })?;
        return Ok(());
    }
    emit_text(app, "AI analyzing...").await.map_err(|e| {
        log::error!("[chat] run_decompose emit analyzing failed: error={}", e);
        e
    })?;
    // 复用共享 helper：同一套 prompt 与 JSON 解析逻辑（含流式 emit）
    let a = app.clone();
    let value = crate::commands::plan::build_plan_from_provider(
        desc,
        Some(std::sync::Arc::new(move |line| {
            let _ = a.emit("chat-stream", line);
        })),
    )
    .await
    .map_err(|e| {
        log::error!("[chat] run_decompose build_plan failed: error={}", e);
        e
    })?;
    let summary = {
        let v: Value = value;
        let title = v["title"].as_str().unwrap_or("AI Project");
        let desc_text = v["description"].as_str().unwrap_or("");
        let pid = uuid::Uuid::new_v4().to_string();
        let state = app.state::<crate::db::AppState>();
        let mut db = state.db.lock().map_err(|e| {
            log::error!("[chat] run_decompose db lock failed: error={}", e);
            e.to_string()
        })?;
        // 用事务包裹 projects + phases/mains/subs 的写入，保证原子性
        let tx = db.transaction().map_err(|e| {
            log::error!("[chat] run_decompose transaction begin failed: error={}", e);
            e.to_string()
        })?;
        tx.execute("INSERT INTO projects (id,title,description,owner,due_date,progress) VALUES (?1,?2,?3,'AI','',0)", rusqlite::params![pid, title, desc_text]).map_err(|e| {
            log::error!("[chat] run_decompose insert project failed: pid={} error={}", pid, e);
            e.to_string()
        })?;
        let mut pc = 0u32;
        let mut sc = 0u32;
        if let Some(phases) = v["phases"].as_array() {
            for (pi, ph) in phases.iter().enumerate() {
                let p_id = uuid::Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT INTO task_phases (id,project_id,title,sort_order) VALUES (?1,?2,?3,?4)",
                    rusqlite::params![
                        p_id,
                        pid,
                        ph["title"].as_str().unwrap_or("Phase"),
                        pi as i32
                    ],
                )
                .map_err(|e| {
                    log::error!(
                        "[chat] run_decompose insert phase failed: pid={} pi={} error={}",
                        pid,
                        pi,
                        e
                    );
                    e.to_string()
                })?;
                pc += 1;
                if let Some(tasks) = ph["tasks"].as_array() {
                    for (ti, t) in tasks.iter().enumerate() {
                        let mid = uuid::Uuid::new_v4().to_string();
                        tx.execute("INSERT INTO task_mains (id,phase_id,title,status,sort_order) VALUES (?1,?2,?3,'pending',?4)", rusqlite::params![mid,p_id,t["title"].as_str().unwrap_or("Task"),ti as i32]).map_err(|e| {
                            log::error!("[chat] run_decompose insert task_main failed: pid={} pi={} ti={} error={}", pid, pi, ti, e);
                            e.to_string()
                        })?;
                        if let Some(subs) = t["subs"].as_array() {
                            for (si, s) in subs.iter().enumerate() {
                                tx.execute("INSERT INTO task_subs (id,main_id,title,assignee,due_date,completed,sort_order) VALUES (?1,?2,?3,?4,?5,0,?6)", rusqlite::params![uuid::Uuid::new_v4().to_string(),mid,s["title"].as_str().unwrap_or("Subtask"),s["assignee"].as_str().unwrap_or(""),s["due"].as_str().unwrap_or(""),si as i32]).map_err(|e| {
                                    log::error!("[chat] run_decompose insert task_sub failed: mid={} si={} error={}", mid, si, e);
                                    e.to_string()
                                })?;
                                sc += 1;
                            }
                        }
                    }
                }
            }
        }
        tx.commit().map_err(|e| {
            log::error!(
                "[chat] run_decompose commit failed: pid={} error={}",
                pid,
                e
            );
            e.to_string()
        })?;
        format!(
            "Project {} created ({} phases, {} subtasks). View in Project tab.",
            title, pc, sc
        )
    };
    emit_text(app, &summary).await.map_err(|e| {
        log::error!("[chat] run_decompose emit summary failed: error={}", e);
        e
    })?;
    Ok(())
}

/// Read a file and ask the AI to summarize / analyze it.
/// The file path is validated against the workspace root before reading.
async fn run_analyze(app: &tauri::AppHandle, path: &str) -> Result<(), String> {
    log::info!("[chat] run_analyze: start path={}", path);
    let state = app.state::<crate::db::AppState>();
    let safe = {
        let conn = state.db.lock().map_err(|e| {
            log::error!(
                "[chat] run_analyze db lock failed: path={} error={}",
                path,
                e
            );
            e.to_string()
        })?;
        let workspace_root =
            crate::db::get_setting_sync(&conn, "workspace_root").unwrap_or_else(|_| {
                std::env::current_dir()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default()
            });
        drop(conn);
        let root = std::path::Path::new(workspace_root.trim());
        crate::fs::validate_path(path, root).map_err(|e| {
            log::error!(
                "[chat] run_analyze validate_path failed: path={} error={}",
                path,
                e
            );
            e
        })?
    };
    let provider = first_available_provider().ok_or_else(|| {
        log::error!("[chat] run_analyze no ai provider found: path={}", path);
        "No AI CLI found".to_string()
    })?;
    let content = std::fs::read_to_string(&safe).map_err(|e| {
        log::error!(
            "[chat] run_analyze read file failed: path={} error={}",
            safe.display(),
            e
        );
        format!("Cannot read {}: {}", safe.display(), e)
    })?;
    emit_text(
        app,
        &format!("{} analyzing {}...", provider.display_name(), path),
    )
    .await
    .map_err(|e| {
        log::error!(
            "[chat] run_analyze emit analyzing failed: path={} error={}",
            path,
            e
        );
        e
    })?;
    let prompt = format!(
        "Analyze this file. Provide: 1) Summary 2) Key points 3) Suggestions.\n\n=== {} ===\n{}",
        path, content
    );
    let a = app.clone();
    tokio::task::spawn_blocking(move || {
        let _ = provider.execute(&prompt, &|line| {
            let _ = a.emit("chat-stream", &line);
        });
    })
    .await
    .map_err(|e| {
        log::error!(
            "[chat] run_analyze spawn_blocking failed: path={} error={}",
            path,
            e
        );
        format!("{}", e)
    })?;
    Ok(())
}

/// Print a snapshot of the current workspace context to the chat panel.
async fn run_context(app: &tauri::AppHandle) -> Result<(), String> {
    log::info!("[chat] run_context: start");
    let mut ctx = String::from("=== Workspace Context ===\n");
    if let Ok(out) = std::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
    {
        ctx.push_str(&format!(
            "Git branch: {}\n",
            String::from_utf8_lossy(&out.stdout).trim()
        ));
    }
    ctx.push_str(&format!("Platform: {}\n", std::env::consts::OS));
    ctx.push_str("Modules: projects, skills, writing, review, online-docs, settings\n\nType /help for commands.");
    emit_text(app, &ctx).await.map_err(|e| {
        log::error!("[chat] run_context emit failed: error={}", e);
        e
    })?;
    Ok(())
}

// ═══════ 对话历史持久化（U5）═══════

/// 对话历史记录（对应 chat_messages 表）。
#[derive(Debug, Clone, serde::Serialize)]
pub struct ChatMessage {
    pub id: String,
    pub role: String,
    pub content: String,
    pub tool_calls: String,
    pub tool_call_id: String,
    pub tool_name: String,
    pub seq: i64,
    pub created_at: String,
}

/// 查询最近 N 条对话历史（按 seq 升序返回，便于前端直接渲染）。
/// 默认 limit=100，最大 500。
#[tauri::command]
pub fn list_chat_messages(
    state: State<crate::db::AppState>,
    limit: Option<i64>,
) -> Result<Vec<ChatMessage>, String> {
    let limit = limit.unwrap_or(100).clamp(1, 500);
    let db = state.db.lock().map_err(|e| {
        log::error!("[chat] list_chat_messages lock failed: error={}", e);
        e.to_string()
    })?;
    // 子查询先按 seq DESC 取最近 limit 条，外层再按 seq ASC 返回（最早在前）
    let mut stmt = db
        .prepare(
            "SELECT id, role, content, tool_calls, tool_call_id, tool_name, seq, created_at \
             FROM (SELECT id, role, content, tool_calls, tool_call_id, tool_name, seq, created_at \
                   FROM chat_messages ORDER BY seq DESC LIMIT ?1) \
             ORDER BY seq ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows: Vec<ChatMessage> = stmt
        .query_map(rusqlite::params![limit], |row| {
            Ok(ChatMessage {
                id: row.get(0)?,
                role: row.get(1)?,
                content: row.get(2)?,
                tool_calls: row.get(3)?,
                tool_call_id: row.get(4)?,
                tool_name: row.get(5)?,
                seq: row.get(6)?,
                created_at: row.get(7)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 清空所有对话历史。
#[tauri::command]
pub fn clear_chat_messages(state: State<crate::db::AppState>) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[chat] clear_chat_messages lock failed: error={}", e);
        e.to_string()
    })?;
    db.execute("DELETE FROM chat_messages", []).map_err(|e| {
        log::error!("[chat] clear_chat_messages delete failed: error={}", e);
        e.to_string()
    })?;
    log::info!("[chat] clear_chat_messages: all messages cleared");
    Ok(())
}

// ═══════ 对话历史持久化内部接口（供 agent::loop_runner 调用）═══════

/// 加载最近 N 条历史消息，返回 Message 列表（最早在前）。
/// 供 Agent Loop 在循环开始时注入上下文。
/// 按 seq 升序排序以避免同时间戳导致的顺序不确定（R6）。
pub fn load_recent_messages(
    conn: &rusqlite::Connection,
    limit: i64,
) -> Vec<crate::agent::types::Message> {
    // 子查询先按 seq DESC 取最近 limit 条，外层再按 seq ASC 返回（最早在前）
    let mut stmt = match conn.prepare(
        "SELECT role, content, tool_calls, tool_call_id, tool_name \
         FROM (SELECT role, content, tool_calls, tool_call_id, tool_name, seq \
               FROM chat_messages ORDER BY seq DESC LIMIT ?1) \
         ORDER BY seq ASC",
    ) {
        Ok(s) => s,
        Err(e) => {
            log::error!("[chat] load_recent_messages prepare failed: error={}", e);
            return Vec::new();
        }
    };
    let rows: Vec<crate::agent::types::Message> = stmt
        .query_map(rusqlite::params![limit], |row| {
            let role: String = row.get(0)?;
            let content: String = row.get(1)?;
            let tool_calls_json: String = row.get(2).unwrap_or_default();
            let tool_call_id: String = row.get(3).unwrap_or_default();
            let tool_name: String = row.get(4).unwrap_or_default();
            // 反序列化 tool_calls
            let tool_calls: Vec<crate::agent::types::ToolCall> =
                if tool_calls_json.is_empty() || tool_calls_json == "[]" {
                    Vec::new()
                } else {
                    serde_json::from_str(&tool_calls_json).unwrap_or_default()
                };
            Ok(crate::agent::types::Message {
                role,
                content,
                tool_calls,
                tool_call_id,
                tool_name,
            })
        })
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|r| r.ok())
        .collect();
    rows
}

/// 批量保存消息到 chat_messages 表（使用事务保证原子性）。
/// 每条消息递增 seq，避免同事务时间戳相同导致排序错乱（R6）。
pub fn save_messages(conn: &mut rusqlite::Connection, messages: &[crate::agent::types::Message]) {
    let tx = match conn.transaction() {
        Ok(t) => t,
        Err(e) => {
            log::error!("[chat] save_messages transaction begin failed: error={}", e);
            return;
        }
    };
    // 查询当前最大 seq 作为本次写入的起点
    let mut next_seq: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM chat_messages",
            [],
            |r| r.get(0),
        )
        .unwrap_or(1);
    for msg in messages {
        let id = uuid::Uuid::new_v4().to_string();
        let tool_calls_json = if msg.tool_calls.is_empty() {
            "[]".to_string()
        } else {
            serde_json::to_string(&msg.tool_calls).unwrap_or_else(|_| "[]".to_string())
        };
        if let Err(e) = tx.execute(
            "INSERT INTO chat_messages (id, role, content, tool_calls, tool_call_id, tool_name, seq) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![id, msg.role, msg.content, tool_calls_json, msg.tool_call_id, msg.tool_name, next_seq],
        ) {
            log::error!(
                "[chat] save_messages insert failed: role={} error={}",
                msg.role,
                e
            );
            if let Err(e) = tx.rollback() {
                log::warn!("[chat] save_messages rollback failed: {}", e);
            }
            return;
        }
        next_seq += 1;
    }
    if let Err(e) = tx.commit() {
        log::error!("[chat] save_messages commit failed: error={}", e);
        return;
    }
    log::info!("[chat] save_messages: saved {} messages", messages.len());
}
