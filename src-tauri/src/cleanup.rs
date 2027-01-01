use std::fs;
use std::path::{Path, PathBuf};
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

fn is_protected_location(root: &Path) -> bool {
    let norm = |s: String| s.replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase();
    let r = norm(root.to_string_lossy().to_string());
    for var in ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "USERPROFILE"] {
        if let Ok(v) = std::env::var(var) {
            if !v.trim().is_empty() && r == norm(v) {
                return true;
            }
        }
    }
    false
}

pub fn plan_cleanup(target: &str) -> Result<CleanupPlan, String> {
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
        return Err("出于安全考虑，不能对磁盘根目录（如 C:\\）执行一键清除".to_string());
    }
    if is_protected_location(&root) {
        return Err("出于安全考虑，不能对系统目录或用户主目录执行一键清除".to_string());
    }
    if root.join("game_scarlett_master.exe").is_file() || root.join("data.rpf").is_file() || root.join("anim.rpf").is_file() {
        return Err("当前选的是游戏本体目录（含 game_scarlett_master.exe / data.rpf），为保护游戏文件已拒绝清除。请改选启动器/运行器目录（如 vodka-continued-...）".to_string());
    }

    let mut items: Vec<PlanItem> = Vec::new();
    push_children_except(&root.join("plugins"), &["vise-menu-settings.json"], &mut items);
    push_children_except(
        &root.join("mods"),
        &["ViceHook.dll", "ViceHook.ini", "ViceJS.asi", "ViceLua.asi", "ViceLuau.asi", "ViceModSdk.asi"],
        &mut items,
    );
    push_children_except(&root.join("scripts"), &["lib", "examples", "get-runtimes.ps1"], &mut items);

    if let Ok(rd) = fs::read_dir(&root) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let is_asi = p.extension().map(|x| x.to_string_lossy().eq_ignore_ascii_case("asi")).unwrap_or(false);
            if is_asi {
                items.push(make_item(p));
            }
        }
    }

    items.sort_by(|a, b| a.path.cmp(&b.path));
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
        if !item.path.exists() {
            continue;
        }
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
                    let rel = item.path.strip_prefix(&plan.root).unwrap_or(&item.path).to_string_lossy().replace('\\', "/");
                    failed.push(format!("{rel}: {e}"));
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
