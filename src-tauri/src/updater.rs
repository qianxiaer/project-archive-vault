use crate::config::ConfigService;
use crate::models::{ActionResult, HotUpdateManifest, InstallerManifest, UpdateState};
use futures_util::StreamExt;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;
use zip::ZipArchive;

pub const RELEASES_PAGE_URL: &str = "https://github.com/qianxiaer/project-archive-vault/releases";
pub const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/qianxiaer/project-archive-vault/releases/latest";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActiveHotRecord {
    version: String,
    shell_version: String,
    dir: String,
}

#[derive(Debug, Clone)]
struct PendingHotPackage {
    version: String,
    sha256: String,
    download_url: String,
    size: u64,
}

#[derive(Debug, Clone)]
struct PendingInstallerPackage {
    version: String,
    asset_name: String,
    sha256: String,
    download_url: String,
    size: u64,
}

pub fn current_installer_platform_key() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("windows-x64"),
        ("macos", "aarch64") => Some("darwin-arm64"),
        ("macos", "x86_64") => Some("darwin-x64"),
        _ => None,
    }
}

pub fn parse_tag_from_release_url(url_str: &str) -> Option<String> {
    let (_, after) = url_str.split_once("/releases/tag/")?;
    let raw_tag = after.split(['/', '?', '#']).next().unwrap_or("").trim();
    let ver = raw_tag.trim_start_matches(['v', 'V']).trim();
    if ver.is_empty() {
        None
    } else {
        Some(ver.to_string())
    }
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: Option<String>,
    browser_download_url: Option<String>,
    size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: Option<String>,
    body: Option<String>,
    html_url: Option<String>,
    assets: Option<Vec<GitHubAsset>>,
}

fn parse_semver_parts(raw: &str) -> (u64, u64, u64, String) {
    let cleaned = raw.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match cleaned.split_once('-') {
        Some((c, p)) => (c, p.to_string()),
        None => (cleaned, String::new()),
    };
    let mut nums = core.split('.').map(|s| s.parse::<u64>().unwrap_or(0));
    (
        nums.next().unwrap_or(0),
        nums.next().unwrap_or(0),
        nums.next().unwrap_or(0),
        pre,
    )
}

pub fn compare_semver(a: &str, b: &str) -> i8 {
    let (a0, a1, a2, a_pre) = parse_semver_parts(a);
    let (b0, b1, b2, b_pre) = parse_semver_parts(b);
    if a0 != b0 {
        return if a0 > b0 { 1 } else { -1 };
    }
    if a1 != b1 {
        return if a1 > b1 { 1 } else { -1 };
    }
    if a2 != b2 {
        return if a2 > b2 { 1 } else { -1 };
    }
    match (a_pre.is_empty(), b_pre.is_empty()) {
        (true, false) => 1,
        (false, true) => -1,
        _ if a_pre != b_pre => {
            if a_pre > b_pre {
                1
            } else {
                -1
            }
        }
        _ => 0,
    }
}

pub fn select_update_track(
    shell_version: &str,
    effective_version: &str,
    latest_version: &str,
    hot_manifest: Option<&HotUpdateManifest>,
) -> &'static str {
    if let Some(m) = hot_manifest {
        let hot_ver = m.version.trim().trim_start_matches(['v', 'V']);
        let min_shell = m.min_shell_version.trim().trim_start_matches(['v', 'V']);
        if !hot_ver.is_empty()
            && !min_shell.is_empty()
            && !m.asset_name.is_empty()
            && compare_semver(hot_ver, effective_version) > 0
            && compare_semver(shell_version, min_shell) >= 0
        {
            return "hot";
        }
    }
    let latest_clean = latest_version.trim().trim_start_matches(['v', 'V']);
    if !latest_clean.is_empty() && compare_semver(latest_clean, effective_version) > 0 {
        return "full";
    }
    "none"
}

pub fn normalize_release_notes(raw: &str) -> String {
    if raw.trim().is_empty() {
        return String::new();
    }
    static RE_BR: OnceLock<Regex> = OnceLock::new();
    static RE_BLOCK: OnceLock<Regex> = OnceLock::new();
    static RE_LI: OnceLock<Regex> = OnceLock::new();
    static RE_TAG: OnceLock<Regex> = OnceLock::new();
    static RE_NL: OnceLock<Regex> = OnceLock::new();

    let s = RE_BR
        .get_or_init(|| Regex::new(r"(?i)<br\s*/?>").unwrap())
        .replace_all(raw, "\n");
    let s = RE_BLOCK
        .get_or_init(|| Regex::new(r"(?i)</(?:p|li|h[1-6]|div)>").unwrap())
        .replace_all(&s, "\n");
    let s = RE_LI
        .get_or_init(|| Regex::new(r"(?i)<li\b[^>]*>").unwrap())
        .replace_all(&s, "- ");
    let s = RE_TAG
        .get_or_init(|| Regex::new(r"<[^>]+>").unwrap())
        .replace_all(&s, "");
    let s = s
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    RE_NL
        .get_or_init(|| Regex::new(r"\n{3,}").unwrap())
        .replace_all(&s, "\n\n")
        .trim()
        .to_string()
}

