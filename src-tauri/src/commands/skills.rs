// Skill Tauri commands: CRUD, directory scan, and category management.

use super::{now_str, Skill, SkillCategory, Sop};
use crate::agent::call_ai_text;
use crate::commands::knowledge::upsert_kb_entry;
use crate::db::AppState;
use tauri::State;

// ═══════ SKILLS ═══════

/// 查询所有 skill，按 category 分组、组内按 sort_order 排序。
#[tauri::command]
pub fn get_skills(state: State<AppState>) -> Result<Vec<Skill>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[skills] get_skills lock failed: error={}", e);
        e.to_string()
    })?;
    // 兜底：确保 schema 已迁移（防止 init_database 静默失败）
    crate::db::ensure_skills_schema(&db).map_err(|e| {
        log::error!(
            "[skills] get_skills ensure_skills_schema failed: error={}",
            e
        );
        e.to_string()
    })?;
    let mut stmt = db
        .prepare("SELECT id, title, excerpt, tags, file_path, category, sort_order, soul, capabilities, allowed_tools FROM skills ORDER BY category ASC, sort_order ASC, updated_at DESC")
        .map_err(|e| {
            log::error!("[skills] get_skills prepare failed: error={}", e);
            e.to_string()
        })?;
    let rows = stmt
        .query_map([], |row| {
            // U3：capabilities / allowed_tools 在 DB 中存储为 JSON 字符串，此处反序列化为 Vec<String>
            let capabilities_str: Option<String> = row.get(8).ok();
            let allowed_tools_str: Option<String> = row.get(9).ok();
            let capabilities =
                capabilities_str.and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok());
            let allowed_tools =
                allowed_tools_str.and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok());
            Ok(Skill {
                id: row.get(0)?,
                title: row.get(1)?,
                excerpt: row.get(2)?,
                tags: row.get(3)?,
                file_path: row.get(4)?,
                category: row.get(5)?,
                sort_order: row.get(6)?,
                soul: row.get(7).ok(),
                capabilities,
                allowed_tools,
            })
        })
        .map_err(|e| {
            log::error!("[skills] get_skills query_map failed: error={}", e);
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 新增或更新 skill（按 id 主键冲突时更新标题/摘要/标签/file_path），更新时间刷新。
///
/// U3：若 `file_path` 非空，自动调用 `parse_skill_extended_fields` 从 SKILL.md frontmatter
/// 提取 `soul` / `capabilities` / `allowed_tools` 并写入 DB（无需前端显式传入）。
#[tauri::command]
pub fn upsert_skill(
    state: State<AppState>,
    id: String,
    title: String,
    excerpt: String,
    tags: String,
    file_path: String,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[skills] upsert_skill: start id={} title={}", id, title);
    // U3：从 frontmatter 自动解析扩展字段（file_path 为空时返回三个 None）
    let (soul, capabilities, allowed_tools) = if file_path.is_empty() {
        (None, None, None)
    } else {
        parse_skill_extended_fields(&file_path)
    };
    let capabilities_json = capabilities
        .as_ref()
        .map(|v| serde_json::to_string(v).unwrap_or_else(|_| "[]".to_string()));
    let allowed_tools_json = allowed_tools
        .as_ref()
        .map(|v| serde_json::to_string(v).unwrap_or_else(|_| "[]".to_string()));
    let now = now_str();
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[skills] upsert_skill lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "INSERT INTO skills (id, title, excerpt, tags, file_path, soul, capabilities, allowed_tools, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
         ON CONFLICT(id) DO UPDATE SET title=?2, excerpt=?3, tags=?4, file_path=?5, soul=?6, capabilities=?7, allowed_tools=?8, updated_at=?9",
        rusqlite::params![id, title, excerpt, tags, file_path, soul, capabilities_json, allowed_tools_json, now],
    ).map_err(|e| {
        log::error!(
            "[skills] upsert_skill db failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    // 增量更新知识库索引：title 为标题，excerpt 为正文
    upsert_kb_entry(&db, "skill", &id, &title, &excerpt, None);
    log::info!(
        "[skills] upsert_skill: done duration_ms={} id={} title={} soul={} caps={} tools={}",
        start.elapsed().as_millis(),
        id,
        title,
        soul.is_some(),
        capabilities.is_some(),
        allowed_tools.is_some()
    );
    Ok(())
}

// ═══════ SKILL CATEGORIES ═══════

/// 查询所有分类，按 sort_order 升序（"未分类" sort_order=9999 自动排末尾）。
#[tauri::command]
pub fn get_skill_categories(state: State<AppState>) -> Result<Vec<SkillCategory>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[skills] get_skill_categories lock failed: error={}", e);
        e.to_string()
    })?;
    let mut stmt = db
        .prepare("SELECT id, name, color, sort_order FROM skill_categories ORDER BY sort_order ASC, created_at ASC")
        .map_err(|e| {
            log::error!("[skills] get_skill_categories prepare failed: error={}", e);
            e.to_string()
        })?;
    let rows = stmt
        .query_map([], |row| {
            Ok(SkillCategory {
                id: row.get(0)?,
                name: row.get(1)?,
                color: row.get(2)?,
                sort_order: row.get(3)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[skills] get_skill_categories query_map failed: error={}",
                e
            );
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 诊断命令：返回当前 skills 表和 skill_categories 表的状态信息。
/// 用于排查"界面没显示"类问题。
#[tauri::command]
pub fn debug_skills_state(state: State<AppState>) -> Result<String, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[skills] debug_skills_state lock failed: error={}", e);
        e.to_string()
    })?;
    // 兜底：确保 schema 已迁移
    crate::db::ensure_skills_schema(&db).map_err(|e| {
        log::error!(
            "[skills] debug_skills_state ensure_skills_schema failed: error={}",
            e
        );
        e.to_string()
    })?;
    let skill_count: i64 = db
        .query_row("SELECT COUNT(*) FROM skills", [], |r| r.get(0))
        .unwrap_or(-1);
    let cat_count: i64 = db
        .query_row("SELECT COUNT(*) FROM skill_categories", [], |r| r.get(0))
        .unwrap_or(-1);
    let uncategorized_count: i64 = db
        .query_row("SELECT COUNT(*) FROM skills WHERE category='_uncategorized' OR category IS NULL OR category=''", [], |r| r.get(0))
        .unwrap_or(-1);
    // U3：DeepTutor 扩展字段统计
    let soul_count: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM skills WHERE soul IS NOT NULL AND soul != ''",
            [],
            |r| r.get(0),
        )
        .unwrap_or(-1);
    let capabilities_count: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM skills WHERE capabilities IS NOT NULL AND capabilities != ''",
            [],
            |r| r.get(0),
        )
        .unwrap_or(-1);
    let allowed_tools_count: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM skills WHERE allowed_tools IS NOT NULL AND allowed_tools != ''",
            [],
            |r| r.get(0),
        )
        .unwrap_or(-1);
    let skills_root = crate::db::get_setting_sync(&db, "skills_root").unwrap_or_default();
    let workspace_root = crate::db::get_setting_sync(&db, "workspace_root").unwrap_or_default();

    // 取前 3 个 skill 标题作为样本
    let mut stmt = db
        .prepare("SELECT id, title, excerpt, tags, category, soul, capabilities, allowed_tools FROM skills LIMIT 3")
        .map_err(|e| {
            log::error!("[skills] debug_skills_state prepare failed: error={}", e);
            e.to_string()
        })?;
    let samples: Vec<String> = stmt
        .query_map([], |r| {
            let id: String = r.get(0)?;
            let title: String = r.get(1)?;
            let excerpt: String = r.get(2).unwrap_or_default();
            let tags: String = r.get(3).unwrap_or_default();
            let cat: String = r.get(4).unwrap_or_default();
            let soul: Option<String> = r.get(5).ok();
            let caps: Option<String> = r.get(6).ok();
            let tools: Option<String> = r.get(7).ok();
            Ok(format!(
                "  - id={}\n    title='{}'\n    excerpt='{}'\n    tags={}\n    category='{}'\n    soul='{}'\n    capabilities={}\n    allowed_tools={}",
                id, title, excerpt, tags, cat,
                soul.unwrap_or_default(),
                caps.unwrap_or_default(),
                tools.unwrap_or_default(),
            ))
        })
        .map_err(|e| {
            log::error!("[skills] debug_skills_state query_map failed: error={}", e);
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();

    let info = format!(
        "Skills DB 状态:\n\
         - skills 表记录数: {}\n\
         - skill_categories 表记录数: {}\n\
         - 未分类 skill 数: {}\n\
         - 含 soul 字段: {}\n\
         - 含 capabilities 字段: {}\n\
         - 含 allowed_tools 字段: {}\n\
         - workspace_root: '{}'\n\
         - skills_root: '{}'\n\
         前3条样本:\n{}",
        skill_count,
        cat_count,
        uncategorized_count,
        soul_count,
        capabilities_count,
        allowed_tools_count,
        workspace_root,
        skills_root,
        if samples.is_empty() {
            "  (无)".to_string()
        } else {
            samples.join("\n")
        }
    );
    Ok(info)
}

/// 新建分类。name 必填，color 可选。sort_order 自动取末尾+1。
#[tauri::command]
pub fn create_skill_category(
    state: State<AppState>,
    name: String,
    color: String,
) -> Result<SkillCategory, String> {
    let start = std::time::Instant::now();
    if name.trim().is_empty() {
        return Err("分类名称不能为空".to_string());
    }
    log::info!("[skills] create_skill_category: start name={}", name);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[skills] create_skill_category lock failed: duration_ms={} name={} error={}",
            start.elapsed().as_millis(),
            name,
            e
        );
        e.to_string()
    })?;
    let id = format!("cat_{}", uuid::Uuid::new_v4().simple());
    let sort_order: i32 = db
        .query_row("SELECT COALESCE(MAX(sort_order), 0) + 1 FROM skill_categories WHERE id != '_uncategorized'", [], |r| r.get(0))
        .unwrap_or(1);
    db.execute(
        "INSERT INTO skill_categories (id, name, color, sort_order) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![id, name.trim(), color, sort_order],
    )
    .map_err(|e| {
        log::error!(
            "[skills] create_skill_category db failed: duration_ms={} name={} error={}",
            start.elapsed().as_millis(),
            name,
            e
        );
        e.to_string()
    })?;
    log::info!(
        "[skills] create_skill_category: done duration_ms={} name={}",
        start.elapsed().as_millis(),
        name
    );
    Ok(SkillCategory {
        id,
        name: name.trim().to_string(),
        color,
        sort_order,
    })
}

