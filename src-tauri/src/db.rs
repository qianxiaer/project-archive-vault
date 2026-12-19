use crate::models::{
    DashboardData, DashboardIncompleteProject, DashboardPendingTask, DashboardRecentProject,
    DashboardTrendPoint, ExtraLink, ProjectCreateInput, ProjectFilter, ProjectNotesHistoryItem,
    ProjectRecord, ProjectStats, ProjectUpdateInput, TagCount,
};
use chrono::{DateTime, Duration, Local, Utc};
use regex::Regex;
use rusqlite::{params, types::Value, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use uuid::Uuid;

fn re_br_hr() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)<(?:br|hr)\s*/?>").unwrap())
}
fn re_block_end() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)</(?:p|div|li|tr|h[1-6]|blockquote|pre)>").unwrap())
}
fn re_cell_end() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)</(?:td|th)>").unwrap())
}
fn re_tags() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<[^>]+>").unwrap())
}
fn re_newlines() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\n{3,}").unwrap())
}
fn re_spaces() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[ \t]{2,}").unwrap())
}
fn re_li_item() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?is)<li\b([^>]*)>(.*?)</li>").unwrap())
}
fn re_task_type() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?i)data-type\s*=\s*["']taskItem["']"#).unwrap())
}
fn re_task_checked() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?i)data-checked\s*=\s*["']true["']"#).unwrap())
}
fn re_img_tag() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)<img\b").unwrap())
}
fn re_md_img() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"!\[[^\]]*\]\([^\)\s]+\)").unwrap())
}
fn re_md_task() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*(?:[-*+]|\d+\.)\s+\[([ xX])\]\s+(.+)$").unwrap())
}
fn re_whitespace() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+").unwrap())
}

pub fn html_to_plain_text(html: &str) -> String {
    if html.is_empty() {
        return String::new();
    }
    let s = re_br_hr().replace_all(html, "\n");
    let s = re_block_end().replace_all(&s, "\n");
    let s = re_cell_end().replace_all(&s, " ");
    let s = re_tags().replace_all(&s, "");
    let s = s
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    let s = re_newlines().replace_all(&s, "\n\n");
    let s = re_spaces().replace_all(&s, " ");
    s.trim().to_string()
}

pub fn extract_tasks_from_html(html: &str) -> Vec<(String, bool)> {
    if html.is_empty() {
        return Vec::new();
    }
    let mut tasks = Vec::new();
    for caps in re_li_item().captures_iter(html) {
        let attrs = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        if !re_task_type().is_match(attrs) {
            continue;
        }
        let checked = re_task_checked().is_match(attrs);
        let body = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        let plain = html_to_plain_text(body);
        let text = re_whitespace().replace_all(&plain, " ").trim().to_string();
        if !text.is_empty() {
            tasks.push((text, checked));
        }
    }
    tasks
}

pub fn markdown_to_plain_text(md: &str) -> String {
    if md.trim().is_empty() {
        return String::new();
    }
    let html = crate::backup::markdown_to_html(md);
    html_to_plain_text(&html)
}

pub fn count_images_in_markdown(md: &str) -> usize {
    if md.is_empty() {
        return 0;
    }
    re_md_img().find_iter(md).count() + re_img_tag().find_iter(md).count()
}

pub fn extract_tasks_from_markdown(md: &str) -> Vec<(String, bool)> {
    if md.is_empty() {
        return Vec::new();
    }
    let mut tasks = Vec::new();
    let mut in_fence = false;
    for raw_line in md.lines() {
        let trimmed = raw_line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if let Some(caps) = re_md_task().captures(raw_line) {
            let checked = caps
                .get(1)
                .map(|m| m.as_str().eq_ignore_ascii_case("x"))
                .unwrap_or(false);
            let raw_text = caps.get(2).map(|m| m.as_str()).unwrap_or("").trim();
            let plain = markdown_to_plain_text(raw_text);
            let text = re_whitespace().replace_all(&plain, " ").trim().to_string();
            if !text.is_empty() {
                tasks.push((text, checked));
            }
        }
    }
    tasks
}

fn to_local_date_key(iso: &str) -> String {
    if let Ok(dt) = DateTime::parse_from_rfc3339(iso) {
        return dt.with_timezone(&Local).format("%Y-%m-%d").to_string();
    }
    String::new()
}

fn normalize_extra_links(links: Option<Vec<ExtraLink>>) -> Vec<ExtraLink> {
    let Some(items) = links else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter(|l| !l.label.trim().is_empty() || !l.url.trim().is_empty())
        .map(|l| ExtraLink {
            id: if l.id.trim().is_empty() {
                Uuid::new_v4().to_string()
            } else {
                l.id
            },
            label: l.label.trim().to_string(),
            url: l.url.trim().to_string(),
            kind: if l.kind == "path" {
                "path".to_string()
            } else {
                "url".to_string()
            },
        })
        .collect()
}

fn normalize_tags(tags: Option<Vec<String>>) -> Vec<String> {
    let Some(items) = tags else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in items {
        let clean = t.trim().to_string();
        if !clean.is_empty() && seen.insert(clean.clone()) {
            out.push(clean);
        }
    }
    out
}

