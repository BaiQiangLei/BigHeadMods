use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub struct PlanItem {
    pub path: PathBuf,
    pub is_dir: bool,
    pub file_count: usize,
    pub dir_count: usize,
    pub bytes: u64,
}

pub struct CleanupPlan {
    pub root: PathBuf,
    pub items: Vec<PlanItem>,
    pub total_bytes: u64,
    pub total_files: usize,
    pub total_dirs: usize,
}

pub struct CleanupOutcome {
    pub deleted_items: usize,
    pub deleted_files: usize,
    pub failed: Vec<String>,
    pub failed_total: usize,
    pub freed_bytes: u64,
    pub cleared_state: bool,
    pub backed_up: usize,
    pub backup_failed: usize,
    pub backup_dir: String,
}

pub struct BackupInfo {
    pub name: String,
    pub modified_ms: u64,
    pub file_count: usize,
    pub bytes: u64,
    pub files: Vec<String>,
}

pub struct RestoreOutcome {
    pub restored: usize,
    pub skipped: usize,
    pub failed: Vec<String>,
    pub failed_total: usize,
}

fn safe_rel(rel: &str) -> Option<PathBuf> {
    if rel.trim().is_empty() || rel.contains('\0') {
        return None;
    }
    let norm = rel.replace('/', std::path::MAIN_SEPARATOR_STR.to_string().as_str());
    let p = Path::new(&norm);
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Normal(seg) => out.push(seg),
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() { None } else { Some(out) }
}

fn norm_rel_str(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn walk_files(p: &Path, f: &mut dyn FnMut(&Path)) {
    let Ok(entries) = fs::read_dir(p) else { return };
    for e in entries.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            walk_files(&e.path(), f);
        } else {
            f(&e.path());
        }
    }
}

fn walk_stats(p: &Path, on_file: &mut dyn FnMut(&Path, u64)) -> (usize, usize, u64) {
    let mut files = 0usize;
    let mut dirs = 0usize;
    let mut bytes = 0u64;
    let Ok(entries) = fs::read_dir(p) else { return (files, dirs, bytes) };
    for e in entries.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            let (f, d, b) = walk_stats(&e.path(), on_file);
            files += f;
            dirs += d + 1;
            bytes += b;
        } else {
            let len = e.metadata().map(|m| m.len()).unwrap_or(0);
            files += 1;
            bytes += len;
            on_file(&e.path(), len);
        }
    }
    (files, dirs, bytes)
}

fn is_save_like(p: &Path, len: u64) -> bool {
    if len == 0 || len > 32 * 1024 * 1024 {
        return false;
    }
    let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "ini" | "json" | "txt" | "cfg" | "toml" | "conf" | "yaml" | "yml" | "xml")
}

fn count_item_backup_files(item: &PlanItem) -> usize {
    if !item.is_dir {
        let len = fs::metadata(&item.path).map(|m| m.len()).unwrap_or(0);
        return if is_save_like(&item.path, len) { 1 } else { 0 };
    }
    let mut n = 0usize;
    let _ = walk_stats(&item.path, &mut |p, len| {
        if is_save_like(p, len) { n += 1; }
    });
    n
}

pub fn count_backup_files(plan: &CleanupPlan) -> usize {
    plan.items.iter().map(count_item_backup_files).sum()
}

fn backup_item_files(item: &PlanItem, root: &Path, backup_root: &Path) -> (usize, usize) {
    let mut copied = 0usize;
    let mut failed = 0usize;
    let copy_rel = |src: &Path, copied: &mut usize, failed: &mut usize| {
        let Ok(rel) = src.strip_prefix(root) else { return };
        let dst = backup_root.join(rel);
        if let Some(parent) = dst.parent() {
            if fs::create_dir_all(parent).is_err() {
                *failed += 1;
                return;
            }
        }
        if fs::copy(src, &dst).is_ok() { *copied += 1; } else { *failed += 1; }
    };
    if !item.is_dir {
        let len = fs::metadata(&item.path).map(|m| m.len()).unwrap_or(0);
        if is_save_like(&item.path, len) {
            copy_rel(&item.path, &mut copied, &mut failed);
        }
    } else {
        let _ = walk_stats(&item.path, &mut |p, len| {
            if is_save_like(p, len) {
                copy_rel(p, &mut copied, &mut failed);
            }
        });
    }
    (copied, failed)
}