/// 更新分类名称/颜色（不支持改 id 和 sort_order，sort_order 用 reorder 接口）。
#[tauri::command]
pub fn update_skill_category(
    state: State<AppState>,
    id: String,
    name: Option<String>,
    color: Option<String>,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    if id == "_uncategorized" && name.is_some() {
        return Err("「未分类」不可重命名".to_string());
    }
    log::info!("[skills] update_skill_category: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[skills] update_skill_category lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    if let Some(n) = name {
        if n.trim().is_empty() {
            return Err("分类名称不能为空".to_string());
        }
        db.execute(
            "UPDATE skill_categories SET name=?1 WHERE id=?2",
            rusqlite::params![n.trim(), id],
        )
        .map_err(|e| {
            log::error!(
                "[skills] update_skill_category update name failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    }
    if let Some(c) = color {
        db.execute(
            "UPDATE skill_categories SET color=?1 WHERE id=?2",
            rusqlite::params![c, id],
        )
        .map_err(|e| {
            log::error!(
                "[skills] update_skill_category update color failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    }
    log::info!(
        "[skills] update_skill_category: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 删除分类。旗下 skill 归入「未分类」。「未分类」不可删除。
#[tauri::command]
pub fn delete_skill_category(state: State<AppState>, id: String) -> Result<(), String> {
    let start = std::time::Instant::now();
    if id == "_uncategorized" {
        return Err("「未分类」不可删除".to_string());
    }
    log::info!("[skills] delete_skill_category: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[skills] delete_skill_category lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "UPDATE skills SET category='_uncategorized' WHERE category=?1",
        rusqlite::params![id],
    )
    .map_err(|e| {
        log::error!(
            "[skills] delete_skill_category update skills failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "DELETE FROM skill_categories WHERE id=?1",
        rusqlite::params![id],
    )
    .map_err(|e| {
        log::error!(
            "[skills] delete_skill_category delete failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    log::info!(
        "[skills] delete_skill_category: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 拖拽 skill 到目标分类，并设置在目标分类中的排序位置。
#[tauri::command]
pub fn move_skill_category(
    state: State<AppState>,
    skill_id: String,
    new_category_id: String,
    new_sort_order: i32,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!(
        "[skills] move_skill_category: start skill_id={} new_category_id={}",
        skill_id,
        new_category_id
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[skills] move_skill_category lock failed: duration_ms={} skill_id={} error={}",
            start.elapsed().as_millis(),
            skill_id,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "UPDATE skills SET category=?1, sort_order=?2 WHERE id=?3",
        rusqlite::params![new_category_id, new_sort_order, skill_id],
    )
    .map_err(|e| {
        log::error!(
            "[skills] move_skill_category db failed: duration_ms={} skill_id={} error={}",
            start.elapsed().as_millis(),
            skill_id,
            e
        );
        e.to_string()
    })?;
    log::info!(
        "[skills] move_skill_category: done duration_ms={} skill_id={}",
        start.elapsed().as_millis(),
        skill_id
    );
    Ok(())
}

/// 批量重排分类顺序。传入按新顺序排列的 id 数组。
#[tauri::command]
pub fn reorder_skill_categories(state: State<AppState>, ids: Vec<String>) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!(
        "[skills] reorder_skill_categories: start count={}",
        ids.len()
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[skills] reorder_skill_categories lock failed: duration_ms={} error={}",
            start.elapsed().as_millis(),
            e
        );
        e.to_string()
    })?;
    for (i, id) in ids.iter().enumerate() {
        // 「未分类」保持 9999 不变
        if id == "_uncategorized" {
            continue;
        }
        db.execute(
            "UPDATE skill_categories SET sort_order=?1 WHERE id=?2",
            rusqlite::params![i as i32, id],
        )
        .map_err(|e| {
            log::error!(
                "[skills] reorder_skill_categories update failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    }
    log::info!(
        "[skills] reorder_skill_categories: done duration_ms={} count={}",
        start.elapsed().as_millis(),
        ids.len()
    );
    Ok(())
}

/// 批量重排指定分类下的 skill 顺序。
/// 传入按新顺序排列的 skill id 数组，按数组索引写 sort_order。
#[tauri::command]
pub fn reorder_skills_in_category(
    state: State<AppState>,
    category_id: String,
    skill_ids: Vec<String>,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!(
        "[skills] reorder_skills_in_category: start category_id={} count={}",
        category_id,
        skill_ids.len()
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[skills] reorder_skills_in_category lock failed: duration_ms={} error={}",
            start.elapsed().as_millis(),
            e
        );
        e.to_string()
    })?;
    let tx = db.unchecked_transaction().map_err(|e| {
        log::error!(
            "[skills] reorder_skills_in_category begin tx failed: error={}",
            e
        );
        e.to_string()
    })?;
    for (i, id) in skill_ids.iter().enumerate() {
        tx.execute(
            "UPDATE skills SET category=?1, sort_order=?2 WHERE id=?3",
            rusqlite::params![category_id, i as i32, id],
        )
        .map_err(|e| {
            log::error!(
                "[skills] reorder_skills_in_category update failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
    tx.commit().map_err(|e| {
        log::error!(
            "[skills] reorder_skills_in_category commit failed: error={}",
            e
        );
        e.to_string()
    })?;
    log::info!(
        "[skills] reorder_skills_in_category: done duration_ms={} count={}",
        start.elapsed().as_millis(),
        skill_ids.len()
    );
    Ok(())
}

// ═══════ SKILL SCAN & CLONE ═══════

/// 扫描目录下所有 `.md` 文件，解析 frontmatter，将每条记录 upsert 到 skills 表。
/// 返回本次扫描到的 skill 列表。
#[tauri::command]
pub fn scan_skills_directory(
    state: State<AppState>,
    dir_path: String,
) -> Result<Vec<Skill>, String> {
    let start = std::time::Instant::now();
    log::info!(
        "[skills] scan_skills_directory: start dir_path={}",
        dir_path
    );
    let allowed_roots = crate::fs::get_allowed_roots(&state).map_err(|e| {
        log::error!(
            "[skills] scan_skills_directory get_allowed_roots failed: duration_ms={} dir_path={} error={}",
            start.elapsed().as_millis(),
            dir_path,
            e
        );
        e
    })?;
    let safe = crate::fs::validate_path_any_root(&dir_path, &allowed_roots).map_err(|e| {
        log::error!(
            "[skills] scan_skills_directory validate_path_any_root failed: duration_ms={} dir_path={} error={}",
            start.elapsed().as_millis(),
            dir_path,
            e
        );
        e
    })?;
    if !safe.is_dir() {
        return Err(format!("Directory does not exist: {}", dir_path));
    }
    // 兜底：确保 schema 已迁移
    {
        let db = state.db.lock().map_err(|e| {
            log::error!(
                "[skills] scan_skills_directory lock failed: duration_ms={} error={}",
                start.elapsed().as_millis(),
                e
            );
            e.to_string()
        })?;
        crate::db::ensure_skills_schema(&db).map_err(|e| {
            log::error!(
                "[skills] scan_skills_directory ensure_skills_schema failed: duration_ms={} error={}",
                start.elapsed().as_millis(),
                e
            );
            e.to_string()
        })?;
    }
    let mut scanned: Vec<Skill> = Vec::new();
    let entries = crate::fs::walk_dir_for_md(&safe, 0).map_err(|e| {
        log::error!(
            "[skills] scan_skills_directory walk_dir_for_md failed: duration_ms={} dir_path={} error={}",
            start.elapsed().as_millis(),
            dir_path,
            e
        );
        e
    })?;
    for entry in &entries {
        let content = std::fs::read_to_string(&entry.path)
            .map_err(|e| format!("Failed to read '{}': {}", entry.path, e))
            .map_err(|e| {
                log::error!(
                    "[skills] scan_skills_directory read_to_string failed: duration_ms={} path={} error={}",
                    start.elapsed().as_millis(),
                    entry.path,
                    e
                );
                e
            })?;
        let (fm_json, body) = crate::fs::parse_frontmatter_internal(&content);
        let fm: serde_json::Value =
            serde_json::from_str(&fm_json).unwrap_or(serde_json::Value::Null);

        // 标题优先级：frontmatter.title → frontmatter.name → 父目录名 → 文件名
        // （skill 文件通常都叫 SKILL.md，父目录名才是 skill 标识）
        let title = fm
            .get("title")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string())
            .or_else(|| {
                fm.get("name")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.trim().to_string())
            })
            .unwrap_or_else(|| {
                let p = std::path::Path::new(&entry.path);
                // 优先用父目录名（如 ideal-customer-profile/SKILL.md → ideal-customer-profile）
                p.parent()
                    .and_then(|parent| parent.file_name())
                    .map(|s| s.to_string_lossy().to_string())
                    .filter(|s| !s.is_empty() && s != ".")
                    .unwrap_or_else(|| {
                        p.file_stem()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| "Untitled Skill".to_string())
                    })
            });

        // 摘要优先级：frontmatter.description → frontmatter.excerpt → 正文首段
        // （apex/standard skill 用 description 字段；翻译为中文展示）
        let description_raw = fm
            .get("description")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string())
            .or_else(|| {
                fm.get("excerpt")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.trim().to_string())
            })
            .unwrap_or_else(|| extract_excerpt(&body));

        // 扫描时直接存原文，翻译由独立的 translate_skill_excerpts 命令异步执行
        // （避免逐文件同步调用 HTTP Provider 导致扫描分钟级阻塞）
        let excerpt = description_raw;

        let tags_raw = fm.get("tags").and_then(|v| v.as_str()).unwrap_or("");
        let tags_vec: Vec<&str> = if tags_raw.is_empty() {
            Vec::new()
        } else {
            tags_raw
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect()
        };
        let tags = serde_json::to_string(&tags_vec).unwrap_or_else(|_| "[]".to_string());

        // ── 自动归类：按首个 tag 创建/复用分类；无 tag 归入「未分类」──
        let category_id = if let Some(first_tag) = tags_vec.first() {
            let db = state.db.lock().map_err(|e| {
                log::error!(
                    "[skills] scan_skills_directory lock (category) failed: duration_ms={} tag={} error={}",
                    start.elapsed().as_millis(),
                    first_tag,
                    e
                );
                e.to_string()
            })?;
            // 查询是否已有同名分类
            let existing: Option<String> = db
                .query_row(
                    "SELECT id FROM skill_categories WHERE name=?1 COLLATE NOCASE",
                    rusqlite::params![first_tag],
                    |r| r.get(0),
                )
                .ok();
            if let Some(id) = existing {
                drop(db);
                id
            } else {
                // 创建新分类
                let cat_id = format!("cat_{}", uuid::Uuid::new_v4().simple());
                let sort_order: i32 = db
                    .query_row(
                        "SELECT COALESCE(MAX(sort_order), 0) + 1 FROM skill_categories WHERE id != '_uncategorized'",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap_or(1);
                db.execute(
                    "INSERT INTO skill_categories (id, name, color, sort_order) VALUES (?1, ?2, '', ?3)",
                    rusqlite::params![cat_id, first_tag, sort_order],
                )
                .map_err(|e| {
                    log::error!("[skills] scan_skills_directory insert category failed: duration_ms={} name={} error={}", start.elapsed().as_millis(), first_tag, e);
                    e.to_string()
                })?;
                drop(db);
                cat_id
            }
        } else {
            "_uncategorized".to_string()
        };

        let db = state.db.lock().map_err(|e| {
            log::error!(
                "[skills] scan_skills_directory lock (upsert) failed: duration_ms={} title={} error={}",
                start.elapsed().as_millis(),
                title,
                e
            );
            e.to_string()
        })?;
        let id = entry
            .path
            .replace(&dir_path, "")
            .trim_matches(std::path::MAIN_SEPARATOR)
            .replace(std::path::MAIN_SEPARATOR, "_");
        let now = now_str();
        // U3：从 frontmatter 自动解析扩展字段（DeepTutor SKILL.md 规范）
        let (soul, capabilities, allowed_tools) = parse_skill_extended_fields(&entry.path);
        let capabilities_json = capabilities
            .as_ref()
            .map(|v| serde_json::to_string(v).unwrap_or_else(|_| "[]".to_string()));
        let allowed_tools_json = allowed_tools
            .as_ref()
            .map(|v| serde_json::to_string(v).unwrap_or_else(|_| "[]".to_string()));
        // 仅在首次插入时设置 category（已存在的 skill 保留用户手动调整的分类）
        db.execute(
            "INSERT INTO skills (id, title, excerpt, tags, file_path, category, sort_order, soul, capabilities, allowed_tools, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, ?9, ?10) \
             ON CONFLICT(id) DO UPDATE SET title=?2, excerpt=?3, tags=?4, soul=?7, capabilities=?8, allowed_tools=?9, updated_at=?10",
            rusqlite::params![id, title, excerpt, tags, entry.path, category_id, soul, capabilities_json, allowed_tools_json, now],
        )
        .map_err(|e| {
            log::error!("[skills] scan_skills_directory upsert skill failed: duration_ms={} id={} error={}", start.elapsed().as_millis(), id, e);
            e.to_string()
        })?;
        // 读取当前 category（已存在的 skill 可能保留旧分类）
        let current_category: String = db
            .query_row(
                "SELECT category FROM skills WHERE id=?1",
                rusqlite::params![id],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| category_id.clone());
        // 增量更新知识库索引
        upsert_kb_entry(&db, "skill", &id, &title, &excerpt, None);
        drop(db);
        scanned.push(Skill {
            id,
            title,
            excerpt,
            tags,
            file_path: entry.path.clone(),
            category: current_category,
            sort_order: 0,
            soul,
            capabilities,
            allowed_tools,
        });
    }
    log::info!(
        "[skills] scan_skills_directory: done duration_ms={} dir_path={} scanned_count={}",
        start.elapsed().as_millis(),
        dir_path,
        scanned.len()
    );
    Ok(scanned)
}

/// 批量翻译 skill 摘要为中文（异步，通过事件推送进度）。
/// 跳过已为中文的摘要；AI 不可用时跳过并通知前端。
/// 事件名 `skill-translate-progress`，payload: { done, total, current_title }
#[tauri::command]
pub async fn translate_skill_excerpts(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<u32, String> {
    use tauri::Emitter;

    log::info!("[skills] translate_skill_excerpts: start");
    // 收集需要翻译的 skill（id, title, excerpt）
    let pending: Vec<(String, String, String)> = {
        let db = state.db.lock().map_err(|e| {
            log::error!(
                "[skills] translate_skill_excerpts lock (read) failed: error={}",
                e
            );
            e.to_string()
        })?;
        crate::db::ensure_skills_schema(&db).map_err(|e| {
            log::error!(
                "[skills] translate_skill_excerpts ensure_skills_schema failed: error={}",
                e
            );
            e.to_string()
        })?;
        let mut stmt = db
            .prepare("SELECT id, title, excerpt FROM skills WHERE excerpt != '' ORDER BY title")
            .map_err(|e| {
                log::error!(
                    "[skills] translate_skill_excerpts prepare failed: error={}",
                    e
                );
                e.to_string()
            })?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| {
                log::error!(
                    "[skills] translate_skill_excerpts query_map failed: error={}",
                    e
                );
                e.to_string()
            })?
            .filter_map(|r| r.ok())
            .collect::<Vec<_>>();
        rows
    };

    // 过滤掉已为中文的
    let to_translate: Vec<(String, String, String)> = pending
        .into_iter()
        .filter(|(_, _, excerpt)| !is_mostly_chinese(excerpt))
        .collect();

    let total = to_translate.len() as u32;
    if total == 0 {
        let _ = app.emit(
            "skill-translate-progress",
            serde_json::json!({ "done": 0, "total": 0, "current_title": "" }),
        );
        return Ok(0);
    }

    // 预检查 HTTP Provider 是否配置（translate_to_chinese 内部会再次调用）
    if crate::agent::read_http_config(&state).is_none() {
        let _ = app.emit(
            "skill-translate-progress",
            serde_json::json!({ "done": 0, "total": 0, "current_title": "", "error": "未配置 AI Provider" }),
        );
        return Err("未配置 AI Provider，请在设置中配置 HTTP Provider".to_string());
    }
    log::info!("[skills] 开始批量翻译 {} 条英文摘要", total);

    let mut done: u32 = 0;
    for (id, title, excerpt) in &to_translate {
        let _ = app.emit(
            "skill-translate-progress",
            serde_json::json!({
                "done": done,
                "total": total,
                "current_title": title,
            }),
        );

        let translated = translate_to_chinese(&state, excerpt).await;
        // 仅当翻译结果与原文不同时才更新
        if translated != *excerpt {
            let db = state.db.lock().map_err(|e| {
                log::error!(
                    "[skills] translate_skill_excerpts lock (write) failed: id={} error={}",
                    id,
                    e
                );
                e.to_string()
            })?;
            db.execute(
                "UPDATE skills SET excerpt=?1 WHERE id=?2",
                rusqlite::params![translated, id],
            )
            .map_err(|e| {
                log::error!(
                    "[skills] translate_skill_excerpts update failed: id={} error={}",
                    id,
                    e
                );
                e.to_string()
            })?;
        }

        done += 1;
        let _ = app.emit(
            "skill-translate-progress",
            serde_json::json!({
                "done": done,
                "total": total,
                "current_title": title,
            }),
        );
    }

    Ok(done)
}

// ═══════ Internal helpers ═══════

/// U3：从 SKILL.md frontmatter 解析 DeepTutor 扩展字段。
///
/// 读取 `file_path` 指向的 SKILL.md 文件，提取 frontmatter 中的
/// `soul`（字符串）/ `capabilities`（数组）/ `allowed_tools`（数组）三字段。
///
/// 兼容两种 YAML 数组写法（`parse_frontmatter_internal` 本身不解析数组）：
/// 1. inline 数组：`capabilities: [chat, research]`
/// 2. JSON 字符串：`capabilities: ["chat","research"]`（serde_json 解析）
///
/// 文件不存在、无 frontmatter、或字段缺失时返回 (None, None, None)。
fn parse_skill_extended_fields(
    file_path: &str,
) -> (Option<String>, Option<Vec<String>>, Option<Vec<String>>) {
    let content = match std::fs::read_to_string(file_path) {
        Ok(c) => c,
        Err(_) => return (None, None, None),
    };
    let (fm_json, _body) = crate::fs::parse_frontmatter_internal(&content);
    let fm: serde_json::Value = serde_json::from_str(&fm_json).unwrap_or(serde_json::Value::Null);
    let soul = fm.get("soul").and_then(extract_frontmatter_string);
    let capabilities = fm
        .get("capabilities")
        .and_then(extract_frontmatter_string_array);
    let allowed_tools = fm
        .get("allowed_tools")
        .and_then(extract_frontmatter_string_array);
    (soul, capabilities, allowed_tools)
}

/// U3：从 frontmatter JSON Value 提取非空字符串。
fn extract_frontmatter_string(value: &serde_json::Value) -> Option<String> {
    let s = value.as_str()?;
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// U3：从 frontmatter JSON Value 提取字符串数组。
///
/// 兼容三种写法：
/// 1. JSON 数组：`["chat", "research"]`（serde_json 解析后即为 array）
/// 2. inline 数组字符串：`[chat, research]`（`parse_yaml_scalar` 会当字符串存储）
/// 3. 单字符串：`chat`（视为单元素数组）
fn extract_frontmatter_string_array(value: &serde_json::Value) -> Option<Vec<String>> {
    if let Some(arr) = value.as_array() {
        let v: Vec<String> = arr
            .iter()
            .filter_map(|x| x.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        return if v.is_empty() { None } else { Some(v) };
    }
    let s = value.as_str()?;
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    // inline 数组：[a, b, c]
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        let inner = trimmed[1..trimmed.len() - 1].trim();
        if inner.is_empty() {
            return None;
        }
        let v: Vec<String> = inner
            .split(',')
            .map(|x| x.trim().trim_matches('"').trim_matches('\'').to_string())
            .filter(|x| !x.is_empty())
            .collect();
        return if v.is_empty() { None } else { Some(v) };
    }
    // 单字符串 → 单元素数组
    Some(vec![trimmed.to_string()])
}

/// 判断文本是否主要为中文（含中日韩统一表意文字）。
fn is_mostly_chinese(s: &str) -> bool {
    let total: usize = s.chars().filter(|c| !c.is_whitespace()).count();
    if total == 0 {
        return true;
    }
    let cjk: usize = s
        .chars()
        .filter(|c| ('\u{4E00}'..='\u{9FFF}').contains(c))
        .count();
    cjk * 3 > total // 中文字符占比 > 1/3 视为中文文本
}

/// 将文本翻译为中文。若原文已主要为中文，直接返回原文。
/// 调用 HTTP Provider（内嵌 agent）执行翻译。
/// AI 不可用或调用失败时返回原文，不阻断扫描流程。
async fn translate_to_chinese(state: &AppState, text: &str) -> String {
    if text.trim().is_empty() {
        return String::new();
    }
    if is_mostly_chinese(text) {
        return text.to_string();
    }

    // 翻译 prompt：要求仅输出译文，不加解释
    let prompt = format!(
        "Translate the following English text to Simplified Chinese. \
         Output ONLY the translated text, no explanations, no quotes.\n\n\
         Text: {}",
        text
    );

    // HTTP Provider 调用：失败时返回原文，不阻断批量翻译流程
    match call_ai_text(state, &prompt, None, None).await {
        Ok(raw) => {
            let translated = raw.trim().to_string();
            if translated.is_empty() {
                text.to_string()
            } else {
                translated
            }
        }
        Err(e) => {
            log::warn!("[skills] AI 翻译失败，保留原文: {}", e);
            text.to_string()
        }
    }
}

/// 从 markdown 正文提取首段非标题文本作为简介。
/// 跳过：空行、ATX 标题（# 开头）、setext 标题下划线、代码块、引用块、HTML 注释。
/// 截断到 120 字以内，超出部分以 "..." 结尾。
fn extract_excerpt(body: &str) -> String {
    let mut in_code_block = false;
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // 代码块围栏切换
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code_block = !in_code_block;
            continue;
        }
        if in_code_block {
            continue;
        }
        // 跳过 ATX 标题
        if trimmed.starts_with('#') {
            continue;
        }
        // 跳过 HTML 注释
        if trimmed.starts_with("<!--") {
            continue;
        }
        // 跳过引用块
        if trimmed.starts_with('>') {
            continue;
        }
        // 跳过 setext 标题下划线（=== 或 ---）
        if (trimmed.chars().all(|c| c == '=') && trimmed.len() >= 3)
            || (trimmed.chars().all(|c| c == '-') && trimmed.len() >= 3)
        {
            continue;
        }
        // 找到首段正文：去掉 markdown 行内语法（**、`、[]()、!）
        let plain = trimmed
            .replace("![", "")
            .replace("**", "")
            .replace(['*', '`'], "");
        // 去掉链接 [text](url) → text
        let plain = strip_markdown_links(&plain);
        let plain = plain.trim().to_string();
        if plain.is_empty() {
            continue;
        }
        // 截断到 120 字
        return truncate_text(&plain, 120);
    }
    String::new()
}

/// 将 markdown 链接 [text](url) 转为纯文本 text。
fn strip_markdown_links(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '[' {
            // 收集 link text
            let mut text = String::new();
            let mut found_close = false;
            while let Some(&nc) = chars.peek() {
                if nc == ']' {
                    chars.next();
                    found_close = true;
                    break;
                }
                if let Some(c) = chars.next() {
                    text.push(c);
                }
            }
            if found_close && chars.peek() == Some(&'(') {
                // 跳过 (url)
                chars.next();
                for nc in chars.by_ref() {
                    if nc == ')' {
                        break;
                    }
                }
                result.push_str(&text);
            } else {
                result.push('[');
                result.push_str(&text);
                if found_close {
                    result.push(']');
                }
            }
        } else {
            result.push(c);
        }
    }
    result
}

/// 截断文本到 max_len 字符，超出部分以 "..." 结尾。
fn truncate_text(s: &str, max_len: usize) -> String {
    if s.chars().count() <= max_len {
        return s.to_string();
    }
    let truncated: String = s.chars().take(max_len).collect();
    format!("{}...", truncated)
}

// ═══════ SOPs ═══════

/// 查询所有 SOP，按创建时间倒序。
#[tauri::command]
pub fn get_sops(state: State<AppState>) -> Result<Vec<Sop>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[sops] get_sops lock failed: error={}", e);
        e.to_string()
    })?;
    crate::db::ensure_sops_schema(&db).map_err(|e| {
        log::error!("[sops] get_sops ensure_sops_schema failed: error={}", e);
        e.to_string()
    })?;
    let mut stmt = db
        .prepare("SELECT id, skill_id, title, content, source, sort_order, created_at, updated_at FROM sops ORDER BY updated_at DESC, sort_order ASC")
        .map_err(|e| {
            log::error!("[sops] get_sops prepare failed: error={}", e);
            e.to_string()
        })?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Sop {
                id: row.get(0)?,
                skill_id: row.get(1)?,
                title: row.get(2)?,
                content: row.get(3)?,
                source: row.get(4)?,
                sort_order: row.get(5)?,
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
            })
        })
        .map_err(|e| {
            log::error!("[sops] get_sops query_map failed: error={}", e);
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// 查询单个 SOP。
#[tauri::command]
pub fn get_sop(state: State<AppState>, id: String) -> Result<Option<Sop>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[sops] get_sop lock failed: id={} error={}", id, e);
        e.to_string()
    })?;
    crate::db::ensure_sops_schema(&db).map_err(|e| {
        log::error!("[sops] get_sop ensure_sops_schema failed: error={}", e);
        e.to_string()
    })?;
    let row = db
        .query_row(
            "SELECT id, skill_id, title, content, source, sort_order, created_at, updated_at FROM sops WHERE id=?1",
            rusqlite::params![id],
            |row| {
                Ok(Sop {
                    id: row.get(0)?,
                    skill_id: row.get(1)?,
                    title: row.get(2)?,
                    content: row.get(3)?,
                    source: row.get(4)?,
                    sort_order: row.get(5)?,
                    created_at: row.get(6)?,
                    updated_at: row.get(7)?,
                })
            },
        )
        .map_err(|e| {
            log::error!("[sops] get_sop query failed: id={} error={}", id, e);
            e.to_string()
        })?;
    Ok(Some(row))
}

/// 创建 SOP（手工或 AI 生成后落库）。
#[tauri::command]
pub fn create_sop(
    state: State<AppState>,
    skill_id: Option<String>,
    title: String,
    content: String,
    source: String,
) -> Result<Sop, String> {
    let start = std::time::Instant::now();
    if title.trim().is_empty() {
        return Err("SOP 标题不能为空".to_string());
    }
    log::info!("[sops] create_sop: start title={}", title);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[sops] create_sop lock failed: duration_ms={} title={} error={}",
            start.elapsed().as_millis(),
            title,
            e
        );
        e.to_string()
    })?;
    crate::db::ensure_sops_schema(&db).map_err(|e| {
        log::error!(
            "[sops] create_sop ensure_sops_schema failed: duration_ms={} error={}",
            start.elapsed().as_millis(),
            e
        );
        e.to_string()
    })?;
    let id = format!("sop_{}", uuid::Uuid::new_v4().simple());
    let sort_order: i32 = db
        .query_row(
            "SELECT COALESCE(MAX(sort_order), 0) + 1 FROM sops",
            [],
            |r| r.get(0),
        )
        .unwrap_or(1);
    let now = now_str();
    db.execute(
        "INSERT INTO sops (id, skill_id, title, content, source, sort_order, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![id, skill_id, title.trim(), content, source, sort_order, now, now],
    )
    .map_err(|e| {
        log::error!(
            "[sops] create_sop insert failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    log::info!(
        "[sops] create_sop: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(Sop {
        id,
        skill_id,
        title: title.trim().to_string(),
        content,
        source,
        sort_order,
        created_at: now.clone(),
        updated_at: now,
    })
}

/// 更新 SOP 标题/内容。
#[tauri::command]
pub fn update_sop(
    state: State<AppState>,
    id: String,
    title: Option<String>,
    content: Option<String>,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    if let Some(ref t) = title {
        if t.trim().is_empty() {
            return Err("SOP 标题不能为空".to_string());
        }
    }
    log::info!("[sops] update_sop: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[sops] update_sop lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    if let Some(t) = title {
        db.execute(
            "UPDATE sops SET title=?1, updated_at=?2 WHERE id=?3",
            rusqlite::params![t.trim(), now_str(), id],
        )
        .map_err(|e| {
            log::error!(
                "[sops] update_sop title failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    }
    if let Some(c) = content {
        db.execute(
            "UPDATE sops SET content=?1, updated_at=?2 WHERE id=?3",
            rusqlite::params![c, now_str(), id],
        )
        .map_err(|e| {
            log::error!(
                "[sops] update_sop content failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    }
    log::info!(
        "[sops] update_sop: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 删除 SOP。
#[tauri::command]
pub fn delete_sop(state: State<AppState>, id: String) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!("[sops] delete_sop: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[sops] delete_sop lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute("DELETE FROM sops WHERE id=?1", rusqlite::params![id])
        .map_err(|e| {
            log::error!(
                "[sops] delete_sop failed: duration_ms={} id={} error={}",
                start.elapsed().as_millis(),
                id,
                e
            );
            e.to_string()
        })?;
    log::info!(
        "[sops] delete_sop: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
    Ok(())
}

/// 从 Skill 文件内容通过模板转换生成 SOP（不依赖 AI，确定性输出）。
/// 读取 skill 文件 → 模板拆解 → 创建 SOP 并返回。
#[tauri::command]
pub fn generate_sop_from_skill(state: State<AppState>, skill_id: String) -> Result<Sop, String> {
    generate_sop_from_skill_impl(&state, &skill_id)
}

/// generate_sop_from_skill 的可测核心：独立于 Tauri State，供命令与测试共用。
pub fn generate_sop_from_skill_impl(state: &AppState, skill_id: &str) -> Result<Sop, String> {
    log::info!("[sops] generate_sop_from_skill: skill_id={}", skill_id);

    // 读取 skill 元数据与文件路径
    let (skill_title, file_path) = {
        let db = state.db.lock().map_err(|e| {
            log::error!("[sops] generate_sop_from_skill lock failed: error={}", e);
            e.to_string()
        })?;
        crate::db::ensure_sops_schema(&db).map_err(|e| {
            log::error!(
                "[sops] generate_sop_from_skill ensure_sops_schema failed: error={}",
                e
            );
            e.to_string()
        })?;
        let row: (String, String) = db
            .query_row(
                "SELECT title, file_path FROM skills WHERE id=?1",
                rusqlite::params![skill_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|e| {
                log::error!(
                    "[sops] generate_sop_from_skill skill not found: id={} error={}",
                    skill_id,
                    e
                );
                "未找到对应 Skill".to_string()
            })?;
        row
    };

    // 校验文件路径在允许根目录内，并读取内容
    let allowed_roots = crate::fs::get_allowed_roots(state).map_err(|e| {
        log::error!(
            "[sops] generate_sop_from_skill get_allowed_roots failed: error={}",
            e
        );
        e
    })?;
    let safe = crate::fs::validate_path_any_root(&file_path, &allowed_roots).map_err(|e| {
        log::error!(
            "[sops] generate_sop_from_skill validate_path failed: path={} error={}",
            file_path,
            e
        );
        e
    })?;
    let content = std::fs::read_to_string(&safe).map_err(|e| {
        log::error!(
            "[sops] generate_sop_from_skill read file failed: path={} error={}",
            file_path,
            e
        );
        format!("读取 Skill 文件失败: {}", e)
    })?;
    if content.trim().is_empty() {
        return Err("Skill 文件内容为空，无法生成 SOP".to_string());
    }

    // 模板转换生成 SOP（确定性，无 AI 依赖）
    let (title, sop_content) = build_sop_from_skill(&skill_title, &content);

    // 落库
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[sops] generate_sop_from_skill write lock failed: error={}",
            e
        );
        e.to_string()
    })?;
    let id = format!("sop_{}", uuid::Uuid::new_v4().simple());
    let sort_order: i32 = db
        .query_row(
            "SELECT COALESCE(MAX(sort_order), 0) + 1 FROM sops",
            [],
            |r| r.get(0),
        )
        .unwrap_or(1);
    let now = now_str();
    db.execute(
        "INSERT INTO sops (id, skill_id, title, content, source, sort_order, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![id, Some(skill_id.to_string()), title, sop_content, "template", sort_order, now, now],
    )
    .map_err(|e| {
        log::error!("[sops] generate_sop_from_skill insert failed: error={}", e);
        e.to_string()
    })?;

    log::info!(
        "[sops] generate_sop_from_skill done: id={} skill_id={}",
        id,
        skill_id
    );
    Ok(Sop {
        id,
        skill_id: Some(skill_id.to_string()),
        title,
        content: sop_content,
        source: "template".to_string(),
        sort_order,
        created_at: now.clone(),
        updated_at: now,
    })
}

/// 从 SKILL.md 内容确定性生成 SOP（模板转换，替代 AI 拆解）。
///
/// 输入遵循 DeepTutor 规范（frontmatter + Markdown 章节），输出固定模板：
/// - `## 目标`：frontmatter description → excerpt → soul → 正文首段
/// - `## 适用范围`：frontmatter capabilities + allowed_tools
/// - `## 执行步骤`：标题命中步骤关键词的正文章节（`##` 降级为 `###`）
/// - `## 注意事项`：标题命中注意关键词的正文章节
/// - `## 详细说明`：其余章节原文保留（信息零丢失）
///
/// 空槽位整段省略。返回 (sop_title, sop_markdown)。
fn build_sop_from_skill(skill_title: &str, content: &str) -> (String, String) {
    /// 步骤类章节标题关键词（小写包含匹配）。
    const STEP_HINTS: &[&str] = &[
        "步骤", "流程", "如何", "使用", "操作", "step", "how", "usage", "workflow",
    ];
    /// 注意事项类章节标题关键词。
    const CAUTION_HINTS: &[&str] = &["注意", "警告", "风险", "禁", "caution", "warning"];

    // 1. 分离 frontmatter 与正文
    let (fm_json, body) = crate::fs::parse_frontmatter_internal(content);
    let fm: serde_json::Value = serde_json::from_str(&fm_json).unwrap_or(serde_json::Value::Null);

    // 2. frontmatter 槽位：目标（description → excerpt → soul）
    let goal = ["description", "excerpt", "soul"]
        .iter()
        .find_map(|k| fm.get(*k).and_then(extract_frontmatter_string));
    let capabilities = fm
        .get("capabilities")
        .and_then(extract_frontmatter_string_array);
    let allowed_tools = fm
        .get("allowed_tools")
        .and_then(extract_frontmatter_string_array);

    // 3. 正文按 `## ` 切分章节；`# ` 一级标题跳过（SOP 有自己的标题）
    let mut preamble_lines: Vec<&str> = Vec::new();
    let mut sections: Vec<(String, Vec<&str>)> = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("## ") {
            sections.push((rest.trim().to_string(), Vec::new()));
        } else if trimmed.strip_prefix("# ").is_some() {
            continue; // 一级标题为 skill 自身标题，跳过（### 等更深标题保留为章节内容）
        } else if let Some(last) = sections.last_mut() {
            last.1.push(line);
        } else {
            preamble_lines.push(line);
        }
    }

    // 4. 章节分类：步骤 / 注意 / 其余
    let mut step_secs: Vec<String> = Vec::new();
    let mut caution_secs: Vec<String> = Vec::new();
    let mut other_secs: Vec<String> = Vec::new();
    for (title, lines) in &sections {
        let lower = title.to_lowercase();
        let rendered = if lines.is_empty() {
            format!("### {}", title)
        } else {
            // trim：去除章节首尾空行，保证 `### 标题\n正文` 紧凑格式
            format!("### {}\n{}", title, lines.join("\n").trim())
        };
        if STEP_HINTS.iter().any(|h| lower.contains(h)) {
            step_secs.push(rendered);
        } else if CAUTION_HINTS.iter().any(|h| lower.contains(h)) {
            caution_secs.push(rendered);
        } else {
            other_secs.push(rendered);
        }
    }

    // 5. 目标降级链兜底：frontmatter 缺失时取 preamble 首个非空段
    let goal = goal.or_else(|| {
        preamble_lines
            .iter()
            .map(|l| l.trim())
            .find(|l| !l.is_empty())
            .map(|l| l.to_string())
    });

    // 6. 组装 SOP（空槽位省略）
    let sop_title = format!("{} 操作手册", skill_title);
    let mut out = String::new();
    out.push_str(&format!("# {}\n", sop_title));
    if let Some(g) = &goal {
        out.push_str(&format!("\n## 目标\n\n{}\n", g));
    }
    if capabilities.is_some() || allowed_tools.is_some() {
        out.push_str("\n## 适用范围\n");
        if let Some(caps) = &capabilities {
            out.push_str(&format!("\n- 能力：{}\n", caps.join("、")));
        }
        if let Some(tools) = &allowed_tools {
            out.push_str(&format!("\n- 工具：{}\n", tools.join("、")));
        }
    }
    if !step_secs.is_empty() {
        out.push_str(&format!("\n## 执行步骤\n\n{}\n", step_secs.join("\n\n")));
    }
    if !caution_secs.is_empty() {
        out.push_str(&format!("\n## 注意事项\n\n{}\n", caution_secs.join("\n\n")));
    }
    if !other_secs.is_empty() {
        out.push_str(&format!("\n## 详细说明\n\n{}\n", other_secs.join("\n\n")));
    }
    (sop_title, out.trim().to_string())
}

// ═══════ Tests ═══════

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// 构造临时 SKILL.md 文件并写入指定 frontmatter 内容。
    /// 返回文件路径，测试结束后由调用方负责清理。
    fn write_temp_skill(content: &str) -> tempfile::NamedTempFile {
        let mut f = tempfile::NamedTempFile::new().expect("create temp file");
        f.write_all(content.as_bytes()).expect("write temp file");
        f
    }

    /// U3：parse_skill_extended_fields 从完整 frontmatter 提取 3 个字段
    #[test]
    fn test_parse_skill_extended_fields_full() {
        let content = "---\n\
            title: Research Assistant\n\
            soul: 你是一位严谨的研究助手\n\
            capabilities: [chat, research]\n\
            allowed_tools: [search_kb_notes, read_file]\n\
            ---\n\
            # Research Assistant\n\n正文内容";
        let f = write_temp_skill(content);
        let (soul, caps, tools) = parse_skill_extended_fields(f.path().to_str().unwrap());
        assert_eq!(soul.as_deref(), Some("你是一位严谨的研究助手"));
        assert_eq!(caps, Some(vec!["chat".to_string(), "research".to_string()]));
        assert_eq!(
            tools,
            Some(vec!["search_kb_notes".to_string(), "read_file".to_string()])
        );
    }

    /// U3：缺少新字段时返回 (None, None, None)
    #[test]
    fn test_parse_skill_extended_fields_missing_returns_none() {
        let content = "---\n\
            title: Plain Skill\n\
            description: A plain skill without U3 fields\n\
            ---\n\
            正文";
        let f = write_temp_skill(content);
        let (soul, caps, tools) = parse_skill_extended_fields(f.path().to_str().unwrap());
        assert!(soul.is_none());
        assert!(caps.is_none());
        assert!(tools.is_none());
    }

    /// U3：无 frontmatter 时返回 (None, None, None)
    #[test]
    fn test_parse_skill_extended_fields_no_frontmatter() {
        let content = "# Plain Markdown\n\n无 frontmatter";
        let f = write_temp_skill(content);
        let (soul, caps, tools) = parse_skill_extended_fields(f.path().to_str().unwrap());
        assert!(soul.is_none());
        assert!(caps.is_none());
        assert!(tools.is_none());
    }

    /// U3：文件不存在时返回 (None, None, None)
    #[test]
    fn test_parse_skill_extended_fields_file_not_found() {
        let (soul, caps, tools) = parse_skill_extended_fields("/nonexistent/path/SKILL.md");
        assert!(soul.is_none());
        assert!(caps.is_none());
        assert!(tools.is_none());
    }

    /// U3：soul 字段为空字符串时返回 None
    #[test]
    fn test_parse_skill_extended_fields_empty_soul() {
        let content = "---\nsoul: \"\"\ncapabilities: [chat]\n---\n正文";
        let f = write_temp_skill(content);
        let (soul, caps, _tools) = parse_skill_extended_fields(f.path().to_str().unwrap());
        assert!(soul.is_none());
        assert_eq!(caps, Some(vec!["chat".to_string()]));
    }

    /// U3：extract_frontmatter_string_array 支持 inline 数组 `[a, b]`
    #[test]
    fn test_extract_array_inline_format() {
        let v = serde_json::Value::String("[chat, research, destructive]".into());
        let arr = extract_frontmatter_string_array(&v).expect("non-none");
        assert_eq!(arr, vec!["chat", "research", "destructive"]);
    }

    /// U3：extract_frontmatter_string_array 支持带引号的 inline 数组 `["a", "b"]`
    #[test]
    fn test_extract_array_inline_quoted() {
        let v = serde_json::Value::String(r#"["chat","research"]"#.into());
        let arr = extract_frontmatter_string_array(&v).expect("non-none");
        assert_eq!(arr, vec!["chat", "research"]);
    }

    /// U3：extract_frontmatter_string_array 支持原生 JSON 数组
    #[test]
    fn test_extract_array_json_native() {
        let v = serde_json::json!(["chat", "research"]);
        let arr = extract_frontmatter_string_array(&v).expect("non-none");
        assert_eq!(arr, vec!["chat", "research"]);
    }

    /// U3：extract_frontmatter_string_array 单字符串视为单元素数组
    #[test]
    fn test_extract_array_single_string() {
        let v = serde_json::Value::String("chat".into());
        let arr = extract_frontmatter_string_array(&v).expect("non-none");
        assert_eq!(arr, vec!["chat"]);
    }

    /// U3：extract_frontmatter_string_array 空数组返回 None
    #[test]
    fn test_extract_array_empty_returns_none() {
        let v = serde_json::Value::String("[]".into());
        assert!(extract_frontmatter_string_array(&v).is_none());
        let v2 = serde_json::Value::String("".into());
        assert!(extract_frontmatter_string_array(&v2).is_none());
        let v3 = serde_json::Value::Array(vec![]);
        assert!(extract_frontmatter_string_array(&v3).is_none());
    }

    /// U3：extract_frontmatter_string 空字符串返回 None
    #[test]
    fn test_extract_string_empty_returns_none() {
        assert!(extract_frontmatter_string(&serde_json::Value::String("".into())).is_none());
        assert!(extract_frontmatter_string(&serde_json::Value::String("   ".into())).is_none());
        assert!(extract_frontmatter_string(&serde_json::Value::Null).is_none());
    }

    /// U3：向后兼容 — 旧 Skill 结构反序列化（无 soul/capabilities/allowed_tools）
    #[test]
    fn test_skill_struct_backward_compatible() {
        let json = r#"{
            "id": "test-1",
            "title": "Test Skill",
            "excerpt": "An excerpt",
            "tags": "[]",
            "file_path": "/tmp/test.md",
            "category": "_uncategorized",
            "sort_order": 0
        }"#;
        let skill: Skill = serde_json::from_str(json).expect("deserialize");
        assert_eq!(skill.id, "test-1");
        assert!(skill.soul.is_none());
        assert!(skill.capabilities.is_none());
        assert!(skill.allowed_tools.is_none());
    }

    /// U3：Skill 结构正向序列化/反序列化（含 3 个新字段）
    #[test]
    fn test_skill_struct_roundtrip_with_extended_fields() {
        let skill = Skill {
            id: "test-2".into(),
            title: "DeepTutor Skill".into(),
            excerpt: "Has extended fields".into(),
            tags: "[]".into(),
            file_path: "/tmp/deep.md".into(),
            category: "research".into(),
            sort_order: 1,
            soul: Some("你是研究助手".into()),
            capabilities: Some(vec!["chat".into(), "research".into()]),
            allowed_tools: Some(vec!["search_kb_notes".into()]),
        };
        let json = serde_json::to_string(&skill).expect("serialize");
        let parsed: Skill = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.id, "test-2");
        assert_eq!(parsed.soul.as_deref(), Some("你是研究助手"));
        assert_eq!(
            parsed.capabilities,
            Some(vec!["chat".to_string(), "research".to_string()])
        );
        assert_eq!(
            parsed.allowed_tools,
            Some(vec!["search_kb_notes".to_string()])
        );
    }

    /// SOP 模板：完整 frontmatter + 三类章节 → 全槽位输出，章节正确分类
    #[test]
    fn test_build_sop_from_skill_full_structure() {
        let content = "---\n\
            title: Research Assistant\n\
            description: 帮助用户完成文献调研\n\
            capabilities: [chat, research]\n\
            allowed_tools: [search_kb, read_file]\n\
            ---\n\
            # Research Assistant\n\n\
            ## 使用步骤\n\n1. 确定主题\n2. 检索文献\n\n\
            ## 注意事项\n\n引用需标注来源\n\n\
            ## 背景\n\n本技能面向科研场景";
        let (title, sop) = build_sop_from_skill("Research Assistant", content);
        assert_eq!(title, "Research Assistant 操作手册");
        assert!(sop.starts_with("# Research Assistant 操作手册\n"));
        // 目标取 description
        assert!(sop.contains("## 目标\n\n帮助用户完成文献调研"));
        // 适用范围含能力与工具
        assert!(sop.contains("## 适用范围"));
        assert!(sop.contains("- 能力：chat、research"));
        assert!(sop.contains("- 工具：search_kb、read_file"));
        // 步骤章节降级为 ### 并落入执行步骤
        assert!(sop.contains("## 执行步骤\n\n### 使用步骤\n1. 确定主题"));
        // 注意章节
        assert!(sop.contains("## 注意事项\n\n### 注意事项\n引用需标注来源"));
        // 其余章节保留在详细说明
        assert!(sop.contains("## 详细说明\n\n### 背景\n本技能面向科研场景"));
    }

    /// SOP 模板：frontmatter 目标字段缺失 → 降级取正文 preamble 首个非空段
    #[test]
    fn test_build_sop_from_skill_goal_fallback_to_preamble() {
        let content = "---\ntitle: Plain\n---\n\n这是正文首段，将作为目标。\n\n## 步骤\n\n做一件事";
        let (_, sop) = build_sop_from_skill("Plain", content);
        assert!(sop.contains("## 目标\n\n这是正文首段，将作为目标。"));
        assert!(sop.contains("## 执行步骤"));
    }

    /// SOP 模板：英文标题命中关键词 → step/how 归步骤、warning 归注意事项
    #[test]
    fn test_build_sop_from_skill_english_section_hints() {
        let content = "Intro line.\n\n## How to Use\n\nRun it.\n\n## Warning\n\nBe careful.";
        let (_, sop) = build_sop_from_skill("Tool", content);
        // "how" 命中步骤（小写包含匹配）
        assert!(sop.contains("### How to Use"));
        let step_pos = sop.find("## 执行步骤").expect("steps section");
        let caution_pos = sop.find("## 注意事项").expect("caution section");
        assert!(step_pos < caution_pos, "步骤应在注意事项之前");
        assert!(sop.contains("### Warning\nBe careful."));
    }

    /// SOP 模板：纯文本无章节 → 仅目标，无执行步骤/注意事项/详细说明
    #[test]
    fn test_build_sop_from_skill_plain_text_only() {
        let content = "只有一段描述文字，没有任何章节结构。";
        let (title, sop) = build_sop_from_skill("Simple", content);
        assert_eq!(title, "Simple 操作手册");
        assert!(sop.contains("## 目标\n\n只有一段描述文字"));
        assert!(!sop.contains("## 执行步骤"));
        assert!(!sop.contains("## 注意事项"));
        assert!(!sop.contains("## 详细说明"));
        assert!(!sop.contains("## 适用范围"));
    }

    /// SOP 模板：空内容章节（仅标题无正文）→ 标题保留为 ### 行
    #[test]
    fn test_build_sop_from_skill_empty_section_keeps_title() {
        let content = "描述。\n\n## 操作流程\n\n正文后置空标题：\n\n## 售后";
        let (_, sop) = build_sop_from_skill("S", content);
        // "售后" 不命中任何关键词 → 详细说明；空章节仅保留标题行
        assert!(sop.contains("### 售后"));
        assert!(sop.contains("### 操作流程"));
    }

    // ═══════ generate_sop_from_skill_impl 功能测试（完整链路） ═══════

    use crate::db::{init_database, AppState};
    use rusqlite::Connection;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};
    use tokio::sync::Notify;

    /// 构造测试用 AppState（in-memory DB，与生产 schema 一致）。
    fn sop_test_state() -> AppState {
        let conn = Connection::open_in_memory().unwrap();
        init_database(&conn).unwrap();
        AppState {
            db: Mutex::new(conn),
            sentinel_dirty: Arc::new(AtomicBool::new(false)),
            sentinel_notify: Arc::new(Notify::new()),
            sentinel_enabled: Arc::new(AtomicBool::new(false)),
            mcp_manager: Arc::new(Mutex::new(crate::agent::mcp::McpServerManager::new())),
            feishu_client: Arc::new(tokio::sync::Mutex::new(
                crate::adapter::feishu::FeishuClient::new().unwrap(),
            )),
            knowledge: crate::db::mock_knowledge(),
            agent_cancel: Arc::new(AtomicBool::new(false)),
            agent_inbox: Arc::new(Mutex::new(std::collections::VecDeque::new())),
        }
    }

    /// 构造完整 skill fixture：临时目录写 SKILL.md + skills 表插记录 + settings 设 skills_root。
    /// 返回 (state, skill_id)。
    fn setup_skill_fixture(title: &str, content: &str) -> (AppState, String) {
        let state = sop_test_state();
        let dir =
            std::env::temp_dir().join(format!("po_sop_test_{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("SKILL.md");
        std::fs::write(&file, content).unwrap();

        let skill_id = format!("skill_test_{}", uuid::Uuid::new_v4().simple());
        {
            let conn = state.db.lock().unwrap();
            conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES ('skills_root', ?1)",
                rusqlite::params![dir.to_string_lossy().to_string()],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO skills (id, title, excerpt, tags, file_path, category, sort_order) VALUES (?1, ?2, '', '[]', ?3, '_uncategorized', 0)",
                rusqlite::params![skill_id, title, file.to_string_lossy().to_string()],
            )
            .unwrap();
        }
        (state, skill_id)
    }

    /// 功能：完整链路（skill 记录 → 文件读取 → 路径校验 → 模板生成 → 落库 → 返回）
    #[test]
    fn test_generate_sop_impl_happy_path() {
        let content = "---\n\
            title: 部署助手\n\
            description: 自动化部署前端应用\n\
            capabilities: [build, deploy]\n\
            allowed_tools: [run_cmd, read_file]\n\
            ---\n\
            # 部署助手\n\n\
            ## 操作步骤\n\n1. 安装依赖\n2. 构建产物\n\n\
            ## 注意事项\n\n生产环境部署需二次确认";
        let (state, skill_id) = setup_skill_fixture("部署助手", content);

        let sop = generate_sop_from_skill_impl(&state, &skill_id).expect("generate sop");

        // 返回结构验证
        assert!(sop.id.starts_with("sop_"), "id 应以 sop_ 前缀");
        assert_eq!(sop.skill_id.as_deref(), Some(skill_id.as_str()));
        assert_eq!(sop.title, "部署助手 操作手册");
        assert_eq!(sop.source, "template");
        assert!(sop.content.contains("## 目标\n\n自动化部署前端应用"));
        assert!(sop.content.contains("- 能力：build、deploy"));
        assert!(sop.content.contains("- 工具：run_cmd、read_file"));
        assert!(sop.content.contains("### 操作步骤\n1. 安装依赖"));
        assert!(sop
            .content
            .contains("## 注意事项\n\n### 注意事项\n生产环境部署需二次确认"));

        // DB 落库验证（独立会话读取，非仅返回值）
        let conn = state.db.lock().unwrap();
        let (count, db_source, db_skill_id): (i64, String, String) = conn
            .query_row(
                "SELECT COUNT(*), MAX(source), MAX(skill_id) FROM sops",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(count, 1);
        assert_eq!(db_source, "template");
        assert_eq!(db_skill_id, skill_id);
    }

    /// 功能：skill_id 不存在 → 明确错误"未找到对应 Skill"，且不落库
    #[test]
    fn test_generate_sop_impl_skill_not_found() {
        let (state, _) = setup_skill_fixture("任意", "内容");
        let err = generate_sop_from_skill_impl(&state, "skill_nonexistent")
            .expect_err("should error for missing skill");
        assert_eq!(err, "未找到对应 Skill");
        let conn = state.db.lock().unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM sops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0, "失败时不应写入 sops");
    }

    /// 功能：文件路径存在记录但文件已删除 → 读取失败错误
    #[test]
    fn test_generate_sop_impl_file_missing() {
        let (state, skill_id) = setup_skill_fixture("任意", "内容");
        // 找到 fixture 文件并删除，模拟文件丢失
        let file_path: String = {
            let conn = state.db.lock().unwrap();
            conn.query_row(
                "SELECT file_path FROM skills WHERE id=?1",
                rusqlite::params![skill_id],
                |r| r.get(0),
            )
            .unwrap()
        };
        std::fs::remove_file(&file_path).unwrap();

        let err = generate_sop_from_skill_impl(&state, &skill_id)
            .expect_err("should error for missing file");
        assert!(
            err.contains("读取 Skill 文件失败"),
            "错误信息应含读取失败提示，实际：{}",
            err
        );
    }

    /// 功能：SKILL.md 内容为空/纯空白 → 明确错误，不生成空 SOP
    #[test]
    fn test_generate_sop_impl_empty_content() {
        let (state, skill_id) = setup_skill_fixture("空技能", "   \n\n  ");
        let err = generate_sop_from_skill_impl(&state, &skill_id)
            .expect_err("should error for empty content");
        assert_eq!(err, "Skill 文件内容为空，无法生成 SOP");
    }

    /// 功能：file_path 越界（skills_root 之外的目录）→ 路径校验拒绝
    #[test]
    fn test_generate_sop_impl_path_outside_roots() {
        let (state, skill_id) = setup_skill_fixture("任意", "内容");
        // 构造一个 root 之外的兄弟目录文件
        let outside =
            std::env::temp_dir().join(format!("po_sop_outside_{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&outside).unwrap();
        let outside_file = outside.join("evil.md");
        std::fs::write(&outside_file, "越界内容").unwrap();
        {
            let conn = state.db.lock().unwrap();
            conn.execute(
                "UPDATE skills SET file_path=?1 WHERE id=?2",
                rusqlite::params![outside_file.to_string_lossy().to_string(), skill_id],
            )
            .unwrap();
        }

        let err = generate_sop_from_skill_impl(&state, &skill_id)
            .expect_err("should deny path outside roots");
        assert!(
            err.contains("Access denied"),
            "应触发路径校验拒绝，实际：{}",
            err
        );
    }

    /// 功能：连续生成多条 SOP → sort_order 递增，全部落库
    #[test]
    fn test_generate_sop_impl_sort_order_increments() {
        let (state, skill_id) = setup_skill_fixture("迭代", "描述。\n\n## 步骤\n\n第一步");
        let sop1 = generate_sop_from_skill_impl(&state, &skill_id).unwrap();
        let sop2 = generate_sop_from_skill_impl(&state, &skill_id).unwrap();

        assert_eq!(sop1.sort_order + 1, sop2.sort_order, "sort_order 应递增");
        assert_ne!(sop1.id, sop2.id, "每次生成独立 id");
        let conn = state.db.lock().unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM sops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 2, "两条 SOP 均应落库");
    }
}
