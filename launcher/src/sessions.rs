//! Session reports to the project's server (`POST <server>/v1/sessions`, the same server as
//! the AI page): on by default, never sent once the player turns them off. After a
//! run this launcher started (or followed) ends, a report is built (hardware, settings, controller
//! type, the run's numbers, a filtered and scrubbed log), gzip-compressed and sent off the UI
//! thread; one that cannot go waits in %LOCALAPPDATA%\victory\outbox\ for the next start. The
//! request mapping is all in this file (the server's exact JSON may still change).
use crate::config::Config;
use crate::history::Run;
use crate::hw::Hardware;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const MAX_LINES: usize = 4000;
pub const MAX_LINE: usize = 500;
pub const MAX_BODY: usize = 1 << 20;
const OUTBOX_FILES: usize = 20;
const OUTBOX_BYTES: u64 = 20 << 20;

// ---------------------------------------------------------------- scrubbing

/// What is replaced before anything is shown or sent.
#[derive(Clone, Debug, Default)]
pub struct Scrub {
    pub game_dir: String,
    /// %USERPROFILE%, %LOCALAPPDATA%, %APPDATA% (become <USER>...).
    pub user_dirs: Vec<String>,
    pub computer: String,
    pub user: String,
}

impl Scrub {
    pub fn from_env(game_dir: &str) -> Scrub {
        let var = |k: &str| std::env::var(k).unwrap_or_default();
        Scrub { game_dir: game_dir.to_string(), user_dirs: vec![var("LOCALAPPDATA"), var("APPDATA"), var("USERPROFILE")], computer: var("COMPUTERNAME"), user: var("USERNAME") }
    }
}

fn replace_ci(text: &str, what: &str, with: &str) -> String {
    if what.len() < 3 {
        return text.to_string();
    }
    let low = text.to_lowercase();
    let w = what.to_lowercase();
    if low.len() != text.len() {
        // non-ASCII case folding changed lengths: fall back to an exact match
        return text.replace(what, with);
    }
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(j) = low[i..].find(&w) {
        out += &text[i..i + j];
        out += with;
        i += j + w.len();
    }
    out + &text[i..]
}

/// A word made only of name characters, matched whole (the user or computer name).
fn replace_word_ci(text: &str, word: &str, with: &str) -> String {
    if word.chars().count() < 3 {
        return text.to_string();
    }
    let lw = word.to_lowercase();
    let mut out = String::new();
    let mut cur = String::new();
    let flush = |cur: &mut String, out: &mut String| {
        if cur.to_lowercase() == lw {
            out.push_str(with);
        } else {
            out.push_str(cur);
        }
        cur.clear();
    };
    for c in text.chars() {
        if c.is_alphanumeric() || c == '_' || c == '-' || c == '.' && false {
            cur.push(c);
        } else {
            flush(&mut cur, &mut out);
            out.push(c);
        }
    }
    flush(&mut cur, &mut out);
    out
}

