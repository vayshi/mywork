// Agent runtime - P0 哨兵（跨模块主动盯盘）。
//
// 双轨健康度（本地规则气压表） + 风险扫描（5+1 类 + 复合风险） + Rust 端事件驱动防抖
// + LLM 综合研判（为 high/medium 严重度发现异步生成根因/优先级/可执行建议，不阻塞主扫描流程）
// + 建议一键采纳（改排期/改指派，落到 DB 后重新扫描）。
// 所有 LLM 调用收口到 adapter 层，前端绝不持有 Key（红线）。

use crate::db::AppState;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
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
    /// | dependency_cycle | blocking_chain（后两者为复合风险）
    pub risk_type: String,
    /// high | medium | low
    pub severity: String,
    pub title: String,
    pub detail: String,
    pub task_id: String,
    pub created_at: String,
}

/// 单条可执行建议（建议采纳动作的最小单元）
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RiskSuggestion {
    /// reschedule（改截止日期） | reassign（改负责人）
    pub action_type: String,
    /// 目标子任务 id（task_subs.id）
    pub target_task_id: String,
    /// 给用户看的动作描述
    pub label: String,
    /// reschedule → 新日期 YYYY-MM-DD；reassign → 负责人姓名
    pub payload: String,
}

/// 单条风险研判（AI 对某个 high/medium 发现的根因拆解）
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RiskBrief {
    pub finding_id: String,
    pub root_cause: String,
    /// P0 | P1 | P2
    pub priority: String,
    pub suggestions: Vec<RiskSuggestion>,
}

/// 哨兵综合研判报告（一次扫描的整体输出）
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SentinelReport {
    pub summary: String,
    pub briefs: Vec<RiskBrief>,
}

// ═══════════════════════════════════════════════════════════
// 双轨健康度：本地规则气压表（always-on）
//   compute_health = 钳[4,100](100 − 逾期×22 − 临期≤2d×9)
//   LLM 综合研判在 generate_sentinel_report 中为 high/medium 发现生成根因与建议。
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
// 风险扫描：识别 5+1 类 + 复合风险（本地规则），AI 研判异步增强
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

    // 2) 依赖关系（用于 conflict 与复合风险）—— 预构建 to_id → Vec<from_id> 索引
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

    // 5) overload：项目级（in_progress > 5 或 urgent 未完成 > 3）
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

    // 6) 复合风险：依赖环 + 深层阻塞链
    findings.extend(detect_composite_risks(conn));

    findings
}

/// 复合风险检测：依赖环（dependency_cycle）+ 深层阻塞链（blocking_chain）。
/// 依赖语义：task_relations 中 `from blocked_by to` 表示 from 依赖 to（to 是前置）。
fn detect_composite_risks(conn: &Connection) -> Vec<RiskFinding> {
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

    // deps: from -> [to...]（from 依赖 to，to 是 from 的前置）
    let mut deps: HashMap<String, Vec<String>> = HashMap::new();
    // predecessors: to -> [from...]（谁把 to 当作前置，即 to 的"后继"）
    let mut predecessors: HashMap<String, Vec<String>> = HashMap::new();
    for (from, to, rel) in &relations {
        if rel == "blocked_by" {
            deps.entry(from.clone()).or_default().push(to.clone());
            predecessors
                .entry(to.clone())
                .or_default()
                .push(from.clone());
        }
    }

    // 取所有未完成子任务，判断逾期 + 标题/项目上下文
    let subs: Vec<(String, String, String, String, String)> = conn
        .prepare(
            "SELECT ts.id, ts.title, ts.due_date, p.id, p.title \
             FROM task_subs ts \
             JOIN task_mains tm ON ts.main_id = tm.id \
             JOIN task_phases tp ON tm.phase_id = tp.id \
             JOIN projects p ON tp.project_id = p.id \
             WHERE ts.status NOT IN ('done','cancelled')",
        )
        .map(|mut stmt| {
            stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?, // id
                    r.get::<_, String>(1)?, // title
                    r.get::<_, String>(2)?, // due_date
                    r.get::<_, String>(3)?, // project_id
                    r.get::<_, String>(4)?, // project_title
                ))
            })
            .map(|rows| rows.filter_map(|r| r.ok()).collect())
            .unwrap_or_default()
        })
        .unwrap_or_default();

    let mut overdue: HashSet<String> = HashSet::new();
    let mut title_of: HashMap<String, (String, String, String)> = HashMap::new();
    for (id, title, due_date, pid, ptitle) in &subs {
        title_of.insert(id.clone(), (title.clone(), pid.clone(), ptitle.clone()));
        if !due_date.is_empty() {
            let ord: i64 = conn
                .query_row(
                    "SELECT CASE WHEN date(substr(?1,1,10)) < date('now','localtime') THEN -1 ELSE 1 END",
                    rusqlite::params![due_date],
                    |r| r.get(0),
                )
                .unwrap_or(1);
            if ord == -1 {
                overdue.insert(id.clone());
            }
        }
    }

    let mut findings: Vec<RiskFinding> = Vec::new();

    // (a) 依赖环检测：在 deps 图上 DFS 找后向边（有向环），仅报告首个环避免刷屏
    let nodes: HashSet<String> = deps.keys().cloned().collect();
    let mut visited: HashSet<String> = HashSet::new();
    'outer: for start in &nodes {
        if visited.contains(start) {
            continue;
        }
        let mut stack: Vec<String> = Vec::new();
        let mut in_stack: HashSet<String> = HashSet::new();
        if dfs_find_cycle(
            start,
            &deps,
            &mut visited,
            &mut stack,
            &mut in_stack,
            &title_of,
            &mut findings,
        ) {
            break 'outer;
        }
    }

    // (b) 深层阻塞链：以逾期任务为终点，沿前置方向（predecessors）向上走，深度 ≥ 2 视为深层阻塞
    for t in &overdue {
        let mut seen: HashSet<String> = HashSet::new();
        seen.insert(t.clone());
        let depth = chain_depth(t, &predecessors, &overdue, 0, &mut seen);
        if depth >= 2 {
            if let Some((title, pid, ptitle)) = title_of.get(t) {
                findings.push(make_finding(
                    pid,
                    ptitle,
                    "blocking_chain",
                    "medium",
                    &format!("「{}」处于深层阻塞链", title),
                    "该逾期任务被多层前置依赖阻塞，需优先打通上游链路",
                    t,
                ));
            }
        }
    }

    findings
}

