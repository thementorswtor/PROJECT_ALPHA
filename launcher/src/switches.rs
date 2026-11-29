//! Every `VICTORY_*` variable the runtime reads, for the Avançado page: a catalog made from the
//! repository's sources (`ProjectAlpha.exe --gen-switches <repo>` writes assets/switches.json,
//! which is built in), and the player's overrides, applied last to a start's environment.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const CATALOG_JSON: &str = include_str!("../assets/switches.json");

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Switch {
    pub name: String,
    /// The doc comment nearest to where it is read (trimmed, at most ~400 characters).
    pub description: String,
    /// `crates/victory-gpu/src/draw.rs:5625`.
    pub at: String,
    /// `victory-gpu / draw`.
    pub group: String,
    /// "onoff", "number" or "text".
    pub kind: String,
    /// The value when it is not set, when the source says ("1"/"0" for on/off).
    #[serde(default)]
    pub default: Option<String>,
    /// Experimental, diagnostic or test-only by its comment.
    #[serde(default)]
    pub experimental: bool,
}

/// The built-in catalog (empty if the file does not read).
pub fn catalog() -> &'static [Switch] {
    static CAT: std::sync::OnceLock<Vec<Switch>> = std::sync::OnceLock::new();
    CAT.get_or_init(|| serde_json::from_str(CATALOG_JSON).unwrap_or_default())
}

pub fn find(name: &str) -> Option<&'static Switch> {
    catalog().iter().find(|s| s.name == name)
}

/// The calls that read a variable, and what they say about its kind and default.
fn reader(callee: &str) -> Option<(&'static str, Option<&'static str>)> {
    Some(match callee {
        "toggled!" => ("onoff", Some("1")),
        "asked_for!" | "on" | "enabled" | "switched" => ("onoff", Some("0")),
        "number" | "num" | "ms" | "env_mb" => ("number", None),
        "var" | "var_os" | "env" | "env_path" => ("text", None),
        _ => return None,
    })
}

/// A name, its callee and where, in one line: `callee("VICTORY_X"` (callee may end in `!`).
fn reads(line: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(i) = rest.find("\"VICTORY_") {
        let after = &rest[i + 1..];
        let end = after.find('"').unwrap_or(after.len());
        let name = &after[..end];
        let before = rest[..i].trim_end();
        if let Some(b) = before.strip_suffix('(') {
            let callee: String = b.chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '!').collect::<Vec<_>>().into_iter().rev().collect();
            let valid = name.len() > 8 && name.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_');
            if valid && !name.ends_with('_') {
                out.push((name.to_string(), callee));
            }
        }
        rest = &after[end.min(after.len())..];
        if rest.starts_with('"') {
            rest = &rest[1..];
        }
    }
    out
}

/// The comment block nearest above line `i` (doc or plain), skipping a few lines of code (the
/// function's signature, a `let`); a line `}` at the start ends the search.
fn comment_above(lines: &[&str], i: usize) -> String {
    let own = lines[i].split_once("//").map(|(_, c)| c.trim_start_matches('/').trim().to_string()).unwrap_or_default();
    if !own.is_empty() {
        // a comment on the line itself is about this read
        return shorten(&own, 400);
    }
    let mut k = i;
    let mut skipped = 0;
    let mut block: Vec<String> = Vec::new();
    while k > 0 {
        k -= 1;
        let t = lines[k].trim();
        if t.starts_with("//") {
            block.push(t.trim_start_matches('/').trim_start_matches('!').trim().to_string());
            continue;
        }
        if !block.is_empty() || lines[k].starts_with('}') || skipped >= 8 {
            break;
        }
        skipped += 1;
    }
    block.reverse();
    let mut text = block.join(" ");
    if text.is_empty() {
        text = own;
    }
    shorten(&text.split_whitespace().collect::<Vec<_>>().join(" "), 400)
}

fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.clone(), |(a, _)| a.to_string());
    cut + "…"
}

