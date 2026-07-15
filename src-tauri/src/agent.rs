// Agent runtime - P0 哨兵（跨模块主动盯盘）。
//
// 双轨健康度（本地规则气压表） + 风险扫描（5+1 类） + Rust 端事件驱动防抖
// + LLM 放大器（为 high 严重度发现异步生成 AI 建议，不阻塞主扫描流程）。
// 所有 LLM 调用收口到 adapter 层，前端绝不持有 Key（红线）。

use crate::adapter::{first_available_provider, run_provider_capture};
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
// 双轨健康度：本地规则气压表（always-on）
//   compute_health = 钳[4,100](100 − 逾期×22 − 临期≤2d×9)
//   LLM 放大器在 amplify_findings_with_llm 中为 high 严重度发现生成 AI 建议。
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
// 风险扫描：识别 5+1 类风险（本地规则），high 严重度发现由 LLM 放大器异步增强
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

    // 异步 LLM 放大：为 high 严重度发现生成 AI 建议，不阻塞主扫描流程
    let app_clone = app.clone();
    let findings_clone = findings.clone();
    tauri::async_runtime::spawn(async move {
        amplify_findings_with_llm(&app_clone, findings_clone).await;
    });
}

/// 构建 LLM 放大 prompt（纯函数，便于单测）
fn build_amplify_prompt(finding: &RiskFinding) -> String {
    format!(
        "你是一个项目风险管理助手。以下是检测到的风险项，请用一句话给出具体的建议措施（不超过50字）。\n\n\
         风险类型: {}\n风险标题: {}\n当前详情: {}\n项目: {}\n\n\
         要求：直接输出建议，不要编号、不要解释。",
        finding.risk_type, finding.title, finding.detail, finding.project_title
    )
}

/// 过滤出 high 严重度的风险发现（纯函数，便于单测）
fn filter_high_severity(findings: Vec<RiskFinding>) -> Vec<RiskFinding> {
    findings.into_iter().filter(|f| f.severity == "high").collect()
}

/// LLM 放大器：为 high 严重度的风险发现异步生成 AI 建议。
///
/// 设计原则：
/// - 非阻塞：在 `run_scan_and_emit` 后异步执行，用户先收到规则扫描结果
/// - 容错：AI 不可用或调用失败时静默跳过，保留原始规则详情
/// - 精准：仅放大 `severity=high` 的发现，避免不必要的 AI 调用
/// - 增量更新：生成建议后更新 DB 并推送 `sentinel-findings-amplified` 事件
async fn amplify_findings_with_llm(app: &AppHandle, findings: Vec<RiskFinding>) {
    // 预检查 AI 可用性（避免无 AI 时遍历所有发现）
    if first_available_provider().is_none() {
        return;
    }

    let high_findings = filter_high_severity(findings);
    if high_findings.is_empty() {
        return;
    }

    log::info!(
        "[agent] LLM amplify start: high_severity_count={}",
        high_findings.len()
    );
    let start = std::time::Instant::now();
    let state = app.state::<AppState>();
    let mut amplified: Vec<RiskFinding> = Vec::new();

    for finding in &high_findings {
        // 每次调用获取新 provider（run_provider_capture 按值消费）
        let provider = match first_available_provider() {
            Some(p) => p,
            None => break, // AI 变为不可用，停止后续放大
        };
        let prompt = build_amplify_prompt(finding);

        match run_provider_capture(provider, &prompt, None).await {
            Ok(raw) => {
                let suggestion = raw.trim();
                if suggestion.is_empty() {
                    continue;
                }
                let amplified_detail = format!("{}\n💡 {}", finding.detail, suggestion);
                // 更新 DB
                if let Ok(db) = state.db.lock() {
                    let _ = db.execute(
                        "UPDATE risk_findings SET detail=?1 WHERE id=?2",
                        rusqlite::params![&amplified_detail, &finding.id],
                    );
                }
                let mut updated = finding.clone();
                updated.detail = amplified_detail;
                amplified.push(updated);
            }
            Err(e) => {
                log::warn!("[agent] LLM amplify failed: id={} error={}", finding.id, e);
            }
        }
    }

    log::info!(
        "[agent] LLM amplify done: duration_ms={} amplified={}/{}",
        start.elapsed().as_millis(),
        amplified.len(),
        high_findings.len()
    );

    if !amplified.is_empty() {
        let _ = app.emit("sentinel-findings-amplified", &amplified);
    }
}

