use sha2::{Digest, Sha256};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::config::{now_secs, save_config, AppConfig};
use crate::net::async_client;
use serde_json::{json, Value};

pub const DEFAULT_HEARTBEAT_URL: &str = "http://119.28.32.191/api/heartbeat";

pub fn gen_device_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let stack_probe = &nanos as *const u128 as usize;
    let mut h = Sha256::new();
    h.update(format!("{nanos}:{pid}:{stack_probe}").as_bytes());
    let hex = hex::encode(h.finalize());
    hex[..32].to_string()
}

pub fn init_device_id(cfg: &mut AppConfig) {
    if cfg.device_id.is_empty() {
        cfg.device_id = gen_device_id();
        let _ = save_config(cfg);
    }
}

fn heartbeat_url(mf: &Value) -> String {
    let v = mf
        .get("stats")
        .and_then(|s| s.get("heartbeat_url"))
        .and_then(|u| u.as_str())
        .unwrap_or("");
    if v.starts_with("https://") || v.starts_with("http://") {
        v.to_string()
    } else {
        DEFAULT_HEARTBEAT_URL.to_string()
    }
}

fn post_in_background(url: String, payload: Value) {
    tauri::async_runtime::spawn(async move {
        let Ok(client) = async_client("") else { return };
        let _ = client
            .post(&url)
            .json(&payload)
            .timeout(Duration::from_secs(5))
            .send()
            .await;
    });
}

pub fn maybe_send_startup_heartbeat(cfg_lock: &Mutex<AppConfig>, mf: &Value) {
    let (device_id, should_send) = {
        let mut c = cfg_lock.lock().unwrap();
        if c.device_id.is_empty() {
            c.device_id = gen_device_id();
        }
        let now = now_secs();
        if c.last_hb_secs > 0 && now.saturating_sub(c.last_hb_secs) < 6 * 3600 {
            (c.device_id.clone(), false)
        } else {
            c.last_hb_secs = now;
            let _ = save_config(&c);
            (c.device_id.clone(), true)
        }
    };
    if !should_send {
        return;
    }
    let payload = json!({
        "device_id": device_id,
        "app_version": env!("CARGO_PKG_VERSION"),
        "platform": "windows-x64",
        "event": "heartbeat"
    });
    post_in_background(heartbeat_url(mf), payload);
}

pub async fn fetch_mod_heat(
    mf: &Value,
    proxy: &str,
) -> Result<std::collections::HashMap<String, u64>, String> {
    let custom = mf
        .get("stats")
        .and_then(|s| s.get("heat_url"))
        .and_then(|u| u.as_str())
        .unwrap_or("");
    let url = if custom.starts_with("http://") || custom.starts_with("https://") {
        custom.to_string()
    } else {
        heartbeat_url(mf).replace("/api/heartbeat", "/api/mod-heat")
    };
    let client = async_client(proxy)?;
    let resp = client
        .get(&url)
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("获取热度失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("获取热度失败 HTTP {}", resp.status().as_u16()));
    }
    let v: Value = resp.json().await.map_err(|e| format!("解析热度失败: {e}"))?;
    let mut out = std::collections::HashMap::new();
    if let Some(obj) = v.get("counts").and_then(|c| c.as_object()) {
        for (k, val) in obj {
            if let Some(n) = val.as_u64() {
                out.insert(k.clone(), n);
            }
        }
    }
    Ok(out)
}

pub fn report_run_results(
    shared_cfg: &Mutex<AppConfig>,
    mf: &Value,
    results: Vec<(String, String, bool, String)>,
) {
    if results.is_empty() {
        return;
    }
    let device_id = {
        let c = shared_cfg.lock().unwrap();
        c.device_id.clone()
    };
    let url = heartbeat_url(mf);
    let mods: Vec<Value> = results
        .into_iter()
        .take(50)
        .map(|(id, kind, ok, err)| {
            json!({
                "id": id,
                "kind": kind,
                "ok": ok,
                "err": err
            })
        })
        .collect();
    let payload = json!({
        "device_id": device_id,
        "app_version": env!("CARGO_PKG_VERSION"),
        "platform": "windows-x64",
        "event": "batch_result",
        "mods": mods
    });
    post_in_background(url, payload);
}
