//! Long tasks the launcher runs for the player, one at a time, with their output shown as it
//! comes: preparing shaders and pipelines (victory.exe's own `preload`, `shaders`, `warm`),
//! building victory.exe with cargo, fetching NVIDIA's DLSS files or Microsoft's D3D12 runtime.
use crate::win;
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// victory.exe preload / shaders / warm
    Prep,
    /// cargo build of victory.exe
    Build,
    /// NVIDIA's Streamline / DLSS files
    Dlss,
    /// Microsoft's D3D12 Agility runtime
    D3d12,
    /// AMD's FSR 3 files
    Fsr,
    /// git clone / pull of the source
    Git,
    /// a prerequisite's installer (winget)
    Install,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Prep => t!("Preparação de shaders", "Shader preparation"),
            Kind::Build => t!("Compilação do victory.exe", "victory.exe build"),
            Kind::Dlss => t!("Download do DLSS (NVIDIA)", "DLSS download (NVIDIA)"),
            Kind::D3d12 => t!("Download do D3D12 (Microsoft)", "D3D12 download (Microsoft)"),
            Kind::Fsr => t!("Download do FSR 3 (AMD)", "FSR 3 download (AMD)"),
            Kind::Git => t!("Código-fonte (git)", "Source (git)"),
            Kind::Install => t!("Instalação de pré-requisito", "Prerequisite install"),
        }
    }
}

pub enum Event {
    Line(String),
    Ended(Kind, Result<i32, String>),
}

/// A job being run.
pub struct Job {
    pub kind: Kind,
    pub title: String,
    pub started: std::time::Instant,
    pub stop: Arc<AtomicBool>,
}

/// The subcommands an engine's `--help` lists (the lines under `Commands:`).
pub fn commands(help: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut inside = false;
    for l in help.lines() {
        if l.trim_end() == "Commands:" {
            inside = true;
            continue;
        }
        if inside {
            if l.trim().is_empty() || !l.starts_with(' ') {
                if !out.is_empty() {
                    break;
                }
                continue;
            }
            // a wrapped description goes on deeper indented: not a command
            if l.starts_with("   ") {
                continue;
            }
            if let Some(name) = l.split_whitespace().next() {
                out.push(name.to_string());
            }
        }
    }
    out
}

/// The subcommands of a victory.exe (asked with `--help`; empty when it does not answer).
pub fn victory_commands(exe: &Path) -> Vec<String> {
    crate::hw::capture(exe, &["--help"], std::time::Duration::from_secs(10)).map(|h| commands(&h)).unwrap_or_default()
}

/// `victory.exe --version`'s first line, asked once per file (its size and time).
pub fn victory_version(exe: &Path) -> Option<String> {
    type Seen = Vec<(PathBuf, Option<std::time::SystemTime>, u64, Option<String>)>;
    static SEEN: std::sync::Mutex<Seen> = std::sync::Mutex::new(Vec::new());
    let meta = std::fs::metadata(exe).ok()?;
    let (time, size) = (meta.modified().ok(), meta.len());
    if let Some((_, _, _, v)) = SEEN.lock().ok()?.iter().find(|(p, t, s, _)| p == exe && *t == time && *s == size) {
        return v.clone();
    }
    let v = crate::hw::capture(exe, &["--version"], std::time::Duration::from_secs(10))
        .and_then(|o| o.lines().map(|l| crate::exitreason::strip_ansi(l).trim().to_string()).find(|l| !l.is_empty()))
        .map(|l| l.chars().take(120).collect::<String>());
    if let Ok(mut seen) = SEEN.lock() {
        seen.retain(|(p, _, _, _)| p != exe);
        seen.push((exe.to_path_buf(), time, size, v.clone()));
    }
    v
}

/// Lines of a stream, colour codes removed, without the empty ones.
fn pump(r: impl Read + Send + 'static, tx: Sender<Event>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let reader = std::io::BufReader::new(r);
        for chunk in reader.split(b'\n').map_while(Result::ok) {
            // progress bars redraw with \r: the last state of the line counts
            let text = String::from_utf8_lossy(&chunk).into_owned();
            let last = text.rsplit('\r').find(|s| !s.trim().is_empty()).unwrap_or("");
            let clean = crate::exitreason::strip_ansi(last).trim_end().to_string();
            if !clean.is_empty() && tx.send(Event::Line(clean)).is_err() {
                break;
            }
        }
    })
}

/// Starts `program args` in `cwd` with `env` (set; empty values removed), reporting its output
/// and its end on `tx`. Setting `stop` ends it.
#[allow(clippy::too_many_arguments)]
pub fn spawn(kind: Kind, title: String, program: PathBuf, args: Vec<String>, cwd: PathBuf, env: Vec<(String, String)>, clear_victory: bool, tx: Sender<Event>) -> Job {
    let stop = Arc::new(AtomicBool::new(false));
    let job = Job { kind, title, started: std::time::Instant::now(), stop: stop.clone() };
    std::thread::spawn(move || {
        let mut cmd = Command::new(&program);
        cmd.args(&args).current_dir(&cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if clear_victory {
            for (k, _) in std::env::vars_os() {
                if k.to_string_lossy().to_ascii_uppercase().starts_with("VICTORY_") {
                    cmd.env_remove(&k);
                }
            }
        }
        for (k, v) in &env {
            if v.is_empty() {
                cmd.env_remove(k);
            } else {
                cmd.env(k, v);
            }
        }
        win::quiet(&mut cmd);
        let _ = tx.send(Event::Line(format!("> {} {}", program.display(), args.join(" "))));
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = tx.send(Event::Ended(kind, Err(tf!("não foi possível iniciar {}: {e}", "could not start {}: {e}", program.display()))));
                return;
            }
        };
        let a = child.stdout.take().map(|o| pump(o, tx.clone()));
        let b = child.stderr.take().map(|e| pump(e, tx.clone()));
        let result = loop {
            if stop.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                break Err("parado".to_string());
            }
            match child.try_wait() {
                Ok(Some(s)) => break Ok(s.code().unwrap_or(-1)),
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
                Err(e) => break Err(e.to_string()),
            }
        };
        for h in [a, b].into_iter().flatten() {
            let _ = h.join();
        }
        let _ = tx.send(Event::Ended(kind, result));
    });
    job
}

/// `powershell -NoProfile -ExecutionPolicy Bypass -File <script> <args>`.
pub fn powershell(script: &Path, args: &[String]) -> (PathBuf, Vec<String>) {
    let windir = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    let ps = windir.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    let ps = if ps.is_file() { ps } else { PathBuf::from("powershell.exe") };
    let mut a = vec!["-NoProfile".to_string(), "-ExecutionPolicy".into(), "Bypass".into(), "-File".into(), script.display().to_string()];
    a.extend(args.iter().cloned());
    (ps, a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_commands() {
        let help = "Run an Xbox Series title natively on Windows\n\nUsage: victory.exe <COMMAND>\n\nCommands:\n  inspect         Summarise one PE image\n  shaders         Translate every shader\n  warm            Make the host pipelines of every pipeline the title ever created (runs with\n                  `VICTORY_PIPELINE_BOOK=1` write them down)\n  preload        Preload: `shaders` and then `warm`\n  help            Print this message\n\nOptions:\n  -h, --help     Print help\n";
        assert_eq!(commands(help), ["inspect", "shaders", "warm", "preload", "help"]);
        assert!(commands("no commands here").is_empty());
    }
}
