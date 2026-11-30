//! The environment of a start, built in the order ScarlettPort's play-vn.ps1 (and the earlier
//! PowerShell launcher) built it: VILauncher's switches (or the same set embedded), DLSS / frame generation, the F1
//! menu's saved switches, ray tracing / mip drop / residency from the choices, then the
//! VICTORY_MENU_* variables and the game / cache / data folders.
use crate::config::Choices;
use crate::rules::DLSS_MODES;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The VILauncher switches play-vn.ps1 embeds, used when settings.json has none.
pub const FALLBACK_SWITCHES: &str = "VICTORY_ALLOCATOR_TRIM=1\nVICTORY_AMBIENT=0.8\nVICTORY_AMBIENT_AIR=1.5\nVICTORY_AMBIENT_SPECULAR=1\nVICTORY_BUDGET_PACK=1\nVICTORY_CARD_AWAKE=1\nVICTORY_CARD_BUFFERS_MIN_KB=64\nVICTORY_CARD_REHASH_RUNS=1\nVICTORY_CARD_STEPS=2\nVICTORY_EARLY_DEPTH=1\nVICTORY_HEAP_SYNC_AT_SUBMIT=1\nVICTORY_HEAP_SYNC_FIRST=1\nVICTORY_INDIRECT_BATCH=2\nVICTORY_INDIRECT_WINDOW=1\nVICTORY_JOIN_COPIES=1\nVICTORY_JOIN_PARTS=8\nVICTORY_LEAVE_OUT=02384a60fda6f2d0,731a39171b568298\nVICTORY_LEVELS_ON_DEMAND=0\nVICTORY_MAP_THREADS=1\nVICTORY_PIPELINE_BOOK=1\nVICTORY_POOL_SMALL=0\nVICTORY_PRELUDE_UPLOADS=1\nVICTORY_QUEUE_HOST_TEXTURES=0\nVICTORY_RELAY=2\nVICTORY_RELAY_COPY=1\nVICTORY_RIPE_BLOCKS=0\nVICTORY_SHOW_AFTER=1\nVICTORY_SHOW_NEW_LATER=1\nVICTORY_SLOT_EVICT=1\nVICTORY_SOFT_VIEWS=copies\nVICTORY_SPANS_QUICK=1\nVICTORY_SYNC_FINE=1\nVICTORY_SYNC_IN_PLACE=1\nVICTORY_TABLED_REREAD=1\nVICTORY_TEXTURE_CATCHUP=0\nVICTORY_TEXTURE_NO_WAIT=1\nVICTORY_TEXTURE_POOL=1\nVICTORY_TEXTURE_STAGE_MS=16\nVICTORY_THIN=1\nVICTORY_UPLOAD_AHEAD=1\nVICTORY_WC_NO_BACK=1\nVICTORY_WC_NO_BACK_MIN_KB=1024\nVICTORY_WIDE_BACK=1";

/// Project Alpha's values for the texture queue, over the list it inherits (play-vn.ps1's
/// embedded one above, or VILauncher's settings.json). That list has `VICTORY_TEXTURE_STAGE_MS=16`
/// and `VICTORY_TEXTURE_CATCHUP=0`, tuned for frame rate: in the open world they left textures
/// waiting for minutes (roads, faces and vehicles black; one slot 24,654 frames). With 48 ms a pass
/// and the backlog's catch-up on (and the runtime's 7 GB budget on 8 GB cards), far fewer stayed
/// black (RTX 4060 8 GB, 16 GB of RAM, the player's own save, 2026-11-29). The F1 menu's values and
/// the player's own still come after these.
const TEXTURE_DEFAULTS: [(&str, &str); 2] = [("VICTORY_TEXTURE_STAGE_MS", "48"), ("VICTORY_TEXTURE_CATCHUP", "1")];