fn map_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProjectRecord> {
    let extra_raw: String = row.get("extra_links")?;
    let tags_raw: String = row.get("tags")?;
    let extra_links: Vec<ExtraLink> = serde_json::from_str(&extra_raw).unwrap_or_default();
    let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
    let type_raw: String = row.get("type")?;
    let is_pinned: i64 = row.get("is_pinned")?;
    let is_deleted: i64 = row.get("is_deleted")?;

    Ok(ProjectRecord {
        id: row.get("id")?,
        name: row.get("name")?,
        project_type: if type_raw == "personal" {
            "personal".to_string()
        } else {
            "work".to_string()
        },
        status: row.get("status")?,
        description: row.get("description")?,
        location: row.get("location")?,
        extra_links,
        tags,
        notes_html: row.get("notes_html")?,
        notes_md: row.get("notes_md").unwrap_or_default(),
        notes_text: row.get("notes_text")?,
        is_pinned: is_pinned == 1,
        is_deleted: is_deleted == 1,
        deleted_at: row.get("deleted_at")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn configure_connection(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        r#"
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA busy_timeout = 5000;
        "#,
    )
    .map_err(|e| format!("配置 SQLite PRAGMA 失败: {e}"))?;
    Ok(())
}

fn init_schema_and_seed(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS projects (
          id TEXT PRIMARY KEY,
          name TEXT NOT NULL,
          type TEXT NOT NULL DEFAULT 'work',
          status TEXT NOT NULL DEFAULT 'active',
          description TEXT NOT NULL DEFAULT '',
          location TEXT NOT NULL DEFAULT '',
          extra_links TEXT NOT NULL DEFAULT '[]',
          tags TEXT NOT NULL DEFAULT '[]',
          notes_html TEXT NOT NULL DEFAULT '',
          notes_md TEXT NOT NULL DEFAULT '',
          notes_text TEXT NOT NULL DEFAULT '',
          is_pinned INTEGER NOT NULL DEFAULT 0,
          is_deleted INTEGER NOT NULL DEFAULT 0,
          deleted_at TEXT,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_projects_deleted_updated ON projects(is_deleted, updated_at DESC);
        CREATE INDEX IF NOT EXISTS idx_projects_type ON projects(type);
        CREATE INDEX IF NOT EXISTS idx_projects_status ON projects(status);

        CREATE TABLE IF NOT EXISTS meta (
          key TEXT PRIMARY KEY,
          value TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS project_sync_state (
          project_id TEXT PRIMARY KEY,
          last_fingerprint TEXT NOT NULL DEFAULT '',
          last_commit TEXT NOT NULL DEFAULT '',
          last_synced_at TEXT,
          last_attempt_at TEXT,
          draft_md TEXT,
          draft_summary TEXT,
          draft_fingerprint TEXT,
          draft_commit TEXT,
          draft_base_hash TEXT,
          draft_files_json TEXT NOT NULL DEFAULT '[]',
          draft_created_at TEXT,
          ignored_fingerprint TEXT NOT NULL DEFAULT ''
        );

        CREATE TABLE IF NOT EXISTS project_notes_history (
          id TEXT PRIMARY KEY,
          project_id TEXT NOT NULL,
          notes_md TEXT NOT NULL,
          source TEXT NOT NULL DEFAULT 'ai_sync',
          summary TEXT NOT NULL DEFAULT '',
          created_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_notes_history_project_created
          ON project_notes_history(project_id, created_at DESC);
        "#,
    )
    .map_err(|e| format!("初始化数据库结构失败: {e}"))?;

    // 兼容历史库：若缺少 notes_md 列则自动补齐，并将存量 notes_html 无损回填为 Markdown
    let mut has_notes_md = false;
    {
        let mut stmt = conn
            .prepare("PRAGMA table_info(projects)")
            .map_err(|e| format!("检查数据库字段失败: {e}"))?;
        let cols = stmt
            .query_map([], |r| r.get::<_, String>(1))
            .map_err(|e| format!("读取数据库字段失败: {e}"))?;
        for col in cols {
            if col.map_err(|e| format!("解析字段名失败: {e}"))? == "notes_md" {
                has_notes_md = true;
                break;
            }
        }
    }
    if !has_notes_md {
        conn.execute(
            "ALTER TABLE projects ADD COLUMN notes_md TEXT NOT NULL DEFAULT ''",
            [],
        )
        .map_err(|e| format!("新增 notes_md 列失败: {e}"))?;
    }

    let mut legacy_rows: Vec<(String, String)> = Vec::new();
    {
        let mut stmt = conn
            .prepare("SELECT id, notes_html FROM projects WHERE notes_md = '' AND notes_html != ''")
            .map_err(|e| format!("查询待迁移历史项目失败: {e}"))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| format!("读取待迁移历史项目失败: {e}"))?;
        for item in rows {
            legacy_rows.push(item.map_err(|e| format!("解析待迁移项目失败: {e}"))?);
        }
    }
    for (id, html) in legacy_rows {
        let md = crate::backup::html_to_markdown(&html);
        conn.execute(
            "UPDATE projects SET notes_md = ?1 WHERE id = ?2",
            params![md, id],
        )
        .map_err(|e| format!("回填历史项目 Markdown 失败: {e}"))?;
    }

    let seeded: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = 'seeded'", [], |r| r.get(0))
        .ok();
    if seeded.is_some() {
        return Ok(());
    }

    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0))
        .unwrap_or(0);

    if count == 0 {
        let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);

        let sample1_notes_md = r#"## 项目背景与核心说明

这是一个**工作项目示例档案**。你可以将日常开发或维护项目的关键信息集中保存在这里，避免“半年后找不到代码在哪、测试环境地址忘了、部署步骤散落各处”。

### 当前待办清单

- [x] 替换上方「主位置」为你的真实本地代码目录
- [ ] 补充常用命令、部署注意项或直接 `Ctrl+V` 粘贴架构截图

### 常用启动与发布备注

```bash
# 后端打包
mvn clean package -DskipTests
# 前端构建
npm run build:prod
```

| 环境 | 说明 | 备注 |
| --- | --- | --- |
| 本地联调 | 端口 8080 / 5173 | 依赖内网 VPN |
| 预发环境 | Docker Compose 部署 | 发版前需同步 SQL 脚本 |"#;

        let sample2_notes_md = r#"## 功能规划与迭代日志

你可以在这里写技术选型理由、踩坑记录、打包命令或待优化想法。支持 ==高亮重点==、代码块、表格和截图粘贴。

> 提示：左侧支持按「工作 / 自研」「状态」「标签」组合过滤，顶部按 `Ctrl+K` 可随时全局搜索 Markdown 正文内容。"#;

        let sample1_notes_html = crate::backup::markdown_to_html(sample1_notes_md);
        let sample2_notes_html = crate::backup::markdown_to_html(sample2_notes_md);

        let s1_links = serde_json::to_string(&vec![
            ExtraLink {
                id: Uuid::new_v4().to_string(),
                label: "测试环境后台".to_string(),
                url: "https://test-admin.example.com".to_string(),
                kind: "url".to_string(),
            },
            ExtraLink {
                id: Uuid::new_v4().to_string(),
                label: "Git 仓库地址".to_string(),
                url: "https://git.example.com/team/smart-park".to_string(),
                kind: "url".to_string(),
            },
        ])
        .unwrap();
        let s1_tags = serde_json::to_string(&vec!["工作台账", "Vue3", "Java"]).unwrap();
        let s2_tags = serde_json::to_string(&vec!["自研项目", "Tauri", "工具"]).unwrap();

        conn.execute(
            "INSERT INTO projects (id, name, type, status, description, location, extra_links, tags, notes_html, notes_md, notes_text, is_pinned, is_deleted, deleted_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 1, 0, NULL, ?12, ?12)",
            params![
                Uuid::new_v4().to_string(),
                "示例：智慧园区管理平台（工作）",
                "work",
                "active",
                "记录工作在管项目的代码目录、环境地址、负责人与架构说明，方便随时回溯。",
                "D:\\Projects\\smart-park-platform",
                s1_links,
                s1_tags,
                sample1_notes_html,
                sample1_notes_md,
                markdown_to_plain_text(sample1_notes_md),
                now
            ],
        )
        .map_err(|e| format!("写入示例数据1失败: {e}"))?;

        conn.execute(
            "INSERT INTO projects (id, name, type, status, description, location, extra_links, tags, notes_html, notes_md, notes_text, is_pinned, is_deleted, deleted_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, '[]', ?7, ?8, ?9, ?10, 0, 0, NULL, ?11, ?11)",
            params![
                Uuid::new_v4().to_string(),
                "示例：个人桌面效率工具集（自研）",
                "personal",
                "maintaining",
                "个人自研工具、技术验证原型与迭代灵感记录，支持打标签和全文检索。",
                "https://github.com/example/personal-toolkit",
                s2_tags,
                sample2_notes_html,
                sample2_notes_md,
                markdown_to_plain_text(sample2_notes_md),
                now
            ],
        )
        .map_err(|e| format!("写入示例数据2失败: {e}"))?;
    }

    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('seeded', '1')",
        [],
    )
    .map_err(|e| format!("写入初始化标记失败: {e}"))?;

    Ok(())
}

struct DbState {
    data_dir: PathBuf,
    conn: Connection,
}

/// 备份导入替换前校验暂存数据库：完整性检查 + projects 必需列校验，
/// 并在暂存副本上跑一遍结构迁移（补 notes_md、建缺失表），不兼容的库
/// 在碰到现有数据库之前就被拒绝。返回未删除项目数。
pub fn validate_import_database(db_path: &Path) -> Result<usize, String> {
    if !db_path.is_file() {
        return Err("无效的备份包：未找到 archive.db 文件".to_string());
    }
    let conn = Connection::open(db_path).map_err(|e| format!("无效的数据库文件: {e}"))?;

    // 完整性检查：integrity_check 正常时只返回一行 "ok"
    let integrity: Vec<String> = {
        let mut stmt = conn
            .prepare("PRAGMA integrity_check")
            .map_err(|e| format!("校验备份数据库完整性失败: {e}"))?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| format!("校验备份数据库完整性失败: {e}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("校验备份数据库完整性失败: {e}"))?);
        }
        out
    };
    if integrity.len() != 1 || integrity[0] != "ok" {
        return Err(format!(
            "无效的备份包：数据库完整性检查未通过（{}）",
            integrity.first().cloned().unwrap_or_default()
        ));
    }

    // 必需列校验（notes_md 为后加列，迁移可补齐，不在此列）
    let columns: HashSet<String> = {
        let mut stmt = conn
            .prepare("PRAGMA table_info(projects)")
            .map_err(|e| format!("检查备份数据库字段失败: {e}"))?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(1))
            .map_err(|e| format!("检查备份数据库字段失败: {e}"))?;
        let mut out = HashSet::new();
        for row in rows {
            out.insert(row.map_err(|e| format!("检查备份数据库字段失败: {e}"))?);
        }
        out
    };
    const REQUIRED_COLUMNS: &[&str] = &[
        "id",
        "name",
        "type",
        "status",
        "description",
        "location",
        "extra_links",
        "tags",
        "notes_html",
        "notes_text",
        "is_pinned",
        "is_deleted",
        "deleted_at",
        "created_at",
        "updated_at",
    ];
    let missing: Vec<&str> = REQUIRED_COLUMNS
        .iter()
        .filter(|c| !columns.contains(**c))
        .copied()
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "无效的备份包：projects 表缺少必需字段 {}",
            missing.join(", ")
        ));
    }

    // 计数失败必须报错，不能吞错后继续替换现有数据库
    let active_cnt: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM projects WHERE is_deleted = 0",
            [],
            |r| r.get(0),
        )
        .map_err(|e| format!("读取备份数据库项目数失败: {e}"))?;
    if active_cnt < 0 {
        return Err("无效的备份包：项目计数异常".to_string());
    }

    // 在暂存副本上完成结构迁移，迁移失败同样在替换前拒绝
    init_schema_and_seed(&conn)?;
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .map_err(|e| format!("整理备份数据库失败: {e}"))?;

    Ok(active_cnt as usize)
}

