#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cleanup;
mod config;
mod detect;
mod discover;
mod engine;
mod net;
mod resources;
mod runtimes;
mod selfupdate;
mod tequila;
mod telemetry;
mod utils;

use config::{
    load_config, load_online_cache, now_secs, save_config, save_online_cache, source_state, v_str,
    AppConfig, CachedRelease, CACHE_TTL_SECS,
};
use net::{async_client, fetch_text, latest_release_async};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tokio::task::JoinSet;

pub(crate) struct Shared {
    pub(crate) cfg: Mutex<AppConfig>,
    pub(crate) manifest: Mutex<Option<Value>>,
    pub(crate) source_meta: Mutex<HashMap<String, Value>>,
    base_dir: Mutex<PathBuf>,
    resolved: Mutex<HashMap<String, Value>>,
    busy: AtomicBool,
}

fn main_source_label(src: &str) -> String {
    if src == config::DEFAULT_MANIFEST_URL || src.contains("bighead-mods") {
        "BigHead官方源".to_string()
    } else {
        "主清单源".to_string()
    }
}

fn extract_mods_from_json(v: &Value) -> Option<Vec<Value>> {
    if let Some(arr) = v.get("mods").and_then(|m| m.as_array()) {
        return Some(arr.clone());
    }
    if let Some(arr) = v.as_array() {
        if arr.iter().all(|m| m.get("id").and_then(|x| x.as_str()).is_some()) {
            return Some(arr.clone());
        }
    }
    None
}

fn source_url_label(url: &str) -> String {
    let t = url.trim();
    if let Some(rest) = t.strip_prefix("https://").or_else(|| t.strip_prefix("http://")) {
        let host = rest.split('/').next().unwrap_or(rest);
        return host.to_string();
    }
    Path::new(t)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "自定义来源".to_string())
}

fn sources_view(state: &Shared) -> Value {
    let cfg = state.cfg.lock().unwrap();
    let meta = state.source_meta.lock().unwrap();
    let main_url = if cfg.manifest_src.trim().is_empty() {
        config::default_manifest_source()
    } else {
        cfg.manifest_src.clone()
    };
    let mm = meta.get("main").cloned().unwrap_or_else(|| json!({}));
    let mut arr = vec![json!({
        "id": "main",
        "name": main_source_label(&main_url),
        "url": main_url,
        "isMain": true,
        "enabled": true,
        "modCount": mm.get("modCount").cloned().unwrap_or(Value::Null),
        "lastTs": mm.get("lastTs").cloned().unwrap_or(json!(0)),
        "error": mm.get("error").cloned().unwrap_or(Value::Null),
    })];
    for cs in &cfg.custom_sources {
        let cm = meta.get(&cs.id).cloned().unwrap_or_else(|| json!({}));
        arr.push(json!({
            "id": cs.id,
            "name": if cs.name.trim().is_empty() { source_url_label(&cs.url) } else { cs.name.clone() },
            "url": cs.url,
            "isMain": false,
            "enabled": cs.enabled,
            "modCount": cm.get("modCount").cloned().unwrap_or(Value::Null),
            "lastTs": cm.get("lastTs").cloned().unwrap_or(json!(0)),
            "error": cm.get("error").cloned().unwrap_or(Value::Null),
        }));
    }
    Value::Array(arr)
}

#[tauri::command]
fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[tauri::command]
fn get_settings(state: State<'_, Arc<Shared>>) -> Value {
    let c = state.cfg.lock().unwrap();
    let mut manifest_src = c.manifest_src.clone();
    if manifest_src.is_empty() {
        manifest_src = config::default_manifest_source();
    }
    json!({
        "target": c.target,
        "proxy": c.proxy,
        "manifest_src": manifest_src,
        "overrides": c.overrides,
    })
}

#[tauri::command]
fn save_settings(state: State<'_, Arc<Shared>>, target: String, proxy: String, manifest_src: String) -> Result<(), String> {
    let mut c = state.cfg.lock().unwrap();
    c.target = target.trim().to_string();
    c.proxy = proxy.trim().to_string();
    c.manifest_src = manifest_src.trim().to_string();
    save_config(&c)
}

#[tauri::command]
async fn fetch_mod_heat(state: State<'_, Arc<Shared>>, proxy: String) -> Result<HashMap<String, u64>, String> {
    let mf = state.manifest.lock().unwrap().clone().unwrap_or_else(|| json!({}));
    telemetry::fetch_mod_heat(&mf, &proxy).await
}

