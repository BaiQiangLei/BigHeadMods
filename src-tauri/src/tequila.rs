use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

use crate::net;

const CATALOG_JSON: &str = include_str!("../assets/tequila_catalog.json");

fn catalog() -> Value {
    serde_json::from_str(CATALOG_JSON).expect("embedded tequila catalog must be valid JSON")
}

fn emit_log(app: &AppHandle, msg: impl Into<String>) {
    let _ = app.emit("bhm-event", json!({"kind": "log", "message": msg.into()}));
}

fn sha256_of(path: &Path) -> Result<String, String> {
    let f = fs::File::open(path).map_err(|e| format!("打开文件失败 {}: {e}", path.display()))?;
    let mut reader = std::io::BufReader::new(f);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 131072];
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("读取文件失败 {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn launcher_config_path() -> Option<PathBuf> {
    let appdata = std::env::var("APPDATA").ok()?;
    let p = PathBuf::from(appdata).join("app.tequila.launcher").join("launcher-config.json");
    Some(p)
}

fn read_launcher_config() -> Option<(PathBuf, Value)> {
    let p = launcher_config_path()?;
    let raw = fs::read_to_string(&p).ok()?;
    let clean = raw.trim_start_matches('\u{feff}');
    serde_json::from_str(clean).ok().map(|v| (p, v))
}

fn is_game_running() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        for img in ["tequila.exe", "tequila-zh.exe", "tequila-zh-v2.exe"] {
            let out = std::process::Command::new("tasklist")
                .args(["/FI", &format!("IMAGENAME eq {img}"), "/NH"])
                .creation_flags(0x0800_0000)
                .output();
            if let Ok(o) = out {
                if String::from_utf8_lossy(&o.stdout).to_lowercase().contains(&img.to_lowercase()) {
                    return true;
                }
            }
        }
    }
    false
}

fn ensure_game_not_running() -> Result<(), String> {
    if is_game_running() {
        return Err("检测到 Tequila 游戏进程仍在运行，请先完全退出游戏后再切换核心或安装运行库。".to_string());
    }
    Ok(())
}

fn close_launcher_gracefully() {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Graceful WM_CLOSE first so launcher flushes its own settings cleanly
        let _ = std::process::Command::new("taskkill")
            .args(["/IM", "tequila-launcher.exe"])
            .creation_flags(0x0800_0000)
            .output();
        std::thread::sleep(std::time::Duration::from_millis(2200));
        let still = std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq tequila-launcher.exe", "/NH"])
            .creation_flags(0x0800_0000)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains("tequila-launcher.exe"))
            .unwrap_or(false);
        if still {
            let _ = std::process::Command::new("taskkill")
                .args(["/F", "/IM", "tequila-launcher.exe"])
                .creation_flags(0x0800_0000)
                .output();
            std::thread::sleep(std::time::Duration::from_millis(700));
        }
    }
}

fn resolve_tequila_dir(target: &str) -> Option<PathBuf> {
    let t = target.trim();
    if !t.is_empty() {
        let p = PathBuf::from(t);
        if p.join("tequila.exe").is_file() || p.join("tequila-zh.exe").is_file() {
            return Some(p);
        }
    }
    if let Some((_, cfg)) = read_launcher_config() {
        if let Some(larp) = cfg.get("paths").and_then(|p| p.get("larpExe")).and_then(|v| v.as_str()) {
            let parent = PathBuf::from(larp).parent().map(|p| p.to_path_buf());
            if let Some(dir) = parent {
                if dir.join("tequila.exe").is_file() {
                    return Some(dir);
                }
            }
        }
    }
    None
}

fn update_launcher_larp_exe(_target_dir: &Path, exe_path: &Path) -> Result<(), String> {
    let (cfg_path, mut cfg) = read_launcher_config()
        .ok_or_else(|| "未找到 Tequila 启动器配置文件 (%APPDATA%\\app.tequila.launcher\\launcher-config.json)".to_string())?;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let bak = cfg_path.with_extension(format!("json.bak-bhm-zh-{ts}"));
    let _ = fs::copy(&cfg_path, &bak);
    if let Some(obj) = cfg.get_mut("paths").and_then(|p| p.as_object_mut()) {
        obj.insert("larpExe".into(), Value::String(exe_path.to_string_lossy().replace('/', "\\")));
    } else {
        return Err("启动器配置缺少 paths 字段".to_string());
    }
    if let Some(lo) = cfg.get_mut("launch").and_then(|p| p.as_object_mut()) {
        lo.insert("hidePipelineBanner".into(), Value::Bool(false));
    }
    let text = serde_json::to_string_pretty(&cfg).map_err(|e| format!("序列化配置失败: {e}"))?;
    fs::write(&cfg_path, format!("{text}\n")).map_err(|e| format!("写入启动器配置失败: {e}"))?;
    Ok(())
}

