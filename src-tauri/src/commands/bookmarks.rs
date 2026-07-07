// Bookmark Tauri commands and the `open_external_url` helper.

use super::{new_id, Bookmark};
use crate::db::AppState;
use tauri::State;

// ═══════ BOOKMARKS ═══════

#[tauri::command]
pub fn get_bookmarks(state: State<AppState>) -> Result<Vec<Bookmark>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db.prepare("SELECT id, category, title, url, sort_order FROM bookmarks ORDER BY category, sort_order").map_err(|e| e.to_string())?;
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

/// Open a URL in the user's default system handler.
#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    open::that(&url).map_err(|e| format!("Failed to open URL: {}", e))
}
