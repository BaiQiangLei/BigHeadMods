use regex::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::ZipArchive;

use crate::config::{norm_rel, v_str, STATE_FILE};
use crate::net::{blocking_client, download_to_file, latest_release_blocking};

pub fn order_mods(mods: &Value) -> Vec<Value> {
    let arr = mods.as_array().cloned().unwrap_or_default();
    let by_id: HashMap<String, Value> = arr
        .iter()
        .map(|m| (v_str(m, "id").to_string(), m.clone()))
        .collect();
    let mut done: HashSet<String> = HashSet::new();
    let mut out: Vec<Value> = Vec::new();

    fn visit(mid: &str, by_id: &HashMap<String, Value>, done: &mut HashSet<String>, out: &mut Vec<Value>) {
        if done.contains(mid) {
            return;
        }
        if let Some(m) = by_id.get(mid) {
            if let Some(reqs) = m.get("requires").and_then(|r| r.as_array()) {
                for r in reqs {
                    if let Some(d) = r.as_str() {
                        if by_id.contains_key(d) {
                            visit(d, by_id, done, out);
                        }
                    }
                }
            }
            done.insert(mid.to_string());
            out.push(m.clone());
        }
    }

    for m in &arr {
        let id = v_str(m, "id");
        if !id.is_empty() {
            visit(id, &by_id, &mut done, &mut out);
        }
    }
    out
}

fn wildcard_match(text: &str, pattern: &str) -> bool {
    // classic two-pointer wildcard match supporting * and ?
    let t: Vec<char> = text.chars().collect();
    let p: Vec<char> = pattern.chars().collect();
    let (mut i, mut j) = (0usize, 0usize);
    let (mut star, mut mark) = (None, 0usize);
    while i < t.len() {
        if j < p.len() && (p[j] == '?' || p[j] == t[i]) {
            i += 1;
            j += 1;
        } else if j < p.len() && p[j] == '*' {
            star = Some(j);
            j += 1;
            mark = i;
        } else if let Some(s) = star {
            j = s + 1;
            mark += 1;
            i = mark;
        } else {
            return false;
        }
    }
    while j < p.len() && p[j] == '*' {
        j += 1;
    }
    j == p.len()
}

fn filter_excluded(rel: &str, exclude: &[String]) -> bool {
    let base = rel.rsplit('/').next().unwrap_or(rel);
    !exclude
        .iter()
        .any(|pat| wildcard_match(rel, pat) || wildcard_match(base, pat))
}

fn extract_zip(
    src: &Path,
    tmp: &Path,
    strip_root: &str,
    exclude: &[String],
    only: Option<&Vec<String>>,
    subpath: &str,
    dest_dir: &str,
) -> Result<(), String> {
    fs::create_dir_all(tmp).map_err(|e| e.to_string())?;
    let file = fs::File::open(src).map_err(|e| format!("打开压缩包失败 {}: {e}", src.display()))?;
    let mut zf = ZipArchive::new(file).map_err(|e| format!("读取 ZIP 失败: {e}"))?;

    let mut names: Vec<String> = Vec::new();
    for i in 0..zf.len() {
        if let Ok(entry) = zf.by_index(i) {
            if !entry.is_dir() && !entry.name().ends_with('/') {
                let clean = norm_rel(entry.name());
                if clean.split('/').any(|seg| seg == "..") {
                    continue;
                }
                names.push(clean);
            }
        }
    }

    let mut prefix = String::new();
    if subpath.is_empty() {
        if strip_root == "auto" {
            let mut top_dirs = HashSet::new();
            for n in &names {
                let parts: Vec<&str> = n.split('/').collect();
                top_dirs.insert(if parts.len() > 1 { parts[0] } else { "" });
            }
            let only_top = if top_dirs.len() == 1 && !top_dirs.contains("") {
                top_dirs.iter().next().copied().unwrap_or("")
            } else {
                ""
            };
            prefix = if only_top.is_empty() || only_top == "plugins" || only_top == "mods" {
                String::new()
            } else {
                format!("{only_top}/")
            };
        } else if !strip_root.is_empty() {
            prefix = format!("{}/", strip_root.trim_end_matches('/'));
        }
    }

    for i in 0..zf.len() {
        let mut entry = zf.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() || entry.name().ends_with('/') {
            continue;
        }
        let clean = norm_rel(entry.name());
        if clean.split('/').any(|seg| seg == "..") {
            continue;
        }
        let out_path = tmp.join(&clean);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = fs::File::create(&out_path).map_err(|e| format!("解压写入失败: {e}"))?;
        std::io::copy(&mut entry, &mut out).map_err(|e| format!("解压数据失败: {e}"))?;
    }

    let mut to_move: Vec<(PathBuf, String)> = Vec::new();
    for entry in WalkDir::new(tmp).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel_from_tmp = norm_rel(
            &entry
                .path()
                .strip_prefix(tmp)
                .unwrap_or(entry.path())
                .to_string_lossy(),
        );
        let mut rel = if !subpath.is_empty() {
            let marker = format!("/{}/", subpath.trim_matches('/'));
            let nn = format!("/{rel_from_tmp}");
            if let Some(idx) = nn.find(&marker) {
                nn[idx + marker.len()..].to_string()
            } else {
                continue;
            }
        } else {
            let candidate = if !prefix.is_empty() {
                if let Some(stripped) = rel_from_tmp.strip_prefix(&prefix) {
                    stripped.to_string()
                } else {
                    continue;
                }
            } else {
                rel_from_tmp.clone()
            };
            if candidate.is_empty() {
                continue;
            }
            candidate
        };
        if let Some(o) = only {
            if !o.iter().any(|x| x == &rel) {
                continue;
            }
        }
        if !dest_dir.is_empty() {
            rel = norm_rel(&format!("{}/{}", dest_dir.trim_end_matches('/'), rel));
        }
        if !rel.is_empty() && filter_excluded(&rel, exclude) {
            to_move.push((entry.path().to_path_buf(), rel));
        }
    }

    let tmp2 = tmp.with_file_name(format!(
        "{}-out",
        tmp.file_name().unwrap_or_default().to_string_lossy()
    ));
    if tmp2.exists() {
        let _ = fs::remove_dir_all(&tmp2);
    }
    for (src_p, rel) in &to_move {
        let out = tmp2.join(rel);
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::rename(src_p, &out).or_else(|_| fs::copy(src_p, &out).map(|_| ())).map_err(|e| {
            format!("整理解压文件失败 {}: {e}", rel)
        })?;
    }
    let _ = fs::remove_dir_all(tmp);
    fs::rename(&tmp2, tmp).map_err(|e| format!("重命名临时目录失败: {e}"))?;
    Ok(())
}

fn copy_dir_filtered(src: &Path, dst: &Path, strip_root: &str, exclude: &[String]) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in WalkDir::new(src).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel_raw = norm_rel(
            &entry
                .path()
                .strip_prefix(src)
                .unwrap_or(entry.path())
                .to_string_lossy(),
        );
        let mut rel = rel_raw.clone();
        if !strip_root.is_empty() && strip_root != "auto" {
            let prefix = format!("{}/", strip_root.trim_end_matches('/'));
            if let Some(stripped) = rel.strip_prefix(&prefix) {
                rel = norm_rel(stripped);
            }
        }
        if filter_excluded(&rel, exclude) {
            let out = dst.join(&rel);
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::copy(entry.path(), &out).map_err(|e| format!("复制本地包文件失败 {rel}: {e}"))?;
        }
    }
    Ok(())
}

fn write_tree(tmp: &Path, target: &Path, preserve: &HashSet<String>) -> Result<Vec<String>, String> {
    let mut written = Vec::new();
    for entry in WalkDir::new(tmp).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = norm_rel(
            &entry
                .path()
                .strip_prefix(tmp)
                .unwrap_or(entry.path())
                .to_string_lossy(),
        );
        let dst = target.join(&rel);
        if preserve.contains(&rel) && dst.exists() {
            continue;
        }
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::copy(entry.path(), &dst).map_err(|e| format!("写入 {} 失败: {e}", dst.display()))?;
        written.push(rel);
    }
    written.sort();
    Ok(written)
}

