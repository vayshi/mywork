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
}
