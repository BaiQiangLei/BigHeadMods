use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

use crate::net;

const CATALOG_JSON: &str = include_str!("../assets/tequila_catalog.json");

const VODKA_PACK_IDS: &[&str] = &[
    "agility",
    "sdl",
    "dlss",
    "dlss-rr",
    "dlss-latewarp",
    "dlss-nr",
    "dlss-nr-compat",
    "dlss-int8",
    "fsr",
    "xess",
    "streamline",
    "mfg",
];

const VODKA_MFG_URL: &str =
    "https://bighead-mods-1332.oss-cn-beijing.aliyuncs.com/bighead-mods/runtimes/vodka/packs/mfg-1.8.1.zip";
const VODKA_MFG_ZIP_SHA: &str = "da759881a19fb9f4621a456045165de6c510526d46953060a740746888629971";
const MFG_181_DLL_SHA: &str = "9e2173a119684b0352f3390cd762905239ffcc23ad52b1011949700c5d1e8fa7";

fn catalog() -> Value {
    serde_json::from_str(CATALOG_JSON).expect("embedded catalog must be valid JSON")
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

pub(crate) fn detect_kind(dir: &Path) -> Option<(&'static str, &'static str)> {
    if dir.join("tequila.exe").is_file() || dir.join("tequila-launcher.exe").is_file() {
        return Some(("tequila", "Tequila"));
    }
    if dir.join("vodka-continued.exe").is_file() || dir.join("vodka-continued-launcher.exe").is_file() {
        return Some(("vodka", "Vodka Continued"));
    }
    if dir.join("vodka.exe").is_file() || dir.join("vodka-launcher.exe").is_file() {
        return Some(("vodka", "Vodka"));
    }
    None
}

fn profile_packages(kind: &str) -> Vec<Value> {
    let cat = catalog();
    let all = cat.get("runtimes").and_then(|r| r.as_array()).cloned().unwrap_or_default();
    if kind != "vodka" {
        return all;
    }
    let mut out = Vec::new();
    for mut p in all
        .into_iter()
        .filter(|p| {
            let id = p.get("id").and_then(|x| x.as_str()).unwrap_or("");
            VODKA_PACK_IDS.contains(&id)
        })
    {
        let id = p.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if id == "sdl" {
            if let Some(files) = p.get_mut("files").and_then(|f| f.as_array_mut()) {
                for f in files.iter_mut() {
                    let is_license = f
                        .get("path")
                        .and_then(|x| x.as_str())
                        .map(|s| s.eq_ignore_ascii_case("LICENSE.txt"))
                        .unwrap_or(false);
                    if is_license {
                        if let Some(obj) = f.as_object_mut() {
                            obj.insert("entry".into(), Value::String("LICENSE.txt".to_string()));
                            obj.insert("path".into(), Value::String("sdl3-license.txt".to_string()));
                        }
                    }
                }
            }
        } else if id == "dlss-int8" {
            if let Some(files) = p.get_mut("files").and_then(|f| f.as_array_mut()) {
                files.retain(|f| {
                    !f.get("path")
                        .and_then(|x| x.as_str())
                        .map(|s| s.ends_with("xefg/xefg_kernels.dll"))
                        .unwrap_or(false)
                });
            }
        } else if id == "mfg" {
            if let Some(obj) = p.as_object_mut() {
                obj.insert("name".into(), Value::String("Universal MFG-Unlocker 1.8.1（Vodka 官方版）".to_string()));
                obj.insert("url".into(), Value::String(VODKA_MFG_URL.to_string()));
                obj.insert("sha256".into(), Value::String(VODKA_MFG_ZIP_SHA.to_string()));
                obj.insert(
                    "files".into(),
                    json!([{
                        "path": "mfg/MFGUnlocker.dll",
                        "entry": "mfg/MFGUnlocker.dll",
                        "sha256": MFG_181_DLL_SHA,
                    }]),
                );
            }
        }
        out.push(p);
    }
    out
}

fn check_pkg(dir: &Path, pkg: &Value) -> (String, Vec<String>, Vec<String>) {
    let mut missing = Vec::new();
    let mut mismatched = Vec::new();
    if let Some(files) = pkg.get("files").and_then(|f| f.as_array()) {
        for f in files {
            let rel = f.get("path").and_then(|x| x.as_str()).unwrap_or("");
            let want = f.get("sha256").and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
            let full = dir.join(rel);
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

fn is_any_game_running() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        for img in [
            "tequila.exe",
            "tequila-zh.exe",
            "tequila-zh-v2.exe",
            "vodka-continued.exe",
            "vodka-continued-zh.exe",
            "vodka.exe",
        ] {
            let out = std::process::Command::new("tasklist")
                .args(["/FI", &format!("IMAGENAME eq {img}"), "/NH"])
                .creation_flags(0x0800_0000)
                .output();
            if let Ok(o) = out {
                if String::from_utf8_lossy(&o.stdout).to_lowercase().contains(&img) {
                    return true;
                }
            }
        }
    }
    false
}

fn tequila_config_dir() -> Option<PathBuf> {
    let appdata = std::env::var("APPDATA").ok()?;
    let p = PathBuf::from(appdata).join("app.tequila.launcher").join("launcher-config.json");
    let raw = fs::read_to_string(p).ok()?;
    let cfg: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    let larp = cfg.get("paths")?.get("larpExe")?.as_str()?;
    PathBuf::from(larp).parent().map(|p| p.to_path_buf())
}

fn collect_detected_dirs(extra: &[&str]) -> Vec<(PathBuf, &'static str, &'static str)> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut push_dir = |p: PathBuf| {
        if p.is_dir() && !dirs.iter().any(|d| d.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy())) {
            dirs.push(p);
        }
    };
    for e in extra {
        let t = e.trim().trim_matches('"');
        if !t.is_empty() {
            push_dir(PathBuf::from(t));
        }
    }
    if let Some(td) = tequila_config_dir() {
        push_dir(td);
    }
    let scanned = crate::discover::do_scan("");
    for c in scanned {
        push_dir(PathBuf::from(c.path));
    }
    dirs.into_iter()
        .filter_map(|p| detect_kind(&p).map(|(k, label)| (p, k, label)))
        .collect()
}

