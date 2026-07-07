// Project / Task / Kanban Tauri commands.
//
// Covers: projects, task phases, task mains, task subs, kanban cards,
// and the derived `get_project_progress` query.

use super::{new_id, now_str, KanbanCard, Project, TaskMain, TaskPhase, TaskRelation, TaskSub};
use crate::db::AppState;
use rusqlite::Connection;
use serde::Serialize;
use tauri::State;

// ═══════ PROJECTS ═══════

/// List all projects, newest first.
#[tauri::command]
pub fn get_projects(state: State<AppState>) -> Result<Vec<Project>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare("SELECT id, title, description, owner, due_date, progress FROM projects ORDER BY created_at DESC")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Project {
                id: row.get(0)?,
                title: row.get(1)?,
                description: row.get(2)?,
                owner: row.get(3)?,
                due_date: row.get(4)?,
                progress: row.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// Create a new project with the given fields. Progress starts at 0.0.
#[tauri::command]
pub fn create_project(
    state: State<AppState>,
    title: String,
    description: String,
    owner: String,
    due_date: String,
) -> Result<Project, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let id = new_id();
    db.execute("INSERT INTO projects (id, title, description, owner, due_date, progress, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, 0.0, ?6, ?6)", rusqlite::params![id, title, description, owner, due_date, now_str()]).map_err(|e| e.to_string())?;
    state.mark_sentinel_dirty();
    Ok(Project {
        id,
        title,
        description,
        owner,
        due_date,
        progress: 0.0,
    })
}

/// Update an existing project's mutable fields and bump `updated_at`.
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
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute("UPDATE projects SET title=?1, description=?2, owner=?3, due_date=?4, progress=?5, updated_at=?6 WHERE id=?7", rusqlite::params![title, description, owner, due_date, progress, now_str(), id]).map_err(|e| e.to_string())?;
    state.mark_sentinel_dirty();
    Ok(())
}

/// Delete a project by id. Cascades to phases/mains/subs via FK.
#[tauri::command]
pub fn delete_project(state: State<AppState>, id: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute("DELETE FROM projects WHERE id=?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    state.mark_sentinel_dirty();
    Ok(())
}

// ═══════ TASK PHASES ═══════

#[tauri::command]
pub fn get_phases(state: State<AppState>, project_id: String) -> Result<Vec<TaskPhase>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db.prepare("SELECT id, project_id, title, target_date, phase_type, sort_order FROM task_phases WHERE project_id=?1 ORDER BY sort_order").map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

#[tauri::command]
pub fn create_phase(
    state: State<AppState>,
    project_id: String,
    title: String,
    target_date: Option<String>,
    phase_type: Option<String>,
) -> Result<TaskPhase, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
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
    .map_err(|e| e.to_string())?;
    state.mark_sentinel_dirty();
    Ok(TaskPhase {
        id,
        project_id,
        title,
        target_date,
        phase_type,
        sort_order: next_order,
    })
}

#[tauri::command]
pub fn update_phase(
    state: State<AppState>,
    id: String,
    title: String,
    target_date: Option<String>,
    phase_type: Option<String>,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?;
    state.mark_sentinel_dirty();
    Ok(())
}

#[tauri::command]
pub fn delete_phase(state: State<AppState>, id: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute("DELETE FROM task_phases WHERE id=?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    state.mark_sentinel_dirty();
    Ok(())
}

// ═══════ TASK MAINS ═══════

#[tauri::command]
pub fn get_task_mains(state: State<AppState>, phase_id: String) -> Result<Vec<TaskMain>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db.prepare("SELECT id, phase_id, title, status, priority, sort_order FROM task_mains WHERE phase_id=?1 ORDER BY sort_order").map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

#[tauri::command]
pub fn create_task_main(
    state: State<AppState>,
    phase_id: String,
    title: String,
    priority: Option<String>,
) -> Result<TaskMain, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let id = new_id();
    let next_order: i32 = db
        .query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM task_mains WHERE phase_id=?1",
            rusqlite::params![phase_id],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let priority = priority.unwrap_or_else(|| "normal".to_string());
    db.execute("INSERT INTO task_mains (id, phase_id, title, status, priority, sort_order) VALUES (?1, ?2, ?3, 'pending', ?4, ?5)", rusqlite::params![id, phase_id, title, priority, next_order]).map_err(|e| e.to_string())?;
    Ok(TaskMain {
        id,
        phase_id,
        title,
        status: "pending".into(),
        priority,
        sort_order: next_order,
    })
}

