use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::Emitter;

fn f10zh_toolkit_files() -> Vec<(&'static str, &'static [u8])> {
    vec![
        ("sync_f10_zh.ps1", include_bytes!("../assets/f10zh/sync_f10_zh.ps1")),
        ("zh-overlay.patch", include_bytes!("../assets/f10zh/zh-overlay.patch")),
        ("zh-overlay-092.patch", include_bytes!("../assets/f10zh/zh-overlay-092.patch")),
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

fn build_stamp_from_bytes(bytes: &[u8]) -> Option<String> {
    let s = String::from_utf8_lossy(bytes);
    if let Some(pos) = s.find("VODKA-BUILD-ID:") {
        let tail = &s[pos + "VODKA-BUILD-ID:".len()..];
        if tail.len() >= 27 {
            let cand = &tail[..27];
            if is_valid_stamp(cand) {
                return Some(cand.to_string());
            }
        }
    }
    let n = bytes.len();
    for i in 12..n.saturating_sub(15) {
        if bytes[i] == b'-' && bytes[i + 1] == b'2' && bytes[i + 2] == b'0' {
            let pre = &bytes[i - 12..i];
            let post = &bytes[i + 3..i + 15];
            if pre.iter().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) && post.iter().all(u8::is_ascii_digit) {
                return Some(String::from_utf8_lossy(&bytes[i - 12..i + 15]).to_string());
            }
        }
    }
    None
}

fn is_valid_stamp(cand: &str) -> bool {
    let b = cand.as_bytes();
    b.len() == 27
        && b[..12].iter().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        && b[12] == b'-'
        && b[13..27].iter().all(u8::is_ascii_digit)
}

fn build_stamp_of_file(p: &Path) -> Option<String> {
    fs::read(p).ok().and_then(|b| build_stamp_from_bytes(&b))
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
    for name in ["vodka-continued-launcher.exe", "vodka-launcher.exe"] {
        let _ = std::process::Command::new("taskkill")
            .args(["/IM", name])
            .creation_flags(flag)
            .output();
    }
    std::thread::sleep(std::time::Duration::from_millis(1500));
    for name in ["vodka-continued-launcher.exe", "vodka-launcher.exe"] {
        let _ = std::process::Command::new("taskkill")
            .args(["/F", "/IM", name])
            .creation_flags(flag)
            .output();
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
}

#[cfg(not(windows))]
fn close_launcher() {}

const ZH_EXE_NAME: &str = "vodka-continued-zh.exe";
const ZH_VODKA_EXE_NAME: &str = "vodka-zh.exe";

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

fn is_named_zh_file(name: &str) -> bool {
    name.eq_ignore_ascii_case(ZH_EXE_NAME) || name.eq_ignore_ascii_case(ZH_VODKA_EXE_NAME)
}

fn is_zh_larp_path(larp: &str) -> bool {
    let p = Path::new(larp);
    if p.file_name()
        .map(|n| is_named_zh_file(&n.to_string_lossy()))
        .unwrap_or(false)
    {
        return true;
    }
    p.parent()
        .and_then(|d| d.file_name())
        .map(|n| n.to_string_lossy().eq_ignore_ascii_case("vodka-f10-zh-core"))
        .unwrap_or(false)
}

fn orig_name_for_zh(name: &str) -> &'static str {
    if name.eq_ignore_ascii_case(ZH_VODKA_EXE_NAME) { "vodka.exe" } else { "vodka-continued.exe" }
}

fn zh_exe_for_orig(orig: &Path) -> PathBuf {
    let is_plain_vodka = orig.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("vodka.exe")).unwrap_or(false);
    let dir = orig.parent().unwrap_or_else(|| Path::new(""));
    dir.join(if is_plain_vodka { ZH_VODKA_EXE_NAME } else { ZH_EXE_NAME })
}

