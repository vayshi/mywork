// Agent runtime — P0 哨兵（跨模块主动盯盘）。
//
// 双轨健康度（本地规则气压表，零 LLM） + 风险扫描（5+1 类） + Rust 端事件驱动防抖。
// LLM 放大器在 P1 Concierge 阶段接入；本模块不依赖任何 API Key / 外部模型。
// 所有 LLM 调用（未来）均收口到 adapter 层，前端绝不持有 Key（红线）。

use crate::db::AppState;
use rusqlite::Connection;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Debug, Serialize, Clone)]
pub struct HealthScore {
    pub project_id: String,
    pub score: i64,
    /// healthy | watch | warning | critical
    pub level: String,
}

#[derive(Debug, Serialize, Clone)]
pub struct RiskFinding {
    pub id: String,
    pub project_id: String,
    pub project_title: String,
    /// overdue | near_due | conflict | stagnant | overload | priority
    pub risk_type: String,
    /// high | medium | low
    pub severity: String,
    pub title: String,
    pub detail: String,
    pub task_id: String,
    pub created_at: String,
}

// ═══════════════════════════════════════════════════════════
// 双轨健康度：本地规则气压表（always-on，零 LLM）
//   compute_health = 钳[4,100](100 − 逾期×22 − 临期≤2d×9 − AI高/中/低 14/7/3)
//   P0 阶段无 AI 放大器，AI 项恒为 0。
// ═══════════════════════════════════════════════════════════