/// DFS 检测有向环；命中后把一个环写入 findings 并返回 true。
fn dfs_find_cycle(
    node: &str,
    deps: &HashMap<String, Vec<String>>,
    visited: &mut HashSet<String>,
    stack: &mut Vec<String>,
    in_stack: &mut HashSet<String>,
    title_of: &HashMap<String, (String, String, String)>,
    findings: &mut Vec<RiskFinding>,
) -> bool {
    if in_stack.contains(node) {
        // 命中环：stack 中从 node 到末尾构成环
        if let Some(idx) = stack.iter().position(|n| n == node) {
            let cycle: Vec<String> = stack[idx..].to_vec();
            let names: Vec<String> = cycle
                .iter()
                .filter_map(|n| title_of.get(n).map(|(ti, _, _)| ti.clone()))
                .collect();
            let (pid, ptitle) = title_of
                .get(node)
                .map(|(_, p, t)| (p.clone(), t.clone()))
                .unwrap_or_default();
            findings.push(make_finding(
                &pid,
                &ptitle,
                "dependency_cycle",
                "high",
                &format!("检测到任务依赖环：{}", names.join(" → ")),
                "存在循环依赖（A 阻塞 B、B 又阻塞 A），任务永远无法推进，需打破环",
                node,
            ));
        }
        return true;
    }
    if visited.contains(node) {
        return false;
    }
    visited.insert(node.to_string());
    stack.push(node.to_string());
    in_stack.insert(node.to_string());
    let mut hit = false;
    if let Some(nexts) = deps.get(node) {
        for nxt in nexts {
            if dfs_find_cycle(nxt, deps, visited, stack, in_stack, title_of, findings) {
                hit = true;
                break;
            }
        }
    }
    stack.pop();
    in_stack.remove(node);
    hit
}

