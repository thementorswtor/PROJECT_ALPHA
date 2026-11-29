//! The checks before Play (adapted from ScarlettPort's verify.rs): what would stop the game, or
//! make it likely to fall over, each with a plain fix the launcher can do or explain.
use crate::config::Choices;
use crate::hw::Hardware;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Ok,
    Warn,
    Bad,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    None,
    PickGame,
    PickRepo,
    /// cargo build of the chosen build.
    Build,
    CopyD3d12(PathBuf),
    /// victory.exe get-d3d12 or scripts\get-d3d12.ps1.
    FetchD3d12,
    /// scripts\get-nvidia-sdks.ps1 (what Get-NVIDIA-DLSS.cmd runs).
    FetchDlss,
    OpenGraphicsSettings,
    OpenPagefileSettings,
    /// The heavy apps, each closed after asking.
    CloseApps,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub level: Level,
    pub title: String,
    pub detail: String,
    pub fix: Fix,
    pub fix_label: String,
}

fn check(level: Level, title: impl Into<String>, detail: impl Into<String>, fix: Fix, fix_label: &str) -> Check {
    Check { level, title: title.into(), detail: detail.into(), fix, fix_label: fix_label.into() }
}

/// What the checks look at besides the detection.
pub struct Inputs<'a> {
    pub hw: &'a Hardware,
    pub choices: &'a Choices,
    pub repo_found: bool,
    /// A release folder (victory.exe beside the launcher): nothing to build, no repository.
    pub portable: bool,
    pub exe_present: bool,
    pub exe_path: String,
    pub d3d12_present: bool,
    pub d3d12_sources: Vec<PathBuf>,
    /// victory.exe has `get-d3d12`, or the repository has scripts\get-d3d12.ps1.
    pub d3d12_fetch: bool,
    pub cargo: bool,
    pub dlss_script: bool,
    pub streamline_present: bool,
}

