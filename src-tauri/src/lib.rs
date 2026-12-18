pub mod ai;
pub mod assets;
pub mod backup;
pub mod config;
pub mod db;
pub mod models;
pub mod project_scan;
pub mod system;
pub mod updater;

use crate::ai::AiService;
use crate::config::ConfigService;
use crate::db::{sha256_text, VaultDatabase};
use crate::models::{
    ActionResult, AiAutoSyncConfig, AiConfigUpdateInput, AiOptimizeInput, AiOptimizeResult,
    AiTestReply, AppSettings, DashboardData, FilePathPayload, ImportCountPayload,
    OrphanAssetsCleanupResult, OrphanAssetsScanResult, PathCheckResult, ProjectCreateInput,
    ProjectFilter, ProjectNotesHistoryItem, ProjectRecord, ProjectStats, ProjectSyncCheckResult,
    ProjectSyncDraft, ProjectSyncRunInput, ProjectSyncRunResult, ProjectUpdateInput,
    SaveImageInput, UpdateState,
};
use crate::updater::AppUpdaterService;
use chrono::{DateTime, Utc};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

pub struct AppState {
    pub config: Arc<ConfigService>,
    pub db: Arc<VaultDatabase>,
    pub ai: Arc<AiService>,
    pub updater: Arc<AppUpdaterService>,
    pub hot_root: RwLock<Option<PathBuf>>,
    pub closing_confirmed: AtomicBool,
    pub last_normal_size: Mutex<(f64, f64)>,
}

pub fn static_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        _ => "application/octet-stream",
    }
}

pub fn hot_protocol_url(version: &str) -> String {
    let v = version.trim();
    if cfg!(target_os = "windows") {
        format!("http://vault-hot.localhost/index.html?v={v}")
    } else {
        format!("vault-hot://localhost/index.html?v={v}")
    }
}

fn hot_webview_url(version: &str) -> WebviewUrl {
    let url = hot_protocol_url(version).parse().unwrap();
    if cfg!(target_os = "windows") {
        WebviewUrl::External(url)
    } else {
        WebviewUrl::CustomProtocol(url)
    }
}

pub fn resolve_hot_protocol_file(root: &Path, req_path: &str) -> Option<PathBuf> {
    let clean_rel = req_path
        .split('?')
        .next()
        .unwrap_or("/")
        .trim_start_matches('/');
    if clean_rel.contains("..") || clean_rel.contains('\\') || clean_rel.contains(':') {
        return None;
    }

    let rel = if clean_rel.is_empty() {
        "index.html"
    } else {
        clean_rel
    };

    let canon_root = fs::canonicalize(root).ok()?;
    let candidate = canon_root.join(rel);
    if candidate.exists() && candidate.is_file() {
        let canon_target = fs::canonicalize(&candidate).ok()?;
        if canon_target.starts_with(&canon_root) {
            return Some(canon_target);
        }
        return None;
    }

    if !rel.contains('.') {
        let fallback = fs::canonicalize(canon_root.join("index.html")).ok()?;
        if fallback.starts_with(&canon_root) && fallback.is_file() {
            return Some(fallback);
        }
    }

    None
}

fn sanitize_file_name(name: &str) -> String {
    let invalid = ['\\', '/', ':', '*', '?', '"', '<', '>', '|'];
    let cleaned: String = name
        .chars()
        .map(|c| if invalid.contains(&c) { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "项目档案".to_string()
    } else {
        trimmed.to_string()
    }
}

#[tauri::command]
fn projects_list(state: State<'_, AppState>, filter: ProjectFilter) -> Result<Vec<ProjectRecord>, String> {
    state.db.list_projects(filter)
}

#[tauri::command]
fn projects_get(state: State<'_, AppState>, id: String) -> Result<Option<ProjectRecord>, String> {
    state.db.get_project(&id)
}

#[tauri::command]
fn projects_create(
    state: State<'_, AppState>,
    input: Option<ProjectCreateInput>,
) -> Result<ProjectRecord, String> {
    state.db.create_project(input.unwrap_or_default())
}

#[tauri::command]
fn projects_update(
    state: State<'_, AppState>,
    id: String,
    input: ProjectUpdateInput,
) -> Result<ProjectRecord, String> {
    state.db.update_project(&id, input)
}

#[tauri::command]
fn projects_toggle_pin(state: State<'_, AppState>, id: String) -> Result<ProjectRecord, String> {
    state.db.toggle_pin(&id)
}

#[tauri::command]
fn projects_soft_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.db.soft_delete(&id)
}

#[tauri::command]
fn projects_restore(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.db.restore_project(&id)
}

#[tauri::command]
fn projects_hard_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.db.hard_delete(&id)
}

#[tauri::command]
fn projects_empty_trash(state: State<'_, AppState>) -> Result<usize, String> {
    state.db.empty_trash()
}

#[tauri::command]
fn projects_stats(state: State<'_, AppState>) -> Result<ProjectStats, String> {
    state.db.get_stats()
}

#[tauri::command]
fn projects_dashboard(state: State<'_, AppState>) -> Result<DashboardData, String> {
    state.db.get_dashboard_data()
}

async fn pick_folder_async(app: &AppHandle, default_path: Option<String>) -> Option<PathBuf> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut builder = app.dialog().file().set_title("选择本地文件夹");
    if let Some(p) = default_path.filter(|s| !s.trim().is_empty() && Path::new(s).exists()) {
        builder = builder.set_directory(p);
    }
    builder.pick_folder(move |fp| {
        let _ = tx.send(fp.and_then(|f| f.into_path().ok()));
    });
    rx.await.ok().flatten()
}

