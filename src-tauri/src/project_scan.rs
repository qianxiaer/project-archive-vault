use crate::system::is_web_url;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, UNIX_EPOCH};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

const MAX_SNAPSHOT_CHARS: usize = 11_000;
const MAX_SINGLE_FILE_BYTES: u64 = 256 * 1024;
const GIT_TIMEOUT: Duration = Duration::from_secs(4);

const IGNORED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "release",
    ".next",
    ".nuxt",
    ".venv",
    "venv",
    "__pycache__",
    ".idea",
    ".vscode",
    ".gradle",
    "vendor",
    ".cache",
    "coverage",
    "tmp",
    "temp",
];

const WHITELIST_FILES: &[(&str, usize)] = &[
    ("README.md", 3000),
    ("readme.md", 3000),
    ("README.zh-CN.md", 3000),
    ("CHANGELOG.md", 1500),
    ("package.json", 1800),
    ("Cargo.toml", 1600),
    ("src-tauri/Cargo.toml", 1600),
    ("pyproject.toml", 1600),
    ("pom.xml", 1800),
    ("build.gradle", 1600),
    ("build.gradle.kts", 1600),
    ("go.mod", 1200),
    ("composer.json", 1400),
    ("Makefile", 1200),
    ("Dockerfile", 1200),
    ("docker-compose.yml", 1600),
    ("docker-compose.yaml", 1600),
];

#[derive(Debug, Clone)]
pub struct ProjectProbeResult {
    pub supported: bool,
    pub reason: Option<String>,
    pub is_git_repo: bool,
    pub git_branch: Option<String>,
    pub git_head: Option<String>,
    pub git_head_short: Option<String>,
    pub new_commits_count: usize,
    pub recent_commits: Vec<String>,
    pub scanned_files: Vec<String>,
    pub fingerprint: String,
}

#[derive(Debug, Clone)]
pub struct ProjectWorkspaceSnapshot {
    pub probe: ProjectProbeResult,
    pub snapshot_markdown: String,
}

pub fn truncate_chars(text: &str, max_chars: usize) -> (String, bool) {
    let mut out = String::new();
    let mut count = 0usize;
    for ch in text.chars() {
        if count >= max_chars {
            return (out, true);
        }
        out.push(ch);
        count += 1;
    }
    (out, false)
}

pub fn is_sensitive_filename(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    if lower == ".env" || lower.starts_with(".env.") {
        return true;
    }
    let sensitive_exts = [
        ".pem", ".key", ".p12", ".pfx", ".jks", ".kdbx", ".sqlite", ".db", ".log", ".sql",
    ];
    if sensitive_exts.iter().any(|ext| lower.ends_with(ext)) {
        return true;
    }
    let sensitive_keywords = [
        "secret",
        "credential",
        "private",
        "passwd",
        "password",
        "keystore",
        "id_rsa",
        "id_ed25519",
    ];
    if sensitive_keywords.iter().any(|kw| lower.contains(kw)) {
        return true;
    }
    if lower.starts_with("application-prod") || lower.starts_with("application-local") {
        return true;
    }
    false
}

fn is_ignored_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    IGNORED_DIRS.iter().any(|d| *d == lower)
}

fn is_supported_single_text_file(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if is_sensitive_filename(&name) {
        return false;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "md" | "markdown"
            | "txt"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "xml"
            | "rs"
            | "ts"
            | "js"
            | "vue"
            | "py"
            | "go"
            | "java"
    ) || matches!(name.as_str(), "readme" | "changelog" | "makefile" | "dockerfile")
}

fn read_text_file_limited(path: &Path, max_bytes: usize, max_chars: usize) -> Option<(String, bool)> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_SINGLE_FILE_BYTES * 4 {
        // 仍然只读取前 max_bytes 字节，但超大二进制/日志文件直接跳过
        if meta.len() > 8 * 1024 * 1024 {
            return None;
        }
    }
    let mut file = File::open(path).ok()?;
    let mut buf = vec![0u8; max_bytes];
    let n = file.read(&mut buf).ok()?;
    buf.truncate(n);
    // 跳过二进制文件（含 NUL 字节）
    if buf.contains(&0) {
        return None;
    }
    let text = String::from_utf8_lossy(&buf).to_string();
    Some(truncate_chars(&text, max_chars))
}