fn check_runtime_pkg(dir: &Path, pkg: &Value) -> (String, Vec<String>, Vec<String>) {
    let mut missing = Vec::new();
    let mut mismatched = Vec::new();
    if let Some(files) = pkg.get("files").and_then(|f| f.as_array()) {
        for f in files {
            let rel = f.get("path").and_then(|x| x.as_str()).unwrap_or("");
            let want = f.get("sha256").and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
            let full = dir.join(rel.replace('/', "\\"));
            if !full.is_file() {
                missing.push(rel.to_string());
            } else if let Ok(h) = sha256_of(&full) {
                if h.to_lowercase() != want {
                    mismatched.push(rel.to_string());
                }
            }
        }
    }
    let status = if !missing.is_empty() {
        "missing"
    } else if !mismatched.is_empty() {
        "mismatch"
    } else {
        "verified"
    };
    (status.to_string(), missing, mismatched)
}

#[tauri::command]
pub async fn tequila_get_status(target: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || -> Result<Value, String> {
        let dir_opt = resolve_tequila_dir(&target);
        let Some(dir) = dir_opt else {
            return Ok(json!({
                "found": false,
                "dir": "",
                "larpExe": "",
                "activeCore": "none",
                "zhPresent": false,
                "runtimes": [],
            }));
        };
        let cat = catalog();
        let (larp_exe, hide_banner) = match read_launcher_config() {
            Some((_, cfg)) => {
                let le = cfg.get("paths").and_then(|p| p.get("larpExe")).and_then(|v| v.as_str()).unwrap_or("").to_string();
                let hb = cfg.get("launch").and_then(|l| l.get("hidePipelineBanner")).and_then(|b| b.as_bool()).unwrap_or(false);
                (le, hb)
            }
            None => (String::new(), false),
        };
        let larp_low = larp_exe.to_lowercase();
        let active_is_zh = larp_low.ends_with("tequila-zh.exe") || larp_low.ends_with("tequila-zh-v2.exe");
        let active_core = if active_is_zh {
            "zh"
        } else if larp_low.ends_with("tequila.exe") {
            "original"
        } else {
            "other"
        };
        let zh_path = if active_is_zh { PathBuf::from(&larp_exe) } else { dir.join("tequila-zh.exe") };
        let zh_present = zh_path.is_file() || dir.join("tequila-zh.exe").is_file();
        let expected_sha = cat.get("zh_core").and_then(|z| z.get("sha256")).and_then(|s| s.as_str()).unwrap_or("");
        let mut zh_version = if zh_path.is_file() { "旧版本" } else { "未安装" }.to_string();
        if zh_path.is_file() {
            if let Ok(h) = sha256_of(&zh_path) {
                if h.eq_ignore_ascii_case(expected_sha) {
                    zh_version = "最新".to_string();
                }
            }
        }
        let mut runtimes = Vec::new();
        if let Some(pkgs) = cat.get("runtimes").and_then(|r| r.as_array()) {
            for pkg in pkgs {
                let (status, missing, mismatched) = check_runtime_pkg(&dir, pkg);
                runtimes.push(json!({
                    "id": pkg.get("id").and_then(|x| x.as_str()).unwrap_or(""),
                    "name": pkg.get("name").and_then(|x| x.as_str()).unwrap_or(""),
                    "folder": pkg.get("folder").and_then(|x| x.as_str()).unwrap_or(""),
                    "optional": pkg.get("optional").and_then(|x| x.as_bool()).unwrap_or(false),
                    "status": status,
                    "missing": missing,
                    "mismatched": mismatched,
                }));
            }
        }
        Ok(json!({
            "found": true,
            "dir": dir.to_string_lossy(),
            "larpExe": larp_exe,
            "activeCore": active_core,
            "zhPresent": zh_present,
            "zhVersion": zh_version,
            "hidePipelineBanner": hide_banner,
            "runtimes": runtimes,
        }))
    })
    .await
    .map_err(|e| format!("读取 Tequila 状态失败: {e}"))?
}

