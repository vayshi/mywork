// Global search and backlink Tauri commands.

use crate::commands::knowledge::{search_kb_impl, KbHit};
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

/// 将统一检索入口（kb_fts FTS5）的命中映射为全局搜索展示格式。
///
/// `source_type` 收敛为前端已知的 4 类展示分类：project / task / skill，
/// 其余（note / note_file / bookmark / learning / decision / strategy）统一归入 file。
/// 返回 None 表示该 source_type 无对应前端分类（防御，不应发生）。
fn map_kb_hit_to_global(hit: &KbHit) -> Option<GlobalSearchHit> {
    let category = match hit.source_type.as_str() {
        "project" => "project",
        "task" => "task",
        "skill" => "skill",
        "note" | "note_file" | "bookmark" | "learning" | "decision" | "strategy" => "file",
        _ => return None,
    };
    Some(GlobalSearchHit {
        id: hit.source_id.clone(),
        title: hit.title.clone(),
        subtitle: hit.snippet.clone(),
        category: category.to_string(),
    })
}

/// 全局搜索（Cmd+K）：统一检索入口。
///
/// 委托 `search_kb_impl`（kb_fts FTS5 全文检索），覆盖项目/任务/技能/学习/决策/
/// 策略/书签及 Markdown 笔记，替代旧的逐表 LIKE 扫描（DRY：不再重复检索逻辑）。
#[tauri::command]
pub fn global_search(
    state: State<AppState>,
    query: String,
) -> Result<Vec<GlobalSearchHit>, String> {
    let hits = search_kb_impl(state.inner(), query.clone(), Some(20))?;
    let mut results: Vec<GlobalSearchHit> = Vec::new();
    for hit in &hits {
        if let Some(gh) = map_kb_hit_to_global(hit) {
            results.push(gh);
        }
    }
    if results.is_empty() && !hits.is_empty() {
        log::warn!(
            "[search] global_search: all {} hits mapped to unknown category, query={}",
            hits.len(),
            query
        );
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 已知 source_type 应映射到前端 4 类展示分类。
    #[test]
    fn map_known_source_types_to_global_categories() {
        let cases: &[(&str, &str)] = &[
            ("project", "project"),
            ("task", "task"),
            ("skill", "skill"),
            ("note", "file"),
            ("note_file", "file"),
            ("bookmark", "file"),
            ("learning", "file"),
            ("decision", "file"),
            ("strategy", "file"),
        ];
        for (src, expect) in cases {
            let hit = KbHit {
                source_type: src.to_string(),
                source_id: format!("id-{src}"),
                title: "标题".to_string(),
                snippet: "片段".to_string(),
                project_id: None,
            };
            let gh = map_kb_hit_to_global(&hit).expect("已知 source_type 应可映射");
            assert_eq!(
                gh.category, *expect,
                "source_type={src} 应映射为分类 {expect}"
            );
            assert_eq!(gh.id, format!("id-{src}"));
            assert_eq!(gh.title, "标题");
            assert_eq!(gh.subtitle, "片段");
        }
    }

    /// 未知 source_type 应返回 None（防御，不产生脏分类）。
    #[test]
    fn map_unknown_source_type_returns_none() {
        let hit = KbHit {
            source_type: "unknown_type".to_string(),
            source_id: "x".to_string(),
            title: "t".to_string(),
            snippet: "s".to_string(),
            project_id: None,
        };
        assert!(map_kb_hit_to_global(&hit).is_none());
    }
}