#[tauri::command]
async fn load_manifest(
    app: AppHandle,
    state: State<'_, Arc<Shared>>,
    src: String,
    proxy: String,
) -> Result<Value, String> {
    let effective_src = if src.trim().is_empty() {
        config::default_manifest_source()
    } else {
        src.trim().to_string()
    };
    let client = async_client(&proxy)?;
    let text = fetch_text(&client, &effective_src).await?;
    let mut manifest: Value =
        serde_json::from_str(&text).map_err(|e| format!("清单 JSON 解析失败: {e}"))?;
    let main_arr = extract_mods_from_json(&manifest)
        .ok_or_else(|| "清单格式不正确：缺少 mods 模组数组".to_string())?;

    let base_dir: PathBuf = if effective_src.starts_with("http://") || effective_src.starts_with("https://") {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."))
    } else {
        Path::new(&effective_src)
            .canonicalize()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."))
    };

    let mut seen_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut combined: Vec<Value> = Vec::new();
    let main_label = main_source_label(&effective_src);
    for mut m in main_arr {
        let id = v_str(&m, "id").to_string();
        seen_ids.insert(id);
        if let Some(o) = m.as_object_mut() {
            o.insert("source_name".into(), Value::String(main_label.clone()));
        }
        combined.push(m);
    }
    state.source_meta.lock().unwrap().insert("main".to_string(), json!({
        "modCount": seen_ids.len(),
        "lastTs": now_secs(),
        "error": Value::Null,
    }));

    let custom_sources = state.cfg.lock().unwrap().custom_sources.clone();
    for cs in custom_sources {
        if !cs.enabled || cs.url.trim().is_empty() {
            continue;
        }
        let label = if cs.name.trim().is_empty() { source_url_label(&cs.url) } else { cs.name.trim().to_string() };
        match fetch_text(&client, cs.url.trim()).await {
            Ok(ct) => match serde_json::from_str::<Value>(&ct).ok().and_then(|v| extract_mods_from_json(&v)) {
                Some(arr) => {
                    let cnt = arr.len();
                    for mut m in arr {
                        let id = v_str(&m, "id").to_string();
                        if id.is_empty() || seen_ids.contains(&id) {
                            continue;
                        }
                        seen_ids.insert(id);
                        if let Some(o) = m.as_object_mut() {
                            o.insert("source_name".into(), Value::String(label.clone()));
                        }
                        combined.push(m);
                    }
                    state.source_meta.lock().unwrap().insert(cs.id.clone(), json!({
                        "modCount": cnt,
                        "lastTs": now_secs(),
                        "error": Value::Null,
                    }));
                    let _ = app.emit("bhm-event", json!({"kind": "log", "message": format!("[来源] 「{label}」读取成功，包含 {cnt} 个模组")}));
                }
                None => {
                    state.source_meta.lock().unwrap().insert(cs.id.clone(), json!({
                        "modCount": Value::Null,
                        "lastTs": now_secs(),
                        "error": "JSON 格式不正确：缺少 mods 数组",
                    }));
                    let _ = app.emit("bhm-event", json!({"kind": "log", "message": format!("[来源] 「{label}」格式不正确：缺少 mods 数组")}));
                }
            },
            Err(e) => {
                state.source_meta.lock().unwrap().insert(cs.id.clone(), json!({
                    "modCount": Value::Null,
                    "lastTs": now_secs(),
                    "error": e.clone(),
                }));
                let _ = app.emit("bhm-event", json!({"kind": "log", "message": format!("[来源] 「{label}」读取失败: {e}")}));
            }
        }
    }

    let ordered = engine::order_mods(&Value::Array(combined));
    if let Some(obj) = manifest.as_object_mut() {
        obj.insert("mods".into(), Value::Array(ordered.clone()));
    }
    telemetry::maybe_send_startup_heartbeat(&state.cfg, &manifest);
    *state.manifest.lock().unwrap() = Some(manifest);
    *state.base_dir.lock().unwrap() = base_dir.clone();

    Ok(json!({
        "mods": ordered,
        "baseDir": base_dir.to_string_lossy(),
        "src": effective_src,
    }))
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

#[tauri::command]
async fn hydrate_covers(proxy: String, covers: Vec<(String, String)>) -> Result<serde_json::Map<String, Value>, String> {
    tokio::task::spawn_blocking(move || {
        use sha2::Digest;
        let cache_dir = config::config_dir().join("cover-cache");
        let _ = std::fs::create_dir_all(&cache_dir);
        let client = net::blocking_client(&proxy)?;
        let mut out = serde_json::Map::new();
        for (id, url) in covers {
            if id.is_empty() || url.is_empty() || !url.starts_with("https://") && !url.starts_with("http://") {
                continue;
            }
            let mut hasher = sha2::Sha256::new();
            hasher.update(url.as_bytes());
            let tag = hex::encode(hasher.finalize())[..10].to_string();
            let dst = cache_dir.join(format!("{id}-{tag}.jpg"));
            if !dst.is_file() || std::fs::metadata(&dst).map(|m| m.len() < 1000).unwrap_or(true) {
                let _ = std::fs::remove_file(&dst);
                let log = |_: String| {};
                if net::download_to_file(&client, &url, &dst, "封面图", &log).is_err() {
                    let _ = std::fs::remove_file(&dst);
                    continue;
                }
            }
            if let Ok(bytes) = std::fs::read(&dst) {
                if bytes.len() > 100 && bytes.starts_with(&[0xFF, 0xD8]) {
                    out.insert(url.clone(), Value::String(format!("data:image/jpeg;base64,{}", base64_encode(&bytes))));
                }
            }
        }
        Ok(out)
    })
    .await
    .map_err(|e| format!("封面缓存任务异常: {e}"))?
}

#[tauri::command]
fn sources_get(state: State<'_, Arc<Shared>>) -> Value {
    sources_view(&state)
}

#[tauri::command]
fn sources_add(state: State<'_, Arc<Shared>>, url: String, name: String) -> Result<Value, String> {
    let u = url.trim().trim_matches('"').to_string();
    if u.is_empty() {
        return Err("来源 URL 不能为空".to_string());
    }
    let mut cfg = state.cfg.lock().unwrap();
    if cfg.custom_sources.iter().any(|s| s.url.eq_ignore_ascii_case(&u)) {
        return Err("该来源 URL 已存在于列表中".to_string());
    }
    let id = format!("cs-{:x}{:x}", now_secs(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0));
    cfg.custom_sources.push(config::CustomSource {
        id,
        url: u,
        name: name.trim().to_string(),
        enabled: true,
    });
    save_config(&cfg)?;
    drop(cfg);
    Ok(sources_view(&state))
}

#[tauri::command]
fn sources_edit(state: State<'_, Arc<Shared>>, id: String, url: String, name: String) -> Result<Value, String> {
    let u = url.trim().trim_matches('"').to_string();
    if u.is_empty() {
        return Err("来源 URL 不能为空".to_string());
    }
    let mut cfg = state.cfg.lock().unwrap();
    let target = cfg.custom_sources.iter_mut().find(|s| s.id == id).ok_or("来源不存在（默认源请在上方清单地址修改）")?;
    target.url = u;
    target.name = name.trim().to_string();
    save_config(&cfg)?;
    drop(cfg);
    Ok(sources_view(&state))
}

#[tauri::command]
fn sources_set_enabled(state: State<'_, Arc<Shared>>, id: String, enabled: bool) -> Result<Value, String> {
    let mut cfg = state.cfg.lock().unwrap();
    if let Some(s) = cfg.custom_sources.iter_mut().find(|s| s.id == id) {
        s.enabled = enabled;
        save_config(&cfg)?;
    }
    drop(cfg);
    Ok(sources_view(&state))
}

#[tauri::command]
fn sources_remove(state: State<'_, Arc<Shared>>, id: String) -> Result<Value, String> {
    let mut cfg = state.cfg.lock().unwrap();
    cfg.custom_sources.retain(|s| s.id != id);
    save_config(&cfg)?;
    drop(cfg);
    state.source_meta.lock().unwrap().remove(&id);
    Ok(sources_view(&state))
}

#[tauri::command]
async fn source_test(proxy: String, url: String) -> Result<Value, String> {
    let u = url.trim().trim_matches('"').to_string();
    if u.is_empty() {
        return Err("请先填写来源 URL".to_string());
    }
    let client = async_client(&proxy)?;
    let text = fetch_text(&client, &u).await.map_err(|e| format!("读取来源失败: {e}"))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("JSON 解析失败: {e}"))?;
    let mods = extract_mods_from_json(&v).ok_or_else(|| "JSON 格式不正确：缺少 mods 模组数组（支持 {\"mods\":[...]} 或模组对象数组）".to_string())?;
    Ok(json!({ "ok": true, "modCount": mods.len() }))
}

