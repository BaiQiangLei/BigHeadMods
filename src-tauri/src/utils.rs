use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const ZH_CORE_BYTES: &[u8] = include_bytes!("../assets/f10-zh-vodka-continued.exe");

fn launcher_config_path() -> PathBuf {
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("app.skuza.vodka").join("launcher-config.json")
}

fn read_larp_exe() -> String {
    let p = launcher_config_path();
    fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| {
            v.get("paths")
                .and_then(|p| p.get("larpExe"))
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default()
}

fn write_larp_exe(new_path: &str) -> Result<(), String> {
    let p = launcher_config_path();
    if !p.is_file() {
        return Err(format!("找不到启动器配置文件: {}", p.display()));
    }
    let bak = p.with_extension("json.bak-bhm-utils");
    if !bak.exists() {
        let _ = fs::copy(&p, &bak);
    }
    let text = fs::read_to_string(&p).map_err(|e| format!("读取启动器配置失败: {e}"))?;
    let mut v: Value = serde_json::from_str(&text).map_err(|e| format!("解析启动器配置失败: {e}"))?;
    if let Some(paths) = v.get_mut("paths").and_then(|p| p.as_object_mut()) {
        paths.insert("larpExe".into(), Value::String(new_path.to_string()));
    } else {
        return Err("启动器配置缺少 paths 字段".to_string());
    }
    let out = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    fs::write(&p, out).map_err(|e| format!("写入启动器配置失败: {e}"))
}

#[cfg(windows)]
fn close_launcher() {
    use std::os::windows::process::CommandExt;
    let flag = 0x0800_0000;
    let _ = std::process::Command::new("taskkill")
        .args(["/IM", "vodka-continued-launcher.exe"])
        .creation_flags(flag)
        .output();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let _ = std::process::Command::new("taskkill")
        .args(["/F", "/IM", "vodka-continued-launcher.exe"])
        .creation_flags(flag)
        .output();
    std::thread::sleep(std::time::Duration::from_millis(500));
}

#[cfg(not(windows))]
fn close_launcher() {}

#[cfg(windows)]
fn make_junction(link: &Path, target: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stdout).to_string())
    }
}

#[cfg(not(windows))]
fn make_junction(link: &Path, target: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(target, link).map_err(|e| e.to_string())
}

fn norm_rel(p: &str) -> String {
    p.replace('\\', "/")
}

fn set_ini_key(path: &Path, kv: &[(&str, &str)]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建 ini 目录失败: {e}"))?;
    }
    let bak = path.with_extension("ini.bak-bhm");
    if path.is_file() && !bak.exists() {
        let _ = fs::copy(path, &bak);
    }
    let existing = if path.is_file() {
        fs::read_to_string(path).unwrap_or_default()
    } else {
        String::new()
    };
    let mut remaining: Vec<(String, String)> = kv
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let mut out: Vec<String> = Vec::new();
    for line in existing.lines() {
        let s = line.trim();
        let mut handled = false;
        if !s.is_empty() && !s.starts_with('#') && !s.starts_with(';') && s.contains('=') {
            if let Some((k, _)) = s.split_once('=') {
                let key = k.trim();
                if let Some(pos) = remaining.iter().position(|(rk, _)| rk == key) {
                    let (_, val) = remaining.remove(pos);
                    out.push(format!("{key}={val}"));
                    handled = true;
                }
            }
        }
        if !handled {
            out.push(line.to_string());
        }
    }
    for (k, v) in remaining {
        out.push(format!("{k}={v}"));
    }
    fs::write(path, format!("{}\n", out.join("\n"))).map_err(|e| format!("写入 ini 失败 {}: {e}", path.display()))
}