pub fn extract_hot_zip_safely(
    zip_bytes: &[u8],
    target_dir: &Path,
    expected_sha256: &str,
) -> Result<PathBuf, String> {
    let mut hasher = Sha256::new();
    hasher.update(zip_bytes);
    let actual_hex = hex::encode(hasher.finalize());
    let expected_hex = expected_sha256.trim().to_lowercase();
    if expected_hex.is_empty() || actual_hex != expected_hex {
        return Err(format!(
            "热更新包 SHA-256 校验失败（期望 {expected_hex}，实际 {actual_hex}）"
        ));
    }

    let staging_dir = PathBuf::from(format!(
        "{}.staging-{}",
        target_dir.to_string_lossy(),
        chrono::Utc::now().timestamp_millis()
    ));
    let _ = fs::remove_dir_all(&staging_dir);
    fs::create_dir_all(&staging_dir).map_err(|e| format!("创建临时解压目录失败: {e}"))?;
    let canon_staging = fs::canonicalize(&staging_dir)
        .map_err(|e| format!("解析临时目录失败: {e}"))?;

    let cleanup = |dir: &Path| {
        let _ = fs::remove_dir_all(dir);
    };

    let reader = Cursor::new(zip_bytes);
    let mut archive = ZipArchive::new(reader).map_err(|e| {
        cleanup(&staging_dir);
        format!("解析热更压缩包失败: {e}")
    })?;

    if archive.is_empty() {
        cleanup(&staging_dir);
        return Err("热更新压缩包为空".to_string());
    }

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| {
            cleanup(&staging_dir);
            format!("读取压缩包条目失败: {e}")
        })?;
        let normalized = entry.name().replace('\\', "/");
        if normalized.is_empty()
            || normalized.starts_with('/')
            || normalized.contains(':')
            || normalized.split('/').any(|seg| seg == "..")
        {
            cleanup(&staging_dir);
            return Err(format!("检测到不安全的压缩包路径：{}", entry.name()));
        }

        let rel = normalized.trim_end_matches('/');
        if rel.is_empty() {
            continue;
        }
        let dest = canon_staging.join(rel);
        if !dest.starts_with(&canon_staging) {
            cleanup(&staging_dir);
            return Err(format!("压缩包路径越界：{}", entry.name()));
        }

        if entry.is_dir() || normalized.ends_with('/') {
            fs::create_dir_all(&dest).map_err(|e| {
                cleanup(&staging_dir);
                format!("创建目录失败: {e}")
            })?;
        } else {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    cleanup(&staging_dir);
                    format!("创建父目录失败: {e}")
                })?;
            }
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).map_err(|e| {
                cleanup(&staging_dir);
                format!("读取压缩内容失败: {e}")
            })?;
            fs::write(&dest, buf).map_err(|e| {
                cleanup(&staging_dir);
                format!("写入热更文件失败: {e}")
            })?;
        }
    }

    let staging_index = staging_dir.join("index.html");
    if !staging_index.exists() {
        cleanup(&staging_dir);
        return Err("热更新压缩包缺少 index.html 入口文件".to_string());
    }

    let _ = fs::remove_dir_all(target_dir);
    if let Some(parent) = target_dir.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::rename(&staging_dir, target_dir).map_err(|e| {
        cleanup(&staging_dir);
        format!("切换热更目录失败: {e}")
    })?;

    Ok(target_dir.join("index.html"))
}

struct CheckingGuard<'a>(&'a AtomicBool);

impl Drop for CheckingGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

pub struct AppUpdaterService {
    state: Mutex<UpdateState>,
    config_service: Arc<ConfigService>,
    hot_root_dir: PathBuf,
    active_file_path: PathBuf,
    client: reqwest::Client,
    pending_hot: Mutex<Option<PendingHotPackage>>,
    pending_installer: Mutex<Option<PendingInstallerPackage>>,
    downloaded_installer_path: Mutex<Option<PathBuf>>,
    boot_confirmed: AtomicBool,
    boot_generation: AtomicU64,
    is_checking: AtomicBool,
    last_checked_at: Mutex<Option<Instant>>,
}

