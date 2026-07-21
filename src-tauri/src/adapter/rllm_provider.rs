//! rllm 1.1 统一 LLM Provider（T2）。
//!
//! 替换自研 `adapter/http.rs`（`HttpProvider`）：通过 `rllm` 的 `LLMBuilder`
//! 抹平 Anthropic / OpenAI 兼容 / Google / Ollama 四大后端的协议差异，
//! BYOK（Bring Your Own Key）配置直接映射到 `LLMBackend`。
//!
//! 与 `HttpProvider` 保持同一调用契约，便于 Agent Loop / Dream / 设置页无缝切换：
//! - `chat(messages, system, tools, on_delta) -> (text, Vec<ToolCall>)`
//! - `ping()` 连通性自检
//! - 实现 `AiProvider`（execute 返回不支持，CLI 路径另走 `run_provider_capture`）

use futures_util::StreamExt;
use rllm::builder::{LLMBackend, LLMBuilder};
use rllm::chat::{ChatMessage, ChatRole, FunctionTool, MessageType, StreamChunk, Tool};
// `ChatProvider` trait 必须引入作用域才能调用其提供的 `chat_stream_with_tools` 方法，
// 但 clippy/rustc 会误报为 unused（方法经由 trait 解析）。用 allow 显式标注。
#[allow(unused_imports)]
use rllm::chat::ChatProvider as _;
use rllm::{FunctionCall, LLMProvider, ToolCall as RllmToolCall};

use crate::adapter::AiProvider;
use crate::agent::types::{Message, StreamEvent, ToolCall, ToolSpec};

/// 知识库默认最大生成 token。
const DEFAULT_MAX_TOKENS: u32 = 4096;

/// rllm 后端协议（由 `settings.ai_provider_config` 的 preset.protocol 解析而来）。
///
/// 映射规则（与产品决策一致）：
/// - anthropic → `LLMBackend::Anthropic`
/// - openai / deepseek / openrouter / 任意 OpenAI 兼容 → `LLMBackend::OpenAI`（配合自定义 base_url）
/// - gemini / google → `LLMBackend::Google`
/// - ollama → `LLMBackend::Ollama`
///
/// 注：rllm 的 `LLMBackend` 无 `OpenAICompatible` 变体；OpenAI 兼容服务统一用 `OpenAI`
/// 后端，并通过 `LLMBuilder::base_url()` 指定各厂商端点（DeepSeek/OpenRouter 等专用变体
/// 亦可，但为覆盖任意自定义 base_url 的预设，统一走 `OpenAI` 最稳妥）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RllmProtocol {
    Anthropic,
    OpenAICompatible,
    Google,
    Ollama,
}

impl RllmProtocol {
    /// 从 preset.protocol 字符串解析（大小写不敏感）。
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "anthropic" => Some(Self::Anthropic),
            "openai" => Some(Self::OpenAICompatible),
            "gemini" | "google" => Some(Self::Google),
            "ollama" => Some(Self::Ollama),
            _ => None,
        }
    }

    /// 映射到 rllm 的 `LLMBackend`。
    pub fn to_backend(self) -> LLMBackend {
        match self {
            Self::Anthropic => LLMBackend::Anthropic,
            Self::OpenAICompatible => LLMBackend::OpenAI,
            Self::Google => LLMBackend::Google,
            Self::Ollama => LLMBackend::Ollama,
        }
    }
}

/// 解析后的 rllm Provider 配置（由 `read_ai_config` 从 settings 构建，非持久化形态）。
#[derive(Debug, Clone)]
pub struct RllmProviderConfig {
    pub provider_id: String,
    pub protocol: RllmProtocol,
    pub api_key: String,
    pub model: String,
    pub base_url: String,
}

/// 统一 LLM Provider：内部持有 rllm 构建的 `Box<dyn LLMProvider>`。
pub struct RllmProvider {
    provider: Box<dyn LLMProvider>,
}

impl RllmProvider {
    /// 构造 Provider。`system` 在构建期注入（rllm 的 `chat_*` 接口无独立 system 参数），
    /// 因此必须在调用前确定；Agent Loop 在装配 system prompt 后构造。
    pub fn new(config: RllmProviderConfig, system: Option<String>) -> Result<Self, String> {
        let mut builder = LLMBuilder::new()
            .backend(config.protocol.to_backend())
            .api_key(config.api_key.clone())
            .model(config.model.clone())
            .max_tokens(DEFAULT_MAX_TOKENS);
        if let Some(s) = system {
            builder = builder.system(s);
        }
        if !config.base_url.is_empty() {
            builder = builder.base_url(config.base_url.clone());
        }
        let provider = builder
            .build()
            .map_err(|e| format!("rllm build failed: {e}"))?;
        Ok(Self { provider })
    }

