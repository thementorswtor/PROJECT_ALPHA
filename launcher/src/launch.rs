//! Starting the game (Start-VnGame): the choices resolved against the F1 menu's file, the
//! environment built, `victory.exe run "<game>\game_scarlett_master.exe" --execute --console <c>`
//! started detached with its output in %LOCALAPPDATA%\victory\logs\play-<stamp>.{log,err.log} and
//! the switches written beside them.
use crate::config::{Choices, Config};
use crate::env::{self, Places, Vars};
use crate::paths;
use crate::win;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

pub struct Started {
    pub child: Child,
    pub pid: u32,
    pub log: PathBuf,
    pub err_log: PathBuf,
    #[allow(dead_code)]
    pub switches: PathBuf,
    /// The logs' common name (`play-20261128-173055`).
    pub base: String,
    pub choices: Choices,
    pub framegen: String,
    pub from_menu: Vec<&'static str>,
    pub switch_source: &'static str,
}

/// The places a start names, for a repository or a release folder.
pub fn places(install: &paths::Install, choices: &Choices) -> Places {
    let repo = install.repo();
    Places {
        menu_file: install.menu_file(),
        menu_play: paths::self_exe(),
        menu_args: "--play".into(),
        cache_dir: paths::cache_dir(),
        data_dir: paths::data_dir(),
        streamline_found: paths::find_streamline(&choices.streamline_dir, repo),
        mnk_bindings: paths::mnk_bindings_path(),
        pad_mappings: Some(paths::pad_mappings_path()).filter(|p| p.is_file()),
    }
}

/// The choices and environment a start would use now (also shown in the launcher).
pub fn plan(cfg: &Config, install: &paths::Install) -> (Choices, Vec<&'static str>, Vars, &'static str) {
    let (menu, menu_time) = env::read_menu(&install.menu_file());
    let (choices, from) = env::resolve(&cfg.choices(), cfg.saved_at, &menu, menu_time);
    let switches = paths::vilauncher_switches();
    let (set, source) = env::build(&choices, &menu, switches.as_deref(), &places(install, &choices));
    (choices, from, set, source)
}

/// Starts the game detached. `preload`: the F1 menu's PRELOAD SHADERS asked for it
/// (`VICTORY_PRELOAD=1`, for this start alone).
pub fn start(cfg: &Config, install: &paths::Install, preload: bool) -> Result<Started, String> {
    let (choices, from_menu, mut set, switch_source) = plan(cfg, install);
    let exe = install.victory_exe(&choices.build);
    let repo = install.dir();
    if !exe.is_file() {
        return Err(tf!("victory.exe não encontrado: {}", "victory.exe not found: {}", exe.display()));
    }
    let game_exe = Path::new(&choices.game_dir).join(paths::GAME_EXE);
    if !game_exe.is_file() {
        return Err(tf!("Jogo não encontrado: {}", "Game not found: {}", game_exe.display()));
    }
    if choices.dlss != "off" && paths::find_streamline(&choices.streamline_dir, install.repo()).is_none() {
        return Err(tf!("DLSS ligado, mas a pasta do Streamline não tem sl.interposer.dll: {}", "DLSS on, but the Streamline folder has no sl.interposer.dll: {}", choices.streamline_dir));
    }
    if preload {
        set.set("VICTORY_PRELOAD", "1");
    }
    if choices.mnk {
        // the defaults the first time, as victory.exe does
        let file = paths::mnk_bindings_path();
        crate::keys::ensure_file(&file).map_err(|e| tf!("Não foi possível criar {}: {e}", "Could not create {}: {e}", file.display()))?;
    }
    let dir = paths::logs_dir();
    std::fs::create_dir_all(&dir).map_err(|e| tf!("Não foi possível criar {}: {e}", "Could not create {}: {e}", dir.display()))?;
    let base = format!("play-{}", win::local_stamp());
    let log = dir.join(format!("{base}.log"));
    let err_log = dir.join(format!("{base}.err.log"));
    let switches = dir.join(format!("{base}.switches.txt"));
    let text: String = set.iter().map(|(k, v)| format!("{k}={v}\r\n")).collect();
    std::fs::write(&switches, text).map_err(|e| tf!("Não foi possível escrever {}: {e}", "Could not write {}: {e}", switches.display()))?;
    let out = std::fs::File::create(&log).map_err(|e| e.to_string())?;
    let err = std::fs::File::create(&err_log).map_err(|e| e.to_string())?;

    let mut cmd = Command::new(&exe);
    cmd.arg("run").arg(&game_exe).args(["--execute", "--console", &choices.console]).current_dir(exe.parent().unwrap_or(repo));
    // Every VICTORY_* this process has (the F1 menu's restart passes its own) is cleared first.
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().to_ascii_uppercase().starts_with("VICTORY_") {
            cmd.env_remove(&k);
        }
    }
    for (k, v) in set.iter() {
        if v.is_empty() {
            cmd.env_remove(k);
        } else {
            cmd.env(k, v);
        }
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::from(out)).stderr(Stdio::from(err));
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(win::CREATE_NO_WINDOW | win::CREATE_NEW_PROCESS_GROUP);
    }
    let child = cmd.spawn().map_err(|e| tf!("Falha ao iniciar {}: {e}", "Could not start {}: {e}", exe.display()))?;
    let framegen = set.get("VICTORY_MENU_FRAMEGEN").unwrap_or("0").to_string();
    Ok(Started { pid: child.id(), child, log, err_log, switches, base, choices, framegen, from_menu, switch_source })
}