impl AppUpdaterService {
    pub fn new(
        app_data_dir: PathBuf,
        shell_version: String,
        config_service: Arc<ConfigService>,
    ) -> Self {
        let hot_root_dir = app_data_dir.join("hot-updates");
        let active_file_path = hot_root_dir.join("active.json");
        let platform = if cfg!(target_os = "macos") {
            "darwin"
        } else if cfg!(target_os = "windows") {
            "win32"
        } else {
            "linux"
        };

        let active_hot = Self::read_active_hot(&active_file_path, &shell_version);
        let current_version = active_hot
            .as_ref()
            .map(|(v, _)| v.clone())
            .unwrap_or_else(|| shell_version.clone());

        let state = UpdateState {
            status: "idle".to_string(),
            current_version,
            shell_version,
            latest_version: String::new(),
            update_mode: "full".to_string(),
            hot_asset_size: 0,
            ignored_version: config_service.get_ignored_update_version(),
            is_hot_updated: active_hot.is_some(),
            release_notes: String::new(),
            release_url: RELEASES_PAGE_URL.to_string(),
            progress: 0,
            transferred: 0,
            total: 0,
            bytes_per_second: 0,
            can_auto_install: false,
            is_portable: false,
            platform: platform.to_string(),
            message: String::new(),
        };

        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            state: Mutex::new(state),
            config_service,
            hot_root_dir,
            active_file_path,
            client,
            pending_hot: Mutex::new(None),
            pending_installer: Mutex::new(None),
            downloaded_installer_path: Mutex::new(None),
            boot_confirmed: AtomicBool::new(true),
            boot_generation: AtomicU64::new(0),
            is_checking: AtomicBool::new(false),
            last_checked_at: Mutex::new(None),
        }
    }

    pub fn should_run_auto_check(&self, min_interval: Duration) -> bool {
        if self.is_checking.load(Ordering::SeqCst) {
            return false;
        }
        let status = self.state.lock().unwrap().status.clone();
        if matches!(
            status.as_str(),
            "checking" | "downloading" | "applying" | "downloaded"
        ) {
            return false;
        }
        let guard = self.last_checked_at.lock().unwrap();
        if let Some(last) = *guard {
            if last.elapsed() < min_interval {
                return false;
            }
        }
        true
    }

    fn read_active_hot(active_file: &Path, shell_version: &str) -> Option<(String, PathBuf)> {
        if !active_file.exists() {
            return None;
        }
        let raw = fs::read_to_string(active_file).ok()?;
        let rec: ActiveHotRecord = serde_json::from_str(&raw).ok()?;
        if rec.shell_version != shell_version
            || compare_semver(&rec.version, shell_version) <= 0
        {
            let _ = fs::remove_file(active_file);
            return None;
        }
        let idx = PathBuf::from(&rec.dir).join("index.html");
        if !idx.exists() {
            let _ = fs::remove_file(active_file);
            return None;
        }
        Some((rec.version, idx))
    }

    pub fn get_active_renderer_dir(&self) -> Option<PathBuf> {
        let shell_ver = self.state.lock().unwrap().shell_version.clone();
        Self::read_active_hot(&self.active_file_path, &shell_ver)
            .and_then(|(_, idx)| idx.parent().map(Path::to_path_buf))
    }

    pub fn rollback_active_hot_update(&self, app: &AppHandle, reason: &str) {
        let _ = fs::remove_file(&self.active_file_path);
        let shell_ver = self.state.lock().unwrap().shell_version.clone();
        self.patch_state(Some(app), |s| {
            s.current_version = shell_ver.clone();
            s.is_hot_updated = false;
            s.status = "error".to_string();
            s.message = format!("热更新加载失败，已自动回退内置版本（{reason}）");
        });
    }

    pub fn arm_boot_guard(&self, app: AppHandle) {
        self.boot_confirmed.store(false, Ordering::SeqCst);
        let gen = self.boot_generation.fetch_add(1, Ordering::SeqCst) + 1;
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(6)).await;
            let state = app.state::<crate::AppState>();
            state.updater.check_boot_timeout_and_rollback(&app, gen);
        });
    }

    pub fn confirm_boot(&self) {
        self.boot_confirmed.store(true, Ordering::SeqCst);
    }

    pub fn check_boot_timeout_and_rollback(&self, app: &AppHandle, expected_gen: u64) {
        if self.boot_generation.load(Ordering::SeqCst) != expected_gen {
            return;
        }
        if self.boot_confirmed.load(Ordering::SeqCst) {
            return;
        }
        self.rollback_active_hot_update(app, "热更新页面启动超时");
        if let Some(win) = app.get_webview_window("main") {
            let builtin_url = if cfg!(target_os = "windows") {
                "http://tauri.localhost/index.html"
            } else {
                "tauri://localhost/index.html"
            };
            if let Ok(parsed) = builtin_url.parse() {
                let _ = win.navigate(parsed);
            }
        }
    }

    fn write_active_hot_record(&self, version: &str, dir: &Path) -> Result<(), String> {
        fs::create_dir_all(&self.hot_root_dir).map_err(|e| format!("创建热更目录失败: {e}"))?;
        let shell_version = self.state.lock().unwrap().shell_version.clone();
        let rec = ActiveHotRecord {
            version: version.to_string(),
            shell_version,
            dir: dir.to_string_lossy().to_string(),
        };
        let tmp = PathBuf::from(format!("{}.tmp", self.active_file_path.to_string_lossy()));
        let text = serde_json::to_string_pretty(&rec).unwrap();
        fs::write(&tmp, text).map_err(|e| format!("写入热更状态失败: {e}"))?;
        fs::rename(&tmp, &self.active_file_path)
            .map_err(|e| format!("保存热更状态失败: {e}"))?;

        if let Some(keep_name) = dir.file_name().and_then(|n| n.to_str()) {
            if let Ok(entries) = fs::read_dir(&self.hot_root_dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() && p.file_name().and_then(|n| n.to_str()) != Some(keep_name) {
                        let _ = fs::remove_dir_all(p);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn get_state(&self) -> UpdateState {
        self.state.lock().unwrap().clone()
    }

    fn patch_state<F>(&self, app: Option<&AppHandle>, mutator: F) -> UpdateState
    where
        F: FnOnce(&mut UpdateState),
    {
        let next = {
            let mut guard = self.state.lock().unwrap();
            mutator(&mut guard);
            guard.clone()
        };
        if let Some(handle) = app {
            let _ = handle.emit("updater:state", &next);
        }
        next
    }

    pub async fn check_for_updates(
        &self,
        app: &AppHandle,
        silent: bool,
    ) -> ActionResult<UpdateState> {
        let cur_status = self.state.lock().unwrap().status.clone();
        if matches!(
            cur_status.as_str(),
            "downloading" | "applying" | "downloaded"
        ) {
            return ActionResult::success(self.get_state());
        }
        if self.is_checking.swap(true, Ordering::SeqCst) {
            return ActionResult::success(self.get_state());
        }
        let _checking_guard = CheckingGuard(&self.is_checking);

        let current_ver = self.state.lock().unwrap().current_version.clone();
        let shell_ver = self.state.lock().unwrap().shell_version.clone();
        let ua = format!("ProjectArchiveVault/{current_ver}");

        if !silent {
            self.patch_state(Some(app), |s| {
                s.status = "checking".to_string();
                s.message = "正在检查新版本...".to_string();
            });
        }

        let mut used_redirect_fallback = false;
        let mut latest_ver = String::new();
        let mut release_url = RELEASES_PAGE_URL.to_string();
        let mut release_notes = String::new();
        let mut api_assets: Vec<GitHubAsset> = Vec::new();

        match self
            .client
            .get(LATEST_RELEASE_API)
            .timeout(Duration::from_secs(10))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", &ua)
            .send()
            .await
        {
            Ok(res) => {
                let status_code = res.status().as_u16();
                if status_code == 404 {
                    *self.last_checked_at.lock().unwrap() = Some(Instant::now());
                    let next = self.patch_state(Some(app), |s| {
                        s.status = "not-available".to_string();
                        s.latest_version = current_ver.clone();
                        s.release_notes.clear();
                        s.message = "当前已是最新版本".to_string();
                    });
                    return ActionResult::success(next);
                } else if status_code == 403 || status_code == 429 {
                    used_redirect_fallback = true;
                } else if !res.status().is_success() {
                    return self.fail_check(app, silent, format!("检查更新失败：HTTP {status_code}"));
                } else {
                    let payload: GitHubRelease = match res.json().await {
                        Ok(p) => p,
                        Err(e) => {
                            return self.fail_check(app, silent, format!("解析版本信息失败：{e}"));
                        }
                    };
                    latest_ver = payload
                        .tag_name
                        .unwrap_or_default()
                        .trim()
                        .trim_start_matches(['v', 'V'])
                        .to_string();
                    release_url = payload
                        .html_url
                        .unwrap_or_else(|| RELEASES_PAGE_URL.to_string());
                    release_notes = normalize_release_notes(payload.body.as_deref().unwrap_or(""));
                    api_assets = payload.assets.unwrap_or_default();
                }
            }
            Err(e) => {
                return self.fail_check(app, silent, format!("检查更新失败：{e}"));
            }
        }

        if used_redirect_fallback {
            let latest_web = format!("{RELEASES_PAGE_URL}/latest");
            match self
                .client
                .get(&latest_web)
                .timeout(Duration::from_secs(10))
                .header("User-Agent", &ua)
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => {
                    let final_url = r.url().as_str().to_string();
                    if let Some(parsed_ver) = parse_tag_from_release_url(&final_url) {
                        latest_ver = parsed_ver;
                        release_url = final_url;
                        release_notes = "（API 限流自动切换直连检测，点击更新即可安装）".to_string();
                    } else {
                        return self.fail_check(app, silent, "未能从发布页解析最新版本号".to_string());
                    }
                }
                Ok(r) => {
                    return self.fail_check(
                        app,
                        silent,
                        format!("检查更新失败：HTTP {}", r.status().as_u16()),
                    );
                }
                Err(e) => {
                    return self.fail_check(app, silent, format!("检查更新失败：{e}"));
                }
            }
        }

        let download_base = format!("{RELEASES_PAGE_URL}/download/v{latest_ver}");
        let mut hot_manifest: Option<HotUpdateManifest> = None;
        let mut hot_zip_url = String::new();
        let mut hot_zip_size = 0u64;

        let hot_manifest_url = api_assets
            .iter()
            .find(|a| a.name.as_deref() == Some("hot-update.json"))
            .and_then(|a| a.browser_download_url.clone())
            .or_else(|| {
                if used_redirect_fallback && !latest_ver.is_empty() {
                    Some(format!("{download_base}/hot-update.json"))
                } else {
                    None
                }
            });

        if let Some(url) = hot_manifest_url {
            if let Ok(m_res) = self
                .client
                .get(&url)
                .timeout(Duration::from_secs(8))
                .header("User-Agent", &ua)
                .send()
                .await
            {
                if m_res.status().is_success() {
                    if let Ok(parsed) = m_res.json::<HotUpdateManifest>().await {
                        if let Some(z_asset) = api_assets.iter().find(|a| {
                            a.name.as_deref() == Some(parsed.asset_name.as_str())
                                && a.browser_download_url.is_some()
                        }) {
                            hot_zip_url = z_asset.browser_download_url.clone().unwrap_or_default();
                            hot_zip_size = parsed.size.max(z_asset.size.unwrap_or(0));
                            hot_manifest = Some(parsed);
                        } else if used_redirect_fallback && !parsed.asset_name.is_empty() {
                            hot_zip_url = format!("{download_base}/{}", parsed.asset_name);
                            hot_zip_size = parsed.size;
                            hot_manifest = Some(parsed);
                        }
                    }
                }
            }
        }

        let track = select_update_track(&shell_ver, &current_ver, &latest_ver, hot_manifest.as_ref());

        if track == "hot" {
            if let Some(m) = hot_manifest {
                let hot_ver = m.version.trim().trim_start_matches(['v', 'V']).to_string();
                *self.pending_hot.lock().unwrap() = Some(PendingHotPackage {
                    version: hot_ver.clone(),
                    sha256: m.sha256,
                    download_url: hot_zip_url,
                    size: hot_zip_size,
                });
                *self.pending_installer.lock().unwrap() = None;
                *self.last_checked_at.lock().unwrap() = Some(Instant::now());
                let next = self.patch_state(Some(app), |s| {
                    s.status = "available".to_string();
                    s.update_mode = "hot".to_string();
                    s.latest_version = hot_ver.clone();
                    s.hot_asset_size = hot_zip_size;
                    s.release_notes = release_notes;
                    s.release_url = format!("{RELEASES_PAGE_URL}/tag/v{hot_ver}");
                    s.progress = 0;
                    s.transferred = 0;
                    s.total = hot_zip_size;
                    s.bytes_per_second = 0;
                    s.can_auto_install = false;
                    s.message = format!("发现热更新版本 v{hot_ver}");
                });
                return ActionResult::success(next);
            }
        }

        *self.pending_hot.lock().unwrap() = None;
        *self.pending_installer.lock().unwrap() = None;

        if track == "full" {
            let mut matched_installer: Option<PendingInstallerPackage> = None;
            if let Some(platform_key) = current_installer_platform_key() {
                let installer_manifest_url = api_assets
                    .iter()
                    .find(|a| a.name.as_deref() == Some("installer-manifest.json"))
                    .and_then(|a| a.browser_download_url.clone())
                    .or_else(|| {
                        if used_redirect_fallback && !latest_ver.is_empty() {
                            Some(format!("{download_base}/installer-manifest.json"))
                        } else {
                            None
                        }
                    });

                if let Some(url) = installer_manifest_url {
                    if let Ok(im_res) = self
                        .client
                        .get(&url)
                        .timeout(Duration::from_secs(8))
                        .header("User-Agent", &ua)
                        .send()
                        .await
                    {
                        if im_res.status().is_success() {
                            if let Ok(im) = im_res.json::<InstallerManifest>().await {
                                if let Some(info) = im.assets.get(platform_key) {
                                    if !info.asset_name.is_empty() && !info.sha256.trim().is_empty() {
                                        let asset_url = api_assets
                                            .iter()
                                            .find(|a| a.name.as_deref() == Some(info.asset_name.as_str()))
                                            .and_then(|a| a.browser_download_url.clone())
                                            .unwrap_or_else(|| {
                                                format!("{download_base}/{}", info.asset_name)
                                            });
                                        matched_installer = Some(PendingInstallerPackage {
                                            version: latest_ver.clone(),
                                            asset_name: info.asset_name.clone(),
                                            sha256: info.sha256.clone(),
                                            download_url: asset_url,
                                            size: info.size,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let can_auto = matched_installer.is_some();
            let installer_size = matched_installer.as_ref().map(|p| p.size).unwrap_or(0);
            *self.pending_installer.lock().unwrap() = matched_installer;

            *self.last_checked_at.lock().unwrap() = Some(Instant::now());
            let next = self.patch_state(Some(app), |s| {
                s.status = "available".to_string();
                s.update_mode = "full".to_string();
                s.latest_version = latest_ver.clone();
                s.hot_asset_size = 0;
                s.release_notes = release_notes;
                s.release_url = release_url;
                s.progress = 0;
                s.transferred = 0;
                s.total = installer_size;
                s.bytes_per_second = 0;
                s.can_auto_install = can_auto;
                s.message = format!("发现新版本 v{latest_ver}");
            });
            return ActionResult::success(next);
        }

        *self.last_checked_at.lock().unwrap() = Some(Instant::now());
        let next = self.patch_state(Some(app), |s| {
            s.status = "not-available".to_string();
            s.latest_version = if latest_ver.is_empty() {
                current_ver
            } else {
                latest_ver
            };
            s.hot_asset_size = 0;
            s.release_notes.clear();
            s.release_url = release_url;
            s.progress = 0;
            s.can_auto_install = false;
            s.message = "当前已是最新版本".to_string();
        });
        ActionResult::success(next)
    }

    fn fail_check(&self, app: &AppHandle, silent: bool, message: String) -> ActionResult<UpdateState> {
        if silent {
            let cur = self.get_state();
            if cur.status == "available" {
                return ActionResult {
                    ok: false,
                    canceled: None,
                    message: Some(message),
                    data: Some(cur),
                };
            }
            let next = self.patch_state(Some(app), |s| {
                s.status = "idle".to_string();
                s.message.clear();
            });
            return ActionResult {
                ok: false,
                canceled: None,
                message: Some(message),
                data: Some(next),
            };
        }
        let next = self.patch_state(Some(app), |s| {
            s.status = "error".to_string();
            s.message = message.clone();
        });
        ActionResult {
            ok: false,
            canceled: None,
            message: Some(message),
            data: Some(next),
        }
    }

    pub async fn download_update(&self, app: &AppHandle) -> ActionResult<UpdateState> {
        let pending_hot = self.pending_hot.lock().unwrap().clone();
        let pending_installer = self.pending_installer.lock().unwrap().clone();
        let mode = self.state.lock().unwrap().update_mode.clone();

        if mode == "hot" {
            if let Some(pkg) = pending_hot {
                return self.apply_hot_update(app, pkg).await;
            }
        }

        if mode == "full" {
            if let Some(pkg) = pending_installer {
                return self.download_full_installer(app, pkg).await;
            }
        }

        let url = self.state.lock().unwrap().release_url.clone();
        let target = if url.is_empty() {
            RELEASES_PAGE_URL.to_string()
        } else {
            url
        };
        let _ = app.opener().open_url(target, None::<&str>);
        ActionResult::success(self.get_state())
    }

    async fn download_full_installer(
        &self,
        app: &AppHandle,
        pkg: PendingInstallerPackage,
    ) -> ActionResult<UpdateState> {
        let cur_ver = self.state.lock().unwrap().current_version.clone();
        self.patch_state(Some(app), |s| {
            s.status = "downloading".to_string();
            s.update_mode = "full".to_string();
            s.progress = 0;
            s.transferred = 0;
            s.total = pkg.size;
            s.bytes_per_second = 0;
            s.message = format!("正在从 GitHub 下载 v{} 安装包...", pkg.version);
        });

        let res = match self
            .client
            .get(&pkg.download_url)
            .timeout(Duration::from_secs(300))
            .header("User-Agent", format!("ProjectArchiveVault/{cur_ver}"))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                let next = self.patch_state(Some(app), |s| {
                    s.status = "error".to_string();
                    s.message = format!("安装包下载失败：{e}");
                });
                return ActionResult::err(next.message);
            }
        };

        if !res.status().is_success() {
            let next = self.patch_state(Some(app), |s| {
                s.status = "error".to_string();
                s.message = format!("安装包下载失败 (HTTP {})", res.status().as_u16());
            });
            return ActionResult::err(next.message);
        }

        let work_dir = std::env::temp_dir().join("project-archive-vault-updater");
        if let Err(e) = fs::create_dir_all(&work_dir) {
            let next = self.patch_state(Some(app), |s| {
                s.status = "error".to_string();
                s.message = format!("创建临时下载目录失败：{e}");
            });
            return ActionResult::err(next.message);
        }

        let part_path = work_dir.join(format!("{}.part", pkg.asset_name));
        let final_path = work_dir.join(&pkg.asset_name);
        let _ = fs::remove_file(&part_path);
        let mut file = match fs::File::create(&part_path) {
            Ok(f) => f,
            Err(e) => {
                let next = self.patch_state(Some(app), |s| {
                    s.status = "error".to_string();
                    s.message = format!("创建安装包文件失败：{e}");
                });
                return ActionResult::err(next.message);
            }
        };

        let total = res.content_length().unwrap_or(pkg.size);
        let mut hasher = Sha256::new();
        let mut transferred = 0u64;
        let started = Instant::now();
        let mut last_emit = Instant::now() - Duration::from_secs(1);

        let mut stream = res.bytes_stream();
        while let Some(item) = stream.next().await {
            let chunk = match item {
                Ok(c) => c,
                Err(e) => {
                    let _ = fs::remove_file(&part_path);
                    let next = self.patch_state(Some(app), |s| {
                        s.status = "error".to_string();
                        s.message = format!("安装包下载中断：{e}");
                    });
                    return ActionResult::err(next.message);
                }
            };
            if let Err(e) = file.write_all(&chunk) {
                let _ = fs::remove_file(&part_path);
                let next = self.patch_state(Some(app), |s| {
                    s.status = "error".to_string();
                    s.message = format!("写入安装包失败：{e}");
                });
                return ActionResult::err(next.message);
            }
            hasher.update(&chunk);
            transferred += chunk.len() as u64;
            if last_emit.elapsed() >= Duration::from_millis(120) {
                last_emit = Instant::now();
                let pct = if total > 0 {
                    ((transferred as f64 / total as f64) * 100.0).min(99.0).round() as u8
                } else {
                    50
                };
                let speed = ((transferred as f64) / started.elapsed().as_secs_f64().max(0.1))
                    .round() as u64;
                self.patch_state(Some(app), |s| {
                    s.status = "downloading".to_string();
                    s.progress = pct;
                    s.transferred = transferred;
                    s.total = total;
                    s.bytes_per_second = speed;
                    s.message = format!("正在下载安装包 ({pct}%)...");
                });
            }
        }
        drop(file);

        let actual_hex = hex::encode(hasher.finalize());
        let expected_hex = pkg.sha256.trim().to_lowercase();
        if expected_hex.is_empty() || actual_hex != expected_hex {
            let _ = fs::remove_file(&part_path);
            let next = self.patch_state(Some(app), |s| {
                s.status = "error".to_string();
                s.message = format!("安装包 SHA-256 校验失败（期望 {expected_hex}，实际 {actual_hex}）");
            });
            return ActionResult::err(next.message);
        }

        let _ = fs::remove_file(&final_path);
        if let Err(e) = fs::rename(&part_path, &final_path) {
            let _ = fs::remove_file(&part_path);
            let next = self.patch_state(Some(app), |s| {
                s.status = "error".to_string();
                s.message = format!("保存安装包失败：{e}");
            });
            return ActionResult::err(next.message);
        }

        *self.downloaded_installer_path.lock().unwrap() = Some(final_path);
        let next = self.patch_state(Some(app), |s| {
            s.status = "downloaded".to_string();
            s.update_mode = "full".to_string();
            s.progress = 100;
            s.transferred = transferred;
            s.total = total.max(transferred);
            s.can_auto_install = true;
            s.message = "安装包校验通过，点击下方按钮即可完成升级".to_string();
        });
        ActionResult::success(next)
    }

    pub fn install_downloaded_update(&self, app: &AppHandle) -> ActionResult<()> {
        let installer_opt = self.downloaded_installer_path.lock().unwrap().clone();
        let Some(installer_path) = installer_opt.filter(|p| p.exists()) else {
            let url = self.state.lock().unwrap().release_url.clone();
            let target = if url.is_empty() {
                RELEASES_PAGE_URL.to_string()
            } else {
                url
            };
            let _ = app.opener().open_url(target, None::<&str>);
            return ActionResult::err("未找到已下载的安装包，已为您打开发布下载页");
        };

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;

            let installer_esc = installer_path.to_string_lossy().replace('\'', "''");
            let current_exe_esc = std::env::current_exe()
                .ok()
                .map(|p| p.to_string_lossy().replace('\'', "''"))
                .unwrap_or_default();

            let script = if current_exe_esc.is_empty() {
                format!(
                    "Start-Sleep -Seconds 1; Start-Process -FilePath '{installer_esc}' -ArgumentList '/S' -Wait"
                )
            } else {
                format!(
                    "Start-Sleep -Seconds 1; Start-Process -FilePath '{installer_esc}' -ArgumentList '/S' -Wait; if (Test-Path '{current_exe_esc}') {{ Start-Process -FilePath '{current_exe_esc}' }}"
                )
            };

            match std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &script])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
            {
                Ok(_) => {
                    app.exit(0);
                    return ActionResult::empty_ok();
                }
                Err(e) => {
                    return ActionResult::err(format!("启动安装程序失败：{e}"));
                }
            }
        }

        #[cfg(target_os = "macos")]
        {
            match std::process::Command::new("open").arg(&installer_path).spawn() {
                Ok(_) => ActionResult::empty_ok(),
                Err(e) => ActionResult::err(format!("打开安装包镜像失败：{e}")),
            }
        }

        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let _ = app.opener().open_path(installer_path.to_string_lossy().as_ref(), None::<&str>);
            ActionResult::empty_ok()
        }
    }

    async fn apply_hot_update(
        &self,
        app: &AppHandle,
        pkg: PendingHotPackage,
    ) -> ActionResult<UpdateState> {
        let cur_ver = self.state.lock().unwrap().current_version.clone();
        self.patch_state(Some(app), |s| {
            s.status = "downloading".to_string();
            s.update_mode = "hot".to_string();
            s.progress = 0;
            s.transferred = 0;
            s.total = pkg.size;
            s.bytes_per_second = 0;
            s.message = "正在从 GitHub 拉取热更新包...".to_string();
        });

        let res = match self
            .client
            .get(&pkg.download_url)
            .timeout(Duration::from_secs(60))
            .header("User-Agent", format!("ProjectArchiveVault/{cur_ver}"))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                let next = self.patch_state(Some(app), |s| {
                    s.status = "error".to_string();
                    s.message = format!("热更新下载失败：{e}");
                });
                return ActionResult::err(next.message);
            }
        };

        if !res.status().is_success() {
            let next = self.patch_state(Some(app), |s| {
                s.status = "error".to_string();
                s.message = format!("热更新下载失败 (HTTP {})", res.status().as_u16());
            });
            return ActionResult::err(next.message);
        }

        let total = res.content_length().unwrap_or(pkg.size);
        let mut buf: Vec<u8> = Vec::with_capacity(total as usize);
        let mut transferred = 0u64;
        let started = Instant::now();
        let mut last_emit = Instant::now() - Duration::from_secs(1);

        let mut stream = res.bytes_stream();
        while let Some(item) = stream.next().await {
            let chunk = match item {
                Ok(c) => c,
                Err(e) => {
                    let next = self.patch_state(Some(app), |s| {
                        s.status = "error".to_string();
                        s.message = format!("热更新下载中断：{e}");
                    });
                    return ActionResult::err(next.message);
                }
            };
            transferred += chunk.len() as u64;
            buf.extend_from_slice(&chunk);
            if last_emit.elapsed() >= Duration::from_millis(120) {
                last_emit = Instant::now();
                let pct = if total > 0 {
                    ((transferred as f64 / total as f64) * 100.0).min(99.0).round() as u8
                } else {
                    50
                };
                let speed = ((transferred as f64) / started.elapsed().as_secs_f64().max(0.1))
                    .round() as u64;
                self.patch_state(Some(app), |s| {
                    s.status = "downloading".to_string();
                    s.progress = pct;
                    s.transferred = transferred;
                    s.total = total;
                    s.bytes_per_second = speed;
                    s.message = format!("正在拉取热更新 ({pct}%)...");
                });
            }
        }

        self.patch_state(Some(app), |s| {
            s.status = "applying".to_string();
            s.progress = 100;
            s.transferred = transferred;
            s.total = total.max(transferred);
            s.message = "正在校验 SHA-256 并热部署界面...".to_string();
        });

        let target_dir = self.hot_root_dir.join(format!("v{}", pkg.version));
        if let Err(e) = extract_hot_zip_safely(&buf, &target_dir, &pkg.sha256) {
            let next = self.patch_state(Some(app), |s| {
                s.status = "error".to_string();
                s.message = format!("热更新部署失败：{e}");
            });
            return ActionResult::err(next.message);
        }

        if let Err(e) = self.write_active_hot_record(&pkg.version, &target_dir) {
            let next = self.patch_state(Some(app), |s| {
                s.status = "error".to_string();
                s.message = e;
            });
            return ActionResult::err(next.message);
        }

        if self.config_service.get_ignored_update_version() == pkg.version {
            self.config_service.set_ignored_update_version("");
        }
        *self.pending_hot.lock().unwrap() = None;

        *self.last_checked_at.lock().unwrap() = Some(Instant::now());
        let next = self.patch_state(Some(app), |s| {
            s.status = "not-available".to_string();
            s.current_version = pkg.version.clone();
            s.latest_version = pkg.version.clone();
            s.is_hot_updated = true;
            s.ignored_version = self.config_service.get_ignored_update_version();
            s.release_notes.clear();
            s.progress = 100;
            s.message = format!("已热更新至 v{}", pkg.version);
        });

        ActionResult::success(next)
    }

    pub fn ignore_version(&self, app: &AppHandle, version: &str) -> UpdateState {
        let saved = self.config_service.set_ignored_update_version(version);
        self.patch_state(Some(app), |s| {
            s.ignored_version = saved;
        })
    }

    pub fn clear_ignored_version(&self, app: &AppHandle) -> UpdateState {
        let saved = self.config_service.set_ignored_update_version("");
        self.patch_state(Some(app), |s| {
            s.ignored_version = saved;
        })
    }

    pub fn open_release_page(&self, app: &AppHandle, target_url: Option<&str>) -> ActionResult<()> {
        let default_url = self.state.lock().unwrap().release_url.clone();
        let url = target_url
            .filter(|u| u.to_lowercase().starts_with("https://"))
            .unwrap_or_else(|| {
                if default_url.is_empty() {
                    RELEASES_PAGE_URL
                } else {
                    &default_url
                }
            });
        match app.opener().open_url(url, None::<&str>) {
            Ok(_) => ActionResult::empty_ok(),
            Err(e) => ActionResult::err(format!("打开发布页失败：{e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    #[test]
    fn test_semver_and_track_selection() {
        assert_eq!(compare_semver("2.0.1", "2.0.0"), 1);
        assert_eq!(compare_semver("v2.0.0", "2.0.0"), 0);
        assert_eq!(compare_semver("2.10.0", "2.2.0"), 1);
        assert_eq!(compare_semver("2.0.0-beta.1", "2.0.0"), -1);

        let manifest = HotUpdateManifest {
            version: "2.0.2".to_string(),
            min_shell_version: "2.0.0".to_string(),
            asset_name: "renderer-hotfix-2.0.2.zip".to_string(),
            sha256: "abc".to_string(),
            size: 100,
            published_at: None,
        };
        assert_eq!(
            select_update_track("2.0.0", "2.0.0", "2.0.2", Some(&manifest)),
            "hot"
        );

        let high_min = HotUpdateManifest {
            min_shell_version: "2.1.0".to_string(),
            ..manifest.clone()
        };
        assert_eq!(
            select_update_track("2.0.0", "2.0.0", "2.1.0", Some(&high_min)),
            "full"
        );
        assert_eq!(
            select_update_track("2.0.0", "2.0.2", "2.0.2", Some(&manifest)),
            "none"
        );
    }

    #[test]
    fn test_extract_hot_zip_safely() {
        let base = std::env::temp_dir().join(format!("vault_hot_test_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&base).unwrap();

        let mut buf = Vec::new();
        {
            let mut zip = ZipWriter::new(Cursor::new(&mut buf));
            let opt = SimpleFileOptions::default();
            zip.start_file("index.html", opt).unwrap();
            zip.write_all(b"<html>ok</html>").unwrap();
            zip.finish().unwrap();
        }
        let sha = hex::encode(Sha256::digest(&buf));

        let ok_dir = base.join("ok");
        let idx = extract_hot_zip_safely(&buf, &ok_dir, &sha).unwrap();
        assert!(idx.exists());

        assert!(extract_hot_zip_safely(&buf, &base.join("bad"), "0000").is_err());

        let mut evil_buf = Vec::new();
        {
            let mut zip = ZipWriter::new(Cursor::new(&mut evil_buf));
            let opt = SimpleFileOptions::default();
            zip.start_file("index.html", opt).unwrap();
            zip.write_all(b"<html></html>").unwrap();
            zip.start_file("../evil.txt", opt).unwrap();
            zip.write_all(b"pwned").unwrap();
            zip.finish().unwrap();
        }
        let evil_sha = hex::encode(Sha256::digest(&evil_buf));
        assert!(extract_hot_zip_safely(&evil_buf, &base.join("evil"), &evil_sha).is_err());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_redirect_tag_parse_and_installer_manifest() {
        assert_eq!(
            parse_tag_from_release_url(
                "https://github.com/qianxiaer/project-archive-vault/releases/tag/v2.1.0"
            ),
            Some("2.1.0".to_string())
        );
        assert_eq!(
            parse_tag_from_release_url("https://github.com/qianxiaer/project-archive-vault/releases"),
            None
        );

        let raw = r#"{
          "version": "2.1.0",
          "assets": {
            "windows-x64": {
              "assetName": "ProjectArchiveVault-Setup-2.1.0-x64.exe",
              "sha256": "deadbeef",
              "size": 3162510
            }
          }
        }"#;
        let parsed: InstallerManifest = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.version, "2.1.0");
        assert_eq!(
            parsed.assets.get("windows-x64").unwrap().asset_name,
            "ProjectArchiveVault-Setup-2.1.0-x64.exe"
        );
    }

    #[test]
    fn test_should_run_auto_check_throttle_and_states() {
        let base = std::env::temp_dir().join(format!("vault_upd_test_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&base).unwrap();
        let cfg = Arc::new(ConfigService::with_options(base.clone(), false));
        let svc = AppUpdaterService::new(base.clone(), "2.3.0".to_string(), cfg);

        assert!(svc.should_run_auto_check(Duration::from_secs(600)));

        *svc.last_checked_at.lock().unwrap() = Some(Instant::now());
        assert!(!svc.should_run_auto_check(Duration::from_secs(600)));
        assert!(svc.should_run_auto_check(Duration::from_secs(0)));

        svc.is_checking.store(true, Ordering::SeqCst);
        assert!(!svc.should_run_auto_check(Duration::from_secs(0)));
        svc.is_checking.store(false, Ordering::SeqCst);

        svc.state.lock().unwrap().status = "available".to_string();
        assert!(svc.should_run_auto_check(Duration::from_secs(0)));

        svc.state.lock().unwrap().status = "downloading".to_string();
        assert!(!svc.should_run_auto_check(Duration::from_secs(0)));

        svc.state.lock().unwrap().status = "downloaded".to_string();
        assert!(!svc.should_run_auto_check(Duration::from_secs(0)));

        let _ = fs::remove_dir_all(&base);
    }
}