#[tauri::command]
pub async fn tequila_zh_install(target: String, proxy: String, app: AppHandle) -> Result<String, String> {
    tokio::task::spawn_blocking(move || -> Result<String, String> {
        let dir = resolve_tequila_dir(&target).ok_or_else(|| "未找到 Tequila 目录（请确认目录里有 tequila.exe）".to_string())?;
        if !dir.join("tequila.exe").is_file() {
            return Err(format!("目录内缺少原版核心 tequila.exe: {}", dir.display()));
        }
        ensure_game_not_running()?;
        let cat = catalog();
        let zh = cat.get("zh_core").ok_or("catalog zh_core missing")?;
        let url = zh.get("url").and_then(|v| v.as_str()).unwrap_or("");
        let sha = zh.get("sha256").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
        let ver = zh.get("version").and_then(|v| v.as_str()).unwrap_or("1.0");

        close_launcher_gracefully();

        let cache_dir = dir.join(".mod-pack-cache");
        let tag = &sha[..12.min(sha.len())];
        let cached = cache_dir.join(format!("tequila-zh-{tag}.exe"));
        let log_cb = |m: String| emit_log(&app, m);
        if cached.is_file() && sha256_of(&cached).map(|h| h.eq_ignore_ascii_case(&sha)).unwrap_or(false) {
            emit_log(&app, "[缓存] 命中已下载的 Tequila 中文核心（SHA-256 已核对）");
        } else {
            let client = net::blocking_client(&proxy)?;
            net::download_to_file(&client, url, &cached, "Tequila 中文核心", &log_cb)?;
        }
        let got_sha = sha256_of(&cached)?;
        if !got_sha.eq_ignore_ascii_case(&sha) {
            return Err(format!("中文核心 SHA-256 不匹配: {got_sha}"));
        }
        let zh_dest = dir.join("tequila-zh.exe");
        let tmp_dest = dir.join("tequila-zh.installing");
        fs::copy(&cached, &tmp_dest).map_err(|e| format!("暂存中文核心失败: {e}"))?;
        if zh_dest.exists() {
            fs::remove_file(&zh_dest).map_err(|e| format!("替换旧中文核心失败（请确认游戏已退出）: {e}"))?;
        }
        fs::rename(&tmp_dest, &zh_dest).map_err(|e| format!("部署 tequila-zh.exe 失败: {e}"))?;

        let tsv = dir.join("f10_zh.tsv");
        if !tsv.exists() {
            fs::write(&tsv, "# F10 自定义补词（Tab 分隔：英文原文<TAB>中文译文，保存后约 2 秒热生效）\r\n")
                .map_err(|e| format!("写入 f10_zh.tsv 失败: {e}"))?;
        }

        update_launcher_larp_exe(&dir, &zh_dest)?;
        emit_log(&app, format!("[完成] 已部署 Tequila 中文 F10 核心 ({ver})，原版 tequila.exe 未改动"));
        Ok("已开启 Tequila 中文 F10：启动器将运行 tequila-zh.exe（原版未动），进游戏按 F10 即可看到中文".to_string())
    })
    .await
    .map_err(|e| format!("任务异常: {e}"))?
}

#[tauri::command]
pub async fn tequila_zh_restore(target: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || -> Result<String, String> {
        let dir = resolve_tequila_dir(&target).ok_or_else(|| "未找到 Tequila 目录".to_string())?;
        let orig = dir.join("tequila.exe");
        if !orig.is_file() {
            return Err("目录中找不到原版 tequila.exe，无法切回".to_string());
        }
        ensure_game_not_running()?;
        close_launcher_gracefully();
        update_launcher_larp_exe(&dir, &orig)?;
        Ok("已切回原版 tequila.exe 核心（中文核心 tequila-zh.exe 保留未删，可随时再开启）".to_string())
    })
    .await
    .map_err(|e| format!("任务异常: {e}"))?
}

