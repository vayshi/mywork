// Dashboard Tauri commands (Apex Dashboard integration).
//
// Covers: dashboard_sections, dashboard_cards, pomodoro_sessions,
// countdowns. Quick Actions reuse the bookmarks
// table with category='_quick_action' (no new command needed).

use super::{new_id, Countdown, DashboardCard, DashboardSection, PomodoroSession};
use crate::db::AppState;
use chrono::Datelike;
use serde::Serialize;
use tauri::State;

// ═══════ DASHBOARD SECTIONS ═══════

/// 列出所有 dashboard 区块，按 sort_order 排序。
#[tauri::command]
pub fn get_dashboard_sections(state: State<AppState>) -> Result<Vec<DashboardSection>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[dashboard] get_dashboard_sections lock failed: error={}",
            e
        );
        e.to_string()
    })?;
    let mut stmt = db
        .prepare(
            "SELECT id, title, section_type, sort_order, collapsed FROM dashboard_sections ORDER BY sort_order",
        )
        .map_err(|e| {
            log::error!("[dashboard] get_dashboard_sections prepare failed: error={}", e);
            e.to_string()
        })?;
    let rows = stmt
        .query_map([], |row| {
            Ok(DashboardSection {
                id: row.get(0)?,
                title: row.get(1)?,
                section_type: row.get(2)?,
                sort_order: row.get(3)?,
                collapsed: row.get::<_, i32>(4)? != 0,
            })
        })
        .map_err(|e| {
            log::error!(
                "[dashboard] get_dashboard_sections query_map failed: error={}",
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 创建 dashboard 区块，sort_order 自动取末尾 +1。
#[tauri::command]
pub fn create_dashboard_section(
    state: State<AppState>,
    title: String,
    section_type: String,
) -> Result<DashboardSection, String> {
    log::info!(
        "[dashboard] create_dashboard_section: title={} section_type={}",
        title,
        section_type
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[dashboard] create_dashboard_section lock failed: title={} error={}",
            title,
            e
        );
        e.to_string()
    })?;
    let id = new_id();
    let next_order: i32 = db
        .query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM dashboard_sections",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);
    db.execute(
        "INSERT INTO dashboard_sections (id, title, section_type, sort_order, collapsed) VALUES (?1, ?2, ?3, ?4, 0)",
        rusqlite::params![id, title, section_type, next_order],
    )
    .map_err(|e| {
        log::error!("[dashboard] create_dashboard_section db failed: title={} error={}", title, e);
        e.to_string()
    })?;
    Ok(DashboardSection {
        id,
        title,
        section_type,
        sort_order: next_order,
        collapsed: false,
    })
}

/// 更新区块的 title / section_type / collapsed（仅更新提供的字段）。
#[tauri::command]
pub fn update_dashboard_section(
    state: State<AppState>,
    id: String,
    title: Option<String>,
    section_type: Option<String>,
    collapsed: Option<bool>,
) -> Result<(), String> {
    log::info!("[dashboard] update_dashboard_section: id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[dashboard] update_dashboard_section lock failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })?;
    if let Some(t) = title {
        db.execute(
            "UPDATE dashboard_sections SET title=?1 WHERE id=?2",
            rusqlite::params![t, id],
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] update_dashboard_section update title failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
    if let Some(st) = section_type {
        db.execute(
            "UPDATE dashboard_sections SET section_type=?1 WHERE id=?2",
            rusqlite::params![st, id],
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] update_dashboard_section update section_type failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
    if let Some(c) = collapsed {
        let v: i32 = if c { 1 } else { 0 };
        db.execute(
            "UPDATE dashboard_sections SET collapsed=?1 WHERE id=?2",
            rusqlite::params![v, id],
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] update_dashboard_section update collapsed failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
    Ok(())
}

/// 删除区块（级联删除其下卡片）。
#[tauri::command]
pub fn delete_dashboard_section(state: State<AppState>, id: String) -> Result<(), String> {
    log::info!("[dashboard] delete_dashboard_section: id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[dashboard] delete_dashboard_section lock failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "DELETE FROM dashboard_sections WHERE id=?1",
        rusqlite::params![id],
    )
    .map_err(|e| {
        log::error!(
            "[dashboard] delete_dashboard_section db failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })?;
    Ok(())
}

/// 按传入的 id 顺序重排区块 sort_order。
#[tauri::command]
pub fn reorder_dashboard_sections(state: State<AppState>, ids: Vec<String>) -> Result<(), String> {
    log::info!(
        "[dashboard] reorder_dashboard_sections: count={}",
        ids.len()
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[dashboard] reorder_dashboard_sections lock failed: error={}",
            e
        );
        e.to_string()
    })?;
    let tx = db.unchecked_transaction().map_err(|e| {
        log::error!(
            "[dashboard] reorder_dashboard_sections begin tx failed: error={}",
            e
        );
        e.to_string()
    })?;
    for (i, id) in ids.iter().enumerate() {
        tx.execute(
            "UPDATE dashboard_sections SET sort_order=?1 WHERE id=?2",
            rusqlite::params![i as i32, id],
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] reorder_dashboard_sections update failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
    tx.commit().map_err(|e| {
        log::error!(
            "[dashboard] reorder_dashboard_sections commit failed: error={}",
            e
        );
        e.to_string()
    })?;
    Ok(())
}

// ═══════ DASHBOARD CARDS ═══════

/// 列出指定区块下的所有卡片，按 sort_order 排序。
#[tauri::command]
pub fn get_dashboard_cards(
    state: State<AppState>,
    section_id: String,
) -> Result<Vec<DashboardCard>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[dashboard] get_dashboard_cards lock failed: section_id={} error={}",
            section_id,
            e
        );
        e.to_string()
    })?;
    let mut stmt = db
        .prepare(
            "SELECT id, section_id, card_type, content, source_task_id, source_project_id, gcol, grow, sort_order
             FROM dashboard_cards WHERE section_id=?1 ORDER BY sort_order",
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] get_dashboard_cards prepare failed: section_id={} error={}",
                section_id,
                e
            );
            e.to_string()
        })?;
    let rows = stmt
        .query_map(rusqlite::params![section_id], |row| {
            Ok(DashboardCard {
                id: row.get(0)?,
                section_id: row.get(1)?,
                card_type: row.get(2)?,
                content: row.get(3)?,
                source_task_id: row.get(4)?,
                source_project_id: row.get(5)?,
                gcol: row.get(6)?,
                grow: row.get(7)?,
                sort_order: row.get(8)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[dashboard] get_dashboard_cards query_map failed: section_id={} error={}",
                section_id,
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 创建卡片，content 为 JSON 字符串，sort_order 自动取末尾 +1。
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn create_dashboard_card(
    state: State<AppState>,
    section_id: String,
    card_type: String,
    content: String,
    source_task_id: Option<String>,
    source_project_id: Option<String>,
    gcol: Option<i32>,
    grow: Option<i32>,
) -> Result<DashboardCard, String> {
    log::info!(
        "[dashboard] create_dashboard_card: section_id={} card_type={} source_project_id={}",
        section_id,
        card_type,
        source_project_id.as_deref().unwrap_or("")
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[dashboard] create_dashboard_card lock failed: section_id={} error={}",
            section_id,
            e
        );
        e.to_string()
    })?;
    let id = new_id();
    let task_id = source_task_id.unwrap_or_default();
    let proj_id = source_project_id.unwrap_or_default();
    let col = gcol.unwrap_or(1);
    let row = grow.unwrap_or(1);
    let next_order: i32 = db
        .query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM dashboard_cards WHERE section_id=?1",
            rusqlite::params![section_id],
            |row| row.get(0),
        )
        .unwrap_or(0);
    db.execute(
        "INSERT INTO dashboard_cards (id, section_id, card_type, content, source_task_id, source_project_id, gcol, grow, sort_order)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        rusqlite::params![id, section_id, card_type, content, task_id, proj_id, col, row, next_order],
    )
    .map_err(|e| {
        log::error!("[dashboard] create_dashboard_card db failed: section_id={} error={}", section_id, e);
        e.to_string()
    })?;
    Ok(DashboardCard {
        id,
        section_id,
        card_type,
        content,
        source_task_id: task_id,
        source_project_id: proj_id,
        gcol: col,
        grow: row,
        sort_order: next_order,
    })
}

/// 更新卡片可变字段（仅更新提供的字段）。
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn update_dashboard_card(
    state: State<AppState>,
    id: String,
    card_type: Option<String>,
    content: Option<String>,
    source_task_id: Option<String>,
    source_project_id: Option<String>,
    gcol: Option<i32>,
    grow: Option<i32>,
) -> Result<(), String> {
    log::info!("[dashboard] update_dashboard_card: id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[dashboard] update_dashboard_card lock failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })?;
    if let Some(ct) = card_type {
        db.execute(
            "UPDATE dashboard_cards SET card_type=?1 WHERE id=?2",
            rusqlite::params![ct, id],
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] update_dashboard_card update card_type failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
    if let Some(c) = content {
        db.execute(
            "UPDATE dashboard_cards SET content=?1 WHERE id=?2",
            rusqlite::params![c, id],
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] update_dashboard_card update content failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
    if let Some(st) = source_task_id {
        db.execute(
            "UPDATE dashboard_cards SET source_task_id=?1 WHERE id=?2",
            rusqlite::params![st, id],
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] update_dashboard_card update source_task_id failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
    if let Some(pid) = source_project_id {
        db.execute(
            "UPDATE dashboard_cards SET source_project_id=?1 WHERE id=?2",
            rusqlite::params![pid, id],
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] update_dashboard_card update source_project_id failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
    if let Some(g) = gcol {
        db.execute(
            "UPDATE dashboard_cards SET gcol=?1 WHERE id=?2",
            rusqlite::params![g, id],
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] update_dashboard_card update gcol failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
    if let Some(g) = grow {
        db.execute(
            "UPDATE dashboard_cards SET grow=?1 WHERE id=?2",
            rusqlite::params![g, id],
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] update_dashboard_card update grow failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
    Ok(())
}

/// 删除卡片。
#[tauri::command]
pub fn delete_dashboard_card(state: State<AppState>, id: String) -> Result<(), String> {
    log::info!("[dashboard] delete_dashboard_card: id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[dashboard] delete_dashboard_card lock failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "DELETE FROM dashboard_cards WHERE id=?1",
        rusqlite::params![id],
    )
    .map_err(|e| {
        log::error!(
            "[dashboard] delete_dashboard_card db failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })?;
    Ok(())
}

/// 按传入的 id 顺序重排卡片 sort_order。
#[tauri::command]
pub fn reorder_dashboard_cards(state: State<AppState>, ids: Vec<String>) -> Result<(), String> {
    log::info!("[dashboard] reorder_dashboard_cards: count={}", ids.len());
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[dashboard] reorder_dashboard_cards lock failed: error={}",
            e
        );
        e.to_string()
    })?;
    let tx = db.unchecked_transaction().map_err(|e| {
        log::error!(
            "[dashboard] reorder_dashboard_cards begin tx failed: error={}",
            e
        );
        e.to_string()
    })?;
    for (i, id) in ids.iter().enumerate() {
        tx.execute(
            "UPDATE dashboard_cards SET sort_order=?1 WHERE id=?2",
            rusqlite::params![i as i32, id],
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] reorder_dashboard_cards update failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
    tx.commit().map_err(|e| {
        log::error!(
            "[dashboard] reorder_dashboard_cards commit failed: error={}",
            e
        );
        e.to_string()
    })?;
    Ok(())
}

// ═══════ POMODORO ═══════

/// 记录一次完成的番茄钟会话，返回持久化记录。
#[tauri::command]
pub fn complete_pomodoro(
    state: State<AppState>,
    activity: String,
    task_sub_id: Option<String>,
    started_at: String,
    duration_sec: i64,
) -> Result<PomodoroSession, String> {
    log::info!(
        "[dashboard] complete_pomodoro: activity={} duration_sec={}",
        activity,
        duration_sec
    );
    let db = state.db.lock().map_err(|e| {
        log::error!("[dashboard] complete_pomodoro lock failed: error={}", e);
        e.to_string()
    })?;
    let id = new_id();
    let task_id = task_sub_id.unwrap_or_default();
    db.execute(
        "INSERT INTO pomodoro_sessions (id, activity, task_sub_id, started_at, duration_sec)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![id, activity, task_id, started_at, duration_sec],
    )
    .map_err(|e| {
        log::error!("[dashboard] complete_pomodoro db failed: error={}", e);
        e.to_string()
    })?;
    Ok(PomodoroSession {
        id,
        activity,
        task_sub_id: task_id,
        started_at,
        duration_sec,
    })
}

/// 返回今天的番茄钟会话列表（按 started_at 本地日期前缀过滤）。
#[tauri::command]
pub fn get_pomodoro_today(state: State<AppState>) -> Result<Vec<PomodoroSession>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[dashboard] get_pomodoro_today lock failed: error={}", e);
        e.to_string()
    })?;
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let mut stmt = db
        .prepare(
            "SELECT id, activity, task_sub_id, started_at, duration_sec
             FROM pomodoro_sessions WHERE substr(started_at, 1, 10)=?1
             ORDER BY started_at ASC",
        )
        .map_err(|e| {
            log::error!("[dashboard] get_pomodoro_today prepare failed: error={}", e);
            e.to_string()
        })?;
    let rows = stmt
        .query_map(rusqlite::params![today], |row| {
            Ok(PomodoroSession {
                id: row.get(0)?,
                activity: row.get(1)?,
                task_sub_id: row.get(2)?,
                started_at: row.get(3)?,
                duration_sec: row.get(4)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[dashboard] get_pomodoro_today query_map failed: error={}",
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 聚合今天的番茄钟统计：总会话数与总秒数。
#[tauri::command]
pub fn get_pomodoro_stats(state: State<AppState>) -> Result<(i64, i64), String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[dashboard] get_pomodoro_stats lock failed: error={}", e);
        e.to_string()
    })?;
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let (count, total): (i64, i64) = db
        .query_row(
            "SELECT COUNT(*), COALESCE(SUM(duration_sec), 0) FROM pomodoro_sessions
             WHERE substr(started_at, 1, 10)=?1",
            rusqlite::params![today],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap_or((0, 0));
    Ok((count, total))
}

#[derive(Debug, Serialize, Clone)]
pub struct FocusSeconds {
    pub sub_id: String,
    pub seconds: i64,
}

/// 按子任务 id 列表聚合番茄钟总秒数。
#[tauri::command]
pub fn get_focus_seconds(
    state: State<AppState>,
    sub_ids: Vec<String>,
) -> Result<Vec<FocusSeconds>, String> {
    if sub_ids.is_empty() {
        return Ok(Vec::new());
    }
    let db = state.db.lock().map_err(|e| {
        log::error!("[dashboard] get_focus_seconds lock failed: error={}", e);
        e.to_string()
    })?;
    let ph: Vec<&str> = sub_ids.iter().map(|_| "?").collect();
    let sql = format!(
        "SELECT task_sub_id, COALESCE(SUM(duration_sec), 0) FROM pomodoro_sessions \
         WHERE task_sub_id IN ({}) GROUP BY task_sub_id",
        ph.join(",")
    );
    let mut stmt = db.prepare(&sql).map_err(|e| {
        log::error!("[dashboard] get_focus_seconds prepare failed: error={}", e);
        e.to_string()
    })?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(sub_ids.iter()), |row| {
            Ok(FocusSeconds {
                sub_id: row.get(0)?,
                seconds: row.get(1)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[dashboard] get_focus_seconds query_map failed: error={}",
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

// ═══════ COUNTDOWN ═══════

/// 列出所有倒计时，按 sort_order 排序。
#[tauri::command]
pub fn get_countdowns(state: State<AppState>) -> Result<Vec<Countdown>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[dashboard] get_countdowns lock failed: error={}", e);
        e.to_string()
    })?;
    let mut stmt = db
        .prepare(
            "SELECT id, title, target_date, source_project_id, sort_order FROM countdowns ORDER BY sort_order",
        )
        .map_err(|e| {
            log::error!("[dashboard] get_countdowns prepare failed: error={}", e);
            e.to_string()
        })?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Countdown {
                id: row.get(0)?,
                title: row.get(1)?,
                target_date: row.get(2)?,
                source_project_id: row.get(3)?,
                sort_order: row.get(4)?,
            })
        })
        .map_err(|e| {
            log::error!("[dashboard] get_countdowns query_map failed: error={}", e);
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 创建倒计时，sort_order 自动取末尾 +1。
#[tauri::command]
pub fn create_countdown(
    state: State<AppState>,
    title: String,
    target_date: String,
    source_project_id: Option<String>,
) -> Result<Countdown, String> {
    log::info!(
        "[dashboard] create_countdown: title={} target_date={}",
        title,
        target_date
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[dashboard] create_countdown lock failed: title={} error={}",
            title,
            e
        );
        e.to_string()
    })?;
    let id = new_id();
    let pid = source_project_id.unwrap_or_default();
    let next_order: i32 = db
        .query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM countdowns",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);
    db.execute(
        "INSERT INTO countdowns (id, title, target_date, source_project_id, sort_order)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![id, title, target_date, pid, next_order],
    )
    .map_err(|e| {
        log::error!(
            "[dashboard] create_countdown db failed: title={} error={}",
            title,
            e
        );
        e.to_string()
    })?;
    Ok(Countdown {
        id,
        title,
        target_date,
        source_project_id: pid,
        sort_order: next_order,
    })
}

/// 更新倒计时可变字段（仅更新提供的字段）。
#[tauri::command]
pub fn update_countdown(
    state: State<AppState>,
    id: String,
    title: Option<String>,
    target_date: Option<String>,
    source_project_id: Option<String>,
) -> Result<(), String> {
    log::info!("[dashboard] update_countdown: id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[dashboard] update_countdown lock failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })?;
    if let Some(t) = title {
        db.execute(
            "UPDATE countdowns SET title=?1 WHERE id=?2",
            rusqlite::params![t, id],
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] update_countdown update title failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
    if let Some(d) = target_date {
        db.execute(
            "UPDATE countdowns SET target_date=?1 WHERE id=?2",
            rusqlite::params![d, id],
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] update_countdown update target_date failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
    if let Some(p) = source_project_id {
        db.execute(
            "UPDATE countdowns SET source_project_id=?1 WHERE id=?2",
            rusqlite::params![p, id],
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] update_countdown update source_project_id failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
    Ok(())
}

/// 删除倒计时。
#[tauri::command]
pub fn delete_countdown(state: State<AppState>, id: String) -> Result<(), String> {
    log::info!("[dashboard] delete_countdown: id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[dashboard] delete_countdown lock failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })?;
    db.execute("DELETE FROM countdowns WHERE id=?1", rusqlite::params![id])
        .map_err(|e| {
            log::error!(
                "[dashboard] delete_countdown db failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    Ok(())
}

// ═══════ DASHBOARD HELPERS (cross-module aggregation) ═══════

/// 返回当前 ISO 周（周一至周日）内 due_date 落入区间的 task_subs 列表。
/// 供 Week Calendar 组件使用。
#[derive(Debug, serde::Serialize)]
pub struct WeekTaskItem {
    pub id: String,
    pub title: String,
    pub due_date: String,
    pub completed: bool,
    pub main_id: String,
}

/// 查询本周（周一至周日）到期的子任务列表，按 due_date 升序。
#[tauri::command]
pub fn get_dashboard_week_tasks(state: State<AppState>) -> Result<Vec<WeekTaskItem>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[dashboard] get_dashboard_week_tasks lock failed: error={}",
            e
        );
        e.to_string()
    })?;
    let today = chrono::Local::now().date_naive();
    let weekday = today.weekday().num_days_from_monday() as i64;
    let monday = today - chrono::Duration::days(weekday);
    let sunday = monday + chrono::Duration::days(6);
    let start = monday.format("%Y-%m-%d").to_string();
    let end = sunday.format("%Y-%m-%d").to_string();
    let mut stmt = db
        .prepare(
            "SELECT id, title, due_date, completed, main_id FROM task_subs
             WHERE due_date != '' AND substr(due_date, 1, 10) BETWEEN ?1 AND ?2
             ORDER BY due_date ASC",
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] get_dashboard_week_tasks prepare failed: error={}",
                e
            );
            e.to_string()
        })?;
    let rows = stmt
        .query_map(rusqlite::params![start, end], |row| {
            Ok(WeekTaskItem {
                id: row.get(0)?,
                title: row.get(1)?,
                due_date: row.get(2)?,
                completed: row.get::<_, i32>(3)? != 0,
                main_id: row.get(4)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[dashboard] get_dashboard_week_tasks query_map failed: error={}",
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 项目近 N 天到期未完成子任务条目（用于项目工作区卡片）。
#[derive(Debug, Serialize)]
pub struct ProjectRecentSub {
    pub id: String,
    pub title: String,
    pub due_date: String,
    pub status: String,
    pub priority: String,
    pub main_id: String,
    pub main_title: String,
    pub project_id: String,
    pub project_title: String,
}

/// 查询指定项目下 due_date 在 [today, today+days-1] 区间、未完成的子任务。
/// 按项目→主任务→子任务 JOIN 一次取回，按 due_date 升序。
#[tauri::command]
pub fn get_project_recent_subs(
    state: State<AppState>,
    project_id: String,
    days: Option<i32>,
) -> Result<Vec<ProjectRecentSub>, String> {
    let n = days.unwrap_or(3).max(1);
    log::info!(
        "[dashboard] get_project_recent_subs: project_id={} days={}",
        project_id,
        n
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[dashboard] get_project_recent_subs lock failed: project_id={} error={}",
            project_id,
            e
        );
        e.to_string()
    })?;
    let today = chrono::Local::now().date_naive();
    let start = today.format("%Y-%m-%d").to_string();
    let end = (today + chrono::Duration::days(n as i64 - 1))
        .format("%Y-%m-%d")
        .to_string();
    let mut stmt = db
        .prepare(
            "SELECT s.id, s.title, s.due_date, s.status, s.priority,
                    m.id, m.title, p.id, p.title
             FROM task_subs s
             JOIN task_mains m ON s.main_id = m.id
             JOIN task_phases ph ON m.phase_id = ph.id
             JOIN projects p ON ph.project_id = p.id
             WHERE p.id = ?1
               AND s.due_date != ''
               AND substr(s.due_date, 1, 10) BETWEEN ?2 AND ?3
               AND s.completed = 0
             ORDER BY s.due_date ASC",
        )
        .map_err(|e| {
            log::error!(
                "[dashboard] get_project_recent_subs prepare failed: project_id={} error={}",
                project_id,
                e
            );
            e.to_string()
        })?;
    let rows = stmt
        .query_map(rusqlite::params![project_id, start, end], |row| {
            Ok(ProjectRecentSub {
                id: row.get(0)?,
                title: row.get(1)?,
                due_date: row.get(2)?,
                status: row.get(3)?,
                priority: row.get(4)?,
                main_id: row.get(5)?,
                main_title: row.get(6)?,
                project_id: row.get(7)?,
                project_title: row.get(8)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[dashboard] get_project_recent_subs query_map failed: project_id={} error={}",
                project_id,
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}
