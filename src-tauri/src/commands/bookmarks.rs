// Bookmark Tauri commands: 书签 CRUD / 搜索 / AI 标签 / AI 摘要 / 外链打开。
//
// 数据模型扩展参考 linkding / Karakeep，使书签可被应用内 AI 通过 kb_fts 检索：
// - tags: JSON 数组字符串（与 task_subs.tags 同模式，DRY）
// - ai_summary: LLM 生成的网页摘要，避免点开即可预览要点
// - favorite / archived: 收藏与归档状态
// - kb_fts 集成：rebuild_kb_index 与单条 upsertBookmarkFts 双向维护

use super::{new_id, Bookmark};
use crate::agent::call_ai_text;
use crate::db::AppState;
use rusqlite::params;
use tauri::State;

/// 把单个书签写入 kb_fts（先删后插，保证幂等）。
fn upsert_bookmark_fts(conn: &rusqlite::Connection, b: &Bookmark) -> Result<(), String> {
    conn.execute(
        "DELETE FROM kb_fts WHERE source_type='bookmark' AND source_id=?1",
        params![b.id],
    )
    .map_err(|e| {
        log::error!(
            "[bookmarks] upsert_bookmark_fts delete failed: id={} error={}",
            b.id,
            e
        );
        e.to_string()
    })?;
    // body = title + url + description + tags + notes + ai_summary 拼接，提升检索召回
    let tags_plain = strip_json_array(&b.tags);
    let body = format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        b.title, b.url, b.description, tags_plain, b.notes, b.ai_summary
    );
    conn.execute(
        "INSERT INTO kb_fts(source_type, source_id, title, body, project_id) \
         VALUES ('bookmark', ?1, ?2, ?3, NULL)",
        params![b.id, b.title, body],
    )
    .map_err(|e| {
        log::error!(
            "[bookmarks] upsert_bookmark_fts insert failed: id={} error={}",
            b.id,
            e
        );
        e.to_string()
    })?;
    Ok(())
}

/// 从 JSON 数组字符串里提取纯文本（用于 FTS 索引与显示）。
fn strip_json_array(s: &str) -> String {
    serde_json::from_str::<Vec<String>>(s)
        .unwrap_or_default()
        .join(" ")
}

/// 从数据库行构造 Bookmark（统一映射，避免重复）。
fn row_to_bookmark(row: &rusqlite::Row) -> rusqlite::Result<Bookmark> {
    Ok(Bookmark {
        id: row.get(0)?,
        category: row.get(1)?,
        title: row.get(2)?,
        url: row.get(3)?,
        sort_order: row.get(4)?,
        description: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
        tags: row
            .get::<_, Option<String>>(6)?
            .unwrap_or_else(|| "[]".to_string()),
        notes: row.get::<_, Option<String>>(7)?.unwrap_or_default(),
        ai_summary: row.get::<_, Option<String>>(8)?.unwrap_or_default(),
        favorite: row.get::<_, Option<i32>>(9)?.unwrap_or(0),
        archived: row.get::<_, Option<i32>>(10)?.unwrap_or(0),
        created_at: row.get::<_, Option<String>>(11)?.unwrap_or_default(),
        updated_at: row.get::<_, Option<String>>(12)?.unwrap_or_default(),
    })
}

const BOOKMARK_SELECT: &str = "SELECT id, category, title, url, sort_order, \
     description, tags, notes, ai_summary, favorite, archived, created_at, updated_at \
     FROM bookmarks";

// ═══════ BOOKMARKS CRUD ═══════