/// The runtime's loop that keeps the card's clocks up between submissions, off over the inherited
/// `VICTORY_CARD_AWAKE=1`. In the open world the card is already 93-94 % busy, and that loop is
/// more work on it: off, the median rose from 25.3 to 26.7 fps and the slowest tenth from 21.0
/// to 23.5 fps, with a clean picture (RTX 4060 8 GB, 16 GB of RAM, the player's own save,
/// 2026-11-30; upstream's VIctory-Hydra fork reached the same default). The F1 menu's values and
/// the player's own still come after it.
const CARD_DEFAULTS: [(&str, &str); 1] = [("VICTORY_CARD_AWAKE", "0")];

/// The switches the choices decide (the menu's values for them are not passed on as they are).
const CONTROLLED: [&str; 5] = ["VICTORY_BVH_BUILDER", "VICTORY_TEXTURE_MIP_DROP", "VICTORY_RESIDENCY_PRIORITY", "VICTORY_MNK", "VICTORY_MNK_BINDINGS"];

/// An ordered NAME=value list: setting a name that is there replaces its value in place (as a
/// PowerShell [ordered] dictionary does).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Vars(pub Vec<(String, String)>);

impl Vars {
    pub fn set(&mut self, k: &str, v: impl Into<String>) {
        let v = v.into();
        match self.0.iter_mut().find(|(n, _)| n == k) {
            Some(e) => e.1 = v,
            None => self.0.push((k.to_string(), v)),
        }
    }
    pub fn get(&self, k: &str) -> Option<&str> {
        self.0.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
    }
    #[allow(dead_code)]
    pub fn contains(&self, k: &str) -> bool {
        self.get(k).is_some()
    }
    pub fn remove(&mut self, k: &str) {
        self.0.retain(|(n, _)| n != k);
    }
    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn iter(&self) -> impl Iterator<Item = &(String, String)> {
        self.0.iter()
    }
}

/// `VICTORY_NAME=value` lines (`^\s*(VICTORY_[A-Z0-9_]+)\s*=(.*)$`, value trimmed).
pub fn parse_switches(text: &str) -> Vars {
    let mut v = Vars::default();
    for line in text.lines() {
        let l = line.trim_start();
        let Some(eq) = l.find('=') else { continue };
        let name = l[..eq].trim_end();
        let ok = name.starts_with("VICTORY_") && name.len() > 8 && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
        if ok {
            v.set(name, l[eq + 1..].trim());
        }
    }
    v
}

/// The F1 menu's file and when it was written.
pub fn read_menu(path: &Path) -> (Vars, Option<SystemTime>) {
    match std::fs::read(path) {
        Ok(bytes) => {
            let text = String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&bytes)).into_owned();
            (parse_switches(&text), std::fs::metadata(path).and_then(|m| m.modified()).ok())
        }
        Err(_) => (Vars::default(), None),
    }
}

/// The choices a start uses: the launcher's saved ones, unless the F1 menu saved after them (its
/// file is newer), in which case the menu's console / DLSS / frame generation / ray tracing / mip
/// drop / residency stand in. Returns the choices and the names the menu decided.
pub fn resolve(c: &Choices, saved_at: Option<u64>, menu: &Vars, menu_time: Option<SystemTime>) -> (Choices, Vec<&'static str>) {
    let mut c = c.clone();
    let mut from = Vec::new();
    if menu.is_empty() {
        return (c, from);
    }
    let menu_secs = menu_time.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs());
    let newer = match (saved_at, menu_secs) {
        (None, _) => true,
        (Some(s), Some(m)) => m > s,
        (Some(_), None) => false,
    };
    if !newer {
        return (c, from);
    }
    if let Some(v) = menu.get("VICTORY_MENU_CONSOLE").filter(|v| *v == "series-s" || *v == "series-x") {
        c.console = v.to_string();
        from.push("console");
    }
    if let Some(v) = menu.get("VICTORY_MENU_DLSS").filter(|v| DLSS_MODES.contains(v)) {
        c.dlss = v.to_string();
        from.push("dlss");
    }
    if let Some(fg) = menu.get("VICTORY_MENU_FRAMEGEN") {
        c.framegen = if fg.len() == 1 && ("2"..="6").contains(&fg) { fg.to_string() } else if fg == "1" { "2".into() } else { "0".into() };
        from.push("framegen");
    }
    if let Some(v) = menu.get("VICTORY_BVH_BUILDER") {
        c.ray_tracing = v == "1";
        from.push("ray_tracing");
    }
    if let Some(v) = menu.get("VICTORY_TEXTURE_MIP_DROP") {
        c.mip_drop = if v.len() == 1 && ("0"..="3").contains(&v) { v.to_string() } else { "auto".into() };
        from.push("mip_drop");
    }
    if let Some(v) = menu.get("VICTORY_RESIDENCY_PRIORITY") {
        c.residency_off = v == "0";
        from.push("residency_off");
    }
    if let Some(v) = menu.get("VICTORY_MNK") {
        c.mnk = v == "1";
        from.push("mnk");
    }
    // FRAME RATE CAP (NONE is 1000) and HEAT HAZE AND DECAL DEFRAG (empty: they run)
    if let Some(v) = menu.get("VICTORY_MENU_FPS") {
        c.fps_limit = match v {
            "1000" => "none",
            "40" | "60" | "120" => v,
            _ => "",
        }
        .into();
        from.push("fps_limit");
    }
    if let Some(v) = menu.get("VICTORY_LEAVE_OUT") {
        c.heat_decals = v.is_empty();
        from.push("heat_decals");
    }
    (c, from)
}