#[tauri::command]
async fn scan_local(
    state: State<'_, Arc<Shared>>,
    target: String,
    framework_mode: Option<String>,
) -> Result<Value, String> {
    let mods = state
        .manifest
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|m| m.get("mods").cloned())
        .unwrap_or_else(|| Value::Array(vec![]));
    let overrides = state.cfg.lock().unwrap().overrides.clone();
    let base_dir = state.base_dir.lock().unwrap().clone();

    let target_path = engine::normalize_mod_target(&PathBuf::from(target.trim()));
    let fm = framework_mode.unwrap_or_else(|| "vise".to_string());
    let (local, sources) = tokio::task::spawn_blocking(move || {
        let entries: Vec<Value> = mods
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|e| engine::effective_entry_for_mode(&config::effective_local_entry(e, &overrides), &fm))
            .collect();
        let entries = if engine::is_cnf_target(&target_path) {
            engine::apply_cnf_to_mods(&Value::Array(entries)).as_array().cloned().unwrap_or_default()
        } else {
            entries
        };
        let st = config::load_state(&target_path);
        let local_map = if target_path.is_dir() {
            detect::detect_local_versions(&entries, &target_path, &st)
        } else {
            HashMap::new()
        };
        let mut sources_map = HashMap::new();
        for e in mods.as_array().cloned().unwrap_or_default().iter() {
            let id = v_str(e, "id");
            sources_map.insert(id.to_string(), source_state(e, &overrides, &base_dir));
        }
        (local_map, sources_map)
    })
    .await
    .map_err(|e| format!("本地扫描任务异常: {e}"))?;

    Ok(json!({
        "local": local,
        "sources": sources,
        "targetValid": Path::new(target.trim()).is_dir(),
    }))
}