#[tauri::command]
pub fn update_task_main(
    state: State<AppState>,
    id: String,
    title: String,
    status: String,
    priority: Option<String>,
) -> Result<(), String> {
    // 白名单校验 status，防止写入任意字符串
    let allowed = ["pending", "in_progress", "completed"];
    if !allowed.contains(&status.as_str()) {
        return Err(format!(
            "Invalid status '{}': must be one of {:?}",
            status, allowed
        ));
    }
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut sets: Vec<String> = vec!["title = ?".to_string(), "status = ?".to_string()];
    let mut refs: Vec<&dyn rusqlite::ToSql> = vec![&title, &status];
    if let Some(p) = &priority {
        sets.push("priority = ?".to_string());
        refs.push(p);
    }
    refs.push(&id);
    let sql = format!("UPDATE task_mains SET {} WHERE id = ?", sets.join(", "));
    db.execute(&sql, rusqlite::params_from_iter(refs))
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn delete_task_main(state: State<AppState>, id: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute("DELETE FROM task_mains WHERE id=?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

// ═══════ TASK SUBS ═══════

#[tauri::command]
pub fn get_task_subs(state: State<AppState>, main_id: String) -> Result<Vec<TaskSub>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db.prepare("SELECT id, main_id, title, assignee, start_date, due_date, completed, status, priority, tags, sort_order FROM task_subs WHERE main_id=?1 ORDER BY sort_order").map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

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
    let db = state.db.lock().map_err(|e| e.to_string())?;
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
    db.execute("INSERT INTO task_subs (id, main_id, title, assignee, start_date, due_date, completed, status, priority, tags, sort_order) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, ?9, ?10)", rusqlite::params![id, main_id, title, assignee, start_date, due_date, status, priority, tags, next_order]).map_err(|e| e.to_string())?;
    state.mark_sentinel_dirty();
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

#[tauri::command]
pub fn toggle_task_sub(state: State<AppState>, id: String) -> Result<bool, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let current: String = db
        .query_row(
            "SELECT status FROM task_subs WHERE id=?1",
            rusqlite::params![id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    // 状态机推进：todo → in_progress → done → (回到) todo
    let (new_status, new_completed) = match current.as_str() {
        "done" => ("todo".to_string(), 0),
        "in_progress" => ("done".to_string(), 1),
        _ => ("in_progress".to_string(), 0),
    };
    db.execute(
        "UPDATE task_subs SET status=?1, completed=?2 WHERE id=?3",
        rusqlite::params![new_status, new_completed, id],
    )
    .map_err(|e| e.to_string())?;
    // 记录状态变更时间线（P1-4）
    log_activity(&db, &id, "status", &current, &new_status)?;
    state.mark_sentinel_dirty();
    Ok(new_completed != 0)
}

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
    let db = state.db.lock().map_err(|e| e.to_string())?;
    // 读取当前值，用于变更时间线（P1-4）
    let cur: (String, String, String, String, String, String, String) = db
        .query_row(
            "SELECT title, assignee, start_date, due_date, status, priority, tags FROM task_subs WHERE id=?1",
            rusqlite::params![&id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?)),
        )
        .map_err(|e| e.to_string())?;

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
        .map_err(|e| e.to_string())?;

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

    state.mark_sentinel_dirty();
    Ok(())
}

#[tauri::command]
pub fn delete_task_sub(state: State<AppState>, id: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute("DELETE FROM task_subs WHERE id=?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    state.mark_sentinel_dirty();
    Ok(())
}

/// Bulk toggle all sub-tasks under a main task to completed or pending.
#[tauri::command]
pub fn bulk_toggle_task_subs(
    state: State<AppState>,
    main_id: String,
    completed: bool,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let val = if completed { 1 } else { 0 };
    let status = if completed { "done" } else { "todo" };
    db.execute(
        "UPDATE task_subs SET completed=?1, status=?2 WHERE main_id=?3",
        rusqlite::params![val, status, main_id],
    )
    .map_err(|e| e.to_string())?;
    state.mark_sentinel_dirty();
    Ok(())
}

/// Move a sub-task up or down within its main task by swapping sort_order.
#[tauri::command]
pub fn move_task_sub(
    state: State<AppState>,
    id: String,
    direction: String,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let current: (String, i32) = db
        .query_row(
            "SELECT main_id, sort_order FROM task_subs WHERE id=?1",
            rusqlite::params![id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?;
        db.execute(
            "UPDATE task_subs SET sort_order=?1 WHERE id=?2",
            rusqlite::params![current_order, neighbor],
        )
        .map_err(|e| e.to_string())?;
    }
    state.mark_sentinel_dirty();
    Ok(())
}

/// Recompute project progress from sub-task completion ratio and persist it.
#[tauri::command]
pub fn get_project_progress(state: State<AppState>, project_id: String) -> Result<f64, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let (done, total): (i32, i32) = db.query_row("SELECT COALESCE(SUM(CASE WHEN ts.status='done' THEN 1 ELSE 0 END), 0), COUNT(ts.id) FROM task_subs ts JOIN task_mains tm ON ts.main_id = tm.id JOIN task_phases tp ON tm.phase_id = tp.id WHERE tp.project_id=?1", rusqlite::params![project_id], |row| Ok((row.get(0)?, row.get(1)?))).map_err(|e| e.to_string())?;
    if total == 0 {
        return Ok(0.0);
    }
    let pct = (done as f64 / total as f64) * 100.0;
    db.execute(
        "UPDATE projects SET progress=?1, updated_at=?2 WHERE id=?3",
        rusqlite::params![pct, now_str(), project_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(pct)
}

// ═══════ KANBAN ═══════

#[tauri::command]
pub fn get_kanban_cards(
    state: State<AppState>,
    project_id: String,
) -> Result<Vec<KanbanCard>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db.prepare(
        "SELECT k.id, k.project_id, k.column_type, k.title, k.tags, k.source_task_id, k.sort_order, COALESCE(s.priority, 'normal') \
         FROM kanban_cards k LEFT JOIN task_subs s ON k.source_task_id = s.id \
         WHERE k.project_id=?1 ORDER BY k.sort_order"
    ).map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

#[tauri::command]
pub fn create_kanban_card(
    state: State<AppState>,
    project_id: String,
    column_type: String,
    title: String,
    tags: String,
    source_task_id: Option<String>,
) -> Result<KanbanCard, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let id = new_id();
    let next_order: i32 = db
        .query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM kanban_cards WHERE project_id=?1",
            rusqlite::params![project_id],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let source = source_task_id.unwrap_or_default();
    db.execute("INSERT INTO kanban_cards (id, project_id, column_type, title, tags, source_task_id, sort_order) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", rusqlite::params![id, project_id, column_type, title, tags, source, next_order]).map_err(|e| e.to_string())?;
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

#[tauri::command]
pub fn move_kanban_card(
    state: State<AppState>,
    id: String,
    new_column: String,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute(
        "UPDATE kanban_cards SET column_type=?1 WHERE id=?2",
        rusqlite::params![new_column, id],
    )
    .map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn delete_kanban_card(state: State<AppState>, id: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute(
        "DELETE FROM kanban_cards WHERE id=?1",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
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

#[tauri::command]
pub fn create_task_relation(
    state: State<AppState>,
    from_id: String,
    to_id: String,
    relation_type: String,
) -> Result<(), String> {
    if from_id == to_id {
        return Err("SELF_RELATION".into());
    }
    match relation_type.as_str() {
        "blocks" | "blocked_by" | "relates_to" => {}
        _ => return Err("INVALID_RELATION_TYPE".into()),
    }
    let db = state.db.lock().map_err(|e| e.to_string())?;
    // 仅 blocks 关系需要成环检测（沿前置依赖链）
    if relation_type == "blocks"
        && relation_would_cycle(&db, &from_id, &to_id).map_err(|e| e.to_string())?
    {
        return Err("CYCLE_DETECTED".into());
    }
    // 去重
    let dup: i32 = db
        .query_row(
            "SELECT COUNT(*) FROM task_relations WHERE from_id=?1 AND to_id=?2 AND relation_type=?3",
            rusqlite::params![from_id, to_id, relation_type],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    if dup > 0 {
        return Ok(());
    }
    let id = new_id();
    db.execute(
        "INSERT INTO task_relations (id, from_id, to_id, relation_type) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![id, from_id, to_id, relation_type],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn get_task_relations(
    state: State<AppState>,
    task_id: String,
) -> Result<Vec<TaskRelation>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare(
            "SELECT id, from_id, to_id, relation_type FROM task_relations WHERE from_id=?1 OR to_id=?1 ORDER BY id",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![task_id], |row| {
            Ok(TaskRelation {
                id: row.get(0)?,
                from_id: row.get(1)?,
                to_id: row.get(2)?,
                relation_type: row.get(3)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

#[tauri::command]
pub fn delete_task_relation(state: State<AppState>, id: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute("DELETE FROM task_relations WHERE id=?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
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

#[tauri::command]
pub fn get_gantt_data(
    state: State<AppState>,
    project_id: String,
) -> Result<GanttData, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;

    // 1) Phases of the project (carry target_date + phase_type for milestones)
    let mut p_stmt = db
        .prepare("SELECT id, project_id, title, target_date, phase_type, sort_order FROM task_phases WHERE project_id=?1 ORDER BY sort_order")
        .map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    // 2) Subs under each phase (phases -> mains -> subs)
    let mut subs: Vec<TaskSub> = Vec::new();
    let mut mains: Vec<TaskMain> = Vec::new();
    for phase in &phases {
        let main_rows: Vec<TaskMain> = db
            .prepare("SELECT id, phase_id, title, status, priority, sort_order FROM task_mains WHERE phase_id=?1 ORDER BY sort_order")
            .map_err(|e| e.to_string())?
            .query_map(rusqlite::params![phase.id], |row| {
                Ok(TaskMain {
                    id: row.get(0)?,
                    phase_id: row.get(1)?,
                    title: row.get(2)?,
                    status: row.get(3)?,
                    priority: row.get(4)?,
                    sort_order: row.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
        mains.extend(main_rows.iter().cloned());
        // 直接遍历当前 phase 查出的 mains，避免累计 Vec 的 O(P²) 过滤
        for main in &main_rows {
            let mut s_stmt = db
                .prepare("SELECT id, main_id, title, assignee, start_date, due_date, completed, status, priority, tags, sort_order FROM task_subs WHERE main_id=?1 ORDER BY sort_order")
                .map_err(|e| e.to_string())?;
            let sub_rows: Vec<TaskSub> = s_stmt
                .query_map(rusqlite::params![main.id], |row| {
                    Ok(TaskSub {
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
                    })
                })
                .map_err(|e| e.to_string())?
                .filter_map(|r| r.ok())
                .collect();
            subs.extend(sub_rows);
        }
    }

    // 3) Relations touching any sub of this project
    let mut relations: Vec<TaskRelation> = Vec::new();
    if !subs.is_empty() {
        let ph = subs.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT id, from_id, to_id, relation_type FROM task_relations WHERE from_id IN ({ph}) OR to_id IN ({ph})"
        );
        let ids: Vec<&String> = subs.iter().map(|s| &s.id).collect();
        let ids2: Vec<&String> = subs.iter().map(|s| &s.id).collect();
        let mut r_stmt = db.prepare(&sql).map_err(|e| e.to_string())?;
        let all_params: Vec<&String> = ids.iter().chain(ids2.iter()).copied().collect();
        relations = r_stmt
            .query_map(rusqlite::params_from_iter(all_params.iter()), |row| {
                Ok(TaskRelation {
                    id: row.get(0)?,
                    from_id: row.get(1)?,
                    to_id: row.get(2)?,
                    relation_type: row.get(3)?,
                })
            })
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
    }

    Ok(GanttData { phases, mains, subs, relations })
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

/// Return subtasks that can be linked to a pomodoro session, with their
/// project / phase / main path for the picker. Optionally scoped to one project.
#[tauri::command]
pub fn get_selectable_task_subs(
    state: State<AppState>,
    project_id: Option<String>,
) -> Result<Vec<SelectableSub>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let sql = "SELECT s.id, s.title, p.id, p.title, ph.title, m.title
               FROM task_subs s
               JOIN task_mains m ON m.id = s.main_id
               JOIN task_phases ph ON ph.id = m.phase_id
               JOIN projects p ON p.id = ph.project_id
               WHERE (?1 IS NULL OR p.id = ?1)
               ORDER BY p.title, ph.id, m.id, s.sort_order";
    let mut stmt = db.prepare(sql).map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?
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
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 查询单个子任务的变更时间线，按时间倒序返回。
#[tauri::command]
pub fn get_task_activity(
    state: State<AppState>,
    task_id: String,
) -> Result<Vec<TaskActivity>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare("SELECT id, task_id, field, old_value, new_value, changed_at FROM task_activity_log WHERE task_id=?1 ORDER BY changed_at DESC, id DESC")
        .map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?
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
    let db = state.db.lock().map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![project_id, since], |row| {
            Ok(CompletionTrendPoint {
                date: row.get(0)?,
                count: row.get(1)?,
            })
        })
        .map_err(|e| e.to_string())?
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
    let db = state.db.lock().map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}