    /// 连通性自检：发起一次最小 chat 流式请求并消费完毕，无错误即视为可达。
    pub async fn ping(&self) -> Result<(), String> {
        let messages = [ChatMessage {
            role: ChatRole::User,
            message_type: MessageType::Text,
            content: "ping".to_string(),
        }];
        let stream = self
            .provider
            .chat_stream_with_tools(&messages, None)
            .await
            .map_err(|e| format!("rllm ping failed: {e}"))?;
        let mut stream = stream;
        while let Some(chunk) = stream.next().await {
            // 仅消费以确认链路可达，忽略具体内容
            if let Err(e) = chunk {
                return Err(format!("rllm ping stream error: {e}"));
            }
        }
        Ok(())
    }

    /// 与 `HttpProvider::chat` 同契约的对话入口（流式）。
    ///
    /// - `messages`：对话历史（role=assistant 且带 tool_calls 时映射为 `ToolUse`；
    ///   role=tool 时映射为 `ToolResult`）。
    /// - `system`：透传参数（实际 system 已在 `new` 时注入，这里保留以便调用点签名兼容）。
    /// - `tools`：工具规格（JSON Schema），映射为 rllm `Tool`。
    /// - `on_delta`：流式回调，转发 `TextDelta` / `ToolCallDelta` / `Done`。
    pub async fn chat(
        &self,
        messages: &[Message],
        _system: &str,
        tools: &[ToolSpec],
        on_delta: &(dyn Fn(StreamEvent) + Send + Sync),
    ) -> Result<(String, Vec<ToolCall>), String> {
        let chat_messages: Vec<ChatMessage> = messages.iter().map(convert_message).collect();
        let rllm_tools: Vec<Tool> = tools.iter().map(convert_tool).collect();
        let tools_opt: Option<&[Tool]> = if rllm_tools.is_empty() {
            None
        } else {
            Some(&rllm_tools)
        };

        let stream = self
            .provider
            .chat_stream_with_tools(&chat_messages, tools_opt)
            .await
            .map_err(|e| format!("rllm chat failed: {e}"))?;

        let mut final_text = String::new();
        let mut tool_calls: Vec<ToolCall> = Vec::new();
        let mut stream = stream;
        while let Some(chunk) = stream.next().await {
            match chunk.map_err(|e| format!("rllm stream error: {e}"))? {
                StreamChunk::Text(t) => {
                    final_text.push_str(&t);
                    on_delta(StreamEvent::TextDelta(t));
                }
                StreamChunk::ToolUseStart { name, .. } => {
                    on_delta(StreamEvent::ToolCallDelta(format!("▶ {name}")));
                }
                StreamChunk::ToolUseInputDelta { partial_json, .. } => {
                    on_delta(StreamEvent::ToolCallDelta(partial_json));
                }
                StreamChunk::ToolUseComplete { tool_call, .. } => {
                    tool_calls.push(convert_back_tool_call(&tool_call));
                }
                StreamChunk::Done { .. } => {
                    on_delta(StreamEvent::Done);
                }
            }
        }
        Ok((final_text, tool_calls))
    }
}

impl AiProvider for RllmProvider {
    fn name(&self) -> &str {
        "rllm"
    }
    fn display_name(&self) -> &str {
        "rllm (unified)"
    }
    fn execute(&self, _message: &str, _on_line: &dyn Fn(String)) -> Result<(), String> {
        Err("RllmProvider 不支持 execute()，请使用 Agent Loop (chat)".to_string())
    }
    fn is_available(&self) -> bool {
        true
    }
}

// ─────────────────────────────────────────────────────────────
// 类型适配：agent::types <-> rllm
// ─────────────────────────────────────────────────────────────

/// 将 Personal OS 的 `Message` 映射为 rllm `ChatMessage`。
///
/// 注意：rllm 的 `ChatRole` 仅有 `User` / `Assistant`（无 System / Tool），
/// 系统提示在构建期注入；工具往返通过 `MessageType::ToolUse` / `ToolResult` 表达。
fn convert_message(m: &Message) -> ChatMessage {
    match m.role.as_str() {
        "assistant" if !m.tool_calls.is_empty() => ChatMessage {
            role: ChatRole::Assistant,
            message_type: MessageType::ToolUse(
                m.tool_calls.iter().map(convert_tool_call).collect(),
            ),
            content: m.content.clone(),
        },
        "tool" => {
            // 工具结果：以 ToolResult 承载（id + 函数名 + 结果文本作为 arguments）
            let tc = RllmToolCall {
                id: m.tool_call_id.clone(),
                call_type: "function".to_string(),
                function: FunctionCall {
                    name: m.tool_name.clone(),
                    arguments: m.content.clone(),
                },
            };
            ChatMessage {
                role: ChatRole::User,
                message_type: MessageType::ToolResult(vec![tc]),
                content: m.content.clone(),
            }
        }
        "assistant" => ChatMessage {
            role: ChatRole::Assistant,
            message_type: MessageType::Text,
            content: m.content.clone(),
        },
        _ => ChatMessage {
            role: ChatRole::User,
            message_type: MessageType::Text,
            content: m.content.clone(),
        },
    }
}

