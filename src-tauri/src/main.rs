#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod detect;
mod discover;
mod engine;
mod net;
mod runtimes;
mod selfupdate;
mod tequila;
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
    base_dir: Mutex<PathBuf>,
    resolved: Mutex<HashMap<String, Value>>,
    busy: AtomicBool,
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
async fn load_manifest(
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

    let ordered = engine::order_mods(manifest.get("mods").unwrap_or(&Value::Null));
    if let Some(obj) = manifest.as_object_mut() {
        obj.insert("mods".into(), Value::Array(ordered.clone()));
    }
    *state.manifest.lock().unwrap() = Some(manifest);
    *state.base_dir.lock().unwrap() = base_dir.clone();

    Ok(json!({
        "mods": ordered,
        "baseDir": base_dir.to_string_lossy(),
        "src": effective_src,
    }))
}

#[tauri::command]
async fn scan_local(
    state: State<'_, Arc<Shared>>,
    target: String,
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

    let target_path = PathBuf::from(target.trim());
    let (local, sources) = tokio::task::spawn_blocking(move || {
        let entries: Vec<Value> = mods
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|e| config::effective_local_entry(e, &overrides))
            .collect();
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
) -> Result<(), String> {
    if state.busy.load(Ordering::SeqCst) {
        return Err("已有安装任务正在运行，请稍候".to_string());
    }
    let target_path = PathBuf::from(target.trim().trim_matches('"'));
    if target_path.as_os_str().is_empty() || !target_path.is_dir() {
        return Err(format!("安装目录不存在，请先在上方选择有效的启动器文件夹: {}", target_path.display()));
    }

    let manifest = state.manifest.lock().unwrap().clone().unwrap_or_else(|| json!({"mods": []}));
    let overrides = state.cfg.lock().unwrap().overrides.clone();
    let base_dir = state.base_dir.lock().unwrap().clone();

    state.busy.store(true, Ordering::SeqCst);
    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        let app_log = app2.clone();
        let res = tokio::task::spawn_blocking(move || {
            let log_fn = |msg: String| {
                let _ = app_log.emit("bhm-event", json!({"kind": "log", "message": msg}));
            };
            engine::run_install_sync(&manifest, &target_path, &base_dir, &ids, &overrides, &proxy, force, &log_fn)
        })
        .await;

        app2.state::<Arc<Shared>>().busy.store(false, Ordering::SeqCst);
        match res {
            Ok((_ok, _failed_count, summary)) => {
                let _ = app2.emit("bhm-done", json!({"message": summary, "error": null}));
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
        let out = std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq vodka-continued.exe", "/NH"])
            .creation_flags(0x0800_0000)
            .output();
        if let Ok(o) = out {
            return String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("vodka-continued.exe");
        }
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
) -> Result<(), String> {
    if state.busy.load(Ordering::SeqCst) {
        return Err("已有安装或卸载任务正在执行，请稍候".to_string());
    }
    if ids.is_empty() {
        return Err("请先勾选要卸载的 Mod".to_string());
    }
    let target_path = PathBuf::from(target.trim().trim_matches('"'));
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
    tauri::async_runtime::spawn(async move {
        let app_log = app2.clone();
        let res = tokio::task::spawn_blocking(move || {
            let log_fn = |msg: String| {
                let _ = app_log.emit("bhm-event", json!({"kind": "log", "message": msg}));
            };
            engine::run_uninstall_sync(&manifest, &target_path, &base_dir, &ids, &proxy, &log_fn)
        })
        .await;

        app2.state::<Arc<Shared>>().busy.store(false, Ordering::SeqCst);
        match res {
            Ok((_ok, _failed_count, summary)) => {
                let _ = app2.emit("bhm-done", json!({"message": summary, "error": null}));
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
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Arc::new(Shared {
            cfg: Mutex::new(load_config()),
            manifest: Mutex::new(None),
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
            load_manifest,
            scan_local,
            query_online,
            pick_folder,
            pick_zip_file,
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