pub fn compute_health(conn: &Connection, project_id: &str) -> HealthScore {
    let (overdue, near): (i64, i64) = conn
        .query_row(
            "SELECT \
                COALESCE(SUM(CASE WHEN date(substr(ts.due_date,1,10)) < date('now','localtime') THEN 1 ELSE 0 END),0), \
                COALESCE(SUM(CASE WHEN date(substr(ts.due_date,1,10)) >= date('now','localtime') \
                                  AND date(substr(ts.due_date,1,10)) <= date('now','localtime','+2 days') THEN 1 ELSE 0 END),0) \
             FROM task_subs ts \
             JOIN task_mains tm ON ts.main_id = tm.id \
             JOIN task_phases tp ON tm.phase_id = tp.id \
             WHERE tp.project_id = ?1 \
               AND ts.status NOT IN ('done','cancelled') \
               AND ts.due_date IS NOT NULL AND ts.due_date != ''",
            rusqlite::params![project_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((0, 0));

    let raw = 100 - overdue * 22 - near * 9;
    let score = raw.clamp(4, 100);
    let level = if score >= 80 {
        "healthy"
    } else if score >= 50 {
        "watch"
    } else if score >= 25 {
        "warning"
    } else {
        "critical"
    }
    .to_string();

    HealthScore {
        project_id: project_id.to_string(),
        score,
        level,
    }
}

pub fn compute_all_health(conn: &Connection) -> Vec<HealthScore> {
    let ids: Vec<String> = match conn.prepare("SELECT id FROM projects ORDER BY created_at DESC") {
        Ok(mut stmt) => stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map(|rows| rows.filter_map(|r| r.ok()).collect())
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    ids.iter().map(|id| compute_health(conn, id)).collect()
}

// ═══════════════════════════════════════════════════════════
// 风险扫描：识别 5+1 类风险（本地规则，AI 放大器后续叠加）
// ═══════════════════════════════════════════════════════════

pub fn scan_project_risks(conn: &Connection) -> Vec<RiskFinding> {
    let mut findings: Vec<RiskFinding> = Vec::new();

    // 1) 取所有未完成子任务及其项目上下文
    let mut sub_stmt = match conn.prepare(
        "SELECT ts.id, ts.title, ts.due_date, ts.status, ts.priority, p.id, p.title \
         FROM task_subs ts \
         JOIN task_mains tm ON ts.main_id = tm.id \
         JOIN task_phases tp ON tm.phase_id = tp.id \
         JOIN projects p ON tp.project_id = p.id \
         WHERE ts.status NOT IN ('done','cancelled')",
    ) {
        Ok(s) => s,
        Err(e) => {
            log::error!(
                "[agent] scan_project_risks failed: error=prepare subs: {}",
                e
            );
            return findings;
        }
    };
    let subs: Vec<(String, String, String, String, String, String, String)> = match sub_stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?, // id
                r.get::<_, String>(1)?, // title
                r.get::<_, String>(2)?, // due_date
                r.get::<_, String>(3)?, // status
                r.get::<_, String>(4)?, // priority
                r.get::<_, String>(5)?, // project_id
                r.get::<_, String>(6)?, // project_title
            ))
        }) {
        Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
        Err(e) => {
            log::error!("[agent] scan_project_risks failed: error=query subs: {}", e);
            return findings;
        }
    };

    // 状态 / 优先级映射，供 conflict 判定
    let mut sub_status: HashMap<String, String> = HashMap::new();
    let mut sub_priority: HashMap<String, String> = HashMap::new();
    for s in &subs {
        sub_status.insert(s.0.clone(), s.3.clone());
        sub_priority.insert(s.0.clone(), s.4.clone());
    }

    // 2) 依赖关系（用于 conflict）—— 预构建 to_id → Vec<from_id> 索引，将 O(N×R) 降为 O(N+E)
    let relations: Vec<(String, String, String)> = conn
        .prepare("SELECT from_id, to_id, relation_type FROM task_relations")
        .map(|mut stmt| {
            stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map(|rows| rows.filter_map(|r| r.ok()).collect())
            .unwrap_or_default()
        })
        .unwrap_or_default();
    // 仅保留 blocked_by 关系，按 to_id 分组，避免逐任务全量扫描 relations
    let mut blocked_by_map: HashMap<String, Vec<String>> = HashMap::new();
    for (from_id, to_id, rel_type) in &relations {
        if rel_type == "blocked_by" {
            blocked_by_map
                .entry(to_id.clone())
                .or_default()
                .push(from_id.clone());
        }
    }

    // 3) 批量预查 stagnant 任务（in_progress 且 7 天内无活动），避免逐任务 N+1 查询
    let stagnant_ids: HashSet<String> = conn
        .prepare(
            "SELECT ts.id FROM task_subs ts \
             LEFT JOIN (SELECT task_id, MAX(changed_at) AS last FROM task_activity_log GROUP BY task_id) tal \
                ON tal.task_id = ts.id \
             WHERE ts.status='in_progress' \
               AND (tal.last IS NULL OR tal.last < datetime('now','localtime','-7 days'))",
        )
        .map(|mut stmt| {
            stmt.query_map([], |r| r.get::<_, String>(0))
                .map(|rows| rows.filter_map(|r| r.ok()).collect())
                .unwrap_or_default()
        })
        .unwrap_or_default();

    // 4) 逐任务判定
    for s in &subs {
        let (id, title, due_date, status, priority, project_id, project_title) = s;
        let due_empty = due_date.is_empty();

        // overdue / near_due
        if !due_empty {
            let ord: i64 = conn
                .query_row(
                    "SELECT CASE \
                        WHEN date(substr(?1,1,10)) < date('now','localtime') THEN -1 \
                        WHEN date(substr(?1,1,10)) <= date('now','localtime','+2 days') THEN 0 \
                        ELSE 1 END",
                    rusqlite::params![due_date],
                    |r| r.get(0),
                )
                .unwrap_or(1);
            match ord {
                -1 => findings.push(make_finding(
                    project_id,
                    project_title,
                    "overdue",
                    "high",
                    &format!("「{}」已逾期", title),
                    "截止日期早于今天，建议优先处理或重新排期",
                    id,
                )),
                0 => findings.push(make_finding(
                    project_id,
                    project_title,
                    "near_due",
                    "medium",
                    &format!("「{}」临近截止", title),
                    "2 天内到期，请确认进度",
                    id,
                )),
                _ => {}
            }
        }

        // priority：urgent 但未设截止日期（未排期的高优）
        if priority == "urgent" && due_empty {
            findings.push(make_finding(
                project_id,
                project_title,
                "priority",
                "medium",
                &format!("「{}」为高优先级但未设截止日期", title),
                "紧急任务缺少排期，建议补一个截止日期",
                id,
            ));
        }

        // conflict：被某未完成任务 blocked_by（O(1) 查表，不再遍历全部 relations）
        if let Some(blockers) = blocked_by_map.get(id) {
            for from_id in blockers {
                if let Some(blk_status) = sub_status.get(from_id) {
                    if blk_status != "done" && blk_status != "cancelled" {
                        findings.push(make_finding(
                            project_id,
                            project_title,
                            "conflict",
                            "medium",
                            &format!("「{}」受阻于前置任务", title),
                            "存在未完成的依赖（blocked_by），请先推动前置任务",
                            id,
                        ));
                        break;
                    }
                }
            }
        }

        // stagnant：in_progress 但 7 天内无活动（HashSet O(1) 查找，使用预批量查询结果）
        if status == "in_progress" && stagnant_ids.contains(id) {
            findings.push(make_finding(
                project_id,
                project_title,
                "stagnant",
                "low",
                &format!("「{}」进展停滞", title),
                "进行中但 7 天内无变更记录，可能卡住",
                id,
            ));
        }
    }

    // 4) overload：项目级（in_progress > 5 或 urgent 未完成 > 3）
    let overloads: Vec<(String, String, i64, i64)> = conn
        .prepare(
            "SELECT p.id, p.title, \
                COALESCE(SUM(CASE WHEN ts.status='in_progress' THEN 1 ELSE 0 END),0) AS inp, \
                COALESCE(SUM(CASE WHEN ts.priority='urgent' AND ts.status NOT IN ('done','cancelled') THEN 1 ELSE 0 END),0) AS urg \
             FROM task_subs ts \
             JOIN task_mains tm ON ts.main_id = tm.id \
             JOIN task_phases tp ON tm.phase_id = tp.id \
             JOIN projects p ON tp.project_id = p.id \
             GROUP BY p.id HAVING inp > 5 OR urg > 3",
        )
        .map(|mut stmt| {
            stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
            })
            .map(|rows| rows.filter_map(|r| r.ok()).collect())
            .unwrap_or_default()
        })
        .unwrap_or_default();
    for (pid, ptitle, inp, urg) in &overloads {
        let detail = format!(
            "进行中任务 {} 个、紧急未完成 {} 个，可能超出并行承载",
            inp, urg
        );
        findings.push(make_finding(
            pid,
            ptitle,
            "overload",
            "medium",
            &format!("「{}」负载偏高", ptitle),
            &detail,
            "",
        ));
    }

    findings
}

