use crate::models::{AiAutoSyncConfig, AiConfigUpdateInput, AiPublicConfig, AppSettings};
use keyring::Entry;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const DEFAULT_MINIMAX_BASE_URL: &str = "https://api.minimaxi.com/v1";
pub const DEFAULT_MINIMAX_MODEL: &str = "MiniMax-M3.1-Flash";
const KEYRING_SERVICE: &str = "com.antigravity.project-archive-vault";
const KEYRING_USER: &str = "minimax_api_key";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct StoredAiConfig {
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    api_key_plain: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowStateConfig {
    pub width: f64,
    pub height: f64,
    pub maximized: bool,
}

impl Default for WindowStateConfig {
    fn default() -> Self {
        Self {
            width: 1360.0,
            height: 860.0,
            maximized: false,
        }
    }
}

fn clamp_window_width(w: f64) -> f64 {
    if !w.is_finite() {
        1360.0
    } else {
        w.clamp(1024.0, 3840.0)
    }
}

fn clamp_window_height(h: f64) -> f64 {
    if !h.is_finite() {
        860.0
    } else {
        h.clamp(680.0, 2160.0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredConfig {
    data_dir: String,
    theme: String,
    #[serde(default)]
    ignored_update_version: String,
    #[serde(default)]
    ai: StoredAiConfig,
    #[serde(default)]
    ai_sync: AiAutoSyncConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    window_state: Option<WindowStateConfig>,
}

#[derive(Debug, Clone)]
pub struct AiRuntimeConfig {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

fn mask_api_key(key: &str) -> String {
    let clean = key.trim();
    if clean.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = clean.chars().collect();
    if chars.len() <= 8 {
        return "****".to_string();
    }
    let prefix: String = chars[..4].iter().collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}****{suffix}")
}

fn normalize_ai_stored(raw: Option<StoredAiConfig>) -> StoredAiConfig {
    let r = raw.unwrap_or_default();
    let base_url = if r.base_url.trim().is_empty() {
        DEFAULT_MINIMAX_BASE_URL.to_string()
    } else {
        r.base_url.trim().to_string()
    };
    let model = if r.model.trim().is_empty() {
        DEFAULT_MINIMAX_MODEL.to_string()
    } else {
        r.model.trim().to_string()
    };
    StoredAiConfig {
        base_url,
        model,
        api_key_plain: r.api_key_plain.filter(|k| !k.trim().is_empty()),
    }
}

pub fn normalize_ai_sync(raw: AiAutoSyncConfig) -> AiAutoSyncConfig {
    let auto_mode = match raw.auto_mode.trim() {
        "draft" => "draft".to_string(),
        "apply" => "apply".to_string(),
        _ => "manual".to_string(),
    };
    let cooldown_minutes = if raw.cooldown_minutes == 0 {
        30
    } else {
        raw.cooldown_minutes.clamp(5, 1440)
    };
    AiAutoSyncConfig {
        detect_on_open: raw.detect_on_open,
        auto_mode,
        cooldown_minutes,
    }
}

fn copy_dir_files(src: &Path, dst: &Path) -> Result<(), String> {
    if !src.exists() {
        return Ok(());
    }
    fs::create_dir_all(dst).map_err(|e| format!("创建目标目录失败: {e}"))?;
    let entries = fs::read_dir(src).map_err(|e| format!("读取目录失败: {e}"))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if let Some(name) = path.file_name() {
                fs::copy(&path, dst.join(name)).map_err(|e| format!("复制文件失败: {e}"))?;
            }
        }
    }
    Ok(())
}

pub struct ConfigService {
    config_path: PathBuf,
    default_data_dir: PathBuf,
    use_keyring: bool,
    inner: Mutex<StoredConfig>,
}

impl ConfigService {
    pub fn new(app_data_dir: PathBuf) -> Self {
        Self::with_options(app_data_dir, true)
    }

    pub fn with_options(app_data_dir: PathBuf, use_keyring: bool) -> Self {
        let config_path = app_data_dir.join("vault-config.json");
        let mut default_data_dir = app_data_dir.join("vault-data");
        let mut inherited_theme = "light".to_string();
        let mut inherited_ignored = String::new();
        let mut inherited_ai = normalize_ai_stored(None);

        // 若新目录尚无配置，检测旧 Electron 版本数据目录并自动无缝沿用
        if !config_path.exists() {
            if let Some(roaming) = dirs::config_dir() {
                let legacy_root = roaming.join("project-archive-vault");
                let legacy_cfg = legacy_root.join("vault-config.json");
                let legacy_db = legacy_root.join("vault-data").join("archive.db");
                if legacy_cfg.exists() {
                    if let Ok(raw) = fs::read_to_string(&legacy_cfg) {
                        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&raw) {
                            if let Some(dir) = parsed.get("dataDir").and_then(|v| v.as_str()) {
                                if !dir.trim().is_empty() && Path::new(dir).exists() {
                                    default_data_dir = PathBuf::from(dir);
                                }
                            }
                            if let Some(t) = parsed.get("theme").and_then(|v| v.as_str()) {
                                if matches!(t, "light" | "dark" | "system") {
                                    inherited_theme = t.to_string();
                                }
                            }
                            if let Some(ig) =
                                parsed.get("ignoredUpdateVersion").and_then(|v| v.as_str())
                            {
                                inherited_ignored = ig.trim().to_string();
                            }
                            if let Some(ai_val) = parsed.get("ai") {
                                let base_url = ai_val
                                    .get("baseUrl")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                let model = ai_val
                                    .get("model")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                inherited_ai = normalize_ai_stored(Some(StoredAiConfig {
                                    base_url,
                                    model,
                                    api_key_plain: None,
                                }));
                            }
                        }
                    }
                } else if legacy_db.exists() {
                    default_data_dir = legacy_root.join("vault-data");
                }
            }
        }

        let cfg = Self::load_from_disk(
            &config_path,
            &default_data_dir,
            inherited_theme,
            inherited_ignored,
            inherited_ai,
        );
        let _ = Self::ensure_data_dirs(Path::new(&cfg.data_dir));

        Self {
            config_path,
            default_data_dir,
            use_keyring,
            inner: Mutex::new(cfg),
        }
    }

    fn load_from_disk(
        config_path: &Path,
        default_data_dir: &Path,
        fallback_theme: String,
        fallback_ignored: String,
        fallback_ai: StoredAiConfig,
    ) -> StoredConfig {
        if let Ok(raw) = fs::read_to_string(config_path) {
            if let Ok(parsed) = serde_json::from_str::<StoredConfig>(&raw) {
                let data_dir = if parsed.data_dir.trim().is_empty() {
                    default_data_dir.to_string_lossy().to_string()
                } else {
                    parsed.data_dir
                };
                let theme = if matches!(parsed.theme.as_str(), "light" | "dark" | "system") {
                    parsed.theme
                } else {
                    fallback_theme
                };
                return StoredConfig {
                    data_dir,
                    theme,
                    ignored_update_version: parsed.ignored_update_version.trim().to_string(),
                    ai: normalize_ai_stored(Some(parsed.ai)),
                    ai_sync: normalize_ai_sync(parsed.ai_sync),
                    window_state: parsed.window_state.map(|ws| WindowStateConfig {
                        width: clamp_window_width(ws.width),
                        height: clamp_window_height(ws.height),
                        maximized: ws.maximized,
                    }),
                };
            }
        }

        let initial = StoredConfig {
            data_dir: default_data_dir.to_string_lossy().to_string(),
            theme: fallback_theme,
            ignored_update_version: fallback_ignored,
            ai: fallback_ai,
            ai_sync: AiAutoSyncConfig::default(),
            window_state: None,
        };
        let _ = Self::save_to_disk(config_path, &initial);
        initial
    }

    fn save_to_disk(config_path: &Path, cfg: &StoredConfig) -> Result<(), String> {
        if let Some(parent) = config_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
        }
        let tmp = PathBuf::from(format!("{}.tmp", config_path.to_string_lossy()));
        let content =
            serde_json::to_string_pretty(cfg).map_err(|e| format!("序列化配置失败: {e}"))?;
        fs::write(&tmp, content).map_err(|e| format!("写入配置临时文件失败: {e}"))?;
        fs::rename(&tmp, config_path).map_err(|e| format!("保存配置文件失败: {e}"))?;
        Ok(())
    }

    pub fn ensure_data_dirs(dir: &Path) -> Result<(), String> {
        fs::create_dir_all(dir).map_err(|e| format!("创建数据目录失败: {e}"))?;
        fs::create_dir_all(dir.join("attachments"))
            .map_err(|e| format!("创建附件目录失败: {e}"))?;
        Ok(())
    }

    pub fn get_data_dir(&self) -> PathBuf {
        let guard = self.inner.lock().unwrap();
        let path = PathBuf::from(&guard.data_dir);
        let _ = Self::ensure_data_dirs(&path);
        path
    }

    pub fn get_ignored_update_version(&self) -> String {
        let guard = self.inner.lock().unwrap();
        guard.ignored_update_version.trim().to_string()
    }

    pub fn set_ignored_update_version(&self, version: &str) -> String {
        let clean = version.trim().trim_start_matches(['v', 'V']).to_string();
        let mut guard = self.inner.lock().unwrap();
        guard.ignored_update_version = clean.clone();
        let _ = Self::save_to_disk(&self.config_path, &guard);
        clean
    }

    fn read_api_key(&self, cfg: &StoredConfig) -> String {
        if self.use_keyring {
            if let Ok(entry) = Entry::new(KEYRING_SERVICE, KEYRING_USER) {
                if let Ok(secret) = entry.get_password() {
                    if !secret.trim().is_empty() {
                        return secret.trim().to_string();
                    }
                }
            }
        }
        cfg.ai
            .api_key_plain
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_string()
    }

    fn write_api_key(&self, ai_cfg: &mut StoredAiConfig, new_key: &str) {
        let clean = new_key.trim();
        if clean.is_empty() {
            if self.use_keyring {
                if let Ok(entry) = Entry::new(KEYRING_SERVICE, KEYRING_USER) {
                    let _ = entry.delete_credential();
                }
            }
            ai_cfg.api_key_plain = None;
            return;
        }

        let mut stored_in_keyring = false;
        if self.use_keyring {
            if let Ok(entry) = Entry::new(KEYRING_SERVICE, KEYRING_USER) {
                if entry.set_password(clean).is_ok() {
                    stored_in_keyring = true;
                }
            }
        }
        if stored_in_keyring {
            ai_cfg.api_key_plain = None;
        } else {
            ai_cfg.api_key_plain = Some(clean.to_string());
        }
    }

    pub fn get_ai_runtime_config(&self) -> AiRuntimeConfig {
        let guard = self.inner.lock().unwrap();
        let api_key = self.read_api_key(&guard);
        AiRuntimeConfig {
            base_url: guard.ai.base_url.clone(),
            model: guard.ai.model.clone(),
            api_key,
        }
    }

    fn build_settings_from_guard(&self, guard: &StoredConfig) -> AppSettings {
        let api_key = self.read_api_key(guard);
        AppSettings {
            data_dir: guard.data_dir.clone(),
            default_data_dir: self.default_data_dir.to_string_lossy().to_string(),
            theme: guard.theme.clone(),
            ai: AiPublicConfig {
                base_url: guard.ai.base_url.clone(),
                model: guard.ai.model.clone(),
                has_api_key: !api_key.is_empty(),
                api_key_masked: mask_api_key(&api_key),
            },
            ai_sync: guard.ai_sync.clone(),
        }
    }

    pub fn get_ai_sync_config(&self) -> AiAutoSyncConfig {
        let guard = self.inner.lock().unwrap();
        guard.ai_sync.clone()
    }

    pub fn save_ai_sync_config(&self, input: AiAutoSyncConfig) -> Result<AppSettings, String> {
        let mut guard = self.inner.lock().unwrap();
        guard.ai_sync = normalize_ai_sync(input);
        Self::save_to_disk(&self.config_path, &guard)?;
        Ok(self.build_settings_from_guard(&guard))
    }

    pub fn get_settings(&self) -> AppSettings {
        let guard = self.inner.lock().unwrap();
        self.build_settings_from_guard(&guard)
    }

    pub fn set_theme(&self, theme: &str) -> AppSettings {
        let valid = match theme {
            "dark" => "dark",
            "system" => "system",
            _ => "light",
        };
        let mut guard = self.inner.lock().unwrap();
        guard.theme = valid.to_string();
        let _ = Self::save_to_disk(&self.config_path, &guard);
        self.build_settings_from_guard(&guard)
    }

    pub fn save_ai_config(&self, input: AiConfigUpdateInput) -> Result<AppSettings, String> {
        let base_url = input.base_url.trim().to_string();
        let model = input.model.trim().to_string();
        if base_url.is_empty() || !base_url.starts_with("http://") && !base_url.starts_with("https://") {
            return Err("API Base URL 必须以 http:// 或 https:// 开头".to_string());
        }
        if model.is_empty() {
            return Err("模型名称不能为空".to_string());
        }

        let mut guard = self.inner.lock().unwrap();
        guard.ai.base_url = base_url;
        guard.ai.model = model;
        if let Some(key) = input.api_key {
            self.write_api_key(&mut guard.ai, &key);
        }
        Self::save_to_disk(&self.config_path, &guard)?;
        Ok(self.build_settings_from_guard(&guard))
    }

    pub fn change_data_dir(
        &self,
        new_dir_raw: &str,
        migrate_existing: bool,
    ) -> Result<AppSettings, String> {
        let trimmed = new_dir_raw.trim();
        if trimmed.is_empty() {
            return Err("目标目录不能为空".to_string());
        }
        let new_dir = fs::canonicalize(trimmed).unwrap_or_else(|_| PathBuf::from(trimmed));
        let mut guard = self.inner.lock().unwrap();
        let old_dir = PathBuf::from(&guard.data_dir);

        if new_dir.to_string_lossy().to_lowercase() == old_dir.to_string_lossy().to_lowercase() {
            return Err("目标目录与当前数据目录相同".to_string());
        }
        if new_dir.starts_with(&old_dir) && new_dir != old_dir {
            return Err("不能将新目录设置在当前数据目录内部".to_string());
        }

        Self::ensure_data_dirs(&new_dir)?;

        if migrate_existing {
            let old_db = old_dir.join("archive.db");
            let new_db = new_dir.join("archive.db");
            if old_db.exists() {
                let _ = fs::remove_file(new_dir.join("archive.db-wal"));
                let _ = fs::remove_file(new_dir.join("archive.db-shm"));
                fs::copy(&old_db, &new_db).map_err(|e| format!("迁移数据库失败: {e}"))?;
            }
            copy_dir_files(&old_dir.join("attachments"), &new_dir.join("attachments"))?;
        }

        guard.data_dir = new_dir.to_string_lossy().to_string();
        Self::save_to_disk(&self.config_path, &guard)?;
        Ok(self.build_settings_from_guard(&guard))
    }

    pub fn get_window_state(&self) -> WindowStateConfig {
        let guard = self.inner.lock().unwrap();
        match &guard.window_state {
            Some(ws) => WindowStateConfig {
                width: clamp_window_width(ws.width),
                height: clamp_window_height(ws.height),
                maximized: ws.maximized,
            },
            None => WindowStateConfig::default(),
        }
    }

    pub fn save_window_state(&self, width: f64, height: f64, maximized: bool) {
        let mut guard = self.inner.lock().unwrap();
        let prev = guard.window_state.clone().unwrap_or_default();
        let next_w = if width.is_finite() && width >= 1024.0 {
            clamp_window_width(width)
        } else {
            clamp_window_width(prev.width)
        };
        let next_h = if height.is_finite() && height >= 680.0 {
            clamp_window_height(height)
        } else {
            clamp_window_height(prev.height)
        };
        guard.window_state = Some(WindowStateConfig {
            width: next_w,
            height: next_h,
            maximized,
        });
        let _ = Self::save_to_disk(&self.config_path, &guard);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn test_window_state_persistence_and_clamp() {
        let dir = std::env::temp_dir().join(format!("vault_cfg_test_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let svc = ConfigService::with_options(dir.clone(), false);

        let def_ws = svc.get_window_state();
        assert_eq!(def_ws.width, 1360.0);
        assert_eq!(def_ws.height, 860.0);
        assert!(!def_ws.maximized);

        svc.save_window_state(1520.0, 920.0, true);
        let reloaded = ConfigService::with_options(dir.clone(), false);
        let ws = reloaded.get_window_state();
        assert_eq!(ws.width, 1520.0);
        assert_eq!(ws.height, 920.0);
        assert!(ws.maximized);

        reloaded.save_window_state(200.0, 99999.0, false);
        let clamped = reloaded.get_window_state();
        assert_eq!(clamped.width, 1520.0);
        assert_eq!(clamped.height, 2160.0);
        assert!(!clamped.maximized);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_ai_sync_config_persistence_and_clamp() {
        let dir = std::env::temp_dir().join(format!("vault_cfg_sync_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let svc = ConfigService::with_options(dir.clone(), false);

        let def_sync = svc.get_ai_sync_config();
        assert!(def_sync.detect_on_open);
        assert_eq!(def_sync.auto_mode, "manual");
        assert_eq!(def_sync.cooldown_minutes, 30);

        let updated = svc
            .save_ai_sync_config(AiAutoSyncConfig {
                detect_on_open: false,
                auto_mode: "invalid_mode".to_string(),
                cooldown_minutes: 2,
            })
            .unwrap();
        assert!(!updated.ai_sync.detect_on_open);
        assert_eq!(updated.ai_sync.auto_mode, "manual");
        assert_eq!(updated.ai_sync.cooldown_minutes, 5);

        svc.save_ai_sync_config(AiAutoSyncConfig {
            detect_on_open: true,
            auto_mode: "apply".to_string(),
            cooldown_minutes: 9999,
        })
        .unwrap();

        let reloaded = ConfigService::with_options(dir.clone(), false);
        let sync = reloaded.get_ai_sync_config();
        assert!(sync.detect_on_open);
        assert_eq!(sync.auto_mode, "apply");
        assert_eq!(sync.cooldown_minutes, 1440);

        let _ = fs::remove_dir_all(&dir);
    }
}