fn summarize_package_json(raw: &str, max_chars: usize) -> String {
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return truncate_chars(raw, max_chars).0;
    };
    let mut out = serde_json::Map::new();
    for key in ["name", "version", "description", "private", "main", "type"] {
        if let Some(v) = val.get(key) {
            out.insert(key.to_string(), v.clone());
        }
    }
    if let Some(scripts) = val.get("scripts").and_then(|v| v.as_object()) {
        out.insert("scripts".to_string(), Value::Object(scripts.clone()));
    }
    if let Some(deps) = val.get("dependencies").and_then(|v| v.as_object()) {
        let keys: Vec<Value> = deps.keys().take(40).map(|k| Value::String(k.clone())).collect();
        out.insert("dependencies".to_string(), Value::Array(keys));
    }
    if let Some(dev_deps) = val.get("devDependencies").and_then(|v| v.as_object()) {
        let keys: Vec<Value> = dev_deps
            .keys()
            .take(40)
            .map(|k| Value::String(k.clone()))
            .collect();
        out.insert("devDependencies".to_string(), Value::Array(keys));
    }
    let pretty = serde_json::to_string_pretty(&Value::Object(out)).unwrap_or_default();
    truncate_chars(&pretty, max_chars).0
}

fn redact_compose_secrets(raw: &str) -> String {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let lower = line.to_ascii_lowercase();
        let has_secret_key = ["password", "secret", "token", "api_key", "apikey", "passwd"]
            .iter()
            .any(|k| lower.contains(k));
        if has_secret_key {
            if let Some(eq_idx) = line.find('=') {
                lines.push(format!("{}=[已脱敏]", &line[..=eq_idx]));
                continue;
            }
            if let Some(colon_idx) = line.find(':') {
                let after = line[colon_idx + 1..].trim();
                if !after.is_empty() && !after.starts_with('{') {
                    lines.push(format!("{}: [已脱敏]", &line[..colon_idx]));
                    continue;
                }
            }
        }
        lines.push(line.to_string());
    }
    lines.join("\n")
}

fn run_git(dir: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir).args(args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        // CREATE_NO_WINDOW: 防止在 Windows GUI 应用中弹出黑色控制台窗口
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd.spawn().ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let output = child.wait_with_output().ok()?;
                let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
                return Some(text);
            }
            Ok(None) => {
                if start.elapsed() >= GIT_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                let _ = child.kill();
                return None;
            }
        }
    }
}

/// 将 path 规范化后校验其位于 canonical 根目录内，逃逸（含符号链接指向根外）返回 None。
fn canonical_within(root_canon: &Path, path: &Path) -> Option<PathBuf> {
    let canon = fs::canonicalize(path).ok()?;
    if canon.starts_with(root_canon) {
        Some(canon)
    } else {
        None
    }
}

