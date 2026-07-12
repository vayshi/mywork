use serde::{Deserialize, Serialize};

/// Wiki 索引信息：包含目录树和 index.md 原始内容
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct WikiIndex {
    /// wiki 根目录的绝对路径
    pub wiki_root: String,
    /// index.md 的原始 Markdown 内容
    pub index_content: String,
    /// hot.md 的原始 Markdown 内容
    pub hot_content: String,
    /// wiki 目录树（只包含 .md 文件，最多 4 层深）
    pub tree: Vec<WikiPageInfo>,
    /// 总页面数（不含 index/hot/log）
    pub total_pages: u32,
}

/// Wiki 单页信息（目录树节点）
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct WikiPageInfo {
    /// 页面标题（从文件名推导，不含 .md）
    pub title: String,
    /// 相对 wiki 根的路径
    pub relative_path: String,
    /// 绝对路径
    pub absolute_path: String,
    /// 是否为目录
    pub is_dir: bool,
    /// 子页面（目录时才有）
    pub children: Vec<WikiPageInfo>,
}

/// Ingest 操作结果
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct IngestResult {
    /// 原始资料路径
    pub source_path: String,
    /// 新创建的页面列表（相对路径）
    pub created_pages: Vec<String>,
    /// 提取出的实体名称列表
    pub extracted_entities: Vec<String>,
    /// 提取出的概念名称列表
    pub extracted_concepts: Vec<String>,
    /// 新增的双向链接数
    pub links_added: u32,
    /// 操作日志摘要
    pub summary: String,
}
