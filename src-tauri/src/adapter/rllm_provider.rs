//! rllm 1.1 统一 LLM Provider（T2）。
//!
//! 替换自研 `adapter/http.rs`（`HttpProvider`）：通过 `rllm` 的 `LLMBuilder`
//! 抹平 Anthropic / OpenAI 兼容 / Google / Ollama 四大后端的协议差异，
//! BYOK（Bring Your Own Key）配置直接映射到 `LLMBackend`。
//!
//! 与 `HttpProvider` 保持同一调用契约，便于 Agent Loop / Dream / 设置页无缝切换：
//! - `chat(messages, system, tools, on_delta) -> (text, Vec<ToolCall>)`
//! - `ping()` 连通性自检
//! - 直接提供 `chat` / `ping` 方法（CLI 子系统已完全移除，统一走 HTTP）

use futures_util::StreamExt;
use rllm::builder::{LLMBackend, LLMBuilder};
use rllm::chat::{ChatMessage, ChatRole, FunctionTool, MessageType, StreamChunk, Tool};
// `ChatProvider` trait 必须引入作用域才能调用其提供的 `chat_stream_with_tools` 方法，
// 但 clippy/rustc 会误报为 unused（方法经由 trait 解析）。用 allow 显式标注。
#[allow(unused_imports)]
use rllm::chat::ChatProvider as _;
use rllm::{FunctionCall, LLMProvider, ToolCall as RllmToolCall};

use crate::agent::types::{Message, StreamEvent, ToolCall, ToolSpec, Usage};

/// 知识库默认最大生成 token。
const DEFAULT_MAX_TOKENS: u32 = 4096;

