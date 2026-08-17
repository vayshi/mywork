//! flowix-core 知识库内化层（T1）。
//!
//! 薄封装：在 Personal OS 的 `AppState.knowledge` 上持有 `Arc<RwLock<MemoFile>>`，
//! 通过 flowix-core 的 `MemoService` 暴露 KB 的 CRUD / 重建索引 / 搜索命令。
//!
//! ## 关键约定（与 flowix-core 对齐）
//! - **Markdown 是唯一真源**：每个笔记是 `<vault>/<filename>.md`，frontmatter 里
//!   自动带 `key: <id>` 字段（flowix `create_memo` 注入），作为知识库主键。
//! - **index.db 可重建**：`kb_note_rebuild_index` 走 `reconcile_with_disk_bidirectional`，
//!   以磁盘 .md 为准重建 memo index 与 notebook registry，永不丢数据。
//! - **与 personal-os.db 完全隔离**：独立 SQLite 连接（flowix 的 `index.db`），
//!   不触碰业务表，零迁移、零冲突。

use std::collections::HashSet;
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

/// `kb_edit_note` 的返回结果（含 `dry_run` 预览）。
///
/// 复用 `MemoService::edit_memo_exact` 的语义：0 次 / >1 次匹配返回 `Err`（Conflict），
/// 绝不静默改错；`dry_run=true` 仅探测冲突、不写盘。
#[derive(Debug, Clone, Serialize)]
pub struct EditedNoteResult {
    /// 被编辑的笔记 id（6 位 key）。
    pub id: String,
    /// 是否会改变内容：`dry_run=true` 时表示"若执行会改变"（`old_text == new_text` 时为 false）。
    pub changed: bool,
    /// 编辑前字节数（= `old_text.len()`）。
    pub old_bytes: usize,
    /// 编辑后字节数（= `new_text.len()`）。
    pub new_bytes: usize,
    /// 非 `dry_run` 时回填编辑后的笔记元信息（列表形态）。
    pub note: Option<KnowledgeNote>,
}

/// C 档（破坏性）：`delete_kb_note` 的结果。
///
/// 比 flowix `DeletedMemo` 多 `filename`（含 `.md`），便于 agent 回显被删文件名。
#[derive(Debug, Clone, Serialize)]
pub struct DeletedNoteResult {
    /// 被删笔记 6 位 key。
    pub id: String,
    /// 被删物理文件名（含 `.md`）。
    pub filename: String,
    /// 物理文件是否真被移除（即便外部 `rm` 残留，resolve 命中后清 index 也记为 true）。
    pub file_removed: bool,
}