/// `series-s, DLSS performance, FG 2x, release` for the status line and the history.
pub fn describe(c: &Choices, framegen: &str) -> String {
    let fg = if framegen != "0" { tf!("geração de quadros {framegen}x", "frame generation {framegen}x") } else { t!("sem geração de quadros", "no frame generation").into() };
    let mut s = format!("{}, DLSS {}, {fg}", c.console, c.dlss);
    if c.ray_tracing {
        s += ", ray tracing";
    }
    if c.mip_drop != "auto" {
        s += &format!(", mip drop {}", c.mip_drop);
    }
    if c.mnk {
        s += t!(", teclado e mouse", ", keyboard and mouse");
    }
    s + &format!(", build {}", c.build)
}

/// The newest `play-*.err.log` written at or after `since` (a run the F1 menu restarted).
pub fn newest_log_since(since: std::time::SystemTime) -> Option<PathBuf> {
    std::fs::read_dir(paths::logs_dir())
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with("play-") && n.ends_with(".err.log")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .filter(|(t, _)| *t >= since)
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
}

/// The newest `play-*` logs of any run (for the report and the Logs page).
pub fn last_logs() -> Option<(PathBuf, PathBuf, PathBuf)> {
    let err = newest_log_since(std::time::UNIX_EPOCH)?;
    let name = err.file_name()?.to_string_lossy().into_owned();
    let base = name.strip_suffix(".err.log")?;
    let dir = err.parent()?.to_path_buf();
    Some((dir.join(format!("{base}.log")), err.clone(), dir.join(format!("{base}.switches.txt"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions() {
        let c = Choices {
            game_dir: String::new(),
            streamline_dir: String::new(),
            build: "release".into(),
            console: "series-s".into(),
            dlss: "performance".into(),
            framegen: "0".into(),
            ray_tracing: false,
            mip_drop: "1".into(),
            residency_off: true,
            mnk: false,
            overrides: Default::default(),
            pad_generic: true,
            pad_layout: "ps".into(),
            pad_deadzone: 0.04,
        };
        assert_eq!(describe(&c, "0"), "series-s, DLSS performance, sem geração de quadros, mip drop 1, build release");
        assert!(describe(&c, "2").contains("geração de quadros 2x"));
    }
}