#[tauri::command]
async fn query_online(
    app: AppHandle,
    state: State<'_, Arc<Shared>>,
    proxy: String,
    force: bool,
) -> Result<(), String> {
    let mods = state
        .manifest
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|m| m.get("mods").cloned())
        .unwrap_or_else(|| Value::Array(vec![]));
    let overrides = state.cfg.lock().unwrap().overrides.clone();

    tauri::async_runtime::spawn(async move {
        let client = match async_client(&proxy) {
            Ok(c) => c,
            Err(e) => {
                let _ = app.emit("bhm-online-done", json!({"error": e}));
                return;
            }
        };
        let mut cache = load_online_cache();
        let mut pending: Vec<Value> = Vec::new();

        for e in mods.as_array().cloned().unwrap_or_default() {
            let id = v_str(&e, "id").to_string();
            if id.is_empty() {
                continue;
            }
            if overrides.get(&id).map(|s| !s.is_empty()).unwrap_or(false) {
                let v = v_str(&e, "version").to_string();
                let _ = app.emit("bhm-online", json!({"id": id, "version": v, "error": null}));
                continue;
            }
            let has_online = e.get("repo").is_some() || e.get("release_api").is_some();
            if !has_online {
                let v = if e.get("url").is_some() { v_str(&e, "version").to_string() } else { v_str(&e, "version").to_string() };
                let _ = app.emit("bhm-online", json!({"id": id, "version": v, "error": null}));
                continue;
            }
            if !force {
                if let Some(c) = cache.get(&id) {
                    if now_secs().saturating_sub(c.ts) < CACHE_TTL_SECS {
                        let _ = app.emit("bhm-online", json!({"id": id, "version": c.version, "url": c.url, "sha256": c.sha256, "error": null}));
                        continue;
                    }
                }
            }
            pending.push(e);
        }

        let total = pending.len();
        let mut ok_count = 0usize;
        let mut set: JoinSet<(String, Result<Value, String>)> = JoinSet::new();
        let mut iter = pending.into_iter();

        loop {
            while set.len() < 5 {
                if let Some(e) = iter.next() {
                    let id = v_str(&e, "id").to_string();
                    let c = client.clone();
                    set.spawn(async move { (id, latest_release_async(&c, &e).await) });
                } else {
                    break;
                }
            }
            let Some(joined) = set.join_next().await else {
                break;
            };
            if let Ok((id, res)) = joined {
                match res {
                    Ok(v) => {
                        ok_count += 1;
                        let ver = v_str(&v, "version").to_string();
                        let url = v_str(&v, "url").to_string();
                        let sha = v.get("sha256").and_then(|s| s.as_str()).map(|s| s.to_string());
                        cache.insert(id.clone(), CachedRelease {
                            version: ver.clone(),
                            url: url.clone(),
                            sha256: sha.clone(),
                            ts: now_secs(),
                        });
                        let _ = app.emit("bhm-online", json!({
                            "id": id, "version": ver, "url": url, "sha256": sha, "error": null
                        }));
                    }
                    Err(err) => {
                        let _ = app.emit("bhm-online", json!({
                            "id": id, "version": "获取失败", "error": err
                        }));
                    }
                }
            }
        }
        save_online_cache(&cache);
        let _ = app.emit("bhm-online-done", json!({"ok": ok_count, "total": total}));
    });
    Ok(())
}