/// The frame interval of a frame rate cap (`VICTORY_FRAME_INTERVAL_US`, as `victory play` sets
/// it for the F1 menu's FRAME RATE CAP): None for the game's own 30.
pub fn frame_interval_us(fps_limit: &str) -> Option<u32> {
    match fps_limit {
        "none" => Some(1000),
        "40" => Some(25_000),
        "60" => Some(16_667),
        "120" => Some(8_333),
        _ => None,
    }
}

/// The F1 menu's FRAME RATE CAP value of a cap (1000: none).
fn menu_fps(fps_limit: &str) -> &str {
    match fps_limit {
        "none" => "1000",
        "40" | "60" | "120" => fps_limit,
        _ => "30",
    }
}

/// The fixed places a start names.
#[derive(Debug, Clone)]
pub struct Places {
    pub menu_file: PathBuf,
    /// The program the F1 menu's SAVE AND RESTART runs (this launcher, with `--play`).
    pub menu_play: PathBuf,
    pub menu_args: String,
    pub cache_dir: PathBuf,
    pub data_dir: PathBuf,
    /// The Streamline folder found (None: the configured one is passed as it is).
    pub streamline_found: Option<PathBuf>,
    /// The mouse and keyboard bindings file (VICTORY_MNK_BINDINGS).
    pub mnk_bindings: PathBuf,
    /// The generic pads' mapping file, when there is one (VICTORY_PAD_MAPPINGS).
    pub pad_mappings: Option<PathBuf>,
}

