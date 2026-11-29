//! The Gráficos page's model: the levers the layer controls (the game itself has no PC graphics
//! menu; it picks its quality by console profile), the presets per PC built on the rules of
//! rules.rs (Equilibrado is the recommendation), the video memory estimate, and what the
//! project's server measured for PCs like this one (GET /v1/insights).
//!
//! The estimate is a model, not a measurement. Its numbers come from this project's runs on an
//! RTX 4060 8 GB / 16 GB RAM (README "Resultados medidos", docs/windows-memory.md): the card's
//! budget there is 7,256 MiB (~7.1 GB, 88.6% of the 8 GB); Series S + mip drop 1 + DLSS
//! Performance without frame generation or ray tracing sits at that budget ("no limite"); Series X,
//! frame generation (1.5 to 2 GB, apps/victory/src/play.rs) or ray tracing ran out of it.
use crate::config::Config;
use crate::hw::Hardware;
use crate::rules::Recommendation;

/// The F1 menu's "HEAT HAZE AND DECAL DEFRAG: LEFT OUT" value (crates/victory-gpu/src/host/menu.rs),
/// also the built-in switches' (env::FALLBACK_SWITCHES).
pub const LEAVE_OUT: &str = "02384a60fda6f2d0,731a39171b568298";

/// The choices of the page (a part of the saved configuration).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gfx {
    pub console: String,
    pub mip_drop: String,
    pub dlss: String,
    pub framegen: String,
    pub ray_tracing: bool,
    /// "" (the game's own) or "2" / "4" / "8" / "16".
    pub anisotropy: String,
    /// "" (the game's 30) or "40" / "60" / "120" / "none".
    pub fps_limit: String,
    pub vsync: bool,
    /// Heat haze and decal defrag run (false: left out, as the F1 menu's default).
    pub heat_decals: bool,
}

impl Gfx {
    pub fn of(c: &Config) -> Gfx {
        Gfx {
            console: c.console.clone(),
            mip_drop: c.mip_drop.clone(),
            dlss: c.dlss.clone(),
            framegen: c.framegen.clone(),
            ray_tracing: c.ray_tracing,
            anisotropy: c.anisotropy.clone(),
            fps_limit: c.fps_limit.clone(),
            vsync: c.vsync,
            heat_decals: c.heat_decals,
        }
    }

    pub fn apply(&self, c: &mut Config) {
        c.console = self.console.clone();
        c.mip_drop = self.mip_drop.clone();
        c.dlss = self.dlss.clone();
        c.framegen = self.framegen.clone();
        c.ray_tracing = self.ray_tracing;
        c.anisotropy = self.anisotropy.clone();
        c.fps_limit = self.fps_limit.clone();
        c.vsync = self.vsync;
        c.heat_decals = self.heat_decals;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Low,
    Balanced,
    High,
    Ultra,
}

pub const PRESETS: [Preset; 4] = [Preset::Low, Preset::Balanced, Preset::High, Preset::Ultra];

impl Preset {
    pub fn label(self) -> &'static str {
        match self {
            Preset::Low => t!("Baixo", "Low"),
            Preset::Balanced => t!("Equilibrado", "Balanced"),
            Preset::High => t!("Alto", "High"),
            Preset::Ultra => "Ultra",
        }
    }

    /// `--gfx-preset` (screenshots).
    pub fn from_name(name: &str) -> Option<Preset> {
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "low" | "baixo" => Preset::Low,
            "balanced" | "equilibrado" | "recommended" | "recomendado" => Preset::Balanced,
            "high" | "alto" => Preset::High,
            "ultra" => Preset::Ultra,
            _ => return None,
        })
    }
}

/// What this PC can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    /// DLSS (an RTX with Streamline found; the rules say).
    pub dlss: bool,
    /// The most frames generated per rendered one: 0 (none), 2 (RTX 40) or 4 (RTX 50).
    pub fg_max: u32,
}

