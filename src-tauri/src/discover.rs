use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Serialize, Clone, Debug)]
pub struct TargetCandidate {
    pub path: String,
    pub exe_name: String,
    pub has_vise: bool,
    pub source: String,
}

const SKIP_DIR_NAMES: &[&str] = &[
    "$recycle.bin",
    "system volume information",
    "windows",
    "programdata",
    "recovery",
    "node_modules",
    ".git",
    "target",
    "__pycache__",
    "windowsapps",
];

const NOT_RUNNER_SUBSTR: &[&str] = &[
    "launcher",
    "setup",
    "install",
    "unins",
    "updat",
    "test",
    "_test",
    "-test",
    "debug",
    "bench",
    "crash",
    "helper",
    "vc_redist",
    "build-script",
    "cargo",
    "rustc",
    "gpufixer",
    "shadermaker",
    "packtool",
    "larp-convert",
    "larp-baker",
    "larp-pack",
    "tequila-native",
    "darner-native",
    "victory-bogdy-launcher",
    "dxc",
    "trainer",
    "game_",
    "gta6.exe",
    "gtavi.exe",
];

const RUNNER_PREFIXES: &[&str] = &[
    "vodka",
    "tequila",
    "larp",
    "cnf",
    "lmb",
    "cointosser",
    "inevitable",
    "fidelity-hustler",
    "darlinglucia",
    "fatality",
    "flint-vi",
    "justcity",
    "kestrel",
    "kovak",
    "leila",
    "leonida",
    "palmline",
    "pengvin",
    "ravana",
    "revive-runtime",
    "sixmoon",
    "vivid",
    "whiskey",
    "vice-",
    "vesper",
    "foxhound",
    "ditto",
    "xmem",
    "hustler",
    "vibox",
    "yotikz",
    "dagorhir",
    "off-record",
    "ghostx-engine",
    "vcrr",
    "jhx",
    "legend",
    "sludgemu",
    "jbox",
];

fn is_runner_exe(name_lower: &str) -> bool {
    if !name_lower.ends_with(".exe") || !name_lower.is_ascii() || name_lower.starts_with("game_") {
        return false;
    }
    if NOT_RUNNER_SUBSTR.iter().any(|s| name_lower.contains(s)) {
        return false;
    }
    if matches!(name_lower, "xcl.exe" | "port.exe" | "vice.exe" | "larp.exe" | "vodka.exe") {
        return true;
    }
    RUNNER_PREFIXES.iter().any(|p| name_lower.starts_with(p))
}

fn matches_folder_keyword(name_lower: &str) -> bool {
    [
        "vodka", "larp", "tequila", "game", "gta", "darner", "vise", "runner", "modding", "emulator",
        "xsemu", "ignition", "cnf", "sandbar", "cgbj", "whiplash", "revive", "kovak", "suspect",
        "victory", "launcher",
    ]
    .iter()
    .any(|k| name_lower.contains(k))
}

fn is_skippable_dir(name_lower: &str) -> bool {
    SKIP_DIR_NAMES.contains(&name_lower)
        || matches!(name_lower, "program files" | "program files (x86)" | "users")
}

fn has_vise_marker(dir: &Path) -> bool {
    dir.join("vise_core.dll").is_file()
        || dir.join(".vise-install-manifest.json").is_file()
        || dir.join("vise-bundle.json").is_file()
}

fn find_runner_in(dir: &Path, inherited_vise: bool) -> Option<(String, bool)> {
    let rd = fs::read_dir(dir).ok()?;
    let mut exes: Vec<String> = Vec::new();
    let mut plugins = false;
    let mut mods = false;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let low = name.to_lowercase();
        if let Ok(ft) = entry.file_type() {
            if ft.is_dir() {
                if low == "plugins" {
                    plugins = true;
                } else if low == "mods" {
                    mods = true;
                }
            }
        }
        if low.ends_with(".exe") {
            exes.push(low);
        }
    }
    let known: Vec<&String> = exes.iter().filter(|e| is_runner_exe(e)).collect();
    let has_vise = has_vise_marker(dir) || inherited_vise;
    if !known.is_empty() {
        let best = known
            .iter()
            .find(|e| e.starts_with("vodka"))
            .or_else(|| known.iter().find(|e| e.starts_with("larp")))
            .copied()
            .unwrap_or(known[0]);
        return Some((best.clone(), has_vise));
    }
    let generic: Vec<&String> = exes
        .iter()
        .filter(|e| !NOT_RUNNER_SUBSTR.iter().any(|s| e.contains(s)))
        .collect();
    if generic.len() == 1 && has_vise && (plugins || mods) {
        return Some((generic[0].clone(), has_vise));
    }
    None
}