#[tauri::command]
fn pick_folder(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .blocking_pick_folder()
        .map(|f| f.to_string())
}

#[tauri::command]
fn save_log_file(app: AppHandle, content: String) -> Result<String, String> {
    let Some(f) = app
        .dialog()
        .file()
        .add_filter("文本文件", &["txt"])
        .set_file_name("BigHeadMods-运行日志.txt")
        .blocking_save_file()
    else {
        return Ok(String::new());
    };
    let raw = f.to_string();
    let target = if raw.to_lowercase().ends_with(".txt") { raw } else { format!("{raw}.txt") };
    std::fs::write(&target, content).map_err(|e| format!("写入日志文件失败: {e}"))?;
    Ok(target)
}

#[tauri::command]
fn pick_zip_file(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .add_filter("ZIP 压缩包", &["zip"])
        .blocking_pick_file()
        .map(|f| f.to_string())
}

fn image_mime_from_bytes(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("image/png")
    } else if b.starts_with(&[0xFF, 0xD8]) {
        Some("image/jpeg")
    } else if b.starts_with(b"GIF8") {
        Some("image/gif")
    } else if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else if b.starts_with(b"BM") {
        Some("image/bmp")
    } else {
        None
    }
}

fn image_file_to_data_url(p: &Path) -> Option<String> {
    let bytes = std::fs::read(p).ok()?;
    if bytes.len() < 32 || bytes.len() > 12 * 1024 * 1024 {
        return None;
    }
    let mime = image_mime_from_bytes(&bytes)?;
    Some(format!("data:{mime};base64,{}", base64_encode(&bytes)))
}

fn milk_tea_custom_path() -> PathBuf {
    config::config_dir().join("milktea-qr-custom.img")
}

fn embedded_milk_tea_url() -> String {
    let bytes = include_bytes!("../assets/wechat-pay-qr.jpg");
    format!("data:image/jpeg;base64,{}", base64_encode(bytes))
}

fn milk_tea_payload(qr: Option<String>, source: &str, mt: &Value) -> Value {
    json!({
        "qr": qr,
        "source": source,
        "text": v_str(mt, "text"),
        "url": v_str(mt, "url"),
    })
}

#[tauri::command]
async fn get_milk_tea_qr(state: State<'_, Arc<Shared>>, proxy: String) -> Result<Value, String> {
    let sh = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let cfg_dir = config::config_dir();
        let mt = sh
            .manifest
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|m| m.get("milk_tea").cloned())
            .unwrap_or(Value::Null);

        if let Some(url) = image_file_to_data_url(&milk_tea_custom_path()) {
            return Ok(milk_tea_payload(Some(url), "custom", &mt));
        }

        if let Ok(cur) = std::env::current_exe() {
            if let Some(dir) = cur.parent() {
                for name in ["milktea-qr.png", "milktea-qr.jpg", "milktea-qr.jpeg"] {
                    if let Some(url) = image_file_to_data_url(&dir.join(name)) {
                        return Ok(milk_tea_payload(Some(url), "local", &mt));
                    }
                }
            }
        }

        let qr_url = v_str(&mt, "qr_url").trim().to_string();
        if !qr_url.is_empty() {
            if qr_url.starts_with("https://") || qr_url.starts_with("http://") {
                use sha2::Digest;
                let mut h = sha2::Sha256::new();
                h.update(qr_url.as_bytes());
                let tag = hex::encode(h.finalize())[..12].to_string();
                let cache = cfg_dir.join(format!("milktea-remote-{tag}.img"));
                if !cache.is_file() {
                    if let Ok(client) = net::blocking_client(&proxy) {
                        let log = |_: String| {};
                        if net::download_to_file(&client, &qr_url, &cache, "收款码", &log).is_err() {
                            let _ = std::fs::remove_file(&cache);
                        }
                    }
                }
                if let Some(url) = image_file_to_data_url(&cache) {
                    return Ok(milk_tea_payload(Some(url), "manifest", &mt));
                }
                let _ = std::fs::remove_file(&cache);
                if let Ok(client) = net::blocking_client(&proxy) {
                    let log = |_: String| {};
                    if net::download_to_file(&client, &qr_url, &cache, "收款码", &log).is_ok() {
                        if let Some(url) = image_file_to_data_url(&cache) {
                            return Ok(milk_tea_payload(Some(url), "manifest", &mt));
                        }
                    }
                }
                let _ = std::fs::remove_file(&cache);
            } else {
                let p = PathBuf::from(&qr_url);
                let full = if p.is_absolute() {
                    p
                } else {
                    std::env::current_exe()
                        .ok()
                        .and_then(|c| c.parent().map(|d| d.to_path_buf()))
                        .unwrap_or_default()
                        .join(p)
                };
                if let Some(url) = image_file_to_data_url(&full) {
                    return Ok(milk_tea_payload(Some(url), "manifest", &mt));
                }
            }
        }
        Ok(milk_tea_payload(Some(embedded_milk_tea_url()), "default", &mt))
    })
    .await
    .map_err(|e| format!("收款码加载异常: {e}"))?
}

