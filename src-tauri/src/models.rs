use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtraLink {
    pub id: String,
    pub label: String,
    pub url: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRecord {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub project_type: String,
    pub status: String,
    pub description: String,
    pub location: String,
    pub extra_links: Vec<ExtraLink>,
    pub tags: Vec<String>,
    pub notes_md: String,
    pub notes_html: String,
    pub notes_text: String,
    pub is_pinned: bool,
    pub is_deleted: bool,
    pub deleted_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCreateInput {
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub project_type: Option<String>,
    pub status: Option<String>,
    pub description: Option<String>,
    pub location: Option<String>,
    pub extra_links: Option<Vec<ExtraLink>>,
    pub tags: Option<Vec<String>>,
    pub notes_md: Option<String>,
    pub notes_html: Option<String>,
    pub is_pinned: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectUpdateInput {
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub project_type: Option<String>,
    pub status: Option<String>,
    pub description: Option<String>,
    pub location: Option<String>,
    pub extra_links: Option<Vec<ExtraLink>>,
    pub tags: Option<Vec<String>>,
    pub notes_md: Option<String>,
    pub notes_html: Option<String>,
    pub is_pinned: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFilter {
    pub scope: String,
    pub status: Option<String>,
    pub tag: Option<String>,
    pub keyword: Option<String>,
    pub sort_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagCount {
    pub name: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectStats {
    pub all: usize,
    pub pinned: usize,
    pub work: usize,
    pub personal: usize,
    pub trash: usize,
    pub by_status: HashMap<String, usize>,
    pub tags: Vec<TagCount>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiPublicConfig {
    pub base_url: String,
    pub model: String,
    pub has_api_key: bool,
    pub api_key_masked: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConfigUpdateInput {
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiProjectContext {
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub project_type: Option<String>,
    pub status: Option<String>,
    pub description: Option<String>,
    pub location: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiOptimizeInput {
    pub request_id: String,
    pub mode: String,
    pub scope: String,
    #[serde(alias = "contentHtml")]
    pub content_md: String,
    pub custom_instruction: Option<String>,
    pub project_context: Option<AiProjectContext>,
    pub fast_mode: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStreamProgress {
    pub request_id: String,
    pub stage: String,
    pub thinking_chars: usize,
    pub content_chars: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiUsage {
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiOptimizeResult {
    pub markdown: String,
    pub model: String,
    pub protected_secret_count: Option<usize>,
    pub usage: Option<AiUsage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiTestReply {
    pub model: String,
    pub reply: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiAutoSyncConfig {
    #[serde(default = "default_true")]
    pub detect_on_open: bool,
    #[serde(default = "default_auto_mode")]
    pub auto_mode: String,
    #[serde(default = "default_cooldown_minutes")]
    pub cooldown_minutes: u32,
}

fn default_true() -> bool {
    true
}

fn default_auto_mode() -> String {
    "manual".to_string()
}

fn default_cooldown_minutes() -> u32 {
    30
}

impl Default for AiAutoSyncConfig {
    fn default() -> Self {
        Self {
            detect_on_open: true,
            auto_mode: "manual".to_string(),
            cooldown_minutes: 30,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSyncDraft {
    pub markdown: String,
    pub summary: String,
    pub scanned_files: Vec<String>,
    pub created_at: String,
    pub has_conflict: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSyncCheckResult {
    pub supported: bool,
    pub reason: Option<String>,
    pub has_changes: bool,
    pub never_synced: bool,
    pub is_git_repo: bool,
    pub git_branch: Option<String>,
    pub git_head_short: Option<String>,
    pub new_commits_count: usize,
    pub recent_commits: Vec<String>,
    pub scanned_files: Vec<String>,
    pub current_fingerprint: String,
    pub last_synced_at: Option<String>,
    pub cooldown_remaining_secs: u64,
    pub draft: Option<ProjectSyncDraft>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSyncRunInput {
    pub project_id: String,
    pub request_id: String,
    pub trigger: String,
    pub fast_mode: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSyncRunResult {
    pub markdown: String,
    pub summary: String,
    pub scanned_files: Vec<String>,
    pub model: String,
    pub protected_secret_count: Option<usize>,
    pub usage: Option<AiUsage>,
    pub applied: bool,
    pub conflict_downgraded: bool,
    pub project: Option<ProjectRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectNotesHistoryItem {
    pub id: String,
    pub project_id: String,
    pub notes_md: String,
    pub source: String,
    pub summary: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub data_dir: String,
    pub default_data_dir: String,
    pub theme: String,
    pub ai: AiPublicConfig,
    pub ai_sync: AiAutoSyncConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathCheckResult {
    pub kind: String,
    pub exists: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_directory: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionResult<T> {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canceled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
}

impl<T> ActionResult<T> {
    pub fn success(data: T) -> Self {
        Self {
            ok: true,
            canceled: None,
            message: None,
            data: Some(data),
        }
    }

    pub fn empty_ok() -> Self {
        Self {
            ok: true,
            canceled: None,
            message: None,
            data: None,
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            ok: false,
            canceled: None,
            message: Some(msg.into()),
            data: None,
        }
    }

    pub fn canceled_with(msg: Option<String>) -> Self {
        Self {
            ok: false,
            canceled: Some(true),
            message: msg,
            data: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePathPayload {
    pub file_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportCountPayload {
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrphanAssetsScanResult {
    pub total_files: usize,
    pub orphan_count: usize,
    pub orphan_bytes: u64,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrphanAssetsCleanupResult {
    pub deleted_count: usize,
    pub freed_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveImageInput {
    pub data_base64: String,
    pub mime_type: String,
    pub original_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardTrendPoint {
    pub date: String,
    pub label: String,
    pub active_count: usize,
    pub created_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardPendingTask {
    pub project_id: String,
    pub project_name: String,
    pub project_type: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardRecentProject {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub project_type: String,
    pub status: String,
    pub location: String,
    pub word_count: usize,
    pub is_pinned: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardIncompleteProject {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub project_type: String,
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardData {
    pub total: usize,
    pub work_count: usize,
    pub personal_count: usize,
    pub pinned_count: usize,
    pub trash_count: usize,
    pub updated_last_7_days: usize,
    pub total_words: usize,
    pub avg_words: usize,
    pub total_images: usize,
    pub total_links: usize,
    pub complete_count: usize,
    pub completeness_rate: usize,
    pub todo_done: usize,
    pub todo_pending: usize,
    pub by_status: HashMap<String, usize>,
    pub tags: Vec<TagCount>,
    pub trend_14_days: Vec<DashboardTrendPoint>,
    pub recent_projects: Vec<DashboardRecentProject>,
    pub pending_tasks: Vec<DashboardPendingTask>,
    pub incomplete_projects: Vec<DashboardIncompleteProject>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotUpdateManifest {
    pub version: String,
    pub min_shell_version: String,
    pub asset_name: String,
    pub sha256: String,
    pub size: u64,
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallerAssetInfo {
    pub asset_name: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallerManifest {
    pub version: String,
    pub assets: HashMap<String, InstallerAssetInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    pub status: String,
    pub current_version: String,
    pub shell_version: String,
    pub latest_version: String,
    pub update_mode: String,
    pub hot_asset_size: u64,
    pub ignored_version: String,
    pub is_hot_updated: bool,
    pub release_notes: String,
    pub release_url: String,
    pub progress: u8,
    pub transferred: u64,
    pub total: u64,
    pub bytes_per_second: u64,
    pub can_auto_install: bool,
    pub is_portable: bool,
    pub platform: String,
    pub message: String,
}
