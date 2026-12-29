use regex::Regex;
use reqwest::{blocking::Client as BlockingClient, Client};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use crate::config::v_str;

pub fn normalize_proxy(proxy: &str) -> String {
    let p = proxy.trim();
    if p.is_empty() {
        return String::new();
    }
    if p.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(port) = p.parse::<u16>() {
            if port > 0 {
                return format!("socks5h://127.0.0.1:{port}");
            }
        }
    }
    if let Some(rest) = p.strip_prefix("socks5://").or_else(|| p.strip_prefix("SOCKS5://")) {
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
        .redirect(reqwest::redirect::Policy::limited(10));
    let p = normalize_proxy(proxy);
    if !p.is_empty() {
        b = b.proxy(reqwest::Proxy::all(&p).map_err(|e| format!("代理地址无效: {e}"))?);
    }
    b.build().map_err(|e| format!("创建网络客户端失败: {e}"))
}

fn is_oss_url(url: &str) -> bool {
    url.contains(".aliyuncs.com/")
}

fn direct_blocking_client() -> &'static BlockingClient {
    static C: OnceLock<BlockingClient> = OnceLock::new();
    C.get_or_init(|| {
        BlockingClient::builder()
            .user_agent("BigHeadMods/0.3")
            .no_proxy()
            .connect_timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()
            .expect("direct blocking client")
    })
}

fn direct_async_client() -> &'static Client {
    static C: OnceLock<Client> = OnceLock::new();
    C.get_or_init(|| {
        Client::builder()
            .user_agent("BigHeadMods/0.3")
            .no_proxy()
            .connect_timeout(Duration::from_secs(12))
            .timeout(Duration::from_secs(25))
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()
            .expect("direct async client")
    })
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
        let primary = if is_oss_url(src) { direct_async_client() } else { client };
        let first_err = match primary.get(src).timeout(Duration::from_secs(20)).send().await {
            Ok(resp) if resp.status().is_success() => return resp.text().await.map_err(|e| format!("读取响应失败: {e}")),
            Ok(resp) => format!("HTTP {}", resp.status().as_u16()),
            Err(e) => format!("{e}"),
        };

        let is_official_manifest = src == crate::config::DEFAULT_MANIFEST_URL
            || src == crate::config::JSDELIVR_MANIFEST_URL
            || src.contains("jsdelivr.net/gh/BaiQiangLei/bighead-mods");

        let mut fallbacks: Vec<(String, bool)> = Vec::new();
        if is_official_manifest {
            let oss_u = crate::config::DEFAULT_MANIFEST_URL.to_string();
            let cdn_u = crate::config::JSDELIVR_MANIFEST_URL.to_string();
            if src != oss_u {
                fallbacks.push((oss_u, true));
            }
            if src != cdn_u {
                fallbacks.push((cdn_u, false));
            }
        }
        if let Some(fb) = raw_to_jsdelivr(src) {
            if fb != src {
                fallbacks.push((fb, false));
            }
        }

        for (fb_url, use_direct) in &fallbacks {
            let c = if *use_direct { direct_async_client() } else { client };
            if let Ok(r2) = c.get(fb_url).timeout(Duration::from_secs(20)).send().await {
                if r2.status().is_success() {
                    if let Ok(t) = r2.text().await {
                        return Ok(t);
                    }
                }
            }
        }
        Err(format!("请求失败 {src}: {first_err}（备用清单源也不可达）"))
    } else {
        std::fs::read_to_string(src).map_err(|e| format!("读取本地清单失败 {src}: {e}"))
    }
}

pub fn fetch_text_blocking(client: &BlockingClient, src: &str) -> Result<String, String> {
    if src.starts_with("http://") || src.starts_with("https://") {
        let c = if is_oss_url(src) { direct_blocking_client() } else { client };
        let resp = c
            .get(src)
            .timeout(Duration::from_secs(25))
            .send()
            .map_err(|e| format!("请求失败 {src}: {e}"))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("请求返回 HTTP {}: {}", status.as_u16(), src));
        }
        resp.text().map_err(|e| format!("读取响应失败: {e}"))
    } else {
        std::fs::read_to_string(src).map_err(|e| format!("读取本地清单失败 {src}: {e}"))
    }
}

