//! After a run: a friendly reason for its end from the err.log tail (Get-VnExitReason) and the
//! frame rate the log's `N fps` lines report.
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ExitReason {
    /// crash, gpu_hung, out_of_ram, gpu_command, menu_restart, closed, suspended, unknown
    pub kind: String,
    pub title: String,
    pub detail: String,
    /// The log line that says so.
    pub line: Option<String>,
    pub exit_code: Option<i32>,
}

impl ExitReason {
    /// Ended the way a player ends it (no problem to show).
    pub fn is_normal(&self) -> bool {
        matches!(self.kind.as_str(), "closed" | "menu_restart")
    }
}

/// Removes ANSI colour sequences (the runtime colours its log).
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for d in it.by_ref() {
                    if d.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// The last `bytes` of a log (shared read: the game may still write it), colour codes removed.
pub fn read_tail(path: &Path, bytes: u64) -> String {
    let Ok(mut f) = std::fs::OpenOptions::new().read(true).open(path) else { return String::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(bytes);
    if f.seek(SeekFrom::Start(start)).is_err() {
        return String::new();
    }
    let mut buf = Vec::new();
    let _ = f.read_to_end(&mut buf);
    strip_ansi(&String::from_utf8_lossy(&buf))
}

fn last_line_with(lines: &[&str], pred: impl Fn(&str) -> bool) -> Option<String> {
    lines.iter().rev().find(|l| pred(l)).map(|l| l.trim().to_string())
}

/// `unhandled exception 0x... at <module>` (the module ends at a space or `+`).
fn unhandled(text: &str) -> Option<(String, String)> {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find("unhandled exception 0x") {
        let at = from + i + "unhandled exception ".len();
        let code: String = text[at..].chars().take_while(|c| c.is_ascii_hexdigit() || *c == 'x' || *c == 'X').collect();
        let rest = &text[at + code.len()..];
        if code.len() > 2 && rest.starts_with(" at ") {
            let module: String = rest[4..].chars().take_while(|c| !c.is_whitespace() && *c != '+').collect();
            if !module.is_empty() {
                return Some((code, module));
            }
        }
        from = at;
    }
    None
}

/// The reason for the end of a run from its err.log text (already without colour codes).
/// A run's title in the current language, from its kind (the history keeps the text of the
/// language it ended in; the title follows the language picked now).
pub fn title(r: &ExitReason) -> String {
    match r.kind.as_str() {
        "crash" => t!("O jogo travou (crash)", "The game crashed").into(),
        "gpu_hung" => t!("A GPU travou (memória de vídeo)", "The GPU hung (video memory)").into(),
        "out_of_ram" => t!("Faltou memória RAM", "Out of RAM").into(),
        "gpu_command" => t!("Erro de comando da GPU", "GPU command error").into(),
        "menu_restart" => t!("Reiniciado pelo menu F1", "Restarted from the F1 menu").into(),
        "closed" => t!("Fechado normalmente", "Closed normally").into(),
        "suspended" => t!("O jogo foi suspenso (perdeu o foco)", "The game was suspended (it lost focus)").into(),
        "unknown" => t!("O jogo saiu", "The game exited").into(),
        _ => r.title.clone(),
    }
}

pub fn classify(text: &str, exit_code: Option<i32>) -> ExitReason {
    let lines: Vec<&str> = text.lines().collect();
    let lower = text.to_ascii_lowercase();
    let has = |n: &str| lower.contains(&n.to_ascii_lowercase());
    let pick = |needles: &[&str]| last_line_with(&lines, |l| needles.iter().any(|n| l.to_ascii_lowercase().contains(&n.to_ascii_lowercase())));
    let r = |kind: &str, title: &str, detail: String, line: Option<String>| ExitReason { kind: kind.into(), title: title.into(), detail, line, exit_code };
    if let Some((code, module)) = unhandled(text) {
        let what = if module.starts_with("victory-image-") {
            t!("código do próprio jogo (imagem do título)", "the game's own code (the title's image)").to_string()
        } else if module.starts_with("victory") {
            t!("o tradutor (victory)", "the translator (victory)").to_string()
        } else {
            module.clone()
        };
        r("crash", t!("O jogo travou (crash)", "The game crashed"), tf!("Exceção {code} no módulo {module} ({what}).", "Exception {code} in module {module} ({what})."), pick(&["unhandled exception"]))
    } else if has("0x887A0006") {
        r(
            "gpu_hung",
            t!("A GPU travou (memória de vídeo)", "The GPU hung (video memory)"),
            t!("DXGI_ERROR_DEVICE_HUNG: normalmente a VRAM estourou para a memória compartilhada. Use Series S, DLSS Desempenho, sem geração de quadros e sem ray tracing.", "DXGI_ERROR_DEVICE_HUNG: usually VRAM spilled into shared memory. Use Series S, DLSS Performance, no frame generation and no ray tracing.").into(),
            pick(&["0x887A0006"]),
        )
    } else if has("0x8007000E") || has("memory.load_percent") {
        r(
            "out_of_ram",
            t!("Faltou memória RAM", "Out of RAM"),
            t!("O Windows ficou sem memória (0x8007000E). Feche Chrome/Discord/etc. e verifique o arquivo de paginação (≥ 16 GB).", "Windows ran out of memory (0x8007000E). Close Chrome/Discord/etc. and check the page file (≥ 16 GB).").into(),
            pick(&["0x8007000E", "memory.load_percent"]),
        )
    } else if has("0x887A0001") || has("0x887A0005") {
        r(
            "gpu_command",
            t!("Erro de comando da GPU", "GPU command error"),
            t!("O dispositivo da GPU foi removido/suspenso (0x887A0005/0x887A0001). Pode ser falta de VRAM ou um comando inválido; tente configurações mais leves.", "The GPU device was removed/suspended (0x887A0005/0x887A0001). It can be a lack of VRAM or an invalid command; try lighter settings.").into(),
            pick(&["0x887A0001", "0x887A0005"]),
        )
    } else if has("settings menu: restarting") {
        r("menu_restart", t!("Reiniciado pelo menu F1", "Restarted from the F1 menu"), t!("SAVE AND RESTART: uma nova sessão foi iniciada pelo launcher (--play).", "SAVE AND RESTART: a new session was started by the launcher (--play).").into(), pick(&["settings menu: restarting"]))
    } else if has("window closed") {
        r("closed", t!("Fechado normalmente", "Closed normally"), t!("A janela do jogo foi fechada.", "The game window was closed.").into(), pick(&["window closed"]))
    } else if has("title suspended") {
        r("suspended", t!("O jogo foi suspenso (perdeu o foco)", "The game was suspended (it lost focus)"), t!("O título foi suspenso e encerrou (janela minimizada ou sem foco).", "The title was suspended and ended (window minimized or out of focus).").into(), pick(&["title suspended"]))
    } else {
        let code = exit_code.map_or("?".to_string(), |c| format!("{c} (0x{:08X})", c as u32));
        r("unknown", t!("O jogo saiu", "The game exited"), tf!("Motivo não identificado no log (código de saída {code}).", "No reason found in the log (exit code {code})."), last_line_with(&lines, |l| !l.trim().is_empty()))
    }
}

/// The reason from an err.log file (its last 512 KB).
pub fn from_log(err_log: &Path, exit_code: Option<i32>) -> ExitReason {
    classify(&read_tail(err_log, 512 * 1024), exit_code)
}

/// The frame rate of a log line: `... host: 25.2 fps, 39.7 ms/frame ...`.
pub fn parse_fps(line: &str) -> Option<f32> {
    let i = line.find(" fps,")?;
    let head = &line[..i];
    let start = head.rfind(|c: char| !(c.is_ascii_digit() || c == '.')).map_or(0, |p| p + 1);
    head[start..].parse().ok().filter(|v: &f32| v.is_finite())
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct FpsStats {
    pub average: f32,
    pub min: f32,
    pub max: f32,
    pub samples: u32,
}

/// Average, lowest and highest of the `N fps` lines (zero readings, before the first frame, are
/// left out).
pub fn fps_stats_of<'a>(lines: impl IntoIterator<Item = &'a str>) -> Option<FpsStats> {
    let (mut sum, mut n, mut lo, mut hi) = (0f64, 0u32, f32::MAX, 0f32);
    for l in lines {
        if let Some(v) = parse_fps(&strip_ansi(l)).filter(|v| *v > 0.) {
            sum += v as f64;
            n += 1;
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    (n > 0).then(|| FpsStats { average: (sum / n as f64) as f32, min: lo, max: hi, samples: n })
}

/// The same over a whole log file, read line by line (logs reach tens of MB).
pub fn fps_stats(path: &Path) -> Option<FpsStats> {
    let f = std::fs::File::open(path).ok()?;
    let reader = std::io::BufReader::new(f);
    let lines: Vec<String> = reader.split(b'\n').map_while(Result::ok).filter(|b| b.windows(4).any(|w| w == b" fps")).map(|b| String::from_utf8_lossy(&b).into_owned()).collect();
    fps_stats_of(lines.iter().map(String::as_str))
}

/// The newest frame rate in a running game's log (its last 64 KB).
pub fn live_fps(path: &Path) -> Option<f32> {
    let t = read_tail(path, 64 * 1024);
    t.lines().rev().find_map(parse_fps)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FPS: &str = "\u{1b}[2m2026-11-28T20:31:15.145970Z\u{1b}[0m \u{1b}[32m INFO\u{1b}[0m \u{1b}[2mvictory_gpu::host\u{1b}[0m\u{1b}[2m:\u{1b}[0m 25.2 fps, 39.7 ms/frame (0.2 preparing)";

    #[test]
    fn crash_names_the_module() {
        let r = classify("x\nVIctory: unhandled exception 0xc0000005 at victory-image-7952987a+0x1234 (read)\nmore", Some(-1073741819));
        assert_eq!(r.kind, "crash");
        assert!(r.detail.contains("0xc0000005") && r.detail.contains("victory-image-7952987a") && r.detail.contains("imagem do título"));
        assert!(r.line.unwrap().contains("unhandled exception"));
        let r = classify("unhandled exception 0xC0000409 at victory.exe+0x99", None);
        assert!(r.detail.contains("o tradutor"));
        let r = classify("unhandled exception 0xC0000005 at nvwgf2umx.dll+0x10", None);
        assert!(r.detail.contains("(nvwgf2umx.dll)"));
    }

    #[test]
    fn gpu_and_memory_codes() {
        assert_eq!(classify("device removed (0x887A0006)\nwindow closed", None).kind, "gpu_hung", "an error wins over the close it caused");
        assert_eq!(classify("allocation failed 0x8007000e", None).kind, "out_of_ram");
        assert_eq!(classify("memory.load_percent=97 trimming", None).kind, "out_of_ram");
        let r = classify("host GPU device removed (0x887A0001); a present was refused code=0x887A0005", None);
        assert_eq!(r.kind, "gpu_command");
        assert!(r.line.unwrap().contains("0x887A0005"), "the last line that says so");
    }

    #[test]
    fn normal_ends() {
        let r = classify("INFO victory: window closed, ending", Some(0));
        assert_eq!((r.kind.as_str(), r.title.as_str()), ("closed", "Fechado normalmente"));
        assert!(r.is_normal());
        let r = classify("INFO title suspended", Some(0));
        assert_eq!(r.kind, "suspended");
        assert!(r.title.contains("perdeu o foco") && !r.is_normal());
        assert_eq!(classify("settings menu: restarting command=...", Some(0)).kind, "menu_restart");
        let r = classify("\nlast words\n\n", Some(3));
        assert_eq!(r.kind, "unknown");
        assert_eq!(r.line.as_deref(), Some("last words"));
        assert!(r.detail.contains("3 (0x00000003)"));
    }

    #[test]
    fn fps_lines() {
        assert_eq!(parse_fps(&strip_ansi(FPS)), Some(25.2));
        assert_eq!(parse_fps("host: 30.0 fps, 33.3 ms/frame"), Some(30.0));
        assert_eq!(parse_fps("no frames here"), None);
        let s = fps_stats_of([FPS, "host: 30.0 fps, x", "host: 0.0 fps, x", "other"]).unwrap();
        assert_eq!(s.samples, 2);
        assert!((s.average - 27.6).abs() < 0.01 && s.min == 25.2 && s.max == 30.0);
        assert!(fps_stats_of(["nothing"]).is_none());
    }

    #[test]
    fn tails_of_files() {
        let d = std::env::temp_dir().join(format!("pa-exit-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("play.err.log");
        std::fs::write(&p, format!("{FPS}\nhost: 30.0 fps, 33 ms\n\u{1b}[31mERROR\u{1b}[0m failed 0x887A0006\n")).unwrap();
        assert_eq!(from_log(&p, Some(1)).kind, "gpu_hung");
        assert_eq!(live_fps(&p), Some(30.0));
        assert_eq!(fps_stats(&p).unwrap().samples, 2);
        assert_eq!(read_tail(&p, 8), "0x887A0006\n".chars().rev().take(8).collect::<String>().chars().rev().collect::<String>());
        assert_eq!(from_log(&d.join("missing"), None).kind, "unknown");
        let _ = std::fs::remove_dir_all(d);
    }
}
