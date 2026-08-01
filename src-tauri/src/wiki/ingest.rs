use crate::agent::{call_ai_text, StreamEvent};
use crate::db::AppState;
use crate::fs::validate_path;
use crate::wiki::index::validate_wiki_root;
use crate::wiki::types::IngestResult;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// AI 返回的单页结构
#[derive(Debug, Serialize, Deserialize, Clone)]
struct GeneratedPage {
    /// 页面类型：source | entity | concept | synthesis
    page_type: String,
    /// 页面标题（用作文件名，不含 .md）
    title: String,
    /// 建议的存放子目录（如 "04_学习系统"、"entities"）
    subdir: String,
    /// 页面完整的 Markdown 内容
    content: String,
}

/// AI 返回的完整 ingest 结果
#[derive(Debug, Serialize, Deserialize)]
struct IngestAiOutput {
    /// 提取出的实体名称列表
    entities: Vec<String>,
    /// 提取出的概念名称列表
    concepts: Vec<String>,
    /// 生成的所有页面
    pages: Vec<GeneratedPage>,
    /// 操作摘要
    summary: String,
}

/// 执行 ingest：读取原始资料，调用 AI 编译成 wiki 页面
///
/// # 参数
/// - `state`: Tauri AppState，用于读取 AI Provider 配置
/// - `source_path`: 原始资料路径（raw/ 中的文件）
/// - `workspace_root`: 工作区根目录
/// - `on_progress`: 可选的进度回调（流式输出 AI 思考过程）
pub async fn ingest_source(
    state: &AppState,
    source_path: &str,
    workspace_root: &Path,
    on_progress: Option<Arc<dyn Fn(String) + Send + Sync>>,
) -> Result<IngestResult, String> {
    // 1. 校验路径
    let source_abs = validate_path(source_path, workspace_root).map_err(|e| {
        log::error!("[wiki] ingest failed: stage=validate_path error={}", e);
        e
    })?;
    if !source_abs.exists() {
        log::error!(
            "[wiki] ingest failed: stage=validate_path error=source not found: {}",
            source_path
        );
        return Err(format!("Source file not found: {}", source_path));
    }
    let wiki_root = validate_wiki_root(workspace_root).map_err(|e| {
        log::error!(
            "[wiki] ingest failed: stage=validate_path error=validate_wiki_root: {}",
            e
        );
        e
    })?;

    // 2. 读取原始资料
    log::info!("[wiki] ingest: stage=read_source source={}", source_path);
    let source_content = fs::read_to_string(&source_abs).map_err(|e| {
        log::error!("[wiki] ingest failed: stage=read_source error={}", e);
        format!("Failed to read source file: {}", e)
    })?;

    // 3. 读取 AGENTS.md 规则（如果存在）
    let agents_md_path = workspace_root.join("AGENTS.md");
    let agents_rules = if agents_md_path.exists() {
        fs::read_to_string(&agents_md_path).unwrap_or_default()
    } else {
        String::new()
    };

    // 4. 读取现有 wiki 的简单索引（让 AI 知道已有哪些页面）
    let existing_pages = scan_existing_page_titles(&wiki_root).map_err(|e| {
        log::error!("[wiki] ingest failed: stage=scan_existing error={}", e);
        e
    })?;

    // 5. 构建 Prompt
    let prompt = build_ingest_prompt(&source_content, &source_abs, &agents_rules, &existing_pages);
    log::info!(
        "[wiki] ingest: stage=build_prompt prompt_bytes={}",
        prompt.len()
    );

    // 6. 调用 AI Provider（HTTP 内嵌 agent，无 CLI 回退）
    // 适配 on_progress: Fn(String) → Fn(StreamEvent)，仅 TextDelta 触发回调
    let on_delta: Option<Arc<dyn Fn(StreamEvent) + Send + Sync>> =
        on_progress.map(|cb| -> Arc<dyn Fn(StreamEvent) + Send + Sync> {
            Arc::new(move |ev: StreamEvent| {
                if let StreamEvent::TextDelta(s) = ev {
                    cb(s);
                }
            })
        });
    log::info!("[wiki] ingest: stage=ai_call via http_provider");

    let ai_output_raw = call_ai_text(state, &prompt, None, on_delta)
        .await
        .map_err(|e| {
            log::error!("[wiki] ingest failed: stage=ai_call error={}", e);
            e
        })?;

    // 7. 解析 AI 返回的 JSON
    log::info!(
        "[wiki] ingest: stage=parse_output output_bytes={}",
        ai_output_raw.len()
    );
    let ai_output = parse_ai_output(&ai_output_raw).map_err(|e| {
        log::error!("[wiki] ingest failed: stage=parse_output error={}", e);
        e
    })?;

    // 8. 写入文件
    let mut created_pages: Vec<String> = Vec::new();
    let mut links_added = 0u32;

    for page in &ai_output.pages {
        let file_path = write_generated_page(page, &wiki_root).map_err(|e| {
            log::error!("[wiki] ingest failed: stage=write_file error={}", e);
            e
        })?;
        log::info!(
            "[wiki] ingest: stage=write_file path={}",
            file_path.display()
        );
        let relative = file_path
            .strip_prefix(&wiki_root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| file_path.to_string_lossy().to_string());
        created_pages.push(relative);
        // 粗略统计链接数：统计 [[ 出现次数
        links_added += count_wikilinks(&page.content);
    }

    // 9. 更新 log.md（追加一条记录）
    update_log_md(&wiki_root, &source_abs, &created_pages).map_err(|e| {
        log::error!("[wiki] ingest failed: stage=update_log error={}", e);
        e
    })?;

    // 10. 返回结果
    Ok(IngestResult {
        source_path: source_path.to_string(),
        created_pages,
        extracted_entities: ai_output.entities,
        extracted_concepts: ai_output.concepts,
        links_added,
        summary: ai_output.summary,
    })
}

