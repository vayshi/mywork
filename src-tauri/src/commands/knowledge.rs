// FTS5 本地知识库（P1-4）：全量重建索引 + 检索。
//
// 索引八类 DB 内已有内容：projects、task_subs（经 main→phase 关联 project_id）、
// dashboard_cards（仅 notes/memo）、skills、bookmarks（未归档）、learnings、decisions、strategy_docs。
// 仅维护 kb_fts 虚拟索引，不改业务数据，故 rebuild 不 mark dirty。

use crate::db::AppState;
use crate::knowledge_core::collect_note_bodies_for_index;
use rusqlite::params;
use serde::Serialize;
use tauri::{Manager, State};

#[derive(Debug, Clone, Serialize)]
pub struct KbHit {
    pub source_type: String, // 'project' | 'task' | 'note' | 'skill' | 'bookmark' | 'learning' | 'decision' | 'strategy' | 'note_file'
    pub source_id: String,
    pub title: String,
    pub snippet: String,
    pub project_id: Option<String>,
}

// ═══════ 增量索引辅助函数 ═══════

/// 增量更新知识库索引条目（先删后插，保证幂等）。
/// FTS5 内部内容表无 UPDATE 语义，使用 DELETE + INSERT 替代。
/// 写入失败仅记录日志，不中断业务流程（FTS 为辅助索引，允许最终一致性）。
pub fn upsert_kb_entry(
    conn: &rusqlite::Connection,
    source_type: &str,
    source_id: &str,
    title: &str,
    body: &str,
    project_id: Option<&str>,
) {
    if let Err(e) = conn.execute(
        "DELETE FROM kb_fts WHERE source_type=?1 AND source_id=?2",
        params![source_type, source_id],
    ) {
        log::warn!(
            "[knowledge] upsert_kb_entry delete failed: type={} id={} error={}",
            source_type,
            source_id,
            e
        );
    }
    if let Err(e) = conn.execute(
        "INSERT INTO kb_fts(source_type, source_id, title, body, project_id) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![source_type, source_id, title, body, project_id],
    ) {
        log::warn!("[knowledge] upsert_kb_entry insert failed: type={} id={} error={}", source_type, source_id, e);
    }
}

/// 从知识库索引中删除指定条目。
/// 删除失败仅记录日志，不中断业务流程。
pub fn delete_kb_entry(conn: &rusqlite::Connection, source_type: &str, source_id: &str) {
    if let Err(e) = conn.execute(
        "DELETE FROM kb_fts WHERE source_type=?1 AND source_id=?2",
        params![source_type, source_id],
    ) {
        log::warn!(
            "[knowledge] delete_kb_entry failed: type={} id={} error={}",
            source_type,
            source_id,
            e
        );
    }
}

