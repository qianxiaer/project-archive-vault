use crate::config::AiRuntimeConfig;
use crate::models::{
    ActionResult, AiOptimizeInput, AiOptimizeResult, AiStreamProgress, AiTestReply, AiUsage,
    ProjectRecord,
};
use fancy_regex::Regex as FancyRegex;
use futures_util::StreamExt;
use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio_util_cancel::CancelToken;

mod tokio_util_cancel {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use tokio::sync::Notify;

    #[derive(Clone, Default)]
    pub struct CancelToken {
        cancelled: Arc<AtomicBool>,
        notify: Arc<Notify>,
    }

    impl CancelToken {
        pub fn cancel(&self) {
            self.cancelled.store(true, Ordering::SeqCst);
            self.notify.notify_waiters();
        }
        pub fn is_cancelled(&self) -> bool {
            self.cancelled.load(Ordering::SeqCst)
        }
        pub async fn cancelled(&self) {
            if self.is_cancelled() {
                return;
            }
            self.notify.notified().await;
        }
    }
}

fn status_label(status: &str) -> &str {
    match status {
        "active" => "进行中",
        "maintaining" => "维护中",
        "paused" => "暂停",
        "archived" => "已归档",
        _ => "进行中",
    }
}

pub fn normalize_chat_completions_url(base_url: &str) -> String {
    let clean = base_url.trim().trim_end_matches('/');
    if clean.to_lowercase().ends_with("/chat/completions") {
        clean.to_string()
    } else {
        format!("{clean}/chat/completions")
    }
}

pub fn protect_vault_images(content: &str) -> (String, Vec<String>) {
    static RE_IMG: OnceLock<Regex> = OnceLock::new();
    let re = RE_IMG
        .get_or_init(|| Regex::new(r"(?i)(?:!\[[^\]]*\]\([^\)\r\n]+\)|<img\b[^>]*>)").unwrap());
    let mut images = Vec::new();
    let masked = re
        .replace_all(content, |caps: &regex::Captures| {
            let idx = images.len();
            images.push(caps[0].to_string());
            format!("[[VAULT_IMG_{idx}]]")
        })
        .to_string();
    (masked, images)
}

pub fn restore_vault_images(content: &str, images: &[String]) -> String {
    if images.is_empty() {
        return content.to_string();
    }
    static RE_PH: OnceLock<Regex> = OnceLock::new();
    let re = RE_PH.get_or_init(|| Regex::new(r"\[\[VAULT_IMG_(\d+)\]\]").unwrap());
    let mut used = HashSet::new();
    let mut result = re
        .replace_all(content, |caps: &regex::Captures| {
            if let Ok(idx) = caps[1].parse::<usize>() {
                if idx < images.len() {
                    used.insert(idx);
                    return images[idx].clone();
                }
            }
            caps[0].to_string()
        })
        .to_string();

    let mut missing = Vec::new();
    for (i, img) in images.iter().enumerate() {
        if !used.contains(&i) {
            missing.push(img.clone());
        }
    }
    if !missing.is_empty() {
        result = format!("{}\n\n{}", result.trim(), missing.join("\n\n"));
    }
    result
}

const SECRET_KEYS_PATTERN: &str = r"(?:登录密码|初始密码|管理员密码|数据库密码|连接密码|访问密码|密码|口令|密钥|秘钥|私钥|访问密钥|secret_key|api_key|apikey|access_key|access_secret|app_secret|client_secret|password|passwd|pwd|secret|token)";

fn should_skip_secret_value(val: &str) -> bool {
    let clean = val.trim();
    if clean.chars().count() < 2 {
        return true;
    }
    let lower = clean.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return true;
    }
    if clean.contains("[[VAULT_") {
        return true;
    }
    static RE_SKIP: OnceLock<Regex> = OnceLock::new();
    let re = RE_SKIP
        .get_or_init(|| Regex::new(r"^(?:无|暂无|未设置|略|null|none|n/a|\*+)$").unwrap());
    re.is_match(&lower)
}