pub fn caps(hw: &Hardware, rec: &Recommendation) -> Caps {
    let dlss = rec.settings.dlss != "off";
    let nv = hw.gpu.vendor == "NVIDIA";
    let fg_max = if !dlss || !nv {
        0
    } else if hw.gpu.rtx_generation >= 50 {
        4
    } else if hw.gpu.rtx_generation >= 40 {
        2
    } else {
        0
    };
    Caps { dlss, fg_max }
}

/// One DLSS step towards sharper (Performance -> Balanced -> Quality).
fn sharper(dlss: &str) -> &str {
    match dlss {
        "performance" => "balanced",
        "balanced" => "quality",
        other => other,
    }
}

/// A preset's choices on this PC. Equilibrado is the rules' recommendation as it is.
pub fn preset(p: Preset, hw: &Hardware, rec: &Recommendation) -> Gfx {
    let s = &rec.settings;
    let v = hw.gpu.vram_class_gb;
    let c = caps(hw, rec);
    let base = Gfx {
        console: s.console.clone(),
        mip_drop: s.mip_drop.clone(),
        dlss: s.dlss.clone(),
        framegen: s.framegen.clone(),
        ray_tracing: s.ray_tracing,
        anisotropy: String::new(),
        fps_limit: String::new(),
        vsync: false,
        heat_decals: false,
    };
    match p {
        Preset::Balanced => base,
        Preset::Low => Gfx { console: "series-s".into(), mip_drop: "3".into(), dlss: if c.dlss { "performance".into() } else { "off".into() }, framegen: "0".into(), ray_tracing: false, ..base },
        Preset::High => Gfx {
            mip_drop: (if v <= 6 { "2" } else if v <= 8 { "1" } else { "0" }).into(),
            dlss: sharper(&s.dlss).into(),
            anisotropy: "8".into(),
            ..base
        },
        Preset::Ultra => Gfx {
            console: "series-x".into(),
            mip_drop: "0".into(),
            dlss: (if !c.dlss { "off" } else if v >= 16 { "dlaa" } else { "quality" }).into(),
            ray_tracing: s.ray_tracing_allowed,
            anisotropy: "16".into(),
            ..base
        },
    }
}

/// The preset the choices are (Equilibrado first when two agree); None: Personalizado.
pub fn which(g: &Gfx, hw: &Hardware, rec: &Recommendation) -> Option<Preset> {
    [Preset::Balanced, Preset::Low, Preset::High, Preset::Ultra].into_iter().find(|p| preset(*p, hw, rec) == *g)
}

// ---------------------------------------------------------------- video memory estimate

/// The share of the card's memory Windows budgets for one program (7,256 of 8,188 MiB on the
/// project's RTX 4060).
pub const BUDGET_SHARE: f32 = 0.886;
/// Game memory copies, buffers and the render target reserve (1,536 MB on Series S, 3,072 MB on
/// Series X: docs/windows-memory.md, README).
const BASE_SERIES_S: f32 = 3.4;
const BASE_SERIES_X: f32 = 5.0;
/// Textures by mip drop 0..=3 (each level less on the big textures saves less than the one
/// before: the small levels and small textures stay).
const TEXTURES: [f32; 4] = [4.6, 3.4, 2.6, 2.2];
/// The upscaler's own memory and the targets at its render size, at 1080p output (Series S);
/// Series X outputs 1440p (1.78x the pixels).
fn upscaler_1080(dlss: &str) -> f32 {
    match dlss {
        "dlaa" => 0.7,
        "quality" => 0.45,
        "balanced" => 0.3,
        "performance" => 0.2,
        _ => 0.1,
    }
}
const X_PIXELS: f32 = (2560. * 1440.) / (1920. * 1080.);
/// Frame generation's history and generated frames: 1.5 to 2 GB (play.rs).
fn framegen_gb(x: &str) -> f32 {
    match x {
        "2" => 1.5,
        "3" => 1.75,
        "4" => 2.0,
        "5" | "6" => 2.2,
        _ => 0.,
    }
}
/// The ray tracing structures (the build ran out of an 8 GB card with them).
const RAY_TRACING: f32 = 1.5;

