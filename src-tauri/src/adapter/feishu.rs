// 飞书开放平台 API Client：认证、消息发送、审批查询、文档读取。
//
// 设计原则：
// - 复用 reqwest::Client，不引入飞书官方 SDK（无 Rust SDK）
// - token 缓存 + 自动刷新（过期前 5 分钟刷新）
// - 错误信息包含飞书 API code + msg，便于排查
// - app_secret 不出现在日志中（仅记录可识别的脱敏信息）
//
// 调用流程：
//   1. 从 settings 表读取 `feishu_app_config` 反序列化为 FeishuConfig
//   2. FeishuClient::new() 构造客户端（30s 超时）
//   3. 各 API 方法内部自动获取/刷新 app_access_token，无需调用方关心
//
// 错误约定：返回 `Result<T, String>`，错误信息形如：
//   - `feishu config invalid: app_id or app_secret is empty`
//   - `feishu api error: code=99991661 msg=invalid app_id or app_secret`
//   - `feishu http error: 401 (body: ...)`
//
// 日志格式遵循项目惯例：`[feishu] 操作 key=value`（时间戳/级别由 logger 自动添加）。

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use std::time::Duration as StdDuration;

/// 飞书 API 请求超时（30 秒，避免挂死）。
const FEISHU_HTTP_TIMEOUT: StdDuration = StdDuration::from_secs(30);

/// 飞书开放平台 API 基础 URL。
const FEISHU_BASE_URL: &str = "https://open.feishu.cn";

/// token 提前刷新的缓冲时间（5 分钟），避免请求时 token 已过期。
const TOKEN_REFRESH_BUFFER: Duration = Duration::minutes(5);

// ═══════════════════════════════════════════════════════════
// 配置 / 数据结构
// ═══════════════════════════════════════════════════════════

/// 飞书应用配置：持久化到 settings 表的 `feishu_app_config` key。
///
/// 所有字段使用 `Option<String>` 以便支持空配置默认值（首次启动未配置时）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct FeishuConfig {
    /// 应用 app_id（飞书开放平台 → 应用详情页获取）
    #[serde(default)]
    pub app_id: Option<String>,
    /// 应用 app_secret（敏感字段，日志中需脱敏，不出现在错误信息中）
    #[serde(default)]
    pub app_secret: Option<String>,
    /// 事件订阅加密密钥（可选，仅事件回调使用）
    #[serde(default)]
    pub encrypt_key: Option<String>,
    /// 事件订阅验证 token（可选，仅事件回调使用）
    #[serde(default)]
    pub verification_token: Option<String>,
}

impl FeishuConfig {
    /// 检查配置是否有效：app_id 和 app_secret 均非空才算有效。
    ///
    /// 用于决定是否注册飞书 Agent 工具，以及 test_connection 前置校验。
    pub fn is_valid(&self) -> bool {
        self.app_id.as_ref().is_some_and(|s| !s.is_empty())
            && self.app_secret.as_ref().is_some_and(|s| !s.is_empty())
    }
}

/// 飞书审批实例（来自 `/open-apis/approval/v4/instances` 响应）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApprovalInstance {
    /// 审批实例 ID
    pub instance_id: String,
    /// 审批状态（PENDING / APPROVED / REJECTED / CANCELED 等）
    pub status: String,
    /// 表单数据（JSON 字符串）
    pub form: String,
    /// 创建时间（飞书返回的毫秒时间戳字符串）
    pub create_time: String,
    /// 审批人 open_id 列表（可能为空）
    #[serde(default)]
    pub approver_ids: Vec<String>,
}

// ═══════════════════════════════════════════════════════════
// FeishuClient
// ═══════════════════════════════════════════════════════════

/// 飞书 API Client：持有 reqwest::Client + app_access_token 缓存。
///
/// 生命周期：典型场景下随 AppState 长期存活，token 缓存可跨请求复用。
/// 多线程访问：本期实现为 `&mut self`，多线程包装在 U4 命令层（如 `Mutex<FeishuClient>`）。
pub struct FeishuClient {
    /// 复用的 HTTP 客户端（30s 超时）
    client: reqwest::Client,
    /// 缓存的 app_access_token
    app_access_token: Option<String>,
    /// token 过期时间（已减去 5 分钟缓冲，比较时直接 `now < expires_at` 即未过期）
    token_expires_at: Option<DateTime<Utc>>,
}

