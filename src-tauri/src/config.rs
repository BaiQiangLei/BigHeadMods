use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_MANIFEST_URL: &str =
    "https://bighead-mods-1332.oss-cn-beijing.aliyuncs.com/manifest.json";
pub const JSDELIVR_MANIFEST_URL: &str =
    "https://cdn.jsdelivr.net/gh/BaiQiangLei/bighead-mods@main/manifest.json";
pub const STATE_FILE: &str = ".mod-pack-state.json";
pub const CACHE_TTL_SECS: u64 = 15 * 60;

#[derive(Clone, Serialize, Deserialize)]
pub struct CustomSource {
    pub id: String,
    pub url: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_true_bool")]
    pub enabled: bool,
}

fn default_true_bool() -> bool {
    true
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct AppConfig {
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub proxy: String,
    #[serde(default)]
    pub manifest_src: String,
    #[serde(default)]
    pub overrides: HashMap<String, String>,
    #[serde(default)]
    pub custom_sources: Vec<CustomSource>,
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub last_hb_secs: u64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct CachedRelease {
    pub version: String,
    pub url: String,
    #[serde(default)]
    pub sha256: Option<String>,
    pub ts: u64,
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn config_dir() -> PathBuf {
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    let dir = base.join("BigHeadMods");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn load_config() -> AppConfig {
    let p = config_dir().join("config.json");
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let p = config_dir().join("config.json");
    let text = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(p, text).map_err(|e| e.to_string())
}

pub fn load_online_cache() -> HashMap<String, CachedRelease> {
    let p = config_dir().join("online-cache.json");
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_online_cache(cache: &HashMap<String, CachedRelease>) {
    let p = config_dir().join("online-cache.json");
    if let Ok(text) = serde_json::to_string_pretty(cache) {
        let _ = std::fs::write(p, text);
    }
}

pub fn default_manifest_source() -> String {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let local = parent.join("manifest.json");
            if local.exists() {
                return local.to_string_lossy().to_string();
            }
        }
    }
    DEFAULT_MANIFEST_URL.to_string()
}

pub fn norm_rel(p: &str) -> String {
    let mut s = p.replace('\\', "/");
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_string();
    }
    s
}

pub fn v_str<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("")
}

pub fn norm_ver(s: &str) -> String {
    let t = s.trim().trim_start_matches(['v', 'V']).to_string();
    t.strip_suffix("-compat").unwrap_or(&t).to_string()
}

pub fn load_state(target: &Path) -> Value {
    let p = target.join(STATE_FILE);
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({}))
}

pub fn effective_local_entry(entry: &Value, overrides: &HashMap<String, String>) -> Value {
    let id = v_str(entry, "id");
    if let Some(ov) = overrides.get(id) {
        if !ov.is_empty() {
            let mut e = entry.clone();
            if let Some(obj) = e.as_object_mut() {
                for k in ["url", "sha256", "repo", "release_api"] {
                    obj.remove(k);
                }
                obj.insert("path".into(), Value::String(ov.clone()));
            }
            return e;
        }
    }
    entry.clone()
}

pub fn source_state(entry: &Value, overrides: &HashMap<String, String>, base_dir: &Path) -> String {
    let id = v_str(entry, "id");
    if overrides.get(id).map(|s| !s.is_empty()).unwrap_or(false) {
        return "本地指定".to_string();
    }
    if entry.get("url").is_some() || entry.get("repo").is_some() || entry.get("release_api").is_some() {
        return "在线下载".to_string();
    }
    let rel = v_str(entry, "path");
    let p = Path::new(rel);
    let full = if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(p)
    };
    if full.exists() {
        "本地包就绪".to_string()
    } else {
        "缺本地包".to_string()
    }
}