fn resolve_target_dir(target: &str, fallback_target: &str) -> Option<PathBuf> {
    for cand in [target.trim(), fallback_target.trim()] {
        let t = cand.trim_matches('"');
        if t.is_empty() {
            continue;
        }
        let p = PathBuf::from(t);
        if detect_kind(&p).is_some() {
            return Some(p);
        }
    }
    None
}

#[tauri::command]
pub async fn runtime_get_status(target: String, fallback_target: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        let Some(dir) = resolve_target_dir(&target, &fallback_target) else {
            return Ok(json!({
                "found": false,
                "dir": "",
                "kind": "",
                "label": "",
                "runtimes": [],
            }));
        };
        let Some((kind, label)) = detect_kind(&dir) else {
            return Ok(json!({
                "found": false,
                "dir": dir.to_string_lossy(),
                "kind": "",
                "label": "",
                "runtimes": [],
            }));
        };
        let mut runtimes = Vec::new();
        for pkg in profile_packages(kind) {
            let (status, missing, mismatched) = check_pkg(&dir, &pkg);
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
        Ok(json!({
            "found": true,
            "dir": dir.to_string_lossy(),
            "kind": kind,
            "label": label,
            "runtimes": runtimes,
        }))
    })
    .await
    .map_err(|e| format!("读取运行环境状态失败: {e}"))?
}

#[tauri::command]
pub async fn runtime_scan_dirs(target: String, fallback_target: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        let list = collect_detected_dirs(&[target.as_str(), fallback_target.as_str()]);
        let arr: Vec<Value> = list
            .into_iter()
            .map(|(p, kind, label)| {
                json!({
                    "path": p.to_string_lossy(),
                    "kind": kind,
                    "label": label,
                })
            })
            .collect();
        Ok(Value::Array(arr))
    })
    .await
    .map_err(|e| format!("扫描启动器目录失败: {e}"))?
}

