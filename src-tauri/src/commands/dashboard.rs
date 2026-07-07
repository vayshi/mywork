// Dashboard Tauri commands (Apex Dashboard integration).
//
// Covers: dashboard_sections, dashboard_cards, pomodoro_sessions,
// countdowns, heatmap_records. Quick Actions reuse the bookmarks
// table with category='_quick_action' (no new command needed).

use super::{new_id, Countdown, DashboardCard, DashboardSection, HeatmapRecord, PomodoroSession};
use crate::db::AppState;
use serde::Serialize;
use chrono::Datelike;
use tauri::State;

// ═══════ DASHBOARD SECTIONS ═══════

/// List all dashboard sections ordered by sort_order.
#[tauri::command]
pub fn get_dashboard_sections(state: State<AppState>) -> Result<Vec<DashboardSection>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare(
            "SELECT id, title, section_type, sort_order, collapsed FROM dashboard_sections ORDER BY sort_order",
        )
        .map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// Create a new dashboard section. Returns the created record.
#[tauri::command]
pub fn create_dashboard_section(
    state: State<AppState>,
    title: String,
    section_type: String,
) -> Result<DashboardSection, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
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
    .map_err(|e| e.to_string())?;
    Ok(DashboardSection {
        id,
        title,
        section_type,
        sort_order: next_order,
        collapsed: false,
    })
}