fn inspect_dir(dir: &Path) -> Option<(String, bool, bool)> {
    let root_hv = has_vise_marker(dir);
    if let Some((exe, hv)) = find_runner_in(dir, false) {
        return Some((exe, hv, true));
    }
    let bin = dir.join("bin");
    if bin.is_dir() {
        if let Some((exe, hv)) = find_runner_in(&bin, root_hv) {
            let root_hv = has_vise_marker(dir);
            return Some((exe, hv || root_hv, false));
        }
    }
    None
}

fn push_config_candidate(cfg_path: &Path, out: &mut Vec<(PathBuf, String, String)>, seen: &mut HashSet<String>) {
    let Ok(text) = fs::read_to_string(cfg_path) else { return };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) else { return };
    let Some(p) = val
        .get("paths")
        .and_then(|p| p.get("larpExe").or_else(|| p.get("larp_exe")))
        .and_then(|v| v.as_str())
    else { return };
    let exe = PathBuf::from(p);
    if !exe.is_file() {
        return;
    }
    let Some(parent) = exe.parent() else { return };
    let key = parent.to_string_lossy().to_lowercase();
    if seen.insert(key) {
        out.push((
            parent.to_path_buf(),
            exe.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
            "启动器配置".to_string(),
        ));
    }
}

fn drive_is_fixed(root: &str) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = std::ffi::OsStr::new(root).encode_wide().chain(std::iter::once(0)).collect();
        unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(wide.as_ptr()) == 3 }
    }
    #[cfg(not(windows))]
    {
        Path::new(root).exists()
    }
}

