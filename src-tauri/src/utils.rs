use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn f10zh_toolkit_files() -> Vec<(&'static str, &'static [u8])> {
    vec![
        ("sync_f10_zh.ps1", include_bytes!("../assets/f10zh/sync_f10_zh.ps1")),
        ("zh-overlay.patch", include_bytes!("../assets/f10zh/zh-overlay.patch")),
        ("zh.rs", include_bytes!("../assets/f10zh/zh.rs")),
        ("zh_data.rs", include_bytes!("../assets/f10zh/zh_data.rs")),
        ("render_zh_preview.rs", include_bytes!("../assets/f10zh/render_zh_preview.rs")),
        ("cargo-config.toml", include_bytes!("../assets/f10zh/cargo-config.toml")),
        ("fonts/NotoSansSC.ttf", include_bytes!("../assets/f10zh/fonts/NotoSansSC.ttf")),
        ("fonts/OFL-NotoSansSC.txt", include_bytes!("../assets/f10zh/fonts/OFL-NotoSansSC.txt")),
        ("stock/Kits/FidelityFX/api/internal/gpu/ffx_common_types.h", include_bytes!("../assets/f10zh/stock/Kits/FidelityFX/api/internal/gpu/ffx_common_types.h")),
        ("stock/Kits/FidelityFX/api/internal/gpu/ffx_core.h", include_bytes!("../assets/f10zh/stock/Kits/FidelityFX/api/internal/gpu/ffx_core.h")),
        ("stock/Kits/FidelityFX/api/internal/gpu/ffx_core_gpu_common.h", include_bytes!("../assets/f10zh/stock/Kits/FidelityFX/api/internal/gpu/ffx_core_gpu_common.h")),
        ("stock/Kits/FidelityFX/api/internal/gpu/ffx_core_gpu_common_half.h", include_bytes!("../assets/f10zh/stock/Kits/FidelityFX/api/internal/gpu/ffx_core_gpu_common_half.h")),
        ("stock/Kits/FidelityFX/api/internal/gpu/ffx_core_hlsl.h", include_bytes!("../assets/f10zh/stock/Kits/FidelityFX/api/internal/gpu/ffx_core_hlsl.h")),
        ("stock/Kits/FidelityFX/api/internal/gpu/ffx_core_portability.h", include_bytes!("../assets/f10zh/stock/Kits/FidelityFX/api/internal/gpu/ffx_core_portability.h")),
        ("stock/Kits/FidelityFX/framegeneration/fsr3/include/gpu/frameinterpolation/ffx_frameinterpolation.h", include_bytes!("../assets/f10zh/stock/Kits/FidelityFX/framegeneration/fsr3/include/gpu/frameinterpolation/ffx_frameinterpolation.h")),
        ("stock/Kits/FidelityFX/framegeneration/fsr3/include/gpu/frameinterpolation/ffx_frameinterpolation_callbacks_hlsl.h", include_bytes!("../assets/f10zh/stock/Kits/FidelityFX/framegeneration/fsr3/include/gpu/frameinterpolation/ffx_frameinterpolation_callbacks_hlsl.h")),
        ("stock/Kits/FidelityFX/framegeneration/fsr3/include/gpu/frameinterpolation/ffx_frameinterpolation_common.h", include_bytes!("../assets/f10zh/stock/Kits/FidelityFX/framegeneration/fsr3/include/gpu/frameinterpolation/ffx_frameinterpolation_common.h")),
        ("stock/Kits/FidelityFX/framegeneration/fsr3/include/gpu/frameinterpolation/ffx_frameinterpolation_disocclusion_mask.h", include_bytes!("../assets/f10zh/stock/Kits/FidelityFX/framegeneration/fsr3/include/gpu/frameinterpolation/ffx_frameinterpolation_disocclusion_mask.h")),
        ("stock/Kits/FidelityFX/framegeneration/fsr3/include/gpu/frameinterpolation/ffx_frameinterpolation_resources.h", include_bytes!("../assets/f10zh/stock/Kits/FidelityFX/framegeneration/fsr3/include/gpu/frameinterpolation/ffx_frameinterpolation_resources.h")),
        ("stock/Kits/FidelityFX/framegeneration/fsr3/internal/shaders/ffx_frameinterpolation_disocclusion_mask_pass.hlsl", include_bytes!("../assets/f10zh/stock/Kits/FidelityFX/framegeneration/fsr3/internal/shaders/ffx_frameinterpolation_disocclusion_mask_pass.hlsl")),
        ("stock/Kits/FidelityFX/framegeneration/fsr3/internal/shaders/ffx_frameinterpolation_pass.hlsl", include_bytes!("../assets/f10zh/stock/Kits/FidelityFX/framegeneration/fsr3/internal/shaders/ffx_frameinterpolation_pass.hlsl")),
    ]
}