/// 构建 ingest prompt
fn build_ingest_prompt(
    source_content: &str,
    source_path: &Path,
    agents_rules: &str,
    existing_pages: &[String],
) -> String {
    let source_filename = source_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown.md");

    format!(
        r#"你是一个 LLM Wiki 知识编译引擎。你的任务是将一篇原始资料编译成结构化的 Wiki 页面。

## 编译规则

{rules_section}

## 现有 Wiki 页面（用于建立双向链接）

以下页面已经存在，请在新页面中通过 [[页面标题]] 的方式链接到相关页面：
{existing_list}

## 原始资料

文件名：{source_filename}

---
{source_content}
---

## 输出要求

请输出严格的 JSON 格式（不要包裹在 markdown 代码块里，直接输出 JSON），结构如下：

{{
  "entities": ["实体1", "实体2"],
  "concepts": ["概念1", "概念2"],
  "pages": [
    {{
      "page_type": "source",
      "title": "来源页面标题",
      "subdir": "sources",
      "content": "完整的 Markdown 内容，包含 [[wikilinks]]"
    }},
    {{
      "page_type": "entity",
      "title": "实体名",
      "subdir": "entities",
      "content": "..."
    }},
    {{
      "page_type": "concept",
      "title": "概念名",
      "subdir": "04_学习系统",
      "content": "..."
    }}
  ],
  "summary": "本次编译的一句话摘要"
}}

### 页面规范

1. **来源页（source）**：固定放 sources/，文件名用日期前缀（如 2026-07-12_标题）
2. **实体页（entity）**：默认放 entities/，如果是核心模块相关可放入对应模块目录
3. **概念页（concept）**：优先归入八大模块目录（01-09），否则放 concepts/
4. 每个页面必须包含：标题、一句话定义、标签、核心内容、个人关联、相关链接
5. 每个页面至少 3 个 [[wikilinks]]，链接到已有的或新建的页面
6. 页面标题使用中文，保持简洁

### 八大模块目录参考

- 01_能力圈
- 02_思维模型
- 03_逆向思考
- 04_学习系统
- 05_自媒体输出
- 06_决策记录
- 07_资源管理
- 08_长期主义
- 09_复盘

请直接输出 JSON，不要输出任何额外文字。"#,
        rules_section = if agents_rules.is_empty() {
            "（无额外规则，按通用 LLM Wiki 规范编译）".to_string()
        } else {
            format!(
                "以下是知识库的 AGENTS.md 规则，请遵守：\n\n```\n{}\n```",
                agents_rules
            )
        },
        existing_list = if existing_pages.is_empty() {
            "（暂无现有页面）".to_string()
        } else {
            existing_pages
                .iter()
                .map(|p| format!("- {}", p))
                .collect::<Vec<_>>()
                .join("\n")
        },
        source_filename = source_filename,
        source_content = source_content
    )
}

