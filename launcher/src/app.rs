//! The launcher's state and what its buttons do. Drawing is in ui.rs.
use crate::checks::{self, Check, Fix, Level};
use crate::config::{self, Config};
use crate::exitreason::{self, ExitReason, FpsStats};
use crate::history::{self, Run};
use crate::hw::{self, HeavyApp, Hardware};
use crate::jobs::{self, Job};
use crate::rules::{self, Recommendation};
use crate::{launch, paths, report, saves, update, win};
use eframe::egui;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime};

pub const DISCORD_URL: &str = "https://discord.gg/YhvqMpd7d";
pub const GITHUB_URL: &str = update::REPO_URL;
pub const VICTORY_URL: &str = "https://github.com/trustno1-coder/VIctory-NVIDIA";
pub const SCARLETTPORT_URL: &str = "https://github.com/ZigZagBoi1/ScarlettPort";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const JOB_LINES: usize = 400;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Page {
    Play,
    Pc,
    Gfx,
    Checks,
    Prep,
    Saves,
    Logs,
    Settings,
    Keys,
    Advanced,
    Ai,
    Pad,
    Setup,
    About,
    Wizard,
}

impl Page {
    /// A page by the name `--page` takes (Portuguese or English).
    pub fn from_name(name: &str) -> Option<Page> {
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "home" | "play" | "jogar" | "inicio" => Page::Play,
            "pc" | "seu-pc" | "hardware" => Page::Pc,
            "graphics" | "graficos" | "gfx" | "video" => Page::Gfx,
            "checks" | "verificacao" => Page::Checks,
            "prep" | "shaders" => Page::Prep,
            "saves" => Page::Saves,
            "logs" | "history" | "historico" => Page::Logs,
            "settings" | "config" | "configuracoes" => Page::Settings,
            "keys" | "teclado" | "mnk" | "keyboard" => Page::Keys,
            "advanced" | "avancado" | "switches" => Page::Advanced,
            "ai" | "ia" => Page::Ai,
            "pad" | "controle" | "gamepad" | "controller" => Page::Pad,
            "setup" | "instalacao" | "install" => Page::Setup,
            "about" | "sobre" => Page::About,
            "wizard" | "assistente" => Page::Wizard,
            _ => return None,
        })
    }
}

/// A key capture on the Teclado e mouse page: the control, and what was held when it began
/// (a key counts once it goes down after that).
pub struct Capture {
    pub control: usize,
    pub was: [bool; 256],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    Game,
    Repo,
    Streamline,
    /// Where to move the shader cache, the data and saves and the logs.
    Storage,
}

pub enum Msg {
    Detected(Box<Hardware>),
    Commands(PathBuf, Vec<String>, Option<String>),
    Update(Result<update::Info, String>),
    Job(jobs::Event),
    Fps(String, Option<FpsStats>),
    Picked(Pick, Option<PathBuf>),
    AppClosed(String),
    SavesDone(Result<String, String>),
    /// Saves: the folder or zip to import a save from (None: cancelled).
    ImportPicked(Option<PathBuf>),
    /// Configurações > Pastas: a move's progress line, its end (the new folder, or why not).
    StorageProgress(String),
    StorageCopied(Result<(PathBuf, Vec<crate::storage::Item>), String>),
    StorageDone(PathBuf, Vec<PathBuf>),
    /// Seu PC: the page file change done (or why not).
    Pagefile(Result<(), String>),
    ReportDone(Result<PathBuf, String>),
    SearchFound(PathBuf),
    SearchEnded,
    /// Avançado: where to export the preset to / import it from (None: cancelled).
    PresetSave(Option<PathBuf>),
    PresetOpen(Option<PathBuf>),
    /// Configurar com IA: the data that would be sent (built off the UI thread: it reads logs),
    /// an answer, a key test.
    AiPreview(serde_json::Value),
    Ai(Result<crate::ai::Answer, crate::ai::Failure>),
    AiKeyTest(Result<String, crate::ai::Failure>),
    SessionsDeleted(Result<u64, String>),
    /// Instalação: the prerequisites checked, `upscaler-check`'s output, the source zip unpacked.
    Prereqs(crate::setup::Prereqs),
    Upscaler(String),
    SourceZip(Result<usize, String>, PathBuf),
    /// Gráficos: the server's measurements for this PC's class (the query, the answer).
    Insights(String, Option<String>),
}

/// What runs after the Instalação queue ends well.
#[derive(Clone, Debug, PartialEq)]
pub enum After {
    /// Check the GPU files again (and run `upscaler-check` on NVIDIA).
    VerifyGpu,
    /// Check the prerequisites again (an installer finished).
    Recheck,
    /// Use this folder as the repository (a source build finished).
    UseRepo(PathBuf),
}

/// One queued Instalação step.
pub struct Step {
    pub kind: jobs::Kind,
    pub title: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    pub clear_victory: bool,
}

/// The Controle page's mapping wizard: the pad, the step, the pad at rest when the step began,
/// what was recorded, and whether it waits for the pad to go back to rest.
pub struct PadWizard {
    pub pad: crate::pad::Pad,
    pub step: usize,
    pub rest: Option<crate::pad::Info>,
    pub got: Vec<(String, crate::pad::Raw)>,
    pub settle: bool,
}

/// The AI page's last answer, checked and ready for the player's OK.
#[derive(Clone)]
pub struct AiResult {
    pub summary: String,
    pub warnings: Vec<String>,
    pub items: Vec<crate::ai::Item>,
    pub dropped: Vec<String>,
    pub model: String,
    pub usage: Option<crate::ai::Usage>,
    pub cached: Option<bool>,
}

#[derive(Clone, Debug)]
pub enum Action {
    PlayAnyway,
    /// The quick shader preparation before playing a new victory.exe ("Jogar mesmo assim" plays).
    PrepFirst,
    CloseApp(HeavyApp),
    Restore(PathBuf),
    /// Import the save in this folder or zip.
    Import(PathBuf),
    /// Move the big folders under this folder.
    MoveStorage(PathBuf),
    /// Set the page file (as administrator; at the next restart).
    Pagefile(crate::pagefile::Choice),
    Build,
    FetchDlss,
    FetchD3d12,
    ResetOverrides,
    InstallMissing,
    Winget(String),
}

pub enum Modal {
    Confirm { title: String, body: String, yes: String, no: Option<String>, action: Action },
    Info { title: String, body: String },
}

enum Proc {
    Child(std::process::Child),
    Pid(win::Watch),
}

impl Proc {
    fn poll(&mut self) -> Option<Option<i32>> {
        match self {
            Proc::Child(c) => match c.try_wait() {
                Ok(Some(s)) => Some(s.code()),
                Ok(None) => None,
                Err(_) => Some(None),
            },
            Proc::Pid(w) => w.poll(),
        }
    }
}

pub struct Running {
    proc: Proc,
    pub pid: u32,
    pub err_log: PathBuf,
    pub base: String,
    pub started: Instant,
    pub started_unix: u64,
    pub started_display: String,
    pub setup: String,
    /// Started by this launcher (or its F1 restart): only these get the exit-reason dialog.
    pub started_here: bool,
}

pub struct Art {
    /// The art blurred and darkened: the band at the top of the content.
    pub backdrop: Option<egui::TextureHandle>,
    pub cover: Option<egui::TextureHandle>,
    pub logo: Option<egui::TextureHandle>,
}

pub struct App {
    pub page: Page,
    pub cfg: Config,
    /// The repository (when there is one: building, its scripts).
    pub repo: Option<PathBuf>,
    /// Where victory.exe is: the repository, or the release folder this program sits in.
    pub install: Option<paths::Install>,
    /// `victory.exe --version`, asked with its commands.
    pub runtime_version: Option<String>,
    pub hw: Option<Hardware>,
    pub rec: Option<Recommendation>,
    pub detecting: bool,
    pub running: Option<Running>,
    pub live_fps: Option<f32>,
    fps_at: Instant,
    /// Runs whose session report waits for their fps (read from the log off the UI thread), by
    /// their log's base name: sent when `Msg::Fps` brings it.
    report_after_fps: Vec<String>,
    /// A preparation that fills the shader cache (quick, `shaders` or `preload`) is running: each
    /// step that ends well records `cfg.prepared_exe`.
    prep_marks: bool,
    /// "Jogar mesmo assim" on the new-version preparation question: not asked again until the
    /// launcher restarts.
    prep_skipped: bool,
    pub history: Vec<Run>,
    /// After an F1 SAVE AND RESTART: when to look for the new run from, until when.
    restart_watch: Option<(Instant, SystemTime, u32)>,
    pub job: Option<Job>,
    pub job_log: VecDeque<String>,
    /// A preparation's phase, count and remaining time, read from its output.
    pub prep: crate::prep::Progress,
    pub job_result: Option<(bool, String)>,
    /// victory.exe's subcommands, and the exe they were asked from.
    pub commands: Vec<String>,
    commands_for: Option<PathBuf>,
    pub update: Option<Result<update::Info, String>>,
    pub update_busy: bool,
    /// When this window last asked GitHub (it asks again while open, see `update_due`).
    update_last: Option<Instant>,
    pub modal: Option<Modal>,
    close_queue: VecDeque<HeavyApp>,
    pub status: (String, Level),
    pub backups: Vec<saves::Backup>,
    pub saves_note: String,
    pub saves_busy: bool,
    /// Configurações > Pastas: a move of the big folders running, and its last line.
    pub storage_busy: bool,
    pub storage_note: String,
    /// Seu PC > Arquivo de paginação: the drive and size picked, a change running, its last line.
    pub pf_drive: String,
    pub pf_gb: u32,
    pub pf_busy: bool,
    pub pf_note: String,
    pub report_note: String,
    pub report_busy: bool,
    pub tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pub art: Art,
    pub wizard_step: usize,
    /// The tab under the hero on Jogar (0 overview, 1 your PC, 2 history).
    pub play_tab: usize,
    pub search: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub found_games: Vec<PathBuf>,
    pub game_edit: String,
    pub repo_edit: String,
    pub sl_edit: String,
    live_at: Instant,
    pub minimized: bool,
    pub shot: Option<(String, u32)>,
    /// The Teclado e mouse page: the bindings being edited, as last read or saved, the file's
    /// read error, a note after an action, a capture in progress.
    pub binds: crate::keys::Bindings,
    pub binds_saved: crate::keys::Bindings,
    pub binds_error: Option<String>,
    pub binds_note: (String, Level),
    pub capture: Option<Capture>,
    /// The page drawn last frame (a page entered reloads what it shows).
    pub last_page: Option<Page>,
    /// Avançado: the search, the groups open, the rows showing their whole description, the
    /// text being typed per variable, and (for a second) what a start would set without the
    /// overrides plus the F1 menu's file.
    pub adv_search: String,
    pub adv_open: std::collections::BTreeSet<String>,
    pub adv_full: std::collections::BTreeSet<String>,
    pub adv_edit: std::collections::BTreeMap<String, String>,
    adv_base: std::cell::RefCell<Option<(Instant, crate::env::Vars, crate::env::Vars)>>,
    /// Configurar com IA.
    pub ai_busy: bool,
    pub ai_result: Option<Result<AiResult, crate::ai::Failure>>,
    pub ai_preview: Option<serde_json::Value>,
    pub ai_show_preview: bool,
    /// A preview is being built.
    pub ai_preview_busy: bool,
    pub ai_key_edit: String,
    pub ai_note: (String, Level),
    /// "Pedir recomendação" was clicked: send when the gathered data arrives.
    ai_ask_pending: bool,
    /// Asked from the wizard: the answer's safe items are applied as soon as it arrives.
    pub ai_auto: bool,
    /// Asked by the launcher itself at start (a new card, driver or version): the answer is
    /// shown as a card on Jogar and Gráficos, applied only on "Aplicar".
    pub ai_auto_card: bool,
    /// The answer applied automatically (its ticked items are what changed), for the summary
    /// and "Desfazer".
    pub ai_applied: Option<AiResult>,
    /// Controle: the pads connected (looked at every second), the one picked, the generic pads
    /// seen so far (a new one gets a notice), the mappings file, the wizard, a notice.
    pub pads: Vec<crate::pad::Pad>,
    pads_at: Option<Instant>,
    pub pad_sel: usize,
    pads_seen: Vec<(u16, u16)>,
    pub pad_maps: Vec<crate::pad::Mapping>,
    pub pad_wizard: Option<PadWizard>,
    pub toast: Option<(String, Instant, bool)>,
    pub pad_note: (String, Level),
    /// The layout the Teste ao vivo card shows while no pad is connected (its chips), and the
    /// hidden screenshot switches: `--pad-preview xbox|playstation|generic|none` (no hardware
    /// read, that layout picked), `--pad-demo` (one demo pad of each kind, the one
    /// `--pad-preview` names selected, showing `pad::State::demo`).
    pub pad_preview: crate::pad::Kind,
    pub pad_demo: bool,
    /// `--pad-scroll`: the page scrolled to the live test (screenshots).
    pub pad_scroll: bool,
    pads_fixed: bool,
    /// Session reports: the last run's report as it would be sent (built on request), a note.
    pub report_preview: Option<String>,
    pub sessions_note: (String, Level),
    /// Instalação: queued steps and what follows them, the prerequisites, the upscaler check,
    /// the source folder, the wizard's choice of the developer path, a build's progress.
    pub setup_queue: std::collections::VecDeque<Step>,
    pub setup_after: Option<After>,
    pub prereqs: Option<crate::setup::Prereqs>,
    pub prereqs_busy: bool,
    pub upscaler: Option<(bool, String)>,
    pub upscaler_busy: bool,
    pub source_edit: String,
    pub use_source: bool,
    pub build_done: usize,
    pub build_total: usize,
    pub setup_note: (String, Level),
    /// The checks of the last second (they look at files; the screens ask every frame).
    checks_cache: std::cell::RefCell<Option<(Instant, Vec<Check>)>>,
    /// Gráficos: `--gfx-preset` (screenshots: that preset shown once the PC is read, not saved),
    /// the server's measurements for this PC's class, and whether they were asked for.
    pub gfx_shot: Option<crate::graphics::Preset>,
    pub insight: Option<crate::graphics::Insight>,
    pub insight_asked: bool,
    /// `--scroll <px>` (screenshots): the scrolling pages drawn scrolled that far.
    pub shot_scroll: Option<f32>,
}

fn texture(ctx: &egui::Context, name: &str, bytes: &[u8], max_w: u32) -> Option<egui::TextureHandle> {
    image_texture(ctx, name, image::load_from_memory(bytes).ok()?, max_w)
}

