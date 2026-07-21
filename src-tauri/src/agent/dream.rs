// Dream 记忆整合引擎（U5）。
//
// 定期整合最近 N 条对话历史，调用 AI 生成结构化记忆条目写入 learnings 表。
// source_file 字段标记为 "dream"，前端 Memory 模块自然可见。
//
// 设计原则：
// - 复用 RllmProvider / first_available_provider / run_provider_capture（DRY）
// - 后台 watcher 模式参考 sentinel.rs（tokio::spawn + interval）
// - AI 输出 JSON 容错解析参考 wiki/ingest.rs 的 parse_ai_output 模式
// - learnings 写入与 dream_last_seq 更新在同一事务内（避免部分写入后重复处理）
// - AI 不可用 / 返回非 JSON 时降级为空数组，不 panic，不写入错误数据

use crate::adapter::{
    first_available_provider, run_provider_capture, RllmProvider, RllmProviderConfig,
};
use crate::db::AppState;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri::{AppHandle, Manager, State};

// ═══════════════════════════════════════════════════════════
// 常量
// ═══════════════════════════════════════════════════════════

/// Dream 生成的 learnings 在 source_file 字段的标记值。
const DREAM_SOURCE_TAG: &str = "dream";

/// 单次 Dream 整合最多加载的对话消息数。
const MAX_MESSAGES_TO_LOAD: i64 = 100;

/// 触发 Dream 整合所需的最少新消息数（信息量不足时跳过）。
const MIN_MESSAGES_TO_PROCESS: usize = 10;

/// 默认 Dream 检查间隔（秒）— 与 sleep 配合，避免配置变更时长时间不响应。
const DEFAULT_TICK_SECONDS: u64 = 60;

// ═══════════════════════════════════════════════════════════
// 配置与状态结构
// ═══════════════════════════════════════════════════════════

/// Dream 引擎配置（用户可编辑）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DreamConfig {
    /// 是否启用后台定时整合。
    pub enabled: bool,
    /// 触发间隔（小时）。
    pub interval_hours: u32,
}

impl Default for DreamConfig {
    /// 默认关闭，间隔 6 小时（避免盲目消耗 AI 配额）。
    fn default() -> Self {
        Self {
            enabled: false,
            interval_hours: 6,
        }
    }
}

/// Dream 引擎运行时状态（前端展示与命令返回）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DreamStatus {
    /// 是否启用。
    pub enabled: bool,
    /// 触发间隔（小时）。
    pub interval_hours: u32,
    /// 上次 Dream 整合处理到的 chat_messages.seq。
    pub last_seq: i64,
    /// 上次 Dream 运行的 ISO 时间（None 表示从未运行）。
    pub last_run_at: Option<String>,
    /// 上次 Dream 处理的消息数（None 表示从未运行）。
    pub last_run_message_count: Option<u32>,
}

impl Default for DreamStatus {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_hours: 6,
            last_seq: 0,
            last_run_at: None,
            last_run_message_count: None,
        }
    }
}

/// 内部结构：带 seq 号的对话消息（用于 Dream 整合）。
#[derive(Debug, Clone)]
struct MessageWithSeq {
    seq: i64,
    role: String,
    content: String,
}

/// AI 输出的单条记忆条目（容错解析的中间结构）。
#[derive(Debug, Clone, Deserialize)]
struct DreamMemory {
    title: String,
    content: String,
    #[serde(default)]
    tags: Vec<String>,
}

// ═══════════════════════════════════════════════════════════
// settings 读写
// ═══════════════════════════════════════════════════════════

/// 从 settings 读取 DreamConfig（缺失或解析失败时返回默认值）。
pub fn read_dream_config(conn: &Connection) -> DreamConfig {
    let enabled: bool = conn
        .query_row(
            "SELECT value FROM settings WHERE key='dream_enabled'",
            [],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .and_then(|v| match v.to_lowercase().as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        })
        .unwrap_or(false);

    let interval_hours: u32 = conn
        .query_row(
            "SELECT value FROM settings WHERE key='dream_interval_hours'",
            [],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|h| *h > 0)
        .unwrap_or(6);

    DreamConfig {
        enabled,
        interval_hours,
    }
}

/// 持久化 DreamConfig 到 settings 表（UPSERT）。
pub fn write_dream_config(conn: &Connection, config: &DreamConfig) -> Result<(), String> {
    let interval = if config.interval_hours == 0 {
        6
    } else {
        config.interval_hours
    };
    conn.execute(
        "INSERT INTO settings (key, value) VALUES ('dream_enabled', ?1) \
         ON CONFLICT(key) DO UPDATE SET value = ?1",
        params![if config.enabled { "true" } else { "false" }],
    )
    .map_err(|e| {
        log::error!(
            "[dream] write_dream_config failed: key=dream_enabled error={}",
            e
        );
        e.to_string()
    })?;
    conn.execute(
        "INSERT INTO settings (key, value) VALUES ('dream_interval_hours', ?1) \
         ON CONFLICT(key) DO UPDATE SET value = ?1",
        params![interval.to_string()],
    )
    .map_err(|e| {
        log::error!(
            "[dream] write_dream_config failed: key=dream_interval_hours error={}",
            e
        );
        e.to_string()
    })?;
    Ok(())
}