fn make_item(p: PathBuf) -> PlanItem {
    let is_dir = p.is_dir() && !p.is_symlink();
    if is_dir {
        let (f, d, b) = walk_stats(&p, &mut |_, _| {});
        PlanItem { path: p, is_dir, file_count: f, dir_count: d + 1, bytes: b }
    } else {
        let bytes = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        PlanItem { path: p, is_dir, file_count: 1, dir_count: 0, bytes }
    }
}

fn push_children_except(dir: &Path, keep: &[&str], items: &mut Vec<PlanItem>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if keep.iter().any(|k| k.eq_ignore_ascii_case(&name)) {
            continue;
        }
        items.push(make_item(e.path()));
    }
}

fn validate_root(target: &str) -> Result<PathBuf, String> {
    let cleaned = target.trim().trim_matches('"').trim();
    if cleaned.is_empty() {
        return Err("尚未选择安装目录，请先选择启动器运行器目录".to_string());
    }
    let raw = PathBuf::from(cleaned);
    if !raw.is_dir() {
        return Err(format!("安装目录不存在或不是文件夹：{cleaned}"));
    }
    let root = fs::canonicalize(&raw).map_err(|e| format!("无法解析目录路径：{e}"))?;
    if root.parent().is_none() {
        return Err("出于安全考虑，不能对磁盘根目录（如 C:\\）执行此操作".to_string());
    }
    let norm = |s: String| s.replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase();
    let r = norm(root.to_string_lossy().to_string());
    for var in ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "USERPROFILE"] {
        if let Ok(v) = std::env::var(var) {
            if !v.trim().is_empty() && r == norm(v) {
                return Err("出于安全考虑，不能对系统目录或用户主目录执行此操作".to_string());
            }
        }
    }
    Ok(root)
}

fn unescape_json_str(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => break,
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn find_key_value_start(json: &str, key: &str) -> Option<usize> {
    let needle = format!("\"{key}\"");
    let pos = json.find(&needle)?;
    let rest = &json[pos + needle.len()..];
    let colon = rest.find(':')?;
    Some(pos + needle.len() + colon + 1)
}

fn json_string_field(json: &str, key: &str) -> Option<String> {
    let mut i = find_key_value_start(json, key)?;
    let b = json.as_bytes();
    while i < b.len() && (b[i] as char).is_whitespace() { i += 1; }
    if i >= b.len() || b[i] != b'"' { return None; }
    i += 1;
    let start = i;
    while i < b.len() {
        if b[i] == b'\\' { i += 2; continue; }
        if b[i] == b'"' { return Some(unescape_json_str(&json[start..i])); }
        i += 1;
    }
    None
}

fn json_string_array(json: &str, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Some(mut i) = find_key_value_start(json, key) else { return out };
    let b = json.as_bytes();
    while i < b.len() && (b[i] as char).is_whitespace() { i += 1; }
    if i >= b.len() || b[i] != b'[' { return out; }
    i += 1;
    while i < b.len() {
        while i < b.len() && ((b[i] as char).is_whitespace() || b[i] == b',') { i += 1; }
        if i >= b.len() || b[i] == b']' { break; }
        if b[i] != b'"' { i += 1; continue; }
        i += 1;
        let start = i;
        while i < b.len() {
            if b[i] == b'\\' { i += 2; continue; }
            if b[i] == b'"' { break; }
            i += 1;
        }
        if start <= i && i <= b.len() {
            out.push(unescape_json_str(&json[start..i]));
        }
        i += 1;
    }
    out
}

pub fn plan_cleanup(target: &str, include_loaders: bool) -> Result<CleanupPlan, String> {
    let root = validate_root(target)?;
    if root.join("game_scarlett_master.exe").is_file() || root.join("data.rpf").is_file() || root.join("anim.rpf").is_file() {
        return Err("当前选的是游戏本体目录（含 game_scarlett_master.exe / data.rpf），为保护游戏文件已拒绝清除。请改选启动器/运行器目录（如 vodka-continued-...）".to_string());
    }

    let mut items: Vec<PlanItem> = Vec::new();
    if include_loaders {
        push_children_except(&root.join("plugins"), &[], &mut items);
        push_children_except(&root.join("mods"), &[], &mut items);
        push_children_except(&root.join("scripts"), &[], &mut items);
    } else {
        push_children_except(&root.join("plugins"), &["vise-menu-settings.json", "locales"], &mut items);
        push_children_except(
            &root.join("mods"),
            &["ViceHook.dll", "ViceHook.ini", "ViceJS.asi", "ViceLua.asi", "ViceLuau.asi", "ViceModSdk.asi"],
            &mut items,
        );
        push_children_except(&root.join("scripts"), &["lib", "examples", "get-runtimes.ps1"], &mut items);
    }

    if let Ok(rd) = fs::read_dir(&root) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_file() { continue; }
            let is_asi = p.extension().map(|x| x.to_string_lossy().eq_ignore_ascii_case("asi")).unwrap_or(false);
            if is_asi {
                items.push(make_item(p));
            }
        }
    }

    if include_loaders {
        let mut extra_rels: Vec<String> = vec![
            "ViceHook.dll".into(), "ViceHook.ini".into(), "vise.ini".into(), "vise_core.dll".into(),
            "vise-bundle.json".into(), ".vise-install-manifest.json".into(),
        ];
        if let Ok(bundle_txt) = fs::read_to_string(root.join("vise-bundle.json")) {
            for k in ["entry_proxy", "core_library"] {
                if let Some(s) = json_string_field(&bundle_txt, k) { extra_rels.push(s); }
            }
            for s in json_string_array(&bundle_txt, "compat_libraries") { extra_rels.push(s); }
        }
        if let Ok(manifest_txt) = fs::read_to_string(root.join(".vise-install-manifest.json")) {
            for s in json_string_array(&manifest_txt, "installed_files") { extra_rels.push(s); }
        }
        for rel in extra_rels {
            let Some(rel_p) = safe_rel(&rel) else { continue };
            let is_exe = rel_p.extension().map(|x| x.to_string_lossy().eq_ignore_ascii_case("exe")).unwrap_or(false);
            if is_exe { continue; }
            let full = root.join(&rel_p);
            if !full.is_file() { continue; }
            if items.iter().any(|it| it.path == full || (it.is_dir && full.starts_with(&it.path))) { continue; }
            items.push(make_item(full));
        }
    }

    items.sort_by(|a, b| a.path.cmp(&b.path));
    items.dedup_by(|a, b| a.path == b.path);
    let total_bytes = items.iter().map(|i| i.bytes).sum();
    let total_files = items.iter().map(|i| i.file_count).sum();
    let total_dirs = items.iter().map(|i| i.dir_count).sum();
    Ok(CleanupPlan { root, items, total_bytes, total_files, total_dirs })
}