fn image_texture(ctx: &egui::Context, name: &str, img: image::DynamicImage, max_w: u32) -> Option<egui::TextureHandle> {
    let img = if img.width() > max_w { img.resize(max_w, max_w * img.height() / img.width(), image::imageops::FilterType::Triangle) } else { img };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()), egui::TextureOptions::LINEAR))
}

pub const SPLASH_PNG: &[u8] = include_bytes!("../assets/resource_splash.png");
pub const COVER_PNG: &[u8] = include_bytes!("../assets/resource_480.png");
pub const LOGO_PNG: &[u8] = include_bytes!("../assets/resource_150.png");

/// The settings at start: the launcher's own, else the earlier PowerShell launcher's (launcher-sp.json)
/// imported, else new ones (the
/// game folder VILauncher knows; the rest from the recommendation once the PC is read).
pub fn initial_config() -> (Config, bool) {
    if let Some(c) = config::load(&paths::config_path()) {
        paths::set_storage(&c.storage_dir);
        return (c, false);
    }
    if let Some(c) = config::import_launcher_sp(&paths::launcher_sp_config()) {
        return (c, false);
    }
    (Config { game_dir: paths::vilauncher_game_dir(), ..Config::default() }, true)
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> App {
        // --screenshot shows every page in its final state, not halfway through a fade
        if std::env::args().any(|a| a == "--screenshot") {
            crate::theme::freeze_motion();
        }
        crate::theme::install(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let (tx, rx) = channel();
        let (cfg, fresh) = initial_config();
        let install = paths::find_install(&cfg.repo_dir);
        let repo = install.as_ref().and_then(|i| i.repo().map(Path::to_path_buf));
        let ctx = &cc.egui_ctx;
        let splash = image::load_from_memory(SPLASH_PNG).ok();
        let backdrop = splash.as_ref().map(|img| ctx.load_texture("backdrop", crate::theme::glass::backdrop(img), egui::TextureOptions::LINEAR));
        let art = Art { backdrop, cover: texture(ctx, "cover", COVER_PNG, 480), logo: texture(ctx, "logo", LOGO_PNG, 150) };
        let args: Vec<String> = std::env::args().collect();
        let opt = |name: &str| arg_value(&args, name);
        let binds = crate::keys::defaults();
        let mut app = App {
            page: if cfg.wizard_done { Page::Play } else { Page::Wizard },
            game_edit: cfg.game_dir.clone(),
            repo_edit: repo.as_ref().map(|r| r.display().to_string()).unwrap_or_else(|| cfg.repo_dir.clone()),
            sl_edit: cfg.streamline_dir.clone(),
            cfg,
            repo,
            install,
            runtime_version: None,
            hw: None,
            rec: None,
            detecting: false,
            running: None,
            live_fps: None,
            fps_at: Instant::now(),
            report_after_fps: Vec::new(),
            prep_marks: false,
            prep_skipped: false,
            history: history::load(&paths::history_path()),
            restart_watch: None,
            job: None,
            job_log: VecDeque::new(),
            prep: Default::default(),
            job_result: None,
            commands: Vec::new(),
            commands_for: None,
            update: None,
            update_busy: false,
            update_last: None,
            modal: None,
            close_queue: VecDeque::new(),
            status: (String::new(), Level::Ok),
            backups: saves::list(&paths::backups_dir()),
            saves_note: String::new(),
            saves_busy: false,
            storage_busy: false,
            storage_note: String::new(),
            pf_drive: String::new(),
            pf_gb: 0,
            pf_busy: false,
            pf_note: String::new(),
            report_note: String::new(),
            report_busy: false,
            tx,
            rx,
            art,
            wizard_step: 0,
            play_tab: 0,
            search: None,
            found_games: Vec::new(),
            live_at: Instant::now(),
            minimized: false,
            shot: opt("--screenshot").map(|p| (p, 0)),
            binds_saved: binds.clone(),
            binds,
            binds_error: None,
            binds_note: (String::new(), Level::Ok),
            capture: None,
            last_page: None,
            adv_search: String::new(),
            adv_open: Default::default(),
            adv_full: Default::default(),
            adv_edit: Default::default(),
            adv_base: std::cell::RefCell::new(None),
            ai_busy: false,
            ai_result: None,
            ai_preview: None,
            ai_show_preview: false,
            ai_preview_busy: false,
            ai_key_edit: String::new(),
            ai_note: (String::new(), Level::Ok),
            ai_ask_pending: false,
            ai_auto: false,
            ai_auto_card: false,
            ai_applied: None,
            pads: Vec::new(),
            pads_at: None,
            pad_sel: 0,
            pads_seen: Vec::new(),
            pad_maps: crate::pad::parse_file(&std::fs::read_to_string(paths::pad_mappings_path()).unwrap_or_default()),
            pad_wizard: None,
            toast: None,
            pad_note: (String::new(), Level::Ok),
            pad_preview: crate::pad::Kind::Generic,
            pad_demo: false,
            pad_scroll: false,
            pads_fixed: false,
            report_preview: None,
            sessions_note: (String::new(), Level::Ok),
            setup_queue: Default::default(),
            setup_after: None,
            prereqs: None,
            prereqs_busy: false,
            upscaler: None,
            upscaler_busy: false,
            source_edit: crate::setup::default_source_dir().display().to_string(),
            use_source: false,
            build_done: 0,
            build_total: 0,
            setup_note: (String::new(), Level::Ok),
            checks_cache: std::cell::RefCell::new(None),
            gfx_shot: opt("--gfx-preset").and_then(|p| crate::graphics::Preset::from_name(&p)),
            insight: None,
            insight_asked: false,
            shot_scroll: opt("--scroll").and_then(|v| v.parse().ok()),
        };
        if fresh {
            // marks the settings as not yet decided: the recommendation fills them in
            app.cfg.saved_at = None;
        }
        // A game started by the F1 menu or another launcher is followed too (looked for before
        // this launcher runs `victory.exe --help` itself, which would look like a game). Not in
        // a screenshot run, which must leave the history alone.
        if app.shot.is_none() {
            if let Some(pid) = hw::game_running().into_iter().next() {
                app.attach(pid, launch::newest_log_since(SystemTime::UNIX_EPOCH), false);
            }
        }
        app.detect();
        app.ask_commands();
        if app.cfg.check_updates && app.shot.is_none() {
            if app.update_due() {
                app.check_update();
            } else if let Some((tag, url)) = app.cfg.update_release.clone().filter(|(t, _)| update::newer(t, VERSION)) {
                // asked GitHub less than a day ago: the release it found still shows at the top
                app.update = Some(Ok(update::Info { release: Some((tag, url)), ..Default::default() }));
            }
        }
        if let Some(p) = opt("--page").and_then(|p| Page::from_name(&p)) {
            app.page = p;
        }
        // `--tab overview|pc|history` (or 0, 1, 2): the tab on Jogar, for screenshots
        if let Some(t) = opt("--tab") {
            app.play_tab = match t.to_ascii_lowercase().as_str() {
                "pc" | "seu-pc" | "1" => 1,
                "history" | "historico" | "2" => 2,
                _ => 0,
            };
        }
        if let Some(n) = opt("--wizard").and_then(|n| n.parse().ok()) {
            app.page = Page::Wizard;
            app.wizard_step = n;
        }
        if let Some(q) = opt("--search") {
            app.adv_search = q;
        }
        if app.cfg.install_id.is_empty() && app.shot.is_none() {
            app.cfg.install_id = crate::ai::new_install_id();
            let _ = config::save(&paths::config_path(), &app.cfg);
        }
        app.ai_show_preview = args.iter().any(|a| a == "--ai-preview");
        // the language: --lang, else the saved one, else Windows' (saved on the first start)
        let lang = opt("--lang").and_then(|l| crate::i18n::Lang::from_code(&l)).or_else(|| crate::i18n::Lang::from_code(&app.cfg.lang)).unwrap_or_else(crate::i18n::Lang::from_windows);
        crate::i18n::set(lang);
        // after the language: the demo pads' names are translated
        let preview = opt("--pad-preview");
        app.pad_demo = args.iter().any(|a| a == "--pad-demo");
        app.pad_scroll = args.iter().any(|a| a == "--pad-scroll");
        if preview.is_some() || app.pad_demo {
            app.pads_fixed = true;
            app.pad_preview = match preview.as_deref().map(str::to_ascii_lowercase).as_deref() {
                Some("xbox") => crate::pad::Kind::Xbox,
                Some("playstation" | "ps" | "ps5") => crate::pad::Kind::PlayStation,
                _ => crate::pad::Kind::Generic,
            };
            if app.pad_demo {
                app.pads = crate::pad::Pad::demos();
                app.pad_sel = app.pads.iter().position(|p| p.kind == app.pad_preview).unwrap_or(0);
                // `--pad-wizard N`: the mapping wizard on that pad, at step N
                if let Some(n) = opt("--pad-wizard").and_then(|n| n.parse::<usize>().ok()) {
                    let p = app.pads[app.pad_sel].clone();
                    app.wizard_start(p);
                    if let Some(w) = &mut app.pad_wizard {
                        w.step = n.min(crate::pad::STEPS.len());
                    }
                }
            }
        }
        app.use_source = args.iter().any(|a| a == "--setup-source");
        if app.cfg.lang.is_empty() && app.shot.is_none() {
            app.cfg.lang = lang.code().into();
            let _ = config::save(&paths::config_path(), &app.cfg);
        }
        app.keys_reload();
        // reports kept from earlier runs go now (only when the player agreed)
        if app.cfg.share_sessions && app.shot.is_none() {
            let server = app.ai_server();
            if !server.is_empty() {
                std::thread::spawn(move || {
                    crate::sessions::flush(&server, &crate::sessions::outbox_dir());
                });
            }
        }
        app
    }

    // ------------------------------------------------------------------ settings

    pub fn save(&mut self) {
        self.recheck();
        let _ = config::save(&paths::config_path(), &self.cfg);
    }

    /// Saves the choices as decided now (the F1 menu's older file no longer stands in).
    pub fn save_choices(&mut self) {
        self.cfg.saved_at = Some(config::now_unix());
        self.save();
    }

    pub fn exe(&self) -> Option<PathBuf> {
        self.install.as_ref().map(|i| i.victory_exe(&self.cfg.build))
    }

    pub fn exe_present(&self) -> bool {
        self.exe().is_some_and(|e| e.is_file())
    }

    /// The paths part of the detection and the recommendation, again (a folder changed).
    pub fn refresh_paths(&mut self) {
        self.recheck();
        let install = self.install.clone();
        if let Some(hw) = &mut self.hw {
            hw.paths = hw::paths_info(install.as_ref(), &self.cfg.game_dir, &self.cfg.streamline_dir);
            self.rec = Some(rules::recommend(hw));
        }
        self.ask_commands();
    }

    pub fn detect(&mut self) {
        if self.detecting {
            return;
        }
        self.detecting = true;
        let (install, game, sl, tx) = (self.install.clone(), self.cfg.game_dir.clone(), self.cfg.streamline_dir.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let hw = hw::detect(install.as_ref(), &game, &sl);
            let _ = tx.send(Msg::Detected(Box::new(hw)));
        });
    }

    /// Asks the chosen victory.exe which commands it has (once per exe and build time).
    pub fn ask_commands(&mut self) {
        let Some(exe) = self.exe().filter(|e| e.is_file()) else {
            self.commands.clear();
            self.commands_for = None;
            return;
        };
        if self.commands_for.as_ref() == Some(&exe) {
            return;
        }
        self.commands_for = Some(exe.clone());
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let c = jobs::victory_commands(&exe);
            let v = jobs::victory_version(&exe);
            let _ = tx.send(Msg::Commands(exe, c, v));
        });
    }

    pub fn has_command(&self, c: &str) -> bool {
        self.commands.iter().any(|x| x == c)
    }

    /// The preparation commands this victory.exe has (`preload`, `shaders`, `warm`).
    pub fn prep_commands(&self) -> Vec<&'static str> {
        ["preload", "shaders", "warm"].into_iter().filter(|c| self.has_command(c)).collect()
    }

    /// Time to ask GitHub again: a repository every hour (its commits; a few of GitHub's 60
    /// requests an hour), a release folder once an hour too (kept across starts).
    pub fn update_due(&self) -> bool {
        // A release folder once asked at most once a day: a release published after that ask
        // went unnoticed for up to a day (0.2.1 did not see 0.2.2). One request an hour is still
        // far under GitHub's 60, and carries nothing about the PC.
        if self.install.as_ref().is_some_and(|i| i.portable()) {
            config::now_unix().saturating_sub(self.cfg.update_checked_at) >= 3600
        } else {
            self.update_last.is_none_or(|t| t.elapsed() >= Duration::from_secs(3600))
        }
    }

    pub fn check_update(&mut self) {
        self.update_busy = true;
        self.update_last = Some(Instant::now());
        if self.install.as_ref().is_some_and(|i| i.portable()) {
            self.cfg.update_checked_at = config::now_unix();
            let _ = config::save(&paths::config_path(), &self.cfg);
        }
        let head = self.repo.as_deref().and_then(update::local_head);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Update(update::check(head)));
        });
    }

    // ------------------------------------------------------------------ advanced

    /// What a start would set now without the overrides, and the F1 menu's file (cached 1 s).
    pub fn adv_base(&self) -> (crate::env::Vars, crate::env::Vars) {
        if let Some((at, set, menu)) = &*self.adv_base.borrow() {
            if at.elapsed() < Duration::from_secs(1) {
                return (set.clone(), menu.clone());
            }
        }
        let (set, menu) = match &self.install {
            Some(install) => {
                let mut cfg = self.cfg.clone();
                cfg.overrides.clear();
                let (_, _, set, _) = launch::plan(&cfg, install);
                (set, crate::env::read_menu(&install.menu_file()).0)
            }
            None => Default::default(),
        };
        *self.adv_base.borrow_mut() = Some((Instant::now(), set.clone(), menu.clone()));
        (set, menu)
    }

    /// Sets (Some) or clears (None) one override and saves.
    pub fn set_override(&mut self, name: &str, value: Option<String>) {
        match value {
            Some(v) => {
                self.cfg.overrides.insert(name.to_string(), v);
            }
            None => {
                self.cfg.overrides.remove(name);
                self.adv_edit.remove(name);
            }
        }
        *self.adv_base.borrow_mut() = None;
        self.save();
    }

    pub fn export_preset(&mut self) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let d = rfd::FileDialog::new().set_title(t!("Exportar variáveis (preset)", "Export variables (preset)")).add_filter(t!("Texto", "Text"), &["txt"]).set_file_name("project-alpha-variaveis.txt");
            let _ = tx.send(Msg::PresetSave(d.save_file()));
        });
    }

    pub fn import_preset(&mut self) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let d = rfd::FileDialog::new().set_title(t!("Importar variáveis (preset)", "Import variables (preset)")).add_filter(t!("Texto", "Text"), &["txt"]);
            let _ = tx.send(Msg::PresetOpen(d.pick_file()));
        });
    }

    // ------------------------------------------------------------------ AI

    /// The project's server: PROJECT_ALPHA_SERVER, else `server_url` from project-alpha.json,
    /// else the built-in one. Never shown in the UI.
    pub fn ai_server(&self) -> String {
        server_for(&self.cfg)
    }

    pub fn ai_key(&self) -> Option<String> {
        crate::ai::open_key(&self.cfg.api_key)
    }

    pub fn ai_ready(&self) -> bool {
        self.hw.is_some() && if self.cfg.ai_byok { self.ai_key().is_some() } else { !self.ai_server().is_empty() }
    }

    /// Builds what would be sent (reads the last runs' logs for their budget lines) off the UI
    /// thread.
    pub fn ai_build_preview(&mut self) {
        let Some(hw) = self.hw.clone() else { return };
        if self.ai_preview_busy {
            return;
        }
        self.ai_preview_busy = true;
        let (cfg, hist, tx) = (self.cfg.clone(), self.history.clone(), self.tx.clone());
        let mut folders: Vec<(String, &'static str)> = vec![(cfg.game_dir.clone(), "<jogo>")];
        if let Some(i) = &self.install {
            folders.push((i.dir().display().to_string(), "<repo>"));
        }
        let lang = crate::ai::lang_code(self.portuguese());
        std::thread::spawn(move || {
            let runs: Vec<(Run, Option<String>)> = hist
                .into_iter()
                .take(5)
                .map(|r| {
                    let b = if r.log.is_empty() { None } else { crate::ai::budget_line(&paths::logs_dir().join(format!("{}.err.log", r.log)), &folders) };
                    (r, b)
                })
                .collect();
            let body = crate::ai::request_body(&cfg.install_id, VERSION, lang, &hw, &cfg, &runs);
            let _ = tx.send(Msg::AiPreview(body));
        });
    }

    /// The UI language is Portuguese.
    pub fn portuguese(&self) -> bool {
        !crate::i18n::en()
    }

    /// Asks for a recommendation: the data is gathered again first (the settings may have
    /// changed since the preview, e.g. in the wizard), and sent as soon as it is ready.
    pub fn ai_ask(&mut self) {
        if self.ai_busy || self.hw.is_none() {
            return;
        }
        self.ai_busy = true;
        self.ai_ask_pending = true;
        self.ai_result = None;
        self.ai_note = (String::new(), Level::Ok);
        self.ai_build_preview();
    }

    /// Sends the gathered data (the preview's) to the server or to Anthropic.
    fn ai_send(&mut self, body: serde_json::Value) {
        let tx = self.tx.clone();
        let lang = crate::ai::lang_code(self.portuguese());
        if self.cfg.ai_byok {
            let Some(key) = self.ai_key() else {
                self.ai_busy = false;
                return;
            };
            let (model, fb) = (self.cfg.ai_model.clone(), self.cfg.ai_fallbacks);
            std::thread::spawn(move || {
                let _ = tx.send(Msg::Ai(crate::ai::ask_anthropic(&key, &model, fb, lang, &body)));
            });
        } else {
            let url = self.ai_server();
            std::thread::spawn(move || {
                let _ = tx.send(Msg::Ai(crate::ai::ask_server(&url, VERSION, &body)));
            });
        }
    }

    pub fn ai_save_key(&mut self, key: &str) {
        match crate::ai::seal_key(key) {
            Some(s) if !key.trim().is_empty() => {
                self.cfg.api_key = s;
                self.ai_key_edit.clear();
                self.save();
                self.ai_note = (t!("Chave salva, criptografada para este usuário do Windows (DPAPI).", "Key saved, encrypted for this Windows user (DPAPI).").into(), Level::Ok);
            }
            _ => self.ai_note = (t!("Não foi possível guardar a chave.", "The key could not be stored.").into(), Level::Bad),
        }
    }

    pub fn ai_test_key(&mut self) {
        let Some(key) = self.ai_key() else { return };
        let (model, tx) = (self.cfg.ai_model.clone(), self.tx.clone());
        self.ai_note = (t!("Testando a chave...", "Testing the key...").into(), Level::Warn);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::AiKeyTest(crate::ai::test_key(&key, &model)));
        });
    }

    /// What the automatic recommendation was last asked for: the card, its driver, this version.
    pub fn ai_auto_key(&self) -> Option<String> {
        let hw = self.hw.as_ref()?;
        Some(format!("{}|{}|{}", hw.gpu.name, hw.gpu.driver, VERSION))
    }

    /// Asks the project's server by itself once per card, driver and launcher version, like the
    /// NVIDIA App's optimal settings. Not with the player's own key (that costs them), not before
    /// the wizard (it has its own AI step), not in screenshots or headless runs.
    pub fn ai_auto_maybe(&mut self) {
        if self.shot.is_some() || self.cfg.ai_byok || !self.cfg.wizard_done || self.ai_busy || self.ai_server().is_empty() {
            return;
        }
        let Some(k) = self.ai_auto_key() else { return };
        if self.cfg.ai_auto_for == k {
            return;
        }
        self.ai_auto_card = true;
        self.ai_ask();
    }

    /// The ticked items of the last answer applied (one save).
    pub fn ai_apply(&mut self, all: bool) {
        let Some(Ok(r)) = &mut self.ai_result else { return };
        if all {
            r.items.iter_mut().for_each(|i| i.checked = true);
        }
        let n = r.items.iter().filter(|i| i.checked).count();
        let items = r.items.clone();
        self.ai_apply_items(&items);
        self.ai_result = None;
        self.set_status(tf!("{n} mudança(s) da IA aplicada(s).", "{n} AI change(s) applied."), Level::Ok);
    }

    /// The wizard's way: the answer's ticked items (the ones within this PC's rules; risky and
    /// experimental ones arrive unticked) applied right away, kept for the summary and undo.
    pub fn ai_auto_apply(&mut self) {
        let Some(Ok(r)) = self.ai_result.take() else { return };
        let n = r.items.iter().filter(|i| i.checked).count();
        self.ai_apply_items(&r.items);
        self.ai_applied = Some(r);
        self.set_status(tf!("A IA configurou {n} item(ns).", "The AI set {n} item(s)."), Level::Ok);
    }

    /// Puts back the values the automatic answer changed.
    pub fn ai_undo(&mut self) {
        let Some(r) = self.ai_applied.take() else { return };
        let back: Vec<crate::ai::Item> = r.items.iter().filter(|i| i.checked).map(|i| crate::ai::Item { proposed: i.current.clone(), ..i.clone() }).collect();
        self.ai_apply_items(&back);
        self.set_status(t!("Configurações da IA desfeitas.", "The AI's settings were undone."), Level::Ok);
    }

    fn ai_apply_items(&mut self, items: &[crate::ai::Item]) {
        let mnk_before = self.cfg.mnk;
        crate::ai::apply(items, &mut self.cfg);
        if self.cfg.mnk && !mnk_before {
            let _ = crate::keys::ensure_file(&paths::mnk_bindings_path());
        }
        *self.adv_base.borrow_mut() = None;
        self.save_choices();
        self.refresh_paths();
        self.ai_preview = None;
    }

    // ------------------------------------------------------------------ installation

    /// The GPU files this PC wants, and whether each is there.
    pub fn gpu_needs(&self) -> Vec<crate::setup::Need> {
        let Some(hw) = &self.hw else { return Vec::new() };
        let exe_dir = self.exe().and_then(|e| e.parent().map(Path::to_path_buf));
        let dlss = paths::find_streamline(&self.cfg.streamline_dir, self.repo.as_deref()).is_some();
        let fsr = crate::setup::fsr_present(exe_dir.as_deref());
        let d3d12 = exe_dir.as_ref().is_some_and(|d| d.join("D3D12").join("D3D12Core.dll").is_file());
        crate::setup::needs(hw, dlss, fsr, d3d12)
    }

    /// The missing GPU files victory.exe can fetch (it must list the command).
    pub fn gpu_missing(&self) -> Vec<crate::setup::Piece> {
        self.gpu_needs().into_iter().filter(|n| !n.present && self.has_command(n.piece.cmd())).map(|n| n.piece).collect()
    }

    /// "Instalar tudo que falta": asks first (what, from where, how big).
    pub fn ask_install_missing(&mut self) {
        let missing = self.gpu_missing();
        if missing.is_empty() {
            return;
        }
        let list: Vec<String> = missing.iter().map(|p| format!("• {} — {} (~{} MB)", p.title(), p.source(), p.size_mb())).collect();
        let total: u32 = missing.iter().map(|p| p.size_mb()).sum();
        let body = tf!(
            "O victory.exe vai baixar das fontes oficiais:\n{}\n\nTotal ~{total} MB. Cada um fica sob a licença do seu fabricante.",
            "victory.exe will download from the official sources:\n{}\n\nAbout {total} MB in all. Each stays under its maker's licence.",
            list.join("\n")
        );
        self.confirm(t!("Instalar o que falta", "Install what is missing"), &body, t!("Instalar", "Install"), Action::InstallMissing);
    }

    fn install_missing(&mut self) {
        let Some(exe) = self.exe().filter(|e| e.is_file()) else { return };
        let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
        for p in self.gpu_missing() {
            if p == crate::setup::Piece::D3d12 && !paths::writable(&dir) {
                self.info(t!("Pasta protegida", "Protected folder"), &tf!("A pasta {} não aceita arquivos novos (por exemplo, dentro de Arquivos de Programas). Mova a pasta do Project Alpha para outro lugar e tente de novo.", "The folder {} does not accept new files (for example, inside Program Files). Move the Project Alpha folder elsewhere and try again.", dir.display()));
                continue;
            }
            self.setup_queue.push_back(Step { kind: p.job(), title: format!("{} ({})", p.title(), p.cmd()), program: exe.clone(), args: vec![p.cmd().into()], cwd: dir.clone(), env: Vec::new(), clear_victory: true });
        }
        self.setup_after = Some(After::VerifyGpu);
        self.next_step();
    }

    /// Starts the next queued step (when no task runs).
    pub fn next_step(&mut self) {
        if self.job.is_some() {
            return;
        }
        if let Some(s) = self.setup_queue.pop_front() {
            if s.kind == jobs::Kind::Build {
                self.build_done = 0;
                self.build_total = crate::setup::lock_packages(&s.cwd);
            }
            self.run_job(s.kind, s.title, s.program, s.args, s.cwd, s.env, s.clear_victory);
        }
    }

    /// After the queue: the follow-up when everything went well.
    fn queue_ended(&mut self, ok: bool) {
        if !ok {
            self.setup_queue.clear();
            if let Some(After::UseRepo(_)) = self.setup_after {
                if crate::setup::pull_blocked(&self.job_log.iter().cloned().collect::<Vec<_>>()) {
                    self.setup_note = (t!("O git pull parou: há mudanças locais no código-fonte que ele sobrescreveria. Nada foi descartado; resolva-as (commit ou stash) e tente de novo.", "git pull stopped: there are local changes in the source it would overwrite. Nothing was discarded; sort them out (commit or stash) and try again.").into(), Level::Warn);
                }
            }
            self.setup_after = None;
            return;
        }
        if !self.setup_queue.is_empty() {
            self.next_step();
            return;
        }
        match self.setup_after.take() {
            Some(After::VerifyGpu) => self.verify_gpu(),
            Some(After::Recheck) => self.check_prereqs(),
            Some(After::UseRepo(dir)) => {
                self.cfg.repo_dir = dir.display().to_string();
                self.repo = Some(dir.clone());
                self.repo_edit = dir.display().to_string();
                self.install = Some(paths::Install::Repo(dir.clone()));
                self.save();
                self.refresh_paths();
                let commit = crate::update::local_head(&dir).map(|(_, s)| s.chars().take(12).collect::<String>()).unwrap_or_default();
                self.setup_note = (tf!("Compilado no commit {commit}. O launcher agora usa o código-fonte em {}.", "Built at commit {commit}. The launcher now uses the source in {}.", dir.display()), Level::Ok);
            }
            None => {}
        }
    }

    /// The GPU files again, and `victory.exe upscaler-check` on an NVIDIA card with DLSS there.
    pub fn verify_gpu(&mut self) {
        self.recheck();
        self.refresh_paths();
        let dlss = self.gpu_needs().iter().any(|n| n.piece == crate::setup::Piece::Dlss && n.present);
        let Some(exe) = self.exe().filter(|e| e.is_file()) else { return };
        if !dlss || !self.has_command("upscaler-check") || self.upscaler_busy {
            return;
        }
        self.upscaler_busy = true;
        let sl = paths::find_streamline(&self.cfg.streamline_dir, self.repo.as_deref());
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            use std::process::{Command, Stdio};
            let mut cmd = Command::new(&exe);
            cmd.arg("upscaler-check").stdin(Stdio::null());
            if let Some(d) = sl {
                cmd.env("VICTORY_STREAMLINE_DIR", d);
            }
            win::quiet(&mut cmd);
            let out = cmd.output().map(|o| String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr)).unwrap_or_else(|e| e.to_string());
            let _ = tx.send(Msg::Upscaler(crate::exitreason::strip_ansi(&out)));
        });
    }

    pub fn check_prereqs(&mut self) {
        if self.prereqs_busy {
            return;
        }
        self.prereqs_busy = true;
        let (tx, dir) = (self.tx.clone(), PathBuf::from(self.source_edit.trim()));
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Prereqs(crate::setup::check(&dir)));
        });
    }

    /// Installs a prerequisite: with winget after showing what it accepts, else the official page.
    pub fn install_tool(&mut self, id: &str) {
        let Some(t) = self.prereqs.as_ref().and_then(|p| p.tool(id)).cloned() else { return };
        let winget = self.prereqs.as_ref().and_then(|p| p.winget.clone());
        match (t.winget, winget) {
            (Some(pkg), Some(_)) => {
                let cmd = format!("winget {}", crate::setup::winget_args(pkg, true).iter().map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.clone() }).collect::<Vec<_>>().join(" "));
                let body = tf!(
                    "Roda:\n{cmd}\n\nO winget baixa o instalador oficial ({}); o próprio instalador pode pedir permissão de administrador (UAC). As opções --accept-source-agreements e --accept-package-agreements aceitam os termos da fonte do winget e a licença do pacote: clicar em Instalar é aceitá-los.",
                    "Runs:\n{cmd}\n\nwinget downloads the official installer ({}); the installer itself may ask for administrator permission (UAC). The --accept-source-agreements and --accept-package-agreements options accept the winget source's terms and the package's licence: clicking Install accepts them.",
                    t.page
                );
                self.confirm(&tf!("Instalar {}", "Install {}", t.name), &body, t!("Instalar", "Install"), Action::Winget(pkg.to_string()));
            }
            _ => paths::open_url(t.page),
        }
    }

    fn winget(&mut self, pkg: &str) {
        let path = crate::setup::fresh_path();
        let Some(w) = crate::setup::which("winget", &path, &[]) else { return };
        self.setup_queue.push_back(Step { kind: jobs::Kind::Install, title: tf!("Instalando {pkg}", "Installing {pkg}"), program: w, args: crate::setup::winget_args(pkg, true), cwd: std::env::temp_dir(), env: vec![("PATH".into(), path)], clear_victory: false });
        self.setup_after = Some(After::Recheck);
        self.next_step();
    }

    /// Gets the source into the folder (git clone, or GitHub's zip without Git) and builds it.
    pub fn get_source(&mut self) {
        let dir = PathBuf::from(self.source_edit.trim());
        if dir.as_os_str().is_empty() {
            return;
        }
        if dir.join("Cargo.toml").is_file() {
            self.build_source(&dir);
            return;
        }
        let path = crate::setup::fresh_path();
        match crate::setup::which("git", &path, &[]) {
            Some(git) => {
                let parent = dir.parent().map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir);
                let _ = std::fs::create_dir_all(&parent);
                self.setup_queue.push_back(Step { kind: jobs::Kind::Git, title: t!("Baixando o código-fonte (git clone)", "Getting the source (git clone)").into(), program: git, args: vec!["clone".into(), "--depth".into(), "1".into(), crate::setup::REPO_GIT.into(), dir.display().to_string()], cwd: parent, env: vec![("PATH".into(), path)], clear_victory: false });
                self.push_build(&dir);
                self.next_step();
            }
            None => {
                self.setup_note = (t!("Baixando o .zip do código-fonte do GitHub...", "Downloading the source .zip from GitHub...").into(), Level::Warn);
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let r = crate::setup::download_source(&dir);
                    let _ = tx.send(Msg::SourceZip(r, dir));
                });
            }
        }
    }

    fn push_build(&mut self, dir: &Path) {
        let path = crate::setup::fresh_path();
        let extra: Vec<PathBuf> = std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(".cargo").join("bin")).into_iter().collect();
        let Some(cargo) = crate::setup::which("cargo", &path, &extra) else {
            self.setup_note = (t!("Cargo não encontrado: instale o Rust primeiro.", "Cargo not found: install Rust first.").into(), Level::Bad);
            return;
        };
        self.setup_queue.push_back(Step {
            kind: jobs::Kind::Build,
            title: t!("Compilando o victory.exe (cargo build --release)", "Building victory.exe (cargo build --release)").into(),
            program: cargo,
            args: ["build", "--release", "-p", "victory", "--locked"].map(String::from).to_vec(),
            cwd: dir.to_path_buf(),
            env: vec![("PATH".into(), path)],
            clear_victory: false,
        });
        self.setup_after = Some(After::UseRepo(dir.to_path_buf()));
    }

    pub fn build_source(&mut self, dir: &Path) {
        self.push_build(dir);
        self.next_step();
    }

    /// "Atualizar código-fonte": git pull --ff-only, then the build (never a reset).
    pub fn update_source(&mut self) {
        let Some(dir) = self.repo.clone() else { return };
        let path = crate::setup::fresh_path();
        let Some(git) = crate::setup::which("git", &path, &[]) else {
            self.setup_note = (t!("Git não encontrado: instale-o para atualizar.", "Git not found: install it to update.").into(), Level::Bad);
            return;
        };
        self.setup_queue.push_back(Step { kind: jobs::Kind::Git, title: t!("Atualizando o código-fonte (git pull --ff-only)", "Updating the source (git pull --ff-only)").into(), program: git, args: vec!["pull".into(), "--ff-only".into()], cwd: dir.clone(), env: vec![("PATH".into(), path)], clear_victory: false });
        self.push_build(&dir);
        self.next_step();
    }

    // ------------------------------------------------------------------ session reports

    /// The report of a run, scrubbed (needs the detection; reads the run's log).
    fn session_report(&self, run: &Run) -> Option<serde_json::Value> {
        let hw = self.hw.as_ref()?;
        let log = if run.log.is_empty() { String::new() } else { std::fs::read_to_string(paths::logs_dir().join(format!("{}.err.log", run.log))).unwrap_or_default() };
        let s = crate::sessions::Scrub::from_env(&self.cfg.game_dir);
        let commit = crate::sessions::runtime_commit(&log, self.repo.as_deref(), self.runtime_version.as_deref());
        Some(crate::sessions::report(&self.cfg.install_id, hw, &self.cfg, run, &log, &s, &commit))
    }

    /// "Ver o que será enviado": the last run's report.
    pub fn sessions_preview(&mut self) {
        self.report_preview = Some(match self.history.first().cloned().and_then(|r| self.session_report(&r)) {
            Some(v) => serde_json::to_string_pretty(&v).unwrap_or_default(),
            None => t!("Nenhuma sessão ainda (ou o hardware ainda está sendo lido).", "No session yet (or the hardware is still being read).").into(),
        });
    }

    /// After a run this launcher started or followed: sent off the UI thread when allowed, kept
    /// in the outbox when it cannot go.
    fn send_session(&self, run: &Run) {
        if !self.cfg.share_sessions || self.shot.is_some() {
            return;
        }
        let Some(report) = self.session_report(run) else { return };
        let server = self.ai_server();
        std::thread::spawn(move || {
            let gz = crate::sessions::gzip(report.to_string().as_bytes());
            let dir = crate::sessions::outbox_dir();
            match if server.is_empty() { Err(crate::sessions::SendError::Later(String::new())) } else { crate::sessions::send(&server, &gz) } {
                Ok(_) => {
                    crate::sessions::flush(&server, &dir);
                }
                // 429, 5xx, no connection: kept for the next start
                Err(crate::sessions::SendError::Later(_)) => {
                    let _ = crate::sessions::keep(&dir, &gz);
                }
                // refused for good (422 ...): retrying will not help
                Err(crate::sessions::SendError::Refused(e)) => eprintln!("session report refused: {e}"),
            }
        });
    }

    /// The consent switch: off also deletes what waits in the outbox.
    pub fn set_share_sessions(&mut self, on: bool) {
        self.cfg.share_sessions = on;
        if !on {
            crate::sessions::clear_outbox(&crate::sessions::outbox_dir());
        }
        self.save();
    }

    /// "Apagar meus dados": asks the server to delete this install's reports.
    pub fn sessions_delete(&mut self) {
        let (server, id, tx) = (self.ai_server(), self.cfg.install_id.clone(), self.tx.clone());
        crate::sessions::clear_outbox(&crate::sessions::outbox_dir());
        self.sessions_note = (t!("Pedindo ao servidor para apagar...", "Asking the server to delete...").into(), Level::Warn);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::SessionsDeleted(crate::sessions::delete_mine(&server, &id)));
        });
    }

    // ------------------------------------------------------------------ controllers

    /// Looks at the connected pads once a second; a generic pad not seen before (and not
    /// mapped) gets a notice with a way to the wizard.
    pub fn pads_poll(&mut self) {
        if self.pads_fixed || self.pads_at.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return;
        }
        let first = self.pads_at.is_none();
        self.pads_at = Some(Instant::now());
        self.pads = crate::pad::scan();
        for p in self.pads.iter().filter(|p| p.kind == crate::pad::Kind::Generic) {
            let key = (p.vendor, p.product);
            if !self.pads_seen.contains(&key) {
                self.pads_seen.push(key);
                let mapped = self.pad_maps.iter().any(|m| (m.vendor, m.product) == key);
                if !first && !mapped {
                    self.toast = Some((tf!("Controle genérico conectado: {}", "Generic controller connected: {}", p.name), Instant::now(), true));
                }
            }
        }
        if self.pad_sel >= self.pads.len() {
            self.pad_sel = 0;
        }
    }

    pub fn pad_mapped(&self, p: &crate::pad::Pad) -> Option<&crate::pad::Mapping> {
        self.pad_maps.iter().find(|m| (m.vendor, m.product) == (p.vendor, p.product))
    }

    /// The live state of a pad for the diagram (its mapping, else the built-in layout).
    pub fn pad_state(&self, p: &crate::pad::Pad) -> Option<(crate::pad::State, Option<crate::pad::Info>)> {
        match p.from {
            crate::pad::Source::XInput(slot) => crate::pad::xinput(slot).map(|s| (s, None)),
            crate::pad::Source::WinMM(joy) => {
                let info = crate::pad::info(joy)?;
                let s = match self.pad_mapped(p) {
                    Some(m) => crate::pad::by_mapping(m, &info, &p.caps),
                    None if p.kind == crate::pad::Kind::PlayStation => crate::pad::by_layout(&info, &p.caps, "sony"),
                    None => crate::pad::by_layout(&info, &p.caps, &self.cfg.pad_layout),
                };
                Some((s, Some(info)))
            }
        }
    }

    pub fn wizard_start(&mut self, pad: crate::pad::Pad) {
        self.pad_note = (String::new(), Level::Ok);
        self.pad_wizard = Some(PadWizard { pad, step: 0, rest: None, got: Vec::new(), settle: false });
        self.page = Page::Pad;
    }

    /// One frame of the wizard: waits for the pad at rest, then for the step's input.
    pub fn wizard_poll(&mut self, ctx: &egui::Context) {
        let Some(w) = &mut self.pad_wizard else { return };
        ctx.request_repaint();
        let crate::pad::Source::WinMM(joy) = w.pad.from else { return };
        let Some(now) = crate::pad::info(joy) else { return };
        if w.step >= crate::pad::STEPS.len() {
            return;
        }
        let quiet = |a: &crate::pad::Info, b: &crate::pad::Info| a.buttons == b.buttons && a.pov == b.pov;
        match w.rest {
            None => w.rest = Some(now),
            Some(rest) if w.settle => {
                // the pad back where it rested (buttons let go, hat centred, the axis home)
                let target = crate::pad::STEPS[w.step];
                if quiet(&rest, &now) && crate::pad::detect(target, &rest, &now, &w.pad.caps).is_none() {
                    w.settle = false;
                    w.rest = Some(now);
                }
            }
            Some(rest) => {
                let target = crate::pad::STEPS[w.step];
                if let Some(raw) = crate::pad::detect(target, &rest, &now, &w.pad.caps) {
                    w.got.retain(|(t, _)| t != target);
                    w.got.push((target.to_string(), raw));
                    w.step += 1;
                    w.settle = true;
                }
            }
        }
    }

    pub fn wizard_save(&mut self) {
        let Some(w) = self.pad_wizard.take() else { return };
        let line = crate::pad::mapping_line(w.pad.vendor, w.pad.product, &w.pad.name, &w.got);
        let path = paths::pad_mappings_path();
        match crate::pad::save_mapping(&path, w.pad.vendor, w.pad.product, &line) {
            Ok(()) => {
                self.pad_maps = crate::pad::parse_file(&std::fs::read_to_string(&path).unwrap_or_default());
                self.pad_note = (tf!("Mapeamento salvo em {} (vale no próximo início do jogo).", "Mapping saved to {} (applies at the next game start).", path.display()), Level::Ok);
                self.recheck();
            }
            Err(e) => self.pad_note = (tf!("Falha ao salvar: {e}", "Could not save: {e}"), Level::Bad),
        }
    }

    // ------------------------------------------------------------------ mouse and keyboard

    /// Reads the bindings file again (the defaults when there is none or it does not read).
    pub fn keys_reload(&mut self) {
        self.capture = None;
        match crate::keys::load(&paths::mnk_bindings_path()) {
            Ok(Some(b)) => {
                self.binds = b;
                self.binds_error = None;
            }
            Ok(None) => {
                self.binds = crate::keys::defaults();
                self.binds_error = None;
            }
            Err(e) => {
                self.binds = crate::keys::defaults();
                self.binds_error = Some(e);
            }
        }
        self.binds_saved = self.binds.clone();
    }

    pub fn keys_dirty(&self) -> bool {
        self.binds != self.binds_saved || self.binds_error.is_some()
    }

    pub fn keys_save(&mut self) {
        let path = paths::mnk_bindings_path();
        match crate::keys::save(&path, &self.binds) {
            Ok(()) => {
                self.binds_saved = self.binds.clone();
                self.binds_error = None;
                self.binds_note = (tf!("Salvo em {}. Vale no próximo início do jogo.", "Saved to {}. Applies at the next game start.", path.display()), Level::Ok);
            }
            Err(e) => self.binds_note = (tf!("Falha ao salvar: {e}", "Could not save: {e}"), Level::Bad),
        }
    }

    pub fn keys_defaults(&mut self) {
        self.capture = None;
        self.binds = crate::keys::defaults();
        self.binds_note = (t!("Padrão restaurado na tela; clique em Salvar para gravar.", "Defaults restored on screen; click Save to write them.").into(), Level::Warn);
    }

    /// The "Jogar com teclado e mouse" switch: saved as a choice; the file made the first time.
    pub fn set_mnk(&mut self, on: bool) {
        self.cfg.mnk = on;
        if on {
            if let Err(e) = crate::keys::ensure_file(&paths::mnk_bindings_path()) {
                self.set_status(tf!("Não foi possível criar {}: {e}", "Could not create {}: {e}", paths::mnk_bindings_path().display()), Level::Bad);
            }
            if !self.keys_dirty() {
                self.keys_reload();
            }
        }
        self.save_choices();
        self.refresh_paths();
    }

    /// One frame of a key capture: the first key or mouse button that went down since it began.
    /// Esc (or a left click outside `zone`) cancels it; nothing counts while the window is not
    /// in front.
    pub fn capture_poll(&mut self, ctx: &egui::Context, zone: egui::Rect) {
        let Some(cap) = &mut self.capture else { return };
        ctx.request_repaint();
        if !ctx.input(|i| i.focused) {
            cap.was = win::keys_held();
            return;
        }
        let now = win::keys_held();
        let pressed = (1..255usize).find(|&vk| now[vk] && !cap.was[vk]).map(|vk| vk as u8);
        cap.was = now;
        let Some(vk) = pressed else { return };
        let control = cap.control;
        let over = ctx.input(|i| i.pointer.hover_pos()).is_some_and(|p| zone.contains(p));
        if vk == 0x1B || (vk == 1 && !over) {
            self.capture = None;
            return;
        }
        if !crate::keys::capturable(vk) {
            return;
        }
        if !self.binds.keys[control].contains(&vk) {
            self.binds.keys[control].push(vk);
        }
        self.capture = None;
    }

    /// Switches the language now: the texts computed from it (the recommendation's reasons,
    /// the checks, what the AI page would send) are made again.
    pub fn set_lang(&mut self, lang: crate::i18n::Lang) {
        crate::i18n::set(lang);
        self.cfg.lang = lang.code().into();
        if let Some(hw) = &self.hw {
            self.rec = Some(rules::recommend(hw));
        }
        self.recheck();
        self.ai_preview = None;
        self.save();
    }

    /// Gráficos: what the server measured for this PC's class, from the cache (asked again in
    /// the background when it is older than 6 h; never in a screenshot run). Once per run.
    pub fn insight_ask(&mut self) {
        let Some(hw) = &self.hw else { return };
        if self.insight_asked {
            return;
        }
        self.insight_asked = true;
        let server = self.ai_server();
        if server.is_empty() {
            return;
        }
        let url = crate::graphics::insights_url(&server, hw);
        let cached = crate::graphics::read_cache(&crate::graphics::cache_path(), &url, config::now_unix());
        let fresh = cached.as_ref().is_some_and(|(_, fresh)| *fresh);
        if let Some((body, _)) = cached {
            self.insight = crate::graphics::parse_insight(&body);
        }
        if fresh || self.shot.is_some() {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let body = crate::graphics::fetch(&url);
            let _ = tx.send(Msg::Insights(url, body));
        });
    }

    /// Gráficos: the page's choices changed (a preset or one item): saved for the next start.
    pub fn set_gfx(&mut self, g: &crate::graphics::Gfx) {
        g.apply(&mut self.cfg);
        self.save_choices();
    }

    pub fn restore_recommended(&mut self) {
        if let Some(rec) = self.rec.clone() {
            self.cfg.apply_recommendation(&rec);
            self.save_choices();
            self.set_status(t!("Configurações recomendadas restauradas.", "Recommended settings restored."), Level::Ok);
        }
    }

    pub fn set_status(&mut self, text: impl Into<String>, level: Level) {
        self.status = (text.into(), level);
    }

    pub fn pick(&mut self, what: Pick) {
        let tx = self.tx.clone();
        let start = match what {
            Pick::Game => self.game_edit.clone(),
            Pick::Repo => self.repo_edit.clone(),
            Pick::Streamline => self.sl_edit.clone(),
            Pick::Storage => paths::storage().map(|p| p.display().to_string()).unwrap_or_default(),
        };
        std::thread::spawn(move || {
            let title = match what {
                Pick::Game => t!("Pasta do jogo (com game_scarlett_master.exe)", "Game folder (with game_scarlett_master.exe)"),
                Pick::Repo => t!("Pasta do repositório (com Cargo.toml e apps\\victory)", "Repository folder (with Cargo.toml and apps\\victory)"),
                Pick::Streamline => t!("Pasta do Streamline (com sl.interposer.dll)", "Streamline folder (with sl.interposer.dll)"),
                Pick::Storage => t!("Para onde mover o cache, os saves e os logs (de preferência em outro disco)", "Where to move the cache, the saves and the logs (best on another drive)"),
            };
            let mut d = rfd::FileDialog::new().set_title(title);
            if Path::new(start.trim()).is_dir() {
                d = d.set_directory(start.trim());
            }
            let _ = tx.send(Msg::Picked(what, d.pick_folder()));
        });
    }

    /// A folder typed or picked.
    pub fn use_folder(&mut self, what: Pick, dir: PathBuf) {
        match what {
            Pick::Storage => self.ask_move_storage(dir),
            Pick::Game => match paths::normalize_game(&dir) {
                Some(found) => {
                    self.cfg.game_dir = found.display().to_string();
                    self.game_edit = self.cfg.game_dir.clone();
                    self.set_status(tf!("Pasta do jogo: {}", "Game folder: {}", self.cfg.game_dir), Level::Ok);
                }
                None => {
                    self.cfg.game_dir = dir.display().to_string();
                    self.game_edit = self.cfg.game_dir.clone();
                    self.set_status(tf!("Essa pasta não tem {}.", "That folder has no {}.", paths::GAME_EXE), Level::Bad);
                }
            },
            Pick::Repo => {
                if paths::is_repo(&dir) {
                    self.cfg.repo_dir = dir.display().to_string();
                    self.repo = Some(dir.clone());
                    self.install = Some(paths::Install::Repo(dir.clone()));
                    self.set_status(tf!("Repositório: {}", "Repository: {}", dir.display()), Level::Ok);
                } else {
                    self.set_status(t!("Essa pasta não é o repositório (precisa de Cargo.toml e apps\\victory).", "That folder is not the repository (it needs Cargo.toml and apps\\victory)."), Level::Bad);
                }
                self.repo_edit = dir.display().to_string();
            }
            Pick::Streamline => {
                self.cfg.streamline_dir = dir.display().to_string();
                self.sl_edit = self.cfg.streamline_dir.clone();
                if !paths::has_streamline(&dir) {
                    self.set_status(t!("Essa pasta não tem sl.interposer.dll.", "That folder has no sl.interposer.dll."), Level::Warn);
                }
            }
        }
        self.save();
        self.refresh_paths();
    }

    pub fn start_search(&mut self) {
        if self.search.is_some() {
            return;
        }
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.search = Some(cancel.clone());
        self.found_games.clear();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let starts = crate::search::starts(&crate::search::fixed_drives(), crate::search::home().as_deref());
            let ftx = tx.clone();
            crate::search::search(&starts, paths::GAME_EXE, Instant::now() + crate::search::LIMIT, &cancel, |p| {
                let _ = ftx.send(Msg::SearchFound(p));
            });
            let _ = tx.send(Msg::SearchEnded);
        });
    }

    // ------------------------------------------------------------------ checks

    pub fn checks(&self) -> Vec<Check> {
        if let Some((at, v)) = &*self.checks_cache.borrow() {
            if at.elapsed() < Duration::from_millis(1000) {
                return v.clone();
            }
        }
        let v = self.compute_checks();
        *self.checks_cache.borrow_mut() = Some((Instant::now(), v.clone()));
        v
    }

    /// Forget the cached checks (a setting, a folder or the detection changed).
    pub fn recheck(&self) {
        *self.checks_cache.borrow_mut() = None;
    }

    fn compute_checks(&self) -> Vec<Check> {
        let Some(hw) = &self.hw else { return Vec::new() };
        let repo = self.repo.as_deref();
        let exe = self.exe();
        let exe_dir = exe.as_ref().and_then(|e| e.parent().map(Path::to_path_buf));
        let choices = self.cfg.choices();
        checks::run(&checks::Inputs {
            hw,
            choices: &choices,
            repo_found: repo.is_some(),
            portable: self.install.as_ref().is_some_and(|i| i.portable()),
            exe_present: exe.as_ref().is_some_and(|e| e.is_file()),
            exe_path: exe.as_ref().map(|e| e.display().to_string()).unwrap_or_default(),
            d3d12_present: exe_dir.as_ref().is_some_and(|d| d.join("D3D12").join("D3D12Core.dll").is_file()),
            d3d12_sources: paths::d3d12_sources(repo, &self.cfg.build),
            d3d12_fetch: self.has_command("get-d3d12") || repo.is_some_and(|r| r.join("scripts").join("get-d3d12.ps1").is_file()),
            cargo: paths::cargo_exe().is_some(),
            dlss_script: repo.is_some_and(|r| r.join("scripts").join("get-nvidia-sdks.ps1").is_file()) || self.has_command("get-dlss"),
            streamline_present: paths::find_streamline(&self.cfg.streamline_dir, repo).is_some(),
        })
    }

    /// Refreshes free RAM, heavy apps and running games now and then (and before Play).
    pub fn refresh_live(&mut self, force: bool) {
        if force || self.live_at.elapsed() > Duration::from_secs(5) {
            self.live_at = Instant::now();
            if let Some(hw) = &mut self.hw {
                hw.refresh_live();
            }
            self.recheck();
        }
    }

    pub fn fix(&mut self, fix: &Fix) {
        match fix {
            Fix::None => {}
            Fix::PickGame => self.pick(Pick::Game),
            Fix::PickRepo => self.pick(Pick::Repo),
            Fix::Build => {
                let cmd = if self.cfg.build == "diag" { "cargo build --profile diag -p victory --features diagnostics --locked" } else { "cargo build --release -p victory --locked" };
                self.confirm(t!("Compilar o victory.exe", "Build victory.exe"), &tf!("Roda no repositório:\n{cmd}\n\nLeva alguns minutos e usa bastante CPU e RAM. Não jogue enquanto compila.", "Runs in the repository:\n{cmd}\n\nIt takes a few minutes and uses a lot of CPU and RAM. Do not play while it builds."), t!("Compilar", "Build"), Action::Build);
            }
            Fix::CopyD3d12(src) => self.copy_d3d12(src),
            Fix::FetchD3d12 => self.confirm(
                t!("Baixar o Direct3D 12 da Microsoft", "Download Microsoft's Direct3D 12"),
                t!("Baixa o runtime D3D12 Agility (D3D12Core.dll, ~22 MB) do pacote oficial da Microsoft no nuget.org para a pasta D3D12 ao lado do victory.exe. É da Microsoft, sob a licença da Microsoft.", "Downloads the D3D12 Agility runtime (D3D12Core.dll, ~22 MB) from Microsoft's official package on nuget.org into the D3D12 folder beside victory.exe. It is Microsoft's, under Microsoft's licence."),
                t!("Baixar", "Download"),
                Action::FetchD3d12,
            ),
            Fix::FetchDlss => {
                let body = if self.repo.is_some() {
                    t!("Baixa os arquivos do Streamline/DLSS e da geração de quadros (~70 MB) do GitHub da própria NVIDIA para nvidia-sdk no repositório (o mesmo que Get-NVIDIA-DLSS.cmd faz). São da NVIDIA, sob as licenças da NVIDIA, salvas ao lado deles.", "Downloads the Streamline/DLSS and frame generation files (~70 MB) from NVIDIA's own GitHub into nvidia-sdk in the repository (what Get-NVIDIA-DLSS.cmd does). They are NVIDIA's, under NVIDIA's licences, saved beside them.").to_string()
                } else {
                    tf!(
                        "O próprio victory.exe baixa (victory.exe get-dlss) os arquivos do Streamline/DLSS e da geração de quadros (~70 MB) do GitHub da NVIDIA para {}. São da NVIDIA, sob as licenças da NVIDIA, salvas ao lado deles.",
                        "victory.exe itself downloads (victory.exe get-dlss) the Streamline/DLSS and frame generation files (~70 MB) from NVIDIA's GitHub into {}. They are NVIDIA's, under NVIDIA's licences, saved beside them.",
                        paths::victory_home().join("nvidia-sdk").display()
                    )
                };
                self.confirm(t!("Baixar o DLSS da NVIDIA", "Download NVIDIA's DLSS"), &body, t!("Baixar", "Download"), Action::FetchDlss)
            }
            Fix::OpenGraphicsSettings => paths::open_url("ms-settings:display-advancedgraphics"),
            // the launcher's own setting (Seu PC > Arquivo de paginação)
            Fix::OpenPagefileSettings => self.page = Page::Pc,
            Fix::CloseApps => {
                self.refresh_live(true);
                self.close_queue = self.hw.as_ref().map(|h| h.heavy_apps.iter().cloned().collect()).unwrap_or_default();
                if self.close_queue.is_empty() {
                    self.info(t!("Apps pesados", "Heavy apps"), t!("Nenhum app pesado aberto.", "No heavy app open."));
                } else {
                    self.next_close();
                }
            }
        }
    }

    fn next_close(&mut self) {
        if let Some(a) = self.close_queue.pop_front() {
            self.modal = Some(Modal::Confirm {
                title: tf!("Fechar {}?", "Close {}?", a.name),
                body: tf!("{} processo(s), ~{} MB de RAM.\n\nAbas, chamadas e trabalho não salvo nesse app podem ser perdidos.", "{} process(es), ~{} MB of RAM.\n\nTabs, calls and unsaved work in that app can be lost.", a.count, a.ram_mb),
                yes: t!("Fechar", "Close").into(),
                no: Some(t!("Pular", "Skip").into()),
                action: Action::CloseApp(a),
            });
        } else {
            self.refresh_live(true);
        }
    }

    fn copy_d3d12(&mut self, src: &Path) {
        let Some(dir) = self.exe().and_then(|e| e.parent().map(|d| d.join("D3D12"))) else { return };
        let r = (|| -> std::io::Result<u32> {
            std::fs::create_dir_all(&dir)?;
            let mut n = 0;
            for e in std::fs::read_dir(src)?.flatten() {
                if e.file_type()?.is_file() {
                    std::fs::copy(e.path(), dir.join(e.file_name()))?;
                    n += 1;
                }
            }
            Ok(n)
        })();
        match r {
            Ok(n) => {
                self.recheck();
                self.set_status(tf!("{n} arquivo(s) do D3D12 copiados para {}.", "{n} D3D12 file(s) copied to {}.", dir.display()), Level::Ok)
            }
            Err(e) => self.set_status(tf!("Falha ao copiar o D3D12: {e}", "Could not copy D3D12: {e}"), Level::Bad),
        }
    }

    pub fn confirm(&mut self, title: &str, body: &str, yes: &str, action: Action) {
        self.modal = Some(Modal::Confirm { title: title.into(), body: body.into(), yes: yes.into(), no: None, action });
    }

    pub fn info(&mut self, title: &str, body: &str) {
        self.modal = Some(Modal::Info { title: title.into(), body: body.into() });
    }

    /// A confirmed action.
    pub fn act(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::PlayAnyway => self.launch(ctx),
            Action::PrepFirst => self.start_prep_quick(),
            Action::CloseApp(a) => {
                let tx = self.tx.clone();
                self.set_status(tf!("Fechando {}...", "Closing {}...", a.name), Level::Ok);
                std::thread::spawn(move || {
                    close_app(&a.name);
                    let _ = tx.send(Msg::AppClosed(a.name));
                });
            }
            Action::Restore(zip) => self.restore(zip),
            Action::Import(src) => self.import_save(src),
            Action::MoveStorage(base) => self.move_storage(base),
            Action::Pagefile(choice) => self.set_pagefile(choice),
            Action::InstallMissing => self.install_missing(),
            Action::Winget(pkg) => self.winget(&pkg),
            Action::ResetOverrides => {
                let n = self.cfg.overrides.len();
                self.cfg.overrides.clear();
                self.adv_edit.clear();
                *self.adv_base.borrow_mut() = None;
                self.save();
                self.set_status(tf!("{n} variável(is) de volta ao padrão.", "{n} variable(s) back to their defaults."), Level::Ok);
            }
            Action::Build => {
                let (Some(repo), Some(cargo)) = (self.repo.clone(), paths::cargo_exe()) else { return };
                let args: Vec<String> = if self.cfg.build == "diag" {
                    ["build", "--profile", "diag", "-p", "victory", "--features", "diagnostics", "--locked"].map(String::from).to_vec()
                } else {
                    ["build", "--release", "-p", "victory", "--locked"].map(String::from).to_vec()
                };
                self.run_job(jobs::Kind::Build, t!("Compilando o victory.exe", "Building victory.exe").into(), cargo, args, repo, Vec::new(), false);
            }
            Action::FetchDlss => {
                let repo = self.repo.clone().or_else(|| self.install.as_ref().map(|i| i.dir().to_path_buf())).unwrap_or_default();
                let script = repo.join("scripts").join("get-nvidia-sdks.ps1");
                if self.repo.is_some() && script.is_file() {
                    let (ps, args) = jobs::powershell(&script, &[]);
                    self.run_job(jobs::Kind::Dlss, t!("Baixando o DLSS da NVIDIA", "Downloading NVIDIA's DLSS").into(), ps, args, repo, Vec::new(), true);
                } else if let Some(exe) = self.exe().filter(|e| e.is_file()) {
                    let dir = exe.parent().map(Path::to_path_buf).unwrap_or(repo);
                    self.run_job(jobs::Kind::Dlss, t!("Baixando o DLSS da NVIDIA", "Downloading NVIDIA's DLSS").into(), exe, vec!["get-dlss".into()], dir, Vec::new(), true);
                }
            }
            Action::FetchD3d12 => {
                let Some(exe) = self.exe() else { return };
                let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
                if !paths::writable(&dir) {
                    self.info(t!("Pasta protegida", "Protected folder"), &tf!("A pasta {} não aceita arquivos novos (por exemplo, dentro de Arquivos de Programas). Mova a pasta do Project Alpha para outro lugar (como Documentos ou C:\\Jogos) e tente de novo.", "The folder {} does not accept new files (for example, inside Program Files). Move the Project Alpha folder elsewhere (like Documents or C:\\Games) and try again.", dir.display()));
                    return;
                }
                if self.has_command("get-d3d12") {
                    self.run_job(jobs::Kind::D3d12, t!("Baixando o D3D12 da Microsoft", "Downloading Microsoft's D3D12").into(), exe, vec!["get-d3d12".into()], dir, Vec::new(), true);
                } else if let Some(repo) = self.repo.clone() {
                    let (ps, args) = jobs::powershell(&repo.join("scripts").join("get-d3d12.ps1"), &["-To".into(), dir.join("D3D12").display().to_string()]);
                    self.run_job(jobs::Kind::D3d12, t!("Baixando o D3D12 da Microsoft", "Downloading Microsoft's D3D12").into(), ps, args, repo, Vec::new(), true);
                }
            }
        }
    }

    // ------------------------------------------------------------------ jobs

    #[allow(clippy::too_many_arguments)]
    fn run_job(&mut self, kind: jobs::Kind, title: String, program: PathBuf, args: Vec<String>, cwd: PathBuf, env: Vec<(String, String)>, clear_victory: bool) {
        if self.job.is_some() {
            self.set_status(t!("Já há uma tarefa rodando; espere ela terminar.", "A task is already running; wait for it to finish."), Level::Warn);
            return;
        }
        self.job_log.clear();
        self.prep = Default::default();
        self.job_result = None;
        self.set_status(format!("{title}..."), Level::Ok);
        let tx = self.tx.clone();
        let (jtx, jrx) = channel::<jobs::Event>();
        std::thread::spawn(move || {
            for e in jrx {
                if tx.send(Msg::Job(e)).is_err() {
                    break;
                }
            }
        });
        self.job = Some(jobs::spawn(kind, title, program, args, cwd, env, clear_victory, jtx));
    }

    pub fn stop_job(&mut self) {
        if let Some(j) = &self.job {
            j.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// The quick preparation: the shaders translated, then only the pipelines earlier sessions
    /// drew with (`warm --used`, the list in early-pipelines.txt), instead of every pipeline
    /// the title ever created. Two steps in the task queue: stopping or failing the first
    /// drops the second. On a PC no session has played on yet the second finds nothing.
    pub fn start_prep_quick(&mut self) {
        let (Some(install), Some(exe)) = (self.install.clone(), self.exe().filter(|e| e.is_file())) else { return };
        if self.job.is_some() {
            self.set_status(t!("Já há uma tarefa rodando; espere ela terminar.", "A task is already running; wait for it to finish."), Level::Warn);
            return;
        }
        if !hw::victory_running().is_empty() {
            self.info(t!("Jogo aberto", "Game open"), t!("Feche o jogo antes de preparar os shaders: os dois juntos esgotam a memória.", "Close the game before preparing shaders: both together run out of memory."));
            return;
        }
        let shaders = launch::prep(&self.cfg, &install, "shaders");
        let mut warm = launch::prep(&self.cfg, &install, "warm");
        warm.args.push("--used".into());
        self.setup_queue.push_back(Step { kind: jobs::Kind::Prep, title: t!("Preparação rápida (1 de 2): traduzindo os shaders", "Quick preparation (1 of 2): translating the shaders").into(), program: exe.clone(), args: shaders.args, cwd: shaders.dir, env: shaders.env, clear_victory: true });
        self.setup_queue.push_back(Step { kind: jobs::Kind::Prep, title: t!("Preparação rápida (2 de 2): pipelines que o jogo já usou", "Quick preparation (2 of 2): the pipelines the game has used").into(), program: exe, args: warm.args, cwd: warm.dir, env: warm.env, clear_victory: true });
        self.prep_marks = true;
        self.next_step();
    }

    /// victory.exe preload / shaders / warm over the game folder, with the start's environment.
    pub fn start_prep(&mut self, cmd: &str) {
        let (Some(install), Some(exe)) = (self.install.clone(), self.exe().filter(|e| e.is_file())) else { return };
        if !hw::victory_running().is_empty() {
            self.info(t!("Jogo aberto", "Game open"), t!("Feche o jogo antes de preparar os shaders: os dois juntos esgotam a memória.", "Close the game before preparing shaders: both together run out of memory."));
            return;
        }
        let launch::Prep { args, dir, env, .. } = launch::prep(&self.cfg, &install, cmd);
        let title = match cmd {
            "preload" => t!("Preparando shaders e pipelines (preload)", "Preparing shaders and pipelines (preload)"),
            "shaders" => t!("Traduzindo os shaders", "Translating the shaders"),
            _ => t!("Preparando as pipelines (warm)", "Preparing the pipelines (warm)"),
        };
        // `warm` alone makes pipelines; the shader cache is filled by `shaders` and `preload`.
        self.prep_marks = matches!(cmd, "shaders" | "preload");
        self.run_job(jobs::Kind::Prep, title.into(), exe, args, dir, env, true);
    }

    /// Whether Play asks for the quick preparation first: the wizard is done, this victory.exe
    /// can prepare, and it is not the one last prepared (an update), unless the player said
    /// "Jogar mesmo assim" since the launcher started.
    fn needs_prep(&self) -> bool {
        if !self.cfg.wizard_done || self.prep_skipped || !self.has_command("shaders") {
            return false;
        }
        self.exe().as_deref().and_then(exe_stamp).is_some_and(|s| s != self.cfg.prepared_exe)
    }

    fn job_ended(&mut self, kind: jobs::Kind, r: Result<i32, String>) {
        let secs = self.job.as_ref().map_or(0, |j| j.started.elapsed().as_secs());
        self.job = None;
        let (ok, text) = match &r {
            Ok(0) => (true, tf!("{}: concluído em {}.", "{}: done in {}.", kind.label(), history::duration(secs))),
            Ok(code) => (false, tf!("{}: terminou com código {code} (veja a saída abaixo).", "{}: ended with code {code} (see the output below).", kind.label())),
            Err(e) => (false, format!("{}: {e}.", kind.label())),
        };
        self.set_status(text.clone(), if ok { Level::Ok } else { Level::Warn });
        self.job_result = Some((ok, text));
        if matches!(kind, jobs::Kind::Prep) && self.prep_marks {
            if let Some(stamp) = self.exe().as_deref().and_then(exe_stamp).filter(|_| ok) {
                self.cfg.prepared_exe = stamp;
                self.save();
            }
            if !ok || self.setup_queue.is_empty() {
                self.prep_marks = false;
            }
        }
        if matches!(kind, jobs::Kind::Build) {
            self.commands_for = None;
        }
        self.refresh_paths();
        if self.setup_after.is_some() || !self.setup_queue.is_empty() {
            self.queue_ended(ok);
        }
    }

    // ------------------------------------------------------------------ play

    /// Play: checks first; problems stop it, risks ask.
    pub fn play(&mut self, ctx: &egui::Context) {
        if self.running.is_some() {
            return;
        }
        if self.job.as_ref().is_some_and(|j| matches!(j.kind, jobs::Kind::Build | jobs::Kind::Prep)) {
            self.info(t!("Tarefa em andamento", "Task running"), t!("Espere a compilação ou a preparação terminar (ou pare-a) antes de jogar.", "Wait for the build or the preparation to finish (or stop it) before playing."));
            return;
        }
        if self.hw.is_none() {
            self.set_status(t!("Lendo o hardware... tente de novo em instantes.", "Reading the hardware... try again in a moment."), Level::Warn);
            return;
        }
        self.refresh_live(true);
        let checks = self.checks();
        if checks::worst(&checks) == Level::Bad {
            let bad: Vec<String> = checks.iter().filter(|c| c.level == Level::Bad).map(|c| format!("• {}: {}", c.title, c.detail)).collect();
            self.set_status(t!("Corrija os itens em vermelho antes de jogar.", "Fix the items in red before playing."), Level::Bad);
            self.page = Page::Checks;
            self.info(t!("Não dá para jogar ainda", "Cannot play yet"), &bad.join("\n"));
            return;
        }
        if self.needs_prep() {
            self.modal = Some(Modal::Confirm {
                title: t!("Versão nova: preparar os shaders?", "New version: prepare the shaders?").into(),
                body: t!(
                    "Os shaders desta versão do runtime ainda não foram preparados. Sem isso, a primeira sessão traduz uns 3.200 shaders enquanto você joga: a abertura e as cenas ficam lentas, com texturas aparecendo aos poucos. A preparação rápida leva uns 6 minutos (depende do processador) e só precisa de novo na próxima atualização.",
                    "This runtime version's shaders have not been prepared yet. Without it, the first session translates about 3,200 shaders while you play: the opening and the scenes are slow, with textures appearing bit by bit. The quick preparation takes about 6 minutes (it depends on the CPU) and is needed again only at the next update."
                )
                .into(),
                yes: t!("Preparar agora", "Prepare now").into(),
                no: Some(t!("Jogar mesmo assim", "Play anyway").into()),
                action: Action::PrepFirst,
            });
            return;
        }
        let mut asks = Vec::new();
        if let Some(rec) = &self.rec {
            let risky = rules::risky(&rec.settings, &self.cfg.console, &self.cfg.framegen, self.cfg.ray_tracing);
            if !risky.is_empty() {
                let names: Vec<&str> = risky.iter().map(|r| if *r == "framegen" { t!("geração de quadros", "frame generation") } else { r }).collect();
                asks.push(tf!(
                    "Você ligou: {}. Nos testes deste projeto (RTX 4060 8 GB + 16 GB de RAM) isso esgotou a memória: a VRAM estourou para a memória compartilhada e a GPU travou.",
                    "You turned on: {}. In this project's tests (RTX 4060 8 GB + 16 GB of RAM) that ran out of memory: VRAM spilled into shared memory and the GPU hung.",
                    names.join(", ")
                ));
            }
        }
        if let Some(hw) = &self.hw {
            if !hw.victory_running.is_empty() {
                let pids: Vec<String> = hw.victory_running.iter().map(u32::to_string).collect();
                asks.push(format!("victory.exe já está rodando (pid {}). Iniciar outro pode esgotar a memória.", pids.join(", ")));
            }
            if hw.ram.free_gb < 6. {
                let apps: Vec<String> = hw.heavy_apps.iter().filter(|a| a.ram_mb >= 100).map(|a| format!("{} ~{} MB", a.name, a.ram_mb)).collect();
                let list = if apps.is_empty() { String::new() } else { tf!(" Apps pesados abertos: {}.", " Heavy apps open: {}.", apps.join(", ")) };
                asks.push(tf!("Só {:.1} GB de RAM livre (menos de 6 GB). O jogo pode fechar por falta de memória.{list}", "Only {:.1} GB of RAM free (less than 6 GB). The game may close for lack of memory.{list}", hw.ram.free_gb));
            }
        }
        if asks.is_empty() {
            self.launch(ctx);
        } else {
            self.modal = Some(Modal::Confirm { title: t!("Jogar mesmo assim?", "Play anyway?").into(), body: asks.join("\n\n"), yes: t!("Jogar mesmo assim", "Play anyway").into(), no: None, action: Action::PlayAnyway });
        }
    }

    fn launch(&mut self, ctx: &egui::Context) {
        let Some(install) = self.install.clone() else { return };
        self.save_choices();
        match launch::start(&self.cfg, &install) {
            Ok(s) => {
                let setup = launch::describe(&s.choices, &s.framegen);
                let mut note = tf!("Jogo rodando (pid {}): {setup}. Variáveis: {}. Log: {}.", "Game running (pid {}): {setup}. Variables: {}. Log: {}.", s.pid, s.switch_source, s.log.display());
                if !s.from_menu.is_empty() {
                    note += &tf!(" Do menu F1: {}.", " From the F1 menu: {}.", s.from_menu.join(", "));
                }
                self.set_status(note, Level::Ok);
                self.running = Some(Running {
                    pid: s.pid,
                    proc: Proc::Child(s.child),
                    err_log: s.err_log,
                    base: s.base,
                    started: Instant::now(),
                    started_unix: config::now_unix(),
                    started_display: win::local_display(),
                    setup,
                    started_here: true,
                });
                self.live_fps = None;
                if self.cfg.minimize_on_play {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    self.minimized = true;
                }
            }
            Err(e) => {
                self.set_status(e.clone(), Level::Bad);
                self.info(t!("Falha ao iniciar", "Could not start"), &e);
            }
        }
    }

    /// Follows a game this launcher did not start (an F1 restart, another launcher).
    fn attach(&mut self, pid: u32, err_log: Option<PathBuf>, started_here: bool) {
        let Some(w) = win::Watch::open(pid) else { return };
        let err_log = err_log.unwrap_or_default();
        let base = err_log.file_name().map(|n| n.to_string_lossy().trim_end_matches(".err.log").to_string()).unwrap_or_default();
        let setup = std::fs::read_to_string(err_log.with_file_name(format!("{base}.switches.txt")))
            .ok()
            .map(|t| {
                let v = crate::env::parse_switches(&t);
                tf!(
                    "{}, DLSS {}, geração de quadros {}",
                    "{}, DLSS {}, frame generation {}",
                    v.get("VICTORY_MENU_CONSOLE").unwrap_or("?"),
                    v.get("VICTORY_MENU_DLSS").unwrap_or("?"),
                    v.get("VICTORY_MENU_FRAMEGEN").unwrap_or("?")
                )
            })
            .unwrap_or_default();
        self.set_status(tf!("Acompanhando o jogo aberto (pid {pid}).", "Following the open game (pid {pid})."), Level::Ok);
        self.running = Some(Running { proc: Proc::Pid(w), pid, err_log, base, started: Instant::now(), started_unix: config::now_unix(), started_display: win::local_display(), setup, started_here });
    }

    fn poll_game(&mut self, ctx: &egui::Context) {
        if let Some((since, from, old)) = self.restart_watch {
            if since.elapsed() > Duration::from_secs(90) {
                self.restart_watch = None;
                self.set_status(t!("Reiniciado pelo menu F1, mas a nova sessão não foi encontrada.", "Restarted from the F1 menu, but the new session was not found."), Level::Warn);
            } else if since.elapsed().as_millis() % 1000 < 300 {
                if let Some(pid) = hw::game_running().into_iter().find(|p| *p != old) {
                    if let Some(log) = launch::newest_log_since(from) {
                        self.restart_watch = None;
                        self.attach(pid, Some(log), true);
                        self.set_status(tf!("Jogo reiniciado pelo menu F1 (pid {pid}).", "Game restarted from the F1 menu (pid {pid})."), Level::Ok);
                    }
                }
            }
        }
        let Some(run) = &mut self.running else { return };
        if self.fps_at.elapsed() > Duration::from_secs(2) {
            self.fps_at = Instant::now();
            self.live_fps = exitreason::live_fps(&run.err_log).or(self.live_fps);
        }
        let Some(code) = run.proc.poll() else { return };
        let run = self.running.take().unwrap();
        let reason = if run.err_log.as_os_str().is_empty() { exitreason::classify("", code) } else { exitreason::from_log(&run.err_log, code) };
        let secs = run.started.elapsed().as_secs();
        self.live_fps = None;
        let entry = Run { started: run.started_display.clone(), started_unix: run.started_unix, seconds: secs, reason: reason.clone(), fps: None, setup: run.setup.clone(), log: run.base.clone() };
        if run.started_here {
            // The report carries the run's fps, read from its log below: sent when that comes
            // (it went out before the fps was read, and every report had none).
            if run.err_log.as_os_str().is_empty() || run.base.is_empty() {
                self.send_session(&entry);
            } else {
                self.report_after_fps.push(run.base.clone());
            }
        }
        history::push(&mut self.history, entry);
        history::save(&paths::history_path(), &self.history);
        if !run.err_log.as_os_str().is_empty() {
            let (tx, log, base) = (self.tx.clone(), run.err_log.clone(), run.base.clone());
            std::thread::spawn(move || {
                let _ = tx.send(Msg::Fps(base, exitreason::fps_stats(&log)));
            });
        }
        let level = match reason.kind.as_str() {
            "closed" | "menu_restart" => Level::Ok,
            "suspended" => Level::Warn,
            _ => Level::Bad,
        };
        self.set_status(format!("{}: {}", exitreason::title(&reason), reason.detail), level);
        if reason.kind == "menu_restart" {
            self.restart_watch = Some((Instant::now(), SystemTime::now() - Duration::from_secs(5), run.pid));
            return;
        }
        if self.minimized {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.minimized = false;
        }
        // The dialog only for a run this launcher started or followed from its own restart, and
        // never over the first-run wizard; any other run just goes to the history.
        if level == Level::Bad && run.started_here && self.page != Page::Wizard {
            self.info(&exitreason::title(&reason), &reason_body(&reason));
        }
        self.refresh_live(true);
    }

    // ------------------------------------------------------------------ saves, report

    pub fn backup_saves(&mut self) {
        if self.saves_busy {
            return;
        }
        self.saves_busy = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let dest = paths::backups_dir().join(saves::backup_name(&win::local_stamp(), false));
            let r = match saves::backup(&paths::data_dir(), &dest) {
                Ok(Some(n)) => {
                    saves::prune(&paths::backups_dir(), saves::KEEP);
                    Ok(tf!("Backup feito: {n} arquivos em {}.", "Backup done: {n} files in {}.", dest.file_name().unwrap_or_default().to_string_lossy()))
                }
                Ok(None) => Ok(t!("Nenhum save para copiar ainda.", "No saves to copy yet.").to_string()),
                Err(e) => Err(tf!("Falha no backup: {e}", "Backup failed: {e}")),
            };
            let _ = tx.send(Msg::SavesDone(r));
        });
    }

    pub fn ask_restore(&mut self, zip: PathBuf) {
        if self.running.is_some() || !hw::victory_running().is_empty() {
            self.info(t!("Jogo aberto", "Game open"), t!("Feche o jogo antes de restaurar um backup.", "Close the game before restoring a backup."));
            return;
        }
        let name = zip.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.confirm(
            t!("Restaurar backup?", "Restore the backup?"),
            &tf!("Os saves atuais (pastas saves e storage de cada título em {}) serão substituídos pelos de {name}.\n\nAntes disso é feita uma cópia de segurança do que está lá agora.", "The current saves (each title's saves and storage folders in {}) will be replaced by those of {name}.\n\nBefore that, a safety copy of what is there now is made.", paths::data_dir().display()),
            t!("Restaurar", "Restore"),
            Action::Restore(zip),
        );
    }

    fn restore(&mut self, zip: PathBuf) {
        if self.saves_busy {
            return;
        }
        self.saves_busy = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let safety = paths::backups_dir().join(saves::backup_name(&win::local_stamp(), true));
            let r = saves::restore(&zip, &paths::data_dir(), &safety).map(|n| tf!("Restaurado: {n} arquivos. Cópia do estado anterior: {}.", "Restored: {n} files. Copy of the previous state: {}.", safety.file_name().unwrap_or_default().to_string_lossy()));
            let _ = tx.send(Msg::SavesDone(r));
        });
    }

    /// Seu PC > Arquivo de paginação: what will change, and the go-ahead.
    pub fn ask_pagefile(&mut self, choice: crate::pagefile::Choice) {
        use crate::pagefile::Choice;
        let body = match &choice {
            Choice::Fixed { drive, gb } => tf!("O arquivo de paginação passa a ser um só, em {drive}, com {gb} GB fixos (os outros discos ficam sem). O Windows vai pedir permissão de administrador. Vale depois de reiniciar o PC.", "The page file becomes a single one, on {drive}, a fixed {gb} GB (the other drives get none). Windows will ask for administrator permission. It takes effect after restarting the PC."),
            Choice::Auto => t!("O Windows volta a cuidar do arquivo de paginação sozinho (no disco do sistema, do tamanho que ele achar melhor). O Windows vai pedir permissão de administrador. Vale depois de reiniciar o PC.", "Windows takes care of the page file on its own again (on the system drive, at the size it sees fit). Windows will ask for administrator permission. It takes effect after restarting the PC.").into(),
        };
        self.confirm(t!("Mudar o arquivo de paginação?", "Change the page file?"), &body, t!("Mudar", "Change"), Action::Pagefile(choice));
    }

    fn set_pagefile(&mut self, choice: crate::pagefile::Choice) {
        if self.pf_busy {
            return;
        }
        self.pf_busy = true;
        self.pf_note = t!("Esperando a permissão do Windows...", "Waiting for Windows' permission...").into();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Pagefile(crate::pagefile::apply(&choice)));
        });
    }

    /// Configurações > Pastas > Mover: what will move where, and the go-ahead.
    pub fn ask_move_storage(&mut self, picked: PathBuf) {
        if self.running.is_some() || !hw::victory_running().is_empty() || self.job.is_some() {
            self.info(t!("Agora não", "Not now"), t!("Feche o jogo e espere as tarefas terminarem (preparação de shaders, compilação) antes de mover as pastas.", "Close the game and wait for tasks to finish (shader preparation, builds) before moving the folders."));
            return;
        }
        // a drive's root gets a folder of its own, so the three folders are not loose there
        let base = if picked.parent().is_none() { picked.join("ProjectAlpha") } else { picked };
        let items = crate::storage::plan(&base);
        if items.is_empty() {
            self.info(t!("Nada para mover", "Nothing to move"), &tf!("O cache, os saves e os logs já estão em {}.", "The cache, the saves and the logs are already in {}.", base.display()));
            return;
        }
        if let Some(why) = crate::storage::refuse(&base, &items) {
            self.info(t!("Não dá para usar essa pasta", "That folder cannot be used"), &why);
            return;
        }
        let need = crate::storage::bytes_to_copy(&items) as f64 / 1e9;
        if let Some(free) = crate::setup::free_gb(&base) {
            if free < need + 1. {
                self.info(t!("Pouco espaço nesse disco", "Not enough room on that drive"), &tf!("A cópia precisa de {need:.1} GB e o disco de {} tem {free:.1} GB livres.", "The copy needs {need:.1} GB and the drive of {} has {free:.1} GB free.", base.display()));
                return;
            }
        }
        let lines: Vec<String> = items.iter().map(|it| format!("• {}: {}\n   → {}{}", it.label, it.from.display(), it.to.display(), if it.keep_source { t!(" (copiado; o original do VILauncher fica)", " (copied; VILauncher's original stays)") } else { "" })).collect();
        self.confirm(
            t!("Mover as pastas?", "Move the folders?"),
            &tf!("{}\n\nCerca de {need:.1} GB serão copiados. Tudo é copiado e conferido antes; só depois o launcher passa a usar a pasta nova e apaga a antiga. Não abra o jogo enquanto isso.", "{}\n\nAbout {need:.1} GB will be copied. Everything is copied and checked first; only then does the launcher switch to the new folder and remove the old one. Do not open the game meanwhile.", lines.join("\n")),
            t!("Mover", "Move"),
            Action::MoveStorage(base),
        );
    }

    fn move_storage(&mut self, base: PathBuf) {
        if self.storage_busy {
            return;
        }
        self.storage_busy = true;
        self.storage_note = t!("Copiando...", "Copying...").into();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let items = crate::storage::plan(&base);
            let p = tx.clone();
            let r = crate::storage::copy_all(&items, &mut |line| {
                let _ = p.send(Msg::StorageProgress(line));
            });
            // the settings switch on the UI thread (storage_copied); the old folders go after it
            let _ = tx.send(Msg::StorageCopied(r.map(|()| (base, items))));
        });
    }

    /// Phase 1 ended: on success the settings point at the new place (phase 2), then the old
    /// folders that were copied go (phase 3, off the UI thread), exactly the ones moved.
    fn storage_copied(&mut self, r: Result<(PathBuf, Vec<crate::storage::Item>), String>) {
        match r {
            Ok((base, items)) => {
                self.cfg.storage_dir = base.display().to_string();
                self.save();
                paths::set_storage(&self.cfg.storage_dir);
                self.storage_note = t!("Apagando as pastas antigas...", "Removing the old folders...").into();
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let left = crate::storage::remove_sources(&items);
                    let _ = tx.send(Msg::StorageDone(base, left));
                });
            }
            Err(e) => {
                self.storage_busy = false;
                self.storage_note = e;
            }
        }
    }

    fn storage_done(&mut self, base: PathBuf, left: Vec<PathBuf>) {
        self.storage_busy = false;
        self.storage_note = if left.is_empty() {
            tf!("Pronto: o cache, os saves e os logs agora ficam em {}.", "Done: the cache, the saves and the logs now live in {}.", base.display())
        } else {
            tf!("Pronto: agora ficam em {}. Não foi possível apagar {} (algum arquivo em uso); apague à mão depois.", "Done: they now live in {}. {} could not be removed (a file in use); remove it by hand later.", base.display(), left.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", "))
        };
    }

    /// Saves > Importar: a folder (`folder`) or a zip to import a save from.
    pub fn pick_import(&mut self, folder: bool) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let d = rfd::FileDialog::new();
            let picked = if folder {
                d.set_title(t!("Pasta do save (a que tem saves, ou 7952987A com saves dentro)", "Save folder (the one with saves, or 7952987A with saves inside)")).pick_folder()
            } else {
                d.set_title(t!("Zip do save", "Save zip")).add_filter("zip", &["zip"]).pick_file()
            };
            let _ = tx.send(Msg::ImportPicked(picked));
        });
    }

    pub fn ask_import(&mut self, src: PathBuf) {
        if self.running.is_some() || !hw::victory_running().is_empty() {
            self.info(t!("Jogo aberto", "Game open"), t!("Feche o jogo antes de importar um save: ele gravaria por cima no próximo salvamento automático.", "Close the game before importing a save: it would write over it with its next autosave."));
            return;
        }
        self.confirm(
            t!("Importar este save?", "Import this save?"),
            &tf!("O save atual (em {}) será substituído pelo de:
{}

Antes disso é feito um backup do save atual (fica na lista de Backups). Suas configurações do jogo (imagem, controles, som) continuam as suas.", "The current save (in {}) will be replaced by the one in:
{}

Before that, the current save is backed up (it shows in the Backups list). Your game settings (picture, controls, sound) stay yours.", paths::data_dir().display(), src.display()),
            t!("Importar", "Import"),
            Action::Import(src),
        );
    }

    fn import_save(&mut self, src: PathBuf) {
        if self.saves_busy {
            return;
        }
        self.saves_busy = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let safety = paths::backups_dir().join(saves::backup_name(&win::local_stamp(), true));
            let r = saves::import(&src, &paths::data_dir(), &safety).map(|n| {
                let kept = if safety.is_file() { tf!(" O save anterior está em {}.", " The previous save is in {}.", safety.file_name().unwrap_or_default().to_string_lossy()) } else { String::new() };
                tf!("Save importado: {n} arquivos.{kept} Vale no próximo início do jogo.", "Save imported: {n} files.{kept} It applies at the next game start.")
            });
            let _ = tx.send(Msg::SavesDone(r.map_err(|e| tf!("Falha ao importar: {e}", "Import failed: {e}"))));
        });
    }

    /// "Exportar logs": the last run's logs, the switches, the detected hardware and the settings.
    pub fn export_report(&mut self) {
        if self.report_busy {
            return;
        }
        self.report_busy = true;
        self.report_note = t!("Montando o pacote de logs...", "Packing the logs...").into();
        let mut folders: Vec<(String, &'static str)> = vec![(self.cfg.game_dir.clone(), "<jogo>")];
        if let Some(i) = &self.install {
            folders.push((i.dir().display().to_string(), "<repo>"));
        }
        let hw = self.hw.clone();
        let rec = self.rec.clone();
        // never the API key (even encrypted) nor the install id in a report
        let cfg = Config { api_key: String::new(), install_id: String::new(), ..self.cfg.clone() };
        let hist = self.history.clone();
        let install = self.install.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let mut entries = Vec::new();
            let mut json = |name: &str, v: serde_json::Value| entries.push(report::Entry { name: name.into(), text: report::scrub(&serde_json::to_string_pretty(&v).unwrap_or_default(), &folders) });
            json("hardware.json", serde_json::to_value(&hw).unwrap_or_default());
            json("recomendacao.json", serde_json::to_value(&rec).unwrap_or_default());
            json("configuracao.json", serde_json::to_value(&cfg).unwrap_or_default());
            json("historico.json", serde_json::to_value(&hist).unwrap_or_default());
            if let Some(i) = &install {
                let (choices, from, set, source) = launch::plan(&cfg, i);
                json("inicio.json", serde_json::json!({ "choices": choices, "from_menu": from, "switch_source": source, "env": set.0 }));
            }
            json("launcher.json", serde_json::json!({ "version": VERSION, "windows": hw.as_ref().map(|h| h.windows.clone()) }));
            if let Some((log, err, sw)) = launch::last_logs() {
                for (p, n, max) in [(err, "ultimo.err.log", 8u64 << 20), (log, "ultimo.log", 2 << 20), (sw, "ultimo.switches.txt", 1 << 20)] {
                    if let Some(e) = report::log_entry(&p, n, &folders, max) {
                        entries.push(e);
                    }
                }
            }
            let dest = paths::reports_dir().join(format!("project-alpha-logs-{}.zip", win::local_stamp()));
            let r = report::write_zip(&dest, &entries).map_err(|e| e.to_string());
            let _ = tx.send(Msg::ReportDone(r));
        });
    }

    // ------------------------------------------------------------------ messages

    pub fn tick(&mut self, ctx: &egui::Context) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Detected(hw) => {
                    self.detecting = false;
                    let rec = rules::recommend(&hw);
                    if self.cfg.saved_at.is_none() && !self.cfg.wizard_done {
                        // new settings: the recommendation, and the Streamline folder found
                        let game = self.cfg.game_dir.clone();
                        self.cfg = Config { repo_dir: self.cfg.repo_dir.clone(), check_updates: self.cfg.check_updates, ..Config::from_recommendation(&rec, &hw) };
                        self.cfg.game_dir = game;
                        self.sl_edit = self.cfg.streamline_dir.clone();
                    }
                    if let Some(p) = self.gfx_shot.take() {
                        // a screenshot of a preset: shown, never saved
                        crate::graphics::preset(p, &hw, &rec).apply(&mut self.cfg);
                    }
                    self.hw = Some(*hw);
                    self.rec = Some(rec);
                    self.recheck();
                    self.ask_commands();
                    self.ai_auto_maybe();
                }
                Msg::Commands(exe, c, v) => {
                    if self.commands_for.as_ref() == Some(&exe) {
                        self.commands = c;
                        self.runtime_version = v;
                    }
                }
                Msg::Update(r) => {
                    self.update_busy = false;
                    if let Ok(info) = &r {
                        if self.cfg.update_release != info.release {
                            self.cfg.update_release = info.release.clone();
                            let _ = config::save(&paths::config_path(), &self.cfg);
                        }
                    }
                    self.update = Some(r);
                }
                Msg::Job(jobs::Event::Line(l)) if l.trim_start().starts_with("Compiling ") => {
                    self.build_done += 1;
                    self.job_log.push_back(l);
                    while self.job_log.len() > JOB_LINES {
                        self.job_log.pop_front();
                    }
                }
                Msg::Job(jobs::Event::Line(l)) => {
                    if self.job.as_ref().is_some_and(|j| j.kind == jobs::Kind::Prep) {
                        self.prep.feed(&l, Instant::now());
                    }
                    self.job_log.push_back(l);
                    while self.job_log.len() > JOB_LINES {
                        self.job_log.pop_front();
                    }
                }
                Msg::Job(jobs::Event::Ended(kind, r)) => self.job_ended(kind, r),
                Msg::Fps(base, stats) => {
                    let mut done = None;
                    if let Some(h) = self.history.iter_mut().find(|h| h.log == base && !base.is_empty()) {
                        h.fps = stats;
                        done = Some(h.clone());
                        history::save(&paths::history_path(), &self.history);
                    }
                    if let Some(i) = self.report_after_fps.iter().position(|b| *b == base) {
                        self.report_after_fps.remove(i);
                        if let Some(entry) = done {
                            self.send_session(&entry);
                        }
                    }
                }
                Msg::Picked(what, Some(dir)) => self.use_folder(what, dir),
                Msg::Picked(_, None) => {}
                Msg::AppClosed(name) => {
                    let still = !win::pids_named(&format!("{name}.exe")).is_empty();
                    self.set_status(if still { tf!("{name} ainda está aberto.", "{name} is still open.") } else { tf!("{name} fechado.", "{name} closed.") }, if still { Level::Warn } else { Level::Ok });
                    self.next_close();
                }
                Msg::StorageProgress(line) => self.storage_note = line,
                Msg::Pagefile(r) => {
                    self.pf_busy = false;
                    self.pf_note = match r {
                        Ok(()) => t!("Feito. Reinicie o PC para o arquivo de paginação novo valer.", "Done. Restart the PC for the new page file to take effect.").into(),
                        Err(e) => e,
                    };
                }
                Msg::StorageCopied(r) => self.storage_copied(r),
                Msg::StorageDone(base, left) => self.storage_done(base, left),
                Msg::ImportPicked(Some(src)) => self.ask_import(src),
                Msg::ImportPicked(None) => {}
                Msg::SavesDone(r) => {
                    self.saves_busy = false;
                    self.saves_note = match r {
                        Ok(t) | Err(t) => t,
                    };
                    self.backups = saves::list(&paths::backups_dir());
                }
                Msg::ReportDone(r) => {
                    self.report_busy = false;
                    match r {
                        Ok(p) => {
                            self.report_note = tf!("Pacote salvo: {}", "Package saved: {}", p.display());
                            if self.shot.is_none() {
                                paths::reveal(&p);
                            }
                        }
                        Err(e) => self.report_note = tf!("Falha ao exportar: {e}", "Export failed: {e}"),
                    }
                }
                Msg::SearchFound(p) => {
                    if !self.found_games.contains(&p) {
                        self.found_games.push(p);
                    }
                }
                Msg::SearchEnded => self.search = None,
                Msg::PresetSave(Some(p)) => match std::fs::write(&p, crate::switches::preset_text(&self.cfg.overrides)) {
                    Ok(()) => self.set_status(tf!("{} variável(is) exportada(s) para {}.", "{} variable(s) exported to {}.", self.cfg.overrides.len(), p.display()), Level::Ok),
                    Err(e) => self.set_status(tf!("Falha ao exportar: {e}", "Export failed: {e}"), Level::Bad),
                },
                Msg::PresetOpen(Some(p)) => match std::fs::read(&p) {
                    Ok(bytes) => {
                        let text = String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&bytes)).into_owned();
                        let got = crate::switches::parse_preset(&text);
                        let n = got.len();
                        self.cfg.overrides.extend(got);
                        self.adv_edit.clear();
                        *self.adv_base.borrow_mut() = None;
                        self.save();
                        self.set_status(tf!("{n} variável(is) importada(s) de {}.", "{n} variable(s) imported from {}.", p.display()), if n > 0 { Level::Ok } else { Level::Warn });
                    }
                    Err(e) => self.set_status(tf!("Falha ao importar: {e}", "Import failed: {e}"), Level::Bad),
                },
                Msg::PresetSave(None) | Msg::PresetOpen(None) => {}
                Msg::Prereqs(p) => {
                    self.prereqs_busy = false;
                    self.prereqs = Some(p);
                }
                Msg::Insights(url, body) => {
                    if let Some(body) = body {
                        crate::graphics::write_cache(&crate::graphics::cache_path(), &url, &body, config::now_unix());
                        self.insight = crate::graphics::parse_insight(&body);
                    }
                }
                Msg::Upscaler(out) => {
                    self.upscaler_busy = false;
                    self.upscaler = Some(crate::setup::upscaler_verdict(&out));
                }
                Msg::SourceZip(r, dir) => match r {
                    Ok(n) => {
                        self.setup_note = (tf!("{n} arquivos do código-fonte em {}.", "{n} source files in {}.", dir.display()), Level::Ok);
                        self.build_source(&dir);
                    }
                    Err(e) => self.setup_note = (tf!("Não foi possível baixar o código-fonte: {e}", "Could not download the source: {e}"), Level::Bad),
                },
                Msg::SessionsDeleted(r) => {
                    self.sessions_note = match r {
                        Ok(n) => (tf!("O servidor apagou {n} relatório(s) deste PC.", "The server deleted {n} report(s) from this PC."), Level::Ok),
                        Err(e) => (tf!("Não foi possível apagar: {e}", "Could not delete: {e}"), Level::Bad),
                    }
                }
                Msg::AiPreview(v) => {
                    self.ai_preview_busy = false;
                    self.ai_preview = Some(v.clone());
                    if std::mem::take(&mut self.ai_ask_pending) {
                        self.ai_send(v);
                    }
                }
                Msg::Ai(r) => {
                    self.ai_busy = false;
                    self.ai_result = Some(r.map(|a| {
                        let (items, dropped) = crate::ai::validate(&a.proposal, &self.cfg, self.rec.as_ref());
                        AiResult { summary: a.proposal.summary, warnings: a.proposal.warnings, items, dropped, model: a.model, usage: a.usage, cached: a.proposal.cached }
                    }));
                    if self.ai_auto && matches!(self.ai_result, Some(Ok(_))) {
                        self.ai_auto_apply();
                        // the wizard's answer counts as this card's recommendation
                        if let Some(k) = self.ai_auto_key() {
                            self.cfg.ai_auto_for = k;
                            self.save();
                        }
                    }
                    if self.ai_auto_card {
                        match (&self.ai_result, self.ai_auto_key()) {
                            // asked once per card, driver and version
                            (Some(Ok(_)), Some(k)) => {
                                self.cfg.ai_auto_for = k;
                                self.save();
                            }
                            // no card for a failure: asked again at the next start
                            _ => self.ai_auto_card = false,
                        }
                    }
                }
                Msg::AiKeyTest(r) => {
                    self.ai_note = match r {
                        Ok(m) => (tf!("Chave OK ({m} respondeu).", "Key OK ({m} answered)."), Level::Ok),
                        Err(f) => (f.text(!self.portuguese()), Level::Bad),
                    }
                }
            }
        }
        if self.cfg.check_updates && self.shot.is_none() && !self.update_busy && self.update_due() {
            self.check_update();
        }
        self.poll_game(ctx);
        self.pads_poll();
        if self.pad_wizard.is_some() {
            self.wizard_poll(ctx);
        }
        if self.running.is_none() {
            self.refresh_live(false);
        }
    }

    /// A modal answer: Some(true) yes, Some(false) the second button, None closed.
    pub fn answer(&mut self, ctx: &egui::Context, yes: Option<bool>) {
        let Some(m) = self.modal.take() else { return };
        if let Modal::Confirm { action, .. } = m {
            match (yes, action) {
                (Some(true), a) => self.act(a, ctx),
                (Some(false), Action::CloseApp(_)) => self.next_close(),
                (Some(false), Action::PrepFirst) => {
                    self.prep_skipped = true;
                    self.play(ctx);
                }
                (None, Action::CloseApp(_)) => self.close_queue.clear(),
                _ => {}
            }
        }
    }
}

