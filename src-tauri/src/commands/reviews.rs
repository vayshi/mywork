// Daily review Tauri commands.

use super::Review;
use crate::db::AppState;
use tauri::State;

// ═══════ REVIEWS ═══════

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
    db.execute("INSERT INTO reviews (date, file_path, template_used) VALUES (?1, ?2, ?3) ON CONFLICT(date) DO UPDATE SET file_path=?2, template_used=?3", rusqlite::params![date, file_path, template_used]).map_err(|e| e.to_string())?;
    Ok(())
}

/// Create today's review markdown file from a built-in template if it does
/// not yet exist. Records the file path in the `reviews` table.
#[tauri::command]
pub fn generate_daily_review(
    state: State<AppState>,
    review_root: String,
) -> Result<String, String> {
    let now = chrono::Local::now();
    let date_str = now.format("%Y-%m-%d").to_string();
    let month_dir = now.format("%Y-%m").to_string();
    let file_name = format!("{}.md", date_str);
    let dir_path = std::path::Path::new(&review_root).join(&month_dir);
    let file_path = dir_path.join(&file_name);
    if file_path.exists() {
        return Ok(file_path.to_string_lossy().to_string());
    }
    std::fs::create_dir_all(&dir_path).map_err(|e| format!("Failed to create directory: {}", e))?;
    let weekday = now.format("%A").to_string();
    let template = format!("# {} 每日复盘\n\n**日期**: {} ({})\n\n---\n\n## 1. 目标达成情况\n\n- [ ]\n- [ ]\n\n## 2. 问题与反思\n\n> \n\n## 3. 明日规划\n\n1. \n2. \n\n---\n*由 Personal OS 自动生成*", date_str, date_str, weekday);
    std::fs::write(&file_path, &template).map_err(|e| format!("Failed to write file: {}", e))?;
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute("INSERT INTO reviews (date, file_path, template_used) VALUES (?1, ?2, 'default') ON CONFLICT(date) DO UPDATE SET file_path=?2, template_used='default'", rusqlite::params![date_str, file_path.to_string_lossy().to_string()]).map_err(|e| e.to_string())?;
    Ok(file_path.to_string_lossy().to_string())
}
