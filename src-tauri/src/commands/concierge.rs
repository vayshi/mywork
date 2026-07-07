// Concierge（P1-1 对话式规划）命令与类型。
//
// - `concierge_plan`：复用共享 helper 生成结构化计划，**不写库**，仅返回供前端预览。
// - `create_project_from_plan`：把计划落库为 projects/task_phases/task_mains/task_subs，
//   行为逐字镜像 run_decompose（owner='AI'、task_mains status='pending'、task_subs completed=0、
//   sort_order=下标），并写 task_activity_log（actor='agent'）以满足 P0-3 审计，最后挂
//   state.mark_sentinel_dirty()。

use crate::commands::{new_id, now_str, Project};
use crate::db::AppState;
use serde::{Deserialize, Serialize};
use tauri::State;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ConciergePlan {
    pub title: String,
    pub description: String,
    pub phases: Vec<ConciergePhase>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ConciergePhase {
    pub title: String,
    pub tasks: Vec<ConciergeTask>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ConciergeTask {
    pub title: String,
    pub subs: Vec<ConciergeSub>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ConciergeSub {
    pub title: String,
    pub assignee: Option<String>,
    pub due: Option<String>,
}

/// 部分采纳（REQ-09，本切片仅定义类型，落库逻辑已支持）：
/// 勾选的 phase/task 下标集合。None 或空集合 = 全选；非空 = 仅选中项。
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct PlanSelection {
    pub phases: Vec<usize>,
    pub tasks: Vec<(usize, usize)>,
}

/// 自然语言生成结构化计划，**不写库**。
#[tauri::command]
pub async fn concierge_plan(nl: String) -> Result<ConciergePlan, String> {
    let value = crate::commands::plan::build_plan_from_provider(&nl, None).await?;
    serde_json::from_value(value).map_err(|e| format!("Bad plan: {}", e))
}

/// 把计划落库为真实项目/任务；支持部分采纳（selected）。
#[tauri::command]
pub async fn create_project_from_plan(
    state: State<'_, AppState>,
    plan: ConciergePlan,
    selected: Option<PlanSelection>,
) -> Result<Project, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let pid = new_id();
    let owner = "AI".to_string();
    let due_date = "".to_string();
    let progress = 0.0f64;

    db.execute(
        "INSERT INTO projects (id,title,description,owner,due_date,progress) VALUES (?1,?2,?3,?4,?5,?6)",
        rusqlite::params![pid, plan.title, plan.description, owner, due_date, progress],
    )
    .map_err(|e| e.to_string())?;

    // selected 为 None，或 phases/tasks 均为空 → 整项目落库（全选）
    let full = match &selected {
        None => true,
        Some(s) => s.phases.is_empty() && s.tasks.is_empty(),
    };

    for (pi, ph) in plan.phases.iter().enumerate() {
        let phase_selected =
            full || selected.as_ref().map(|s| s.phases.contains(&pi)).unwrap_or(false);
        if !phase_selected {
            continue;
        }
        let p_id = new_id();
        db.execute(
            "INSERT INTO task_phases (id,project_id,title,sort_order) VALUES (?1,?2,?3,?4)",
            rusqlite::params![p_id, pid, ph.title, pi as i32],
        )
        .map_err(|e| e.to_string())?;

        for (ti, t) in ph.tasks.iter().enumerate() {
            let task_selected = full
                || selected
                    .as_ref()
                    .map(|s| s.tasks.iter().any(|(spi, sti)| *spi == pi && *sti == ti))
                    .unwrap_or(false);
            if !task_selected {
                continue;
            }
            let mid = new_id();
            db.execute(
                "INSERT INTO task_mains (id,phase_id,title,status,sort_order) VALUES (?1,?2,?3,'pending',?4)",
                rusqlite::params![mid, p_id, t.title, ti as i32],
            )
            .map_err(|e| e.to_string())?;

            for (si, s) in t.subs.iter().enumerate() {
                let sid = new_id();
                let assignee = s.assignee.clone().unwrap_or_default();
                let due = s.due.clone().unwrap_or_default();
                db.execute(
                    "INSERT INTO task_subs (id,main_id,title,assignee,due_date,completed,sort_order) VALUES (?1,?2,?3,?4,?5,0,?6)",
                    rusqlite::params![sid, mid, s.title, assignee, due, si as i32],
                )
                .map_err(|e| e.to_string())?;
                // P0-3 审计：每个被代建的子任务记一笔 actor='agent'
                db.execute(
                    "INSERT INTO task_activity_log (id, task_id, field, old_value, new_value, actor, changed_at) \
                     VALUES (?1,?2,'create',NULL,'agent-created','agent',?3)",
                    rusqlite::params![new_id(), sid, now_str()],
                )
                .map_err(|e| e.to_string())?;
            }
        }
    }

    drop(db);
    // 仅写业务数据表，挂哨兵脏标记
    state.mark_sentinel_dirty();
    Ok(Project {
        id: pid,
        title: plan.title,
        description: plan.description,
        owner,
        due_date,
        progress,
    })
}
