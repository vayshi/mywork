// Project / Task / Kanban Tauri commands.
//
// Covers: projects, task phases, task mains, task subs, kanban cards,
// and the derived `get_project_progress` query.

use super::{new_id, now_str, KanbanCard, Project, TaskMain, TaskPhase, TaskRelation, TaskSub};
use crate::commands::knowledge::{delete_kb_entry, upsert_kb_entry};
use crate::db::AppState;
use rusqlite::Connection;
use serde::Serialize;
use std::collections::HashSet;
use tauri::State;

// ═══════ PROJECTS ═══════

/// 列出所有项目，按创建时间倒序。
#[tauri::command]
pub fn get_projects(state: State<AppState>) -> Result<Vec<Project>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[projects] get_projects lock failed: error={}", e);
        e.to_string()
    })?;
    get_projects_impl(&db)
}

fn get_projects_impl(db: &Connection) -> Result<Vec<Project>, String> {
    let mut stmt = db
        .prepare("SELECT id, title, description, owner, due_date, progress, tags FROM projects ORDER BY created_at DESC")
        .map_err(|e| {
            log::error!("[projects] get_projects prepare failed: error={}", e);
            e.to_string()
        })?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Project {
                id: row.get(0)?,
                title: row.get(1)?,
                description: row.get(2)?,
                owner: row.get(3)?,
                due_date: row.get(4)?,
                progress: row.get(5)?,
                tags: row.get(6)?,
            })
        })
        .map_err(|e| {
            log::error!("[projects] get_projects query_map failed: error={}", e);
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 创建新项目，progress 初始为 0.0。
#[tauri::command]
pub fn create_project(
    state: State<AppState>,
    title: String,
    description: String,
    owner: String,
    due_date: String,
) -> Result<Project, String> {
    let start = std::time::Instant::now();
    log::info!(
        "[projects] create_project: start title={} owner={}",
        title,
        owner
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] create_project lock failed: duration_ms={} title={} error={}",
            start.elapsed().as_millis(),
            title,
            e
        );
        e.to_string()
    })?;
    let project = create_project_impl(&db, &title, &description, &owner, &due_date)?;
    // 增量更新知识库索引：title 为标题，description 为正文
    upsert_kb_entry(
        &db,
        "project",
        &project.id,
        &project.title,
        &description,
        Some(&project.id),
    );
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] create_project: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        project.id
    );
    Ok(project)
}

fn create_project_impl(
    db: &Connection,
    title: &str,
    description: &str,
    owner: &str,
    due_date: &str,
) -> Result<Project, String> {
    let id = new_id();
    db.execute("INSERT INTO projects (id, title, description, owner, due_date, progress, tags, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, 0.0, '[]', ?6, ?6)", rusqlite::params![id, title, description, owner, due_date, now_str()]).map_err(|e| {
        log::error!("[projects] create_project db failed: title={} error={}", title, e);
        e.to_string()
    })?;
    Ok(Project {
        id,
        title: title.to_string(),
        description: description.to_string(),
        owner: owner.to_string(),
        due_date: due_date.to_string(),
        progress: 0.0,
        tags: "[]".to_string(),
    })
}

/// 更新项目的可变字段并刷新 updated_at。
#[tauri::command]
pub fn update_project(
    state: State<AppState>,
    id: String,
    title: String,
    description: String,
    owner: String,
    due_date: String,
    progress: f64,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[projects] update_project: start id={} title={}", id, title);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] update_project lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute("UPDATE projects SET title=?1, description=?2, owner=?3, due_date=?4, progress=?5, updated_at=?6 WHERE id=?7", rusqlite::params![title, description, owner, due_date, progress, now_str(), id]).map_err(|e| {
        log::error!("[projects] update_project db failed: duration_ms={} id={} error={}", start.elapsed().as_millis(), id, e);
        e.to_string()
    })?;
    // 增量更新知识库索引
    upsert_kb_entry(&db, "project", &id, &title, &description, Some(&id));
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] update_project: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 删除项目（级联删除 phases/mains/subs）。
#[tauri::command]
pub fn delete_project(state: State<AppState>, id: String) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[projects] delete_project: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] delete_project lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    delete_project_impl(&db, &id)?;
    // 清理 dashboard_cards / countdowns 中残留的 source_project_id 引用（无外键约束，需手动清理）
    let _ = db.execute(
        "UPDATE dashboard_cards SET source_project_id='' WHERE source_project_id=?1",
        rusqlite::params![id],
    );
    let _ = db.execute(
        "UPDATE countdowns SET source_project_id='' WHERE source_project_id=?1",
        rusqlite::params![id],
    );
    // 从知识库索引中删除项目（级联删除的 task_subs 也需清理 FTS）
    delete_kb_entry(&db, "project", &id);
    // 清理该项目下所有 task_subs 的 FTS 条目
    let task_ids: Vec<String> = db.prepare("SELECT ts.id FROM task_subs ts JOIN task_mains tm ON ts.main_id = tm.id JOIN task_phases tp ON tm.phase_id = tp.id WHERE tp.project_id=?1")
        .map_err(|e| { log::error!("[projects] delete_project prepare tasks failed: duration_ms={} id={} error={}", start.elapsed().as_millis(), id, e); e.to_string() })?
        .query_map(rusqlite::params![id], |r| r.get(0))
        .map_err(|e| { log::error!("[projects] delete_project query tasks failed: duration_ms={} id={} error={}", start.elapsed().as_millis(), id, e); e.to_string() })?
        .filter_map(|r| r.ok())
        .collect();
    for tid in &task_ids {
        delete_kb_entry(&db, "task", tid);
    }
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] delete_project: done duration_ms={} id={} fts_cleaned={}",
        start.elapsed().as_millis(),
        id,
        task_ids.len()
    );
    Ok(())
}

fn delete_project_impl(db: &Connection, id: &str) -> Result<(), String> {
    db.execute("DELETE FROM projects WHERE id=?1", rusqlite::params![id])
        .map_err(|e| {
            log::error!("[projects] delete_project db failed: id={} error={}", id, e);
            e.to_string()
        })?;
    Ok(())
}

// ═══════ TASK PHASES ═══════