fn orig_core_for_larp(larp: &str, target: &str) -> PathBuf {
    if !target.trim().is_empty() {
        for name in ["vodka-continued.exe", "vodka.exe"] {
            let candidate = PathBuf::from(target).join(name);
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    let lp = PathBuf::from(larp);
    let lname = lp.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if is_named_zh_file(&lname) {
        if let Some(dir) = lp.parent() {
            let sibling = dir.join(orig_name_for_zh(&lname));
            if sibling.is_file() {
                return sibling;
            }
        }
    }
    if is_zh_larp_path(larp) {
        if let Some(parent) = lp.parent() {
            if let Ok(s) = fs::read_to_string(parent.join("original-core-path.txt")) {
                let p = PathBuf::from(s.trim());
                if p.is_file() {
                    return p;
                }
            }
        }
    }
    if !larp.is_empty()
        && !is_zh_larp_path(larp)
        && (lname.eq_ignore_ascii_case("vodka.exe") || lname.eq_ignore_ascii_case("vodka-continued.exe"))
        && lp.is_file()
    {
        return lp;
    }
    for name in ["vodka-continued.exe", "vodka.exe"] {
        let candidate = PathBuf::from(target).join(name);
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from(target).join("vodka-continued.exe")
}

#[tauri::command]
pub fn utility_status(target: String) -> Value {
    let larp = read_larp_exe();
    let larp_path = PathBuf::from(&larp);
    let f10_zh_active = is_zh_larp_path(&larp) && larp_path.is_file();
    let src_exe_for_ver = orig_core_for_larp(&larp, &target);
    let orig_dir = src_exe_for_ver
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| target.clone());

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

    let orig_commit = build_commit_of_file(&src_exe_for_ver);
    let zh_exe_guess = if f10_zh_active {
        larp_path.clone()
    } else {
        zh_exe_for_orig(&src_exe_for_ver)
    };
    let zh_commit = if zh_exe_guess.is_file() { build_commit_of_file(&zh_exe_guess) } else { None };
    let orig_stamp = build_stamp_of_file(&src_exe_for_ver);
    let zh_stamp = if zh_exe_guess.is_file() { build_stamp_of_file(&zh_exe_guess) } else { None };
    let zh_version_match = if orig_stamp.is_some() && zh_stamp.is_some() {
        orig_stamp == zh_stamp
    } else {
        orig_commit.is_some() && orig_commit == zh_commit
    };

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

fn cleanup_legacy_zh_dir(src_dir: &Path) {
    let Some(legacy) = src_dir.parent().map(|p| p.join("vodka-f10-zh-core")) else { return };
    if !legacy.is_dir() || legacy == src_dir {
        return;
    }
    if let Ok(entries) = fs::read_dir(&legacy) {
        for e in entries.filter_map(|e| e.ok()) {
            let d = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if name == "original-core-path.txt" {
                let _ = fs::remove_file(&d);
                continue;
            }
            if d.is_dir() {
                let _ = fs::remove_dir(&d);
            } else {
                let _ = fs::remove_file(&d);
            }
        }
    }
    let _ = fs::remove_dir(&legacy);
}

fn lookup_prebuilt_zh(map_val: Option<&Value>, stamp: Option<&str>, commit: Option<&str>) -> Option<Value> {
    let obj = map_val.and_then(|v| v.as_object())?;
    if let Some(st) = stamp {
        if let Some(v) = obj.get(st) {
            return Some(v.clone());
        }
    }
    if let Some(c) = commit {
        for (k, v) in obj {
            if k.starts_with(&format!("{c}-")) || v.get("build").and_then(|x| x.as_str()) == Some(c) {
                return Some(v.clone());
            }
        }
    }
    None
}

fn fetch_fresh_zh_manifest(proxy: &str) -> Option<Value> {
    let client = crate::net::blocking_client(proxy).ok()?;
    let urls = [
        crate::config::DEFAULT_MANIFEST_URL,
        crate::config::JSDELIVR_MANIFEST_URL,
        "https://raw.githubusercontent.com/BaiQiangLei/bighead-mods/main/manifest.json",
    ];
    for u in urls {
        if let Ok(text) = crate::net::fetch_text_blocking(&client, u) {
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                if v.get("f10_zh_cores").is_some() {
                    return Some(v);
                }
            }
        }
    }
    None
}

fn read_launcher_config_value() -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(launcher_config_path()).ok()?).ok()
}

