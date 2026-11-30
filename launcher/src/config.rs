//! The launcher's saved settings (%LOCALAPPDATA%\victory\project-alpha.json): the choices a start
//! uses (the same fields as the earlier PowerShell launcher's launcher-sp.json, which is imported
//! once when it is there) and the
//! launcher's own options.
use crate::hw::Hardware;
use crate::paths;
use crate::rules::Recommendation;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Labels of the choices, in the order the screens list them.
pub const CONSOLES: [(&str, &str); 2] = [("series-s", "Series S (mais leve)"), ("series-x", "Series X (imagem maior)")];
pub const DLSS: [(&str, &str); 5] = [("off", "Desligado"), ("dlaa", "DLAA"), ("quality", "Qualidade"), ("balanced", "Equilibrado"), ("performance", "Desempenho")];
pub const FRAMEGEN: [(&str, &str); 6] = [("0", "Desligada"), ("2", "2x"), ("3", "3x"), ("4", "4x"), ("5", "5x"), ("6", "6x")];
pub const MIP_DROP: [(&str, &str); 5] = [("auto", "Adaptativo"), ("0", "0 (completas)"), ("1", "1 nível"), ("2", "2 níveis"), ("3", "3 níveis")];
#[allow(dead_code)]
pub const BUILDS: [(&str, &str); 2] = [("release", "release (normal)"), ("diag", "diag (diagnóstico)")];

