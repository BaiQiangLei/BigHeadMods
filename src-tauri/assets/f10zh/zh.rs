use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, RwLock};
use std::time::{Instant, SystemTime};

#[path = "zh_data.rs"]
mod data;

struct Tpl {
    lits: Vec<String>,
    vars: Vec<String>,
    zh: String,
}

struct State {
    external: HashMap<String, String>,
    external_tpls: Vec<Tpl>,
    mtime: Option<SystemTime>,
    last_check: Instant,
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static MAP: LazyLock<HashMap<&'static str, &'static str>> =
        LazyLock::new(|| data::PAIRS.iter().copied().collect());
    &MAP
}

fn templates() -> &'static Vec<Tpl> {
    static T: LazyLock<Vec<Tpl>> = LazyLock::new(|| {
        data::TEMPLATES.iter().map(|(en, zh)| compile_tpl(en, zh)).collect()
    });
    &T
}

fn compile_tpl(en: &str, zh: &str) -> Tpl {
    let mut lits = Vec::new();
    let mut vars = Vec::new();
    let mut cur = String::new();
    let mut chars = en.chars().peekable();
    let mut anon = 0usize;
    while let Some(c) = chars.next() {
        if c == '{' {
            let mut inner = String::new();
            for c2 in chars.by_ref() {
                if c2 == '}' {
                    break;
                }
                inner.push(c2);
            }
            if inner.starts_with('{') || inner.starts_with('}') {
                cur.push('{');
                cur.push_str(&inner);
            } else {
                let name = inner.split([':', '?']).next().unwrap_or("").trim();
                lits.push(std::mem::take(&mut cur));
                if name.is_empty() {
                    vars.push(format!("arg{anon}"));
                    anon += 1;
                } else {
                    vars.push(name.to_owned());
                }
            }
        } else if c == '}' && chars.peek() == Some(&'}') {
            chars.next();
            cur.push('}');
        } else {
            cur.push(c);
        }
    }
    lits.push(cur);
    Tpl { lits, vars, zh: zh.to_owned() }
}

fn match_tpl(t: &Tpl, text: &str) -> Option<HashMap<String, String>> {
    let mut rest = text;
    let mut out = HashMap::new();
    if t.vars.is_empty() {
        return if t.lits.first().map(|l| l.as_str()) == Some(text) {
            Some(out)
        } else {
            None
        };
    }
    let prefix = &t.lits[0];
    rest = rest.strip_prefix(prefix.as_str())?;
    for i in 0..t.vars.len() {
        let next_lit = &t.lits[i + 1];
        if i + 1 == t.vars.len() {
            let pos = rest.rfind(next_lit.as_str())?;
            let val = rest[..pos].trim();
            out.insert(t.vars[i].clone(), val.to_owned());
            rest = &rest[pos + next_lit.len()..];
        } else {
            let pos = rest.find(next_lit.as_str())?;
            let val = rest[..pos].trim();
            if val.len() > 600 {
                return None;
            }
            out.insert(t.vars[i].clone(), val.to_owned());
            rest = &rest[pos + next_lit.len()..];
        }
    }
    if rest.is_empty() { Some(out) } else { None }
}

fn render_tpl(zh: &str, vars: &HashMap<String, String>, depth: u8) -> String {
    let mut out = String::new();
    let mut rest = zh;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let key = &after[..end];
        let lookup = key.split([':', '?']).next().unwrap_or(key);
        if let Some(val) = vars.get(lookup) {
            out.push_str(&tr_inner(val, depth + 1));
        } else {
            out.push('{');
            out.push_str(key);
            out.push('}');
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn try_templates(text: &str, depth: u8) -> Option<String> {
    for t in templates() {
        if let Some(vars) = match_tpl(t, text) {
            return Some(render_tpl(&t.zh, &vars, depth));
        }
    }
    if let Ok(s) = state().read() {
        for t in &s.external_tpls {
            if let Some(vars) = match_tpl(t, text) {
                return Some(render_tpl(&t.zh, &vars, depth));
            }
        }
    }
    None
}

fn lookup_exact_or_tpl(text: &str, depth: u8) -> Option<String> {
    if text.ends_with('.') && !text.ends_with("...") {
        let bare = text[..text.len() - 1].trim_end();
        if bare != text {
            if let Some(zh) = table().get(bare) {
                return Some((*zh).to_owned());
            }
        }
    }
    if let Some(zh) = table().get(text) {
        return Some((*zh).to_owned());
    }
    if let Ok(s) = state().read() {
        if let Some(zh) = s.external.get(text) {
            return Some(zh.clone());
        }
    }
    try_templates(text, depth)
}

fn try_sentences(text: &str, depth: u8) -> Option<String> {
    if !text.contains(". ") {
        return None;
    }
    let parts: Vec<&str> = text.split(". ").collect();
    if parts.len() < 2 || parts.len() > 4 {
        return None;
    }
    let mut out = Vec::with_capacity(parts.len());
    for (i, p) in parts.iter().enumerate() {
        let with_dot = if i + 1 < parts.len() || text.ends_with('.') { format!("{p}.") } else { (*p).to_owned() };
        let mut found = lookup_exact_or_tpl(&with_dot, depth + 1).or_else(|| lookup_exact_or_tpl(p.trim_end_matches('.'), depth + 1));
        if found.is_none() && !with_dot.ends_with('.') {
            found = lookup_exact_or_tpl(&format!("{p}."), depth + 1);
        }
        let hit = found?;
        out.push(hit.trim_end_matches(['。', '.']).to_owned());
    }
    let tail = if text.ends_with('.') { "。" } else { "" };
    Some(format!("{}{}", out.join("。"), tail))
}

fn state() -> &'static RwLock<State> {
    static STATE: LazyLock<RwLock<State>> = LazyLock::new(|| {
        let (external, external_tpls, mtime) = read_external();
        RwLock::new(State { external, external_tpls, mtime, last_check: Instant::now() })
    });
    &STATE
}

fn external_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.join("f10_zh.tsv"))
}

