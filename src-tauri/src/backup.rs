use crate::assets::{mime_from_path, resolve_vault_asset_file_path};
use crate::db::VaultDatabase;
use crate::models::ProjectRecord;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use pulldown_cmark::{html as md_html, Options as MdOptions, Parser as MdParser};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::OnceLock;
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

/// 备份导入上限，防止恶意压缩包（zip bomb）耗尽内存/磁盘。
const MAX_IMPORT_ENTRIES: usize = 10_000;
const MAX_IMPORT_DB_BYTES: u64 = 512 * 1024 * 1024;
const MAX_IMPORT_ATTACHMENT_BYTES: u64 = 64 * 1024 * 1024;
const MAX_IMPORT_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;

/// 导入暂存目录守卫：无论成功失败，离开作用域时清理暂存内容。
struct StagingGuard(std::path::PathBuf);

impl Drop for StagingGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 将压缩条目流式写入目标文件，边读边计数，超限立即报错。
fn copy_entry_limited<R: Read>(
    reader: &mut R,
    dest: &Path,
    limit: u64,
    total: &mut u64,
    label: &str,
) -> Result<(), String> {
    let mut file = File::create(dest).map_err(|e| format!("写入{label}失败: {e}"))?;
    let mut limited = reader.by_ref().take(limit + 1);
    let written = io::copy(&mut limited, &mut file).map_err(|e| format!("读取{label}失败: {e}"))?;
    if written > limit {
        return Err(format!("备份包中的{label}超过大小上限，已拒绝导入"));
    }
    *total = total.saturating_add(written);
    if *total > MAX_IMPORT_TOTAL_BYTES {
        return Err("备份包解压总大小超过上限，已拒绝导入".to_string());
    }
    file.flush().map_err(|e| format!("写入{label}失败: {e}"))?;
    Ok(())
}

fn status_label(status: &str) -> &str {
    match status {
        "active" => "进行中",
        "maintaining" => "维护中",
        "paused" => "暂停",
        "archived" => "已归档",
        other => other,
    }
}

pub fn export_backup_zip_to_path(
    data_dir: &Path,
    target_zip_path: &Path,
    vault_db: &VaultDatabase,
) -> Result<(), String> {
    vault_db.checkpoint_wal();
    let file = File::create(target_zip_path).map_err(|e| format!("创建备份文件失败: {e}"))?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let db_path = data_dir.join("archive.db");
    if db_path.exists() {
        let bytes = fs::read(&db_path).map_err(|e| format!("读取数据库失败: {e}"))?;
        zip.start_file("archive.db", options)
            .map_err(|e| format!("写入备份失败: {e}"))?;
        zip.write_all(&bytes)
            .map_err(|e| format!("写入备份失败: {e}"))?;
    }

    let attachments_dir = data_dir.join("attachments");
    if attachments_dir.exists() {
        let entries = fs::read_dir(&attachments_dir).map_err(|e| format!("读取附件目录失败: {e}"))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    let bytes = fs::read(&path).map_err(|e| format!("读取附件失败: {e}"))?;
                    zip.start_file(format!("attachments/{name}"), options)
                        .map_err(|e| format!("写入附件到压缩包失败: {e}"))?;
                    zip.write_all(&bytes)
                        .map_err(|e| format!("写入附件数据失败: {e}"))?;
                }
            }
        }
    }

    zip.finish().map_err(|e| format!("完成压缩包写入失败: {e}"))?;
    Ok(())
}