/// 列出指定项目的所有阶段，按 sort_order 排序。
#[tauri::command]
pub fn get_phases(state: State<AppState>, project_id: String) -> Result<Vec<TaskPhase>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] get_phases lock failed: project_id={} error={}",
            project_id,
            e
        );
        e.to_string()
    })?;
    let mut stmt = db.prepare("SELECT id, project_id, title, target_date, phase_type, sort_order FROM task_phases WHERE project_id=?1 ORDER BY sort_order").map_err(|e| {
        log::error!("[projects] get_phases prepare failed: project_id={} error={}", project_id, e);
        e.to_string()
    })?;
    let rows = stmt
        .query_map(rusqlite::params![project_id], |row| {
            Ok(TaskPhase {
                id: row.get(0)?,
                project_id: row.get(1)?,
                title: row.get(2)?,
                target_date: row.get(3)?,
                phase_type: row.get(4)?,
                sort_order: row.get(5)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[projects] get_phases query_map failed: project_id={} error={}",
                project_id,
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 创建新阶段，sort_order 自动取末尾 +1。
#[tauri::command]
pub fn create_phase(
    state: State<AppState>,
    project_id: String,
    title: String,
    target_date: Option<String>,
    phase_type: Option<String>,
) -> Result<TaskPhase, String> {
    let start = std::time::Instant::now();
    log::info!(
        "[projects] create_phase: start project_id={} title={}",
        project_id,
        title
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] create_phase lock failed: duration_ms={} project_id={} error={}",
            start.elapsed().as_millis(),
            project_id,
            e
        );
        e.to_string()
    })?;
    let id = new_id();
    let next_order: i32 = db
        .query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM task_phases WHERE project_id=?1",
            rusqlite::params![project_id],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let target_date = target_date.unwrap_or_default();
    let phase_type = phase_type.unwrap_or_else(|| "phase".to_string());
    db.execute(
        "INSERT INTO task_phases (id, project_id, title, target_date, phase_type, sort_order) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![id, project_id, title, target_date, phase_type, next_order],
    )
    .map_err(|e| {
        log::error!("[projects] create_phase db failed: duration_ms={} project_id={} title={} error={}", start.elapsed().as_millis(), project_id, title, e);
        e.to_string()
    })?;
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] create_phase: done duration_ms={} project_id={} title={}",
        start.elapsed().as_millis(),
        project_id,
        title
    );
    Ok(TaskPhase {
        id,
        project_id,
        title,
        target_date,
        phase_type,
        sort_order: next_order,
    })
}