fn install_pkg_into(
    dir: &Path,
    p: &Value,
    client: &reqwest::blocking::Client,
    force: bool,
    app: &AppHandle,
) -> Result<(), String> {
    let id = p.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let name = p.get("name").and_then(|x| x.as_str()).unwrap_or(&id).to_string();
    let (st, _, _) = check_pkg(dir, p);
    if st == "verified" && !force {
        emit_log(app, format!("[跳过] {name} 已通过校验"));
        return Ok(());
    }
    let url = p.get("url").and_then(|x| x.as_str()).unwrap_or("");
    let sha = p.get("sha256").and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
    let tag = &sha[..12.min(sha.len())];
    let cache_dir = dir.join(".mod-pack-cache");
    fs::create_dir_all(&cache_dir).ok();
    let zip_path = cache_dir.join(format!("rt-{id}-{tag}.zip"));
    if zip_path.is_file() && sha256_of(&zip_path).map(|h| h == sha).unwrap_or(false) {
        emit_log(app, format!("[缓存] {name} 命中本地缓存包"));
    } else {
        let log_cb = |m: String| emit_log(app, m);
        net::download_to_file(client, url, &zip_path, &name, &log_cb)?;
    }
    let zh = sha256_of(&zip_path)?;
    if zh != sha {
        return Err(format!("压缩包 SHA-256 不匹配: {zh}"));
    }
    emit_log(app, format!("[解压校验] 正在写入 {name} 并核对文件哈希…"));
    let f = fs::File::open(&zip_path).map_err(|e| format!("打开压缩包失败: {e}"))?;
    let mut zf = zip::ZipArchive::new(f).map_err(|e| format!("读取 ZIP 失败: {e}"))?;
    let empty_files = Vec::new();
    let files = p.get("files").and_then(|x| x.as_array()).unwrap_or(&empty_files);
    for fm in files {
        let rel = fm.get("path").and_then(|x| x.as_str()).unwrap_or("");
        let entry_name = fm.get("entry").and_then(|x| x.as_str()).unwrap_or(rel);
        let want_sha = fm.get("sha256").and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
        let rp = Path::new(rel);
        if !rp.is_relative() || rel.contains("..") {
            return Err(format!("非法目标路径: {rel}"));
        }
        let mut entry = zf
            .by_name(entry_name)
            .map_err(|e| format!("包内缺少文件 {entry_name}: {e}"))?;
        let dst = dir.join(rel);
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
        if dst.exists() {
            fs::remove_file(&dst).map_err(|e| format!("替换旧文件失败 {}: {e}（请确认游戏已退出）", dst.display()))?;
        }
        fs::rename(&stage, &dst).map_err(|e| format!("写入目标文件失败 {}: {e}（请确认游戏已退出）", dst.display()))?;
    }
    let (after_st, _, _) = check_pkg(dir, p);
    if after_st != "verified" {
        return Err("写入后整体复核未通过".to_string());
    }
    emit_log(app, format!("[完成] {name} 全部文件通过官方 SHA-256 校验"));
    Ok(())
}

