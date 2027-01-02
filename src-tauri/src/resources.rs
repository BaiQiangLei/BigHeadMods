use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

use crate::net;

struct ResourceProvider {
    id: &'static str,
    api: &'static str,
    page: &'static str,
}

const PROVIDERS: &[ResourceProvider] = &[
    ResourceProvider {
        id: "vc",
        api: "https://git.gtahub.st/api/v1/repos/ClemEsBot1/vodka-continued/releases?limit=10",
        page: "https://git.gtahub.st/ClemEsBot1/vodka-continued/releases",
    },
    ResourceProvider {
        id: "cnf",
        api: "https://git.gtahub.st/api/v1/repos/recklessfish/CNF-Larp/releases?limit=10",
        page: "https://git.gtahub.st/recklessfish/CNF-Larp/releases",
    },
    ResourceProvider {
        id: "tequila",
        api: "https://api.github.com/repos/recompdev/tequila/releases?per_page=10",
        page: "https://github.com/recompdev/tequila/releases",
    },
    ResourceProvider {
        id: "lmp",
        api: "https://git.larpcity.xyz/api/v1/repos/larpcity/larp/releases?limit=10",
        page: "https://git.larpcity.xyz/larpcity/larp/releases",
    },
    ResourceProvider {
        id: "lmb",
        api: "https://api.github.com/repos/larp-more-better/larp-more-better/releases?per_page=10",
        page: "https://github.com/larp-more-better/larp-more-better/releases",
    },
    ResourceProvider {
        id: "vodka",
        api: "https://git.gtahub.st/api/v1/repos/github/git.vodka.build--skuza--vodka/releases?limit=10",
        page: "https://git.gtahub.st/github/git.vodka.build--skuza--vodka/releases",
    },
];

fn find_provider(id: &str) -> Option<&'static ResourceProvider> {
    PROVIDERS.iter().find(|p| p.id == id)
}

