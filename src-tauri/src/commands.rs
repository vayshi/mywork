use crate::db::AppState;
use serde::{Deserialize, Serialize};
use tauri::{Emitter, State};
use uuid::Uuid;

// ═══════════════════════════════════════════════════════════
// Shared types
// ═══════════════════════════════════════════════════════════

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Project {
    pub id: String,
    pub title: String,
    pub description: String,
    pub owner: String,
    pub due_date: String,
    pub progress: f64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TaskPhase {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub sort_order: i32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TaskMain {
    pub id: String,
    pub phase_id: String,
    pub title: String,
    pub status: String,
    pub sort_order: i32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TaskSub {
    pub id: String,
    pub main_id: String,
    pub title: String,
    pub assignee: String,
    pub start_date: String,
    pub due_date: String,
    pub completed: bool,
    pub sort_order: i32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct KanbanCard {
    pub id: String,
    pub project_id: String,
    pub column_type: String,
    pub title: String,
    pub tags: String, // JSON array string
    pub source_task_id: String,
    pub sort_order: i32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Skill {
    pub id: String,
    pub title: String,
    pub excerpt: String,
    pub tags: String,
    pub file_path: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Bookmark {
    pub id: String,
    pub category: String,
    pub title: String,
    pub url: String,
    pub sort_order: i32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Review {
    pub date: String,
    pub file_path: String,
    pub template_used: String,
}

// ── Helpers ─────────────────────────────────────────────

fn new_id() -> String {
    Uuid::new_v4().to_string()
}

fn now_str() -> String {
    chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

// ═══════════════════════════════════════════════════════════
// PROJECTS
// ═══════════════════════════════════════════════════════════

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
    db.execute(
        "INSERT INTO projects (id, title, description, owner, due_date, progress, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, 0.0, ?6, ?6)",
        rusqlite::params![id, title, description, owner, due_date, now_str()],
    )
    .map_err(|e| e.to_string())?;
    Ok(Project {
        id,
        title,
        description,
        owner,
        due_date,
        progress: 0.0,
    })
}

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
    db.execute(
        "UPDATE projects SET title=?1, description=?2, owner=?3, due_date=?4, progress=?5, updated_at=?6 WHERE id=?7",
        rusqlite::params![title, description, owner, due_date, progress, now_str(), id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn delete_project(state: State<AppState>, id: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute("DELETE FROM projects WHERE id=?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

// ═══════════════════════════════════════════════════════════
// TASK PHASES
// ═══════════════════════════════════════════════════════════

#[tauri::command]
pub fn get_phases(state: State<AppState>, project_id: String) -> Result<Vec<TaskPhase>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare("SELECT id, project_id, title, sort_order FROM task_phases WHERE project_id=?1 ORDER BY sort_order")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![project_id], |row| {
            Ok(TaskPhase {
                id: row.get(0)?,
                project_id: row.get(1)?,
                title: row.get(2)?,
                sort_order: row.get(3)?,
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
    db.execute(
        "INSERT INTO task_phases (id, project_id, title, sort_order) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![id, project_id, title, next_order],
    )
    .map_err(|e| e.to_string())?;
    Ok(TaskPhase {
        id,
        project_id,
        title,
        sort_order: next_order,
    })
}

#[tauri::command]
pub fn update_phase(state: State<AppState>, id: String, title: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute(
        "UPDATE task_phases SET title=?1 WHERE id=?2",
        rusqlite::params![title, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn delete_phase(state: State<AppState>, id: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute("DELETE FROM task_phases WHERE id=?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

// ═══════════════════════════════════════════════════════════
// TASK MAINS
// ═══════════════════════════════════════════════════════════

#[tauri::command]
pub fn get_task_mains(state: State<AppState>, phase_id: String) -> Result<Vec<TaskMain>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare("SELECT id, phase_id, title, status, sort_order FROM task_mains WHERE phase_id=?1 ORDER BY sort_order")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![phase_id], |row| {
            Ok(TaskMain {
                id: row.get(0)?,
                phase_id: row.get(1)?,
                title: row.get(2)?,
                status: row.get(3)?,
                sort_order: row.get(4)?,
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
    db.execute(
        "INSERT INTO task_mains (id, phase_id, title, status, sort_order) VALUES (?1, ?2, ?3, 'pending', ?4)",
        rusqlite::params![id, phase_id, title, next_order],
    )
    .map_err(|e| e.to_string())?;
    Ok(TaskMain {
        id,
        phase_id,
        title,
        status: "pending".into(),
        sort_order: next_order,
    })
}

#[tauri::command]
pub fn update_task_main(
    state: State<AppState>,
    id: String,
    title: String,
    status: String,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute(
        "UPDATE task_mains SET title=?1, status=?2 WHERE id=?3",
        rusqlite::params![title, status, id],
    )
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

// ═══════════════════════════════════════════════════════════
// TASK SUBS
// ═══════════════════════════════════════════════════════════

#[tauri::command]
pub fn get_task_subs(state: State<AppState>, main_id: String) -> Result<Vec<TaskSub>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare("SELECT id, main_id, title, assignee, start_date, due_date, completed, sort_order FROM task_subs WHERE main_id=?1 ORDER BY sort_order")
        .map_err(|e| e.to_string())?;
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
                sort_order: row.get(7)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

#[tauri::command]
pub fn create_task_sub(
    state: State<AppState>,
    main_id: String,
    title: String,
    assignee: String,
    start_date: String,
    due_date: String,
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
    db.execute(
        "INSERT INTO task_subs (id, main_id, title, assignee, start_date, due_date, completed, sort_order) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7)",
        rusqlite::params![id, main_id, title, assignee, start_date, due_date, next_order],
    )
    .map_err(|e| e.to_string())?;
    Ok(TaskSub {
        id,
        main_id,
        title,
        assignee,
        start_date,
        due_date,
        completed: false,
        sort_order: next_order,
    })
}

#[tauri::command]
pub fn toggle_task_sub(state: State<AppState>, id: String) -> Result<bool, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let current: i32 = db
        .query_row(
            "SELECT completed FROM task_subs WHERE id=?1",
            rusqlite::params![id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    let new_val = if current == 0 { 1 } else { 0 };
    db.execute(
        "UPDATE task_subs SET completed=?1 WHERE id=?2",
        rusqlite::params![new_val, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(new_val != 0)
}

#[tauri::command]
pub fn update_task_sub(
    state: State<AppState>,
    id: String,
    title: String,
    assignee: String,
    start_date: String,
    due_date: String,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute(
        "UPDATE task_subs SET title=?1, assignee=?2, start_date=?3, due_date=?4 WHERE id=?5",
        rusqlite::params![title, assignee, start_date, due_date, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn delete_task_sub(state: State<AppState>, id: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute("DELETE FROM task_subs WHERE id=?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

// ── Progress aggregation ────────────────────────────────

#[tauri::command]
pub fn get_project_progress(state: State<AppState>, project_id: String) -> Result<f64, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let (done, total): (i32, i32) = db
        .query_row(
            "SELECT COALESCE(SUM(CASE WHEN ts.completed=1 THEN 1 ELSE 0 END), 0), COUNT(ts.id)
             FROM task_subs ts
             JOIN task_mains tm ON ts.main_id = tm.id
             JOIN task_phases tp ON tm.phase_id = tp.id
             WHERE tp.project_id=?1",
            rusqlite::params![project_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    if total == 0 {
        return Ok(0.0);
    }
    let pct = (done as f64 / total as f64) * 100.0;
    // Update projects table
    db.execute(
        "UPDATE projects SET progress=?1, updated_at=?2 WHERE id=?3",
        rusqlite::params![pct, now_str(), project_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(pct)
}

// ═══════════════════════════════════════════════════════════
// KANBAN CARDS
// ═══════════════════════════════════════════════════════════

#[tauri::command]
pub fn get_kanban_cards(
    state: State<AppState>,
    project_id: String,
) -> Result<Vec<KanbanCard>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare("SELECT id, project_id, column_type, title, tags, source_task_id, sort_order FROM kanban_cards WHERE project_id=?1 ORDER BY sort_order")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![project_id], |row| {
            Ok(KanbanCard {
                id: row.get(0)?,
                project_id: row.get(1)?,
                column_type: row.get(2)?,
                title: row.get(3)?,
                tags: row.get(4)?,
                source_task_id: row.get(5)?,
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
    db.execute(
        "INSERT INTO kanban_cards (id, project_id, column_type, title, tags, source_task_id, sort_order) VALUES (?1, ?2, ?3, ?4, ?5, '', ?6)",
        rusqlite::params![id, project_id, column_type, title, tags, next_order],
    )
    .map_err(|e| e.to_string())?;
    Ok(KanbanCard {
        id,
        project_id,
        column_type,
        title,
        tags,
        source_task_id: "".into(),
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

// ═══════════════════════════════════════════════════════════
// SKILLS
// ═══════════════════════════════════════════════════════════

#[tauri::command]
pub fn get_skills(state: State<AppState>) -> Result<Vec<Skill>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare("SELECT id, title, excerpt, tags, file_path FROM skills ORDER BY updated_at DESC")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Skill {
                id: row.get(0)?,
                title: row.get(1)?,
                excerpt: row.get(2)?,
                tags: row.get(3)?,
                file_path: row.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

#[tauri::command]
pub fn upsert_skill(
    state: State<AppState>,
    id: String,
    title: String,
    excerpt: String,
    tags: String,
    file_path: String,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute(
        "INSERT INTO skills (id, title, excerpt, tags, file_path, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET title=?2, excerpt=?3, tags=?4, updated_at=?6",
        rusqlite::params![id, title, excerpt, tags, file_path, now_str()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

// ═══════════════════════════════════════════════════════════
// BOOKMARKS
// ═══════════════════════════════════════════════════════════

#[tauri::command]
pub fn get_bookmarks(state: State<AppState>) -> Result<Vec<Bookmark>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare("SELECT id, category, title, url, sort_order FROM bookmarks ORDER BY category, sort_order")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Bookmark {
                id: row.get(0)?,
                category: row.get(1)?,
                title: row.get(2)?,
                url: row.get(3)?,
                sort_order: row.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

#[tauri::command]
pub fn create_bookmark(
    state: State<AppState>,
    category: String,
    title: String,
    url: String,
) -> Result<Bookmark, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let id = new_id();
    db.execute(
        "INSERT INTO bookmarks (id, category, title, url, sort_order) VALUES (?1, ?2, ?3, ?4, 0)",
        rusqlite::params![id, category, title, url],
    )
    .map_err(|e| e.to_string())?;
    Ok(Bookmark {
        id,
        category,
        title,
        url,
        sort_order: 0,
    })
}

#[tauri::command]
pub fn delete_bookmark(state: State<AppState>, id: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute("DELETE FROM bookmarks WHERE id=?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn update_bookmark(
    state: State<AppState>,
    id: String,
    category: String,
    title: String,
    url: String,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute(
        "UPDATE bookmarks SET category=?1, title=?2, url=?3 WHERE id=?4",
        rusqlite::params![category, title, url, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    open::that(&url).map_err(|e| format!("Failed to open URL: {}", e))
}

// ═══════════════════════════════════════════════════════════
// REVIEWS
// ═══════════════════════════════════════════════════════════

#[tauri::command]
pub fn get_reviews(state: State<AppState>) -> Result<Vec<Review>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare("SELECT date, file_path, template_used FROM reviews ORDER BY date DESC")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Review {
                date: row.get(0)?,
                file_path: row.get(1)?,
                template_used: row.get(2)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

#[tauri::command]
pub fn upsert_review(
    state: State<AppState>,
    date: String,
    file_path: String,
    template_used: String,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute(
        "INSERT INTO reviews (date, file_path, template_used) VALUES (?1, ?2, ?3)
         ON CONFLICT(date) DO UPDATE SET file_path=?2, template_used=?3",
        rusqlite::params![date, file_path, template_used],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn generate_daily_review(
    state: State<AppState>,
    review_root: String,
) -> Result<String, String> {
    use std::fs;
    use std::path::Path;

    let now = chrono::Local::now();
    let date_str = now.format("%Y-%m-%d").to_string();
    let month_dir = now.format("%Y-%m").to_string();
    let file_name = format!("{}.md", date_str);

    let dir_path = Path::new(&review_root).join(&month_dir);
    let file_path = dir_path.join(&file_name);

    // Check if already exists
    if file_path.exists() {
        return Ok(file_path.to_string_lossy().to_string());
    }

    // Create directory if needed
    fs::create_dir_all(&dir_path).map_err(|e| format!("Failed to create directory: {}", e))?;

    let weekday = now.format("%A").to_string();
    let template = format!(
        "# {} 每日复盘\n\n\
         **日期**: {} ({})\n\n\
         ---\n\n\
         ## 1. 目标达成情况\n\n\
         - [ ] 目标 1\n\
         - [ ] 目标 2\n\
         - [ ] 目标 3\n\n\
         | 今日计划 | 完成情况 |\n\
         |:---|:---:|\n\
         | | ✅ / ⬜ / 🔄 |\n\n\
         ## 2. 问题与反思\n\n\
         > 今天遇到了什么问题？学到了什么？\n\n\
         - \n\n\
         ## 3. 明日规划\n\n\
         1. \n\
         2. \n\
         3. \n\n\
         ---\n\n\
         *由 Personal OS 自动生成*",
        date_str, date_str, weekday
    );

    fs::write(&file_path, &template).map_err(|e| format!("Failed to write file: {}", e))?;

    // Record in DB
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute(
        "INSERT INTO reviews (date, file_path, template_used) VALUES (?1, ?2, 'default') ON CONFLICT(date) DO UPDATE SET file_path=?2, template_used='default'",
        rusqlite::params![date_str, file_path.to_string_lossy().to_string()],
    )
    .map_err(|e| e.to_string())?;

    Ok(file_path.to_string_lossy().to_string())
}

// ═══════════════════════════════════════════════════════════
// SYSTEM / CLI / GIT
// ═══════════════════════════════════════════════════════════

#[derive(Debug, Serialize)]
pub struct CliToolInfo {
    pub name: String,
    pub found: bool,
    pub path: String,
    pub version: Option<String>,
}

#[tauri::command]
pub fn detect_cli_tool(name: String) -> Result<CliToolInfo, String> {
    use std::process::Command;

    let which_cmd = if cfg!(windows) { "where" } else { "which" };

    let path_output = Command::new(which_cmd).arg(&name).output().ok();

    let found = path_output.as_ref().is_some_and(|o| o.status.success());
    let path_str = path_output
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();

    let version = if found {
        Command::new(&name)
            .arg("--version")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    Ok(CliToolInfo {
        name,
        found,
        path: path_str,
        version,
    })
}

#[derive(Debug, Serialize)]
pub struct GitStatus {
    pub branch: String,
    pub changes: i32,
    pub ahead: i32,
    pub behind: i32,
    pub last_commit: String,
}

#[tauri::command]
pub fn git_status(repo_path: String) -> Result<GitStatus, String> {
    use std::process::Command;

    let dir = std::path::Path::new(&repo_path);

    let branch = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(dir)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown".into());

    let changes_output = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(dir)
        .output()
        .ok();
    let changes = changes_output
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().count() as i32)
        .unwrap_or(0);

    let ahead_behind = Command::new("git")
        .args(["rev-list", "--count", "--left-right", "HEAD...@{u}"])
        .current_dir(dir)
        .output()
        .ok()
        .map(|o| {
            let s = String::from_utf8_lossy(&o.stdout).to_string();
            let parts: Vec<&str> = s.trim().split('\t').collect();
            (
                parts.first().and_then(|p| p.parse().ok()).unwrap_or(0),
                parts.get(1).and_then(|p| p.parse().ok()).unwrap_or(0),
            )
        })
        .unwrap_or((0, 0));

    let last_commit = Command::new("git")
        .args(["log", "-1", "--format=%s (%ar)"])
        .current_dir(dir)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "无提交".into());

    Ok(GitStatus {
        branch,
        changes,
        ahead: ahead_behind.0,
        behind: ahead_behind.1,
        last_commit,
    })
}

#[tauri::command]
pub fn git_commit_push(repo_path: String, message: String) -> Result<String, String> {
    use std::process::Command;
    let dir = std::path::Path::new(&repo_path);

    // git add .
    Command::new("git")
        .args(["add", "."])
        .current_dir(dir)
        .output()
        .map_err(|e| format!("git add failed: {}", e))?;

    // git commit -m "message"
    let commit = Command::new("git")
        .args(["commit", "-m", &message])
        .current_dir(dir)
        .output()
        .map_err(|e| format!("git commit failed: {}", e))?;

    if !commit.status.success() {
        let stderr = String::from_utf8_lossy(&commit.stderr);
        // "nothing to commit" is not an error
        if stderr.contains("nothing to commit") {
            return Ok("nothing to commit".into());
        }
        return Err(format!("git commit: {}", stderr));
    }

    // git push
    let push = Command::new("git")
        .args(["push"])
        .current_dir(dir)
        .output()
        .map_err(|e| format!("git push failed: {}", e))?;

    if push.status.success() {
        let out = String::from_utf8_lossy(&push.stdout).to_string();
        Ok(out)
    } else {
        let stderr = String::from_utf8_lossy(&push.stderr).to_string();
        Err(format!("git push: {}", stderr))
    }
}

// ═══════════════════════════════════════════════════════════
// CHAT / AI AGENT
// ═══════════════════════════════════════════════════════════

#[derive(Debug, Serialize)]
pub struct AppContext {
    pub active_module: String,
    pub active_file: Option<String>,
    pub active_project: Option<String>,
    pub git_branch: Option<String>,
    pub platform: String,
}

#[tauri::command]
pub fn get_context(state: State<AppState>) -> Result<AppContext, String> {
    // Read workspace settings from DB for useful context
    let (mut active_module, mut active_project) = ("projects".to_string(), None);
    if let Ok(db) = state.db.lock() {
        if let Ok(v) = db.query_row("SELECT value FROM settings WHERE key='active_module'", [], |r| r.get::<_, String>(0)) {
            active_module = v;
        }
        if let Ok(v) = db.query_row("SELECT value FROM settings WHERE key='active_project'", [], |r| r.get::<_, String>(0)) {
            active_project = Some(v);
        }
    }

    let git_branch = std::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty());

    Ok(AppContext {
        active_module,
        active_file: None,
        active_project,
        git_branch,
        platform: std::env::consts::OS.to_string(),
    })
}

/// Safe whitelist of allowed `/` commands. Each entry is (command_name, description).
/// The chat_execute function routes only whitelisted commands; everything else
/// goes through the natural-language handler.
static ALLOWED_SLASH_COMMANDS: &[(&str, &str)] = &[
    ("help", "显示帮助"),
    ("status", "查看当前状态"),
    ("clear", "清除聊天历史"),
    ("projects", "列出项目"),
    ("review", "生成今日复盘"),
    ("git", "显示 Git 状态"),
    ("sync", "同步状态检查"),
];

#[tauri::command]
pub async fn chat_execute(app: tauri::AppHandle, message: String) -> Result<(), String> {
    // All messages go through the safe NL query handler.
    // External CLI calls (claude/opencode) are handled inside handle_nl_query
    // and only for whitelisted commands — never by shell interpolation.
    handle_nl_query(&app, &message).await
}

async fn handle_nl_query(app: &tauri::AppHandle, message: &str) -> Result<(), String> {
    let msg_lower = message.to_lowercase();

    // ── Check for slash commands ─────────────────────────
    if message.starts_with('/') {
        let cmd = message[1..].trim().to_lowercase();

        // Validate against whitelist
        if !ALLOWED_SLASH_COMMANDS
            .iter()
            .any(|(name, _)| *name == cmd)
        {
            let response = format!(
                "❌ 未知命令: /{}\n\n可用命令:\n{}",
                cmd,
                ALLOWED_SLASH_COMMANDS
                    .iter()
                    .map(|(n, d)| format!("  /{} — {}", n, d))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            emit_response(app, &response).await?;
            return Ok(());
        }

        // Route to whitelisted handler
        match cmd.as_str() {
            "clear" => return Err("CLEAR_CHAT".to_string()),
            "help" => {
                let msg = ALLOWED_SLASH_COMMANDS
                    .iter()
                    .map(|(n, d)| format!("/{} — {}", n, d))
                    .collect::<Vec<_>>()
                    .join("\n");
                emit_response(app, &format!("**可用命令**\n{}", msg)).await?;
            }
            "status" => {
                let msg = format!(
                    "**当前状态**\n📊 SQLite 已连接\n📁 文件系统可用\n🔧 平台: {}",
                    std::env::consts::OS
                );
                emit_response(app, &msg).await?;
            }
            "git" => {
                // Run git status safely — no shell interpolation, arguments array
                let output = std::process::Command::new("git")
                    .args(["status", "--short", "--branch"])
                    .output();
                let text = match output {
                    Ok(o) => String::from_utf8_lossy(&o.stdout).to_string(),
                    Err(e) => format!("git error: {}", e),
                };
                emit_response(app, &text).await?;
            }
            "projects" => {
                emit_response(app, "📋 请切换到「项目计划」模块查看项目列表。").await?;
            }
            "review" => {
                emit_response(app, "📝 请在「每日复盘」模块中点击「生成今日模板」。").await?;
            }
            "sync" => {
                emit_response(app, "✅ 本地数据存储于 SQLite，无需网络同步。").await?;
            }
            _ => {} // unreachable — whitelist checked above
        }
        return Ok(());
    }

    // ── Natural language ────────────────────────────────
    let response: String =
        if msg_lower.contains("hello") || msg_lower.contains("hi") || msg_lower.contains("你好") {
            "你好！我是 Personal OS 的本地 AI Agent。你可以：\n\
         • 输入 `/help` 查看命令列表\n\
         • 切换左侧的 6 个功能模块\n\
         • 使用 Ctrl+K 全局搜索".to_string()
        } else if msg_lower.contains("help") {
            "输入 `/help` 查看所有可用命令。".to_string()
        } else {
            format!(
                "收到: \"{}\"\n\n💡 输入 `/help` 查看可用命令，或直接切换到需要的功能模块。",
                message
            )
        };

    emit_response(app, &response).await?;
    Ok(())
}

/// Safely emit a multi-line response through the chat stream, one line at a time.
async fn emit_response(app: &tauri::AppHandle, text: &str) -> Result<(), String> {
    for line in text.lines() {
        app.emit("chat-stream", line.to_string())
            .map_err(|e| e.to_string())?;
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    Ok(())
}

/// Detect which CLI tools are available
fn detect_available_cli() -> Option<String> {
    let tools = ["claude", "opencode", "llama", "ollama"];
    for tool in &tools {
        let status = std::process::Command::new(if cfg!(windows) { "where" } else { "which" })
            .arg(tool)
            .output();
        if let Ok(output) = status {
            if output.status.success() {
                return Some(tool.to_string());
            }
        }
    }
    None
}

#[tauri::command]
pub fn get_setting(state: State<AppState>, key: String) -> Result<String, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.query_row(
        "SELECT value FROM settings WHERE key=?1",
        rusqlite::params![key],
        |row| row.get(0),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_setting(state: State<AppState>, key: String, value: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=?2",
        rusqlite::params![key, value],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

// ═══════════════════════════════════════════════════════════
// SKILL SCAN & CLONE
// ═══════════════════════════════════════════════════════════

#[tauri::command]
pub fn scan_skills_directory(
    state: State<AppState>,
    dir_path: String,
) -> Result<Vec<Skill>, String> {
    let path = std::path::Path::new(&dir_path);
    if !path.exists() {
        return Err(format!("Directory does not exist: {}", dir_path));
    }

    let mut scanned: Vec<Skill> = Vec::new();
    let entries = walk_dir_for_md(path, 0)?;

    for entry in &entries {
        // Read file
        let content = std::fs::read_to_string(&entry.path)
            .map_err(|e| format!("Failed to read '{}': {}", entry.path, e))?;

        // Parse frontmatter
        let (fm_json, _body) = crate::fs::parse_frontmatter_internal(&content);
        let fm: serde_json::Value =
            serde_json::from_str(&fm_json).unwrap_or(serde_json::Value::Null);

        let title = fm
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("Untitled Skill")
            .to_string();
        let excerpt = fm
            .get("excerpt")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let tags_raw = fm.get("tags").and_then(|v| v.as_str()).unwrap_or("");
        let tags = if tags_raw.is_empty() {
            "[]".to_string()
        } else {
            let parts: Vec<&str> = tags_raw
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect();
            serde_json::to_string(&parts).unwrap_or_else(|_| "[]".to_string())
        };

        // Upsert into DB
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let id = entry
            .path
            .replace(&dir_path, "")
            .trim_matches(std::path::MAIN_SEPARATOR)
            .replace(std::path::MAIN_SEPARATOR, "_");
        let now = crate::commands::now_str();

        db.execute(
            "INSERT INTO skills (id, title, excerpt, tags, file_path, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET title=?2, excerpt=?3, tags=?4, updated_at=?6",
            rusqlite::params![id, title, excerpt, tags, entry.path, now],
        ).map_err(|e| e.to_string())?;

        scanned.push(Skill {
            id,
            title,
            excerpt,
            tags,
            file_path: entry.path.clone(),
        });
    }

    Ok(scanned)
}

#[tauri::command]
pub fn git_clone_skills(url: String, target_dir: String) -> Result<String, String> {
    use std::process::Command;

    let output = Command::new("git")
        .args(["clone", &url, &target_dir])
        .output()
        .map_err(|e| format!("Failed to run git clone: {}", e))?;

    if output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        Ok(stdout)
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        Err(format!("git clone failed: {}", stderr))
    }
}

/// Internal file entry for scanning
struct MdEntry {
    path: String,
}

fn walk_dir_for_md(dir: &std::path::Path, depth: u32) -> Result<Vec<MdEntry>, String> {
    if depth > 4 {
        return Ok(vec![]); // limit recursion depth
    }
    let mut results = Vec::new();
    let read_dir = std::fs::read_dir(dir).map_err(|e| format!("Cannot read dir: {}", e))?;

    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let sub = walk_dir_for_md(&path, depth + 1)?;
            results.extend(sub);
        } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
            results.push(MdEntry {
                path: path.to_string_lossy().to_string(),
            });
        }
    }
    Ok(results)
}
// ═══════════════════════════════════════════════════════════

#[derive(Debug, Serialize)]
pub struct GlobalSearchHit {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub category: String, // "project" | "task" | "skill"
}

// ═══════════════════════════════════════════════════════════
// BACKLINKS ([[page]] references)
// ═══════════════════════════════════════════════════════════

#[derive(Debug, Serialize)]
pub struct Backlink {
    pub source_file: String,
    pub context: String,
}

#[tauri::command]
pub fn find_backlinks(
    _state: State<AppState>,
    page_name: String,
    workspace_root: String,
) -> Result<Vec<Backlink>, String> {
    let root = std::path::Path::new(&workspace_root);
    if !root.exists() {
        return Ok(vec![]);
    }

    let pattern = format!("[[{}]]", page_name);
    let pattern_alt = format!("[[{}|", page_name);
    let mut results = Vec::new();

    let entries =
        crate::commands::walk_dir_for_md(root, 0).map_err(|e| format!("Walk error: {}", e))?;

    for entry in &entries {
        if entry.path.contains(&page_name) {
            let fname = std::path::Path::new(&entry.path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            if fname == page_name {
                continue;
            }
        }

        let content = match std::fs::read_to_string(&entry.path) {
            Ok(c) => c,
            Err(_) => continue,
        };

        let mut search_start = 0;
        while let Some(pos) = content[search_start..].find(&pattern).or_else(|| {
            if search_start < content.len() {
                content[search_start..].find(&pattern_alt)
            } else {
                None
            }
        }) {
            let abs_pos = search_start + pos;
            let ctx_start = if abs_pos > 20 { abs_pos - 20 } else { 0 };
            let ctx_end = (abs_pos + pattern.len() + 20).min(content.len());
            let context = &content[ctx_start..ctx_end];
            let context = context.replace('\n', " ");

            results.push(Backlink {
                source_file: entry.path.clone(),
                context,
            });
            search_start = abs_pos + 1;
        }
    }

    Ok(results)
}

// ═══════════════════════════════════════════════════════════
// GLOBAL SEARCH
// ═══════════════════════════════════════════════════════════

#[tauri::command]
pub fn global_search(
    state: State<AppState>,
    query: String,
) -> Result<Vec<GlobalSearchHit>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let q = format!("%{}%", query);
    let mut results: Vec<GlobalSearchHit> = Vec::new();

    // Search projects
    if let Ok(mut stmt) = db.prepare(
        "SELECT id, title, description FROM projects WHERE title LIKE ?1 OR description LIKE ?1 LIMIT 10",
    ) {
        if let Ok(rows) = stmt.query_map(rusqlite::params![&q], |row| {
            Ok(GlobalSearchHit {
                id: row.get::<_, String>(0)?,
                title: row.get::<_, String>(1)?,
                subtitle: row.get::<_, String>(2)?,
                category: "project".into(),
            })
        }) {
            for row in rows.flatten() {
                results.push(row);
            }
        }
    }

    // Search task_subs
    if let Ok(mut stmt) = db.prepare(
        "SELECT ts.id, ts.title, tm.title FROM task_subs ts
         JOIN task_mains tm ON ts.main_id = tm.id
         WHERE ts.title LIKE ?1 LIMIT 10",
    ) {
        if let Ok(rows) = stmt.query_map(rusqlite::params![&q], |row| {
            Ok(GlobalSearchHit {
                id: row.get::<_, String>(0)?,
                title: row.get::<_, String>(1)?,
                subtitle: format!("所属: {}", row.get::<_, String>(2)?),
                category: "task".into(),
            })
        }) {
            for row in rows.flatten() {
                results.push(row);
            }
        }
    }

    // Search skills
    if let Ok(mut stmt) = db.prepare(
        "SELECT id, title, excerpt FROM skills WHERE title LIKE ?1 OR excerpt LIKE ?1 LIMIT 10",
    ) {
        if let Ok(rows) = stmt.query_map(rusqlite::params![&q], |row| {
            Ok(GlobalSearchHit {
                id: row.get::<_, String>(0)?,
                title: row.get::<_, String>(1)?,
                subtitle: row.get::<_, String>(2)?,
                category: "skill".into(),
            })
        }) {
            for row in rows.flatten() {
                results.push(row);
            }
        }
    }

    Ok(results)
}