#[allow(clippy::too_many_arguments)]
fn make_finding(
    project_id: &str,
    project_title: &str,
    risk_type: &str,
    severity: &str,
    title: &str,
    detail: &str,
    task_id: &str,
) -> RiskFinding {
    RiskFinding {
        id: crate::commands::new_id(),
        project_id: project_id.to_string(),
        project_title: project_title.to_string(),
        risk_type: risk_type.to_string(),
        severity: severity.to_string(),
        title: title.to_string(),
        detail: detail.to_string(),
        task_id: task_id.to_string(),
        created_at: chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string(),
    }
}

/// 持久化扫描结果：保留已 dismiss 的记录，清掉旧的活跃记录后写入本次结果。
pub fn persist_findings(conn: &Connection, findings: &[RiskFinding]) {
    let dismissed: Vec<(String, String, String)> = conn
        .prepare("SELECT project_id, risk_type, task_id FROM risk_findings WHERE dismissed = 1")
        .map(|mut stmt| {
            stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map(|rows| rows.filter_map(|r| r.ok()).collect())
            .unwrap_or_default()
        })
        .unwrap_or_default();

    let kept: Vec<&RiskFinding> = findings
        .iter()
        .filter(|f| {
            !dismissed
                .iter()
                .any(|(p, t, tid)| p == &f.project_id && t == &f.risk_type && tid == &f.task_id)
        })
        .collect();

    // 用事务包裹 DELETE + INSERT，保证原子性：中途失败时 Transaction drop 自动回滚
    let tx = match conn.unchecked_transaction() {
        Ok(tx) => tx,
        Err(e) => {
            log::error!(
                "[agent] persist_findings failed: error=begin transaction: {}",
                e
            );
            return;
        }
    };
    if let Err(e) = tx.execute("DELETE FROM risk_findings WHERE dismissed = 0", []) {
        log::error!(
            "[agent] persist_findings failed: error=delete risk findings: {}",
            e
        );
        return; // tx drop 会自动回滚
    }
    for f in &kept {
        if let Err(e) = tx.execute(
            "INSERT INTO risk_findings (id, project_id, project_title, risk_type, severity, title, detail, task_id, created_at, dismissed) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0)",
            rusqlite::params![
                f.id, f.project_id, f.project_title, f.risk_type, f.severity,
                f.title, f.detail, f.task_id, f.created_at
            ],
        ) {
            log::error!("[agent] persist_findings failed: error=persist risk finding: {}", e);
            return; // tx drop 会自动回滚
        }
    }
    if let Err(e) = tx.commit() {
        log::error!(
            "[agent] persist_findings failed: error=commit transaction: {}",
            e
        );
    }
}