impl FeishuClient {
    /// 构造 FeishuClient：创建 30s 超时的 reqwest::Client，token 缓存为空。
    ///
    /// 返回 `Result` 以兜底 reqwest::Client 构建失败（极罕见，例如系统 TLS 初始化失败）。
    pub fn new() -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .timeout(FEISHU_HTTP_TIMEOUT)
            .build()
            .map_err(|e| format!("feishu http client build failed: {}", e))?;
        Ok(Self {
            client,
            app_access_token: None,
            token_expires_at: None,
        })
    }

    /// 获取 app_access_token：若缓存未过期则直接返回，否则刷新。
    ///
    /// 调用飞书内部接口 `POST /open-apis/auth/v3/app_access_token/internal`，
    /// 请求体 `{ app_id, app_secret }`，响应体 `{ code, msg, app_access_token, expire }`。
    /// `expire` 单位为秒；缓存过期时间 = `now + expire - 5min`（提前 5 分钟刷新）。
    pub async fn get_app_access_token(
        &mut self,
        config: &FeishuConfig,
    ) -> Result<String, String> {
        // 1. 检查缓存：token 存在且未过期（已减去 5 分钟缓冲）
        if let (Some(token), Some(exp)) = (&self.app_access_token, self.token_expires_at) {
            if Utc::now() < exp {
                return Ok(token.clone());
            }
        }

        // 2. 缓存无效：调用飞书 API 获取新 token
        if !config.is_valid() {
            return Err("feishu config invalid: app_id or app_secret is empty".to_string());
        }

        let url = format!(
            "{}/open-apis/auth/v3/app_access_token/internal",
            FEISHU_BASE_URL
        );
        let body = serde_json::json!({
            "app_id": config.app_id,
            "app_secret": config.app_secret,
        });

        log::info!("[feishu] get_app_access_token: start url={}", url);

        let resp = self
            .client
            .post(&url)
            .header("content-type", "application/json; charset=utf-8")
            .json(&body)
            .send()
            .await
            .map_err(|e| {
                log::error!(
                    "[feishu] get_app_access_token request failed: error={}",
                    e
                );
                format!("feishu token request failed: {}", e)
            })?;

        let resp_json: serde_json::Value = resp.json().await.map_err(|e| {
            log::error!(
                "[feishu] get_app_access_token response parse failed: error={}",
                e
            );
            format!("feishu token response parse failed: {}", e)
        })?;

        // 3. 业务码检查：code != 0 视为错误
        let code = resp_json
            .get("code")
            .and_then(|v| v.as_i64())
            .unwrap_or(-1);
        if code != 0 {
            let msg = resp_json
                .get("msg")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown error")
                .to_string();
            log::error!(
                "[feishu] get_app_access_token api error: code={} msg={}",
                code,
                msg
            );
            return Err(format!("feishu api error: code={} msg={}", code, msg));
        }

        // 4. 提取 token + expire，计算过期时间
        let token = resp_json
            .get("app_access_token")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "feishu token response missing app_access_token".to_string())?
            .to_string();
        let expire = resp_json
            .get("expire")
            .and_then(|v| v.as_i64())
            .unwrap_or(7200);
        let expires_at = Utc::now() + Duration::seconds(expire) - TOKEN_REFRESH_BUFFER;

        // 5. 更新缓存
        self.app_access_token = Some(token.clone());
        self.token_expires_at = Some(expires_at);

        log::info!(
            "[feishu] get_app_access_token success: expire={} expires_at={}",
            expire,
            expires_at.to_rfc3339()
        );

        Ok(token)
    }

    /// 发送消息到指定 receive_id（用户 open_id / 群 chat_id / 部门 department_id）。
    ///
    /// 调用 `POST /open-apis/im/v1/messages?receive_id_type={receive_id_type}`，
    /// 成功返回 `message_id`。
    pub async fn send_message(
        &mut self,
        config: &FeishuConfig,
        receive_id_type: &str,
        receive_id: &str,
        msg_type: &str,
        content: &str,
    ) -> Result<String, String> {
        let token = self.get_app_access_token(config).await?;
        let url = format!(
            "{}/open-apis/im/v1/messages?receive_id_type={}",
            FEISHU_BASE_URL, receive_id_type
        );
        let body = serde_json::json!({
            "receive_id": receive_id,
            "msg_type": msg_type,
            "content": content,
        });

        log::info!(
            "[feishu] send_message: start receive_id_type={} msg_type={}",
            receive_id_type,
            msg_type
        );

        let resp_json = self.do_post(&url, &token, body).await?;

        let message_id = resp_json
            .get("data")
            .and_then(|d| d.get("message_id"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                "feishu send_message response missing message_id".to_string()
            })?
            .to_string();

        log::info!(
            "[feishu] send_message success: receive_id={} message_id={}",
            receive_id,
            message_id
        );

        Ok(message_id)
    }

    /// 查询用户审批实例列表。
    ///
    /// 调用 `GET /open-apis/approval/v4/instances?user_id={user_id}&page_size={limit}`，
    /// 返回审批实例列表。`limit` 为 None 时默认 50。
    pub async fn list_approvals(
        &mut self,
        config: &FeishuConfig,
        user_id: &str,
        limit: Option<u32>,
    ) -> Result<Vec<ApprovalInstance>, String> {
        let token = self.get_app_access_token(config).await?;
        let page_size = limit.unwrap_or(50);
        let url = format!(
            "{}/open-apis/approval/v4/instances?user_id={}&page_size={}",
            FEISHU_BASE_URL, user_id, page_size
        );

        log::info!(
            "[feishu] list_approvals: start user_id={} page_size={}",
            user_id,
            page_size
        );

        let resp_json = self.do_get(&url, &token).await?;

        let instances = resp_json
            .get("data")
            .and_then(|d| d.get("instances"))
            .and_then(|v| v.as_array())
            .ok_or_else(|| "feishu list_approvals response missing instances".to_string())?;

        let parsed: Vec<ApprovalInstance> = instances
            .iter()
            .filter_map(parse_approval_instance)
            .collect();

        log::info!(
            "[feishu] list_approvals success: user_id={} count={}",
            user_id,
            parsed.len()
        );

        Ok(parsed)
    }

    /// 读取文档原始内容（纯文本）。
    ///
    /// 调用 `GET /open-apis/docx/v1/documents/{doc_token}/raw_content`，
    /// 返回文档内容字符串。
    pub async fn read_doc(
        &mut self,
        config: &FeishuConfig,
        doc_token: &str,
    ) -> Result<String, String> {
        let token = self.get_app_access_token(config).await?;
        let url = format!(
            "{}/open-apis/docx/v1/documents/{}/raw_content",
            FEISHU_BASE_URL, doc_token
        );

        log::info!("[feishu] read_doc: start doc_token={}", doc_token);

        let resp_json = self.do_get(&url, &token).await?;

        let content = resp_json
            .get("data")
            .and_then(|d| d.get("content"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| "feishu read_doc response missing content".to_string())?
            .to_string();

        log::info!(
            "[feishu] read_doc success: doc_token={} content_len={}",
            doc_token,
            content.len()
        );

        Ok(content)
    }

    /// 测试连接：验证 app_id/app_secret 有效性并返回租户名称。
    ///
    /// 静态方法（不需要已构造的 client），调用方传入配置即可。
    /// 流程：
    ///   1. 前置校验 config.is_valid()，无效则返回 "invalid app_id or app_secret"
    ///   2. 获取 app_access_token
    ///   3. 调用 `/open-apis/tenant/v2/tenant/query` 获取 tenant_name
    ///   4. 成功返回 `✅ 飞书连接成功（租户: {tenant_name}）`
    pub async fn test_connection(config: &FeishuConfig) -> Result<String, String> {
        if !config.is_valid() {
            return Err("invalid app_id or app_secret".to_string());
        }

        let mut client = Self::new()?;
        let token = client.get_app_access_token(config).await?;

        // 调用 tenant/v2/tenant/query 获取租户名称
        let url = format!("{}/open-apis/tenant/v2/tenant/query", FEISHU_BASE_URL);
        let resp_json = client.do_get(&url, &token).await?;

        let tenant_name = resp_json
            .get("data")
            .and_then(|d| d.get("tenant"))
            .and_then(|t| t.get("tenant_name"))
            .and_then(|v| v.as_str())
            .unwrap_or("(unknown tenant)")
            .to_string();

        log::info!(
            "[feishu] test_connection success: tenant_name={}",
            tenant_name
        );

        Ok(format!("✅ 飞书连接成功（租户: {}）", tenant_name))
    }

    // ═══════════════════════════════════════════════════════════
    // 私有 helper：DRY 复用 HTTP 调用样板
    // ═══════════════════════════════════════════════════════════

    /// 执行 GET 请求，自动添加 Authorization Bearer 头，统一解析响应。
    ///
    /// 返回飞书 API JSON 响应（已通过业务码检查）。
    async fn do_get(
        &self,
        url: &str,
        token: &str,
    ) -> Result<serde_json::Value, String> {
        let resp = self
            .client
            .get(url)
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| {
                log::error!("[feishu] do_get request failed: error={}", e);
                format!("feishu get request failed: {}", e)
            })?;

        self.parse_response(resp).await
    }

    /// 执行 POST 请求，自动添加 Authorization Bearer 头与 JSON body，统一解析响应。
    ///
    /// 返回飞书 API JSON 响应（已通过业务码检查）。
    async fn do_post(
        &self,
        url: &str,
        token: &str,
        body: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let resp = self
            .client
            .post(url)
            .bearer_auth(token)
            .header("content-type", "application/json; charset=utf-8")
            .json(&body)
            .send()
            .await
            .map_err(|e| {
                log::error!("[feishu] do_post request failed: error={}", e);
                format!("feishu post request failed: {}", e)
            })?;

        self.parse_response(resp).await
    }

    /// 解析响应：检查 HTTP 状态 + 解析 JSON + 提取业务码错误。
    ///
    /// 错误响应脱敏（Bearer token 不会出现在 body 中，但稳妥起见过滤一遍）。
    async fn parse_response(
        &self,
        resp: reqwest::Response,
    ) -> Result<serde_json::Value, String> {
        let status = resp.status();
        if !status.is_success() {
            let code = status.as_u16();
            let body_text = resp.text().await.unwrap_or_default();
            let base_msg = match code {
                401 => "invalid app_access_token",
                403 => "forbidden (check app permissions)",
                429 => "rate limit exceeded",
                _ => "http error",
            };
            // 脱敏 Bearer token（虽然 body 一般不含 token，但稳妥起见过滤）
            let redacted = redact_bearer(&body_text);
            let excerpt: String = redacted.chars().take(500).collect();
            log::error!(
                "[feishu] http status failed: code={} body_excerpt={}",
                code,
                excerpt
            );
            return Err(format!(
                "feishu {}: {} (body: {})",
                base_msg, code, excerpt
            ));
        }

        let resp_json: serde_json::Value = resp.json().await.map_err(|e| {
            log::error!("[feishu] response parse failed: error={}", e);
            format!("feishu response parse failed: {}", e)
        })?;

        // 业务码检查：code != 0 视为错误
        let biz_code = resp_json
            .get("code")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        if biz_code != 0 {
            let msg = resp_json
                .get("msg")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown error")
                .to_string();
            log::error!(
                "[feishu] api error: code={} msg={}",
                biz_code,
                msg
            );
            return Err(format!("feishu api error: code={} msg={}", biz_code, msg));
        }

        Ok(resp_json)
    }
}