fn get_ini_value(path: &Path, key: &str) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    for line in text.lines() {
        let s = line.trim();
        if s.is_empty() || s.starts_with('#') || s.starts_with(';') {
            continue;
        }
        if let Some((k, v)) = s.split_once('=') {
            if k.trim().eq_ignore_ascii_case(key) {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

fn is_zh_larp_path(larp: &str) -> bool {
    Path::new(larp)
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().eq_ignore_ascii_case("vodka-f10-zh-core"))
        .unwrap_or(false)
}

#[tauri::command]
pub fn utility_status(target: String) -> Value {
    let larp = read_larp_exe();
    let larp_path = PathBuf::from(&larp);
    let f10_zh_active = is_zh_larp_path(&larp) && larp_path.is_file();
    let orig_dir = if f10_zh_active {
        fs::read_to_string(larp_path.parent().unwrap_or(Path::new("")).join("original-core-path.txt"))
            .ok()
            .map(|s| {
                PathBuf::from(s.trim())
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default()
            })
            .unwrap_or_else(|| target.clone())
    } else {
        larp_path
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| target.clone())
    };

    let t = PathBuf::from(&target);
    let modmee_ini = t.join("plugins").join("modmee.ini");
    let lock_front = get_ini_value(&modmee_ini, "lock_leave_front");
    let modmee_lang = get_ini_value(&modmee_ini, "language");

    let visf_dll = t.join("mods").join("visf.dll");
    let visf_disabled = t.join("mods").join("visf.dll.disabled");
    let intimacy_state = if visf_dll.is_file() {
        "enabled"
    } else if visf_disabled.is_file() {
        "disabled"
    } else {
        "not_installed"
    };
    let keys_ini = t.join("intimacy-keys.ini");
    let speed_up = get_ini_value(&keys_ini, "speed_up");
    let speed_down = get_ini_value(&keys_ini, "speed_down");

    let es_ini = t.join("plugins").join("ExtendedShops").join("ExtendedShops.ini");
    let npc_outfits = get_ini_value(&es_ini, "npc_outfits");
    let face_tattoos = get_ini_value(&es_ini, "face_tattoos");

    json!({
        "larpExe": larp,
        "f10ZhActive": f10_zh_active,
        "origDir": orig_dir,
        "modmeeLockLeaveFront": lock_front,
        "modmeeLanguage": modmee_lang,
        "intimacyState": intimacy_state,
        "speedUp": speed_up,
        "speedDown": speed_down,
        "npcOutfits": npc_outfits,
        "faceTattoos": face_tattoos,
    })
}

#[tauri::command]
pub fn f10_zh_enable(target: String) -> Result<String, String> {
    let larp = read_larp_exe();
    let cur_larp_path = PathBuf::from(&larp);
    // If current larpExe already points to zh core, recover original dir from record
    let src_dir = if is_zh_larp_path(&larp) && cur_larp_path.is_file() {
        let rec = cur_larp_path
            .parent()
            .map(|p| p.join("original-core-path.txt"))
            .unwrap_or_default();
        fs::read_to_string(&rec)
            .ok()
            .and_then(|s| PathBuf::from(s.trim()).parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from(&target))
    } else if !larp.is_empty() && cur_larp_path.parent().map(|p| p.join("vodka-continued.exe").is_file()).unwrap_or(false) {
        cur_larp_path.parent().unwrap().to_path_buf()
    } else {
        PathBuf::from(&target)
    };

    let orig_exe = src_dir.join("vodka-continued.exe");
    if !orig_exe.is_file() {
        return Err(format!("在原目录没有找到 vodka-continued.exe: {}", orig_exe.display()));
    }

    close_launcher();

    let dst_dir = src_dir
        .parent()
        .unwrap_or(Path::new("C:\\"))
        .join("vodka-f10-zh-core");
    fs::create_dir_all(&dst_dir).map_err(|e| format!("创建独立汉化目录失败: {e}"))?;

    let zh_exe = dst_dir.join("vodka-continued.exe");
    fs::write(&zh_exe, ZH_CORE_BYTES).map_err(|e| format!("写入汉化核心失败: {e}"))?;

    // Junctions for subdirs
    for entry in fs::read_dir(&src_dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy().to_string();
        if name_str == "logs" || name_str == ".mod-pack-cache" {
            continue;
        }
        let ft = entry.file_type().map_err(|e| e.to_string())?;
        // Follow junctions when checking is_dir
        let s = entry.path();
        let d = dst_dir.join(&name);
        if s.is_dir() && !d.exists() {
            let _ = make_junction(&d, &s);
        }
    }

    // Hardlinks for stable dll and ini files
    let orig_sha = fs::read(&orig_exe).map(|b| b.len()).unwrap_or(0);
    let _ = orig_sha;
    for entry in fs::read_dir(&src_dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "vodka-continued.exe" || name == "vodka-continued-launcher.exe" {
            continue;
        }
        if name.ends_with(".log") || name.ends_with(".lock") || name.ends_with(".part") || name.contains(".bak") {
            continue;
        }
        let s = entry.path();
        let d = dst_dir.join(&name);
        if s.is_file() && !d.exists() {
            if fs::hard_link(&s, &d).is_err() {
                let _ = fs::copy(&s, &d);
            }
        }
    }

    fs::write(dst_dir.join("original-core-path.txt"), orig_exe.to_string_lossy().as_bytes())
        .map_err(|e| e.to_string())?;
    write_larp_exe(&zh_exe.to_string_lossy())?;

    Ok(format!(
        "已开启中文 F10（独立核心，原文件未动）。请重新打开 Vodka 启动器开始游戏。核心目录：{}",
        dst_dir.display()
    ))
}

#[tauri::command]
pub fn f10_zh_disable(target: String) -> Result<String, String> {
    close_launcher();
    let larp = read_larp_exe();
    let larp_path = PathBuf::from(&larp);

    let mut orig_exe = String::new();
    if is_zh_larp_path(&larp) {
        if let Some(parent) = larp_path.parent() {
            let rec = parent.join("original-core-path.txt");
            if let Ok(s) = fs::read_to_string(&rec) {
                orig_exe = s.trim().to_string();
            }
        }
    }
    if orig_exe.is_empty() {
        let base = PathBuf::from(&target);
        orig_exe = base.join("vodka-continued.exe").to_string_lossy().to_string();
    }
    if !Path::new(&orig_exe).is_file() {
        return Err(format!("找不到原版核心文件，请手动在启动器设置里选择原版 vodka-continued.exe: {}", orig_exe));
    }
    write_larp_exe(&orig_exe)?;
    Ok(format!("已切回原版英文核心：{}。重新打开 Vodka 启动器即可。", orig_exe))
}

#[tauri::command]
pub fn modmee_fix_coexist(target: String) -> Result<String, String> {
    let ini = PathBuf::from(&target).join("plugins").join("modmee.ini");
    set_ini_key(&ini, &[("lock_leave_front", "1")])?;
    Ok("已写入 plugins\\modmee.ini: lock_leave_front=1（解决与亲密框架共存提示 Modmee 未启动）".to_string())
}

#[tauri::command]
pub fn intimacy_set_enabled(target: String, enable: bool) -> Result<String, String> {
    let mods = PathBuf::from(&target).join("mods");
    let en = mods.join("visf.dll");
    let dis = mods.join("visf.dll.disabled");
    if enable {
        if en.is_file() {
            return Ok("亲密框架已经是开启状态".to_string());
        }
        if dis.is_file() {
            fs::rename(&dis, &en).map_err(|e| format!("启用失败: {e}"))?;
            return Ok("已开启亲密框架（mods\\visf.dll），重启游戏生效".to_string());
        }
        return Err("未找到 mods\\visf.dll（可能未安装亲密框架）".to_string());
    } else {
        if dis.is_file() && !en.is_file() {
            return Ok("亲密框架已经是关闭状态".to_string());
        }
        if en.is_file() {
            fs::rename(&en, &dis).map_err(|e| format!("关闭失败: {e}"))?;
            return Ok("已关闭亲密框架（改为 visf.dll.disabled），重启游戏生效".to_string());
        }
        return Err("未找到 mods\\visf.dll（可能未安装亲密框架）".to_string());
    }
}

#[tauri::command]
pub fn intimacy_ws_speed(target: String) -> Result<String, String> {
    let keys = PathBuf::from(&target).join("intimacy-keys.ini");
    set_ini_key(
        &keys,
        &[
            ("preset", "custom"),
            ("speed_up", "W, NumpadAdd"),
            ("speed_down", "S, NumpadSub"),
        ],
    )?;
    Ok("已把亲密场景加减速改为 W（加速）/ S（减速）（原文件已备份 .ini.bak-bhm）".to_string())
}

#[tauri::command]
pub fn extendedshops_fix(target: String) -> Result<String, String> {
    let ini = PathBuf::from(&target)
        .join("plugins")
        .join("ExtendedShops")
        .join("ExtendedShops.ini");
    set_ini_key(&ini, &[("npc_outfits", "0"), ("face_tattoos", "0")])?;
    Ok("已关闭 ExtendedShops 的 npc_outfits 和 face_tattoos（防加载卡顿/崩溃）".to_string())
}

#[tauri::command]
pub fn open_folder(path: String) -> Result<(), String> {
    if !Path::new(&path).exists() {
        return Err(format!("目录不存在: {path}"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer")
            .arg(&path)
            .creation_flags(0x0800_0000)
            .spawn()
            .map_err(|e| format!("打开资源管理器失败: {e}"))?;
        return Ok(());
    }
    #[cfg(not(windows))]
    Ok(())
}

#[allow(dead_code)]
fn _unused_norm(p: &str) -> String {
    norm_rel(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha256_file(p: &str) -> String {
        let b = fs::read(p).unwrap();
        hex::encode(Sha256::digest(&b))
    }

    #[test]
    fn toggle_f10_core_preserves_original_file() {
        let orig_exe = r"C:\game\gta6\vodka-continued-win64-1.0.2\vodka-continued.exe";
        let orig_sha_before = sha256_file(orig_exe);
        let saved_larp = read_larp_exe();

        // Enable (idempotent even if currently in zh mode)
        let msg_on = f10_zh_enable(orig_exe.to_string()).expect("enable failed");
        println!("enable msg: {msg_on}");
        let st1 = utility_status(orig_exe.to_string());
        assert_eq!(st1["f10ZhActive"], json!(true));
        let new_larp = st1["larpExe"].as_str().unwrap().to_string();
        assert!(Path::new(&new_larp).is_file());
        assert!(Path::new(&new_larp).metadata().unwrap().len() > 50_000_000);

        // Disable back to original
        let msg_off = f10_zh_disable(orig_exe.to_string()).expect("disable failed");
        println!("disable msg: {msg_off}");
        let st2 = utility_status(orig_exe.to_string());
        assert_eq!(st2["f10ZhActive"], json!(false));
        assert_eq!(st2["larpExe"].as_str().unwrap(), orig_exe);

        // Restore user's prior selection (zh mode) and close any launcher test side effects
        write_larp_exe(&saved_larp).expect("restore saved larp failed");
        assert_eq!(sha256_file(orig_exe), orig_sha_before, "original exe changed!");
        println!("toggle test PASSED, original sha unchanged, larp restored to: {}", saved_larp);
    }
}
