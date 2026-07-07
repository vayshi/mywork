// 共享计划生成 helper：run_decompose（/decompose）与 concierge_plan 共用，
// 确保 prompt 模板与 JSON 解析逻辑唯一来源，杜绝逻辑漂移。
//
// 注意：`on_line` 在 Rust 中若用 `&dyn Fn` 会因借用无法满足 `spawn_blocking`
// 的 `'static` 约束而编译失败，故采用 `Option<Arc<dyn Fn(String) + Send + Sync>>`。

use std::sync::{Arc, Mutex};

/// 从 AI 的自由文本中提取第一个 JSON 对象。
/// 兼容 ```json 围栏与裸 `{...}` 负载（与旧 chat.rs 实现一致）。
pub(crate) fn extract_json(raw: &str) -> String {
    if let Some(s) = raw.find("```json") {
        let a = &raw[s + 7..];
        if let Some(e) = a.find("```") {
            return a[..e].trim().to_string();
        }
    }
    if let Some(s) = raw.find('{') {
        let slice = &raw[s..];
        let mut d = 0i32;
        let mut end = 0usize;
        for (i, ch) in slice.char_indices() {
            if ch == '{' {
                d += 1;
            }
            if ch == '}' {
                d -= 1;
                if d == 0 {
                    end = i + 1;
                    break;
                }
            }
        }
        if end > 0 {
            return slice[..end].to_string();
        }
    }
    raw.trim().to_string()
}

/// 共享 prompt 模板：/decompose 与 concierge 必须完全一致。
pub(crate) fn plan_prompt(desc: &str) -> String {
    format!(
        "Break into JSON project plan:\n{}\nOutput ONLY: {{\"title\":\"\",\"description\":\"\",\"phases\":[{{\"title\":\"\",\"tasks\":[{{\"title\":\"\",\"subs\":[{{\"title\":\"\",\"assignee\":\"\",\"due\":\"\"}}]}}]}}]}}",
        desc
    )
}

/// 共享计划生成：选 CLI → 跑 prompt → 收集输出 → extract_json → 解析为 Value。
///
/// - `on_line`：流式回调。`run_decompose` 传 emit 闭包，`concierge_plan` 传 `None`。
/// - 仅在「CLI 执行报错且零输出」时把错误上抛；有输出则尽量解析，容忍 CLI 噪声。
pub(crate) async fn build_plan_from_provider(
    desc: &str,
    on_line: Option<Arc<dyn Fn(String) + Send + Sync>>,
) -> Result<serde_json::Value, String> {
    let provider = crate::adapter::first_available_provider().ok_or_else(|| {
        "未检测到可用的本地 AI CLI（claude/codex/opencode/gemini）".to_string()
    })?;
    let prompt = plan_prompt(desc);

    let captured: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let captured_clone = captured.clone();
    let exec_result: Arc<Mutex<Result<(), String>>> = Arc::new(Mutex::new(Ok(())));
    let exec_result_clone = exec_result.clone();

    tokio::task::spawn_blocking(move || {
        let cb = on_line;
        let r = provider.execute(&prompt, &|line: String| {
            if let Some(f) = &cb {
                f(line.clone());
            }
            if let Ok(mut o) = captured_clone.lock() {
                o.push_str(&line);
                o.push('\n');
            }
        });
        if let Ok(mut g) = exec_result_clone.lock() {
            *g = r;
        }
    })
    .await
    .map_err(|e| e.to_string())?;

    let raw = captured.lock().map_err(|e| e.to_string())?.clone();
    // 仅在无输出时，把 CLI 执行错误上抛（有输出则尽量解析）
    {
        let g = exec_result.lock().map_err(|e| e.to_string())?;
        if g.is_err() && raw.trim().is_empty() {
            return Err(g.clone().unwrap_err());
        }
    }
    let json = extract_json(&raw);
    serde_json::from_str(&json).map_err(|e| format!("Bad JSON: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_json_fenced() {
        let raw = "好的，计划如下：\n```json\n{\"title\":\"项目\",\"phases\":[]}\n```\n完成";
        let j = extract_json(raw);
        assert!(j.contains("\"title\""), "应提取围栏内 JSON，实际: {j}");
        assert!(!j.contains("```"), "不应包含围栏标记");
    }

    #[test]
    fn test_extract_json_bare_balanced() {
        let raw = "闲聊一下 {\"a\":1} 后面还有文字";
        let j = extract_json(raw);
        assert_eq!(j, "{\"a\":1}", "应提取首个平衡大括号内容，实际: {j}");
    }

    #[test]
    fn test_extract_json_nested_braces() {
        let raw = "prefix {\"a\":{\"b\":{\"c\":3}}} suffix";
        let j = extract_json(raw);
        assert_eq!(j, "{\"a\":{\"b\":{\"c\":3}}}", "嵌套大括号应正确配平，实际: {j}");
    }

    #[test]
    fn test_extract_json_garbage_returns_trimmed() {
        let raw = "  这根本不是 json   ";
        let j = extract_json(raw);
        assert_eq!(j, "这根本不是 json", "无 JSON 时返回去空格原文，实际: {j}");
    }

    #[test]
    fn test_extract_json_cli_noise_prefix() {
        // 模拟 CLI 在 JSON 前输出了日志行
        let raw = "Loading model...\nThinking...\n{\"title\":\"X\",\"phases\":[{\"title\":\"P\",\"tasks\":[]}]}";
        let j = extract_json(raw);
        assert!(
            j.starts_with('{') && j.ends_with('}'),
            "应跳过 CLI 噪声并提取 JSON 对象，实际: {j}"
        );
        assert!(serde_json::from_str::<serde_json::Value>(&j).is_ok(), "提取结果应可被解析");
    }
}
