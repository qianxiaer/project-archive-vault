use crate::models::{OrphanAssetsCleanupResult, OrphanAssetsScanResult, SaveImageInput};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::Utc;
use regex::Regex;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use url::Url;
use uuid::Uuid;

const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;

fn ext_from_mime(mime_raw: &str) -> Option<&'static str> {
    let mime = mime_raw.split(';').next().unwrap_or("").trim().to_lowercase();
    match mime.as_str() {
        "image/png" => Some(".png"),
        "image/jpeg" | "image/jpg" => Some(".jpg"),
        "image/gif" => Some(".gif"),
        "image/webp" => Some(".webp"),
        "image/svg+xml" => Some(".svg"),
        _ => None,
    }
}

pub fn mime_from_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

pub fn save_image_asset(data_dir: &Path, input: SaveImageInput) -> Result<String, String> {
    let ext = ext_from_mime(&input.mime_type)
        .ok_or_else(|| format!("不支持的图片格式: {}", input.mime_type))?;

    let mut payload = input.data_base64.trim();
    if let Some(idx) = payload.find(";base64,") {
        if payload.to_lowercase().starts_with("data:") {
            payload = &payload[idx + 8..];
        }
    }

    let bytes = STANDARD
        .decode(payload)
        .map_err(|e| format!("图片 Base64 解码失败: {e}"))?;
    if bytes.is_empty() {
        return Err("图片内容为空".to_string());
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("图片大小超过 20MB 限制".to_string());
    }

    let attachments_dir = data_dir.join("attachments");
    fs::create_dir_all(&attachments_dir).map_err(|e| format!("创建附件目录失败: {e}"))?;

    let stamp = Utc::now().format("%Y%m%d%H%M%S").to_string();
    let rand_hex: String = Uuid::new_v4().simple().to_string().chars().take(8).collect();
    let file_name = format!("img_{stamp}_{rand_hex}{ext}");
    let target_path = attachments_dir.join(&file_name);
    fs::write(&target_path, bytes).map_err(|e| format!("写入图片文件失败: {e}"))?;

    Ok(format!("vault-asset://media/{file_name}"))
}

pub fn resolve_vault_asset_file_path(data_dir: &Path, raw_url: &str) -> Option<PathBuf> {
    let parsed = Url::parse(raw_url).ok()?;
    let is_vault_scheme =
        parsed.scheme() == "vault-asset" && parsed.host_str() == Some("media");
    let is_tauri_mapped = parsed.host_str() == Some("vault-asset.localhost")
        && parsed.path().starts_with("/media/");

    if !is_vault_scheme && !is_tauri_mapped {
        return None;
    }

    let raw_path = parsed.path();
    let file_part = if is_tauri_mapped {
        raw_path.strip_prefix("/media/").unwrap_or("")
    } else {
        raw_path.trim_start_matches('/')
    };

    if file_part.is_empty() || file_part.contains('/') || file_part.contains('\\') || file_part == "." || file_part == ".." {
        return None;
    }

    let attachments_dir = fs::canonicalize(data_dir.join("attachments")).ok()?;
    let candidate = fs::canonicalize(attachments_dir.join(file_part)).ok()?;
    if !candidate.starts_with(&attachments_dir) || !candidate.is_file() {
        return None;
    }
    Some(candidate)
}

fn re_vault_media_ref() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?i)(?:vault-asset://media|https?://vault-asset\.localhost/media)/([^\s"'<>?#\)]+)"#,
        )
        .unwrap()
    })
}

pub fn extract_referenced_filenames(all_notes_html: &[String]) -> HashSet<String> {
    let mut set = HashSet::new();
    let re = re_vault_media_ref();
    for html in all_notes_html {
        for caps in re.captures_iter(html) {
            if let Some(m) = caps.get(1) {
                let name = m.as_str().trim_matches('/').to_string();
                if !name.is_empty() && !name.contains('/') && !name.contains('\\') {
                    set.insert(name);
                }
            }
        }
    }
    set
}

