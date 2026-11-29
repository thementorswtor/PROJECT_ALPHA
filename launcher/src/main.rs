//! Project Alpha launcher: native Rust (eframe/egui), frameless fixed-size window. Starts the
//! repository's victory.exe with settings picked for the PC (rules tested on an RTX 4060 8 GB
//! with 16 GB of RAM), checks
//! what would stop the game, prepares shaders, keeps save backups and a run history.
//! Adapted from ScarlettPort's launcher (GPL); see CREDITS.md.
//!
//!   ProjectAlpha.exe            the window
//!   ProjectAlpha.exe --detect   prints the hardware detection and the recommendation as JSON
//!   ProjectAlpha.exe --play     starts the game with the saved settings, without the window
//!                               (what the F1 menu's SAVE AND RESTART runs)
//!   ProjectAlpha.exe --play --wait [--report] [--experiment <tag>] [--exe <victory.exe>]
//!                    [--set VICTORY_X=value]... [--args "..."] [--dry-run]
//!                               a run for scripts: waits for the end, prints a JSON line,
//!                               sends the session report (headless.rs)
//!   ProjectAlpha.exe --screenshot <file.png> [--page <name>] [--size <W>x<H>]
//!                               renders a page, saves it as a PNG and exits
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod i18n;
mod ai;
mod app;
mod checks;
mod config;
mod env;
mod exitreason;
mod graphics;
mod headless;
mod history;
mod hw;
mod jobs;
mod keys;
mod launch;
mod pad;
mod pagefile;
mod padart;
mod paths;
mod prep;
mod report;
mod rules;
mod saves;
mod search;
mod sessions;
mod setup;
mod storage;
mod switches;
mod theme;
mod ui;
mod update;
mod win;

use eframe::egui;
use std::io::Write;

const HELP: &str = "Project Alpha launcher

  ProjectAlpha.exe            abre a janela
  ProjectAlpha.exe --detect   mostra a detecção do PC e a recomendação (JSON)
  ProjectAlpha.exe --play     inicia o jogo com as configurações salvas, sem a janela
                              (o SAVE AND RESTART do menu F1 usa este modo)
  ProjectAlpha.exe --play --wait [opções]
                              para scripts: inicia, espera o jogo fechar e imprime uma linha JSON
                              (motivo de saída, duração, fps, relatório de sessão); opções:
      --report                envia o relatório desta sessão mesmo com o envio desligado
                              (quem digita consente para esta sessão; sem ele, vale a escolha salva)
      --no-report             não envia o relatório desta sessão
      --experiment <tag>      marca a sessão como experimento A/B ([a-z0-9._-], até 48)
      --exe <victory.exe>     outro victory.exe só nesta vez (ex.: um build diag)
      --game <pasta>          outra pasta do jogo só nesta vez
      --set VICTORY_X=valor   variável só nesta vez (repetível; aplicada por último, como Avançado)
      --args \"<args>\"       argumentos a mais para victory.exe run
      --stay-in-world <s>     encerra o jogo s segundos depois de o fast boot chegar ao mundo
      --boot-timeout <s>      encerra o jogo se o mundo não chegar em s segundos
      --dry-run               mostra o comando, as variáveis e o relatório que enviaria (nada é
                              iniciado nem enviado)
  ProjectAlpha.exe --version
  ProjectAlpha.exe --ai-dry-run [--lang en]
                              mostra o que Configurar com IA enviaria (nada é enviado)
  ProjectAlpha.exe --session-dry-run
                              mostra o relatório da última sessão como seria enviado (nada é enviado)
  ProjectAlpha.exe --gen-switches <repo> [saida.json]
                              gera o catálogo de variáveis VICTORY_* da página Avançado
  ProjectAlpha.exe --screenshot <arquivo.png> [--page <nome>] [--size <L>x<A>]
                              desenha uma página, salva como PNG e fecha (páginas: home, pc,
                              checks, prep, saves, logs, settings, keys, pad, advanced, ai, about, wizard,
                              graphics [--gfx-preset low|balanced|high|ultra]; --lang en|pt-BR)
";

fn print(text: &str) {
    win::attach_parent_console();
    let mut out = std::io::stdout();
    let _ = out.write_all(text.as_bytes());
    let _ = out.write_all(b"\n");
    let _ = out.flush();
}

