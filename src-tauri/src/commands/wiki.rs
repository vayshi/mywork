// Wiki commands: wiki_get_index, wiki_ingest
//
// 基于 LLM Wiki 范式的知识编译功能：
// - wiki_get_index: 读取 wiki 目录结构、index.md、hot.md
// - wiki_ingest: 将 raw/ 中的原始资料编译为结构化 wiki 页面
//
// 流式输出通过 Tauri 事件实现，事件名：`wiki-ingest-stream`

use crate::db::AppState;
use crate::fs::get_allowed_roots;
use crate::wiki::{
    get_wiki_index, ingest_source, resolve_workspace_root, run_lint, IngestResult, LintResult,
    WikiIndex,
};
use std::sync::Arc;
use tauri::{Emitter, State};

/// 读取 Wiki 索引：目录树 + index.md + hot.md + 统计信息
///
/// 自动从 workspace_root 下的 wiki/ 目录读取。
/// 如果 wiki/ 不存在，返回错误。
#[tauri::command]
pub async fn wiki_get_index(state: State<'_, AppState>) -> Result<WikiIndex, String> {
    let roots = get_allowed_roots(&state).map_err(|e| {
        log::error!(
            "[wiki] wiki_get_index get_allowed_roots failed: error={}",
            e
        );
        e
    })?;
    let workspace_root = resolve_workspace_root(&roots).map_err(|e| {
        log::error!(
            "[wiki] wiki_get_index resolve_workspace_root failed: error={}",
            e
        );
        e
    })?;
    get_wiki_index(&workspace_root).map_err(|e| {
        log::error!("[wiki] wiki_get_index get_wiki_index failed: error={}", e);
        e
    })
}

/// 执行 Ingest：将 raw/ 中的原始资料编译为 wiki 页面
///
/// # 事件
/// 编译过程中通过 `wiki-ingest-stream` 事件逐行推送 AI 输出。
///
/// # 参数
/// - `source_path`: 原始资料的路径（相对路径或绝对路径，需在 workspace 内）
///
/// # 返回
/// `IngestResult` 包含创建的页面、提取的实体/概念、链接数等信息
#[tauri::command]
pub async fn wiki_ingest(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    source_path: String,
) -> Result<IngestResult, String> {
    log::info!("[wiki] wiki_ingest: start source_path={}", source_path);
    let roots = get_allowed_roots(&state).map_err(|e| {
        log::error!(
            "[wiki] wiki_ingest get_allowed_roots failed: source_path={} error={}",
            source_path,
            e
        );
        e
    })?;
    let workspace_root = resolve_workspace_root(&roots).map_err(|e| {
        log::error!(
            "[wiki] wiki_ingest resolve_workspace_root failed: source_path={} error={}",
            source_path,
            e
        );
        e
    })?;

    // 构造流式回调：每一行都 emit 到前端
    let app_clone = app.clone();
    let on_line: Arc<dyn Fn(String) + Send + Sync> = Arc::new(move |line: String| {
        let _ = app_clone.emit("wiki-ingest-stream", &line);
    });

    log::info!("[wiki] wiki_ingest ai call: source_path={}", source_path);
    let result = ingest_source(&state, &source_path, &workspace_root, Some(on_line))
        .await
        .map_err(|e| {
            log::error!(
                "[wiki] wiki_ingest ingest_source failed: source_path={} error={}",
                source_path,
                e
            );
            e
        })?;
    log::info!(
        "[wiki] wiki_ingest ai call done: source_path={}",
        source_path
    );
    Ok(result)
}

/// 运行 Wiki 健康检查：死链 / 孤儿页面 / 缺失标签 / 空页面
#[tauri::command]
pub async fn wiki_lint(state: State<'_, AppState>) -> Result<LintResult, String> {
    let roots = get_allowed_roots(&state).map_err(|e| {
        log::error!("[wiki] wiki_lint get_allowed_roots failed: error={}", e);
        e
    })?;
    let workspace_root = resolve_workspace_root(&roots).map_err(|e| {
        log::error!(
            "[wiki] wiki_lint resolve_workspace_root failed: error={}",
            e
        );
        e
    })?;
    run_lint(&workspace_root).map_err(|e| {
        log::error!("[wiki] wiki_lint run_lint failed: error={}", e);
        e
    })
}
