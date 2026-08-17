//! OS 钥匙串密钥存取（keyring crate）。
//!
//! 设计契约：
//! - API Key / app_secret 等敏感值存 OS 钥匙串（macOS Keychain /
//!   Windows Credential Manager / Linux Secret Service），settings 表 JSON 中
//!   只保留非敏感字段（provider / model / base_url / app_id）。
//! - **降级策略**：keyring 不可用（headless Linux、权限拒绝等）时读写均回退到
//!   settings 明文并记 `warn`，保证功能不中断；错误不外抛给业务路径。
//! - **读路径只做只读合并**（keyring 优先、settings JSON 明文兜底），不写库——
//!   保证单元测试不会产生真实钥匙串写入。存量明文的一体式迁移由
//!   [`migrate_legacy_secrets`] 在应用启动时执行。

use rusqlite::Connection;

/// keyring 服务名：与 tauri.conf.json 的 bundle identifier 保持一致。
const KEYRING_SERVICE: &str = "com.personal-os.desktop";

/// 测试构建（cargo test）下完全旁路钥匙串：单测不读写真实 OS 凭据，行为确定——
/// 读 → None（走 JSON 明文兜底）；写 → Err（走 settings 明文降级路径）；删 → Ok。
const KEYRING_BYPASSED: bool = cfg!(test);

/// AI Provider 的 API Key 条目名。
pub const KEY_PROVIDER_API_KEY: &str = "ai_provider.api_key";
/// 飞书 app_secret 条目名。
pub const KEY_FEISHU_APP_SECRET: &str = "feishu.app_secret";
/// 飞书事件订阅 encrypt_key 条目名。
pub const KEY_FEISHU_ENCRYPT_KEY: &str = "feishu.encrypt_key";
/// 飞书事件订阅 verification_token 条目名。
pub const KEY_FEISHU_VERIFICATION_TOKEN: &str = "feishu.verification_token";

/// 从钥匙串读取密钥。条目不存在 / keyring 不可用 / 空值均返回 None。
pub fn get_secret(entry: &str) -> Option<String> {
    if KEYRING_BYPASSED {
        return None;
    }
    let entry_obj = match keyring::Entry::new(KEYRING_SERVICE, entry) {
        Ok(e) => e,
        Err(e) => {
            log::warn!(
                "[secrets] keyring entry init failed: entry={} error={}",
                entry,
                e
            );
            return None;
        }
    };
    match entry_obj.get_password() {
        Ok(v) if !v.is_empty() => Some(v),
        Ok(_) => None,
        Err(keyring::Error::NoEntry) => None,
        Err(e) => {
            log::warn!("[secrets] keyring read failed: entry={} error={}", entry, e);
            None
        }
    }
}

/// 写入钥匙串；空值视为删除条目。
/// 失败返回 Err（调用方决定是否降级为 settings 明文）。
pub fn set_secret(entry: &str, value: &str) -> Result<(), String> {
    if KEYRING_BYPASSED {
        return Err("keyring bypassed in test build".to_string());
    }
    if value.is_empty() {
        return delete_secret(entry);
    }
    let entry_obj = keyring::Entry::new(KEYRING_SERVICE, entry)
        .map_err(|e| format!("keyring entry init failed: {e}"))?;
    entry_obj
        .set_password(value)
        .map_err(|e| format!("keyring write failed: {e}"))
}

/// 删除钥匙串条目；条目不存在视为成功（幂等）。
pub fn delete_secret(entry: &str) -> Result<(), String> {
    if KEYRING_BYPASSED {
        return Ok(());
    }
    let entry_obj = match keyring::Entry::new(KEYRING_SERVICE, entry) {
        Ok(e) => e,
        Err(e) => {
            log::warn!(
                "[secrets] keyring entry init failed: entry={} error={}",
                entry,
                e
            );
            return Ok(());
        }
    };
    match entry_obj.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => {
            log::warn!(
                "[secrets] keyring delete failed: entry={} error={}",
                entry,
                e
            );
            Err(format!("keyring delete failed: {e}"))
        }
    }
}

/// 读路径合并（纯只读）：keyring 优先，settings JSON 明文兜底（存量/降级场景）。
pub fn read_secret(entry: &str, json_fallback: &str) -> String {
    get_secret(entry).unwrap_or_else(|| json_fallback.to_string())
}

/// Option 版本的只读合并。
pub fn read_secret_opt(entry: &str, json_fallback: &Option<String>) -> Option<String> {
    get_secret(entry).or_else(|| json_fallback.clone())
}