pub fn protect_sensitive_values(content: &str) -> (String, Vec<String>) {
    let mut secrets: Vec<String> = Vec::new();
    let mut masked = content.to_string();

    // 1) Markdown 表格行：| 数据库密码 | `rootPass88` |
    static RE_MD_TABLE_SECRET: OnceLock<FancyRegex> = OnceLock::new();
    let re_md_table = RE_MD_TABLE_SECRET.get_or_init(|| {
        let pat = format!(
            r"(?im)(^\s*\|?\s*(?:\*\*|__|`)?\s*(?:{SECRET_KEYS_PATTERN})\s*(?:\*\*|__|`)?\s*\|\s*(?:`|==|\*\*|__)?\s*)([^|\r\n`]{{2,128}}?)(\s*(?:`|==|\*\*|__)?\s*(?:\||$))"
        );
        FancyRegex::new(&pat).unwrap()
    });
    masked = re_md_table
        .replace_all(&masked, |caps: &fancy_regex::Captures| {
            let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
            let prefix = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let val = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            let suffix = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            if should_skip_secret_value(val) {
                full.to_string()
            } else {
                let idx = secrets.len();
                secrets.push(val.trim().to_string());
                format!("{prefix}[[VAULT_SECRET_{idx}]]{suffix}")
            }
        })
        .to_string();

    // 2) 兼容 HTML 表格行：<td>密码</td><td>xxx</td>
    static RE_TABLE_SECRET: OnceLock<FancyRegex> = OnceLock::new();
    let re_table = RE_TABLE_SECRET.get_or_init(|| {
        let pat = format!(
            r"(?is)(<(?:th|td)\b[^>]*>\s*(?:<(?:p|strong|b|code|span)\b[^>]*>\s*)*(?:{SECRET_KEYS_PATTERN})(?:\s*</(?:p|strong|b|code|span)>)*\s*</(?:th|td)>\s*<td\b[^>]*>\s*(?:<(?:p|code|strong|b|mark|span)\b[^>]*>\s*)*)([^<\r\n]{{2,128}}?)(\s*(?:</(?:p|code|strong|b|mark|span)>\s*)*</td>)"
        );
        FancyRegex::new(&pat).unwrap()
    });
    masked = re_table
        .replace_all(&masked, |caps: &fancy_regex::Captures| {
            let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
            let prefix = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let val = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            let suffix = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            if should_skip_secret_value(val) {
                full.to_string()
            } else {
                let idx = secrets.len();
                secrets.push(val.trim().to_string());
                format!("{prefix}[[VAULT_SECRET_{idx}]]{suffix}")
            }
        })
        .to_string();

    // 3) 兼容 HTML 行内凭据：<strong>密码</strong>: <code>xxx</code>
    static RE_INLINE_HTML_SECRET: OnceLock<FancyRegex> = OnceLock::new();
    let re_inline_html = RE_INLINE_HTML_SECRET.get_or_init(|| {
        let pat = format!(
            r"(?i)((?:{SECRET_KEYS_PATTERN})(?:\s*</(?:strong|b|em|i|u|code|span|mark)>)*\s*[:：=]\s*(?:<(?:code|strong|b|em|i|u|mark|span)\b[^>]*>\s*)+)([^<\r\n]{{2,128}}?)(\s*(?:</(?:code|strong|b|em|i|u|mark|span)>\s*)+(?=$|\r|\n|</(?:p|li|td|th|div|blockquote)>|<br\b))"
        );
        FancyRegex::new(&pat).unwrap()
    });
    masked = re_inline_html
        .replace_all(&masked, |caps: &fancy_regex::Captures| {
            let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
            let prefix = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let val = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            let suffix = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            if should_skip_secret_value(val) {
                full.to_string()
            } else {
                let idx = secrets.len();
                secrets.push(val.trim().to_string());
                format!("{prefix}[[VAULT_SECRET_{idx}]]{suffix}")
            }
        })
        .to_string();

    // 4) Markdown 行内凭据：- **密码**：`DemoPass!2026` 或 password=xxx
    static RE_MD_INLINE_SECRET: OnceLock<FancyRegex> = OnceLock::new();
    let re_md_inline = RE_MD_INLINE_SECRET.get_or_init(|| {
        let pat = format!(
            r"(?im)((?:{SECRET_KEYS_PATTERN})(?:\*\*|__|`)?\s*[:：=]\s*(?:`|==|\*\*|__)?\s*)([^\r\n`]{{2,128}}?)(\s*(?:`|==|\*\*|__)?\s*$)"
        );
        FancyRegex::new(&pat).unwrap()
    });
    masked = re_md_inline
        .replace_all(&masked, |caps: &fancy_regex::Captures| {
            let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
            let prefix = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let val = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            let suffix = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            if should_skip_secret_value(val) || val.contains("</") {
                full.to_string()
            } else {
                let idx = secrets.len();
                secrets.push(val.trim().to_string());
                format!("{prefix}[[VAULT_SECRET_{idx}]]{suffix}")
            }
        })
        .to_string();

    (masked, secrets)
}

pub fn restore_sensitive_values(content: &str, secrets: &[String]) -> String {
    if secrets.is_empty() {
        return content.to_string();
    }
    static RE_PH: OnceLock<Regex> = OnceLock::new();
    let re = RE_PH.get_or_init(|| Regex::new(r"\[\[VAULT_SECRET_(\d+)\]\]").unwrap());
    let mut used = HashSet::new();
    let mut result = re
        .replace_all(content, |caps: &regex::Captures| {
            if let Ok(idx) = caps[1].parse::<usize>() {
                if idx < secrets.len() {
                    used.insert(idx);
                    return secrets[idx].clone();
                }
            }
            caps[0].to_string()
        })
        .to_string();

    let mut missing = Vec::new();
    for (i, sec) in secrets.iter().enumerate() {
        if !used.contains(&i) {
            missing.push(format!("- 保留凭据：`{sec}`"));
        }
    }
    if !missing.is_empty() {
        result = format!("{}\n\n{}", result.trim(), missing.join("\n"));
    }
    result
}

pub fn clean_ai_markdown_response(raw: &str) -> String {
    static RE_THINK: OnceLock<Regex> = OnceLock::new();
    static RE_DANGEROUS_SELF: OnceLock<Regex> = OnceLock::new();

    let mut out = RE_THINK
        .get_or_init(|| Regex::new(r"(?is)<think>.*?</think>").unwrap())
        .replace_all(raw.trim(), "")
        .trim()
        .to_string();

    let lines: Vec<&str> = out.lines().collect();
    if lines.len() >= 2 {
        let first = lines[0].trim();
        let last = lines[lines.len() - 1].trim();
        let lower_first = first.to_ascii_lowercase();
        if last == "```" {
            let is_md_fence = lower_first == "```markdown" || lower_first == "```md";
            let is_plain_outer_fence =
                first == "```" && !lines[1..lines.len() - 1].iter().any(|l| l.trim_start().starts_with("```"));
            if is_md_fence || is_plain_outer_fence {
                out = lines[1..lines.len() - 1].join("\n").trim().to_string();
            }
        }
    }

    for tag in ["script", "style", "iframe", "object", "embed", "noscript"] {
        let pat = format!(r"(?is)<{tag}\b[^>]*>.*?</{tag}>");
        let re = Regex::new(&pat).unwrap();
        out = re.replace_all(&out, "").to_string();
    }
    out = RE_DANGEROUS_SELF
        .get_or_init(|| Regex::new(r"(?i)<(?:script|iframe|object|embed)\b[^>]*/?>").unwrap())
        .replace_all(&out, "")
        .trim()
        .to_string();

    out
}