/// What tells one victory.exe from another for the shader preparation (`cfg.prepared_exe`): its
/// size and modified time, which an update changes. `None`: the file cannot be read.
pub fn exe_stamp(exe: &Path) -> Option<String> {
    let m = std::fs::metadata(exe).ok()?;
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(format!("{}-{t}", m.len()))
}

/// `--name value` or `--name=value`.
/// The project's server for a configuration: PROJECT_ALPHA_SERVER, else its `server_url`, else the
/// built-in one.
pub fn server_for(cfg: &Config) -> String {
    let env = std::env::var("PROJECT_ALPHA_SERVER").ok().filter(|s| !s.trim().is_empty());
    let saved = Some(cfg.server_url.trim().to_string()).filter(|s| !s.is_empty());
    env.or(saved).unwrap_or_else(|| config::DEFAULT_SERVER.to_string()).trim_end_matches('/').to_string()
}

pub fn arg_value(args: &[String], name: &str) -> Option<String> {
    let eq = format!("{name}=");
    args.iter().enumerate().find_map(|(k, a)| {
        if let Some(v) = a.strip_prefix(&eq) {
            Some(v.to_string())
        } else if a == name {
            args.get(k + 1).filter(|v| !v.starts_with("--")).cloned()
        } else {
            None
        }
    })
}

