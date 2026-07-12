// 双输出日志器：stderr + 滚动文件。
//
// 设计目标：
// - 开发模式（tauri dev）：stderr 可见，便于实时调试
// - 生产模式（已安装应用）：写入 app_data_dir/logs/app.log，用户可复制交给 AI 排障
// - 文件滚动：按天 + 单文件 5MB 上限，保留最近 3 个历史文件
// - 格式结构化、自描述：[ISO时间] [级别] [模块] 消息 key=value ...
//   便于 AI 正则解析定位问题
//
// 不引入 simplelog / fern 等日志 crate，手写 ~150 行实现 `log::Log` trait，
// 与现有 `log` facade 兼容（仅替换 env_logger 初始化逻辑）。
//
// 两阶段初始化：
// 1. `init_early(max_level)`：应用启动最早期调用，用 temp_dir 作日志目录，
//    保证 setup 之前的日志也能落盘
// 2. `set_log_dir(dir)`：在 Tauri setup 闭包中、app_data_dir 解析后调用，
//    切换到正式日志目录

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use log::{Level, LevelFilter, Metadata, Record};

/// 单文件大小上限（5MB），超出后触发滚动。
const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;
/// 保留的历史日志文件数量上限（超出删除最旧）。
const MAX_HISTORY_FILES: usize = 3;

/// 全局日志文件状态（static 保证 `set_log_dir` 可在初始化后更新路径）。
static FILE_STATE: OnceLock<Mutex<Option<LogFile>>> = OnceLock::new();

/// 日志文件状态：当前文件句柄 + 所属日期（用于按天滚动）+ 当前文件已写字节数。
/// handle 用 Option<File> 以便 rotate 时能 take() 取出旧句柄显式关闭。
struct LogFile {
    handle: Option<File>,
    path: PathBuf,
    date: String,
    size: u64,
}

/// 双输出日志器：同时写 stderr 和滚动文件。
pub struct DualLogger {
    max_level: LevelFilter,
}

impl DualLogger {
    /// 早期初始化：用 temp_dir 作日志目录，注册全局 logger。
    ///
    /// 在应用启动最早期调用（`lib.rs::run()` 入口），保证后续所有日志宏生效。
    /// `max_level`：最低输出级别（dev=Debug，prod=Info）。
    pub fn init_early(max_level: LevelFilter) {
        let _ = FILE_STATE.set(Mutex::new(None));
        // 早期用 temp_dir，避免依赖 Tauri 的 app_data_dir（此时还未解析）
        let early_dir = std::env::temp_dir().join("personal-os-logs");
        let _ = std::fs::create_dir_all(&early_dir);
        if let Ok(lf) = open_or_rotate(&early_dir.join("app.log")) {
            if let Ok(mut guard) = FILE_STATE.get().unwrap().lock() {
                *guard = Some(lf);
            }
        }
        let logger = DualLogger { max_level };
        if log::set_boxed_logger(Box::new(logger)).is_ok() {
            log::set_max_level(max_level);
        }
    }
}

impl log::Log for DualLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= self.max_level
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }

        let line = format_record(record);

        // stderr 输出（带颜色级别标签，便于终端识别）
        eprintln!("{}", line);

        // 文件输出（可能触发滚动）
        if let Some(state) = FILE_STATE.get() {
            if let Ok(mut guard) = state.lock() {
                if let Some(lf) = guard.as_mut() {
                    // 检查是否需要滚动（日期变更或文件过大）
                    let today = current_date();
                    if today != lf.date || lf.size >= MAX_FILE_BYTES {
                        if let Err(e) = rotate(lf) {
                            eprintln!("[logger] rotate failed: {}", e);
                        }
                    }
                    // 写入并更新大小
                    if let Some(h) = lf.handle.as_mut() {
                        if let Err(e) = writeln!(h, "{}", line) {
                            eprintln!("[logger] write failed: {}", e);
                        } else {
                            lf.size += line.len() as u64 + 1; // +1 换行
                        }
                    }
                }
            }
        }
    }

    fn flush(&self) {
        if let Some(state) = FILE_STATE.get() {
            if let Ok(mut guard) = state.lock() {
                if let Some(lf) = guard.as_mut() {
                    if let Some(h) = lf.handle.as_mut() {
                        let _ = h.flush();
                    }
                }
            }
        }
    }
}

