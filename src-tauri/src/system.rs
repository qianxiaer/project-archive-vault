use crate::models::{ActionResult, PathCheckResult};
use std::path::Path;
use tauri_plugin_opener::OpenerExt;

pub fn is_web_url(target: &str) -> bool {
    let lower = target.trim().to_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}

pub fn check_location_path(raw_target: &str) -> PathCheckResult {
    let target = raw_target.trim();
    if target.is_empty() {
        return PathCheckResult {
            kind: "empty".to_string(),
            exists: false,
            is_directory: None,
        };
    }
    if is_web_url(target) {
        return PathCheckResult {
            kind: "url".to_string(),
            exists: true,
            is_directory: None,
        };
    }
    let path = Path::new(target);
    if !path.exists() {
        return PathCheckResult {
            kind: "local".to_string(),
            exists: false,
            is_directory: None,
        };
    }
    PathCheckResult {
        kind: "local".to_string(),
        exists: true,
        is_directory: Some(path.is_dir()),
    }
}

pub fn open_target_location(app: &tauri::AppHandle, raw_target: &str) -> ActionResult<()> {
    let target = raw_target.trim();
    if target.is_empty() {
        return ActionResult::err("路径或链接为空");
    }
    if is_web_url(target) {
        return match app.opener().open_url(target, None::<&str>) {
            Ok(_) => ActionResult::empty_ok(),
            Err(e) => ActionResult::err(format!("打开链接失败：{e}")),
        };
    }
    let path = Path::new(target);
    if !path.exists() {
        return ActionResult::err(format!("本地路径不存在：{target}"));
    }
    match app.opener().open_path(target, None::<&str>) {
        Ok(_) => ActionResult::empty_ok(),
        Err(e) => ActionResult::err(format!("打开失败：{e}")),
    }
}