fn launcher_renderer_is_native() -> bool {
    read_launcher_config_value()
        .and_then(|v| v.get("launch")?.get("renderer")?.as_str().map(|s| s == "native"))
        .unwrap_or(false)
}

fn launcher_cache_dir() -> Option<PathBuf> {
    if let Some(s) = read_launcher_config_value().and_then(|v| v.get("paths")?.get("cacheDir")?.as_str().map(|s| s.trim().to_string())) {
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }
    let base = std::env::var("APPDATA").ok()?;
    Some(PathBuf::from(base).join("app.skuza.vodka").join("cache"))
}

fn native_output_hash(dir: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut sum = blake3::Hasher::new();
    sum.update(b"vodka-native-v1");
    for name in ["larp.exe", "hustler_game.dll", "render.pack"] {
        let p = dir.join(name);
        let size = p.metadata().map_err(|e| format!("读取 {} 信息失败: {e}", p.display()))?.len();
        if size == 0 {
            return Err(format!("原生缓存文件为空: {}", p.display()));
        }
        sum.update(&size.to_le_bytes());
        let mut f = fs::File::open(&p).map_err(|e| format!("打开 {} 失败: {e}", p.display()))?;
        let mut buf = [0u8; 65536];
        loop {
            let n = f.read(&mut buf).map_err(|e| format!("读取 {} 失败: {e}", p.display()))?;
            if n == 0 { break; }
            sum.update(&buf[..n]);
        }
    }
    Ok(sum.finalize().to_hex().to_string())
}

fn current_native_generation() -> Option<(PathBuf, PathBuf)> {
    let nc = launcher_cache_dir()?.join("native");
    let cur = nc.join("current");
    let text = fs::read_to_string(&cur).ok()?;
    let id = text.lines().next()?.trim().to_string();
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let dir = nc.join(id);
    if dir.join("hustler_game.dll").is_file() {
        Some((cur, dir))
    } else {
        None
    }
}

fn refresh_current_native_hash(log: &dyn Fn(String)) {
    if let Some((cur, gen)) = current_native_generation() {
        match native_output_hash(&gen) {
            Ok(h) => {
                if let Ok(text) = fs::read_to_string(&cur) {
                    let mut out: Vec<String> = text.lines().map(|s| s.to_string()).collect();
                    if out.len() >= 3 {
                        out[2] = h;
                        let tmp = cur.with_file_name("current.bhm-new");
                        if fs::write(&tmp, format!("{}\n", out.join("\n"))).is_ok() {
                            if let Err(e) = fs::copy(&tmp, &cur) {
                                log(format!("[汉化] 更新 current 哈希失败: {e}"));
                            }
                            let _ = fs::remove_file(&tmp);
                        }
                    }
                }
            }
            Err(e) => log(format!("[汉化] 重算原生缓存哈希失败: {e}")),
        }
    }
}

fn native_cache_dll_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(nc) = launcher_cache_dir().map(|p| p.join("native")) {
        if let Ok(rd) = fs::read_dir(&nc) {
            for e in rd.filter_map(|e| e.ok()) {
                let p = e.path();
                if p.is_dir() && p.join("hustler_game.dll").is_file() {
                    out.push(p);
                }
            }
        }
    }
    out
}

fn native_installed_matches(_src_dir: &Path, want_sha: &str) -> bool {
    if want_sha.is_empty() {
        return false;
    }
    let ok = |p: &Path| crate::engine::sha256_of(p).map(|h| h.eq_ignore_ascii_case(want_sha)).unwrap_or(false);
    if let Some((_, gen)) = current_native_generation() {
        return ok(&gen.join("hustler_game.dll"));
    }
    false
}