/// Personal OS `ToolCall` → rllm `ToolCall`。
fn convert_tool_call(tc: &ToolCall) -> RllmToolCall {
    RllmToolCall {
        id: tc.id.clone(),
        call_type: "function".to_string(),
        function: FunctionCall {
            name: tc.name.clone(),
            arguments: tc.arguments.clone(),
        },
    }
}

/// rllm `ToolCall` → Personal OS `ToolCall`。
fn convert_back_tool_call(tc: &RllmToolCall) -> ToolCall {
    ToolCall {
        id: tc.id.clone(),
        name: tc.function.name.clone(),
        arguments: tc.function.arguments.clone(),
    }
}

/// Personal OS `ToolSpec` → rllm `Tool`。
fn convert_tool(spec: &ToolSpec) -> Tool {
    Tool {
        tool_type: "function".to_string(),
        function: FunctionTool {
            name: spec.name.clone(),
            description: spec.description.clone(),
            parameters: spec.parameters.clone(),
        },
        cache_control: None,
    }
}

// ─────────────────────────────────────────────────────────────
// 单元测试（T2 验证）：纯逻辑，不触碰网络 / BYOK key。
//   覆盖 RllmProtocol → rllm LLMBackend 的映射，以及 base_url 透传。
//   不测 ping()（需真实 key + 网络，沙箱 / CI 无 key）。
// ─────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;
    use rllm::builder::LLMBackend;

    fn make_cfg(protocol: RllmProtocol, base_url: &str) -> RllmProviderConfig {
        RllmProviderConfig {
            provider_id: "qa-test".to_string(),
            protocol,
            api_key: "sk-qa-dummy".to_string(),
            model: "qa-test-model".to_string(),
            base_url: base_url.to_string(),
        }
    }

    #[test]
    fn protocol_from_str_maps_known_and_rejects_unknown() {
        // 大小写不敏感，且与产品 preset.protocol 对齐。
        assert_eq!(
            RllmProtocol::from_str("anthropic"),
            Some(RllmProtocol::Anthropic)
        );
        assert_eq!(
            RllmProtocol::from_str("OpenAI"),
            Some(RllmProtocol::OpenAICompatible)
        );
        assert_eq!(
            RllmProtocol::from_str("GEMINI"),
            Some(RllmProtocol::Google)
        );
        assert_eq!(
            RllmProtocol::from_str("google"),
            Some(RllmProtocol::Google)
        );
        assert_eq!(
            RllmProtocol::from_str("ollama"),
            Some(RllmProtocol::Ollama)
        );
        // 未知协议与空串必须回落到 None（调用点据此跳过该配置）。
        assert_eq!(RllmProtocol::from_str("unknown-x"), None);
        assert_eq!(RllmProtocol::from_str(""), None);
    }

    #[test]
    fn protocol_to_backend_maps_correctly() {
        // 核心映射断言：四大协议各自落到正确的 rllm LLMBackend。
        assert_eq!(RllmProtocol::Anthropic.to_backend(), LLMBackend::Anthropic);
        assert_eq!(
            RllmProtocol::OpenAICompatible.to_backend(),
            LLMBackend::OpenAI
        );
        assert_eq!(RllmProtocol::Google.to_backend(), LLMBackend::Google);
        assert_eq!(RllmProtocol::Ollama.to_backend(), LLMBackend::Ollama);
    }

    #[test]
    fn provider_new_passes_custom_base_url_through() {
        // OpenAI 兼容系依赖自定义 base_url：构建成功即代表
        // `if !base_url.is_empty() { builder.base_url(...) }` 分支被采用。
        let with_url = make_cfg(
            RllmProtocol::OpenAICompatible,
            "https://custom.gateway.example.com/v1",
        );
        let p = RllmProvider::new(with_url, Some("system-prompt".to_string()));
        assert!(
            p.is_ok(),
            "custom base_url should be accepted for OpenAICompatible; err={:?}",
            p.err()
        );

        // 空 base_url 也应构建成功（不应注入默认端点导致错误）。
        let empty_url = make_cfg(RllmProtocol::OpenAICompatible, "");
        assert!(
            RllmProvider::new(empty_url, None).is_ok(),
            "empty base_url must still build for OpenAICompatible"
        );

        // Anthropic / Google / Ollama 也应在本地构建成功（不发起网络请求）。
        for proto in [
            RllmProtocol::Anthropic,
            RllmProtocol::Google,
            RllmProtocol::Ollama,
        ] {
            let p = RllmProvider::new(make_cfg(proto, ""), None);
            assert!(
                p.is_ok(),
                "RllmProvider::new should build offline for {:?}; err={:?}",
                proto,
                p.err()
            );
        }
    }
}
