use regex::Regex;
use reqwest::{blocking::Client as BlockingClient, Client};
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

use crate::config::v_str;

pub fn normalize_proxy(proxy: &str) -> String {
    let p = proxy.trim();
    if p.is_empty() {
        return String::new();
    }
    if let Some(rest) = p.strip_prefix("socks5://") {
        format!("socks5h://{rest}")
    } else if p.contains("://") {
        p.to_string()
    } else {
        format!("http://{p}")
    }
}

pub fn async_client(proxy: &str) -> Result<Client, String> {
    let mut b = Client::builder()
        .user_agent("BigHeadMods/0.2")
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(90))
        .redirect(reqwest::redirect::Policy::limited(10));
    let p = normalize_proxy(proxy);
    if !p.is_empty() {
        b = b.proxy(reqwest::Proxy::all(&p).map_err(|e| format!("代理地址无效: {e}"))?);
    }
    b.build().map_err(|e| format!("创建网络客户端失败: {e}"))
}

pub fn blocking_client(proxy: &str) -> Result<BlockingClient, String> {
    let mut b = BlockingClient::builder()
        .user_agent("BigHeadMods/0.2")
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(600))
        .redirect(reqwest::redirect::Policy::limited(10));
    let p = normalize_proxy(proxy);
    if !p.is_empty() {
        b = b.proxy(reqwest::Proxy::all(&p).map_err(|e| format!("代理地址无效: {e}"))?);
    }
    b.build().map_err(|e| format!("创建网络客户端失败: {e}"))
}

fn raw_to_jsdelivr(src: &str) -> Option<String> {
    let rest = src.strip_prefix("https://raw.githubusercontent.com/")?;
    let (owner, rest) = rest.split_once('/')?;
    let (repo, rest) = rest.split_once('/')?;
    let (branch, path) = rest.split_once('/')?;
    Some(format!("https://cdn.jsdelivr.net/gh/{owner}/{repo}@{branch}/{path}"))
}

pub async fn fetch_text(client: &Client, src: &str) -> Result<String, String> {
    if src.starts_with("http://") || src.starts_with("https://") {
        let first_err = match client.get(src).send().await {
            Ok(resp) if resp.status().is_success() => return resp.text().await.map_err(|e| format!("读取响应失败: {e}")),
            Ok(resp) => format!("HTTP {}", resp.status().as_u16()),
            Err(e) => format!("{e}"),
        };
        // raw.githubusercontent.com 被墙或代理节点返回 503 时自动回退 jsDelivr 镜像
        if let Some(fallback) = raw_to_jsdelivr(src) {
            let r2 = client
                .get(&fallback)
                .timeout(std::time::Duration::from_secs(20))
                .send()
                .await
                .map_err(|e| format!("原地址失败({first_err})，镜像也失败: {e}"))?;
            if r2.status().is_success() {
                return r2.text().await.map_err(|e| format!("读取镜像响应失败: {e}"));
            }
            return Err(format!("原地址失败({first_err})，镜像返回 HTTP {}", r2.status().as_u16()));
        }
        Err(format!("请求失败 {src}: {first_err}"))
    } else {
        std::fs::read_to_string(src).map_err(|e| format!("读取本地清单失败 {src}: {e}"))
    }
}

pub fn fetch_text_blocking(client: &BlockingClient, src: &str) -> Result<String, String> {
    if src.starts_with("http://") || src.starts_with("https://") {
        let resp = client.get(src).send().map_err(|e| format!("请求失败 {src}: {e}"))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("请求返回 HTTP {}: {}", status.as_u16(), src));
        }
        resp.text().map_err(|e| format!("读取响应失败: {e}"))
    } else {
        std::fs::read_to_string(src).map_err(|e| format!("读取本地清单失败 {src}: {e}"))
    }
}