fn install_native_menu_dll(src_dir: &Path, pre: &Value, proxy: &str, log: &dyn Fn(String)) -> Result<(), String> {
    let url = pre.get("native_dll_url").and_then(|x| x.as_str()).unwrap_or("");
    let alt = pre.get("native_dll_alt_url").and_then(|x| x.as_str()).unwrap_or("");
    let want_sha = pre.get("native_dll_sha256").and_then(|x| x.as_str()).unwrap_or("");
    if url.is_empty() {
        return Err("当前启动器使用 Native 原生渲染模式，该版本暂未提供 Native 中文菜单组件（可在启动器 设置→图形→渲染器 切到 Legacy/普通 后再开中文，或联系作者补充）".to_string());
    }
    if !want_sha.is_empty() && native_installed_matches(src_dir, want_sha) {
        return Ok(());
    }
    close_launcher();
    let tmp = src_dir.join(".bhm-native-menu-dl.tmp.dll");
    let mut urls = vec![url];
    if !alt.trim().is_empty() { urls.push(alt); }
    let mut got = false;
    for (idx, u) in urls.into_iter().enumerate() {
        if idx > 0 { log("[汉化] Native 菜单组件主源失败，改用 OSS 备用源…".to_string()); }
        let _ = fs::remove_file(&tmp);
        match crate::net::blocking_client(proxy)
            .map_err(|e| format!("创建下载客户端失败: {e}"))
            .and_then(|c| crate::net::download_to_file(&c, u, &tmp, "Native 中文菜单组件", log))
        {
            Ok(()) => {
                let sha_ok = want_sha.is_empty() || crate::engine::sha256_of(&tmp).map(|h| h.eq_ignore_ascii_case(want_sha)).unwrap_or(false);
                if sha_ok {
                    got = true;
                    break;
                }
                log("[汉化] Native 菜单组件 SHA-256 不符，尝试下一来源…".to_string());
            }
            Err(e) => log(format!("[汉化] Native 菜单组件下载失败: {e}")),
        }
    }
    if !got {
        let _ = fs::remove_file(&tmp);
        return Err("Native 中文菜单组件下载失败或校验不符，未修改现有菜单组件".to_string());
    }

    for dir in native_cache_dll_dirs() {
        let dll = dir.join("hustler_game.dll");
        let bak = dir.join("hustler_game.dll.english.bak");
        if !bak.exists() {
            let _ = fs::copy(&dll, &bak);
        }
        fs::copy(&tmp, &dll).map_err(|e| format!("更新原生缓存菜单失败 {}: {e}", dll.display()))?;
    }
    let _ = fs::remove_file(&tmp);
    refresh_current_native_hash(log);
    log("[汉化] Native 中文菜单组件已安装（原英文文件已备份为 .english.bak）".to_string());
    Ok(())
}

fn restore_native_menu_dlls(_src_dir: &Path) {
    let restore_one = |dll: &Path| {
        let bak = dll.with_file_name("hustler_game.dll.english.bak");
        if bak.is_file() {
            let _ = fs::copy(&bak, dll);
        }
    };
    for dir in native_cache_dll_dirs() {
        restore_one(&dir.join("hustler_game.dll"));
    }
}

fn ensure_f10_zh_tsv(dir: &Path) {
    let p = dir.join("f10_zh.tsv");
    if !p.exists() {
        let _ = fs::write(p, b"# extra F10 translations (Tab separated, hot-reloaded every 2s)\n");
    }
}

#[tauri::command]
pub async fn f10_zh_enable(
    app: tauri::AppHandle,
    state: tauri::State<'_, std::sync::Arc<crate::Shared>>,
    target: String,
) -> Result<String, String> {
    let manifest = state.manifest.lock().unwrap().clone();
    let proxy = state.cfg.lock().unwrap().proxy.clone();
    let app_log = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let log = move |msg: String| {
            let _ = app_log.emit("bhm-event", json!({"kind": "log", "message": msg}));
        };
        f10_zh_enable_blocking(target, manifest, proxy, &log)
    })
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
    text.push('\n');
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    if !out.status.success() {
        let clean = clean_ps_error_summary(&text);
        return Err(clean);
    }
    if !zh_exe.is_file() {
        return Err(format!("同步脚本结束但未生成核心文件: {}", zh_exe.display()));
    }
    Ok(text)
}