pub fn run(i: &Inputs) -> Vec<Check> {
    use Level::*;
    let mut v = Vec::new();
    let hw = i.hw;
    let game = i.choices.game_dir.trim();
    if crate::paths::valid_game(std::path::Path::new(game)) {
        v.push(check(Ok, t!("Pasta do jogo", "Game folder"), game, Fix::None, ""));
    } else if game.is_empty() {
        v.push(check(Bad, t!("Pasta do jogo", "Game folder"), tf!("Escolha a pasta que tem {}.", "Choose the folder that has {}.", crate::paths::GAME_EXE), Fix::PickGame, t!("Escolher pasta", "Choose folder")));
    } else {
        v.push(check(Bad, t!("Pasta do jogo", "Game folder"), tf!("{game} não tem {}.", "{game} has no {}.", crate::paths::GAME_EXE), Fix::PickGame, t!("Escolher pasta", "Choose folder")));
    }

    if i.portable && i.exe_present {
        v.push(check(Ok, "victory.exe", tf!("{} (incluído na versão)", "{} (included in the release)", i.exe_path), Fix::None, ""));
    } else if i.portable {
        v.push(check(Bad, "victory.exe", tf!("Não encontrado: {}. Extraia de novo o .zip da versão inteiro (victory.exe fica ao lado do ProjectAlpha.exe).", "Not found: {}. Extract the release .zip again, all of it (victory.exe sits beside ProjectAlpha.exe).", i.exe_path), Fix::None, ""));
    } else if !i.repo_found {
        v.push(check(Bad, t!("Repositório", "Repository"), t!("A pasta do repositório (com Cargo.toml e apps\\victory) não foi encontrada.", "The repository folder (with Cargo.toml and apps\\victory) was not found."), Fix::PickRepo, t!("Escolher pasta", "Choose folder")));
    } else if i.exe_present {
        v.push(check(Ok, "victory.exe", i.exe_path.clone(), Fix::None, ""));
    } else if i.cargo {
        v.push(check(Bad, "victory.exe", tf!("Não compilado: {}. A compilação leva alguns minutos e usa bastante RAM.", "Not built: {}. Building takes a few minutes and uses a lot of RAM.", i.exe_path), Fix::Build, t!("Compilar", "Build")));
    } else {
        v.push(check(Bad, "victory.exe", tf!("Não compilado: {}. Instale o Rust (rustup.rs) e rode cargo build --release -p victory --locked no repositório.", "Not built: {}. Install Rust (rustup.rs) and run cargo build --release -p victory --locked in the repository.", i.exe_path), Fix::None, ""));
    }

    if i.exe_present {
        let win10 = hw.windows.build_number > 0 && hw.windows.build_number < 22000;
        if i.d3d12_present {
            v.push(check(Ok, "Direct3D 12 (Agility)", t!("D3D12\\D3D12Core.dll ao lado do victory.exe.", "D3D12\\D3D12Core.dll beside victory.exe."), Fix::None, ""));
        } else {
            let level = if win10 { Bad } else { Warn };
            let why = if win10 {
                t!("Falta D3D12\\D3D12Core.dll ao lado do victory.exe: no Windows 10 o Direct3D 12 do sistema recusa os shaders traduzidos e o jogo fecha no início.", "D3D12\\D3D12Core.dll is missing beside victory.exe: on Windows 10 the system's Direct3D 12 refuses the translated shaders and the game closes at start.")
            } else {
                t!("Falta D3D12\\D3D12Core.dll ao lado do victory.exe. O Windows 11 costuma dar conta, mas o runtime novo da Microsoft evita recusas de shaders.", "D3D12\\D3D12Core.dll is missing beside victory.exe. Windows 11 usually copes, but Microsoft's newer runtime avoids shader refusals.")
            };
            match i.d3d12_sources.first() {
                Some(src) => v.push(check(level, "Direct3D 12 (Agility)", tf!("{why} Há uma cópia em {}.", "{why} There is a copy in {}.", src.display()), Fix::CopyD3d12(src.clone()), t!("Copiar", "Copy"))),
                None if i.d3d12_fetch => v.push(check(level, "Direct3D 12 (Agility)", tf!("{why} Pode ser baixado da Microsoft (nuget.org, ~22 MB).", "{why} It can be downloaded from Microsoft (nuget.org, ~22 MB)."), Fix::FetchD3d12, t!("Baixar", "Download"))),
                None => v.push(check(level, "Direct3D 12 (Agility)", tf!("{why} Rode scripts\\get-d3d12.ps1 do repositório.", "{why} Run the repository's scripts\\get-d3d12.ps1."), Fix::None, "")),
            }
        }
    }

    let wants_dlss = i.choices.dlss != "off";
    if i.streamline_present {
        v.push(check(Ok, "DLSS (Streamline)", t!("Arquivos da NVIDIA encontrados.", "NVIDIA's files found."), Fix::None, ""));
    } else {
        let level = if wants_dlss { Bad } else { Warn };
        let detail = if wants_dlss { t!("DLSS está ligado, mas sl.interposer.dll não foi encontrado. Baixe os arquivos da NVIDIA (~70 MB) ou desligue o DLSS.", "DLSS is on, but sl.interposer.dll was not found. Download NVIDIA's files (~70 MB) or turn DLSS off.") } else { t!("Sem os arquivos da NVIDIA o DLSS e a geração de quadros ficam indisponíveis (o jogo roda com o upscaler dele).", "Without NVIDIA's files DLSS and frame generation are unavailable (the game runs with its own upscaler).") };
        if i.dlss_script {
            v.push(check(level, "DLSS (Streamline)", detail, Fix::FetchDlss, t!("Baixar", "Download")));
        } else {
            v.push(check(level, "DLSS (Streamline)", detail, Fix::None, ""));
        }
    }

    if i.choices.framegen != "0" && !hw.hags {
        v.push(check(Warn, "HAGS", t!("Geração de quadros ligada, mas o agendamento de GPU acelerado por hardware está desligado (Configurações > Sistema > Tela > Gráficos). Precisa reiniciar o PC depois.", "Frame generation is on, but hardware-accelerated GPU scheduling is off (Settings > System > Display > Graphics). The PC needs a restart afterwards."), Fix::OpenGraphicsSettings, t!("Abrir", "Open")));
    }

    if hw.cpu.avx2 == Some(false) {
        v.push(check(Bad, "CPU", t!("O processador não tem AVX2, que o build exige.", "The processor has no AVX2, which the build requires."), Fix::None, ""));
    }

    if hw.ram.free_gb < 6. {
        v.push(check(Warn, t!("RAM livre", "Free RAM"), tf!("Só {:.1} GB livres agora (< 6 GB): o jogo pode fechar por falta de memória. Feche apps pesados.", "Only {:.1} GB free now (< 6 GB): the game may close for lack of memory. Close heavy apps.", hw.ram.free_gb), Fix::None, ""));
    } else {
        v.push(check(Ok, t!("RAM livre", "Free RAM"), tf!("{:.1} GB livres de {:.1} GB.", "{:.1} GB free of {:.1} GB.", hw.ram.free_gb, hw.ram.total_gb), Fix::None, ""));
    }

    let heavy: Vec<String> = hw.heavy_apps.iter().filter(|a| a.ram_mb >= 100).map(|a| format!("{} ~{} MB", a.name, a.ram_mb)).collect();
    if !heavy.is_empty() {
        v.push(check(Warn, t!("Apps pesados abertos", "Heavy apps open"), heavy.join(", "), Fix::CloseApps, t!("Fechar...", "Close...")));
    }

    if hw.pagefile.total_gb < 16. {
        v.push(check(Warn, t!("Arquivo de paginação", "Page file"), tf!("{:.1} GB (< 16 GB): aumente para evitar falta de memória (Sistema > Avançado > Desempenho > Memória virtual).", "{:.1} GB (< 16 GB): raise it to avoid running out of memory (System > Advanced > Performance > Virtual memory).", hw.pagefile.total_gb), Fix::OpenPagefileSettings, t!("Abrir", "Open")));
    }

    if !hw.game_running.is_empty() {
        let pids: Vec<String> = hw.game_running.iter().map(u32::to_string).collect();
        v.push(check(Warn, t!("Jogo já aberto", "Game already open"), tf!("victory.exe já está rodando (pid {}). Iniciar outro pode esgotar a memória.", "victory.exe is already running (pid {}). Starting another can run out of memory.", pids.join(", ")), Fix::None, ""));
    } else if !hw.victory_running.is_empty() {
        v.push(check(Warn, t!("Preparação de shaders rodando", "Shader preparation running"), t!("Uma preparação de shaders está rodando. Jogar ao mesmo tempo pode esgotar a memória: espere ela terminar (ou pare-a).", "A shader preparation is running. Playing at the same time can run out of memory: wait for it to finish (or stop it)."), Fix::None, ""));
    }
    v
}