#[tauri::command]
pub async fn tequila_runtimes_install(
    target: String,
    ids: Vec<String>,
    proxy: String,
    app: AppHandle,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || -> Result<String, String> {
        let dir = resolve_tequila_dir(&target).ok_or_else(|| "未找到 Tequila 目录（请先选择或自动定位 Tequila 文件夹）".to_string())?;
        ensure_game_not_running()?;
        let cat = catalog();
        let pkgs = cat.get("runtimes").and_then(|r| r.as_array()).cloned().unwrap_or_default();
        let to_do: Vec<&Value> = pkgs
            .iter()
            .filter(|p| {
                let id = p.get("id").and_then(|x| x.as_str()).unwrap_or("");
                if !ids.is_empty() {
                    return ids.iter().any(|want| want == id);
                }
                let (st, _, _) = check_runtime_pkg(&dir, p);
                st != "verified"
            })
            .collect();
        if to_do.is_empty() {
            return Ok("所选运行库组件均已通过官方 SHA-256 校验，无需安装。".to_string());
        }

        emit_log(&app, format!("========== Tequila 运行库安装（共 {} 项，走国内 OSS） ==========", to_do.len()));
        let client = net::blocking_client(&proxy)?;
        let cache_dir = dir.join(".mod-pack-cache");
        fs::create_dir_all(&cache_dir).ok();
        let mut ok_n = 0usize;
        let mut fails: Vec<String> = Vec::new();

        for p in to_do {
            let id = p.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let name = p.get("name").and_then(|x| x.as_str()).unwrap_or(&id).to_string();
            let res = (|| -> Result<(), String> {
                let (st, _, _) = check_runtime_pkg(&dir, p);
                if st == "verified" {
                    emit_log(&app, format!("[跳过] {name} 已通过校验"));
                    return Ok(());
                }
                let url = p.get("url").and_then(|x| x.as_str()).unwrap_or("");
                let sha = p.get("sha256").and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
                let tag = &sha[..12.min(sha.len())];
                let zip_path = cache_dir.join(format!("tq-rt-{id}-{tag}.zip"));
                if zip_path.is_file() && sha256_of(&zip_path).map(|h| h == sha).unwrap_or(false) {
                    emit_log(&app, format!("[缓存] {name} 命中本地缓存包"));
                } else {
                    let log_cb = |m: String| emit_log(&app, m);
                    net::download_to_file(&client, url, &zip_path, &name, &log_cb)?;
                }
                let zh = sha256_of(&zip_path)?;
                if zh != sha {
                    return Err(format!("压缩包 SHA-256 不匹配: {zh}"));
                }
                emit_log(&app, format!("[解压校验] 正在写入 {name} 并核对文件哈希…"));
                let f = fs::File::open(&zip_path).map_err(|e| format!("打开压缩包失败: {e}"))?;
                let mut zf = zip::ZipArchive::new(f).map_err(|e| format!("读取 ZIP 失败: {e}"))?;
                let empty_files = Vec::new();
                let files = p.get("files").and_then(|x| x.as_array()).unwrap_or(&empty_files);
                for fm in files {
                    let rel = fm.get("path").and_then(|x| x.as_str()).unwrap_or("");
                    let want_sha = fm.get("sha256").and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
                    let mut entry = zf.by_name(rel).map_err(|e| format!("包内缺少文件 {rel}: {e}"))?;
                    let dst = dir.join(rel.replace('/', "\\"));
                    if let Some(parent) = dst.parent() {
                        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
                    }
                    let stage = dst.with_extension("bhm-stage");
                    let mut out = fs::File::create(&stage).map_err(|e| format!("创建临时文件失败: {e}"))?;
                    let mut hasher = Sha256::new();
                    let mut buf = [0u8; 131072];
                    loop {
                        let n = entry.read(&mut buf).map_err(|e| format!("解压读取失败 {rel}: {e}"))?;
                        if n == 0 {
                            break;
                        }
                        hasher.update(&buf[..n]);
                        out.write_all(&buf[..n]).map_err(|e| format!("写入文件失败: {e}"))?;
                    }
                    drop(out);
                    let h = hex::encode(hasher.finalize());
                    if h != want_sha {
                        let _ = fs::remove_file(&stage);
                        return Err(format!("文件 {rel} 解压后哈希不匹配"));
                    }
                    fs::copy(&stage, &dst).map_err(|e| format!("写入目标文件失败 {}: {e}（请确认游戏已退出）", dst.display()))?;
                    let _ = fs::remove_file(&stage);
                }
                let (after_st, _, _) = check_runtime_pkg(&dir, p);
                if after_st != "verified" {
                    return Err("写入后整体复核未通过".to_string());
                }
                emit_log(&app, format!("[完成] {name} 全部文件通过官方 SHA-256 校验"));
                Ok(())
            })();
            match res {
                Ok(()) => ok_n += 1,
                Err(e) => {
                    emit_log(&app, format!("[失败] {name}: {e}"));
                    fails.push(format!("{name}（{e}）"));
                }
            }
        }
        if fails.is_empty() {
            Ok(format!("Tequila 运行库处理完成：成功 {ok_n} 项，失败 0 项。回到启动器「运行库」页点重新检查即可看到绿勾。"))
        } else {
            Err(format!("Tequila 运行库部分失败：成功 {ok_n} 项，失败 {} 项 -> {}", fails.len(), fails.join("；")))
        }
    })
    .await
    .map_err(|e| format!("任务异常: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_catalog_valid_and_paths_safe() {
        let cat = catalog();
        assert!(cat.get("zh_core").is_some());
        let pkgs = cat.get("runtimes").and_then(|r| r.as_array()).cloned().unwrap_or_default();
        assert!(pkgs.len() >= 10);
        for p in &pkgs {
            if let Some(files) = p.get("files").and_then(|f| f.as_array()) {
                for f in files {
                    let rel = f.get("path").and_then(|x| x.as_str()).unwrap_or("");
                    let rp = Path::new(rel);
                    assert!(rp.is_relative() && !rel.contains(".."));
                }
            }
        }
    }
}