/// 启动哨兵防抖 loop：等待脏标记 -> 睡眠 3s 去重 -> 扫描 -> 推送事件。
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
    let start = std::time::Instant::now();
    log::info!("[agent] dismiss_finding: start id={}", id);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[agent] dismiss_finding lock failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "UPDATE risk_findings SET dismissed = 1 WHERE id = ?1",
        rusqlite::params![id],
    )
    .map_err(|e| {
        log::error!(
            "[agent] dismiss_finding execute failed: duration_ms={} id={} error={}",
            start.elapsed().as_millis(),
            id,
            e
        );
        e.to_string()
    })?;
    log::info!(
        "[agent] dismiss_finding: done duration_ms={} id={}",
        start.elapsed().as_millis(),
        id
    );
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
    let start = std::time::Instant::now();
    log::info!("[agent] set_sentinel_enabled: start enabled={}", enabled);
    // 持久化到 settings 表（key = 'sentinel_enabled'）
    {
        let db = state.db.lock().map_err(|e| {
            log::error!(
                "[agent] set_sentinel_enabled lock failed: duration_ms={} enabled={} error={}",
                start.elapsed().as_millis(),
                enabled,
                e
            );
            e.to_string()
        })?;
        db.execute(
            "INSERT INTO settings (key, value) VALUES ('sentinel_enabled', ?1) \
             ON CONFLICT(key) DO UPDATE SET value = ?1",
            rusqlite::params![if enabled { "true" } else { "false" }],
        )
        .map_err(|e| {
            log::error!(
                "[agent] set_sentinel_enabled db failed: duration_ms={} enabled={} error={}",
                start.elapsed().as_millis(),
                enabled,
                e
            );
            e.to_string()
        })?;
    }
    let was_enabled = state.is_sentinel_enabled();
    state.set_sentinel_enabled(enabled);
    // 由关闭切到开启：立即触发一次扫描（复用防抖 loop），让哨兵条有数据。
    if enabled && !was_enabled {
        state.mark_sentinel_dirty();
    }
    log::info!(
        "[agent] set_sentinel_enabled: done duration_ms={} enabled={}",
        start.elapsed().as_millis(),
        enabled
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use tokio::sync::Notify;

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

    /// 创建测试用 AppState（哨兵默认关闭）
    fn make_state(conn: Connection) -> AppState {
        AppState {
            db: std::sync::Mutex::new(conn),
            sentinel_dirty: Arc::new(AtomicBool::new(false)),
            sentinel_notify: Arc::new(Notify::new()),
            sentinel_enabled: Arc::new(AtomicBool::new(false)),
        }
    }

    #[test]
    fn test_set_sentinel_enabled_persists_to_settings() {
        let conn = setup();
        // 模拟 set_sentinel_enabled 命令的 DB 持久化逻辑
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('sentinel_enabled', ?1) \
             ON CONFLICT(key) DO UPDATE SET value = ?1",
            rusqlite::params!["true"],
        )
        .unwrap();
        let state = make_state(conn);
        state.set_sentinel_enabled(true);

        assert!(state.is_sentinel_enabled(), "内存开关应为 true");
        let db = state.db.lock().unwrap();
        let val: String = db
            .query_row(
                "SELECT value FROM settings WHERE key='sentinel_enabled'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(val, "true", "settings 表应持久化 true");
    }

    #[test]
    fn test_mark_sentinel_dirty_skips_when_disabled() {
        let conn = setup();
        let state = make_state(conn);
        // 哨兵关闭时调用 mark_sentinel_dirty
        assert!(!state.is_sentinel_enabled(), "默认应关闭");
        state.mark_sentinel_dirty();
        assert!(
            !state.sentinel_dirty.load(Ordering::SeqCst),
            "关闭时 dirty 应保持 false"
        );
    }

    #[test]
    fn test_mark_sentinel_dirty_sets_when_enabled() {
        let conn = setup();
        let state = make_state(conn);
        state.set_sentinel_enabled(true);
        state.mark_sentinel_dirty();
        assert!(
            state.sentinel_dirty.load(Ordering::SeqCst),
            "开启时 dirty 应被置为 true"
        );
    }

    fn make_finding(severity: &str, risk_type: &str) -> RiskFinding {
        RiskFinding {
            id: format!("fid-{}", risk_type),
            project_id: "p1".to_string(),
            project_title: "测试项目".to_string(),
            risk_type: risk_type.to_string(),
            severity: severity.to_string(),
            title: format!("风险-{}", risk_type),
            detail: "详情内容".to_string(),
            task_id: "ts1".to_string(),
            created_at: "2026-07-15T00:00:00".to_string(),
        }
    }

    #[test]
    fn test_build_amplify_prompt_contains_risk_info() {
        let finding = make_finding("high", "overdue");
        let prompt = build_amplify_prompt(&finding);
        assert!(prompt.contains("overdue"), "prompt 应含 risk_type");
        assert!(prompt.contains("风险-overdue"), "prompt 应含 title");
        assert!(prompt.contains("详情内容"), "prompt 应含 detail");
        assert!(prompt.contains("测试项目"), "prompt 应含 project_title");
    }

    #[test]
    fn test_build_amplify_prompt_format_constraint() {
        let finding = make_finding("high", "overdue");
        let prompt = build_amplify_prompt(&finding);
        assert!(prompt.contains("直接输出建议"), "prompt 应含直接输出约束");
        assert!(prompt.contains("不超过50字"), "prompt 应含字数约束");
    }

    #[test]
    fn test_filter_high_severity_logic() {
        let findings = vec![
            make_finding("high", "overdue"),
            make_finding("medium", "near_due"),
            make_finding("low", "stagnant"),
            make_finding("high", "conflict"),
        ];
        let high_only = filter_high_severity(findings);
        assert_eq!(high_only.len(), 2, "应仅保留 high 严重度");
        assert!(
            high_only.iter().all(|f| f.severity == "high"),
            "所有结果应为 high"
        );
    }

    #[test]
    fn test_filter_high_severity_empty() {
        let findings = vec![
            make_finding("medium", "near_due"),
            make_finding("low", "stagnant"),
        ];
        let high_only = filter_high_severity(findings);
        assert!(high_only.is_empty(), "无 high 时应返回空");
    }

    /// LLM 放大器端到端验证（需真实 AI CLI + Tauri AppHandle）。
    /// 标记 #[ignore] 避免 CI 失败；本地手动运行：cargo test --lib -- --ignored
    ///
    /// 预期行为：
    /// 1. 全 medium/low severity → filter_high_severity 返回空 → amplify 不调用 AI
    /// 2. 含 high severity → 构建 prompt → 调用 AI → 更新 detail 含 💡 标记
    ///
    /// 当前验证：前置条件纯逻辑（完整异步链路需 AppHandle，无法在单测中构造）
    #[test]
    #[ignore]
    fn test_amplify_findings_with_llm_e2e() {
        // 前置条件 1：无 high 时 filter 结果为空 → amplify 应跳过
        let no_high = vec![
            make_finding("medium", "near_due"),
            make_finding("low", "stagnant"),
        ];
        assert!(filter_high_severity(no_high).is_empty());

        // 前置条件 2：有 high 时 prompt 构建正确
        let high_finding = make_finding("high", "overdue");
        let prompt = build_amplify_prompt(&high_finding);
        assert!(prompt.contains("overdue"), "prompt 应含风险类型");
        assert!(prompt.contains("直接输出建议"), "prompt 应含输出约束");

        // 完整端到端验证步骤（需手动执行）：
        // 1. 启动 Tauri 应用（AppHandle 可用）
        // 2. 确保有 overdue 任务（触发 high severity finding）
        // 3. 开启哨兵，等待扫描完成
        // 4. 检查 risk_findings 表中 high 记录的 detail 是否含 💡 标记
        // 5. 检查前端是否收到 sentinel-findings-amplified 事件
    }
}