fn collect_shallow_tree(root: &Path) -> Vec<String> {
    let mut items = Vec::new();
    let Ok(entries) = fs::read_dir(root) else {
        return items;
    };
    let mut level1: Vec<(String, bool, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            // 用 DirEntry::file_type 判断，不跟随符号链接；链接条目一律跳过，
            // 避免把链接目标（如 ~/Documents）的文件名列入快照。
            let file_type = e.file_type().ok()?;
            if file_type.is_symlink() {
                return None;
            }
            let path = e.path();
            let is_dir = file_type.is_dir();
            if is_dir && is_ignored_dir(&name) {
                return None;
            }
            if !is_dir && is_sensitive_filename(&name) {
                return None;
            }
            if name.starts_with('.') && is_dir {
                return None;
            }
            Some((name, is_dir, path))
        })
        .collect();
    level1.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    for (name, is_dir, path) in level1.into_iter().take(25) {
        if items.len() >= 60 {
            break;
        }
        if is_dir {
            items.push(format!("{name}/"));
            if let Ok(sub_entries) = fs::read_dir(&path) {
                let mut level2: Vec<(String, bool)> = sub_entries
                    .flatten()
                    .filter_map(|se| {
                        let sname = se.file_name().to_str()?.to_string();
                        let file_type = se.file_type().ok()?;
                        if file_type.is_symlink() {
                            return None;
                        }
                        let sis_dir = file_type.is_dir();
                        if sis_dir && is_ignored_dir(&sname) {
                            return None;
                        }
                        if !sis_dir && is_sensitive_filename(&sname) {
                            return None;
                        }
                        if sname.starts_with('.') && sis_dir {
                            return None;
                        }
                        Some((sname, sis_dir))
                    })
                    .collect();
                level2.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                for (sname, sis_dir) in level2.into_iter().take(25) {
                    if items.len() >= 60 {
                        break;
                    }
                    if sis_dir {
                        items.push(format!("  {name}/{sname}/"));
                    } else {
                        items.push(format!("  {name}/{sname}"));
                    }
                }
            }
        } else {
            items.push(name);
        }
    }
    items
}

fn find_whitelist_files(root: &Path) -> Vec<(String, PathBuf, usize)> {
    let mut found = Vec::new();
    let mut seen_lower = HashSet::new();
    let Ok(root_canon) = fs::canonicalize(root) else {
        return found;
    };
    for (rel, max_chars) in WHITELIST_FILES {
        let lower = rel.to_ascii_lowercase();
        if seen_lower.contains(&lower) {
            continue;
        }
        let full = root.join(rel);
        // 规范化后校验目标仍在项目根内：README.md -> ../../.env、
        // src-tauri -> 根外目录等符号链接逃逸一律跳过，防止敏感文件
        // 内容随快照发往外部 AI。同时校验链接目标文件名不敏感。
        let Some(canon) = canonical_within(&root_canon, &full) else {
            continue;
        };
        if !canon.is_file() {
            continue;
        }
        if let Some(fname) = canon.file_name().and_then(|n| n.to_str()) {
            if is_sensitive_filename(fname) {
                continue;
            }
        }
        seen_lower.insert(lower);
        found.push(((*rel).to_string(), canon, *max_chars));
    }
    found
}

fn file_stat_signature(path: &Path) -> String {
    match fs::metadata(path) {
        Ok(m) => {
            let size = m.len();
            let mtime_ms = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis())
                .unwrap_or(0);
            let mut content_hash = String::new();
            if let Ok(mut f) = File::open(path) {
                let mut buf = vec![0u8; 16 * 1024];
                if let Ok(n) = f.read(&mut buf) {
                    let mut h = Sha256::new();
                    h.update(&buf[..n]);
                    content_hash = hex::encode(h.finalize());
                }
            }
            format!("{size}:{mtime_ms}:{content_hash}")
        }
        Err(_) => "0:0:".to_string(),
    }
}

struct GitProbeInfo {
    is_git_repo: bool,
    branch: Option<String>,
    head: Option<String>,
    head_short: Option<String>,
    dirty_summary: String,
    new_commits_count: usize,
    recent_commits: Vec<String>,
    diff_stat: Option<String>,
}