async fn pick_file_async(
    app: &AppHandle,
    title: &str,
    default_path: Option<String>,
    filter: Option<(&str, &[&str])>,
) -> Option<PathBuf> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut builder = app.dialog().file().set_title(title);
    if let Some(p) = default_path.filter(|s| !s.trim().is_empty() && Path::new(s).exists()) {
        builder = builder.set_directory(p);
    }
    if let Some((name, exts)) = filter {
        builder = builder.add_filter(name, exts);
    }
    builder.pick_file(move |fp| {
        let _ = tx.send(fp.and_then(|f| f.into_path().ok()));
    });
    rx.await.ok().flatten()
}

async fn save_file_async(
    app: &AppHandle,
    title: &str,
    default_name: String,
    filter: (&str, &[&str]),
) -> Option<PathBuf> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title(title)
        .set_file_name(default_name)
        .add_filter(filter.0, filter.1)
        .save_file(move |fp| {
            let _ = tx.send(fp.and_then(|f| f.into_path().ok()));
        });
    rx.await.ok().flatten()
}

#[tauri::command]
async fn system_select_directory(
    app: AppHandle,
    default_path: Option<String>,
) -> Result<Option<String>, String> {
    Ok(pick_folder_async(&app, default_path)
        .await
        .map(|p| p.to_string_lossy().to_string()))
}

#[tauri::command]
async fn system_select_file(
    app: AppHandle,
    default_path: Option<String>,
) -> Result<Option<String>, String> {
    Ok(pick_file_async(&app, "选择本地文件", default_path, None)
        .await
        .map(|p| p.to_string_lossy().to_string()))
}

#[tauri::command]
fn system_check_path(target: String) -> PathCheckResult {
    system::check_location_path(&target)
}

#[tauri::command]
fn system_open_location(app: AppHandle, target: String) -> ActionResult<()> {
    system::open_target_location(&app, &target)
}

#[tauri::command]
fn system_open_data_dir(app: AppHandle, state: State<'_, AppState>) -> ActionResult<()> {
    let dir = state.config.get_data_dir();
    match app.opener().open_path(dir.to_string_lossy().as_ref(), None::<&str>) {
        Ok(_) => ActionResult::empty_ok(),
        Err(e) => ActionResult::err(format!("打开目录失败：{e}")),
    }
}

#[tauri::command]
fn assets_save_image(state: State<'_, AppState>, input: SaveImageInput) -> Result<String, String> {
    let dir = state.config.get_data_dir();
    assets::save_image_asset(&dir, input)
}

#[tauri::command]
fn assets_scan_orphans(state: State<'_, AppState>) -> ActionResult<OrphanAssetsScanResult> {
    let dir = state.config.get_data_dir();
    match state
        .db
        .collect_all_notes_html()
        .and_then(|notes| assets::scan_orphan_attachments(&dir, &notes))
    {
        Ok(res) => ActionResult::success(res),
        Err(e) => ActionResult::err(e),
    }
}

#[tauri::command]
fn assets_cleanup_orphans(state: State<'_, AppState>) -> ActionResult<OrphanAssetsCleanupResult> {
    let dir = state.config.get_data_dir();
    match state
        .db
        .collect_all_notes_html()
        .and_then(|notes| assets::cleanup_orphan_attachments(&dir, &notes))
    {
        Ok(res) => ActionResult::success(res),
        Err(e) => ActionResult::err(e),
    }
}