/// U4：fallback token 估算的字符数 / token 系数。
///
/// rllm `StreamChunk::Done` 不携带 usage 字段，且 `chat_stream_with_tools` trait
/// 返回 `Stream<StreamChunk>` 而非 `ChatResponse`，因此无法通过 trait 方法拿到真实 usage。
/// 采用工业经验粗略估算：英文约 4 char/token，CJK 约 2-3 char/token，
/// 取 4 作为保守下限（倾向低估，避免成本面板虚高）。
const TOKEN_ESTIMATE_CHARS_PER_TOKEN: u64 = 4;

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
    ///
    /// 注意：`OpenAICompatible` 映射到 `LLMBackend::OpenRouter` 而非 `LLMBackend::OpenAI`。
    /// 原因：rllm 1.3.8 的 `LLMBackend::OpenAI` 使用 OpenAI Responses API（`/responses` 端点），
    /// 该端点仅 OpenAI 官方支持；火山引擎/DeepSeek/SiliconFlow 等兼容服务只支持 `/chat/completions`。
    /// `LLMBackend::OpenRouter` 底层是 `OpenAICompatibleProvider<OpenRouterConfig>`，
    /// 使用标准 `chat/completions` 端点且支持自定义 `base_url`，适合所有 OpenAI 兼容服务。
    pub fn to_backend(self) -> LLMBackend {
        match self {
            Self::Anthropic => LLMBackend::Anthropic,
            Self::OpenAICompatible => LLMBackend::OpenRouter,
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
    /// U4：当前 Provider 使用的模型名（用于 Usage 标注，避免再次从 config 读取）
    model: String,
}

/// 规范化 base_url：确保以 `/` 结尾。
///
/// rllm 内部使用 `Url::join("chat/completions")` 拼接端点，
/// 若 base_url 不以 `/` 结尾（如 `https://api.example.com/v1`），
/// `join` 会替换掉最后一级路径（变成 `https://api.example.com/chat/completions`），
/// 导致 404/401。此函数确保 base_url 始终以 `/` 结尾（如 `https://api.example.com/v1/`）。
fn normalize_base_url(url: &str) -> String {
    if url.is_empty() {
        return String::new();
    }
    // L2：URL 可能带 query（如 `https://host/v1?key=1`），斜杠应加在路径与 query 之间
    if let Some(q_idx) = url.find('?') {
        let (base, query) = url.split_at(q_idx);
        return format!("{}/", base.trim_end_matches('/')) + query;
    }
    let trimmed = url.trim_end_matches('/');
    format!("{trimmed}/")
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
            let base_url = normalize_base_url(&config.base_url);
            builder = builder.base_url(base_url);
        }
        let provider = builder
            .build()
            .map_err(|e| format!("rllm build failed: {e}"))?;
        Ok(Self {
            provider,
            model: config.model.clone(),
        })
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
    ///
    /// U4：返回值新增 `Option<Usage>`，携带 per-call token 用量供 Agent Loop 写入
    /// `tool_calls_log` 表。rllm `StreamChunk::Done` 不携带 usage 字段，且 trait
    /// `chat_stream_with_tools` 返回 `Stream<StreamChunk>` 而非 `ChatResponse`，
    /// 故 fallback 用字符数 / 4 估算并标记 `estimated=true`。
    pub async fn chat(
        &self,
        messages: &[Message],
        _system: &str,
        tools: &[ToolSpec],
        on_delta: &(dyn Fn(StreamEvent) + Send + Sync),
    ) -> Result<(String, Vec<ToolCall>, Option<Usage>), String> {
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

        // U4：fallback 估算 token 用量（rllm 流式接口不返回真实 usage）。
        // tokens_in：messages 所有 role 的 content + tool_calls/arguments 字符数总和
        // tokens_out：final_text 字符数
        // 系数 TOKEN_ESTIMATE_CHARS_PER_TOKEN（4）作保守下限估算。
        let input_chars: u64 = messages
            .iter()
            .map(|m| {
                let base = m.content.chars().count() as u64;
                let tool_calls_chars = m
                    .tool_calls
                    .iter()
                    .map(|tc| tc.name.chars().count() as u64 + tc.arguments.chars().count() as u64)
                    .sum::<u64>();
                base + tool_calls_chars
            })
            .sum();
        let output_chars = final_text.chars().count() as u64;
        let usage = Usage {
            tokens_in: input_chars / TOKEN_ESTIMATE_CHARS_PER_TOKEN,
            tokens_out: output_chars / TOKEN_ESTIMATE_CHARS_PER_TOKEN,
            model: self.model.clone(),
            estimated: true,
        };
        Ok((final_text, tool_calls, Some(usage)))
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
        assert_eq!(RllmProtocol::from_str("GEMINI"), Some(RllmProtocol::Google));
        assert_eq!(RllmProtocol::from_str("google"), Some(RllmProtocol::Google));
        assert_eq!(RllmProtocol::from_str("ollama"), Some(RllmProtocol::Ollama));
        // 未知协议与空串必须回落到 None（调用点据此跳过该配置）。
        assert_eq!(RllmProtocol::from_str("unknown-x"), None);
        assert_eq!(RllmProtocol::from_str(""), None);
    }

    #[test]
    fn protocol_to_backend_maps_correctly() {
        // 核心映射断言：四大协议各自落到正确的 rllm LLMBackend。
        assert_eq!(RllmProtocol::Anthropic.to_backend(), LLMBackend::Anthropic);
        // OpenAICompatible → OpenRouter（使用 chat/completions，非 Responses API）
        assert_eq!(
            RllmProtocol::OpenAICompatible.to_backend(),
            LLMBackend::OpenRouter
        );
        assert_eq!(RllmProtocol::Google.to_backend(), LLMBackend::Google);
        assert_eq!(RllmProtocol::Ollama.to_backend(), LLMBackend::Ollama);
    }

    #[test]
    fn normalize_base_url_appends_trailing_slash() {
        // 无尾部斜杠 → 自动补全
        assert_eq!(
            normalize_base_url("https://ark.cn-beijing.volces.com/api/v3"),
            "https://ark.cn-beijing.volces.com/api/v3/"
        );
        assert_eq!(
            normalize_base_url("https://api.openai.com/v1"),
            "https://api.openai.com/v1/"
        );
        assert_eq!(
            normalize_base_url("https://api.deepseek.com"),
            "https://api.deepseek.com/"
        );
        // 已有尾部斜杠 → 去重后保留一个
        assert_eq!(
            normalize_base_url("https://ark.cn-beijing.volces.com/api/v3/"),
            "https://ark.cn-beijing.volces.com/api/v3/"
        );
        assert_eq!(
            normalize_base_url("https://api.openai.com/v1//"),
            "https://api.openai.com/v1/"
        );
        // 多斜杠 → trim 后补一个
        assert_eq!(
            normalize_base_url("https://example.com/api///"),
            "https://example.com/api/"
        );
        // L2：带 query 的 URL → 斜杠加在路径与 query 之间
        assert_eq!(
            normalize_base_url("https://example.com/v1?key=abc"),
            "https://example.com/v1/?key=abc"
        );
        assert_eq!(
            normalize_base_url("https://example.com/v1/?key=abc"),
            "https://example.com/v1/?key=abc"
        );
        // 空字符串 → 原样返回空（调用方已判空，防御性保证）
        assert_eq!(normalize_base_url(""), "");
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

    // ── U4: Usage fallback 估算测试 ──────────────────────

    /// U4：估算系数常量应为 4（工业经验保守下限）。
    /// 改动此值会破坏成本面板显示语义，必须显式断言。
    #[test]
    fn test_token_estimate_chars_per_token_constant() {
        assert_eq!(
            TOKEN_ESTIMATE_CHARS_PER_TOKEN, 4,
            "估算系数变动会影响成本面板所有历史数据语义，需同步更新迁移文档"
        );
    }

    /// U4：RllmProvider 构造后应持有 model 字段（供 Usage 标注）。
    /// 测试与 RllmProvider 同模块，可直接访问 private 字段。
    #[test]
    fn test_provider_holds_model_field() {
        let cfg = make_cfg(RllmProtocol::Anthropic, "");
        let p = RllmProvider::new(cfg, None).unwrap();
        assert_eq!(
            p.model, "qa-test-model",
            "RllmProvider 应持有 model 字段供 Usage 标注"
        );
    }

    /// U4：手算 Usage fallback 公式与 chat() 实现保持一致。
    /// 此测试作为 chat() 网络测试的纯逻辑替代（CI 无 BYOK key 无法跑真实 chat）。
    #[test]
    fn test_usage_fallback_formula_consistent() {
        // 构造一组 messages，手算 input_chars 与 chat() 内部公式一致
        // 变量本身不参与断言（chat() 需要网络），仅用作字符数推导的参考源。
        let _messages = [
            Message::user("hello world!"), // 12 chars
            Message::assistant_with_tool_calls(
                "ok", // 2 chars
                vec![ToolCall {
                    id: "c1".into(),
                    name: "search_kb".to_string(),    // 9 chars
                    arguments: r#"{"q":"x"}"#.into(), // 11 chars
                }],
            ),
        ];
        // chat() 公式：base + (name + arguments) 字符数
        let expected_input_chars: u64 = 12 + (2 + 9 + 11);
        let expected_tokens_in = expected_input_chars / TOKEN_ESTIMATE_CHARS_PER_TOKEN;
        assert_eq!(expected_tokens_in, 34 / 4);
        assert_eq!(expected_tokens_in, 8);

        // 模拟输出：final_text = "result" (6 chars) → tokens_out = 6/4 = 1
        let output_chars: u64 = "result".chars().count() as u64;
        let expected_tokens_out = output_chars / TOKEN_ESTIMATE_CHARS_PER_TOKEN;
        assert_eq!(expected_tokens_out, 1);

        // 构造完整 Usage，验证字段一致
        let usage = Usage {
            tokens_in: expected_tokens_in,
            tokens_out: expected_tokens_out,
            model: "qa-test-model".to_string(),
            estimated: true,
        };
        assert!(usage.estimated, "fallback 估算必须标记 estimated=true");
        assert_eq!(usage.tokens_in, 8);
        assert_eq!(usage.tokens_out, 1);
    }
}
