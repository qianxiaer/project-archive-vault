pub mod ai;
pub mod assets;
pub mod backup;
pub mod config;
pub mod db;
pub mod models;
pub mod system;
pub mod updater;

use crate::ai::AiService;
use crate::config::ConfigService;
use crate::db::VaultDatabase;
use crate::models::{
    ActionResult, AiConfigUpdateInput, AiOptimizeInput, AiOptimizeResult, AiTestReply, AppSettings,
    DashboardData, FilePathPayload, ImportCountPayload, OrphanAssetsCleanupResult,
    OrphanAssetsScanResult, PathCheckResult, ProjectCreateInput, ProjectFilter, ProjectRecord,
    ProjectStats, ProjectUpdateInput, SaveImageInput, UpdateState,
};
use crate::updater::AppUpdaterService;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

pub struct HotDirServer {
    pub port: u16,
    pub root: Arc<RwLock<PathBuf>>,
}

pub struct AppState {
    pub config: Arc<ConfigService>,
    pub db: Arc<VaultDatabase>,
    pub ai: Arc<AiService>,
    pub updater: Arc<AppUpdaterService>,
    pub hot_server: Mutex<Option<HotDirServer>>,
    pub closing_confirmed: AtomicBool,
    pub last_normal_size: Mutex<(f64, f64)>,
}

fn static_mime(path: &Path) -> &'static str {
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

fn spawn_hot_dir_server(canon_root: PathBuf) -> Result<HotDirServer, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("绑定本地热更端口失败: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("获取热更端口失败: {e}"))?
        .port();
    let shared_root = Arc::new(RwLock::new(canon_root));
    let root_for_accept = Arc::clone(&shared_root);

    std::thread::spawn(move || {
        for stream_res in listener.incoming() {
            let Ok(mut stream) = stream_res else {
                break;
            };
            let root_ref = Arc::clone(&root_for_accept);
            std::thread::spawn(move || {
                let root = root_ref.read().unwrap().clone();
                let mut buf = [0u8; 4096];
                let Ok(n) = stream.read(&mut buf) else {
                    return;
                };
                let req_str = String::from_utf8_lossy(&buf[..n]);
                let raw_path = req_str
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let clean_rel = raw_path
                    .split('?')
                    .next()
                    .unwrap_or("/")
                    .trim_start_matches('/');
                let rel = if clean_rel.is_empty() {
                    "index.html"
                } else {
                    clean_rel
                };

                let target = if rel.contains("..") {
                    root.join("index.html")
                } else {
                    let candidate = root.join(rel);
                    if candidate.exists() && candidate.is_file() {
                        candidate
                    } else {
                        root.join("index.html")
                    }
                };

                let Ok(canon_target) = fs::canonicalize(&target) else {
                    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                    return;
                };
                if !canon_target.starts_with(&root) {
                    let _ = stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
                    return;
                }

                match fs::read(&canon_target) {
                    Ok(body) => {
                        let mime = static_mime(&canon_target);
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(header.as_bytes());
                        let _ = stream.write_all(&body);
                    }
                    Err(_) => {
                        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                    }
                }
            });
        }
    });

    Ok(HotDirServer {
        port,
        root: shared_root,
    })
}

/// 复用单端口静态服务：首次热更启动监听，同进程再次热更仅原子切换根目录
pub fn ensure_hot_dir_server(
    slot: &Mutex<Option<HotDirServer>>,
    root_dir: PathBuf,
) -> Result<u16, String> {
    let canon_root =
        fs::canonicalize(&root_dir).map_err(|e| format!("解析热更目录失败: {e}"))?;
    let mut guard = slot.lock().unwrap();
    if let Some(srv) = guard.as_ref() {
        *srv.root.write().unwrap() = canon_root;
        return Ok(srv.port);
    }
    let srv = spawn_hot_dir_server(canon_root)?;
    let port = srv.port;
    *guard = Some(srv);
    Ok(port)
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
                if let Ok(port) = ensure_hot_dir_server(&state.hot_server, hot_dir) {
                    let ver = res
                        .data
                        .as_ref()
                        .map(|d| d.current_version.as_str())
                        .unwrap_or("hot");
                    state.updater.arm_boot_guard(app.clone());
                    if let Some(win) = app.get_webview_window("main") {
                        if let Ok(url) =
                            format!("http://127.0.0.1:{port}/index.html?v={ver}").parse()
                        {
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
            let hot_server_slot: Mutex<Option<HotDirServer>> = Mutex::new(None);
            let mut has_hot_boot = false;
            let initial_url = if !cfg!(debug_assertions) {
                if let Some(hot_dir) = updater.get_active_renderer_dir() {
                    if let Ok(port) = ensure_hot_dir_server(&hot_server_slot, hot_dir) {
                        has_hot_boot = true;
                        WebviewUrl::External(
                            format!("http://127.0.0.1:{port}/index.html").parse().unwrap(),
                        )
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
                hot_server: hot_server_slot,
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
            ai_test_connection,
            ai_optimize,
            ai_cancel,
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
