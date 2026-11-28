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
        v.push(check(Ok, "Pasta do jogo", game, Fix::None, ""));
    } else if game.is_empty() {
        v.push(check(Bad, "Pasta do jogo", format!("Escolha a pasta que tem {}.", crate::paths::GAME_EXE), Fix::PickGame, "Escolher pasta"));
    } else {
        v.push(check(Bad, "Pasta do jogo", format!("{game} não tem {}.", crate::paths::GAME_EXE), Fix::PickGame, "Escolher pasta"));
    }

    if !i.repo_found {
        v.push(check(Bad, "Repositório", "A pasta do repositório (com Cargo.toml e apps\\victory) não foi encontrada.", Fix::PickRepo, "Escolher pasta"));
    } else if i.exe_present {
        v.push(check(Ok, "victory.exe", i.exe_path.clone(), Fix::None, ""));
    } else if i.cargo {
        v.push(check(Bad, "victory.exe", format!("Não compilado: {}. A compilação leva alguns minutos e usa bastante RAM.", i.exe_path), Fix::Build, "Compilar"));
    } else {
        v.push(check(Bad, "victory.exe", format!("Não compilado: {}. Instale o Rust (rustup.rs) e rode cargo build --release -p victory --locked no repositório.", i.exe_path), Fix::None, ""));
    }

    if i.exe_present {
        let win10 = hw.windows.build_number > 0 && hw.windows.build_number < 22000;
        if i.d3d12_present {
            v.push(check(Ok, "Direct3D 12 (Agility)", "D3D12\\D3D12Core.dll ao lado do victory.exe.", Fix::None, ""));
        } else {
            let level = if win10 { Bad } else { Warn };
            let why = if win10 {
                "Falta D3D12\\D3D12Core.dll ao lado do victory.exe: no Windows 10 o Direct3D 12 do sistema recusa os shaders traduzidos e o jogo fecha no início."
            } else {
                "Falta D3D12\\D3D12Core.dll ao lado do victory.exe. O Windows 11 costuma dar conta, mas o runtime novo da Microsoft evita recusas de shaders."
            };
            match i.d3d12_sources.first() {
                Some(src) => v.push(check(level, "Direct3D 12 (Agility)", format!("{why} Há uma cópia em {}.", src.display()), Fix::CopyD3d12(src.clone()), "Copiar")),
                None if i.d3d12_fetch => v.push(check(level, "Direct3D 12 (Agility)", format!("{why} Pode ser baixado da Microsoft (nuget.org, ~22 MB)."), Fix::FetchD3d12, "Baixar")),
                None => v.push(check(level, "Direct3D 12 (Agility)", format!("{why} Rode scripts\\get-d3d12.ps1 do repositório."), Fix::None, "")),
            }
        }
    }

    let wants_dlss = i.choices.dlss != "off";
    if i.streamline_present {
        v.push(check(Ok, "DLSS (Streamline)", "Arquivos da NVIDIA encontrados.", Fix::None, ""));
    } else {
        let level = if wants_dlss { Bad } else { Warn };
        let detail = if wants_dlss { "DLSS está ligado, mas sl.interposer.dll não foi encontrado. Baixe os arquivos da NVIDIA (~70 MB) ou desligue o DLSS." } else { "Sem os arquivos da NVIDIA o DLSS e a geração de quadros ficam indisponíveis (o jogo roda com o upscaler dele)." };
        if i.dlss_script {
            v.push(check(level, "DLSS (Streamline)", detail, Fix::FetchDlss, "Baixar"));
        } else {
            v.push(check(level, "DLSS (Streamline)", detail, Fix::None, ""));
        }
    }

    if i.choices.framegen != "0" && !hw.hags {
        v.push(check(Warn, "HAGS", "Geração de quadros ligada, mas o agendamento de GPU acelerado por hardware está desligado (Configurações > Sistema > Tela > Gráficos). Precisa reiniciar o PC depois.", Fix::OpenGraphicsSettings, "Abrir"));
    }

    if hw.cpu.avx2 == Some(false) {
        v.push(check(Bad, "CPU", "O processador não tem AVX2, que o build exige.", Fix::None, ""));
    }

    if hw.ram.free_gb < 6. {
        v.push(check(Warn, "RAM livre", format!("Só {:.1} GB livres agora (< 6 GB): o jogo pode fechar por falta de memória. Feche apps pesados.", hw.ram.free_gb), Fix::None, ""));
    } else {
        v.push(check(Ok, "RAM livre", format!("{:.1} GB livres de {:.1} GB.", hw.ram.free_gb, hw.ram.total_gb), Fix::None, ""));
    }

    let heavy: Vec<String> = hw.heavy_apps.iter().filter(|a| a.ram_mb >= 100).map(|a| format!("{} ~{} MB", a.name, a.ram_mb)).collect();
    if !heavy.is_empty() {
        v.push(check(Warn, "Apps pesados abertos", heavy.join(", "), Fix::CloseApps, "Fechar..."));
    }

    if hw.pagefile.total_gb < 16. {
        v.push(check(Warn, "Arquivo de paginação", format!("{:.1} GB (< 16 GB): aumente para evitar falta de memória (Sistema > Avançado > Desempenho > Memória virtual).", hw.pagefile.total_gb), Fix::OpenPagefileSettings, "Abrir"));
    }

    if !hw.victory_running.is_empty() {
        let pids: Vec<String> = hw.victory_running.iter().map(u32::to_string).collect();
        v.push(check(Warn, "Jogo já aberto", format!("victory.exe já está rodando (pid {}). Iniciar outro pode esgotar a memória.", pids.join(", ")), Fix::None, ""));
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
        Inputs { hw, choices: c, repo_found: true, exe_present: true, exe_path: "x".into(), d3d12_present: true, d3d12_sources: vec![], d3d12_fetch: true, cargo: true, dlss_script: true, streamline_present: true }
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
        let c = choices("", "off", "0");
        let v = run(&inputs(&hw, &c));
        let get = |t: &str| v.iter().find(|c| c.title == t).unwrap().clone();
        assert_eq!(get("RAM livre").level, Level::Warn);
        assert_eq!(get("Apps pesados abertos").detail, "chrome ~900 MB");
        assert_eq!(get("Arquivo de paginação").fix, Fix::OpenPagefileSettings);
        assert!(get("Jogo já aberto").detail.contains("pid 7"));
        hw.cpu.avx2 = Some(false);
        assert!(run(&inputs(&hw, &c)).iter().any(|c| c.title == "CPU" && c.level == Level::Bad));
    }
}
