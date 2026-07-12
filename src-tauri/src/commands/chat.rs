// AI chat Tauri command and its slash-command dispatch helpers.
//
// `emit_text` and `extract_json` live here as module-private helpers —
// the only consumer is the chat command group, so an extra `chat_util`
// module would be over-engineering.

use crate::adapter::{build_providers, first_available_provider};
use tauri::{Emitter, Manager};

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
    let msg_lower = message.to_lowercase();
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
                                let _ = conn.execute(
                                    "INSERT INTO settings (key, value) VALUES ('active_provider', ?1) \
                                     ON CONFLICT(key) DO UPDATE SET value=?1",
                                    rusqlite::params![p.name()],
                                );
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
    if let Some(provider) = first_available_provider() {
        log::info!(
            "[chat] chat_execute ai call: provider={}",
            provider.display_name()
        );
        emit_text(&app, &format!("Thinking ({}...)", provider.display_name()))
            .await
            .map_err(|e| {
                log::error!("[chat] chat_execute emit thinking failed: error={}", e);
                e
            })?;
        let a = app.clone();
        tokio::task::spawn_blocking(move || {
            let _ = provider.execute(&message, &|line| {
                let _ = a.emit("chat-stream", &line);
            });
        })
        .await
        .map_err(|e| {
            log::error!("[chat] chat_execute ai spawn_blocking failed: error={}", e);
            format!("{}", e)
        })?;
    } else {
        log::warn!("[chat] chat_execute no ai provider available");
        let nl = if msg_lower.contains("你好")
            || msg_lower.contains("hello")
            || msg_lower.contains("hi")
        {
            "Hello! Install claude/codex for AI.\nCommands: /help".to_string()
        } else {
            format!("Got: \"{}\"\nType /help", message)
        };
        emit_text(&app, &nl).await.map_err(|e| {
            log::error!("[chat] chat_execute emit fallback failed: error={}", e);
            e
        })?;
    }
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