pub struct VaultDatabase {
    state: Mutex<DbState>,
}

fn reopen_database(db_path: &Path) -> Result<Connection, String> {
    let conn = Connection::open(db_path).map_err(|e| format!("打开数据库失败: {e}"))?;
    configure_connection(&conn)?;
    init_schema_and_seed(&conn)?;
    Ok(conn)
}

/// 把暂存附件逐个 rename 到附件目录；同名旧附件先 rename 到回滚目录，
/// 任何一步失败时已移动/已备份的清单都记录在 moved_new / backed_up 中供回滚。
fn install_staged_attachments(
    staged_dir: &Path,
    attachments_dir: &Path,
    rollback_dir: &Path,
    moved_new: &mut Vec<PathBuf>,
    backed_up: &mut Vec<(PathBuf, PathBuf)>,
) -> Result<(), String> {
    let entries = fs::read_dir(staged_dir).map_err(|e| format!("读取暂存附件失败: {e}"))?;
    let mut staged_files: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("读取暂存附件失败: {e}"))?;
        let file_type = entry
            .file_type()
            .map_err(|e| format!("读取暂存附件失败: {e}"))?;
        if !file_type.is_file() {
            return Err("无效的备份包：暂存附件不是普通文件".to_string());
        }
        staged_files.push(entry.path());
    }

    // 先预检目标：同名目标是目录时在移动任何文件之前就失败
    for staged_path in &staged_files {
        let name = staged_path
            .file_name()
            .ok_or_else(|| "无效的备份包：附件文件名不合法".to_string())?;
        let dest = attachments_dir.join(name);
        if let Ok(meta) = fs::symlink_metadata(&dest) {
            if meta.is_dir() && !meta.file_type().is_symlink() {
                return Err(format!(
                    "恢复附件失败：目标位置存在同名目录 {}",
                    name.to_string_lossy()
                ));
            }
        }
    }

    if staged_files.is_empty() {
        return Ok(());
    }
    fs::create_dir_all(rollback_dir).map_err(|e| format!("创建导入回滚目录失败: {e}"))?;

    for staged_path in &staged_files {
        let name = staged_path
            .file_name()
            .ok_or_else(|| "无效的备份包：附件文件名不合法".to_string())?;
        let dest = attachments_dir.join(name);
        if fs::symlink_metadata(&dest).is_ok() {
            let backup_path = rollback_dir.join(name);
            fs::rename(&dest, &backup_path).map_err(|e| format!("备份现有附件失败: {e}"))?;
            backed_up.push((backup_path, dest.clone()));
        }
        fs::rename(staged_path, &dest).map_err(|e| format!("恢复附件失败: {e}"))?;
        moved_new.push(dest);
    }
    Ok(())
}

/// 回滚附件安装：删除已装入的新附件，把备份的旧附件 rename 回原位。
fn rollback_attachments(
    moved_new: &[PathBuf],
    backed_up: &[(PathBuf, PathBuf)],
) -> Vec<String> {
    let mut errors = Vec::new();
    for dest in moved_new {
        if let Err(e) = fs::remove_file(dest) {
            if dest.exists() {
                errors.push(format!("移除导入的附件 {} 失败: {e}", dest.display()));
            }
        }
    }
    for (backup_path, dest) in backed_up {
        if dest.exists() {
            let _ = fs::remove_file(dest);
        }
        if let Err(e) = fs::rename(backup_path, dest) {
            errors.push(format!("恢复原附件 {} 失败: {e}", dest.display()));
        }
    }
    errors
}

impl VaultDatabase {
    pub fn open(data_dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(data_dir).map_err(|e| format!("创建数据库目录失败: {e}"))?;
        let db_path = data_dir.join("archive.db");
        let conn = Connection::open(&db_path).map_err(|e| format!("打开数据库失败: {e}"))?;
        configure_connection(&conn)?;
        init_schema_and_seed(&conn)?;
        Ok(Self {
            state: Mutex::new(DbState {
                data_dir: data_dir.to_path_buf(),
                conn,
            }),
        })
    }

    pub fn reload(&self, new_data_dir: &Path) -> Result<(), String> {
        fs::create_dir_all(new_data_dir).map_err(|e| format!("创建新数据目录失败: {e}"))?;
        let db_path = new_data_dir.join("archive.db");
        let conn = Connection::open(&db_path).map_err(|e| format!("打开新数据库失败: {e}"))?;
        configure_connection(&conn)?;
        init_schema_and_seed(&conn)?;
        let mut guard = self.state.lock().unwrap();
        guard.data_dir = new_data_dir.to_path_buf();
        guard.conn = conn;
        Ok(())
    }

    pub fn checkpoint_wal(&self) {
        let guard = self.state.lock().unwrap();
        let _ = guard.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }

    /// Windows 下文件被 SQLite 连接锁定时，先释放旧句柄再原子替换数据库文件并重新打开。
    /// 替换失败时回滚到旧库，绝不把空内存库留在连接里。
    pub fn replace_database_file(&self, new_db_tmp: &Path, target_dir: &Path) -> Result<(), String> {
        self.replace_database_and_attachments(new_db_tmp, None, target_dir)
    }

