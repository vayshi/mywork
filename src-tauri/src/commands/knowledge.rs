// FTS5 本地知识库（P1-4）：全量重建索引 + 检索。
//
// 索引四类 DB 内已有内容：projects、task_subs（经 main→phase 关联 project_id）、
// dashboard_cards（仅 notes/memo）、skills。仅维护 kb_fts 虚拟索引，不改业务数据，
// 故 rebuild 不 mark dirty。

use crate::db::AppState;
use rusqlite::params;
use serde::Serialize;
use tauri::State;

#[derive(Debug, Serialize)]
pub struct KbHit {
    pub source_type: String, // 'project' | 'task' | 'note' | 'skill'
    pub source_id: String,
    pub title: String,
    pub snippet: String,
    pub project_id: Option<String>,
}

/// 全量重建 kb_fts 索引（先清空再按 4 类来源 INSERT）。
/// 供启动预热与手动按钮共用；返回写入行数，幂等。
pub fn rebuild_kb_index_impl(state: &AppState) -> Result<usize, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    // 清空虚拟索引（FTS5 安全删除全部行的专用语法）
    conn.execute("INSERT INTO kb_fts(kb_fts) VALUES('delete-all')", [])
        .map_err(|e| e.to_string())?;

    let count: usize = conn
        .execute(
            "INSERT INTO kb_fts(source_type, source_id, title, body, project_id) \
             SELECT 'project', id, title, description, id FROM projects",
            [],
        )
        .map_err(|e| e.to_string())?
        + conn
            .execute(
                "INSERT INTO kb_fts(source_type, source_id, title, body, project_id) \
                 SELECT 'task', ts.id, ts.title, ts.title, tp.project_id \
                 FROM task_subs ts \
                 JOIN task_mains tm ON ts.main_id = tm.id \
                 JOIN task_phases tp ON tm.phase_id = tp.id",
                [],
            )
            .map_err(|e| e.to_string())?
        + conn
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
            .map_err(|e| e.to_string())?
        + conn
            .execute(
                "INSERT INTO kb_fts(source_type, source_id, title, body, project_id) \
                 SELECT 'skill', id, title, excerpt, NULL FROM skills",
                [],
            )
            .map_err(|e| e.to_string())?;

    Ok(count)
}

#[tauri::command]
pub async fn rebuild_kb_index(state: State<'_, AppState>) -> Result<usize, String> {
    rebuild_kb_index_impl(&state)
}

#[tauri::command]
pub async fn search_kb(
    state: State<'_, AppState>,
    query: String,
    limit: Option<i64>,
) -> Result<Vec<KbHit>, String> {
    // 注入防护：以短语查询方式安全转义，去掉引号/反斜杠后用双引号包裹，绝不字符串拼接
    let safe = format!("\"{}\"", query.replace('"', "").replace('\\', ""));
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let lim = limit.unwrap_or(20);

    let mut stmt = conn
        .prepare(
            "SELECT source_type, source_id, title, \
             snippet(kb_fts, 3, '[', ']', '…', 16) AS snippet, project_id \
             FROM kb_fts WHERE kb_fts MATCH ?1 ORDER BY rank LIMIT ?2",
        )
        .map_err(|e| e.to_string())?;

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
        .map_err(|e| e.to_string())?;

    let mut hits = Vec::new();
    for row in rows {
        hits.push(row.map_err(|e| e.to_string())?);
    }
    Ok(hits)
}