pub fn import_backup_zip_from_path(
    zip_path: &Path,
    data_dir: &Path,
    vault_db: &VaultDatabase,
) -> Result<usize, String> {
    let file = File::open(zip_path).map_err(|e| format!("打开备份包失败: {e}"))?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("解析备份包失败: {e}"))?;
    if archive.len() > MAX_IMPORT_ENTRIES {
        return Err("备份包条目数量超过上限，已拒绝导入".to_string());
    }

    // 先全部解压到数据目录内的暂存目录（同文件系统，后续 rename 原子），
    // 校验通过且附件齐备后才与数据库一起切换；任一步失败都不动现有数据。
    fs::create_dir_all(data_dir).map_err(|e| format!("创建数据目录失败: {e}"))?;
    let staging_dir = data_dir.join(format!(".import-staging-{}", Uuid::new_v4().simple()));
    let staged_attachments = staging_dir.join("attachments");
    fs::create_dir_all(&staged_attachments).map_err(|e| format!("创建导入暂存目录失败: {e}"))?;
    let _staging_guard = StagingGuard(staging_dir.clone());
    let staged_db = staging_dir.join("archive.db");

    let mut seen_db = false;
    let mut seen_attachments: HashSet<String> = HashSet::new();
    let mut total_bytes: u64 = 0;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("读取压缩条目失败: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let normalized = entry.name().replace('\\', "/");
        if normalized == "archive.db" {
            if seen_db {
                return Err("无效的备份包：archive.db 条目重复".to_string());
            }
            if entry.size() > MAX_IMPORT_DB_BYTES {
                return Err("备份包中的数据库超过大小上限，已拒绝导入".to_string());
            }
            copy_entry_limited(
                &mut entry,
                &staged_db,
                MAX_IMPORT_DB_BYTES,
                &mut total_bytes,
                "备份数据库",
            )?;
            seen_db = true;
        } else if let Some(rest) = normalized.strip_prefix("attachments/") {
            // 附件只允许拍平为单文件名；路径穿越、ADS/盘符冒号直接拒绝，
            // 拍平后重名（含大小写不敏感文件系统上的冲突）也拒绝，避免互相覆盖。
            if rest.is_empty()
                || rest.contains(':')
                || rest.split('/').any(|seg| seg.is_empty() || seg == "." || seg == "..")
            {
                return Err(format!("无效的备份包：附件路径不合法（{normalized}）"));
            }
            let name = Path::new(rest)
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|n| !n.is_empty() && *n != "." && *n != "..")
                .ok_or_else(|| format!("无效的备份包：附件文件名不合法（{normalized}）"))?
                .to_string();
            if !seen_attachments.insert(name.to_ascii_lowercase()) {
                return Err(format!(
                    "无效的备份包：附件 {name} 重名（拍平后冲突），已拒绝导入"
                ));
            }
            if entry.size() > MAX_IMPORT_ATTACHMENT_BYTES {
                return Err(format!("备份包中的附件 {name} 超过大小上限，已拒绝导入"));
            }
            copy_entry_limited(
                &mut entry,
                &staged_attachments.join(&name),
                MAX_IMPORT_ATTACHMENT_BYTES,
                &mut total_bytes,
                "附件",
            )?;
        }
        // 其他条目忽略（不解压），但已计入条目数上限。
    }

    if !seen_db {
        return Err("无效的备份包：未找到 archive.db 文件".to_string());
    }

    // 替换前在暂存副本上做完整性 + 必需表/列校验并跑迁移，
    // 不兼容的库在这里就被拒绝，不会碰到现有数据库。
    let count = crate::db::validate_import_database(&staged_db)?;

    // 数据库与附件一起切换，失败时由 db 层回滚到旧库与旧附件。
    vault_db.replace_database_and_attachments(&staged_db, Some(&staged_attachments), data_dir)?;

    Ok(count)
}

fn html_decode(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&NBSP;", " ")
        .replace("&lt;", "<")
        .replace("&LT;", "<")
        .replace("&gt;", ">")
        .replace("&GT;", ">")
        .replace("&amp;", "&")
        .replace("&AMP;", "&")
        .replace("&quot;", "\"")
        .replace("&QUOT;", "\"")
        .replace("&#39;", "'")
}

