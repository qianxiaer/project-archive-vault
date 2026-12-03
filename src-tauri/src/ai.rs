use crate::config::AiRuntimeConfig;
use crate::models::{ActionResult, AiOptimizeInput, AiOptimizeResult, AiStreamProgress, AiTestReply, AiUsage};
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

pub fn protect_vault_images(html: &str) -> (String, Vec<String>) {
    static RE_IMG: OnceLock<Regex> = OnceLock::new();
    let re = RE_IMG.get_or_init(|| Regex::new(r"(?i)<img\b[^>]*>").unwrap());
    let mut images = Vec::new();
    let masked = re
        .replace_all(html, |caps: &regex::Captures| {
            let idx = images.len();
            images.push(caps[0].to_string());
            format!("[[VAULT_IMG_{idx}]]")
        })
        .to_string();
    (masked, images)
}

pub fn restore_vault_images(html: &str, images: &[String]) -> String {
    if images.is_empty() {
        return html.to_string();
    }
    static RE_PH: OnceLock<Regex> = OnceLock::new();
    let re = RE_PH.get_or_init(|| Regex::new(r"\[\[VAULT_IMG_(\d+)\]\]").unwrap());
    let mut used = HashSet::new();
    let mut result = re
        .replace_all(html, |caps: &regex::Captures| {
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
            missing.push(format!("<p>{img}</p>"));
        }
    }
    if !missing.is_empty() {
        result = format!("{}\n{}", result.trim(), missing.join("\n"));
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

pub fn protect_sensitive_values(html: &str) -> (String, Vec<String>) {
    let mut secrets: Vec<String> = Vec::new();
    let mut masked = html.to_string();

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

    static RE_INLINE_SECRET: OnceLock<FancyRegex> = OnceLock::new();
    let re_inline = RE_INLINE_SECRET.get_or_init(|| {
        let pat = format!(
            r"(?i)((?:{SECRET_KEYS_PATTERN})(?:\s*</(?:strong|b|em|i|u|code|span|mark)>)*\s*[:：=]\s*(?:<(?:code|strong|b|em|i|u|mark|span)\b[^>]*>\s*)*)([^<\r\n]{{2,128}}?)(\s*(?:</(?:code|strong|b|em|i|u|mark|span)>\s*)*(?=$|\r|\n|</(?:p|li|td|th|div|blockquote)>|<br\b))"
        );
        FancyRegex::new(&pat).unwrap()
    });

    masked = re_inline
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

    (masked, secrets)
}

fn escape_html_basic(str_val: &str) -> String {
    str_val
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn restore_sensitive_values(html: &str, secrets: &[String]) -> String {
    if secrets.is_empty() {
        return html.to_string();
    }
    static RE_PH: OnceLock<Regex> = OnceLock::new();
    let re = RE_PH.get_or_init(|| Regex::new(r"\[\[VAULT_SECRET_(\d+)\]\]").unwrap());
    let mut used = HashSet::new();
    let mut result = re
        .replace_all(html, |caps: &regex::Captures| {
            if let Ok(idx) = caps[1].parse::<usize>() {
                if idx < secrets.len() {
                    used.insert(idx);
                    return escape_html_basic(&secrets[idx]);
                }
            }
            caps[0].to_string()
        })
        .to_string();

    let mut missing = Vec::new();
    for (i, sec) in secrets.iter().enumerate() {
        if !used.contains(&i) {
            missing.push(format!("<p>保留凭据：<code>{}</code></p>", escape_html_basic(sec)));
        }
    }
    if !missing.is_empty() {
        result = format!("{}{}", result.trim(), missing.join(""));
    }
    result
}

fn normalize_table_block(table_inner: &str) -> String {
    static RE_COLGROUP: OnceLock<Regex> = OnceLock::new();
    static RE_THEAD: OnceLock<Regex> = OnceLock::new();
    static RE_GAP: OnceLock<Regex> = OnceLock::new();
    static RE_CELL: OnceLock<Regex> = OnceLock::new();
    static RE_HAS_BLOCK: OnceLock<Regex> = OnceLock::new();
    static RE_EMPTY_TR: OnceLock<Regex> = OnceLock::new();

    let inner = RE_COLGROUP
        .get_or_init(|| Regex::new(r"(?is)<colgroup\b[^>]*>.*?</colgroup>").unwrap())
        .replace_all(table_inner, "");
    let inner = RE_THEAD
        .get_or_init(|| Regex::new(r"(?i)</?(?:thead|tbody|tfoot)\b[^>]*>").unwrap())
        .replace_all(&inner, "");
    let inner = RE_GAP
        .get_or_init(|| Regex::new(r">\s+<").unwrap())
        .replace_all(&inner, "><");
    let inner = inner.trim();

    let re_cell =
        RE_CELL.get_or_init(|| Regex::new(r"(?is)<(th|td)\b([^>]*)>(.*?)</(?:th|td)>").unwrap());
    let re_block = RE_HAS_BLOCK
        .get_or_init(|| Regex::new(r"(?i)<(?:p|ul|ol|h[1-6]|blockquote|pre)\b").unwrap());

    let inner = re_cell
        .replace_all(inner, |caps: &regex::Captures| {
            let tag = caps[1].to_lowercase();
            let attrs = &caps[2];
            let cell = caps[3].trim();
            let wrapped = if cell.is_empty() {
                "<p></p>".to_string()
            } else if re_block.is_match(cell) {
                cell.to_string()
            } else {
                format!("<p>{cell}</p>")
            };
            format!("<{tag}{attrs}>{wrapped}</{tag}>")
        })
        .to_string();

    let inner = RE_EMPTY_TR
        .get_or_init(|| Regex::new(r"(?i)<tr\b[^>]*>\s*</tr>").unwrap())
        .replace_all(&inner, "");
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("<table><tbody>{trimmed}</tbody></table>")
    }
}

pub fn normalize_tiptap_html(html: &str) -> String {
    if html.is_empty() {
        return String::new();
    }
    static RE_PRE: OnceLock<Regex> = OnceLock::new();
    static RE_TABLE: OnceLock<Regex> = OnceLock::new();
    static RE_STRUCT_GAP: OnceLock<FancyRegex> = OnceLock::new();
    static RE_PRE_PH: OnceLock<Regex> = OnceLock::new();

    let mut pre_blocks = Vec::new();
    let out = RE_PRE
        .get_or_init(|| Regex::new(r"(?is)<pre\b[^>]*>.*?</pre>").unwrap())
        .replace_all(html, |caps: &regex::Captures| {
            let idx = pre_blocks.len();
            pre_blocks.push(caps[0].to_string());
            format!("[[VAULT_PRE_{idx}]]")
        })
        .to_string();

    let out = RE_TABLE
        .get_or_init(|| Regex::new(r"(?is)<table\b[^>]*>(.*?)</table>").unwrap())
        .replace_all(&out, |caps: &regex::Captures| normalize_table_block(&caps[1]))
        .to_string();

    let re_gap = RE_STRUCT_GAP.get_or_init(|| {
        FancyRegex::new(
            r"(?i)(</?(?:ul|ol|li|blockquote|p|h[1-6]|hr|div|table|tbody|tr|th|td)\b[^>]*>)\s+(?=</?(?:ul|ol|li|blockquote|p|h[1-6]|hr|div|table|tbody|tr|th|td)\b[^>]*>)"
        ).unwrap()
    });
    let out = re_gap.replace_all(&out, "$1").to_string();

    let out = RE_PRE_PH
        .get_or_init(|| Regex::new(r"\[\[VAULT_PRE_(\d+)\]\]").unwrap())
        .replace_all(&out, |caps: &regex::Captures| {
            if let Ok(idx) = caps[1].parse::<usize>() {
                if idx < pre_blocks.len() {
                    return pre_blocks[idx].clone();
                }
            }
            caps[0].to_string()
        })
        .to_string();

    out.trim().to_string()
}

pub fn clean_ai_html_response(raw: &str) -> String {
    let mut out = raw.trim().to_string();

    static RE_THINK: OnceLock<Regex> = OnceLock::new();
    static RE_FENCE: OnceLock<Regex> = OnceLock::new();
    static RE_BODY: OnceLock<Regex> = OnceLock::new();
    static RE_DANGEROUS: OnceLock<Regex> = OnceLock::new();
    static RE_DANGEROUS_SELF: OnceLock<Regex> = OnceLock::new();
    static RE_ON_ATTR: OnceLock<Regex> = OnceLock::new();
    static RE_JS_URL: OnceLock<Regex> = OnceLock::new();
    static RE_HAS_BLOCK: OnceLock<Regex> = OnceLock::new();
    static RE_PARA_SPLIT: OnceLock<Regex> = OnceLock::new();

    out = RE_THINK
        .get_or_init(|| Regex::new(r"(?is)<think>.*?</think>").unwrap())
        .replace_all(&out, "")
        .trim()
        .to_string();

    if let Some(caps) = RE_FENCE
        .get_or_init(|| Regex::new(r"(?is)^```(?:html|xml)?\s*\r?\n([\s\S]*?)\r?\n?```$").unwrap())
        .captures(&out)
    {
        out = caps[1].trim().to_string();
    }

    if let Some(caps) = RE_BODY
        .get_or_init(|| Regex::new(r"(?is)<body[^>]*>(.*?)</body>").unwrap())
        .captures(&out)
    {
        out = caps[1].trim().to_string();
    }

    for tag in ["script", "style", "iframe", "object", "embed", "noscript"] {
        let pat = format!(r"(?is)<{tag}\b[^>]*>.*?</{tag}>");
        let re = Regex::new(&pat).unwrap();
        out = re.replace_all(&out, "").to_string();
    }
    let _ = RE_DANGEROUS;
    out = RE_DANGEROUS_SELF
        .get_or_init(|| Regex::new(r"(?i)<(?:script|iframe|object|embed)\b[^>]*/?>").unwrap())
        .replace_all(&out, "")
        .to_string();
    out = RE_ON_ATTR
        .get_or_init(|| Regex::new(r#"(?i)\s+on[a-z]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)"#).unwrap())
        .replace_all(&out, "")
        .to_string();
    out = RE_JS_URL
        .get_or_init(|| Regex::new(r#"(?i)(href|src)\s*=\s*["']\s*javascript:[^"']*["']"#).unwrap())
        .replace_all(&out, "$1=\"#\"")
        .trim()
        .to_string();

    let has_block = RE_HAS_BLOCK
        .get_or_init(|| Regex::new(r"(?i)<(?:p|h[1-6]|ul|ol|table|blockquote|pre)\b").unwrap())
        .is_match(&out);
    if !out.is_empty() && !has_block {
        let re_split = RE_PARA_SPLIT.get_or_init(|| Regex::new(r"\n{2,}").unwrap());
        out = re_split
            .split(&out)
            .map(|para| {
                let escaped = escape_html_basic(para.trim()).replace('\n', "<br />");
                format!("<p>{escaped}</p>")
            })
            .collect::<Vec<_>>()
            .join("\n");
    }

    normalize_tiptap_html(&out)
}

pub fn build_prompts(input: &AiOptimizeInput, masked_html: &str) -> (String, String) {
    let system_prompt = [
        "你是一名专业的软件项目档案与技术文档整理助手。",
        "请直接输出可直接放入 Tiptap 富文本编辑器的干净语义化 HTML 片段。",
        "严格要求：",
        "1. 只输出 HTML 片段，禁止包含 ```html 代码围栏、<!DOCTYPE>、<html>、<head>、<body> 等外壳，也不要在前后添加解释性开场白或结束语。",
        "2. 仅使用安全常用标签：<h2>, <h3>, <p>, <strong>, <em>, <u>, <s>, <mark>, <code>, <pre><code>...</code></pre>, <ul>, <ol>, <li>, <blockquote>, <table><tbody><tr><th>/<td>, <hr />, <a href=\"...\">。",
        "3. 若输出表格，必须严格写成紧凑单行且不含 <thead>，单元格内用 <p> 包裹（例如：<table><tbody><tr><th><p>列1</p></th><th><p>列2</p></th></tr><tr><td><p>值1</p></td><td><p>值2</p></td></tr></tbody></table>），严禁在表格标签间加换行或缩进，也不要输出空表格行/列。",
        "4. 界面上方表单已经单独展示了项目名称、类型、状态、描述和主位置，不要在“其他说明”中无故重复画一张仅展示项目名称/类型/状态的元信息表；请聚焦正文中实际的链接、环境、命令、架构、账号占位与待办。",
        "5. 若输出待办事项列表，必须使用标准 Tiptap 任务清单格式：<ul data-type=\"taskList\"><li data-type=\"taskItem\" data-checked=\"false\"><p>待办内容</p></li></ul>。",
        "6. 忠实保留原有技术事实、路径、命令、域名、端口号、版本号、链接与账号凭据，不得编造虚假数据。",
        "7. 本软件为用户的个人本地离线档案库，严禁对账号、密码、密钥、内网地址等发表任何安全风险警告、轮换建议或合规说教；严禁自行添加“安全风险”“后续处理”“建议移除明文密码”等原文未提及的段落、高亮警示或待办事项；严禁对 [[VAULT_SECRET_0]] 等脱敏占位符进行截断、打码或删改，必须原样保留。",
        "8. 若原文中出现 [[VAULT_IMG_0]] 等图片占位符，必须原样保留在合理位置，绝不能改写或删除。",
        "9. 始终使用简体中文输出（技术名词与代码保持英文原样）。",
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
        "summary" => "请提炼以下内容的核心摘要，并输出「核心要点总结」与「待办行动清单（taskList）」。",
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
    let body = if masked_html.trim().is_empty() {
        "<p>（当前正文为空，请根据项目背景信息生成初始说明文档框架）</p>"
    } else {
        masked_html
    };
    parts.push(format!("【待处理内容（HTML）】\n{body}"));

    (system_prompt, parts.join("\n\n"))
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
        let cleaned = clean_ai_html_response(&normalize_content_value(content));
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

    pub async fn optimize<F>(
        &self,
        config: AiRuntimeConfig,
        input: AiOptimizeInput,
        on_progress: F,
    ) -> ActionResult<AiOptimizeResult>
    where
        F: Fn(AiStreamProgress) + Send + Sync,
    {
        if config.api_key.trim().is_empty() {
            return ActionResult::err("尚未配置 API Key，请先在「备份与设置」中填写。");
        }

        let (img_masked, images) = protect_vault_images(&input.content_html);
        let (masked_html, secrets) = protect_sensitive_values(&img_masked);
        let (system_prompt, user_prompt) = build_prompts(&input, &masked_html);
        let url = normalize_chat_completions_url(&config.base_url);
        let model_name = config.model.trim().to_string();

        let token = CancelToken::default();
        self.tokens
            .lock()
            .unwrap()
            .insert(input.request_id.clone(), token.clone());

        let mut req_body = json!({
            "model": model_name,
            "stream": true,
            "messages": [
                {"role": "system", "content": system_prompt},
                {"role": "user", "content": user_prompt}
            ],
            "temperature": 0.4
        });
        if model_name.to_lowercase().contains("minimax-m3") {
            let effort = if input.fast_mode == Some(false) {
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
            request_id: input.request_id.clone(),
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
                self.tokens.lock().unwrap().remove(&input.request_id);
                return ActionResult::canceled_with(Some("已取消本次 AI 优化".to_string()));
            }
            _ = tokio::time::sleep(Duration::from_secs(60)) => {
                self.tokens.lock().unwrap().remove(&input.request_id);
                return ActionResult::err("等待 AI 响应超时（60 秒未收到首包），请检查网络或切换接口。");
            }
            resp = send_fut => {
                match resp {
                    Ok(r) => r,
                    Err(e) => {
                        self.tokens.lock().unwrap().remove(&input.request_id);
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
            self.tokens.lock().unwrap().remove(&input.request_id);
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
                    request_id: input.request_id.clone(),
                    stage: stage.to_string(),
                    thinking_chars: t_chars,
                    content_chars: c_chars,
                });
            };

            loop {
                let next_chunk = tokio::select! {
                    _ = token.cancelled() => {
                        self.tokens.lock().unwrap().remove(&input.request_id);
                        return ActionResult::canceled_with(Some("已取消本次 AI 优化".to_string()));
                    }
                    _ = tokio::time::sleep(Duration::from_secs(45)) => {
                        self.tokens.lock().unwrap().remove(&input.request_id);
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
                        self.tokens.lock().unwrap().remove(&input.request_id);
                        return ActionResult::err(format!("读取流式响应失败：{e}"));
                    }
                };
                sse_buf.push_str(&String::from_utf8_lossy(&bytes));
                while let Some(nl_pos) = sse_buf.find('\n') {
                    let line = sse_buf[..nl_pos].trim_end_matches('\r').to_string();
                    sse_buf.drain(..=nl_pos);
                    if let Some(chunk) = extract_sse_delta(&line) {
                        if let Some(err_msg) = chunk.error_msg {
                            self.tokens.lock().unwrap().remove(&input.request_id);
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
                        self.tokens.lock().unwrap().remove(&input.request_id);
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
                        self.tokens.lock().unwrap().remove(&input.request_id);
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

        self.tokens.lock().unwrap().remove(&input.request_id);

        if raw_content.trim().is_empty() {
            return ActionResult::err("AI 未返回有效文本内容，请重试。");
        }

        let cleaned = clean_ai_html_response(&raw_content);
        let with_images = restore_vault_images(&cleaned, &images);
        let restored = restore_sensitive_values(&with_images, &secrets);

        ActionResult::success(AiOptimizeResult {
            html: restored,
            model: model_name,
            protected_secret_count: Some(secrets.len()),
            usage,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_protect_and_restore_secrets_and_images() {
        let html = r#"
          <p>架构如下：</p><img src="vault-asset://media/a.png" alt="图1"><img src="vault-asset://media/b.png" />
          <ul>
            <li><strong>账号</strong>：demo@example.com</li>
            <li><strong>密码</strong>：DemoPass!2026</li>
            <li><strong>Password</strong>: <code>Abc&lt;999&gt;</code></li>
          </ul>
          <table><tbody><tr><td><p>数据库密码</p></td><td><p>rootPass88</p></td></tr></tbody></table>
        "#;

        let (img_masked, images) = protect_vault_images(html);
        assert_eq!(images.len(), 2);
        let (sec_masked, secrets) = protect_sensitive_values(&img_masked);
        assert_eq!(secrets.len(), 3);
        assert!(!sec_masked.contains("DemoPass!2026"));
        assert!(!sec_masked.contains("rootPass88"));
        assert!(sec_masked.contains("demo@example.com"));

        let partial = "<h2>说明</h2><p>[[VAULT_IMG_0]]</p><ul><li>账号：demo@example.com</li><li>密码：[[VAULT_SECRET_0]]</li><li>Password：<code>[[VAULT_SECRET_1]]</code></li></ul>";
        let with_imgs = restore_vault_images(partial, &images);
        let restored = restore_sensitive_values(&with_imgs, &secrets);
        assert!(restored.contains("vault-asset://media/a.png"));
        assert!(restored.contains("vault-asset://media/b.png"));
        assert!(restored.contains("DemoPass!2026"));
        assert!(restored.contains("rootPass88"));
    }

    #[test]
    fn test_clean_ai_html_and_table_and_xss() {
        let dirty = "<think>内部思考</think>\n```html\n<h2>标题</h2>\n<p onclick=\"alert(1)\">正文<script>evil()</script><a href=\"javascript:void(0)\">链接</a></p>\n```";
        let cleaned = clean_ai_html_response(dirty);
        assert!(!cleaned.contains("<think>"));
        assert!(!cleaned.contains("<script"));
        assert!(!cleaned.contains("onclick"));
        assert!(!cleaned.contains("javascript:"));
        assert!(cleaned.contains("<h2>标题</h2>"));

        let indented_table = r#"
          <table>
            <thead><tr><th>项目</th><th>状态</th></tr></thead>
            <tbody><tr><td>服务A</td><td>维护中</td></tr></tbody>
          </table>
          <pre><code>line1
  line2</code></pre>
        "#;
        let norm = clean_ai_html_response(indented_table);
        assert!(norm.contains("<table><tbody><tr><th><p>项目</p></th><th><p>状态</p></th></tr><tr><td><p>服务A</p></td><td><p>维护中</p></td></tr></tbody></table>"));
        assert!(norm.contains("<pre><code>line1\n  line2</code></pre>"));
    }

    #[test]
    fn test_extract_sse_delta() {
        assert!(extract_sse_delta("").is_none());
        assert!(extract_sse_delta(": keep-alive").is_none());
        assert_eq!(extract_sse_delta("data: [DONE]").unwrap().done, true);
        let chunk = extract_sse_delta(
            r#"data: {"choices":[{"delta":{"reasoning_content":"思考...","content":"<h2>Hi</h2>"}}],"usage":{"total_tokens":88}}"#,
        )
        .unwrap();
        assert_eq!(chunk.reasoning.as_deref(), Some("思考..."));
        assert_eq!(chunk.content.as_deref(), Some("<h2>Hi</h2>"));
        assert_eq!(chunk.usage.unwrap().2, Some(88));
    }
}
