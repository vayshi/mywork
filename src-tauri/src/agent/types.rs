// Agent 共享数据类型。
//
// 被 adapter/rllm_provider.rs（RllmProvider）与 agent/loop.rs（Agent Loop）共同使用。
// 放在独立模块避免循环依赖：adapter 依赖 types，loop 依赖 adapter + types。

use serde::{Deserialize, Serialize};

/// Agent 对话消息。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    /// 角色：user / assistant / tool
    pub role: String,
    /// 文本内容（assistant 角色可能为空，仅含 tool_calls）
    pub content: String,
    /// assistant 角色发起的工具调用（仅 role=assistant 时非空）
    #[serde(default)]
    pub tool_calls: Vec<ToolCall>,
    /// tool 角色对应的 tool_call_id（仅 role=tool 时使用）
    #[serde(default)]
    pub tool_call_id: String,
    /// tool 角色对应的函数名（供 Gemini functionResponse.name 使用）
    /// assistant 角色发起 tool_call 时由 dispatch 填充到 tool_result 消息上。
    #[serde(default)]
    pub tool_name: String,
}

impl Message {
    /// 构造 user 消息。
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: String::new(),
            tool_name: String::new(),
        }
    }

    /// 构造 assistant 消息（纯文本，无 tool_call）。
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: "assistant".into(),
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: String::new(),
            tool_name: String::new(),
        }
    }

    /// 构造 assistant 消息（含 tool_calls）。
    pub fn assistant_with_tool_calls(
        content: impl Into<String>,
        tool_calls: Vec<ToolCall>,
    ) -> Self {
        Self {
            role: "assistant".into(),
            content: content.into(),
            tool_calls,
            tool_call_id: String::new(),
            tool_name: String::new(),
        }
    }

    /// 构造 tool 结果消息（含函数名，供 Gemini functionResponse 使用）。
    pub fn tool_result(
        tool_call_id: impl Into<String>,
        content: impl Into<String>,
        tool_name: impl Into<String>,
    ) -> Self {
        Self {
            role: "tool".into(),
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: tool_call_id.into(),
            tool_name: tool_name.into(),
        }
    }
}

/// LLM 发起的工具调用。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    /// 调用 ID（由 LLM 分配，用于匹配 tool_result）
    pub id: String,
    /// 工具名称
    pub name: String,
    /// 工具参数（JSON 字符串，由 LLM 返回）
    pub arguments: String,
}

/// 工具规格说明（声明给 LLM 的 JSON Schema）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSpec {
    /// 工具名称
    pub name: String,
    /// 工具描述
    pub description: String,
    /// 参数 JSON Schema
    pub parameters: serde_json::Value,
    /// 能力分组（U1：DeepTutor Capabilities 借鉴）。
    ///
    /// 取值见 [`capability`] 模块常量（chat / research / destructive / communication / mcp）。
    /// Agent Loop 据此过滤工具子集，默认场景剔除 destructive，减少 LLM 误调用。
    /// 旧 JSON 反序列化时缺省为 [`capability::CHAT`]（只读业务查询，最保守降级）。
    #[serde(default = "default_capability")]
    pub capability: String,
}

/// 能力分组常量（U1：DeepTutor Capabilities 借鉴）。
///
/// 5 类分类对齐 DeepTutor v1.4.0 设计理念：
/// - `CHAT`：只读业务表查询（search_kb / list_projects / list_skills / list_tasks / list_recent_decisions）
/// - `RESEARCH`：只读 Markdown 笔记（search_kb_notes / read_kb_note / list_kb_notes）
/// - `DESTRUCTIVE`：破坏性 KB 操作（create/edit/delete/rename_kb_*）
/// - `COMMUNICATION`：外发消息工具（feishu_*）
/// - `MCP`：MCP 动态注册工具（mcp__*）
///
/// `ALL` / `is_valid` 当前仅在 U1 测试中使用；U2 的 `filter_tools_by_capability`
/// 实现后将作为运行时校验入口。临时 `#[allow(dead_code)]` 消除非 test 构建的 warning。
#[allow(dead_code)]
pub mod capability {
    /// 只读业务表查询
    pub const CHAT: &str = "chat";
    /// 只读 Markdown 笔记
    pub const RESEARCH: &str = "research";
    /// 破坏性 KB 操作
    pub const DESTRUCTIVE: &str = "destructive";
    /// 外发消息工具
    pub const COMMUNICATION: &str = "communication";
    /// MCP 动态注册工具
    pub const MCP: &str = "mcp";

    /// 全部合法 capability 值，供校验使用。
    pub const ALL: &[&str] = &[CHAT, RESEARCH, DESTRUCTIVE, COMMUNICATION, MCP];

    /// 判断 capability 值是否合法。
    pub fn is_valid(value: &str) -> bool {
        ALL.contains(&value)
    }
}

/// ToolSpec 反序列化缺省 capability（旧 JSON 兼容）。
fn default_capability() -> String {
    capability::CHAT.to_string()
}

