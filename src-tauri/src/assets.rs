use crate::models::SaveImageInput;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::Utc;
use std::fs;
use std::path::{Path, PathBuf};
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