pub fn label(list: &[(&str, &'static str)], key: &str) -> String {
    list.iter().find(|(k, _)| *k == key).map(|(_, l)| tr_label(l).to_string()).unwrap_or_else(|| key.to_string())
}

/// A choice's label above in the current language.
pub fn tr_label(l: &'static str) -> &'static str {
    match l {
        "Series S (mais leve)" => t!("Series S (mais leve)", "Series S (lighter)"),
        "Series X (imagem maior)" => t!("Series X (imagem maior)", "Series X (bigger picture)"),
        "Desligado" => t!("Desligado", "Off"),
        "Qualidade" => t!("Qualidade", "Quality"),
        "Equilibrado" => t!("Equilibrado", "Balanced"),
        "Desempenho" => t!("Desempenho", "Performance"),
        "Desligada" => t!("Desligada", "Off"),
        "Adaptativo" => t!("Adaptativo", "Adaptive"),
        "0 (completas)" => t!("0 (completas)", "0 (full)"),
        "1 nível" => t!("1 nível", "1 level"),
        "2 níveis" => t!("2 níveis", "2 levels"),
        "3 níveis" => t!("3 níveis", "3 levels"),
        "diag (diagnóstico)" => t!("diag (diagnóstico)", "diag (diagnostics)"),
        other => other,
    }
}

fn yes() -> bool {
    true
}
fn one() -> u32 {
    1
}
fn s_series() -> String {
    "series-s".into()
}
fn s_off() -> String {
    "off".into()
}
fn s_zero() -> String {
    "0".into()
}
fn s_auto() -> String {
    "auto".into()
}
fn s_release() -> String {
    "release".into()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Config {
    #[serde(default = "one")]
    pub version: u32,
    /// When the choices were last saved (unix seconds, UTC): an F1 menu file written after this
    /// stands in for them at the next start.
    #[serde(default)]
    pub saved_at: Option<u64>,
    #[serde(default)]
    pub game_dir: String,
    /// Where the shader cache, the data and saves and the logs were moved to (empty: the
    /// default places under %LOCALAPPDATA%).
    #[serde(default)]
    pub storage_dir: String,
    #[serde(default)]
    pub streamline_dir: String,
    /// The repository (empty: found from this program's place).
    #[serde(default)]
    pub repo_dir: String,
    #[serde(default = "s_release")]
    pub build: String,
    #[serde(default = "s_series")]
    pub console: String,
    #[serde(default = "s_off")]
    pub dlss: String,
    #[serde(default = "s_zero")]
    pub framegen: String,
    #[serde(default)]
    pub ray_tracing: bool,
    #[serde(default = "s_auto")]
    pub mip_drop: String,
    #[serde(default = "yes")]
    pub residency_off: bool,
    /// Gráficos: anisotropic filtering ("" = the game's own, else 2/4/8/16: VICTORY_ANISOTROPY).
    #[serde(default)]
    pub anisotropy: String,
    /// Gráficos: the frame rate cap ("" = the game's 30, "40"/"60"/"120", "none":
    /// VICTORY_FRAME_INTERVAL_US).
    #[serde(default)]
    pub fps_limit: String,
    /// Gráficos: VSync (VICTORY_VSYNC=1).
    #[serde(default)]
    pub vsync: bool,
    /// Gráficos: heat haze and decal defrag run (false: left out with VICTORY_LEAVE_OUT, as the
    /// F1 menu's default).
    #[serde(default)]
    pub heat_decals: bool,
    /// Gráficos: optional effects left out (graphics::EFFECTS keys; VICTORY_LEAVE_OUT_NAMES).
    #[serde(default)]
    pub effects_off: Vec<String>,
    /// Gráficos: the engine's own settings (shadow size, detail distance, small-object cull,
    /// volumetric map; graphics::Engine).
    #[serde(default)]
    pub engine: crate::graphics::Engine,
    /// The card, driver and launcher version the automatic AI recommendation was last asked for
    /// (app.rs ai_auto_maybe): asked again when one of them changes.
    #[serde(default)]
    pub ai_auto_for: String,
    /// The victory.exe (its size and modified time, `app::exe_stamp`) whose shaders were last
    /// prepared: a different one (an update) is offered the quick preparation before Play, since
    /// a new translator finds an empty shader cache and its first session translates while it plays.
    #[serde(default)]
    pub prepared_exe: String,
    /// The first-run wizard was finished or skipped.
    #[serde(default)]
    pub wizard_done: bool,
    /// Look for a newer version on GitHub at start.
    #[serde(default = "yes")]
    pub check_updates: bool,
    /// Minimize the launcher while the game runs.
    #[serde(default = "yes")]
    pub minimize_on_play: bool,
    /// Shader preparation leaves half of the CPU free (`--jobs`).
    #[serde(default)]
    pub prep_light: bool,
    /// Play with mouse and keyboard (VICTORY_MNK=1 and the bindings file).
    #[serde(default)]
    pub mnk: bool,
    /// Avançado: VICTORY_* variables set by hand, applied last ("" = removed).
    #[serde(default)]
    pub overrides: std::collections::BTreeMap<String, String>,
    /// Configurar com IA: a random id made once (the server counts requests by it).
    #[serde(default)]
    pub install_id: String,
    /// The project's server (empty: none; PROJECT_ALPHA_SERVER also names it).
    #[serde(default = "default_server")]
    pub server_url: String,
    /// Ask with the player's own Anthropic key instead of the server.
    #[serde(default)]
    pub ai_byok: bool,
    #[serde(default = "s_opus")]
    pub ai_model: String,
    /// The server-side refusal fallback on BYOK requests.
    #[serde(default = "yes")]
    pub ai_fallbacks: bool,
    /// The player's key, encrypted for this Windows user (DPAPI), base64. Never exported.
    #[serde(default)]
    pub api_key: String,
    /// Controle: generic (DirectInput/HID) pads read at all (VICTORY_PAD_GENERIC).
    #[serde(default = "yes")]
    pub pad_generic: bool,
    /// The built-in layout for pads without a mapping (VICTORY_DINPUT_PAD: "ps" or "xbox").
    #[serde(default = "s_ps")]
    pub pad_layout: String,
    /// The generic pads' stick dead zone (VICTORY_PAD_DEADZONE, 0..0.5).
    #[serde(default = "deadzone")]
    pub pad_deadzone: f32,
    /// When a release folder last asked GitHub for a new version (unix seconds; once an hour).
    #[serde(default)]
    pub update_checked_at: u64,
    /// The newer launcher release that check found (tag, page), so the notice stays on the
    /// starts that do not ask GitHub again.
    #[serde(default)]
    pub update_release: Option<(String, String)>,
    /// Session reports to the project's server: on by default; the player can turn them off.
    #[serde(default = "yes")]
    pub share_sessions: bool,
    /// "pt-BR" or "en" (empty: from Windows' display language at the first start).
    #[serde(default)]
    pub lang: String,
}

fn s_ps() -> String {
    "ps".into()
}

fn deadzone() -> f32 {
    crate::pad::DEFAULT_DEADZONE
}

/// The recommendation server the project runs (server/ in the repository).
pub const DEFAULT_SERVER: &str = "https://applications-project-alpha.mpc8tw.easypanel.host";

fn default_server() -> String {
    DEFAULT_SERVER.into()
}

fn s_opus() -> String {
    "claude-opus-5-5".into()
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: 1,
            saved_at: None,
            game_dir: String::new(),
            storage_dir: String::new(),
            streamline_dir: String::new(),
            repo_dir: String::new(),
            build: s_release(),
            console: s_series(),
            dlss: s_off(),
            framegen: s_zero(),
            ray_tracing: false,
            mip_drop: s_auto(),
            residency_off: true,
            anisotropy: String::new(),
            fps_limit: String::new(),
            vsync: false,
            heat_decals: false,
            effects_off: Vec::new(),
            engine: Default::default(),
            ai_auto_for: String::new(),
            prepared_exe: String::new(),
            wizard_done: false,
            check_updates: true,
            minimize_on_play: true,
            prep_light: false,
            mnk: false,
            overrides: Default::default(),
            install_id: String::new(),
            server_url: default_server(),
            ai_byok: false,
            ai_model: s_opus(),
            ai_fallbacks: true,
            api_key: String::new(),
            pad_generic: true,
            pad_layout: s_ps(),
            pad_deadzone: deadzone(),
            lang: String::new(),
            share_sessions: true,
            update_checked_at: 0,
            update_release: None,
        }
    }
}

impl Config {
    /// A new configuration from the recommendation (New-VnConfigFromRecommendation).
    pub fn from_recommendation(rec: &Recommendation, hw: &Hardware) -> Config {
        let mut c = Config { game_dir: hw.paths.game_dir.clone(), streamline_dir: hw.paths.streamline_found.clone(), ..Config::default() };
        c.apply_recommendation(rec);
        c
    }

    /// "Restaurar recomendado": the choices the rules pick (folders are kept); the Gráficos
    /// page's own items go back to the game's defaults.
    pub fn apply_recommendation(&mut self, rec: &Recommendation) {
        let s = &rec.settings;
        self.build = s.build.clone();
        self.console = s.console.clone();
        self.dlss = s.dlss.clone();
        self.framegen = s.framegen.clone();
        self.ray_tracing = s.ray_tracing;
        self.mip_drop = s.mip_drop.clone();
        self.residency_off = s.residency_off;
        self.anisotropy.clear();
        self.fps_limit.clear();
        self.vsync = false;
        self.heat_decals = false;
        self.effects_off.clear();
        self.engine = Default::default();
    }

    /// True when the choices are the recommended ones.
    pub fn is_recommended(&self, rec: &Recommendation) -> bool {
        let s = &rec.settings;
        self.console == s.console && self.dlss == s.dlss && self.framegen == s.framegen && self.ray_tracing == s.ray_tracing && self.mip_drop == s.mip_drop && self.residency_off == s.residency_off && self.anisotropy.is_empty() && self.fps_limit.is_empty() && !self.vsync && !self.heat_decals && self.effects_off.is_empty() && self.engine == crate::graphics::Engine::default()
    }

    pub fn choices(&self) -> Choices {
        Choices {
            game_dir: self.game_dir.clone(),
            streamline_dir: self.streamline_dir.clone(),
            build: self.build.clone(),
            console: self.console.clone(),
            dlss: self.dlss.clone(),
            framegen: self.framegen.clone(),
            ray_tracing: self.ray_tracing,
            mip_drop: self.mip_drop.clone(),
            residency_off: self.residency_off,
            anisotropy: self.anisotropy.clone(),
            fps_limit: self.fps_limit.clone(),
            vsync: self.vsync,
            heat_decals: self.heat_decals,
            effects_off: crate::graphics::tidy(&self.effects_off),
            engine: self.engine.clone(),
            mnk: self.mnk,
            overrides: self.overrides.clone(),
            pad_generic: self.pad_generic,
            pad_layout: self.pad_layout.clone(),
            pad_deadzone: self.pad_deadzone,
        }
    }
}

/// The choices a start uses.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Choices {
    pub game_dir: String,
    pub streamline_dir: String,
    pub build: String,
    pub console: String,
    pub dlss: String,
    pub framegen: String,
    pub ray_tracing: bool,
    pub mip_drop: String,
    pub residency_off: bool,
    /// Gráficos: "" (the game's) or 2..16.
    pub anisotropy: String,
    /// Gráficos: "" (the game's 30), "40"/"60"/"120" or "none".
    pub fps_limit: String,
    pub vsync: bool,
    /// Gráficos: heat haze and decal defrag run (false: left out).
    pub heat_decals: bool,
    /// Gráficos: optional effects left out (graphics::EFFECTS keys).
    pub effects_off: Vec<String>,
    /// Gráficos: the engine's own settings.
    pub engine: crate::graphics::Engine,
    /// Mouse and keyboard.
    pub mnk: bool,
    /// Variables set by hand (Avançado), applied after everything else.
    pub overrides: std::collections::BTreeMap<String, String>,
    /// Generic pads: on, the built-in layout, the dead zone.
    pub pad_generic: bool,
    pub pad_layout: String,
    pub pad_deadzone: f32,
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Days since 1970-01-01 of a civil date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Unix seconds of an ISO 8601 UTC time as PowerShell's `ToString('o')` writes it
/// (`2026-11-28T20:31:15.1234567Z`); offsets other than Z are applied.
pub fn parse_iso(s: &str) -> Option<u64> {
    let s = s.trim();
    let (date, time) = s.split_once('T')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, mo, da) = (d.next()??, d.next()??, d.next()??);
    let (clock, offset) = match time.find(['Z', '+', '-']) {
        Some(i) => (&time[..i], &time[i..]),
        None => (time, "Z"),
    };
    let mut t = clock.split(':');
    let h: i64 = t.next()?.parse().ok()?;
    let mi: i64 = t.next()?.parse().ok()?;
    let sec: i64 = t.next().map(|x| x.split('.').next().unwrap_or("0").parse().unwrap_or(0)).unwrap_or(0);
    let off = if offset == "Z" || offset.is_empty() {
        0
    } else {
        let sign = if offset.starts_with('-') { -1 } else { 1 };
        let mut o = offset[1..].split(':');
        let oh: i64 = o.next()?.parse().ok()?;
        let om: i64 = o.next().and_then(|x| x.parse().ok()).unwrap_or(0);
        sign * (oh * 3600 + om * 60)
    };
    let secs = days_from_civil(y, mo, da) * 86400 + h * 3600 + mi * 60 + sec - off;
    u64::try_from(secs).ok()
}

/// The settings file; a file that does not parse is kept as `.bad` and the defaults are used.
/// Without one, the earlier PowerShell launcher's settings are imported (same fields).
pub fn load(path: &Path) -> Option<Config> {
    if let Ok(bytes) = std::fs::read(path) {
        let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&bytes);
        return match serde_json::from_slice::<Config>(bytes) {
            Ok(c) => Some(c),
            Err(_) => {
                let _ = std::fs::rename(path, path.with_extension("json.bad"));
                None
            }
        };
    }
    None
}