/// What a comment says about the variable: kind and default.
fn from_comment(name: &str, text: &str, kind: &str, default: Option<&str>) -> (String, Option<String>) {
    let lower = text.to_lowercase();
    let mut kind = kind.to_string();
    let mut default = default.map(str::to_string);
    let says = |v: &str| text.contains(&format!("{name}={v}")) || text.contains(&format!("`{name}={v}`"));
    if kind == "text" && (says("1") || says("0")) {
        kind = "onoff".into();
        default = Some(if says("0") && !says("1") { "1" } else { "0" }.into());
    }
    // `NAME=<1..16>`: a number from one to the other in that place
    let placeholder = format!("{name}=<");
    let range = |t: &str| t.split_once('>').and_then(|(r, _)| r.split_once("..")).is_some_and(|(a, b)| a.parse::<f64>().is_ok() && b.parse::<f64>().is_ok());
    if kind == "text" && text.split(placeholder.as_str()).nth(1).is_some_and(range) {
        kind = "number".into();
    }
    if lower.contains("on by default") || lower.contains("default on") {
        default = Some("1".into());
    } else if lower.contains("off by default") || lower.contains("default off") {
        default = Some("0".into());
    }
    if let Some(p) = lower.find(" (the default)").or_else(|| lower.find(" (default)")) {
        let head: String = lower[..p].chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<Vec<_>>().into_iter().rev().collect();
        if !head.is_empty() && kind != "onoff" {
            kind = "number".into();
            default = Some(head);
        }
    }
    if let Some(p) = lower.find("default ") {
        let tail: String = lower[p + 8..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        if !tail.is_empty() && tail.parse::<f64>().is_ok() && kind != "onoff" {
            kind = "number".into();
            default = Some(tail.trim_end_matches('.').to_string());
        }
    }
    (kind, default)
}

fn group_of(rel: &str) -> String {
    let parts: Vec<&str> = rel.split('/').collect();
    let krate = parts.get(1).copied().unwrap_or("?");
    let module = parts.last().map(|f| f.trim_end_matches(".rs")).unwrap_or("?");
    let module = if module == "mod" || module == "lib" || module == "main" { parts.get(parts.len().saturating_sub(2)).copied().unwrap_or(module) } else { module };
    format!("{krate} / {module}")
}

/// The catalog of one source file's text (`rel`: its path from the repository, with `/`).
pub fn scan_text(rel: &str, text: &str) -> Vec<Switch> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    // a test module: until the `}` at its indentation (code after it is read again)
    let mut tests_end: Option<String> = None;
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if let Some(end) = &tests_end {
            if line.trim_end() == end {
                tests_end = None;
            }
            continue;
        }
        if t == "#[cfg(test)]" && lines.get(i + 1).is_some_and(|n| n.trim_start().starts_with("mod ") && n.trim_end().ends_with('{')) {
            tests_end = Some(format!("{}}}", &line[..line.len() - line.trim_start().len()]));
            continue;
        }
        if t.starts_with("//") {
            continue;
        }
        for (name, callee) in reads(line) {
            let Some((kind, default)) = reader(&callee) else { continue };
            let description = comment_above(&lines, i);
            let (mut kind, default) = from_comment(&name, &description, kind, default);
            let next = lines[i..(i + 3).min(lines.len())].join(" ");
            if kind == "text" && (next.contains(".is_some()") || next.contains("== \"1\"") || next.contains("!= \"0\"")) {
                kind = "onoff".into();
            } else if kind == "text" && (next.contains("parse::<") || next.contains(".parse()") || next.contains("parse().ok()")) {
                kind = "number".into();
            }
            let low = description.to_lowercase();
            let experimental = ["experimental", "diagnostic", "debug", "for tests", "a test"].iter().any(|w| low.contains(w));
            out.push(Switch { name, description, at: format!("{rel}:{}", i + 1), group: group_of(rel), kind, default, experimental });
        }
    }
    out
}

/// The catalog of a repository: crates/ and apps/, one entry per name (the read with the
/// longest description wins), sorted by group and name.
pub fn generate(repo: &Path) -> Vec<Switch> {
    let mut files = Vec::new();
    for top in ["crates", "apps"] {
        walk(&repo.join(top), &mut files);
    }
    files.sort();
    let mut by_name: BTreeMap<String, Switch> = BTreeMap::new();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        let rel = f.strip_prefix(repo).unwrap_or(&f).to_string_lossy().replace('\\', "/");
        for s in scan_text(&rel, &text) {
            match by_name.get_mut(&s.name) {
                Some(old) => {
                    if s.description.len() > old.description.len() {
                        let default = old.default.clone().or(s.default.clone());
                        *old = Switch { default, ..s };
                    }
                }
                None => {
                    by_name.insert(s.name.clone(), s);
                }
            }
        }
    }
    let mut v: Vec<Switch> = by_name.into_values().collect();
    v.sort_by(|a, b| (&a.group, &a.name).cmp(&(&b.group, &b.name)));
    v
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "target" || n == "tests" || n == "benches") {
                continue;
            }
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// `--gen-switches <repo> [out]`: writes the catalog (default: assets/switches.json beside the
/// launcher's sources when run from the repository).
pub fn write_catalog(repo: &Path, out: &Path) -> Result<usize, String> {
    let v = generate(repo);
    let json = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    std::fs::write(out, json + "\n").map_err(|e| e.to_string())?;
    Ok(v.len())
}