/// C 档（批量）：`rename_kb_tag` 的结果。
///
/// 扩展 flowix `MoveTagReport`：补 `old_tag` / `new_tag` / `affected_ids` / `dry_run`，
/// 供 agent 在批量改名前预览、改名后审计"哪些笔记被改了"（flowix 原报告不含受影响 id 列表）。
#[derive(Debug, Clone, Serialize)]
pub struct MoveTagReport {
    /// 被改写的旧 tag 路径（已规范化）。
    pub old_tag: String,
    /// 改写后的新 tag 路径（已规范化）。
    pub new_tag: String,
    /// 受影响 memo 数量（= `affected_ids.len()`）。
    pub affected_count: usize,
    /// 受影响 memo 的 id 列表（只读扫描得到，改名前后不变，可复用）。
    pub affected_ids: Vec<String>,
    /// 去重后的 `(old, new)` tag 对（含子树 `old/x` 映射）。
    pub renamed_tags: Vec<(String, String)>,
    /// true=仅预览未落盘；false=已真实提交。
    pub dry_run: bool,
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
fn with_memo_file<R>(
    state: &AppState,
    f: impl FnOnce(&MemoFile) -> Result<R, String>,
) -> Result<R, String> {
    let guard = state
        .knowledge
        .write()
        .map_err(|_| "knowledge lock poisoned".to_string())?;
    f(&guard)
}

/// 从 body 派生标题（与 flowix `derive_title` 同口径），用于允许空 body 时建档。
/// 会跳过正文开头的 YAML frontmatter 块（首个 `---` 到其闭合 `---`），避免把
/// `---` 当作标题（T4 修复：`create_kb_impl` 经 `compose_note_markdown` 注入
/// frontmatter 后，若直接对 `final_body` 派标题会得到 `---.md`）。
fn derive_title(body: &str) -> String {
    let lines: Vec<&str> = body.lines().collect();
    let mut start = 0;
    // 仅当正文首行即为 `---` 时，才视为 YAML frontmatter，跳过至闭合 `---` 之后
    if lines.first().is_some_and(|l| l.trim() == "---") {
        if let Some(close) = lines[1..].iter().position(|l| l.trim() == "---") {
            start = close + 2; // 跳过开头 `---` 与闭合 `---`
        }
    }
    for line in lines.iter().skip(start) {
        let candidate = line.trim().trim_start_matches('#').trim();
        if !candidate.is_empty() {
            return candidate.chars().take(80).collect();
        }
    }
    "Untitled Note".to_string()
}

// ─────────────────────────────────────────────────────────────
// Tauri 命令
// ─────────────────────────────────────────────────────────────

/// 新建一篇知识笔记（Markdown）。`body` 可含 YAML frontmatter（会被保留并注入 `key`）。
/// `notebook` 缺省时落到默认知识笔记本。
///
/// 委托给 `create_kb_impl`（DRY，行为不变）。
#[tauri::command]
pub async fn kb_note_create(
    state: State<'_, AppState>,
    body: String,
    notebook: Option<String>,
) -> Result<KnowledgeNote, String> {
    // notebook 参数保留以兼容旧调用，但本里程碑固定落到默认知识笔记本。
    let _nb = notebook.unwrap_or_else(|| DEFAULT_NOTEBOOK_ID.to_string());
    let title = derive_title(&body);
    create_kb_impl(&state, &title, &body, &[])
}

/// 读取一篇知识笔记（返回含 frontmatter `key` 的完整 Markdown）。
///
/// 委托给 `read_kb_impl`（DRY，行为不变）。
#[tauri::command]
pub async fn kb_note_read(
    state: State<'_, AppState>,
    id: String,
) -> Result<KnowledgeNoteContent, String> {
    read_kb_impl(&state, &id)
}

/// 覆盖更新一篇知识笔记的正文（保留 frontmatter `key`，必要时随标题改名）。
#[tauri::command]
pub async fn kb_note_update(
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
pub async fn kb_note_delete(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    with_service(&state, |svc| {
        let deleted = svc.delete_memo(&id)?;
        Ok(deleted.file_removed)
    })
}

/// 以磁盘 .md 为准重建知识库索引（双向对账：注册缺失文件 + 清理幽灵条目）。
#[tauri::command]
pub async fn kb_note_rebuild_index(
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
///
/// 委托给 `search_kb_impl`（DRY，行为不变）。
#[tauri::command]
pub async fn kb_note_search(
    state: State<'_, AppState>,
    query: String,
    limit: Option<usize>,
) -> Result<KnowledgeSearchResult, String> {
    search_kb_impl(&state, &query, limit)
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

    // 3. 新建并持久化新 id（先建笔记，再回写 settings；settings 写失败时回滚刚建的笔记，
    //    保持「settings 无 id ⇒ 无哨兵笔记」不变量，避免重复累积（M7））。
    let new_id = with_service(state, |svc| {
        svc.create_memo_named(Some(&nb), "哨兵风险研判（实时）", body)
            .map(|c| c.memo.id)
    })?;

    {
        let db = state.db.lock().map_err(|e| {
            // db 锁失败同样回滚，避免留下孤儿笔记
            let _ = with_service(state, |svc| {
                let _ = svc.delete_memo(&new_id);
                Ok(())
            });
            e.to_string()
        })?;
        if let Err(e) = db.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2",
            params![SENTINEL_NOTE_ID_KEY, new_id],
        ) {
            drop(db);
            log::warn!(
                "[knowledge] upsert_sentinel_note settings write failed, rolling back note: id={} error={}",
                new_id,
                e
            );
            let _ = with_service(state, |svc| {
                let _ = svc.delete_memo(&new_id);
                Ok(())
            });
            return Err(format!("settings 写入失败: {}", e));
        }
    }
    Ok(())
}

// ─────────────────────────────────────────────────────────────
// Agent 一等工具后端纯函数（T4）：把 Markdown 知识库操作暴露为
// `pub fn *_kb_impl(state: &AppState, …)`，供 `agent::tools` 的 `dispatch`
// 直接调用（与 `upsert_sentinel_note` 同模式），同时供上方 Tauri 命令体委托
// 复用（DRY）。
//
// 这些函数只碰 `state.knowledge`（必要时严格顺序持有、从不与 `state.db`
// 同时持有，沿用 `upsert_sentinel_note` 的锁顺序铁律）。
// ─────────────────────────────────────────────────────────────

/// 在正文尾部追加 `#tag` 字面量。
///
/// 关键：flowix 的 `Memo.tags` **只**从正文里的 `#tag` 字面量派生
/// （`extract_tags_from_body`），**不读** YAML frontmatter 的 `tags:` 字段。
/// 因此要让我们传入的 `tags` 真正进入 `Memo.tags`（从而 `list_kb_impl`
/// 的标签过滤、`search_kb_impl` 的标签检索生效），必须把它们写成 `#tag` 字面量。
fn append_tag_literals(body: &str, tags: &[String]) -> String {
    if tags.is_empty() {
        return body.to_string();
    }
    let mut out = String::with_capacity(body.len() + tags.len() * 16);
    out.push_str(body.trim_end());
    out.push('\n');
    for t in tags {
        out.push_str(&format!("#{}\n", t));
    }
    out
}

/// 把 `title` / `tags` 合并进 Markdown 正文，得到最终用于落盘的内容。
///
/// 规则：
/// - 若 `body` 已含 YAML frontmatter（`---\n…---`），原样保留，交由 flowix 解析；
///   仍追加 `#tag` 字面量，确保 `Memo.tags` 派生命中。
/// - 否则当 `tags` 非空时，在顶部注入一段仅含 `tags` 的 frontmatter（人类可读 /
///   供其它工具查看），并**同时**于正文尾部追加 `#tag` 字面量（flowix 真正识别
///   标签的来源，见 `append_tag_literals`）。
/// - `title` 由调用方通过 `create_memo_named` 的 `title` 参数驱动文件名/标题，
///   无需在此重复注入，避免与 flowix 的 `derive_title` 冲突。
/// - 两者皆空时原样返回（文件名由 `derive_title(body)` 推导）。
fn compose_note_markdown(body: &str, tags: &[String]) -> String {
    let trimmed = body.trim_start();
    if trimmed.starts_with("---\n") || trimmed.starts_with("---\r\n") {
        // 已有 frontmatter：交给 flowix 处理；仍补 `#tag` 字面量保证标签派生。
        return append_tag_literals(body, tags);
    }
    if tags.is_empty() {
        return body.to_string();
    }
    // 无 frontmatter：注入 YAML tags（人类可读）+ 正文尾部追加 #tag 字面量（真源）。
    let mut fm = String::from("---\ntags:\n");
    for t in tags {
        fm.push_str(&format!("  - {}\n", t));
    }
    fm.push_str("---\n\n");
    fm.push_str(body.trim_end());
    fm.push('\n');
    for t in tags {
        fm.push_str(&format!("#{}\n", t));
    }
    fm
}

/// 搜索 Markdown 知识库（flowix CJK bigram 倒排索引）。
///
/// 与 `search_kb`（业务表 FTS5，`commands::knowledge::search_kb_impl`）共享统一检索入口，
/// 但本函数专注 Markdown 笔记真源，中文 CJK bigram 检索更准。
/// 空查询直接返回空结果（不报错），方便 agent 工具在缺省 query 时安全返回。
pub fn search_kb_impl(
    state: &AppState,
    query: &str,
    limit: Option<usize>,
) -> Result<KnowledgeSearchResult, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(KnowledgeSearchResult {
            query: String::new(),
            hits: Vec::new(),
            total: 0,
        });
    }
    let limit = limit.unwrap_or(20).max(1);
    with_service(state, |svc| {
        let results = svc.search_memos(query, None, limit)?;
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

/// 读取一篇笔记的完整 Markdown（含 frontmatter `key` 主键）。
pub fn read_kb_impl(state: &AppState, id: &str) -> Result<KnowledgeNoteContent, String> {
    with_service(state, |svc| {
        let doc = svc.get_memo(id)?;
        Ok(KnowledgeNoteContent {
            id: doc.entry.id,
            filename: doc.entry.filename,
            body: doc.body,
        })
    })
}

/// 收集默认知识笔记本中所有笔记的 `(source_id, title, body)`，供 `kb_fts` 全量重建索引用。
///
/// - `source_id` = 物理文件名（含 `.md`，作为 `kb_fts` 唯一键）
/// - `title` = 文件名去 `.md`（与 `list_kb_impl` 的标题口径一致）
/// - `body` = 完整 Markdown（含 YAML frontmatter），保证全文可检索
///
/// 内部独立持有 `knowledge` 写锁并自行释放；**调用方不得在持有主库 `db` 锁时调用**
/// （避免双锁死锁），应先在拿 `db` 锁之前收集完毕。
pub fn collect_note_bodies_for_index(
    state: &AppState,
) -> Result<Vec<(String, String, String)>, String> {
    let guard = state
        .knowledge
        .write()
        .map_err(|_| "knowledge lock poisoned".to_string())?;
    let mut svc = MemoService::new(&guard);
    let memos = svc.list_all_memos(Some(DEFAULT_NOTEBOOK_ID));
    let mut out: Vec<(String, String, String)> = Vec::with_capacity(memos.len());
    for m in memos {
        // 标题取文件名（去 .md）；正文取完整 Markdown，保证全文可检索
        let title = m.filename.trim_end_matches(".md").to_string();
        match svc.get_memo(&m.id) {
            Ok(doc) => out.push((m.filename.clone(), title, doc.body)),
            Err(e) => log::warn!(
                "[knowledge] collect_note_bodies_for_index skip memo id={} error={}",
                m.id,
                e
            ),
        }
    }
    Ok(out)
}

/// 列举默认知识笔记本中的笔记。
///
/// `filter` 为可选模糊关键字，匹配标题（filename 去 `.md`）、摘要或任一标签；
/// 传 `None`/空串则返回全部。客户端侧做子串匹配（flowix 的
/// `list_memos_filtered` 自由文本 filter 不做内容匹配，见 §8 约定）。
pub fn list_kb_impl(state: &AppState, filter: Option<&str>) -> Result<Vec<KnowledgeNote>, String> {
    with_service(state, |svc| {
        let memos = svc.list_all_memos(Some(DEFAULT_NOTEBOOK_ID));
        let notes: Vec<KnowledgeNote> = match filter {
            Some(f) if !f.trim().is_empty() => {
                let needle = f.trim().to_lowercase();
                memos
                    .into_iter()
                    .filter(|m| {
                        let fname = m.filename.trim_end_matches(".md").to_lowercase();
                        fname.contains(&needle)
                            || m.preview.to_lowercase().contains(&needle)
                            || m.tags.iter().any(|t| t.to_lowercase().contains(&needle))
                    })
                    .map(KnowledgeNote::from_memo)
                    .collect()
            }
            _ => memos.into_iter().map(KnowledgeNote::from_memo).collect(),
        };
        Ok(notes)
    })
}

/// 新建一篇笔记（append-only，最低风险）。
///
/// `title` 缺省时由 `derive_title(body)` 推导；`tags` 非空时注入 frontmatter。
/// 返回新建笔记的 `KnowledgeNote`（含 id / filename / 派生字段），方便 agent 工具
/// 直接拿到新建笔记的 id 继续后续 read / edit 工作流。
pub fn create_kb_impl(
    state: &AppState,
    title: &str,
    body: &str,
    tags: &[String],
) -> Result<KnowledgeNote, String> {
    if body.trim().is_empty() && title.trim().is_empty() {
        return Err("note body and title cannot both be empty".to_string());
    }
    let final_body = compose_note_markdown(body, tags);
    let file_title = if !title.trim().is_empty() {
        title.trim().to_string()
    } else {
        derive_title(body)
    };
    with_service(state, |svc| {
        let created = svc.create_memo_named(Some(DEFAULT_NOTEBOOK_ID), &file_title, &final_body)?;
        Ok(KnowledgeNote::from_memo(created.memo))
    })
}

/// 精确串替换编辑笔记（类 Claude Code Edit），基于 `MemoService::edit_memo_exact`。
///
/// 安全护栏（flowix 内置，R1 风险缓解）：
/// - `old_text` 0 次匹配 → `Err("edit: old_string not found …")`
/// - `old_text` >1 次匹配 → `Err("edit: old_string matched N times …")`
/// - `dry_run=true` → 仅探测（返回 `changed` 与冲突信息），不写盘、不更新索引
///
/// `changed`：`old_text != new_text` 时为 true（dry_run 与执行态一致）。
pub fn edit_kb_impl(
    state: &AppState,
    id: &str,
    old_text: &str,
    new_text: &str,
    dry_run: bool,
) -> Result<EditedNoteResult, String> {
    with_service(state, |svc| {
        let edited = svc.edit_memo_exact(id, old_text, new_text, dry_run)?;
        let changed = old_text != new_text;
        let note = edited.memo.map(KnowledgeNote::from_memo);
        Ok(EditedNoteResult {
            id: edited.id,
            changed,
            old_bytes: edited.old_bytes,
            new_bytes: edited.new_bytes,
            note,
        })
    })
}

// ── C 档（破坏性/批量，T4-4）：真实实现 ──

/// 删除一篇笔记（调用 flowix `delete_memo`，内部 `resolve_memo` 认 id 或 filename）。
///
/// 错误：id 不存在 → `FlowixError::NotFound` → `Err(String)`。
/// 成功：返回 `DeletedNoteResult`（`file_removed` 通常 true）。
///
/// 注意：`confirm` 护栏在 `agent::tools::dispatch_delete_kb_note` 层强制，impl 本身无条件删除。
pub fn delete_kb_note_impl(state: &AppState, id: &str) -> Result<DeletedNoteResult, String> {
    with_service(state, |svc| {
        let deleted = svc.delete_memo(id)?;
        let filename = deleted
            .path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        Ok(DeletedNoteResult {
            id: deleted.id,
            filename,
            file_removed: deleted.file_removed,
        })
    })
}

/// 重命名单篇笔记（标题 → .md 文件名，调用 flowix `rename_memo`）。
///
/// 前置：`new_title` 非空，否则 `Err("rename_kb_note: new_title must not be empty")`。
/// 错误：id 不存在 → `NotFound` → `Err`。
/// 成功：返回改名后的 `KnowledgeNote`（filename 已变，派生字段已刷新，id 不变）。
pub fn rename_kb_note_impl(
    state: &AppState,
    id: &str,
    new_title: &str,
) -> Result<KnowledgeNote, String> {
    if new_title.trim().is_empty() {
        return Err("rename_kb_note: new_title must not be empty".to_string());
    }
    with_service(state, |svc| {
        let edited = svc.rename_memo(id, new_title)?;
        let memo = edited.memo.ok_or_else(|| {
            FlowixError::NotFound(format!("note `{id}` not returned after rename"))
        })?;
        Ok(KnowledgeNote::from_memo(memo))
    })
}

/// 按路径式 tag 批量重命名整棵子树（调用 flowix `move_memo_tag_locked`）。
///
/// `dry_run=true`：只读扫描受影响 memo，返回 `MoveTagReport(dry_run=true)`，**不落盘**。
/// `dry_run=false`：执行真实批量改写（原子写 + index 同步），返回 `MoveTagReport(dry_run=false)`。
///
/// 错误：
/// - old/new 非法（规范化失败）→ `Err("rename_kb_tag: invalid ...")`；
/// - new 已存在 → `Err("rename_kb_tag: target tag already exists: ...")`；
/// - io 错误 → `Err(String)`（flowix `io::Result` 经 `to_string` 透传）。
/// - `old==new` → 返回空报告（no-op，成功非错误）。
pub fn rename_kb_tag_impl(
    state: &AppState,
    old_tag: &str,
    new_tag: &str,
    dry_run: bool,
) -> Result<MoveTagReport, String> {
    // 规范化（与 flowix `normalize_tag_path` 同口径），便于在调用前给出友好错误。
    let old_norm = normalize_tag_path(old_tag)
        .ok_or_else(|| format!("rename_kb_tag: invalid old_tag: `{old_tag}`"))?;
    let new_norm = normalize_tag_path(new_tag)
        .ok_or_else(|| format!("rename_kb_tag: invalid new_tag: `{new_tag}`"))?;

    // no-op：old == new，返回空报告（成功，非错误）。
    if old_norm == new_norm {
        return Ok(MoveTagReport {
            old_tag: old_norm.clone(),
            new_tag: new_norm,
            affected_count: 0,
            affected_ids: Vec::new(),
            renamed_tags: Vec::new(),
            dry_run,
        });
    }

    // 在写锁内先只读扫描受影响 memo（id 在改名前后不变，执行前后列表一致，可复用）。
    with_memo_file(state, |mf| {
        let memos = mf.read_all_memos_for_notebook_id(Some(DEFAULT_NOTEBOOK_ID));
        let prefix = format!("{old_norm}/");
        let mut seen: HashSet<(String, String)> = HashSet::new();
        let mut renamed_tags: Vec<(String, String)> = Vec::new();
        let mut affected_ids: Vec<String> = Vec::new();
        for m in &memos {
            let mut hit = false;
            for t in &m.tags {
                if *t == old_norm {
                    hit = true;
                    if seen.insert((t.clone(), new_norm.clone())) {
                        renamed_tags.push((t.clone(), new_norm.clone()));
                    }
                } else if let Some(suffix) = t.strip_prefix(&prefix) {
                    hit = true;
                    let nt = format!("{new_norm}/{suffix}");
                    if seen.insert((t.clone(), nt.clone())) {
                        renamed_tags.push((t.clone(), nt));
                    }
                }
            }
            if hit {
                affected_ids.push(m.id.clone());
            }
        }

        // new 已存在 → AlreadyExists Err（同时覆盖 dry_run 预览与真实提交两种情形）。
        if memos.iter().any(|m| m.tags.contains(&new_norm)) {
            return Err(format!(
                "rename_kb_tag: target tag already exists: `{new_norm}`"
            ));
        }

        if dry_run {
            return Ok(MoveTagReport {
                old_tag: old_norm.clone(),
                new_tag: new_norm,
                affected_count: affected_ids.len(),
                affected_ids,
                renamed_tags,
                dry_run: true,
            });
        }

        // 真实提交：交给 flowix 原子改写（中途崩溃靠 reconcile_with_disk_bidirectional 自愈）。
        mf.move_memo_tag_locked(Some(DEFAULT_NOTEBOOK_ID), &old_norm, &new_norm)
            .map_err(|e| e.to_string())?;

        Ok(MoveTagReport {
            old_tag: old_norm,
            new_tag: new_norm,
            affected_count: affected_ids.len(),
            affected_ids,
            renamed_tags,
            dry_run: false,
        })
    })
}

/// 规范的路径式 tag 检查（与 flowix `normalize_tag_path` 同口径）。
///
/// 空串 / 含 `//` / 首尾 `/` / 含空段 → `None`。
fn normalize_tag_path(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() || s.contains("//") {
        return None;
    }
    if s.starts_with('/') || s.ends_with('/') {
        return None;
    }
    for seg in s.split('/') {
        if seg.is_empty() {
            return None;
        }
    }
    Some(s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::AppState;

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

        // 重建后搜索仍应命中（验证 kb_note_rebuild_index 不丢数据）。
        let mut svc = MemoService::new(&mf);
        let results = svc
            .search_memos("检索", None, 10)
            .expect("search should succeed");
        assert!(
            results.hits.iter().any(|h| h.id == created_id),
            "search did not hit note after rebuild"
        );
    }

    // ── T4: agent 一等工具后端纯函数（*_kb_impl）────────────────

    /// 构造带已注册默认笔记本的 AppState（知识库落本地临时目录）。
    fn kb_test_state() -> (tempfile::TempDir, AppState) {
        let temp = tempfile::tempdir().unwrap();
        let config_dir = temp.path().join("knowledge");
        std::fs::create_dir_all(&config_dir).unwrap();
        let mut mf = MemoFile::new(config_dir.clone());
        ensure_default_notebook(&config_dir, &mf).unwrap();
        mf.set_current_notebook(Some(DEFAULT_NOTEBOOK_ID.to_string()));
        let knowledge = std::sync::Arc::new(std::sync::RwLock::new(mf));

        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::init_database(&conn).unwrap();
        let state = AppState {
            db: std::sync::Mutex::new(conn),
            sentinel_dirty: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            sentinel_notify: std::sync::Arc::new(tokio::sync::Notify::new()),
            sentinel_enabled: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            mcp_manager: std::sync::Arc::new(std::sync::Mutex::new(
                crate::agent::mcp::McpServerManager::new(),
            )),
            feishu_client: std::sync::Arc::new(tokio::sync::Mutex::new(
                crate::adapter::feishu::FeishuClient::new().unwrap(),
            )),
            knowledge,
            agent_cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            agent_inbox: std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::VecDeque::new(),
            )),
        };
        (temp, state)
    }

    #[test]
    fn create_kb_impl_then_read_kb_impl_roundtrip() {
        let (_temp, state) = kb_test_state();
        let note = create_kb_impl(
            &state,
            "T4 测试笔记",
            "# T4 测试笔记\n\n这是一段用于检索的中文内容。",
            &["测试".to_string(), "agent".to_string()],
        )
        .expect("create should succeed");
        let id = note.id;
        assert!(!id.is_empty());

        let content = read_kb_impl(&state, &id).expect("read should succeed");
        assert_eq!(content.id, id);
        assert!(
            content.body.contains(&format!("key: {}", id)),
            "frontmatter key missing: {}",
            content.body
        );
        assert!(
            content.body.contains("tags:"),
            "tags should be injected into frontmatter: {}",
            content.body
        );
    }

    #[test]
    fn edit_kb_impl_normal_replaces_exact_match() {
        let (_temp, state) = kb_test_state();
        let id = create_kb_impl(&state, "编辑测试", "# 编辑测试\n\nold text goes here.", &[])
            .unwrap()
            .id;

        let result = edit_kb_impl(&state, &id, "old text", "new text", false).unwrap();
        assert!(result.changed, "old != new 应标记 changed");
        assert_eq!(result.note.as_ref().unwrap().id, id);

        let body = read_kb_impl(&state, &id).unwrap().body;
        assert!(body.contains("new text"), "正文应被替换");
        assert!(!body.contains("old text goes here."), "旧串应消失");
    }

    #[test]
    fn edit_kb_impl_not_found_returns_conflict() {
        let (_temp, state) = kb_test_state();
        let id = create_kb_impl(&state, "无匹配", "# 无匹配\n\n内容", &[])
            .unwrap()
            .id;
        let err = edit_kb_impl(&state, &id, "不存在的串", "x", false).unwrap_err();
        assert!(
            err.contains("old_string not found"),
            "0 匹配应返回 Conflict: {}",
            err
        );
    }

    #[test]
    fn edit_kb_impl_multiple_match_returns_conflict() {
        let (_temp, state) = kb_test_state();
        let id = create_kb_impl(&state, "多匹配", "# 多匹配\n\nrepeat repeat", &[])
            .unwrap()
            .id;
        let err = edit_kb_impl(&state, &id, "repeat", "changed", false).unwrap_err();
        assert!(err.contains("matched"), "多次匹配应返回 Conflict: {}", err);
    }

    #[test]
    fn edit_kb_impl_dry_run_does_not_write() {
        let (_temp, state) = kb_test_state();
        let id = create_kb_impl(&state, "dry run", "# dry run\n\nold text here", &[])
            .unwrap()
            .id;
        let before = read_kb_impl(&state, &id).unwrap().body;

        let result = edit_kb_impl(&state, &id, "old text", "new text", true).unwrap();
        assert!(result.changed);
        assert!(result.note.is_none(), "dry_run 不应回填 note");

        let after = read_kb_impl(&state, &id).unwrap().body;
        assert_eq!(before, after, "dry_run 不应改变磁盘内容");
    }

    #[test]
    fn search_kb_impl_hits_chinese_content() {
        let (_temp, state) = kb_test_state();
        let id = create_kb_impl(
            &state,
            "检索测试",
            "# 检索测试\n\n这是一段用于检索的中文内容。",
            &[],
        )
        .unwrap()
        .id;

        let result = search_kb_impl(&state, "检索", Some(10)).unwrap();
        assert!(
            result.hits.iter().any(|h| h.id == id),
            "search 应命中刚写入的中文内容"
        );

        // 空查询应安全返回空结果（不报错）
        let empty = search_kb_impl(&state, "   ", None).unwrap();
        assert!(empty.hits.is_empty());
    }

    #[test]
    fn list_kb_impl_filters_by_substring() {
        let (_temp, state) = kb_test_state();
        create_kb_impl(
            &state,
            "苹果笔记",
            "# 苹果笔记\n\nfruit",
            &["水果".to_string()],
        )
        .unwrap();
        create_kb_impl(
            &state,
            "香蕉笔记",
            "# 香蕉笔记\n\nfruit",
            &["水果".to_string()],
        )
        .unwrap();
        create_kb_impl(&state, "无关笔记", "# 无关笔记\n\nother", &[]).unwrap();

        let all = list_kb_impl(&state, None).unwrap();
        assert_eq!(all.len(), 3, "无 filter 应返回全部");

        let filtered = list_kb_impl(&state, Some("香蕉")).unwrap();
        assert_eq!(filtered.len(), 1, "按标题关键字过滤");
        assert!(filtered[0].filename.contains("香蕉"));

        let by_tag = list_kb_impl(&state, Some("水果")).unwrap();
        assert_eq!(by_tag.len(), 2, "按标签子串过滤");
    }

    // ── T4 第二层验证（严过关）：边界 / 健壮性 / 关键副作用 ──

    /// 边界：edit_kb_impl 的 old_text 含多行 + 中文 + 特殊字符时精确替换（0/>1 匹配分支之外）。
    #[test]
    fn edit_kb_impl_multiline_chinese_special_chars() {
        let (_temp, state) = kb_test_state();
        let body = "# 多行编辑\n\n第一行：参数 value=「中文」\n第二行：特殊符号 # @ % & *\n第三行：重复词重复词";
        let id = create_kb_impl(&state, "多行", body, &[]).unwrap().id;

        let old = "第一行：参数 value=「中文」\n第二行：特殊符号 # @ % & *";
        let new = "第一行：已替换 value=<NEW>\n第二行：特殊符号 # @ % & *";
        let result = edit_kb_impl(&state, &id, old, new, false).unwrap();
        assert!(result.changed);
        let updated = read_kb_impl(&state, &id).unwrap().body;
        assert!(updated.contains("已替换 value=<NEW>"), "多行替换应生效");
        assert!(!updated.contains("value=「中文」"), "旧多行片段应消失");
    }

    /// 边界：edit_kb_impl 当 old_text 跨行出现 >1 次时返回冲突（含换行片段）。
    #[test]
    fn edit_kb_impl_multiline_duplicate_returns_conflict() {
        let (_temp, state) = kb_test_state();
        let body = "# 重复块\n\nBLOCK\n中\nBLOCK\n中";
        let id = create_kb_impl(&state, "重复块", body, &[]).unwrap().id;
        let err = edit_kb_impl(&state, &id, "BLOCK\n中", "X", false).unwrap_err();
        assert!(err.contains("matched"), "多行重复应返回冲突: {}", err);
    }

    /// 副作用核查 (a)：经 compose_note_markdown 的新笔记同时携带
    /// YAML frontmatter `tags:` 与正文尾部 `#tag` 字面量（后者是 flowix 派 Memo.tags 的真源）。
    #[test]
    fn create_kb_impl_new_note_has_yaml_and_hashtag_literals() {
        let (_temp, state) = kb_test_state();
        let note = create_kb_impl(
            &state,
            "标签笔记",
            "# 标签笔记\n\n正文内容。",
            &["项目".to_string(), "正在进行".to_string()],
        )
        .unwrap();
        let body = read_kb_impl(&state, &note.id).unwrap().body;
        // YAML frontmatter 注入（人类可读）
        assert!(body.contains("tags:"), "应注入 YAML tags");
        // 正文尾部追加 #tag 字面量（Memo.tags 真源）
        assert!(body.contains("#项目"), "正文应追加 #项目 字面量");
        assert!(body.contains("#正在进行"), "正文应追加 #正在进行 字面量");
        // Memo.tags 应非空 → 标签过滤/检索可用
        let listed = list_kb_impl(&state, Some("项目")).unwrap();
        assert!(
            listed.iter().any(|n| n.id == note.id),
            "按 #项目 标签应能在 list 中命中"
        );
    }

    /// 副作用核查 (c)：仅含 YAML frontmatter tags、不含正文 `#tag` 的"旧式"笔记，
    /// 其 Memo.tags 为空，按标签过滤无法命中（这是 T4 修复前的既有状态；
    /// T4 仅保证"经 create_kb_impl 且传 tags 参数"的新笔记可用）。QA 仅记录此预期，非回归。
    #[test]
    fn old_style_frontmatter_only_tags_not_filterable() {
        let (_temp, state) = kb_test_state();
        // 模拟旧笔记：body 自带 frontmatter tags，但调用方未传 tags 参数
        let body = "---\ntags: [遗留标签]\n---\n\n# 旧笔记\n\n内容。";
        let note = create_kb_impl(&state, "旧笔记", body, &[]).unwrap();
        let listed = list_kb_impl(&state, Some("遗留标签")).unwrap();
        assert!(
            !listed.iter().any(|n| n.id == note.id),
            "仅 frontmatter tags（无 #tag 字面量）的旧笔记按标签过滤无法命中——属 T4 修复范围外、预期行为"
        );
    }

    /// 副作用核查 (b)：T5 sentinel 滚动笔记经 upsert_sentinel_note →
    /// create_memo_named/save_memo（不经 compose_note_markdown），其正文已含
    /// YAML frontmatter `tags:` 不应被追加 `#sentinel #risk #日期` 噪声行，避免污染研判报告渲染。
    #[test]
    fn upsert_sentinel_note_not_polluted_by_hashtag() {
        let (_temp, state) = kb_test_state();
        let body = "---\ntitle: 哨兵风险研判\ntags: [sentinel, risk, 2026-07-15]\n---\n\n\
# 哨兵风险研判（实时）\n\n> 生成时间：2026-07-15\n\n## 风险明细\n\n| high | overdue | 项目 | 标题 | 详情 |\n";
        upsert_sentinel_note(&state, body).expect("upsert 应成功");
        let id = {
            let db = state.db.lock().unwrap();
            db.query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![SENTINEL_NOTE_ID_KEY],
                |r| r.get::<_, String>(0),
            )
            .unwrap()
        };
        let content = read_kb_impl(&state, &id).expect("read 应成功");
        assert!(
            content.body.contains("tags: [sentinel, risk, 2026-07-15]"),
            "应保留 YAML frontmatter tags"
        );
        assert!(
            !content.body.contains("#sentinel"),
            "sentinel 笔记正文不应被追加 #sentinel 字面量"
        );
        assert!(
            !content.body.contains("#risk"),
            "sentinel 笔记正文不应被追加 #risk 字面量"
        );
        assert!(
            !content.body.contains("#2026-07-15"),
            "sentinel 笔记正文不应被追加 #日期 字面量"
        );
    }