#[tauri::command]
async fn pick_milk_tea_qr(app: AppHandle) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        let Some(f) = app
            .dialog()
            .file()
            .add_filter("收款码图片", &["png", "jpg", "jpeg", "webp", "bmp", "gif"])
            .blocking_pick_file()
        else {
            return Ok(Value::Null);
        };
        let src = PathBuf::from(f.to_string());
        let data_url = image_file_to_data_url(&src)
            .ok_or_else(|| "所选文件不是有效的图片（支持 PNG/JPG/WEBP/GIF/BMP，且不超过 12MB）".to_string())?;
        std::fs::copy(&src, milk_tea_custom_path()).map_err(|e| format!("保存收款码图片失败: {e}"))?;
        Ok(json!({ "qr": data_url, "source": "custom" }))
    })
    .await
    .map_err(|e| format!("选择收款码任务异常: {e}"))?
}

#[tauri::command]
fn clear_milk_tea_qr() {
    let _ = std::fs::remove_file(milk_tea_custom_path());
}

#[tauri::command]
async fn clear_all_mods(state: State<'_, Arc<Shared>>, target: String, dry_run: bool, backup: Option<bool>, include_loaders: Option<bool>) -> Result<Value, String> {
    let sh = state.inner().clone();
    if sh.busy.load(Ordering::SeqCst) {
        return Err("当前有安装/卸载任务正在运行，请等任务完成后再执行一键清除".to_string());
    }
    tokio::task::spawn_blocking(move || {
        let claimed = if !dry_run {
            if sh.busy.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
                return Err("有任务正在运行，请稍后再试".to_string());
            }
            true
        } else {
            false
        };
        let include_loaders = include_loaders.unwrap_or(true);
        let run = (|| {
            let target = engine::normalize_mod_target(&PathBuf::from(target.trim())).to_string_lossy().to_string();
            let plan = cleanup::plan_cleanup(&target, include_loaders)?;
            let backup_count = cleanup::count_backup_files(&plan);
            let sample: Vec<String> = plan
                .items
                .iter()
                .take(100)
                .map(|it| {
                    let rel = it.path.strip_prefix(&plan.root).unwrap_or(&it.path).to_string_lossy().replace('\\', "/");
                    if it.is_dir { format!("[文件夹] {rel}") } else { rel }
                })
                .collect();
            if dry_run {
                return Ok(json!({
                    "dryRun": true,
                    "itemCount": plan.items.len(),
                    "fileCount": plan.total_files,
                    "dirCount": plan.total_dirs,
                    "sizeMb": ((plan.total_bytes as f64 / 1048576.0) * 10.0).round() / 10.0,
                    "sample": sample,
                    "sampleTruncated": plan.items.len() > 100,
                    "deletedItems": 0,
                    "failed": Vec::<String>::new(),
                    "failedTotal": 0,
                    "clearedState": false,
                    "includeLoaders": include_loaders,
                    "backupCount": backup_count,
                    "backedUp": 0,
                    "backupFailed": 0,
                    "backupDir": "",
                }));
            }
            let out = cleanup::execute_cleanup(&plan, backup.unwrap_or(true));
            Ok(json!({
                "dryRun": false,
                "itemCount": plan.items.len(),
                "fileCount": out.deleted_files,
                "dirCount": 0,
                "sizeMb": ((out.freed_bytes as f64 / 1048576.0) * 10.0).round() / 10.0,
                "sample": sample,
                "sampleTruncated": false,
                "deletedItems": out.deleted_items,
                "failed": out.failed,
                "failedTotal": out.failed_total,
                "clearedState": out.cleared_state,
                "includeLoaders": include_loaders,
                "backupCount": backup_count,
                "backedUp": out.backed_up,
                "backupFailed": out.backup_failed,
                "backupDir": out.backup_dir,
            }))
        })();
        if claimed {
            sh.busy.store(false, Ordering::SeqCst);
        }
        run
    })
    .await
    .map_err(|e| format!("一键清除任务异常: {e}"))?
}