/// 全量重建 kb_fts 索引（先清空再按 8 类来源 INSERT）。
/// 供启动预热与手动按钮共用；返回写入行数，幂等。
pub fn rebuild_kb_index_impl(state: &AppState) -> Result<usize, String> {
    let start = std::time::Instant::now();
    log::info!("[knowledge] rebuild_kb_index: start");
    // 先收集知识笔记：collect_note_bodies_for_index 内部独立持有并释放 knowledge 写锁，
    // 在此先完成，避免与下方主库 db 锁同时持有造成双锁死锁。
    let note_files = collect_note_bodies_for_index(state)?;
    let mut conn = state.db.lock().map_err(|e| {
        log::error!(
            "[knowledge] rebuild_kb_index db lock failed: duration_ms={} error={}",
            start.elapsed().as_millis(),
            e
        );
        e.to_string()
    })?;
    // 用事务包裹 DELETE + 8 条 INSERT，保证原子性：中途失败时 Transaction drop 自动回滚
    let tx = conn.transaction().map_err(|e| {
        log::error!(
            "[knowledge] rebuild_kb_index transaction begin failed: duration_ms={} error={}",
            start.elapsed().as_millis(),
            e
        );
        e.to_string()
    })?;
    // 清空虚拟索引：kb_fts 是内部内容（internal content）FTS5 表，
    // 'delete-all' 语法仅适用于 contentless/external content 表，故用标准 DELETE。
    tx.execute("DELETE FROM kb_fts", []).map_err(|e| {
        log::error!(
            "[knowledge] rebuild_kb_index delete kb_fts failed: duration_ms={} error={}",
            start.elapsed().as_millis(),
            e
        );
        e.to_string()
    })?;

    let mut count: usize = tx
        .execute(
            "INSERT INTO kb_fts(source_type, source_id, title, body, project_id) \
             SELECT 'project', id, title, description, id FROM projects",
            [],
        )
        .map_err(|e| {
            log::error!("[knowledge] rebuild_kb_index insert projects failed: duration_ms={} error={}", start.elapsed().as_millis(), e);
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
                log::error!("[knowledge] rebuild_kb_index insert bookmarks failed: duration_ms={} error={}", start.elapsed().as_millis(), e);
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
            log::error!("[knowledge] rebuild_kb_index insert learnings failed: duration_ms={} error={}", start.elapsed().as_millis(), e);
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

    // 知识库笔记（knowledge_core 的 .md 文件）：source_type='note_file'，
    // 区别于 dashboard 卡片的 'note'，避免 source_id 冲突；project_id 恒为 NULL。
    for (source_id, title, body) in &note_files {
        tx.execute(
            "INSERT INTO kb_fts(source_type, source_id, title, body, project_id) \
             VALUES (?1, ?2, ?3, ?4, NULL)",
            params!["note_file", source_id, title, body],
        )
        .map_err(|e| {
            log::error!(
                "[knowledge] rebuild_kb_index insert note_file failed: id={} error={}",
                source_id,
                e
            );
            e.to_string()
        })?;
        count += 1;
    }

    tx.commit().map_err(|e| {
        log::error!(
            "[knowledge] rebuild_kb_index commit failed: duration_ms={} error={}",
            start.elapsed().as_millis(),
            e
        );
        e.to_string()
    })?;
    log::info!(
        "[knowledge] rebuild_kb_index: done duration_ms={} rows={}",
        start.elapsed().as_millis(),
        count
    );
    Ok(count)
}

/// 全量重建 FTS 索引命令。
///
/// 重建是秒级同步 DB 操作（多表扫描 + 批量插入），必须用 `spawn_blocking`
/// 放到 blocking 线程池执行——若直接占用 tokio worker 线程，期间会阻塞
/// 哨兵/聊天等其它异步命令，且全程持有全局 DB 互斥锁。与 sentinel.rs 的
/// `run_scan_and_emit`、dream.rs 的 `run_dream_cycle` 保持同一模式。
#[tauri::command]
pub async fn rebuild_kb_index(app: tauri::AppHandle) -> Result<usize, String> {
    tokio::task::spawn_blocking(move || {
        let state = app.state::<AppState>();
        rebuild_kb_index_impl(state.inner())
    })
    .await
    .map_err(|e| {
        log::error!(
            "[knowledge] rebuild_kb_index spawn_blocking join failed: error={}",
            e
        );
        format!("rebuild_kb_index join failed: {e}")
    })?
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
    let start = std::time::Instant::now();
    log::info!("[knowledge] search_kb: start query={}", query);
    let safe = format!("\"{}\"", query.replace(['"', '\\'], ""));
    let conn = state.db.lock().map_err(|e| {
        log::error!(
            "[knowledge] search_kb db lock failed: duration_ms={} query={} error={}",
            start.elapsed().as_millis(),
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
                    "[knowledge] search_kb prepare fts failed: duration_ms={} query={} error={}",
                    start.elapsed().as_millis(),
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
                    "[knowledge] search_kb query fts failed: duration_ms={} query={} error={}",
                    start.elapsed().as_millis(),
                    query,
                    e
                );
                e.to_string()
            })?;
        let mut v = Vec::new();
        for row in rows {
            v.push(row.map_err(|e| {
                log::error!(
                    "[knowledge] search_kb fts row failed: duration_ms={} query={} error={}",
                    start.elapsed().as_millis(),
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
    log::info!(
        "[knowledge] search_kb: done duration_ms={} query={} hits={}",
        start.elapsed().as_millis(),
        query,
        hits.len()
    );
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
    use std::sync::{Arc, Mutex, RwLock};
    use tokio::sync::Notify;

    fn test_state() -> AppState {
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

    /// 构造一个已注册默认知识笔记本的 AppState（与生产 setup 同款初始化），
    /// 供"笔记纳入 kb_fts 索引"相关测试使用。
    fn test_state_with_knowledge() -> AppState {
        let mut st = test_state();
        let dir = std::env::temp_dir().join(format!("po_kb_idx_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mf = flowix_core::memo_file::MemoFile::new(dir.clone());
        crate::knowledge_core::ensure_default_notebook(&dir, &mf).unwrap();
        st.knowledge = Arc::new(RwLock::new(mf));
        st
    }

    #[test]
    fn test_kb_rebuild_indexes_knowledge_note_files() {
        let state = test_state_with_knowledge();
        // 经生产路径创建一篇知识笔记（写入 knowledge vault）
        crate::knowledge_core::create_kb_impl(
            &state,
            "经典力学复习",
            "# 经典力学复习\n\n牛顿第二定律 F=ma 是经典力学核心。",
            &[],
        )
        .expect("create note should succeed");

        let count = rebuild_kb_index_impl(&state).unwrap();
        // 笔记全文应被纳入 kb_fts，可被检索（source_type='note_file'）
        let hits = search_kb_impl(&state, "经典力学".to_string(), None).unwrap();
        assert!(
            hits.iter().any(|h| h.source_type == "note_file"),
            "知识笔记应纳入 kb_fts 索引并可检索，命中：{:?}",
            hits
        );

        // 幂等：重复 rebuild 索引行数不变
        let c2 = rebuild_kb_index_impl(&state).unwrap();
        assert_eq!(count, c2, "重复 rebuild 应为幂等");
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

    #[test]
    fn test_incremental_upsert_makes_entry_searchable_without_rebuild() {
        let state = test_state();
        {
            let db = state.db.lock().unwrap();
            upsert_kb_entry(
                &db,
                "project",
                "p-inc",
                "增量索引测试项目",
                "验证无需全量重建即可检索",
                Some("p-inc"),
            );
        }
        let hits = search_kb_impl(&state, "增量索引".to_string(), None).unwrap();
        assert!(
            hits.iter()
                .any(|h| h.source_id == "p-inc" && h.source_type == "project"),
            "增量 upsert 后应无需 rebuild 即可检索到，实际 {:?}",
            hits
        );
    }

    #[test]
    fn test_incremental_upsert_is_idempotent() {
        let state = test_state();
        {
            let db = state.db.lock().unwrap();
            upsert_kb_entry(&db, "skill", "s-dup", "幂等测试技能", "内容一致", None);
            upsert_kb_entry(&db, "skill", "s-dup", "幂等测试技能", "内容一致", None);
        }
        let hits = search_kb_impl(&state, "幂等测试".to_string(), None).unwrap();
        let count = hits.iter().filter(|h| h.source_id == "s-dup").count();
        assert_eq!(count, 1, "重复 upsert 不应产生重复条目，实际 {}", count);
    }

    #[test]
    fn test_incremental_upsert_reflects_updated_content() {
        let state = test_state();
        {
            let db = state.db.lock().unwrap();
            upsert_kb_entry(&db, "learning", "l-upd", "原始标题", "旧内容关键词", None);
            // 模拟更新：先删后插（upsert 内部已实现）
            upsert_kb_entry(&db, "learning", "l-upd", "更新后标题", "新内容关键词", None);
        }
        // 旧关键词不应再命中（因为 FTS 只索引最新内容）
        let old_hits = search_kb_impl(&state, "旧内容".to_string(), None).unwrap();
        assert!(
            !old_hits.iter().any(|h| h.source_id == "l-upd"),
            "更新后旧内容不应再被索引"
        );
        // 新关键词应命中
        let new_hits = search_kb_impl(&state, "新内容".to_string(), None).unwrap();
        assert!(
            new_hits
                .iter()
                .any(|h| h.source_id == "l-upd" && h.title == "更新后标题"),
            "更新后新内容应可检索，实际 {:?}",
            new_hits
        );
    }

    #[test]
    fn test_incremental_delete_removes_entry() {
        let state = test_state();
        {
            let db = state.db.lock().unwrap();
            upsert_kb_entry(&db, "decision", "d-del", "待删除决策", "决策内容", None);
        }
        // 确认初始可检索
        let before = search_kb_impl(&state, "待删除".to_string(), None).unwrap();
        assert!(
            before.iter().any(|h| h.source_id == "d-del"),
            "删除前应可检索"
        );
        // 删除后不可检索
        {
            let db = state.db.lock().unwrap();
            delete_kb_entry(&db, "decision", "d-del");
        }
        let after = search_kb_impl(&state, "待删除".to_string(), None).unwrap();
        assert!(
            !after.iter().any(|h| h.source_id == "d-del"),
            "删除后不应再被检索，实际 {:?}",
            after
        );
    }

    #[test]
    fn test_incremental_and_rebuild_are_consistent() {
        let state = test_state();
        // 先用增量方式写入
        {
            let db = state.db.lock().unwrap();
            db.execute(
                "INSERT INTO learnings (id, title, content, tags, created_at, updated_at) VALUES ('l1', '一致性验证', '增量与全量重建结果应一致', '[]', '2025-01-01', '2025-01-01')",
                [],
            ).unwrap();
            upsert_kb_entry(
                &db,
                "learning",
                "l1",
                "一致性验证",
                "一致性验证\n增量与全量重建结果应一致",
                None,
            );
        }
        let inc_hits = search_kb_impl(&state, "一致性".to_string(), None).unwrap();
        assert!(!inc_hits.is_empty(), "增量索引应可检索");
        // 全量重建后结果不变
        rebuild_kb_index_impl(&state).unwrap();
        let rebuild_hits = search_kb_impl(&state, "一致性".to_string(), None).unwrap();
        assert_eq!(
            inc_hits.len(),
            rebuild_hits.len(),
            "增量与全量重建结果行数应一致"
        );
    }

    // ── make_snippet 纯函数：片段截断 / UTF-8 边界 / 省略号 ──

    #[test]
    fn make_snippet_empty_text_returns_empty() {
        assert_eq!(make_snippet("", "q"), "");
    }

    #[test]
    fn make_snippet_no_match_returns_prefix() {
        assert_eq!(make_snippet("abcde", "xyz"), "abcde");
        // 超过 32 字符且无匹配时截断到前 32 字符
        let long = "x".repeat(50);
        let s = make_snippet(&long, "none");
        assert_eq!(s, "x".repeat(32));
    }

    #[test]
    fn make_snippet_centers_on_match_with_ellipses() {
        // 匹配词深居中：前后文均超过 16 字符截断窗口，两端都应带省略号。
        let text = "MMMM0000000000000000TARGET0000000000000000NNNN";
        let s = make_snippet(text, "TARGET");
        assert!(s.contains("TARGET"), "片段应包含匹配词: {s}");
        assert!(s.starts_with('…'), "前置被截断应带省略号: {s}");
        assert!(s.ends_with('…'), "后置被截断应带省略号: {s}");
    }

    #[test]
    fn make_snippet_match_at_start_has_no_leading_ellipsis() {
        let text = "TARGET000000000000000000000000000";
        let s = make_snippet(text, "TARGET");
        assert!(s.contains("TARGET"));
        assert!(!s.starts_with('…'), "匹配在开头不应有前置省略号: {s}");
    }

    #[test]
    fn make_snippet_short_text_no_ellipsis() {
        assert_eq!(make_snippet("TARGET", "TARGET"), "TARGET");
    }

    #[test]
    fn make_snippet_handles_chinese_boundary() {
        // 中文是多字节 UTF-8；按 char 边界截断不应产生非法 UTF-8 序列。
        let text = "前后文内容TARGET更多的中文内容用于测试片段截断边界";
        let s = make_snippet(text, "TARGET");
        assert!(s.contains("TARGET"), "中文上下文片段应含匹配词: {s}");
    }
}