/// The earlier PowerShell launcher's launcher-sp.json choices (its `saved_at` is an ISO string).
pub fn import_launcher_sp(path: &Path) -> Option<Config> {
    let v = paths::read_json(path)?;
    let s = |k: &str| v[k].as_str().map(str::to_string);
    let mut c = Config::default();
    if let Some(x) = s("game_dir") {
        c.game_dir = x;
    }
    if let Some(x) = s("streamline_dir") {
        c.streamline_dir = x;
    }
    if let Some(x) = s("build") {
        c.build = x;
    }
    if let Some(x) = s("console") {
        c.console = x;
    }
    if let Some(x) = s("dlss") {
        c.dlss = x;
    }
    if let Some(x) = s("framegen") {
        c.framegen = x;
    }
    if let Some(x) = s("mip_drop") {
        c.mip_drop = x;
    }
    if let Some(b) = v["ray_tracing"].as_bool() {
        c.ray_tracing = b;
    }
    if let Some(b) = v["residency_off"].as_bool() {
        c.residency_off = b;
    }
    c.saved_at = s("saved_at").and_then(|t| parse_iso(&t));
    c.wizard_done = true;
    Some(c)
}

pub fn save(path: &Path, c: &Config) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let json = serde_json::to_vec_pretty(c).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_times() {
        assert_eq!(parse_iso("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso("2023-11-14T22:13:20.1234567Z"), Some(1_700_000_000));
        assert_eq!(parse_iso("2023-11-14T19:13:20-03:00"), Some(1_700_000_000));
        assert_eq!(parse_iso("nonsense"), None);
    }

    #[test]
    fn settings_round_trip_and_bad_files_are_kept() {
        let d = std::env::temp_dir().join(format!("pa-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("project-alpha.json");
        assert!(load(&p).is_none());
        let mut c = Config::default();
        c.game_dir = "D:\\Jogos\\Zoë".into();
        c.framegen = "2".into();
        c.mnk = true;
        c.overrides.insert("VICTORY_THIN".into(), "0".into());
        save(&p, &c).unwrap();
        assert_eq!(load(&p).unwrap(), c);
        std::fs::write(&p, b"{}").unwrap();
        let back = load(&p).unwrap();
        assert!(back.check_updates && back.residency_off && back.console == "series-s" && !back.mnk, "missing fields take their defaults");
        std::fs::write(&p, b"{ broken").unwrap();
        assert!(load(&p).is_none());
        assert!(d.join("project-alpha.json.bad").is_file());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn launcher_sp_import() {
        let d = std::env::temp_dir().join(format!("pa-sp-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("launcher-sp.json");
        std::fs::write(&p, "\u{feff}{\"version\":1,\"saved_at\":\"2023-11-14T22:13:20.0000000Z\",\"game_dir\":\"G:\\\\Game\",\"console\":\"series-x\",\"dlss\":\"quality\",\"framegen\":\"2\",\"ray_tracing\":true,\"mip_drop\":\"1\",\"residency_off\":false,\"build\":\"diag\"}").unwrap();
        let c = import_launcher_sp(&p).unwrap();
        assert_eq!((c.game_dir.as_str(), c.console.as_str(), c.dlss.as_str(), c.build.as_str()), ("G:\\Game", "series-x", "quality", "diag"));
        assert!(c.ray_tracing && !c.residency_off && c.wizard_done);
        assert_eq!(c.saved_at, Some(1_700_000_000));
        let _ = std::fs::remove_dir_all(d);
    }
}