fn clean_ps_error_summary(text: &str) -> String {
    let filtered: Vec<&str> = text
        .lines()
        .map(|l| l.trim_end())
        .filter(|l| {
            let s = l.trim_start();
            !s.is_empty()
                && !s.starts_with('+')
                && !s.starts_with("At ")
                && !s.starts_with("CategoryInfo")
                && !s.starts_with("FullyQualifiedErrorId")
                && !l.contains("所在位置")
                && !s.starts_with("PSMessageDetails")
        })
        .collect();
    let start = filtered.len().saturating_sub(8);
    filtered[start..].join("\n")
}

#[cfg(not(windows))]
fn run_zh_sync_script(_orig_exe: &Path, _zh_exe: &Path, _work_root: &Path) -> Result<String, String> {
    Err("本机编译仅支持 Windows".to_string())
}

fn f10_zh_enable_blocking(
    target: String,
    manifest: Option<Value>,
    proxy: String,
    log: &dyn Fn(String),
) -> Result<String, String> {
    let larp = read_larp_exe();
    let orig_exe = orig_core_for_larp(&larp, &target);
    if !orig_exe.is_file() {
        return Err(format!("在原目录没有找到 vodka.exe 或 vodka-continued.exe: {}", orig_exe.display()));
    }
    let orig_name = orig_exe.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "vodka.exe".to_string());
    let src_dir = orig_exe.parent().unwrap().to_path_buf();
    let zh_exe = zh_exe_for_orig(&orig_exe);

    let orig_commit = build_commit_of_file(&orig_exe);
    let zh_commit = if zh_exe.is_file() { build_commit_of_file(&zh_exe) } else { None };
    let orig_stamp = build_stamp_of_file(&orig_exe);
    let zh_stamp = if zh_exe.is_file() { build_stamp_of_file(&zh_exe) } else { None };
    let already_match = if orig_stamp.is_some() && zh_stamp.is_some() {
        orig_stamp == zh_stamp
    } else {
        orig_commit.is_some() && orig_commit == zh_commit
    };

    let mut mode = "已存在";
    let is_native = launcher_renderer_is_native();
    let mut need_fetch = !already_match;
    let mut prebuilt = lookup_prebuilt_zh(manifest.as_ref().and_then(|m| m.get("f10_zh_cores")), orig_stamp.as_deref(), orig_commit.as_deref());
    if is_native {
        let native_ok = prebuilt.as_ref().and_then(|p| p.get("native_dll_sha256")).and_then(|s| s.as_str()).map(|s| native_installed_matches(&src_dir, s)).unwrap_or(false);
        if !native_ok {
            need_fetch = true;
        }
    }

    if already_match {
        if let Some(pre) = prebuilt.as_ref() {
            let want_sha = pre.get("sha256").and_then(|x| x.as_str()).unwrap_or("");
            if !want_sha.is_empty() {
                if let Ok(got_sha) = crate::engine::sha256_of(&zh_exe) {
                    if !got_sha.eq_ignore_ascii_case(want_sha) {
                        log("[汉化] 检测到该版本的预编译中文核心有更新版本，正在拉取新版…".to_string());
                        need_fetch = true;
                    }
                }
            }
        }
    }

    if need_fetch {
        close_launcher();
        if prebuilt.is_none() {
            log("[汉化] 本地缓存清单未包含该版本预编译核心信息，正在拉取最新清单…".to_string());
            if let Some(fresh) = fetch_fresh_zh_manifest(&proxy) {
                prebuilt = lookup_prebuilt_zh(fresh.get("f10_zh_cores"), orig_stamp.as_deref(), orig_commit.as_deref());
            }
        }

        let mut got_prebuilt = false;
        if let Some(pre) = prebuilt.as_ref() {
            let url = pre.get("url").and_then(|x| x.as_str()).unwrap_or("");
            let want_sha = pre.get("sha256").and_then(|x| x.as_str()).unwrap_or("");
            let ver = pre.get("version").and_then(|x| x.as_str()).unwrap_or("");
            if !url.is_empty() {
                log(format!("[汉化] 找到匹配版本 v{ver} 的在线预编译中文核心，直接下载（无需本机安装编译环境）…"));
                let mut dl_urls = vec![url];
                if let Some(alt) = pre.get("alt_url").and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
                    dl_urls.push(alt);
                }
                for (idx, dl_url) in dl_urls.into_iter().enumerate() {
                    if idx > 0 {
                        log("[汉化] 主下载源未成功，切换到备用 OSS 下载源…".to_string());
                    }
                    let pre_tmp = src_dir.join(".bhm-zh-core-download.tmp.exe");
                    let _ = fs::remove_file(&pre_tmp);
                    match crate::net::blocking_client(&proxy)
                        .map_err(|e| format!("创建下载客户端失败: {e}"))
                        .and_then(|client| crate::net::download_to_file(&client, dl_url, &pre_tmp, &format!("中文核心 v{ver}"), log))
                    {
                        Ok(()) => {
                            let sha_ok = if !want_sha.is_empty() {
                                match crate::engine::sha256_of(&pre_tmp) {
                                    Ok(got) => got.eq_ignore_ascii_case(want_sha),
                                    Err(_) => false,
                                }
                            } else {
                                true
                            };
                            if sha_ok {
                                fs::copy(&pre_tmp, &zh_exe).map_err(|e| format!("替换中文核心失败: {e}"))?;
                                let _ = fs::remove_file(&pre_tmp);
                                got_prebuilt = true;
                                break;
                            } else {
                                let _ = fs::remove_file(&pre_tmp);
                                log("[汉化] 预编译核心 SHA-256 校验不符，已保留原中文核心并尝试下一个来源".to_string());
                            }
                        }
                        Err(e) => {
                            let _ = fs::remove_file(&pre_tmp);
                            log(format!("[汉化] 当前下载源失败（{e}）"));
                        }
                    }
                }
                if !got_prebuilt {
                    log("[汉化] 在线预编译核心均未能获取，尝试本机编译回退…".to_string());
                }
            }
        }

        if got_prebuilt {
            ensure_f10_zh_tsv(&src_dir);
            mode = "在线预编译";
        } else {
            log("[汉化] 未获取到预编译核心，尝试使用本机编译工具链编译（需已安装 Rust 与 VS C++ 工具）…".to_string());
            close_launcher();
            let work_root = src_dir
                .parent()
                .unwrap_or(Path::new("C:\\"))
                .join("vodka-f10-zh-build");
            match run_zh_sync_script(&orig_exe, &zh_exe, &work_root) {
                Ok(_) => {
                    ensure_f10_zh_tsv(&src_dir);
                    mode = "本机编译";
                }
                Err(e) => {
                    let id_desc = orig_stamp.clone().unwrap_or_else(|| orig_commit.clone().unwrap_or_else(|| "未知".into()));
                    let hint = if e.contains("cargo.exe not found") || e.contains("not found") && e.contains("cargo") {
                        "本机未安装 Rust 编译环境，无法现场编译（普通客户机请由作者补充该版本的在线预编译包）。"
                    } else {
                        "本机编译也未成功。"
                    };
                    return Err(format!(
                        "当前原版构建（{id_desc}）暂未匹配到在线预编译中文核心，{hint}已保持启动器原核心不变。你可以先点击「切回英文原版」正常游戏，或联系作者补充该版本的中文核心。\n技术详情：{e}"
                    ));
                }
            }
        }
    }

    if is_native {
        match prebuilt.as_ref() {
            Some(pre) => {
                install_native_menu_dll(&src_dir, pre, &proxy, log)?;
                mode = "Native 在线预编译";
            }
            None => {
                return Err("当前为 Native 原生渲染模式，且未找到该版本的 Native 中文菜单组件配置。可在启动器 设置→图形→渲染器 切到 Legacy/普通 后再开中文。".to_string());
            }
        }
    }

    close_launcher();
    write_larp_exe(&zh_exe.to_string_lossy())?;
    cleanup_legacy_zh_dir(&src_dir);

    let ver_info = orig_commit.map(|c| format!("（匹配版本 {c}）")).unwrap_or_default();
    match mode {
        "Native 在线预编译" => Ok(format!(
            "已在线安装 Native 模式中文 F10 {ver_info}（含原生缓存菜单组件，原英文文件已备份，源核心与原生包指纹未动）。请重新打开 Vodka 启动器开始游戏。"
        )),
        "在线预编译" => Ok(format!(
            "已在线下载并开启中文 F10 {ver_info}（免编译），中文核心已放到当前核心目录 {}（原 {orig_name} 未动）。请重新打开 Vodka 启动器开始游戏。",
            zh_exe.display()
        )),
        "本机编译" => Ok(format!(
            "已按原版版本本机编译并开启中文 F10 {ver_info}（原 {orig_name} 未动），启动器已切换到 {}。请重新打开 Vodka 启动器开始游戏。",
            zh_exe.display()
        )),
        _ => Ok(format!(
            "已开启中文 F10 {ver_info}，直接启动当前核心目录下的 {}（原文件未动）。请重新打开 Vodka 启动器开始游戏。",
            zh_exe.display()
        )),
    }
}