/// 读取 DreamStatus（合并 config + last_seq + last_run_at）。
pub fn read_dream_status(conn: &Connection) -> DreamStatus {
    let config = read_dream_config(conn);

    let last_seq: i64 = conn
        .query_row(
            "SELECT value FROM settings WHERE key='dream_last_seq'",
            [],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0);

    let last_run_at: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key='dream_last_run_at'",
            [],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .filter(|s| !s.is_empty() && s != "null")
        .map(|s| s.trim_matches('"').to_string());

    // last_run_message_count 不单独持久化，仅命令触发时由当前调用方填充
    DreamStatus {
        enabled: config.enabled,
        interval_hours: config.interval_hours,
        last_seq,
        last_run_at,
        last_run_message_count: None,
    }
}

// ═══════════════════════════════════════════════════════════
// 消息加载
// ═══════════════════════════════════════════════════════════

/// 加载 seq > last_seq 的对话消息（按 seq 升序），最多 limit 条。
/// 仅返回 user / assistant 文本消息，跳过 tool 消息（无整合价值）。
fn load_messages_since(
    conn: &Connection,
    last_seq: i64,
    limit: i64,
) -> Result<Vec<MessageWithSeq>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT seq, role, content FROM chat_messages \
             WHERE seq > ?1 AND role IN ('user','assistant') AND content != '' \
             ORDER BY seq ASC LIMIT ?2",
        )
        .map_err(|e| {
            log::error!("[dream] load_messages_since prepare failed: error={}", e);
            e.to_string()
        })?;
    let rows = stmt
        .query_map(params![last_seq, limit], |r| {
            Ok(MessageWithSeq {
                seq: r.get(0)?,
                role: r.get(1)?,
                content: r.get(2)?,
            })
        })
        .map_err(|e| {
            log::error!("[dream] load_messages_since query_map failed: error={}", e);
            e.to_string()
        })?;
    let mut out: Vec<MessageWithSeq> = Vec::new();
    for m in rows.flatten() {
        out.push(m);
    }
    Ok(out)
}

// ═══════════════════════════════════════════════════════════
// Prompt 构建（纯函数，便于单测）
// ═══════════════════════════════════════════════════════════

/// 构建 Dream 提示词：把对话历史格式化为 user/assistant 交替的文本，附加输出要求。
fn build_dream_prompt(messages: &[MessageWithSeq]) -> String {
    let mut transcript = String::new();
    for m in messages {
        let label = match m.role.as_str() {
            "user" => "用户",
            "assistant" => "助手",
            _ => "其他",
        };
        transcript.push_str(&format!("{}: {}\n", label, m.content));
    }
    format!(
        "你是 Personal OS 的记忆整合引擎。请从以下对话历史中提取值得长期记住的信息：\n\
         1. 用户的关键偏好和习惯\n\
         2. 重要决策及其理由\n\
         3. 学到的新知识或技能\n\
         4. 项目相关的重要事实\n\n\
         对话历史：\n{}\n\n\
         输出 JSON 数组，每项格式：{{ \"title\": \"简短标题\", \"content\": \"详细内容\", \"tags\": [\"标签1\"] }}\n\
         如果没有值得记住的信息，返回空数组 []。\n\
         请直接输出 JSON 数组，不要包裹在 markdown 代码块中。",
        transcript
    )
}

// ═══════════════════════════════════════════════════════════
// AI 输出解析（容错，纯函数）
// ═══════════════════════════════════════════════════════════

/// 从 LLM 原始输出中提取 JSON 数组子串（去掉 ```json 围栏与噪声文本）。
fn extract_json_array(raw: &str) -> String {
    let s = raw.trim();
    // 1. 尝试 ```json ... ``` 围栏
    if let Some(start) = s.find("```json") {
        let rest = &s[start + 7..];
        if let Some(end) = rest.find("```") {
            let candidate = rest[..end].trim();
            if candidate.starts_with('[') {
                return candidate.to_string();
            }
        }
    }
    // 2. 尝试 ``` ... ``` 通用围栏
    if let Some(start) = s.find("```") {
        let rest = &s[start + 3..];
        if let Some(end) = rest.find("```") {
            let candidate = rest[..end].trim();
            if candidate.starts_with('[') {
                return candidate.to_string();
            }
        }
    }
    // 3. 截取第一个 [ 到最后一个 ]
    if let (Some(start), Some(end)) = (s.find('['), s.rfind(']')) {
        if end > start {
            return s[start..=end].to_string();
        }
    }
    raw.to_string()
}