/// Update a section's mutable fields (title / section_type / collapsed).
#[tauri::command]
pub fn update_dashboard_section(
    state: State<AppState>,
    id: String,
    title: Option<String>,
    section_type: Option<String>,
    collapsed: Option<bool>,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    if let Some(t) = title {
        db.execute(
            "UPDATE dashboard_sections SET title=?1 WHERE id=?2",
            rusqlite::params![t, id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(st) = section_type {
        db.execute(
            "UPDATE dashboard_sections SET section_type=?1 WHERE id=?2",
            rusqlite::params![st, id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(c) = collapsed {
        let v: i32 = if c { 1 } else { 0 };
        db.execute(
            "UPDATE dashboard_sections SET collapsed=?1 WHERE id=?2",
            rusqlite::params![v, id],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Delete a section by id. Cascades to its cards via FK.
#[tauri::command]
pub fn delete_dashboard_section(state: State<AppState>, id: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute(
        "DELETE FROM dashboard_sections WHERE id=?1",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Reorder sections by passing an ordered list of ids.
#[tauri::command]
pub fn reorder_dashboard_sections(
    state: State<AppState>,
    ids: Vec<String>,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let tx = db.unchecked_transaction().map_err(|e| e.to_string())?;
    for (i, id) in ids.iter().enumerate() {
        tx.execute(
            "UPDATE dashboard_sections SET sort_order=?1 WHERE id=?2",
            rusqlite::params![i as i32, id],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(())
}

// ═══════ DASHBOARD CARDS ═══════

/// List all cards for a given section, ordered by sort_order.
#[tauri::command]
pub fn get_dashboard_cards(
    state: State<AppState>,
    section_id: String,
) -> Result<Vec<DashboardCard>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare(
            "SELECT id, section_id, card_type, content, source_task_id, gcol, grow, sort_order
             FROM dashboard_cards WHERE section_id=?1 ORDER BY sort_order",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![section_id], |row| {
            Ok(DashboardCard {
                id: row.get(0)?,
                section_id: row.get(1)?,
                card_type: row.get(2)?,
                content: row.get(3)?,
                source_task_id: row.get(4)?,
                gcol: row.get(5)?,
                grow: row.get(6)?,
                sort_order: row.get(7)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// Create a new card in a section. `content` is a JSON string.
#[tauri::command]
pub fn create_dashboard_card(
    state: State<AppState>,
    section_id: String,
    card_type: String,
    content: String,
    source_task_id: Option<String>,
    gcol: Option<i32>,
    grow: Option<i32>,
) -> Result<DashboardCard, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let id = new_id();
    let task_id = source_task_id.unwrap_or_default();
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
        "INSERT INTO dashboard_cards (id, section_id, card_type, content, source_task_id, gcol, grow, sort_order)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![id, section_id, card_type, content, task_id, col, row, next_order],
    )
    .map_err(|e| e.to_string())?;
    Ok(DashboardCard {
        id,
        section_id,
        card_type,
        content,
        source_task_id: task_id,
        gcol: col,
        grow: row,
        sort_order: next_order,
    })
}

/// Update a card's mutable fields. Only provided fields are touched.
#[tauri::command]
pub fn update_dashboard_card(
    state: State<AppState>,
    id: String,
    card_type: Option<String>,
    content: Option<String>,
    source_task_id: Option<String>,
    gcol: Option<i32>,
    grow: Option<i32>,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    if let Some(ct) = card_type {
        db.execute(
            "UPDATE dashboard_cards SET card_type=?1 WHERE id=?2",
            rusqlite::params![ct, id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(c) = content {
        db.execute(
            "UPDATE dashboard_cards SET content=?1 WHERE id=?2",
            rusqlite::params![c, id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(st) = source_task_id {
        db.execute(
            "UPDATE dashboard_cards SET source_task_id=?1 WHERE id=?2",
            rusqlite::params![st, id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(g) = gcol {
        db.execute(
            "UPDATE dashboard_cards SET gcol=?1 WHERE id=?2",
            rusqlite::params![g, id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(g) = grow {
        db.execute(
            "UPDATE dashboard_cards SET grow=?1 WHERE id=?2",
            rusqlite::params![g, id],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Delete a card by id.
#[tauri::command]
pub fn delete_dashboard_card(state: State<AppState>, id: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute(
        "DELETE FROM dashboard_cards WHERE id=?1",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Reorder cards within a section by passing an ordered list of ids.
#[tauri::command]
pub fn reorder_dashboard_cards(
    state: State<AppState>,
    ids: Vec<String>,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let tx = db.unchecked_transaction().map_err(|e| e.to_string())?;
    for (i, id) in ids.iter().enumerate() {
        tx.execute(
            "UPDATE dashboard_cards SET sort_order=?1 WHERE id=?2",
            rusqlite::params![i as i32, id],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(())
}

// ═══════ POMODORO ═══════

/// Record a completed pomodoro session. Returns the persisted record.
#[tauri::command]
pub fn complete_pomodoro(
    state: State<AppState>,
    activity: String,
    task_sub_id: Option<String>,
    started_at: String,
    duration_sec: i64,
) -> Result<PomodoroSession, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let id = new_id();
    let task_id = task_sub_id.unwrap_or_default();
    db.execute(
        "INSERT INTO pomodoro_sessions (id, activity, task_sub_id, started_at, duration_sec)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![id, activity, task_id, started_at, duration_sec],
    )
    .map_err(|e| e.to_string())?;
    Ok(PomodoroSession {
        id,
        activity,
        task_sub_id: task_id,
        started_at,
        duration_sec,
    })
}

/// Return today's pomodoro sessions (based on local date prefix of started_at).
#[tauri::command]
pub fn get_pomodoro_today(state: State<AppState>) -> Result<Vec<PomodoroSession>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let mut stmt = db
        .prepare(
            "SELECT id, activity, task_sub_id, started_at, duration_sec
             FROM pomodoro_sessions WHERE substr(started_at, 1, 10)=?1
             ORDER BY started_at ASC",
        )
        .map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// Aggregate pomodoro stats for today: total sessions and total seconds.
#[tauri::command]
pub fn get_pomodoro_stats(state: State<AppState>) -> Result<(i64, i64), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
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

/// Aggregate focus seconds per subtask for the given subtask ids.
#[tauri::command]
pub fn get_focus_seconds(
    state: State<AppState>,
    sub_ids: Vec<String>,
) -> Result<Vec<FocusSeconds>, String> {
    if sub_ids.is_empty() {
        return Ok(Vec::new());
    }
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let ph: Vec<&str> = sub_ids.iter().map(|_| "?").collect();
    let sql = format!(
        "SELECT task_sub_id, COALESCE(SUM(duration_sec), 0) FROM pomodoro_sessions \
         WHERE task_sub_id IN ({}) GROUP BY task_sub_id",
        ph.join(",")
    );
    let mut stmt = db.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(sub_ids.iter()), |row| {
            Ok(FocusSeconds {
                sub_id: row.get(0)?,
                seconds: row.get(1)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

// ═══════ COUNTDOWN ═══════

/// List all countdowns ordered by sort_order.
#[tauri::command]
pub fn get_countdowns(state: State<AppState>) -> Result<Vec<Countdown>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare(
            "SELECT id, title, target_date, source_project_id, sort_order FROM countdowns ORDER BY sort_order",
        )
        .map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// Create a new countdown. `source_project_id` is optional.
#[tauri::command]
pub fn create_countdown(
    state: State<AppState>,
    title: String,
    target_date: String,
    source_project_id: Option<String>,
) -> Result<Countdown, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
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
    .map_err(|e| e.to_string())?;
    Ok(Countdown {
        id,
        title,
        target_date,
        source_project_id: pid,
        sort_order: next_order,
    })
}

/// Update a countdown's mutable fields.
#[tauri::command]
pub fn update_countdown(
    state: State<AppState>,
    id: String,
    title: Option<String>,
    target_date: Option<String>,
    source_project_id: Option<String>,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    if let Some(t) = title {
        db.execute(
            "UPDATE countdowns SET title=?1 WHERE id=?2",
            rusqlite::params![t, id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(d) = target_date {
        db.execute(
            "UPDATE countdowns SET target_date=?1 WHERE id=?2",
            rusqlite::params![d, id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(p) = source_project_id {
        db.execute(
            "UPDATE countdowns SET source_project_id=?1 WHERE id=?2",
            rusqlite::params![p, id],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Delete a countdown by id.
#[tauri::command]
pub fn delete_countdown(state: State<AppState>, id: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute(
        "DELETE FROM countdowns WHERE id=?1",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

// ═══════ HEATMAP ═══════

/// List heatmap records ordered by date.
#[tauri::command]
pub fn get_heatmap_records(state: State<AppState>) -> Result<Vec<HeatmapRecord>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare("SELECT date, value, label FROM heatmap_records ORDER BY date")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(HeatmapRecord {
                date: row.get(0)?,
                value: row.get(1)?,
                label: row.get(2)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// Upsert a heatmap record by date.
#[tauri::command]
pub fn upsert_heatmap_record(
    state: State<AppState>,
    date: String,
    value: f64,
    label: Option<String>,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let lbl = label.unwrap_or_default();
    db.execute(
        "INSERT INTO heatmap_records (date, value, label) VALUES (?1, ?2, ?3)
         ON CONFLICT(date) DO UPDATE SET value=?2, label=?3",
        rusqlite::params![date, value, lbl],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

// ═══════ DASHBOARD HELPERS (cross-module aggregation) ═══════

/// Return task_subs whose due_date falls within the current ISO week
/// (Monday–Sunday). Used by the Week Calendar widget.
#[derive(Debug, serde::Serialize)]
pub struct WeekTaskItem {
    pub id: String,
    pub title: String,
    pub due_date: String,
    pub completed: bool,
    pub main_id: String,
}

#[tauri::command]
pub fn get_dashboard_week_tasks(state: State<AppState>) -> Result<Vec<WeekTaskItem>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}