fn set_ini(path: &Path, values: &serde_json::Map<String, Value>) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let existing = if path.exists() {
        fs::read_to_string(path).unwrap_or_default()
    } else {
        String::new()
    };
    let mut remaining: Vec<(String, String)> = values
        .iter()
        .map(|(k, v)| {
            let vs = v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string());
            (k.clone(), vs)
        })
        .collect();

    let mut out_lines: Vec<String> = Vec::new();
    for line in existing.lines() {
        let s = line.trim();
        let mut handled = false;
        if !s.is_empty() && !s.starts_with('#') && !s.starts_with(';') && s.contains('=') {
            if let Some((k, _)) = s.split_once('=') {
                let key = k.trim();
                if let Some(pos) = remaining.iter().position(|(rk, _)| rk == key) {
                    let (_, val) = remaining.remove(pos);
                    out_lines.push(format!("{key}={val}"));
                    handled = true;
                }
            }
        }
        if !handled {
            out_lines.push(line.to_string());
        }
    }
    for (k, v) in remaining {
        out_lines.push(format!("{k}={v}"));
    }
    let text = format!("{}\n", out_lines.join("\n"));
    let _ = fs::write(path, text);
}

pub fn set_ini_defaults(path: &Path, values: &serde_json::Map<String, Value>) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let existed = path.exists();
    let existing = if existed {
        fs::read_to_string(path).unwrap_or_default()
    } else {
        String::new()
    };
    let mut present = HashSet::new();
    for line in existing.lines() {
        let s = line.trim();
        if !s.is_empty() && !s.starts_with('#') && !s.starts_with(';') {
            if let Some((k, _)) = s.split_once('=') {
                present.insert(k.trim().to_string());
            }
        }
    }
    let mut lines: Vec<String> = if existed {
        existing.lines().map(|l| l.to_string()).collect()
    } else {
        Vec::new()
    };
    let mut added = 0;
    for (k, v) in values {
        if present.contains(k.as_str()) {
            continue;
        }
        let vs = v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string());
        lines.push(format!("{k}={vs}"));
        added += 1;
    }
    if added > 0 || !existed {
        let _ = fs::write(path, format!("{}\n", lines.join("\n")));
    }
}

pub(crate) fn sha256_of(p: &Path) -> Result<String, String> {
    let mut f = fs::File::open(p).map_err(|e| format!("无法读取文件计算哈希: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn effective_entry_blocking(entry: &Value, dl_client: &reqwest::blocking::Client) -> Result<Value, String> {
    if entry.get("repo").is_some() || entry.get("release_api").is_some() {
        let rel = latest_release_blocking(dl_client, entry)?;
        let mut e = entry.clone();
        if let Some(obj) = e.as_object_mut() {
            obj.insert("version".into(), rel["version"].clone());
            obj.insert("url".into(), rel["url"].clone());
            match rel.get("sha256").and_then(|s| s.as_str()) {
                Some(s) if !s.is_empty() => {
                    obj.insert("sha256".into(), Value::String(s.to_string()));
                }
                _ => {
                    obj.remove("sha256");
                }
            }
        }
        return Ok(e);
    }
    Ok(entry.clone())
}

fn resolve_source(
    entry: &Value,
    base_dir: &Path,
    packages_dir: Option<&Path>,
    cache_dir: &Path,
    dl_client: &reqwest::blocking::Client,
    log: &dyn Fn(String),
) -> Result<PathBuf, String> {
    let version = entry.get("version").map(|v| v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string())).unwrap_or_default();
    let url = v_str(entry, "url");
    let id = v_str(entry, "id");
    if !url.is_empty() {
        let sha = v_str(entry, "sha256");
        let tag = if sha.len() >= 12 {
            sha[..12].to_string()
        } else {
            let mut h = Sha256::new();
            h.update(url.as_bytes());
            hex::encode(h.finalize())[..12].to_string()
        };
        let ext = if entry.get("ext").is_some() {
            v_str(entry, "ext").to_string()
        } else if v_str(entry, "type") != "file" {
            ".zip".to_string()
        } else {
            ".bin".to_string()
        };
        let dst = cache_dir.join(format!("{id}-{version}-{tag}{ext}"));
        if !dst.exists() {
            download_to_file(dl_client, url, &dst, id, log)?;
        } else {
            let sz = fs::metadata(&dst).map(|m| m.len()).unwrap_or(0);
            log(format!("[缓存] {id} 命中本地缓存包（{:.1} MB），跳过下载", sz as f64 / 1048576.0));
        }
        return Ok(dst);
    }
    let path_str = v_str(entry, "path");
    if !path_str.is_empty() {
        let p = PathBuf::from(path_str);
        let full = if p.is_absolute() {
            p
        } else {
            let base = packages_dir.unwrap_or(base_dir);
            base.join(p)
        };
        if !full.exists() {
            return Err(format!("本地包不存在: {}", full.display()));
        }
        return Ok(full);
    }
    Err(format!("{id}: 缺少 url 或 path"))
}

pub fn entry_has_mode_install(entry: &Value, mode: &str) -> bool {
    mode == "vicehook"
        && entry.get("mode_install").and_then(|mi| mi.get(mode)).and_then(|o| o.as_object()).map(|o| !o.is_empty()).unwrap_or(false)
}

pub fn effective_entry_for_mode(entry: &Value, mode: &str) -> Value {
    if !entry_has_mode_install(entry, mode) {
        return entry.clone();
    }
    let mut merged = entry.clone();
    if let Some(mo) = merged.as_object_mut() {
        if let Some(ov) = entry.get("mode_install").and_then(|mi| mi.get(mode)).and_then(|o| o.as_object()) {
            for (k, v) in ov {
                mo.insert(k.clone(), v.clone());
            }
        }
    }
    merged
}

fn mode_tag_for(entry: &Value, mode: &str) -> &'static str {
    if entry_has_mode_install(entry, mode) { "vicehook" } else { "" }
}

fn apply_mode_to_mods(raw: &Value, mode: &str) -> Value {
    match raw.as_array() {
        Some(arr) => Value::Array(arr.iter().map(|m| effective_entry_for_mode(m, mode)).collect()),
        None => raw.clone(),
    }
}

pub fn is_cnf_root(path: &Path) -> bool {
    !path.join("cnf.exe").is_file() && path.join("bin").join("cnf.exe").is_file()
}

pub fn is_cnf_target(path: &Path) -> bool {
    path.join("cnf.exe").is_file()
}

pub fn normalize_mod_target(path: &Path) -> PathBuf {
    if !is_cnf_root(path) {
        return path.to_path_buf();
    }
    let bin = path.join("bin");
    let st_old = path.join(STATE_FILE);
    let st_new = bin.join(STATE_FILE);
    if st_old.is_file() && !st_new.exists() {
        let _ = fs::rename(&st_old, &st_new);
    }
    let cache_old = path.join(".mod-pack-cache");
    let cache_new = bin.join(".mod-pack-cache");
    if cache_old.is_dir() && !cache_new.exists() {
        let _ = fs::rename(&cache_old, &cache_new);
    }
    bin
}

pub fn apply_cnf_to_mods(raw: &Value) -> Value {
    match raw.as_array() {
        Some(arr) => Value::Array(arr.iter().map(|m| {
            let mut e = m.clone();
            if v_str(&e, "id") == "jf-pc-native-controls" {
                if let Some(obj) = e.as_object_mut() {
                    obj.insert("dest_dir".into(), json!("plugins"));
                    obj.insert("moves".into(), json!([{"from": "plugins/native_input.dll", "to": "plugins/native_input.asi"}]));
                    obj.insert("detect".into(), json!(["plugins/native_input.asi"]));
                    obj.insert("ini".into(), json!({"plugins/native-input/native-input.ini": {"Language": "zh-Hans"}}));
                    obj.insert("preserve".into(), json!(["plugins/native-input/native-input.ini", "plugins/native-input/native-bindings.ini", "plugins/native-input/bindings.ini"]));
                    if let Some(rules) = obj.get("local_rules").and_then(|r| r.as_array()).cloned() {
                        let fixed: Vec<Value> = rules.into_iter().map(|mut r| {
                            if let Some(ro) = r.as_object_mut() {
                                ro.insert("path".into(), json!("plugins/native_input.asi"));
                            }
                            r
                        }).collect();
                        obj.insert("local_rules".into(), Value::Array(fixed));
                    }
                    obj.insert("installer_note".into(), json!("CNF 专用：自动安装到 bin/plugins/native_input.asi（由 VISE 作为插件加载），并预写简体中文 Language=zh-Hans。菜单键 F2；不要与 TrueKeys 同时启用。"));
                }
            }
            e
        }).collect()),
        None => raw.clone(),
    }
}

pub fn entries_for_target_mode(raw: &Value, mode: &str, target: &Path) -> Value {
    let mode_applied = apply_mode_to_mods(raw, mode);
    if is_cnf_target(target) { apply_cnf_to_mods(&mode_applied) } else { mode_applied }
}