    /// 根因测试：create_kb_impl 在 title 缺省时把"已注入 frontmatter 的 final_body"
    /// 传给 derive_title，导致标题退化为 "---"（frontmatter 首行）。
    /// 这是 T4 引入的健壮性问题：title 缺省 +（body 含 frontmatter 或传了 tags）时，
    /// 生成的笔记文件名/标题会变成 "---"。
    #[test]
    fn compose_then_derive_title_must_not_return_frontmatter_dashes() {
        // 复现 create_kb_impl 内部路径：final_body = compose_note_markdown(body, tags)
        let final_body = compose_note_markdown("# 我的项目笔记\n\n正文", &["标签".to_string()]);
        assert!(
            final_body.starts_with("---\n"),
            "compose 应在顶部注入 frontmatter"
        );
        let title = derive_title(&final_body);
        assert_ne!(
            title, "---",
            "derive_title 不应返回 frontmatter 的 '---'（create_kb_impl 会据此生成错误文件名/标题）"
        );
        assert_eq!(title, "我的项目笔记", "应取首个真实标题，实际: {}", title);
    }

    /// 端到端：title 缺省 + 传 tags 时，create_kb_impl 产出的笔记文件名不应退化为 "---"。
    /// 与本模块根因测试互为印证；若 flowix 覆盖了传入标题则本测试通过，但根因测试仍暴露代码缺陷。
    #[test]
    fn create_kb_impl_empty_title_with_tags_sensible_filename() {
        let (_temp, state) = kb_test_state();
        let note = create_kb_impl(
            &state,
            "", // 缺省 title
            "# 我的项目笔记\n\n这是正文内容。",
            &["标签".to_string()],
        )
        .expect("create 应成功");
        assert!(
            !note.filename.starts_with("---"),
            "filename 不应以 frontmatter 的 '---' 开头，实际: {}",
            note.filename
        );
    }

