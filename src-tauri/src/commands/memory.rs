// 记忆库 CRUD Tauri 命令：learnings / decisions / strategy_docs。
//
// 三类记忆条目均以 title 为必填、其余字段可选；list 按 created_at DESC 排序。
// 参照 projects.rs 的连接获取与 bookmarks.rs 的行映射模式。

use super::{new_id, now_str};
use crate::commands::knowledge::{delete_kb_entry, upsert_kb_entry};
use crate::db::AppState;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::State;

// ═══════ 结构体 ═══════

/// 学习记录条目。
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Learning {
    pub id: String,
    pub title: String,
    pub content: String,
    pub source_file: String,
    pub tags: String, // JSON 数组字符串
    pub created_at: String,
    pub updated_at: String,
}

/// 决策记录条目。
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Decision {
    pub id: String,
    pub title: String,
    pub rationale: String,
    pub alternatives: String, // JSON 数组字符串
    pub source_file: String,
    pub status: String, // active | superseded | archived
    pub created_at: String,
    pub updated_at: String,
}

/// 战略文档条目。
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct StrategyDoc {
    pub id: String,
    pub title: String,
    pub content: String,
    pub category: String,
    pub source_file: String,
    pub created_at: String,
    pub updated_at: String,
}

// ═══════ LEARNINGS ═══════

/// 列出所有学习记录，按创建时间倒序。
#[tauri::command]
pub fn list_learnings(state: State<AppState>) -> Result<Vec<Learning>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[memory] list_learnings lock poisoned: {}", e);
        e.to_string()
    })?;
    crate::db::query_rows(
        &db,
        "SELECT id, title, content, source_file, tags, created_at, updated_at \
         FROM learnings ORDER BY created_at DESC",
        [],
        |row| {
            Ok(Learning {
                id: row.get(0)?,
                title: row.get(1)?,
                content: row.get(2)?,
                source_file: row.get(3)?,
                tags: row.get(4)?,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        },
    )
}

/// 获取单条学习记录。
#[tauri::command]
pub fn get_learning(state: State<AppState>, id: String) -> Result<Learning, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[memory] get_learning lock failed: id={} error={}", id, e);
        e.to_string()
    })?;
    let mut stmt = db
        .prepare(
            "SELECT id, title, content, source_file, tags, created_at, updated_at \
             FROM learnings WHERE id=?1",
        )
        .map_err(|e| {
            log::error!(
                "[memory] get_learning prepare failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    stmt.query_row(rusqlite::params![id], |row| {
        Ok(Learning {
            id: row.get(0)?,
            title: row.get(1)?,
            content: row.get(2)?,
            source_file: row.get(3)?,
            tags: row.get(4)?,
            created_at: row.get(5)?,
            updated_at: row.get(6)?,
        })
    })
    .map_err(|e| {
        log::error!(
            "[memory] get_learning query_row failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })
}

/// 创建学习记录（title 必填，其余可选），返回新建条目。
#[tauri::command]
pub fn create_learning(
    state: State<AppState>,
    title: String,
    content: Option<String>,
    source_file: Option<String>,
    tags: Option<String>,
) -> Result<Learning, String> {
    let start = std::time::Instant::now();
    log::info!("[memory] create_learning: start title={}", title);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[memory] create_learning lock failed: duration_ms={} title={} error={}",
            start.elapsed().as_millis(),
            title,
            e
        );
        e.to_string()
    })?;
    let id = new_id();
    let now = now_str();
    let content = content.unwrap_or_default();
    let source_file = source_file.unwrap_or_default();
    let tags = tags.unwrap_or_else(|| "[]".to_string());
    db.execute(
        "INSERT INTO learnings (id, title, content, source_file, tags, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        rusqlite::params![id, title, content, source_file, tags, now],
    )
    .map_err(|e| {
        log::error!(
            "[memory] create_learning db failed: duration_ms={} title={} error={}",
            start.elapsed().as_millis(),
            title,
            e
        );
        e.to_string()
    })?;
    // 增量更新知识库索引
    let body = format!("{}\n{}", title, content);
    upsert_kb_entry(&db, "learning", &id, &title, &body, None);
    log::info!(
        "[memory] create_learning: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(Learning {
        id,
        title,
        content,
        source_file,
        tags,
        created_at: now.clone(),
        updated_at: now,
    })
}

