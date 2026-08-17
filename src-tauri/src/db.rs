use crate::adapter::feishu::FeishuClient;
use crate::agent::mcp::McpServerManager;
use flowix_core::memo_file::MemoFile;
use rusqlite::Connection;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::Notify;

pub struct AppState {
    pub db: Mutex<Connection>,
    /// 哨兵脏标记：任意写命令成功后置 true，Rust 端防抖 loop 据此触发扫描。
    pub sentinel_dirty: Arc<AtomicBool>,
    /// 哨兵唤醒信号：与 `sentinel_dirty` 配合实现事件驱动防抖（替代前端防抖）。
    pub sentinel_notify: Arc<Notify>,
    /// 哨兵总开关：由用户手动控制。关闭时 `mark_sentinel_dirty` 直接跳过（不置脏、不唤醒），
    /// 确保关闭后零后台活动；默认关闭，避免盲目扫描。
    pub sentinel_enabled: Arc<AtomicBool>,
    /// MCP Server 管理器：跨命令复用的长连接（stdio 子进程 / SSE 长连接）。
    /// std::sync::Mutex 仅短暂持有以读写 HashMap（同步快操作）；
    /// 实际 async RPC 通过内部 tokio::sync::Mutex 进行。
    pub mcp_manager: Arc<Mutex<McpServerManager>>,
    /// 飞书 API Client：跨命令复用，持有 app_access_token 缓存。
    /// 使用 tokio::sync::Mutex 允许 lock().await 跨 await 持有
    /// （FeishuClient 的 send_message/list_approvals/read_doc 均为 async 方法，
    /// 调用期间需持续持有 &mut self 以更新 token 缓存）。
    pub feishu_client: Arc<tokio::sync::Mutex<FeishuClient>>,
    /// flowix-core 知识库存储（T1）：Markdown 为唯一真源，index.db 可重建。
    /// 与 personal-os.db 完全独立，零冲突、零迁移。写路径短暂持有 std RwLock
    /// 写锁（flowix 内部再走 fs2 跨进程文件锁串行化），命令层不外泄锁。
    pub knowledge: Arc<RwLock<MemoFile>>,
    /// Agent Loop 取消标志：前端「停止」按钮置 true，循环在检查点
    /// （每轮迭代顶部 / 每个工具 dispatch 前）感知后优雅退出。
    /// 检查点式取消：LLM 流式调用本身不可中断，取消在当前调用完成后的
    /// 最近检查点生效（P0 借鉴 dsh AbortSignal 的桌面级简化）。
    pub agent_cancel: Arc<AtomicBool>,
    /// Agent Loop steering 收件箱（P1 借鉴 dsh Inbox 的 next-step 语义简化版）：
    /// 循环运行中用户提交的补充/纠偏指令在此排队，每轮迭代头部 drain 合并进
    /// 上下文，实现「不打断执行的中途纠偏」。仅短暂持锁 push/drain。
    pub agent_inbox: Arc<Mutex<VecDeque<String>>>,
}

impl AppState {
    /// 标记哨兵需要重新扫描（写命令成功后调用，零 LLM 依赖）。
    /// 若哨兵被用户关闭，则直接返回——不置脏、不唤醒 loop，彻底零后台开销。
    pub fn mark_sentinel_dirty(&self) {
        if !self.sentinel_enabled.load(Ordering::SeqCst) {
            return;
        }
        self.sentinel_dirty.store(true, Ordering::SeqCst);
        self.sentinel_notify.notify_one();
    }

    /// 读取哨兵开关状态。
    pub fn is_sentinel_enabled(&self) -> bool {
        self.sentinel_enabled.load(Ordering::SeqCst)
    }

    /// 仅更新内存开关标志；持久化由调用方写 `settings` 表完成。
    pub fn set_sentinel_enabled(&self, on: bool) {
        self.sentinel_enabled.store(on, Ordering::SeqCst);
    }

    /// 请求取消正在运行的 Agent Loop（前端「停止」按钮调用）。
    pub fn request_agent_cancel(&self) {
        self.agent_cancel.store(true, Ordering::SeqCst);
    }

    /// 清除取消标志（每轮 Agent Loop 启动时调用，避免上一轮的取消污染下一轮）。
    pub fn clear_agent_cancel(&self) {
        self.agent_cancel.store(false, Ordering::SeqCst);
    }

    /// 查询取消标志（循环检查点调用）。
    pub fn is_agent_cancelled(&self) -> bool {
        self.agent_cancel.load(Ordering::SeqCst)
    }

    /// P1：循环运行中推入用户补充指令（steering，非阻塞）。
    pub fn push_agent_steer(&self, msg: String) {
        if let Ok(mut inbox) = self.agent_inbox.lock() {
            inbox.push_back(msg);
        }
    }

    /// P1：排空 steering 收件箱（每轮迭代头部调用），返回按提交顺序的指令列表。
    pub fn drain_agent_inbox(&self) -> Vec<String> {
        match self.agent_inbox.lock() {
            Ok(mut inbox) => inbox.drain(..).collect(),
            Err(_) => Vec::new(),
        }
    }
}

/// 同步读取 settings 表单项（供非命令上下文复用，如 fs 路径校验、chat 工作区定位）。
pub fn get_setting_sync(conn: &Connection, key: &str) -> Result<String, rusqlite::Error> {
    conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
        r.get::<_, String>(0)
    })
}