/// 扫描 wiki 下所有现有页面标题
fn scan_existing_page_titles(wiki_root: &Path) -> Result<Vec<String>, String> {
    let mut titles = Vec::new();
    scan_dir_for_titles(wiki_root, &mut titles, 0)?;
    Ok(titles)
}

fn scan_dir_for_titles(current: &Path, titles: &mut Vec<String>, depth: u32) -> Result<(), String> {
    if depth > 4 {
        return Ok(());
    }
    let read_dir = fs::read_dir(current)
        .map_err(|e| format!("Cannot read dir {}: {}", current.display(), e))?;
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan_dir_for_titles(&path, titles, depth + 1)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
            if let Some(name) = path.file_stem().and_then(|n| n.to_str()) {
                // 排除 meta 文件
                if name != "index" && name != "hot" && name != "log" {
                    titles.push(name.to_string());
                }
            }
        }
    }
    Ok(())
}

/// 写入生成的页面到 wiki 目录
fn write_generated_page(page: &GeneratedPage, wiki_root: &Path) -> Result<PathBuf, String> {
    let subdir = sanitize_subdir(&page.subdir);
    let dir_path = wiki_root.join(&subdir);

    // 确保目录存在
    fs::create_dir_all(&dir_path)
        .map_err(|e| format!("Failed to create directory {}: {}", dir_path.display(), e))?;

    // 构造安全的文件名
    let safe_title = sanitize_filename(&page.title);
    let file_path = dir_path.join(format!("{}.md", safe_title));

    // 写入文件
    fs::write(&file_path, &page.content)
        .map_err(|e| format!("Failed to write page {}: {}", file_path.display(), e))?;

    Ok(file_path)
}

/// 清洗子目录名，防止路径遍历
fn sanitize_subdir(subdir: &str) -> String {
    subdir
        .replace("..", "")
        .replace(['/', '\\'], "")
        .trim()
        .to_string()
}

/// 清洗文件名，移除不安全字符
fn sanitize_filename(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect();
    sanitized.trim().to_string()
}

/// 统计内容中的 wikilink 数量（[[ 出现次数）
fn count_wikilinks(content: &str) -> u32 {
    content.matches("[[").count() as u32
}

/// 解析 AI 输出的 JSON
fn parse_ai_output(raw: &str) -> Result<IngestAiOutput, String> {
    // 先尝试直接解析
    if let Ok(parsed) = serde_json::from_str::<IngestAiOutput>(raw.trim()) {
        return Ok(parsed);
    }

    // 失败则尝试提取 ```json ... ``` 块
    if let Some(start) = raw.find("```json") {
        let rest = &raw[start + 7..];
        if let Some(end) = rest.find("```") {
            let json_str = &rest[..end];
            if let Ok(parsed) = serde_json::from_str::<IngestAiOutput>(json_str.trim()) {
                return Ok(parsed);
            }
        }
    }

    // 再试提取第一个 { 到最后一个 }（两者都存在且 start < end 时才尝试）
    if let (Some(start), Some(end)) = (raw.find('{'), raw.rfind('}')) {
        if start < end {
            let json_str = &raw[start..=end];
            if let Ok(parsed) = serde_json::from_str::<IngestAiOutput>(json_str.trim()) {
                return Ok(parsed);
            }
        }
    }

    Err("Failed to parse AI output as JSON".to_string())
}