#[tauri::command]
pub fn f10_zh_disable(target: String) -> Result<String, String> {
    close_launcher();
    let larp = read_larp_exe();
    let orig_exe = orig_core_for_larp(&larp, &target);
    if !orig_exe.is_file() {
        return Err(format!(
            "找不到原版核心文件，请手动在启动器设置里选择原版 vodka.exe 或 vodka-continued.exe: {}",
            orig_exe.display()
        ));
    }
    if let Some(dir) = orig_exe.parent() {
        restore_native_menu_dlls(dir);
        refresh_current_native_hash(&|_| {});
    }
    write_larp_exe(&orig_exe.to_string_lossy())?;
    Ok(format!("已切回原版英文核心及菜单组件：{}。重新打开 Vodka 启动器即可。", orig_exe.display()))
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
    let p = Path::new(&path);
    if !p.exists() {
        let is_cache = p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case(".mod-pack-cache")).unwrap_or(false);
        if is_cache {
            fs::create_dir_all(p).map_err(|e| format!("创建缓存目录失败: {e}"))?;
        } else {
            return Err(format!("目录不存在: {path}"));
        }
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

#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    if !is_safe_web_url(&url) {
        return Err(format!("仅允许打开 http/https 链接: {url}"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url.as_str()])
            .creation_flags(0x0800_0000)
            .spawn()
            .map_err(|e| format!("打开浏览器失败: {e}"))?;
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Ok(())
    }
}