    // ── T4-4 (C 档)：破坏性 / 批量工具 ──

    /// delete_kb_note_impl：确认后物理 .md 文件消失，read 返回 NotFound，file_removed=true。
    #[test]
    fn delete_kb_note_impl_removes_file_and_index() {
        let (temp, state) = kb_test_state();
        let note = create_kb_impl(&state, "待删", "# 待删\n\n内容", &[]).unwrap();
        let id = note.id.clone();
        let filename = note.filename.clone();
        let path = temp.path().join("knowledge").join("vault").join(&filename);
        assert!(path.exists(), "删除前应存在");

        let result = delete_kb_note_impl(&state, &id).unwrap();
        assert_eq!(result.id, id);
        assert_eq!(result.filename, filename);
        assert!(result.file_removed);
        assert!(!path.exists(), "删除后物理文件应消失");

        // index 同步：再 read 应 NotFound
        let err = read_kb_impl(&state, &id).unwrap_err();
        assert!(
            err.contains("not found"),
            "删除后 read 应 NotFound: {}",
            err
        );
    }

    /// delete_kb_note_impl：id 不存在 → Err(NotFound)。
    #[test]
    fn delete_kb_note_impl_not_found_returns_err() {
        let (_temp, state) = kb_test_state();
        let err = delete_kb_note_impl(&state, "zzzzzz").unwrap_err();
        assert!(
            err.contains("not found"),
            "不存在的 id 应返回 NotFound: {}",
            err
        );
    }