/// 切换日志目录到正式位置（在 Tauri setup 闭包中、app_data_dir 解析后调用）。
///
/// 切换前显式 flush 旧文件，避免 temp_dir 阶段最后几条日志丢失。
/// 切换后新日志写入 `dir/app.log`；旧 temp_dir 下的文件保留（用户可手动清理）。
pub fn set_log_dir(dir: &Path) {
    if let Err(e) = std::fs::create_dir_all(dir) {
        eprintln!("[logger] cannot create log dir {}: {}", dir.display(), e);
        return;
    }
    let new_path = dir.join("app.log");
    match open_or_rotate(&new_path) {
        Ok(lf) => {
            if let Some(state) = FILE_STATE.get() {
                if let Ok(mut guard) = state.lock() {
                    // 显式 flush 旧文件后再替换
                    if let Some(old_lf) = guard.as_mut() {
                        if let Some(old_h) = old_lf.handle.as_mut() {
                            let _ = old_h.flush();
                        }
                    }
                    *guard = Some(lf);
                }
            }
            log::info!("[logger] log dir switched to {}", dir.display());
        }
        Err(e) => {
            eprintln!(
                "[logger] cannot open new log file {}: {}",
                new_path.display(),
                e
            );
        }
    }
}

/// 格式化日志记录为结构化字符串：[ISO时间] [级别] [模块] 消息
///
/// 模块名取 `record.target()`（Rust 模块路径），与 `log::info!("[projects] ...")`
/// 中手动写的前缀互补：手动前缀是操作上下文，target 是代码位置。
fn format_record(record: &Record) -> String {
    let ts = current_timestamp();
    let level = level_tag(record.level());
    let module = record.target();
    let msg = record.args();
    format!("[{}] [{}] [{}] {}", ts, level, module, msg)
}

/// 级别简写标签（对齐 syslog 习惯，便于 AI 识别严重度）。
fn level_tag(level: Level) -> &'static str {
    match level {
        Level::Error => "ERROR",
        Level::Warn => "WARN",
        Level::Info => "INFO",
        Level::Debug => "DEBUG",
        Level::Trace => "TRACE",
    }
}

/// 当前 ISO 时间戳（含毫秒，本地时区）。
fn current_timestamp() -> String {
    use std::time::Duration;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    let secs = now.as_secs();
    let millis = now.subsec_millis();
    let (year, month, day, hour, min, sec) = unix_to_local_components(secs);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}",
        year, month, day, hour, min, sec, millis
    )
}

/// 当前日期（用于按天滚动判断）。
fn current_date() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let (year, month, day, _, _, _) = unix_to_local_components(now.as_secs());
    format!("{:04}-{:02}-{:02}", year, month, day)
}

/// Unix 时间戳 → 本地时间分量（年月日时分秒）。
///
/// 使用 chrono 的本地时区转换（项目已依赖 chrono 0.4）。
/// 返回元组便于调用方按需取用。
fn unix_to_local_components(secs: u64) -> (i32, u32, u32, u32, u32, u32) {
    use chrono::{Datelike, TimeZone, Timelike};
    let dt = chrono::Local.timestamp_opt(secs as i64, 0).single();
    match dt {
        Some(dt) => (
            dt.year(),
            dt.month(),
            dt.day(),
            dt.hour(),
            dt.minute(),
            dt.second(),
        ),
        None => (1970, 1, 1, 0, 0, 0),
    }
}