fn is_safe_web_url(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && !url.contains(char::is_whitespace)
        && !url.contains('"')
}

#[allow(dead_code)]
fn _unused_norm(p: &str) -> String {
    norm_rel(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_url_scheme_check() {
        assert!(is_safe_web_url("https://github.com/BaiQiangLei/BigHeadMods"));
        assert!(is_safe_web_url("http://example.com"));
        assert!(!is_safe_web_url("file:///C:/Windows/notepad.exe"));
        assert!(!is_safe_web_url("javascript:alert(1)"));
        assert!(!is_safe_web_url("https://example.com/a b"));
    }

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

    #[test]
    fn build_stamp_and_prebuilt_lookup() {
        let stamp = build_stamp_from_bytes(b"MZ... VODKA-BUILD-ID:b2676aa62d76-20261227191950; xyz").unwrap();
        assert_eq!(stamp, "b2676aa62d76-20261227191950");
        assert_eq!(build_stamp_from_bytes(b"MZ... b2676aa62d76-20261227191950 xx").as_deref(), Some("b2676aa62d76-20261227191950"));

        let map: Value = serde_json::from_str(r#"{"b2676aa62d76-20261227191950":{"version":"1.1.3","url":"https://example/a.exe"}}"#).unwrap();
        assert!(lookup_prebuilt_zh(Some(&map), Some("b2676aa62d76-20261227191950"), Some("b2676aa62d76")).is_some());
        assert!(lookup_prebuilt_zh(Some(&map), None, Some("b2676aa62d76")).is_some());
        assert!(lookup_prebuilt_zh(Some(&map), None, Some("ffffffffffff")).is_none());
    }

    #[test]
    fn clean_ps_error_summary_strips_noise_lines() {
        let s = "line ok\r\n+ bad ps code\r\n所在位置 C:\\a.ps1:1 字符: 1\r\ncargo.exe not found (Rust toolchain missing)\r\n";
        let c = clean_ps_error_summary(s);
        assert!(c.contains("cargo.exe not found"), "missing main error: {c}");
        assert!(!c.contains("所在位置") && !c.contains("+ bad"), "noise not stripped: {c}");
    }

    #[test]
    fn orig_core_for_zh_sibling_and_legacy_folder() {
        let root = std::env::temp_dir().join(format!("bhm-orig-core-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let core_dir = root.join("core-v1.1.4");
        fs::create_dir_all(&core_dir).unwrap();
        fs::write(core_dir.join("vodka-continued.exe"), b"orig").unwrap();
        fs::write(core_dir.join(ZH_EXE_NAME), b"zh").unwrap();
        assert_eq!(orig_core_for_larp(&core_dir.join(ZH_EXE_NAME).to_string_lossy(), ""), core_dir.join("vodka-continued.exe"));
        assert_eq!(orig_core_for_larp(&core_dir.join("vodka-continued.exe").to_string_lossy(), ""), core_dir.join("vodka-continued.exe"));

        let legacy = root.join("vodka-f10-zh-core");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("vodka-continued.exe"), b"legacy").unwrap();
        fs::write(legacy.join("original-core-path.txt"), core_dir.join("vodka-continued.exe").to_string_lossy().as_bytes()).unwrap();
        assert_eq!(orig_core_for_larp(&legacy.join("vodka-continued.exe").to_string_lossy(), ""), core_dir.join("vodka-continued.exe"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn plain_vodka_exe_uses_dedicated_zh_name_and_restores() {
        let root = std::env::temp_dir().join(format!("bhm-vodka092-name-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let core_dir = root.join("vodka-0.9.2");
        fs::create_dir_all(&core_dir).unwrap();
        let orig = core_dir.join("vodka.exe");
        let zh = core_dir.join("vodka-zh.exe");
        fs::write(&orig, b"orig").unwrap();
        fs::write(&zh, b"zh").unwrap();

        assert_eq!(zh_exe_for_orig(&orig), zh);
        assert_eq!(orig_core_for_larp(&orig.to_string_lossy(), ""), orig);
        assert_eq!(orig_core_for_larp(&zh.to_string_lossy(), ""), orig);
        assert_eq!(orig_core_for_larp("C:\\other\\vodka-continued.exe", &core_dir.to_string_lossy()), orig);
        assert!(is_zh_larp_path(&zh.to_string_lossy()));
        assert!(!is_zh_larp_path(&orig.to_string_lossy()));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn native_output_hash_matches_reference_blake3() {
        let dir = std::env::temp_dir().join(format!("bhm-native-hash-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("larp.exe"), b"abc").unwrap();
        fs::write(dir.join("hustler_game.dll"), b"de").unwrap();
        fs::write(dir.join("render.pack"), b"fghi").unwrap();
        assert_eq!(native_output_hash(&dir).unwrap(), "ab8bd9e5364849fcba6d772b6a6421eea1c1cf88118b4be36353b4a38bd8c25e");
        let _ = fs::remove_dir_all(&dir);
    }
}
