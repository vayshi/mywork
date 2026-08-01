// AI 适配层。
//
// 设计原则：
// - 完全移除 CLI 子系统（Claude/Codex/OpenCode/Gemini CLI），统一走 HTTP Provider
// - rllm 1.1 统一 LLM 适配层：抹平 Anthropic / OpenAI 兼容 / Google / Ollama 协议差异
// - feishu 模块：飞书开放平台 SDK（消息/审批/云文档）
// - ProviderPreset：静态供应商预设列表，供设置页下拉框使用

// U4 命令层将引用 feishu 模块；当前 U3 仅注册基础设施，临时抑制 dead_code 警告。
#[allow(dead_code)]
pub mod feishu;

// T2：统一 LLM 适配层（rllm 1.1）。
pub mod rllm_provider;

// U4 命令层将通过 `adapter::FeishuConfig` 等路径访问，预先 re-export 以稳定公共 API。
#[allow(unused_imports)]
pub use feishu::{FeishuClient, FeishuConfig};
pub use rllm_provider::{RllmProtocol, RllmProvider, RllmProviderConfig};

// ═════════════ Provider 预设（供设置页下拉框使用）═════════════
// 数据来源：cc-switch 项目（https://github.com/farion1231/cc-switch）+ 主流厂商官方文档
// 精选主流供应商，覆盖国际 + 国内主流，供前端选择后自动带出 base_url 和模型列表。

use serde::Serialize;

/// Provider 预设项：包含供应商元信息 + 默认 base_url + 推荐模型列表。
#[derive(Debug, Clone, Serialize)]
pub struct ProviderPreset {
    /// 供应商 ID（如 "anthropic"、"openai"）
    pub id: String,
    /// 显示名称（如 "Anthropic (Claude)"）
    pub name: String,
    /// API 协议类型：anthropic / openai / gemini
    pub protocol: String,
    /// 默认 base_url
    pub base_url: String,
    /// 申请 API Key 的网址
    pub api_key_url: String,
    /// 推荐模型列表
    pub models: Vec<String>,
}

