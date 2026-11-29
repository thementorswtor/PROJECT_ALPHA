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
    /// The environment the game got (`""` values were removed).
    pub vars: Vars,
    /// The victory.exe that runs.
    pub exe: PathBuf,
}

/// What a start may change for one run (the launcher's headless `--play`): another victory.exe
/// and arguments after `--console <c>`.
#[derive(Clone, Debug, Default)]
pub struct StartOpts {
    pub exe: Option<PathBuf>,
    pub extra_args: Vec<String>,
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

/// A preparation command of victory.exe (`preload`, `shaders` or `warm`): the program, its
/// arguments, its folder and the start's environment (so the translations match the run).
pub struct Prep {
    pub exe: PathBuf,
    pub args: Vec<String>,
    pub dir: PathBuf,
    pub env: Vec<(String, String)>,
}

pub fn prep(cfg: &Config, install: &paths::Install, cmd: &str) -> Prep {
    let (choices, _, set, _) = plan(cfg, install);
    let exe = install.victory_exe(&choices.build);
    let env: Vec<(String, String)> = set.iter().filter(|(k, _)| !k.starts_with("VICTORY_MENU_")).cloned().collect();
    let mut args = vec![cmd.to_string()];
    if cmd != "warm" && !choices.game_dir.is_empty() {
        args.push(choices.game_dir.clone());
    }
    if cfg.prep_light {
        let jobs = (std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2) / 2).max(1);
        args.extend(["--jobs".into(), jobs.to_string()]);
    }
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_else(|| install.dir().to_path_buf());
    Prep { exe, args, dir, env }
}

/// The F1 menu's PRELOAD SHADERS for a start this launcher makes (`--play`, which SAVE AND
/// RESTART runs with `VICTORY_PRELOAD=1`). `victory run` does not read that variable (only
/// `victory play` does), so the launcher runs `victory.exe preload <game>` itself, before the
/// start: in a console window of its own (the progress shows; closing it stops it, and the next
/// preload goes on from there), waited for. Ok(minutes) when it finished.
pub fn preload(cfg: &Config, install: &paths::Install) -> Result<f64, String> {
    // SAVE AND RESTART: the game that asked may still be closing (both together run out of memory).
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !crate::hw::victory_running().is_empty() {
        if std::time::Instant::now() > until {
            return Err(t!("o jogo anterior ainda está aberto", "the previous game is still open").into());
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let p = prep(cfg, install, "preload");
    if !p.exe.is_file() {
        return Err(tf!("victory.exe não encontrado: {}", "victory.exe not found: {}", p.exe.display()));
    }
    let mut cmd = Command::new(&p.exe);
    cmd.args(&p.args).current_dir(&p.dir);
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().to_ascii_uppercase().starts_with("VICTORY_") {
            cmd.env_remove(&k);
        }
    }
    for (k, v) in &p.env {
        if v.is_empty() {
            cmd.env_remove(k);
        } else {
            cmd.env(k, v);
        }
    }
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(win::CREATE_NEW_CONSOLE);
    }
    let began = std::time::Instant::now();
    let status = cmd.status().map_err(|e| e.to_string())?;
    let minutes = began.elapsed().as_secs_f64() / 60.;
    if status.success() {
        Ok(minutes)
    } else {
        Err(tf!("parou ({status}) depois de {minutes:.1} min; o que já foi feito fica guardado", "stopped ({status}) after {minutes:.1} min; what it did is kept"))
    }
}

/// Starts the game detached.
pub fn start(cfg: &Config, install: &paths::Install) -> Result<Started, String> {
    start_with(cfg, install, &StartOpts::default())
}

/// The command line a start runs (after the program): `run <game> --execute --console <c> ...`.
pub fn run_args(game_exe: &Path, console: &str, extra: &[String]) -> Vec<String> {
    let mut v = vec!["run".to_string(), game_exe.display().to_string(), "--execute".into(), "--console".into(), console.to_string()];
    v.extend(extra.iter().cloned());
    v
}

/// Starts the game detached, with `opts` for this run only.
pub fn start_with(cfg: &Config, install: &paths::Install, opts: &StartOpts) -> Result<Started, String> {
    let (choices, from_menu, set, switch_source) = plan(cfg, install);
    let exe = opts.exe.clone().unwrap_or_else(|| install.victory_exe(&choices.build));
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
    cmd.args(run_args(&game_exe, &choices.console, &opts.extra_args)).current_dir(exe.parent().unwrap_or(repo));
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
    Ok(Started { pid: child.id(), child, log, err_log, switches, base, choices, framegen, from_menu, switch_source, vars: set, exe })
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
    if !c.anisotropy.is_empty() {
        s += &tf!(", anisotrópico {}x", ", anisotropic {}x", c.anisotropy);
    }
    if !c.fps_limit.is_empty() {
        s += &if c.fps_limit == "none" { t!(", sem limite de fps", ", no fps cap").to_string() } else { tf!(", limite {} fps", ", {} fps cap", c.fps_limit) };
    }
    if c.vsync {
        s += ", VSync";
    }
    if c.heat_decals {
        s += t!(", calor e decalques", ", heat haze and decals");
    }
    if !c.effects_off.is_empty() {
        s += &tf!(", efeitos desligados: {}", ", effects off: {}", c.effects_off.join(" "));
    }
    let e = &c.engine;
    if !e.shadows.is_empty() {
        s += &tf!(", sombras {} px", ", shadows {} px", e.shadows);
    }
    if !e.lod.is_empty() {
        s += &tf!(", detalhe {}", ", detail {}", e.lod);
    }
    if !e.small_cull.is_empty() {
        s += &tf!(", objetos pequenos {}", ", small objects {}", e.small_cull);
    }
    if e.volumetric_low {
        s += t!(", volumétrico baixo", ", low volumetric");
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
            anisotropy: String::new(),
            fps_limit: String::new(),
            vsync: false,
            heat_decals: false,
            effects_off: Vec::new(),
            engine: Default::default(),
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