    /// rename_kb_note_impl：filename 变化、id 不变、旧路径消失、派生刷新。
    #[test]
    fn rename_kb_note_impl_changes_filename_keeps_id() {
        let (temp, state) = kb_test_state();
        let note = create_kb_impl(&state, "原名A", "# 原名A\n\n内容", &[]).unwrap();
        let id = note.id.clone();
        let old_path = temp
            .path()
            .join("knowledge")
            .join("vault")
            .join(&note.filename);
        assert!(old_path.exists());

        let renamed = rename_kb_note_impl(&state, &id, "新标题B").unwrap();
        assert_eq!(renamed.id, id, "id 不应改变（引用不断）");
        assert_eq!(renamed.filename, "新标题B.md", "filename 应随标题变");
        assert!(!old_path.exists(), "旧路径不应存在");
        assert_ne!(renamed.filename, note.filename);

        // read 仍按 id 命中，且 filename 已更新
        let reread = read_kb_impl(&state, &id).unwrap();
        assert_eq!(reread.filename, "新标题B.md");
    }

    /// rename_kb_note_impl：空 title → Err。
    #[test]
    fn rename_kb_note_impl_empty_title_errors() {
        let (_temp, state) = kb_test_state();
        let id = create_kb_impl(&state, "x", "# x\n\n内容", &[]).unwrap().id;
        let err = rename_kb_note_impl(&state, &id, "   ").unwrap_err();
        assert!(
            err.contains("new_title must not be empty"),
            "空 title 应报错: {}",
            err
        );
    }