fn extract_f10zh_toolkit(dir: &Path) -> Result<(), String> {
    for (rel, bytes) in f10zh_toolkit_files() {
        let p = dir.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建工具目录失败 {}: {e}", parent.display()))?;
        }
        fs::write(&p, bytes).map_err(|e| format!("写入工具文件失败 {}: {e}", p.display()))?;
    }
    Ok(())
}

fn build_commit_from_bytes(bytes: &[u8]) -> Option<String> {
    let n = bytes.len();
    if n < 27 {
        return None;
    }
    for i in 12..n.saturating_sub(14) {
        if bytes[i] == b'-' && bytes[i + 1] == b'2' && bytes[i + 2] == b'0' {
            let pre = &bytes[i - 12..i];
            let post = &bytes[i + 3..i + 14];
            if pre.iter().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) && post.iter().all(u8::is_ascii_digit) {
                return Some(String::from_utf8_lossy(pre).to_string());
            }
        }
    }
    None
}

fn build_commit_of_file(p: &Path) -> Option<String> {
    fs::read(p).ok().and_then(|b| build_commit_from_bytes(&b))
}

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

    let src_exe_for_ver = if f10_zh_active {
        fs::read_to_string(larp_path.parent().unwrap_or(Path::new("")).join("original-core-path.txt"))
            .ok()
            .map(|s| PathBuf::from(s.trim()))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| PathBuf::from(&target).join("vodka-continued.exe"))
    } else {
        larp_path.clone()
    };
    let orig_commit = build_commit_of_file(&src_exe_for_ver);
    let zh_exe_guess = src_exe_for_ver
        .parent()
        .and_then(|d| d.parent())
        .map(|p| p.join("vodka-f10-zh-core").join("vodka-continued.exe"))
        .unwrap_or_else(|| PathBuf::from(&larp));
    let zh_commit = if zh_exe_guess.is_file() { build_commit_of_file(&zh_exe_guess) } else { None };
    let zh_version_match = orig_commit.is_some() && orig_commit == zh_commit;

    json!({
        "larpExe": larp,
        "f10ZhActive": f10_zh_active,
        "origDir": orig_dir,
        "origCommit": orig_commit,
        "zhCommit": zh_commit,
        "zhVersionMatch": zh_version_match,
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
pub async fn f10_zh_enable(target: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || f10_zh_enable_blocking(target))
        .await
        .map_err(|e| format!("汉化任务异常中断: {e}"))?
}

#[cfg(windows)]
fn run_zh_sync_script(orig_exe: &Path, zh_exe: &Path, work_root: &Path) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let toolkit = work_root.join("toolkit");
    extract_f10zh_toolkit(&toolkit)?;
    let script = toolkit.join("sync_f10_zh.ps1");
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&script)
        .arg("-OrigExe")
        .arg(orig_exe)
        .arg("-ZhExe")
        .arg(zh_exe)
        .arg("-ToolkitDir")
        .arg(&toolkit)
        .arg("-WorkRoot")
        .arg(work_root)
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| format!("无法启动汉化同步脚本: {e}"))?;
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    if !out.status.success() {
        let tail: Vec<&str> = text.lines().rev().take(25).collect::<Vec<_>>().into_iter().rev().collect();
        return Err(format!(
            "自动编译匹配版本的中文核心失败（已保持原状，未替换旧版）。请确认本机已安装 Rust 与 VS C++ 生成工具。错误摘要：\n{}",
            tail.join("\n")
        ));
    }
    if !zh_exe.is_file() {
        return Err(format!("同步脚本结束但未生成核心文件: {}", zh_exe.display()));
    }
    Ok(text)
}

