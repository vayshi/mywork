//! flowix-core 知识库内化层（T1）。
//!
//! 薄封装：在 Personal OS 的 `AppState.knowledge` 上持有 `Arc<RwLock<MemoFile>>`，
//! 通过 flowix-core 的 `MemoService` 暴露 KB 的 CRUD / 重建索引 / 搜索命令。
//!
//! ## 关键约定（与 flowix-core 对齐）
//! - **Markdown 是唯一真源**：每个笔记是 `<vault>/<filename>.md`，frontmatter 里
//!   自动带 `key: <id>` 字段（flowix `create_memo` 注入），作为知识库主键。
//! - **index.db 可重建**：`rebuild_knowledge_index` 走 `reconcile_with_disk_bidirectional`，
//!   以磁盘 .md 为准重建 memo index 与 notebook registry，永不丢数据。
//! - **与 personal-os.db 完全隔离**：独立 SQLite 连接（flowix 的 `index.db`），
//!   不触碰业务表，零迁移、零冲突。

use std::path::Path;

use flowix_core::memo_file::{MemoFile, NotebookConfig};
use flowix_core::service::{FlowixError, MemoService};
use rusqlite::params;
use serde::Serialize;
use tauri::State;

use crate::db::AppState;

/// 默认内置知识笔记本 id（唯一 notebook，本里程碑单库）。
pub const DEFAULT_NOTEBOOK_ID: &str = "kb_default";
/// 默认内置知识笔记本展示名。
pub const DEFAULT_NOTEBOOK_NAME: &str = "Personal OS Knowledge";
/// 哨兵风险研判滚动笔记的 memo id 记录键（用于 upsert 而非重复创建）。
pub const SENTINEL_NOTE_ID_KEY: &str = "sentinel_note_id";

/// 确保 `index.db` 里注册了默认知识笔记本。幂等：已存在则跳过。
///
/// `config_dir` 是 `MemoFile` 的 config 目录（即 `<app_data_dir>/knowledge`），
/// 默认 notebook 的物理目录落在 `<config_dir>/vault/`（与 flowix 自身
/// `config_dir` / notebook `path` 分离的设计一致，避免 index.db 与 .md 混在一起）。
pub fn ensure_default_notebook(config_dir: &Path, mf: &MemoFile) -> Result<(), String> {
    let configs = mf
        .read_notebook_configs()
        .map_err(|e| format!("read notebook configs failed: {e}"))?;
    if configs.iter().any(|c| c.id == DEFAULT_NOTEBOOK_ID) {
        return Ok(());
    }

    let now = chrono::Utc::now().timestamp_millis();
    let vault = config_dir.join("vault");
    let cfg = NotebookConfig {
        id: DEFAULT_NOTEBOOK_ID.to_string(),
        name: DEFAULT_NOTEBOOK_NAME.to_string(),
        icon: None,
        path: format!("{}/", vault.display()),
        is_default: true,
        sort: 10,
        created_at: now,
        updated_at: now,
    };
    mf.write_notebook_configs(&[cfg])
        .map_err(|e| format!("write notebook configs failed: {e}"))?;
    Ok(())
}

// ─────────────────────────────────────────────────────────────
// 响应 DTO（序列化到前端；前端 TS 镜像直接读这些字段）
// ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct KnowledgeNote {
    pub id: String,
    pub filename: String,
    pub preview: String,
    pub tags: Vec<String>,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "updatedAt")]
    pub updated_at: i64,
}