/// The text of the message after a run that ended badly.
pub fn reason_body(r: &ExitReason) -> String {
    let mut s = r.detail.clone();
    if let Some(l) = &r.line {
        let l: String = l.chars().take(300).collect();
        s += &tf!("\n\nLinha do log:\n{l}", "\n\nLog line:\n{l}");
    }
    if let Some(c) = r.exit_code {
        s += &tf!("\n\nCódigo de saída: {c}", "\n\nExit code: {c}");
    }
    s
}

/// Closes an app the way its window's X would (taskkill without /F asks it to close), and ends
/// what is left of it after three seconds.
pub fn close_app(name: &str) {
    let image = format!("{name}.exe");
    let mut c = std::process::Command::new("taskkill");
    c.args(["/IM", &image]);
    let _ = win::quiet(&mut c).output();
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end && !win::pids_named(&image).is_empty() {
        std::thread::sleep(Duration::from_millis(150));
    }
    if !win::pids_named(&image).is_empty() {
        let mut c = std::process::Command::new("taskkill");
        c.args(["/F", "/IM", &image]);
        let _ = win::quiet(&mut c).output();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An update (another victory.exe at the same path) changes the stamp; no file has none.
    #[test]
    fn exe_stamp_tells_versions_apart() {
        let dir = std::env::temp_dir().join(format!("pa-stamp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("victory.exe");
        assert_eq!(exe_stamp(&exe), None);
        std::fs::write(&exe, b"old build").unwrap();
        let old = exe_stamp(&exe).unwrap();
        assert_eq!(exe_stamp(&exe).as_deref(), Some(old.as_str()), "the same file keeps its stamp");
        std::fs::write(&exe, b"a newer, longer build").unwrap();
        assert_ne!(exe_stamp(&exe).unwrap(), old);
        let _ = std::fs::remove_dir_all(&dir);
    }
}