use std::collections::HashMap;
use std::fs;
use std::path::Path;

use log::{debug, info, warn};
use serde::Serialize;

use crate::wiki::index::get_wiki_index;
use crate::wiki::types::WikiPageInfo;

/// 健康检查结果
#[derive(Serialize, Clone)]
pub struct LintResult {
    pub dead_links: Vec<DeadLink>,
    pub orphan_pages: Vec<String>,
    pub missing_tags: Vec<String>,
    pub empty_pages: Vec<String>,
}

#[derive(Serialize, Clone)]
pub struct DeadLink {
    pub page: String,
    pub target: String,
}

/// 对 Wiki 运行健康检查
pub fn run_lint(workspace_root: &Path) -> Result<LintResult, String> {
    info!(
        "[lint] 开始 Wiki 健康检查，workspace: {}",
        workspace_root.display()
    );

    let index = get_wiki_index(workspace_root)?;
    debug!("[lint] 索引加载完成，根目录: {}", index.wiki_root);

    // 收集所有页面的标题 → 路径映射
    let mut title_to_path: HashMap<String, String> = HashMap::new();
    let mut all_pages: Vec<WikiPageInfo> = Vec::new();

    fn walk(node: &WikiPageInfo, all: &mut Vec<WikiPageInfo>, map: &mut HashMap<String, String>) {
        if node.is_dir {
            for child in &node.children {
                walk(child, all, map);
            }
        } else {
            debug!("[lint] 发现页面: {} -> {}", node.title, node.relative_path);
            all.push(node.clone());
            map.insert(node.title.to_lowercase(), node.relative_path.clone());
        }
    }
    for node in &index.tree {
        walk(node, &mut all_pages, &mut title_to_path);
    }
    info!(
        "[lint] 共发现 {} 个页面，标题映射 {} 条",
        all_pages.len(),
        title_to_path.len()
    );

    let mut dead_links: Vec<DeadLink> = Vec::new();
    let mut missing_tags: Vec<String> = Vec::new();
    let mut empty_pages: Vec<String> = Vec::new();
    let mut inbound: HashMap<String, usize> = HashMap::new();

    let wikilink_regex = regex::Regex::new(r"\[\[([^\]]+)\]\]").unwrap();
    let tag_regex = regex::Regex::new(r"#(\S+)").unwrap();
    debug!("[lint] 正则表达式编译完成");

    for page in &all_pages {
        debug!("[lint] 检查页面: {} ({})", page.title, page.relative_path);

        let content = match fs::read_to_string(&page.absolute_path) {
            Ok(c) => {
                debug!("[lint]   读取成功，{} 字节", c.len());
                c
            }
            Err(e) => {
                warn!("[lint]   读取失败: {}", e);
                continue;
            }
        };

        let trimmed = content.trim();
        // 空页面检测
        let is_empty = trimmed.len() < 10 || trimmed == format!("# {}", page.title);
        if is_empty {
            info!(
                "[lint]   ⚠️  空页面: {} (内容长度: {})",
                page.title,
                trimmed.len()
            );
            empty_pages.push(page.title.clone());
        }

        // 缺失标签检测（排除 index/hot/log）
        let name_lower = page.title.to_lowercase();
        let is_meta = name_lower == "index" || name_lower == "hot" || name_lower == "log";
        if !is_meta {
            let has_tags = tag_regex.is_match(&content);
            if !has_tags {
                info!("[lint]   ⚠️  缺失标签: {}", page.title);
                missing_tags.push(page.title.clone());
            } else {
                debug!("[lint]   标签: 有");
            }
        } else {
            debug!("[lint]   跳过标签检测（元数据页面）");
        }

        // 死链检测 + 入站计数
        let mut link_count = 0;
        let mut dead_count = 0;
        for cap in wikilink_regex.captures_iter(&content) {
            let raw = cap[1].trim();
            link_count += 1;

            // 去掉 | 后面的显示文本
            let target_full = raw.split('|').next().unwrap_or(raw).trim();
            // 去掉 # 锚点
            let target = target_full.split('#').next().unwrap_or(target_full).trim();
            if target.is_empty() {
                debug!("[lint]   跳过空链接目标");
                continue;
            }

            debug!("[lint]   链接: [[{}]] -> 解析为目标 '{}'", raw, target);

            if let Some(target_path) = title_to_path.get(&target.to_lowercase()) {
                // 入站 +1
                let count = inbound.entry(target_path.clone()).or_insert(0);
                *count += 1;
                debug!("[lint]     ✅ 命中 -> {} (入站数: {})", target_path, count);
            } else {
                dead_count += 1;
                info!("[lint]     ❌ 死链: [[{}]] (页面: {})", target, page.title);
                dead_links.push(DeadLink {
                    page: page.title.clone(),
                    target: target.to_string(),
                });
            }
        }
        if link_count > 0 {
            debug!(
                "[lint]   链接统计: {} 个出站链接，{} 个死链",
                link_count, dead_count
            );
        } else {
            debug!("[lint]   无出站链接");
        }
    }

    // 孤儿页面：没有入站链接的页面（排除 index/hot/log）
    let mut orphan_pages: Vec<String> = Vec::new();
    info!("[lint] ── 孤儿页面检测 ──");
    for page in &all_pages {
        let name_lower = page.title.to_lowercase();
        if name_lower == "index" || name_lower == "hot" || name_lower == "log" {
            continue;
        }
        let count = inbound.get(&page.relative_path).copied().unwrap_or(0);
        if count == 0 {
            info!("[lint]   👤 孤儿页面: {} (无入站链接)", page.title);
            orphan_pages.push(page.title.clone());
        } else {
            debug!("[lint]   {}: {} 个入站链接", page.title, count);
        }
    }

    info!(
        "[lint] 检查完成: 死链={}, 孤儿={}, 缺标签={}, 空页面={}",
        dead_links.len(),
        orphan_pages.len(),
        missing_tags.len(),
        empty_pages.len()
    );

    Ok(LintResult {
        dead_links,
        orphan_pages,
        missing_tags,
        empty_pages,
    })
}
