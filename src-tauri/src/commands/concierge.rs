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
use tauri::{Manager, State};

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
pub async fn concierge_plan(
    state: State<'_, AppState>,
    nl: String,
) -> Result<ConciergePlan, String> {
    log::info!("[concierge] concierge_plan: start");
    let value = crate::commands::plan::build_plan_from_provider(&state, &nl, None)
        .await
        .map_err(|e| {
            log::error!("[concierge] concierge_plan build_plan failed: error={}", e);
            e
        })?;
    serde_json::from_value(value).map_err(|e| {
        log::error!("[concierge] concierge_plan parse plan failed: error={}", e);
        format!("Bad plan: {}", e)
    })
}

/// 把计划落库为真实项目/任务；支持部分采纳（selected）。
/// 行为逐字镜像 run_decompose（owner='AI'、task_mains status='pending'、task_subs completed=0、
/// sort_order=下标），并写 task_activity_log（actor='agent'）以满足 P0-3 审计，最后挂
/// state.mark_sentinel_dirty()。
pub fn create_project_from_plan_impl(
    state: &AppState,
    plan: ConciergePlan,
    selected: Option<PlanSelection>,
) -> Result<Project, String> {
    log::info!(
        "[concierge] create_project_from_plan: start title={}",
        plan.title
    );
    let mut db = state.db.lock().map_err(|e| {
        log::error!(
            "[concierge] create_project_from_plan db lock failed: error={}",
            e
        );
        e.to_string()
    })?;
    // 用事务包裹 projects + phases/mains/subs/activity_log 的写入，保证原子性
    let tx = db.transaction().map_err(|e| {
        log::error!(
            "[concierge] create_project_from_plan transaction begin failed: error={}",
            e
        );
        e.to_string()
    })?;
    let pid = new_id();
    let owner = "AI".to_string();
    let due_date = "".to_string();
    let progress = 0.0f64;

    tx.execute(
        "INSERT INTO projects (id,title,description,owner,due_date,progress,tags) VALUES (?1,?2,?3,?4,?5,?6,'[]')",
        rusqlite::params![pid, plan.title, plan.description, owner, due_date, progress],
    )
    .map_err(|e| {
        log::error!("[concierge] create_project_from_plan insert project failed: pid={} error={}", pid, e);
        e.to_string()
    })?;

    // selected 为 None 才视为整项目落库（全选）；
    // 显式传入（即便为空）一律按"权威选择"处理 —— 空选择 = 采纳 0 项，不再回退到全选。
    let full = selected.is_none();

    for (pi, ph) in plan.phases.iter().enumerate() {
        // 阶段入选：全选 或 显式勾选
        let phase_selected = full
            || selected
                .as_ref()
                .map(|s| s.phases.contains(&pi))
                .unwrap_or(false);
        if !phase_selected {
            continue;
        }
        let p_id = new_id();
        tx.execute(
            "INSERT INTO task_phases (id,project_id,title,sort_order) VALUES (?1,?2,?3,?4)",
            rusqlite::params![p_id, pid, ph.title, pi as i32],
        )
        .map_err(|e| {
            log::error!(
                "[concierge] create_project_from_plan insert phase failed: pid={} pi={} error={}",
                pid,
                pi,
                e
            );
            e.to_string()
        })?;

        // 任务入选：必须所属阶段已入选；全选 或 tasks 为空(整阶段采纳) 或 显式勾选
        for (ti, t) in ph.tasks.iter().enumerate() {
            let task_selected = full
                || selected
                    .as_ref()
                    .map(|s| {
                        s.tasks.is_empty()
                            || s.tasks.iter().any(|(spi, sti)| *spi == pi && *sti == ti)
                    })
                    .unwrap_or(false);
            if !task_selected {
                continue;
            }
            let mid = new_id();
            tx.execute(
                "INSERT INTO task_mains (id,phase_id,title,status,sort_order) VALUES (?1,?2,?3,'pending',?4)",
                rusqlite::params![mid, p_id, t.title, ti as i32],
            )
            .map_err(|e| {
                log::error!("[concierge] create_project_from_plan insert task_main failed: pid={} pi={} ti={} error={}", pid, pi, ti, e);
                e.to_string()
            })?;

            for (si, s) in t.subs.iter().enumerate() {
                let sid = new_id();
                let assignee = s.assignee.clone().unwrap_or_default();
                let due = s.due.clone().unwrap_or_default();
                tx.execute(
                    "INSERT INTO task_subs (id,main_id,title,assignee,due_date,completed,sort_order) VALUES (?1,?2,?3,?4,?5,0,?6)",
                    rusqlite::params![sid, mid, s.title, assignee, due, si as i32],
                )
                .map_err(|e| {
                    log::error!("[concierge] create_project_from_plan insert task_sub failed: mid={} si={} error={}", mid, si, e);
                    e.to_string()
                })?;
                // P0-3 审计：每个被代建的子任务记一笔 actor='agent'
                tx.execute(
                    "INSERT INTO task_activity_log (id, task_id, field, old_value, new_value, actor, changed_at) \
                     VALUES (?1,?2,'create',NULL,'agent-created','agent',?3)",
                    rusqlite::params![new_id(), sid, now_str()],
                )
                .map_err(|e| {
                    log::error!("[concierge] create_project_from_plan insert activity_log failed: sid={} error={}", sid, e);
                    e.to_string()
                })?;
            }
        }
    }

    tx.commit().map_err(|e| {
        log::error!(
            "[concierge] create_project_from_plan commit failed: pid={} error={}",
            pid,
            e
        );
        e.to_string()
    })?;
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
        tags: "[]".to_string(),
    })
}

