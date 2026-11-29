//! The launcher without its window, for scripts (the effects A/B bench, scripts/effects-ab.ps1):
//!
//!   ProjectAlpha.exe --play --wait [--report | --no-report] [--experiment <tag>] [--exe <victory.exe>]
//!                    [--game <folder>] [--set VICTORY_X=value]... [--args "<victory args>"]
//!                    [--stay-in-world <s>] [--boot-timeout <s>] [--dry-run] [--lang en|pt-BR]
//!
//! `--wait` starts the game as the window's PLAY does (the saved settings, the F1 menu's file, the
//! switches), waits for it to end, classifies the end (exitreason.rs), reads the frame rate, adds
//! the run to the history and prints a line of JSON (`"event":"started"` when it starts, then
//! `"event":"finished"` with the end, the numbers, the log files and what happened to the session
//! report). The program exits 0 when the game ran (its exit code is a field), 1 when it could not
//! start, 2 for wrong arguments.
//!
//! Session reports: without `--report` a run is reported only when the player turned session
//! reports on (as after a run from the window). `--report` sends this run's report even when they
//! are off: whoever types it consents for that run (the report is the same scrubbed, gzip-compressed
//! one, kept in the outbox when it cannot go); `--no-report` sends none. Nothing is sent with
//! `--dry-run` or from tests.
//!
//! `--experiment <tag>` marks the run as an A/B experiment ([a-z0-9._-]{1,48}): the tag goes to
//! the game as VICTORY_AB_TAG (an override, so every server version stores it in the report's
//! overrides), and as the report's `experiment` field when the server's `GET /v1/health` lists
//! the `experiment` feature. The server keeps those sessions out of its community numbers.
//!
//! `--set` values are this run's only (never saved), applied last like the Avançado page's; the
//! report carries them as overrides except values that look like paths. `--exe` runs another
//! victory.exe (a diagnostics build of another worktree); its version or repository commit is the
//! report's runtime_commit. `--stay-in-world <s>` ends the game that many seconds after its log
//! says the fast boot reached the world (`fast boot: in world after ... (render targets)`), at
//! once when the fast boot gave up (frame or time limit); `--boot-timeout <s>` ends it when the
//! world is not reached in time. A game ended after its stay counts as closed normally.
use crate::config::{self, Config};
use crate::exitreason::{self, ExitReason, FpsStats};
use crate::history::{self, Run};
use crate::{app, hw, jobs, launch, paths, rules, sessions, win};
use serde_json::{json, Value};
use std::io::{BufRead, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The override an experiment tag goes in (the runtime does not read it).
pub const TAG_SWITCH: &str = "VICTORY_AB_TAG";
/// The fast boot's line when the title is in the world (crates/victory-gpu/src/fastboot.rs).
const WORLD: &str = "fast boot: in world after ";

/// `--play`'s options.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayArgs {
    pub wait: bool,
    pub report: bool,
    /// `--no-report`: no report for this run, whatever the saved choice.
    pub no_report: bool,
    pub dry_run: bool,
    pub experiment: Option<String>,
    pub exe: Option<PathBuf>,
    pub game: Option<String>,
    pub sets: Vec<(String, String)>,
    pub extra_args: Vec<String>,
    pub stay_in_world: Option<u64>,
    pub boot_timeout: Option<u64>,
    pub lang: Option<String>,
}

impl PlayArgs {
    /// More than the plain `--play` (the F1 menu's SAVE AND RESTART): the headless run.
    pub fn headless(&self) -> bool {
        self.wait || self.dry_run
    }
}

/// An experiment tag: 1 to 48 of `a-z 0-9 . _ -` (the server's rule).
pub fn valid_tag(t: &str) -> bool {
    (1..=48).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}