/// 更新阶段的可变字段（title / target_date / phase_type）。
#[tauri::command]
pub fn update_phase(
    state: State<AppState>,
    id: String,
    title: String,
    target_date: Option<String>,
    phase_type: Option<String>,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[projects] update_phase: start id={} title={}", id, title);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] update_phase lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    let mut sets: Vec<String> = vec!["title = ?".to_string()];
    let mut refs: Vec<&dyn rusqlite::ToSql> = vec![&title];
    if let Some(td) = &target_date {
        sets.push("target_date = ?".to_string());
        refs.push(td);
    }
    if let Some(pt) = &phase_type {
        sets.push("phase_type = ?".to_string());
        refs.push(pt);
    }
    refs.push(&id);
    let sql = format!("UPDATE task_phases SET {} WHERE id = ?", sets.join(", "));
    db.execute(&sql, rusqlite::params_from_iter(refs))
        .map_err(|e| {
            log::error!(
                "[projects] update_phase db failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] update_phase: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 删除阶段。
#[tauri::command]
pub fn delete_phase(state: State<AppState>, id: String) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[projects] delete_phase: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] delete_phase lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute("DELETE FROM task_phases WHERE id=?1", rusqlite::params![id])
        .map_err(|e| {
            log::error!(
                "[projects] delete_phase db failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] delete_phase: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

// ═══════ TASK MAINS ═══════

/// 列出指定阶段下的所有主任务，按 sort_order 排序。
#[tauri::command]
pub fn get_task_mains(state: State<AppState>, phase_id: String) -> Result<Vec<TaskMain>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] get_task_mains lock failed: phase_id={} error={}",
            phase_id,
            e
        );
        e.to_string()
    })?;
    let mut stmt = db.prepare("SELECT id, phase_id, title, status, priority, sort_order FROM task_mains WHERE phase_id=?1 ORDER BY sort_order").map_err(|e| {
        log::error!("[projects] get_task_mains prepare failed: phase_id={} error={}", phase_id, e);
        e.to_string()
    })?;
    let rows = stmt
        .query_map(rusqlite::params![phase_id], |row| {
            Ok(TaskMain {
                id: row.get(0)?,
                phase_id: row.get(1)?,
                title: row.get(2)?,
                status: row.get(3)?,
                priority: row.get(4)?,
                sort_order: row.get(5)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[projects] get_task_mains query_map failed: phase_id={} error={}",
                phase_id,
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 创建主任务，status 默认 pending，sort_order 自动取末尾 +1。
#[tauri::command]
pub fn create_task_main(
    state: State<AppState>,
    phase_id: String,
    title: String,
    priority: Option<String>,
) -> Result<TaskMain, String> {
    let start = std::time::Instant::now();
    log::info!(
        "[projects] create_task_main: start phase_id={} title={}",
        phase_id,
        title
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] create_task_main lock failed: duration_ms={} phase_id={} error={}",
            start.elapsed().as_millis(),
            phase_id,
            e
        );
        e.to_string()
    })?;
    let id = new_id();
    let next_order: i32 = db
        .query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM task_mains WHERE phase_id=?1",
            rusqlite::params![phase_id],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let priority = priority.unwrap_or_else(|| "normal".to_string());
    db.execute("INSERT INTO task_mains (id, phase_id, title, status, priority, sort_order) VALUES (?1, ?2, ?3, 'pending', ?4, ?5)", rusqlite::params![id, phase_id, title, priority, next_order]).map_err(|e| {
        log::error!("[projects] create_task_main db failed: duration_ms={} phase_id={} title={} error={}", start.elapsed().as_millis(), phase_id, title, e);
        e.to_string()
    })?;
    // 主任务新增会改变任务结构，需触发风险扫描重扫
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] create_task_main: done duration_ms={} phase_id={} title={}",
        start.elapsed().as_millis(),
        phase_id,
        title
    );
    Ok(TaskMain {
        id,
        phase_id,
        title,
        status: "pending".into(),
        priority,
        sort_order: next_order,
    })
}

/// 更新主任务的 title / status / priority（status 白名单校验）。
#[tauri::command]
pub fn update_task_main(
    state: State<AppState>,
    id: String,
    title: String,
    status: String,
    priority: Option<String>,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    // 白名单校验 status，防止写入任意字符串
    let allowed = ["pending", "in_progress", "completed"];
    if !allowed.contains(&status.as_str()) {
        log::error!(
            "[projects] update_task_main invalid status: duration_ms={} id={} status={}",
            start.elapsed().as_millis(),
            id,
            status
        );
        return Err(format!(
            "Invalid status '{}': must be one of {:?}",
            status, allowed
        ));
    }
    log::info!(
        "[projects] update_task_main: start id={} status={}",
        id,
        status
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] update_task_main lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    let mut sets: Vec<String> = vec!["title = ?".to_string(), "status = ?".to_string()];
    let mut refs: Vec<&dyn rusqlite::ToSql> = vec![&title, &status];
    if let Some(p) = &priority {
        sets.push("priority = ?".to_string());
        refs.push(p);
    }
    refs.push(&id);
    let sql = format!("UPDATE task_mains SET {} WHERE id = ?", sets.join(", "));
    db.execute(&sql, rusqlite::params_from_iter(refs))
        .map_err(|e| {
            log::error!(
                "[projects] update_task_main db failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    // 主任务 status/priority 等字段变更影响风险判定，需触发重扫
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] update_task_main: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 删除主任务（级联影响子任务与关系）。
#[tauri::command]
pub fn delete_task_main(state: State<AppState>, id: String) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[projects] delete_task_main: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] delete_task_main lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute("DELETE FROM task_mains WHERE id=?1", rusqlite::params![id])
        .map_err(|e| {
            log::error!(
                "[projects] delete_task_main db failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    // 主任务删除会级联影响子任务与关系，需触发风险扫描重扫
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] delete_task_main: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

// ═══════ TASK SUBS ═══════

/// 列出指定主任务下的所有子任务，按 sort_order 排序。
#[tauri::command]
pub fn get_task_subs(state: State<AppState>, main_id: String) -> Result<Vec<TaskSub>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] get_task_subs lock failed: main_id={} error={}",
            main_id,
            e
        );
        e.to_string()
    })?;
    let mut stmt = db.prepare("SELECT id, main_id, title, assignee, start_date, due_date, completed, status, priority, tags, sort_order FROM task_subs WHERE main_id=?1 ORDER BY sort_order").map_err(|e| {
        log::error!("[projects] get_task_subs prepare failed: main_id={} error={}", main_id, e);
        e.to_string()
    })?;
    let rows = stmt
        .query_map(rusqlite::params![main_id], |row| {
            Ok(TaskSub {
                id: row.get(0)?,
                main_id: row.get(1)?,
                title: row.get(2)?,
                assignee: row.get(3)?,
                start_date: row.get(4)?,
                due_date: row.get(5)?,
                completed: row.get::<_, i32>(6)? != 0,
                status: row.get(7)?,
                priority: row.get(8)?,
                tags: row.get(9)?,
                sort_order: row.get(10)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[projects] get_task_subs query_map failed: main_id={} error={}",
                main_id,
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 创建子任务，sort_order 自动取末尾 +1。
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn create_task_sub(
    state: State<AppState>,
    main_id: String,
    title: String,
    assignee: String,
    start_date: String,
    due_date: String,
    priority: Option<String>,
    status: Option<String>,
    tags: Option<String>,
) -> Result<TaskSub, String> {
    let start = std::time::Instant::now();
    log::info!(
        "[projects] create_task_sub: start main_id={} title={}",
        main_id,
        title
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] create_task_sub lock failed: duration_ms={} main_id={} error={}",
            start.elapsed().as_millis(),
            main_id,
            e
        );
        e.to_string()
    })?;
    let id = new_id();
    let next_order: i32 = db
        .query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM task_subs WHERE main_id=?1",
            rusqlite::params![main_id],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let priority = priority.unwrap_or_else(|| "normal".to_string());
    let status = status.unwrap_or_else(|| "todo".to_string());
    let tags = tags.unwrap_or_else(|| "[]".to_string());
    db.execute("INSERT INTO task_subs (id, main_id, title, assignee, start_date, due_date, completed, status, priority, tags, sort_order) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, ?9, ?10)", rusqlite::params![id, main_id, title, assignee, start_date, due_date, status, priority, tags, next_order]).map_err(|e| {
        log::error!("[projects] create_task_sub db failed: main_id={} title={} error={}", main_id, title, e);
        e.to_string()
    })?;
    // 增量更新知识库索引：通过 main->phase 链解析 project_id
    let project_id: Option<String> = db.query_row(
        "SELECT tp.project_id FROM task_mains tm JOIN task_phases tp ON tm.phase_id = tp.id WHERE tm.id=?1",
        rusqlite::params![main_id],
        |r| r.get(0),
    ).ok();
    upsert_kb_entry(&db, "task", &id, &title, &title, project_id.as_deref());
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] create_task_sub: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(TaskSub {
        id,
        main_id,
        title,
        assignee,
        start_date,
        due_date,
        completed: false,
        status,
        priority,
        tags,
        sort_order: next_order,
    })
}

/// 切换子任务状态：todo → in_progress → done → todo。
#[tauri::command]
pub fn toggle_task_sub(state: State<AppState>, id: String) -> Result<bool, String> {
    let start = std::time::Instant::now();
    log::info!("[projects] toggle_task_sub: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] toggle_task_sub lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    let current: String = db
        .query_row(
            "SELECT status FROM task_subs WHERE id=?1",
            rusqlite::params![id],
            |row| row.get(0),
        )
        .map_err(|e| {
            log::error!(
                "[projects] toggle_task_sub query status failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    // 状态机推进：todo -> in_progress -> done -> (回到) todo
    let (new_status, new_completed) = match current.as_str() {
        "done" => ("todo".to_string(), 0),
        "in_progress" => ("done".to_string(), 1),
        _ => ("in_progress".to_string(), 0),
    };
    db.execute(
        "UPDATE task_subs SET status=?1, completed=?2 WHERE id=?3",
        rusqlite::params![new_status, new_completed, id],
    )
    .map_err(|e| {
        log::error!(
            "[projects] toggle_task_sub db failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    // 记录状态变更时间线（P1-4）
    log_activity(&db, &id, "status", &current, &new_status)?;
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] toggle_task_sub: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(new_completed != 0)
}

/// 更新子任务全部可变字段，并自动记录字段变更时间线。
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn update_task_sub(
    state: State<AppState>,
    id: String,
    title: String,
    assignee: String,
    start_date: String,
    due_date: String,
    priority: Option<String>,
    status: Option<String>,
    tags: Option<String>,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!(
        "[projects] update_task_sub: start id={} status={:?}",
        id,
        status
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] update_task_sub lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    // 读取当前值，用于变更时间线（P1-4）
    let cur: (String, String, String, String, String, String, String) = db
        .query_row(
            "SELECT title, assignee, start_date, due_date, status, priority, tags FROM task_subs WHERE id=?1",
            rusqlite::params![&id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?)),
        )
        .map_err(|e| {
            log::error!("[projects] update_task_sub query current failed: duration_ms={} id={} error={}", start.elapsed().as_millis(), id, e);
            e.to_string()
        })?;

    let mut sets: Vec<String> = vec![
        "title = ?".to_string(),
        "assignee = ?".to_string(),
        "start_date = ?".to_string(),
        "due_date = ?".to_string(),
    ];
    let mut refs: Vec<&dyn rusqlite::ToSql> = vec![&title, &assignee, &start_date, &due_date];
    if let Some(p) = &priority {
        sets.push("priority = ?".to_string());
        refs.push(p);
    }
    if let Some(s) = &status {
        sets.push("status = ?".to_string());
        refs.push(s);
    }
    if let Some(t) = &tags {
        sets.push("tags = ?".to_string());
        refs.push(t);
    }
    refs.push(&id);
    let sql = format!("UPDATE task_subs SET {} WHERE id = ?", sets.join(", "));
    db.execute(&sql, rusqlite::params_from_iter(refs))
        .map_err(|e| {
            log::error!(
                "[projects] update_task_sub db failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;

    // 自动记录变更时间线（仅真实变化才写）
    let new_status = status.clone().unwrap_or_else(|| cur.4.clone());
    let new_priority = priority.clone().unwrap_or_else(|| cur.5.clone());
    let new_tags = tags.clone().unwrap_or_else(|| cur.6.clone());
    log_activity(&db, &id, "title", &cur.0, &title)?;
    log_activity(&db, &id, "assignee", &cur.1, &assignee)?;
    log_activity(&db, &id, "start_date", &cur.2, &start_date)?;
    log_activity(&db, &id, "due_date", &cur.3, &due_date)?;
    log_activity(&db, &id, "status", &cur.4, &new_status)?;
    log_activity(&db, &id, "priority", &cur.5, &new_priority)?;
    log_activity(&db, &id, "tags", &cur.6, &new_tags)?;

    // 增量更新知识库索引：重新解析 project_id 并 upsert
    let project_id: Option<String> = db.query_row(
        "SELECT tp.project_id FROM task_subs ts JOIN task_mains tm ON ts.main_id = tm.id JOIN task_phases tp ON tm.phase_id = tp.id WHERE ts.id=?1",
        rusqlite::params![&id],
        |r| r.get(0),
    ).ok();
    upsert_kb_entry(&db, "task", &id, &title, &title, project_id.as_deref());

    state.mark_sentinel_dirty();
    log::info!(
        "[projects] update_task_sub: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 删除子任务。
#[tauri::command]
pub fn delete_task_sub(state: State<AppState>, id: String) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[projects] delete_task_sub: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] delete_task_sub lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute("DELETE FROM task_subs WHERE id=?1", rusqlite::params![id])
        .map_err(|e| {
            log::error!(
                "[projects] delete_task_sub db failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    // 从知识库索引中删除任务
    delete_kb_entry(&db, "task", &id);
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] delete_task_sub: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 批量切换指定主任务下所有子任务的完成状态。
#[tauri::command]
pub fn bulk_toggle_task_subs(
    state: State<AppState>,
    main_id: String,
    completed: bool,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!(
        "[projects] bulk_toggle_task_subs: start main_id={} completed={}",
        main_id,
        completed
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] bulk_toggle_task_subs lock failed: duration_ms={} main_id={} error={}",
            start.elapsed().as_millis(),
            main_id,
            e
        );
        e.to_string()
    })?;
    let val = if completed { 1 } else { 0 };
    let status = if completed { "done" } else { "todo" };
    db.execute(
        "UPDATE task_subs SET completed=?1, status=?2 WHERE main_id=?3",
        rusqlite::params![val, status, main_id],
    )
    .map_err(|e| {
        log::error!(
            "[projects] bulk_toggle_task_subs db failed: duration_ms={} main_id={} error={}",
            start.elapsed().as_millis(),
            main_id,
            e
        );
        e.to_string()
    })?;
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] bulk_toggle_task_subs: done duration_ms={} main_id={}",
        start.elapsed().as_millis(),
        main_id
    );
    Ok(())
}

/// 移动子任务上下（交换 sort_order）。
#[tauri::command]
pub fn move_task_sub(state: State<AppState>, id: String, direction: String) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!(
        "[projects] move_task_sub: start id={} direction={}",
        id,
        direction
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] move_task_sub lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    let current: (String, i32) = db
        .query_row(
            "SELECT main_id, sort_order FROM task_subs WHERE id=?1",
            rusqlite::params![id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|e| {
            log::error!(
                "[projects] move_task_sub query current failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    let (main_id, current_order) = current;

    let target_order = if direction == "up" {
        current_order - 1
    } else {
        current_order + 1
    };

    let neighbor_id: Option<String> = db
        .query_row(
            "SELECT id FROM task_subs WHERE main_id=?1 AND sort_order=?2",
            rusqlite::params![main_id, target_order],
            |row| row.get(0),
        )
        .ok();

    if let Some(neighbor) = neighbor_id {
        db.execute(
            "UPDATE task_subs SET sort_order=?1 WHERE id=?2",
            rusqlite::params![target_order, id],
        )
        .map_err(|e| {
            log::error!(
                "[projects] move_task_sub update self failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
        db.execute(
            "UPDATE task_subs SET sort_order=?1 WHERE id=?2",
            rusqlite::params![current_order, neighbor],
        )
        .map_err(|e| {
            log::error!(
                "[projects] move_task_sub update neighbor failed: duration_ms={} id={} neighbor={} error={}",
                start.elapsed().as_millis(),
                id,
                neighbor,
                e
            );
            e.to_string()
        })?;
    }
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] move_task_sub: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 从子任务完成比例重算并持久化项目进度。
#[tauri::command]
pub fn get_project_progress(state: State<AppState>, project_id: String) -> Result<f64, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] get_project_progress lock failed: project_id={} error={}",
            project_id,
            e
        );
        e.to_string()
    })?;
    let (done, total): (i32, i32) = db.query_row("SELECT COALESCE(SUM(CASE WHEN ts.status='done' THEN 1 ELSE 0 END), 0), COUNT(ts.id) FROM task_subs ts JOIN task_mains tm ON ts.main_id = tm.id JOIN task_phases tp ON tm.phase_id = tp.id WHERE tp.project_id=?1", rusqlite::params![project_id], |row| Ok((row.get(0)?, row.get(1)?))).map_err(|e| {
        log::error!("[projects] get_project_progress query failed: project_id={} error={}", project_id, e);
        e.to_string()
    })?;
    if total == 0 {
        return Ok(0.0);
    }
    let pct = (done as f64 / total as f64) * 100.0;
    db.execute(
        "UPDATE projects SET progress=?1 WHERE id=?2",
        rusqlite::params![pct, project_id],
    )
    .map_err(|e| {
        log::error!(
            "[projects] get_project_progress update failed: project_id={} error={}",
            project_id,
            e
        );
        e.to_string()
    })?;
    Ok(pct)
}

// ═══════ KANBAN ═══════

/// 列出指定项目的看板卡片，按 sort_order 排序。
#[tauri::command]
pub fn get_kanban_cards(
    state: State<AppState>,
    project_id: String,
) -> Result<Vec<KanbanCard>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] get_kanban_cards lock failed: project_id={} error={}",
            project_id,
            e
        );
        e.to_string()
    })?;
    let mut stmt = db.prepare(
        "SELECT k.id, k.project_id, k.column_type, k.title, k.tags, k.source_task_id, k.sort_order, COALESCE(s.priority, 'normal') \
         FROM kanban_cards k LEFT JOIN task_subs s ON k.source_task_id = s.id \
         WHERE k.project_id=?1 ORDER BY k.sort_order"
    ).map_err(|e| {
        log::error!("[projects] get_kanban_cards prepare failed: project_id={} error={}", project_id, e);
        e.to_string()
    })?;
    let rows = stmt
        .query_map(rusqlite::params![project_id], |row| {
            Ok(KanbanCard {
                id: row.get(0)?,
                project_id: row.get(1)?,
                column_type: row.get(2)?,
                title: row.get(3)?,
                tags: row.get(4)?,
                source_task_id: row.get(5)?,
                priority: row.get(7)?,
                sort_order: row.get(6)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[projects] get_kanban_cards query_map failed: project_id={} error={}",
                project_id,
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 创建看板卡片，sort_order 自动取末尾 +1。
#[tauri::command]
pub fn create_kanban_card(
    state: State<AppState>,
    project_id: String,
    column_type: String,
    title: String,
    tags: String,
    source_task_id: Option<String>,
) -> Result<KanbanCard, String> {
    let start = std::time::Instant::now();
    log::info!(
        "[projects] create_kanban_card: start project_id={} column_type={} title={}",
        project_id,
        column_type,
        title
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] create_kanban_card lock failed: duration_ms={} project_id={} error={}",
            start.elapsed().as_millis(),
            project_id,
            e
        );
        e.to_string()
    })?;
    let id = new_id();
    let next_order: i32 = db
        .query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM kanban_cards WHERE project_id=?1",
            rusqlite::params![project_id],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let source = source_task_id.unwrap_or_default();
    db.execute("INSERT INTO kanban_cards (id, project_id, column_type, title, tags, source_task_id, sort_order) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", rusqlite::params![id, project_id, column_type, title, tags, source, next_order]).map_err(|e| {
        log::error!("[projects] create_kanban_card db failed: duration_ms={} project_id={} title={} error={}", start.elapsed().as_millis(), project_id, title, e);
        e.to_string()
    })?;
    // 看板卡片可能关联 task_subs，新增会影响任务视图与风险扫描，需触发重扫
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] create_kanban_card: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(KanbanCard {
        id,
        project_id,
        column_type,
        title,
        tags,
        source_task_id: source,
        priority: "normal".to_string(),
        sort_order: next_order,
    })
}

/// 移动看板卡片到新列（联动更新关联子任务状态）。
#[tauri::command]
pub fn move_kanban_card(
    state: State<AppState>,
    id: String,
    new_column: String,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!(
        "[projects] move_kanban_card: start id={} new_column={}",
        id,
        new_column
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] move_kanban_card lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "UPDATE kanban_cards SET column_type=?1 WHERE id=?2",
        rusqlite::params![new_column, id],
    )
    .map_err(|e| {
        log::error!(
            "[projects] move_kanban_card update column failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    // 联动：若卡片关联真实 task_subs，则同步其 status
    let source: String = db
        .query_row(
            "SELECT source_task_id FROM kanban_cards WHERE id=?1",
            rusqlite::params![id],
            |row| row.get(0),
        )
        .unwrap_or_default();
    if !source.is_empty() {
        let (new_status, new_completed) = match new_column.as_str() {
            "in_progress" => ("in_progress", 0),
            "done" => ("done", 1),
            _ => ("todo", 0),
        };
        db.execute(
            "UPDATE task_subs SET status=?1, completed=?2 WHERE id=?3",
            rusqlite::params![new_status, new_completed, source],
        )
        .map_err(|e| {
            log::error!(
                "[projects] move_kanban_card sync task_sub failed: duration_ms={} id={} source={} error={}",
                start.elapsed().as_millis(),
                id,
                source,
                e
            );
            e.to_string()
        })?;
    }
    // 联动修改了 task_subs.status，状态变化直接影响风险判定，必须置脏触发重扫
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] move_kanban_card: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 删除看板卡片。
#[tauri::command]
pub fn delete_kanban_card(state: State<AppState>, id: String) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[projects] delete_kanban_card: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] delete_kanban_card lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "DELETE FROM kanban_cards WHERE id=?1",
        rusqlite::params![id],
    )
    .map_err(|e| {
        log::error!(
            "[projects] delete_kanban_card db failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    // 看板卡片删除影响任务视图与关联关系，需触发风险扫描重扫
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] delete_kanban_card: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

// ═══════ TASK RELATIONS (v1.2) ═══════

/// 从 `start` 出发，沿 blocks 关系（A blocks B ⇒ from_id=A, to_id=B）反向遍历其所有前置依赖。
/// 若能到达 `target`，说明新增 `target blocks start` 将成环，返回 true。
fn relation_would_cycle(
    conn: &rusqlite::Connection,
    start: &str,
    target: &str,
) -> Result<bool, rusqlite::Error> {
    use std::collections::HashSet;
    let mut visited: HashSet<String> = HashSet::new();
    let mut stack: Vec<String> = vec![start.to_string()];
    while let Some(node) = stack.pop() {
        if node == target {
            return Ok(true);
        }
        if !visited.insert(node.clone()) {
            continue;
        }
        let mut stmt = conn.prepare(
            "SELECT from_id FROM task_relations WHERE to_id=?1 AND relation_type='blocks'",
        )?;
        let rows = stmt.query_map(rusqlite::params![node], |r| r.get::<_, String>(0))?;
        for r in rows.flatten() {
            stack.push(r);
        }
    }
    Ok(false)
}

/// 创建任务关系（blocks / blocked_by / relates_to），含成环检测与去重。
#[tauri::command]
pub fn create_task_relation(
    state: State<AppState>,
    from_id: String,
    to_id: String,
    relation_type: String,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    if from_id == to_id {
        log::error!(
            "[projects] create_task_relation self relation: duration_ms={} from_id={}",
            start.elapsed().as_millis(),
            from_id
        );
        return Err("SELF_RELATION".into());
    }
    match relation_type.as_str() {
        "blocks" | "blocked_by" | "relates_to" => {}
        _ => {
            log::error!(
                "[projects] create_task_relation invalid type: duration_ms={} relation_type={}",
                start.elapsed().as_millis(),
                relation_type
            );
            return Err("INVALID_RELATION_TYPE".into());
        }
    }
    log::info!(
        "[projects] create_task_relation: start from_id={} to_id={} relation_type={}",
        from_id,
        to_id,
        relation_type
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] create_task_relation lock failed: duration_ms={} from_id={} to_id={} error={}",
            start.elapsed().as_millis(),
            from_id,
            to_id,
            e
        );
        e.to_string()
    })?;
    // 仅 blocks 关系需要成环检测（沿前置依赖链）
    if relation_type == "blocks"
        && relation_would_cycle(&db, &from_id, &to_id).map_err(|e| {
            log::error!(
                "[projects] create_task_relation cycle check failed: duration_ms={} from_id={} to_id={} error={}",
                start.elapsed().as_millis(),
                from_id,
                to_id,
                e
            );
            e.to_string()
        })?
    {
        log::error!(
            "[projects] create_task_relation cycle detected: from_id={} to_id={}",
            from_id,
            to_id
        );
        return Err("CYCLE_DETECTED".into());
    }
    // 去重
    let dup: i32 = db
        .query_row(
            "SELECT COUNT(*) FROM task_relations WHERE from_id=?1 AND to_id=?2 AND relation_type=?3",
            rusqlite::params![from_id, to_id, relation_type],
            |row| row.get(0),
        )
        .map_err(|e| {
            log::error!("[projects] create_task_relation dup check failed: duration_ms={} from_id={} to_id={} error={}", start.elapsed().as_millis(), from_id, to_id, e);
            e.to_string()
        })?;
    if dup > 0 {
        return Ok(());
    }
    let id = new_id();
    db.execute(
        "INSERT INTO task_relations (id, from_id, to_id, relation_type) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![id, from_id, to_id, relation_type],
    )
    .map_err(|e| {
        log::error!(
            "[projects] create_task_relation db failed: duration_ms={} from_id={} to_id={} error={}",
            start.elapsed().as_millis(),
            from_id,
            to_id,
            e
        );
        e.to_string()
    })?;
    // 任务关系（blocks/blocked_by）影响依赖链与风险判定，需触发重扫
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] create_task_relation: done duration_ms={} from_id={} to_id={}",
        start.elapsed().as_millis(),
        from_id,
        to_id
    );
    Ok(())
}

/// 列出与指定任务相关的所有任务关系。
#[tauri::command]
pub fn get_task_relations(
    state: State<AppState>,
    task_id: String,
) -> Result<Vec<TaskRelation>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] get_task_relations lock failed: task_id={} error={}",
            task_id,
            e
        );
        e.to_string()
    })?;
    let mut stmt = db
        .prepare(
            "SELECT id, from_id, to_id, relation_type FROM task_relations WHERE from_id=?1 OR to_id=?1 ORDER BY id",
        )
        .map_err(|e| {
            log::error!("[projects] get_task_relations prepare failed: task_id={} error={}", task_id, e);
            e.to_string()
        })?;
    let rows = stmt
        .query_map(rusqlite::params![task_id], |row| {
            Ok(TaskRelation {
                id: row.get(0)?,
                from_id: row.get(1)?,
                to_id: row.get(2)?,
                relation_type: row.get(3)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[projects] get_task_relations query_map failed: task_id={} error={}",
                task_id,
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 删除任务关系。
#[tauri::command]
pub fn delete_task_relation(state: State<AppState>, id: String) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[projects] delete_task_relation: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] delete_task_relation lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "DELETE FROM task_relations WHERE id=?1",
        rusqlite::params![id],
    )
    .map_err(|e| {
        log::error!(
            "[projects] delete_task_relation db failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    // 关系删除改变依赖链结构，需触发风险扫描重扫
    state.mark_sentinel_dirty();
    log::info!(
        "[projects] delete_task_relation: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// Aggregated payload for the Gantt view — avoids multiple round-trips from the
/// frontend by returning the whole task tree (phases + subs) plus relations in one shot.
#[derive(Debug, Serialize, Clone)]
pub struct GanttData {
    pub phases: Vec<TaskPhase>,
    pub mains: Vec<TaskMain>,
    pub subs: Vec<TaskSub>,
    pub relations: Vec<TaskRelation>,
}

/// Gantt 视图聚合数据：一次返回 phases + mains + subs + relations，避免前端多次往返。
#[tauri::command]
pub fn get_gantt_data(state: State<AppState>, project_id: String) -> Result<GanttData, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] get_gantt_data lock failed: project_id={} error={}",
            project_id,
            e
        );
        e.to_string()
    })?;

    // 1) Phases of the project (carry target_date + phase_type for milestones)
    let mut p_stmt = db
        .prepare("SELECT id, project_id, title, target_date, phase_type, sort_order FROM task_phases WHERE project_id=?1 ORDER BY sort_order")
        .map_err(|e| {
            log::error!("[projects] get_gantt_data prepare phases failed: project_id={} error={}", project_id, e);
            e.to_string()
        })?;
    let phases: Vec<TaskPhase> = p_stmt
        .query_map(rusqlite::params![project_id], |row| {
            Ok(TaskPhase {
                id: row.get(0)?,
                project_id: row.get(1)?,
                title: row.get(2)?,
                target_date: row.get(3)?,
                phase_type: row.get(4)?,
                sort_order: row.get(5)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[projects] get_gantt_data query phases failed: project_id={} error={}",
                project_id,
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();

    // 2) 单条 JOIN 查询：一次取回 subs + mains + phase 信息，避免逐 phase/main N+1 往返
    //    SQL 已按 tp.sort_order, tm.sort_order, ts.sort_order 排序，逐行去重 main 即可保持顺序
    let mut join_stmt = db
        .prepare(
            "SELECT ts.id, ts.main_id, ts.title, ts.assignee, ts.start_date, ts.due_date, \
                    ts.completed, ts.status, ts.priority, ts.tags, ts.sort_order, \
                    tm.id, tm.phase_id, tm.title, tm.status, tm.priority, tm.sort_order, \
                    tp.id, tp.title, tp.sort_order \
             FROM task_subs ts \
             JOIN task_mains tm ON ts.main_id = tm.id \
             JOIN task_phases tp ON tm.phase_id = tp.id \
             WHERE tp.project_id = ?1 \
             ORDER BY tp.sort_order, tm.sort_order, ts.sort_order",
        )
        .map_err(|e| {
            log::error!(
                "[projects] get_gantt_data prepare join failed: project_id={} error={}",
                project_id,
                e
            );
            e.to_string()
        })?;

    let mut seen_mains: HashSet<String> = HashSet::new();
    let mut mains: Vec<TaskMain> = Vec::new();
    let mut subs: Vec<TaskSub> = Vec::new();

    let join_rows = join_stmt
        .query_map(rusqlite::params![project_id], |row| {
            Ok((
                TaskSub {
                    id: row.get(0)?,
                    main_id: row.get(1)?,
                    title: row.get(2)?,
                    assignee: row.get(3)?,
                    start_date: row.get(4)?,
                    due_date: row.get(5)?,
                    completed: row.get(6)?,
                    status: row.get(7)?,
                    priority: row.get(8)?,
                    tags: row.get(9)?,
                    sort_order: row.get(10)?,
                },
                TaskMain {
                    id: row.get(11)?,
                    phase_id: row.get(12)?,
                    title: row.get(13)?,
                    status: row.get(14)?,
                    priority: row.get(15)?,
                    sort_order: row.get(16)?,
                },
            ))
        })
        .map_err(|e| {
            log::error!(
                "[projects] get_gantt_data query join failed: project_id={} error={}",
                project_id,
                e
            );
            e.to_string()
        })?;

    for row in join_rows {
        let (sub, main) = row.map_err(|e| {
            log::error!(
                "[projects] get_gantt_data row mapping failed: project_id={} error={}",
                project_id,
                e
            );
            e.to_string()
        })?;
        // 仅当首次遇到该 main 时入列，保证 mains 顺序与 phase/main sort_order 一致
        if seen_mains.insert(main.id.clone()) {
            mains.push(main);
        }
        subs.push(sub);
    }

    // 3) Relations touching any sub of this project（用 CTE 子查询避免 IN 参数超过 SQLite 999 上限）
    let mut r_stmt = db
        .prepare(
            "WITH project_subs AS ( \
                SELECT ts.id FROM task_subs ts \
                JOIN task_mains tm ON ts.main_id = tm.id \
                JOIN task_phases tp ON tm.phase_id = tp.id \
                WHERE tp.project_id = ?1 \
             ) \
             SELECT id, from_id, to_id, relation_type FROM task_relations \
             WHERE from_id IN (SELECT id FROM project_subs) \
                OR to_id IN (SELECT id FROM project_subs)",
        )
        .map_err(|e| {
            log::error!(
                "[projects] get_gantt_data prepare relations failed: project_id={} error={}",
                project_id,
                e
            );
            e.to_string()
        })?;
    let relations: Vec<TaskRelation> = r_stmt
        .query_map(rusqlite::params![project_id], |row| {
            Ok(TaskRelation {
                id: row.get(0)?,
                from_id: row.get(1)?,
                to_id: row.get(2)?,
                relation_type: row.get(3)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[projects] get_gantt_data query relations failed: project_id={} error={}",
                project_id,
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();

    Ok(GanttData {
        phases,
        mains,
        subs,
        relations,
    })
}

#[derive(Debug, Serialize, Clone)]
pub struct SelectableSub {
    pub id: String,
    pub title: String,
    pub project_id: String,
    pub project_title: String,
    pub phase_title: String,
    pub main_title: String,
}

/// 返回可关联到番茄钟的子任务列表（含 project / phase / main 路径），可按项目过滤。
#[tauri::command]
pub fn get_selectable_task_subs(
    state: State<AppState>,
    project_id: Option<String>,
) -> Result<Vec<SelectableSub>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] get_selectable_task_subs lock failed: error={}",
            e
        );
        e.to_string()
    })?;
    let sql = "SELECT s.id, s.title, p.id, p.title, ph.title, m.title
               FROM task_subs s
               JOIN task_mains m ON m.id = s.main_id
               JOIN task_phases ph ON ph.id = m.phase_id
               JOIN projects p ON p.id = ph.project_id
               WHERE (?1 IS NULL OR p.id = ?1)
               ORDER BY p.title, ph.id, m.id, s.sort_order";
    let mut stmt = db.prepare(sql).map_err(|e| {
        log::error!(
            "[projects] get_selectable_task_subs prepare failed: error={}",
            e
        );
        e.to_string()
    })?;
    let rows = stmt
        .query_map(rusqlite::params![project_id], |row| {
            Ok(SelectableSub {
                id: row.get(0)?,
                title: row.get(1)?,
                project_id: row.get(2)?,
                project_title: row.get(3)?,
                phase_title: row.get(4)?,
                main_title: row.get(5)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[projects] get_selectable_task_subs query_map failed: error={}",
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

// ═══════ TASK ACTIVITY LOG (P1-4) ═══════

#[derive(Debug, Serialize, Clone)]
pub struct TaskActivity {
    pub id: String,
    pub task_id: String,
    pub field: String,
    pub old_value: String,
    pub new_value: String,
    pub changed_at: String,
}

/// 仅在字段发生真实变化时写入一条活动记录（old == new 时跳过）。
/// `task_id` 指向 task_subs.id（外键 ON DELETE CASCADE 自动清理孤儿记录）。
fn log_activity(
    db: &Connection,
    task_id: &str,
    field: &str,
    old_v: &str,
    new_v: &str,
) -> Result<(), String> {
    if old_v == new_v {
        return Ok(());
    }
    db.execute(
        "INSERT INTO task_activity_log (id, task_id, field, old_value, new_value) VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![new_id(), task_id, field, old_v, new_v],
    )
    .map_err(|e| {
        log::error!("[projects] log_activity db failed: task_id={} field={} error={}", task_id, field, e);
        e.to_string()
    })?;
    Ok(())
}

/// 查询单个子任务的变更时间线，按时间倒序返回。
#[tauri::command]
pub fn get_task_activity(
    state: State<AppState>,
    task_id: String,
) -> Result<Vec<TaskActivity>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] get_task_activity lock failed: task_id={} error={}",
            task_id,
            e
        );
        e.to_string()
    })?;
    let mut stmt = db
        .prepare("SELECT id, task_id, field, old_value, new_value, changed_at FROM task_activity_log WHERE task_id=?1 ORDER BY changed_at DESC, id DESC")
        .map_err(|e| {
            log::error!("[projects] get_task_activity prepare failed: task_id={} error={}", task_id, e);
            e.to_string()
        })?;
    let rows = stmt
        .query_map(rusqlite::params![task_id], |row| {
            Ok(TaskActivity {
                id: row.get(0)?,
                task_id: row.get(1)?,
                field: row.get(2)?,
                old_value: row.get(3)?,
                new_value: row.get(4)?,
                changed_at: row.get(5)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[projects] get_task_activity query_map failed: task_id={} error={}",
                task_id,
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 每日完成任务数趋势（P1-5）。
/// 复用 P1-4 的 `task_activity_log`：凡是 `field='status' AND new_value='done'` 的记录即一次真实完成事件，
/// 按项目范围（task_subs→task_mains→task_phases）过滤后按天聚合，避免新增快照表。
#[derive(Debug, Serialize, Clone)]
pub struct CompletionTrendPoint {
    pub date: String, // YYYY-MM-DD
    pub count: i64,
}

#[tauri::command]
pub fn get_completion_trend(
    state: State<AppState>,
    project_id: String,
    days: Option<i64>,
) -> Result<Vec<CompletionTrendPoint>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] get_completion_trend lock failed: project_id={} error={}",
            project_id,
            e
        );
        e.to_string()
    })?;
    let days = days.unwrap_or(30).max(1);
    let since = format!("-{} days", days);
    let mut stmt = db
        .prepare(
            "SELECT date(changed_at) AS d, COUNT(*) AS c \
             FROM task_activity_log \
             WHERE field='status' AND new_value='done' \
               AND task_id IN ( \
                 SELECT ts.id FROM task_subs ts \
                 JOIN task_mains tm ON ts.main_id = tm.id \
                 JOIN task_phases tp ON tm.phase_id = tp.id \
                 WHERE tp.project_id = ?1) \
               AND changed_at >= datetime('now', ?2) \
             GROUP BY d ORDER BY d ASC",
        )
        .map_err(|e| {
            log::error!(
                "[projects] get_completion_trend prepare failed: project_id={} error={}",
                project_id,
                e
            );
            e.to_string()
        })?;
    let rows = stmt
        .query_map(rusqlite::params![project_id, since], |row| {
            Ok(CompletionTrendPoint {
                date: row.get(0)?,
                count: row.get(1)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[projects] get_completion_trend query_map failed: project_id={} error={}",
                project_id,
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 跨项目「今日到期 + 逾期」未完成任务聚合（P2-1 桌面通知数据源）。
/// 零新表：直接 JOIN task_subs → task_mains → task_phases → projects，
/// 过滤掉已 done/cancelled 且 due_date 非空、且日期 <= 今天(localtime) 的任务。
#[derive(Debug, Serialize, Clone)]
pub struct DueTask {
    pub id: String,
    pub title: String,
    pub due_date: String,
    pub status: String,
    pub priority: String,
    pub project_name: String,
}

#[tauri::command]
pub fn get_due_tasks(state: State<AppState>) -> Result<Vec<DueTask>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[projects] get_due_tasks lock failed: error={}", e);
        e.to_string()
    })?;
    let mut stmt = db
        .prepare(
            "SELECT ts.id, ts.title, ts.due_date, ts.status, ts.priority, p.title \
             FROM task_subs ts \
             JOIN task_mains tm ON ts.main_id = tm.id \
             JOIN task_phases tph ON tm.phase_id = tph.id \
             JOIN projects p ON tph.project_id = p.id \
             WHERE ts.status NOT IN ('done','cancelled') \
               AND ts.due_date IS NOT NULL AND ts.due_date != '' \
               AND date(substr(ts.due_date,1,10)) <= date('now','localtime') \
             ORDER BY ts.due_date ASC",
        )
        .map_err(|e| {
            log::error!("[projects] get_due_tasks prepare failed: error={}", e);
            e.to_string()
        })?;
    let rows = stmt
        .query_map([], |row| {
            Ok(DueTask {
                id: row.get(0)?,
                title: row.get(1)?,
                due_date: row.get(2)?,
                status: row.get(3)?,
                priority: row.get(4)?,
                project_name: row.get(5)?,
            })
        })
        .map_err(|e| {
            log::error!("[projects] get_due_tasks query_map failed: error={}", e);
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

// ═══════ TIME VIEWS — U6 N+1 查询修复 ═══════

/// 时间视图用的子任务（含项目标题）。
/// 替代前端四层嵌套 Promise.all（projects → phases → mains → subs）造成的 N+1 查询。
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DueSub {
    pub id: String,
    pub main_id: String,
    pub title: String,
    pub assignee: Option<String>,
    pub start_date: Option<String>,
    pub due_date: Option<String>,
    pub completed: bool,
    pub status: String,
    pub priority: Option<String>,
    pub tags: Option<String>,
    pub sort_order: Option<i32>,
    pub project_title: String,
}

/// 今日到期或逾期的子任务（含 project_title），用于时间视图。
/// 单次 JOIN 查询替代前端 N+1 链式调用，按 view 区分今日 / 逾期。
#[tauri::command]
pub fn get_due_subs(state: State<AppState>, view: String) -> Result<Vec<DueSub>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[projects] get_due_subs lock failed: view={} error={}",
            view,
            e
        );
        e.to_string()
    })?;
    let query = if view == "today" {
        "SELECT ts.id, ts.main_id, ts.title, ts.assignee, ts.start_date, ts.due_date, \
                ts.completed, ts.status, ts.priority, ts.tags, ts.sort_order, \
                p.title AS project_title \
         FROM task_subs ts \
         JOIN task_mains tm ON ts.main_id = tm.id \
         JOIN task_phases tp ON tm.phase_id = tp.id \
         JOIN projects p ON tp.project_id = p.id \
         WHERE ts.due_date IS NOT NULL \
           AND date(ts.due_date) = date('now','localtime') \
         ORDER BY ts.due_date"
    } else {
        "SELECT ts.id, ts.main_id, ts.title, ts.assignee, ts.start_date, ts.due_date, \
                ts.completed, ts.status, ts.priority, ts.tags, ts.sort_order, \
                p.title AS project_title \
         FROM task_subs ts \
         JOIN task_mains tm ON ts.main_id = tm.id \
         JOIN task_phases tp ON tm.phase_id = tp.id \
         JOIN projects p ON tp.project_id = p.id \
         WHERE ts.due_date IS NOT NULL \
           AND date(ts.due_date) < date('now','localtime') \
           AND ts.status != 'done' \
         ORDER BY ts.due_date"
    };
    let mut stmt = db.prepare(query).map_err(|e| {
        log::error!(
            "[projects] get_due_subs prepare failed: view={} error={}",
            view,
            e
        );
        e.to_string()
    })?;
    let rows = stmt
        .query_map([], |r| {
            Ok(DueSub {
                id: r.get(0)?,
                main_id: r.get(1)?,
                title: r.get(2)?,
                assignee: r.get::<_, Option<String>>(3)?,
                start_date: r.get::<_, Option<String>>(4)?,
                due_date: r.get::<_, Option<String>>(5)?,
                completed: r.get(6)?,
                status: r.get(7)?,
                priority: r.get::<_, Option<String>>(8)?,
                tags: r.get::<_, Option<String>>(9)?,
                sort_order: r.get(10)?,
                project_title: r.get(11)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[projects] get_due_subs query_map failed: view={} error={}",
                view,
                e
            );
            e.to_string()
        })?;
    let mut subs = Vec::new();
    for row in rows {
        subs.push(row.map_err(|e| {
            log::error!(
                "[projects] get_due_subs row mapping failed: view={} error={}",
                view,
                e
            );
            e.to_string()
        })?);
    }
    Ok(subs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 验证 DueSub 序列化为 camelCase（前端契约对齐）
    #[test]
    fn test_due_sub_serialization_camel_case() {
        let sub = DueSub {
            id: "sub-1".to_string(),
            main_id: "main-1".to_string(),
            title: "测试任务".to_string(),
            assignee: Some("张三".to_string()),
            start_date: Some("2026-07-12".to_string()),
            due_date: Some("2026-07-13".to_string()),
            completed: false,
            status: "in_progress".to_string(),
            priority: Some("high".to_string()),
            tags: Some("test,bug".to_string()),
            sort_order: Some(0),
            project_title: "测试项目".to_string(),
        };
        let json = serde_json::to_string(&sub).unwrap();
        assert!(json.contains("\"mainId\""));
        assert!(json.contains("\"projectTitle\""));
        assert!(json.contains("\"dueDate\""));
    }
}