pub fn html_to_markdown(html: &str) -> String {
    if html.is_empty() {
        return String::new();
    }
    let mut md = html.to_string();

    let re_pre = Regex::new(r"(?is)<pre[^>]*><code[^>]*>(.*?)</code></pre>").unwrap();
    let re_br = Regex::new(r"(?i)<br\s*/?>").unwrap();
    let re_tags = Regex::new(r"<[^>]+>").unwrap();
    md = re_pre
        .replace_all(&md, |caps: &regex::Captures| {
            let inner = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let s = re_br.replace_all(inner, "\n");
            let s = re_tags.replace_all(&s, "");
            format!("\n```\n{}\n```\n", html_decode(&s))
        })
        .to_string();

    for lvl in 1..=6 {
        let pat = format!(r"(?is)<h{lvl}[^>]*>(.*?)</h{lvl}>");
        let re_h = Regex::new(&pat).unwrap();
        let prefix = "#".repeat(lvl);
        md = re_h
            .replace_all(&md, |caps: &regex::Captures| {
                let inner = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                let clean = re_tags.replace_all(inner, "").trim().to_string();
                format!("\n{prefix} {clean}\n\n")
            })
            .to_string();
    }

    let re_img_alt =
        Regex::new(r#"(?is)<img[^>]*src=["']([^"']+)["'][^>]*alt=["']?([^"'>]*)["']?[^>]*/?>"#)
            .unwrap();
    md = re_img_alt.replace_all(&md, "![$2]($1)").to_string();

    let re_img = Regex::new(r#"(?is)<img[^>]*src=["']([^"']+)["'][^>]*/?>"#).unwrap();
    md = re_img.replace_all(&md, "![]($1)").to_string();

    let re_a = Regex::new(r#"(?is)<a[^>]*href=["']([^"']+)["'][^>]*>(.*?)</a>"#).unwrap();
    md = re_a.replace_all(&md, "[$2]($1)").to_string();

    let re_strong = Regex::new(r"(?is)<(?:strong|b)[^>]*>(.*?)</(?:strong|b)>").unwrap();
    md = re_strong.replace_all(&md, "**$1**").to_string();

    let re_em = Regex::new(r"(?is)<(?:em|i)[^>]*>(.*?)</(?:em|i)>").unwrap();
    md = re_em.replace_all(&md, "*$1*").to_string();

    let re_del = Regex::new(r"(?is)<(?:s|del|strike)[^>]*>(.*?)</(?:s|del|strike)>").unwrap();
    md = re_del.replace_all(&md, "~~$1~~").to_string();

    let re_code = Regex::new(r"(?is)<code[^>]*>(.*?)</code>").unwrap();
    md = re_code.replace_all(&md, "`$1`").to_string();

    let re_mark = Regex::new(r"(?is)<mark[^>]*>(.*?)</mark>").unwrap();
    md = re_mark.replace_all(&md, "==$1==").to_string();

    let re_bq = Regex::new(r"(?is)<blockquote[^>]*>(.*?)</blockquote>").unwrap();
    let re_p_tag = Regex::new(r"(?i)</?p[^>]*>").unwrap();
    md = re_bq
        .replace_all(&md, |caps: &regex::Captures| {
            let inner = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let s = re_p_tag.replace_all(inner, "\n");
            let clean = re_tags.replace_all(&s, "").trim().to_string();
            let quoted: Vec<String> = clean.lines().map(|l| format!("> {l}")).collect();
            format!("\n{}\n\n", quoted.join("\n"))
        })
        .to_string();

    let re_li_done =
        Regex::new(r#"(?is)<li[^>]*data-checked=["']true["'][^>]*>(.*?)</li>"#).unwrap();
    md = re_li_done
        .replace_all(&md, |caps: &regex::Captures| {
            let inner = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            format!("- [x] {}\n", re_tags.replace_all(inner, "").trim())
        })
        .to_string();

    let re_li_todo =
        Regex::new(r#"(?is)<li[^>]*data-checked=["']false["'][^>]*>(.*?)</li>"#).unwrap();
    md = re_li_todo
        .replace_all(&md, |caps: &regex::Captures| {
            let inner = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            format!("- [ ] {}\n", re_tags.replace_all(inner, "").trim())
        })
        .to_string();

    let re_li = Regex::new(r"(?is)<li[^>]*>(.*?)</li>").unwrap();
    md = re_li
        .replace_all(&md, |caps: &regex::Captures| {
            let inner = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            format!("- {}\n", re_tags.replace_all(inner, "").trim())
        })
        .to_string();

    let re_table = Regex::new(r"(?is)<table[^>]*>(.*?)</table>").unwrap();
    let re_tr = Regex::new(r"(?is)<tr[^>]*>(.*?)</tr>").unwrap();
    let re_cell = Regex::new(r"(?is)<(?:th|td)[^>]*>(.*?)</(?:th|td)>").unwrap();
    let re_ws = Regex::new(r"\s+").unwrap();
    md = re_table
        .replace_all(&md, |t_caps: &regex::Captures| {
            let table_inner = t_caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let mut rows_out: Vec<String> = Vec::new();
            let mut col_count = 0usize;
            for r_caps in re_tr.captures_iter(table_inner) {
                let row_inner = r_caps.get(1).map(|m| m.as_str()).unwrap_or("");
                let mut cells = Vec::new();
                for cell_caps in re_cell.captures_iter(row_inner) {
                    let c = cell_caps.get(1).map(|m| m.as_str()).unwrap_or("");
                    let plain = html_decode(&re_tags.replace_all(c, ""));
                    let single_line = re_ws.replace_all(&plain, " ").trim().replace('|', "\\|");
                    cells.push(single_line);
                }
                if cells.is_empty() {
                    continue;
                }
                if rows_out.is_empty() {
                    col_count = cells.len();
                    rows_out.push(format!("| {} |", cells.join(" | ")));
                    let sep = vec!["---"; col_count].join(" | ");
                    rows_out.push(format!("| {sep} |"));
                } else {
                    while cells.len() < col_count {
                        cells.push(String::new());
                    }
                    rows_out.push(format!("| {} |", cells.join(" | ")));
                }
            }
            if rows_out.is_empty() {
                String::new()
            } else {
                format!("\n{}\n\n", rows_out.join("\n"))
            }
        })
        .to_string();

    let re_hr = Regex::new(r"(?i)<hr\s*/?>").unwrap();
    md = re_hr.replace_all(&md, "\n---\n").to_string();
    md = re_br.replace_all(&md, "\n").to_string();
    let re_p_end = Regex::new(r"(?i)</p>").unwrap();
    md = re_p_end.replace_all(&md, "\n\n").to_string();
    md = re_tags.replace_all(&md, "").to_string();
    md = html_decode(&md);
    let re_multi_nl = Regex::new(r"\n{3,}").unwrap();
    re_multi_nl.replace_all(&md, "\n\n").trim().to_string()
}

pub fn markdown_to_html(md: &str) -> String {
    if md.trim().is_empty() {
        return String::new();
    }
    let mut opts = MdOptions::empty();
    opts.insert(MdOptions::ENABLE_TABLES);
    opts.insert(MdOptions::ENABLE_TASKLISTS);
    opts.insert(MdOptions::ENABLE_STRIKETHROUGH);

    let parser = MdParser::new_ext(md, opts);
    let mut html_out = String::new();
    md_html::push_html(&mut html_out, parser);
    html_out
}

pub fn build_project_markdown(project: &ProjectRecord) -> String {
    let mut lines = vec![
        format!(
            "# {}",
            if project.name.is_empty() {
                "未命名项目"
            } else {
                &project.name
            }
        ),
        String::new(),
        format!(
            "- **项目类型**：{}",
            if project.project_type == "personal" {
                "自研"
            } else {
                "工作"
            }
        ),
        format!("- **项目状态**：{}", status_label(&project.status)),
        format!(
            "- **主位置**：{}",
            if project.location.is_empty() {
                "未填写"
            } else {
                &project.location
            }
        ),
        format!(
            "- **标签**：{}",
            if project.tags.is_empty() {
                "无".to_string()
            } else {
                project.tags.join("、")
            }
        ),
        format!("- **创建时间**：{}", project.created_at),
        format!("- **最后更新**：{}", project.updated_at),
    ];

    if !project.description.is_empty() {
        lines.push(String::new());
        lines.push("## 项目描述".to_string());
        lines.push(String::new());
        lines.push(project.description.clone());
    }

    if !project.extra_links.is_empty() {
        lines.push(String::new());
        lines.push("## 关联链接 / 路径".to_string());
        lines.push(String::new());
        for link in &project.extra_links {
            let label = if link.label.is_empty() {
                "链接"
            } else {
                &link.label
            };
            lines.push(format!("- {label}: {}", link.url));
        }
    }

    let body_md = if !project.notes_md.trim().is_empty() {
        project.notes_md.trim().to_string()
    } else {
        html_to_markdown(&project.notes_html)
    };
    lines.push(String::new());
    lines.push("## 其他说明".to_string());
    lines.push(String::new());
    lines.push(if body_md.is_empty() {
        "（暂无补充说明）".to_string()
    } else {
        body_md
    });
    lines.join("\n")
}

fn escape_html(str_val: &str) -> String {
    str_val
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn inline_vault_images_as_data_uri(html: &str, data_dir: &Path) -> String {
    if html.is_empty() {
        return String::new();
    }
    static RE_MEDIA_HTML: OnceLock<Regex> = OnceLock::new();
    let re = RE_MEDIA_HTML.get_or_init(|| {
        Regex::new(r#"(?i)(?:vault-asset://media|https?://vault-asset\.localhost/media)/([^\s"'<>?#]+)"#)
            .unwrap()
    });
    let mut cache: HashMap<String, Option<String>> = HashMap::new();
    re.replace_all(html, |caps: &regex::Captures| {
        let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
        let filename = caps
            .get(1)
            .map(|m| m.as_str().trim_matches('/'))
            .unwrap_or("");
        if filename.is_empty() {
            return full.to_string();
        }
        let cached = cache.entry(filename.to_string()).or_insert_with(|| {
            let uri = format!("vault-asset://media/{filename}");
            let file_path = resolve_vault_asset_file_path(data_dir, &uri)?;
            let bytes = fs::read(&file_path).ok()?;
            let mime = mime_from_path(&file_path);
            Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
        });
        cached.clone().unwrap_or_else(|| full.to_string())
    })
    .to_string()
}

pub fn build_project_html_with_assets(project: &ProjectRecord, data_dir: &Path) -> String {
    build_project_html_inner(project, Some(data_dir))
}

pub fn export_project_markdown_to_path(
    project: &ProjectRecord,
    data_dir: &Path,
    dest_path: &Path,
) -> Result<(), String> {
    let md = build_project_markdown(project);
    static RE_MEDIA_MD: OnceLock<Regex> = OnceLock::new();
    let re = RE_MEDIA_MD.get_or_init(|| {
        Regex::new(
            r#"(?i)(?:vault-asset://media|https?://vault-asset\.localhost/media)/([^\s"'<>?#\)]+)"#,
        )
        .unwrap()
    });

    let stem = dest_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("project");
    let assets_folder_name = format!("{stem}.assets");
    let encoded_assets_folder = assets_folder_name.replace(' ', "%20");
    let parent_dir = dest_path.parent().unwrap_or_else(|| Path::new("."));
    let assets_dest_dir = parent_dir.join(&assets_folder_name);
    let mut created_assets_dir = false;
    let mut copied_files: HashMap<String, bool> = HashMap::new();

    let final_md = re
        .replace_all(&md, |caps: &regex::Captures| {
            let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
            let filename = caps
                .get(1)
                .map(|m| m.as_str().trim_matches('/'))
                .unwrap_or("");
            if filename.is_empty() {
                return full.to_string();
            }
            // 只取净化后的单文件名拼拷贝目标：vault-asset://media/../../evil.png
            // 这类引用源文件解析会被规范化，但原始捕获串含 ../，直接 join
            // 会逃逸 .assets 目录覆盖上层文件。链接改写也用净化后的名字。
            let Some(safe_name) = Path::new(filename)
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|n| {
                    !n.is_empty()
                        && *n != "."
                        && *n != ".."
                        && !n.contains('/')
                        && !n.contains('\\')
                        && !n.contains(':')
                })
                .map(|n| n.to_string())
            else {
                return full.to_string();
            };
            let ok = *copied_files.entry(safe_name.clone()).or_insert_with(|| {
                let uri = format!("vault-asset://media/{filename}");
                let Some(src_path) = resolve_vault_asset_file_path(data_dir, &uri) else {
                    return false;
                };
                if !created_assets_dir {
                    if fs::create_dir_all(&assets_dest_dir).is_err() {
                        return false;
                    }
                    created_assets_dir = true;
                }
                // .assets 本身或目标文件是预置符号链接时，fs::copy 会跟随
                // 链接写到目录外；前者拒绝拷贝，后者先移除链接本身。
                if fs::symlink_metadata(&assets_dest_dir)
                    .map(|m| m.file_type().is_symlink())
                    .unwrap_or(false)
                {
                    return false;
                }
                let dest = assets_dest_dir.join(&safe_name);
                if !dest.starts_with(&assets_dest_dir) {
                    return false;
                }
                if fs::symlink_metadata(&dest)
                    .map(|m| m.file_type().is_symlink())
                    .unwrap_or(false)
                    && fs::remove_file(&dest).is_err()
                {
                    return false;
                }
                fs::copy(&src_path, &dest).is_ok()
            });
            if ok {
                format!("./{encoded_assets_folder}/{safe_name}")
            } else {
                full.to_string()
            }
        })
        .to_string();

    fs::write(dest_path, final_md).map_err(|e| format!("写入文件失败：{e}"))
}

pub fn build_project_html(project: &ProjectRecord) -> String {
    build_project_html_inner(project, None)
}

fn build_project_html_inner(project: &ProjectRecord, data_dir: Option<&Path>) -> String {
    let tags_html = if project.tags.is_empty() {
        r#"<span class="muted">无标签</span>"#.to_string()
    } else {
        project
            .tags
            .iter()
            .map(|t| format!(r#"<span class="tag">{}</span>"#, escape_html(t)))
            .collect::<Vec<_>>()
            .join("")
    };

    let links_html = if project.extra_links.is_empty() {
        String::new()
    } else {
        let items: String = project
            .extra_links
            .iter()
            .map(|l| {
                let lbl = if l.label.is_empty() {
                    "链接"
                } else {
                    &l.label
                };
                format!(
                    "<li><strong>{}</strong>：<code>{}</code></li>",
                    escape_html(lbl),
                    escape_html(&l.url)
                )
            })
            .collect();
        format!("<h2>关联链接 / 路径</h2><ul>{items}</ul>")
    };

    let desc_html = if project.description.is_empty() {
        String::new()
    } else {
        format!("<h2>项目描述</h2><p>{}</p>", escape_html(&project.description))
    };

    let raw_notes_html = if !project.notes_md.trim().is_empty() {
        markdown_to_html(&project.notes_md)
    } else {
        project.notes_html.clone()
    };

    let notes_section = if raw_notes_html.trim().is_empty() {
        r#"<p class="muted">（暂无补充说明）</p>"#.to_string()
    } else if let Some(dir) = data_dir {
        inline_vault_images_as_data_uri(&raw_notes_html, dir)
    } else {
        raw_notes_html
    };

    let type_label = if project.project_type == "personal" {
        "自研"
    } else {
        "工作"
    };
    let loc_val = if project.location.is_empty() {
        "未填写"
    } else {
        &project.location
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="zh-CN">
<head>
  <meta charset="UTF-8" />
  <title>{title} - 项目档案</title>
  <style>
    body {{ font-family: "Microsoft YaHei UI", "PingFang SC", system-ui, sans-serif; max-width: 900px; margin: 40px auto; padding: 0 24px; color: #1e293b; line-height: 1.7; background: #f8fafc; }}
    .card {{ background: #fff; border: 1px solid #e2e8f0; border-radius: 12px; padding: 32px; box-shadow: 0 4px 20px rgba(15,23,42,0.05); }}
    h1 {{ margin-top: 0; font-size: 26px; color: #0f172a; }}
    .meta {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 10px 18px; background: #f1f5f9; padding: 16px; border-radius: 8px; margin: 16px 0 24px; font-size: 14px; }}
    .tag {{ display: inline-block; background: #e0e7ff; color: #3730a3; padding: 2px 8px; border-radius: 999px; font-size: 12px; margin-right: 6px; }}
    .muted {{ color: #64748b; }}
    .notes {{ border-top: 1px solid #e2e8f0; padding-top: 20px; margin-top: 20px; }}
    pre {{ background: #0f172a; color: #e2e8f0; padding: 14px; border-radius: 8px; overflow-x: auto; }}
    code {{ background: #f1f5f9; padding: 2px 5px; border-radius: 4px; font-size: 0.9em; }}
    pre code {{ background: transparent; padding: 0; }}
    table {{ border-collapse: collapse; width: 100%; margin: 12px 0; }}
    th, td {{ border: 1px solid #cbd5e1; padding: 8px 12px; text-align: left; }}
    th {{ background: #f8fafc; }}
    blockquote {{ border-left: 4px solid #6366f1; margin: 12px 0; padding: 6px 14px; color: #475569; background: #f8fafc; }}
    img {{ max-width: 100%; border-radius: 8px; }}
  </style>
</head>
<body>
  <div class="card">
    <h1>{title}</h1>
    <div class="meta">
      <div><strong>类型：</strong>{type_label}</div>
      <div><strong>状态：</strong>{status}</div>
      <div><strong>主位置：</strong><code>{loc}</code></div>
      <div><strong>标签：</strong>{tags_html}</div>
      <div><strong>创建时间：</strong>{created}</div>
      <div><strong>最后更新：</strong>{updated}</div>
    </div>
    {desc_html}
    {links_html}
    <div class="notes">
      <h2>其他说明</h2>
      {notes_section}
    </div>
  </div>
</body>
</html>"#,
        title = escape_html(&project.name),
        status = escape_html(status_label(&project.status)),
        loc = escape_html(loc_val),
        created = escape_html(&project.created_at),
        updated = escape_html(&project.updated_at),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ProjectCreateInput;
    use uuid::Uuid;

    #[test]
    fn test_backup_export_and_import_zip() {
        let base = std::env::temp_dir().join(format!("vault_bak_test_{}", Uuid::new_v4()));
        let dir1 = base.join("d1");
        let dir2 = base.join("d2");
        fs::create_dir_all(dir1.join("attachments")).unwrap();
        fs::create_dir_all(dir2.join("attachments")).unwrap();

        let db1 = VaultDatabase::open(&dir1).unwrap();
        db1.create_project(ProjectCreateInput {
            name: Some("备份测试条目".to_string()),
            ..Default::default()
        })
        .unwrap();
        fs::write(dir1.join("attachments").join("pic.png"), b"PNGDATA").unwrap();

        let zip_path = base.join("backup.zip");
        export_backup_zip_to_path(&dir1, &zip_path, &db1).unwrap();
        assert!(zip_path.exists());

        let db2 = VaultDatabase::open(&dir2).unwrap();
        let imported_cnt = import_backup_zip_from_path(&zip_path, &dir2, &db2).unwrap();
        assert_eq!(imported_cnt, 3);
        assert!(dir2.join("attachments").join("pic.png").exists());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_export_html_and_markdown_assets() {
        let base = std::env::temp_dir().join(format!("vault_export_test_{}", Uuid::new_v4()));
        let data_dir = base.join("data");
        let out_dir = base.join("out");
        fs::create_dir_all(data_dir.join("attachments")).unwrap();
        fs::create_dir_all(&out_dir).unwrap();

        fs::write(data_dir.join("attachments").join("pic.png"), b"PNGDATA").unwrap();

        let rec = ProjectRecord {
            id: "1".to_string(),
            name: "导出图片测试".to_string(),
            project_type: "work".to_string(),
            status: "active".to_string(),
            description: String::new(),
            location: String::new(),
            extra_links: Vec::new(),
            tags: Vec::new(),
            notes_md: "![截图](vault-asset://media/pic.png)\n\n| 列1 | 列2 |\n| --- | --- |\n| 值1 | 值2 |".to_string(),
            notes_html: r#"<p><img src="vault-asset://media/pic.png" alt="截图"></p>"#.to_string(),
            notes_text: String::new(),
            is_pinned: false,
            is_deleted: false,
            deleted_at: None,
            created_at: "2026-12-03T00:00:00Z".to_string(),
            updated_at: "2026-12-03T00:00:00Z".to_string(),
        };

        let html = build_project_html_with_assets(&rec, &data_dir);
        assert!(html.contains("data:image/png;base64,"));
        assert!(html.contains("<table>"));
        assert!(!html.contains("vault-asset://media/pic.png"));

        let md_path = out_dir.join("测试文档.md");
        export_project_markdown_to_path(&rec, &data_dir, &md_path).unwrap();
        let md_text = fs::read_to_string(&md_path).unwrap();
        assert!(md_text.contains("./测试文档.assets/pic.png"));
        assert!(out_dir.join("测试文档.assets").join("pic.png").exists());

        let no_img_rec = ProjectRecord {
            notes_md: "纯文本".to_string(),
            notes_html: "<p>纯文本</p>".to_string(),
            ..rec
        };
        let md_plain = out_dir.join("纯文本.md");
        export_project_markdown_to_path(&no_img_rec, &data_dir, &md_plain).unwrap();
        assert!(!out_dir.join("纯文本.assets").exists());

        let migrated_table = html_to_markdown("<table><tbody><tr><th><p>环境</p></th><th><p>端口</p></th></tr><tr><td><p>测试</p></td><td><p>8080</p></td></tr></tbody></table>");
        assert!(migrated_table.contains("| 环境 | 端口 |"));
        assert!(migrated_table.contains("| --- | --- |"));
        assert!(migrated_table.contains("| 测试 | 8080 |"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_export_markdown_attachment_traversal_blocked() {
        let base = std::env::temp_dir().join(format!("vault_export_trav_{}", Uuid::new_v4()));
        let data_dir = base.join("data");
        let out_dir = base.join("out");
        fs::create_dir_all(data_dir.join("attachments")).unwrap();
        fs::create_dir_all(&out_dir).unwrap();
        fs::write(data_dir.join("attachments").join("evil.png"), b"EVIL").unwrap();
        // 导出目录上层预置同名文件，穿越成功时会被覆盖
        fs::write(base.join("evil.png"), b"ORIGINAL").unwrap();

        let rec = ProjectRecord {
            id: "1".to_string(),
            name: "穿越测试".to_string(),
            project_type: "work".to_string(),
            status: "active".to_string(),
            description: String::new(),
            location: String::new(),
            extra_links: Vec::new(),
            tags: Vec::new(),
            notes_md: "![x](vault-asset://media/../../evil.png)".to_string(),
            notes_html: String::new(),
            notes_text: String::new(),
            is_pinned: false,
            is_deleted: false,
            deleted_at: None,
            created_at: "2026-12-03T00:00:00Z".to_string(),
            updated_at: "2026-12-03T00:00:00Z".to_string(),
        };

        let md_path = out_dir.join("doc.md");
        export_project_markdown_to_path(&rec, &data_dir, &md_path).unwrap();
        assert_eq!(fs::read(base.join("evil.png")).unwrap(), b"ORIGINAL");
        assert!(out_dir.join("doc.assets").join("evil.png").exists());
        let md_text = fs::read_to_string(&md_path).unwrap();
        assert!(md_text.contains("./doc.assets/evil.png"));
        assert!(!md_text.contains("../"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_import_rejects_invalid_db_and_duplicate_attachments() {
        let base = std::env::temp_dir().join(format!("vault_import_guard_{}", Uuid::new_v4()));
        let dir = base.join("data");
        fs::create_dir_all(dir.join("attachments")).unwrap();
        let db = VaultDatabase::open(&dir).unwrap();
        fn count_projects(db: &VaultDatabase) -> usize {
            db.list_projects(crate::models::ProjectFilter {
                scope: "all".to_string(),
                status: None,
                tag: None,
                keyword: None,
                sort_by: None,
            })
            .unwrap()
            .len()
        }
        let before = count_projects(&db);
        assert!(before > 0);
        fs::write(dir.join("attachments").join("keep.png"), b"KEEP").unwrap();

        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        // 结构不兼容的数据库（projects 缺必需列）应在替换前被拒绝，旧库完好
        let bad_db_path = base.join("bad.db");
        {
            let conn = rusqlite::Connection::open(&bad_db_path).unwrap();
            conn.execute_batch("CREATE TABLE projects (id TEXT PRIMARY KEY);")
                .unwrap();
        }
        let bad_zip = base.join("bad.zip");
        {
            let mut zip = ZipWriter::new(File::create(&bad_zip).unwrap());
            zip.start_file("archive.db", options).unwrap();
            zip.write_all(&fs::read(&bad_db_path).unwrap()).unwrap();
            zip.finish().unwrap();
        }
        assert!(import_backup_zip_from_path(&bad_zip, &dir, &db).is_err());
        assert_eq!(count_projects(&db), before);
        assert_eq!(
            fs::read(dir.join("attachments").join("keep.png")).unwrap(),
            b"KEEP"
        );

        // 拍平后重名的附件应被拒绝，旧库与旧附件完好
        let good_zip = base.join("good.zip");
        export_backup_zip_to_path(&dir, &good_zip, &db).unwrap();
        let dup_zip = base.join("dup.zip");
        {
            let mut zip = ZipWriter::new(File::create(&dup_zip).unwrap());
            zip.start_file("archive.db", options).unwrap();
            zip.write_all(&fs::read(dir.join("archive.db")).unwrap())
                .unwrap();
            zip.start_file("attachments/a/pic.png", options).unwrap();
            zip.write_all(b"ONE").unwrap();
            zip.start_file("attachments/b/pic.png", options).unwrap();
            zip.write_all(b"TWO").unwrap();
            zip.finish().unwrap();
        }
        assert!(import_backup_zip_from_path(&dup_zip, &dir, &db).is_err());
        assert!(!dir.join("attachments").join("pic.png").exists());
        assert_eq!(count_projects(&db), before);

        let _ = fs::remove_dir_all(&base);
    }
}
