use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

use crate::{engine, net, Shared};

fn ver_parts(v: &str) -> Vec<u64> {
    v.trim()
        .trim_start_matches(['v', 'V'])
        .split('-')
        .next()
        .unwrap_or("")
        .split('.')
        .map(|p| {
            p.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse::<u64>()
                .unwrap_or(0)
        })
        .collect()
}

pub(crate) fn is_newer(latest: &str, current: &str) -> bool {
    let mut a = ver_parts(latest);
    let mut b = ver_parts(current);
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

fn check_from_value(au: &Value) -> Value {
    let cur = env!("CARGO_PKG_VERSION");
    let latest = au.get("version").and_then(|v| v.as_str()).unwrap_or("");
    let url = au.get("url").and_then(|v| v.as_str()).unwrap_or("");
    let notes = au.get("notes").and_then(|v| v.as_str()).unwrap_or("");
    let available = !latest.is_empty() && !url.is_empty() && is_newer(latest, cur);
    json!({
        "current": cur,
        "latest": latest,
        "url": url,
        "notes": notes,
        "available": available
    })
}

#[tauri::command]
pub fn check_app_update(state: State<'_, Arc<Shared>>) -> Value {
    let au = state
        .manifest
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|m| m.get("app_update"))
        .cloned()
        .unwrap_or(Value::Null);
    check_from_value(&au)
}

#[tauri::command]
pub async fn apply_app_update(app: AppHandle, state: State<'_, Arc<Shared>>) -> Result<(), String> {
    let (au, proxy) = {
        let m = state.manifest.lock().unwrap();
        let au = m
            .as_ref()
            .and_then(|x| x.get("app_update"))
            .cloned()
            .unwrap_or(Value::Null);
        let p = state.cfg.lock().unwrap().proxy.clone();
        (au, p)
    };
    let info = check_from_value(&au);
    if !info["available"].as_bool().unwrap_or(false) {
        return Err("当前已是最新版本，或清单里没有有效的 app_update 信息".to_string());
    }
    let latest = info["latest"].as_str().unwrap_or("").to_string();
    let url = info["url"].as_str().unwrap_or("").to_string();
    let want_sha = au
        .get("sha256")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let log = |msg: String| {
            let _ = app.emit("bhm-event", json!({"kind": "log", "message": msg}));
        };
        let cur_exe: PathBuf = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}"))?;
        let tmp_dir = std::env::temp_dir().join(format!("bigheadmods-selfupdate-{latest}"));
        fs::create_dir_all(&tmp_dir).map_err(|e| format!("创建更新临时目录失败: {e}"))?;
        let new_exe = tmp_dir.join("BigHeadMods.exe");
        let _ = fs::remove_file(&new_exe);

        log(format!("[更新] 准备升级到 BigHeadMods v{latest}…"));
        let client = net::blocking_client(&proxy)?;
        net::download_to_file(&client, &url, &new_exe, "程序更新包", &log)?;

        if !want_sha.is_empty() {
            log("[更新] 正在校验文件完整性（SHA-256）…".to_string());
            let got = engine::sha256_of(&new_exe)?;
            if !got.eq_ignore_ascii_case(&want_sha) {
                let _ = fs::remove_file(&new_exe);
                return Err(format!("[更新] 安装包 SHA-256 校验失败（期望 {}…，实际 {}…），已中止替换", &want_sha[..want_sha.len().min(12)], &got[..got.len().min(12)]));
            }
        }

        let ps1 = tmp_dir.join("replace.ps1");
        let script = r#"param([string]$Cur, [string]$New, [int]$ParentPid)
$ErrorActionPreference = "SilentlyContinue"
Wait-Process -Id $ParentPid -Timeout 30
Start-Sleep -Milliseconds 800
$copied = $false
for ($i = 0; $i -lt 40; $i++) {
    try { Copy-Item -LiteralPath $New -Destination $Cur -Force -ErrorAction Stop; $copied = $true; break }
    catch { Start-Sleep -Milliseconds 500 }
}
if ($copied) { Start-Process -FilePath $Cur }
Remove-Item -LiteralPath $New -Force -ErrorAction SilentlyContinue
Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue
"#;
        fs::write(&ps1, script).map_err(|e| format!("写入更新脚本失败: {e}"))?;
        log("[更新] 下载与校验完成，正在退出旧版并自动重启新版本…".to_string());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            std::process::Command::new("powershell")
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File"])
                .arg(&ps1)
                .arg("-Cur")
                .arg(&cur_exe)
                .arg("-New")
                .arg(&new_exe)
                .arg("-ParentPid")
                .arg(std::process::id().to_string())
                .creation_flags(0x0800_0000)
                .spawn()
                .map_err(|e| format!("启动替换程序失败: {e}"))?;
        }

        std::thread::sleep(std::time::Duration::from_millis(600));
        app.exit(0);
        Ok(())
    })
    .await
    .map_err(|e| format!("更新任务异常中断: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_newer_compare() {
        assert!(is_newer("0.3.0", "0.2.0"));
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(is_newer("0.3.1", "0.3"));
        assert!(!is_newer("0.3.0", "0.3.0"));
        assert!(!is_newer("0.2.9", "0.3.0"));
    }
}
