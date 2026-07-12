// Skill Tauri commands: CRUD, directory scan, and category management.

use super::{now_str, Skill, SkillCategory};
use crate::adapter::first_available_provider;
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
        .prepare("SELECT id, title, excerpt, tags, file_path, category, sort_order FROM skills ORDER BY category ASC, sort_order ASC, updated_at DESC")
        .map_err(|e| {
            log::error!("[skills] get_skills prepare failed: error={}", e);
            e.to_string()
        })?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Skill {
                id: row.get(0)?,
                title: row.get(1)?,
                excerpt: row.get(2)?,
                tags: row.get(3)?,
                file_path: row.get(4)?,
                category: row.get(5)?,
                sort_order: row.get(6)?,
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
#[tauri::command]
pub fn upsert_skill(
    state: State<AppState>,
    id: String,
    title: String,
    excerpt: String,
    tags: String,
    file_path: String,
) -> Result<(), String> {
    log::info!("[skills] upsert_skill: id={} title={}", id, title);
    let db = state.db.lock().map_err(|e| {
        log::error!("[skills] upsert_skill lock failed: id={} error={}", id, e);
        e.to_string()
    })?;
    db.execute("INSERT INTO skills (id, title, excerpt, tags, file_path, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT(id) DO UPDATE SET title=?2, excerpt=?3, tags=?4, updated_at=?6", rusqlite::params![id, title, excerpt, tags, file_path, now_str()]).map_err(|e| {
        log::error!("[skills] upsert_skill db failed: id={} error={}", id, e);
        e.to_string()
    })?;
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
    let skills_root = crate::db::get_setting_sync(&db, "skills_root").unwrap_or_default();
    let workspace_root = crate::db::get_setting_sync(&db, "workspace_root").unwrap_or_default();

    // 取前 3 个 skill 标题作为样本
    let mut stmt = db
        .prepare("SELECT id, title, excerpt, tags, category FROM skills LIMIT 3")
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
            Ok(format!(
                "  - id={}\n    title='{}'\n    excerpt='{}'\n    tags={}\n    category='{}'",
                id, title, excerpt, tags, cat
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
         - workspace_root: '{}'\n\
         - skills_root: '{}'\n\
         前3条样本:\n{}",
        skill_count,
        cat_count,
        uncategorized_count,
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
    if name.trim().is_empty() {
        return Err("分类名称不能为空".to_string());
    }
    log::info!("[skills] create_skill_category: name={}", name);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[skills] create_skill_category lock failed: name={} error={}",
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
            "[skills] create_skill_category db failed: name={} error={}",
            name,
            e
        );
        e.to_string()
    })?;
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
    if id == "_uncategorized" && name.is_some() {
        return Err("「未分类」不可重命名".to_string());
    }
    log::info!("[skills] update_skill_category: id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[skills] update_skill_category lock failed: id={} error={}",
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
                "[skills] update_skill_category update name failed: id={} error={}",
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
                "[skills] update_skill_category update color failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
    Ok(())
}

/// 删除分类。旗下 skill 归入「未分类」。「未分类」不可删除。
#[tauri::command]
pub fn delete_skill_category(state: State<AppState>, id: String) -> Result<(), String> {
    if id == "_uncategorized" {
        return Err("「未分类」不可删除".to_string());
    }
    log::info!("[skills] delete_skill_category: id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[skills] delete_skill_category lock failed: id={} error={}",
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
            "[skills] delete_skill_category update skills failed: id={} error={}",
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
            "[skills] delete_skill_category delete failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })?;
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
    log::info!(
        "[skills] move_skill_category: skill_id={} new_category_id={}",
        skill_id,
        new_category_id
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[skills] move_skill_category lock failed: skill_id={} error={}",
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
            "[skills] move_skill_category db failed: skill_id={} error={}",
            skill_id,
            e
        );
        e.to_string()
    })?;
    Ok(())
}