    /// rename_kb_tag_impl：dry_run=true 仅预览不落盘，affected_ids 正确。
    #[test]
    fn rename_kb_tag_impl_dry_run_does_not_write() {
        let (_temp, state) = kb_test_state();
        let n1 = create_kb_impl(
            &state,
            "泰国游",
            "# 泰国游\n\n内容",
            &["旅行/泰国".to_string()],
        )
        .unwrap();
        let n2 = create_kb_impl(
            &state,
            "曼谷游",
            "# 曼谷游\n\n内容",
            &["旅行/泰国/曼谷".to_string()],
        )
        .unwrap();
        create_kb_impl(&state, "其它", "# 其它\n\n内容", &["其它".to_string()]).unwrap();

        let body_before = read_kb_impl(&state, &n1.id).unwrap().body;

        let report = rename_kb_tag_impl(&state, "旅行/泰国", "中国/泰国", true).unwrap();
        assert!(report.dry_run, "dry_run 应标记为 true");
        assert_eq!(report.old_tag, "旅行/泰国");
        assert_eq!(report.new_tag, "中国/泰国");
        assert_eq!(report.affected_count, 2, "应命中 2 篇（含子树）");
        assert!(report.affected_ids.contains(&n1.id));
        assert!(report.affected_ids.contains(&n2.id));
        assert!(report
            .renamed_tags
            .contains(&("旅行/泰国".to_string(), "中国/泰国".to_string())));
        assert!(report
            .renamed_tags
            .contains(&("旅行/泰国/曼谷".to_string(), "中国/泰国/曼谷".to_string())));

        // 磁盘未落盘：重读 body 仍含旧 tag
        let body_after = read_kb_impl(&state, &n1.id).unwrap().body;
        assert_eq!(body_before, body_after, "dry_run 不应改写磁盘");
        assert!(
            body_after.contains("#旅行/泰国"),
            "dry_run 后旧 tag 字面量应仍在"
        );
        assert!(
            !body_after.contains("#中国/泰国"),
            "dry_run 后不应出现新 tag"
        );
    }