fn normalize_releases(v: Value, fallback_page: &str) -> Result<Vec<Value>, String> {
    let arr = v.as_array().ok_or_else(|| "版本接口返回的不是列表".to_string())?;
    let mut out = Vec::new();
    for item in arr.iter().take(10) {
        let tag = item.get("tag_name").and_then(|x| x.as_str()).unwrap_or("").trim();
        if tag.is_empty() {
            continue;
        }
        let page_url = item.get("html_url").and_then(|x| x.as_str()).unwrap_or(fallback_page);
        let assets = item
            .get("assets")
            .and_then(|x| x.as_array())
            .map(|list| {
                list.iter()
                    .filter_map(|a| {
                        let name = a.get("name").and_then(|x| x.as_str()).unwrap_or("");
                        let url = a.get("browser_download_url").and_then(|x| x.as_str()).unwrap_or("");
                        if name.is_empty() || !(url.starts_with("https://") || url.starts_with("http://")) {
                            return None;
                        }
                        Some(json!({
                            "name": name,
                            "url": url,
                            "size": a.get("size").and_then(|x| x.as_u64()).unwrap_or(0),
                        }))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        out.push(json!({
            "tag": tag,
            "name": item.get("name").and_then(|x| x.as_str()).unwrap_or(tag),
            "date": item.get("published_at").or_else(|| item.get("created_at")).and_then(|x| x.as_str()).unwrap_or(""),
            "prerelease": item.get("prerelease").and_then(|x| x.as_bool()).unwrap_or(false),
            "pageUrl": page_url,
            "assets": assets,
        }));
    }
    Ok(out)
}

#[tauri::command]
pub async fn resource_releases(provider: String, proxy: String) -> Result<Value, String> {
    if provider == "cnfzh" {
        let page = "https://github.com/BaiQiangLei/BigHeadMods/releases/tag/cnf-zh-v1.0.0";
        let url = "https://github.com/BaiQiangLei/BigHeadMods/releases/download/cnf-zh-v1.0.0/CNF-zh-community-2027.01.01.10.14-v1.0.0.zip";
        return Ok(json!({
            "pageUrl": page,
            "items": [{
                "tag": "2027.01.01.10.14-zh1",
                "name": "CNF 社区汉化（预览）2027.01.01.10.14",
                "date": "2027-01-02T00:00:00Z",
                "prerelease": true,
                "pageUrl": page,
                "assets": [{ "name": "CNF-zh-community-2027.01.01.10.14-v1.0.0.zip", "url": url, "size": 18972367 }]
            }]
        }));
    }
    let p = find_provider(&provider).ok_or_else(|| format!("未知的资源项目: {provider}"))?;
    let client = net::async_client(&proxy)?;
    let mut last_err = String::new();
    for attempt in 0..2u32 {
        let result = async {
            let resp = client
                .get(p.api)
                .header("User-Agent", "BigHeadMods")
                .header("Accept", "application/json")
                .timeout(Duration::from_secs(45))
                .send()
                .await
                .map_err(|e| format!("请求版本接口失败: {e}"))?;
            let status = resp.status();
            if !status.is_success() {
                return Err(format!("版本接口返回 HTTP {}（{}）", status.as_u16(), p.page));
            }
            let v: Value = resp.json().await.map_err(|e| format!("版本 JSON 解析失败: {e}"))?;
            normalize_releases(v, p.page)
        }
        .await;
        match result {
            Ok(items) => return Ok(json!({ "items": items, "pageUrl": p.page })),
            Err(e) => {
                last_err = e;
                if attempt == 0 {
                    tokio::time::sleep(Duration::from_millis(600)).await;
                }
            }
        }
    }
    Err(format!("{last_err}"))
}

#[tauri::command]
pub fn resource_default_dir() -> String {
    default_download_dir().to_string_lossy().to_string()
}

fn default_download_dir() -> PathBuf {
    let base = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Downloads").join("BigHeadMods")
}

fn safe_asset_filename(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or("download.zip");
    let mut s: String = last
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+' | '(' | ')' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    while s.contains("..") {
        s = s.replace("..", ".");
    }
    let t = s.trim().trim_start_matches('.');
    if t.is_empty() { "download.zip".to_string() } else { t.to_string() }
}

#[tauri::command]
pub async fn resource_download(
    app: AppHandle,
    url: String,
    filename: String,
    dir: String,
    proxy: String,
) -> Result<Value, String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.contains(char::is_whitespace) {
        return Err("下载地址无效（仅支持 http/https）".to_string());
    }
    let base_dir = if dir.trim().is_empty() {
        default_download_dir()
    } else {
        PathBuf::from(dir.trim())
    };
    let safe_name = safe_asset_filename(&filename);
    tauri::async_runtime::spawn_blocking(move || -> Result<Value, String> {
        let log = |msg: String| {
            let _ = app.emit("bhm-event", json!({"kind": "log", "message": msg}));
        };
        std::fs::create_dir_all(&base_dir).map_err(|e| format!("创建下载目录失败: {e}"))?;
        let dst = base_dir.join(&safe_name);
        if dst.exists() {
            let ok_size = dst.metadata().map(|m| m.len() > 0).unwrap_or(false);
            if ok_size {
                log(format!("[资源下载] 本地已有文件，直接复用：{}", dst.display()));
                return Ok(json!({ "path": dst.to_string_lossy(), "cached": true }));
            }
            let _ = std::fs::remove_file(&dst);
        }
        let client = net::blocking_client(&proxy)?;
        net::download_to_file(&client, &url, &dst, &safe_name, &log)?;
        Ok(json!({ "path": dst.to_string_lossy(), "cached": false }))
    })
    .await
    .map_err(|e| format!("下载任务异常中断: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn providers_are_unique_and_complete() {
        let mut ids: Vec<&str> = PROVIDERS.iter().map(|p| p.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), PROVIDERS.len());
        for p in PROVIDERS {
            assert!(p.api.starts_with("https://"));
            assert!(p.page.starts_with("https://"));
        }
    }

    #[test]
    fn asset_filename_cannot_escape_directory() {
        assert_eq!(safe_asset_filename("../a/b.zip"), "b.zip");
        assert_eq!(safe_asset_filename("..\\..\\evil.exe"), "evil.exe");
        assert!(!safe_asset_filename("a/b.7z").contains('/'));
        assert_eq!(safe_asset_filename(""), "download.zip");
    }

    #[test]
    fn normalize_releases_keeps_download_urls_only() {
        let v = json!([
            {
                "tag_name": "v1",
                "html_url": "https://example.com/v1",
                "assets": [
                    {"name":"a.zip","browser_download_url":"https://example.com/a.zip","size":10},
                    {"name":"local","browser_download_url":"file:///x"}
                ]
            },
            {"tag_name":"", "assets":[]}
        ]);
        let out = normalize_releases(v, "https://example.com").unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["assets"].as_array().unwrap().len(), 1);
    }
}