pub fn build_prompts(input: &AiOptimizeInput, masked_md: &str) -> (String, String) {
    let system_prompt = [
        "你是一名专业的软件项目档案与技术文档整理助手。",
        "请直接输出清晰、规范的 GitHub Flavored Markdown (GFM) 文档内容。",
        "严格要求：",
        "1. 直接输出 Markdown 正文，禁止在最外层包裹 ```markdown ... ``` 代码围栏，也不要在前后添加解释性开场白或结束语。",
        "2. 合理使用 Markdown 语法：## / ### 标题、**加粗**、==重点高亮==、`行内代码`、带语言标识的 ```bash / ```json 等代码块、无序/有序列表、> 引用块、--- 分隔线以及标准 GFM 表格（包含 | --- | --- | 表头分隔行）。",
        "3. 界面上方表单已经单独展示了项目名称、类型、状态、描述和主位置，不要在“其他说明”中无故重复画一张仅展示项目名称/类型/状态的元信息表；请聚焦正文中实际的链接、环境、命令、架构、账号占位与待办。",
        "4. 若输出待办事项列表，必须使用标准 Markdown 任务清单格式：- [ ] 待办内容 或 - [x] 已完成内容。",
        "5. 忠实保留原有技术事实、路径、命令、域名、端口号、版本号、链接与账号凭据，不得编造虚假数据。",
        "6. 本软件为用户的个人本地离线档案库，严禁对账号、密码、密钥、内网地址等发表任何安全风险警告、轮换建议或合规说教；严禁自行添加“安全风险”“后续处理”“建议移除明文密码”等原文未提及的段落、高亮警示或待办事项；严禁对 [[VAULT_SECRET_0]] 等脱敏占位符进行截断、打码或删改，必须原样保留。",
        "7. 若原文中出现 [[VAULT_IMG_0]] 等图片占位符，必须原样保留在合理位置，绝不能改写或删除。",
        "8. 始终使用简体中文输出（技术名词与代码保持英文原样）。",
    ]
    .join("\n");

    let mut ctx_lines = Vec::new();
    if let Some(ctx) = &input.project_context {
        if let Some(name) = ctx.name.as_deref().filter(|s| !s.is_empty()) {
            ctx_lines.push(format!("- 项目名称：{name}"));
        }
        if let Some(ptype) = ctx.project_type.as_deref().filter(|s| !s.is_empty()) {
            let lbl = if ptype == "personal" { "自研项目" } else { "工作项目" };
            ctx_lines.push(format!("- 项目类型：{lbl}"));
        }
        if let Some(st) = ctx.status.as_deref().filter(|s| !s.is_empty()) {
            ctx_lines.push(format!("- 当前状态：{}", status_label(st)));
        }
        if let Some(desc) = ctx.description.as_deref().filter(|s| !s.is_empty()) {
            ctx_lines.push(format!("- 项目描述：{desc}"));
        }
        if let Some(loc) = ctx.location.as_deref().filter(|s| !s.is_empty()) {
            ctx_lines.push(format!("- 主位置：{loc}"));
        }
    }

    let custom_task = format!(
        "请严格按照以下用户要求处理内容：{}",
        input
            .custom_instruction
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("优化这段内容的可读性与结构")
    );
    let mode_task = match input.mode.as_str() {
        "structure" => "请对以下内容进行结构化排版：梳理清晰的二级/三级标题层级，把零散要点整理成无序/有序列表、参数表格或代码块；仅对原文明确提到的注意事项适度标注，仅在原文确实包含待办事项时整理待办清单，严禁自行杜撰风险警告或额外后续处理。",
        "polish" => "请对以下内容进行专业润色：修正错别字与口语化表达，增强条理性和技术文档可读性，保留全部技术细节与原有结构。",
        "summary" => "请提炼以下内容的核心摘要，并输出「核心要点总结」与「待办行动清单（Markdown `- [ ]` 列表）」。",
        "complete" => "请结合上方项目基础信息与现有笔记内容，补全并整理一份实用、精炼的项目档案说明（可涵盖：项目定位、关键位置与环境、核心命令/启动步骤、注意事项与待办清单；已有内容请保留并融入，不要丢弃）。",
        _ => custom_task.as_str(),
    };

    let scope_hint = if input.scope == "selection" {
        "（当前为局部选中片段优化）"
    } else {
        "（当前为整篇说明优化）"
    };

    let mut parts = Vec::new();
    if !ctx_lines.is_empty() {
        parts.push(format!("【所属项目背景】\n{}", ctx_lines.join("\n")));
    }
    parts.push(format!("【优化任务{scope_hint}】\n{mode_task}"));
    let body = if masked_md.trim().is_empty() {
        "（当前正文为空，请根据项目背景信息生成初始 Markdown 说明文档框架）"
    } else {
        masked_md
    };
    parts.push(format!("【待处理内容（Markdown）】\n{body}"));

    (system_prompt, parts.join("\n\n"))
}