/// Folders, user and computer names, drive paths and e-mails replaced; backslashes in what is left
/// of a scrubbed path turned into `/` (the server refuses anything that looks like a path).
pub fn scrub(text: &str, s: &Scrub) -> String {
    let mut t = text.replace("file:///", "").replace("file://", "");
    let game = s.game_dir.trim().trim_end_matches(['\\', '/']);
    if game.len() > 3 {
        t = replace_ci(&t, game, "<GAME>");
    }
    for d in &s.user_dirs {
        let d = d.trim().trim_end_matches(['\\', '/']);
        if d.len() > 3 {
            // C:\Users\me\AppData\Local -> <USER>\AppData\Local
            let user_root = d.to_lowercase().find("\\appdata").map_or(d, |i| &d[..i]);
            t = replace_ci(&t, user_root, "<USER>");
        }
    }
    // any X:\Users\<name> (or X:/Users/<name>, or with doubled separators): <USER>; any other
    // drive path or \\server\share path up to a space or quote: <PATH>
    let is_sep = |c: u8| c == b'\\' || c == b'/';
    let stop = [' ', '"', '\'', ';', ')', ']', '\t', ','];
    let mut out = String::with_capacity(t.len());
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let rest = &t[i..];
        let boundary = i == 0 || !b[i - 1].is_ascii_alphanumeric() && b[i - 1] != b'\\' && b[i - 1] != b'/';
        let unc = boundary && rest.starts_with("\\\\") && rest.as_bytes().get(2).is_some_and(|c| c.is_ascii_alphanumeric());
        let drive = boundary && b[i].is_ascii_alphabetic() && b.get(i + 1) == Some(&b':') && b.get(i + 2).is_some_and(|c| is_sep(*c));
        if drive {
            let mut j = i + 2;
            while j < b.len() && is_sep(b[j]) {
                j += 1;
            }
            if t[j..].to_ascii_lowercase().starts_with("users") && b.get(j + 5).is_some_and(|c| is_sep(*c)) {
                let mut k = j + 5;
                while k < b.len() && is_sep(b[k]) {
                    k += 1;
                }
                let name = t[k..].find(|c: char| c == '\\' || c == '/' || stop.contains(&c)).unwrap_or(t.len() - k);
                out += "<USER>";
                i = k + name;
                continue;
            }
        }
        if drive || unc {
            let len = rest.find(stop).unwrap_or(rest.len());
            out += "<PATH>";
            i += len;
            continue;
        }
        let c = rest.chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    t = out;
    if s.user.chars().count() >= 3 {
        t = replace_word_ci(&t, &s.user, "<USER>");
    }
    if s.computer.chars().count() >= 3 {
        t = replace_word_ci(&t, &s.computer, "<PC>");
    }
    // e-mails
    t = t
        .split(' ')
        .map(|w| {
            let core = w.trim_matches(|c: char| !c.is_alphanumeric());
            match core.split_once('@') {
                Some((a, d)) if !a.is_empty() && d.contains('.') && !d.starts_with('.') => w.replace(core, "<EMAIL>"),
                _ => w.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    // what is left of a path after a placeholder: forward slashes (doubled ones made single)
    while t.contains("\\\\") {
        t = t.replace("\\\\", "\\");
    }
    t.replace('\\', "/")
}

// ---------------------------------------------------------------- the report

/// The log kept: WARN/ERROR lines, budget lines, generic pad lines, and the last 300 lines;
/// at most `MAX_LINES` lines of `MAX_LINE` characters, ANSI codes removed, scrubbed.
pub fn filtered_log(text: &str, s: &Scrub) -> Vec<String> {
    let lines: Vec<String> = text.lines().map(crate::exitreason::strip_ansi).collect();
    let tail_from = lines.len().saturating_sub(300);
    let mut keep = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let low = l.to_ascii_lowercase();
        let wanted = i >= tail_from || l.contains(" WARN ") || l.contains(" ERROR ") || low.contains("budget") || low.contains("generic pad");
        if wanted {
            if let Some(l) = clean(l, s, MAX_LINE) {
                keep.push(l);
            }
        }
    }
    if keep.len() > MAX_LINES {
        keep.drain(..keep.len() - MAX_LINES);
    }
    keep
}

/// The controller the run used, from its log: xbox, playstation, generic, keyboard or none.
pub fn controller(text: &str, mnk: bool) -> &'static str {
    let low = text.to_ascii_lowercase();
    if low.contains("generic pad connected") || low.contains("generic pad") && low.contains("slot") {
        "generic"
    } else if low.contains("dualsense") || low.contains("dualshock") || low.contains("playstation pad") {
        "playstation"
    } else if low.contains("xinput") && (low.contains("connected") || low.contains("pad")) {
        "xbox"
    } else if mnk {
        "keyboard"
    } else {
        "none"
    }
}

/// The "1% low" of a run: 1000 / the median of the `p99` of the runtime's `frame times:` lines
/// (one a second; the slowest 1% of frames in each), over the lines of 10 frames or more so the
/// loading screens are left out. None without such lines.
pub fn p1_low_fps(text: &str) -> Option<f64> {
    let mut p99: Vec<f64> = text
        .lines()
        .filter(|l| l.contains("frame times:"))
        .filter_map(|l| {
            let frames: u32 = l.split("frame times:").nth(1)?.split_whitespace().next()?.parse().ok()?;
            let ms: f64 = l.split(" p99 ").nth(1)?.split([',', ' ']).next()?.parse().ok()?;
            (frames >= 10 && ms > 0.).then_some(ms)
        })
        .collect();
    if p99.is_empty() {
        return None;
    }
    p99.sort_by(|a, b| a.total_cmp(b));
    Some((1000. / p99[p99.len() / 2]).clamp(0., 10_000.))
}

/// VRAM numbers from the budget lines: (largest in use, budget) in MB.
pub fn vram(text: &str) -> (Option<u64>, Option<u64>) {
    let mut peak = None;
    let mut budget = None;
    for l in text.lines() {
        let Some(i) = l.find(" MB in use of a budget of ") else { continue };
        let used = l[..i].rsplit(' ').next().and_then(|n| n.parse::<u64>().ok());
        let rest = &l[i + " MB in use of a budget of ".len()..];
        let b = rest.split(' ').next().and_then(|n| n.parse::<u64>().ok());
        peak = peak.max(used);
        budget = b.or(budget);
    }
    (peak, budget)
}

/// The device-removed code the log names, if any.
pub fn device_removed(text: &str) -> Option<&'static str> {
    ["0x887A0006", "0x887A0005", "0x887A0001", "0x887A0007", "0x8007000E"].into_iter().find(|c| text.contains(c))
}