impl Default for FeishuClient {
    /// 默认实现：构造一个空 token 缓存的客户端。
    ///
    /// 安全契约：不再使用 `.expect()` panic。reqwest::Client::builder 在常规环境下不会失败，
    /// 但万一失败（如系统 TLS 初始化异常），回退到 `reqwest::Client::new()`（无超时配置），
    /// 避免在 Default 路径上产生 panic。生产代码应优先使用 `FeishuClient::new()?` 处理错误。
    fn default() -> Self {
        match Self::new() {
            Ok(c) => c,
            Err(_) => Self {
                client: reqwest::Client::new(),
                app_access_token: None,
                token_expires_at: None,
            },
        }
    }
}

// ═══════════════════════════════════════════════════════════
// 辅助函数
// ═══════════════════════════════════════════════════════════

/// 从飞书 instances 数组项解析为 ApprovalInstance。
///
/// 缺失 instance_id 的项视为无效，返回 None（filter_map 自动跳过）。
fn parse_approval_instance(item: &serde_json::Value) -> Option<ApprovalInstance> {
    let instance_id = item
        .get("instance_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if instance_id.is_empty() {
        return None;
    }
    Some(ApprovalInstance {
        instance_id,
        status: item
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        form: item
            .get("form")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        create_time: item
            .get("create_time")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        approver_ids: item
            .get("approver_ids")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// 脱敏字符串中的 Bearer token（避免 token 泄漏到日志）。
///
/// 性能契约：正则使用 `OnceLock` 全局缓存，仅在首次调用时编译，避免每次错误响应重新编译。
fn redact_bearer(s: &str) -> String {
    static BEARER_RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = BEARER_RE.get_or_init(|| {
        regex::Regex::new(r"(?i)Bearer\s+\S+").expect("bearer redact regex is a constant pattern")
    });
    re.replace_all(s, "Bearer ***REDACTED***").to_string()
}

// ═══════════════════════════════════════════════════════════
// 单元测试
// ═══════════════════════════════════════════════════════════

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造默认全空配置。
    fn empty_config() -> FeishuConfig {
        FeishuConfig {
            app_id: None,
            app_secret: None,
            encrypt_key: None,
            verification_token: None,
        }
    }

    /// 构造有效配置（仅 app_id + app_secret）。
    fn valid_config() -> FeishuConfig {
        FeishuConfig {
            app_id: Some("cli_test_app_id".to_string()),
            app_secret: Some("test_app_secret_value".to_string()),
            encrypt_key: None,
            verification_token: None,
        }
    }

    // ─── FeishuConfig 测试 ───────────────────────────────

    /// FeishuConfig::default() 所有字段应为 None。
    #[test]
    fn test_feishu_config_default_all_none() {
        let cfg = FeishuConfig::default();
        assert!(cfg.app_id.is_none());
        assert!(cfg.app_secret.is_none());
        assert!(cfg.encrypt_key.is_none());
        assert!(cfg.verification_token.is_none());
    }

    /// is_valid() 边界：全空 → 无效。
    #[test]
    fn test_feishu_config_is_valid_all_none() {
        let cfg = empty_config();
        assert!(!cfg.is_valid());
    }

    /// is_valid() 边界：仅 app_id → 无效。
    #[test]
    fn test_feishu_config_is_valid_only_app_id() {
        let cfg = FeishuConfig {
            app_id: Some("app_xxx".to_string()),
            app_secret: None,
            ..empty_config()
        };
        assert!(!cfg.is_valid());
    }

    /// is_valid() 边界：仅 app_secret → 无效。
    #[test]
    fn test_feishu_config_is_valid_only_app_secret() {
        let cfg = FeishuConfig {
            app_id: None,
            app_secret: Some("secret_xxx".to_string()),
            ..empty_config()
        };
        assert!(!cfg.is_valid());
    }

    /// is_valid() 边界：app_id + app_secret 均有 → 有效。
    #[test]
    fn test_feishu_config_is_valid_both_present() {
        let cfg = valid_config();
        assert!(cfg.is_valid());
    }

    /// is_valid() 边界：空字符串视为无效（与 None 同等处理）。
    #[test]
    fn test_feishu_config_is_valid_empty_strings() {
        let cfg = FeishuConfig {
            app_id: Some(String::new()),
            app_secret: Some(String::new()),
            ..empty_config()
        };
        assert!(!cfg.is_valid());
    }

    /// FeishuConfig 序列化/反序列化往返应保持一致。
    #[test]
    fn test_feishu_config_serialize_roundtrip() {
        let cfg = valid_config();
        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: FeishuConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(cfg, parsed);
    }

    /// 反序列化全 null 的默认 JSON（settings 表默认值）应得到全 None 配置。
    #[test]
    fn test_feishu_config_deserialize_null_fields() {
        let json = r#"{"app_id":null,"app_secret":null,"encrypt_key":null,"verification_token":null}"#;
        let cfg: FeishuConfig = serde_json::from_str(json).unwrap();
        assert!(cfg.app_id.is_none());
        assert!(cfg.app_secret.is_none());
        assert!(!cfg.is_valid());
    }

    /// 反序列化缺失字段时应使用 serde default，不报错。
    #[test]
    fn test_feishu_config_deserialize_missing_fields() {
        let json = r#"{"app_id":"abc"}"#;
        let cfg: FeishuConfig = serde_json::from_str(json).unwrap();
        assert_eq!(cfg.app_id.as_deref(), Some("abc"));
        assert!(cfg.app_secret.is_none());
        assert!(!cfg.is_valid());
    }

    // ─── FeishuClient 默认状态测试 ───────────────────────

    /// FeishuClient::new() 默认状态：token 缓存为空。
    #[test]
    fn test_feishu_client_new_default_state() {
        let client = FeishuClient::new().unwrap();
        assert!(client.app_access_token.is_none());
        assert!(client.token_expires_at.is_none());
    }

    /// FeishuClient 实现 Default trait，行为与 new() 一致。
    #[test]
    fn test_feishu_client_default_impl() {
        let client = FeishuClient::default();
        assert!(client.app_access_token.is_none());
        assert!(client.token_expires_at.is_none());
    }

    // ─── token 缓存逻辑测试 ─────────────────────────────

    /// token 缓存未过期：get_app_access_token 直接返回缓存，不发 HTTP 请求。
    #[tokio::test]
    async fn test_token_cache_not_expired_returns_cached() {
        let mut client = FeishuClient::new().unwrap();
        // 模拟未过期的缓存 token
        client.app_access_token = Some("cached_token_xxx".to_string());
        client.token_expires_at = Some(Utc::now() + Duration::hours(1));

        let cfg = valid_config();
        let token = client.get_app_access_token(&cfg).await.unwrap();
        assert_eq!(token, "cached_token_xxx");
    }

    /// token 缓存已过期：get_app_access_token 应触发刷新逻辑。
    /// 通过传入无效配置避免真实 HTTP 请求，验证过期检查会触发刷新分支
    /// （刷新分支前置校验 is_valid，无效配置直接返回错误）。
    #[tokio::test]
    async fn test_token_cache_expired_triggers_refresh() {
        let mut client = FeishuClient::new().unwrap();
        // 模拟已过期的缓存 token
        client.app_access_token = Some("expired_token_xxx".to_string());
        client.token_expires_at = Some(Utc::now() - Duration::minutes(1));

        // 传入无效配置 → 触发刷新分支 → is_valid() false 直接返回错误
        let cfg = empty_config();
        let result = client.get_app_access_token(&cfg).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(
            err.contains("invalid"),
            "error should mention invalid config, got: {}",
            err
        );
    }

    /// token 缓存刚好处于边界（now == expires_at）：应视为过期，触发刷新。
    #[tokio::test]
    async fn test_token_cache_at_boundary_triggers_refresh() {
        let mut client = FeishuClient::new().unwrap();
        client.app_access_token = Some("boundary_token".to_string());
        // expires_at == now 视为过期（使用 < 而非 <=）
        client.token_expires_at = Some(Utc::now());

        let cfg = empty_config();
        let result = client.get_app_access_token(&cfg).await;
        assert!(result.is_err());
    }

    /// token 缓存为空时：应触发刷新逻辑（前置 is_valid 校验）。
    #[tokio::test]
    async fn test_token_cache_empty_triggers_refresh() {
        let mut client = FeishuClient::new().unwrap();
        // 不设置缓存（None）

        let cfg = empty_config();
        let result = client.get_app_access_token(&cfg).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("invalid"));
    }

    // ─── URL 构造测试 ───────────────────────────────────

    /// send_message URL：receive_id_type 作为 query 参数拼接。
    #[test]
    fn test_url_send_message_includes_receive_id_type() {
        let receive_id_type = "open_id";
        let url = format!(
            "{}/open-apis/im/v1/messages?receive_id_type={}",
            FEISHU_BASE_URL, receive_id_type
        );
        assert!(url.contains("receive_id_type=open_id"));
        assert!(url.contains("/open-apis/im/v1/messages"));
        assert!(url.starts_with("https://open.feishu.cn"));
    }

    /// read_doc URL：doc_token 作为路径参数拼接。
    #[test]
    fn test_url_read_doc_includes_doc_token() {
        let doc_token = "doxcnTest123456";
        let url = format!(
            "{}/open-apis/docx/v1/documents/{}/raw_content",
            FEISHU_BASE_URL, doc_token
        );
        assert!(url.contains(&format!("/documents/{}/raw_content", doc_token)));
        assert!(url.contains("/open-apis/docx/v1/"));
    }

    /// list_approvals URL：user_id + page_size 作为 query 参数拼接。
    #[test]
    fn test_url_list_approvals_includes_params() {
        let user_id = "ou_test_user_id";
        let limit = 20u32;
        let url = format!(
            "{}/open-apis/approval/v4/instances?user_id={}&page_size={}",
            FEISHU_BASE_URL, user_id, limit
        );
        assert!(url.contains("user_id=ou_test_user_id"));
        assert!(url.contains("page_size=20"));
        assert!(url.contains("/open-apis/approval/v4/instances"));
    }

    /// get_app_access_token URL：固定路径。
    #[test]
    fn test_url_get_token_internal() {
        let url = format!(
            "{}/open-apis/auth/v3/app_access_token/internal",
            FEISHU_BASE_URL
        );
        assert_eq!(
            url,
            "https://open.feishu.cn/open-apis/auth/v3/app_access_token/internal"
        );
    }

    /// test_connection 调用的 tenant query URL：固定路径。
    #[test]
    fn test_url_tenant_query() {
        let url = format!("{}/open-apis/tenant/v2/tenant/query", FEISHU_BASE_URL);
        assert_eq!(
            url,
            "https://open.feishu.cn/open-apis/tenant/v2/tenant/query"
        );
    }

    // ─── 错误响应解析测试 ────────────────────────────────

    /// 错误响应：code != 0 时应识别为错误，提取 msg。
    #[test]
    fn test_extract_error_message_from_response() {
        let err_resp = serde_json::json!({
            "code": 99991661,
            "msg": "invalid app_id or app_secret"
        });
        let code = err_resp.get("code").and_then(|v| v.as_i64()).unwrap_or(-1);
        let msg = err_resp
            .get("msg")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        assert_eq!(code, 99991661);
        assert_eq!(msg, "invalid app_id or app_secret");
        assert!(code != 0, "non-zero code should be treated as error");
    }

    /// 成功响应：code == 0 + app_access_token 字段。
    #[test]
    fn test_extract_success_response() {
        let ok_resp = serde_json::json!({
            "code": 0,
            "msg": "ok",
            "app_access_token": "t-xxx",
            "expire": 7200
        });
        let code = ok_resp.get("code").and_then(|v| v.as_i64()).unwrap_or(-1);
        assert_eq!(code, 0);
        let token = ok_resp
            .get("app_access_token")
            .and_then(|v| v.as_str())
            .unwrap();
        assert_eq!(token, "t-xxx");
    }

    /// send_message 响应：提取 data.message_id。
    #[test]
    fn test_extract_message_id_from_send_message_response() {
        let resp = serde_json::json!({
            "code": 0,
            "msg": "success",
            "data": {
                "message_id": "om_dc13264520392913993dd051dba21dcf"
            }
        });
        let message_id = resp
            .get("data")
            .and_then(|d| d.get("message_id"))
            .and_then(|v| v.as_str())
            .unwrap();
        assert_eq!(message_id, "om_dc13264520392913993dd051dba21dcf");
    }

    /// list_approvals 响应：提取 instances 数组并反序列化为 ApprovalInstance。
    #[test]
    fn test_extract_instances_from_list_approvals_response() {
        let resp = serde_json::json!({
            "code": 0,
            "msg": "success",
            "data": {
                "instances": [
                    {
                        "instance_id": "inst_001",
                        "status": "PENDING",
                        "form": "{\"field\":\"value\"}",
                        "create_time": "1700000000000",
                        "approver_ids": ["ou_a", "ou_b"]
                    },
                    {
                        "instance_id": "inst_002",
                        "status": "APPROVED",
                        "form": "",
                        "create_time": "1700000001000"
                    }
                ]
            }
        });
        let instances = resp
            .get("data")
            .and_then(|d| d.get("instances"))
            .and_then(|v| v.as_array())
            .unwrap();
        assert_eq!(instances.len(), 2);

        let parsed: Vec<ApprovalInstance> = instances
            .iter()
            .filter_map(parse_approval_instance)
            .collect();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].instance_id, "inst_001");
        assert_eq!(parsed[0].status, "PENDING");
        assert_eq!(parsed[0].approver_ids, vec!["ou_a".to_string(), "ou_b".to_string()]);
        assert_eq!(parsed[1].instance_id, "inst_002");
        assert!(parsed[1].approver_ids.is_empty());
    }

    /// parse_approval_instance：instance_id 缺失的项应被过滤掉。
    #[test]
    fn test_parse_approval_instance_skips_empty_id() {
        let items = [
            serde_json::json!({ "instance_id": "inst_1", "status": "PENDING" }),
            serde_json::json!({ "instance_id": "", "status": "PENDING" }),
            serde_json::json!({ "status": "PENDING" }), // 无 instance_id 字段
        ];
        let parsed: Vec<ApprovalInstance> =
            items.iter().filter_map(parse_approval_instance).collect();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].instance_id, "inst_1");
    }

    /// ApprovalInstance 序列化/反序列化往返。
    #[test]
    fn test_approval_instance_serialize_roundtrip() {
        let inst = ApprovalInstance {
            instance_id: "inst_test".to_string(),
            status: "PENDING".to_string(),
            form: "{}".to_string(),
            create_time: "1700000000000".to_string(),
            approver_ids: vec!["ou_a".to_string()],
        };
        let json = serde_json::to_string(&inst).unwrap();
        let parsed: ApprovalInstance = serde_json::from_str(&json).unwrap();
        assert_eq!(inst, parsed);
    }

    // ─── 脱敏函数测试 ───────────────────────────────────

    /// redact_bearer 应过滤 Bearer token，避免泄漏到日志。
    #[test]
    fn test_redact_bearer() {
        let s = "Authorization: Bearer t-abc123def456";
        let redacted = redact_bearer(s);
        assert!(redacted.contains("Bearer ***REDACTED***"));
        assert!(!redacted.contains("t-abc123def456"));
    }

    /// redact_bearer 大小写不敏感。
    #[test]
    fn test_redact_bearer_case_insensitive() {
        let s = "bearer xyz123";
        let redacted = redact_bearer(s);
        assert!(redacted.contains("Bearer ***REDACTED***"));
    }

    // ─── 真实 API 集成测试（需真实凭证，CI 跳过） ──────────

    /// 真实飞书 API 测试：test_connection
    /// 运行方式：
    ///   $env:FEISHU_APP_ID="cli_xxx"; $env:FEISHU_APP_SECRET="xxx"
    ///   cargo test --lib adapter::feishu::tests::test_connection_real -- --ignored
    #[tokio::test]
    #[ignore]
    async fn test_connection_real() {
        let config = FeishuConfig {
            app_id: std::env::var("FEISHU_APP_ID").ok(),
            app_secret: std::env::var("FEISHU_APP_SECRET").ok(),
            ..Default::default()
        };
        let result = FeishuClient::test_connection(&config).await;
        assert!(result.is_ok(), "test_connection failed: {:?}", result.err());
        let msg = result.unwrap();
        assert!(msg.contains("租户"), "expected tenant info in: {}", msg);
    }

    /// 真实飞书 API 测试：send_message
    /// 运行方式：
    ///   $env:FEISHU_APP_ID="cli_xxx"; $env:FEISHU_APP_SECRET="xxx"
    ///   $env:FEISHU_RECEIVE_ID="ou_xxx"; $env:FEISHU_RECEIVE_ID_TYPE="open_id"
    ///   cargo test --lib adapter::feishu::tests::test_send_message_real -- --ignored
    #[tokio::test]
    #[ignore]
    async fn test_send_message_real() {
        let config = FeishuConfig {
            app_id: std::env::var("FEISHU_APP_ID").ok(),
            app_secret: std::env::var("FEISHU_APP_SECRET").ok(),
            ..Default::default()
        };
        let receive_id = std::env::var("FEISHU_RECEIVE_ID")
            .expect("FEISHU_RECEIVE_ID must be set");
        let receive_id_type = std::env::var("FEISHU_RECEIVE_ID_TYPE")
            .unwrap_or_else(|_| "open_id".to_string());

        let mut client = FeishuClient::new().unwrap();
        // 飞书文本消息 content 格式：{"text":"消息内容"}
        let content = r#"{"text":"hello from personal-os test"}"#;
        let result = client
            .send_message(&config, &receive_id_type, &receive_id, "text", content)
            .await;
        assert!(result.is_ok(), "send_message failed: {:?}", result.err());
    }

    /// 真实飞书 API 测试：read_doc
    /// 运行方式：
    ///   $env:FEISHU_APP_ID="cli_xxx"; $env:FEISHU_APP_SECRET="xxx"
    ///   $env:FEISHU_DOC_TOKEN="doxcnxxx"
    ///   cargo test --lib adapter::feishu::tests::test_read_doc_real -- --ignored
    #[tokio::test]
    #[ignore]
    async fn test_read_doc_real() {
        let config = FeishuConfig {
            app_id: std::env::var("FEISHU_APP_ID").ok(),
            app_secret: std::env::var("FEISHU_APP_SECRET").ok(),
            ..Default::default()
        };
        let doc_token = std::env::var("FEISHU_DOC_TOKEN")
            .expect("FEISHU_DOC_TOKEN must be set");

        let mut client = FeishuClient::new().unwrap();
        let result = client.read_doc(&config, &doc_token).await;
        assert!(result.is_ok(), "read_doc failed: {:?}", result.err());
    }

    /// 真实飞书 API 测试：list_approvals
    /// 运行方式：
    ///   $env:FEISHU_APP_ID="cli_xxx"; $env:FEISHU_APP_SECRET="xxx"
    ///   $env:FEISHU_USER_ID="ou_xxx"
    ///   cargo test --lib adapter::feishu::tests::test_list_approvals_real -- --ignored
    #[tokio::test]
    #[ignore]
    async fn test_list_approvals_real() {
        let config = FeishuConfig {
            app_id: std::env::var("FEISHU_APP_ID").ok(),
            app_secret: std::env::var("FEISHU_APP_SECRET").ok(),
            ..Default::default()
        };
        let user_id = std::env::var("FEISHU_USER_ID")
            .expect("FEISHU_USER_ID must be set");

        let mut client = FeishuClient::new().unwrap();
        let result = client.list_approvals(&config, &user_id, Some(10)).await;
        assert!(result.is_ok(), "list_approvals failed: {:?}", result.err());
    }
}