fn remove_one(p: &Path) -> Result<(), std::io::Error> {
    let meta = fs::symlink_metadata(p)?;
    if meta.file_type().is_symlink() || meta.is_file() {
        match fs::remove_file(p) {
            Ok(()) => Ok(()),
            Err(first) => {
                let mut perm = meta.permissions();
                perm.set_readonly(false);
                let _ = fs::set_permissions(p, perm);
                fs::remove_file(p).map_err(|_| first)
            }
        }
    } else {
        fs::remove_dir_all(p)
    }
}

pub fn execute_cleanup(plan: &CleanupPlan, backup: bool) -> CleanupOutcome {
    let mut deleted_items = 0usize;
    let mut deleted_files = 0usize;
    let mut failed = Vec::new();
    let mut failed_total = 0usize;
    let mut freed_bytes = 0u64;
    let mut backed_up = 0usize;
    let mut backup_failed = 0usize;
    let mut backup_dir_str = String::new();

    let backup_root: Option<PathBuf> = if backup && count_backup_files(plan) > 0 {
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let dir = plan.root.join(".bhm-cleanup-backup").join(format!("backup-{}-{}", secs, std::process::id()));
        if fs::create_dir_all(&dir).is_ok() {
            backup_dir_str = dir.to_string_lossy().to_string();
            Some(dir)
        } else {
            None
        }
    } else {
        None
    };

    for item in &plan.items {
        if !item.path.exists() { continue; }
        if let Some(bdir) = &backup_root {
            let (ok_c, fail_c) = backup_item_files(item, &plan.root, bdir);
            backed_up += ok_c;
            backup_failed += fail_c;
        }
        match remove_one(&item.path) {
            Ok(()) => {
                deleted_items += 1;
                deleted_files += item.file_count;
                freed_bytes += item.bytes;
            }
            Err(e) => {
                failed_total += 1;
                if failed.len() < 30 {
                    let rel = item.path.strip_prefix(&plan.root).unwrap_or(&item.path);
                    failed.push(format!("{}: {e}", norm_rel_str(rel)));
                }
            }
        }
    }

    let state_file = plan.root.join(".mod-pack-state.json");
    let cleared_state = !state_file.exists() || fs::remove_file(&state_file).is_ok();

    CleanupOutcome {
        deleted_items,
        deleted_files,
        failed,
        failed_total,
        freed_bytes,
        cleared_state,
        backed_up,
        backup_failed,
        backup_dir: backup_dir_str,
    }
}