/// A switch name the server takes: `VICTORY_` and 1 to 64 of `A-Z 0-9 _`.
pub fn valid_switch(k: &str) -> bool {
    k.strip_prefix("VICTORY_").is_some_and(|r| (1..=64).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'))
}

/// `--args "a b \"c d\""`: words split at spaces, double quotes group.
pub fn split_args(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The arguments after the program's name (`--play` among them).
pub fn parse(args: &[String]) -> Result<PlayArgs, String> {
    let mut o = PlayArgs::default();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
            _ => (a, None),
        };
        let value = |i: &mut usize| -> Result<String, String> {
            if let Some(v) = &inline {
                return Ok(v.clone());
            }
            *i += 1;
            args.get(*i).cloned().ok_or_else(|| tf!("{name} precisa de um valor", "{name} needs a value"))
        };
        let seconds = |v: String| v.trim().parse::<u64>().ok().filter(|s| *s > 0).ok_or_else(|| tf!("{name}: segundos inválidos: {v}", "{name}: invalid seconds: {v}"));
        match name {
            "--play" => {}
            "--wait" => o.wait = true,
            "--report" => o.report = true,
            "--no-report" => o.no_report = true,
            "--dry-run" => o.dry_run = true,
            "--experiment" => {
                let t = value(&mut i)?;
                if !valid_tag(&t) {
                    return Err(tf!("--experiment: tag inválida \"{t}\" (1 a 48 de a-z, 0-9, '.', '_' e '-')", "--experiment: invalid tag \"{t}\" (1 to 48 of a-z, 0-9, '.', '_' and '-')"));
                }
                o.experiment = Some(t);
            }
            "--exe" => o.exe = Some(PathBuf::from(value(&mut i)?)),
            "--game" => o.game = Some(value(&mut i)?),
            "--set" => {
                let kv = value(&mut i)?;
                let Some((k, v)) = kv.split_once('=') else { return Err(tf!("--set espera NOME=valor: {kv}", "--set expects NAME=value: {kv}")) };
                let k = k.trim();
                if !valid_switch(k) {
                    return Err(tf!("--set: nome inválido {k} (VICTORY_ e A-Z, 0-9, _)", "--set: invalid name {k} (VICTORY_ and A-Z, 0-9, _)"));
                }
                if k == TAG_SWITCH {
                    return Err(tf!("--set: use --experiment em vez de {TAG_SWITCH}", "--set: use --experiment instead of {TAG_SWITCH}"));
                }
                if v.chars().any(char::is_control) {
                    return Err(tf!("--set: o valor de {k} tem caracteres de controle", "--set: the value of {k} has control characters"));
                }
                o.sets.retain(|(old, _)| old != k);
                o.sets.push((k.to_string(), v.to_string()));
            }
            "--args" => o.extra_args.extend(split_args(&value(&mut i)?)),
            "--stay-in-world" => o.stay_in_world = Some(seconds(value(&mut i)?)?),
            "--boot-timeout" => o.boot_timeout = Some(seconds(value(&mut i)?)?),
            "--lang" => o.lang = Some(value(&mut i)?),
            _ => return Err(tf!("argumento desconhecido para --play: {a}", "unknown argument for --play: {a}")),
        }
        i += 1;
    }
    if o.report && o.no_report {
        return Err(t!("--report e --no-report juntos", "--report and --no-report together").into());
    }
    if !o.wait && !o.dry_run {
        for (on, flag) in [(o.report, "--report"), (o.experiment.is_some(), "--experiment"), (o.stay_in_world.is_some(), "--stay-in-world"), (o.boot_timeout.is_some(), "--boot-timeout")] {
            if on {
                return Err(tf!("{flag} precisa de --wait", "{flag} needs --wait"));
            }
        }
    }
    Ok(o)
}

/// This run's changes to the settings (never saved): the game folder, the `--set` values and the
/// experiment tag as overrides (the start applies overrides last).
pub fn apply(cfg: &mut Config, o: &PlayArgs) {
    if let Some(g) = &o.game {
        cfg.game_dir = g.clone();
    }
    for (k, v) in &o.sets {
        cfg.overrides.insert(k.clone(), v.clone());
    }
    if let Some(t) = &o.experiment {
        cfg.overrides.insert(TAG_SWITCH.into(), t.clone());
    }
}

/// The settings a start uses: the saved ones, else the recommendation for this PC.
pub fn start_config(install: Option<&paths::Install>) -> (Config, bool) {
    let (mut cfg, fresh) = app::initial_config();
    if fresh {
        let hw = hw::detect(install, &cfg.game_dir, &cfg.streamline_dir);
        let rec = rules::recommend(&hw);
        let game = cfg.game_dir.clone();
        cfg = Config::from_recommendation(&rec, &hw);
        cfg.game_dir = game;
        cfg.saved_at = None;
    }
    (cfg, fresh)
}

/// The repository a victory.exe was built in (`<repo>\target\<profile>\victory.exe`).
pub fn repo_of(exe: &Path) -> Option<PathBuf> {
    exe.ancestors().skip(1).take(6).find(|d| paths::is_repo(d)).map(Path::to_path_buf)
}

/// The runtime's id for the report, as sessions::runtime_commit finds it, except that a bare
/// version number (`victory --version` says `victory 0.1.0`) gives way to the HEAD of the
/// repository the exe was built in: builds of different worktrees are told apart.
pub fn runtime_id(log: &str, exe: &Path, install: &paths::Install) -> String {
    let repo = repo_of(exe).or_else(|| install.repo().map(Path::to_path_buf));
    let head = repo.as_deref().and_then(crate::update::local_head).map(|(_, sha)| sha.chars().take(12).collect::<String>()).filter(|h| h.len() >= 7);
    sessions::runtime_commit(log, repo.as_deref(), with_head(jobs::victory_version(exe), head).as_deref())
}