/// 把计划落库为真实项目/任务；支持部分采纳（selected）。
///
/// 落库是同步多表批量写入（projects/phases/mains/subs + activity_log），
/// 用 `spawn_blocking` 放到 blocking 线程池，避免占用 tokio worker 线程并
/// 长时间持有全局 DB 互斥锁。与 knowledge.rs `rebuild_kb_index` 同一模式。
#[tauri::command]
pub async fn create_project_from_plan(
    app: tauri::AppHandle,
    plan: ConciergePlan,
    selected: Option<PlanSelection>,
) -> Result<Project, String> {
    tokio::task::spawn_blocking(move || {
        let state = app.state::<AppState>();
        create_project_from_plan_impl(state.inner(), plan, selected)
    })
    .await
    .map_err(|e| {
        log::error!(
            "[concierge] create_project_from_plan spawn_blocking join failed: error={}",
            e
        );
        format!("create_project_from_plan join failed: {e}")
    })?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{init_database, AppState};
    use rusqlite::Connection;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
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

    fn sample_plan() -> ConciergePlan {
        ConciergePlan {
            title: "网站重构".to_string(),
            description: "把旧站点迁移到新架构".to_string(),
            phases: vec![
                ConciergePhase {
                    title: "设计".to_string(),
                    tasks: vec![ConciergeTask {
                        title: "画原型".to_string(),
                        subs: vec![ConciergeSub {
                            title: "首页原型".to_string(),
                            assignee: Some("AI".to_string()),
                            due: None,
                        }],
                    }],
                },
                ConciergePhase {
                    title: "开发".to_string(),
                    tasks: vec![ConciergeTask {
                        title: "写前端".to_string(),
                        subs: vec![ConciergeSub {
                            title: "组件化".to_string(),
                            assignee: None,
                            due: None,
                        }],
                    }],
                },
            ],
        }
    }

    #[test]
    fn test_create_project_full_adoption_writes_rows_and_agent_audit() {
        let state = test_state();
        let p = sample_plan();
        let proj = create_project_from_plan_impl(&state, p, None).unwrap();

        assert_eq!(proj.title, "网站重构");
        assert_eq!(proj.owner, "AI");

        let db = state.db.lock().unwrap();
        let projects: i32 = db
            .query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0))
            .unwrap();
        assert_eq!(projects, 1);
        let phases: i32 = db
            .query_row("SELECT COUNT(*) FROM task_phases", [], |r| r.get(0))
            .unwrap();
        assert_eq!(phases, 2, "全选应落库 2 个阶段");
        let mains: i32 = db
            .query_row("SELECT COUNT(*) FROM task_mains", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mains, 2, "全选应落库 2 个主任务");
        let subs: i32 = db
            .query_row("SELECT COUNT(*) FROM task_subs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(subs, 2, "全选应落库 2 个子任务");
        let agent_logs: i32 = db
            .query_row(
                "SELECT COUNT(*) FROM task_activity_log WHERE actor='agent'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(agent_logs, 2, "每个被代建子任务应记一笔 actor='agent'");
        // P0-3：代建子任务 status 应为 pending
        let pending: i32 = db
            .query_row(
                "SELECT COUNT(*) FROM task_mains WHERE status='pending'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pending, 2);
        drop(db);

        // 哨兵默认关闭 → 代建不应触发脏标记（零后台活动）
        assert!(
            !state.sentinel_dirty.load(Ordering::SeqCst),
            "哨兵关闭时 mark_sentinel_dirty 不应置脏"
        );
    }

    #[test]
    fn test_create_project_partial_adoption_only_selected_phase() {
        let state = test_state();
        let p = sample_plan();
        // 仅采纳第 0 个阶段（设计）
        let selected = PlanSelection {
            phases: vec![0],
            tasks: vec![],
        };
        let proj = create_project_from_plan_impl(&state, p, Some(selected)).unwrap();
        assert_eq!(proj.title, "网站重构");

        let db = state.db.lock().unwrap();
        let phases: i32 = db
            .query_row("SELECT COUNT(*) FROM task_phases", [], |r| r.get(0))
            .unwrap();
        assert_eq!(phases, 1, "部分采纳应只落库选中的 1 个阶段");
        let mains: i32 = db
            .query_row("SELECT COUNT(*) FROM task_mains", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mains, 1);
        let subs: i32 = db
            .query_row("SELECT COUNT(*) FROM task_subs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(subs, 1);
        let agent_logs: i32 = db
            .query_row(
                "SELECT COUNT(*) FROM task_activity_log WHERE actor='agent'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(agent_logs, 1, "部分采纳只应记 1 笔 agent 审计");
        drop(db);
    }

    #[test]
    fn test_create_project_partial_adoption_specific_task() {
        let state = test_state();
        let p = sample_plan();
        // 采纳阶段 1，但仅勾选其中的 task (1,0) —— 该 task 的父阶段必须入选才能落库
        let selected = PlanSelection {
            phases: vec![1],
            tasks: vec![(1, 0)],
        };
        create_project_from_plan_impl(&state, p, Some(selected)).unwrap();

        let db = state.db.lock().unwrap();
        // 仅阶段 1 入选（阶段 0 未勾选）
        let phases: i32 = db
            .query_row("SELECT COUNT(*) FROM task_phases", [], |r| r.get(0))
            .unwrap();
        assert_eq!(phases, 1, "仅采纳勾选的阶段 1，阶段 0 不落库");
        // 阶段 1 内仅 task (1,0) 入选，阶段 1 的另一个 task 不入选
        let mains: i32 = db
            .query_row("SELECT COUNT(*) FROM task_mains", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mains, 1, "应只落库选中的 1 个主任务");
        let subs: i32 = db
            .query_row("SELECT COUNT(*) FROM task_subs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(subs, 1);
        let agent_logs: i32 = db
            .query_row(
                "SELECT COUNT(*) FROM task_activity_log WHERE actor='agent'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(agent_logs, 1, "仅 1 笔 agent 审计");
        drop(db);
    }

    #[test]
    fn test_create_project_empty_selection_adopts_nothing() {
        // 显式空选择必须 = 采纳 0 项，绝不能回退到全选（最不意外的语义）
        let state = test_state();
        let p = sample_plan();
        let selected = PlanSelection {
            phases: vec![],
            tasks: vec![],
        };
        create_project_from_plan_impl(&state, p, Some(selected)).unwrap();

        let db = state.db.lock().unwrap();
        let phases: i32 = db
            .query_row("SELECT COUNT(*) FROM task_phases", [], |r| r.get(0))
            .unwrap();
        assert_eq!(phases, 0, "空选择不应落库任何阶段");
        let mains: i32 = db
            .query_row("SELECT COUNT(*) FROM task_mains", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mains, 0, "空选择不应落库任何主任务");
        let agent_logs: i32 = db
            .query_row(
                "SELECT COUNT(*) FROM task_activity_log WHERE actor='agent'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(agent_logs, 0, "空选择不应产生 agent 审计");
        drop(db);
    }

    #[test]
    fn test_create_project_sentinel_enabled_triggers_dirty() {
        let state = test_state();
        state.set_sentinel_enabled(true);
        let p = sample_plan();
        create_project_from_plan_impl(&state, p, None).unwrap();
        assert!(
            state.sentinel_dirty.load(Ordering::SeqCst),
            "哨兵开启时代建应触发脏标记，驱动后台扫描"
        );
    }
}