/// 容错解析 AI 输出为 DreamMemory 列表。
/// 任何解析失败均返回空 Vec（不 panic、不写入错误数据）。
fn parse_dream_ai_output(raw: &str) -> Vec<DreamMemory> {
    let json_str = extract_json_array(raw);
    match serde_json::from_str::<Vec<DreamMemory>>(&json_str) {
        Ok(list) => list
            .into_iter()
            .filter(|m| !m.title.is_empty() && !m.content.is_empty())
            .collect(),
        Err(e) => {
            log::warn!(
                "[dream] parse_dream_ai_output failed: error={} excerpt={}",
                e,
                json_str.chars().take(200).collect::<String>()
            );
            Vec::new()
        }
    }
}

// ═══════════════════════════════════════════════════════════
// learnings 写入（事务，与 dream_last_seq 同事务）
// ═══════════════════════════════════════════════════════════

/// 事务批量写入 learnings + 更新 dream_last_seq + dream_last_run_at。
/// 返回写入的 learnings 数量。
fn save_learnings_with_progress(
    conn: &mut Connection,
    memories: &[DreamMemory],
    max_seq: i64,
) -> Result<u32, String> {
    let tx = conn.transaction().map_err(|e| {
        log::error!(
            "[dream] save_learnings transaction begin failed: error={}",
            e
        );
        e.to_string()
    })?;
    let now = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
    let mut count: u32 = 0;
    for m in memories {
        let id = uuid::Uuid::new_v4().to_string();
        let tags_json = if m.tags.is_empty() {
            "[]".to_string()
        } else {
            serde_json::to_string(&m.tags).unwrap_or_else(|_| "[]".to_string())
        };
        if let Err(e) = tx.execute(
            "INSERT INTO learnings (id, title, content, source_file, tags, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![id, m.title, m.content, DREAM_SOURCE_TAG, tags_json, now],
        ) {
            log::error!(
                "[dream] save_learnings insert failed: title={} error={}",
                m.title,
                e
            );
            if let Err(rb) = tx.rollback() {
                log::warn!("[dream] save_learnings rollback failed: error={}", rb);
            }
            return Err(e.to_string());
        }
        count += 1;
    }
    // 同事务更新 dream_last_seq 与 dream_last_run_at，避免部分写入后重复处理
    if let Err(e) = tx.execute(
        "INSERT INTO settings (key, value) VALUES ('dream_last_seq', ?1) \
         ON CONFLICT(key) DO UPDATE SET value = ?1",
        params![max_seq.to_string()],
    ) {
        log::error!(
            "[dream] save_learnings update dream_last_seq failed: error={}",
            e
        );
        if let Err(rb) = tx.rollback() {
            log::warn!("[dream] save_learnings rollback failed: error={}", rb);
        }
        return Err(e.to_string());
    }
    if let Err(e) = tx.execute(
        "INSERT INTO settings (key, value) VALUES ('dream_last_run_at', ?1) \
         ON CONFLICT(key) DO UPDATE SET value = ?1",
        params![now],
    ) {
        log::error!(
            "[dream] save_learnings update dream_last_run_at failed: error={}",
            e
        );
        if let Err(rb) = tx.rollback() {
            log::warn!("[dream] save_learnings rollback failed: error={}", rb);
        }
        return Err(e.to_string());
    }
    tx.commit().map_err(|e| {
        log::error!("[dream] save_learnings commit failed: error={}", e);
        e.to_string()
    })?;
    Ok(count)
}

// ═══════════════════════════════════════════════════════════
// AI Provider 调用
// ═══════════════════════════════════════════════════════════

/// 从 settings 读取 HTTP Provider 配置。委托 `agent::read_http_config` 共享实现。
/// T2：返回 rllm 统一配置 `RllmProviderConfig`。
fn read_http_config(state: &AppState) -> Option<RllmProviderConfig> {
    crate::agent::read_http_config(state)
}

/// 调用 AI Provider 返回原始文本。优先 HTTP Provider（与 Agent Loop 一致），
/// 不可用时回退到 CLI Provider（first_available_provider + run_provider_capture）。
async fn call_ai(app: &AppHandle, prompt: &str) -> Result<String, String> {
    let state = app.state::<AppState>();
    // 1. 尝试 rllm 统一 Provider（与 Agent Loop 一致）
    if let Some(cfg) = read_http_config(&state) {
        let provider_id = cfg.provider_id.clone();
        // system 在构建期注入；dream 无 system 提示，传 None
        let provider = RllmProvider::new(cfg, None).map_err(|e| {
            log::error!("[dream] RllmProvider::new failed: error={}", e);
            e
        })?;
        let messages = vec![crate::agent::types::Message::user(prompt.to_string())];
        let on_delta = |ev: crate::agent::types::StreamEvent| {
            if let crate::agent::types::StreamEvent::TextDelta(_) = ev {}
        };
        // U4：chat() 返回 (text, tool_calls, Option<Usage>)，dream 不使用工具，丢弃 tool_calls 与 usage
        let (text, _tool_calls, _usage) = provider
            .chat(&messages, "", &[], &on_delta)
            .await
            .map_err(|e| {
                log::error!("[dream] RllmProvider.chat failed: error={}", e);
                e
            })?;
        log::info!(
            "[dream] AI call via rllm: provider={} bytes={}",
            provider_id,
            text.len()
        );
        return Ok(text);
    }
    // 2. 回退到 CLI Provider
    let provider = first_available_provider().ok_or_else(|| {
        log::warn!("[dream] no AI provider available");
        "No AI provider available. Configure HTTP provider or install claude/codex/gemini CLI."
            .to_string()
    })?;
    let raw = run_provider_capture(provider, prompt, None)
        .await
        .map_err(|e| {
            log::error!("[dream] run_provider_capture failed: error={}", e);
            e
        })?;
    log::info!("[dream] AI call via CLI: bytes={}", raw.len());
    Ok(raw)
}