/// What makes up the estimate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Base,
    Textures,
    Upscaler,
    FrameGen,
    RayTracing,
}

impl Part {
    pub fn label(self) -> &'static str {
        match self {
            Part::Base => t!("Jogo e perfil", "Game and profile"),
            Part::Textures => t!("Texturas", "Textures"),
            Part::Upscaler => "Upscaler",
            Part::FrameGen => t!("Geração de quadros", "Frame generation"),
            Part::RayTracing => "Ray tracing",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Estimate {
    pub parts: Vec<(Part, f32)>,
    pub budget_gb: f32,
    /// The texture level "auto" was taken as (0..=2), when it was asked.
    pub auto_mip: Option<usize>,
}

/// How full the card would be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// Up to 85% of the budget.
    Room,
    /// 85% to 100%: the VRAM guard trims mips when it gets tight.
    Tight,
    /// Over the budget: Windows moves the rest to shared memory (locked RAM).
    Over,
}

impl Estimate {
    pub fn total(&self) -> f32 {
        self.parts.iter().map(|(_, gb)| gb).sum()
    }

    /// Compared as shown (tenths of a GB): "~7,1 GB of 7,1 GB" is at the limit, not over it.
    pub fn fill(&self) -> Fill {
        let tenths = |gb: f32| (gb * 10.).round();
        let r = tenths(self.total()) / tenths(self.budget_gb).max(1.);
        if r <= 0.85 {
            Fill::Room
        } else if r <= 1.0 {
            Fill::Tight
        } else {
            Fill::Over
        }
    }
}

/// The budget of a card with `vram_gb` of memory.
pub fn budget_gb(vram_gb: f64) -> f32 {
    vram_gb as f32 * BUDGET_SHARE
}

/// The estimate of `g` on a card with `budget_gb`. "auto" textures: the first level of 0, 1, 2
/// that fits (the runtime picks from the budget), else 2.
pub fn estimate(g: &Gfx, budget_gb: f32) -> Estimate {
    let x = g.console == "series-x";
    let base = if x { BASE_SERIES_X } else { BASE_SERIES_S };
    let up = upscaler_1080(&g.dlss) * if x { X_PIXELS } else { 1. };
    let fg = if g.dlss != "off" { framegen_gb(&g.framegen) } else { 0. };
    let rt = if g.ray_tracing { RAY_TRACING } else { 0. };
    let rest = base + up + fg + rt;
    let (tex, auto_mip) = match g.mip_drop.parse::<usize>() {
        Ok(m) => (TEXTURES[m.min(3)], None),
        Err(_) => {
            let m = (0..=2).find(|m| rest + TEXTURES[*m] <= budget_gb).unwrap_or(2);
            (TEXTURES[m], Some(m))
        }
    };
    let mut parts = vec![(Part::Base, base), (Part::Textures, tex), (Part::Upscaler, up)];
    if fg > 0. {
        parts.push((Part::FrameGen, fg));
    }
    if rt > 0. {
        parts.push((Part::RayTracing, rt));
    }
    Estimate { parts, budget_gb, auto_mip }
}

/// `7.1` -> "7,1" in Portuguese, "7.1" in English.
pub fn dec1(x: f32) -> String {
    let s = format!("{x:.1}");
    if crate::i18n::en() {
        s
    } else {
        s.replace('.', ",")
    }
}

// ---------------------------------------------------------------- community measurements

/// The server's classes (server/app/sessions.py vram_class / ram_class), in the forms its
/// query takes without escaping ("6" for "≤6", "10-12", "20" for "20+", "32" for "32+").
pub fn vram_class(gb: f64) -> &'static str {
    match gb.round() as u32 {
        0..=6 => "6",
        7..=9 => "8",
        10..=13 => "10-12",
        14..=18 => "16",
        _ => "20",
    }
}