#[tauri::command]
async fn list_cleanup_backups(target: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        let tp = engine::normalize_mod_target(&PathBuf::from(target.trim()));
        let items = cleanup::list_backups(&tp.to_string_lossy())?;
        let arr: Vec<Value> = items
            .into_iter()
            .map(|b| json!({
                "name": b.name,
                "modifiedMs": b.modified_ms,
                "fileCount": b.file_count,
                "bytes": b.bytes,
                "files": b.files,
            }))
            .collect();
        Ok(Value::Array(arr))
    })
    .await
    .map_err(|e| format!("读取备份列表异常: {e}"))?
}

#[tauri::command]
async fn restore_cleanup_backup(
    state: State<'_, Arc<Shared>>,
    target: String,
    backup_name: String,
    files: Option<Vec<String>>,
    overwrite: bool,
) -> Result<Value, String> {
    if state.busy.load(Ordering::SeqCst) {
        return Err("当前有安装/卸载任务正在运行，请等任务完成后再恢复备份".to_string());
    }
    tokio::task::spawn_blocking(move || {
        let tp = engine::normalize_mod_target(&PathBuf::from(target.trim()));
        let out = cleanup::restore_backup(&tp.to_string_lossy(), &backup_name, files, overwrite)?;
        Ok(json!({
            "restored": out.restored,
            "skipped": out.skipped,
            "failed": out.failed,
            "failedTotal": out.failed_total,
        }))
    })
    .await
    .map_err(|e| format!("恢复备份任务异常: {e}"))?
}

#[tauri::command]
fn set_override(state: State<'_, Arc<Shared>>, id: String, path: String) -> Result<Value, String> {
    let mut c = state.cfg.lock().unwrap();
    c.overrides.insert(id, path);
    save_config(&c)?;
    Ok(serde_json::to_value(&c.overrides).unwrap_or_default())
}

#[tauri::command]
fn clear_overrides(state: State<'_, Arc<Shared>>, ids: Vec<String>) -> Result<Value, String> {
    let mut c = state.cfg.lock().unwrap();
    for id in ids {
        c.overrides.remove(&id);
    }
    save_config(&c)?;
    Ok(serde_json::to_value(&c.overrides).unwrap_or_default())
}

#[tauri::command]
async fn start_install(
    app: AppHandle,
    state: State<'_, Arc<Shared>>,
    ids: Vec<String>,
    target: String,
    proxy: String,
    force: bool,
    framework_mode: Option<String>,
) -> Result<(), String> {
    if state.busy.load(Ordering::SeqCst) {
        return Err("已有安装任务正在运行，请稍候".to_string());
    }
    let target_path = engine::normalize_mod_target(&PathBuf::from(target.trim().trim_matches('"')));
    if target_path.as_os_str().is_empty() || !target_path.is_dir() {
        return Err(format!("安装目录不存在，请先在上方选择有效的启动器文件夹: {}", target_path.display()));
    }

    let manifest = state.manifest.lock().unwrap().clone().unwrap_or_else(|| json!({"mods": []}));
    let overrides = state.cfg.lock().unwrap().overrides.clone();
    let base_dir = state.base_dir.lock().unwrap().clone();

    state.busy.store(true, Ordering::SeqCst);
    let app2 = app.clone();
    let mf_for_report = manifest.clone();
    let fm = framework_mode.unwrap_or_else(|| "vise".to_string());
    tauri::async_runtime::spawn(async move {
        let app_log = app2.clone();
        let res = tokio::task::spawn_blocking(move || {
            let log_fn = |msg: String| {
                let _ = app_log.emit("bhm-event", json!({"kind": "log", "message": msg}));
            };
            let out = engine::run_install_sync(&manifest, &target_path, &base_dir, &ids, &overrides, &proxy, force, &log_fn, &fm);
            (out, engine::take_last_run_results())
        })
        .await;

        let sh = app2.state::<Arc<Shared>>().inner().clone();
        sh.busy.store(false, Ordering::SeqCst);
        match res {
            Ok(((_ok, _failed_count, summary), run_results)) => {
                let _ = app2.emit("bhm-done", json!({"message": summary, "error": null}));
                telemetry::report_run_results(&sh.cfg, &mf_for_report, run_results);
            }
            Err(e) => {
                let msg = format!("安装任务异常: {e}");
                let _ = app2.emit("bhm-event", json!({"kind": "log", "message": msg}));
                let _ = app2.emit("bhm-done", json!({"message": msg, "error": msg}));
            }
        }
    });
    Ok(())
}

fn is_game_running() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        for img in ["vodka-continued.exe", "cnf.exe"] {
            if let Ok(o) = std::process::Command::new("tasklist")
                .args(["/FI", &format!("IMAGENAME eq {img}"), "/NH"])
                .creation_flags(0x0800_0000)
                .output()
            {
                if String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains(&img.to_ascii_lowercase()) {
                    return true;
                }
            }
        }
        return false;
    }
    false
}