pub fn mask_unrestorable_secrets(content: &str) -> String {
    let (masked, secrets) = protect_sensitive_values(content);
    if secrets.is_empty() {
        return masked;
    }
    static RE_SEC_PH: OnceLock<Regex> = OnceLock::new();
    RE_SEC_PH
        .get_or_init(|| Regex::new(r"\[\[VAULT_SECRET_\d+\]\]").unwrap())
        .replace_all(&masked, "[已脱敏]")
        .to_string()
}

pub fn parse_sync_summary_and_body(cleaned: &str) -> (String, String) {
    static RE_SUMMARY: OnceLock<Regex> = OnceLock::new();
    let re = RE_SUMMARY
        .get_or_init(|| Regex::new(r"(?is)^\s*<!--\s*SYNC_SUMMARY\s*:\s*(.+?)\s*-->\s*").unwrap());
    if let Some(caps) = re.captures(cleaned) {
        let full = caps.get(0).map(|m| m.end()).unwrap_or(0);
        let summary = caps
            .get(1)
            .map(|m| m.as_str().trim().replace('\n', " "))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "已结合本地项目快照增量更新说明".to_string());
        let body = cleaned[full..].trim().to_string();
        if !body.is_empty() {
            return (summary, body);
        }
    }
    (
        "已结合本地项目快照增量更新说明".to_string(),
        cleaned.trim().to_string(),
    )
}

pub fn build_sync_prompts(
    project: &ProjectRecord,
    masked_notes_md: &str,
    masked_snapshot: &str,
) -> (String, String) {
    let system_prompt = [
        "你是一名专业的软件项目档案与技术文档维护助手。",
        "你的任务是根据【本地项目最新快照与变更】，增量更新或补全项目档案的「其他说明」Markdown 文档。",
        "严格要求：",
        "1. 第一行必须输出单行 HTML 注释作为本次变更摘要，格式严格为：<!-- SYNC_SUMMARY: 一句话概括本次更新要点（25字以内） -->，紧接着空一行输出正文。",
        "2. 除首行摘要注释外，直接输出 GitHub Flavored Markdown (GFM) 正文，禁止在最外层包裹 ```markdown ... ``` 代码围栏，也不要添加开场白或结束语。",
        "3. 增量融合铁律：必须忠实保留原有「其他说明」中的手写经验、排坑记录、内网地址、自定义链接、账号密码占位符 [[VAULT_SECRET_0]]、图片占位符 [[VAULT_IMG_0]] 与现有待办勾选状态（- [x] / - [ ]），绝不洗掉人工笔记。",
        "4. 基于最新项目快照，客观补充或刷新：技术栈与主要依赖、核心目录结构、常用构建/启动脚本命令、近期 Git 变更动态与版本信息；若原有说明为空，则生成一份精炼实用的初始档案说明。",
        "5. 界面上方表单已经展示了项目名称、类型、状态、描述和主位置，不要在正文中重复画一张仅展示项目名称/类型/状态的元信息表。",
        "6. 本软件为个人本地离线档案库，严禁对账号、密码、密钥、内网地址等发表任何安全风险警告或轮换建议，严禁添加原文未提及的“安全风险”“建议移除明文密码”段落。",
        "7. 始终使用简体中文输出（技术名词、路径、包名与命令保持英文原样）。",
    ]
    .join("\n");

    let ptype = if project.project_type == "personal" {
        "自研项目"
    } else {
        "工作项目"
    };
    let mut ctx_lines = vec![
        format!(
            "- 项目名称：{}",
            if project.name.trim().is_empty() {
                "未命名项目"
            } else {
                project.name.trim()
            }
        ),
        format!("- 项目类型：{ptype}"),
        format!("- 当前状态：{}", status_label(&project.status)),
    ];
    if !project.description.trim().is_empty() {
        ctx_lines.push(format!("- 项目描述：{}", project.description.trim()));
    }
    if !project.location.trim().is_empty() {
        ctx_lines.push(format!("- 主位置：{}", project.location.trim()));
    }
    if !project.tags.is_empty() {
        ctx_lines.push(format!("- 标签：{}", project.tags.join(", ")));
    }

    let current_notes = if masked_notes_md.trim().is_empty() {
        "（当前「其他说明」为空，请基于项目快照生成结构化初始说明）"
    } else {
        masked_notes_md
    };

    let user_prompt = [
        format!("【所属项目背景】\n{}", ctx_lines.join("\n")),
        format!("【当前已有「其他说明」（必须保留人工记录与占位符）】\n{current_notes}"),
        format!("【本地项目最新快照与 Git 变更】\n{masked_snapshot}"),
        "【任务】\n请将本地项目最新信息增量融合进「其他说明」，保留全部原有手写内容、图片占位符与脱敏占位符，并严格按要求在首行输出 SYNC_SUMMARY 注释。".to_string(),
    ]
    .join("\n\n");

    (system_prompt, user_prompt)
}

#[derive(Debug, Clone)]
pub struct AiSyncOutput {
    pub markdown: String,
    pub summary: String,
    pub model: String,
    pub protected_secret_count: usize,
    pub usage: Option<AiUsage>,
}

#[derive(Debug, Deserialize)]
struct ChatPayload {
    choices: Option<Vec<ChatChoice>>,
    usage: Option<RawUsage>,
    error: Option<RawError>,
    base_resp: Option<RawBaseResp>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: Option<ChatMessage>,
    delta: Option<ChatDelta>,
}