pub fn ram_class(gb: f64) -> &'static str {
    match gb.round() as u32 {
        0..=11 => "8",
        12..=23 => "16",
        _ => "32",
    }
}

/// The most stable combination the server measured for a class.
#[derive(Clone, Debug, PartialEq)]
pub struct Insight {
    pub vram_class: String,
    pub ram_class: String,
    pub sessions: u64,
    pub console: String,
    pub dlss: String,
    pub framegen: String,
    pub mip_drop: String,
    pub crash_rate: f64,
    pub median_fps: Option<f64>,
}

/// The class's entry of a GET /v1/insights answer (None: no class with enough sessions).
pub fn parse_insight(body: &str) -> Option<Insight> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let c = v["classes"].as_array()?.first()?;
    let best = &c["best"];
    let s = |x: &serde_json::Value| x.as_str().unwrap_or_default().to_string();
    Some(Insight {
        vram_class: s(&c["vram_class"]),
        ram_class: s(&c["ram_class"]),
        sessions: c["sessions"].as_u64()?,
        console: s(&best["console"]),
        dlss: s(&best["dlss"]),
        framegen: s(&best["framegen"]),
        mip_drop: s(&best["mip_drop"]),
        crash_rate: best["crash_rate"].as_f64().unwrap_or(0.),
        median_fps: best["median_fps"].as_f64(),
    })
}

/// The query of this PC's class.
pub fn insights_url(server: &str, hw: &Hardware) -> String {
    format!("{}/v1/insights?vram_class={}&ram_class={}", server.trim_end_matches('/'), vram_class(hw.gpu.vram_gb), ram_class(hw.ram.total_gb))
}

/// The answer kept in %LOCALAPPDATA%\victory\insights.json: (when, the query, the body).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Cached {
    pub at: u64,
    pub url: String,
    pub body: String,
}

/// Six hours.
pub const CACHE_SECS: u64 = 6 * 3600;

pub fn cache_path() -> std::path::PathBuf {
    crate::paths::victory_home().join("insights.json")
}

/// The cached answer for `url`, and whether it is fresh.
pub fn read_cache(path: &std::path::Path, url: &str, now: u64) -> Option<(String, bool)> {
    let c: Cached = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    (c.url == url).then(|| (c.body, now.saturating_sub(c.at) < CACHE_SECS))
}

pub fn write_cache(path: &std::path::Path, url: &str, body: &str, now: u64) {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(json) = serde_json::to_vec(&Cached { at: now, url: url.into(), body: body.into() }) {
        let _ = std::fs::write(path, json);
    }
}