/// 立即扫描 + 持久化 + 推送事件。供防抖 loop 与手动刷新复用。
/// 哨兵关闭时直接返回——不扫描、不推送，确保零后台活动。
pub fn run_scan_and_emit(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !state.is_sentinel_enabled() {
        return;
    }
    log::debug!("[agent] sentinel scan start");
    let start = std::time::Instant::now();
    let findings = {
        let conn = match state.db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::error!("[agent] sentinel db lock failed: error={}", e);
                return;
            }
        };
        let f = scan_project_risks(&conn);
        persist_findings(&conn, &f);
        f
    };
    log::info!(
        "[agent] sentinel scan done: duration_ms={} findings={}",
        start.elapsed().as_millis(),
        findings.len()
    );
    let _ = app.emit("sentinel-findings", &findings);
}

/// 启动哨兵防抖 loop：等待脏标记 → 睡眠 3s 去重 → 扫描 → 推送事件。
pub fn start_sentinel_watcher(app: AppHandle) {
    let state = app.state::<AppState>();
    let dirty = state.sentinel_dirty.clone();
    let notify = state.sentinel_notify.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            notify.notified().await;
            tokio::time::sleep(Duration::from_secs(3)).await;
            // 3s 静默期内若有新写入，dirty 仍为 true，则继续扫描；否则跳过
            if dirty.swap(false, Ordering::SeqCst) {
                run_scan_and_emit(&app);
            }
        }
    });
}

// ═══════════════════════════════════════════════════════════
// Tauri 命令（前端通过 IPC 调用，不直接接触 LLM）
// ═══════════════════════════════════════════════════════════

#[tauri::command]
pub fn get_health_scores(state: State<AppState>) -> Result<Vec<HealthScore>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[agent] get_health_scores lock failed: error={}", e);
        e.to_string()
    })?;
    Ok(compute_all_health(&db))
}