    /// rename_kb_tag_impl：dry_run=false 真实提交，子树 tags 同步、index 同步。
    #[test]
    fn rename_kb_tag_impl_commits_and_syncs_index() {
        let (_temp, state) = kb_test_state();
        let n1 = create_kb_impl(
            &state,
            "泰国游",
            "# 泰国游\n\n内容",
            &["旅行/泰国".to_string()],
        )
        .unwrap();
        let n2 = create_kb_impl(
            &state,
            "曼谷游",
            "# 曼谷游\n\n内容",
            &["旅行/泰国/曼谷".to_string()],
        )
        .unwrap();
        create_kb_impl(&state, "其它", "# 其它\n\n内容", &["其它".to_string()]).unwrap();

        let report = rename_kb_tag_impl(&state, "旅行/泰国", "中国/泰国", false).unwrap();
        assert!(!report.dry_run, "提交后 dry_run 应为 false");
        assert_eq!(report.affected_count, 2);

        // n1 tag → 中国/泰国；n2 tag → 中国/泰国/曼谷；其它不变
        let r1 = read_kb_impl(&state, &n1.id).unwrap();
        assert!(r1.body.contains("#中国/泰国"), "n1 应含新 tag");
        assert!(!r1.body.contains("#旅行/泰国"), "n1 旧 tag 应被改写");
        let r2 = read_kb_impl(&state, &n2.id).unwrap();
        assert!(r2.body.contains("#中国/泰国/曼谷"), "n2 子树应同步");

        // index 同步：list 按新 tag 命中
        let listed = list_kb_impl(&state, Some("中国/泰国")).unwrap();
        assert!(
            listed.iter().any(|n| n.id == n1.id),
            "按新 tag 应能在 list 命中 n1"
        );
        assert!(
            listed.iter().any(|n| n.id == n2.id),
            "按新 tag 应能在 list 命中 n2"
        );
    }