/// 更新学习记录的可变字段并刷新 updated_at。
#[tauri::command]
pub fn update_learning(
    state: State<AppState>,
    id: String,
    title: Option<String>,
    content: Option<String>,
    source_file: Option<String>,
    tags: Option<String>,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[memory] update_learning: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[memory] update_learning lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    update_memory_row(
        &db,
        "learnings",
        &id,
        &[
            ("title", title.as_deref()),
            ("content", content.as_deref()),
            ("source_file", source_file.as_deref()),
            ("tags", tags.as_deref()),
        ],
    )?;
    // 增量更新知识库索引：重新读取当前行
    sync_memory_fts(&db, "learning", &id);
    log::info!(
        "[memory] update_learning: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 删除学习记录。
#[tauri::command]
pub fn delete_learning(state: State<AppState>, id: String) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[memory] delete_learning: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[memory] delete_learning lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute("DELETE FROM learnings WHERE id=?1", rusqlite::params![id])
        .map_err(|e| {
            log::error!(
                "[memory] delete_learning db failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    // 从知识库索引中删除
    delete_kb_entry(&db, "learning", &id);
    log::info!(
        "[memory] delete_learning: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

// ═══════ DECISIONS ═══════

/// 列出所有决策记录，按创建时间倒序。
#[tauri::command]
pub fn list_decisions(state: State<AppState>) -> Result<Vec<Decision>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[memory] list_decisions lock poisoned: {}", e);
        e.to_string()
    })?;
    crate::db::query_rows(
        &db,
        "SELECT id, title, rationale, alternatives, source_file, status, created_at, updated_at \
         FROM decisions ORDER BY created_at DESC",
        [],
        |row| {
            Ok(Decision {
                id: row.get(0)?,
                title: row.get(1)?,
                rationale: row.get(2)?,
                alternatives: row.get(3)?,
                source_file: row.get(4)?,
                status: row.get(5)?,
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
            })
        },
    )
}

/// 获取单条决策记录。
#[tauri::command]
pub fn get_decision(state: State<AppState>, id: String) -> Result<Decision, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[memory] get_decision lock failed: id={} error={}", id, e);
        e.to_string()
    })?;
    let mut stmt = db
        .prepare(
            "SELECT id, title, rationale, alternatives, source_file, status, created_at, updated_at \
             FROM decisions WHERE id=?1",
        )
        .map_err(|e| {
            log::error!("[memory] get_decision prepare failed: id={} error={}", id, e);
            e.to_string()
        })?;
    stmt.query_row(rusqlite::params![id], |row| {
        Ok(Decision {
            id: row.get(0)?,
            title: row.get(1)?,
            rationale: row.get(2)?,
            alternatives: row.get(3)?,
            source_file: row.get(4)?,
            status: row.get(5)?,
            created_at: row.get(6)?,
            updated_at: row.get(7)?,
        })
    })
    .map_err(|e| {
        log::error!(
            "[memory] get_decision query_row failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })
}

/// 创建决策记录（title 必填，其余可选，status 默认 active），返回新建条目。
#[tauri::command]
pub fn create_decision(
    state: State<AppState>,
    title: String,
    rationale: Option<String>,
    alternatives: Option<String>,
    source_file: Option<String>,
) -> Result<Decision, String> {
    let start = std::time::Instant::now();
    log::info!("[memory] create_decision: start title={}", title);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[memory] create_decision lock failed: duration_ms={} title={} error={}",
            start.elapsed().as_millis(),
            title,
            e
        );
        e.to_string()
    })?;
    let id = new_id();
    let now = now_str();
    let rationale = rationale.unwrap_or_default();
    let alternatives = alternatives.unwrap_or_else(|| "[]".to_string());
    let source_file = source_file.unwrap_or_default();
    let status = "active".to_string();
    db.execute(
        "INSERT INTO decisions (id, title, rationale, alternatives, source_file, status, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        rusqlite::params![id, title, rationale, alternatives, source_file, status, now],
    )
    .map_err(|e| {
        log::error!(
            "[memory] create_decision db failed: duration_ms={} title={} error={}",
            start.elapsed().as_millis(),
            title,
            e
        );
        e.to_string()
    })?;
    // 增量更新知识库索引
    let body = format!("{}\n{}", title, rationale);
    upsert_kb_entry(&db, "decision", &id, &title, &body, None);
    log::info!(
        "[memory] create_decision: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(Decision {
        id,
        title,
        rationale,
        alternatives,
        source_file,
        status,
        created_at: now.clone(),
        updated_at: now,
    })
}

