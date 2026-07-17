// Global search and backlink Tauri commands.

use crate::db::AppState;
use serde::Serialize;
use tauri::State;

// ═══════ GLOBAL SEARCH ═══════

#[derive(Debug, Serialize)]
pub struct GlobalSearchHit {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub category: String,
}

/// Cross-table LIKE search: projects, task subs (joined with their main),
/// and skills. Each source contributes at most 10 hits.
#[tauri::command]
pub fn global_search(
    state: State<AppState>,
    query: String,
) -> Result<Vec<GlobalSearchHit>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[search] global_search db lock failed: query={} error={}",
            query,
            e
        );
        e.to_string()
    })?;
    let esc = query
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let q = format!("%{}%", esc);
    let mut results: Vec<GlobalSearchHit> = Vec::new();
    if let Ok(mut stmt) = db.prepare("SELECT id, title, description FROM projects WHERE title LIKE ?1 ESCAPE '\\' OR description LIKE ?1 ESCAPE '\\' LIMIT 10") {
        match stmt.query_map(rusqlite::params![&q], |row| { Ok(GlobalSearchHit { id: row.get::<_,String>(0)?, title: row.get(1)?, subtitle: row.get(2)?, category: "project".into() }) }) {
            Ok(rows) => for row in rows.flatten() { results.push(row); },
            Err(e) => log::warn!("[search] global_search query projects failed: query={} error={}", query, e),
        }
    } else {
        log::warn!("[search] global_search prepare projects failed: query={}", query);
    }
    if let Ok(mut stmt) = db.prepare("SELECT ts.id, ts.title, tm.title FROM task_subs ts JOIN task_mains tm ON ts.main_id = tm.id WHERE ts.title LIKE ?1 ESCAPE '\\' LIMIT 10") {
        match stmt.query_map(rusqlite::params![&q], |row| { Ok(GlobalSearchHit { id: row.get::<_,String>(0)?, title: row.get(1)?, subtitle: format!("belongs to: {}", row.get::<_,String>(2)?), category: "task".into() }) }) {
            Ok(rows) => for row in rows.flatten() { results.push(row); },
            Err(e) => log::warn!("[search] global_search query task_subs failed: query={} error={}", query, e),
        }
    } else {
        log::warn!("[search] global_search prepare task_subs failed: query={}", query);
    }
    if let Ok(mut stmt) = db.prepare(
        "SELECT id, title, excerpt FROM skills WHERE title LIKE ?1 ESCAPE '\\' OR excerpt LIKE ?1 ESCAPE '\\' LIMIT 10",
    ) {
        match stmt.query_map(rusqlite::params![&q], |row| {
            Ok(GlobalSearchHit {
                id: row.get::<_, String>(0)?,
                title: row.get(1)?,
                subtitle: row.get(2)?,
                category: "skill".into(),
            })
        }) {
            Ok(rows) => for row in rows.flatten() { results.push(row); },
            Err(e) => log::warn!("[search] global_search query skills failed: query={} error={}", query, e),
        }
    } else {
        log::warn!("[search] global_search prepare skills failed: query={}", query);
    }
    Ok(results)
}