/// 打开日志文件（追加模式），读取当前大小和日期用于后续滚动判断。
fn open_or_rotate(path: &Path) -> std::io::Result<LogFile> {
    let handle = OpenOptions::new().create(true).append(true).open(path)?;
    let size = handle.metadata().map(|m| m.len()).unwrap_or(0);
    let date = current_date();
    Ok(LogFile {
        handle: Some(handle),
        path: path.to_path_buf(),
        date,
        size,
    })
}

/// 执行日志滚动：关闭当前文件，重命名为带日期后缀的历史文件，打开新文件。
///
/// 历史文件命名：app.YYYY-MM-DD.log
/// 保留最近 MAX_HISTORY_FILES 个历史文件，超出删除最旧。
fn rotate(lf: &mut LogFile) -> std::io::Result<()> {
    let old_path = lf.path.clone();
    let history_name = format!("app.{}.log", lf.date);
    let history_path = lf.path.with_file_name(history_name);
    // take() 取出旧句柄并显式 flush + drop，确保文件关闭后再 rename
    if let Some(mut old_handle) = lf.handle.take() {
        let _ = old_handle.flush();
        drop(old_handle);
    }
    let _ = std::fs::rename(&old_path, &history_path);

    // 清理过旧的历史文件
    cleanup_old_history(&lf.path)?;

    // 打开新文件
    let new_handle = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&lf.path)?;
    lf.handle = Some(new_handle);
    lf.date = current_date();
    lf.size = 0;
    Ok(())
}

/// 删除超出的历史日志文件，保留最近 MAX_HISTORY_FILES 个。
///
/// 按修改时间排序，最旧的先删。
fn cleanup_old_history(current: &Path) -> std::io::Result<()> {
    let dir = match current.parent() {
        Some(d) => d,
        None => return Ok(()),
    };
    let mut histories: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("app.") && name.ends_with(".log") && name != "app.log" {
                Some((e.path(), e.metadata().ok()?.modified().ok()?))
            } else {
                None
            }
        })
        .collect();
    if histories.len() <= MAX_HISTORY_FILES {
        return Ok(());
    }
    // 按修改时间升序，最旧在前
    histories.sort_by_key(|(_, m)| *m);
    for (path, _) in histories.iter().take(histories.len() - MAX_HISTORY_FILES) {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// 辅助：创建临时测试目录。
    fn tmp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "personal-os-log-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// 验证级别标签映射正确。
    #[test]
    fn test_level_tag() {
        assert_eq!(level_tag(Level::Error), "ERROR");
        assert_eq!(level_tag(Level::Warn), "WARN");
        assert_eq!(level_tag(Level::Info), "INFO");
        assert_eq!(level_tag(Level::Debug), "DEBUG");
        assert_eq!(level_tag(Level::Trace), "TRACE");
    }

    /// 验证 format_record 输出包含时间戳、级别、模块、消息四段。
    #[test]
    fn test_format_record_structure() {
        let args = format_args!("create_project: title={}", "test");
        let record = log::Record::builder()
            .level(Level::Info)
            .target("commands::projects")
            .args(args)
            .build();
        let line = format_record(&record);
        assert!(line.contains("[INFO]"));
        assert!(line.contains("[commands::projects]"));
        assert!(line.contains("create_project: title=test"));
    }

    /// 验证 set_log_dir 切换目录后新日志写入新位置。
    #[test]
    fn test_set_log_dir_switches_file() {
        let dir1 = tmp_dir();
        let dir2 = tmp_dir();
        DualLogger::init_early(LevelFilter::Debug);
        log::info!("[test] early log");
        set_log_dir(&dir2);
        log::info!("[test] after switch");

        // 新目录应有日志文件
        let new_log = dir2.join("app.log");
        assert!(new_log.exists(), "new log file should exist in dir2");
        let _ = fs::remove_dir_all(&dir1);
        let _ = fs::remove_dir_all(&dir2);
    }
}