/// 批量重排分类顺序。传入按新顺序排列的 id 数组。
#[tauri::command]
pub fn reorder_skill_categories(state: State<AppState>, ids: Vec<String>) -> Result<(), String> {
    log::info!("[skills] reorder_skill_categories: count={}", ids.len());
    let db = state.db.lock().map_err(|e| {
        log::error!("[skills] reorder_skill_categories lock failed: error={}", e);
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
                "[skills] reorder_skill_categories update failed: id={} error={}",
                id,
                e
            );
            e.to_string()
        })?;
    }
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
    log::info!("[skills] scan_skills_directory: dir_path={}", dir_path);
    let allowed_roots = crate::fs::get_allowed_roots(&state).map_err(|e| {
        log::error!(
            "[skills] scan_skills_directory get_allowed_roots failed: dir_path={} error={}",
            dir_path,
            e
        );
        e
    })?;
    let safe = crate::fs::validate_path_any_root(&dir_path, &allowed_roots).map_err(|e| {
        log::error!(
            "[skills] scan_skills_directory validate_path_any_root failed: dir_path={} error={}",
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
            log::error!("[skills] scan_skills_directory lock failed: error={}", e);
            e.to_string()
        })?;
        crate::db::ensure_skills_schema(&db).map_err(|e| {
            log::error!(
                "[skills] scan_skills_directory ensure_skills_schema failed: error={}",
                e
            );
            e.to_string()
        })?;
    }
    let mut scanned: Vec<Skill> = Vec::new();
    let entries = crate::fs::walk_dir_for_md(&safe, 0).map_err(|e| {
        log::error!(
            "[skills] scan_skills_directory walk_dir_for_md failed: dir_path={} error={}",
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
                    "[skills] scan_skills_directory read_to_string failed: path={} error={}",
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
        // （避免逐文件同步调用 AI CLI 导致扫描分钟级阻塞）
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
                    "[skills] scan_skills_directory lock (category) failed: tag={} error={}",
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
                    log::error!("[skills] scan_skills_directory insert category failed: name={} error={}", first_tag, e);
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
                "[skills] scan_skills_directory lock (upsert) failed: title={} error={}",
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
        // 仅在首次插入时设置 category（已存在的 skill 保留用户手动调整的分类）
        db.execute(
            "INSERT INTO skills (id, title, excerpt, tags, file_path, category, sort_order, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7) \
             ON CONFLICT(id) DO UPDATE SET title=?2, excerpt=?3, tags=?4, updated_at=?7",
            rusqlite::params![id, title, excerpt, tags, entry.path, category_id, now],
        )
        .map_err(|e| {
            log::error!("[skills] scan_skills_directory upsert skill failed: id={} error={}", id, e);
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
        drop(db);
        scanned.push(Skill {
            id,
            title,
            excerpt,
            tags,
            file_path: entry.path.clone(),
            category: current_category,
            sort_order: 0,
        });
    }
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

    // 预检查 AI 提供者是否可用（translate_to_chinese 内部会再次查找）
    if first_available_provider().is_none() {
        let _ = app.emit(
            "skill-translate-progress",
            serde_json::json!({ "done": 0, "total": 0, "current_title": "", "error": "无可用 AI 提供者" }),
        );
        return Err("无可用 AI 提供者".to_string());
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

        let translated = translate_to_chinese(excerpt).await;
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
/// 调用项目已集成的 AI CLI（claude/codex/gemini）执行翻译。
/// AI 不可用或调用失败时返回原文，不阻断扫描流程。
async fn translate_to_chinese(text: &str) -> String {
    if text.trim().is_empty() {
        return String::new();
    }
    if is_mostly_chinese(text) {
        return text.to_string();
    }

    let provider = match first_available_provider() {
        Some(p) => {
            log::info!("[skills] 翻译使用 AI 提供者: {}", p.display_name());
            p
        }
        None => {
            log::warn!("[skills] 无可用 AI 提供者，跳过翻译保留原文");
            return text.to_string();
        }
    };

    // 翻译 prompt：要求仅输出译文，不加解释
    let prompt = format!(
        "Translate the following English text to Simplified Chinese. \
         Output ONLY the translated text, no explanations, no quotes.\n\n\
         Text: {}",
        text
    );

    // 复用 adapter 层统一模板：spawn_blocking 捕获输出 + 错误处理。
    // 翻译失败（且零输出）时返回原文，不阻断批量翻译流程。
    match crate::adapter::run_provider_capture(provider, &prompt, None).await {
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
                text.push(chars.next().unwrap());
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