// ═══════════════════════════════════════════════════════════
// Dream 主循环
// ═══════════════════════════════════════════════════════════

/// 执行一次 Dream 整合周期。
///
/// 流程：
/// 1. 读取 dream_last_seq
/// 2. 加载 seq > dream_last_seq 的消息（最多 100 条）
/// 3. 若消息数 < 10，跳过本轮（信息量不足）
/// 4. 构建 Prompt，调用 AI
/// 5. 容错解析 AI 输出为 DreamMemory 列表
/// 6. 事务写入 learnings + 更新 dream_last_seq + dream_last_run_at
/// 7. 返回写入数量
pub async fn run_dream_cycle(app: &AppHandle) -> Result<u32, String> {
    let start = std::time::Instant::now();
    log::info!("[dream] run_dream_cycle: start");

    // 1. 读取 dream_last_seq
    let last_seq: i64 = {
        let state = app.state::<AppState>();
        let conn = state.db.lock().map_err(|e| {
            log::error!("[dream] run_dream_cycle db lock failed: error={}", e);
            e.to_string()
        })?;
        conn.query_row(
            "SELECT value FROM settings WHERE key='dream_last_seq'",
            [],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0)
    };

    // 2. 加载新消息（spawn_blocking 避免 DB 阻塞 tokio runtime）
    let app_for_blocking = app.clone();
    let messages = tokio::task::spawn_blocking(move || -> Result<Vec<MessageWithSeq>, String> {
        let state = app_for_blocking.state::<AppState>();
        let conn = state.db.lock().map_err(|e| {
            log::error!("[dream] run_dream_cycle spawn lock failed: error={}", e);
            e.to_string()
        })?;
        load_messages_since(&conn, last_seq, MAX_MESSAGES_TO_LOAD)
    })
    .await
    .map_err(|e| {
        log::error!(
            "[dream] run_dream_cycle spawn_blocking join failed: error={}",
            e
        );
        e.to_string()
    })??;

    let msg_count = messages.len();
    let max_seq = messages.last().map(|m| m.seq).unwrap_or(last_seq);
    log::info!(
        "[dream] loaded messages: count={} last_seq={} max_seq={}",
        msg_count,
        last_seq,
        max_seq
    );

    // 3. 信息量不足时跳过
    if msg_count < MIN_MESSAGES_TO_PROCESS {
        log::info!(
            "[dream] skip: messages={} < min={}",
            msg_count,
            MIN_MESSAGES_TO_PROCESS
        );
        // 仍更新 dream_last_run_at 以便前端展示"上次运行时间"
        if let Some(state) = app.try_state::<AppState>() {
            if let Ok(conn) = state.db.lock() {
                let now = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
                let _: rusqlite::Result<usize> = conn.execute(
                    "INSERT INTO settings (key, value) VALUES ('dream_last_run_at', ?1) \
                     ON CONFLICT(key) DO UPDATE SET value = ?1",
                    params![now],
                );
            }
        }
        return Ok(0);
    }

    // 4. 构建 Prompt + 调用 AI
    let prompt = build_dream_prompt(&messages);
    let raw = call_ai(app, &prompt).await?;

    // 5. 解析 AI 输出
    let memories = parse_dream_ai_output(&raw);
    log::info!("[dream] AI output parsed: memories={}", memories.len());

    // 6. 事务写入 learnings + 更新 dream_last_seq
    let app_for_save = app.clone();
    let saved = tokio::task::spawn_blocking(move || -> Result<u32, String> {
        let state = app_for_save.state::<AppState>();
        let mut conn = state.db.lock().map_err(|e| {
            log::error!("[dream] save spawn lock failed: error={}", e);
            e.to_string()
        })?;
        save_learnings_with_progress(&mut conn, &memories, max_seq)
    })
    .await
    .map_err(|e| {
        log::error!("[dream] save spawn_blocking join failed: error={}", e);
        e.to_string()
    })??;

    log::info!(
        "[dream] run_dream_cycle: done duration_ms={} saved={}",
        start.elapsed().as_millis(),
        saved
    );
    Ok(saved)
}

// ═══════════════════════════════════════════════════════════
// 后台 watcher
// ═══════════════════════════════════════════════════════════