pub fn worst(v: &[Check]) -> Level {
    v.iter().map(|c| c.level).max().unwrap_or(Level::Ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choices(game: &str, dlss: &str, fg: &str) -> Choices {
        Choices {
            game_dir: game.into(),
            streamline_dir: String::new(),
            build: "release".into(),
            console: "series-s".into(),
            dlss: dlss.into(),
            framegen: fg.into(),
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
        }
    }

    fn healthy() -> Hardware {
        let mut h = Hardware::default();
        h.ram.free_gb = 9.;
        h.ram.total_gb = 16.;
        h.pagefile.total_gb = 24.;
        h.hags = true;
        h.windows.build_number = 22631;
        h.cpu.avx2 = Some(true);
        h
    }

    fn inputs<'a>(hw: &'a Hardware, c: &'a Choices) -> Inputs<'a> {
        Inputs { hw, choices: c, repo_found: true, portable: false, exe_present: true, exe_path: "x".into(), d3d12_present: true, d3d12_sources: vec![], d3d12_fetch: true, cargo: true, dlss_script: true, streamline_present: true }
    }

    #[test]
    fn missing_game_and_exe_block_play() {
        let hw = healthy();
        let c = choices("", "performance", "0");
        let mut i = inputs(&hw, &c);
        i.exe_present = false;
        let v = run(&i);
        assert_eq!(worst(&v), Level::Bad);
        assert!(v.iter().any(|c| c.fix == Fix::PickGame));
        assert!(v.iter().any(|c| c.fix == Fix::Build));
        assert!(!v.iter().any(|c| c.title.contains("Direct3D")), "no D3D12 check without the exe");
        i.cargo = false;
        assert!(run(&i).iter().any(|c| c.title == "victory.exe" && c.fix == Fix::None && c.detail.contains("cargo build --release -p victory --locked")));
        i.repo_found = false;
        assert!(run(&i).iter().any(|c| c.fix == Fix::PickRepo));
    }

    #[test]
    fn d3d12_copy_fetch_or_explain() {
        let mut hw = healthy();
        let c = choices("", "off", "0");
        let mut i = inputs(&hw, &c);
        i.d3d12_present = false;
        i.d3d12_sources = vec![PathBuf::from("C:\\agility\\D3D12")];
        let d = run(&i).into_iter().find(|c| c.title.contains("Direct3D")).unwrap();
        assert_eq!((d.level, d.fix), (Level::Warn, Fix::CopyD3d12(PathBuf::from("C:\\agility\\D3D12"))));
        i.d3d12_sources.clear();
        assert_eq!(run(&i).into_iter().find(|c| c.title.contains("Direct3D")).unwrap().fix, Fix::FetchD3d12);
        hw.windows.build_number = 19045;
        let mut i = inputs(&hw, &c);
        i.d3d12_present = false;
        i.d3d12_fetch = false;
        let d = run(&i).into_iter().find(|c| c.title.contains("Direct3D")).unwrap();
        assert_eq!((d.level, d.fix), (Level::Bad, Fix::None), "Windows 10 needs it");
    }

    #[test]
    fn dlss_and_frame_generation() {
        let mut hw = healthy();
        hw.hags = false;
        let c = choices("", "performance", "2");
        let mut i = inputs(&hw, &c);
        i.streamline_present = false;
        let v = run(&i);
        let sl = v.iter().find(|c| c.title.starts_with("DLSS")).unwrap();
        assert_eq!((sl.level, &sl.fix), (Level::Bad, &Fix::FetchDlss));
        assert!(v.iter().any(|c| c.title == "HAGS" && c.level == Level::Warn));
        let off = choices("", "off", "0");
        let mut i = inputs(&hw, &off);
        i.streamline_present = false;
        assert_eq!(run(&i).iter().find(|c| c.title.starts_with("DLSS")).unwrap().level, Level::Warn);
    }

    #[test]
    fn memory_apps_pagefile_and_running_game() {
        let mut hw = healthy();
        hw.ram.free_gb = 3.5;
        hw.pagefile.total_gb = 8.;
        hw.heavy_apps = vec![crate::hw::HeavyApp { name: "chrome".into(), count: 3, ram_mb: 900 }, crate::hw::HeavyApp { name: "Code".into(), count: 1, ram_mb: 40 }];
        hw.victory_running = vec![7];
        hw.game_running = vec![7];
        let c = choices("", "off", "0");
        let v = run(&inputs(&hw, &c));
        let get = |t: &str| v.iter().find(|c| c.title == t).unwrap().clone();
        assert_eq!(get("RAM livre").level, Level::Warn);
        assert_eq!(get("Apps pesados abertos").detail, "chrome ~900 MB");
        assert_eq!(get("Arquivo de paginação").fix, Fix::OpenPagefileSettings);
        assert!(get("Jogo já aberto").detail.contains("pid 7"));
        // only a preparation running: no "game open", a preparation warning instead
        let mut prep = hw.clone();
        prep.game_running.clear();
        let v2 = run(&inputs(&prep, &c));
        assert!(v2.iter().all(|c| c.title != "Jogo já aberto"));
        assert!(v2.iter().any(|c| c.title == "Preparação de shaders rodando" && c.level == Level::Warn));
        hw.cpu.avx2 = Some(false);
        assert!(run(&inputs(&hw, &c)).iter().any(|c| c.title == "CPU" && c.level == Level::Bad));
    }
}