    /// 数据库与暂存附件一起切换：附件先全部落入暂存目录（导入侧完成），
    /// 这里在同一把锁内安装附件并替换数据库，任一步失败都回滚
    /// 旧附件与旧数据库，连接始终恢复为可用的旧库。
    pub fn replace_database_and_attachments(
        &self,
        new_db_tmp: &Path,
        staged_attachments: Option<&Path>,
        target_dir: &Path,
    ) -> Result<(), String> {
        fs::create_dir_all(target_dir).map_err(|e| format!("创建数据目录失败: {e}"))?;
        let attachments_dir = target_dir.join("attachments");
        fs::create_dir_all(&attachments_dir).map_err(|e| format!("创建附件目录失败: {e}"))?;

        let mut guard = self.state.lock().unwrap();
        // checkpoint 失败在动任何文件之前报错，旧连接保持可用
        guard
            .conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .map_err(|e| format!("整理现有数据库失败: {e}"))?;

        let old_data_dir = guard.data_dir.clone();
        let old_db_path = old_data_dir.join("archive.db");
        let current_db_path = target_dir.join("archive.db");
        let had_current = current_db_path.exists();
        let stamp = Utc::now().format("%Y%m%d%H%M%S").to_string();
        let suffix: String = Uuid::new_v4().simple().to_string().chars().take(8).collect();
        let bak_path = target_dir.join(format!("archive.db.bak_{stamp}_{suffix}"));
        let rollback_dir = target_dir.join(format!(".import-rollback-{}", Uuid::new_v4().simple()));

        let mut moved_new: Vec<PathBuf> = Vec::new();
        let mut backed_up: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut old_moved_to_bak = false;
        let mut new_installed = false;

        let attempt = (|| -> Result<Connection, String> {
            // 先切换为临时内存库以关闭对磁盘 archive.db 的文件句柄锁定；
            // 打开失败时赋值不发生，旧连接原样保留。
            guard.conn = Connection::open_in_memory()
                .map_err(|e| format!("临时释放数据库句柄失败: {e}"))?;

            if let Some(staged) = staged_attachments {
                install_staged_attachments(
                    staged,
                    &attachments_dir,
                    &rollback_dir,
                    &mut moved_new,
                    &mut backed_up,
                )?;
            }

            if had_current {
                fs::rename(&current_db_path, &bak_path)
                    .map_err(|e| format!("备份现有数据库失败: {e}"))?;
                old_moved_to_bak = true;
            }

            // 清理 WAL 伴生文件，防止旧 WAL 重放污染新导入的数据库
            for name in ["archive.db-wal", "archive.db-shm"] {
                let side = target_dir.join(name);
                if side.exists() {
                    fs::remove_file(&side)
                        .map_err(|e| format!("清理旧数据库伴生文件失败: {e}"))?;
                }
            }

            fs::rename(new_db_tmp, &current_db_path)
                .map_err(|e| format!("替换数据库文件失败: {e}"))?;
            new_installed = true;

            let conn = Connection::open(&current_db_path)
                .map_err(|e| format!("重新打开数据库失败: {e}"))?;
            configure_connection(&conn)?;
            init_schema_and_seed(&conn)?;
            Ok(conn)
        })();

        match attempt {
            Ok(conn) => {
                guard.data_dir = target_dir.to_path_buf();
                guard.conn = conn;
                drop(guard);
                // 成功后删除被覆盖旧附件的回滚副本（.bak 数据库备份保留）
                let _ = fs::remove_dir_all(&rollback_dir);
                Ok(())
            }
            Err(err) => {
                let mut rollback_errors = rollback_attachments(&moved_new, &backed_up);

                // 关闭临时/新连接，恢复旧数据库文件
                match Connection::open_in_memory() {
                    Ok(conn) => guard.conn = conn,
                    Err(e) => rollback_errors.push(format!("释放数据库句柄失败: {e}")),
                }
                if new_installed {
                    if let Err(e) = fs::remove_file(&current_db_path) {
                        if current_db_path.exists() {
                            rollback_errors.push(format!("移除导入的数据库失败: {e}"));
                        }
                    }
                    for name in ["archive.db-wal", "archive.db-shm"] {
                        let _ = fs::remove_file(target_dir.join(name));
                    }
                }
                if old_moved_to_bak {
                    if let Err(e) = fs::rename(&bak_path, &current_db_path) {
                        rollback_errors.push(format!("恢复原数据库文件失败: {e}"));
                    }
                }

                // 无论如何把连接恢复为旧库，绝不停留在空内存库
                match reopen_database(&old_db_path) {
                    Ok(conn) => {
                        guard.data_dir = old_data_dir;
                        guard.conn = conn;
                    }
                    Err(e) => rollback_errors.push(format!("重新打开原数据库失败: {e}")),
                }
                drop(guard);
                let _ = fs::remove_dir_all(&rollback_dir);

                if rollback_errors.is_empty() {
                    Err(err)
                } else {
                    Err(format!(
                        "{err}；回滚时另有错误：{}",
                        rollback_errors.join("；")
                    ))
                }
            }
        }
    }

    pub fn get_data_dir(&self) -> PathBuf {
        self.state.lock().unwrap().data_dir.clone()
    }

    pub fn list_projects(&self, filter: ProjectFilter) -> Result<Vec<ProjectRecord>, String> {
        let guard = self.state.lock().unwrap();
        let mut clauses: Vec<String> = Vec::new();
        let mut bind_vals: Vec<Value> = Vec::new();

        if filter.scope == "trash" {
            clauses.push("is_deleted = 1".to_string());
        } else {
            clauses.push("is_deleted = 0".to_string());
            if filter.scope == "pinned" {
                clauses.push("is_pinned = 1".to_string());
            } else if filter.scope == "work" || filter.scope == "personal" {
                clauses.push("type = ?".to_string());
                bind_vals.push(Value::Text(filter.scope.clone()));
            }
        }

        if let Some(ref st) = filter.status {
            if st != "all" && !st.trim().is_empty() {
                clauses.push("status = ?".to_string());
                bind_vals.push(Value::Text(st.clone()));
            }
        }

        let order_by = if filter.scope == "trash" {
            "deleted_at DESC, updated_at DESC"
        } else if filter.sort_by.as_deref() == Some("createdAt") {
            "is_pinned DESC, created_at DESC"
        } else if filter.sort_by.as_deref() == Some("name") {
            "is_pinned DESC, name COLLATE NOCASE ASC"
        } else {
            "is_pinned DESC, updated_at DESC"
        };

        let keywords: Vec<String> = filter
            .keyword
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_lowercase()
            .split_whitespace()
            .map(|s| s.to_string())
            .collect();

        // 显式列查询：列表始终跳过大体积 notes_html / notes_md；无搜索关键词时同步跳过 notes_text
        let select_cols = if keywords.is_empty() {
            "id, name, type, status, description, location, extra_links, tags, '' AS notes_html, '' AS notes_md, '' AS notes_text, is_pinned, is_deleted, deleted_at, created_at, updated_at"
        } else {
            "id, name, type, status, description, location, extra_links, tags, '' AS notes_html, '' AS notes_md, notes_text, is_pinned, is_deleted, deleted_at, created_at, updated_at"
        };

        let sql = format!(
            "SELECT {} FROM projects WHERE {} ORDER BY {}",
            select_cols,
            clauses.join(" AND "),
            order_by
        );
        let mut stmt = guard
            .conn
            .prepare(&sql)
            .map_err(|e| format!("查询列表 SQL 异常: {e}"))?;

        let rows = stmt
            .query_map(rusqlite::params_from_iter(bind_vals), map_row)
            .map_err(|e| format!("读取列表失败: {e}"))?;

        let tag_filter = filter.tag.as_deref().unwrap_or("").trim().to_string();

        let mut out = Vec::new();
        for item_res in rows {
            let mut item = item_res.map_err(|e| format!("解析行失败: {e}"))?;
            if !tag_filter.is_empty() && !item.tags.iter().any(|t| t == &tag_filter) {
                continue;
            }
            if !keywords.is_empty() {
                let extra_str: String = item
                    .extra_links
                    .iter()
                    .map(|l| format!("{} {}", l.label, l.url))
                    .collect::<Vec<_>>()
                    .join(" ");
                let haystack = format!(
                    "{}\n{}\n{}\n{}\n{}\n{}",
                    item.name,
                    item.description,
                    item.location,
                    item.tags.join(" "),
                    extra_str,
                    item.notes_text
                )
                .to_lowercase();

                if !keywords.iter().all(|kw| haystack.contains(kw.as_str())) {
                    continue;
                }
            }

            // 列表项剥离正文，详情由 get_project 按需读取
            item.notes_html.clear();
            item.notes_md.clear();
            item.notes_text.clear();
            out.push(item);
        }

        Ok(out)
    }

    pub fn get_project(&self, id: &str) -> Result<Option<ProjectRecord>, String> {
        let guard = self.state.lock().unwrap();
        let mut stmt = guard
            .conn
            .prepare("SELECT * FROM projects WHERE id = ?1")
            .map_err(|e| format!("查询项目失败: {e}"))?;
        let mut rows = stmt
            .query_map([id], map_row)
            .map_err(|e| format!("读取项目失败: {e}"))?;
        if let Some(row) = rows.next() {
            return row.map(Some).map_err(|e| format!("解析项目失败: {e}"));
        }
        Ok(None)
    }

    pub fn create_project(&self, input: ProjectCreateInput) -> Result<ProjectRecord, String> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let name = input
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("新建项目档案")
            .to_string();
        let ptype = if input.project_type.as_deref() == Some("personal") {
            "personal"
        } else {
            "work"
        };
        let status = input.status.unwrap_or_else(|| "active".to_string());
        let description = input.description.unwrap_or_default();
        let location = input.location.unwrap_or_default();
        let extra_links = normalize_extra_links(input.extra_links);
        let tags = normalize_tags(input.tags);
        let (notes_md, notes_html) = match (input.notes_md, input.notes_html) {
            (Some(md), Some(html)) => (md, html),
            (Some(md), None) => {
                let html = crate::backup::markdown_to_html(&md);
                (md, html)
            }
            (None, Some(html)) => {
                let md = crate::backup::html_to_markdown(&html);
                (md, html)
            }
            (None, None) => (String::new(), String::new()),
        };
        let notes_text = if !notes_md.is_empty() {
            markdown_to_plain_text(&notes_md)
        } else {
            html_to_plain_text(&notes_html)
        };
        let is_pinned = if input.is_pinned.unwrap_or(false) { 1 } else { 0 };