#[tauri::command]
async fn backup_export_zip(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ActionResult<FilePathPayload>, String> {
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
    let default_name = format!("项目档案库备份_{stamp}.zip");
    let Some(dest_path) = save_file_async(
        &app,
        "导出全量备份包 (.zip)",
        default_name,
        ("ZIP 压缩备份", &["zip"]),
    )
    .await
    else {
        return Ok(ActionResult::canceled_with(None));
    };

    let data_dir = state.config.get_data_dir();
    match backup::export_backup_zip_to_path(&data_dir, &dest_path, &state.db) {
        Ok(_) => Ok(ActionResult::success(FilePathPayload {
            file_path: dest_path.to_string_lossy().to_string(),
        })),
        Err(e) => Ok(ActionResult::err(e)),
    }
}

#[tauri::command]
async fn backup_import_zip(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ActionResult<ImportCountPayload>, String> {
    let Some(src_path) = pick_file_async(
        &app,
        "选择要恢复的备份包 (.zip)",
        None,
        Some(("ZIP 压缩备份", &["zip"])),
    )
    .await
    else {
        return Ok(ActionResult::canceled_with(None));
    };

    let data_dir = state.config.get_data_dir();
    match backup::import_backup_zip_from_path(&src_path, &data_dir, &state.db) {
        Ok(count) => Ok(ActionResult::success(ImportCountPayload { count })),
        Err(e) => Ok(ActionResult::err(e)),
    }
}

#[tauri::command]
async fn export_markdown(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<ActionResult<FilePathPayload>, String> {
    let Some(project) = state.db.get_project(&id)? else {
        return Ok(ActionResult::err("项目不存在"));
    };
    let default_name = format!("{}.md", sanitize_file_name(&project.name));
    let Some(dest_path) = save_file_async(
        &app,
        "导出为 Markdown 文档",
        default_name,
        ("Markdown 文件", &["md"]),
    )
    .await
    else {
        return Ok(ActionResult::canceled_with(None));
    };

    let data_dir = state.config.get_data_dir();
    match backup::export_project_markdown_to_path(&project, &data_dir, &dest_path) {
        Ok(_) => Ok(ActionResult::success(FilePathPayload {
            file_path: dest_path.to_string_lossy().to_string(),
        })),
        Err(e) => Ok(ActionResult::err(e)),
    }
}

#[tauri::command]
async fn export_html(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<ActionResult<FilePathPayload>, String> {
    let Some(project) = state.db.get_project(&id)? else {
        return Ok(ActionResult::err("项目不存在"));
    };
    let default_name = format!("{}.html", sanitize_file_name(&project.name));
    let Some(dest_path) = save_file_async(
        &app,
        "导出为 HTML 网页文档",
        default_name,
        ("HTML 文件", &["html"]),
    )
    .await
    else {
        return Ok(ActionResult::canceled_with(None));
    };

    let data_dir = state.config.get_data_dir();
    let html = backup::build_project_html_with_assets(&project, &data_dir);
    match fs::write(&dest_path, html) {
        Ok(_) => Ok(ActionResult::success(FilePathPayload {
            file_path: dest_path.to_string_lossy().to_string(),
        })),
        Err(e) => Ok(ActionResult::err(format!("写入文件失败：{e}"))),
    }
}

#[tauri::command]
fn settings_get(state: State<'_, AppState>) -> AppSettings {
    state.config.get_settings()
}

#[tauri::command]
fn settings_set_theme(app: AppHandle, state: State<'_, AppState>, theme: String) -> AppSettings {
    let updated = state.config.set_theme(&theme);
    if let Some(win) = app.get_webview_window("main") {
        let t = match updated.theme.as_str() {
            "dark" => Some(tauri::Theme::Dark),
            "light" => Some(tauri::Theme::Light),
            _ => None,
        };
        let _ = win.set_theme(t);
    }
    updated
}

#[tauri::command]
fn settings_change_data_dir(
    state: State<'_, AppState>,
    new_dir: String,
    migrate_existing: bool,
) -> ActionResult<AppSettings> {
    state.db.checkpoint_wal();
    match state.config.change_data_dir(&new_dir, migrate_existing) {
        Ok(settings) => {
            if let Err(e) = state.db.reload(Path::new(&settings.data_dir)) {
                return ActionResult::err(e);
            }
            ActionResult::success(settings)
        }
        Err(e) => ActionResult::err(e),
    }
}

#[tauri::command]
fn settings_save_ai_config(
    state: State<'_, AppState>,
    input: AiConfigUpdateInput,
) -> ActionResult<AppSettings> {
    match state.config.save_ai_config(input) {
        Ok(settings) => ActionResult::success(settings),
        Err(e) => ActionResult::err(e),
    }
}

#[tauri::command]
async fn ai_test_connection(
    state: State<'_, AppState>,
    base_url: Option<String>,
    model: Option<String>,
    api_key: Option<String>,
) -> Result<ActionResult<AiTestReply>, String> {
    let saved = state.config.get_ai_runtime_config();
    let final_base = base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&saved.base_url)
        .to_string();
    let final_model = model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&saved.model)
        .to_string();
    let final_key = api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&saved.api_key)
        .to_string();

    Ok(state
        .ai
        .test_connection(&final_base, &final_model, &final_key)
        .await)
}

#[tauri::command]
async fn ai_optimize(
    app: AppHandle,
    state: State<'_, AppState>,
    input: AiOptimizeInput,
) -> Result<ActionResult<AiOptimizeResult>, String> {
    let cfg = state.config.get_ai_runtime_config();
    Ok(state
        .ai
        .optimize(cfg, input, move |progress| {
            let _ = app.emit("ai:progress", &progress);
        })
        .await)
}

#[tauri::command]
fn ai_cancel(state: State<'_, AppState>, request_id: String) {
    state.ai.cancel(&request_id);
}

fn compute_cooldown_remaining_secs(last_attempt_at: Option<&str>, cooldown_minutes: u32) -> u64 {
    let Some(ts) = last_attempt_at.map(str::trim).filter(|s| !s.is_empty()) else {
        return 0;
    };
    let Ok(parsed) = DateTime::parse_from_rfc3339(ts) else {
        return 0;
    };
    let elapsed = Utc::now().signed_duration_since(parsed.with_timezone(&Utc));
    let cooldown_secs = i64::from(cooldown_minutes) * 60;
    let remaining = cooldown_secs - elapsed.num_seconds();
    if remaining > 0 {
        remaining as u64
    } else {
        0
    }
}

#[tauri::command]
fn settings_save_ai_sync_config(
    state: State<'_, AppState>,
    input: AiAutoSyncConfig,
) -> ActionResult<AppSettings> {
    match state.config.save_ai_sync_config(input) {
        Ok(settings) => ActionResult::success(settings),
        Err(e) => ActionResult::err(e),
    }
}

#[tauri::command]
async fn project_check_sync(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ActionResult<ProjectSyncCheckResult>, String> {
    let project = match state.db.get_project(&project_id) {
        Ok(Some(p)) => p,
        Ok(None) => return Ok(ActionResult::err("项目不存在")),
        Err(e) => return Ok(ActionResult::err(e)),
    };

    if project.is_deleted {
        return Ok(ActionResult::success(ProjectSyncCheckResult {
            supported: false,
            reason: Some("回收站项目不支持本地同步检测".to_string()),
            has_changes: false,
            never_synced: true,
            is_git_repo: false,
            git_branch: None,
            git_head_short: None,
            new_commits_count: 0,
            recent_commits: Vec::new(),
            scanned_files: Vec::new(),
            current_fingerprint: String::new(),
            last_synced_at: None,
            cooldown_remaining_secs: 0,
            draft: None,
        }));
    }

    let sync_state = match state.db.get_sync_state(&project_id) {
        Ok(s) => s,
        Err(e) => return Ok(ActionResult::err(e)),
    };
    let ai_sync = state.config.get_ai_sync_config();
    let location = project.location.clone();
    let since_commit = sync_state
        .as_ref()
        .map(|s| s.last_commit.clone())
        .filter(|c| !c.is_empty());

    let probe = tokio::task::spawn_blocking(move || {
        project_scan::probe_project_fingerprint(&location, since_commit.as_deref())
    })
    .await
    .map_err(|e| format!("检测任务执行失败: {e}"))?;

    let current_notes_hash = sha256_text(&project.notes_md);
    let draft = sync_state.as_ref().and_then(|st| {
        let md = st.draft_md.as_ref()?;
        let base_hash = st.draft_base_hash.as_deref().unwrap_or("");
        Some(ProjectSyncDraft {
            markdown: md.clone(),
            summary: st
                .draft_summary
                .clone()
                .unwrap_or_else(|| "待确认的更新草稿".to_string()),
            scanned_files: st.draft_files.clone(),
            created_at: st.draft_created_at.clone().unwrap_or_default(),
            has_conflict: !base_hash.is_empty() && base_hash != current_notes_hash,
        })
    });

    let last_fp = sync_state
        .as_ref()
        .map(|s| s.last_fingerprint.as_str())
        .unwrap_or("");
    let ignored_fp = sync_state
        .as_ref()
        .map(|s| s.ignored_fingerprint.as_str())
        .unwrap_or("");
    let never_synced = last_fp.is_empty();
    let has_changes = probe.supported
        && !probe.fingerprint.is_empty()
        && probe.fingerprint != last_fp
        && probe.fingerprint != ignored_fp;
    let cooldown_remaining_secs = compute_cooldown_remaining_secs(
        sync_state.as_ref().and_then(|s| s.last_attempt_at.as_deref()),
        ai_sync.cooldown_minutes,
    );

    Ok(ActionResult::success(ProjectSyncCheckResult {
        supported: probe.supported,
        reason: probe.reason,
        has_changes,
        never_synced,
        is_git_repo: probe.is_git_repo,
        git_branch: probe.git_branch,
        git_head_short: probe.git_head_short,
        new_commits_count: probe.new_commits_count,
        recent_commits: probe.recent_commits,
        scanned_files: probe.scanned_files,
        current_fingerprint: probe.fingerprint,
        last_synced_at: sync_state.and_then(|s| s.last_synced_at),
        cooldown_remaining_secs,
        draft,
    }))
}

#[tauri::command]
async fn project_sync_notes(
    app: AppHandle,
    state: State<'_, AppState>,
    input: ProjectSyncRunInput,
) -> Result<ActionResult<ProjectSyncRunResult>, String> {
    let project = match state.db.get_project(&input.project_id) {
        Ok(Some(p)) => p,
        Ok(None) => return Ok(ActionResult::err("项目不存在")),
        Err(e) => return Ok(ActionResult::err(e)),
    };
    if project.is_deleted {
        return Ok(ActionResult::err("回收站项目不支持同步更新"));
    }

    let cfg = state.config.get_ai_runtime_config();
    if cfg.api_key.trim().is_empty() {
        return Ok(ActionResult::err("尚未配置 MiniMax API Key，请先在「备份与设置」中填写。"));
    }

    let prev_state = state.db.get_sync_state(&input.project_id).ok().flatten();
    let since_commit = prev_state
        .as_ref()
        .map(|s| s.last_commit.clone())
        .filter(|c| !c.is_empty());

    let now_iso = Utc::now().to_rfc3339();
    let _ = state.db.record_sync_attempt(&input.project_id, &now_iso);

    let location = project.location.clone();
    let snapshot = match tokio::task::spawn_blocking(move || {
        project_scan::scan_project_location(&location, since_commit.as_deref())
    })
    .await
    {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => return Ok(ActionResult::err(e)),
        Err(e) => return Ok(ActionResult::err(format!("扫描项目失败: {e}"))),
    };

    let base_hash = sha256_text(&project.notes_md);
    let ai_res = state
        .ai
        .sync_notes(
            cfg,
            input.request_id.clone(),
            &project,
            &snapshot.snapshot_markdown,
            input.fast_mode,
            move |progress| {
                let _ = app.emit("ai:progress", &progress);
            },
        )
        .await;

    let Some(ai_out) = ai_res.data else {
        return Ok(ActionResult {
            ok: ai_res.ok,
            canceled: ai_res.canceled,
            message: ai_res.message,
            data: None,
        });
    };

    let commit = snapshot.probe.git_head.clone().unwrap_or_default();
    let fp = snapshot.probe.fingerprint.clone();
    let scanned_files = snapshot.probe.scanned_files.clone();
    let done_iso = Utc::now().to_rfc3339();

    if input.trigger == "auto_apply" {
        let latest_project = match state.db.get_project(&input.project_id) {
            Ok(Some(p)) => p,
            Ok(None) => return Ok(ActionResult::err("项目已被删除")),
            Err(e) => return Ok(ActionResult::err(e)),
        };

        if sha256_text(&latest_project.notes_md) == base_hash {
            if !latest_project.notes_md.trim().is_empty() {
                if let Err(e) = state.db.push_notes_history(
                    &input.project_id,
                    &latest_project.notes_md,
                    "ai_sync",
                    &ai_out.summary,
                ) {
                    return Ok(ActionResult::err(e));
                }
            }
            let updated = match state.db.update_project(
                &input.project_id,
                ProjectUpdateInput {
                    notes_md: Some(ai_out.markdown.clone()),
                    ..Default::default()
                },
            ) {
                Ok(p) => p,
                Err(e) => return Ok(ActionResult::err(e)),
            };
            if let Err(e) = state
                .db
                .mark_project_synced(&input.project_id, &fp, &commit, &done_iso)
            {
                return Ok(ActionResult::err(e));
            }
            return Ok(ActionResult::success(ProjectSyncRunResult {
                markdown: ai_out.markdown,
                summary: ai_out.summary,
                scanned_files,
                model: ai_out.model,
                protected_secret_count: Some(ai_out.protected_secret_count),
                usage: ai_out.usage,
                applied: true,
                conflict_downgraded: false,
                project: Some(updated),
            }));
        }

        // 用户正在编辑导致冲突：自动降级为待确认草稿，绝不静默覆盖
        if let Err(e) = state.db.save_sync_draft(
            &input.project_id,
            &ai_out.markdown,
            &ai_out.summary,
            &fp,
            &commit,
            &base_hash,
            &scanned_files,
            &done_iso,
        ) {
            return Ok(ActionResult::err(e));
        }
        return Ok(ActionResult::success(ProjectSyncRunResult {
            markdown: ai_out.markdown,
            summary: ai_out.summary,
            scanned_files,
            model: ai_out.model,
            protected_secret_count: Some(ai_out.protected_secret_count),
            usage: ai_out.usage,
            applied: false,
            conflict_downgraded: true,
            project: None,
        }));
    }

    if let Err(e) = state.db.save_sync_draft(
        &input.project_id,
        &ai_out.markdown,
        &ai_out.summary,
        &fp,
        &commit,
        &base_hash,
        &scanned_files,
        &done_iso,
    ) {
        return Ok(ActionResult::err(e));
    }

    Ok(ActionResult::success(ProjectSyncRunResult {
        markdown: ai_out.markdown,
        summary: ai_out.summary,
        scanned_files,
        model: ai_out.model,
        protected_secret_count: Some(ai_out.protected_secret_count),
        usage: ai_out.usage,
        applied: false,
        conflict_downgraded: false,
        project: None,
    }))
}

#[tauri::command]
fn project_apply_sync_draft(
    state: State<'_, AppState>,
    project_id: String,
    force_overwrite: Option<bool>,
) -> ActionResult<ProjectRecord> {
    let project = match state.db.get_project(&project_id) {
        Ok(Some(p)) => p,
        Ok(None) => return ActionResult::err("项目不存在"),
        Err(e) => return ActionResult::err(e),
    };
    if project.is_deleted {
        return ActionResult::err("回收站项目不支持应用草稿");
    }

    let sync_state = match state.db.get_sync_state(&project_id) {
        Ok(Some(s)) => s,
        Ok(None) => return ActionResult::err("没有待应用的同步草稿"),
        Err(e) => return ActionResult::err(e),
    };
    let Some(draft_md) = sync_state.draft_md else {
        return ActionResult::err("没有待应用的同步草稿");
    };

    let base_hash = sync_state.draft_base_hash.as_deref().unwrap_or("");
    let current_hash = sha256_text(&project.notes_md);
    if !force_overwrite.unwrap_or(false) && !base_hash.is_empty() && base_hash != current_hash {
        return ActionResult::err("CONFLICT:正文在生成草稿后已被手动修改，请确认是否覆盖应用。");
    }

    let summary = sync_state
        .draft_summary
        .unwrap_or_else(|| "应用项目同步草稿".to_string());
    if !project.notes_md.trim().is_empty() {
        if let Err(e) = state
            .db
            .push_notes_history(&project_id, &project.notes_md, "ai_sync", &summary)
        {
            return ActionResult::err(e);
        }
    }

    let updated = match state.db.update_project(
        &project_id,
        ProjectUpdateInput {
            notes_md: Some(draft_md),
            ..Default::default()
        },
    ) {
        Ok(p) => p,
        Err(e) => return ActionResult::err(e),
    };

    let fp = sync_state.draft_fingerprint.unwrap_or_default();
    let commit = sync_state.draft_commit.unwrap_or_default();
    let now_iso = Utc::now().to_rfc3339();
    if let Err(e) = state
        .db
        .mark_project_synced(&project_id, &fp, &commit, &now_iso)
    {
        return ActionResult::err(e);
    }

    ActionResult::success(updated)
}

#[tauri::command]
async fn project_discard_sync_draft(
    state: State<'_, AppState>,
    project_id: String,
    ignore_current_change: bool,
) -> Result<ActionResult<()>, String> {
    let mut ignore_fp = None;
    if ignore_current_change {
        let sync_state = state.db.get_sync_state(&project_id).ok().flatten();
        if let Some(fp) = sync_state
            .as_ref()
            .and_then(|s| s.draft_fingerprint.clone())
            .filter(|s| !s.is_empty())
        {
            ignore_fp = Some(fp);
        } else if let Ok(Some(project)) = state.db.get_project(&project_id) {
            let loc = project.location.clone();
            let since = sync_state.and_then(|s| {
                if s.last_commit.is_empty() {
                    None
                } else {
                    Some(s.last_commit)
                }
            });
            if let Ok(probe) = tokio::task::spawn_blocking(move || {
                project_scan::probe_project_fingerprint(&loc, since.as_deref())
            })
            .await
            {
                if probe.supported && !probe.fingerprint.is_empty() {
                    ignore_fp = Some(probe.fingerprint);
                }
            }
        }
    }

    match state
        .db
        .discard_sync_draft(&project_id, ignore_fp.as_deref())
    {
        Ok(_) => Ok(ActionResult::empty_ok()),
        Err(e) => Ok(ActionResult::err(e)),
    }
}

#[tauri::command]
fn project_notes_history(
    state: State<'_, AppState>,
    project_id: String,
) -> ActionResult<Vec<ProjectNotesHistoryItem>> {
    match state.db.list_notes_history(&project_id) {
        Ok(list) => ActionResult::success(list),
        Err(e) => ActionResult::err(e),
    }
}

#[tauri::command]
fn project_rollback_notes(
    state: State<'_, AppState>,
    project_id: String,
    history_id: String,
) -> ActionResult<ProjectRecord> {
    let project = match state.db.get_project(&project_id) {
        Ok(Some(p)) => p,
        Ok(None) => return ActionResult::err("项目不存在"),
        Err(e) => return ActionResult::err(e),
    };
    if project.is_deleted {
        return ActionResult::err("回收站项目不支持恢复历史版本");
    }

    let item = match state.db.get_notes_history_item(&project_id, &history_id) {
        Ok(Some(it)) => it,
        Ok(None) => return ActionResult::err("目标历史快照不存在"),
        Err(e) => return ActionResult::err(e),
    };

    if !project.notes_md.trim().is_empty() {
        if let Err(e) = state.db.push_notes_history(
            &project_id,
            &project.notes_md,
            "before_rollback",
            "回滚前自动备份",
        ) {
            return ActionResult::err(e);
        }
    }

    match state.db.update_project(
        &project_id,
        ProjectUpdateInput {
            notes_md: Some(item.notes_md),
            ..Default::default()
        },
    ) {
        Ok(updated) => ActionResult::success(updated),
        Err(e) => ActionResult::err(e),
    }
}

#[tauri::command]
fn updater_get_state(state: State<'_, AppState>) -> UpdateState {
    state.updater.get_state()
}

#[tauri::command]
async fn updater_check(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ActionResult<UpdateState>, String> {
    Ok(state.updater.check_for_updates(&app, false).await)
}

#[tauri::command]
async fn updater_download(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ActionResult<UpdateState>, String> {
    let res = state.updater.download_update(&app).await;
    if res.ok {
        let should_switch_hot = res
            .data
            .as_ref()
            .map(|d| d.update_mode == "hot" && d.is_hot_updated)
            .unwrap_or(false);
        if should_switch_hot {
            if let Some(hot_dir) = state.updater.get_active_renderer_dir() {
                if let Ok(canon_dir) = fs::canonicalize(&hot_dir) {
                    *state.hot_root.write().unwrap() = Some(canon_dir);
                    let ver = res
                        .data
                        .as_ref()
                        .map(|d| d.current_version.as_str())
                        .unwrap_or("hot");
                    state.updater.arm_boot_guard(app.clone());
                    if let Some(win) = app.get_webview_window("main") {
                        if let Ok(url) = hot_protocol_url(ver).parse() {
                            let _ = win.navigate(url);
                        }
                    }
                }
            }
        }
    }
    Ok(res)
}

#[tauri::command]
fn updater_install(app: AppHandle, state: State<'_, AppState>) -> ActionResult<()> {
    state.updater.install_downloaded_update(&app)
}

#[tauri::command]
fn updater_confirm_boot(state: State<'_, AppState>) {
    state.updater.confirm_boot();
}

#[tauri::command]
fn updater_ignore_version(
    app: AppHandle,
    state: State<'_, AppState>,
    version: String,
) -> UpdateState {
    state.updater.ignore_version(&app, &version)
}

#[tauri::command]
fn updater_clear_ignored_version(app: AppHandle, state: State<'_, AppState>) -> UpdateState {
    state.updater.clear_ignored_version(&app)
}

#[tauri::command]
fn updater_open_release_page(
    app: AppHandle,
    state: State<'_, AppState>,
    target_url: Option<String>,
) -> ActionResult<()> {
    state.updater.open_release_page(&app, target_url.as_deref())
}

#[tauri::command]
fn window_minimize(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.minimize();
    }
}

#[tauri::command]
fn window_toggle_maximize(app: AppHandle) -> bool {
    if let Some(win) = app.get_webview_window("main") {
        let is_max = win.is_maximized().unwrap_or(false);
        if is_max {
            let _ = win.unmaximize();
            return false;
        } else {
            let _ = win.maximize();
            return true;
        }
    }
    false
}

#[tauri::command]
fn window_is_maximized(app: AppHandle) -> bool {
    app.get_webview_window("main")
        .and_then(|w| w.is_maximized().ok())
        .unwrap_or(false)
}

fn persist_window_state(win: &tauri::WebviewWindow, state: &AppState) {
    let is_max = win.is_maximized().unwrap_or(false);
    if !is_max {
        if let Ok(size) = win.inner_size() {
            let scale = win.scale_factor().unwrap_or(1.0).max(0.5);
            let lw = (size.width as f64) / scale;
            let lh = (size.height as f64) / scale;
            if lw >= 1024.0 && lh >= 680.0 {
                *state.last_normal_size.lock().unwrap() = (lw, lh);
            }
        }
    }
    let (w, h) = *state.last_normal_size.lock().unwrap();
    state.config.save_window_state(w, h, is_max);
}

#[tauri::command]
fn window_close(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.close();
    }
}

#[tauri::command]
fn window_confirm_close(app: AppHandle, state: State<'_, AppState>) {
    state.closing_confirmed.store(true, Ordering::SeqCst);
    if let Some(win) = app.get_webview_window("main") {
        persist_window_state(&win, &state);
        let _ = win.destroy();
    }
}

#[tauri::command]
fn window_show(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.show();
                let _ = win.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .register_uri_scheme_protocol("vault-asset", |ctx, request| {
            let app = ctx.app_handle();
            let state = app.state::<AppState>();
            let data_dir = state.config.get_data_dir();
            let uri_str = request.uri().to_string();

            if let Some(file_path) = assets::resolve_vault_asset_file_path(&data_dir, &uri_str) {
                if let Ok(bytes) = fs::read(&file_path) {
                    let mime = assets::mime_from_path(&file_path);
                    return tauri::http::Response::builder()
                        .status(200)
                        .header("Content-Type", mime)
                        .header("Access-Control-Allow-Origin", "*")
                        .body(bytes)
                        .unwrap();
                }
            }

            tauri::http::Response::builder()
                .status(404)
                .body(b"Not Found".to_vec())
                .unwrap()
        })
        .register_uri_scheme_protocol("vault-hot", |ctx, request| {
            let app = ctx.app_handle();
            let state = app.state::<AppState>();
            let root_opt = state.hot_root.read().unwrap().clone();

            if let Some(root) = root_opt {
                if let Some(file_path) = resolve_hot_protocol_file(&root, request.uri().path()) {
                    if let Ok(bytes) = fs::read(&file_path) {
                        let mime = static_mime(&file_path);
                        return tauri::http::Response::builder()
                            .status(200)
                            .header("Content-Type", mime)
                            .header("Cache-Control", "no-store")
                            .header("Access-Control-Allow-Origin", "*")
                            .body(bytes)
                            .unwrap();
                    }
                }
            }

            tauri::http::Response::builder()
                .status(404)
                .body(b"Not Found".to_vec())
                .unwrap()
        })
        .setup(|app| {
            let app_data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("获取应用数据目录失败: {e}"))?;
            let config = Arc::new(ConfigService::new(app_data_dir.clone()));
            let data_dir = config.get_data_dir();
            let db = Arc::new(VaultDatabase::open(&data_dir)?);
            let ai = Arc::new(AiService::new());
            let shell_ver = app.package_info().version.to_string();
            let updater = Arc::new(AppUpdaterService::new(
                app_data_dir,
                shell_ver,
                Arc::clone(&config),
            ));

            let win_cfg = config.get_window_state();
            let mut initial_hot_root: Option<PathBuf> = None;
            let mut has_hot_boot = false;
            let initial_url = if !cfg!(debug_assertions) {
                if let Some(hot_dir) = updater.get_active_renderer_dir() {
                    if let Ok(canon_dir) = fs::canonicalize(&hot_dir) {
                        initial_hot_root = Some(canon_dir);
                        has_hot_boot = true;
                        hot_webview_url(&updater.get_state().current_version)
                    } else {
                        WebviewUrl::App("index.html".into())
                    }
                } else {
                    WebviewUrl::App("index.html".into())
                }
            } else {
                WebviewUrl::App("index.html".into())
            };

            app.manage(AppState {
                config: Arc::clone(&config),
                db,
                ai,
                updater: Arc::clone(&updater),
                hot_root: RwLock::new(initial_hot_root),
                closing_confirmed: AtomicBool::new(false),
                last_normal_size: Mutex::new((win_cfg.width, win_cfg.height)),
            });

            let theme_str = config.get_settings().theme;
            let tauri_theme = match theme_str.as_str() {
                "dark" => Some(tauri::Theme::Dark),
                "light" => Some(tauri::Theme::Light),
                _ => None,
            };

            let mut win_builder = WebviewWindowBuilder::new(app, "main", initial_url)
                .title("项目档案库")
                .inner_size(win_cfg.width, win_cfg.height)
                .min_inner_size(1024.0, 680.0)
                .center()
                .visible(false)
                .theme(tauri_theme);

            if win_cfg.maximized {
                win_builder = win_builder.maximized(true);
            }

            #[cfg(target_os = "macos")]
            {
                win_builder = win_builder
                    .decorations(true)
                    .title_bar_style(tauri::TitleBarStyle::Overlay)
                    .hidden_title(true);
            }

            #[cfg(not(target_os = "macos"))]
            {
                win_builder = win_builder.decorations(false);
            }

            let win = win_builder.build()?;

            let last_max = Arc::new(Mutex::new(win.is_maximized().unwrap_or(false)));
            let win_evt = win.clone();
            let last_max_evt = Arc::clone(&last_max);
            let app_evt = app.handle().clone();
            win.on_window_event(move |event| match event {
                tauri::WindowEvent::Resized(_) => {
                    if let Ok(curr) = win_evt.is_maximized() {
                        let mut guard = last_max_evt.lock().unwrap();
                        if *guard != curr {
                            *guard = curr;
                            let _ = win_evt.emit("window:maximized-changed", curr);
                        }
                        if !curr {
                            if let Ok(size) = win_evt.inner_size() {
                                let scale = win_evt.scale_factor().unwrap_or(1.0).max(0.5);
                                let lw = (size.width as f64) / scale;
                                let lh = (size.height as f64) / scale;
                                if lw >= 1024.0 && lh >= 680.0 {
                                    let st = app_evt.state::<AppState>();
                                    *st.last_normal_size.lock().unwrap() = (lw, lh);
                                }
                            }
                        }
                    }
                }
                tauri::WindowEvent::Focused(true) => {
                    if !cfg!(debug_assertions) {
                        let st = app_evt.state::<AppState>();
                        if st
                            .updater
                            .should_run_auto_check(std::time::Duration::from_secs(600))
                        {
                            let updater_focus = Arc::clone(&st.updater);
                            let handle_focus = app_evt.clone();
                            tauri::async_runtime::spawn(async move {
                                let _ = updater_focus.check_for_updates(&handle_focus, true).await;
                            });
                        }
                    }
                }
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    let st = app_evt.state::<AppState>();
                    persist_window_state(&win_evt, &st);
                    if !st.closing_confirmed.load(Ordering::SeqCst) {
                        api.prevent_close();
                        let _ = win_evt.emit("window:close-requested", ());
                        let win_fb = win_evt.clone();
                        let app_fb = app_evt.clone();
                        tauri::async_runtime::spawn(async move {
                            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                            let st_fb = app_fb.state::<AppState>();
                            if !st_fb.closing_confirmed.swap(true, Ordering::SeqCst) {
                                let _ = win_fb.destroy();
                            }
                        });
                    }
                }
                _ => {}
            });

            if has_hot_boot {
                updater.arm_boot_guard(app.handle().clone());
            }

            // 兜底显示定时器：防止极端异常下主窗口长时间不可见
            let win_fallback = win.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                if let Ok(false) = win_fallback.is_visible() {
                    let _ = win_fallback.show();
                }
            });

            let handle = app.handle().clone();
            let updater_bg = Arc::clone(&updater);
            if !cfg!(debug_assertions) {
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
                    let first = updater_bg.check_for_updates(&handle, true).await;
                    if !first.ok {
                        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                        if updater_bg.should_run_auto_check(std::time::Duration::from_secs(0)) {
                            let _ = updater_bg.check_for_updates(&handle, true).await;
                        }
                    }
                    // 常驻后台每 30 分钟主动静默检测一次新版本（结合 25 分钟冷却避让刚聚焦触发）
                    let mut ticker = tokio::time::interval(std::time::Duration::from_secs(1800));
                    ticker.tick().await;
                    loop {
                        ticker.tick().await;
                        if updater_bg.should_run_auto_check(std::time::Duration::from_secs(1500)) {
                            let _ = updater_bg.check_for_updates(&handle, true).await;
                        }
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            projects_list,
            projects_get,
            projects_create,
            projects_update,
            projects_toggle_pin,
            projects_soft_delete,
            projects_restore,
            projects_hard_delete,
            projects_empty_trash,
            projects_stats,
            projects_dashboard,
            system_select_directory,
            system_select_file,
            system_check_path,
            system_open_location,
            system_open_data_dir,
            assets_save_image,
            assets_scan_orphans,
            assets_cleanup_orphans,
            backup_export_zip,
            backup_import_zip,
            export_markdown,
            export_html,
            settings_get,
            settings_set_theme,
            settings_change_data_dir,
            settings_save_ai_config,
            settings_save_ai_sync_config,
            ai_test_connection,
            ai_optimize,
            ai_cancel,
            project_check_sync,
            project_sync_notes,
            project_apply_sync_draft,
            project_discard_sync_draft,
            project_notes_history,
            project_rollback_notes,
            updater_get_state,
            updater_check,
            updater_download,
            updater_install,
            updater_confirm_boot,
            updater_ignore_version,
            updater_clear_ignored_version,
            updater_open_release_page,
            window_minimize,
            window_toggle_maximize,
            window_is_maximized,
            window_close,
            window_confirm_close,
            window_show,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn test_resolve_hot_protocol_file_and_mime() {
        let base = std::env::temp_dir().join(format!("vault_hot_proto_{}", Uuid::new_v4()));
        fs::create_dir_all(base.join("assets")).unwrap();
        fs::write(base.join("index.html"), b"<html>ok</html>").unwrap();
        fs::write(base.join("assets").join("app.js"), b"console.log(1)").unwrap();
        fs::write(base.join("secret.txt"), b"nope").unwrap();

        let root_file = resolve_hot_protocol_file(&base, "/").unwrap();
        assert_eq!(root_file.file_name().unwrap(), "index.html");
        assert_eq!(static_mime(&root_file), "text/html; charset=utf-8");

        let js_file = resolve_hot_protocol_file(&base, "/assets/app.js?v=2.4.0").unwrap();
        assert_eq!(js_file.file_name().unwrap(), "app.js");
        assert_eq!(static_mime(&js_file), "application/javascript; charset=utf-8");

        assert!(resolve_hot_protocol_file(&base, "/../secret.txt").is_none());
        assert!(resolve_hot_protocol_file(&base, "/assets/missing.js").is_none());

        let _ = fs::remove_dir_all(&base);
    }
}