impl KnowledgeNote {
    fn from_memo(m: flowix_core::memo_file::Memo) -> Self {
        KnowledgeNote {
            id: m.id,
            filename: m.filename,
            preview: m.preview,
            tags: m.tags,
            created_at: m.created_at,
            updated_at: m.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct KnowledgeNoteContent {
    pub id: String,
    pub filename: String,
    /// 完整 Markdown（含 YAML frontmatter，其中 `key` 字段即笔记主键）。
    pub body: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct KnowledgeSearchHit {
    pub id: String,
    pub filename: String,
    pub snippet: String,
    pub score: f32,
    #[serde(rename = "updatedAt")]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct KnowledgeSearchResult {
    pub query: String,
    pub hits: Vec<KnowledgeSearchHit>,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct KnowledgeRebuildReport {
    pub added: usize,
    pub removed: usize,
}

// ─────────────────────────────────────────────────────────────
// 内部辅助：在独占写锁下构造 MemoService / 直接访问 MemoFile
// ─────────────────────────────────────────────────────────────

/// 拿写锁，构造 `MemoService` 执行 CRUD / 搜索（均需要 `&mut MemoFile`）。
fn with_service<R>(
    state: &AppState,
    f: impl FnOnce(&mut MemoService) -> Result<R, FlowixError>,
) -> Result<R, String> {
    let guard = state
        .knowledge
        .write()
        .map_err(|_| "knowledge lock poisoned".to_string())?;
    let mut svc = MemoService::new(&guard);
    f(&mut svc).map_err(|e| e.to_string())
}

/// 拿写锁，直接以 `&MemoFile` 执行 reconcile 类操作（仅需 `&self`）。
fn with_memo_file<R>(state: &AppState, f: impl FnOnce(&MemoFile) -> Result<R, String>) -> Result<R, String> {
    let guard = state
        .knowledge
        .write()
        .map_err(|_| "knowledge lock poisoned".to_string())?;
    f(&guard)
}

/// 从 body 派生标题（与 flowix `derive_title` 同口径），用于允许空 body 时建档。
fn derive_title(body: &str) -> String {
    body.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.trim_start_matches('#').trim())
        .filter(|l| !l.is_empty())
        .map(|l| l.chars().take(80).collect())
        .unwrap_or_else(|| "Untitled Note".to_string())
}

// ─────────────────────────────────────────────────────────────
// Tauri 命令
// ─────────────────────────────────────────────────────────────

/// 新建一篇知识笔记（Markdown）。`body` 可含 YAML frontmatter（会被保留并注入 `key`）。
/// `notebook` 缺省时落到默认知识笔记本。
#[tauri::command]
pub async fn create_knowledge_note(
    state: State<'_, AppState>,
    body: String,
    notebook: Option<String>,
) -> Result<KnowledgeNote, String> {
    let nb = notebook.unwrap_or_else(|| DEFAULT_NOTEBOOK_ID.to_string());
    with_service(&state, |svc| {
        let title = derive_title(&body);
        let created = svc.create_memo_named(Some(&nb), &title, &body)?;
        Ok(KnowledgeNote::from_memo(created.memo))
    })
}

/// 读取一篇知识笔记（返回含 frontmatter `key` 的完整 Markdown）。
#[tauri::command]
pub async fn read_knowledge_note(
    state: State<'_, AppState>,
    id: String,
) -> Result<KnowledgeNoteContent, String> {
    with_service(&state, |svc| {
        let doc = svc.get_memo(&id)?;
        Ok(KnowledgeNoteContent {
            id: doc.entry.id,
            filename: doc.entry.filename,
            body: doc.body,
        })
    })
}

/// 覆盖更新一篇知识笔记的正文（保留 frontmatter `key`，必要时随标题改名）。
#[tauri::command]
pub async fn update_knowledge_note(
    state: State<'_, AppState>,
    id: String,
    body: String,
) -> Result<KnowledgeNote, String> {
    with_service(&state, |svc| {
        let edited = svc.save_memo(&id, &body)?;
        let memo = edited
            .memo
            .ok_or_else(|| FlowixError::NotFound(format!("note `{id}` body not returned")))?;
        Ok(KnowledgeNote::from_memo(memo))
    })
}

/// 删除一篇知识笔记（.md 物理文件 + memo index 同步移除）。
#[tauri::command]
pub async fn delete_knowledge_note(
    state: State<'_, AppState>,
    id: String,
) -> Result<bool, String> {
    with_service(&state, |svc| {
        let deleted = svc.delete_memo(&id)?;
        Ok(deleted.file_removed)
    })
}

/// 以磁盘 .md 为准重建知识库索引（双向对账：注册缺失文件 + 清理幽灵条目）。
#[tauri::command]
pub async fn rebuild_knowledge_index(
    state: State<'_, AppState>,
) -> Result<KnowledgeRebuildReport, String> {
    with_memo_file(&state, |mf| {
        let report = mf
            .reconcile_with_disk_bidirectional()
            .map_err(|e| format!("reconcile failed: {e}"))?;
        Ok(KnowledgeRebuildReport {
            added: report.added,
            removed: report.removed,
        })
    })
}

/// 全文搜索知识笔记（flowix 内存倒排索引：ASCII 词 + CJK bigram）。
#[tauri::command]
pub async fn search_knowledge(
    state: State<'_, AppState>,
    query: String,
    limit: Option<usize>,
) -> Result<KnowledgeSearchResult, String> {
    let limit = limit.unwrap_or(20).max(1);
    with_service(&state, |svc| {
        let results = svc.search_memos(&query, None, limit)?;
        let hits = results
            .hits
            .into_iter()
            .map(|h| KnowledgeSearchHit {
                id: h.id,
                filename: h.filename,
                snippet: h.snippet,
                score: h.score,
                updated_at: h.updated_at,
            })
            .collect();
        Ok(KnowledgeSearchResult {
            query: results.query,
            hits,
            total: results.total,
        })
    })
}

/// 将 Sentinel 综合研判沉淀为知识库滚动笔记（upsert 语义）。
///
/// - **首次**：在默认知识笔记本新建「哨兵风险研判（实时）」笔记，并把 memo id
///   记进业务库 `settings` 表（`SENTINEL_NOTE_ID_KEY`）。
/// - **之后**：用记录的 id 直接覆盖更新同一篇笔记，实现「滚动研判」——知识列表里
///   始终只有一条哨兵笔记，不会越攒越多。
///
/// 失败（如知识库未初始化）仅返回 `Err`，由调用方决定降级（非致命）。
/// 注意：业务库 `state.db` 与知识库 `state.knowledge` 是两个独立锁，本函数内
/// 二者严格顺序持有、从不同时持有，避免死锁。
pub fn upsert_sentinel_note(state: &AppState, body: &str) -> Result<(), String> {
    let nb = DEFAULT_NOTEBOOK_ID.to_string();

    // 1. 先看是否已存在滚动笔记 id（持有业务库锁，取后即放）。
    let existing_id: Option<String> = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![SENTINEL_NOTE_ID_KEY],
            |r| r.get::<_, String>(0),
        )
        .ok()
    };

    // 2. 已有记录则尝试覆盖更新；save 返回 None（笔记已不在磁盘）时落到新建分支。
    if let Some(id) = existing_id {
        let updated = with_service(state, |svc| {
            svc.save_memo(&id, body).map(|e| e.memo.map(|m| m.id))
        })?;
        if updated.is_some() {
            return Ok(());
        }
    }

    // 3. 新建并持久化新 id（先建笔记，再回写 settings，二者锁严格顺序持有）。
    let new_id = with_service(state, |svc| {
        svc.create_memo_named(Some(&nb), "哨兵风险研判（实时）", body)
            .map(|c| c.memo.id)
    })?;

    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2",
        params![SENTINEL_NOTE_ID_KEY, new_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_knowledge_dir() -> (tempfile::TempDir, MemoFile) {
        let temp = tempfile::tempdir().unwrap();
        let config_dir = temp.path().join("knowledge");
        std::fs::create_dir_all(&config_dir).unwrap();
        let mut mf = MemoFile::new(config_dir.clone());
        ensure_default_notebook(&config_dir, &mf).unwrap();
        mf.set_current_notebook(Some(DEFAULT_NOTEBOOK_ID.to_string()));
        (temp, mf)
    }

    #[test]
    fn create_then_read_then_search_roundtrip() {
        let (_temp, mf) = temp_knowledge_dir();

        let mut svc = MemoService::new(&mf);
        let created = svc
            .create_memo(
                DEFAULT_NOTEBOOK_ID,
                "# Flowix 集成测试\n\n这是一段用于检索的中文内容。",
            )
            .expect("create should succeed");
        assert!(!created.memo.id.is_empty());

        // 读回应含 frontmatter `key`
        let doc = svc.get_memo(&created.memo.id).expect("read should succeed");
        assert!(
            doc.body.contains(&format!("key: {}", created.memo.id)),
            "frontmatter key missing: {}",
            doc.body
        );

        // 搜索应命中刚写入的中文内容
        let results = svc
            .search_memos("检索", None, 10)
            .expect("search should succeed");
        assert!(
            results.hits.iter().any(|h| h.id == created.memo.id),
            "search did not hit created note"
        );
    }

    #[test]
    fn rebuild_index_preserves_existing_memo_and_stays_searchable() {
        let (_temp, mf) = temp_knowledge_dir();

        // 先建档（写入 .md + 更新 index.db）
        let created_id = {
            let mut svc = MemoService::new(&mf);
            let created = svc
                .create_memo(
                    DEFAULT_NOTEBOOK_ID,
                    "# 重建索引测试\n\n稍后重建索引，这段内容应当依旧可被检索到。",
                )
                .expect("create should succeed");
            created.memo.id
        };

        // 以磁盘 .md 为准双向对账重建索引：已有笔记不应被清理，也不应重复添加。
        let report = mf
            .reconcile_with_disk_bidirectional()
            .expect("rebuild should succeed");
        assert_eq!(report.added, 0, "existing memo should not be re-added");
        assert_eq!(report.removed, 0, "existing memo should not be removed");

        // 重建后搜索仍应命中（验证 rebuild_knowledge_index 不丢数据）。
        let mut svc = MemoService::new(&mf);
        let results = svc
            .search_memos("检索", None, 10)
            .expect("search should succeed");
        assert!(
            results.hits.iter().any(|h| h.id == created_id),
            "search did not hit note after rebuild"
        );
    }
}