/// What personal data the server would still find in a text (server/app/sessions.py
/// `unscrubbed`): a drive path, `\Users\`, `/Users/`, `/home/<name>`, `\\server\`, an e-mail.
pub fn unscrubbed(t: &str) -> Option<&'static str> {
    let b = t.as_bytes();
    let low = t.to_ascii_lowercase();
    for i in 0..b.len() {
        let word_start = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
        if word_start && b[i].is_ascii_alphabetic() && b.get(i + 1) == Some(&b':') && matches!(b.get(i + 2), Some(b'\\') | Some(b'/')) {
            return Some("drive path");
        }
        if b[i] == b'\\' && b.get(i + 1) == Some(&b'\\') {
            let rest = &t[i + 2..];
            let n = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')).count();
            if n > 0 && rest[n..].starts_with('\\') {
                return Some("network path");
            }
        }
    }
    if low.contains("\\users\\") || low.contains("/users/") {
        return Some("user path");
    }
    if let Some(i) = low.find("/home/") {
        if low[i + 6..].chars().next().is_some_and(|c| c != '/' && !c.is_whitespace()) {
            return Some("user path");
        }
    }
    // name@domain.tld, unless the "tld" is a source file extension (crash lines name files)
    const EXT: [&str; 31] = ["c", "h", "cc", "cpp", "cxx", "hpp", "hh", "rs", "py", "cs", "js", "ts", "hlsl", "hlsli", "glsl", "dll", "exe", "pdb", "sys", "log", "txt", "json", "toml", "ini", "cfg", "xml", "bin", "dat", "pak", "png", "dds"];
    for (i, _) in t.match_indices('@') {
        let local = t[..i].chars().rev().take_while(|c| c.is_ascii_alphanumeric() || "._%+-".contains(*c)).count();
        let dom: String = t[i + 1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '.').collect();
        let dom = dom.trim_end_matches('.');
        if local == 0 {
            continue;
        }
        if let Some((_, tld)) = dom.rsplit_once('.') {
            let tld_ok = (2..=24).contains(&tld.len()) && tld.chars().all(|c| c.is_ascii_alphabetic());
            if tld_ok && !EXT.contains(&tld.to_ascii_lowercase().as_str()) {
                return Some("email");
            }
        }
    }
    None
}

