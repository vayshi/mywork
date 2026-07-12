use crate::fs::validate_path;
use crate::wiki::types::{WikiIndex, WikiPageInfo};
use std::fs;
use std::path::{Path, PathBuf};

/// Wiki 目录下的固定元文件，不计入「内容页面」统计
const META_FILES: &[&str] = &["index.md", "hot.md", "log.md"];

/// 读取 Wiki 索引：index.md 内容 + hot.md 内容 + 目录树 + 统计数据
///
/// `workspace_root` 是工作区根目录，wiki/ 应该在其下。
/// 如果 wiki/ 目录不存在，返回错误。
pub fn get_wiki_index(workspace_root: &Path) -> Result<WikiIndex, String> {
    let wiki_root = workspace_root.join("wiki");
    if !wiki_root.exists() {
        return Err(format!("Wiki directory not found: {}", wiki_root.display()));
    }

    // 读取 index.md
    let index_path = wiki_root.join("index.md");
    let index_content = read_md_or_empty(&index_path);

    // 读取 hot.md
    let hot_path = wiki_root.join("hot.md");
    let hot_content = read_md_or_empty(&hot_path);

    // 构建目录树
    let tree = build_wiki_tree(&wiki_root, &wiki_root, 0)?;

    // 统计页面数（遍历树，排除 meta 文件）
    let total_pages = count_content_pages(&tree);

    Ok(WikiIndex {
        wiki_root: wiki_root.to_string_lossy().to_string(),
        index_content,
        hot_content,
        tree,
        total_pages,
    })
}

/// 递归构建 Wiki 目录树，最多递归 4 层
fn build_wiki_tree(
    wiki_root: &Path,
    current_dir: &Path,
    depth: u32,
) -> Result<Vec<WikiPageInfo>, String> {
    if depth > 4 {
        return Ok(vec![]);
    }

    let read_dir = fs::read_dir(current_dir)
        .map_err(|e| format!("Cannot read directory {}: {}", current_dir.display(), e))?;

    let mut entries: Vec<WikiPageInfo> = Vec::new();

    for entry in read_dir.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();

        if let Ok(file_type) = entry.file_type() {
            if file_type.is_dir() {
                let children = build_wiki_tree(wiki_root, &path, depth + 1)?;
                entries.push(WikiPageInfo {
                    title: name.clone(),
                    relative_path: to_relative_path(&path, wiki_root),
                    absolute_path: path.to_string_lossy().to_string(),
                    is_dir: true,
                    children,
                });
            } else if name.ends_with(".md") {
                let title = name.trim_end_matches(".md").to_string();
                entries.push(WikiPageInfo {
                    title,
                    relative_path: to_relative_path(&path, wiki_root),
                    absolute_path: path.to_string_lossy().to_string(),
                    is_dir: false,
                    children: vec![],
                });
            }
        }
    }

    // 排序：目录在前，文件在后，字母序
    entries.sort_by(|a, b| {
        if a.is_dir != b.is_dir {
            b.is_dir.cmp(&a.is_dir)
        } else {
            a.title.to_lowercase().cmp(&b.title.to_lowercase())
        }
    });

    Ok(entries)
}

/// 统计内容页面数（排除 meta 文件）
fn count_content_pages(tree: &[WikiPageInfo]) -> u32 {
    let mut count = 0;
    for node in tree {
        if node.is_dir {
            count += count_content_pages(&node.children);
        } else {
            let filename = format!("{}.md", node.title);
            if !META_FILES.contains(&filename.as_str()) {
                count += 1;
            }
        }
    }
    count
}

/// 读取 Markdown 文件，不存在则返回空字符串
fn read_md_or_empty(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

/// 将绝对路径转换为相对于 wiki_root 的路径（用正斜杠）
fn to_relative_path(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| path.to_string_lossy().to_string())
}

/// 解析工作区根目录：从 settings 或 fallback 到当前目录
///
/// 这是一个内部工具函数，供 commands 层调用。
/// 优先使用 workspace_root 设置，否则尝试在 allowed_roots 中找第一个。
pub fn resolve_workspace_root(allowed_roots: &[PathBuf]) -> Result<PathBuf, String> {
    // 优先使用第一个允许的 root（通常是 workspace_root）
    if let Some(root) = allowed_roots.first() {
        return Ok(root.clone());
    }
    // fallback 到当前目录
    std::env::current_dir().map_err(|e| format!("Cannot get current dir: {}", e))
}

/// 校验 wiki 根目录是否存在且合法（在 workspace 内）
pub fn validate_wiki_root(workspace_root: &Path) -> Result<PathBuf, String> {
    let wiki_root = workspace_root.join("wiki");
    // 用 validate_path 确保路径在 workspace 内（安全校验）
    validate_path("wiki", workspace_root)?;
    if !wiki_root.exists() {
        return Err(format!("Wiki directory not found: {}", wiki_root.display()));
    }
    Ok(wiki_root)
}