pub fn download_to_file(
    client: &BlockingClient,
    url: &str,
    dst: &Path,
    label: &str,
    log: &dyn Fn(String),
) -> Result<(), String> {
    use std::io::{Read, Write};

    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建缓存目录失败: {e}"))?;
    }
    let eff_client: &BlockingClient = if is_oss_url(url) { direct_blocking_client() } else { client };
    let part = dst.with_extension("part");
    let mut last_err = String::new();
    for attempt in 0..3u32 {
        let result = (|| -> Result<(), String> {
            let mut resp = eff_client
                .get(url)
                .timeout(Duration::from_secs(600))
                .send()
                .map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("HTTP {}", resp.status().as_u16()));
            }
            let total = resp.content_length().unwrap_or(0);
            if attempt == 0 {
                if total > 0 {
                    log(format!("[下载] {label} 开始（共 {:.1} MB）", total as f64 / 1048576.0));
                } else {
                    log(format!("[下载] {label} 开始（服务器未提供文件大小）"));
                }
            }
            let start = std::time::Instant::now();
            let mut last_log = std::time::Instant::now();
            let mut done: u64 = 0;
            let mut buf = [0u8; 65536];
            let mut f = std::fs::File::create(&part).map_err(|e| format!("创建临时下载文件失败: {e}"))?;
            loop {
                let n = resp.read(&mut buf).map_err(|e| format!("下载流中断: {e}"))?;
                if n == 0 {
                    break;
                }
                f.write_all(&buf[..n]).map_err(|e| format!("写入下载文件失败: {e}"))?;
                done += n as u64;
                if last_log.elapsed().as_secs_f32() >= 2.0 {
                    let secs = start.elapsed().as_secs_f32().max(0.1);
                    let speed = done as f64 / 1048576.0 / secs as f64;
                    if total > 0 {
                        let pct = done.saturating_mul(100) / total;
                        log(format!(
                            "[下载] {label}: {:.1}/{:.1} MB ({}%) · {:.2} MB/s",
                            done as f64 / 1048576.0,
                            total as f64 / 1048576.0,
                            pct,
                            speed
                        ));
                    } else {
                        log(format!("[下载] {label}: 已下载 {:.1} MB · {:.2} MB/s", done as f64 / 1048576.0, speed));
                    }
                    last_log = std::time::Instant::now();
                }
            }
            f.flush().map_err(|e| format!("刷新下载文件失败: {e}"))?;
            drop(f);
            std::fs::rename(&part, dst).map_err(|e| format!("保存文件失败: {e}"))?;
            if total > 0 && done < total.saturating_sub(1024) {
                return Err(format!("下载不完整：收到 {done} 字节，预期 {total} 字节"));
            }
            let secs = start.elapsed().as_secs_f32().max(0.1);
            log(format!(
                "[下载] {label} 完成（{:.1} MB，耗时 {:.0}s）",
                done as f64 / 1048576.0,
                secs
            ));
            Ok(())
        })();
        match result {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = e;
                let _ = std::fs::remove_file(&part);
                if attempt < 2 {
                    log(format!("[下载] {label} 第 {} 次下载失败（{last_err}），正在重试…", attempt + 1));
                    std::thread::sleep(Duration::from_millis(800 * (attempt as u64 + 1)));
                }
            }
        }
    }
    Err(format!("下载失败（重试 3 次仍失败，请检查代理或网络后重试）: {last_err} — {url}"))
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
        .timeout(Duration::from_secs(30))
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
        .timeout(Duration::from_secs(30))
        .send()
        .map_err(|e| format!("查询版本失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("版本接口 HTTP {}", resp.status().as_u16()));
    }
    let d: Value = resp.json().map_err(|e| format!("解析版本 JSON 失败: {e}"))?;
    parse_release_json(&d, entry, &api)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn oss_url_detection_for_direct_bypass() {
        assert!(is_oss_url("https://bighead-mods-1332.oss-cn-beijing.aliyuncs.com/manifest.json"));
        assert!(!is_oss_url("https://cdn.jsdelivr.net/gh/BaiQiangLei/bighead-mods@main/manifest.json"));
    }

    #[test]
    fn proxy_normalization_accepts_port_only() {
        assert_eq!(normalize_proxy("3067"), "socks5h://127.0.0.1:3067");
        assert_eq!(normalize_proxy(" 7890 "), "socks5h://127.0.0.1:7890");
        assert_eq!(normalize_proxy("socks5://127.0.0.1:3067"), "socks5h://127.0.0.1:3067");
        assert_eq!(normalize_proxy("127.0.0.1:7890"), "http://127.0.0.1:7890");
        assert_eq!(normalize_proxy("http://127.0.0.1:7890"), "http://127.0.0.1:7890");
        assert_eq!(normalize_proxy(""), "");
    }
    use std::sync::{Arc, Mutex};

    #[test]
    fn streaming_download_writes_exact_bytes_and_logs_progress() {
        let body: Vec<u8> = (0..400_000u32).map(|i| (i % 251) as u8).collect();
        let body_srv = body.clone();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let expected_len = body.len();
        std::thread::spawn(move || {
            for _ in 0..2 {
                let Ok((mut stream, _)) = listener.accept() else { break };
                let mut req = [0u8; 1024];
                let _ = stream.read(&mut req);
                let hdr = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body_srv.len());
                let _ = stream.write_all(hdr.as_bytes());
                let _ = stream.write_all(&body_srv);
                let _ = stream.flush();
            }
        });

        let client = blocking_client("").unwrap();
        let dir = std::env::temp_dir().join(format!("bhm-dl-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dst = dir.join("sample.zip");
        let logs = Arc::new(Mutex::new(Vec::<String>::new()));
        let logs2 = logs.clone();
        let url = format!("http://{addr}/file.zip");
        download_to_file(&client, &url, &dst, "sample", &move |m| {
            logs2.lock().unwrap().push(m);
        })
        .unwrap();

        let got = std::fs::read(&dst).unwrap();
        assert_eq!(got.len(), expected_len);
        assert_eq!(got, body);
        assert!(!dst.with_extension("part").exists(), ".part file left behind");
        let l = logs.lock().unwrap();
        assert!(l.iter().any(|x| x.contains("[下载] sample 开始")), "missing start log: {l:?}");
        assert!(l.iter().any(|x| x.contains("[下载] sample 完成")), "missing done log: {l:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