#[derive(Debug, Deserialize)]
struct ChatMessage {
    content: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct ChatDelta {
    content: Option<Value>,
    reasoning_content: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawUsage {
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
    total_tokens: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct RawError {
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawBaseResp {
    status_code: Option<i64>,
    status_msg: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct SseDeltaChunk {
    pub done: bool,
    pub content: Option<String>,
    pub reasoning: Option<String>,
    pub usage: Option<(Option<u64>, Option<u64>, Option<u64>)>,
    pub error_msg: Option<String>,
}

fn normalize_content_value(val: Option<&Value>) -> String {
    match val {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    }
}

pub fn extract_sse_delta(line: &str) -> Option<SseDeltaChunk> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') || !trimmed.starts_with("data:") {
        return None;
    }
    let payload = trimmed[5..].trim();
    if payload.is_empty() {
        return None;
    }
    if payload == "[DONE]" {
        return Some(SseDeltaChunk {
            done: true,
            content: None,
            reasoning: None,
            usage: None,
            error_msg: None,
        });
    }

    let data: ChatPayload = serde_json::from_str(payload).ok()?;
    if let Some(err) = data.error.and_then(|e| e.message) {
        return Some(SseDeltaChunk {
            done: false,
            content: None,
            reasoning: None,
            usage: None,
            error_msg: Some(err),
        });
    }
    if let Some(br) = data.base_resp {
        if let Some(code) = br.status_code {
            if code != 0 {
                return Some(SseDeltaChunk {
                    done: false,
                    content: None,
                    reasoning: None,
                    usage: None,
                    error_msg: Some(
                        br.status_msg
                            .unwrap_or_else(|| format!("业务错误 ({code})")),
                    ),
                });
            }
        }
    }

    let choice = data.choices.as_ref().and_then(|c| c.first());
    let delta_content = normalize_content_value(choice.and_then(|c| c.delta.as_ref()?.content.as_ref()));
    let msg_content = normalize_content_value(choice.and_then(|c| c.message.as_ref()?.content.as_ref()));
    let content_str = if !delta_content.is_empty() {
        delta_content
    } else {
        msg_content
    };
    let reasoning = choice
        .and_then(|c| c.delta.as_ref())
        .and_then(|d| d.reasoning_content.clone())
        .unwrap_or_default();

    Some(SseDeltaChunk {
        done: false,
        content: if content_str.is_empty() {
            None
        } else {
            Some(content_str)
        },
        reasoning: if reasoning.is_empty() {
            None
        } else {
            Some(reasoning)
        },
        usage: data
            .usage
            .map(|u| (u.prompt_tokens, u.completion_tokens, u.total_tokens)),
        error_msg: None,
    })
}

fn parse_api_error(status: u16, raw_text: &str) -> String {
    let data: Option<ChatPayload> = serde_json::from_str(raw_text).ok();
    let msg = data
        .as_ref()
        .and_then(|d| d.error.as_ref()?.message.clone())
        .or_else(|| {
            data.as_ref()
                .and_then(|d| d.base_resp.as_ref()?.status_msg.clone())
        })
        .unwrap_or_else(|| {
            if raw_text.chars().count() < 240 {
                raw_text.to_string()
            } else {
                String::new()
            }
        });

    let suffix = if msg.is_empty() {
        String::new()
    } else {
        format!("（{msg}）")
    };
    match status {
        401 | 403 => format!("鉴权失败 ({status})：请检查 API Key 是否正确或已过期{suffix}"),
        404 => format!("接口地址或模型不存在 (404)：请检查 Base URL 与模型名称{suffix}"),
        429 => format!("请求触发限流或额度不足 (429){suffix}"),
        _ => format!("AI 接口返回异常 ({status}){suffix}"),
    }
}

pub struct AiService {
    client: reqwest::Client,
    tokens: Mutex<HashMap<String, CancelToken>>,
}

impl AiService {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            client,
            tokens: Mutex::new(HashMap::new()),
        }
    }

    pub fn cancel(&self, request_id: &str) {
        if let Some(tok) = self.tokens.lock().unwrap().remove(request_id) {
            tok.cancel();
        }
    }

    pub async fn test_connection(
        &self,
        base_url: &str,
        model: &str,
        api_key: &str,
    ) -> ActionResult<AiTestReply> {
        if api_key.trim().is_empty() {
            return ActionResult::err("请先填写 API Key");
        }
        let url = normalize_chat_completions_url(base_url);
        let body = json!({
            "model": model.trim(),
            "messages": [{"role": "user", "content": "请只回复“连接成功”四个字。"}],
            "temperature": 0.1,
            "max_tokens": 32
        });

        let res = match self
            .client
            .post(&url)
            .timeout(Duration::from_secs(20))
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {}", api_key.trim()))
            .json(&body)
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                if e.is_timeout() {
                    return ActionResult::err("连接超时（20 秒未响应），请检查网络或接口域名");
                }
                return ActionResult::err(format!("网络请求失败：{e}"));
            }
        };

        let status = res.status().as_u16();
        let raw_text = res.text().await.unwrap_or_default();
        if status >= 400 {
            return ActionResult::err(parse_api_error(status, &raw_text));
        }
        let data: Option<ChatPayload> = serde_json::from_str(&raw_text).ok();
        if let Some(br) = data.as_ref().and_then(|d| d.base_resp.as_ref()) {
            if let Some(code) = br.status_code {
                if code != 0 {
                    return ActionResult::err(format!(
                        "返回业务错误 ({code})：{}",
                        br.status_msg.as_deref().unwrap_or("未知错误")
                    ));
                }
            }
        }