/// A text ready to leave: ANSI codes and control characters (but tabs) removed, scrubbed, cut to
/// `max` characters; None when the server would still find something personal in it.
pub fn clean(text: &str, s: &Scrub, max: usize) -> Option<String> {
    let t: String = crate::exitreason::strip_ansi(text).chars().filter(|c| *c == '\t' || !c.is_control()).collect();
    let t: String = scrub(t.trim_end(), s).chars().take(max).collect();
    if unscrubbed(&t).is_some() {
        None
    } else {
        Some(t)
    }
}

/// victory.exe's commit or version as a short id: `commit <id>` in the log's first lines, else
/// what `victory.exe --version` says (a commit-like token, else the version number), else the
/// repository's HEAD (what the exe is built from), else "unknown".
pub fn runtime_commit(log: &str, repo: Option<&Path>, version: Option<&str>) -> String {
    let ok = |s: &str| !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || ".+_-".contains(c));
    for l in log.lines().take(200) {
        let l = crate::exitreason::strip_ansi(l);
        let low = l.to_ascii_lowercase();
        for key in ["commit ", "commit=", "commit: "] {
            if let Some(i) = low.find(key) {
                let id: String = l[i + key.len()..].chars().take_while(|c| c.is_ascii_alphanumeric() || ".+_-".contains(*c)).collect();
                if ok(&id) && id.len() >= 6 {
                    return id;
                }
            }
        }
    }
    if let Some(v) = version {
        let tokens: Vec<String> = v.split(|c: char| c.is_whitespace() || "()[],;".contains(c)).map(|t| t.trim_start_matches('v').to_string()).filter(|t| ok(t)).collect();
        let hexish = |t: &String| t.len() >= 7 && t.chars().all(|c| c.is_ascii_hexdigit());
        let numeric = |t: &String| t.chars().next().is_some_and(|c| c.is_ascii_digit()) && t.contains('.');
        if let Some(t) = tokens.iter().find(|t| hexish(t)).or_else(|| tokens.iter().find(|t| numeric(t))) {
            return t.clone();
        }
    }
    if let Some((_, sha)) = repo.and_then(crate::update::local_head) {
        let short: String = sha.chars().take(12).collect();
        if ok(&short) {
            return short;
        }
    }
    "unknown".into()
}