fn read_external() -> (HashMap<String, String>, Vec<Tpl>, Option<SystemTime>) {
    let mut map = HashMap::new();
    let mut tpls = Vec::new();
    let mut mtime = None;
    if let Some(path) = external_path() {
        if let Ok(meta) = std::fs::metadata(&path) {
            mtime = meta.modified().ok();
        }
        if let Ok(text) = std::fs::read_to_string(&path) {
            for line in text.lines() {
                let line = line.trim_end_matches('\r');
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = line.split_once('\t') {
                    if k.is_empty() {
                        continue;
                    }
                    if k.contains('{') && v.contains('{') {
                        tpls.push(compile_tpl(k, v));
                    } else {
                        map.insert(k.to_owned(), v.to_owned());
                    }
                }
            }
        }
    }
    (map, tpls, mtime)
}

fn refresh_if_changed() {
    let should_check = {
        let Ok(s) = state().read() else { return };
        s.last_check.elapsed().as_secs() >= 2
    };
    if !should_check {
        return;
    }
    let Ok(mut s) = state().write() else { return };
    if s.last_check.elapsed().as_secs() < 2 {
        return;
    }
    s.last_check = Instant::now();
    let new_mtime = external_path()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok());
    if new_mtime != s.mtime {
        let (external, external_tpls, mtime) = read_external();
        s.external = external;
        s.external_tpls = external_tpls;
        s.mtime = mtime;
    }
}

fn tr_inner(text: &str, depth: u8) -> Cow<'_, str> {
    if text.is_empty() || depth > 4 {
        return Cow::Borrowed(text);
    }
    if let Some(zh) = table().get(text) {
        return Cow::Borrowed(*zh);
    }
    if let Ok(s) = state().read() {
        if let Some(zh) = s.external.get(text) {
            return Cow::Owned(zh.clone());
        }
    }
    if let Some(hit) = try_templates(text, depth) {
        return Cow::Owned(hit);
    }
    if text.len() >= 20 {
        if let Some(joined) = try_sentences(text, depth) {
            return Cow::Owned(joined);
        }
    }
    Cow::Borrowed(text)
}

pub fn tr(text: &str) -> Cow<'_, str> {
    if text.is_empty() || !text.bytes().any(|b| b.is_ascii_alphabetic()) {
        return Cow::Borrowed(text);
    }
    refresh_if_changed();
    static CACHE: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    if let Ok(cache) = CACHE.try_lock() {
        if let Some(hit) = cache.get(text) {
            return Cow::Owned(hit.clone());
        }
    }
    let out = tr_inner(text, 0).into_owned();
    if let Ok(mut cache) = CACHE.try_lock() {
        if cache.len() > 16384 {
            cache.clear();
        }
        cache.insert(text.to_owned(), out.clone());
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod zh_tests {
    use super::*;

    #[test]
    fn named_and_anon_templates_render() {
        let t = compile_tpl("Press Enter or {confirm}, or click this row, to switch to {to}.", "按 Enter 或 {confirm}，或点击此行切换到 {to}。");
        let vars = match_tpl(&t, "Press Enter or A, or click this row, to switch to High.").unwrap();
        assert_eq!(vars.get("to").map(String::as_str), Some("High"));
        let out = render_tpl(&t.zh, &vars, 0);
        assert_eq!(out, "按 Enter 或 A，或点击此行切换到 高。");
        let w = crate::text::measure("光", crate::text::TextStyle::new(crate::text::Face::Regular, 20.0));
        assert!((w - 20.0).abs() < 1.5, "cjk advance should be full em, got {w}");

        let t2 = compile_tpl("Preparing shaders, {} left", "正在准备着色器，剩余 {arg0}");
        let v2 = match_tpl(&t2, "Preparing shaders, 42 left").unwrap();
        assert_eq!(render_tpl(&t2.zh, &v2, 0), "正在准备着色器，剩余 42");
    }
}
