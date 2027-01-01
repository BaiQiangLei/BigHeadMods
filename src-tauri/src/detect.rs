use regex::{bytes::Regex as BytesRegex, Regex};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;

use crate::config::{norm_rel, v_str};

#[cfg(windows)]
fn read_pe_version(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let mut handle: u32 = 0;
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), &mut handle);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(wide.as_ptr(), handle, size, buf.as_mut_ptr() as *mut _) == 0 {
            return None;
        }
        let root: Vec<u16> = ['\\', '\0'].iter().map(|c| *c as u16).collect();
        let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut len: u32 = 0;
        if VerQueryValueW(
            buf.as_ptr() as *const _,
            root.as_ptr(),
            &mut ptr,
            &mut len,
        ) == 0
            || ptr.is_null()
        {
            return None;
        }
        let info = ptr as *const u32;
        let ms = *info.add(2);
        let ls = *info.add(3);
        let major = (ms >> 16) & 0xffff;
        let minor = ms & 0xffff;
        let hi = (ls >> 16) & 0xffff;
        let lo = ls & 0xffff;
        if lo != 0 {
            Some(format!("{major}.{minor}.{hi}.{lo}"))
        } else {
            Some(format!("{major}.{minor}.{hi}"))
        }
    }
}

#[cfg(not(windows))]
fn read_pe_version(_path: &Path) -> Option<String> {
    None
}

fn sha256_hex(p: &Path) -> Option<String> {
    let data = std::fs::read(p).ok()?;
    let mut h = Sha256::new();
    h.update(&data);
    Some(hex::encode(h.finalize()))
}

pub fn detect_local_versions(
    entries: &[Value],
    target: &Path,
    state: &Value,
) -> HashMap<String, String> {
    let mut res: HashMap<String, String> = HashMap::new();
    let target_valid = target.is_dir();

    for e in entries {
        let mid = v_str(e, "id").to_string();
        if target_valid {
            if let Some(v) = state
                .get(&mid)
                .and_then(|s| s.get("version"))
                .and_then(|v| v.as_str())
            {
                let det_ok = match e.get("detect").and_then(|d| d.as_array()) {
                    Some(arr) if !arr.is_empty() => arr
                        .iter()
                        .filter_map(|x| x.as_str())
                        .all(|r| target.join(norm_rel(r).replace('/', std::path::MAIN_SEPARATOR_STR)).exists()),
                    _ => true,
                };
                if !v.is_empty() && det_ok {
                    res.insert(mid, v.to_string());
                    continue;
                }
            }
        }

        let mut found: Option<String> = None;
        if target_valid {
            let det_check: Vec<String> = e
                .get("detect")
                .and_then(|d| d.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str())
                        .map(|s| norm_rel(s).replace('/', std::path::MAIN_SEPARATOR_STR))
                        .collect()
                })
                .unwrap_or_default();
            let det_present = det_check.is_empty() || det_check.iter().all(|r| target.join(r).exists());
            let rules = e.get("local_rules").and_then(|r| r.as_array()).cloned().unwrap_or_default();
            for rule in rules.iter().filter(|_| det_present) {
                let rel = v_str(rule, "path");
                let p = target.join(norm_rel(rel).replace('/', std::path::MAIN_SEPARATOR_STR));
                let kind = v_str(rule, "kind");
                if !p.is_file() {
                    continue;
                }
                match kind {
                    "pe" => {
                        found = Some(read_pe_version(&p).unwrap_or_else(|| "未知版本".to_string()));
                        break;
                    }
                    "json" => {
                        if let Ok(text) = std::fs::read_to_string(&p) {
                            if let Ok(j) = serde_json::from_str::<Value>(&text) {
                                if let Some(val) = j.get(v_str(rule, "key")) {
                                    let s = match val {
                                        Value::String(s) => s.clone(),
                                        other => other.to_string(),
                                    };
                                    if !s.is_empty() && s != "null" {
                                        found = Some(s);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    "text_re" => {
                        if let Ok(text) = std::fs::read_to_string(&p) {
                            if let Ok(re) = Regex::new(v_str(rule, "pattern")) {
                                if let Some(cap) = re.captures(&text) {
                                    if let Some(m) = cap.get(1) {
                                        found = Some(m.as_str().trim().to_string());
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    "bin_re" => {
                        if let Ok(bytes) = std::fs::read(&p) {
                            if let Ok(re) = BytesRegex::new(v_str(rule, "pattern")) {
                                if let Some(cap) = re.captures(&bytes) {
                                    if let Some(m) = cap.get(1) {
                                        found = Some(String::from_utf8_lossy(m.as_bytes()).trim().to_string());
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    "tsv_count" => {
                        if let Ok(text) = std::fs::read_to_string(&p) {
                            let n = text
                                .lines()
                                .filter(|l| l.contains('\t') && !l.starts_with('#'))
                                .count();
                            found = Some(format!("{n} 条"));
                            break;
                        }
                    }
                    "sha_map" => {
                        if let Some(h) = sha256_hex(&p) {
                            if let Some(v) = rule
                                .get("map")
                                .and_then(|m| m.get(&h))
                                .and_then(|v| v.as_str())
                            {
                                found = Some(v.to_string());
                                break;
                            }
                        }
                    }
                    _ => {}
                }
            }

            if found.is_none() {
                let det: Vec<String> = e
                    .get("detect")
                    .and_then(|d| d.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_str())
                            .map(|s| norm_rel(s).replace('/', std::path::MAIN_SEPARATOR_STR))
                            .collect()
                    })
                    .unwrap_or_default();
                if !det.is_empty() && det.iter().all(|r| target.join(r).exists()) {
                    found = Some("未知版本".to_string());
                }
            }
        }
        res.insert(mid, found.unwrap_or_else(|| "未安装".to_string()));
    }
    res
}