pub fn list_backups(target: &str) -> Result<Vec<BackupInfo>, String> {
    let root = validate_root(target)?;
    let base = root.join(".bhm-cleanup-backup");
    let mut out: Vec<BackupInfo> = Vec::new();
    let Ok(rd) = fs::read_dir(&base) else { return Ok(out) };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if !ft.is_dir() || ft.is_symlink() { continue; }
        let dir = e.path();
        let mut files: Vec<String> = Vec::new();
        let mut bytes = 0u64;
        walk_files(&dir, &mut |p| {
            if let Ok(rel) = p.strip_prefix(&dir) {
                files.push(norm_rel_str(rel));
            }
            bytes += fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        });
        if files.is_empty() { continue; }
        files.sort();
        let modified_ms = fs::metadata(&dir)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        out.push(BackupInfo {
            name: e.file_name().to_string_lossy().to_string(),
            modified_ms,
            file_count: files.len(),
            bytes,
            files,
        });
    }
    out.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms).then(b.name.cmp(&a.name)));
    Ok(out)
}

pub fn restore_backup(
    target: &str,
    backup_name: &str,
    selected: Option<Vec<String>>,
    overwrite: bool,
) -> Result<RestoreOutcome, String> {
    let root = validate_root(target)?;
    let clean_name = backup_name.trim();
    if clean_name.is_empty() || Path::new(clean_name).components().count() != 1 || !matches!(Path::new(clean_name).components().next(), Some(Component::Normal(_))) {
        return Err("备份名称不合法".to_string());
    }
    let backups_root = fs::canonicalize(root.join(".bhm-cleanup-backup")).map_err(|_| "当前目录还没有任何清理备份".to_string())?;
    let backup_dir = fs::canonicalize(backups_root.join(clean_name)).map_err(|_| format!("备份不存在：{clean_name}"))?;
    if !backup_dir.starts_with(&backups_root) || backup_dir == backups_root {
        return Err("备份路径越界，已拒绝恢复".to_string());
    }

    let targets: Vec<PathBuf> = match selected {
        Some(list) => list.iter().filter_map(|r| safe_rel(r)).map(|r| PathBuf::from(r)).collect(),
        None => {
            let mut v = Vec::new();
            walk_files(&backup_dir, &mut |p| {
                if let Ok(rel) = p.strip_prefix(&backup_dir) {
                    v.push(rel.to_path_buf());
                }
            });
            v
        }
    };

    let mut restored = 0usize;
    let mut skipped = 0usize;
    let mut failed = Vec::new();
    let mut failed_total = 0usize;

    for rel in targets {
        if rel.extension().map(|x| x.to_string_lossy().eq_ignore_ascii_case("exe")).unwrap_or(false) {
            skipped += 1;
            continue;
        }
        let src = backup_dir.join(&rel);
        let Ok(src_canon) = fs::canonicalize(&src) else {
            failed_total += 1;
            if failed.len() < 30 { failed.push(format!("{}: 备份内文件不存在", norm_rel_str(&rel))); }
            continue;
        };
        if !src_canon.starts_with(&backup_dir) || !src.is_file() {
            failed_total += 1;
            if failed.len() < 30 { failed.push(format!("{}: 路径无效", norm_rel_str(&rel))); }
            continue;
        }
        let dst = root.join(&rel);
        if dst.exists() && !overwrite {
            skipped += 1;
            continue;
        }
        if let Some(parent) = dst.parent() {
            let _ = fs::create_dir_all(parent);
        }
        match fs::copy(&src, &dst) {
            Ok(_) => restored += 1,
            Err(e) => {
                failed_total += 1;
                if failed.len() < 30 { failed.push(format!("{}: {e}", norm_rel_str(&rel))); }
            }
        }
    }

    Ok(RestoreOutcome { restored, skipped, failed, failed_total })
}