/// 更新 log.md，追加 ingest 记录
fn update_log_md(
    wiki_root: &Path,
    source_path: &Path,
    created_pages: &[String],
) -> Result<(), String> {
    use chrono::Local;

    let log_path = wiki_root.join("log.md");
    let existing = fs::read_to_string(&log_path).unwrap_or_default();

    let date_str = Local::now().format("%Y-%m-%d").to_string();
    let time_str = Local::now().format("%H:%M:%S").to_string();
    let source_name = source_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown");

    let pages_list = created_pages
        .iter()
        .map(|p| format!("- 新增：[[{}]]", p.replace(".md", "")))
        .collect::<Vec<_>>()
        .join("\n");

    let new_entry = format!(
        r#"---

## {date} · Ingest: {source_name}

**操作类型**：ingest
**操作者**：AI Agent
**时间**：{time}

**来源资料**：
- `{source_name}`

**变更内容**：
- 编译原始资料为结构化 Wiki 页面
- 建立双向链接

**涉及页面**：
{pages_list}

**备注**：自动编译生成。

"#,
        date = date_str,
        time = time_str,
        source_name = source_name,
        pages_list = pages_list
    );

    // 找到第一个 "---" 分隔符后插入（在最旧记录之前）
    let updated = if let Some(pos) = existing.find("---\n\n## ") {
        format!("{}{}{}", &existing[..pos], new_entry, &existing[pos..])
    } else {
        // 如果没有找到，直接追加
        format!("{}\n{}", existing, new_entry)
    };

    fs::write(&log_path, updated).map_err(|e| format!("Failed to update log.md: {}", e))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    /// 创建唯一临时目录用于测试文件写入
    fn make_temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("personal-os-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_parse_ai_output_direct_json() {
        let raw = r#"{"entities":["E1"],"concepts":["C1"],"pages":[{"page_type":"source","title":"T","subdir":"s","content":"c"}],"summary":"ok"}"#;
        let result = parse_ai_output(raw).unwrap();
        assert_eq!(result.entities, vec!["E1".to_string()]);
        assert_eq!(result.concepts, vec!["C1".to_string()]);
        assert_eq!(result.pages.len(), 1);
        assert_eq!(result.pages[0].title, "T");
        assert_eq!(result.summary, "ok");
    }

    #[test]
    fn test_parse_ai_output_markdown_block() {
        let raw = r#"Sure, here is the result:
```json
{"entities":[],"concepts":[],"pages":[],"summary":"empty"}
```
Done."#;
        let result = parse_ai_output(raw).unwrap();
        assert_eq!(result.summary, "empty");
    }

    #[test]
    fn test_parse_ai_output_with_noise() {
        let raw =
            r#"前缀噪声文本 {"entities":["X"],"concepts":[],"pages":[],"summary":"s"} 后缀噪声"#;
        let result = parse_ai_output(raw).unwrap();
        assert_eq!(result.entities, vec!["X".to_string()]);
        assert_eq!(result.summary, "s");
    }

    #[test]
    fn test_parse_ai_output_invalid_returns_error() {
        let raw = "not json at all";
        let result = parse_ai_output(raw);
        assert!(result.is_err());
    }

    #[test]
    fn test_sanitize_filename_replaces_unsafe_chars() {
        let name = "a/b\\c:d*e?f\"g<h>i|j";
        let sanitized = sanitize_filename(name);
        for c in sanitized.chars() {
            assert!(!matches!(
                c,
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
            ));
        }
        assert!(sanitized.contains('a'));
    }

    #[test]
    fn test_sanitize_subdir_strips_path_traversal() {
        assert_eq!(sanitize_subdir("../../../etc/passwd"), "etcpasswd");
        assert_eq!(sanitize_subdir("..\\..\\windows"), "windows");
        assert_eq!(sanitize_subdir("....//"), "");
        assert_eq!(sanitize_subdir("04_学习系统"), "04_学习系统");
    }

    #[test]
    fn test_count_wikilinks_counts_double_brackets() {
        assert_eq!(count_wikilinks("[[a]] [[b]]"), 2);
        assert_eq!(count_wikilinks("no links here"), 0);
        assert_eq!(count_wikilinks("[[single"), 1);
        assert_eq!(count_wikilinks(""), 0);
    }

    #[test]
    fn test_build_ingest_prompt_contains_source_and_existing_pages() {
        let source = "这是原始资料内容";
        let source_path = Path::new("/tmp/raw/test.md");
        let agents = "规则1";
        let existing = vec!["已存在页面A".to_string(), "已存在页面B".to_string()];

        let prompt = build_ingest_prompt(source, source_path, agents, &existing);

        assert!(prompt.contains("test.md"), "prompt 应含源文件名");
        assert!(prompt.contains("这是原始资料内容"), "prompt 应含源内容");
        assert!(prompt.contains("已存在页面A"), "prompt 应含现有页面列表");
        assert!(prompt.contains("规则1"), "prompt 应含 AGENTS 规则");
        assert!(prompt.contains("JSON"), "prompt 应含 JSON 输出要求");
    }

    #[test]
    fn test_write_generated_page_creates_file_and_dir() {
        let wiki_root = make_temp_dir();
        let page = GeneratedPage {
            page_type: "entity".to_string(),
            title: "测试实体".to_string(),
            subdir: "entities/sub".to_string(),
            content: "# 测试实体\n内容".to_string(),
        };

        let file_path = write_generated_page(&page, &wiki_root).unwrap();

        assert!(file_path.exists(), "文件应被创建");
        assert!(file_path.ends_with("测试实体.md"), "文件名应正确");
        let content = fs::read_to_string(&file_path).unwrap();
        assert_eq!(content, "# 测试实体\n内容");

        // 清理
        let _ = fs::remove_dir_all(&wiki_root);
    }

    #[test]
    fn test_update_log_md_appends_entry() {
        let wiki_root = make_temp_dir();
        let source_path = Path::new("/tmp/raw/myfile.md");
        let pages = vec!["entities/Test.md".to_string()];

        // 首次创建
        update_log_md(&wiki_root, source_path, &pages).unwrap();
        let log_path = wiki_root.join("log.md");
        let content1 = fs::read_to_string(&log_path).unwrap();
        assert!(content1.contains("myfile.md"), "log 应含源文件名");
        assert!(content1.contains("Test"), "log 应含创建页面");

        // 二次追加
        let pages2 = vec!["entities/Second.md".to_string()];
        update_log_md(&wiki_root, source_path, &pages2).unwrap();
        let content2 = fs::read_to_string(&log_path).unwrap();
        assert!(content2.contains("Second"), "log 应含第二次条目");
        assert!(content2.len() > content1.len(), "log 应增长");

        // 清理
        let _ = fs::remove_dir_all(&wiki_root);
    }

    /// 确定性端到端测试：用固定 AI 输出验证 ingest 写入链路。
    /// 不依赖外部 AI CLI，确保默认 `cargo test --lib` 可稳定通过。
    #[test]
    fn test_ingest_source_end_to_end_with_canned_output() {
        let workspace = make_temp_dir();
        fs::create_dir_all(workspace.join("wiki")).unwrap();
        fs::create_dir_all(workspace.join("raw")).unwrap();
        fs::write(
            workspace.join("raw").join("test.md"),
            "# 测试文章\n\n这是一篇关于机器学习的测试文章。",
        )
        .unwrap();

        let source_abs = workspace.join("raw").join("test.md");
        let wiki_root = workspace.join("wiki");

        // 模拟 AI 返回的 JSON
        let canned_raw = r##"{"entities":["机器学习"],"concepts":["人工智能"],"pages":[{"page_type":"source","title":"测试文章","subdir":"sources","content":"# 测试文章\n\n[[机器学习]] 是 [[人工智能]] 的一个分支。"}],"summary":"一句话摘要"}"##;
        let ai_output = parse_ai_output(canned_raw).unwrap();

        // 写入页面
        let mut created_pages: Vec<String> = Vec::new();
        let mut links_added = 0u32;
        for page in &ai_output.pages {
            let file_path = write_generated_page(page, &wiki_root).unwrap();
            let relative = file_path
                .strip_prefix(&wiki_root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| file_path.to_string_lossy().to_string());
            created_pages.push(relative);
            links_added += count_wikilinks(&page.content);
        }

        // 更新 log.md
        update_log_md(&wiki_root, &source_abs, &created_pages).unwrap();

        // 验证结果
        assert_eq!(created_pages.len(), 1, "应创建一个 wiki 页面");
        assert!(
            created_pages[0].contains("测试文章.md"),
            "页面路径应包含标题"
        );
        assert_eq!(links_added, 2, "应统计到 2 个 wikilink");

        let log_path = wiki_root.join("log.md");
        let log_content = fs::read_to_string(&log_path).unwrap();
        assert!(log_content.contains("test.md"), "log.md 应含源文件记录");
        assert!(log_content.contains("测试文章"), "log.md 应含创建页面");

        let written_page = wiki_root.join(&created_pages[0]);
        assert!(written_page.exists(), "页面文件应存在");
        let page_content = fs::read_to_string(&written_page).unwrap();
        assert!(page_content.contains("机器学习"), "页面内容应包含原文");

        let _ = fs::remove_dir_all(&workspace);
    }
}