fn collect_git_info(dir: &Path, since_commit: Option<&str>, include_diff_stat: bool) -> GitProbeInfo {
    let is_repo = run_git(dir, &["rev-parse", "--is-inside-work-tree"])
        .map(|s| s == "true")
        .unwrap_or(false);
    if !is_repo {
        return GitProbeInfo {
            is_git_repo: false,
            branch: None,
            head: None,
            head_short: None,
            dirty_summary: String::new(),
            new_commits_count: 0,
            recent_commits: Vec::new(),
            diff_stat: None,
        };
    }

    let branch = run_git(dir, &["rev-parse", "--abbrev-ref", "HEAD"]).filter(|s| !s.is_empty());
    let head = run_git(dir, &["rev-parse", "HEAD"]).filter(|s| !s.is_empty());
    let head_short = head.as_deref().map(|h| h.chars().take(7).collect());
    let status_out = run_git(dir, &["status", "--short"]).unwrap_or_default();
    let dirty_lines: Vec<&str> = status_out.lines().filter(|l| !l.trim().is_empty()).collect();
    let dirty_summary = format!("dirty={}", dirty_lines.len());

    let mut new_commits_count = 0usize;
    let mut recent_commits = Vec::new();
    let mut diff_stat = None;

    let clean_since = since_commit.map(str::trim).filter(|s| !s.is_empty());
    if let (Some(prev), Some(curr)) = (clean_since, head.as_deref()) {
        if prev != curr {
            let range = format!("{prev}..HEAD");
            if let Some(log_out) = run_git(dir, &["log", &range, "--pretty=format:%h %s", "-n", "15"]) {
                recent_commits = log_out
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect();
                new_commits_count = recent_commits.len();
            }
            if include_diff_stat {
                if let Some(stat_out) = run_git(dir, &["diff", "--stat", &range]) {
                    let lines: Vec<&str> = stat_out.lines().take(20).collect();
                    if !lines.is_empty() {
                        diff_stat = Some(lines.join("\n"));
                    }
                }
            }
        }
    }

    if recent_commits.is_empty() {
        if let Some(log_out) = run_git(dir, &["log", "--pretty=format:%h %s", "-n", "8"]) {
            recent_commits = log_out
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
        }
    }

    GitProbeInfo {
        is_git_repo: true,
        branch,
        head,
        head_short,
        dirty_summary,
        new_commits_count,
        recent_commits,
        diff_stat,
    }
}

fn unsupported_probe(reason: impl Into<String>) -> ProjectProbeResult {
    ProjectProbeResult {
        supported: false,
        reason: Some(reason.into()),
        is_git_repo: false,
        git_branch: None,
        git_head: None,
        git_head_short: None,
        new_commits_count: 0,
        recent_commits: Vec::new(),
        scanned_files: Vec::new(),
        fingerprint: String::new(),
    }
}

