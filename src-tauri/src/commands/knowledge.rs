// FTS5 本地知识库（P1-4）：全量重建索引 + 检索。
//
// 索引八类 DB 内已有内容：projects、task_subs（经 main→phase 关联 project_id）、
// dashboard_cards（仅 notes/memo）、skills、bookmarks（未归档）、learnings、decisions、strategy_docs。
// 仅维护 kb_fts 虚拟索引，不改业务数据，故 rebuild 不 mark dirty。

use crate::db::AppState;
use rusqlite::params;
use serde::Serialize;
use tauri::State;

#[derive(Debug, Serialize)]
pub struct KbHit {
    pub source_type: String, // 'project' | 'task' | 'note' | 'skill' | 'bookmark' | 'learning' | 'decision' | 'strategy'
    pub source_id: String,
    pub title: String,
    pub snippet: String,
    pub project_id: Option<String>,
}

/// 全量重建 kb_fts 索引（先清空再按 8 类来源 INSERT）。
/// 供启动预热与手动按钮共用；返回写入行数，幂等。
pub fn rebuild_kb_index_impl(state: &AppState) -> Result<usize, String> {
    log::info!("[knowledge] rebuild_kb_index: start");
    let mut conn = state.db.lock().map_err(|e| {
        log::error!("[knowledge] rebuild_kb_index db lock failed: error={}", e);
        e.to_string()
    })?;
    // 用事务包裹 DELETE + 8 条 INSERT，保证原子性：中途失败时 Transaction drop 自动回滚
    let tx = conn.transaction().map_err(|e| {
        log::error!(
            "[knowledge] rebuild_kb_index transaction begin failed: error={}",
            e
        );
        e.to_string()
    })?;
    // 清空虚拟索引：kb_fts 是内部内容（internal content）FTS5 表，
    // 'delete-all' 语法仅适用于 contentless/external content 表，故用标准 DELETE。
    tx.execute("DELETE FROM kb_fts", []).map_err(|e| {
        log::error!(
            "[knowledge] rebuild_kb_index delete kb_fts failed: error={}",
            e
        );
        e.to_string()
    })?;

    let count: usize = tx
        .execute(
            "INSERT INTO kb_fts(source_type, source_id, title, body, project_id) \
             SELECT 'project', id, title, description, id FROM projects",
            [],
        )
        .map_err(|e| {
            log::error!("[knowledge] rebuild_kb_index insert projects failed: error={}", e);
            e.to_string()
        })?
        + tx
            .execute(
                "INSERT INTO kb_fts(source_type, source_id, title, body, project_id) \
                 SELECT 'task', ts.id, ts.title, ts.title, tp.project_id \
                 FROM task_subs ts \
                 JOIN task_mains tm ON ts.main_id = tm.id \
                 JOIN task_phases tp ON tm.phase_id = tp.id",
                [],
            )
            .map_err(|e| {
                log::error!("[knowledge] rebuild_kb_index insert tasks failed: error={}", e);
                e.to_string()
            })?
        + tx
            .execute(
                "INSERT INTO kb_fts(source_type, source_id, title, body, project_id) \
                 SELECT 'note', dc.id, \
                        COALESCE(json_extract(dc.content,'$.title'),''), \
                        COALESCE(json_extract(dc.content,'$.text'), dc.content), \
                        NULL \
                 FROM dashboard_cards dc \
                 WHERE dc.card_type IN ('notes','memo')",
                [],
            )
            .map_err(|e| {
                log::error!("[knowledge] rebuild_kb_index insert notes failed: error={}", e);
                e.to_string()
            })?
        + tx
            .execute(
                "INSERT INTO kb_fts(source_type, source_id, title, body, project_id) \
                 SELECT 'skill', id, title, excerpt, NULL FROM skills",
                [],
            )
            .map_err(|e| {
                log::error!("[knowledge] rebuild_kb_index insert skills failed: error={}", e);
                e.to_string()
            })?
        // 书签：title + url + description + tags + notes + ai_summary 拼接为 body，仅索引未归档
        + tx
            .execute(
                "INSERT INTO kb_fts(source_type, source_id, title, body, project_id) \
                 SELECT 'bookmark', id, title, \
                        title || char(10) || url || char(10) || \
                        COALESCE(description,'') || char(10) || \
                        COALESCE(tags,'') || char(10) || \
                        COALESCE(notes,'') || char(10) || \
                        COALESCE(ai_summary,''), NULL \
                 FROM bookmarks WHERE archived=0",
                [],
            )
            .map_err(|e| {
                log::error!("[knowledge] rebuild_kb_index insert bookmarks failed: error={}", e);
                e.to_string()
            })?
    // learnings：索引 title + content
    + tx
        .execute(
            "INSERT INTO kb_fts(source_type, source_id, title, body, project_id) \
             SELECT 'learning', id, title, \
                    title || char(10) || COALESCE(content,''), NULL \
             FROM learnings",
            [],
        )
        .map_err(|e| {
            log::error!("[knowledge] rebuild_kb_index insert learnings failed: error={}", e);
            e.to_string()
        })?
    // decisions：索引 title + rationale
    + tx
        .execute(
            "INSERT INTO kb_fts(source_type, source_id, title, body, project_id) \
             SELECT 'decision', id, title, \
                    title || char(10) || COALESCE(rationale,''), NULL \
             FROM decisions",
            [],
        )
        .map_err(|e| {
            log::error!("[knowledge] rebuild_kb_index insert decisions failed: error={}", e);
            e.to_string()
        })?
    // strategy_docs：索引 title + content
    + tx
        .execute(
            "INSERT INTO kb_fts(source_type, source_id, title, body, project_id) \
             SELECT 'strategy', id, title, \
                    title || char(10) || COALESCE(content,''), NULL \
             FROM strategy_docs",
            [],
        )
        .map_err(|e| {
            log::error!("[knowledge] rebuild_kb_index insert strategy_docs failed: error={}", e);
            e.to_string()
        })?;

    tx.commit().map_err(|e| {
        log::error!("[knowledge] rebuild_kb_index commit failed: error={}", e);
        e.to_string()
    })?;
    Ok(count)
}