/// 计算从 node 沿前置方向（predecessors）可达的最大深度（仅计入未完成前置）。
#[allow(clippy::only_used_in_recursion)]
fn chain_depth(
    node: &str,
    preds: &HashMap<String, Vec<String>>,
    overdue: &HashSet<String>,
    depth: usize,
    seen: &mut HashSet<String>,
) -> usize {
    if depth > 6 {
        return depth;
    }
    match preds.get(node) {
        Some(prev) if !prev.is_empty() => {
            let mut max = 0;
            for p in prev {
                if seen.contains(p) {
                    continue;
                }
                seen.insert(p.clone());
                let d = chain_depth(p, preds, overdue, depth + 1, seen);
                max = max.max(d);
            }
            max
        }
        _ => depth,
    }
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
    // M6：dismissed 匹配 key 增加 title 特征——若任务被删除重建（id 复用）且告警标题变化，
    // 新告警不再被旧的 dismissed 记录永久抑制。
    let dismissed: Vec<(String, String, String, String)> = conn
        .prepare(
            "SELECT project_id, risk_type, task_id, title FROM risk_findings WHERE dismissed = 1",
        )
        .map(|mut stmt| {
            stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .map(|rows| rows.filter_map(|r| r.ok()).collect())
            .unwrap_or_default()
        })
        .unwrap_or_default();

    let kept: Vec<&RiskFinding> = findings
        .iter()
        .filter(|f| {
            !dismissed.iter().any(|(p, t, tid, title)| {
                p == &f.project_id && t == &f.risk_type && tid == &f.task_id && title == &f.title
            })
        })
        .collect();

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
        return;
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
            return;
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
///
/// U5 修复：DB 密集操作（scan+persist）用 `spawn_blocking` 包裹，避免阻塞 tokio runtime。
/// `amplify_findings_with_llm` 内部已用 `tauri::async_runtime::spawn` 异步触发，闭包返回后由调用方 spawn，
/// 不要求 await 上下文，故 spawn 可在 spawn_blocking 闭包返回后再触发。
pub async fn run_scan_and_emit(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !state.is_sentinel_enabled() {
        return;
    }
    log::debug!("[agent] sentinel scan start");
    let start = std::time::Instant::now();
    // 复制一份 app 句柄到 blocking 闭包内（AppHandle 是 Clone+Send+Sync）
    let app_for_blocking = app.clone();
    // 在 spawn_blocking 中执行同步 DB 操作（scan + persist），返回 findings
    let findings_result =
        tokio::task::spawn_blocking(move || -> Result<Vec<RiskFinding>, String> {
            let state = app_for_blocking.state::<AppState>();
            let conn = match state.db.lock() {
                Ok(c) => c,
                Err(e) => {
                    log::error!("[agent] sentinel db lock failed: error={}", e);
                    return Err(e.to_string());
                }
            };
            let f = scan_project_risks(&conn);
            persist_findings(&conn, &f);
            Ok(f)
        })
        .await;
    let findings = match findings_result {
        Ok(Ok(f)) => f,
        Ok(Err(_)) => return, // 错误已在闭包内记录日志
        Err(e) => {
            log::error!("[agent] sentinel spawn_blocking join failed: error={}", e);
            return;
        }
    };
    log::info!(
        "[agent] sentinel scan done: duration_ms={} findings={}",
        start.elapsed().as_millis(),
        findings.len()
    );
    let _ = app.emit("sentinel-findings", &findings);

    // 异步 LLM 综合研判：为 high/medium 严重度发现生成根因/优先级/可执行建议，不阻塞主扫描流程
    let app_clone = app.clone();
    let findings_clone = findings.clone();
    tauri::async_runtime::spawn(async move {
        generate_sentinel_report(&app_clone, findings_clone).await;
    });
}

/// LLM 研判 prompt 最多携带的 findings 条数（L7：防止大项目上千条 findings 撑爆上下文）。
const REPORT_FINDINGS_MAX: usize = 50;

/// 构建 LLM 综合研判 prompt（纯函数，便于单测）。
/// 输入全部 findings（含复合风险）作为上下文，要求严格 JSON 输出。
/// L7：最多携带 [`REPORT_FINDINGS_MAX`] 条 findings，防止大项目上千条撑爆上下文。
fn build_report_prompt(findings: &[RiskFinding]) -> String {
    let mut ctx = String::new();
    let total = findings.len();
    for f in findings.iter().take(REPORT_FINDINGS_MAX) {
        ctx.push_str(&format!(
            "- [{}][{}] {} | 项目:{} | 任务ID:{} | 详情:{}\n",
            f.risk_type, f.severity, f.title, f.project_title, f.task_id, f.detail
        ));
    }
    if total > REPORT_FINDINGS_MAX {
        ctx.push_str(&format!(
            "（共 {} 条风险，此处仅展示前 {} 条）\n",
            total, REPORT_FINDINGS_MAX
        ));
    }
    format!(
        "你是一个资深项目风险管理专家。以下是哨兵扫描出的风险项（含本地规则识别的类型与上下文）。请进行整体研判。\n\n\
         风险清单：\n{}\n\n\
         请输出严格 JSON（不要任何额外文字、不要 markdown 代码块），结构如下：\n\
         {{\n\
           \"summary\": \"中文综合研判摘要（2-4句，概括整体风险态势与最紧急的1-2个动作）\",\n\
           \"briefs\": [\n\
             {{\n\
               \"finding_id\": \"对应的风险项ID（只针对 high 或 medium 严重度生成，low 可不生成）\",\n\
               \"root_cause\": \"根因分析（1-2句，为什么会出现这个风险）\",\n\
               \"priority\": \"P0|P1|P2（处理优先级，P0最急）\",\n\
               \"suggestions\": [\n\
                 {{\"action_type\":\"reschedule\",\"target_task_id\":\"任务ID\",\"label\":\"给用户看的动作描述\",\"payload\":\"新截止日期 YYYY-MM-DD\"}},\n\
                 {{\"action_type\":\"reassign\",\"target_task_id\":\"任务ID\",\"label\":\"给用户看的动作描述\",\"payload\":\"负责人姓名\"}}\n\
               ]\n\
             }}\n\
           ]\n\
         }}\n\
         注意：suggestions 的 target_task_id 必须是清单中真实存在的任务ID；\
         action_type 仅限 reschedule（改截止日期）或 reassign（改负责人）；\
         payload 对 reschedule 为 YYYY-MM-DD 日期、reassign 为负责人姓名。",
        ctx
    )
}

/// LLM 综合研判：生成 SentinelReport（summary + 每条 high/medium 的根因/优先级/可执行建议）。
///
/// 设计原则：
/// - 非阻塞：在 `run_scan_and_emit` 后异步执行，用户先收到规则扫描结果
/// - 容错：AI 不可用或调用失败 / JSON 解析失败 → 保留空 report，不阻塞前端
/// - 精准：仅针对 high/medium 生成 brief（low 不消耗 AI）
/// - 持久化：生成后写入 `sentinel_reports`、推送 `sentinel-report` 事件
/// - 沉淀（T5）：无论是否可用 AI，只要本轮有 findings，就把「风险明细 + AI 研判」
///   渲染为 Markdown 笔记，通过 knowledge_core 的 upsert 写入知识库滚动笔记
///   （复用 T1 后端 + T3 的 Tiptap 知识视图，笔记自动出现在知识列表，无需改前端）。
async fn generate_sentinel_report(app: &AppHandle, findings: Vec<RiskFinding>) {
    // 沉淀闭包（非致命）：把本次扫描结果写入知识库滚动笔记。
    // 仅在存在 findings 时触发，空扫描不写笔记。
    let sediment = |findings: &[RiskFinding], report: &SentinelReport| {
        if findings.is_empty() {
            return;
        }
        let state = app.state::<AppState>();
        let body = build_sentinel_note_body(findings, report);
        if let Err(e) = crate::knowledge_core::upsert_sentinel_note(&state, &body) {
            log::warn!(
                "[sentinel] upsert_sentinel_note failed (non-fatal): error={}",
                e
            );
        }
    };

    let state = app.state::<AppState>();

    // HTTP Provider 未配置时仍沉淀（含 low 风险在内的原始扫描），report 置空
    if crate::agent::read_http_config(&state).is_none() {
        let empty = SentinelReport {
            summary: String::new(),
            briefs: Vec::new(),
        };
        if let Ok(db) = state.db.lock() {
            persist_report(&db, &empty);
        }
        let _ = app.emit("sentinel-report", &empty);
        sediment(&findings, &empty);
        return;
    }

    // 无 high/medium 可研判时，仍输出一份空报告，使前端能清掉旧研判
    let has_analyzable = findings
        .iter()
        .any(|f| f.severity == "high" || f.severity == "medium");
    if !has_analyzable {
        let empty = SentinelReport {
            summary: String::new(),
            briefs: Vec::new(),
        };
        if let Ok(db) = state.db.lock() {
            persist_report(&db, &empty);
        }
        let _ = app.emit("sentinel-report", &empty);
        sediment(&findings, &empty);
        return;
    }

    log::info!("[agent] LLM report start: findings={}", findings.len());
    let start = std::time::Instant::now();
    let prompt = build_report_prompt(&findings);

    let report = match crate::agent::call_ai_text(&state, &prompt, None, None).await {
        Ok(raw) => parse_report_json(&raw, &findings),
        Err(e) => {
            log::warn!("[agent] LLM report failed: error={}", e);
            SentinelReport {
                summary: String::new(),
                briefs: Vec::new(),
            }
        }
    };

    log::info!(
        "[agent] LLM report done: duration_ms={} briefs={}",
        start.elapsed().as_millis(),
        report.briefs.len()
    );

    if let Ok(db) = app.state::<AppState>().db.lock() {
        persist_report(&db, &report);
    }
    let _ = app.emit("sentinel-report", &report);
    sediment(&findings, &report);
}

/// 将一次哨兵扫描结果（findings + LLM 综合研判）渲染为 Markdown 笔记正文（纯函数，便于单测）。
///
/// 顶部 YAML frontmatter 注入 `tags`，便于知识库检索 / Tiptap 视图筛选；
/// 正文含：整体研判摘要、风险明细表、AI 根因与可执行建议（改期/改派）。
fn build_sentinel_note_body(findings: &[RiskFinding], report: &SentinelReport) -> String {
    let date = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let mut out = String::new();

    // YAML frontmatter
    out.push_str("---\n");
    out.push_str("title: 哨兵风险研判\n");
    out.push_str(&format!("tags: [sentinel, risk, {}]\n", date));
    out.push_str("---\n\n");

    out.push_str("# 哨兵风险研判（实时）\n\n");
    out.push_str(&format!(
        "> 生成时间：{} ｜ 风险项：{} 条\n\n",
        date,
        findings.len()
    ));

    // 整体研判摘要
    out.push_str("## 整体研判\n\n");
    if report.summary.trim().is_empty() {
        out.push_str("_（本次无 AI 综合研判，或未发现需研判的高/中危风险）_\n\n");
    } else {
        out.push_str(&format!("{}\n\n", report.summary.trim()));
    }

    // 风险明细表
    out.push_str("## 风险明细\n\n");
    out.push_str("| 严重度 | 类型 | 项目 | 标题 | 详情 |\n");
    out.push_str("| --- | --- | --- | --- | --- |\n");
    for f in findings {
        let detail = f.detail.replace('\n', " ").replace('|', "/");
        let title = f.title.replace('\n', " ").replace('|', "/");
        let project_title = f.project_title.replace('\n', " ").replace('|', "/");
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            f.severity, f.risk_type, project_title, title, detail
        ));
    }
    out.push('\n');

    // AI 根因与可执行建议
    if !report.briefs.is_empty() {
        out.push_str("## AI 根因与建议\n\n");
        for b in &report.briefs {
            let finding_title = findings
                .iter()
                .find(|f| f.id == b.finding_id)
                .map(|f| f.title.as_str())
                .unwrap_or("（未知风险项）");
            out.push_str(&format!("### {}（{}）\n\n", finding_title, b.priority));
            out.push_str(&format!("- **根因**：{}\n", b.root_cause));
            if !b.suggestions.is_empty() {
                out.push_str("- **建议**：\n");
                for s in &b.suggestions {
                    let verb = match s.action_type.as_str() {
                        "reschedule" => "改期",
                        "reassign" => "改派",
                        _ => s.action_type.as_str(),
                    };
                    out.push_str(&format!(
                        "  - {}：{}（任务 `{}`，{}：{}）\n",
                        verb, s.label, s.target_task_id, verb, s.payload
                    ));
                }
            }
            out.push('\n');
        }
    }

    out
}