/// 单次 LLM 调用的 token 用量（U4：per-call cost tracking）。
///
/// `estimated=true` 表示通过字符数 / 4 本地估算（rllm `StreamChunk::Done`
/// 不携带 usage 字段时的 fallback）；`false` 表示来自 Provider 真实返回。
/// Agent Loop 每次迭代结束后由 `RllmProvider::chat` 返回，写入 `tool_calls_log` 表
/// 供 U5 成本累计查询使用。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Usage {
    /// 输入 token 数（prompt tokens）
    pub tokens_in: u64,
    /// 输出 token 数（completion tokens）
    pub tokens_out: u64,
    /// 模型名（来自 RllmProviderConfig.model）
    pub model: String,
    /// 是否为本地估算（true=字符数/4 估算，false=Provider 真实返回）。
    /// `#[serde(default)]` 保证旧 JSON（无此字段）反序列化为 false，向后兼容。
    #[serde(default)]
    pub estimated: bool,
}

/// 流式事件（RllmProvider 通过回调向 Agent Loop 传递增量数据）。
#[derive(Debug, Clone)]
pub enum StreamEvent {
    /// 文本增量（直接 emit 给前端）
    TextDelta(String),
    /// 工具调用增量（累积 JSON 片段）
    ToolCallDelta(String),
    /// 流式结束
    Done,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_message_user() {
        let m = Message::user("hello");
        assert_eq!(m.role, "user");
        assert_eq!(m.content, "hello");
        assert!(m.tool_calls.is_empty());
        assert!(m.tool_call_id.is_empty());
        assert!(m.tool_name.is_empty());
    }

    #[test]
    fn test_message_assistant_with_tool_calls() {
        let tc = ToolCall {
            id: "call_1".into(),
            name: "search_kb".into(),
            arguments: "{}".into(),
        };
        let m = Message::assistant_with_tool_calls("thinking", vec![tc.clone()]);
        assert_eq!(m.role, "assistant");
        assert_eq!(m.content, "thinking");
        assert_eq!(m.tool_calls.len(), 1);
        assert_eq!(m.tool_calls[0].id, "call_1");
    }

    #[test]
    fn test_message_tool_result_with_name() {
        let m = Message::tool_result("call_1", "result text", "search_kb");
        assert_eq!(m.role, "tool");
        assert_eq!(m.tool_call_id, "call_1");
        assert_eq!(m.content, "result text");
        assert_eq!(m.tool_name, "search_kb");
    }

    #[test]
    fn test_message_serialize_deserialize() {
        let m = Message::assistant_with_tool_calls(
            "hi",
            vec![ToolCall {
                id: "c1".into(),
                name: "search_kb".into(),
                arguments: "{\"q\":\"x\"}".into(),
            }],
        );
        let json = serde_json::to_string(&m).unwrap();
        let m2: Message = serde_json::from_str(&json).unwrap();
        assert_eq!(m2.role, "assistant");
        assert_eq!(m2.tool_calls[0].name, "search_kb");
    }

    /// 验证旧 JSON（无 tool_name 字段）反序列化时使用默认值
    #[test]
    fn test_message_backward_compatible_without_tool_name() {
        let json = r#"{"role":"tool","content":"x","tool_calls":[],"tool_call_id":"c1"}"#;
        let m: Message = serde_json::from_str(json).unwrap();
        assert_eq!(m.role, "tool");
        assert_eq!(m.tool_call_id, "c1");
        assert_eq!(m.tool_name, "", "缺省 tool_name 应反序列化为空字符串");
    }

    // ── U4: Usage 结构测试 ──────────────────────────────

    /// U4 Happy path：Usage 默认值应为全零 + 空模型 + estimated=false。
    #[test]
    fn test_usage_default_zero() {
        let u = Usage::default();
        assert_eq!(u.tokens_in, 0);
        assert_eq!(u.tokens_out, 0);
        assert_eq!(u.model, "");
        assert!(!u.estimated, "默认应为非估算（保守降级）");
    }

    /// U4 Happy path：Usage 序列化 / 反序列化往返一致。
    #[test]
    fn test_usage_serialize_roundtrip() {
        let u = Usage {
            tokens_in: 1234,
            tokens_out: 567,
            model: "claude-3-5-sonnet".to_string(),
            estimated: true,
        };
        let json = serde_json::to_string(&u).unwrap();
        let u2: Usage = serde_json::from_str(&json).unwrap();
        assert_eq!(u2.tokens_in, 1234);
        assert_eq!(u2.tokens_out, 567);
        assert_eq!(u2.model, "claude-3-5-sonnet");
        assert!(u2.estimated);
    }

    /// U4 Regression：Usage JSON 缺少 estimated 字段时反序列化为默认 false。
    #[test]
    fn test_usage_backward_compatible_without_estimated() {
        let json = r#"{"tokens_in":100,"tokens_out":50,"model":"gpt-4o"}"#;
        let u: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(u.tokens_in, 100);
        assert_eq!(u.tokens_out, 50);
        assert!(!u.estimated, "缺省 estimated 应反序列化为 false");
    }
}