#[tauri::command]
pub async fn runtime_install(
    target: String,
    fallback_target: String,
    ids: Vec<String>,
    include_optional: bool,
    all_detected: bool,
    proxy: String,
    app: AppHandle,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || -> Result<String, String> {
        if is_any_game_running() {
            return Err("检测到 Tequila / Vodka 游戏进程仍在运行，请先完全退出游戏再安装运行库。".to_string());
        }
        let dirs: Vec<PathBuf> = if all_detected {
            let list = collect_detected_dirs(&[target.as_str(), fallback_target.as_str()]);
            if list.is_empty() {
                return Err("未扫描到任何 Vodka / Vodka Continued / Tequila 目录，请手动选择目录后点「一键安装 / 修复此目录」".to_string());
            }
            list.into_iter().map(|(p, _, _)| p).collect()
        } else {
            let Some(d) = resolve_target_dir(&target, &fallback_target) else {
                return Err("模组管理「安装目录」不是有效的启动器目录（目录内需含 tequila.exe、vodka-continued.exe 或 vodka.exe）".to_string());
            };
            vec![d]
        };

        let client = net::blocking_client(&proxy)?;
        let mut ok_total = 0usize;
        let mut fail_total = 0usize;
        let mut dir_summaries: Vec<String> = Vec::new();
        let mut fail_details: Vec<String> = Vec::new();

        for dir in dirs {
            let (kind, label) = detect_kind(&dir).unwrap_or(("tequila", "启动器"));
            emit_log(&app, format!("========== 运行库安装：{label}（{}） ==========", dir.display()));
            let pkgs = profile_packages(kind);
            let to_do: Vec<&Value> = pkgs
                .iter()
                .filter(|p| {
                    let id = p.get("id").and_then(|x| x.as_str()).unwrap_or("");
                    if !ids.is_empty() {
                        return ids.iter().any(|want| want == id);
                    }
                    if !include_optional && p.get("optional").and_then(|x| x.as_bool()).unwrap_or(false) {
                        return false;
                    }
                    let (st, _, _) = check_pkg(&dir, p);
                    st != "verified"
                })
                .collect();

            if to_do.is_empty() {
                emit_log(&app, format!("[完成] {label} 所选运行库均已通过校验，无需写入"));
                dir_summaries.push(format!("{label}（{}）：全部已就绪", dir.display()));
                continue;
            }

            let mut ok_n = 0usize;
            let mut fail_n = 0usize;
            for p in to_do {
                let name = p.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
                match install_pkg_into(&dir, p, &client, !ids.is_empty(), &app) {
                    Ok(()) => {
                        ok_n += 1;
                        ok_total += 1;
                    }
                    Err(e) => {
                        fail_n += 1;
                        fail_total += 1;
                        emit_log(&app, format!("[失败] {name}: {e}"));
                        fail_details.push(format!("{label}/{name}（{e}）"));
                    }
                }
            }
            dir_summaries.push(format!("{label}（{}）：成功 {ok_n} 项，失败 {fail_n} 项", dir.display()));
        }

        let summary = format!("运行库安装完成（共 {ok_total} 项写入成功，{fail_total} 项失败）：{}", dir_summaries.join("；"));
        if fail_total == 0 {
            Ok(summary)
        } else {
            Err(format!("{summary}。失败明细：{}", fail_details.join("；")))
        }
    })
    .await
    .map_err(|e| format!("任务异常: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tequila_profile_has_all_catalog_packs() {
        let pkgs = profile_packages("tequila");
        assert_eq!(pkgs.len(), 15);
        let mfg = pkgs.iter().find(|p| p.get("id").and_then(|x| x.as_str()) == Some("mfg")).unwrap();
        assert_eq!(mfg.get("files").unwrap().as_array().unwrap()[0].get("sha256").unwrap().as_str().unwrap(), "b61d7f8441a369b2b2c795b73ed4a17d2ca379ed26ab48f45bd31c50a442089a");
    }

    #[test]
    fn vodka_profile_uses_vodka_mfg_and_sdl_license_name() {
        let pkgs = profile_packages("vodka");
        assert_eq!(pkgs.len(), VODKA_PACK_IDS.len());
        assert!(!pkgs.iter().any(|p| p.get("id").and_then(|x| x.as_str()) == Some("optiscaler")));
        let sdl = pkgs.iter().find(|p| p.get("id").and_then(|x| x.as_str()) == Some("sdl")).unwrap();
        let sdl_paths: Vec<&str> = sdl.get("files").unwrap().as_array().unwrap().iter().map(|f| f.get("path").unwrap().as_str().unwrap()).collect();
        assert!(sdl_paths.contains(&"sdl3-license.txt"));
        assert!(!sdl_paths.contains(&"LICENSE.txt"));
        let mfg = pkgs.iter().find(|p| p.get("id").and_then(|x| x.as_str()) == Some("mfg")).unwrap();
        assert_eq!(mfg.get("url").unwrap().as_str().unwrap(), VODKA_MFG_URL);
        assert_eq!(mfg.get("sha256").unwrap().as_str().unwrap(), VODKA_MFG_ZIP_SHA);
        assert_eq!(mfg.get("files").unwrap().as_array().unwrap()[0].get("sha256").unwrap().as_str().unwrap(), MFG_181_DLL_SHA);
        let int8 = pkgs.iter().find(|p| p.get("id").and_then(|x| x.as_str()) == Some("dlss-int8")).unwrap();
        assert_eq!(int8.get("files").unwrap().as_array().unwrap().len(), 9);
    }

    #[test]
    #[ignore]
    fn smoke_real_local_runtime_status() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let tq = rt.block_on(runtime_get_status("C:\\game\\gta6\\tequila-win64-v1.0.0".into(), String::new())).unwrap();
        assert_eq!(tq.get("found").unwrap().as_bool().unwrap(), true);
        assert_eq!(tq.get("kind").unwrap().as_str().unwrap(), "tequila");
        let tq_rts = tq.get("runtimes").unwrap().as_array().unwrap();
        assert_eq!(tq_rts.len(), 15);
        let tq_bad: Vec<_> = tq_rts.iter().filter(|r| r.get("status").unwrap().as_str().unwrap() != "verified").collect();
        println!("tequila non-verified: {}", tq_bad.len());

        let vk = rt.block_on(runtime_get_status("C:\\game\\gta6\\vodka-continued-win64-v1.1.3".into(), String::new())).unwrap();
        assert_eq!(vk.get("kind").unwrap().as_str().unwrap(), "vodka");
        let vk_rts = vk.get("runtimes").unwrap().as_array().unwrap();
        assert_eq!(vk_rts.len(), 12);
        let vk_bad: Vec<String> = vk_rts.iter().filter(|r| r.get("status").unwrap().as_str().unwrap() != "verified").map(|r| format!("{}: {:?}", r.get("id").unwrap(), r.get("missing"))).collect();
        println!("vodka non-verified: {}", vk_bad.join(", "));
    }

    #[test]
    fn all_profile_paths_are_safe() {
        for kind in ["tequila", "vodka"] {
            for p in profile_packages(kind) {
                for f in p.get("files").unwrap().as_array().unwrap() {
                    let rel = f.get("path").unwrap().as_str().unwrap();
                    assert!(Path::new(rel).is_relative() && !rel.contains(".."));
                }
            }
        }
    }
}