/// A version line with the commit added when it names none (`victory 0.1.0 (17ae49dbe6ca)`).
pub fn with_head(version: Option<String>, head: Option<String>) -> Option<String> {
    let names_commit = |v: &str| v.split(|c: char| !c.is_ascii_alphanumeric()).any(|t| t.len() >= 7 && t.chars().all(|c| c.is_ascii_hexdigit()));
    match (version, head) {
        (Some(v), Some(h)) if !names_commit(&v) => Some(format!("{v} ({h})")),
        (None, Some(h)) => Some(h),
        (v, _) => v,
    }
}

/// `fast boot: in world after N frames, S s (why)`: N, and whether the world was reached (the
/// render targets) rather than a frame or time limit.
pub fn world_line(l: &str) -> Option<(u64, bool)> {
    let rest = &l[l.find(WORLD)? + WORLD.len()..];
    let frame = rest.split(' ').next()?.parse().ok()?;
    let why = rest.rsplit_once('(')?.1;
    Some((frame, why.starts_with("render targets")))
}

/// The frame rate of a log's `N fps` lines after the world was reached (all of them when the log
/// never says so, or says nothing after): the stats and whether they are the world's.
pub fn fps_after_world(path: &Path) -> (Option<FpsStats>, bool) {
    let Ok(f) = std::fs::File::open(path) else { return (None, false) };
    let mut lines = Vec::new();
    let mut from = None;
    for b in std::io::BufReader::new(f).split(b'\n').map_while(Result::ok) {
        if !b.windows(4).any(|w| w == b" fps" || w == b"in w") {
            continue;
        }
        let l = exitreason::strip_ansi(&String::from_utf8_lossy(&b));
        if world_line(&l).is_some_and(|(_, ok)| ok) {
            from = Some(lines.len());
        } else if l.contains(" fps") {
            lines.push(l);
        }
    }
    if let Some(k) = from {
        if let Some(s) = exitreason::fps_stats_of(lines[k..].iter().map(String::as_str)) {
            return (Some(s), true);
        }
    }
    (exitreason::fps_stats_of(lines.iter().map(String::as_str)), false)
}

/// The 1% low frame rate from a `frames.csv` (VICTORY_CAPTURE_LOG=1): 1000 / the 99th percentile
/// frame time, from the first frame with 1,000+ draws (gameplay; all frames when none has).
pub fn p1_low(csv: &Path) -> Option<f64> {
    let text = std::fs::read_to_string(csv).ok()?;
    let mut lines = text.lines();
    let head: Vec<&str> = lines.next()?.split(',').collect();
    let col = |n: &str| head.iter().position(|h| h.trim() == n);
    let (ms_i, drawn_i) = (col("frame_ms")?, col("drawn"));
    let rows: Vec<(f64, u64)> = lines
        .filter_map(|l| {
            let c: Vec<&str> = l.split(',').collect();
            let ms = c.get(ms_i)?.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.)?;
            Some((ms, drawn_i.and_then(|i| c.get(i)?.trim().parse().ok()).unwrap_or(0)))
        })
        .collect();
    let from = rows.iter().position(|(_, d)| *d >= 1000).unwrap_or(0);
    let mut ms: Vec<f64> = rows[from..].iter().map(|(m, _)| *m).collect();
    if ms.len() < 30 {
        return None;
    }
    ms.sort_by(f64::total_cmp);
    let p99 = ms[((0.99 * ms.len() as f64).ceil() as usize).clamp(1, ms.len()) - 1];
    Some(1000. / p99)
}

/// A session report as sessions::report makes it, with the 1% low and, when the server takes it,
/// the `experiment` field (the tag is in the overrides either way, from `apply`).
#[allow(clippy::too_many_arguments)]
pub fn build_report(install_id: &str, hw: &hw::Hardware, cfg: &Config, run: &Run, log: &str, s: &sessions::Scrub, commit: &str, p1_low: Option<f64>, experiment: Option<&str>, field: bool) -> Value {
    let mut v = sessions::report(install_id, hw, cfg, run, log, s, commit);
    if let Some(p) = p1_low.filter(|p| p.is_finite() && *p >= 0.) {
        v["session"]["p1_low_fps"] = json!(((p * 10.).round() / 10.).min(10_000.));
    }
    if let (Some(t), true) = (experiment, field) {
        v["experiment"] = json!(t);
    }
    v
}

/// New lines of a growing log (read from where the last call stopped).
struct Follow {
    path: PathBuf,
    pos: u64,
    carry: Vec<u8>,
}

impl Follow {
    fn new(path: &Path) -> Follow {
        Follow { path: path.to_path_buf(), pos: 0, carry: Vec::new() }
    }

    fn lines(&mut self) -> Vec<String> {
        let Ok(mut f) = std::fs::File::open(&self.path) else { return Vec::new() };
        let len = f.metadata().map_or(0, |m| m.len());
        if len <= self.pos || f.seek(SeekFrom::Start(self.pos)).is_err() {
            return Vec::new();
        }
        let mut buf = Vec::new();
        let _ = f.take(len - self.pos).read_to_end(&mut buf);
        self.pos += buf.len() as u64;
        self.carry.extend_from_slice(&buf);
        let mut out = Vec::new();
        while let Some(i) = self.carry.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.carry.drain(..=i).collect();
            out.push(exitreason::strip_ansi(String::from_utf8_lossy(&line).trim_end()));
        }
        out
    }
}