#[cfg(not(windows))]
fn run_zh_sync_script(_orig_exe: &Path, _zh_exe: &Path, _work_root: &Path) -> Result<String, String> {
    Err("F10 中文核心自动编译目前仅支持 Windows".to_string())
}

fn f10_zh_enable_blocking(target: String) -> Result<String, String> {
    let larp = read_larp_exe();
    let cur_larp_path = PathBuf::from(&larp);
    let src_dir = if is_zh_larp_path(&larp) && cur_larp_path.is_file() {
        let rec = cur_larp_path
            .parent()
            .map(|p| p.join("original-core-path.txt"))
            .unwrap_or_default();
        fs::read_to_string(&rec)
            .ok()
            .map(|s| s.trim().to_string())
            .and_then(|s| {
                if s.is_empty() { None } else { PathBuf::from(s).parent().map(|p| p.to_path_buf()) }
            })
            .filter(|d| d.join("vodka-continued.exe").is_file())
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

    let dst_dir = src_dir
        .parent()
        .unwrap_or(Path::new("C:\\"))
        .join("vodka-f10-zh-core");
    fs::create_dir_all(&dst_dir).map_err(|e| format!("创建独立汉化目录失败: {e}"))?;
    let zh_exe = dst_dir.join("vodka-continued.exe");

    let orig_commit = build_commit_of_file(&orig_exe);
    let zh_commit = if zh_exe.is_file() { build_commit_of_file(&zh_exe) } else { None };
    let mut rebuilt = false;
    if orig_commit.is_none() || zh_commit.as_ref() != orig_commit.as_ref() {
        close_launcher();
        let work_root = src_dir
            .parent()
            .unwrap_or(Path::new("C:\\"))
            .join("vodka-f10-zh-build");
        run_zh_sync_script(&orig_exe, &zh_exe, &work_root)?;
        rebuilt = true;
    } else {
        close_launcher();
    }

    let keep_names = [
        "vodka-continued.exe",
        "original-core-path.txt",
        "f10_zh.tsv",
        "OFL-NotoSansSC.txt",
        "logs",
        ".mod-pack-cache",
    ];
    for entry in fs::read_dir(&dst_dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().to_string();
        if keep_names.contains(&name.as_str()) || name.contains("备份") || name.contains(".bak") {
            continue;
        }
        let d = entry.path();
        if d.is_dir() {
            let _ = fs::remove_dir(&d);
        } else {
            let _ = fs::remove_file(&d);
        }
    }

    for entry in fs::read_dir(&src_dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "logs" || name == ".mod-pack-cache" {
            continue;
        }
        let s = entry.path();
        let d = dst_dir.join(&name);
        if s.is_dir() {
            let _ = make_junction(&d, &s);
        } else if s.is_file()
            && name != "vodka-continued.exe"
            && name != "vodka-continued-launcher.exe"
            && !name.ends_with(".log")
            && !name.ends_with(".lock")
            && !name.ends_with(".part")
            && !name.contains(".bak")
        {
            if fs::hard_link(&s, &d).is_err() {
                let _ = fs::copy(&s, &d);
            }
        }
    }

    fs::write(dst_dir.join("original-core-path.txt"), orig_exe.to_string_lossy().as_bytes())
        .map_err(|e| e.to_string())?;
    write_larp_exe(&zh_exe.to_string_lossy())?;

    let ver_info = orig_commit.map(|c| format!("（匹配 commit {c}）")).unwrap_or_default();
    if rebuilt {
        Ok(format!(
            "已按当前原版核心版本自动编译并开启中文 F10 {ver_info}（原目录未改动）。请重新打开 Vodka 启动器开始游戏。"
        ))
    } else {
        Ok(format!(
            "已开启中文 F10 {ver_info}，核心版本与原版一致（原文件未动）。请重新打开 Vodka 启动器开始游戏。"
        ))
    }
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

    #[test]
    fn build_commit_parses_upstream_build_id() {
        assert_eq!(
            build_commit_from_bytes(b"xx b2676aa62d76-20261227191950 yy"),
            Some("b2676aa62d76".to_string())
        );
        assert_eq!(
            build_commit_from_bytes(b"b2676aa62d76-20260101000000-zh"),
            Some("b2676aa62d76".to_string())
        );
        assert_eq!(build_commit_from_bytes(b"short"), None);
    }
}