pub fn download_to_file(client: &BlockingClient, url: &str, dst: &Path) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建缓存目录失败: {e}"))?;
    }
    let mut last_err = String::new();
    for attempt in 0..3 {
        let result = (|| -> Result<(), String> {
            let resp = client.get(url).send().map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("HTTP {}", resp.status().as_u16()));
            }
            let bytes = resp.bytes().map_err(|e| e.to_string())?;
            let part = dst.with_extension("part");
            std::fs::write(&part, &bytes).map_err(|e| format!("写入文件失败: {e}"))?;
            std::fs::rename(&part, dst).map_err(|e| format!("保存文件失败: {e}"))?;
            Ok(())
        })();
        match result {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = e;
                std::thread::sleep(std::time::Duration::from_millis(600 * (attempt + 1)));
            }
        }
    }
    Err(format!("下载失败 ({last_err}): {url}"))
}

fn parse_release_json(d: &Value, entry: &Value, api: &str) -> Result<Value, String> {
    let version = d
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("接口返回缺少 tag_name: {api}"))?
        .to_string();
    let assets = d.get("assets").and_then(|a| a.as_array()).cloned().unwrap_or_default();
    let want = v_str(entry, "asset");
    let pat = v_str(entry, "asset_regex");
    let re = if !pat.is_empty() {
        Regex::new(pat).ok()
    } else {
        None
    };

    let mut chosen: Option<&Value> = None;
    for a in &assets {
        let name = a.get("name").and_then(|n| n.as_str()).unwrap_or("");
        if !want.is_empty() && name == want {
            chosen = Some(a);
            break;
        }
        if !want.is_empty() {
            continue;
        }
        if let Some(r) = &re {
            if r.is_match(name) {
                chosen = Some(a);
                break;
            }
        }
    }
    if chosen.is_none() && want.is_empty() && pat.is_empty() && assets.len() == 1 {
        chosen = assets.get(0);
    }

    let chosen = chosen.ok_or_else(|| {
        let names: Vec<String> = assets
            .iter()
            .map(|a| a.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string())
            .collect();
        format!(
            "在 {} 找不到匹配资产 ({})，现有: [{}]",
            api,
            if !want.is_empty() { want } else { pat },
            names.join(", ")
        )
    })?;

    let url = chosen
        .get("browser_download_url")
        .and_then(|u| u.as_str())
        .ok_or_else(|| "资产缺少 browser_download_url".to_string())?
        .to_string();
    let sha = chosen
        .get("digest")
        .and_then(|d| d.as_str())
        .and_then(|s| s.strip_prefix("sha256:"))
        .map(|s| s.to_string());

    Ok(json!({
        "version": version,
        "url": url,
        "sha256": sha,
    }))
}

pub async fn latest_release_async(client: &Client, entry: &Value) -> Result<Value, String> {
    let api = {
        let ra = v_str(entry, "release_api");
        if !ra.is_empty() {
            ra.to_string()
        } else {
            let repo = v_str(entry, "repo");
            if repo.is_empty() {
                return Err("未配置 repo 或 release_api".to_string());
            }
            format!("https://api.github.com/repos/{repo}/releases/latest")
        }
    };
    let resp = client
        .get(&api)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("查询版本失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("版本接口 HTTP {}", resp.status().as_u16()));
    }
    let d: Value = resp.json().await.map_err(|e| format!("解析版本 JSON 失败: {e}"))?;
    parse_release_json(&d, entry, &api)
}

pub fn latest_release_blocking(client: &BlockingClient, entry: &Value) -> Result<Value, String> {
    let api = {
        let ra = v_str(entry, "release_api");
        if !ra.is_empty() {
            ra.to_string()
        } else {
            let repo = v_str(entry, "repo");
            if repo.is_empty() {
                return Err("未配置 repo 或 release_api".to_string());
            }
            format!("https://api.github.com/repos/{repo}/releases/latest")
        }
    };
    let resp = client
        .get(&api)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|e| format!("查询版本失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("版本接口 HTTP {}", resp.status().as_u16()));
    }
    let d: Value = resp.json().map_err(|e| format!("解析版本 JSON 失败: {e}"))?;
    parse_release_json(&d, entry, &api)
}
