// commands module — re-exports all Tauri command groups.
//
// The original `commands.rs` (700+ lines, 51 commands) was split by domain
// into the submodules below. This file keeps the shared types and helpers
// that every submodule depends on. `lib.rs` references commands via their
// full path (e.g. `commands::projects::get_projects`).

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub mod bookmarks;
pub mod chat;
pub mod concierge;
pub mod dashboard;
pub mod knowledge;
pub mod mcp;
pub mod memory;
pub mod plan;
pub mod projects;
pub mod reviews;
pub mod search;
pub mod skills;
pub mod system;
pub mod wiki;

// 从 memory 子模块 re-export 记忆库三类结构体，保持与 mod.rs 中其他类型一致的访问路径
#[allow(unused_imports)]
pub use memory::{Decision, Learning, StrategyDoc};

// ═══════════════════════════════════════════════════════════
// Shared types (used across command groups)
// ═══════════════════════════════════════════════════════════

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Project {
    pub id: String,
    pub title: String,
    pub description: String,
    pub owner: String,
    pub due_date: String,
    pub progress: f64,
    pub tags: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TaskPhase {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub target_date: String,
    pub phase_type: String,
    pub sort_order: i32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TaskMain {
    pub id: String,
    pub phase_id: String,
    pub title: String,
    pub status: String,
    pub priority: String,
    pub sort_order: i32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TaskSub {
    pub id: String,
    pub main_id: String,
    pub title: String,
    pub assignee: String,
    pub start_date: String,
    pub due_date: String,
    pub completed: bool,
    pub status: String,
    pub priority: String,
    pub tags: String,
    pub sort_order: i32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TaskRelation {
    pub id: String,
    pub from_id: String,
    pub to_id: String,
    pub relation_type: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct KanbanCard {
    pub id: String,
    pub project_id: String,
    pub column_type: String,
    pub title: String,
    pub tags: String,
    pub source_task_id: String,
    pub priority: String,
    pub sort_order: i32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Skill {
    pub id: String,
    pub title: String,
    pub excerpt: String,
    pub tags: String,
    pub file_path: String,
    pub category: String,
    pub sort_order: i32,
    /// U3：人格描述（DeepTutor SKILL.md `soul` 字段）。
    /// 切换该 skill 时注入 system prompt，改变 agent 行为（Phase 2 生效）。
    #[serde(default)]
    pub soul: Option<String>,
    /// U3：capability 白名单（DeepTutor SKILL.md `capabilities` 字段）。
    /// 切换该 skill 时仅暴露这些 capability 的工具子集（Phase 2 生效）。
    #[serde(default)]
    pub capabilities: Option<Vec<String>>,
    /// U3：工具名白名单（DeepTutor SKILL.md `allowed_tools` 字段）。
    /// 精确到工具名，与 capabilities 取交集（Phase 2 生效）。
    #[serde(default)]
    pub allowed_tools: Option<Vec<String>>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SkillCategory {
    pub id: String,
    pub name: String,
    pub color: String,
    pub sort_order: i32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Sop {
    pub id: String,
    pub skill_id: Option<String>,
    pub title: String,
    pub content: String,
    pub source: String,
    pub sort_order: i32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Bookmark {
    pub id: String,
    pub category: String,
    pub title: String,
    pub url: String,
    pub sort_order: i32,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: String, // JSON 数组字符串，与 task_subs.tags 同模式
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub ai_summary: String,
    #[serde(default)]
    pub favorite: i32,
    #[serde(default)]
    pub archived: i32,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Review {
    pub date: String,
    pub file_path: String,
    pub template_used: String,
}

// ═══════════════════════════════════════════════════════════
// Dashboard types (Apex Dashboard integration)
// ═══════════════════════════════════════════════════════════

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct DashboardSection {
    pub id: String,
    pub title: String,
    pub section_type: String, // memo | todo | projects | notes
    pub sort_order: i32,
    pub collapsed: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct DashboardCard {
    pub id: String,
    pub section_id: String,
    pub card_type: String, // memo | todo | projects | notes
    pub content: String,   // JSON string
    pub source_task_id: String,
    pub source_project_id: String, // projects 卡片绑定的项目 ID
    pub gcol: i32,
    pub grow: i32,
    pub sort_order: i32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PomodoroSession {
    pub id: String,
    pub activity: String,
    pub task_sub_id: String,
    pub started_at: String,
    pub duration_sec: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Countdown {
    pub id: String,
    pub title: String,
    pub target_date: String,
    pub source_project_id: String,
    pub sort_order: i32,
}

// ═══════════════════════════════════════════════════════════
// Shared helpers (used by multiple command groups)
// ═══════════════════════════════════════════════════════════

/// Generate a new v4 UUID string for primary keys.
pub(crate) fn new_id() -> String {
    Uuid::new_v4().to_string()
}

/// Current local timestamp in ISO-ish format (used for `created_at`/`updated_at`).
pub(crate) fn now_str() -> String {
    chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}