/// 启动时一次性迁移：把 settings 表中遗留的明文密钥搬到钥匙串并原地脱敏。
///
/// 覆盖两个配置 JSON：
/// - `ai_provider_config`：`api_key`
/// - `feishu_app_config`：`app_secret` / `encrypt_key` / `verification_token`
///
/// keyring 写入失败时保留明文不动（下次启动重试），保证不丢密钥。
pub fn migrate_legacy_secrets(conn: &Connection) {
    migrate_json_secret(conn, "ai_provider_config", "api_key", KEY_PROVIDER_API_KEY);
    migrate_json_secret(
        conn,
        "feishu_app_config",
        "app_secret",
        KEY_FEISHU_APP_SECRET,
    );
    migrate_json_secret(
        conn,
        "feishu_app_config",
        "encrypt_key",
        KEY_FEISHU_ENCRYPT_KEY,
    );
    migrate_json_secret(
        conn,
        "feishu_app_config",
        "verification_token",
        KEY_FEISHU_VERIFICATION_TOKEN,
    );
}

/// 单字段迁移：settings JSON 中 `field` 为非空明文 → 写 keyring → JSON 置空。
/// keyring 写失败或字段本已为空时不动。幂等，可反复调用。
fn migrate_json_secret(conn: &Connection, setting_key: &str, field: &str, entry: &str) {
    let json: String = conn
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            rusqlite::params![setting_key],
            |r| r.get(0),
        )
        .unwrap_or_default();
    if json.is_empty() {
        return;
    }
    let mut value: serde_json::Value = match serde_json::from_str(&json) {
        Ok(v) => v,
        Err(_) => return,
    };
    let plaintext = value
        .get(field)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if plaintext.is_empty() {
        return;
    }
    if let Err(e) = set_secret(entry, &plaintext) {
        log::warn!(
            "[secrets] legacy migration skipped (keyring unavailable): entry={} error={}",
            entry,
            e
        );
        return;
    }
    // 写钥匙串成功后才脱敏 JSON，保证不丢密钥
    value[field] = serde_json::Value::String(String::new());
    let scrubbed = match serde_json::to_string(&value) {
        Ok(s) => s,
        Err(_) => return,
    };
    if let Err(e) = conn.execute(
        "UPDATE settings SET value=?1 WHERE key=?2",
        rusqlite::params![scrubbed, setting_key],
    ) {
        log::error!(
            "[secrets] legacy migration scrub failed: setting={} error={}",
            setting_key,
            e
        );
    } else {
        log::info!(
            "[secrets] migrated legacy plaintext secret to OS keyring: entry={}",
            entry
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL DEFAULT '')",
            [],
        )
        .unwrap();
        conn
    }

    /// 迁移逻辑：keyring 不可用的环境（CI/headless）下应保持明文不动、不报错。
    /// 本测试只验证「空配置 / 无字段 / 坏 JSON」三种短路路径不 panic、不改库。
    #[test]
    fn test_migrate_noop_on_empty_missing_corrupt() {
        let conn = setup_db();
        // 1) 完全没有配置行 → no-op
        migrate_legacy_secrets(&conn);
        let count: i32 = conn
            .query_row("SELECT COUNT(*) FROM settings", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);

        // 2) 配置存在但密钥字段本就为空 → 不改库
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('ai_provider_config', '{\"provider\":\"openai\",\"api_key\":\"\",\"model\":\"gpt-4o\",\"base_url\":\"\"}')",
            [],
        )
        .unwrap();
        migrate_legacy_secrets(&conn);
        let v: String = conn
            .query_row(
                "SELECT value FROM settings WHERE key='ai_provider_config'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(v.contains("\"provider\":\"openai\""));

        // 3) 坏 JSON → no-op
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('feishu_app_config', 'not-json')",
            [],
        )
        .unwrap();
        migrate_legacy_secrets(&conn);
        let v: String = conn
            .query_row(
                "SELECT value FROM settings WHERE key='feishu_app_config'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(v, "not-json");
    }

    /// 只读合并：测试构建下 keyring 完全旁路，恒返回 JSON 兜底值（行为确定）。
    #[test]
    fn test_read_secret_fallback() {
        assert_eq!(
            read_secret("ai_provider.api_key", "fallback-value"),
            "fallback-value"
        );
        assert_eq!(
            read_secret_opt("feishu.app_secret", &Some("fb".to_string())),
            Some("fb".to_string())
        );
        assert_eq!(read_secret_opt("feishu.app_secret", &None), None);
        // 旁路下写/删语义：写 → Err（调用方降级），删 → Ok（幂等）
        assert!(set_secret("ai_provider.api_key", "x").is_err());
        assert!(delete_secret("ai_provider.api_key").is_ok());
    }
}