#[tauri::command]
async fn uninstall_mods(
    app: AppHandle,
    state: State<'_, Arc<Shared>>,
    ids: Vec<String>,
    target: String,
    proxy: String,
    framework_mode: Option<String>,
) -> Result<(), String> {
    if state.busy.load(Ordering::SeqCst) {
        return Err("已有安装或卸载任务正在执行，请稍候".to_string());
    }
    if ids.is_empty() {
        return Err("请先勾选要卸载的 Mod".to_string());
    }
    let target_path = engine::normalize_mod_target(&PathBuf::from(target.trim().trim_matches('"')));
    if target_path.as_os_str().is_empty() || !target_path.is_dir() {
        return Err(format!("安装目录不存在，请先选择有效目录: {}", target_path.display()));
    }
    if is_game_running() {
        return Err("游戏正在运行中（vodka-continued.exe），请先退出游戏再卸载 Mod".to_string());
    }

    let manifest = state.manifest.lock().unwrap().clone().unwrap_or_else(|| json!({"mods": []}));
    let base_dir = state.base_dir.lock().unwrap().clone();
    state.busy.store(true, Ordering::SeqCst);
    let app2 = app.clone();
    let mf_for_report = manifest.clone();
    let fm = framework_mode.unwrap_or_else(|| "vise".to_string());
    tauri::async_runtime::spawn(async move {
        let app_log = app2.clone();
        let res = tokio::task::spawn_blocking(move || {
            let log_fn = |msg: String| {
                let _ = app_log.emit("bhm-event", json!({"kind": "log", "message": msg}));
            };
            let out = engine::run_uninstall_sync(&manifest, &target_path, &base_dir, &ids, &proxy, &log_fn, &fm);
            (out, engine::take_last_run_results())
        })
        .await;

        let sh = app2.state::<Arc<Shared>>().inner().clone();
        sh.busy.store(false, Ordering::SeqCst);
        match res {
            Ok(((_ok, _failed_count, summary), run_results)) => {
                let _ = app2.emit("bhm-done", json!({"message": summary, "error": null}));
                telemetry::report_run_results(&sh.cfg, &mf_for_report, run_results);
            }
            Err(e) => {
                let msg = format!("卸载任务异常: {e}");
                let _ = app2.emit("bhm-event", json!({"kind": "log", "message": msg}));
                let _ = app2.emit("bhm-done", json!({"message": msg, "error": msg}));
            }
        }
    });
    Ok(())
}

fn main() {
    let mut initial_cfg = load_config();
    telemetry::init_device_id(&mut initial_cfg);
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Arc::new(Shared {
            cfg: Mutex::new(initial_cfg),
            manifest: Mutex::new(None),
            source_meta: Mutex::new(HashMap::new()),
            base_dir: Mutex::new(PathBuf::from(".")),
            resolved: Mutex::new(HashMap::new()),
            busy: AtomicBool::new(false),
        }))
        .invoke_handler(tauri::generate_handler![
            app_version,
            selfupdate::check_app_update,
            selfupdate::apply_app_update,
            get_settings,
            save_settings,
            fetch_mod_heat,
            load_manifest,
            sources_get,
            sources_add,
            sources_edit,
            sources_set_enabled,
            sources_remove,
            source_test,
            resources::resource_releases,
            resources::resource_default_dir,
            resources::resource_download,
            hydrate_covers,
            scan_local,
            query_online,
            pick_folder,
            pick_zip_file,
            get_milk_tea_qr,
            pick_milk_tea_qr,
            clear_milk_tea_qr,
            clear_all_mods,
            list_cleanup_backups,
            restore_cleanup_backup,
            save_log_file,
            set_override,
            clear_overrides,
            start_install,
            uninstall_mods,
            utils::utility_status,
            utils::f10_zh_enable,
            utils::f10_zh_disable,
            utils::modmee_fix_coexist,
            utils::intimacy_set_enabled,
            utils::intimacy_ws_speed,
            utils::extendedshops_fix,
            utils::open_folder,
            utils::open_url,
            discover::discover_targets,
            tequila::tequila_get_status,
            tequila::tequila_zh_install,
            tequila::tequila_zh_restore,
            tequila::tequila_runtimes_install,
            runtimes::runtime_get_status,
            runtimes::runtime_scan_dirs,
            runtimes::runtime_install,
        ])
        .run(tauri::generate_context!())
        .expect("error while running BigHeadMods");
}