/// 返回所有预置供应商列表（静态数据，编译期常量）。
/// 模型列表来源：cc-switch 项目（https://github.com/farion1231/cc-switch）2026-07 最新数据。
pub fn list_provider_presets() -> Vec<ProviderPreset> {
    vec![
        ProviderPreset {
            id: "anthropic".into(),
            name: "Anthropic (Claude)".into(),
            protocol: "anthropic".into(),
            base_url: "https://api.anthropic.com".into(),
            api_key_url: "https://console.anthropic.com/account/keys".into(),
            models: vec![
                "claude-sonnet-5".into(),
                "claude-opus-4-8".into(),
                "claude-haiku-4-5-20251001".into(),
            ],
        },
        ProviderPreset {
            id: "openai".into(),
            name: "OpenAI (GPT)".into(),
            protocol: "openai".into(),
            base_url: "https://api.openai.com/v1".into(),
            api_key_url: "https://platform.openai.com/api-keys".into(),
            models: vec![
                "gpt-5.5".into(),
                "gpt-5.4-mini".into(),
                "o3".into(),
                "o4-mini".into(),
            ],
        },
        ProviderPreset {
            id: "gemini".into(),
            name: "Google Gemini".into(),
            protocol: "gemini".into(),
            base_url: "https://generativelanguage.googleapis.com".into(),
            api_key_url: "https://aistudio.google.com/app/apikey".into(),
            models: vec![
                "gemini-3.5-flash".into(),
                "gemini-3.5-pro".into(),
                "gemini-2.5-flash".into(),
            ],
        },
        ProviderPreset {
            id: "deepseek".into(),
            name: "DeepSeek (深度求索)".into(),
            protocol: "openai".into(),
            base_url: "https://api.deepseek.com".into(),
            api_key_url: "https://platform.deepseek.com/api_keys".into(),
            models: vec!["deepseek-v4-pro".into(), "deepseek-v4-flash".into()],
        },
        ProviderPreset {
            id: "xai".into(),
            name: "xAI (Grok)".into(),
            protocol: "openai".into(),
            base_url: "https://api.x.ai/v1".into(),
            api_key_url: "https://console.x.ai".into(),
            models: vec!["grok-4".into(), "grok-4-mini".into(), "grok-3".into()],
        },
        ProviderPreset {
            id: "mistral".into(),
            name: "Mistral AI".into(),
            protocol: "openai".into(),
            base_url: "https://api.mistral.ai/v1".into(),
            api_key_url: "https://console.mistral.ai/api-keys".into(),
            models: vec![
                "mistral-large-2".into(),
                "codestral-2".into(),
                "mistral-small-3".into(),
            ],
        },
        ProviderPreset {
            id: "groq".into(),
            name: "Groq (高速推理)".into(),
            protocol: "openai".into(),
            base_url: "https://api.groq.com/openai/v1".into(),
            api_key_url: "https://console.groq.com/keys".into(),
            models: vec![
                "llama-4-scout-17b-16e-instruct".into(),
                "llama-4-maverick-17b-128e-instruct".into(),
                "qwen-3-235b-a22b".into(),
            ],
        },
        ProviderPreset {
            id: "zhipu".into(),
            name: "智谱 GLM".into(),
            protocol: "openai".into(),
            base_url: "https://open.bigmodel.cn/api/paas/v4".into(),
            api_key_url: "https://open.bigmodel.cn/usercenter/apikeys".into(),
            models: vec!["glm-5.1".into(), "glm-5-flash".into(), "glm-4-air".into()],
        },
        ProviderPreset {
            id: "moonshot".into(),
            name: "月之暗面 (Kimi)".into(),
            protocol: "openai".into(),
            base_url: "https://api.moonshot.cn/v1".into(),
            api_key_url: "https://platform.moonshot.cn/console/api-keys".into(),
            models: vec![
                "kimi-k2.7-code".into(),
                "kimi-k2.5".into(),
                "moonshot-v1-128k".into(),
            ],
        },
        ProviderPreset {
            id: "qwen".into(),
            name: "阿里通义千问 (DashScope)".into(),
            protocol: "openai".into(),
            base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1".into(),
            api_key_url: "https://bailian.console.aliyun.com/#/api-key".into(),
            models: vec![
                "qwen3-coder-plus".into(),
                "qwen3-235b-a22b".into(),
                "qwen-max".into(),
            ],
        },
        ProviderPreset {
            id: "volcengine".into(),
            name: "火山引擎 (豆包)".into(),
            protocol: "openai".into(),
            base_url: "https://ark.cn-beijing.volces.com/api/v3".into(),
            api_key_url: "https://console.volcengine.com/ark/region:ark+cn-beijing/apiKey".into(),
            models: vec![
                "doubao-seed-1-6-251015".into(),
                "doubao-seed-1-6-flash-250828".into(),
                "doubao-seed-1-6-thinking-250715".into(),
            ],
        },
        ProviderPreset {
            id: "siliconflow".into(),
            name: "硅基流动 (SiliconFlow)".into(),
            protocol: "openai".into(),
            base_url: "https://api.siliconflow.cn/v1".into(),
            api_key_url: "https://cloud.siliconflow.cn/account/ak".into(),
            models: vec![
                "Pro/MiniMaxAI/MiniMax-M2.7".into(),
                "deepseek-ai/DeepSeek-V4-Pro".into(),
                "Qwen/Qwen3-235B-A22B".into(),
            ],
        },
        ProviderPreset {
            id: "minimax".into(),
            name: "MiniMax".into(),
            protocol: "openai".into(),
            base_url: "https://api.minimax.chat/v1".into(),
            api_key_url:
                "https://platform.minimaxi.com/user-center/basic-information/interface-key".into(),
            models: vec!["MiniMax-M2.7".into(), "MiniMax-Text-01".into()],
        },
        ProviderPreset {
            id: "openrouter".into(),
            name: "OpenRouter (聚合网关)".into(),
            protocol: "openai".into(),
            base_url: "https://openrouter.ai/api/v1".into(),
            api_key_url: "https://openrouter.ai/keys".into(),
            models: vec![
                "anthropic/claude-sonnet-5".into(),
                "openai/gpt-5.5".into(),
                "google/gemini-3.5-flash".into(),
            ],
        },
    ]
}