/// GET the query (short time-out; the page never waits for it).
pub fn fetch(url: &str) -> Option<String> {
    ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(8)).build().get(url).set("User-Agent", "ProjectAlpha-Launcher").call().ok()?.into_string().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::recommend;

    fn pc(vram: u32, ram: u32, gen: u32) -> Hardware {
        let mut h = Hardware::default();
        h.gpu.vram_class_gb = vram;
        h.gpu.vram_gb = f64::from(vram);
        h.ram.class_gb = ram;
        h.ram.total_gb = f64::from(ram) - 0.2;
        h.ram.free_gb = 10.;
        h.pagefile.total_gb = 20.;
        h.gpu.vendor = "NVIDIA".into();
        h.gpu.rtx_generation = gen;
        h.hags = true;
        h.paths.streamline_present = true;
        h.paths.streamline_configured = "C:\\sl".into();
        h.paths.streamline_found = "C:\\sl".into();
        h.paths.exe_release_present = true;
        h.paths.game_valid = true;
        h
    }

    #[test]
    fn balanced_is_the_recommendation_and_the_8_gb_setup_sits_at_the_budget() {
        let hw = pc(8, 16, 40);
        let rec = recommend(&hw);
        let g = preset(Preset::Balanced, &hw, &rec);
        assert_eq!((g.console.as_str(), g.dlss.as_str(), g.framegen.as_str(), g.mip_drop.as_str(), g.ray_tracing), ("series-s", "performance", "0", "1", false));
        assert_eq!(which(&g, &hw, &rec), Some(Preset::Balanced));
        let e = estimate(&g, budget_gb(8.0));
        assert!((e.budget_gb - 7.09).abs() < 0.01, "{}", e.budget_gb);
        assert!((6.8..=7.1).contains(&e.total()), "Series S + mip 1 + DLSS Performance: at the ~7.1 GB budget ({})", e.total());
        assert_eq!(e.fill(), Fill::Tight);
    }

    #[test]
    fn what_ran_out_of_8_gb_is_over_the_budget() {
        let hw = pc(8, 16, 40);
        let rec = recommend(&hw);
        let budget = budget_gb(8.0);
        let base = preset(Preset::Balanced, &hw, &rec);
        for (what, g) in [
            ("Series X", Gfx { console: "series-x".into(), ..base.clone() }),
            ("frame generation", Gfx { framegen: "2".into(), ..base.clone() }),
            ("ray tracing", Gfx { ray_tracing: true, ..base.clone() }),
            ("Ultra", preset(Preset::Ultra, &hw, &rec)),
        ] {
            assert_eq!(estimate(&g, budget).fill(), Fill::Over, "{what}");
        }
        assert_eq!(estimate(&preset(Preset::Low, &hw, &rec), budget).fill(), Fill::Room);
        // frame generation needs DLSS: off without it
        let fsr = Gfx { dlss: "off".into(), framegen: "2".into(), ..base };
        assert!(!estimate(&fsr, budget).parts.iter().any(|(p, _)| *p == Part::FrameGen));
    }

    #[test]
    fn auto_textures_take_the_level_that_fits() {
        let g = Gfx { console: "series-s".into(), mip_drop: "auto".into(), dlss: "performance".into(), framegen: "0".into(), ray_tracing: false, anisotropy: String::new(), fps_limit: String::new(), vsync: false, heat_decals: false };
        assert_eq!(estimate(&g, budget_gb(16.0)).auto_mip, Some(0));
        assert_eq!(estimate(&g, budget_gb(8.0)).auto_mip, Some(1));
        assert_eq!(estimate(&g, budget_gb(6.0)).auto_mip, Some(2));
        assert_eq!(estimate(&Gfx { mip_drop: "2".into(), ..g }, budget_gb(8.0)).auto_mip, None);
    }

    #[test]
    fn presets_per_card() {
        let hw = pc(8, 16, 40);
        let rec = recommend(&hw);
        let u = preset(Preset::Ultra, &hw, &rec);
        assert_eq!((u.console.as_str(), u.mip_drop.as_str(), u.dlss.as_str(), u.anisotropy.as_str(), u.ray_tracing), ("series-x", "0", "quality", "16", false));
        let h = preset(Preset::High, &hw, &rec);
        assert_eq!((h.console.as_str(), h.mip_drop.as_str(), h.dlss.as_str(), h.anisotropy.as_str()), ("series-s", "1", "balanced", "8"));
        assert_eq!(estimate(&h, budget_gb(8.0)).fill(), Fill::Tight, "~7.1 of 7.1 GB: at the limit as shown");
        let l = preset(Preset::Low, &hw, &rec);
        assert_eq!((l.mip_drop.as_str(), l.dlss.as_str()), ("3", "performance"));
        // the four differ, and each is recognised
        for p in PRESETS {
            assert_eq!(which(&preset(p, &hw, &rec), &hw, &rec), Some(p), "{p:?}");
        }
        let custom = Gfx { vsync: true, ..preset(Preset::Balanced, &hw, &rec) };
        assert_eq!(which(&custom, &hw, &rec), None, "a changed item: Personalizado");
        // a 16 GB RTX 50 with 32 GB: DLAA and ray tracing allowed in Ultra, 4x frame generation
        let hw = pc(16, 32, 50);
        let rec = recommend(&hw);
        let u = preset(Preset::Ultra, &hw, &rec);
        assert_eq!((u.dlss.as_str(), u.ray_tracing), ("dlaa", true));
        assert_eq!(caps(&hw, &rec), Caps { dlss: true, fg_max: 4 });
        // no DLSS (AMD): the game's FSR everywhere, no frame generation
        let mut hw = pc(8, 16, 0);
        hw.gpu.vendor = "AMD".into();
        let rec = recommend(&hw);
        assert_eq!(caps(&hw, &rec), Caps { dlss: false, fg_max: 0 });
        assert!(PRESETS.iter().all(|p| preset(*p, &hw, &rec).dlss == "off"));
    }

    #[test]
    fn config_round_trip() {
        let hw = pc(8, 16, 40);
        let rec = recommend(&hw);
        let mut c = Config::from_recommendation(&rec, &hw);
        assert_eq!(Gfx::of(&c), preset(Preset::Balanced, &hw, &rec), "a new configuration is Equilibrado");
        let u = preset(Preset::Ultra, &hw, &rec);
        u.apply(&mut c);
        assert_eq!(Gfx::of(&c), u);
        c.apply_recommendation(&rec);
        assert_eq!(Gfx::of(&c), preset(Preset::Balanced, &hw, &rec), "Restaurar recomendado");
    }

    #[test]
    fn classes_and_insights() {
        assert_eq!((vram_class(8.0), vram_class(5.8), vram_class(12.0), vram_class(16.0), vram_class(24.0)), ("8", "6", "10-12", "16", "20"));
        assert_eq!((ram_class(15.8), ram_class(31.9), ram_class(8.0)), ("16", "32", "8"));
        let body = r#"{"min_sessions":20,"generated_at":"2026-11-28T20:00:00Z","classes":[{"vram_class":"8","ram_class":"16","sessions":412,"best":{"console":"series-s","dlss":"performance","framegen":"0","mip_drop":"1","sessions":230,"crash_rate":0.0348,"median_fps":21.0,"median_duration_s":1520},"combos":[]}]}"#;
        let i = parse_insight(body).unwrap();
        assert_eq!((i.sessions, i.console.as_str(), i.dlss.as_str(), i.mip_drop.as_str(), i.median_fps), (412, "series-s", "performance", "1", Some(21.0)));
        assert!((i.crash_rate - 0.0348).abs() < 1e-9);
        assert_eq!(parse_insight(r#"{"min_sessions":20,"classes":[]}"#), None);
        assert_eq!(parse_insight("not json"), None);
        let hw = pc(8, 16, 40);
        assert_eq!(insights_url("https://x.example/", &hw), "https://x.example/v1/insights?vram_class=8&ram_class=16");
    }

    #[test]
    fn insights_cache() {
        let d = std::env::temp_dir().join(format!("pa-ins-{}", std::process::id()));
        let p = d.join("insights.json");
        assert_eq!(read_cache(&p, "u", 100), None);
        write_cache(&p, "u", "{}", 100);
        assert_eq!(read_cache(&p, "u", 100 + CACHE_SECS - 1), Some(("{}".into(), true)));
        assert_eq!(read_cache(&p, "u", 100 + CACHE_SECS), Some(("{}".into(), false)), "stale: shown, asked again");
        assert_eq!(read_cache(&p, "other", 100), None, "another class");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn decimals_follow_the_language() {
        crate::i18n::set(crate::i18n::Lang::PtBr);
        assert_eq!(dec1(7.09), "7,1");
        crate::i18n::set(crate::i18n::Lang::En);
        assert_eq!(dec1(7.09), "7.1");
        crate::i18n::set(crate::i18n::Lang::PtBr);
    }
}