/// Unix seconds (UTC) as ISO 8601 with its zone: `2026-11-28T20:30:00Z`.
pub fn iso_utc(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    // civil from days (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// The highest `frame=N` the log names (0 when it names none).
pub fn frames(log: &str) -> u64 {
    let log = &crate::exitreason::strip_ansi(log);
    log.match_indices("frame=").filter_map(|(i, _)| log[i + 6..].split(|c: char| !c.is_ascii_digit()).next()?.parse::<u64>().ok()).max().unwrap_or(0)
}

/// The report of one run (what is sent and what "Ver o que será enviado" shows), in the shape of
/// server/app/sessions.py SessionReport.
pub fn report(install_id: &str, hw: &Hardware, cfg: &Config, run: &Run, log: &str, s: &Scrub, commit: &str) -> Value {
    let lang = crate::ai::lang_code(!crate::i18n::en());
    let base = crate::ai::request_body(install_id, crate::app::VERSION, lang, hw, cfg, &[]);
    let mut settings = base["current"].clone();
    settings["controller"] = json!(controller(log, cfg.mnk));
    // overrides: only values that leave clean
    let overrides: serde_json::Map<String, Value> = cfg
        .overrides
        .iter()
        .filter(|(k, v)| v.len() <= 200 && !crate::ai::looks_like_path(v) && unscrubbed(v).is_none() && !v.chars().any(|c| c.is_control()) && k.starts_with("VICTORY_") && k.len() <= 72)
        .take(200)
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    settings["overrides"] = Value::Object(overrides);
    let (peak, budget) = vram(log);
    let budget_lines: Vec<String> = {
        let all: Vec<&str> = log.lines().filter(|l| l.to_ascii_lowercase().contains("budget")).collect();
        all[all.len().saturating_sub(50)..].iter().filter_map(|l| clean(l, s, 300)).collect()
    };
    let mut lines = filtered_log(log, s);
    let truncated = lines.len() >= MAX_LINES || log.lines().count() > lines.len();
    lines.retain(|l| unscrubbed(l).is_none());
    let r1 = |v: f32| ((v as f64 * 10.).round() / 10.).clamp(0., 10_000.);
    let kinds = ["crash", "gpu_hung", "out_of_ram", "gpu_command", "menu_restart", "closed", "suspended", "unknown"];
    json!({
        "install_id": install_id,
        "launcher_version": crate::app::VERSION,
        "runtime_commit": commit,
        "lang": lang,
        "hardware": base["hardware"],
        "settings": settings,
        "session": {
            "started_at": iso_utc(run.started_unix),
            "duration_s": run.seconds,
            "exit_reason": if kinds.contains(&run.reason.kind.as_str()) { run.reason.kind.as_str() } else { "unknown" },
            "exit_code": run.reason.exit_code,
            "avg_fps": run.fps.map(|f| r1(f.average)),
            "min_fps": run.fps.map(|f| r1(f.min)),
            "max_fps": run.fps.map(|f| r1(f.max)),
            "p1_low_fps": p1_low_fps(log).map(|f| (f * 10.).round() / 10.),
            "frames": frames(log),
            "vram_budget_mb": budget,
            "vram_peak_mb": peak,
            "ram_free_min_mb": Value::Null,
            "budget_lines": budget_lines,
            "device_removed_code": device_removed(log),
        },
        "log": { "lines": lines, "truncated": truncated },
    })
}

// ---------------------------------------------------------------- sending and the outbox

pub fn gzip(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = e.write_all(data);
    e.finish().unwrap_or_default()
}

/// Why a report did not go.
#[derive(Debug, PartialEq)]
pub enum SendError {
    /// Worth another try later (429, 5xx, no connection): it stays in the outbox.
    Later(String),
    /// Refused for good (400/403/413/415/422): retrying will not help, it is dropped.
    Refused(String),
}

/// Sends one gzip-compressed report. Ok on 2xx, with the id the server gave it (201 {id}).
pub fn send(server: &str, body_gz: &[u8]) -> Result<Option<String>, SendError> {
    if body_gz.len() > MAX_BODY {
        return Err(SendError::Refused("report larger than 1 MiB".into()));
    }
    let url = format!("{}/v1/sessions", server.trim_end_matches('/'));
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(60)).build();
    agent
        .post(&url)
        .set("X-Project-Alpha", crate::app::VERSION)
        .set("Content-Type", "application/json")
        .set("Content-Encoding", "gzip")
        .send_bytes(body_gz)
        .map(|r| r.into_json::<Value>().ok().and_then(|v| v["id"].as_str().map(str::to_string)))
        .map_err(|e| match e {
            ureq::Error::Status(c, r) if c == 429 || c >= 500 => SendError::Later(format!("HTTP {c} {}", r.into_string().unwrap_or_default().chars().take(200).collect::<String>())),
            ureq::Error::Status(c, r) => SendError::Refused(format!("HTTP {c} {}", r.into_string().unwrap_or_default().chars().take(300).collect::<String>())),
            ureq::Error::Transport(t) => SendError::Later(t.to_string()),
        })
}

/// What the server's `GET /v1/health` lists as `features` (empty when it lists none, is an older
/// server or cannot be reached): `experiment` = POST /v1/sessions takes the `experiment` field.
pub fn server_features(server: &str) -> Vec<String> {
    let url = format!("{}/v1/health", server.trim_end_matches('/'));
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .build()
        .get(&url)
        .set("X-Project-Alpha", crate::app::VERSION)
        .call()
        .ok()
        .and_then(|r| r.into_json::<Value>().ok())
        .map(|v| features_of(&v))
        .unwrap_or_default()
}