        {
            let guard = self.state.lock().unwrap();
            guard
                .conn
                .execute(
                    "INSERT INTO projects (id, name, type, status, description, location, extra_links, tags, notes_html, notes_md, notes_text, is_pinned, is_deleted, deleted_at, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 0, NULL, ?13, ?13)",
                    params![
                        id,
                        name,
                        ptype,
                        status,
                        description,
                        location,
                        serde_json::to_string(&extra_links).unwrap(),
                        serde_json::to_string(&tags).unwrap(),
                        notes_html,
                        notes_md,
                        notes_text,
                        is_pinned,
                        now
                    ],
                )
                .map_err(|e| format!("创建项目失败: {e}"))?;
        }

        self.get_project(&id)?
            .ok_or_else(|| "创建后未找到项目".to_string())
    }

    pub fn update_project(
        &self,
        id: &str,
        input: ProjectUpdateInput,
    ) -> Result<ProjectRecord, String> {
        let existing = self
            .get_project(id)?
            .ok_or_else(|| format!("项目不存在: {id}"))?;
        let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);

        let name = input.name.unwrap_or(existing.name);
        let ptype = input.project_type.unwrap_or(existing.project_type);
        let status = input.status.unwrap_or(existing.status);
        let description = input.description.unwrap_or(existing.description);
        let location = input.location.unwrap_or(existing.location);
        let extra_links = if input.extra_links.is_some() {
            normalize_extra_links(input.extra_links)
        } else {
            existing.extra_links
        };
        let tags = if input.tags.is_some() {
            normalize_tags(input.tags)
        } else {
            existing.tags
        };
        let (notes_md, notes_html) = match (input.notes_md, input.notes_html) {
            (Some(md), Some(html)) => (md, html),
            (Some(md), None) => {
                let html = crate::backup::markdown_to_html(&md);
                (md, html)
            }
            (None, Some(html)) => {
                let md = crate::backup::html_to_markdown(&html);
                (md, html)
            }
            (None, None) => (existing.notes_md, existing.notes_html),
        };
        let notes_text = if !notes_md.is_empty() {
            markdown_to_plain_text(&notes_md)
        } else {
            html_to_plain_text(&notes_html)
        };
        let is_pinned = if input.is_pinned.unwrap_or(existing.is_pinned) {
            1
        } else {
            0
        };

        {
            let guard = self.state.lock().unwrap();
            guard
                .conn
                .execute(
                    "UPDATE projects SET name = ?1, type = ?2, status = ?3, description = ?4, location = ?5, extra_links = ?6, tags = ?7, notes_html = ?8, notes_md = ?9, notes_text = ?10, is_pinned = ?11, updated_at = ?12 WHERE id = ?13",
                    params![
                        name,
                        ptype,
                        status,
                        description,
                        location,
                        serde_json::to_string(&extra_links).unwrap(),
                        serde_json::to_string(&tags).unwrap(),
                        notes_html,
                        notes_md,
                        notes_text,
                        is_pinned,
                        now,
                        id
                    ],
                )
                .map_err(|e| format!("更新项目失败: {e}"))?;
        }

        self.get_project(id)?
            .ok_or_else(|| "更新后未找到项目".to_string())
    }

    pub fn toggle_pin(&self, id: &str) -> Result<ProjectRecord, String> {
        let existing = self
            .get_project(id)?
            .ok_or_else(|| format!("项目不存在: {id}"))?;
        {
            let guard = self.state.lock().unwrap();
            guard
                .conn
                .execute(
                    "UPDATE projects SET is_pinned = ?1 WHERE id = ?2",
                    params![if existing.is_pinned { 0 } else { 1 }, id],
                )
                .map_err(|e| format!("置顶切换失败: {e}"))?;
        }
        self.get_project(id)?
            .ok_or_else(|| "置顶后未找到项目".to_string())
    }

    pub fn soft_delete(&self, id: &str) -> Result<(), String> {
        let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let guard = self.state.lock().unwrap();
        guard
            .conn
            .execute(
                "UPDATE projects SET is_deleted = 1, is_pinned = 0, deleted_at = ?1 WHERE id = ?2",
                params![now, id],
            )
            .map_err(|e| format!("移入回收站失败: {e}"))?;
        Ok(())
    }

    pub fn restore_project(&self, id: &str) -> Result<(), String> {
        let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let guard = self.state.lock().unwrap();
        guard
            .conn
            .execute(
                "UPDATE projects SET is_deleted = 0, deleted_at = NULL, updated_at = ?1 WHERE id = ?2",
                params![now, id],
            )
            .map_err(|e| format!("恢复项目失败: {e}"))?;
        Ok(())
    }

    pub fn hard_delete(&self, id: &str) -> Result<(), String> {
        let guard = self.state.lock().unwrap();
        guard
            .conn
            .execute("DELETE FROM project_sync_state WHERE project_id = ?1", params![id])
            .map_err(|e| format!("清理同步状态失败: {e}"))?;
        guard
            .conn
            .execute("DELETE FROM project_notes_history WHERE project_id = ?1", params![id])
            .map_err(|e| format!("清理历史快照失败: {e}"))?;
        guard
            .conn
            .execute("DELETE FROM projects WHERE id = ?1", params![id])
            .map_err(|e| format!("彻底删除失败: {e}"))?;
        Ok(())
    }

    pub fn empty_trash(&self) -> Result<usize, String> {
        let guard = self.state.lock().unwrap();
        let count: i64 = guard
            .conn
            .query_row("SELECT COUNT(*) FROM projects WHERE is_deleted = 1", [], |r| r.get(0))
            .unwrap_or(0);
        guard
            .conn
            .execute(
                "DELETE FROM project_sync_state WHERE project_id IN (SELECT id FROM projects WHERE is_deleted = 1)",
                [],
            )
            .map_err(|e| format!("清理回收站同步状态失败: {e}"))?;
        guard
            .conn
            .execute(
                "DELETE FROM project_notes_history WHERE project_id IN (SELECT id FROM projects WHERE is_deleted = 1)",
                [],
            )
            .map_err(|e| format!("清理回收站历史快照失败: {e}"))?;
        guard
            .conn
            .execute("DELETE FROM projects WHERE is_deleted = 1", [])
            .map_err(|e| format!("清空回收站失败: {e}"))?;
        Ok(count.max(0) as usize)
    }

    pub fn get_stats(&self) -> Result<ProjectStats, String> {
        let guard = self.state.lock().unwrap();
        let mut stmt = guard
            .conn
            .prepare("SELECT type, status, tags, is_pinned, is_deleted FROM projects")
            .map_err(|e| format!("查询统计失败: {e}"))?;

        let mut all = 0usize;
        let mut pinned = 0usize;
        let mut work = 0usize;
        let mut personal = 0usize;
        let mut trash = 0usize;
        let mut by_status: HashMap<String, usize> = HashMap::from([
            ("active".to_string(), 0),
            ("maintaining".to_string(), 0),
            ("paused".to_string(), 0),
            ("archived".to_string(), 0),
        ]);
        let mut tag_map: HashMap<String, usize> = HashMap::new();

        let rows = stmt
            .query_map([], |r| {
                let t: String = r.get(0)?;
                let st: String = r.get(1)?;
                let tags_raw: String = r.get(2)?;
                let is_pin: i64 = r.get(3)?;
                let is_del: i64 = r.get(4)?;
                Ok((t, st, tags_raw, is_pin, is_del))
            })
            .map_err(|e| format!("遍历统计行失败: {e}"))?;

        for row in rows.flatten() {
            let (ptype, status, tags_raw, is_pin, is_del) = row;
            if is_del == 1 {
                trash += 1;
                continue;
            }
            all += 1;
            if is_pin == 1 {
                pinned += 1;
            }
            if ptype == "personal" {
                personal += 1;
            } else {
                work += 1;
            }
            if let Some(cnt) = by_status.get_mut(&status) {
                *cnt += 1;
            }
            let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
            for t in tags {
                *tag_map.entry(t).or_insert(0) += 1;
            }
        }

        let mut tags: Vec<TagCount> = tag_map
            .into_iter()
            .map(|(name, count)| TagCount { name, count })
            .collect();
        tags.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));

        Ok(ProjectStats {
            all,
            pinned,
            work,
            personal,
            trash,
            by_status,
            tags,
        })
    }

    pub fn collect_all_notes_html(&self) -> Result<Vec<String>, String> {
        let guard = self.state.lock().unwrap();
        let mut stmt = guard
            .conn
            .prepare("SELECT notes_md || char(10) || notes_html FROM projects WHERE notes_md != '' OR notes_html != ''")
            .map_err(|e| format!("查询项目正文失败: {e}"))?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| format!("读取项目正文失败: {e}"))?;
        let mut list = Vec::new();
        for item in rows {
            list.push(item.map_err(|e| format!("解析正文失败: {e}"))?);
        }
        Ok(list)
    }

    pub fn get_dashboard_data(&self) -> Result<DashboardData, String> {
        let guard = self.state.lock().unwrap();
        let mut stmt = guard
            .conn
            .prepare("SELECT * FROM projects ORDER BY updated_at DESC")
            .map_err(|e| format!("查询大屏数据失败: {e}"))?;
        let rows = stmt
            .query_map([], map_row)
            .map_err(|e| format!("读取大屏数据失败: {e}"))?;

        let mut active_projects = Vec::new();
        let mut trash_count = 0usize;
        for r in rows.flatten() {
            if r.is_deleted {
                trash_count += 1;
            } else {
                active_projects.push(r);
            }
        }

        let mut by_status: HashMap<String, usize> = HashMap::from([
            ("active".to_string(), 0),
            ("maintaining".to_string(), 0),
            ("paused".to_string(), 0),
            ("archived".to_string(), 0),
        ]);
        let mut tag_map: HashMap<String, usize> = HashMap::new();

        let today = Local::now().date_naive();
        let mut trend_14_days = Vec::with_capacity(14);
        let mut trend_index: HashMap<String, usize> = HashMap::new();
        for offset in (0..14).rev() {
            let d = today - Duration::days(offset);
            let date_str = d.format("%Y-%m-%d").to_string();
            let label = d.format("%m/%d").to_string();
            trend_index.insert(date_str.clone(), trend_14_days.len());
            trend_14_days.push(DashboardTrendPoint {
                date: date_str,
                label,
                active_count: 0,
                created_count: 0,
            });
        }

        let seven_days_ago = Utc::now() - Duration::days(7);

        let mut work_count = 0usize;
        let mut personal_count = 0usize;
        let mut pinned_count = 0usize;
        let mut updated_last_7_days = 0usize;
        let mut total_words = 0usize;
        let mut total_images = 0usize;
        let mut total_links = 0usize;
        let mut complete_count = 0usize;
        let mut todo_done = 0usize;
        let mut todo_pending = 0usize;

        let mut pending_tasks = Vec::new();
        let mut incomplete_projects = Vec::new();
        let mut recent_projects = Vec::new();

        for p in &active_projects {
            if p.project_type == "personal" {
                personal_count += 1;
            } else {
                work_count += 1;
            }
            if p.is_pinned {
                pinned_count += 1;
            }
            if let Some(c) = by_status.get_mut(&p.status) {
                *c += 1;
            }

            if let Ok(dt) = DateTime::parse_from_rfc3339(&p.updated_at) {
                if dt.with_timezone(&Utc) >= seven_days_ago {
                    updated_last_7_days += 1;
                }
            }

            let word_count = re_whitespace()
                .replace_all(&p.notes_text, "")
                .chars()
                .count();
            total_words += word_count;
            let image_count = if !p.notes_md.trim().is_empty() {
                count_images_in_markdown(&p.notes_md)
            } else {
                re_img_tag().find_iter(&p.notes_html).count()
            };
            total_images += image_count;

            if !p.location.trim().is_empty() {
                total_links += 1;
            }
            total_links += p
                .extra_links
                .iter()
                .filter(|l| !l.url.trim().is_empty())
                .count();

            let mut missing = Vec::new();
            if p.description.trim().is_empty() {
                missing.push("描述".to_string());
            }
            if p.location.trim().is_empty() {
                missing.push("主位置".to_string());
            }
            if missing.is_empty() {
                complete_count += 1;
            } else if incomplete_projects.len() < 8 {
                incomplete_projects.push(DashboardIncompleteProject {
                    id: p.id.clone(),
                    name: if p.name.is_empty() {
                        "未命名项目".to_string()
                    } else {
                        p.name.clone()
                    },
                    project_type: p.project_type.clone(),
                    missing,
                });
            }

            for tag in &p.tags {
                *tag_map.entry(tag.clone()).or_insert(0) += 1;
            }

            let tasks = if !p.notes_md.trim().is_empty() {
                extract_tasks_from_markdown(&p.notes_md)
            } else {
                extract_tasks_from_html(&p.notes_html)
            };
            for (text, checked) in tasks {
                if checked {
                    todo_done += 1;
                } else {
                    todo_pending += 1;
                    if pending_tasks.len() < 15 {
                        pending_tasks.push(DashboardPendingTask {
                            project_id: p.id.clone(),
                            project_name: if p.name.is_empty() {
                                "未命名项目".to_string()
                            } else {
                                p.name.clone()
                            },
                            project_type: p.project_type.clone(),
                            text,
                        });
                    }
                }
            }

            let created_key = to_local_date_key(&p.created_at);
            if let Some(&idx) = trend_index.get(&created_key) {
                trend_14_days[idx].created_count += 1;
            }
            let updated_key = to_local_date_key(&p.updated_at);
            if let Some(&idx) = trend_index.get(&updated_key) {
                trend_14_days[idx].active_count += 1;
            }

            if recent_projects.len() < 6 {
                recent_projects.push(DashboardRecentProject {
                    id: p.id.clone(),
                    name: if p.name.is_empty() {
                        "未命名项目".to_string()
                    } else {
                        p.name.clone()
                    },
                    project_type: p.project_type.clone(),
                    status: p.status.clone(),
                    location: p.location.clone(),
                    word_count,
                    is_pinned: p.is_pinned,
                    updated_at: p.updated_at.clone(),
                });
            }
        }

        let total = active_projects.len();
        let avg_words = if total > 0 {
            ((total_words as f64) / (total as f64)).round() as usize
        } else {
            0
        };
        let completeness_rate = if total > 0 {
            (((complete_count as f64) / (total as f64)) * 100.0).round() as usize
        } else {
            0
        };

        let mut tags: Vec<TagCount> = tag_map
            .into_iter()
            .map(|(name, count)| TagCount { name, count })
            .collect();
        tags.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));

        Ok(DashboardData {
            total,
            work_count,
            personal_count,
            pinned_count,
            trash_count,
            updated_last_7_days,
            total_words,
            avg_words,
            total_images,
            total_links,
            complete_count,
            completeness_rate,
            todo_done,
            todo_pending,
            by_status,
            tags,
            trend_14_days,
            recent_projects,
            pending_tasks,
            incomplete_projects,
        })
    }

    pub fn get_sync_state(&self, project_id: &str) -> Result<Option<StoredSyncState>, String> {
        let guard = self.state.lock().unwrap();
        let row = guard
            .conn
            .query_row(
                r#"
                SELECT project_id, last_fingerprint, last_commit, last_synced_at, last_attempt_at,
                       draft_md, draft_summary, draft_fingerprint, draft_commit, draft_base_hash,
                       draft_files_json, draft_created_at, ignored_fingerprint
                FROM project_sync_state
                WHERE project_id = ?1
                "#,
                params![project_id],
                |r| {
                    let files_json: String = r.get(10)?;
                    let draft_files: Vec<String> = serde_json::from_str(&files_json).unwrap_or_default();
                    Ok(StoredSyncState {
                        project_id: r.get(0)?,
                        last_fingerprint: r.get(1)?,
                        last_commit: r.get(2)?,
                        last_synced_at: r.get(3)?,
                        last_attempt_at: r.get(4)?,
                        draft_md: r.get(5)?,
                        draft_summary: r.get(6)?,
                        draft_fingerprint: r.get(7)?,
                        draft_commit: r.get(8)?,
                        draft_base_hash: r.get(9)?,
                        draft_files,
                        draft_created_at: r.get(11)?,
                        ignored_fingerprint: r.get(12)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("读取同步状态失败: {e}"))?;
        Ok(row)
    }

    pub fn record_sync_attempt(&self, project_id: &str, attempted_at: &str) -> Result<(), String> {
        let guard = self.state.lock().unwrap();
        guard
            .conn
            .execute(
                r#"
                INSERT INTO project_sync_state (project_id, last_attempt_at)
                VALUES (?1, ?2)
                ON CONFLICT(project_id) DO UPDATE SET last_attempt_at = excluded.last_attempt_at
                "#,
                params![project_id, attempted_at],
            )
            .map_err(|e| format!("记录同步尝试时间失败: {e}"))?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn save_sync_draft(
        &self,
        project_id: &str,
        draft_md: &str,
        summary: &str,
        fingerprint: &str,
        commit: &str,
        base_hash: &str,
        scanned_files: &[String],
        created_at: &str,
    ) -> Result<(), String> {
        let files_json = serde_json::to_string(scanned_files).unwrap_or_else(|_| "[]".to_string());
        let guard = self.state.lock().unwrap();
        guard
            .conn
            .execute(
                r#"
                INSERT INTO project_sync_state (
                  project_id, draft_md, draft_summary, draft_fingerprint, draft_commit,
                  draft_base_hash, draft_files_json, draft_created_at, ignored_fingerprint
                )
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, '')
                ON CONFLICT(project_id) DO UPDATE SET
                  draft_md = excluded.draft_md,
                  draft_summary = excluded.draft_summary,
                  draft_fingerprint = excluded.draft_fingerprint,
                  draft_commit = excluded.draft_commit,
                  draft_base_hash = excluded.draft_base_hash,
                  draft_files_json = excluded.draft_files_json,
                  draft_created_at = excluded.draft_created_at,
                  ignored_fingerprint = ''
                "#,
                params![
                    project_id,
                    draft_md,
                    summary,
                    fingerprint,
                    commit,
                    base_hash,
                    files_json,
                    created_at
                ],
            )
            .map_err(|e| format!("保存同步草稿失败: {e}"))?;
        Ok(())
    }

    pub fn mark_project_synced(
        &self,
        project_id: &str,
        fingerprint: &str,
        commit: &str,
        synced_at: &str,
    ) -> Result<(), String> {
        let guard = self.state.lock().unwrap();
        guard
            .conn
            .execute(
                r#"
                INSERT INTO project_sync_state (
                  project_id, last_fingerprint, last_commit, last_synced_at, last_attempt_at,
                  draft_md, draft_summary, draft_fingerprint, draft_commit, draft_base_hash,
                  draft_files_json, draft_created_at, ignored_fingerprint
                )
                VALUES (?1, ?2, ?3, ?4, ?4, NULL, NULL, NULL, NULL, NULL, '[]', NULL, '')
                ON CONFLICT(project_id) DO UPDATE SET
                  last_fingerprint = excluded.last_fingerprint,
                  last_commit = excluded.last_commit,
                  last_synced_at = excluded.last_synced_at,
                  last_attempt_at = excluded.last_attempt_at,
                  draft_md = NULL,
                  draft_summary = NULL,
                  draft_fingerprint = NULL,
                  draft_commit = NULL,
                  draft_base_hash = NULL,
                  draft_files_json = '[]',
                  draft_created_at = NULL,
                  ignored_fingerprint = ''
                "#,
                params![project_id, fingerprint, commit, synced_at],
            )
            .map_err(|e| format!("更新同步状态失败: {e}"))?;
        Ok(())
    }

    pub fn discard_sync_draft(
        &self,
        project_id: &str,
        ignore_fingerprint: Option<&str>,
    ) -> Result<(), String> {
        let guard = self.state.lock().unwrap();
        if let Some(fp) = ignore_fingerprint.map(str::trim).filter(|s| !s.is_empty()) {
            guard
                .conn
                .execute(
                    r#"
                    INSERT INTO project_sync_state (project_id, ignored_fingerprint)
                    VALUES (?1, ?2)
                    ON CONFLICT(project_id) DO UPDATE SET
                      draft_md = NULL,
                      draft_summary = NULL,
                      draft_fingerprint = NULL,
                      draft_commit = NULL,
                      draft_base_hash = NULL,
                      draft_files_json = '[]',
                      draft_created_at = NULL,
                      ignored_fingerprint = excluded.ignored_fingerprint
                    "#,
                    params![project_id, fp],
                )
                .map_err(|e| format!("放弃同步草稿失败: {e}"))?;
        } else {
            guard
                .conn
                .execute(
                    r#"
                    UPDATE project_sync_state
                    SET draft_md = NULL,
                        draft_summary = NULL,
                        draft_fingerprint = NULL,
                        draft_commit = NULL,
                        draft_base_hash = NULL,
                        draft_files_json = '[]',
                        draft_created_at = NULL
                    WHERE project_id = ?1
                    "#,
                    params![project_id],
                )
                .map_err(|e| format!("清空同步草稿失败: {e}"))?;
        }
        Ok(())
    }

    pub fn push_notes_history(
        &self,
        project_id: &str,
        notes_md: &str,
        source: &str,
        summary: &str,
    ) -> Result<ProjectNotesHistoryItem, String> {
        let id = Uuid::new_v4().to_string();
        let created_at = Utc::now().to_rfc3339();
        let guard = self.state.lock().unwrap();
        guard
            .conn
            .execute(
                r#"
                INSERT INTO project_notes_history (id, project_id, notes_md, source, summary, created_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                "#,
                params![id, project_id, notes_md, source, summary, created_at],
            )
            .map_err(|e| format!("保存历史快照失败: {e}"))?;

        guard
            .conn
            .execute(
                r#"
                DELETE FROM project_notes_history
                WHERE project_id = ?1
                  AND id NOT IN (
                    SELECT id FROM project_notes_history
                    WHERE project_id = ?1
                    ORDER BY created_at DESC, rowid DESC
                    LIMIT 5
                  )
                "#,
                params![project_id],
            )
            .map_err(|e| format!("清理过期历史快照失败: {e}"))?;

        Ok(ProjectNotesHistoryItem {
            id,
            project_id: project_id.to_string(),
            notes_md: notes_md.to_string(),
            source: source.to_string(),
            summary: summary.to_string(),
            created_at,
        })
    }

    pub fn list_notes_history(&self, project_id: &str) -> Result<Vec<ProjectNotesHistoryItem>, String> {
        let guard = self.state.lock().unwrap();
        let mut stmt = guard
            .conn
            .prepare(
                r#"
                SELECT id, project_id, notes_md, source, summary, created_at
                FROM project_notes_history
                WHERE project_id = ?1
                ORDER BY created_at DESC, rowid DESC
                LIMIT 5
                "#,
            )
            .map_err(|e| format!("查询历史快照失败: {e}"))?;
        let rows = stmt
            .query_map(params![project_id], |r| {
                Ok(ProjectNotesHistoryItem {
                    id: r.get(0)?,
                    project_id: r.get(1)?,
                    notes_md: r.get(2)?,
                    source: r.get(3)?,
                    summary: r.get(4)?,
                    created_at: r.get(5)?,
                })
            })
            .map_err(|e| format!("读取历史快照失败: {e}"))?;

        let mut list = Vec::new();
        for row in rows {
            list.push(row.map_err(|e| format!("解析历史快照失败: {e}"))?);
        }
        Ok(list)
    }

    pub fn get_notes_history_item(
        &self,
        project_id: &str,
        history_id: &str,
    ) -> Result<Option<ProjectNotesHistoryItem>, String> {
        let guard = self.state.lock().unwrap();
        let item = guard
            .conn
            .query_row(
                r#"
                SELECT id, project_id, notes_md, source, summary, created_at
                FROM project_notes_history
                WHERE project_id = ?1 AND id = ?2
                "#,
                params![project_id, history_id],
                |r| {
                    Ok(ProjectNotesHistoryItem {
                        id: r.get(0)?,
                        project_id: r.get(1)?,
                        notes_md: r.get(2)?,
                        source: r.get(3)?,
                        summary: r.get(4)?,
                        created_at: r.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("读取目标历史快照失败: {e}"))?;
        Ok(item)
    }
}

#[derive(Debug, Clone)]
pub struct StoredSyncState {
    pub project_id: String,
    pub last_fingerprint: String,
    pub last_commit: String,
    pub last_synced_at: Option<String>,
    pub last_attempt_at: Option<String>,
    pub draft_md: Option<String>,
    pub draft_summary: Option<String>,
    pub draft_fingerprint: Option<String>,
    pub draft_commit: Option<String>,
    pub draft_base_hash: Option<String>,
    pub draft_files: Vec<String>,
    pub draft_created_at: Option<String>,
    pub ignored_fingerprint: String,
}

pub fn sha256_text(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vault_db_test_{}_{}", name, Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_db_crud_search_slim_and_dashboard() {
        let dir = temp_dir("crud");
        let db = VaultDatabase::open(&dir).unwrap();

        let dash = db.get_dashboard_data().unwrap();
        assert_eq!(dash.total, 2);
        assert_eq!(dash.work_count, 1);
        assert_eq!(dash.personal_count, 1);
        assert_eq!(dash.trend_14_days.len(), 14);
        assert_eq!(dash.todo_done, 1);
        assert_eq!(dash.todo_pending, 1);

        let created = db
            .create_project(ProjectCreateInput {
                name: Some("档案测试工作项目".to_string()),
                project_type: Some("work".to_string()),
                notes_html: Some(
                    "<h2>部署手册</h2><p>通过 <strong>Docker</strong> 启动，端口 9000。</p>"
                        .to_string(),
                ),
                ..Default::default()
            })
            .unwrap();

        let list = db
            .list_projects(ProjectFilter {
                scope: "all".to_string(),
                status: None,
                tag: None,
                keyword: Some("Docker".to_string()),
                sort_by: None,
            })
            .unwrap();
        assert!(list.iter().any(|p| p.id == created.id));
        let found = list.iter().find(|p| p.id == created.id).unwrap();
        assert_eq!(found.notes_html, "");
        assert_eq!(found.notes_md, "");
        assert_eq!(found.notes_text, "");

        let full = db.get_project(&created.id).unwrap().unwrap();
        assert!(full.notes_html.contains("Docker"));
        assert!(full.notes_md.contains("Docker"));

        let mode: String = db
            .state
            .lock()
            .unwrap()
            .conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode.to_lowercase(), "wal");

        db.soft_delete(&created.id).unwrap();
        assert_eq!(db.get_stats().unwrap().trash, 1);
        let all_notes = db.collect_all_notes_html().unwrap();
        assert!(all_notes.iter().any(|h| h.contains("Docker")));
        db.restore_project(&created.id).unwrap();
        assert_eq!(db.get_stats().unwrap().trash, 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_extract_tasks() {
        let sample = r#"
          <ul><li>普通列表</li></ul>
          <ul data-type="taskList">
            <li data-type="taskItem" data-checked="true"><p>已完成任务</p></li>
            <li data-checked="false" data-type="taskItem"><p>待处理任务A</p></li>
          </ul>
        "#;
        let tasks = extract_tasks_from_html(sample);
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0], ("已完成任务".to_string(), true));
        assert_eq!(tasks[1], ("待处理任务A".to_string(), false));

        let md_sample = r#"
- 普通列表
- [x] 已完成任务M
* [ ] 待处理任务B
```markdown
- [ ] 代码块内假待办不应提取
```
1. [X] 有序已完成
![图](vault-asset://media/shot1.png)
"#;
        let md_tasks = extract_tasks_from_markdown(md_sample);
        assert_eq!(md_tasks.len(), 3);
        assert_eq!(md_tasks[0], ("已完成任务M".to_string(), true));
        assert_eq!(md_tasks[1], ("待处理任务B".to_string(), false));
        assert_eq!(md_tasks[2], ("有序已完成".to_string(), true));
        assert_eq!(count_images_in_markdown(md_sample), 1);
    }

    #[test]
    fn test_legacy_db_migration_to_notes_md() {
        let dir = temp_dir("legacy_mig");
        let db_path = dir.join("archive.db");
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                r#"
                CREATE TABLE projects (
                  id TEXT PRIMARY KEY,
                  name TEXT NOT NULL,
                  type TEXT NOT NULL DEFAULT 'work',
                  status TEXT NOT NULL DEFAULT 'active',
                  description TEXT NOT NULL DEFAULT '',
                  location TEXT NOT NULL DEFAULT '',
                  extra_links TEXT NOT NULL DEFAULT '[]',
                  tags TEXT NOT NULL DEFAULT '[]',
                  notes_html TEXT NOT NULL DEFAULT '',
                  notes_text TEXT NOT NULL DEFAULT '',
                  is_pinned INTEGER NOT NULL DEFAULT 0,
                  is_deleted INTEGER NOT NULL DEFAULT 0,
                  deleted_at TEXT,
                  created_at TEXT NOT NULL,
                  updated_at TEXT NOT NULL
                );
                CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                INSERT INTO meta (key, value) VALUES ('seeded', '1');
                INSERT INTO projects (id, name, notes_html, notes_text, created_at, updated_at)
                VALUES ('legacy-1', '旧版档案', '<h2>旧标题</h2><p>包含 <strong>重要</strong> 内容</p>', '旧标题 包含 重要 内容', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
                "#,
            )
            .unwrap();
        }

        let db = VaultDatabase::open(&dir).unwrap();
        let rec = db.get_project("legacy-1").unwrap().unwrap();
        assert!(rec.notes_md.contains("## 旧标题"));
        assert!(rec.notes_md.contains("**重要**"));
        assert!(rec.notes_html.contains("<h2>旧标题</h2>"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_sync_state_history_limit_and_cascade_delete() {
        let dir = temp_dir("sync_state");
        let db = VaultDatabase::open(&dir).unwrap();
        let proj = db
            .create_project(ProjectCreateInput {
                name: Some("同步测试项目".to_string()),
                notes_md: Some("初始内容".to_string()),
                ..Default::default()
            })
            .unwrap();

        db.save_sync_draft(
            &proj.id,
            "草稿内容",
            "更新了架构说明",
            "fp-1",
            "abc1234",
            &sha256_text("初始内容"),
            &["README.md".to_string()],
            "2026-12-18T10:00:00Z",
        )
        .unwrap();
        let st = db.get_sync_state(&proj.id).unwrap().unwrap();
        assert_eq!(st.draft_md.as_deref(), Some("草稿内容"));
        assert_eq!(st.draft_files, vec!["README.md".to_string()]);

        db.discard_sync_draft(&proj.id, Some("fp-1")).unwrap();
        let st2 = db.get_sync_state(&proj.id).unwrap().unwrap();
        assert!(st2.draft_md.is_none());
        assert_eq!(st2.ignored_fingerprint, "fp-1");

        db.mark_project_synced(&proj.id, "fp-2", "def5678", "2026-12-18T10:05:00Z")
            .unwrap();
        let st3 = db.get_sync_state(&proj.id).unwrap().unwrap();
        assert_eq!(st3.last_fingerprint, "fp-2");
        assert_eq!(st3.ignored_fingerprint, "");

        for i in 1..=7 {
            db.push_notes_history(
                &proj.id,
                &format!("版本 {i}"),
                "ai_sync",
                &format!("摘要 {i}"),
            )
            .unwrap();
        }
        let history = db.list_notes_history(&proj.id).unwrap();
        assert_eq!(history.len(), 5);
        assert_eq!(history[0].notes_md, "版本 7");
        assert_eq!(history[4].notes_md, "版本 3");

        db.hard_delete(&proj.id).unwrap();
        assert!(db.get_sync_state(&proj.id).unwrap().is_none());
        assert!(db.list_notes_history(&proj.id).unwrap().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