/// 启动 Dream 后台 watcher。
///
/// 实现：tokio::spawn 一个后台 task，每 DEFAULT_TICK_SECONDS 秒唤醒一次检查
/// `dream_enabled` 配置；自上次运行超过 `dream_interval_hours` 时触发 run_dream_cycle。
/// 配置变更（开关 / 间隔）在下个 tick 立即生效（无需重启）。
pub fn start_dream_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last_run: Option<std::time::Instant> = None;
        let tick = Duration::from_secs(DEFAULT_TICK_SECONDS);
        loop {
            tokio::time::sleep(tick).await;
            // 读取最新配置（每 tick 重新读 DB，配置变更立即生效）
            let config = {
                let state = app.state::<AppState>();
                let conn = match state.db.lock() {
                    Ok(c) => c,
                    Err(e) => {
                        log::warn!("[dream] watcher config read lock failed: error={}", e);
                        continue;
                    }
                };
                read_dream_config(&conn)
            };
            if !config.enabled {
                continue;
            }
            // 间隔检查
            let interval = Duration::from_secs((config.interval_hours.max(1) as u64) * 3600);
            let should_run = match last_run {
                None => true,
                Some(t) => t.elapsed() >= interval,
            };
            if !should_run {
                continue;
            }
            log::info!(
                "[dream] watcher triggering run_dream_cycle: interval_hours={}",
                config.interval_hours
            );
            match run_dream_cycle(&app).await {
                Ok(n) => {
                    last_run = Some(std::time::Instant::now());
                    log::info!("[dream] watcher run completed: saved={}", n);
                }
                Err(e) => {
                    log::warn!("[dream] watcher run failed: error={}", e);
                    // 失败时也更新 last_run 避免下个 tick 立即重试（保留 1 个间隔冷却）
                    last_run = Some(std::time::Instant::now());
                }
            }
        }
    });
}

// ═══════════════════════════════════════════════════════════
// Tauri 命令（前端通过 IPC 调用）
// ═══════════════════════════════════════════════════════════

/// 手动触发一次 Dream 整合周期（忽略 dream_enabled 与间隔检查）。
/// 返回当前 DreamStatus。
#[tauri::command]
pub async fn trigger_dream(app: AppHandle) -> Result<DreamStatus, String> {
    log::info!("[dream] trigger_dream: start");
    match run_dream_cycle(&app).await {
        Ok(saved) => {
            log::info!("[dream] trigger_dream: done saved={}", saved);
            let state = app.state::<AppState>();
            let conn = state.db.lock().map_err(|e| {
                log::error!("[dream] trigger_dream status lock failed: error={}", e);
                e.to_string()
            })?;
            let mut status = read_dream_status(&conn);
            status.last_run_message_count = Some(saved);
            Ok(status)
        }
        Err(e) => {
            log::error!("[dream] trigger_dream failed: error={}", e);
            Err(e)
        }
    }
}

/// 读取当前 Dream 状态（enabled / last_seq / last_run_at / interval_hours）。
#[tauri::command]
pub fn get_dream_status(state: State<AppState>) -> Result<DreamStatus, String> {
    let conn = state.db.lock().map_err(|e| {
        log::error!("[dream] get_dream_status lock failed: error={}", e);
        e.to_string()
    })?;
    Ok(read_dream_status(&conn))
}

/// 读取 Dream 配置。
#[tauri::command]
pub fn get_dream_config(state: State<AppState>) -> Result<DreamConfig, String> {
    let conn = state.db.lock().map_err(|e| {
        log::error!("[dream] get_dream_config lock failed: error={}", e);
        e.to_string()
    })?;
    Ok(read_dream_config(&conn))
}

/// 保存 Dream 配置（持久化到 settings 表）。
#[tauri::command]
pub fn set_dream_config(state: State<AppState>, config: DreamConfig) -> Result<(), String> {
    let start = std::time::Instant::now();
    log::info!(
        "[dream] set_dream_config: start enabled={} interval_hours={}",
        config.enabled,
        config.interval_hours
    );
    let conn = state.db.lock().map_err(|e| {
        log::error!("[dream] set_dream_config lock failed: error={}", e);
        e.to_string()
    })?;
    write_dream_config(&conn, &config)?;
    log::info!(
        "[dream] set_dream_config: done duration_ms={}",
        start.elapsed().as_millis()
    );
    Ok(())
}