/// The `features` list of a health answer.
pub fn features_of(health: &Value) -> Vec<String> {
    health["features"].as_array().map(|a| a.iter().filter_map(|f| f.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// "Apagar meus dados": DELETE /v1/sessions/mine with {"install_id"}; Ok(how many were deleted).
pub fn delete_mine(server: &str, install_id: &str) -> Result<u64, String> {
    let url = format!("{}/v1/sessions/mine", server.trim_end_matches('/'));
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(30))
        .build()
        .delete(&url)
        .set("X-Project-Alpha", crate::app::VERSION)
        .set("Content-Type", "application/json")
        .send_string(&json!({ "install_id": install_id }).to_string())
        .map(|r| r.into_json::<Value>().ok().and_then(|v| v["deleted"].as_u64()).unwrap_or(0))
        .map_err(|e| match e {
            ureq::Error::Status(c, _) => format!("HTTP {c}"),
            ureq::Error::Transport(t) => t.to_string(),
        })
}

pub fn outbox_dir() -> PathBuf {
    crate::paths::victory_home().join("outbox")
}

/// Keeps a report for later; the oldest go once there are more than 20 files or 20 MB.
pub fn keep(dir: &Path, body_gz: &[u8]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let p = dir.join(format!("session-{}-{}.json.gz", crate::win::local_stamp(), std::process::id()));
    std::fs::write(&p, body_gz)?;
    prune(dir);
    Ok(p)
}

pub fn queued(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".json.gz")).filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect())
        .unwrap_or_default();
    v.sort();
    v.into_iter().map(|(_, p)| p).collect()
}

fn prune(dir: &Path) {
    let mut files = queued(dir);
    let size = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
    while files.len() > OUTBOX_FILES || files.iter().map(|p| size(p)).sum::<u64>() > OUTBOX_BYTES {
        let _ = std::fs::remove_file(files.remove(0));
    }
}

/// Sends what waits in the outbox (oldest first); a report refused for good is dropped (and
/// noted on stderr); stops at the first that should wait.
pub fn flush(server: &str, dir: &Path) -> usize {
    let mut sent = 0;
    for p in queued(dir) {
        let Ok(body) = std::fs::read(&p) else { continue };
        match send(server, &body) {
            Ok(_) => sent += 1,
            Err(SendError::Refused(e)) => eprintln!("session report dropped ({}): {e}", p.display()),
            Err(SendError::Later(_)) => break,
        }
        let _ = std::fs::remove_file(&p);
    }
    sent
}