fn install_one(
    orig_entry: &Value,
    target: &Path,
    state: &mut Value,
    overrides: &HashMap<String, String>,
    base_dir: &Path,
    proxy: &str,
    force: bool,
    log: &dyn Fn(String),
    mode: &str,
) -> Result<(), String> {
    let mid = v_str(orig_entry, "id").to_string();
    let entry0_raw = crate::config::effective_local_entry(orig_entry, overrides);
    let entry0 = effective_entry_for_mode(&entry0_raw, mode);
    let cur_mode_tag = mode_tag_for(orig_entry, mode);
    let typ = v_str(&entry0, "type").to_string();
    let dl_client = blocking_client(proxy)?;

    let prev = state.get(&mid).cloned();
    let entry = if !v_str(&entry0, "path").is_empty() && overrides.get(&mid).map(|s| !s.is_empty()).unwrap_or(false) {
        entry0.clone()
    } else {
        effective_entry_blocking(&entry0, &dl_client).map_err(|e| format!("{e}"))?
    };
    if entry.get("repo").is_some() || entry.get("release_api").is_some() || (entry0.get("repo").is_some() || entry0.get("release_api").is_some()) {
        log(format!("[最新] {mid} 线上版本 {}", v_str(&entry, "version")));
    }

    let version = v_str(&entry, "version").to_string();
    let prev_ver = prev.as_ref().and_then(|p| p.get("version")).and_then(|v| v.as_str()).unwrap_or("");
    let prev_type = prev.as_ref().and_then(|p| p.get("type")).and_then(|v| v.as_str()).unwrap_or("");
    let prev_mode_tag = prev.as_ref().and_then(|p| p.get("mode_tag")).and_then(|v| v.as_str()).unwrap_or("");
    if !force && !version.is_empty() && prev_ver == version && prev_type == typ && prev_mode_tag == cur_mode_tag {
        log(format!("[跳过] {mid} ({version}) 已是最新"));
        return Ok(());
    }

    log(format!("[处理] {mid} -> {version}"));
    let cache_dir = target.join(".mod-pack-cache");
    let src = resolve_source(&entry, base_dir, None, &cache_dir, &dl_client, log)?;

    let want_sha = v_str(&entry, "sha256");
    if !want_sha.is_empty() {
        if !src.is_file() {
            return Err(format!("{mid}: 文件夹源不支持 sha256 校验"));
        }
        let got = sha256_of(&src)?;
        if !got.eq_ignore_ascii_case(want_sha) {
            return Err(format!(
                "{mid}: SHA-256 不匹配 (期望 {}..., 实际 {}...)",
                &want_sha[..want_sha.len().min(12)],
                &got[..got.len().min(12)]
            ));
        }
    }

    let temp_root = std::env::temp_dir().join(format!("bhm-{}-{}", std::process::id(), mid));
    let _ = fs::remove_dir_all(&temp_root);
    fs::create_dir_all(&temp_root).map_err(|e| e.to_string())?;

    let written_res: Result<Vec<String>, String> = (|| -> Result<Vec<String>, String> {
        if typ == "installer" {
            let ex_dir = temp_root.join("a");
            let excl: Vec<String> = Vec::new();
            if src.is_dir() {
                copy_dir_filtered(&src, &ex_dir, "", &excl)?;
            } else {
                extract_zip(&src, &ex_dir, "auto", &excl, None, "", "")?;
            }
            let installer_name = v_str(&entry, "installer");
            let mut found: Option<PathBuf> = None;
            for entry in WalkDir::new(&ex_dir).into_iter().filter_map(|e| e.ok()) {
                if entry.file_type().is_file() && entry.file_name().to_string_lossy().eq_ignore_ascii_case(installer_name) {
                    found = Some(entry.path().to_path_buf());
                    break;
                }
            }
            let inst_path = found.ok_or_else(|| {
                if src.join("game_scarlett_master.exe").is_file() {
                    format!(
                        "本地指定包选成了游戏本体目录（{}），里面没有安装程序 {installer_name}。TrueKeys 这类模组会自动写入游戏本体目录，无需指定本地包——请勾选它后点「清除覆盖」，再正常安装",
                        src.display()
                    )
                } else {
                    format!("安装包内找不到安装程序: {installer_name}（来源：{}）。若是本地指定文件夹有误，请勾选后点「清除覆盖」恢复在线包", src.display())
                }
            })?;
            let args_raw: Vec<String> = entry
                .get("installer_args")
                .and_then(|a| a.as_array())
                .map(|arr| arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                .unwrap_or_default();
            let needs_game = args_raw.iter().any(|a| a.contains("{game_dir}"));
            let game_dir = if needs_game { Some(resolve_game_dir(target)?) } else { None };
            let target_str = target.to_string_lossy().to_string();
            let game_str = game_dir.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            let used_ph = args_raw.iter().any(|a| a.contains("{target}") || a.contains("{game_dir}"));
            let mut args: Vec<String> = args_raw
                .into_iter()
                .map(|a| a.replace("{target}", &target_str).replace("{game_dir}", &game_str))
                .collect();
            if !used_ph {
                args.push(target_str);
            }

            let note = v_str(&entry, "installer_note");
            if !note.is_empty() {
                log(format!("[安装器] {note}"));
            } else {
                log(format!("[安装器] 正在运行官方安装程序 {installer_name}（非交互模式）…"));
            }
            let (code, text) = run_installer_script(&inst_path, &args)?;
            log_script_lines(&text, "[安装器]", 40, log);
            if code != 0 {
                let tail = tail_lines(&text, 8).join(" | ");
                return Err(format!(
                    "安装器返回错误码 {code}。详情：{}",
                    if tail.is_empty() { "无输出（可能被系统拦截或参数错误）".to_string() } else { tail }
                ));
            }
            return Ok(Vec::new());
        } else if typ == "zip" {
            let zip_mb = fs::metadata(&src).map(|m| m.len()).unwrap_or(0) as f64 / 1048576.0;
            if zip_mb > 30.0 {
                log(format!("[解压] {mid} 压缩包较大（{zip_mb:.0} MB），正在解压，请稍候…"));
            }
            let tmp = temp_root.join("ex");
            fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
            let exclude: Vec<String> = entry
                .get("exclude")
                .and_then(|a| a.as_array())
                .map(|arr| arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                .unwrap_or_default();
            let only: Option<Vec<String>> = entry.get("only").and_then(|o| {
                o.as_array().map(|arr| arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
            });
            let strip_root = if entry.get("strip_root").is_some() {
                v_str(&entry, "strip_root")
            } else {
                "auto"
            };
            if src.is_dir() {
                copy_dir_filtered(&src, &tmp, strip_root, &exclude)?;
            } else {
                extract_zip(
                    &src,
                    &tmp,
                    strip_root,
                    &exclude,
                    only.as_ref(),
                    v_str(&entry, "subpath"),
                    v_str(&entry, "dest_dir"),
                )?;
            }

            if let Some(moves) = entry.get("moves").and_then(|m| m.as_array()) {
                for mv in moves {
                    let when_missing = v_str(mv, "when_missing");
                    if !when_missing.is_empty() && target.join(norm_rel(when_missing)).exists() {
                        continue;
                    }
                    let from_rel = norm_rel(v_str(mv, "from"));
                    let to_rel = norm_rel(v_str(mv, "to"));
                    let fsrc = tmp.join(&from_rel);
                    let fdst = tmp.join(&to_rel);
                    if fsrc.exists() {
                        if fdst.exists() {
                            if fdst.is_dir() {
                                let _ = fs::remove_dir_all(&fdst);
                            } else {
                                let _ = fs::remove_file(&fdst);
                            }
                        }
                        if let Some(parent) = fdst.parent() {
                            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                        }
                        fs::rename(&fsrc, &fdst).map_err(|e| format!("移动 {from_rel} 失败: {e}"))?;
                    }
                }
            }

            let preserve: HashSet<String> = entry
                .get("preserve")
                .and_then(|p| p.as_array())
                .map(|arr| arr.iter().filter_map(|x| x.as_str().map(|s| norm_rel(s))).collect())
                .unwrap_or_default();
            let w = write_tree(&tmp, target, &preserve)?;

            if let Some(old_files) = prev.as_ref().and_then(|p| p.get("files")).and_then(|f| f.as_array()) {
                for of in old_files {
                    if let Some(rel) = of.as_str() {
                        let rel_norm = norm_rel(rel);
                        if preserve.contains(&rel_norm) {
                            continue;
                        }
                        if !w.iter().any(|x| x == rel) {
                            let op = target.join(rel_norm);
                            if op.is_file() {
                                let _ = fs::remove_file(op);
                            }
                        }
                    }
                }
            }
            return Ok(w);
        } else if typ == "file" {
            let dest = norm_rel(v_str(&entry, "dest"));
            let dst = target.join(&dest);
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::copy(&src, &dst).map_err(|e| format!("复制文件失败: {e}"))?;
            return Ok(vec![dest]);
        }
        Err(format!("未知 type: {typ}"))
    })();

    let written = match written_res {
        Ok(w) => {
            let _ = fs::remove_dir_all(&temp_root);
            w
        }
        Err(e) => {
            let _ = fs::remove_dir_all(&temp_root);
            return Err(e);
        }
    };

    if let Some(ini) = entry.get("ini").and_then(|i| i.as_object()) {
        for (rel, kv) in ini {
            if let Some(map) = kv.as_object() {
                set_ini(&target.join(norm_rel(rel)), map);
            }
        }
    }
    if let Some(ini) = entry.get("ini_defaults").and_then(|i| i.as_object()) {
        for (rel, kv) in ini {
            if let Some(map) = kv.as_object() {
                set_ini_defaults(&target.join(norm_rel(rel)), map);
            }
        }
    }

    if let Some(obj) = state.as_object_mut() {
        obj.insert(
            mid.clone(),
            json!({
                "version": version,
                "type": typ,
                "mode_tag": cur_mode_tag,
                "files": written,
            }),
        );
    }
    log(format!("[完成] {mid} {version}（写入 {} 个文件）", written.len()));
    save_state_to(target, state);
    Ok(())
}

fn save_state_to(target: &Path, state: &Value) {
    if let Ok(text) = serde_json::to_string_pretty(state) {
        let _ = fs::write(target.join(STATE_FILE), format!("{text}\n"));
    }
}

fn is_safe_rel_path(rel: &str) -> bool {
    if rel.trim().is_empty() {
        return false;
    }
    let p = Path::new(rel);
    !p.is_absolute() && p.components().all(|c| matches!(c, std::path::Component::Normal(_)))
}

fn infer_uninstall_files(
    entry: &Value,
    target: &Path,
    base_dir: &Path,
    proxy: &str,
    log: &dyn Fn(String),
) -> Vec<String> {
    let mut set: HashSet<String> = HashSet::new();
    if let Some(arr) = entry.get("detect").and_then(|d| d.as_array()) {
        for v in arr {
            if let Some(s) = v.as_str() {
                let r = norm_rel(s);
                if !r.contains('*') && !r.contains('?') && is_safe_rel_path(&r) {
                    set.insert(r);
                }
            }
        }
    }

    let mut zip_ok = false;
    let typ = v_str(entry, "type");
    if typ == "zip" || typ.is_empty() {
        if let Ok(client) = blocking_client(proxy) {
            if let Ok(src) = resolve_source(entry, base_dir, None, &target.join(".mod-pack-cache"), &client, log) {
                let temp_root = std::env::temp_dir().join(format!("bhm-unin-infer-{}", std::process::id()));
                let _ = fs::remove_dir_all(&temp_root);
                let tmp = temp_root.join("ex");
                let excl: Vec<String> = entry
                    .get("exclude")
                    .and_then(|a| a.as_array())
                    .map(|arr| arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                    .unwrap_or_default();
                let only: Option<Vec<String>> = entry
                    .get("only")
                    .and_then(|o| o.as_array().map(|arr| arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()));
                let strip_root = if entry.get("strip_root").is_some() { v_str(entry, "strip_root") } else { "auto" };
                let r = if src.is_dir() {
                    fs::create_dir_all(&tmp).map_err(|e| e.to_string()).and_then(|_| copy_dir_filtered(&src, &tmp, strip_root, &excl))
                } else {
                    extract_zip(&src, &tmp, strip_root, &excl, only.as_ref(), v_str(entry, "subpath"), v_str(entry, "dest_dir"))
                };
                if r.is_ok() {
                    zip_ok = true;
                    for e in WalkDir::new(&tmp).into_iter().filter_map(|e| e.ok()) {
                        if e.file_type().is_file() {
                            if let Ok(rel) = e.path().strip_prefix(&tmp) {
                                let r = norm_rel(&rel.to_string_lossy());
                                if is_safe_rel_path(&r) {
                                    set.insert(r);
                                }
                            }
                        }
                    }
                } else if let Err(err) = r {
                    log(format!("[卸载] 读取安装包文件清单失败（改用检测规则兜底）：{err}"));
                }
                let _ = fs::remove_dir_all(&temp_root);
            }
        }
    }

    let _ = zip_ok;
    if let Some(arr) = entry.get("local_rules").and_then(|d| d.as_array()) {
        for rule in arr {
            if let Some(s) = rule.get("path").and_then(|p| p.as_str()) {
                let r = norm_rel(s);
                if !r.contains('*') && !r.contains('?') && is_safe_rel_path(&r) {
                    set.insert(r);
                }
            }
        }
    }
    let mut out: Vec<String> = set.into_iter().collect();
    out.sort();
    out
}

fn remove_mod_files(
    target: &Path,
    entry: &Value,
    state_entry: &Value,
    other_files: &HashSet<String>,
    log: &dyn Fn(String),
) -> (usize, usize) {
    let preserve: HashSet<String> = entry
        .get("preserve")
        .and_then(|p| p.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_str().map(|s| norm_rel(s))).collect())
        .unwrap_or_default();
    let files: Vec<String> = state_entry
        .get("files")
        .and_then(|f| f.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_str().map(|s| norm_rel(s))).collect())
        .unwrap_or_default();

    let mut removed = 0usize;
    let mut kept = 0usize;
    let mut dirs_to_check: HashSet<PathBuf> = HashSet::new();

    for rel in files {
        if !is_safe_rel_path(&rel) {
            log(format!("[跳过不安全路径] {rel}"));
            kept += 1;
            continue;
        }
        if preserve.contains(&rel) || other_files.contains(&rel) {
            kept += 1;
            continue;
        }
        let full = target.join(&rel);
        let disabled_sibling = full
            .file_name()
            .map(|n| full.with_file_name(format!("{}.disabled", n.to_string_lossy())));
        let target_file = if full.is_file() {
            Some(full)
        } else if let Some(d) = disabled_sibling.filter(|p| p.is_file()) {
            Some(d)
        } else {
            None
        };
        if let Some(f) = target_file {
            match fs::remove_file(&f) {
                Ok(()) => {
                    removed += 1;
                    let mut cur = f.parent();
                    while let Some(d) = cur {
                        if d == target || !d.starts_with(target) {
                            break;
                        }
                        dirs_to_check.insert(d.to_path_buf());
                        cur = d.parent();
                    }
                }
                Err(e) => {
                    log(format!("[保留未删] {rel} 删除失败（可能被占用）: {e}"));
                    kept += 1;
                }
            }
        }
    }

    let mut dirs: Vec<PathBuf> = dirs_to_check.into_iter().collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in dirs {
        let _ = fs::remove_dir(&d);
    }
    (removed, kept)
}

fn ps_literal(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn strip_ansi(s: &str) -> String {
    match Regex::new("\u{1b}\\[[0-9;?]*[a-zA-Z]") {
        Ok(r) => r.replace_all(s, "").to_string(),
        Err(_) => s.to_string(),
    }
}

fn tail_lines(text: &str, n: usize) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
    let start = lines.len().saturating_sub(n);
    lines[start..].to_vec()
}

fn log_script_lines(text: &str, tag: &str, max_lines: usize, log: &dyn Fn(String)) {
    let lines: Vec<&str> = text
        .lines()
        .map(|l| l.trim())
        .filter(|l| {
            let s = l.trim_start();
            !s.is_empty() && !s.starts_with("- ") && !s.starts_with("* ") && !s.starts_with('#')
        })
        .collect();
    if lines.len() <= max_lines {
        for l in &lines {
            log(format!("{tag} {l}"));
        }
    } else {
        let head = max_lines / 3;
        for l in lines.iter().take(head) {
            log(format!("{tag} {l}"));
        }
        log(format!("{tag} …（中间省略 {} 行）…", lines.len() - max_lines));
        for l in lines.iter().skip(lines.len() - (max_lines - head)) {
            log(format!("{tag} {l}"));
        }
    }
}

pub(crate) fn resolve_game_dir(target: &Path) -> Result<PathBuf, String> {
    if target.join("game_scarlett_master.exe").is_file() {
        return Ok(target.to_path_buf());
    }
    let target_str = target.to_string_lossy();
    let mut fallback: Option<PathBuf> = None;
    for key in ["APPDATA", "LOCALAPPDATA"] {
        if let Ok(base) = std::env::var(key) {
            for sub in ["app.skuza.vodka", "VODKA", "app.tequila.launcher"] {
                let cfg = Path::new(&base).join(sub).join("launcher-config.json");
                let Ok(text) = fs::read_to_string(&cfg) else { continue };
                let Ok(val) = serde_json::from_str::<Value>(&text) else { continue };
                let Some(paths) = val.get("paths") else { continue };
                let Some(gd) = paths.get("gameDir").or_else(|| paths.get("game_dir")).and_then(|v| v.as_str()) else { continue };
                if gd.trim().is_empty() {
                    continue;
                }
                let gd_path = PathBuf::from(gd);
                if !gd_path.join("game_scarlett_master.exe").is_file() {
                    continue;
                }
                if let Some(larp_exe) = paths.get("larpExe").or_else(|| paths.get("larp_exe")).and_then(|v| v.as_str()) {
                    if let Some(parent) = PathBuf::from(larp_exe).parent() {
                        if parent.to_string_lossy().eq_ignore_ascii_case(&target_str) {
                            return Ok(gd_path);
                        }
                    }
                }
                if fallback.is_none() {
                    fallback = Some(gd_path);
                }
            }
        }
    }
    if let Some(gd) = fallback {
        return Ok(gd);
    }
    if let Some(parent) = target.parent() {
        for cand in [parent.join("GAME").join("GTAVI"), parent.join("GTAVI")] {
            if cand.join("game_scarlett_master.exe").is_file() {
                return Ok(cand);
            }
        }
    }
    Err("未找到游戏本体目录（含 game_scarlett_master.exe）。请先在 Vodka 启动器里确认游戏目录已正确配置。".to_string())
}

fn run_installer_script(script: &Path, args: &[String]) -> Result<(i32, String), String> {
    let ext = script.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext != "cmd" && ext != "bat" {
        let mut cmd = std::process::Command::new(script);
        cmd.args(args)
            .current_dir(script.parent().unwrap_or_else(|| Path::new(".")))
            .stdin(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let out = cmd.output().map_err(|e| format!("启动安装器失败: {e}"))?;
        let mut text = String::from_utf8_lossy(&out.stdout).to_string();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        return Ok((out.status.code().unwrap_or(-1), strip_ansi(&text)));
    }

    let sibling_ps1 = script.with_extension("ps1");
    let target = if sibling_ps1.is_file() {
        sibling_ps1
    } else {
        script.to_path_buf()
    };
    let work_dir = script.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."));

    let mut call = format!("& {}", ps_literal(&target.to_string_lossy()));
    for a in args {
        call.push(' ');
        call.push_str(&ps_literal(a));
    }
    let wrapper = format!(
        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; $OutputEncoding=[System.Text.Encoding]::UTF8; $env:VISE_NONINTERACTIVE='1'; {call}; if ($null -ne $LASTEXITCODE) {{ exit $LASTEXITCODE }} else {{ exit 0 }}"
    );

    let sys_ps = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
    let ps_bin = if Path::new(sys_ps).is_file() { sys_ps } else { "powershell" };

    let mut cmd = std::process::Command::new(ps_bin);
    cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command"])
        .arg(&wrapper)
        .current_dir(&work_dir)
        .env_remove("PSModulePath")
        .env("VISE_BUNDLE_DIR", &work_dir)
        .env("VISE_NONINTERACTIVE", "1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("启动 PowerShell 安装器失败: {e}"))?;
    let code = out.status.code().unwrap_or(-1);
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    if !out.stderr.is_empty() {
        text.push('\n');
        text.push_str(&String::from_utf8_lossy(&out.stderr));
    }
    Ok((code, strip_ansi(&text)))
}

fn uninstall_installer_entry(
    entry: &Value,
    target: &Path,
    base_dir: &Path,
    proxy: &str,
    log: &dyn Fn(String),
) -> Result<(), String> {
    let mid = v_str(entry, "id").to_string();
    let dl_client = blocking_client(proxy)?;
    let resolved = effective_entry_blocking(entry, &dl_client)
        .map_err(|e| format!("查询卸载所需安装包失败: {e}"))?;
    let installer_name = v_str(&resolved, "installer");
    if installer_name.is_empty() {
        return Err(format!("{mid}: type=installer 但未配置安装器文件名，无法确定卸载方式"));
    }

    let cache_dir = target.join(".mod-pack-cache");
    let zip_path = resolve_source(&resolved, base_dir, None, &cache_dir, &dl_client, log)?;
    let temp_base = std::env::temp_dir().join(format!("bhm-uninstall-{}-{mid}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_base);
    fs::create_dir_all(&temp_base).map_err(|e| format!("创建临时卸载目录失败: {e}"))?;
    let ex_dir = temp_base.join("ex");
    let ex_res = if zip_path.is_dir() {
        copy_dir_filtered(&zip_path, &ex_dir, "", &[])
    } else {
        extract_zip(&zip_path, &ex_dir, "auto", &[], None, "", "")
    };
    if let Err(e) = ex_res {
        let _ = fs::remove_dir_all(&temp_base);
        return Err(format!("准备卸载脚本失败: {e}"));
    }

    let mut found: Option<PathBuf> = None;
    for e in WalkDir::new(&ex_dir).into_iter().filter_map(|e| e.ok()) {
        if e.file_type().is_file() && e.file_name().to_string_lossy().eq_ignore_ascii_case(installer_name) {
            found = Some(e.path().to_path_buf());
            break;
        }
    }
    let script = match found {
        Some(s) => s,
        None => {
            let _ = fs::remove_dir_all(&temp_base);
            return Err(format!("卸载包内找不到安装器脚本: {installer_name}"));
        }
    };
    let _ = ex_dir;
    let custom_un_args = entry.get("uninstall_args").and_then(|a| a.as_array()).map(|arr| {
        arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect::<Vec<String>>()
    });
    let needs_game_u = custom_un_args.as_ref().map(|a| a.iter().any(|s| s.contains("{game_dir}"))).unwrap_or(false);
    let game_str = if needs_game_u { resolve_game_dir(target)?.to_string_lossy().to_string() } else { String::new() };
    let target_str = target.to_string_lossy().to_string();
    let custom_mode = custom_un_args.is_some();
    let args: Vec<String> = match custom_un_args {
        Some(list) => list.into_iter().map(|s| s.replace("{target}", &target_str).replace("{game_dir}", &game_str)).collect(),
        None => vec!["/uninstall".to_string(), target_str],
    };
    let un_note = v_str(&entry, "uninstall_note");
    if !un_note.is_empty() {
        log(format!("[卸载] {un_note}"));
    } else {
        log(format!("[卸载] 调用 {installer_name} 官方卸载器清理 {mid}…"));
    }

    let (code, text) = run_installer_script(&script, &args)?;
    log_script_lines(&text, "[官方卸载]", 40, log);

    let _ = fs::remove_dir_all(&temp_base);
    let ok = if custom_mode { code == 0 } else { code == 0 || code == 4 };
    if ok {
        if code == 4 && !custom_mode {
            log(format!("[提示] {mid} 官方卸载器未检测到已安装的文件（视为已卸载）。"));
        }
        Ok(())
    } else {
        Err(format!(
            "官方卸载器返回错误码 {code}（返回码 3 通常表示游戏或启动器仍在占用目录文件）。详情：{}",
            tail_lines(&text, 6).join(" | ")
        ))
    }
}

pub fn run_uninstall_sync(
    manifest: &Value,
    target: &Path,
    base_dir: &Path,
    ids: &[String],
    proxy: &str,
    log: &dyn Fn(String),
    framework_mode: &str,
) -> (usize, usize, String) {
    let raw_mods = entries_for_target_mode(manifest.get("mods").unwrap_or(&Value::Null), framework_mode, target);
    let mods = order_mods(&raw_mods);
    let id_set: HashSet<&str> = ids.iter().map(|s| s.as_str()).collect();
    let mut state = crate::config::load_state(target);

    let mut other_files: HashSet<String> = HashSet::new();
    if let Some(obj) = state.as_object() {
        for (k, v) in obj {
            if id_set.contains(k.as_str()) {
                continue;
            }
            if let Some(arr) = v.get("files").and_then(|f| f.as_array()) {
                for f in arr.iter().filter_map(|x| x.as_str()) {
                    other_files.insert(norm_rel(f));
                }
            }
        }
    }

    let ordered_mids: Vec<String> = mods
        .iter()
        .rev()
        .map(|m| v_str(m, "id").to_string())
        .filter(|m| !m.is_empty() && id_set.contains(m.as_str()))
        .collect();

    let mut ok = 0usize;
    let mut failed = 0usize;
    let mut failed_names: Vec<String> = Vec::new();
    let _ = take_last_run_results();

    for mid in ordered_mids {
        let Some(entry) = mods.iter().find(|m| v_str(m, "id") == mid) else { continue };
        let typ = v_str(&entry, "type");
        let name = v_str(&entry, "name");
        log(format!("========== 卸载 {name}（{mid}） =========="));

        if typ == "installer" {
            match uninstall_installer_entry(&entry, target, base_dir, proxy, log) {
                Ok(()) => {
                    if let Some(obj) = state.as_object_mut() {
                        obj.remove(&mid);
                    }
                    save_state_to(target, &state);
                    ok += 1;
                    log(format!("[完成] 已卸载 {mid}"));
                    push_run_result(&mid, "uninstall", true, "");
                }
                Err(e) => {
                    failed += 1;
                    failed_names.push(mid.clone());
                    log(format!("[卸载失败] {mid}: {e}"));
                    push_run_result(&mid, "uninstall", false, &e);
                }
            }
            continue;
        }

        let mut state_entry = state.get(&mid).cloned().unwrap_or(Value::Null);
        let file_count = state_entry
            .get("files")
            .and_then(|f| f.as_array())
            .map(|a| a.len())
            .unwrap_or(0);
        let mut inferred_uninstall = false;
        if file_count == 0 {
            inferred_uninstall = true;
            log(format!(
                "[卸载] {mid} 没有本工具的安装记录（可能手动复制安装或安装记录被重置/覆盖），改为按安装包与检测规则自动匹配它的文件…"
            ));
            let inferred = infer_uninstall_files(&entry, target, base_dir, proxy, log);
            let existing: Vec<String> = inferred
                .into_iter()
                .filter(|rel| {
                    let full = target.join(norm_rel(rel));
                    if full.is_file() {
                        return true;
                    }
                    if let Some(n) = full.file_name() {
                        let sib = full.with_file_name(format!("{}.disabled", n.to_string_lossy()));
                        return sib.is_file();
                    }
                    false
                })
                .collect();
            if existing.is_empty() {
                if let Some(obj) = state.as_object_mut() {
                    obj.remove(&mid);
                }
                save_state_to(target, &state);
                ok += 1;
                log(format!("[完成] {mid} 磁盘上已无对应模组文件，已清理残留记录（视为已卸载）"));
                push_run_result(&mid, "uninstall", true, "");
                continue;
            }
            log(format!("[卸载] 已自动匹配到 {} 个属于 {mid} 的文件（自动跳过其它模组共用文件与保留配置）", existing.len()));
            state_entry = json!({ "files": existing });
        }

        let (removed, kept) = remove_mod_files(target, &entry, &state_entry, &other_files, log);
        if inferred_uninstall && removed == 0 {
            failed += 1;
            failed_names.push(mid.clone());
            log(format!(
                "[卸载失败] {mid} 匹配到的文件均被占用或为保留配置，未能删除（请先退出游戏与启动器后重试）"
            ));
            push_run_result(&mid, "uninstall", false, "文件被占用或属保留配置，未删除任何文件");
            continue;
        }
        if let Some(obj) = state.as_object_mut() {
            obj.remove(&mid);
        }
        save_state_to(target, &state);
        ok += 1;
        log(format!("[完成] 已卸载 {mid}：删除 {removed} 个文件，保留配置/共享/未删项 {kept} 个（配置类文件默认保留）"));
        push_run_result(&mid, "uninstall", true, "");
    }

    let summary = if failed_names.is_empty() {
        format!("卸载完成：成功 {ok} 项，失败 0 项")
    } else {
        format!("卸载完成：成功 {ok} 项，失败/跳过 {} 项 ({})", failed_names.len(), failed_names.join(", "))
    };
    (ok, failed, summary)
}

pub fn expand_required_ids(mods: &[Value], ids: &[String], log: &dyn Fn(String)) -> Vec<String> {
    if ids.is_empty() {
        return Vec::new();
    }
    let by_id: HashMap<String, &Value> = mods
        .iter()
        .map(|m| (v_str(m, "id").to_string(), m))
        .collect();
    let mut expanded: Vec<String> = Vec::new();
    for id in ids {
        if !expanded.contains(id) {
            expanded.push(id.clone());
        }
    }
    let mut i = 0usize;
    while i < expanded.len() {
        let cur = expanded[i].clone();
        if let Some(m) = by_id.get(&cur) {
            if let Some(reqs) = m.get("requires").and_then(|r| r.as_array()) {
                for r in reqs {
                    if let Some(d) = r.as_str() {
                        if by_id.contains_key(d) && !expanded.iter().any(|x| x == d) {
                            log(format!("[依赖] {cur} 需要前置 {d}，自动一并加入安装"));
                            expanded.push(d.to_string());
                        }
                    }
                }
            }
        }
        i += 1;
    }
    expanded
}

thread_local! {
    static LAST_RUN_RESULTS: std::cell::RefCell<Vec<(String, String, bool, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn take_last_run_results() -> Vec<(String, String, bool, String)> {
    LAST_RUN_RESULTS.with(|r| std::mem::take(&mut *r.borrow_mut()))
}

fn push_run_result(id: &str, kind: &str, ok: bool, err: &str) {
    LAST_RUN_RESULTS.with(|r| r.borrow_mut().push((id.to_string(), kind.to_string(), ok, err.chars().take(200).collect())));
}

pub fn run_install_sync(
    manifest: &Value,
    target: &Path,
    base_dir: &Path,
    ids: &[String],
    overrides: &HashMap<String, String>,
    proxy: &str,
    force: bool,
    log: &dyn Fn(String),
    framework_mode: &str,
) -> (usize, usize, String) {
    if is_cnf_target(target) {
        log(format!("[目录] 识别到 CNF 运行器：安装根目录为 {}（插件放 plugins/，文件覆盖放 mods/）", target.display()));
    }
    let raw_mods = entries_for_target_mode(manifest.get("mods").unwrap_or(&Value::Null), framework_mode, target);
    let mods = order_mods(&raw_mods);
    let expanded_ids = expand_required_ids(&mods, ids, log);
    let only: HashSet<String> = expanded_ids.into_iter().collect();
    let mut state = crate::config::load_state(target);
    let mut ok_count = 0usize;
    let mut failed: Vec<String> = Vec::new();
    let _ = take_last_run_results();

    for entry in &mods {
        let mid = v_str(entry, "id");
        if !only.is_empty() && !only.contains(mid) {
            continue;
        }
        match install_one(entry, target, &mut state, overrides, base_dir, proxy, force, log, framework_mode) {
            Ok(()) => {
                ok_count += 1;
                push_run_result(mid, "install", true, "");
            }
            Err(e) => {
                log(format!("[失败] {mid}: {e}"));
                failed.push(mid.to_string());
                push_run_result(mid, "install", false, &e);
            }
        }
    }
    let summary = if failed.is_empty() {
        format!("全部完成：成功 {ok_count} 项，失败 0 项")
    } else {
        format!("完成：成功 {ok_count} 项，失败 {} 项 ({})", failed.len(), failed.join(", "))
    };
    (ok_count, failed.len(), summary)
}

#[cfg(test)]
mod integration_tests {
    use super::*;

    #[test]
    fn ps_literal_escapes_quotes() {
        assert_eq!(ps_literal("O'Brien"), "'O''Brien'");
        assert_eq!(ps_literal("C:\\game\\path"), "'C:\\game\\path'");
    }

    #[test]
    fn expand_required_ids_adds_transitive_deps_once() {
        let mods: Vec<Value> = serde_json::from_str(
            r#"[
                {"id":"vise"},
                {"id":"mid","requires":["vise"]},
                {"id":"top","requires":["mid","vise"]},
                {"id":"standalone"}
            ]"#,
        )
        .unwrap();
        let logs = std::cell::RefCell::new(Vec::<String>::new());
        let log_cb = |m: String| logs.borrow_mut().push(m);
        let out = expand_required_ids(&mods, &["top".to_string(), "top".to_string()], &log_cb);
        assert_eq!(out, vec!["top".to_string(), "mid".to_string(), "vise".to_string()]);
        let out2 = expand_required_ids(&mods, &[], &log_cb);
        assert!(out2.is_empty(), "empty ids must stay empty (install all semantics)");
    }

    #[test]
    fn mode_install_switches_kerosene_prereq_and_paths() {
        let mf_text = fs::read_to_string(r"C:\work\bighead-mods\manifest.json").unwrap();
        let mf: Value = serde_json::from_str(&mf_text).unwrap();
        let raw_mods = mf["mods"].clone();

        // Default (vise) mode: kerosene requires vise and lands in plugins/
        let vise_mods = order_mods(&apply_mode_to_mods(&raw_mods, "vise"));
        let ids = vec!["kerosene".to_string()];
        let exp_v = expand_required_ids(&vise_mods, &ids, &|_| {});
        assert!(exp_v.contains(&"vise".to_string()) && !exp_v.contains(&"vicehook".to_string()), "vise mode deps: {exp_v:?}");
        let kero_v = vise_mods.iter().find(|m| v_str(m, "id") == "kerosene").unwrap();
        assert_eq!(v_str(kero_v, "dest_dir"), "plugins");

        // ViceHook mode: kerosene requires vicehook (NOT vise) and lands in mods/
        let vh_mods = order_mods(&apply_mode_to_mods(&raw_mods, "vicehook"));
        let exp_h = expand_required_ids(&vh_mods, &ids, &|_| {});
        assert!(exp_h.contains(&"vicehook".to_string()) && !exp_h.contains(&"vise".to_string()), "vicehook mode deps: {exp_h:?}");
        let kero_h = vh_mods.iter().find(|m| v_str(m, "id") == "kerosene").unwrap();
        assert_eq!(v_str(kero_h, "dest_dir"), "mods");
        assert_eq!(v_str(kero_h, "subpath"), "mods");
        assert_eq!(mode_tag_for(&effective_entry_for_mode(kero_h, "vicehook"), "vicehook"), "vicehook");
        assert_ne!(mode_tag_for(kero_h, "vise"), mode_tag_for(kero_h, "vicehook"), "mode tags must differ so switching modes reinstalls into new folder");
    }

    #[test]
    fn kerosene_manifest_rules_land_in_plugins_for_vise_bridge() {
        let zip = Path::new(r"C:\work\GTA5-mods\_kerosene_tmp\larp.zip");
        if !zip.is_file() {
            return;
        }
        let mf_text = fs::read_to_string(r"C:\work\bighead-mods\manifest.json").unwrap();
        let mf: Value = serde_json::from_str(&mf_text).unwrap();
        let entry = mf["mods"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| v_str(m, "id") == "kerosene")
            .expect("kerosene entry in manifest")
            .clone();

        let dir = std::env::temp_dir().join(format!("bhm-kero-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("target");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("vise.ini"), "[vise]\nenable_overlay = false\ntick_hz = 60\n\n[luau]\nmax_scripts = 64\n").unwrap();

        let tmp = dir.join("ex");
        let exclude: Vec<String> = entry["exclude"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        extract_zip(zip, &tmp, &v_str(&entry, "strip_root"), &exclude, None, &v_str(&entry, "subpath"), &v_str(&entry, "dest_dir")).unwrap();
        let preserve: HashSet<String> = entry["preserve"].as_array().unwrap().iter().map(|v| norm_rel(v.as_str().unwrap())).collect();
        write_tree(&tmp, &target, &preserve).unwrap();

        let ini_kv = entry["ini"]["vise.ini"].as_object().unwrap();
        set_ini(&target.join("vise.ini"), ini_kv);
        let def_kv = entry["ini_defaults"]["plugins/Kerosene/settings.ini"].as_object().unwrap();
        set_ini_defaults(&target.join("plugins/Kerosene/settings.ini"), def_kv);

        assert!(target.join("plugins/Kerosene.asi").is_file(), "Kerosene.asi must land in plugins/");
        assert!(target.join("plugins/Kerosene/locales/zh-CN.ini").is_file(), "zh-CN locale must be present");
        assert!(!target.join("xinput1_4.dll").exists(), "Kerosene loader must not overwrite VISE xinput1_4.dll");
        assert!(!target.join("bin").exists(), "zip bin/ folder must not be installed");
        assert!(!target.join("mods/Kerosene.asi").exists(), "stale mods/Kerosene.asi must not be written");
        assert!(!target.join("mods/ViceHook.dll").exists(), "upstream ViceHook.dll must not be written to mods/");
        assert!(!target.join("plugins/ViceHook.dll").exists(), "upstream ViceHook.dll must not be written to plugins/");
        assert!(!target.join("plugins/Kerosene/update.bat").exists(), "self-updater script must be excluded");

        let vise_ini = fs::read_to_string(target.join("vise.ini")).unwrap();
        let vise_pos = vise_ini.find("enable_overlay=true").expect("overlay enabled");
        let luau_pos = vise_ini.find("[luau]").unwrap();
        assert!(vise_pos < luau_pos, "enable_overlay must stay in [vise] section:\n{vise_ini}");

        let settings = fs::read_to_string(target.join("plugins/Kerosene/settings.ini")).unwrap();
        assert!(settings.contains("language=zh-CN"), "default Chinese language:\n{settings}");
        assert!(settings.contains("menu_key=F4"), "default F4 menu key:\n{settings}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn vise_121_ps1_runs_via_bypass_wrapper() {
        let zip = Path::new(r"C:\work\VISE-1.2.1.zip");
        if !zip.is_file() {
            return;
        }
        assert_eq!(ps_literal("a'b"), "'a''b'");
        let dir = std::env::temp_dir().join(format!("bhm-vise121-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        extract_zip(zip, &dir.join("ex"), "auto", &[], None, "", "").unwrap();
        let script = dir.join("ex").join("Install-VISE.cmd");
        assert!(script.is_file() && script.with_extension("ps1").is_file());

        let (code_help, out_help) = run_installer_script(&script, &["/help".to_string()]).unwrap();
        assert_eq!(code_help, 0, "help failed: {out_help}");
        assert!(out_help.contains("CLI Usage"), "unexpected help text: {}", tail_lines(&out_help, 10).join(" | "));

        let empty_target = dir.join("empty-target");
        fs::create_dir_all(&empty_target).unwrap();
        let args = vec!["/uninstall".to_string(), empty_target.to_string_lossy().to_string()];
        let (code_un, _out_un) = run_installer_script(&script, &args).unwrap();
        assert_eq!(code_un, 4, "expected code 4 for empty uninstall target");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn remove_mod_files_respects_preserve_shared_and_empty_dirs() {
        assert!(is_safe_rel_path("mods/sub/a.dll"));
        assert!(!is_safe_rel_path("../escape.dll"));
        assert!(!is_safe_rel_path("mods/../../escape.dll"));
        assert!(!is_safe_rel_path("/abs/file.dll"));

        let dir = std::env::temp_dir().join(format!("bhm-uninst-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("mods/sub")).unwrap();
        fs::write(dir.join("mods/shared.dll"), b"shared").unwrap();
        fs::write(dir.join("mods/own.dll"), b"own").unwrap();
        fs::write(dir.join("mods/toggle.dll.disabled"), b"off").unwrap();
        fs::write(dir.join("mods/sub/nested.dll"), b"nested").unwrap();
        fs::write(dir.join("mods.ini"), b"user config").unwrap();

        let entry: Value = serde_json::from_str(r#"{"id":"m1","preserve":["mods.ini"]}"#).unwrap();
        let st: Value = serde_json::from_str(
            r#"{"files":["mods/shared.dll","mods/own.dll","mods/toggle.dll","mods/sub/nested.dll","mods.ini","../bad.dll"]}"#,
        )
        .unwrap();
        let mut other = HashSet::new();
        other.insert("mods/shared.dll".to_string());
        let logs = std::cell::RefCell::new(Vec::<String>::new());
        let log_cb = |m: String| logs.borrow_mut().push(m);
        let (removed, kept) = remove_mod_files(&dir, &entry, &st, &other, &log_cb);

        assert_eq!(removed, 3, "expected own + toggle.disabled + nested removed");
        assert!(!dir.join("mods/own.dll").exists());
        assert!(!dir.join("mods/toggle.dll.disabled").exists());
        assert!(!dir.join("mods/sub").exists(), "empty nested dir should be removed");
        assert!(dir.join("mods/shared.dll").exists(), "shared file kept for other mod");
        assert!(dir.join("mods.ini").exists(), "preserve config kept");
        assert!(dir.join("mods").exists(), "non-empty parent kept");
        assert!(kept >= 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ini_defaults_preserve_existing_values() {
        let dir = std::env::temp_dir().join(format!("bhm-ini-defaults-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let ini_path = dir.join("mods.ini");
        fs::write(&ini_path, "other.setting = 5\nintimacy.enabled = 0\n").unwrap();
        let kv: serde_json::Map<String, Value> = serde_json::from_str(
            r#"{"intimacy.enabled":"1","intimacy.scene_panel":"1","intimacy.pause_menu":"1"}"#,
        )
        .unwrap();
        set_ini_defaults(&ini_path, &kv);
        let text = fs::read_to_string(&ini_path).unwrap();
        assert!(text.contains("intimacy.enabled = 0"), "existing user value was overwritten: {text}");
        assert!(!text.contains("intimacy.enabled=1") && !text.contains("intimacy.enabled = 1"), "duplicate enabled key written: {text}");
        assert!(text.contains("other.setting = 5"), "unrelated line lost: {text}");
        assert!(text.contains("intimacy.scene_panel=1"), "missing default not added: {text}");
        assert!(text.contains("intimacy.pause_menu=1"), "missing default not added: {text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "uses local 70MB visf zip path to verify sandbox install"]
    fn sandbox_visf_vise_port_install_and_preserve_ini() {
        let zip_path = r"C:\work\VISF-VISE-Port-1.2.6.zip";
        if !Path::new(zip_path).is_file() {
            eprintln!("skip: local zip not present");
            return;
        }
        let sandbox = PathBuf::from(r"C:\work\sandbox-bhm-visf\target");
        let _ = fs::remove_dir_all(r"C:\work\sandbox-bhm-visf");
        fs::create_dir_all(&sandbox).unwrap();

        let text = fs::read_to_string(r"C:\work\bighead-mods\manifest.json").unwrap();
        let manifest: Value = serde_json::from_str(&text).unwrap();
        let mut overrides = HashMap::new();
        overrides.insert("visf-port".to_string(), zip_path.to_string());
        let base_dir = PathBuf::from(r"C:\work\bighead-mods");
        let ids = vec!["visf-port".to_string()];

        let (ok1, fail1, sum1) = run_install_sync(&manifest, &sandbox, &base_dir, &ids, &overrides, "", false, &|_| {}, "vise");
        assert_eq!((ok1, fail1), (1, 0), "first install failed: {sum1}");
        assert!(sandbox.join("mods/visf.dll").is_file());
        let ini1 = fs::read_to_string(sandbox.join("mods.ini")).unwrap();
        assert!(ini1.contains("intimacy.enabled"), "fresh mods.ini missing intimacy keys");

        fs::write(sandbox.join("mods.ini"), "intimacy.enabled = 0\nother.mod = 7\n").unwrap();
        let (ok2, fail2, sum2) = run_install_sync(&manifest, &sandbox, &base_dir, &ids, &overrides, "", true, &|_| {}, "vise");
        assert_eq!((ok2, fail2), (1, 0), "reinstall failed: {sum2}");
        let ini2 = fs::read_to_string(sandbox.join("mods.ini")).unwrap();
        assert!(ini2.contains("intimacy.enabled = 0"), "user mods.ini setting overwritten on update: {ini2}");
        assert!(ini2.contains("other.mod = 7"), "custom mods.ini line lost on update: {ini2}");
        assert!(ini2.contains("intimacy.scene_panel"), "new default key missing after update: {ini2}");

        let mods = manifest["mods"].as_array().unwrap();
        let st = crate::config::load_state(&sandbox);
        let versions = crate::detect::detect_local_versions(mods, &sandbox, &st);
        println!("visf versions: {versions:?}");
        assert_eq!(versions.get("visf-port").map(String::as_str), Some("1.2.6"));

        let _ = fs::remove_dir_all(r"C:\work\sandbox-bhm-visf");
        println!("VISF SANDBOX INSTALL TEST PASSED");
    }

    #[test]
    #[ignore = "downloads releases from network into sandbox"]
    fn sandbox_install_modmee_zh_and_allgarages() {
        let sandbox = PathBuf::from(r"C:\work\sandbox-bhm-test\target");
        let _ = fs::remove_dir_all(r"C:\work\sandbox-bhm-test");
        fs::create_dir_all(&sandbox).unwrap();

        // read local copy of manifest (same content as jsDelivr one)
        let text = fs::read_to_string(r"C:\work\bighead-mods\manifest.json").unwrap();
        let manifest: Value = serde_json::from_str(&text).unwrap();

        let ids = vec!["modmee".to_string(), "modmee-zh-cn".to_string(), "allgarages99".to_string()];
        let overrides = HashMap::new();
        let base_dir = PathBuf::from(r"C:\work\bighead-mods");
        let proxy = "socks5://127.0.0.1:3067";

        let (ok_count, fail_count, summary) = run_install_sync(
            &manifest,
            &sandbox,
            &base_dir,
            &ids,
            &overrides,
            proxy,
            true,
            &|m| println!("LOG: {m}"),
            "vise",
        );
        println!("SUMMARY: {summary}");
        assert_eq!(fail_count, 0, "install had failures");
        assert_eq!(ok_count, 3);

        assert!(sandbox.join("plugins/modmee.asi").is_file(), "missing plugins/modmee.asi");
        assert!(sandbox.join("plugins/modmee_core/modmee_core.dll").is_file(), "missing modmee_core.dll");
        assert!(sandbox.join("plugins/modmee_language.zh-CN.tsv").is_file(), "missing zh-CN.tsv");
        assert!(sandbox.join("plugins/AllGarages99.asi").is_file(), "missing plugins/AllGarages99.asi");
        assert!(!sandbox.join("AllGarages99.asi").exists(), "AllGarages99.asi wrongly placed in root");

        let ini = fs::read_to_string(sandbox.join("plugins/modmee.ini")).unwrap();
        assert!(ini.contains("language=zh-CN"), "ini missing language=zh-CN: {ini}");
        assert!(ini.contains("lock_leave_front=1"), "ini missing lock_leave_front=1");

        // verify local version detection on freshly installed sandbox
        let mods = manifest["mods"].as_array().unwrap();
        let st = crate::config::load_state(&sandbox);
        let versions = crate::detect::detect_local_versions(mods, &sandbox, &st);
        println!("detected sandbox versions: {versions:?}");
        assert_eq!(versions.get("modmee-zh-cn").map(String::as_str), Some("2641"));
        assert_eq!(versions.get("allgarages99").map(String::as_str), Some("v1.0.4"));

        let _ = fs::remove_dir_all(r"C:\work\sandbox-bhm-test");
        println!("SANDBOX E2E TEST PASSED AND CLEANED");
    }

    #[test]
    fn cnf_target_normalization_and_native_controls_mapping() {
        let root = std::env::temp_dir().join(format!("bhm-cnf-norm-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::write(root.join("bin/cnf.exe"), b"cnf").unwrap();
        assert!(is_cnf_root(&root));
        assert!(!is_cnf_target(&root));
        assert_eq!(normalize_mod_target(&root), root.join("bin"));
        assert!(is_cnf_target(&normalize_mod_target(&root)));
        assert_eq!(normalize_mod_target(&root.join("bin")), root.join("bin"));

        let other = root.join("vodka-continued");
        fs::create_dir_all(&other).unwrap();
        assert_eq!(normalize_mod_target(&other), other);

        let raw = json!([{
            "id": "jf-pc-native-controls",
            "type": "zip",
            "strip_root": "mods",
            "dest_dir": "mods",
            "only": ["native_input.dll"],
            "detect": ["mods/native_input.dll"],
            "local_rules": [{"kind": "sha_map", "path": "mods/native_input.dll", "map": {"abc": "v1.6.0"}}],
            "ini": {"mods/native-input/native-input.ini": {"Language": "zh-Hans"}}
        }]);
        let adapted = apply_cnf_to_mods(&raw);
        let e = &adapted.as_array().unwrap()[0];
        assert_eq!(v_str(e, "dest_dir"), "plugins");
        assert_eq!(v_str(&e["moves"][0], "from"), "plugins/native_input.dll");
        assert_eq!(v_str(&e["moves"][0], "to"), "plugins/native_input.asi");
        assert_eq!(e["detect"][0].as_str().unwrap(), "plugins/native_input.asi");
        assert_eq!(e["local_rules"][0]["path"].as_str().unwrap(), "plugins/native_input.asi");
        assert_eq!(v_str(&e["ini"]["plugins/native-input/native-input.ini"], "Language"), "zh-Hans");
        assert_eq!(v_str(&e["ini"]["mods/native-input/native-input.ini"], "Language"), "");
        let _ = fs::remove_dir_all(&root);
    }
}