/// 列出所有未归档书签（按 category、sort_order 排序）。
#[tauri::command]
pub fn get_bookmarks(state: State<AppState>) -> Result<Vec<Bookmark>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[bookmarks] get_bookmarks lock failed: error={}", e);
        e.to_string()
    })?;
    let mut stmt = db
        .prepare(&format!(
            "{BOOKMARK_SELECT} WHERE archived=0 ORDER BY category, sort_order"
        ))
        .map_err(|e| {
            log::error!("[bookmarks] get_bookmarks prepare failed: error={}", e);
            e.to_string()
        })?;
    let rows = stmt
        .query_map([], row_to_bookmark)
        .map_err(|e| {
            log::error!("[bookmarks] get_bookmarks query_map failed: error={}", e);
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 获取单个书签（含归档）。
#[tauri::command]
pub fn get_bookmark(state: State<AppState>, id: String) -> Result<Bookmark, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[bookmarks] get_bookmark lock failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })?;
    let mut stmt = db
        .prepare(&format!("{BOOKMARK_SELECT} WHERE id=?1"))
        .map_err(|e| {
            log::error!(
                "[bookmarks] get_bookmark prepare failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    stmt.query_row(params![id], row_to_bookmark).map_err(|e| {
        log::error!(
            "[bookmarks] get_bookmark query failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })
}

/// 列出所有归档书签。
#[tauri::command]
pub fn get_archived_bookmarks(state: State<AppState>) -> Result<Vec<Bookmark>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[bookmarks] get_archived_bookmarks lock failed: error={}",
            e
        );
        e.to_string()
    })?;
    let mut stmt = db
        .prepare(&format!(
            "{BOOKMARK_SELECT} WHERE archived=1 ORDER BY updated_at DESC"
        ))
        .map_err(|e| {
            log::error!(
                "[bookmarks] get_archived_bookmarks prepare failed: error={}",
                e
            );
            e.to_string()
        })?;
    let rows = stmt
        .query_map([], row_to_bookmark)
        .map_err(|e| {
            log::error!(
                "[bookmarks] get_archived_bookmarks query_map failed: error={}",
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 列出收藏书签。
#[tauri::command]
pub fn get_favorite_bookmarks(state: State<AppState>) -> Result<Vec<Bookmark>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[bookmarks] get_favorite_bookmarks lock failed: error={}",
            e
        );
        e.to_string()
    })?;
    let mut stmt = db
        .prepare(&format!(
            "{BOOKMARK_SELECT} WHERE favorite=1 AND archived=0 ORDER BY updated_at DESC"
        ))
        .map_err(|e| {
            log::error!(
                "[bookmarks] get_favorite_bookmarks prepare failed: error={}",
                e
            );
            e.to_string()
        })?;
    let rows = stmt
        .query_map([], row_to_bookmark)
        .map_err(|e| {
            log::error!(
                "[bookmarks] get_favorite_bookmarks query_map failed: error={}",
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 创建书签（含可选描述/标签）。
#[tauri::command]
pub fn create_bookmark(
    state: State<AppState>,
    category: String,
    title: String,
    url: String,
    description: Option<String>,
    tags: Option<Vec<String>>,
) -> Result<Bookmark, String> {
    let start = std::time::Instant::now();
    log::info!(
        "[bookmarks] create_bookmark: start title={} category={}",
        title,
        category
    );
    let id = new_id();
    let desc = description.unwrap_or_default();
    let tags_json =
        serde_json::to_string(&tags.unwrap_or_default()).unwrap_or_else(|_| "[]".into());
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[bookmarks] create_bookmark lock failed: duration_ms={} title={} error={}",
            start.elapsed().as_millis(),
            title,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "INSERT INTO bookmarks (id, category, title, url, sort_order, description, tags, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6, datetime('now'), datetime('now'))",
        params![id, category, title, url, desc, tags_json],
    )
    .map_err(|e| {
        log::error!(
            "[bookmarks] create_bookmark db failed: duration_ms={} title={} error={}",
            start.elapsed().as_millis(),
            title,
            e
        );
        e.to_string()
    })?;
    let now = db
        .query_row(
            "SELECT created_at, updated_at FROM bookmarks WHERE id=?1",
            params![id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .map_err(|e| {
            log::error!(
                "[bookmarks] create_bookmark query now failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    let bookmark = Bookmark {
        id: id.clone(),
        category,
        title,
        url,
        sort_order: 0,
        description: desc,
        tags: tags_json,
        notes: String::new(),
        ai_summary: String::new(),
        favorite: 0,
        archived: 0,
        created_at: now.0,
        updated_at: now.1,
    };
    upsert_bookmark_fts(&db, &bookmark)?;
    log::info!(
        "[bookmarks] create_bookmark: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(bookmark)
}

/// 更新书签核心字段（title/url/category/description/tags）。
#[tauri::command]
pub fn update_bookmark(
    state: State<AppState>,
    id: String,
    category: String,
    title: String,
    url: String,
    description: Option<String>,
    tags: Option<Vec<String>>,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!(
        "[bookmarks] update_bookmark: start id={} title={}",
        id,
        title
    );
    let desc = description.unwrap_or_default();
    let tags_json =
        serde_json::to_string(&tags.unwrap_or_default()).unwrap_or_else(|_| "[]".into());
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[bookmarks] update_bookmark lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "UPDATE bookmarks SET category=?1, title=?2, url=?3, description=?4, tags=?5, \
         updated_at=datetime('now') WHERE id=?6",
        params![category, title, url, desc, tags_json, id],
    )
    .map_err(|e| {
        log::error!(
            "[bookmarks] update_bookmark db failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    // 同步 FTS：读回完整行再 upsert
    let mut stmt = db
        .prepare(&format!("{BOOKMARK_SELECT} WHERE id=?1"))
        .map_err(|e| {
            log::error!(
                "[bookmarks] update_bookmark prepare select failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    let b = stmt.query_row(params![id], row_to_bookmark).map_err(|e| {
        log::error!(
            "[bookmarks] update_bookmark query failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    upsert_bookmark_fts(&db, &b)?;
    log::info!(
        "[bookmarks] update_bookmark: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 更新书签笔记（用户私有备注）。
#[tauri::command]
pub fn update_bookmark_notes(
    state: State<AppState>,
    id: String,
    notes: String,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[bookmarks] update_bookmark_notes: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[bookmarks] update_bookmark_notes lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "UPDATE bookmarks SET notes=?1, updated_at=datetime('now') WHERE id=?2",
        params![notes, id],
    )
    .map_err(|e| {
        log::error!(
            "[bookmarks] update_bookmark_notes db failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    let mut stmt = db
        .prepare(&format!("{BOOKMARK_SELECT} WHERE id=?1"))
        .map_err(|e| {
            log::error!(
                "[bookmarks] update_bookmark_notes prepare select failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    let b = stmt.query_row(params![id], row_to_bookmark).map_err(|e| {
        log::error!(
            "[bookmarks] update_bookmark_notes query failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    upsert_bookmark_fts(&db, &b)?;
    log::info!(
        "[bookmarks] update_bookmark_notes: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 切换收藏状态。
#[tauri::command]
pub fn toggle_bookmark_favorite(state: State<AppState>, id: String) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[bookmarks] toggle_bookmark_favorite: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[bookmarks] toggle_bookmark_favorite lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "UPDATE bookmarks SET favorite = CASE WHEN favorite=1 THEN 0 ELSE 1 END, \
         updated_at=datetime('now') WHERE id=?1",
        params![id],
    )
    .map_err(|e| {
        log::error!(
            "[bookmarks] toggle_bookmark_favorite db failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    log::info!(
        "[bookmarks] toggle_bookmark_favorite: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 切换归档状态。
#[tauri::command]
pub fn toggle_bookmark_archived(state: State<AppState>, id: String) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[bookmarks] toggle_bookmark_archived: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[bookmarks] toggle_bookmark_archived lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "UPDATE bookmarks SET archived = CASE WHEN archived=1 THEN 0 ELSE 1 END, \
         updated_at=datetime('now') WHERE id=?1",
        params![id],
    )
    .map_err(|e| {
        log::error!(
            "[bookmarks] toggle_bookmark_archived db failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    // 归档时从 FTS 移除；取消归档时重新加入
    let archived: i32 = db
        .query_row(
            "SELECT archived FROM bookmarks WHERE id=?1",
            params![id],
            |r| r.get(0),
        )
        .map_err(|e| {
            log::error!(
                "[bookmarks] toggle_bookmark_archived query archived failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    if archived == 1 {
        db.execute(
            "DELETE FROM kb_fts WHERE source_type='bookmark' AND source_id=?1",
            params![id],
        )
        .map_err(|e| {
            log::error!(
                "[bookmarks] toggle_bookmark_archived delete fts failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    } else {
        let mut stmt = db
            .prepare(&format!("{BOOKMARK_SELECT} WHERE id=?1"))
            .map_err(|e| {
                log::error!(
                    "[bookmarks] toggle_bookmark_archived prepare select failed: duration_ms={} id={} error={}",
                    start.elapsed().as_millis(),
                    id,
                    e
                );
                e.to_string()
            })?;
        let b = stmt.query_row(params![id], row_to_bookmark).map_err(|e| {
            log::error!(
                "[bookmarks] toggle_bookmark_archived query failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
        upsert_bookmark_fts(&db, &b)?;
    }
    log::info!(
        "[bookmarks] toggle_bookmark_archived: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 删除书签（同时清理 FTS）。
#[tauri::command]
pub fn delete_bookmark(state: State<AppState>, id: String) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[bookmarks] delete_bookmark: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[bookmarks] delete_bookmark lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute("DELETE FROM bookmarks WHERE id=?1", params![id])
        .map_err(|e| {
            log::error!(
                "[bookmarks] delete_bookmark db failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    db.execute(
        "DELETE FROM kb_fts WHERE source_type='bookmark' AND source_id=?1",
        params![id],
    )
    .map_err(|e| {
        log::error!(
            "[bookmarks] delete_bookmark delete fts failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    log::info!(
        "[bookmarks] delete_bookmark: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

// ═══════ 搜索 ═══════

/// 书签搜索：FTS5 主路径 + 短查询 LIKE 回退（与 knowledge.rs 同模式）。
/// 返回匹配书签列表（不含归档）。
#[tauri::command]
pub fn search_bookmarks(state: State<AppState>, query: String) -> Result<Vec<Bookmark>, String> {
    let q = query.trim();
    if q.is_empty() {
        return get_bookmarks(state);
    }
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[bookmarks] search_bookmarks lock failed: query={} error={}",
            q,
            e
        );
        e.to_string()
    })?;

    // 主路径：FTS5 trigram（≥3 字符效果好）
    if q.chars().count() >= 3 {
        let safe = format!("\"{}\"", q.replace(['"', '\\'], ""));
        let mut stmt = db
            .prepare(
                "SELECT b.id, b.category, b.title, b.url, b.sort_order, \
                 b.description, b.tags, b.notes, b.ai_summary, b.favorite, b.archived, \
                 b.created_at, b.updated_at \
                 FROM kb_fts f JOIN bookmarks b ON b.id = f.source_id \
                 WHERE f.source_type='bookmark' AND f.kb_fts MATCH ?1 AND b.archived=0 \
                 ORDER BY rank",
            )
            .map_err(|e| {
                log::error!(
                    "[bookmarks] search_bookmarks prepare fts failed: query={} error={}",
                    q,
                    e
                );
                e.to_string()
            })?;
        let rows: Vec<Bookmark> = stmt
            .query_map(params![safe], row_to_bookmark)
            .map_err(|e| {
                log::error!(
                    "[bookmarks] search_bookmarks fts query failed: query={} error={}",
                    q,
                    e
                );
                e.to_string()
            })?
            .filter_map(|r| r.ok())
            .collect();
        if !rows.is_empty() {
            return Ok(rows);
        }
    }

    // 回退：LIKE 扫描（处理短查询与无命中）
    let esc = q
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let like_pat = format!("%{esc}%");
    let mut stmt = db
        .prepare(&format!(
            "{BOOKMARK_SELECT} WHERE archived=0 AND \
             (title LIKE ?1 ESCAPE '\\' OR url LIKE ?1 ESCAPE '\\' \
              OR description LIKE ?1 ESCAPE '\\' OR tags LIKE ?1 ESCAPE '\\' \
              OR notes LIKE ?1 ESCAPE '\\' OR ai_summary LIKE ?1 ESCAPE '\\') \
             ORDER BY category, sort_order"
        ))
        .map_err(|e| {
            log::error!(
                "[bookmarks] search_bookmarks prepare like failed: query={} error={}",
                q,
                e
            );
            e.to_string()
        })?;
    let rows = stmt
        .query_map(params![like_pat], row_to_bookmark)
        .map_err(|e| {
            log::error!(
                "[bookmarks] search_bookmarks like query failed: query={} error={}",
                q,
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

// ═══════ AI 能力 ═══════

/// AI 自动打标签：基于 title + url + description 生成 3-5 个标签。
/// 复用 adapter 层 provider（spawn_blocking 模式，与 plan.rs 一致）。
#[tauri::command]
pub async fn ai_tag_bookmark(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<String>, String> {
    log::info!("[bookmarks] ai_tag_bookmark: id={}", id);
    let bookmark = {
        let db = state.db.lock().map_err(|e| {
            log::error!(
                "[bookmarks] ai_tag_bookmark lock failed (read): id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
        let mut stmt = db
            .prepare(&format!("{BOOKMARK_SELECT} WHERE id=?1"))
            .map_err(|e| {
                log::error!(
                    "[bookmarks] ai_tag_bookmark prepare failed (read): id={} error={}",
                    id,
                    e
                );
                e.to_string()
            })?;
        stmt.query_row(params![id], row_to_bookmark).map_err(|e| {
            log::error!(
                "[bookmarks] ai_tag_bookmark query failed (read): id={} error={}",
                id,
                e
            );
            e.to_string()
        })?
    };
    let prompt = format!(
        "你是一个书签分类助手。请为以下书签生成 3-5 个简洁的中文/英文标签，每行一个，不要编号、不要解释。\n\n\
         标题：{}\nURL：{}\n描述：{}\n\n\
         要求：\n\
         - 标签 2-6 字符\n\
         - 优先技术领域、主题、用途\n\
         - 避免与已有分类重复\n\
         仅输出标签列表，每行一个。",
        bookmark.title,
        bookmark.url,
        if bookmark.description.is_empty() {
            "（无）"
        } else {
            &bookmark.description
        }
    );
    let raw = call_ai_text(&state, &prompt, None, None)
        .await
        .map_err(|e| {
            log::error!(
                "[bookmarks] ai_tag_bookmark call_ai_text failed: id={} error={}",
                id,
                e
            );
            e
        })?;
    let tags: Vec<String> = raw
        .lines()
        .map(|l| {
            l.trim()
                .trim_start_matches('-')
                .trim_start_matches('•')
                .trim()
                .to_string()
        })
        .filter(|l| !l.is_empty() && l.len() <= 30)
        .take(8)
        .collect();
    if tags.is_empty() {
        log::error!("[bookmarks] ai_tag_bookmark no valid tags: id={}", id);
        return Err("AI 未返回有效标签".to_string());
    }
    let tags_json = serde_json::to_string(&tags).map_err(|e| {
        log::error!(
            "[bookmarks] ai_tag_bookmark serialize tags failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })?;
    {
        let db = state.db.lock().map_err(|e| {
            log::error!(
                "[bookmarks] ai_tag_bookmark lock failed (write): id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
        db.execute(
            "UPDATE bookmarks SET tags=?1, updated_at=datetime('now') WHERE id=?2",
            params![tags_json, id],
        )
        .map_err(|e| {
            log::error!(
                "[bookmarks] ai_tag_bookmark db failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
        let mut stmt = db
            .prepare(&format!("{BOOKMARK_SELECT} WHERE id=?1"))
            .map_err(|e| {
                log::error!(
                    "[bookmarks] ai_tag_bookmark prepare failed (write): id={} error={}",
                    id,
                    e
                );
                e.to_string()
            })?;
        let b = stmt.query_row(params![id], row_to_bookmark).map_err(|e| {
            log::error!(
                "[bookmarks] ai_tag_bookmark query failed (write): id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
        upsert_bookmark_fts(&db, &b)?;
    }
    Ok(tags)
}

/// AI 生成摘要：基于 title + url + description + notes 生成 2-3 句中文摘要。
#[tauri::command]
pub async fn ai_summarize_bookmark(
    state: State<'_, AppState>,
    id: String,
) -> Result<String, String> {
    log::info!("[bookmarks] ai_summarize_bookmark: id={}", id);
    let bookmark = {
        let db = state.db.lock().map_err(|e| {
            log::error!(
                "[bookmarks] ai_summarize_bookmark lock failed (read): id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
        let mut stmt = db
            .prepare(&format!("{BOOKMARK_SELECT} WHERE id=?1"))
            .map_err(|e| {
                log::error!(
                    "[bookmarks] ai_summarize_bookmark prepare failed (read): id={} error={}",
                    id,
                    e
                );
                e.to_string()
            })?;
        stmt.query_row(params![id], row_to_bookmark).map_err(|e| {
            log::error!(
                "[bookmarks] ai_summarize_bookmark query failed (read): id={} error={}",
                id,
                e
            );
            e.to_string()
        })?
    };
    let prompt = format!(
        "请为以下书签生成 2-3 句中文摘要，概括其主题与价值。\n\n\
         标题：{}\nURL：{}\n描述：{}\n笔记：{}\n\n\
         要求：\n\
         - 直接输出摘要正文，不要标题、编号、解释\n\
         - 不超过 150 字\n\
         - 客观陈述，不要营销口吻",
        bookmark.title,
        bookmark.url,
        if bookmark.description.is_empty() {
            "（无）"
        } else {
            &bookmark.description
        },
        if bookmark.notes.is_empty() {
            "（无）"
        } else {
            &bookmark.notes
        }
    );
    let raw = call_ai_text(&state, &prompt, None, None)
        .await
        .map_err(|e| {
            log::error!(
                "[bookmarks] ai_summarize_bookmark call_ai_text failed: id={} error={}",
                id,
                e
            );
            e
        })?;
    if raw.trim().is_empty() {
        log::error!("[bookmarks] ai_summarize_bookmark empty summary: id={}", id);
        return Err("AI 未返回有效摘要".to_string());
    }
    let summary = raw.trim().to_string();
    {
        let db = state.db.lock().map_err(|e| {
            log::error!(
                "[bookmarks] ai_summarize_bookmark lock failed (write): id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
        db.execute(
            "UPDATE bookmarks SET ai_summary=?1, updated_at=datetime('now') WHERE id=?2",
            params![summary, id],
        )
        .map_err(|e| {
            log::error!(
                "[bookmarks] ai_summarize_bookmark db failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
        let mut stmt = db
            .prepare(&format!("{BOOKMARK_SELECT} WHERE id=?1"))
            .map_err(|e| {
                log::error!(
                    "[bookmarks] ai_summarize_bookmark prepare failed (write): id={} error={}",
                    id,
                    e
                );
                e.to_string()
            })?;
        let b = stmt.query_row(params![id], row_to_bookmark).map_err(|e| {
            log::error!(
                "[bookmarks] ai_summarize_bookmark query failed (write): id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
        upsert_bookmark_fts(&db, &b)?;
    }
    Ok(summary)
}

// ═══════ 外链 ═══════

/// 用系统默认浏览器打开 URL（仅允许 http/https 协议）。
#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    let lower = url.to_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        log::error!(
            "[bookmarks] open_external_url rejected protocol: url={}",
            url
        );
        return Err(format!("仅允许打开 http/https 链接，拒绝: {}", url));
    }
    open::that(&url).map_err(|e| {
        log::error!(
            "[bookmarks] open_external_url failed: url={} error={}",
            url,
            e
        );
        format!("Failed to open URL: {}", e)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 验证 javascript: 协议被拒绝，防止 XSS 注入
    #[test]
    fn test_open_external_url_rejects_javascript() {
        let result = open_external_url("javascript:alert(1)".to_string());
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("仅允许打开 http/https"));
    }

    /// 验证 file: 协议被拒绝，防止本地文件读取
    #[test]
    fn test_open_external_url_rejects_file_protocol() {
        let result = open_external_url("file:///etc/passwd".to_string());
        assert!(result.is_err());
    }

    /// 验证 vbscript: 协议被拒绝（Windows 旧版 IE 攻击向量）
    #[test]
    fn test_open_external_url_rejects_vbscript() {
        let result = open_external_url("vbscript:msgbox(1)".to_string());
        assert!(result.is_err());
    }

    /// 验证 https 协议通过校验（不实际打开浏览器，仅校验协议白名单）
    #[test]
    fn test_open_external_url_allows_https() {
        let url = "https://github.com".to_string();
        let result = open_external_url(url);
        // 接受成功或非协议错误（如浏览器不可用）
        if let Err(e) = &result {
            assert!(!e.contains("仅允许打开"), "不应拒绝 https: {}", e);
        }
    }

    /// 验证 http 协议通过校验
    #[test]
    fn test_open_external_url_allows_http() {
        let url = "http://example.com".to_string();
        let result = open_external_url(url);
        if let Err(e) = &result {
            assert!(!e.contains("仅允许打开"), "不应拒绝 http: {}", e);
        }
    }
}