/// 更新决策记录的可变字段并刷新 updated_at。
#[tauri::command]
pub fn update_decision(
    state: State<AppState>,
    id: String,
    title: Option<String>,
    rationale: Option<String>,
    alternatives: Option<String>,
    source_file: Option<String>,
    status: Option<String>,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[memory] update_decision: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[memory] update_decision lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    update_memory_row(
        &db,
        "decisions",
        &id,
        &[
            ("title", title.as_deref()),
            ("rationale", rationale.as_deref()),
            ("alternatives", alternatives.as_deref()),
            ("source_file", source_file.as_deref()),
            ("status", status.as_deref()),
        ],
    )?;
    // 增量更新知识库索引：重新读取当前行
    sync_memory_fts(&db, "decision", &id);
    log::info!(
        "[memory] update_decision: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 删除决策记录。
#[tauri::command]
pub fn delete_decision(state: State<AppState>, id: String) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[memory] delete_decision: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[memory] delete_decision lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute("DELETE FROM decisions WHERE id=?1", rusqlite::params![id])
        .map_err(|e| {
            log::error!(
                "[memory] delete_decision db failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    // 从知识库索引中删除
    delete_kb_entry(&db, "decision", &id);
    log::info!(
        "[memory] delete_decision: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

// ═══════ STRATEGY DOCS ═══════

/// 列出所有战略文档，按创建时间倒序。
#[tauri::command]
pub fn list_strategy_docs(state: State<AppState>) -> Result<Vec<StrategyDoc>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    crate::db::query_rows(
        &db,
        "SELECT id, title, content, category, source_file, created_at, updated_at \
         FROM strategy_docs ORDER BY created_at DESC",
        [],
        |row| {
            Ok(StrategyDoc {
                id: row.get(0)?,
                title: row.get(1)?,
                content: row.get(2)?,
                category: row.get(3)?,
                source_file: row.get(4)?,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        },
    )
}

/// 获取单条战略文档。
#[tauri::command]
pub fn get_strategy_doc(state: State<AppState>, id: String) -> Result<StrategyDoc, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[memory] get_strategy_doc lock failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })?;
    let mut stmt = db
        .prepare(
            "SELECT id, title, content, category, source_file, created_at, updated_at \
             FROM strategy_docs WHERE id=?1",
        )
        .map_err(|e| {
            log::error!(
                "[memory] get_strategy_doc prepare failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    stmt.query_row(rusqlite::params![id], |row| {
        Ok(StrategyDoc {
            id: row.get(0)?,
            title: row.get(1)?,
            content: row.get(2)?,
            category: row.get(3)?,
            source_file: row.get(4)?,
            created_at: row.get(5)?,
            updated_at: row.get(6)?,
        })
    })
    .map_err(|e| {
        log::error!(
            "[memory] get_strategy_doc query_row failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })
}

/// 创建战略文档（title 必填，其余可选），返回新建条目。
#[tauri::command]
pub fn create_strategy_doc(
    state: State<AppState>,
    title: String,
    content: Option<String>,
    category: Option<String>,
    source_file: Option<String>,
) -> Result<StrategyDoc, String> {
    let start = std::time::Instant::now();
    log::info!("[memory] create_strategy_doc: start title={}", title);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[memory] create_strategy_doc lock failed: duration_ms={} title={} error={}",
            start.elapsed().as_millis(),
            title,
            e
        );
        e.to_string()
    })?;
    let id = new_id();
    let now = now_str();
    let content = content.unwrap_or_default();
    let category = category.unwrap_or_else(|| "_uncategorized".to_string());
    let source_file = source_file.unwrap_or_default();
    db.execute(
        "INSERT INTO strategy_docs (id, title, content, category, source_file, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        rusqlite::params![id, title, content, category, source_file, now],
    )
    .map_err(|e| {
        log::error!(
            "[memory] create_strategy_doc db failed: duration_ms={} title={} error={}",
            start.elapsed().as_millis(),
            title,
            e
        );
        e.to_string()
    })?;
    // 增量更新知识库索引
    let body = format!("{}\n{}", title, content);
    upsert_kb_entry(&db, "strategy", &id, &title, &body, None);
    log::info!(
        "[memory] create_strategy_doc: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(StrategyDoc {
        id,
        title,
        content,
        category,
        source_file,
        created_at: now.clone(),
        updated_at: now,
    })
}

/// 更新战略文档的可变字段并刷新 updated_at。
#[tauri::command]
pub fn update_strategy_doc(
    state: State<AppState>,
    id: String,
    title: Option<String>,
    content: Option<String>,
    category: Option<String>,
    source_file: Option<String>,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[memory] update_strategy_doc: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[memory] update_strategy_doc lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    update_memory_row(
        &db,
        "strategy_docs",
        &id,
        &[
            ("title", title.as_deref()),
            ("content", content.as_deref()),
            ("category", category.as_deref()),
            ("source_file", source_file.as_deref()),
        ],
    )?;
    // 增量更新知识库索引：重新读取当前行
    sync_memory_fts(&db, "strategy", &id);
    log::info!(
        "[memory] update_strategy_doc: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 删除战略文档。
#[tauri::command]
pub fn delete_strategy_doc(state: State<AppState>, id: String) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[memory] delete_strategy_doc: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[memory] delete_strategy_doc lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "DELETE FROM strategy_docs WHERE id=?1",
        rusqlite::params![id],
    )
    .map_err(|e| {
        log::error!(
            "[memory] delete_strategy_doc db failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    // 从知识库索引中删除
    delete_kb_entry(&db, "strategy", &id);
    log::info!(
        "[memory] delete_strategy_doc: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

// ═══════ 内部工具 ═══════

/// 通用更新函数：按 (字段名, 可选值) 列表动态构建 SET 子句，末尾追加 updated_at。
/// 所有字段为 None 时直接返回 Ok(())，不执行 SQL。
fn update_memory_row(
    db: &Connection,
    table: &str,
    id: &str,
    fields: &[(&str, Option<&str>)],
) -> Result<(), String> {
    let now = now_str();
    let mut sets: Vec<String> = Vec::new();
    let mut refs: Vec<&dyn rusqlite::ToSql> = Vec::new();
    for (col, val) in fields {
        if let Some(v) = val {
            sets.push(format!("{col} = ?"));
            refs.push(v);
        }
    }
    if sets.is_empty() {
        return Ok(());
    }
    sets.push("updated_at = ?".to_string());
    refs.push(&now);
    refs.push(&id);
    let sql = format!("UPDATE {table} SET {} WHERE id = ?", sets.join(", "));
    db.execute(&sql, rusqlite::params_from_iter(refs))
        .map_err(|e| {
            log::error!(
                "[memory] update_memory_row execute failed: table={} id={} error={}",
                table,
                id,
                e
            );
            e.to_string()
        })?;
    Ok(())
}

/// 重新读取记忆库行并同步 FTS 索引（用于 update 后的增量更新）。
/// 根据 source_type 选择对应的表和字段构造 body，与 rebuild_kb_index 保持一致。
fn sync_memory_fts(db: &Connection, source_type: &str, id: &str) {
    let (table, body_col) = match source_type {
        "learning" => ("learnings", "content"),
        "decision" => ("decisions", "rationale"),
        "strategy" => ("strategy_docs", "content"),
        _ => return,
    };
    let sql = format!(
        "SELECT title, COALESCE({}, '') FROM {} WHERE id=?1",
        body_col, table
    );
    let row = db.query_row(&sql, rusqlite::params![id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    });
    if let Ok((title, body_field)) = row {
        let body = format!("{}\n{}", title, body_field);
        upsert_kb_entry(db, source_type, id, &title, &body, None);
    }
}