/// `--detect`: what the launcher reads and decides, as JSON.
fn detect_json() -> String {
    let (mut cfg, fresh) = app::initial_config();
    let install = paths::find_install(&cfg.repo_dir);
    let hw = hw::detect(install.as_ref(), &cfg.game_dir, &cfg.streamline_dir);
    let rec = rules::recommend(&hw);
    if fresh {
        // no saved settings: a start would use the recommendation (as --play does)
        let game = cfg.game_dir.clone();
        cfg = config::Config::from_recommendation(&rec, &hw);
        cfg.game_dir = game;
        cfg.saved_at = None;
    }
    let start = install.as_ref().map(|i| {
        let (choices, from_menu, set, source) = launch::plan(&cfg, i);
        serde_json::json!({ "choices": choices, "from_menu": from_menu, "switch_source": source, "variables": set.0.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>() })
    });
    let v = serde_json::json!({ "hardware": hw, "recommendation": rec, "start": start, "launcher": { "version": app::VERSION, "config": paths::config_path(), "config_saved": !fresh, "install": install.as_ref().map(|i| i.dir().display().to_string()), "portable": install.as_ref().is_some_and(|i| i.portable()), "victory_exe": install.as_ref().map(|i| i.victory_exe(&cfg.build).display().to_string()) } });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// `--play`: starts the game with the saved settings (the recommendation when there are none),
/// with `o`'s changes for this run (`--set`, `--exe`, `--game`, `--args`). Exit code 0 when it
/// started; a failure is shown in a message box as well (this program has no console of its own).
fn play(o: &headless::PlayArgs) -> i32 {
    let preload = std::env::var("VICTORY_PRELOAD").is_ok_and(|v| v == "1");
    let (mut cfg, fresh) = app::initial_config();
    let Some(install) = paths::find_install(&cfg.repo_dir) else {
        let e = "victory.exe não encontrado: nem o repositório (pasta com Cargo.toml e apps\\victory) nem victory.exe ao lado do ProjectAlpha.exe.";
        print(e);
        win::message_box("Project Alpha", e, true);
        return 1;
    };
    if fresh {
        print("Sem configuração salva do launcher: detectando o PC e usando a recomendação...");
        let hw = hw::detect(Some(&install), &cfg.game_dir, &cfg.streamline_dir);
        let rec = rules::recommend(&hw);
        let game = cfg.game_dir.clone();
        cfg = config::Config::from_recommendation(&rec, &hw);
        cfg.game_dir = game;
        cfg.saved_at = None;
    }
    headless::apply(&mut cfg, o);
    // F1's PRELOAD SHADERS: `victory run` ignores VICTORY_PRELOAD, so the preload runs here first.
    let prepared = preload.then(|| launch::preload(&cfg, &install));
    match launch::start_with(&cfg, &install, &launch::StartOpts { exe: o.exe.clone(), extra_args: o.extra_args.clone() }) {
        Ok(s) => {
            let mut line = format!("Jogo iniciado (pid {}): {}", s.pid, launch::describe(&s.choices, &s.framegen));
            if !s.from_menu.is_empty() {
                line += &format!("\nDo menu F1 (victory-settings.txt): {}", s.from_menu.join(", "));
            }
            match &prepared {
                Some(Ok(min)) => line += &format!("\nPRELOAD SHADERS antes do início: {min:.1} min."),
                Some(Err(e)) => line += &format!("\nPRELOAD SHADERS: {e}; o jogo começou mesmo assim."),
                None => {}
            }
            line += &format!("\nLogs: {}", s.err_log.display());
            print(&line);
            0
        }
        Err(e) => {
            print(&format!("Falha ao iniciar: {e}"));
            win::message_box("Project Alpha: falha ao iniciar", &e, true);
            1
        }
    }
}

fn icon() -> egui::IconData {
    match image::load_from_memory(app::LOGO_PNG) {
        Ok(img) => {
            let img = img.resize_exact(64, 64, image::imageops::FilterType::Lanczos3).to_rgba8();
            egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() }
        }
        Err(_) => egui::IconData::default(),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    if has("--help") || has("-h") || has("/?") {
        print(HELP);
        return;
    }
    if has("--version") || has("-V") {
        print(&format!("Project Alpha launcher {}", app::VERSION));
        return;
    }
    if let Some(repo) = app::arg_value(&std::env::args().collect::<Vec<_>>(), "--gen-switches") {
        // the catalog the Avançado page shows, from the repository's sources
        let all: Vec<String> = std::env::args().collect();
        let k = all.iter().position(|a| a == "--gen-switches" || a.starts_with("--gen-switches=")).unwrap_or(0);
        let out = all.get(k + 2).filter(|a| !a.starts_with("--") && !all[k].contains('=')).cloned().unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "\\assets\\switches.json").to_string());
        match switches::write_catalog(std::path::Path::new(&repo), std::path::Path::new(&out)) {
            Ok(n) => print(&format!("{n} variáveis em {out}")),
            Err(e) => {
                print(&format!("Falha: {e}"));
                std::process::exit(1);
            }
        }
        return;
    }
    if has("--ai-dry-run") {
        // the body Configurar com IA would send, printed; nothing goes out
        let (mut cfg, _) = app::initial_config();
        if cfg.install_id.is_empty() {
            cfg.install_id = "00000000-0000-4000-8000-000000000000".into();
        }
        let install = paths::find_install(&cfg.repo_dir);
        let hw = hw::detect(install.as_ref(), &cfg.game_dir, &cfg.streamline_dir);
        let mut folders: Vec<(String, &'static str)> = vec![(cfg.game_dir.clone(), "<jogo>")];
        if let Some(i) = &install {
            folders.push((i.dir().display().to_string(), "<repo>"));
        }
        let runs: Vec<_> = history::load(&paths::history_path())
            .into_iter()
            .take(5)
            .map(|r| {
                let b = if r.log.is_empty() { None } else { ai::budget_line(&paths::logs_dir().join(format!("{}.err.log", r.log)), &folders) };
                (r, b)
            })
            .collect();
        let lang = app::arg_value(&std::env::args().collect::<Vec<_>>(), "--lang").unwrap_or_else(|| "pt-BR".into());
        let body = ai::request_body(&cfg.install_id, app::VERSION, &lang, &hw, &cfg, &runs);
        print(&serde_json::to_string_pretty(&body).unwrap_or_default());
        return;
    }
    if has("--session-dry-run") {
        // the report of the last run as a session report would send it (scrubbed); nothing goes out
        let (mut cfg, _) = app::initial_config();
        if cfg.install_id.is_empty() {
            cfg.install_id = "00000000-0000-4000-8000-000000000000".into();
        }
        let install = paths::find_install(&cfg.repo_dir);
        let hw = hw::detect(install.as_ref(), &cfg.game_dir, &cfg.streamline_dir);
        let Some(run) = history::load(&paths::history_path()).into_iter().next() else {
            print("Nenhuma sessão no histórico.");
            return;
        };
        let log = if run.log.is_empty() { String::new() } else { std::fs::read_to_string(paths::logs_dir().join(format!("{}.err.log", run.log))).unwrap_or_default() };
        let s = sessions::Scrub::from_env(&cfg.game_dir);
        let version = install.as_ref().and_then(|i| jobs::victory_version(&i.victory_exe(&cfg.build)));
        let commit = sessions::runtime_commit(&log, install.as_ref().and_then(|i| i.repo()), version.as_deref());
        print(&serde_json::to_string_pretty(&sessions::report(&cfg.install_id, &hw, &cfg, &run, &log, &s, &commit)).unwrap_or_default());
        return;
    }
    if has("--detect") {
        print(&detect_json());
        return;
    }
    if has("--play") {
        headless::language(app::arg_value(&args, "--lang").as_deref());
        match headless::parse(&args) {
            Ok(o) if o.headless() => std::process::exit(headless::run(&o)),
            Ok(o) => std::process::exit(play(&o)),
            Err(e) => {
                print(&format!("{e}

{HELP}"));
                std::process::exit(2);
            }
        }
    }
    let all: Vec<String> = std::env::args().collect();
    let size = app::arg_value(&all, "--size")
        .and_then(|s| {
            let (w, h) = s.split_once(['x', 'X'])?;
            Some([w.trim().parse::<f32>().ok()?.max(ui::MIN_WINDOW[0]), h.trim().parse::<f32>().ok()?.max(ui::MIN_WINDOW[1])])
        })
        .unwrap_or(ui::WINDOW);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Project Alpha")
            .with_app_id("ProjectAlpha")
            .with_inner_size(size)
            .with_min_inner_size(ui::MIN_WINDOW)
            .with_icon(icon())
            .with_resizable(true)
            .with_decorations(false)
            .with_transparent(false),
        ..Default::default()
    };
    let _ = eframe::run_native("Project Alpha", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))));
}