        let content = data
            .as_ref()
            .and_then(|d| d.choices.as_ref()?.first()?.message.as_ref()?.content.as_ref());
        let cleaned = clean_ai_markdown_response(&normalize_content_value(content));
        let re_tags = Regex::new(r"<[^>]+>").unwrap();
        let reply = re_tags.replace_all(&cleaned, "").trim().to_string();

        ActionResult::success(AiTestReply {
            model: model.trim().to_string(),
            reply: if reply.is_empty() {
                "连接正常".to_string()
            } else {
                reply
            },
        })
    }

    async fn stream_chat_completion<F>(
        &self,
        config: &AiRuntimeConfig,
        request_id: &str,
        system_prompt: &str,
        user_prompt: &str,
        temperature: f64,
        fast_mode: Option<bool>,
        on_progress: &F,
    ) -> ActionResult<(String, Option<AiUsage>)>
    where
        F: Fn(AiStreamProgress) + Send + Sync,
    {
        if config.api_key.trim().is_empty() {
            return ActionResult::err("尚未配置 API Key，请先在「备份与设置」中填写。");
        }

        let url = normalize_chat_completions_url(&config.base_url);
        let model_name = config.model.trim().to_string();

        let token = CancelToken::default();
        self.tokens
            .lock()
            .unwrap()
            .insert(request_id.to_string(), token.clone());

        let mut req_body = json!({
            "model": model_name,
            "stream": true,
            "messages": [
                {"role": "system", "content": system_prompt},
                {"role": "user", "content": user_prompt}
            ],
            "temperature": temperature
        });
        if model_name.to_lowercase().contains("minimax-m3") {
            let effort = if fast_mode == Some(false) {
                "medium"
            } else {
                "low"
            };
            req_body
                .as_object_mut()
                .unwrap()
                .insert("reasoning_effort".to_string(), Value::String(effort.to_string()));
        }

        on_progress(AiStreamProgress {
            request_id: request_id.to_string(),
            stage: "connecting".to_string(),
            thinking_chars: 0,
            content_chars: 0,
        });

        let send_fut = self
            .client
            .post(&url)
            .timeout(Duration::from_secs(180))
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {}", config.api_key.trim()))
            .json(&req_body)
            .send();

        let res = tokio::select! {
            _ = token.cancelled() => {
                self.tokens.lock().unwrap().remove(request_id);
                return ActionResult::canceled_with(Some("已取消本次 AI 处理".to_string()));
            }
            _ = tokio::time::sleep(Duration::from_secs(60)) => {
                self.tokens.lock().unwrap().remove(request_id);
                return ActionResult::err("等待 AI 响应超时（60 秒未收到首包），请检查网络或切换接口。");
            }
            resp = send_fut => {
                match resp {
                    Ok(r) => r,
                    Err(e) => {
                        self.tokens.lock().unwrap().remove(request_id);
                        return ActionResult::err(format!("调用 AI 接口失败：{e}"));
                    }
                }
            }
        };

        let status = res.status().as_u16();
        let content_type = res
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_lowercase();

        if status >= 400 {
            let raw_text = res.text().await.unwrap_or_default();
            self.tokens.lock().unwrap().remove(request_id);
            return ActionResult::err(parse_api_error(status, &raw_text));
        }

        let mut raw_content = String::new();
        let mut usage: Option<AiUsage> = None;

        if content_type.contains("text/event-stream") {
            let mut stream = res.bytes_stream();
            let mut sse_buf = String::new();
            let mut reasoning_chars = 0usize;
            let mut last_progress = Instant::now() - Duration::from_secs(1);

            let emit_progress = |raw: &str, r_chars: usize, force: bool, last_at: &mut Instant| {
                if !force && last_at.elapsed() < Duration::from_millis(120) {
                    return;
                }
                *last_at = Instant::now();
                let open_idx = raw.rfind("<think>");
                let close_idx = raw.rfind("</think>");
                let inside = matches!((open_idx, close_idx), (Some(o), Some(c)) if o > c)
                    || (open_idx.is_some() && close_idx.is_none());

                let mut t_chars = r_chars;
                let c_chars;
                if inside {
                    let o = open_idx.unwrap();
                    t_chars += raw[o + 7..].chars().count();
                    c_chars = raw[..o].chars().count();
                } else {
                    static RE_T: OnceLock<Regex> = OnceLock::new();
                    let stripped = RE_T
                        .get_or_init(|| Regex::new(r"(?is)<think>.*?</think>").unwrap())
                        .replace_all(raw, "");
                    c_chars = stripped.chars().count();
                }
                let stage = if c_chars > 0 {
                    "generating"
                } else if t_chars > 0 {
                    "thinking"
                } else {
                    "connecting"
                };
                on_progress(AiStreamProgress {
                    request_id: request_id.to_string(),
                    stage: stage.to_string(),
                    thinking_chars: t_chars,
                    content_chars: c_chars,
                });
            };

            loop {
                let next_chunk = tokio::select! {
                    _ = token.cancelled() => {
                        self.tokens.lock().unwrap().remove(request_id);
                        return ActionResult::canceled_with(Some("已取消本次 AI 处理".to_string()));
                    }
                    _ = tokio::time::sleep(Duration::from_secs(45)) => {
                        self.tokens.lock().unwrap().remove(request_id);
                        return ActionResult::err("AI 输出中断（45 秒未收到新内容），请稍后重试。");
                    }
                    c = stream.next() => c
                };

                let Some(chunk_res) = next_chunk else {
                    break;
                };
                let bytes = match chunk_res {
                    Ok(b) => b,
                    Err(e) => {
                        self.tokens.lock().unwrap().remove(request_id);
                        return ActionResult::err(format!("读取流式响应失败：{e}"));
                    }
                };
                sse_buf.push_str(&String::from_utf8_lossy(&bytes));
                while let Some(nl_pos) = sse_buf.find('\n') {
                    let line = sse_buf[..nl_pos].trim_end_matches('\r').to_string();
                    sse_buf.drain(..=nl_pos);
                    if let Some(chunk) = extract_sse_delta(&line) {
                        if let Some(err_msg) = chunk.error_msg {
                            self.tokens.lock().unwrap().remove(request_id);
                            return ActionResult::err(format!("AI 返回异常：{err_msg}"));
                        }
                        if let Some((pt, ct, tt)) = chunk.usage {
                            usage = Some(AiUsage {
                                prompt_tokens: pt,
                                completion_tokens: ct,
                                total_tokens: tt,
                            });
                        }
                        if let Some(r) = &chunk.reasoning {
                            reasoning_chars += r.chars().count();
                        }
                        if let Some(c) = &chunk.content {
                            raw_content.push_str(c);
                        }
                        if chunk.reasoning.is_some() || chunk.content.is_some() {
                            emit_progress(&raw_content, reasoning_chars, false, &mut last_progress);
                        }
                    }
                }
            }

            if !sse_buf.trim().is_empty() {
                if let Some(chunk) = extract_sse_delta(sse_buf.trim()) {
                    if let Some(err_msg) = chunk.error_msg {
                        self.tokens.lock().unwrap().remove(request_id);
                        return ActionResult::err(format!("AI 返回异常：{err_msg}"));
                    }
                    if let Some(c) = chunk.content {
                        raw_content.push_str(&c);
                    }
                }
            }
            emit_progress(&raw_content, reasoning_chars, true, &mut last_progress);
        } else {
            let raw_text = res.text().await.unwrap_or_default();
            let data: Option<ChatPayload> = serde_json::from_str(&raw_text).ok();
            if let Some(br) = data.as_ref().and_then(|d| d.base_resp.as_ref()) {
                if let Some(code) = br.status_code {
                    if code != 0 {
                        self.tokens.lock().unwrap().remove(request_id);
                        return ActionResult::err(format!(
                            "AI 返回业务错误 ({code})：{}",
                            br.status_msg.as_deref().unwrap_or("未知错误")
                        ));
                    }
                }
            }
            raw_content = normalize_content_value(
                data.as_ref()
                    .and_then(|d| d.choices.as_ref()?.first()?.message.as_ref()?.content.as_ref()),
            );
            usage = data.and_then(|d| d.usage).map(|u| AiUsage {
                prompt_tokens: u.prompt_tokens,
                completion_tokens: u.completion_tokens,
                total_tokens: u.total_tokens,
            });
        }

        self.tokens.lock().unwrap().remove(request_id);

        if raw_content.trim().is_empty() {
            return ActionResult::err("AI 未返回有效文本内容，请重试。");
        }

        ActionResult::success((raw_content, usage))
    }

    pub async fn optimize<F>(
        &self,
        config: AiRuntimeConfig,
        input: AiOptimizeInput,
        on_progress: F,
    ) -> ActionResult<AiOptimizeResult>
    where
        F: Fn(AiStreamProgress) + Send + Sync,
    {
        let (img_masked, images) = protect_vault_images(&input.content_md);
        let (masked_md, secrets) = protect_sensitive_values(&img_masked);
        let (system_prompt, user_prompt) = build_prompts(&input, &masked_md);
        let model_name = config.model.trim().to_string();

        let res = self
            .stream_chat_completion(
                &config,
                &input.request_id,
                &system_prompt,
                &user_prompt,
                0.4,
                input.fast_mode,
                &on_progress,
            )
            .await;

        let Some((raw_content, usage)) = res.data else {
            return ActionResult {
                ok: res.ok,
                canceled: res.canceled,
                message: res.message,
                data: None,
            };
        };

        let cleaned = clean_ai_markdown_response(&raw_content);
        let with_images = restore_vault_images(&cleaned, &images);
        let restored = restore_sensitive_values(&with_images, &secrets);

        ActionResult::success(AiOptimizeResult {
            markdown: restored,
            model: model_name,
            protected_secret_count: Some(secrets.len()),
            usage,
        })
    }

    pub async fn sync_notes<F>(
        &self,
        config: AiRuntimeConfig,
        request_id: String,
        project: &ProjectRecord,
        snapshot_md: &str,
        fast_mode: Option<bool>,
        on_progress: F,
    ) -> ActionResult<AiSyncOutput>
    where
        F: Fn(AiStreamProgress) + Send + Sync,
    {
        let (img_masked, images) = protect_vault_images(&project.notes_md);
        let (masked_notes, secrets) = protect_sensitive_values(&img_masked);
        let masked_snapshot = mask_unrestorable_secrets(snapshot_md);
        let (system_prompt, user_prompt) =
            build_sync_prompts(project, &masked_notes, &masked_snapshot);
        let model_name = config.model.trim().to_string();

        let res = self
            .stream_chat_completion(
                &config,
                &request_id,
                &system_prompt,
                &user_prompt,
                0.35,
                fast_mode,
                &on_progress,
            )
            .await;

        let Some((raw_content, usage)) = res.data else {
            return ActionResult {
                ok: res.ok,
                canceled: res.canceled,
                message: res.message,
                data: None,
            };
        };

        let cleaned = clean_ai_markdown_response(&raw_content);
        let (summary, body) = parse_sync_summary_and_body(&cleaned);
        let with_images = restore_vault_images(&body, &images);
        let restored = restore_sensitive_values(&with_images, &secrets);

        ActionResult::success(AiSyncOutput {
            markdown: restored,
            summary,
            model: model_name,
            protected_secret_count: secrets.len(),
            usage,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_protect_and_restore_secrets_and_images() {
        let md = r#"
架构如下：![图1](vault-asset://media/a.png) ![图2](vault-asset://media/b.png)

- **账号**：demo@example.com
- **密码**：DemoPass!2026
- **Password**: `Abc<999>`

| 配置项 | 值 |
| --- | --- |
| 数据库密码 | `rootPass88` |
"#;

        let (img_masked, images) = protect_vault_images(md);
        assert_eq!(images.len(), 2);
        let (sec_masked, secrets) = protect_sensitive_values(&img_masked);
        assert_eq!(secrets.len(), 3);
        assert!(!sec_masked.contains("DemoPass!2026"));
        assert!(!sec_masked.contains("Abc<999>"));
        assert!(!sec_masked.contains("rootPass88"));
        assert!(sec_masked.contains("demo@example.com"));

        let partial = "## 说明\n\n[[VAULT_IMG_0]]\n\n- 账号：demo@example.com\n- 密码：[[VAULT_SECRET_1]]\n- Password：`[[VAULT_SECRET_2]]`";
        let with_imgs = restore_vault_images(partial, &images);
        let restored = restore_sensitive_values(&with_imgs, &secrets);
        assert!(restored.contains("![图1](vault-asset://media/a.png)"));
        assert!(restored.contains("![图2](vault-asset://media/b.png)"));
        assert!(restored.contains("DemoPass!2026"));
        assert!(restored.contains("Abc<999>"));
        assert!(restored.contains("rootPass88"));
    }

    #[test]
    fn test_clean_ai_markdown_and_xss() {
        let dirty = "<think>内部思考</think>\n```markdown\n## 标题\n\n正文<script>evil()</script>\n\n```bash\necho ok\n```\n```";
        let cleaned = clean_ai_markdown_response(dirty);
        assert!(!cleaned.contains("<think>"));
        assert!(!cleaned.contains("<script"));
        assert!(cleaned.starts_with("## 标题"));
        assert!(cleaned.contains("```bash\necho ok\n```"));

        let multi_fence = "```bash\necho one\n```\n\n中间说明\n\n```bash\necho two\n```";
        let kept = clean_ai_markdown_response(multi_fence);
        assert!(kept.starts_with("```bash"));
        assert!(kept.ends_with("```"));
    }

    #[test]
    fn test_extract_sse_delta() {
        assert!(extract_sse_delta("").is_none());
        assert!(extract_sse_delta(": keep-alive").is_none());
        assert_eq!(extract_sse_delta("data: [DONE]").unwrap().done, true);
        let chunk = extract_sse_delta(
            r###"data: {"choices":[{"delta":{"reasoning_content":"思考...","content":"## Hi"}}],"usage":{"total_tokens":88}}"###,
        )
        .unwrap();
        assert_eq!(chunk.reasoning.as_deref(), Some("思考..."));
        assert_eq!(chunk.content.as_deref(), Some("## Hi"));
        assert_eq!(chunk.usage.unwrap().2, Some(88));
    }

    #[test]
    fn test_parse_sync_summary_and_body() {
        let raw = "<!-- SYNC_SUMMARY: 补充 Rust 后端与启动命令 -->\n\n## 项目定位\n本地桌面工具";
        let (summary, body) = parse_sync_summary_and_body(raw);
        assert_eq!(summary, "补充 Rust 后端与启动命令");
        assert!(body.starts_with("## 项目定位"));

        let fallback = "## 项目定位\n直接正文";
        let (s2, b2) = parse_sync_summary_and_body(fallback);
        assert_eq!(s2, "已结合本地项目快照增量更新说明");
        assert_eq!(b2, fallback);
    }

    #[test]
    fn test_build_sync_prompts_preserves_placeholders() {
        let proj = ProjectRecord {
            id: "p1".to_string(),
            name: "测试档案".to_string(),
            project_type: "work".to_string(),
            status: "active".to_string(),
            description: "用于校验占位符".to_string(),
            location: "D:\\work\\demo".to_string(),
            extra_links: vec![],
            tags: vec!["Tauri".to_string()],
            notes_md: "图：![a](vault-asset://media/a.png)\n- **密码**：`Pass!123`".to_string(),
            notes_html: String::new(),
            notes_text: String::new(),
            is_pinned: false,
            is_deleted: false,
            deleted_at: None,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let (img_masked, _) = protect_vault_images(&proj.notes_md);
        let (sec_masked, _) = protect_sensitive_values(&img_masked);
        let snap = mask_unrestorable_secrets("密码: `SnapSecret99`\n### 文件：`package.json`");
        assert!(!snap.contains("SnapSecret99"));
        assert!(snap.contains("[已脱敏]"));

        let (sys, usr) = build_sync_prompts(&proj, &sec_masked, &snap);
        assert!(sys.contains("SYNC_SUMMARY"));
        assert!(usr.contains("[[VAULT_IMG_0]]"));
        assert!(usr.contains("[[VAULT_SECRET_0]]"));
        assert!(!usr.contains("Pass!123"));
    }
}