pub fn clear_outbox(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> Scrub {
        Scrub {
            game_dir: "G:\\MyGame_v1\\PROJECT_ALPHA".into(),
            user_dirs: vec!["C:\\Users\\Leonardo Silva\\AppData\\Local".into(), "C:\\Users\\Leonardo Silva\\AppData\\Roaming".into(), "C:\\Users\\Leonardo Silva".into()],
            computer: "DESKTOP-7QK2LMN".into(),
            user: "lsilva".into(),
        }
    }

    #[test]
    fn the_one_percent_low_comes_from_the_frame_time_lines() {
        let log = "\
2026-11-29T17:26:42Z INFO victory_gpu::frame_times: frame times: 3 frames, median 518.9 ms, p95 538.9, p99 538.9, longest 538.9; 3 over 50 ms
2026-11-29T17:58:44Z INFO victory_gpu::frame_times: frame times: 11 frames, median 71.4 ms, p95 132.9, p99 132.9, longest 132.9; 11 over 50 ms
2026-11-29T17:58:45Z INFO victory_gpu::frame_times: frame times: 25 frames, median 33.0 ms, p95 124.8, p99 128.6, longest 128.6; 5 over 50 ms
2026-11-29T17:58:46Z INFO victory_gpu::frame_times: frame times: 30 frames, median 33.3 ms, p95 40.0, p99 50.0, longest 50.0; 0 over 50 ms
";
        // the 3-frame loading line is left out; the median p99 of the other three is 128.6 ms
        let p1 = p1_low_fps(log).unwrap();
        assert!((p1 - 1000. / 128.6).abs() < 1e-9, "{p1}");
        assert_eq!(p1_low_fps("no such lines"), None);
    }

    #[test]
    fn scrubber_leaves_nothing_personal() {
        let s = ctx();
        let lines = [
            "loading G:\\MyGame_v1\\PROJECT_ALPHA\\game_scarlett_master.exe",
            "cache at C:\\Users\\Leonardo Silva\\AppData\\Local\\victory\\cache\\x.bin",
            "log C:\\Users\\lsilva\\Desktop\\notes.txt and D:\\Other\\Stuff\\file.dat",
            "host DESKTOP-7QK2LMN user lsilva mail someone.name@example.com",
            "file://C:/Users/lsilva/x and \\\\SERVER\\share\\y and C:\\\\Users\\\\lsilva\\\\z",
            "the card has 6833 MB in use of a budget of 6947 MB",
        ];
        let out: Vec<String> = lines.iter().map(|l| scrub(l, &s)).collect();
        assert_eq!(out[0], "loading <GAME>/game_scarlett_master.exe");
        assert_eq!(out[1], "cache at <USER>/AppData/Local/victory/cache/x.bin");
        assert_eq!(out[2], "log <USER>/Desktop/notes.txt and <PATH>");
        assert_eq!(out[3], "host <PC> user <USER> mail <EMAIL>");
        assert_eq!(out[5], lines[5], "plain text is kept");
        for o in &out {
            assert!(!crate::ai::looks_like_path(o), "still path-like: {o}");
            for bad in ["Leonardo", "lsilva", "DESKTOP-7QK2LMN", "example.com", "MyGame", ":\\"] {
                assert!(!o.contains(bad), "{bad} left in {o}");
            }
        }
    }

    #[test]
    fn report_parts() {
        let log = "\u{1b}[2m2026\u{1b}[0m victory 0.5.7 (commit abc1234)\nline\n 2026 WARN x: something at C:\\Users\\lsilva\\y\nthe card has 6833 MB in use of a budget of 6947 MB\nthe card has 7001 MB in use of a budget of 6947 MB\ngeneric pad connected name=pad\nDXGI 0x887A0006";
        let s = ctx();
        let kept = filtered_log(log, &s);
        assert!(kept.iter().all(|l| !l.contains('\u{1b}') && l.chars().count() <= MAX_LINE));
        assert!(kept.iter().any(|l| l.contains("WARN") && l.contains("<USER>")));
        assert_eq!(vram(log), (Some(7001), Some(6947)));
        assert_eq!(device_removed(log), Some("0x887A0006"));
        assert_eq!(controller(log, false), "generic");
        assert_eq!(controller("nothing", true), "keyboard");
        assert_eq!(controller("nothing", false), "none");
        assert_eq!(runtime_commit(log, None, None), "abc1234");
        let long: String = (0..5000).map(|i| format!(" WARN line {i} {}\n", "x".repeat(600))).collect();
        let kept = filtered_log(&long, &s);
        assert_eq!(kept.len(), MAX_LINES);
        assert!(kept.iter().all(|l| l.chars().count() <= MAX_LINE));
    }

    #[test]
    fn server_checks_and_helpers() {
        for bad in ["C:\\x", "D:/y", "a \\Users\\b", "/Users/me", "/home/me/x", "\\\\srv\\share", "mail me@example.com now"] {
            assert!(unscrubbed(bad).is_some(), "{bad}");
        }
        for good in ["<USER>/AppData/Local", "panic at src/draw.rs:12", "texture@frame.dds", "1:2 ratio", "victory_gpu::host"] {
            assert_eq!(unscrubbed(good), None, "{good}");
        }
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc(1_795_903_021), "2026-11-28T21:57:01Z");
        assert_eq!(frames("a frame=12 b frame=5190 c"), 5190);
        assert_eq!(runtime_commit("x\nvictory 0.5.7 commit abc1234def\n", None, None), "abc1234def");
        assert_eq!(runtime_commit("nothing", None, None), "unknown");
        assert_eq!(runtime_commit("nothing", None, Some("victory 0.5.7 (ed5fb2d48fde)")), "ed5fb2d48fde");
        assert_eq!(runtime_commit("nothing", None, Some("victory v0.5.7")), "0.5.7");
        assert_eq!(clean("\u{1b}[32m INFO\u{1b}[0m a\u{7}b\tc", &ctx(), 500).as_deref(), Some(" INFO ab\tc"));
    }

    /// The report validated by the server's own model (server/app/sessions.py SessionReport), when
    /// Python with pydantic is there (skipped otherwise).
    #[test]
    fn report_validates_against_the_server_model() {
        use crate::exitreason::{ExitReason, FpsStats};
        let server = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("server");
        if !server.join("app").join("sessions.py").is_file() {
            return;
        }
        let mut hw = Hardware::default();
        hw.gpu.name = "NVIDIA GeForce RTX 4060".into();
        hw.gpu.vendor = "NVIDIA".into();
        hw.gpu.vram_gb = 8.;
        hw.gpu.rtx_generation = 40;
        hw.gpu.driver = "621.40".into();
        hw.ram.total_gb = 15.8;
        hw.windows.build = "22631.6199".into();
        hw.resizable_bar = "ligado".into();
        let mut cfg = Config { install_id: crate::ai::new_install_id(), ..Config::default() };
        cfg.overrides.insert("VICTORY_THIN".into(), "0".into());
        cfg.overrides.insert("VICTORY_LOG_FILE".into(), "C:\\Users\\lsilva\\x.log".into());
        let reason = ExitReason { kind: "gpu_command".into(), title: "x".into(), detail: String::new(), line: None, exit_code: Some(0) };
        let run = Run { started: "28/11/2026 18:51".into(), started_unix: 1_795_903_021, seconds: 61, reason, fps: Some(FpsStats { average: 28.2, min: 2.6, max: 30.4, samples: 35 }), setup: String::new(), log: String::new() };
        let log = "\u{1b}[2m2026\u{1b}[0m victory starting, commit 0123abcd\n 2026 WARN host: cache at C:\\Users\\lsilva\\AppData\\Local\\victory\\x.bin\nthe card has 6833 MB in use of a budget of 6947 MB\n ERROR present failed code=0x887A0005 frame=5190 mail lsilva@example.com\n";
        let v = report(&cfg.install_id, &hw, &cfg, &run, log, &ctx(), &runtime_commit(log, None, None));
        assert_eq!(v["runtime_commit"], "0123abcd");
        assert_eq!(v["settings"]["overrides"], json!({ "VICTORY_THIN": "0" }));
        assert_eq!(v["session"]["device_removed_code"], "0x887A0005");
        assert_eq!(v["session"]["frames"], 5190);
        let p = std::env::temp_dir().join(format!("pa-session-{}.json", std::process::id()));
        std::fs::write(&p, v.to_string()).unwrap();
        let code = format!(
            "import sys; sys.path.insert(0, r'{}'); from app.sessions import SessionReport; SessionReport.model_validate_json(open(r'{}', encoding='utf-8').read()); print('ok')",
            server.display(),
            p.display()
        );
        let out = std::process::Command::new("python").args(["-I", "-c", &code]).output();
        let _ = std::fs::remove_file(&p);
        let Ok(out) = out else { return };
        let err = String::from_utf8_lossy(&out.stderr);
        if err.contains("No module named") {
            return; // no pydantic (or FastAPI's deps) here
        }
        assert!(out.status.success(), "the server's model refused the report:\n{err}");
    }

    #[test]
    fn gzip_and_outbox() {
        let data = b"{\"a\":1}".repeat(1000);
        let gz = gzip(&data);
        assert!(gz.len() < data.len() && gz.starts_with(&[0x1f, 0x8b]));
        let mut back = Vec::new();
        std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&gz[..]), &mut back).unwrap();
        assert_eq!(back, data);
        let d = std::env::temp_dir().join(format!("pa-outbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for _ in 0..23 {
            keep(&d, &gz).unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
        // file names repeat within a second: what matters is the cap
        assert!(queued(&d).len() <= OUTBOX_FILES);
        clear_outbox(&d);
        assert!(queued(&d).is_empty());
    }
}