// ═══════════════════════════════════════════════════════════
// 单元测试
// ═══════════════════════════════════════════════════════════

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::RllmProtocol;
    use crate::db;
    use rusqlite::Connection;

    /// 初始化内存数据库（复用 db::init_database 保证 schema 一致）。
    fn setup() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        db::init_database(&c).unwrap();
        c
    }

    /// 插入一条 chat_messages 行，返回 seq。
    fn insert_message(conn: &Connection, role: &str, content: &str, seq: i64) -> i64 {
        conn.execute(
            "INSERT INTO chat_messages (id, role, content, seq) VALUES (?1, ?2, ?3, ?4)",
            params![uuid::Uuid::new_v4().to_string(), role, content, seq],
        )
        .unwrap();
        seq
    }

    // ── 配置结构测试 ──

    #[test]
    fn test_dream_config_default() {
        let cfg = DreamConfig::default();
        assert!(!cfg.enabled, "默认应关闭");
        assert_eq!(cfg.interval_hours, 6, "默认间隔 6 小时");
    }

    #[test]
    fn test_dream_config_roundtrip() {
        let cfg = DreamConfig {
            enabled: true,
            interval_hours: 12,
        };
        let json = serde_json::to_string(&cfg).unwrap();
        let cfg2: DreamConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(cfg.enabled, cfg2.enabled);
        assert_eq!(cfg.interval_hours, cfg2.interval_hours);
    }

    #[test]
    fn test_dream_status_default() {
        let s = DreamStatus::default();
        assert!(!s.enabled);
        assert_eq!(s.interval_hours, 6);
        assert_eq!(s.last_seq, 0);
        assert!(s.last_run_at.is_none());
        assert!(s.last_run_message_count.is_none());
    }

    // ── settings 读写测试 ──

    #[test]
    fn test_read_dream_config_uses_defaults_when_missing() {
        let conn = setup();
        let cfg = read_dream_config(&conn);
        assert!(!cfg.enabled);
        assert_eq!(cfg.interval_hours, 6);
    }

    #[test]
    fn test_write_then_read_dream_config() {
        let conn = setup();
        let cfg = DreamConfig {
            enabled: true,
            interval_hours: 24,
        };
        write_dream_config(&conn, &cfg).unwrap();
        let cfg2 = read_dream_config(&conn);
        assert!(cfg2.enabled);
        assert_eq!(cfg2.interval_hours, 24);
    }

    #[test]
    fn test_write_dream_config_clamps_zero_interval() {
        let conn = setup();
        let cfg = DreamConfig {
            enabled: true,
            interval_hours: 0,
        };
        write_dream_config(&conn, &cfg).unwrap();
        let cfg2 = read_dream_config(&conn);
        assert_eq!(cfg2.interval_hours, 6, "interval_hours=0 应回退到默认 6");
    }

    #[test]
    fn test_read_dream_status_with_persisted_values() {
        let conn = setup();
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('dream_enabled', 'true')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('dream_interval_hours', '3')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('dream_last_seq', '42')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('dream_last_run_at', '2026-07-20T10:00:00')",
            [],
        )
        .unwrap();
        let status = read_dream_status(&conn);
        assert!(status.enabled);
        assert_eq!(status.interval_hours, 3);
        assert_eq!(status.last_seq, 42);
        assert_eq!(status.last_run_at.as_deref(), Some("2026-07-20T10:00:00"));
    }

    #[test]
    fn test_read_dream_status_treats_null_as_none() {
        let conn = setup();
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('dream_last_run_at', 'null')",
            [],
        )
        .unwrap();
        let status = read_dream_status(&conn);
        assert!(status.last_run_at.is_none(), "字符串 'null' 应视为 None");
    }

    // ── 消息加载测试 ──

    #[test]
    fn test_load_messages_since_filters_by_seq() {
        let conn = setup();
        insert_message(&conn, "user", "msg1", 10);
        insert_message(&conn, "assistant", "msg2", 20);
        insert_message(&conn, "user", "msg3", 30);

        let msgs = load_messages_since(&conn, 15, 100).unwrap();
        assert_eq!(msgs.len(), 2, "应仅返回 seq > 15 的消息");
        assert_eq!(msgs[0].seq, 20);
        assert_eq!(msgs[1].seq, 30);
    }

    #[test]
    fn test_load_messages_since_skips_empty_content() {
        let conn = setup();
        insert_message(&conn, "user", "", 10);
        insert_message(&conn, "user", "real", 20);
        let msgs = load_messages_since(&conn, 0, 100).unwrap();
        assert_eq!(msgs.len(), 1, "空内容消息应被跳过");
        assert_eq!(msgs[0].content, "real");
    }

    #[test]
    fn test_load_messages_since_skips_tool_role() {
        let conn = setup();
        insert_message(&conn, "user", "u1", 10);
        insert_message(&conn, "tool", "t1", 20);
        insert_message(&conn, "assistant", "a1", 30);
        let msgs = load_messages_since(&conn, 0, 100).unwrap();
        assert_eq!(msgs.len(), 2, "tool 角色消息应被跳过");
        assert_eq!(msgs[0].role, "user");
        assert_eq!(msgs[1].role, "assistant");
    }

    #[test]
    fn test_load_messages_since_respects_limit() {
        let conn = setup();
        for i in 1..=50 {
            insert_message(&conn, "user", &format!("m{}", i), i);
        }
        let msgs = load_messages_since(&conn, 0, 10).unwrap();
        assert_eq!(msgs.len(), 10, "应受 limit 约束");
        assert_eq!(msgs[0].seq, 1);
        assert_eq!(msgs[9].seq, 10);
    }

    #[test]
    fn test_load_messages_since_empty_when_no_new() {
        let conn = setup();
        insert_message(&conn, "user", "old", 5);
        let msgs = load_messages_since(&conn, 10, 100).unwrap();
        assert!(msgs.is_empty());
    }

    // ── Prompt 构建测试 ──

    #[test]
    fn test_build_dream_prompt_contains_transcript_and_requirements() {
        let messages = vec![
            MessageWithSeq {
                seq: 1,
                role: "user".into(),
                content: "我喜欢用 Rust".into(),
            },
            MessageWithSeq {
                seq: 2,
                role: "assistant".into(),
                content: "好的，记下了".into(),
            },
        ];
        let prompt = build_dream_prompt(&messages);
        assert!(prompt.contains("记忆整合引擎"), "prompt 应含角色定位");
        assert!(
            prompt.contains("用户: 我喜欢用 Rust"),
            "prompt 应含用户消息"
        );
        assert!(prompt.contains("助手: 好的，记下了"), "prompt 应含助手消息");
        assert!(prompt.contains("JSON 数组"), "prompt 应要求 JSON 数组");
        assert!(prompt.contains("title"), "prompt 应含 title 字段说明");
        assert!(prompt.contains("content"), "prompt 应含 content 字段说明");
        assert!(prompt.contains("tags"), "prompt 应含 tags 字段说明");
        assert!(prompt.contains("[]"), "prompt 应说明空数组语义");
    }

    #[test]
    fn test_build_dream_prompt_handles_empty_messages() {
        let messages: Vec<MessageWithSeq> = Vec::new();
        let prompt = build_dream_prompt(&messages);
        // 即使无消息也应生成合法 prompt（不 panic）
        assert!(prompt.contains("记忆整合引擎"));
    }

    #[test]
    fn test_build_dream_prompt_uses_chinese_role_labels() {
        let messages = vec![MessageWithSeq {
            seq: 1,
            role: "user".into(),
            content: "hi".into(),
        }];
        let prompt = build_dream_prompt(&messages);
        assert!(prompt.contains("用户:"), "应使用中文角色标签");
    }

    // ── AI 输出解析测试 ──

    #[test]
    fn test_parse_dream_ai_output_valid_json() {
        let raw = r#"[
            {"title":"偏好Rust","content":"用户表达了对 Rust 的偏好","tags":["编程","Rust"]},
            {"title":"项目X进展","content":"项目X已进入测试阶段","tags":["项目"]}
        ]"#;
        let memories = parse_dream_ai_output(raw);
        assert_eq!(memories.len(), 2);
        assert_eq!(memories[0].title, "偏好Rust");
        assert_eq!(
            memories[0].tags,
            vec!["编程".to_string(), "Rust".to_string()]
        );
        assert_eq!(memories[1].content, "项目X已进入测试阶段");
    }

    #[test]
    fn test_parse_dream_ai_output_empty_array() {
        let raw = "[]";
        let memories = parse_dream_ai_output(raw);
        assert!(memories.is_empty());
    }

    #[test]
    fn test_parse_dream_ai_output_markdown_fence() {
        let raw = "```json\n[{\"title\":\"t\",\"content\":\"c\",\"tags\":[]}]\n```";
        let memories = parse_dream_ai_output(raw);
        assert_eq!(memories.len(), 1);
        assert_eq!(memories[0].title, "t");
    }

    #[test]
    fn test_parse_dream_ai_output_generic_fence() {
        let raw = "```\n[{\"title\":\"t\",\"content\":\"c\",\"tags\":[]}]\n```";
        let memories = parse_dream_ai_output(raw);
        assert_eq!(memories.len(), 1);
    }

    #[test]
    fn test_parse_dream_ai_output_with_noise() {
        let raw = "好的，以下是提取的记忆：\n[{\"title\":\"t\",\"content\":\"c\",\"tags\":[]}]\n以上是结果。";
        let memories = parse_dream_ai_output(raw);
        assert_eq!(memories.len(), 1);
    }

    #[test]
    fn test_parse_dream_ai_output_invalid_returns_empty() {
        let raw = "这不是 JSON 也不是数组";
        let memories = parse_dream_ai_output(raw);
        assert!(memories.is_empty(), "非法 JSON 应返回空数组");
    }

    #[test]
    fn test_parse_dream_ai_output_filters_empty_title_or_content() {
        let raw = r#"[
            {"title":"","content":"无标题","tags":[]},
            {"title":"无内容","content":"","tags":[]},
            {"title":"正常","content":"内容","tags":[]}
        ]"#;
        let memories = parse_dream_ai_output(raw);
        assert_eq!(memories.len(), 1, "应过滤掉 title 或 content 为空的项");
        assert_eq!(memories[0].title, "正常");
    }

    #[test]
    fn test_parse_dream_ai_output_missing_tags_uses_default() {
        let raw = r#"[{"title":"t","content":"c"}]"#;
        let memories = parse_dream_ai_output(raw);
        assert_eq!(memories.len(), 1);
        assert!(memories[0].tags.is_empty(), "缺失 tags 应默认为空数组");
    }

    #[test]
    fn test_extract_json_array_direct() {
        let s = r#"[{"a":1}]"#;
        assert_eq!(extract_json_array(s), s);
    }

    #[test]
    fn test_extract_json_array_from_fence() {
        let s = "```json\n[1,2,3]\n```";
        assert_eq!(extract_json_array(s), "[1,2,3]");
    }

    #[test]
    fn test_extract_json_array_with_prefix_noise() {
        let s = "结果如下：\n[1,2,3]\n完成";
        assert_eq!(extract_json_array(s), "[1,2,3]");
    }

    // ── learnings 写入测试 ──

    #[test]
    fn test_save_learnings_with_progress_writes_rows_and_settings() {
        let mut conn = setup();
        let memories = vec![
            DreamMemory {
                title: "记忆1".into(),
                content: "内容1".into(),
                tags: vec!["标签1".into()],
            },
            DreamMemory {
                title: "记忆2".into(),
                content: "内容2".into(),
                tags: vec![],
            },
        ];
        let count = save_learnings_with_progress(&mut conn, &memories, 99).unwrap();
        assert_eq!(count, 2);

        // learnings 表应新增 2 条 source_file=dream 的记录
        let db_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM learnings WHERE source_file='dream'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(db_count, 2);

        // dream_last_seq 应更新为 99
        let last_seq: String = conn
            .query_row(
                "SELECT value FROM settings WHERE key='dream_last_seq'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(last_seq, "99");

        // dream_last_run_at 应非空
        let last_run: String = conn
            .query_row(
                "SELECT value FROM settings WHERE key='dream_last_run_at'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!last_run.is_empty());
    }

    #[test]
    fn test_save_learnings_with_progress_empty_list_still_updates_seq() {
        let mut conn = setup();
        let memories: Vec<DreamMemory> = Vec::new();
        let count = save_learnings_with_progress(&mut conn, &memories, 50).unwrap();
        assert_eq!(count, 0, "空列表应写入 0 条");

        // 即使无 learnings 写入，dream_last_seq 仍应更新（避免重复处理）
        let last_seq: String = conn
            .query_row(
                "SELECT value FROM settings WHERE key='dream_last_seq'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(last_seq, "50");
    }

    #[test]
    fn test_save_learnings_with_progress_tags_serialized_as_json() {
        let mut conn = setup();
        let memories = vec![DreamMemory {
            title: "t".into(),
            content: "c".into(),
            tags: vec!["a".into(), "b".into()],
        }];
        save_learnings_with_progress(&mut conn, &memories, 1).unwrap();
        let tags: String = conn
            .query_row(
                "SELECT tags FROM learnings WHERE source_file='dream' LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tags, r#"["a","b"]"#, "tags 应序列化为 JSON 数组字符串");
    }

    // ── HTTP 配置读取测试 ──

    /// 构造测试用 AppState（复用 sentinel/mcp/feishu 字段，dream 不需要额外 state）。
    fn make_state(conn: Connection) -> AppState {
        AppState {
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
            knowledge: crate::db::mock_knowledge(),
        }
    }

    #[test]
    fn test_read_http_config_returns_none_when_missing() {
        let conn = setup();
        let state = make_state(conn);
        assert!(read_http_config(&state).is_none());
    }

    #[test]
    fn test_read_http_config_returns_some_when_valid() {
        let conn = setup();
        let config = serde_json::json!({
            "provider": "openai",
            "api_key": "sk-test",
            "model": "gpt-5.5",
            "base_url": ""
        });
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('ai_provider_config', ?1)",
            params![config.to_string()],
        )
        .unwrap();
        let state = make_state(conn);
        let cfg = read_http_config(&state).expect("应返回 Some");
        assert_eq!(cfg.provider_id, "openai");
        assert_eq!(cfg.api_key, "sk-test");
        assert_eq!(cfg.model, "gpt-5.5");
        assert_eq!(cfg.protocol, RllmProtocol::OpenAICompatible);
    }

    #[test]
    fn test_read_http_config_returns_none_when_api_key_empty() {
        let conn = setup();
        let config = serde_json::json!({
            "provider": "openai",
            "api_key": "",
            "model": "gpt-5.5",
            "base_url": ""
        });
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('ai_provider_config', ?1)",
            params![config.to_string()],
        )
        .unwrap();
        let state = make_state(conn);
        assert!(read_http_config(&state).is_none());
    }

    // ── 集成测试（需真实 AI Provider，标记 #[ignore]）──

    /// 端到端验证：需真实 AI Provider + Tauri AppHandle，无法在纯单测中构造。
    /// 本地手动运行：cargo test --lib -- --ignored
    #[test]
    #[ignore]
    fn test_run_dream_cycle_e2e() {
        // 完整端到端需 AppHandle 与真实 AI Provider
        // 此处仅验证 prompt 构建 + 解析逻辑链路（已在其他单测覆盖）
        let messages = vec![MessageWithSeq {
            seq: 1,
            role: "user".into(),
            content: "test".into(),
        }];
        let prompt = build_dream_prompt(&messages);
        assert!(prompt.contains("记忆整合引擎"));
    }
}