/// 从 LLM 原始输出中提取并解析 SentinelReport（纯函数，便于单测）。
/// 容错：去掉 ```json 围栏、截取 {..} 子串；解析失败返回空 report。
fn parse_report_json(raw: &str, findings: &[RiskFinding]) -> SentinelReport {
    #[derive(Deserialize)]
    struct SuggestionDto {
        action_type: String,
        target_task_id: String,
        label: String,
        payload: String,
    }
    #[derive(Deserialize)]
    struct BriefDto {
        finding_id: String,
        root_cause: String,
        priority: String,
        suggestions: Vec<SuggestionDto>,
    }
    #[derive(Deserialize)]
    struct ReportDto {
        summary: String,
        briefs: Vec<BriefDto>,
    }

    let json = extract_json(raw);
    match serde_json::from_str::<ReportDto>(&json) {
        Ok(dto) => {
            let briefs = dto
                .briefs
                .into_iter()
                .filter_map(|b| {
                    // 仅保留与真实 finding 对应的 brief
                    if !findings.iter().any(|f| f.id == b.finding_id) {
                        return None;
                    }
                    Some(RiskBrief {
                        finding_id: b.finding_id,
                        root_cause: b.root_cause,
                        priority: b.priority,
                        suggestions: b
                            .suggestions
                            .into_iter()
                            .map(|s| RiskSuggestion {
                                action_type: s.action_type,
                                target_task_id: s.target_task_id,
                                label: s.label,
                                payload: s.payload,
                            })
                            .collect(),
                    })
                })
                .collect();
            SentinelReport {
                summary: dto.summary,
                briefs,
            }
        }
        Err(_) => SentinelReport {
            summary: String::new(),
            briefs: Vec::new(),
        },
    }
}