/// The environment of a start (Get-VnEnvironment). `switches`: VILauncher's, or None for the
/// embedded list. Returns the variables and where the switches came from.
pub fn build(c: &Choices, menu: &Vars, switches: Option<&str>, places: &Places) -> (Vars, &'static str) {
    let (text, source) = match switches {
        Some(s) => (s, "VILauncher settings.json"),
        None => (FALLBACK_SWITCHES, t!("lista embutida (play-vn.ps1)", "built-in list (play-vn.ps1)")),
    };
    let mut set = parse_switches(text);
    for (k, v) in TEXTURE_DEFAULTS.into_iter().chain(CARD_DEFAULTS) {
        set.set(k, v);
    }
    let dlss = c.dlss.as_str();
    let fg_x = c.framegen.as_str();
    let fg_on = fg_x.len() == 1 && ("2"..="6").contains(&fg_x);
    let sl = places.streamline_found.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| c.streamline_dir.clone());
    if dlss != "off" {
        set.set("VICTORY_DLSS", "1");
        set.set("VICTORY_DLSS_MODE", dlss);
        // Performance with DLSS's model M: a 960x540 scene for 1080p that looks close to the
        // larger modes. On an RTX 4060 8 GB it played 39 % faster than balanced in the heavy scenes
        // of the player's own save (21.9 fps against 15.8; stutters over 100 ms 36 against 119), and
        // the player found the picture acceptable (2026-11-29). The F1 menu's and the player's own
        // value still come after it.
        if dlss == "performance" {
            set.set("VICTORY_DLSS_PRESET", "m");
        }
        set.set("VICTORY_STREAMLINE_DIR", sl);
        if fg_on {
            set.set("VICTORY_FRAMEGEN", "1");
            set.set("VICTORY_FRAMEGEN_X", fg_x);
        }
    }
    for (k, v) in menu.iter() {
        if !k.starts_with("VICTORY_MENU_") && !CONTROLLED.contains(&k.as_str()) {
            set.set(k, v.clone());
        }
    }
    for k in CONTROLLED {
        set.remove(k);
    }
    if c.ray_tracing {
        set.set("VICTORY_BVH_BUILDER", "1");
    }
    if c.mip_drop.len() == 1 && ("0"..="3").contains(&c.mip_drop.as_str()) {
        set.set("VICTORY_TEXTURE_MIP_DROP", c.mip_drop.clone());
    }
    if c.residency_off {
        set.set("VICTORY_RESIDENCY_PRIORITY", "0");
    }
    if c.mnk {
        set.set("VICTORY_MNK", "1");
        set.set("VICTORY_MNK_BINDINGS", places.mnk_bindings.display().to_string());
    }
    // generic pads (WinMM): off, the built-in layout, the dead zone, the wizard's mappings
    if !c.pad_generic {
        set.set("VICTORY_PAD_GENERIC", "0");
    } else {
        if c.pad_layout != "ps" && !c.pad_layout.is_empty() {
            set.set("VICTORY_DINPUT_PAD", c.pad_layout.clone());
        }
        if (c.pad_deadzone - crate::pad::DEFAULT_DEADZONE).abs() > 1e-4 {
            set.set("VICTORY_PAD_DEADZONE", format!("{:.2}", c.pad_deadzone.clamp(0., 0.5)));
        }
        if let Some(p) = &places.pad_mappings {
            set.set("VICTORY_PAD_MAPPINGS", p.display().to_string());
        }
    }
    // Gráficos: anisotropic filtering, the frame rate cap, VSync, heat haze and decal defrag
    if c.anisotropy.parse::<u32>().is_ok_and(|n| (1..=16).contains(&n)) {
        set.set("VICTORY_ANISOTROPY", c.anisotropy.clone());
    }
    if let Some(us) = frame_interval_us(&c.fps_limit) {
        set.set("VICTORY_FRAME_INTERVAL_US", us.to_string());
    }
    if c.vsync {
        set.set("VICTORY_VSYNC", "1");
    }
    set.set("VICTORY_LEAVE_OUT", if c.heat_decals { "" } else { crate::graphics::LEAVE_OUT });
    // Gráficos: the optional effects left out, by their shaders (apart from VICTORY_LEAVE_OUT,
    // which the F1 menu's HEAT HAZE AND DECAL DEFRAG writes)
    let names = crate::graphics::leave_out_names(&c.effects_off);
    if !names.is_empty() {
        set.set("VICTORY_LEAVE_OUT_NAMES", names);
    }
    // Gráficos: the engine's own settings (each only when set)
    for (k, v) in c.engine.switches() {
        set.set(k, v);
    }
    set.set("VICTORY_MENU_FPS", menu_fps(&c.fps_limit));
    set.set("VICTORY_MENU_CONSOLE", c.console.clone());
    set.set("VICTORY_MENU_DLSS", dlss);
    let fg_menu = if set.get("VICTORY_FRAMEGEN") == Some("1") { fg_x.to_string() } else { "0".into() };
    set.set("VICTORY_MENU_FRAMEGEN", fg_menu);
    set.set("VICTORY_MENU_FILE", places.menu_file.display().to_string());
    set.set("VICTORY_MENU_PLAY", places.menu_play.display().to_string());
    set.set("VICTORY_MENU_ARGS", places.menu_args.clone());
    set.set("VICTORY_GAME_DIR", c.game_dir.clone());
    set.set("VICTORY_CACHE_DIR", places.cache_dir.display().to_string());
    set.set("VICTORY_DATA_DIR", places.data_dir.display().to_string());
    // Avançado: the player's own values, last of all ("" removes the variable at the start).
    for (k, v) in &c.overrides {
        set.set(k, v.clone());
    }
    (set, source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    fn choices() -> Choices {
        Choices {
            game_dir: "G:\\Game".into(),
            streamline_dir: "G:\\sl".into(),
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
            pad_deadzone: crate::pad::DEFAULT_DEADZONE,
        }
    }

    fn places() -> Places {
        Places {
            menu_file: "G:\\repo\\victory-settings.txt".into(),
            menu_play: "G:\\repo\\launcher\\ProjectAlpha.exe".into(),
            menu_args: "--play".into(),
            cache_dir: "C:\\cache".into(),
            data_dir: "C:\\data".into(),
            streamline_found: Some("G:\\repo\\nvidia-sdk\\Streamline\\bin\\x64".into()),
            mnk_bindings: "C:\\victory\\bindings.ini".into(),
            pad_mappings: None,
        }
    }

    #[test]
    fn switch_lines() {
        let v = parse_switches("  VICTORY_A = 1 \nnot this\nVICTORY_lower=1\nVICTORY_B=x=y\r\n# VICTORY_C=1\nVICTORY_A=2\nVICTORY_=3");
        assert_eq!(v.0, vec![("VICTORY_A".to_string(), "2".to_string()), ("VICTORY_B".to_string(), "x=y".to_string())]);
        assert_eq!(parse_switches(FALLBACK_SWITCHES).len(), 43);
    }

    #[test]
    fn menu_stands_in_only_when_newer() {
        let menu = parse_switches("VICTORY_MENU_CONSOLE=series-x\nVICTORY_MENU_DLSS=quality\nVICTORY_MENU_FRAMEGEN=1\nVICTORY_BVH_BUILDER=1\nVICTORY_TEXTURE_MIP_DROP=auto\nVICTORY_RESIDENCY_PRIORITY=1\nVICTORY_MNK=1");
        let at = |s| Some(UNIX_EPOCH + Duration::from_secs(s));
        let (c, from) = resolve(&choices(), Some(1000), &menu, at(2000));
        assert_eq!((c.console.as_str(), c.dlss.as_str(), c.framegen.as_str(), c.mip_drop.as_str()), ("series-x", "quality", "2", "auto"));
        assert!(c.ray_tracing && !c.residency_off && c.mnk);
        assert_eq!(from, ["console", "dlss", "framegen", "ray_tracing", "mip_drop", "residency_off", "mnk"]);
        let (c, from) = resolve(&choices(), Some(3000), &menu, at(2000));
        assert_eq!(c, choices(), "the launcher saved after the menu");
        assert!(from.is_empty());
        let (c, _) = resolve(&choices(), None, &menu, at(2000));
        assert_eq!(c.console, "series-x", "never saved: the menu wins");
        let bad = parse_switches("VICTORY_MENU_CONSOLE=ps5\nVICTORY_MENU_DLSS=ultra\nVICTORY_MENU_FRAMEGEN=9");
        let (c, from) = resolve(&choices(), None, &bad, at(1));
        assert_eq!((c.console.as_str(), c.dlss.as_str(), c.framegen.as_str()), ("series-s", "performance", "0"));
        assert_eq!(from, ["framegen"]);
    }

    #[test]
    fn environment_in_play_vn_order() {
        let menu = parse_switches("VICTORY_MENU_CONSOLE=series-x\nVICTORY_HDR=1\nVICTORY_BVH_BUILDER=1\nVICTORY_THIN=0");
        let (set, source) = build(&choices(), &menu, Some("VICTORY_THIN=1\nVICTORY_TEXTURE_MIP_DROP=3\nVICTORY_RELAY=2"), &places());
        assert_eq!(source, "VILauncher settings.json");
        assert_eq!(set.get("VICTORY_THIN"), Some("0"), "the menu's switches win over VILauncher's, in place");
        assert_eq!(set.0[0].0, "VICTORY_THIN");
        assert_eq!(set.get("VICTORY_HDR"), Some("1"));
        assert_eq!(set.get("VICTORY_BVH_BUILDER"), None, "ray tracing comes from the choices");
        assert_eq!(set.get("VICTORY_TEXTURE_MIP_DROP"), Some("1"));
        assert_eq!(set.get("VICTORY_RESIDENCY_PRIORITY"), Some("0"));
        assert_eq!(set.get("VICTORY_DLSS"), Some("1"));
        assert_eq!(set.get("VICTORY_DLSS_MODE"), Some("performance"));
        assert_eq!(set.get("VICTORY_STREAMLINE_DIR"), Some("G:\\repo\\nvidia-sdk\\Streamline\\bin\\x64"));
        assert_eq!(set.get("VICTORY_FRAMEGEN"), None);
        assert_eq!(set.get("VICTORY_MENU_CONSOLE"), Some("series-s"), "the resolved choice, not the menu line");
        assert_eq!(set.get("VICTORY_MENU_FRAMEGEN"), Some("0"));
        assert_eq!(set.get("VICTORY_MENU_FILE"), Some("G:\\repo\\victory-settings.txt"));
        assert_eq!(set.get("VICTORY_MENU_PLAY"), Some("G:\\repo\\launcher\\ProjectAlpha.exe"));
        assert_eq!(set.get("VICTORY_MENU_ARGS"), Some("--play"));
        assert_eq!(set.get("VICTORY_GAME_DIR"), Some("G:\\Game"));
        assert_eq!(set.get("VICTORY_CACHE_DIR"), Some("C:\\cache"));
        assert_eq!(set.get("VICTORY_DATA_DIR"), Some("C:\\data"));
        let tail: Vec<&str> = set.0.iter().rev().take(9).map(|(k, _)| k.as_str()).collect();
        assert_eq!(tail[0], "VICTORY_DATA_DIR");
        assert_eq!(tail[8], "VICTORY_MENU_CONSOLE");
    }

    #[test]
    fn frame_generation_and_dlss_off() {
        let mut c = choices();
        c.framegen = "3".into();
        c.mip_drop = "auto".into();
        c.ray_tracing = true;
        c.residency_off = false;
        let (set, source) = build(&c, &Vars::default(), None, &places());
        assert_eq!(source, "lista embutida (play-vn.ps1)");
        assert_eq!((set.get("VICTORY_FRAMEGEN"), set.get("VICTORY_FRAMEGEN_X"), set.get("VICTORY_MENU_FRAMEGEN")), (Some("1"), Some("3"), Some("3")));
        assert_eq!(set.get("VICTORY_BVH_BUILDER"), Some("1"));
        assert_eq!(set.get("VICTORY_TEXTURE_MIP_DROP"), None, "adaptive: the build decides");
        assert_eq!(set.get("VICTORY_RESIDENCY_PRIORITY"), None);
        c.dlss = "off".into();
        let mut p = places();
        p.streamline_found = None;
        let (set, _) = build(&c, &Vars::default(), None, &p);
        assert_eq!((set.get("VICTORY_DLSS"), set.get("VICTORY_FRAMEGEN"), set.get("VICTORY_STREAMLINE_DIR")), (None, None, None), "frame generation needs DLSS");
        assert_eq!(set.get("VICTORY_MENU_DLSS"), Some("off"));
        assert_eq!(set.get("VICTORY_MENU_FRAMEGEN"), Some("0"));
    }

    #[test]
    fn overrides_come_last() {
        let menu = parse_switches("VICTORY_HDR=1\nVICTORY_THIN=0");
        let mut c = choices();
        c.overrides.insert("VICTORY_THIN".into(), "2".into());
        c.overrides.insert("VICTORY_HDR".into(), String::new());
        c.overrides.insert("VICTORY_TEXTURE_MIP_DROP".into(), "3".into());
        c.overrides.insert("VICTORY_NEW_ONE".into(), "7".into());
        let (set, _) = build(&c, &menu, Some("VICTORY_THIN=1"), &places());
        assert_eq!(set.get("VICTORY_THIN"), Some("2"), "over VILauncher's and the F1 menu's value");
        assert_eq!(set.get("VICTORY_HDR"), Some(""), "empty: removed at the start");
        assert_eq!(set.get("VICTORY_TEXTURE_MIP_DROP"), Some("3"), "over the rules' choice");
        assert_eq!(set.0.last().map(|(k, _)| k.as_str()), Some("VICTORY_NEW_ONE"));
    }

    #[test]
    fn performance_takes_dlss_model_m_and_the_player_can_change_it() {
        let mut c = choices();
        c.dlss = "performance".into();
        let (set, _) = build(&c, &Vars::default(), None, &places());
        assert_eq!(set.get("VICTORY_DLSS_PRESET"), Some("m"));
        c.dlss = "balanced".into();
        let (set, _) = build(&c, &Vars::default(), None, &places());
        assert_eq!(set.get("VICTORY_DLSS_PRESET"), None, "other modes keep DLSS's own model");
        c.dlss = "performance".into();
        c.overrides.insert("VICTORY_DLSS_PRESET".into(), "k".into());
        let (set, _) = build(&c, &Vars::default(), None, &places());
        assert_eq!(set.get("VICTORY_DLSS_PRESET"), Some("k"), "the player's own value wins");
    }

    #[test]
    fn texture_queue_values_come_over_the_inherited_list() {
        for switches in [None, Some("VICTORY_TEXTURE_STAGE_MS=16\nVICTORY_TEXTURE_CATCHUP=0\nVICTORY_THIN=1")] {
            let (set, _) = build(&choices(), &Vars::default(), switches, &places());
            assert_eq!((set.get("VICTORY_TEXTURE_STAGE_MS"), set.get("VICTORY_TEXTURE_CATCHUP")), (Some("48"), Some("1")), "{switches:?}");
        }
        let mut c = choices();
        c.overrides.insert("VICTORY_TEXTURE_STAGE_MS".into(), "16".into());
        let (set, _) = build(&c, &Vars::default(), None, &places());
        assert_eq!(set.get("VICTORY_TEXTURE_STAGE_MS"), Some("16"), "the player's own value wins");
    }

    #[test]
    fn the_card_is_not_kept_awake_over_the_inherited_list() {
        for switches in [None, Some("VICTORY_CARD_AWAKE=1
VICTORY_THIN=1")] {
            let (set, _) = build(&choices(), &Vars::default(), switches, &places());
            assert_eq!(set.get("VICTORY_CARD_AWAKE"), Some("0"), "{switches:?}");
        }
        let mut c = choices();
        c.overrides.insert("VICTORY_CARD_AWAKE".into(), "1".into());
        let (set, _) = build(&c, &Vars::default(), None, &places());
        assert_eq!(set.get("VICTORY_CARD_AWAKE"), Some("1"), "the player's own value wins");
    }

    #[test]
    fn generic_pads() {
        let (set, _) = build(&choices(), &Vars::default(), None, &places());
        assert_eq!((set.get("VICTORY_PAD_GENERIC"), set.get("VICTORY_DINPUT_PAD"), set.get("VICTORY_PAD_DEADZONE"), set.get("VICTORY_PAD_MAPPINGS")), (None, None, None, None), "defaults: nothing set");
        let mut c = choices();
        c.pad_layout = "xbox".into();
        c.pad_deadzone = 0.1;
        let mut p = places();
        p.pad_mappings = Some("C:\\victory\\gamepad-mappings.txt".into());
        let (set, _) = build(&c, &Vars::default(), None, &p);
        assert_eq!(set.get("VICTORY_DINPUT_PAD"), Some("xbox"));
        assert_eq!(set.get("VICTORY_PAD_DEADZONE"), Some("0.10"));
        assert_eq!(set.get("VICTORY_PAD_MAPPINGS"), Some("C:\\victory\\gamepad-mappings.txt"));
        c.pad_generic = false;
        let (set, _) = build(&c, &Vars::default(), None, &p);
        assert_eq!((set.get("VICTORY_PAD_GENERIC"), set.get("VICTORY_PAD_MAPPINGS")), (Some("0"), None));
    }

    #[test]
    fn graphics_items() {
        let (set, _) = build(&choices(), &Vars::default(), None, &places());
        assert_eq!((set.get("VICTORY_ANISOTROPY"), set.get("VICTORY_FRAME_INTERVAL_US"), set.get("VICTORY_VSYNC")), (None, None, None), "defaults: the game's own");
        assert_eq!(set.get("VICTORY_LEAVE_OUT"), Some(crate::graphics::LEAVE_OUT), "left out, as the F1 menu's default");
        assert_eq!(set.get("VICTORY_MENU_FPS"), Some("30"));
        let mut c = choices();
        c.anisotropy = "16".into();
        c.fps_limit = "60".into();
        c.vsync = true;
        c.heat_decals = true;
        let menu = parse_switches("VICTORY_LEAVE_OUT=1234567890abcdef");
        let (set, _) = build(&c, &menu, None, &places());
        assert_eq!((set.get("VICTORY_ANISOTROPY"), set.get("VICTORY_FRAME_INTERVAL_US"), set.get("VICTORY_VSYNC")), (Some("16"), Some("16667"), Some("1")));
        assert_eq!(set.get("VICTORY_LEAVE_OUT"), Some(""), "they run: removed at the start, over the menu's older line");
        assert_eq!(set.get("VICTORY_MENU_FPS"), Some("60"));
        c.fps_limit = "none".into();
        c.anisotropy = "99".into();
        let (set, _) = build(&c, &Vars::default(), None, &places());
        assert_eq!((set.get("VICTORY_FRAME_INTERVAL_US"), set.get("VICTORY_MENU_FPS"), set.get("VICTORY_ANISOTROPY")), (Some("1000"), Some("1000"), None));
        assert_eq!((frame_interval_us("40"), frame_interval_us("120"), frame_interval_us("")), (Some(25_000), Some(8_333), None));
        // Avançado still wins
        c.overrides.insert("VICTORY_VSYNC".into(), "0".into());
        let (set, _) = build(&c, &Vars::default(), None, &places());
        assert_eq!(set.get("VICTORY_VSYNC"), Some("0"));
        // the F1 menu's FRAME RATE CAP and HEAT HAZE AND DECAL DEFRAG, saved later, stand in
        let later = Some(UNIX_EPOCH + Duration::from_secs(2000));
        let (r, from) = resolve(&choices(), Some(1000), &parse_switches("VICTORY_MENU_FPS=1000\nVICTORY_LEAVE_OUT="), later);
        assert_eq!((r.fps_limit.as_str(), r.heat_decals), ("none", true));
        assert_eq!(from, ["fps_limit", "heat_decals"]);
        let (r, _) = resolve(&choices(), Some(1000), &parse_switches("VICTORY_MENU_FPS=30\nVICTORY_LEAVE_OUT=02384a60fda6f2d0,731a39171b568298"), later);
        assert_eq!((r.fps_limit.as_str(), r.heat_decals), ("", false));
    }

    #[test]
    fn mouse_and_keyboard() {
        let menu = parse_switches("VICTORY_MNK=1\nVICTORY_MNK_BINDINGS=D:\\other.ini");
        let (set, _) = build(&choices(), &menu, None, &places());
        assert_eq!((set.get("VICTORY_MNK"), set.get("VICTORY_MNK_BINDINGS")), (None, None), "the choice decides, not the menu's line");
        let mut c = choices();
        c.mnk = true;
        let (set, _) = build(&c, &menu, None, &places());
        assert_eq!(set.get("VICTORY_MNK"), Some("1"));
        assert_eq!(set.get("VICTORY_MNK_BINDINGS"), Some("C:\\victory\\bindings.ini"));
        let later = Some(UNIX_EPOCH + Duration::from_secs(2000));
        let (c2, from) = resolve(&choices(), Some(1000), &parse_switches("VICTORY_MNK=1"), later);
        assert!(c2.mnk && from == ["mnk"], "the F1 menu's MOUSE AND KEYBOARD, saved later, stands in");
        let (c3, _) = resolve(&c, Some(1000), &parse_switches("VICTORY_MNK="), later);
        assert!(!c3.mnk, "turned off in the menu");
    }
}