#[tauri::command]
pub async fn rebuild_kb_index(state: State<'_, AppState>) -> Result<usize, String> {
    rebuild_kb_index_impl(&state)
}

/// 检索核心（同步，供命令与测试复用）。
/// - 主路径：FTS5 trigram 子串检索（≥3 字符效果好，含中文 3+ 字，带排名）。
/// - 短查询回退：中文 2 字词（如「量子」「营销」）与短英文（如「AI」）不足 3 字符时
///   trigram 无法命中，改走 LIKE 扫描八张来源表，保证短词也能检索到。
///   注入防护：FTS5 查询做短语转义（去引号/反斜杠）；LIKE 模式额外转义 %/_` 通配符。
pub fn search_kb_impl(
    state: &AppState,
    query: String,
    limit: Option<i64>,
) -> Result<Vec<KbHit>, String> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let safe = format!("\"{}\"", query.replace(['"', '\\'], ""));
    let conn = state.db.lock().map_err(|e| {
        log::error!(
            "[knowledge] search_kb db lock failed: query={} error={}",
            query,
            e
        );
        e.to_string()
    })?;
    let lim = limit.unwrap_or(20);

    // 主路径：FTS5 trigram 排名检索
    let mut hits: Vec<KbHit> = {
        let mut stmt = conn
            .prepare(
                "SELECT source_type, source_id, title, \
                 snippet(kb_fts, 3, '[', ']', '…', 16) AS snippet, project_id \
                 FROM kb_fts WHERE kb_fts MATCH ?1 ORDER BY rank LIMIT ?2",
            )
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb prepare fts failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
        let rows = stmt
            .query_map(params![safe, lim], |r| {
                Ok(KbHit {
                    source_type: r.get(0)?,
                    source_id: r.get(1)?,
                    title: r.get(2)?,
                    snippet: r.get(3)?,
                    project_id: r.get(4)?,
                })
            })
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb query fts failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
        let mut v = Vec::new();
        for row in rows {
            v.push(row.map_err(|e| {
                log::error!(
                    "[knowledge] search_kb fts row failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?);
        }
        v
    };

    // 短查询回退：LIKE 扫描八张来源表（projects / skills / task_subs / dashboard_cards / bookmarks / learnings / decisions / strategy_docs）
    if query.chars().count() < 3 {
        let esc = query
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let like_pat = format!("%{}%", esc);
        let q_for_snip = query.replace(['"', '\\'], "");

        // projects
        let mut stmt = conn
            .prepare(
                "SELECT id, title, description FROM projects \
                 WHERE title LIKE ?1 ESCAPE '\\' OR description LIKE ?1 ESCAPE '\\'",
            )
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb prepare projects failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
        for row in stmt
            .query_map(params![like_pat], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb query projects failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?
        {
            let (id, title, body) = row.map_err(|e| {
                log::error!(
                    "[knowledge] search_kb projects row failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
            hits.push(KbHit {
                source_type: "project".to_string(),
                source_id: id,
                title,
                snippet: make_snippet(&body, &q_for_snip),
                project_id: None,
            });
        }

        // skills
        let mut stmt = conn
            .prepare(
                "SELECT id, title, excerpt FROM skills \
                 WHERE title LIKE ?1 ESCAPE '\\' OR excerpt LIKE ?1 ESCAPE '\\'",
            )
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb prepare skills failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
        for row in stmt
            .query_map(params![like_pat], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb query skills failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?
        {
            let (id, title, body) = row.map_err(|e| {
                log::error!(
                    "[knowledge] search_kb skills row failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
            hits.push(KbHit {
                source_type: "skill".to_string(),
                source_id: id,
                title,
                snippet: make_snippet(&body, &q_for_snip),
                project_id: None,
            });
        }

        // task_subs（经 main→phase 关联 project_id）
        let mut stmt = conn
            .prepare(
                "SELECT ts.id, ts.title, tp.project_id FROM task_subs ts \
                 JOIN task_mains tm ON ts.main_id = tm.id \
                 JOIN task_phases tp ON tm.phase_id = tp.id \
                 WHERE ts.title LIKE ?1 ESCAPE '\\'",
            )
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb prepare task_subs failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
        for row in stmt
            .query_map(params![like_pat], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb query task_subs failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?
        {
            let (id, title, pid) = row.map_err(|e| {
                log::error!(
                    "[knowledge] search_kb task_subs row failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
            hits.push(KbHit {
                source_type: "task".to_string(),
                source_id: id,
                title: title.clone(),
                snippet: make_snippet(&title, &q_for_snip),
                project_id: pid,
            });
        }

        // dashboard_cards（notes / memo）
        let mut stmt = conn
            .prepare(
                "SELECT dc.id, COALESCE(json_extract(dc.content,'$.title'),''), \
                        COALESCE(json_extract(dc.content,'$.text'), dc.content) \
                 FROM dashboard_cards dc \
                 WHERE dc.card_type IN ('notes','memo') AND dc.content LIKE ?1 ESCAPE '\\'",
            )
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb prepare notes failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
        for row in stmt
            .query_map(params![like_pat], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb query notes failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?
        {
            let (id, title, body) = row.map_err(|e| {
                log::error!(
                    "[knowledge] search_kb notes row failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
            hits.push(KbHit {
                source_type: "note".to_string(),
                source_id: id,
                title,
                snippet: make_snippet(&body, &q_for_snip),
                project_id: None,
            });
        }

        // bookmarks（未归档）
        let mut stmt = conn
            .prepare(
                "SELECT id, title, \
                        url || char(10) || COALESCE(description,'') || char(10) || \
                        COALESCE(tags,'') || char(10) || COALESCE(notes,'') || char(10) || \
                        COALESCE(ai_summary,'') \
                 FROM bookmarks WHERE archived=0 \
                 AND (title LIKE ?1 ESCAPE '\\' OR url LIKE ?1 ESCAPE '\\' \
                      OR description LIKE ?1 ESCAPE '\\' OR tags LIKE ?1 ESCAPE '\\' \
                      OR notes LIKE ?1 ESCAPE '\\' OR ai_summary LIKE ?1 ESCAPE '\\')",
            )
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb prepare bookmarks failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
        for row in stmt
            .query_map(params![like_pat], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb query bookmarks failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?
        {
            let (id, title, body) = row.map_err(|e| {
                log::error!(
                    "[knowledge] search_kb bookmarks row failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
            hits.push(KbHit {
                source_type: "bookmark".to_string(),
                source_id: id,
                title,
                snippet: make_snippet(&body, &q_for_snip),
                project_id: None,
            });
        }

        // learnings（索引 title + content）
        let mut stmt = conn
            .prepare(
                "SELECT id, title, content FROM learnings \
                 WHERE title LIKE ?1 ESCAPE '\\' OR content LIKE ?1 ESCAPE '\\'",
            )
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb prepare learnings failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
        for row in stmt
            .query_map(params![like_pat], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb query learnings failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?
        {
            let (id, title, body) = row.map_err(|e| {
                log::error!(
                    "[knowledge] search_kb learnings row failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
            hits.push(KbHit {
                source_type: "learning".to_string(),
                source_id: id,
                title,
                snippet: make_snippet(&body, &q_for_snip),
                project_id: None,
            });
        }

        // decisions（索引 title + rationale）
        let mut stmt = conn
            .prepare(
                "SELECT id, title, rationale FROM decisions \
                 WHERE title LIKE ?1 ESCAPE '\\' OR rationale LIKE ?1 ESCAPE '\\'",
            )
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb prepare decisions failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
        for row in stmt
            .query_map(params![like_pat], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb query decisions failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?
        {
            let (id, title, body) = row.map_err(|e| {
                log::error!(
                    "[knowledge] search_kb decisions row failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
            hits.push(KbHit {
                source_type: "decision".to_string(),
                source_id: id,
                title,
                snippet: make_snippet(&body, &q_for_snip),
                project_id: None,
            });
        }

        // strategy_docs（索引 title + content）
        let mut stmt = conn
            .prepare(
                "SELECT id, title, content FROM strategy_docs \
                 WHERE title LIKE ?1 ESCAPE '\\' OR content LIKE ?1 ESCAPE '\\'",
            )
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb prepare strategy_docs failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
        for row in stmt
            .query_map(params![like_pat], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| {
                log::error!(
                    "[knowledge] search_kb query strategy_docs failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?
        {
            let (id, title, body) = row.map_err(|e| {
                log::error!(
                    "[knowledge] search_kb strategy_docs row failed: query={} error={}",
                    query,
                    e
                );
                e.to_string()
            })?;
            hits.push(KbHit {
                source_type: "strategy".to_string(),
                source_id: id,
                title,
                snippet: make_snippet(&body, &q_for_snip),
                project_id: None,
            });
        }
    }

    hits.truncate(lim as usize);
    Ok(hits)
}

/// 生成匹配点居中的片段（按字符边界截断，避免 UTF-8 乱码）。
fn make_snippet(text: &str, q: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    let qchars: Vec<char> = q.chars().collect();
    let idx = if qchars.is_empty() {
        None
    } else {
        chars
            .windows(qchars.len())
            .position(|w| w == qchars.as_slice())
    };
    match idx {
        Some(i) => {
            let s = i.saturating_sub(16);
            let e = (i + qchars.len() + 16).min(chars.len());
            let mut snip: String = chars[s..e].iter().collect();
            if s > 0 {
                snip = format!("…{snip}");
            }
            if e < chars.len() {
                snip = format!("{snip}…");
            }
            snip
        }
        None => chars.iter().take(32).collect(),
    }
}

#[tauri::command]
pub async fn search_kb(
    state: State<'_, AppState>,
    query: String,
    limit: Option<i64>,
) -> Result<Vec<KbHit>, String> {
    search_kb_impl(&state, query, limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{init_database, AppState};
    use rusqlite::Connection;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};
    use tokio::sync::Notify;

    fn test_state() -> AppState {
        let conn = Connection::open_in_memory().unwrap();
        init_database(&conn).unwrap();
        AppState {
            db: Mutex::new(conn),
            sentinel_dirty: Arc::new(AtomicBool::new(false)),
            sentinel_notify: Arc::new(Notify::new()),
            sentinel_enabled: Arc::new(AtomicBool::new(false)),
        }
    }

    #[test]
    fn test_kb_rebuild_indexes_all_sources_and_search_returns_hits() {
        let state = test_state();
        // 注入可检索内容：projects + skills，含明确中文关键词
        state
            .db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO projects (id,title,description,owner,due_date,progress) \
                 VALUES ('p-quantum','量子计算原型验证','基于超导 qubits 的量子纠缠实验与纠错编码设计','','',0.0)",
                [],
            )
            .unwrap();
        state
            .db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO skills (id,title,excerpt) \
                 VALUES ('s-rust','Rust 并发','使用 Rust 编写高性能并发网络服务器的最佳实践')",
                [],
            )
            .unwrap();

        let count = rebuild_kb_index_impl(&state).unwrap();
        assert!(count >= 2, "应至少索引 project + skill 两条，实际 {count}");

        // 命中 project
        let hits = search_kb_impl(&state, "量子".to_string(), None).unwrap();
        assert!(!hits.is_empty(), "搜索 '量子' 应返回命中");
        assert!(
            hits.iter()
                .any(|h| h.source_type == "project" && h.source_id == "p-quantum"),
            "应命中量子计算项目，实际 {:?}",
            hits
        );
        // snippet 应包裹高亮标记且含关键词上下文
        let proj = hits.iter().find(|h| h.source_id == "p-quantum").unwrap();
        assert!(proj.snippet.contains("量子"), "snippet 应含关键词上下文");

        // 命中 skill
        let hits2 = search_kb_impl(&state, "Rust".to_string(), None).unwrap();
        assert!(
            hits2
                .iter()
                .any(|h| h.source_type == "skill" && h.source_id == "s-rust"),
            "应命中 Rust skill"
        );
    }

    #[test]
    fn test_kb_rebuild_is_idempotent() {
        let state = test_state();
        state
            .db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO projects (id,title,description) VALUES ('p1','项目一','描述一')",
                [],
            )
            .unwrap();
        let c1 = rebuild_kb_index_impl(&state).unwrap();
        let c2 = rebuild_kb_index_impl(&state).unwrap();
        assert_eq!(c1, c2, "重复 rebuild 应为幂等，索引行数不变");

        // 重建后搜索仍稳定命中，且无重复
        let hits = search_kb_impl(&state, "项目一".to_string(), None).unwrap();
        assert_eq!(hits.len(), 1, "幂等重建后不应出现重复命中");
    }

    #[test]
    fn test_kb_search_no_match_returns_empty() {
        let state = test_state();
        state
            .db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO projects (id,title) VALUES ('px','正常项目')",
                [],
            )
            .unwrap();
        rebuild_kb_index_impl(&state).unwrap();
        let hits = search_kb_impl(&state, "完全不存在的词xyz".to_string(), None).unwrap();
        assert!(hits.is_empty(), "无匹配应返回空列表");
    }

    #[test]
    fn test_kb_search_injection_safe_escaping() {
        let state = test_state();
        state
            .db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO projects (id,title) VALUES ('p1','注入测试')",
                [],
            )
            .unwrap();
        rebuild_kb_index_impl(&state).unwrap();
        // 含引号/反斜杠的查询不应 panic 或报错（做短语转义）
        let r = search_kb_impl(&state, "注\"\\\"DROP".to_string(), None);
        assert!(
            r.is_ok(),
            "含引号/反斜杠的查询应被安全转义，不应出错: {:?}",
            r
        );
    }

    #[test]
    fn test_kb_search_respects_limit() {
        let state = test_state();
        for i in 0..5 {
            state
                .db
                .lock()
                .unwrap()
                .execute(
                    "INSERT INTO skills (id,title,excerpt) VALUES (?1,'技能','公共关键词命中')",
                    [format!("sk{i}")],
                )
                .unwrap();
        }
        rebuild_kb_index_impl(&state).unwrap();
        let hits = search_kb_impl(&state, "公共关键词".to_string(), Some(2)).unwrap();
        assert!(
            hits.len() <= 2,
            "limit=2 时命中数应 <=2，实际 {}",
            hits.len()
        );
    }

    #[test]
    fn test_kb_search_short_chinese_query_uses_like_fallback() {
        // 「营销」仅 2 字符，trigram 无法命中，必须走 LIKE 回退
        let state = test_state();
        state
            .db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO projects (id,title,description) VALUES ('p-mkt','市场计划','面向消费者的营销体系设计与落地')",
                [],
            )
            .unwrap();
        rebuild_kb_index_impl(&state).unwrap();
        let hits = search_kb_impl(&state, "营销".to_string(), None).unwrap();
        assert!(
            hits.iter()
                .any(|h| h.source_type == "project" && h.source_id == "p-mkt"),
            "2 字中文『营销』应经 LIKE 回退命中，实际 {:?}",
            hits
        );
        let proj = hits.iter().find(|h| h.source_id == "p-mkt").unwrap();
        assert!(proj.snippet.contains("营销"), "snippet 应含『营销』");
    }

    #[test]
    fn test_kb_search_empty_query_returns_empty() {
        let state = test_state();
        state
            .db
            .lock()
            .unwrap()
            .execute("INSERT INTO projects (id,title) VALUES ('p1','某项目')", [])
            .unwrap();
        rebuild_kb_index_impl(&state).unwrap();
        let hits = search_kb_impl(&state, "".to_string(), None).unwrap();
        assert!(hits.is_empty(), "空查询应直接返回空，不扫描全表");
        let hits2 = search_kb_impl(&state, "   ".to_string(), None).unwrap();
        assert!(hits2.is_empty(), "纯空白查询应返回空");
    }
}