/// 执行参数化查询并将结果映射为 Vec<T>，封装 prepare/query_map/filter_map/collect 样板。
/// 调用方仍需自行 lock db，此函数仅减少查询映射的重复代码。
pub fn query_rows<T, P>(
    conn: &Connection,
    sql: &str,
    params: P,
    mapper: impl Fn(&rusqlite::Row) -> rusqlite::Result<T>,
) -> Result<Vec<T>, String>
where
    P: rusqlite::Params,
{
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params, mapper)
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

pub fn init_database(conn: &Connection) -> Result<(), rusqlite::Error> {
    log::info!("[db] init_database: starting schema setup");
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA busy_timeout = 5000;

        CREATE TABLE IF NOT EXISTS projects (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            description TEXT DEFAULT '',
            owner TEXT DEFAULT '',
            due_date TEXT DEFAULT '',
            progress REAL DEFAULT 0.0,
            created_at TEXT DEFAULT (datetime('now')),
            updated_at TEXT DEFAULT (datetime('now'))
        );

        CREATE TABLE IF NOT EXISTS task_phases (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            title TEXT NOT NULL,
            target_date TEXT DEFAULT '',
            phase_type TEXT DEFAULT 'phase',    -- phase | milestone | iteration
            sort_order INTEGER DEFAULT 0,
            created_at TEXT DEFAULT (datetime('now'))
        );

        CREATE TABLE IF NOT EXISTS task_mains (
            id TEXT PRIMARY KEY,
            phase_id TEXT NOT NULL REFERENCES task_phases(id) ON DELETE CASCADE,
            title TEXT NOT NULL,
            status TEXT DEFAULT 'pending',
            priority TEXT DEFAULT 'normal',     -- low | normal | high | urgent
            sort_order INTEGER DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS task_subs (
            id TEXT PRIMARY KEY,
            main_id TEXT NOT NULL REFERENCES task_mains(id) ON DELETE CASCADE,
            title TEXT NOT NULL,
            assignee TEXT DEFAULT '',
            start_date TEXT DEFAULT '',
            due_date TEXT DEFAULT '',
            completed INTEGER DEFAULT 0,
            status TEXT DEFAULT 'todo',          -- todo | in_progress | done | blocked | cancelled
            priority TEXT DEFAULT 'normal',      -- low | normal | high | urgent
            tags TEXT DEFAULT '[]',              -- JSON 数组字符串
            sort_order INTEGER DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS kanban_cards (
            id TEXT PRIMARY KEY,
            project_id TEXT REFERENCES projects(id) ON DELETE CASCADE,
            column_type TEXT NOT NULL DEFAULT 'todo',
            title TEXT NOT NULL,
            tags TEXT DEFAULT '[]',
            source_task_id TEXT DEFAULT '',
            sort_order INTEGER DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS task_relations (
            id TEXT PRIMARY KEY,
            from_id TEXT NOT NULL REFERENCES task_subs(id) ON DELETE CASCADE,
            to_id TEXT NOT NULL REFERENCES task_subs(id) ON DELETE CASCADE,
            relation_type TEXT NOT NULL,         -- blocks | blocked_by | relates_to
            UNIQUE(from_id, to_id, relation_type)
        );

        CREATE TABLE IF NOT EXISTS skills (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            excerpt TEXT DEFAULT '',
            tags TEXT DEFAULT '[]',
            file_path TEXT DEFAULT '',
            category TEXT DEFAULT '_uncategorized',
            sort_order INTEGER DEFAULT 0,
            updated_at TEXT DEFAULT (datetime('now'))
        );

        CREATE TABLE IF NOT EXISTS skill_categories (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            color TEXT DEFAULT '',
            sort_order INTEGER DEFAULT 0,
            created_at TEXT DEFAULT (datetime('now'))
        );

        CREATE INDEX IF NOT EXISTS idx_skills_category ON skills(category);
        CREATE INDEX IF NOT EXISTS idx_skill_categories_sort ON skill_categories(sort_order);

        -- ── SOPs：Skill 的操作化拆解，支持手工创建与模板转换生成 ──
        CREATE TABLE IF NOT EXISTS sops (
            id TEXT PRIMARY KEY,
            skill_id TEXT REFERENCES skills(id) ON DELETE SET NULL,
            title TEXT NOT NULL,
            content TEXT DEFAULT '',
            source TEXT DEFAULT 'manual',  -- manual | template
            sort_order INTEGER DEFAULT 0,
            created_at TEXT DEFAULT (datetime('now')),
            updated_at TEXT DEFAULT (datetime('now'))
        );

        CREATE INDEX IF NOT EXISTS idx_sops_skill_id ON sops(skill_id);

        CREATE TABLE IF NOT EXISTS bookmarks (
            id TEXT PRIMARY KEY,
            category TEXT DEFAULT '',
            title TEXT NOT NULL,
            url TEXT NOT NULL,
            sort_order INTEGER DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS reviews (
            date TEXT PRIMARY KEY,
            file_path TEXT DEFAULT '',
            template_used TEXT DEFAULT ''
        );

        CREATE TABLE IF NOT EXISTS settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        INSERT OR IGNORE INTO settings (key, value) VALUES ('workspace_root', '');
        INSERT OR IGNORE INTO settings (key, value) VALUES ('skills_root', '');
        INSERT OR IGNORE INTO settings (key, value) VALUES ('review_root', '');
        INSERT OR IGNORE INTO settings (key, value) VALUES ('writing_root', '');
        INSERT OR IGNORE INTO settings (key, value) VALUES ('mcp_servers_config', '[]');
        INSERT OR IGNORE INTO settings (key, value) VALUES ('feishu_app_config', '{\"app_id\":null,\"app_secret\":null,\"encrypt_key\":null,\"verification_token\":null}');
        -- ── Dream 记忆整合引擎默认配置（U5）──
        INSERT OR IGNORE INTO settings (key, value) VALUES ('dream_enabled', 'false');
        INSERT OR IGNORE INTO settings (key, value) VALUES ('dream_interval_hours', '6');
        INSERT OR IGNORE INTO settings (key, value) VALUES ('dream_last_seq', '0');
        INSERT OR IGNORE INTO settings (key, value) VALUES ('dream_last_run_at', 'null');

        CREATE INDEX IF NOT EXISTS idx_task_subs_main_id ON task_subs(main_id);
        CREATE INDEX IF NOT EXISTS idx_task_subs_due_date ON task_subs(due_date);
        CREATE INDEX IF NOT EXISTS idx_task_subs_completed ON task_subs(completed);
        CREATE INDEX IF NOT EXISTS idx_task_mains_phase_id ON task_mains(phase_id);
        CREATE INDEX IF NOT EXISTS idx_task_phases_project_id ON task_phases(project_id);
        CREATE INDEX IF NOT EXISTS idx_kanban_cards_project_id ON kanban_cards(project_id);
        CREATE INDEX IF NOT EXISTS idx_task_relations_from_id ON task_relations(from_id);
        CREATE INDEX IF NOT EXISTS idx_task_relations_to_id ON task_relations(to_id);
        CREATE INDEX IF NOT EXISTS idx_bookmarks_category ON bookmarks(category);

        -- ── Dashboard (Apex Dashboard integration) ──────────
        CREATE TABLE IF NOT EXISTS dashboard_sections (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            section_type TEXT NOT NULL DEFAULT 'memo',  -- memo | todo | projects | notes
            sort_order INTEGER DEFAULT 0,
            collapsed INTEGER DEFAULT 0,
            created_at TEXT DEFAULT (datetime('now'))
        );

        CREATE TABLE IF NOT EXISTS dashboard_cards (
            id TEXT PRIMARY KEY,
            section_id TEXT NOT NULL REFERENCES dashboard_sections(id) ON DELETE CASCADE,
            card_type TEXT NOT NULL DEFAULT 'memo',
            content TEXT DEFAULT '{}',                   -- JSON: { text?, items?, file_refs?, project_filter? }
            source_task_id TEXT DEFAULT '',              -- 关联 task_subs.id（todo 卡片可选）
            gcol INTEGER DEFAULT 1,                      -- grid 列宽
            grow INTEGER DEFAULT 1,                      -- grid 行高
            sort_order INTEGER DEFAULT 0,
            created_at TEXT DEFAULT (datetime('now'))
        );

        CREATE TABLE IF NOT EXISTS pomodoro_sessions (
            id TEXT PRIMARY KEY,
            activity TEXT DEFAULT 'focus',
            task_sub_id TEXT DEFAULT '',                 -- 关联 task_subs.id
            started_at TEXT NOT NULL,
            duration_sec INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS countdowns (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            target_date TEXT NOT NULL,
            source_project_id TEXT DEFAULT '',           -- 关联 projects.id
            sort_order INTEGER DEFAULT 0
        );

        CREATE INDEX IF NOT EXISTS idx_dashboard_cards_section_id ON dashboard_cards(section_id);
        CREATE INDEX IF NOT EXISTS idx_pomodoro_sessions_started_at ON pomodoro_sessions(started_at);
        CREATE INDEX IF NOT EXISTS idx_pomodoro_sessions_task_sub_id ON pomodoro_sessions(task_sub_id);
        CREATE INDEX IF NOT EXISTS idx_countdowns_source_project_id ON countdowns(source_project_id);

        -- ── Agent / Sentinel (P0 AI 原生地基) ──
        CREATE TABLE IF NOT EXISTS risk_findings (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL,
            project_title TEXT DEFAULT '',
            risk_type TEXT NOT NULL,
            severity TEXT NOT NULL,
            title TEXT NOT NULL,
            detail TEXT DEFAULT '',
            task_id TEXT DEFAULT '',
            created_at TEXT DEFAULT (datetime('now','localtime')),
            dismissed INTEGER DEFAULT 0
        );

        -- AI 综合研判报告（档C：识别风险+产出建议+可采纳）。单例行（id=1）整体替换。
        CREATE TABLE IF NOT EXISTS sentinel_reports (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            summary TEXT DEFAULT '',
            briefs_json TEXT DEFAULT '[]',
            created_at TEXT DEFAULT (datetime('now','localtime'))
        );


        -- ── FTS5 知识库（P1-4 本地全文检索）──
        CREATE VIRTUAL TABLE IF NOT EXISTS kb_fts USING fts5(
            source_type,   -- 'project' | 'task' | 'note' | 'skill' | 'learning' | 'decision' | 'strategy'
            source_id,     -- 对应表主键
            title,         -- 标题/名称
            body,          -- 可检索正文
            project_id,    -- 便于按项目过滤（可空）
            tokenize='trigram'  -- 三元组分词：支持中文/CJK 子串检索（unicode61 不切分中文）
        );

        -- ── P1-3 记忆库：AI 从写作室/复盘中沉淀的可复用知识 ──
        CREATE TABLE IF NOT EXISTS learnings (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            content TEXT DEFAULT '',
            source_file TEXT DEFAULT '',
            tags TEXT DEFAULT '[]',              -- JSON 数组字符串
            created_at TEXT DEFAULT (datetime('now')),
            updated_at TEXT DEFAULT (datetime('now'))
        );

        CREATE TABLE IF NOT EXISTS decisions (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            rationale TEXT DEFAULT '',            -- 决策理由
            alternatives TEXT DEFAULT '[]',       -- JSON 数组：被考虑的备选方案
            source_file TEXT DEFAULT '',
            status TEXT DEFAULT 'active',         -- active | superseded | archived
            created_at TEXT DEFAULT (datetime('now')),
            updated_at TEXT DEFAULT (datetime('now'))
        );

        CREATE TABLE IF NOT EXISTS strategy_docs (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            content TEXT DEFAULT '',
            category TEXT DEFAULT '_uncategorized',
            source_file TEXT DEFAULT '',
            created_at TEXT DEFAULT (datetime('now')),
            updated_at TEXT DEFAULT (datetime('now'))
        );

        -- ── 对话历史持久化（U5）──
        CREATE TABLE IF NOT EXISTS chat_messages (
            id TEXT PRIMARY KEY,
            role TEXT NOT NULL,               -- user | assistant | tool
            content TEXT DEFAULT '',
            tool_calls TEXT DEFAULT '[]',    -- JSON 数组（assistant 消息的工具调用）
            tool_call_id TEXT DEFAULT '',    -- tool 消息关联的 tool_call id
            tool_name TEXT DEFAULT '',       -- tool 消息对应的工具名（用于 Gemini functionResponse.name）
            seq INTEGER NOT NULL DEFAULT 0,  -- 单调递增序列号，避免同时间戳排序不确定
            created_at TEXT DEFAULT (datetime('now','localtime'))
        );

        CREATE INDEX IF NOT EXISTS idx_chat_messages_created ON chat_messages(created_at);
        CREATE INDEX IF NOT EXISTS idx_chat_messages_seq ON chat_messages(seq);

        CREATE INDEX IF NOT EXISTS idx_learnings_created ON learnings(created_at);
        CREATE INDEX IF NOT EXISTS idx_decisions_status ON decisions(status);
        CREATE INDEX IF NOT EXISTS idx_strategy_docs_category ON strategy_docs(category);

        -- ── U4：per-call cost tracking（工具调用 + LLM 用量日志）──
        -- 一行 = 一次工具调用；同一次 LLM 调用产生的多个 tool_call 共享同一 llm_call_id
        -- 与 tokens_in/tokens_out/estimated（复制到每个 tool_call 行）。
        -- LLM 调用无 tool_call（纯文本响应）时，写一行 tool_name='(text_response)' 记录 usage。
        -- U5 成本累计查询时用 DISTINCT llm_call_id 去重 LLM 用量，避免重复计算。
        CREATE TABLE IF NOT EXISTS tool_calls_log (
            id TEXT PRIMARY KEY,                     -- 行 uuid
            llm_call_id TEXT DEFAULT '',             -- 同一次 LLM 调用的标识符（uuid，多个 tool_call 共享）
            iteration INTEGER NOT NULL DEFAULT 0,    -- Agent Loop 第几次迭代
            tool_name TEXT NOT NULL,                 -- 工具名（纯文本响应时为 '(text_response)'）
            arguments TEXT DEFAULT '',               -- 工具入参 JSON 字符串
            result TEXT DEFAULT '',                  -- 工具返回 JSON 字符串（截断 500 字符）
            success INTEGER NOT NULL DEFAULT 0,      -- 1=成功，0=失败
            duration_ms INTEGER NOT NULL DEFAULT 0,  -- 工具执行耗时（毫秒）
            tokens_in INTEGER NOT NULL DEFAULT 0,    -- 本次 LLM 调用的输入 token（多个 tool_call 共享同一值）
            tokens_out INTEGER NOT NULL DEFAULT 0,   -- 本次 LLM 调用的输出 token（多个 tool_call 共享同一值）
            model TEXT DEFAULT '',                   -- 模型名
            estimated INTEGER NOT NULL DEFAULT 0,    -- 1=本地估算，0=真实返回
            created_at TEXT DEFAULT (datetime('now','localtime'))
        );

        CREATE INDEX IF NOT EXISTS idx_tool_calls_log_created ON tool_calls_log(created_at);
        CREATE INDEX IF NOT EXISTS idx_tool_calls_log_tool_name ON tool_calls_log(tool_name);
        CREATE INDEX IF NOT EXISTS idx_tool_calls_log_model ON tool_calls_log(model);
        CREATE INDEX IF NOT EXISTS idx_tool_calls_log_llm_call_id ON tool_calls_log(llm_call_id);
        ",
    )
    .map_err(|e| {
        log::error!("[db] init_database failed: error=execute_batch base schema: {}", e);
        e
    })?;
    log::info!("[db] schema: base tables created");

    // ── 容错迁移：为已存在的 skills 表补充新字段（CREATE TABLE IF NOT EXISTS 不会更新旧表结构）──
    log::info!("[db] schema: running migration ensure_skills_schema");
    ensure_skills_schema(conn).map_err(|e| {
        log::error!(
            "[db] init_database failed: error=ensure_skills_schema: {}",
            e
        );
        e
    })?;
    // ── 容错迁移：为已存在的 projects 任务表补充 v1.2 新字段 ──
    log::info!("[db] schema: running migration ensure_projects_schema");
    ensure_projects_schema(conn).map_err(|e| {
        log::error!(
            "[db] init_database failed: error=ensure_projects_schema: {}",
            e
        );
        e
    })?;
    // ── 工作台「项目工作区」固定分区 + 项目节点卡片字段容错迁移 ──
    log::info!("[db] schema: running migration ensure_dashboard_schema");
    ensure_dashboard_schema(conn).map_err(|e| {
        log::error!(
            "[db] init_database failed: error=ensure_dashboard_schema: {}",
            e
        );
        e
    })?;
    // ── SOP schema 容错迁移 ──
    log::info!("[db] schema: running migration ensure_sops_schema");
    ensure_sops_schema(conn).map_err(|e| {
        log::error!("[db] init_database failed: error=ensure_sops_schema: {}", e);
        e
    })?;
    // ── chat_messages 容错迁移：补 tool_name / seq 列 ──
    log::info!("[db] schema: running migration ensure_chat_messages_schema");
    ensure_chat_messages_schema(conn).map_err(|e| {
        log::error!(
            "[db] init_database failed: error=ensure_chat_messages_schema: {}",
            e
        );
        e
    })?;

    // 确保「未分类」内置泳道存在
    conn.execute(
        "INSERT OR IGNORE INTO skill_categories (id, name, color, sort_order) VALUES ('_uncategorized', '未分类', '', 9999)",
        [],
    )
    .map_err(|e| {
        log::error!("[db] init_database failed: error=insert uncategorized: {}", e);
        e
    })?;

    log::info!("[db] init_database: schema setup complete");
    Ok(())
}

/// 检查并补全 skills 表的 category/sort_order 字段。
/// 独立成 pub 函数，便于在命令层做兜底调用（防止 init_database 静默失败导致 schema 不一致）。
///
/// U3：新增 soul / capabilities / allowed_tools 三列（DEFAULT NULL，向后兼容）。
/// - soul：人格描述字符串（DeepTutor SKILL.md 规范）
/// - capabilities：capability 白名单 JSON 数组字符串（如 `["chat","research"]`）
/// - allowed_tools：工具名白名单 JSON 数组字符串（如 `["search_kb_notes"]`）
pub fn ensure_skills_schema(conn: &Connection) -> Result<(), rusqlite::Error> {
    let mut cols = conn.prepare("PRAGMA table_info(skills)")?;
    let mut col_names: Vec<String> = Vec::new();
    let q = cols.query_map([], |r| r.get::<_, String>(1))?;
    for r in q.flatten() {
        col_names.push(r);
    }
    drop(cols);
    if !col_names.iter().any(|c| c == "category") {
        conn.execute(
            "ALTER TABLE skills ADD COLUMN category TEXT DEFAULT '_uncategorized'",
            [],
        )?;
    }
    if !col_names.iter().any(|c| c == "sort_order") {
        conn.execute(
            "ALTER TABLE skills ADD COLUMN sort_order INTEGER DEFAULT 0",
            [],
        )?;
    }
    // U3：DeepTutor SKILL.md 规范扩展字段（DEFAULT NULL，非空表迁移安全）
    add_column_if_missing(conn, "skills", "soul", "TEXT DEFAULT NULL")?;
    add_column_if_missing(conn, "skills", "capabilities", "TEXT DEFAULT NULL")?;
    add_column_if_missing(conn, "skills", "allowed_tools", "TEXT DEFAULT NULL")?;
    Ok(())
}

/// 检查并补全项目任务表的 v1.2 新字段（priority / status / tags / target_date / phase_type）。
/// 同时对旧数据做一次性迁移：task_subs.completed → status。
/// CREATE TABLE IF NOT EXISTS 不会更新已存在旧表，故需显式 ALTER + 数据回填。
pub fn ensure_projects_schema(conn: &Connection) -> Result<(), rusqlite::Error> {
    // projects: tags
    add_column_if_missing(conn, "projects", "tags", "TEXT DEFAULT '[]'")?;

    // task_phases: target_date / phase_type
    add_column_if_missing(conn, "task_phases", "target_date", "TEXT DEFAULT ''")?;
    add_column_if_missing(conn, "task_phases", "phase_type", "TEXT DEFAULT 'phase'")?;

    // task_mains: priority
    add_column_if_missing(conn, "task_mains", "priority", "TEXT DEFAULT 'normal'")?;

    // task_subs: status / priority / tags
    add_column_if_missing(conn, "task_subs", "status", "TEXT DEFAULT 'todo'")?;
    add_column_if_missing(conn, "task_subs", "priority", "TEXT DEFAULT 'normal'")?;
    add_column_if_missing(conn, "task_subs", "tags", "TEXT DEFAULT '[]'")?;

    // bookmarks: 扩展字段（描述 / 标签 / 笔记 / AI 摘要 / 收藏 / 归档 / 时间戳）
    // 参考 linkding / Karakeep 数据模型，使书签可被应用内 AI 通过 kb_fts 检索
    // 注意：SQLite 不允许 ALTER TABLE ADD COLUMN 使用非恒量 DEFAULT（如 datetime('now')），
    // 故 created_at/updated_at 用常量 DEFAULT ''，再 UPDATE 回填已有数据的时间戳。
    add_column_if_missing(conn, "bookmarks", "description", "TEXT DEFAULT ''")?;
    add_column_if_missing(conn, "bookmarks", "tags", "TEXT DEFAULT '[]'")?;
    add_column_if_missing(conn, "bookmarks", "notes", "TEXT DEFAULT ''")?;
    add_column_if_missing(conn, "bookmarks", "ai_summary", "TEXT DEFAULT ''")?;
    add_column_if_missing(conn, "bookmarks", "favorite", "INTEGER DEFAULT 0")?;
    add_column_if_missing(conn, "bookmarks", "archived", "INTEGER DEFAULT 0")?;
    add_column_if_missing(conn, "bookmarks", "created_at", "TEXT DEFAULT ''")?;
    add_column_if_missing(conn, "bookmarks", "updated_at", "TEXT DEFAULT ''")?;
    // 回填已有书签的时间戳（空值补当前时间）
    conn.execute(
        "UPDATE bookmarks SET created_at = datetime('now') WHERE created_at = '' OR created_at IS NULL",
        [],
    )?;
    conn.execute(
        "UPDATE bookmarks SET updated_at = datetime('now') WHERE updated_at = '' OR updated_at IS NULL",
        [],
    )?;

    // task_activity_log: 子任务关键字段变更时间线（P1-4）
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS task_activity_log (
            id TEXT PRIMARY KEY,
            task_id TEXT NOT NULL REFERENCES task_subs(id) ON DELETE CASCADE,
            field TEXT NOT NULL,
            old_value TEXT,
            new_value TEXT,
            changed_at TEXT DEFAULT (datetime('now'))
        );",
    )?;
    // P0-3 审计：actor 区分人工 / Agent 改动（默认 'user'，代执行时落 'agent'）
    add_column_if_missing(conn, "task_activity_log", "actor", "TEXT DEFAULT 'user'")?;

    // 旧数据迁移：completed=1 → status='done'，completed=0 → status='todo'
    // 仅对已为默认 'todo' 的行回填，避免覆盖已显式设置的值
    conn.execute(
        "UPDATE task_subs SET status='done' WHERE completed=1 AND status='todo'",
        [],
    )?;
    conn.execute(
        "UPDATE task_subs SET status='todo' WHERE completed=0 AND status='todo'",
        [],
    )?;

    Ok(())
}

/// 工作台 schema 容错迁移：为 dashboard_sections 补 is_fixed，为 dashboard_cards 补 source_project_id。
/// 供「项目工作区」固定分区 + 「项目节点」绑定卡片使用。
pub fn ensure_dashboard_schema(conn: &Connection) -> Result<(), rusqlite::Error> {
    add_column_if_missing(conn, "dashboard_sections", "is_fixed", "INTEGER DEFAULT 0")?;
    add_column_if_missing(
        conn,
        "dashboard_cards",
        "source_project_id",
        "TEXT DEFAULT ''",
    )?;
    Ok(())
}

/// SOP schema 容错迁移：为已存在的数据库补 sops 表及索引。
pub fn ensure_sops_schema(conn: &Connection) -> Result<(), rusqlite::Error> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS sops (
            id TEXT PRIMARY KEY,
            skill_id TEXT REFERENCES skills(id) ON DELETE SET NULL,
            title TEXT NOT NULL,
            content TEXT DEFAULT '',
            source TEXT DEFAULT 'manual',
            sort_order INTEGER DEFAULT 0,
            created_at TEXT DEFAULT (datetime('now')),
            updated_at TEXT DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_sops_skill_id ON sops(skill_id);",
    )
}

/// chat_messages 容错迁移：为已存在的旧表补充 tool_name / seq 列。
/// 同时补建 seq 索引。CREATE TABLE IF NOT EXISTS 不会更新旧表，故需显式 ALTER。
/// 迁移后旧消息的 tool_name 默认空串、seq 默认 0；新消息由 save_messages 显式递增 seq。
pub fn ensure_chat_messages_schema(conn: &Connection) -> Result<(), rusqlite::Error> {
    add_column_if_missing(conn, "chat_messages", "tool_name", "TEXT DEFAULT ''")?;
    add_column_if_missing(conn, "chat_messages", "seq", "INTEGER NOT NULL DEFAULT 0")?;
    conn.execute_batch("CREATE INDEX IF NOT EXISTS idx_chat_messages_seq ON chat_messages(seq);")?;
    Ok(())
}

/// 通用辅助：若某表缺某列则用 ALTER 补充。
fn add_column_if_missing(
    conn: &Connection,
    table: &str,
    column: &str,
    definition: &str,
) -> Result<(), rusqlite::Error> {
    let sql = format!("PRAGMA table_info({table})");
    let mut stmt = conn.prepare(&sql)?;
    let mut has = false;
    let q = stmt.query_map([], |r| r.get::<_, String>(1))?;
    for row in q.flatten() {
        if row == column {
            has = true;
            break;
        }
    }
    drop(stmt);
    if !has {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"),
            [],
        )?;
    }
    Ok(())
}

/// 测试用：构造一个指向唯一临时目录的 `knowledge` 状态（不触碰业务库）。
#[cfg(test)]
pub fn mock_knowledge() -> Arc<RwLock<MemoFile>> {
    use flowix_core::memo_file::MemoFile;
    let dir = std::env::temp_dir().join(format!("po_kb_test_{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&dir);
    Arc::new(RwLock::new(MemoFile::new(dir)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_test_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_database(&conn).unwrap();
        conn
    }

    #[test]
    fn test_init_creates_tables() {
        let conn = setup_test_db();
        // Verify tables exist
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .filter_map(|r| r.ok())
            .collect();
        assert!(tables.contains(&"projects".to_string()));
        assert!(tables.contains(&"task_phases".to_string()));
        assert!(tables.contains(&"task_mains".to_string()));
        assert!(tables.contains(&"task_subs".to_string()));
        assert!(tables.contains(&"kanban_cards".to_string()));
        assert!(tables.contains(&"skills".to_string()));
        assert!(tables.contains(&"bookmarks".to_string()));
        assert!(tables.contains(&"reviews".to_string()));
        assert!(tables.contains(&"settings".to_string()));
    }

    #[test]
    fn test_project_crud() {
        let conn = setup_test_db();
        // Create
        conn.execute(
            "INSERT INTO projects (id, title, description, owner, due_date, progress) VALUES ('p1', 'Test Project', 'Desc', 'Me', '2026-12-31', 0.0)",
            [],
        ).unwrap();

        // Read
        let (title, progress): (String, f64) = conn
            .query_row(
                "SELECT title, progress FROM projects WHERE id='p1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(title, "Test Project");
        assert_eq!(progress, 0.0);

        // Update
        conn.execute("UPDATE projects SET progress=50.0 WHERE id='p1'", [])
            .unwrap();
        let progress: f64 = conn
            .query_row("SELECT progress FROM projects WHERE id='p1'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert!((progress - 50.0).abs() < 0.001);

        // Delete
        conn.execute("DELETE FROM projects WHERE id='p1'", [])
            .unwrap();
        let count: i32 = conn
            .query_row("SELECT COUNT(*) FROM projects", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn test_task_phase_main_sub_relation() {
        let conn = setup_test_db();
        // Insert project
        conn.execute(
            "INSERT INTO projects (id, title) VALUES ('p1', 'Project')",
            [],
        )
        .unwrap();
        // Insert phase
        conn.execute("INSERT INTO task_phases (id, project_id, title, sort_order) VALUES ('ph1', 'p1', 'Phase 1', 0)", []).unwrap();
        // Insert main task
        conn.execute("INSERT INTO task_mains (id, phase_id, title, status) VALUES ('m1', 'ph1', 'Main Task', 'pending')", []).unwrap();
        // Insert sub tasks
        conn.execute(
            "INSERT INTO task_subs (id, main_id, title, completed) VALUES ('s1', 'm1', 'Sub 1', 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO task_subs (id, main_id, title, completed) VALUES ('s2', 'm1', 'Sub 2', 1)",
            [],
        )
        .unwrap();

        // Verify data
        let phase_count: i32 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_phases WHERE project_id='p1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(phase_count, 1);

        let sub_done: i32 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_subs WHERE main_id='m1' AND completed=1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(sub_done, 1);

        // Cascade delete should work
        conn.execute("DELETE FROM task_phases WHERE id='ph1'", [])
            .unwrap();
        let main_count: i32 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_mains WHERE phase_id='ph1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(main_count, 0);
    }

    #[test]
    fn test_settings_kv() {
        let conn = setup_test_db();
        // Insert
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('theme', 'dark')",
            [],
        )
        .unwrap();
        // Read
        let val: String = conn
            .query_row("SELECT value FROM settings WHERE key='theme'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(val, "dark");
        // Upsert
        conn.execute("INSERT INTO settings (key, value) VALUES ('theme', 'light') ON CONFLICT(key) DO UPDATE SET value='light'", []).unwrap();
        let val: String = conn
            .query_row("SELECT value FROM settings WHERE key='theme'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(val, "light");
    }

    // ── U4: tool_calls_log 表 schema 测试 ──────────────

    /// U4：tool_calls_log 表应被 init_database 创建，且包含全部 13 个字段。
    #[test]
    fn test_tool_calls_log_table_created() {
        let conn = setup_test_db();
        let cols: Vec<String> = conn
            .prepare("PRAGMA table_info(tool_calls_log)")
            .unwrap()
            .query_map([], |r| r.get::<_, String>(1))
            .unwrap()
            .filter_map(|r| r.ok())
            .collect();
        // 13 个字段
        assert_eq!(cols.len(), 13, "tool_calls_log 应有 13 个字段: {:?}", cols);
        // 必需字段全部存在
        for required in [
            "id",
            "llm_call_id",
            "iteration",
            "tool_name",
            "arguments",
            "result",
            "success",
            "duration_ms",
            "tokens_in",
            "tokens_out",
            "model",
            "estimated",
            "created_at",
        ] {
            assert!(
                cols.contains(&required.to_string()),
                "字段 {} 应存在: {:?}",
                required,
                cols
            );
        }
    }

    /// U4：tool_calls_log 表应能插入一条完整记录，并按 llm_call_id 去重查询 LLM 用量。
    /// 此测试验证 U5 成本累计查询的 SQL 模式可行。
    #[test]
    fn test_tool_calls_log_insert_and_dedup_query() {
        let conn = setup_test_db();
        // 模拟一次 LLM 调用产生 2 个 tool_call（共享同一 llm_call_id 与 usage）
        conn.execute(
            "INSERT INTO tool_calls_log (id, llm_call_id, iteration, tool_name, arguments, result, success, duration_ms, tokens_in, tokens_out, model, estimated) \
             VALUES ('r1','llm-uuid-1',1,'search_kb','{\"q\":\"x\"}','{\"hits\":[]}',1,15,100,20,'gpt-4o',1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO tool_calls_log (id, llm_call_id, iteration, tool_name, arguments, result, success, duration_ms, tokens_in, tokens_out, model, estimated) \
             VALUES ('r2','llm-uuid-1',1,'list_projects','{}','[]',1,8,100,20,'gpt-4o',1)",
            [],
        )
        .unwrap();
        // 第二次 LLM 调用（不同 llm_call_id）产生 1 个 tool_call
        conn.execute(
            "INSERT INTO tool_calls_log (id, llm_call_id, iteration, tool_name, arguments, result, success, duration_ms, tokens_in, tokens_out, model, estimated) \
             VALUES ('r3','llm-uuid-2',2,'read_kb_note','{\"id\":\"a1\"}','body',1,30,150,40,'gpt-4o',1)",
            [],
        )
        .unwrap();

        // U5 查询模式 1：总 LLM 成本（DISTINCT llm_call_id 去重，避免重复计算）
        let (total_in, total_out): (i64, i64) = conn
            .query_row(
                "SELECT SUM(tokens_in), SUM(tokens_out) FROM \
                 (SELECT DISTINCT llm_call_id, tokens_in, tokens_out FROM tool_calls_log \
                  WHERE llm_call_id != '')",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(total_in, 250, "总 tokens_in 应为 100 + 150 = 250");
        assert_eq!(total_out, 60, "总 tokens_out 应为 20 + 40 = 60");

        // U5 查询模式 2：工具调用次数（不需去重，每行就是一次工具调用）
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM tool_calls_log", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 3, "应有 3 次工具调用记录");

        // U5 查询模式 3：按工具名聚合调用次数
        let search_kb_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM tool_calls_log WHERE tool_name='search_kb'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(search_kb_count, 1);

        // U5 查询模式 4：按模型分组成本
        let (model_in, model_out): (i64, i64) = conn
            .query_row(
                "SELECT SUM(tokens_in), SUM(tokens_out) FROM \
                 (SELECT DISTINCT llm_call_id, tokens_in, tokens_out, model FROM tool_calls_log \
                  WHERE model='gpt-4o')",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(model_in, 250);
        assert_eq!(model_out, 60);
    }

    /// v1.2 迁移：模拟「旧版数据库」（缺新列、无 task_relations 表），
    /// 插入 completed=1 的旧数据后调用 ensure_projects_schema，
    /// 应补全新列、创建 task_relations，并把 completed=1 → status='done'。
    #[test]
    fn test_projects_schema_v12_migration() {
        let conn = Connection::open_in_memory().unwrap();

        // 旧版 schema（无 status/priority/tags/target_date/phase_type，无 task_relations）
        conn.execute_batch(
            "CREATE TABLE projects (id TEXT PRIMARY KEY, title TEXT NOT NULL);
             CREATE TABLE task_phases (id TEXT PRIMARY KEY, project_id TEXT, title TEXT NOT NULL, sort_order INTEGER DEFAULT 0);
             CREATE TABLE task_mains (id TEXT PRIMARY KEY, phase_id TEXT, title TEXT NOT NULL, status TEXT DEFAULT 'pending', sort_order INTEGER DEFAULT 0);
             CREATE TABLE task_subs (id TEXT PRIMARY KEY, main_id TEXT, title TEXT NOT NULL, completed INTEGER DEFAULT 0, sort_order INTEGER DEFAULT 0);
             CREATE TABLE bookmarks (id TEXT PRIMARY KEY, category TEXT DEFAULT '', title TEXT NOT NULL, url TEXT NOT NULL, sort_order INTEGER DEFAULT 0);",
        )
        .unwrap();

        // 旧数据
        conn.execute(
            "INSERT INTO projects (id, title) VALUES ('p1', 'Project')",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO task_phases (id, project_id, title, sort_order) VALUES ('ph1', 'p1', 'Phase 1', 0)", []).unwrap();
        conn.execute("INSERT INTO task_mains (id, phase_id, title, status) VALUES ('m1', 'ph1', 'Main', 'pending')", []).unwrap();
        conn.execute("INSERT INTO task_subs (id, main_id, title, completed) VALUES ('s1', 'm1', 'Done sub', 1)", []).unwrap();
        conn.execute("INSERT INTO task_subs (id, main_id, title, completed) VALUES ('s2', 'm1', 'Todo sub', 0)", []).unwrap();

        // 执行迁移
        ensure_projects_schema(&conn).unwrap();

        // 验证新列存在
        let cols = |table: &str| -> Vec<String> {
            let sql = format!("PRAGMA table_info({table})");
            let mut stmt = conn.prepare(&sql).unwrap();
            let rows = stmt.query_map([], |r| r.get::<_, String>(1)).unwrap();
            rows.flatten().collect()
        };
        let sub_cols = cols("task_subs");
        assert!(sub_cols.iter().any(|c| c == "status"));
        assert!(sub_cols.iter().any(|c| c == "priority"));
        assert!(sub_cols.iter().any(|c| c == "tags"));
        assert!(cols("task_mains").iter().any(|c| c == "priority"));
        assert!(cols("task_phases").iter().any(|c| c == "target_date"));
        assert!(cols("task_phases").iter().any(|c| c == "phase_type"));

        // 验证旧数据迁移：completed=1 → status='done'
        let s1_status: String = conn
            .query_row("SELECT status FROM task_subs WHERE id='s1'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(s1_status, "done");
        let s2_status: String = conn
            .query_row("SELECT status FROM task_subs WHERE id='s2'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(s2_status, "todo");
    }
}