/// A preset file: `NAME=value` lines.
pub fn preset_text(overrides: &BTreeMap<String, String>) -> String {
    let mut s = String::from("# Project Alpha: variáveis VICTORY_* (Avançado). Uma por linha, NOME=valor.\r\n");
    for (k, v) in overrides {
        s += &format!("{k}={v}\r\n");
    }
    s
}

pub fn parse_preset(text: &str) -> BTreeMap<String, String> {
    crate::env::parse_switches(text).0.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
/// Whether a list makes a view once (`VICTORY_LIST_VIEWS=0`:
/// for every table).
pub(crate) fn list_views() -> bool {
    crate::toggled!("VICTORY_LIST_VIEWS")
}

/// `VICTORY_LEVEL`: 0: none; 2 (the default): some.
fn level() -> u32 { std::env::var("VICTORY_LEVEL").ok().and_then(|v| v.parse().ok()).unwrap_or(2) }

/// Pieces in flight (default 16).
fn pieces() -> u32 {
    let n = std::env::var("VICTORY_PIECES")
        .ok()
        .and_then(|v| v.parse::<u32>().ok());
    n.unwrap_or(16)
}

fn other() {
    // Experimental: the dump goes beside the cache.
    if std::env::var_os("VICTORY_DUMP").is_some() {}
    std::env::set_var("VICTORY_NOT_A_READ", "1");
    let p = std::env::var_os("VICTORY_LOG_FILE"); // where the log goes
}

/// Off unless asked.
fn asked() -> bool { crate::asked_for!("VICTORY_ASKED") }

/// `VICTORY_RANGE=<1..16>`: how many.
fn range() -> Option<u32> {
    let spec = std::env::var("VICTORY_RANGE").ok()?;
    of(&spec)
}

#[cfg(test)]
mod tests {
    fn t() { std::env::var("VICTORY_TEST_ONLY"); }
}

/// `VICTORY_HEX=<16 hex digits>`: not a number.
fn hex() -> Option<String> { std::env::var("VICTORY_HEX").ok() }

/// After the test module: read again (`VICTORY_LATER=1`).
fn later() -> bool { crate::asked_for!("VICTORY_LATER") }
"#;

    #[test]
    fn scans_reads_with_their_comments() {
        let v = scan_text("crates/victory-gpu/src/draw.rs", SAMPLE);
        let names: Vec<&str> = v.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["VICTORY_LIST_VIEWS", "VICTORY_LEVEL", "VICTORY_PIECES", "VICTORY_DUMP", "VICTORY_LOG_FILE", "VICTORY_ASKED", "VICTORY_RANGE", "VICTORY_HEX", "VICTORY_LATER"]);
        let get = |n: &str| v.iter().find(|s| s.name == n).unwrap();
        assert_eq!(get("VICTORY_RANGE").kind, "number", "`NAME=<1..16>` names a number");
        assert_eq!(get("VICTORY_HEX").kind, "text");
        let lv = get("VICTORY_LIST_VIEWS");
        assert_eq!((lv.kind.as_str(), lv.default.as_deref()), ("onoff", Some("1")));
        assert!(lv.description.starts_with("Whether a list makes a view once"));
        assert_eq!(lv.at, "crates/victory-gpu/src/draw.rs:5");
        assert_eq!(lv.group, "victory-gpu / draw");
        let p = get("VICTORY_PIECES");
        assert_eq!((p.kind.as_str(), p.default.as_deref()), ("number", Some("16")));
        assert_eq!((get("VICTORY_LEVEL").kind.as_str(), get("VICTORY_LEVEL").default.as_deref()), ("number", Some("2")));
        let d = get("VICTORY_DUMP");
        assert!(d.experimental && d.kind == "onoff");
        assert_eq!(get("VICTORY_LOG_FILE").description, "where the log goes");
        assert_eq!((get("VICTORY_ASKED").kind.as_str(), get("VICTORY_ASKED").default.as_deref()), ("onoff", Some("0")));
    }

    #[test]
    fn groups_and_presets() {
        assert_eq!(group_of("crates/victory-hle/src/modules/mod.rs"), "victory-hle / modules");
        assert_eq!(group_of("apps/victory/src/play.rs"), "victory / play");
        let mut o = BTreeMap::new();
        o.insert("VICTORY_A".to_string(), "1".to_string());
        o.insert("VICTORY_B".to_string(), String::new());
        assert_eq!(parse_preset(&preset_text(&o)), o);
        assert!(shorten(&"palavra ".repeat(100), 40).ends_with('…'));
    }

    #[test]
    fn built_in_catalog_reads() {
        let c = catalog();
        let mut names: Vec<&str> = c.iter().map(|s| s.name.as_str()).collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n, "one entry per name");
        assert!(c.iter().all(|s| ["onoff", "number", "text"].contains(&s.kind.as_str())));
    }
}