pub(crate) fn do_scan(current_target: &str) -> Vec<TargetCandidate> {
    let deadline = Instant::now() + Duration::from_millis(4000);
    let mut out: Vec<(PathBuf, String, String)> = Vec::new();
    let mut direct_seen: HashSet<String> = HashSet::new();

    // 1. Current target (if already set and exists)
    let cur_trim = current_target.trim();
    if !cur_trim.is_empty() {
        let p = PathBuf::from(cur_trim);
        if p.is_dir() {
            if let Some((exe, _, _)) = inspect_dir(&p) {
                let tp = crate::engine::normalize_mod_target(&p);
                direct_seen.insert(tp.to_string_lossy().to_lowercase());
                out.push((tp, exe, "当前设置".to_string()));
            }
        }
    }

    // 2. VODKA / Tequila launcher-config.json
    for env_key in ["APPDATA", "LOCALAPPDATA"] {
        if let Ok(base) = std::env::var(env_key) {
            for sub in ["app.skuza.vodka", "VODKA", "app.tequila.launcher"] {
                let cfg = Path::new(&base).join(sub).join("launcher-config.json");
                push_config_candidate(&cfg, &mut out, &mut direct_seen);
            }
        }
    }

    let mut queue: VecDeque<(PathBuf, u32, String)> = VecDeque::new();
    let mut queued_dirs: HashSet<String> = HashSet::new();

    for item in &out {
        let key = item.0.to_string_lossy().to_lowercase();
        if queued_dirs.insert(key) {
            queue.push_back((item.0.clone(), 0, item.2.clone()));
        }
    }

    // 3. AppData launcher folders
    for env_key in ["APPDATA", "LOCALAPPDATA"] {
        if let Ok(base) = std::env::var(env_key) {
            for root_sub in ["", "Programs"] {
                let root = if root_sub.is_empty() { PathBuf::from(&base) } else { Path::new(&base).join("Programs") };
                if let Ok(rd) = fs::read_dir(&root) {
                    for e in rd.flatten().take(150) {
                        let name = e.file_name().to_string_lossy().to_lowercase();
                        if e.path().is_dir() && matches_folder_keyword(&name) {
                            let p = e.path();
                            if queued_dirs.insert(p.to_string_lossy().to_lowercase()) {
                                queue.push_back((p, 1, "AppData".to_string()));
                            }
                        }
                    }
                }
            }
        }
    }

    // 4. Nearby executable folder
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if queued_dirs.insert(dir.to_string_lossy().to_lowercase()) {
                queue.push_back((dir.to_path_buf(), 1, "邻近目录".to_string()));
            }
        }
    }

    // 5. Desktop / Downloads / Documents
    if let Ok(up) = std::env::var("USERPROFILE") {
        for sub in ["Desktop", "Downloads", "Documents"] {
            let r = Path::new(&up).join(sub);
            if r.is_dir() && queued_dirs.insert(r.to_string_lossy().to_lowercase()) {
                queue.push_back((r, 1, "用户目录".to_string()));
            }
        }
    }

    // 6. Fixed drives targeted scan
    for letter in b'C'..=b'Z' {
        if Instant::now() > deadline {
            break;
        }
        let root_str = format!("{}:\\", letter as char);
        if !drive_is_fixed(&root_str) {
            continue;
        }
        let Ok(rd) = fs::read_dir(&root_str) else { continue };
        for e in rd.flatten() {
            if Instant::now() > deadline {
                break;
            }
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if !ft.is_dir() || ft.is_symlink() {
                continue;
            }
            let low = e.file_name().to_string_lossy().to_lowercase();
            if is_skippable_dir(&low) {
                continue;
            }
            let depth = if matches_folder_keyword(&low) { 3 } else { 0 };
            let src = if depth > 0 { "磁盘扫描" } else { "磁盘根目录" };
            if queued_dirs.insert(p.to_string_lossy().to_lowercase()) {
                queue.push_back((p, depth, src.to_string()));
            }
        }
    }

    let mut visited = direct_seen;
    let mut candidates: Vec<TargetCandidate> = Vec::new();
    let mut cand_keys: HashSet<String> = HashSet::new();
    for (p, exe, src) in out {
        let key = p.to_string_lossy().to_lowercase();
        visited.insert(key.clone());
        cand_keys.insert(key);
        candidates.push(TargetCandidate {
            path: p.to_string_lossy().trim_end_matches('\\').to_string(),
            exe_name: exe,
            has_vise: has_vise_marker(&p),
            source: src,
        });
    }

    let mut inspected = 0usize;
    while let Some((dir, depth_left, src)) = queue.pop_front() {
        if Instant::now() > deadline || inspected >= 2500 {
            break;
        }
        let key = dir.to_string_lossy().to_lowercase();
        if !visited.insert(key.clone()) {
            continue;
        }
        inspected += 1;

        if let Some((exe, hv, _)) = inspect_dir(&dir) {
            let tp = crate::engine::normalize_mod_target(&dir);
            let tkey = tp.to_string_lossy().to_lowercase();
            if cand_keys.insert(tkey) {
                candidates.push(TargetCandidate {
                    path: tp.to_string_lossy().trim_end_matches('\\').to_string(),
                    exe_name: exe,
                    has_vise: has_vise_marker(&tp) || hv,
                    source: src.clone(),
                });
            }
        }

        if depth_left == 0 || Instant::now() > deadline {
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let mut child_count = 0usize;
        for e in rd.flatten() {
            if child_count >= 30 || Instant::now() > deadline {
                break;
            }
            let Ok(ft) = e.file_type() else { continue };
            if !ft.is_dir() || ft.is_symlink() {
                continue;
            }
            let low = e.file_name().to_string_lossy().to_lowercase();
            if is_skippable_dir(&low) || low.starts_with('.') || low == "bin" {
                continue;
            }
            let child = e.path();
            let ckey = child.to_string_lossy().to_lowercase();
            if !visited.contains(&ckey) && !queued_dirs.contains(&ckey) {
                child_count += 1;
                queued_dirs.insert(ckey);
                queue.push_back((child, depth_left - 1, src.clone()));
            }
        }
    }

    // Priority: 当前设置 -> 启动器配置 -> 已装 VISE -> 其它
    let rank = |c: &TargetCandidate| -> u8 {
        if c.source == "当前设置" {
            0
        } else if c.source == "启动器配置" {
            1
        } else if c.has_vise {
            2
        } else {
            3
        }
    };
    candidates.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase())));
    candidates.dedup_by(|a, b| a.path.eq_ignore_ascii_case(&b.path));
    candidates
}

#[tauri::command]
pub async fn discover_targets(current_target: String) -> Result<Vec<TargetCandidate>, String> {
    tokio::task::spawn_blocking(move || do_scan(&current_target))
        .await
        .map_err(|e| format!("扫描任务失败: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runner_exe_patterns() {
        assert!(is_runner_exe("vodka-continued.exe"));
        assert!(is_runner_exe("vodka.exe"));
        assert!(is_runner_exe("larp-continued.exe"));
        assert!(!is_runner_exe("vodka-launcher.exe"));
        assert!(!is_runner_exe("vodka-setup.exe"));
        assert!(!is_runner_exe("unins000.exe"));
        assert!(!is_runner_exe("larp-launcher.exe"));
        assert!(!is_runner_exe("tequila-native.exe"));
    }

    #[test]
    #[ignore]
    fn smoke_real_disk_scan() {
        let t = std::time::Instant::now();
        let res = do_scan("");
        println!("scanned {} candidates in {:?}", res.len(), t.elapsed());
        for c in res.iter().take(20) {
            println!("  {} | {} | vise={} | {}", c.path, c.exe_name, c.has_vise, c.source);
        }
        assert!(res.iter().any(|c| c.path.to_lowercase().contains("vodka")));
    }
}