#[tauri::command]
pub fn get_risk_findings(state: State<AppState>) -> Result<Vec<RiskFinding>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[agent] get_risk_findings lock failed: error={}", e);
        e.to_string()
    })?;
    let mut stmt = db
        .prepare(
            "SELECT id, project_id, project_title, risk_type, severity, title, detail, task_id, created_at \
             FROM risk_findings WHERE dismissed = 0 \
             ORDER BY CASE severity WHEN 'high' THEN 0 WHEN 'medium' THEN 1 ELSE 2 END, created_at DESC",
        )
        .map_err(|e| {
            log::error!("[agent] get_risk_findings prepare failed: error={}", e);
            e.to_string()
        })?;
    let rows = stmt
        .query_map([], |r| {
            Ok(RiskFinding {
                id: r.get(0)?,
                project_id: r.get(1)?,
                project_title: r.get(2)?,
                risk_type: r.get(3)?,
                severity: r.get(4)?,
                title: r.get(5)?,
                detail: r.get(6)?,
                task_id: r.get(7)?,
                created_at: r.get(8)?,
            })
        })
        .map_err(|e| {
            log::error!("[agent] get_risk_findings query_map failed: error={}", e);
            e.to_string()
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

#[tauri::command]
pub fn dismiss_finding(state: State<AppState>, id: String) -> Result<(), String> {
    log::info!("[agent] dismiss_finding: id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!("[agent] dismiss_finding lock failed: id={} error={}", id, e);
        e.to_string()
    })?;
    db.execute(
        "UPDATE risk_findings SET dismissed = 1 WHERE id = ?1",
        rusqlite::params![id],
    )
    .map_err(|e| {
        log::error!(
            "[agent] dismiss_finding execute failed: id={} error={}",
            id,
            e
        );
        e.to_string()
    })?;
    Ok(())
}

#[tauri::command]
pub fn rescan_sentinel(app: AppHandle) -> Result<(), String> {
    run_scan_and_emit(&app);
    Ok(())
}

// ── 哨兵总开关（用户手动控制，避免盲目扫描）──
#[tauri::command]
pub fn get_sentinel_enabled(state: State<AppState>) -> Result<bool, String> {
    Ok(state.is_sentinel_enabled())
}

#[tauri::command]
pub fn set_sentinel_enabled(state: State<AppState>, enabled: bool) -> Result<(), String> {
    // 持久化到 settings 表（key = 'sentinel_enabled'）
    {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.execute(
            "INSERT INTO settings (key, value) VALUES ('sentinel_enabled', ?1) \
             ON CONFLICT(key) DO UPDATE SET value = ?1",
            rusqlite::params![if enabled { "true" } else { "false" }],
        )
        .map_err(|e| e.to_string())?;
    }
    let was_enabled = state.is_sentinel_enabled();
    state.set_sentinel_enabled(enabled);
    // 由关闭切到开启：立即触发一次扫描（复用防抖 loop），让哨兵条有数据。
    if enabled && !was_enabled {
        state.mark_sentinel_dirty();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn setup() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        db::init_database(&c).unwrap();
        c
    }

    fn seed_project(conn: &Connection, id: &str) {
        conn.execute(
            "INSERT INTO projects (id, title) VALUES (?1, ?2)",
            rusqlite::params![id, id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO task_phases (id, project_id, title) VALUES (?1, ?2, ?3)",
            rusqlite::params![format!("{id}-ph"), id, "ph"],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO task_mains (id, phase_id, title) VALUES (?1, ?2, ?3)",
            rusqlite::params![format!("{id}-m"), format!("{id}-ph"), "m"],
        )
        .unwrap();
    }

    #[test]
    fn test_compute_health_clean() {
        let c = setup();
        seed_project(&c, "p1");
        let h = compute_health(&c, "p1");
        assert_eq!(h.score, 100);
        assert_eq!(h.level, "healthy");
    }

    #[test]
    fn test_compute_health_overdue() {
        let c = setup();
        seed_project(&c, "p1");
        c.execute(
            "INSERT INTO task_subs (id, main_id, title, due_date, status, priority) VALUES ('s1', 'p1-m', 'old', '2000-01-01', 'todo', 'normal')",
            [],
        )
        .unwrap();
        let h = compute_health(&c, "p1");
        // 100 - 1*22 = 78 → watch
        assert_eq!(h.score, 78);
        assert_eq!(h.level, "watch");
    }

    #[test]
    fn test_scan_overdue_finding() {
        let c = setup();
        seed_project(&c, "p1");
        c.execute(
            "INSERT INTO task_subs (id, main_id, title, due_date, status, priority) VALUES ('s1', 'p1-m', 'old', '2000-01-01', 'todo', 'normal')",
            [],
        )
        .unwrap();
        let findings = scan_project_risks(&c);
        assert!(findings
            .iter()
            .any(|f| f.risk_type == "overdue" && f.severity == "high"));
    }

    #[test]
    fn test_scan_urgent_no_due_is_priority() {
        let c = setup();
        seed_project(&c, "p1");
        c.execute(
            "INSERT INTO task_subs (id, main_id, title, due_date, status, priority) VALUES ('s1', 'p1-m', 'urg', '', 'todo', 'urgent')",
            [],
        )
        .unwrap();
        let findings = scan_project_risks(&c);
        assert!(findings.iter().any(|f| f.risk_type == "priority"));
    }

    /// 验证 persist_findings 先 DELETE 后 INSERT 的事务行为：
    /// 再次调用应清空旧的活跃记录后写入新数据，而非追加
    #[test]
    fn test_persist_findings_replaces_existing() {
        let conn = setup();
        seed_project(&conn, "p1");
        conn.execute(
            "INSERT INTO task_subs (id, main_id, title, due_date, status, priority) \
             VALUES ('ts1', 'p1-m', 'Sub 1', '2000-01-01', 'todo', 'normal')",
            [],
        )
        .unwrap();

        let findings = vec![RiskFinding {
            id: "f1".to_string(),
            project_id: "p1".to_string(),
            project_title: "p1".to_string(),
            risk_type: "stagnant".to_string(),
            severity: "medium".to_string(),
            title: "任务停滞".to_string(),
            detail: "7天无活动".to_string(),
            task_id: "ts1".to_string(),
            created_at: "2026-07-12T00:00:00".to_string(),
        }];
        persist_findings(&conn, &findings);

        let count: i32 = conn
            .query_row("SELECT COUNT(*) FROM risk_findings", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);

        // 再次调用，验证 DELETE 旧活跃数据后 INSERT 新数据
        let findings2 = vec![RiskFinding {
            id: "f2".to_string(),
            project_id: "p1".to_string(),
            project_title: "p1".to_string(),
            risk_type: "conflict".to_string(),
            severity: "high".to_string(),
            title: "任务冲突".to_string(),
            detail: "依赖循环".to_string(),
            task_id: "ts1".to_string(),
            created_at: "2026-07-12T00:00:00".to_string(),
        }];
        persist_findings(&conn, &findings2);

        let count: i32 = conn
            .query_row("SELECT COUNT(*) FROM risk_findings", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1, "persist_findings 应先 DELETE 旧活跃数据");
    }
}
