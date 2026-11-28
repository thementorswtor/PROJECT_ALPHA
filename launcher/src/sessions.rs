//! Opt-in session reports to the project's server (`POST <server>/v1/sessions`, the same
//! server as the AI page): off by default and never sent unless the player turned them on. After a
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
            let l: String = scrub(l.trim_end(), s).chars().take(MAX_LINE).collect();
            keep.push(l);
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

/// The runtime's version line (`victory ...`), from the start of the log.
pub fn runtime_version(text: &str) -> Option<String> {
    text.lines().take(80).map(crate::exitreason::strip_ansi).find(|l| {
        let low = l.to_ascii_lowercase();
        low.contains("victory") && (low.contains("version") || low.contains("commit") || low.contains(" v0.") || low.contains(" v1."))
    })
}

/// The report of one run (what is sent and what "Ver o que será enviado" shows).
pub fn report(install_id: &str, hw: &Hardware, cfg: &Config, run: &Run, log: &str, s: &Scrub) -> Value {
    let base = crate::ai::request_body(install_id, crate::app::VERSION, crate::ai::lang_code(!crate::i18n::en()), hw, cfg, &[]);
    let (peak, budget) = vram(log);
    let lines = filtered_log(log, s);
    json!({
        "install_id": install_id,
        "launcher_version": crate::app::VERSION,
        "runtime_version": runtime_version(log).map(|v| scrub(&v, s).chars().take(200).collect::<String>()),
        "hardware": base["hardware"],
        "settings": base["current"],
        "controller": controller(log, cfg.mnk),
        "session": {
            "started": run.started,
            "duration_s": run.seconds,
            "exit_reason": run.reason.kind,
            "exit_code": run.reason.exit_code,
            "fps": run.fps.map(|f| json!({ "average": (f.average as f64 * 10.).round() / 10., "min": (f.min as f64 * 10.).round() / 10., "max": (f.max as f64 * 10.).round() / 10., "samples": f.samples })),
            "vram_peak_mb": peak,
            "vram_budget_mb": budget,
            "device_removed": device_removed(log),
            "setup": scrub(&run.setup, s),
        },
        "log": lines,
    })
}

// ---------------------------------------------------------------- sending and the outbox

pub fn gzip(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = e.write_all(data);
    e.finish().unwrap_or_default()
}

/// Sends one gzip-compressed report. Ok on 2xx.
pub fn send(server: &str, body_gz: &[u8]) -> Result<(), String> {
    if body_gz.len() > MAX_BODY {
        return Err("report larger than 1 MiB".into());
    }
    let url = format!("{}/v1/sessions", server.trim_end_matches('/'));
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(60)).build();
    agent
        .post(&url)
        .set("X-Project-Alpha", crate::app::VERSION)
        .set("Content-Type", "application/json")
        .set("Content-Encoding", "gzip")
        .send_bytes(body_gz)
        .map(|_| ())
        .map_err(|e| match e {
            ureq::Error::Status(c, _) => format!("HTTP {c}"),
            ureq::Error::Transport(t) => t.to_string(),
        })
}

/// "Apagar meus dados": DELETE /v1/sessions/mine for this install.
pub fn delete_mine(server: &str, install_id: &str) -> Result<(), String> {
    let url = format!("{}/v1/sessions/mine?install_id={install_id}", server.trim_end_matches('/'));
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(30))
        .build()
        .delete(&url)
        .set("X-Project-Alpha", crate::app::VERSION)
        .set("X-Install-Id", install_id)
        .call()
        .map(|_| ())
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

/// Sends what waits in the outbox (oldest first); stops at the first failure.
pub fn flush(server: &str, dir: &Path) -> usize {
    let mut sent = 0;
    for p in queued(dir) {
        let Ok(body) = std::fs::read(&p) else { continue };
        if send(server, &body).is_err() {
            break;
        }
        let _ = std::fs::remove_file(&p);
        sent += 1;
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
        assert!(runtime_version(log).unwrap().contains("abc1234"));
        let long: String = (0..5000).map(|i| format!(" WARN line {i} {}\n", "x".repeat(600))).collect();
        let kept = filtered_log(&long, &s);
        assert_eq!(kept.len(), MAX_LINES);
        assert!(kept.iter().all(|l| l.chars().count() <= MAX_LINE));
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