fn say(text: &str) {
    win::attach_parent_console();
    let mut e = std::io::stderr();
    let _ = writeln!(e, "{text}");
    let _ = e.flush();
}

fn emit(v: &Value) {
    win::attach_parent_console();
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

/// Ends the game and what it started (as the bench always did: taskkill /T /F).
fn end_tree(pid: u32) {
    let mut c = std::process::Command::new("taskkill");
    c.args(["/PID", &pid.to_string(), "/T", "/F"]);
    let _ = win::quiet(&mut c).output();
}

/// The install id the report goes with: the saved one, else a new one saved with the settings
/// (only the id: this run's changes are never saved), else (no saved settings) one for this run.
fn install_id(cfg: &Config, fresh: bool) -> String {
    if !cfg.install_id.is_empty() {
        return cfg.install_id.clone();
    }
    let id = crate::ai::new_install_id();
    if !fresh {
        if let Some(mut saved) = config::load(&paths::config_path()) {
            saved.install_id = id.clone();
            let _ = config::save(&paths::config_path(), &saved);
        }
    }
    id
}

/// Sends a report now (kept in the outbox when it cannot go; what waits there goes after it).
fn deliver(server: &str, report: &Value) -> Value {
    if cfg!(test) {
        return json!({ "status": "test" });
    }
    let gz = sessions::gzip(report.to_string().as_bytes());
    let dir = sessions::outbox_dir();
    let r = if server.is_empty() { Err(sessions::SendError::Later(t!("sem servidor", "no server").into())) } else { sessions::send(server, &gz) };
    match r {
        Ok(id) => {
            sessions::flush(server, &dir);
            json!({ "status": "sent", "id": id })
        }
        Err(sessions::SendError::Later(e)) => {
            let kept = sessions::keep(&dir, &gz).ok().map(|p| p.display().to_string());
            json!({ "status": "queued", "error": e, "outbox": kept })
        }
        Err(sessions::SendError::Refused(e)) => json!({ "status": "refused", "error": e }),
    }
}

/// The language of what this prints: `--lang`, else the saved one, else Windows'.
pub fn language(given: Option<&str>) {
    let saved = app::initial_config().0.lang;
    let lang = given.and_then(crate::i18n::Lang::from_code).or_else(|| crate::i18n::Lang::from_code(&saved)).unwrap_or_else(crate::i18n::Lang::from_windows);
    crate::i18n::set(lang);
}

fn fps_json(f: Option<FpsStats>, p1: Option<f64>) -> Value {
    let r1 = |v: f64| (v * 10.).round() / 10.;
    json!({
        "avg": f.map(|f| r1(f.average as f64)),
        "min": f.map(|f| r1(f.min as f64)),
        "max": f.map(|f| r1(f.max as f64)),
        "samples": f.map(|f| f.samples),
        "p1_low": p1.map(r1),
    })
}

/// Whether this run's report goes: `--report` (consent for this run), else not with
/// `--no-report`, else the saved choice.
pub fn sends(o: &PlayArgs, cfg: &Config) -> bool {
    !o.no_report && (o.report || cfg.share_sessions)
}

/// `--play --wait` / `--dry-run`: the exit code of this program.
pub fn run(o: &PlayArgs) -> i32 {
    language(o.lang.as_deref());
    let found = paths::find_install(&app::initial_config().0.repo_dir);
    let Some(install) = found else {
        let e = t!(
            "victory.exe não encontrado: nem o repositório (pasta com Cargo.toml e apps\\victory) nem victory.exe ao lado do ProjectAlpha.exe.",
            "victory.exe not found: neither the repository (a folder with Cargo.toml and apps\\victory) nor victory.exe beside ProjectAlpha.exe."
        );
        say(e);
        emit(&json!({ "event": "error", "error": e }));
        return 1;
    };
    let (mut cfg, fresh) = start_config(Some(&install));
    apply(&mut cfg, o);
    if o.dry_run {
        return dry_run(o, &cfg, fresh, &install);
    }
    if !hw::victory_running().is_empty() {
        let e = t!("O jogo já está aberto (victory.exe): feche-o antes.", "The game is already open (victory.exe): close it first.");
        say(e);
        emit(&json!({ "event": "error", "error": e }));
        return 1;
    }
    let opts = launch::StartOpts { exe: o.exe.clone(), extra_args: o.extra_args.clone() };
    let started_unix = config::now_unix();
    let started_display = win::local_display();
    let mut s = match launch::start_with(&cfg, &install, &opts) {
        Ok(s) => s,
        Err(e) => {
            say(&tf!("Falha ao iniciar: {e}", "Could not start: {e}"));
            emit(&json!({ "event": "error", "error": e }));
            return 1;
        }
    };
    let setup = launch::describe(&s.choices, &s.framegen) + &o.experiment.as_ref().map(|t| format!(", A/B {t}")).unwrap_or_default();
    say(&tf!("Jogo iniciado (pid {}): {setup}. Log: {}", "Game started (pid {}): {setup}. Log: {}", s.pid, s.err_log.display()));
    emit(&json!({ "event": "started", "pid": s.pid, "victory_exe": s.exe, "log": s.log, "err_log": s.err_log, "switches": s.switches, "experiment": o.experiment }));

    // ---- waiting: the world line, the stay, the boot timeout
    let began = Instant::now();
    let mut follows = [Follow::new(&s.log), Follow::new(&s.err_log)];
    let (mut world_at, mut world_frame, mut stopped_by, mut stop_at): (Option<Instant>, Option<u64>, Option<&'static str>, Option<Instant>) = (None, None, None, None);
    let code = loop {
        match s.child.try_wait() {
            Ok(Some(st)) => break st.code(),
            Ok(None) => {}
            Err(_) => break None,
        }
        if world_at.is_none() && stopped_by.is_none() {
            for l in follows.iter_mut().flat_map(Follow::lines) {
                if let Some((frame, ok)) = world_line(&l) {
                    world_frame = Some(frame);
                    if ok {
                        world_at = Some(Instant::now());
                        say(&tf!("No mundo depois de {:.0} s (quadro {frame}).", "In the world after {:.0} s (frame {frame}).", began.elapsed().as_secs_f64()));
                    } else if o.stay_in_world.is_some() || o.boot_timeout.is_some() {
                        stopped_by = Some("no_world");
                    }
                    break;
                }
            }
            if stopped_by.is_none() && world_at.is_none() && o.boot_timeout.is_some_and(|t| began.elapsed() > Duration::from_secs(t)) {
                stopped_by = Some("boot_timeout");
            }
        }
        if stopped_by.is_none() {
            if let (Some(at), Some(stay)) = (world_at, o.stay_in_world) {
                if at.elapsed() >= Duration::from_secs(stay) {
                    stopped_by = Some("stay");
                }
            }
        }
        if let Some(why) = stopped_by {
            match stop_at {
                None => {
                    say(&tf!("Encerrando o jogo ({why}).", "Ending the game ({why})."));
                    end_tree(s.pid);
                    stop_at = Some(Instant::now());
                }
                // still there after 30 s: given up on (the run is reported as it is)
                Some(t) if t.elapsed() > Duration::from_secs(30) => break None,
                Some(_) => {}
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    };
    let seconds = began.elapsed().as_secs();

    // ---- the end, the numbers, the history
    let mut reason = exitreason::from_log(&s.err_log, code);
    if stopped_by == Some("stay") && reason.kind == "unknown" {
        // ended on purpose after its time in the world, with nothing wrong in the log
        let detail = tf!("Encerrado pelo launcher depois de {} s no mundo (--stay-in-world).", "Ended by the launcher after {} s in the world (--stay-in-world).", o.stay_in_world.unwrap_or(0));
        reason = ExitReason { kind: "closed".into(), title: String::new(), detail, line: None, exit_code: code };
        reason.title = exitreason::title(&reason);
    }
    let (fps, fps_world) = fps_after_world(&s.err_log);
    let capture = s.vars.get("VICTORY_CAPTURE").filter(|d| !d.is_empty() && s.vars.get("VICTORY_CAPTURE_LOG") == Some("1")).map(PathBuf::from);
    let p1 = capture.as_ref().and_then(|d| p1_low(&d.join("frames.csv")));
    let run = Run { started: started_display, started_unix, seconds, reason: reason.clone(), fps, setup, log: s.base.clone() };
    let mut list = history::load(&paths::history_path());
    history::push(&mut list, run.clone());
    history::save(&paths::history_path(), &list);
    let log = std::fs::read_to_string(&s.err_log).unwrap_or_default();
    let commit = runtime_id(&log, &s.exe, &install);

    // ---- the session report
    let send = sends(o, &cfg);
    let report = if !send {
        json!({ "status": "disabled" })
    } else {
        let hw = hw::detect(Some(&install), &cfg.game_dir, &cfg.streamline_dir);
        let server = app::server_for(&cfg);
        let field = o.experiment.is_some() && sessions::server_features(&server).iter().any(|f| f == "experiment");
        let id = install_id(&cfg, fresh);
        let body = build_report(&id, &hw, &cfg, &run, &log, &sessions::Scrub::from_env(&cfg.game_dir), &commit, p1, o.experiment.as_deref(), field);
        let mut r = deliver(&server, &body);
        r["experiment_field"] = json!(field);
        r["consent"] = json!(if o.report { "--report" } else { "share_sessions" });
        r
    };
    say(&format!("{}: {}", exitreason::title(&reason), reason.detail));
    emit(&json!({
        "event": "finished",
        "exit_reason": reason.kind,
        "exit_title": exitreason::title(&reason),
        "exit_detail": reason.detail,
        "exit_code": code,
        "duration_s": seconds,
        "fps": fps_json(fps, p1),
        "fps_from": if fps_world { "world" } else { "run" },
        "world": world_at.is_some(),
        "world_frame": world_frame,
        "boot_s": world_at.map(|w| w.duration_since(began).as_secs()),
        "stopped_by": stopped_by,
        "experiment": o.experiment,
        "setup": run.setup,
        "report": report,
        "runtime_commit": commit,
        "launcher_version": app::VERSION,
        "victory_exe": s.exe,
        "log": s.log,
        "err_log": s.err_log,
        "switches": s.switches,
        "capture_dir": capture,
    }));
    0
}

/// `--dry-run`: the start's command line and environment, and the report a finished run would
/// send (a made-up run of 200 s at 30 fps); the game is not started and nothing is sent (the
/// server's health is read, to show whether the `experiment` field would go).
fn dry_run(o: &PlayArgs, cfg: &Config, fresh: bool, install: &paths::Install) -> i32 {
    let (choices, from_menu, set, source) = launch::plan(cfg, install);
    let exe = o.exe.clone().unwrap_or_else(|| install.victory_exe(&choices.build));
    let game_exe = Path::new(&choices.game_dir).join(paths::GAME_EXE);
    let mut command = vec![exe.display().to_string()];
    command.extend(launch::run_args(&game_exe, &choices.console, &o.extra_args));
    let hw = hw::detect(Some(install), &cfg.game_dir, &cfg.streamline_dir);
    let log = "INFO victory: dry run, no game started\nINFO victory: window closed\n";
    let setup = launch::describe(&choices, set.get("VICTORY_MENU_FRAMEGEN").unwrap_or("0")) + &o.experiment.as_ref().map(|t| format!(", A/B {t}")).unwrap_or_default();
    let run = Run { started: win::local_display(), started_unix: config::now_unix(), seconds: 200, reason: exitreason::classify(log, Some(0)), fps: Some(FpsStats { average: 30., min: 24., max: 36., samples: 100 }), setup, log: String::new() };
    let commit = runtime_id("", &exe, install);
    let server = app::server_for(cfg);
    let send = sends(o, cfg);
    let features = if send { sessions::server_features(&server) } else { Vec::new() };
    let field = o.experiment.is_some() && features.iter().any(|f| f == "experiment");
    let id = if cfg.install_id.is_empty() { "00000000-0000-4000-8000-000000000000".to_string() } else { cfg.install_id.clone() };
    let report = build_report(&id, &hw, cfg, &run, log, &sessions::Scrub::from_env(&cfg.game_dir), &commit, Some(27.5), o.experiment.as_deref(), field);
    let out = json!({
        "dry_run": true,
        "note": t!("nada foi iniciado nem enviado", "nothing was started or sent"),
        "config_saved": !fresh,
        "install": install.dir(),
        "victory_exe": exe,
        "victory_exe_found": exe.is_file(),
        "command": command,
        "working_dir": exe.parent(),
        "switch_source": source,
        "from_menu": from_menu,
        "environment": set.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>(),
        "wait": { "stay_in_world_s": o.stay_in_world, "boot_timeout_s": o.boot_timeout },
        "experiment": o.experiment,
        "would_send": send,
        "consent": if o.no_report { "--no-report" } else if o.report { "--report" } else if cfg.share_sessions { "share_sessions" } else { "none" },
        "server": server,
        "server_features": features,
        "experiment_field": field,
        "report": report,
    });
    win::attach_parent_console();
    let mut so = std::io::stdout();
    let _ = writeln!(so, "{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    let _ = so.flush();
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &[&str]) -> Vec<String> {
        s.iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn parses_the_bench_command() {
        let o = parse(&args(&[
            "--play", "--wait", "--report", "--experiment", "fx-bloom-off", "--exe", "G:\\VN-ab\\target\\diag\\victory.exe", "--set", "VICTORY_FAST_BOOT=1", "--set=VICTORY_LEAVE_OUT=", "--set", "VICTORY_CAPTURE=C:\\out\\fx base 1",
            "--args", "--frames 10 \"a b\"", "--stay-in-world", "200", "--boot-timeout=900", "--lang", "en",
        ]))
        .unwrap();
        assert!(o.wait && o.report && !o.dry_run && o.headless());
        assert_eq!(o.experiment.as_deref(), Some("fx-bloom-off"));
        assert_eq!(o.exe, Some(PathBuf::from("G:\\VN-ab\\target\\diag\\victory.exe")));
        assert_eq!(o.sets, vec![("VICTORY_FAST_BOOT".into(), "1".into()), ("VICTORY_LEAVE_OUT".into(), String::new()), ("VICTORY_CAPTURE".into(), "C:\\out\\fx base 1".into())]);
        assert_eq!(o.extra_args, args(&["--frames", "10", "a b"]));
        assert_eq!((o.stay_in_world, o.boot_timeout, o.lang.as_deref()), (Some(200), Some(900), Some("en")));
        // the plain start (F1's SAVE AND RESTART) is not headless
        let plain = parse(&args(&["--play"])).unwrap();
        assert!(!plain.headless() && plain == PlayArgs::default());
        // a later --set of the same name wins
        assert_eq!(parse(&args(&["--play", "--set", "VICTORY_A=1", "--set", "VICTORY_A=2"])).unwrap().sets, vec![("VICTORY_A".into(), "2".into())]);
        assert!(parse(&args(&["--play", "--dry-run", "--report", "--experiment", "fx-dry"])).unwrap().headless());
        // who decides about the report
        let on = Config { share_sessions: true, ..Config::default() };
        let off = Config { share_sessions: false, ..Config::default() };
        let p = |a: &[&str]| parse(&args(a)).unwrap();
        assert!(sends(&p(&["--play", "--wait", "--report"]), &off), "--report is consent for this run");
        assert!(!sends(&p(&["--play", "--wait"]), &off) && sends(&p(&["--play", "--wait"]), &on), "else the saved choice");
        assert!(!sends(&p(&["--play", "--wait", "--no-report"]), &on));
    }

    #[test]
    fn refuses_wrong_arguments() {
        crate::i18n::set(crate::i18n::Lang::En);
        for (bad, says) in [
            (vec!["--play", "--wait", "--experiment", "FX-Base"], "invalid tag"),
            (vec!["--play", "--wait", "--experiment", &"x".repeat(49)], "invalid tag"),
            (vec!["--play", "--wait", "--experiment"], "needs a value"),
            (vec!["--play", "--wait", "--set", "THIN=1"], "invalid name"),
            (vec!["--play", "--wait", "--set", "VICTORY_THIN"], "NAME=value"),
            (vec!["--play", "--wait", "--set", "VICTORY_AB_TAG=x"], "--experiment"),
            (vec!["--play", "--wait", "--set", "VICTORY_X=a\u{7}"], "control"),
            (vec!["--play", "--wait", "--stay-in-world", "soon"], "invalid seconds"),
            (vec!["--play", "--report"], "needs --wait"),
            (vec!["--play", "--wait", "--report", "--no-report"], "together"),
            (vec!["--play", "--experiment", "fx-base"], "needs --wait"),
            (vec!["--play", "--wiat"], "unknown argument"),
        ] {
            let e = parse(&args(&bad)).unwrap_err();
            assert!(e.contains(says), "{bad:?}: {e}");
        }
        assert!(valid_tag("fx-base") && valid_tag("a.b_c-1") && !valid_tag("") && !valid_tag("fx base") && !valid_tag("fx/x"));
        assert!(valid_switch("VICTORY_X") && !valid_switch("VICTORY_") && !valid_switch("victory_x") && !valid_switch(&format!("VICTORY_{}", "A".repeat(65))));
        assert_eq!(split_args("  a  \"\" b\"c d\" "), args(&["a", "", "bc d"]));
    }

    #[test]
    fn world_lines_and_numbers() {
        assert_eq!(world_line("INFO victory_gpu::fastboot: fast boot: in world after 1234 frames, 31.5 s (render targets)"), Some((1234, true)));
        assert_eq!(world_line("fast boot: in world after 9000 frames, 600.0 s (time limit)"), Some((9000, false)));
        assert_eq!(world_line("nothing"), None);
        let d = std::env::temp_dir().join(format!("pa-headless-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let log = d.join("play.err.log");
        std::fs::write(&log, "host: 60.0 fps, x\nhost: 50.0 fps, x\n\u{1b}[32mINFO\u{1b}[0m fast boot: in world after 10 frames, 3.0 s (render targets)\nhost: 30.0 fps, x\nhost: 20.0 fps, x\n").unwrap();
        let (s, world) = fps_after_world(&log);
        let s = s.unwrap();
        assert!(world && s.samples == 2 && (s.average - 25.).abs() < 1e-4 && s.max == 30.);
        std::fs::write(&log, "host: 60.0 fps, x\nhost: 50.0 fps, x\n").unwrap();
        let (s, world) = fps_after_world(&log);
        assert!(!world && s.unwrap().samples == 2);
        let csv = d.join("frames.csv");
        let mut text = String::from("frame,after_anchor,wall_ms,anchor_ms,frame_ms,drawn,saved,cut,probe_levels\n");
        for i in 0..10 {
            text += &format!("{i},,{i}.0,,500.0,10,0,,\n"); // boot: slow, few draws, left out
        }
        for i in 10..110 {
            text += &format!("{i},,{i}.0,,{},1500,0,,\n", if i == 50 { 100.0 } else { 33.3 });
        }
        std::fs::write(&csv, text).unwrap();
        let p = p1_low(&csv).unwrap();
        assert!((p - 1000. / 33.3).abs() < 1e-6, "{p}"); // 100 frames: the 99th is the second slowest
        assert_eq!(p1_low(&d.join("none.csv")), None);
        let _ = std::fs::remove_dir_all(d);
        assert_eq!(sessions::features_of(&json!({ "ok": true, "features": ["experiment", 3] })), vec!["experiment".to_string()]);
        assert!(sessions::features_of(&json!({ "ok": true })).is_empty());
        let head = Some("17ae49dbe6ca".to_string());
        assert_eq!(sessions::runtime_commit("", None, with_head(Some("victory 0.1.0".into()), head.clone()).as_deref()), "17ae49dbe6ca");
        assert_eq!(with_head(Some("victory 0.5.7 (ed5fb2d48fde)".into()), head.clone()).as_deref(), Some("victory 0.5.7 (ed5fb2d48fde)"), "a commit the exe names wins");
        assert_eq!(with_head(None, head).as_deref(), Some("17ae49dbe6ca"));
        assert_eq!(with_head(Some("victory 0.1.0".into()), None).as_deref(), Some("victory 0.1.0"));
    }

    /// The tag rides in the overrides always and in the `experiment` field when the server takes
    /// it; `--set` paths stay out; both shapes pass the server's own model (when Python with
    /// pydantic is there).
    #[test]
    fn report_carries_the_experiment() {
        let mut hw = hw::Hardware::default();
        hw.gpu.name = "NVIDIA GeForce RTX 4060".into();
        hw.gpu.vendor = "NVIDIA".into();
        hw.gpu.vram_gb = 8.;
        hw.gpu.rtx_generation = 40;
        hw.gpu.driver = "621.40".into();
        hw.ram.total_gb = 15.8;
        hw.windows.build = "22631.6199".into();
        let mut cfg = Config { install_id: crate::ai::new_install_id(), ..Config::default() };
        let o = parse(&args(&["--play", "--wait", "--report", "--experiment", "fx-bloom-off", "--set", "VICTORY_FAST_BOOT=1", "--set", "VICTORY_CAPTURE=C:\\Users\\lsilva\\out\\fx-1", "--set", "VICTORY_LEAVE_OUT_NAMES=mirror,ptfx_ps"])).unwrap();
        apply(&mut cfg, &o);
        assert_eq!(cfg.overrides.get(TAG_SWITCH).map(String::as_str), Some("fx-bloom-off"));
        let run = Run { started: String::new(), started_unix: 1_795_903_021, seconds: 230, reason: exitreason::classify("window closed", Some(0)), fps: Some(FpsStats { average: 31.24, min: 20., max: 40., samples: 200 }), setup: String::new(), log: String::new() };
        let s = sessions::Scrub::default();
        let old = build_report(&cfg.install_id, &hw, &cfg, &run, "window closed", &s, "abc1234", Some(27.46), Some("fx-bloom-off"), false);
        assert!(old.get("experiment").is_none(), "an older server refuses unknown fields");
        let ov = &old["settings"]["overrides"];
        assert_eq!(ov[TAG_SWITCH], "fx-bloom-off");
        assert_eq!(ov["VICTORY_FAST_BOOT"], "1");
        assert_eq!(ov["VICTORY_LEAVE_OUT_NAMES"], "mirror,ptfx_ps");
        assert!(ov.get("VICTORY_CAPTURE").is_none(), "paths stay out");
        assert_eq!(old["session"]["p1_low_fps"], 27.5);
        assert_eq!(old["session"]["avg_fps"], 31.2);
        let new = build_report(&cfg.install_id, &hw, &cfg, &run, "window closed", &s, "abc1234", None, Some("fx-bloom-off"), true);
        assert_eq!(new["experiment"], "fx-bloom-off");
        assert!(new["session"]["p1_low_fps"].is_null());

        let server = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("server");
        if !server.join("app").join("sessions.py").is_file() {
            return;
        }
        for (name, v) in [("old", &old), ("new", &new)] {
            let p = std::env::temp_dir().join(format!("pa-headless-{name}-{}.json", std::process::id()));
            std::fs::write(&p, v.to_string()).unwrap();
            let code = format!(
                "import sys; sys.path.insert(0, r'{}'); from app.sessions import SessionReport, experiment_of; r = SessionReport.model_validate_json(open(r'{}', encoding='utf-8').read()); assert experiment_of(r.experiment, r.settings.overrides) == 'fx-bloom-off'; print('ok')",
                server.display(),
                p.display()
            );
            let out = std::process::Command::new("python").args(["-I", "-c", &code]).output();
            let _ = std::fs::remove_file(&p);
            let Ok(out) = out else { return };
            let err = String::from_utf8_lossy(&out.stderr);
            if err.contains("No module named") {
                return;
            }
            assert!(out.status.success(), "the server's model refused the {name} report:\n{err}");
        }
    }
}