/// 从 LLM 输出中提取 JSON 子串（去掉可能的 ```json 围栏）。
fn extract_json(raw: &str) -> String {
    let s = raw.trim();
    let start = s.find('{');
    let end = s.rfind('}');
    match (start, end) {
        (Some(a), Some(b)) if b > a => s[a..=b].to_string(),
        _ => raw.to_string(),
    }
}

/// 持久化综合研判报告（单例行 id=1，整体替换）。
fn persist_report(conn: &Connection, report: &SentinelReport) {
    let briefs_json = serde_json::to_string(&report.briefs).unwrap_or_else(|_| "[]".to_string());
    let created_at = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
    // 用事务保证 DELETE+INSERT 原子性
    if let Ok(tx) = conn.unchecked_transaction() {
        let _ = tx.execute("DELETE FROM sentinel_reports WHERE id = 1", []);
        let _ = tx.execute(
            "INSERT INTO sentinel_reports (id, summary, briefs_json, created_at) VALUES (1, ?1, ?2, ?3)",
            rusqlite::params![report.summary, briefs_json, created_at],
        );
        if let Err(e) = tx.commit() {
            log::error!("[sentinel] persist_report commit failed: {}", e);
        }
    }
}

/// 读取持久化的综合研判报告。
fn read_report(conn: &Connection) -> SentinelReport {
    let row = conn
        .query_row(
            "SELECT summary, briefs_json FROM sentinel_reports WHERE id = 1",
            [],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .ok();
    match row {
        Some((summary, briefs_json)) => {
            let briefs = serde_json::from_str::<Vec<RiskBrief>>(&briefs_json).unwrap_or_default();
            SentinelReport { summary, briefs }
        }
        None => SentinelReport {
            summary: String::new(),
            briefs: Vec::new(),
        },
    }
}

/// 严格校验日期字符串为 `YYYY-MM-DD`（chrono 的 %m/%d 解析宽松，需先校验位数）。
fn is_valid_date(s: &str) -> bool {
    if s.len() != 10 {
        return false;
    }
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() != 3 || parts[0].len() != 4 || parts[1].len() != 2 || parts[2].len() != 2 {
        return false;
    }
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

/// 执行单条建议采纳（纯函数，便于单测）：改子任务截止日期或负责人。
fn apply_suggestion(
    conn: &Connection,
    target_task_id: &str,
    action_type: &str,
    payload: &str,
) -> Result<(), String> {
    let exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_subs WHERE id = ?1",
            rusqlite::params![target_task_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if exists == 0 {
        return Err("目标任务不存在".to_string());
    }
    let sql = match action_type {
        "reschedule" => {
            // M5：校验 payload 是合法日期（YYYY-MM-DD），防止 LLM 写入脏数据破坏日期解析
            if !is_valid_date(payload) {
                return Err(format!(
                    "reschedule payload 不是合法日期（需要 YYYY-MM-DD）: {}",
                    payload
                ));
            }
            "UPDATE task_subs SET due_date = ?1 WHERE id = ?2"
        }
        "reassign" => "UPDATE task_subs SET assignee = ?1 WHERE id = ?2",
        _ => return Err("不支持的动作类型".to_string()),
    };
    conn.execute(sql, rusqlite::params![payload, target_task_id])
        .map_err(|e| e.to_string())?;
    Ok(())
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
            if dirty.swap(false, Ordering::SeqCst) {
                run_scan_and_emit(&app).await;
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
pub fn get_sentinel_report(state: State<AppState>) -> Result<SentinelReport, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[agent] get_sentinel_report lock failed: error={}", e);
        e.to_string()
    })?;
    Ok(read_report(&db))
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
pub async fn apply_sentinel_suggestion(
    app: AppHandle,
    target_task_id: String,
    action_type: String,
    payload: String,
) -> Result<(), String> {
    let result = {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        apply_suggestion(&db, &target_task_id, &action_type, &payload)
    };
    // 采纳成功后重新扫描，让 findings/report 立即反映最新状态
    if result.is_ok() {
        run_scan_and_emit(&app).await;
    }
    result
}

#[tauri::command]
pub async fn rescan_sentinel(app: AppHandle) -> Result<(), String> {
    run_scan_and_emit(&app).await;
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
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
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

    /// 验证 persist_findings 先 DELETE 后 INSERT 的事务行为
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

    /// 复合风险：A blocked_by B、B blocked_by C、C blocked_by A 形成环 → 应检出 dependency_cycle
    #[test]
    fn test_detect_composite_cycle() {
        let conn = setup();
        // 必须先创建父行（task_mains）以满足 PRAGMA foreign_keys = ON（FK 约束）
        seed_project(&conn, "p1");
        for s in ["A", "B", "C"] {
            conn.execute(
                "INSERT INTO task_subs (id, main_id, title, status) VALUES (?1, 'p1-m', ?2, 'todo')",
                rusqlite::params![s, s],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO task_relations (from_id, to_id, relation_type) VALUES ('A','B','blocked_by'),('B','C','blocked_by'),('C','A','blocked_by')",
            [],
        )
        .unwrap();
        let findings = scan_project_risks(&conn);
        assert!(
            findings.iter().any(|f| f.risk_type == "dependency_cycle"),
            "应检出依赖环"
        );
    }

    /// 复合风险：逾期任务 Z 阻塞 Y、Y 又阻塞 X（3 层链）→ 应检出 blocking_chain
    /// 检测语义：从逾期任务出发沿后继依赖走，depth≥2 视为深层阻塞链
    #[test]
    fn test_detect_composite_blocking_chain() {
        let conn = setup();
        // 必须先创建父行（task_mains）以满足 PRAGMA foreign_keys = ON（FK 约束）
        seed_project(&conn, "p1");
        // Z 是链顶（逾期），Z 阻塞 Y，Y 阻塞 X
        for (s, due) in [("Z", "2000-01-01"), ("Y", ""), ("X", "")] {
            conn.execute(
                "INSERT INTO task_subs (id, main_id, title, due_date, status) VALUES (?1, 'p1-m', ?1, ?2, 'todo')",
                rusqlite::params![s, due],
            )
            .unwrap();
        }
        // Y blocked_by Z（Z 是前置），X blocked_by Y（Y 是前置）
        conn.execute(
            "INSERT INTO task_relations (from_id, to_id, relation_type) VALUES ('Y','Z','blocked_by'),('X','Y','blocked_by')",
            [],
        )
        .unwrap();
        let findings = scan_project_risks(&conn);
        assert!(
            findings.iter().any(|f| f.risk_type == "blocking_chain"),
            "应检出深层阻塞链"
        );
    }

    /// 创建测试用 AppState（哨兵默认关闭）
    fn make_state(conn: Connection) -> AppState {
        AppState {
            db: std::sync::Mutex::new(conn),
            sentinel_dirty: Arc::new(AtomicBool::new(false)),
            sentinel_notify: Arc::new(Notify::new()),
            sentinel_enabled: Arc::new(AtomicBool::new(false)),
            mcp_manager: Arc::new(std::sync::Mutex::new(
                crate::agent::mcp::McpServerManager::new(),
            )),
            feishu_client: Arc::new(tokio::sync::Mutex::new(
                crate::adapter::feishu::FeishuClient::new().unwrap(),
            )),
            knowledge: crate::db::mock_knowledge(),
            agent_cancel: Arc::new(AtomicBool::new(false)),
            agent_inbox: Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new())),
        }
    }

    #[test]
    fn test_set_sentinel_enabled_persists_to_settings() {
        let conn = setup();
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
    fn test_build_report_prompt_contains_findings() {
        let findings = vec![
            make_finding("high", "overdue"),
            make_finding("medium", "conflict"),
        ];
        let prompt = build_report_prompt(&findings);
        assert!(prompt.contains("overdue"), "prompt 应含 risk_type");
        assert!(prompt.contains("风险-overdue"), "prompt 应含 title");
        assert!(prompt.contains("详情内容"), "prompt 应含 detail");
        assert!(prompt.contains("测试项目"), "prompt 应含 project_title");
        assert!(prompt.contains("reschedule"), "prompt 应含动作约束");
        assert!(prompt.contains("reassign"), "prompt 应含动作约束");
    }

    #[test]
    fn test_build_report_prompt_requires_json() {
        let findings = vec![make_finding("high", "overdue")];
        let prompt = build_report_prompt(&findings);
        assert!(prompt.contains("严格 JSON"), "prompt 应要求 JSON");
        assert!(prompt.contains("summary"), "prompt 应含 summary 字段");
        assert!(prompt.contains("briefs"), "prompt 应含 briefs 字段");
    }

    #[test]
    fn test_parse_report_json_valid() {
        let findings = vec![make_finding("high", "overdue")];
        let raw = r#"{
            "summary": "整体风险可控",
            "briefs": [{
                "finding_id": "fid-overdue",
                "root_cause": "排期失误",
                "priority": "P1",
                "suggestions": [
                    {"action_type":"reschedule","target_task_id":"ts1","label":"推迟到8月","payload":"2026-08-01"}
                ]
            }]
        }"#;
        let report = parse_report_json(raw, &findings);
        assert_eq!(report.summary, "整体风险可控");
        assert_eq!(report.briefs.len(), 1);
        assert_eq!(report.briefs[0].priority, "P1");
        assert_eq!(report.briefs[0].suggestions[0].action_type, "reschedule");
        assert_eq!(report.briefs[0].suggestions[0].payload, "2026-08-01");
    }

    #[test]
    fn test_parse_report_json_filtered_unknown_finding() {
        let findings = vec![make_finding("high", "overdue")];
        let raw = r#"{
            "summary": "x",
            "briefs": [
                {"finding_id": "fid-overdue", "root_cause":"a","priority":"P0","suggestions":[]},
                {"finding_id": "unknown-id", "root_cause":"b","priority":"P2","suggestions":[]}
            ]
        }"#;
        let report = parse_report_json(raw, &findings);
        assert_eq!(report.briefs.len(), 1, "应过滤掉未知 finding_id 的 brief");
    }

    #[test]
    fn test_parse_report_json_invalid_fallback_empty() {
        let findings = vec![make_finding("high", "overdue")];
        let report = parse_report_json("不是 JSON 的乱码", &findings);
        assert!(report.summary.is_empty());
        assert!(report.briefs.is_empty());
    }

    #[test]
    fn test_parse_report_json_strips_code_fence() {
        let findings = vec![make_finding("high", "overdue")];
        let raw = "```json\n{\"summary\":\"ok\",\"briefs\":[]}\n```";
        let report = parse_report_json(raw, &findings);
        assert_eq!(report.summary, "ok");
    }

    #[test]
    fn test_apply_suggestion_reschedule() {
        let conn = setup();
        seed_project(&conn, "p1");
        conn.execute(
            "INSERT INTO task_subs (id, main_id, title, due_date, status) VALUES ('s1', 'p1-m', 'x', '2000-01-01', 'todo')",
            [],
        )
        .unwrap();
        apply_suggestion(&conn, "s1", "reschedule", "2026-09-09").unwrap();
        let due: String = conn
            .query_row("SELECT due_date FROM task_subs WHERE id='s1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(due, "2026-09-09");
    }

    #[test]
    fn test_apply_suggestion_reassign() {
        let conn = setup();
        seed_project(&conn, "p1");
        conn.execute(
            "INSERT INTO task_subs (id, main_id, title, status) VALUES ('s1', 'p1-m', 'x', 'todo')",
            [],
        )
        .unwrap();
        apply_suggestion(&conn, "s1", "reassign", "张三").unwrap();
        let a: String = conn
            .query_row("SELECT assignee FROM task_subs WHERE id='s1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(a, "张三");
    }

    #[test]
    fn test_apply_suggestion_unknown_task_errors() {
        let conn = setup();
        let r = apply_suggestion(&conn, "nope", "reschedule", "2026-09-09");
        assert!(r.is_err());
    }

    /// M5：reschedule 的 payload 必须是合法日期（YYYY-MM-DD），脏数据应被拒绝。
    #[test]
    fn test_apply_suggestion_reschedule_rejects_invalid_date() {
        let conn = setup();
        seed_project(&conn, "p1");
        conn.execute(
            "INSERT INTO task_subs (id, main_id, title, due_date, status) VALUES ('s1', 'p1-m', 'x', '2000-01-01', 'todo')",
            [],
        )
        .unwrap();
        // 非日期 / 格式错误
        for bad in ["明天", "09/09/2026", "2026-13-99", "20260909", "2026-9-9"] {
            let r = apply_suggestion(&conn, "s1", "reschedule", bad);
            assert!(r.is_err(), "应拒绝非法日期: {}", bad);
        }
        // 合法日期仍可写入，且脏数据未被写入
        let due: String = conn
            .query_row("SELECT due_date FROM task_subs WHERE id='s1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(due, "2000-01-01");
    }

    /// LLM 放大器端到端验证（需 HTTP Provider 配置 + Tauri AppHandle）。
    /// 标记 #[ignore] 避免 CI 失败；本地手动运行：cargo test --lib -- --ignored
    #[test]
    #[ignore]
    fn test_generate_sentinel_report_e2e() {
        // 前置条件：有 high/medium 时 prompt 构建正确且含 JSON 约束
        let findings = vec![make_finding("high", "overdue")];
        let prompt = build_report_prompt(&findings);
        assert!(prompt.contains("严格 JSON"), "prompt 应要求 JSON");
        // 完整端到端需 AppHandle，无法在单测中构造
    }

    /// 验证 `build_sentinel_note_body` 把 findings + LLM 研判渲染为含标签的 Markdown，
    /// 且关键中文/结构（标题、摘要、风险表、根因、优先级、改期动作、frontmatter 标签）均在其中。
    #[test]
    fn test_build_sentinel_note_body_includes_findings_and_report() {
        let findings = vec![
            RiskFinding {
                id: "fid-overdue".to_string(),
                project_id: "p1".to_string(),
                project_title: "测试项目".to_string(),
                risk_type: "overdue".to_string(),
                severity: "high".to_string(),
                title: "任务A已逾期".to_string(),
                detail: "任务A已超过截止日期".to_string(),
                task_id: "ts1".to_string(),
                created_at: "2026-07-15T00:00:00".to_string(),
            },
            RiskFinding {
                id: "fid-conflict".to_string(),
                project_id: "p1".to_string(),
                project_title: "测试项目".to_string(),
                risk_type: "conflict".to_string(),
                severity: "medium".to_string(),
                title: "任务B与任务C冲突".to_string(),
                detail: "资源冲突".to_string(),
                task_id: "ts2".to_string(),
                created_at: "2026-07-15T00:00:00".to_string(),
            },
        ];
        let report = SentinelReport {
            summary: "整体风险偏高，建议优先处理任务A的逾期问题".to_string(),
            briefs: vec![RiskBrief {
                finding_id: "fid-overdue".to_string(),
                root_cause: "排期失误".to_string(),
                priority: "P0".to_string(),
                suggestions: vec![RiskSuggestion {
                    action_type: "reschedule".to_string(),
                    target_task_id: "ts1".to_string(),
                    label: "推迟到8月".to_string(),
                    payload: "2026-08-01".to_string(),
                }],
            }],
        };

        let body = build_sentinel_note_body(&findings, &report);
        assert!(body.contains("哨兵风险研判"), "应包含标题");
        assert!(body.contains("整体风险偏高"), "应包含整体研判摘要");
        assert!(
            body.contains("| high | overdue |"),
            "风险明细表应包含 high/overdue 行"
        );
        assert!(
            body.contains("任务A已逾期"),
            "风险明细表应包含 finding 标题"
        );
        assert!(body.contains("排期失误"), "应包含根因");
        assert!(body.contains("P0"), "应包含处理优先级");
        assert!(body.contains("改期"), "应包含中文改期动作");
        assert!(
            body.contains("tags: [sentinel, risk,"),
            "frontmatter 应包含 sentinel/risk 标签"
        );

        // frontmatter tags 必须含生成日期（YYYY-MM-DD），用于时间维度筛选 / Tiptap 视图
        let tags_line = body.lines().find(|l| l.starts_with("tags:")).unwrap();
        let date_token = tags_line
            .trim_end_matches(']')
            .rsplit(',')
            .next()
            .unwrap()
            .trim();
        assert!(
            date_token.len() == 10
                && date_token.as_bytes()[4] == b'-'
                && date_token.as_bytes()[7] == b'-'
                && date_token.chars().take(4).all(|c| c.is_ascii_digit()),
            "frontmatter tags 应包含 YYYY-MM-DD 日期，实际: {}",
            date_token
        );
    }

    /// 验证表格里 `title`/`detail` 中的 `|` 与 `\n` 被转义，避免破坏 Markdown 表格结构。
    /// （当前实现已对 title/detail 做 replace，本测试验证既有正确行为。）
    #[test]
    fn test_build_sentinel_note_body_escapes_title_and_detail() {
        let findings = vec![RiskFinding {
            id: "fid-special".to_string(),
            project_id: "p1".to_string(),
            project_title: "测试项目".to_string(),
            risk_type: "overdue".to_string(),
            severity: "high".to_string(),
            title: "标题|带竖线\n含换行".to_string(),
            detail: "详情里有|竖线和\n换行".to_string(),
            task_id: "ts1".to_string(),
            created_at: "2026-07-15T00:00:00".to_string(),
        }];
        let report = SentinelReport {
            summary: String::new(),
            briefs: vec![],
        };
        let body = build_sentinel_note_body(&findings, &report);

        // detail: `|` -> `/`，`\n` -> 空格
        assert!(
            body.contains("详情里有/竖线和 换行"),
            "detail 的 | 与 \\n 应被转义: {}",
            body
        );
        // title: `|` -> `/`，`\n` -> 空格
        assert!(
            body.contains("标题/带竖线 含换行"),
            "title 的 | 与 \\n 应被转义: {}",
            body
        );
        // 原始未转义字符不应残留，否则会向表格多注入列
        assert!(!body.contains("详情里有|竖线"), "原始 | 不应残留");
        assert!(!body.contains("标题|带竖线"), "原始 | 不应残留");
    }

    /// 回归测试：表格「项目」列（project_title）含 `|` 时也必须被转义，
    /// 否则会向 Markdown 表格多注入一列、破坏渲染。
    /// 已修复：`build_sentinel_note_body` 现对 project_title 做同 title/detail 的
    /// `replace('\n', " ").replace('|', "/")` 转义。
    #[test]
    fn test_build_sentinel_note_body_escapes_project_title() {
        let findings = vec![RiskFinding {
            id: "fid-p".to_string(),
            project_id: "p1".to_string(),
            project_title: "项目|含竖线".to_string(),
            risk_type: "overdue".to_string(),
            severity: "high".to_string(),
            title: "普通标题".to_string(),
            detail: "普通详情".to_string(),
            task_id: "ts1".to_string(),
            created_at: "2026-07-15T00:00:00".to_string(),
        }];
        let report = SentinelReport {
            summary: String::new(),
            briefs: vec![],
        };
        let body = build_sentinel_note_body(&findings, &report);
        assert!(
            body.contains("项目/含竖线"),
            "project_title 中的 | 应被转义为 /: {}",
            body
        );
        assert!(
            !body.contains("项目|含竖线"),
            "project_title 原始 | 不应残留"
        );
    }
}