    /// rename_kb_tag_impl：old == new 返回空报告（no-op，成功非错误）。
    #[test]
    fn rename_kb_tag_impl_old_equals_new_is_noop() {
        let (_temp, state) = kb_test_state();
        create_kb_impl(
            &state,
            "泰国游",
            "# 泰国游\n\n内容",
            &["旅行/泰国".to_string()],
        )
        .unwrap();
        let report = rename_kb_tag_impl(&state, "旅行/泰国", "旅行/泰国", true).unwrap();
        assert_eq!(report.affected_count, 0);
        assert!(report.affected_ids.is_empty());
    }

    /// rename_kb_tag_impl：new 已存在 → Err(already exists)。
    #[test]
    fn rename_kb_tag_impl_new_exists_errors() {
        let (_temp, state) = kb_test_state();
        create_kb_impl(
            &state,
            "泰国游",
            "# 泰国游\n\n内容",
            &["旅行/泰国".to_string()],
        )
        .unwrap();
        create_kb_impl(
            &state,
            "中国游",
            "# 中国游\n\n内容",
            &["中国/泰国".to_string()],
        )
        .unwrap();
        let err = rename_kb_tag_impl(&state, "旅行/泰国", "中国/泰国", false).unwrap_err();
        assert!(err.contains("already exists"), "new 已存在应报错: {}", err);
    }

    /// rename_kb_note_impl：不存在的 id → Err(NotFound)（破坏性操作须明确失败而非误改）。
    #[test]
    fn rename_kb_note_impl_not_found_returns_err() {
        let (_temp, state) = kb_test_state();
        let err = rename_kb_note_impl(&state, "zzzzzz", "新标题").unwrap_err();
        assert!(
            err.contains("not found"),
            "不存在的 id 应返回 NotFound: {}",
            err
        );
    }

    /// delete_kb_note_impl：支持以 filename（非 6 位 id）定位删除，
    /// 验证 `resolve_memo` 的 id-or-filename 语义对破坏性操作同样成立（R1 安全别名）。
    #[test]
    fn delete_kb_note_impl_resolves_by_filename() {
        let (temp, state) = kb_test_state();
        let note = create_kb_impl(&state, "按名删", "# 按名删\n\n内容", &[]).unwrap();
        let filename = note.filename.clone();
        let path = temp.path().join("knowledge").join("vault").join(&filename);
        assert!(path.exists(), "删除前应存在");

        // 以 filename 而非 id 调用
        let result = delete_kb_note_impl(&state, &filename).unwrap();
        assert_eq!(result.filename, filename);
        assert!(result.file_removed);
        assert!(!path.exists(), "以 filename 删除后物理文件应消失");
    }
}