pub fn scan_orphan_attachments(
    data_dir: &Path,
    all_notes_html: &[String],
) -> Result<OrphanAssetsScanResult, String> {
    let attachments_dir = data_dir.join("attachments");
    if !attachments_dir.exists() {
        return Ok(OrphanAssetsScanResult {
            total_files: 0,
            orphan_count: 0,
            orphan_bytes: 0,
            files: Vec::new(),
        });
    }

    let referenced = extract_referenced_filenames(all_notes_html);
    let mut total_files = 0usize;
    let mut orphan_bytes = 0u64;
    let mut files = Vec::new();

    let entries = fs::read_dir(&attachments_dir).map_err(|e| format!("读取附件目录失败: {e}"))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        total_files += 1;
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if !referenced.contains(name) {
                let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                orphan_bytes += size;
                files.push(name.to_string());
            }
        }
    }
    files.sort();

    Ok(OrphanAssetsScanResult {
        total_files,
        orphan_count: files.len(),
        orphan_bytes,
        files,
    })
}

pub fn cleanup_orphan_attachments(
    data_dir: &Path,
    all_notes_html: &[String],
) -> Result<OrphanAssetsCleanupResult, String> {
    let attachments_dir = data_dir.join("attachments");
    if !attachments_dir.exists() {
        return Ok(OrphanAssetsCleanupResult {
            deleted_count: 0,
            freed_bytes: 0,
        });
    }

    let scan = scan_orphan_attachments(data_dir, all_notes_html)?;
    let canon_dir =
        fs::canonicalize(&attachments_dir).map_err(|e| format!("解析附件目录失败: {e}"))?;
    let mut deleted_count = 0usize;
    let mut freed_bytes = 0u64;

    for name in scan.files {
        if let Ok(canon_file) = fs::canonicalize(canon_dir.join(&name)) {
            if canon_file.starts_with(&canon_dir) && canon_file.is_file() {
                let size = fs::metadata(&canon_file).map(|m| m.len()).unwrap_or(0);
                if fs::remove_file(&canon_file).is_ok() {
                    deleted_count += 1;
                    freed_bytes += size;
                }
            }
        }
    }

    Ok(OrphanAssetsCleanupResult {
        deleted_count,
        freed_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_orphan_attachment_scan_and_cleanup() {
        let base = std::env::temp_dir().join(format!("vault_assets_test_{}", Uuid::new_v4()));
        let att_dir = base.join("attachments");
        fs::create_dir_all(&att_dir).unwrap();

        fs::write(att_dir.join("used_active.png"), vec![1u8; 120]).unwrap();
        fs::write(att_dir.join("used_trash.jpg"), vec![2u8; 80]).unwrap();
        fs::write(att_dir.join("used_md.webp"), vec![4u8; 64]).unwrap();
        fs::write(att_dir.join("orphan_1.png"), vec![3u8; 256]).unwrap();

        let notes = vec![
            r#"<p><img src="vault-asset://media/used_active.png"></p>"#.to_string(),
            r#"<p><img src="http://vault-asset.localhost/media/used_trash.jpg"></p>"#.to_string(),
            "![架构图](vault-asset://media/used_md.webp)".to_string(),
        ];

        let scan = scan_orphan_attachments(&base, &notes).unwrap();
        assert_eq!(scan.total_files, 4);
        assert_eq!(scan.orphan_count, 1);
        assert_eq!(scan.orphan_bytes, 256);
        assert_eq!(scan.files, vec!["orphan_1.png".to_string()]);

        let cleaned = cleanup_orphan_attachments(&base, &notes).unwrap();
        assert_eq!(cleaned.deleted_count, 1);
        assert_eq!(cleaned.freed_bytes, 256);
        assert!(att_dir.join("used_active.png").exists());
        assert!(att_dir.join("used_trash.jpg").exists());
        assert!(att_dir.join("used_md.webp").exists());
        assert!(!att_dir.join("orphan_1.png").exists());

        let _ = fs::remove_dir_all(&base);
    }
}