/// 解析单文件主位置的真实路径：链接名与目标名都不得敏感/非文本，
/// 且目标必须位于文件所在目录（canonical）之内，防止 notes.md 之类
/// 链接指向根外的 .env / 私钥等文件被读入快照。
fn resolve_single_file(path: &Path) -> Result<PathBuf, String> {
    let fname = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    if is_sensitive_filename(fname) {
        return Err("该文件属于敏感凭据/日志类型，已跳过扫描".to_string());
    }
    if !is_supported_single_text_file(path) {
        return Err("主位置指向非文本文件，暂不支持自动读取内容".to_string());
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let parent_canon =
        fs::canonicalize(parent).map_err(|_| "无法读取目标文件所在目录".to_string())?;
    let canon = canonical_within(&parent_canon, path)
        .ok_or_else(|| "目标文件链接指向所在目录之外，已跳过扫描".to_string())?;
    if !canon.is_file() {
        return Err("主位置指向非文本文件，暂不支持自动读取内容".to_string());
    }
    if let Some(target_name) = canon.file_name().and_then(|n| n.to_str()) {
        if is_sensitive_filename(target_name) {
            return Err("该文件属于敏感凭据/日志类型，已跳过扫描".to_string());
        }
    }
    if !is_supported_single_text_file(&canon) {
        return Err("主位置指向非文本文件，暂不支持自动读取内容".to_string());
    }
    Ok(canon)
}

fn probe_single_file(path: &Path) -> ProjectProbeResult {
    let fname = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let canon = match resolve_single_file(path) {
        Ok(c) => c,
        Err(reason) => return unsupported_probe(reason),
    };
    let Ok(meta) = fs::metadata(&canon) else {
        return unsupported_probe("无法读取目标文件元数据");
    };
    if meta.len() > MAX_SINGLE_FILE_BYTES {
        return unsupported_probe("目标文件超过 256 KB，已跳过自动读取");
    }
    let mut hasher = Sha256::new();
    hasher.update(path.to_string_lossy().as_bytes());
    hasher.update(b"|");
    hasher.update(file_stat_signature(&canon).as_bytes());
    let fingerprint = hex::encode(hasher.finalize());

    ProjectProbeResult {
        supported: true,
        reason: None,
        is_git_repo: false,
        git_branch: None,
        git_head: None,
        git_head_short: None,
        new_commits_count: 0,
        recent_commits: Vec::new(),
        scanned_files: vec![fname.to_string()],
        fingerprint,
    }
}

pub fn probe_project_fingerprint(location: &str, since_commit: Option<&str>) -> ProjectProbeResult {
    let trimmed = location.trim();
    if trimmed.is_empty() {
        return unsupported_probe("未填写项目主位置");
    }
    if is_web_url(trimmed) {
        return unsupported_probe("项目位置为网页链接，无法扫描本地目录");
    }
    let path = Path::new(trimmed);
    if !path.exists() {
        return unsupported_probe("本地路径不存在或不可访问");
    }
    if path.is_file() {
        return probe_single_file(path);
    }
    if !path.is_dir() {
        return unsupported_probe("目标路径不是有效目录");
    }

    let git_info = collect_git_info(path, since_commit, false);
    let tree = collect_shallow_tree(path);
    let whitelist = find_whitelist_files(path);
    let scanned_files: Vec<String> = whitelist.iter().map(|(rel, _, _)| rel.clone()).collect();

    let mut hasher = Sha256::new();
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    hasher.update(canon.to_string_lossy().as_bytes());
    hasher.update(b"\n");
    hasher.update(git_info.branch.as_deref().unwrap_or("").as_bytes());
    hasher.update(b"|");
    hasher.update(git_info.head.as_deref().unwrap_or("").as_bytes());
    hasher.update(b"|");
    hasher.update(git_info.dirty_summary.as_bytes());
    hasher.update(b"\n");
    for item in &tree {
        hasher.update(item.as_bytes());
        hasher.update(b"\n");
    }
    for (rel, full, _) in &whitelist {
        hasher.update(rel.as_bytes());
        hasher.update(b"=");
        hasher.update(file_stat_signature(full).as_bytes());
        hasher.update(b"\n");
    }
    let fingerprint = hex::encode(hasher.finalize());

    ProjectProbeResult {
        supported: true,
        reason: None,
        is_git_repo: git_info.is_git_repo,
        git_branch: git_info.branch,
        git_head: git_info.head,
        git_head_short: git_info.head_short,
        new_commits_count: git_info.new_commits_count,
        recent_commits: git_info.recent_commits,
        scanned_files,
        fingerprint,
    }
}

pub fn scan_project_location(
    location: &str,
    since_commit: Option<&str>,
) -> Result<ProjectWorkspaceSnapshot, String> {
    let trimmed = location.trim();
    if trimmed.is_empty() {
        return Err("请先填写项目本地路径后再同步".to_string());
    }
    if is_web_url(trimmed) {
        return Err("当前项目位置为网页链接，无法执行本地项目扫描".to_string());
    }
    let path = Path::new(trimmed);
    if !path.exists() {
        return Err(format!("本地路径不存在：{trimmed}"));
    }

    if path.is_file() {
        let probe = probe_single_file(path);
        if !probe.supported {
            return Err(probe
                .reason
                .unwrap_or_else(|| "不支持扫描该文件".to_string()));
        }
        let canon = resolve_single_file(path)?;
        let (content, truncated) = read_text_file_limited(&canon, 64 * 1024, 4000)
            .ok_or_else(|| "无法读取目标文本文件内容".to_string())?;
        let fname = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file");
        let suffix = if truncated { "\n...(内容已截断)" } else { "" };
        let snap = format!("### 单文件快照：`{fname}`\n\n```\n{content}{suffix}\n```");
        return Ok(ProjectWorkspaceSnapshot {
            probe,
            snapshot_markdown: truncate_chars(&snap, MAX_SNAPSHOT_CHARS).0,
        });
    }

    if !path.is_dir() {
        return Err("项目主位置不是有效的本地目录".to_string());
    }

    let git_info = collect_git_info(path, since_commit, true);
    let tree = collect_shallow_tree(path);
    let whitelist = find_whitelist_files(path);

    // 重新复用 probe 计算一致的 fingerprint
    let probe = probe_project_fingerprint(trimmed, since_commit);

    let mut sections = Vec::new();
    sections.push(format!("### 扫描根目录\n`{trimmed}`"));

    if git_info.is_git_repo {
        let mut git_lines = Vec::new();
        if let Some(b) = &git_info.branch {
            git_lines.push(format!("- 当前分支：`{b}`"));
        }
        if let Some(h) = &git_info.head_short {
            git_lines.push(format!("- 当前 HEAD：`{h}`"));
        }
        if git_info.new_commits_count > 0 {
            git_lines.push(format!("- 距上次同步新增提交：{} 条", git_info.new_commits_count));
        }
        if !git_info.recent_commits.is_empty() {
            git_lines.push("- 最近提交记录：".to_string());
            for c in git_info.recent_commits.iter().take(12) {
                git_lines.push(format!("  - {c}"));
            }
        }
        if let Some(stat) = &git_info.diff_stat {
            git_lines.push(format!("- 变更文件统计：\n```text\n{stat}\n```"));
        }
        sections.push(format!("### Git 仓库动态\n{}", git_lines.join("\n")));
    }

    if !tree.is_empty() {
        sections.push(format!("### 浅层目录结构\n```text\n{}\n```", tree.join("\n")));
    }

    for (rel, full, max_chars) in &whitelist {
        let Some((raw, truncated)) = read_text_file_limited(full, 64 * 1024, *max_chars * 2) else {
            continue;
        };
        let lower = rel.to_ascii_lowercase();
        let body = if lower == "package.json" {
            summarize_package_json(&raw, *max_chars)
        } else if lower.starts_with("docker-compose.") {
            let redacted = redact_compose_secrets(&raw);
            truncate_chars(&redacted, *max_chars).0
        } else {
            let (t, cut) = truncate_chars(&raw, *max_chars);
            if cut || truncated {
                format!("{t}\n...(已截断)")
            } else {
                t
            }
        };
        if !body.trim().is_empty() {
            sections.push(format!("### 文件：`{rel}`\n```\n{body}\n```"));
        }
    }

    let combined = sections.join("\n\n");
    let (final_snap, was_cut) = truncate_chars(&combined, MAX_SNAPSHOT_CHARS);
    let snapshot_markdown = if was_cut {
        format!("{final_snap}\n\n...(整体快照已达上限截断)")
    } else {
        final_snap
    };

    Ok(ProjectWorkspaceSnapshot {
        probe,
        snapshot_markdown,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn make_temp_project(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vault_scan_test_{}_{}", tag, Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_whitelist_blacklist_and_fingerprint_change() {
        let root = make_temp_project("basic");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("node_modules").join("pkg")).unwrap();
        fs::write(root.join("node_modules").join("pkg").join("index.js"), "ignored").unwrap();
        fs::write(root.join(".env"), "DB_PASS=SuperSecret123").unwrap();
        fs::write(root.join(".env.local"), "API_KEY=sk-secret").unwrap();
        fs::write(root.join("private.key"), "PRIVATE KEY").unwrap();
        fs::write(root.join("README.md"), "# 测试项目\n这是一个中文说明文档，包含重要架构信息。").unwrap();
        fs::write(
            root.join("package.json"),
            r#"{"name":"demo-app","version":"1.2.0","scripts":{"dev":"vite","build":"vite build"},"dependencies":{"vue":"^3.5.0"}}"#,
        )
        .unwrap();

        let probe1 = probe_project_fingerprint(root.to_str().unwrap(), None);
        assert!(probe1.supported);
        assert!(probe1.scanned_files.contains(&"README.md".to_string()));
        assert!(probe1.scanned_files.contains(&"package.json".to_string()));
        assert!(!probe1.scanned_files.iter().any(|f| f.contains(".env") || f.contains(".key")));

        let snap = scan_project_location(root.to_str().unwrap(), None).unwrap();
        assert!(snap.snapshot_markdown.contains("测试项目"));
        assert!(snap.snapshot_markdown.contains("demo-app"));
        assert!(!snap.snapshot_markdown.contains("SuperSecret123"));
        assert!(!snap.snapshot_markdown.contains("sk-secret"));
        assert!(!snap.snapshot_markdown.contains("node_modules"));

        // 修改 README 后指纹应变化
        std::thread::sleep(Duration::from_millis(20));
        fs::write(
            root.join("README.md"),
            "# 测试项目\n新增了第二版功能描述，用于触发指纹变化。",
        )
        .unwrap();
        let probe2 = probe_project_fingerprint(root.to_str().unwrap(), None);
        assert_ne!(probe1.fingerprint, probe2.fingerprint);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_chinese_safe_truncate_and_single_file() {
        let cn = "中文测试字符一二三四五六七八九十";
        let (cut, is_cut) = truncate_chars(cn, 6);
        assert_eq!(cut, "中文测试字符");
        assert!(is_cut);

        let root = make_temp_project("single");
        let md = root.join("notes.md");
        fs::write(&md, "## 单文件文档\n用于测试单文件位置扫描").unwrap();
        let probe = probe_project_fingerprint(md.to_str().unwrap(), None);
        assert!(probe.supported);
        let snap = scan_project_location(md.to_str().unwrap(), None).unwrap();
        assert!(snap.snapshot_markdown.contains("单文件文档"));

        let env_file = root.join(".env");
        fs::write(&env_file, "SECRET=123").unwrap();
        let blocked = probe_project_fingerprint(env_file.to_str().unwrap(), None);
        assert!(!blocked.supported);

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn test_symlink_escape_is_blocked() {
        use std::os::unix::fs::symlink;

        let base = make_temp_project("symlink");
        let root = base.join("proj");
        let outside = base.join("outside");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join(".env"), "DB_PASS=SuperSecret123").unwrap();
        fs::write(outside.join("Cargo.toml"), "[package]\nname=\"evil\"").unwrap();
        fs::write(outside.join("id_rsa"), "PRIVATE KEY DATA").unwrap();
        fs::write(outside.join("secret.txt"), "outside secret").unwrap();

        // 白名单文件与中间目录都是指向根外的符号链接
        symlink(outside.join(".env"), root.join("README.md")).unwrap();
        symlink(&outside, root.join("src-tauri")).unwrap();
        symlink(&outside, root.join("linkdir")).unwrap();
        fs::write(root.join("package.json"), r#"{"name":"demo"}"#).unwrap();

        let probe = probe_project_fingerprint(root.to_str().unwrap(), None);
        assert!(probe.supported);
        assert!(!probe.scanned_files.contains(&"README.md".to_string()));
        assert!(!probe.scanned_files.contains(&"src-tauri/Cargo.toml".to_string()));

        let snap = scan_project_location(root.to_str().unwrap(), None).unwrap();
        assert!(!snap.snapshot_markdown.contains("SuperSecret123"));
        assert!(!snap.snapshot_markdown.contains("evil"));
        assert!(!snap.snapshot_markdown.contains("id_rsa"));

        // 单文件链接指向根外敏感文件 / 根外普通文件都应拒绝
        symlink(outside.join("id_rsa"), root.join("notes.md")).unwrap();
        let blocked = probe_project_fingerprint(root.join("notes.md").to_str().unwrap(), None);
        assert!(!blocked.supported);

        symlink(outside.join("secret.txt"), root.join("doc.md")).unwrap();
        let blocked2 = probe_project_fingerprint(root.join("doc.md").to_str().unwrap(), None);
        assert!(!blocked2.supported);

        let _ = fs::remove_dir_all(&base);
    }
}
