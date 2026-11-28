//! The automatic settings and the reason for each, the same rules as launcher-sp\common.ps1
//! (Get-VnRecommendation). Measured on this project's RTX 4060 8 GB / 16 GB RAM / i5-14600KF:
//! Series X, ray tracing or frame generation used up the memory (the card overflowed into shared
//! memory, then the device hung); Series S + DLSS Performance + no frame generation + no ray
//! tracing ran 23 minutes stable at ~17-23 fps in the world; dropping a texture mip level helps
//! 8 GB cards.
use crate::hw::Hardware;
use serde::Serialize;

pub const DLSS_MODES: [&str; 5] = ["off", "dlaa", "quality", "balanced", "performance"];

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Settings {
    pub console: String,
    pub dlss: String,
    pub framegen: String,
    pub ray_tracing: bool,
    pub ray_tracing_allowed: bool,
    pub mip_drop: String,
    pub residency_off: bool,
    pub build: String,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Reasons {
    pub console: String,
    pub dlss: String,
    pub framegen: String,
    pub ray_tracing: String,
    pub mip_drop: String,
    pub residency_off: String,
    pub build: String,
    pub bar: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Recommendation {
    pub settings: Settings,
    pub reasons: Reasons,
    pub warnings: Vec<String>,
}

pub fn recommend(hw: &Hardware) -> Recommendation {
    let v = hw.gpu.vram_class_gb;
    let r = hw.ram.class_gb;
    let is_nv = hw.gpu.vendor == "NVIDIA";
    let gen = hw.gpu.rtx_generation;
    let rtx = is_nv && gen >= 20;
    let mut why = Reasons::default();

    let console = if v <= 10 || r <= 24 {
        why.console = format!("VRAM {v} GB / RAM {r} GB: o Series X esgotou a memória nos testes com 8 GB + 16 GB (GPU travou); Series S rodou 23 min estável.");
        "series-s"
    } else {
        why.console = format!("VRAM {v} GB e RAM {r} GB: folga suficiente para o Series X (imagem maior).");
        "series-x"
    };

    let dlss = if !rtx {
        why.dlss = if is_nv {
            "DLSS precisa de uma NVIDIA RTX: desligado (use o upscaler do próprio jogo).".into()
        } else {
            format!("GPU {} não tem DLSS: desligado (use o upscaler do próprio jogo).", hw.gpu.vendor)
        };
        "off"
    } else if !hw.paths.streamline_present {
        why.dlss = "Pasta do Streamline (sl.interposer.dll) não encontrada: DLSS desligado até configurá-la.".into();
        "off"
    } else if v <= 8 {
        why.dlss = format!("RTX com {v} GB: Desempenho renderiza menos pixels e economiza VRAM (configuração dos 23 min estáveis).");
        "performance"
    } else if v <= 12 {
        why.dlss = format!("RTX com {v} GB: Equilibrado é um meio-termo entre nitidez e memória.");
        "balanced"
    } else {
        why.dlss = format!("RTX com {v} GB: memória de sobra para Qualidade.");
        "quality"
    };

    let mut fg_miss = Vec::new();
    if !(is_nv && gen >= 40) {
        fg_miss.push("precisa RTX 40/50".to_string());
    }
    if !hw.hags {
        fg_miss.push("HAGS desligado".into());
    }
    if r < 32 {
        fg_miss.push(format!("RAM {r} GB (< 32)"));
    }
    if v < 12 {
        fg_miss.push(format!("VRAM {v} GB (< 12)"));
    }
    if dlss == "off" {
        fg_miss.push("DLSS desligado".into());
    }
    let framegen = if !fg_miss.is_empty() {
        why.framegen = format!("Desligada: {}. Nos testes com 8 GB/16 GB ela esgotou a memória.", fg_miss.join(", "));
        "0"
    } else {
        why.framegen = if gen >= 50 && v >= 16 {
            format!("RTX 50 com {v} GB: 2x recomendado; 3x/4x permitidos (custam mais memória).")
        } else {
            "RTX 40/50 + HAGS + RAM ≥ 32 GB + VRAM ≥ 12 GB: 2x.".into()
        };
        "2"
    };

    let rt_allowed = v >= 16 && r >= 32;
    why.ray_tracing = if rt_allowed {
        "Memória suficiente para testar, mas o ray tracing ainda é lento/quebrado no build: desligado por padrão.".into()
    } else {
        format!("Precisa VRAM ≥ 16 GB e RAM ≥ 32 GB (aqui {v} GB / {r} GB); nos testes esgotou a memória.")
    };

    let mip_drop = if v <= 6 {
        why.mip_drop = format!("VRAM {v} GB: texturas grandes começam 2 níveis abaixo para caber.");
        "2"
    } else if v <= 8 && r <= 16 {
        why.mip_drop = format!("VRAM {v} GB + RAM {r} GB: 1 nível fixo a menos nas texturas grandes ajuda placas de 8 GB.");
        "1"
    } else {
        why.mip_drop = format!("VRAM {v} GB / RAM {r} GB: adaptativo (o build escolhe 0/1/2 pelo orçamento da placa).");
        "auto"
    };

    why.residency_off = "Experimental: VICTORY_RESIDENCY_PRIORITY=0 (despejo por prioridade em investigação).".into();

    let build = if hw.paths.exe_release_present {
        why.build = "Build normal (mais rápido).".into();
        "release"
    } else if hw.paths.exe_diag_present {
        why.build = "Só o build diag foi encontrado (mais lento).".into();
        "diag"
    } else {
        why.build = "Nenhum victory.exe encontrado: compile com cargo build --release.".into();
        "release"
    };
    why.bar = "Janelas BAR / reserva de render targets: padrão do build (já se adapta a ≤ 20 GiB de RAM / Series S).".into();

    let mut warn = Vec::new();
    if r <= 16 {
        let apps: Vec<String> = hw.heavy_apps.iter().filter(|a| a.ram_mb >= 50).map(|a| format!("{} ~{} MB", a.name, a.ram_mb)).collect();
        let list = if apps.is_empty() { "nenhum aberto agora".to_string() } else { apps.join(", ") };
        warn.push(format!("RAM de {r} GB: feche Chrome/Discord/etc. antes de jogar ({list})."));
    }
    if !hw.hags {
        warn.push("HAGS (agendamento de GPU acelerado por hardware) desligado: geração de quadros indisponível.".into());
    }
    if hw.ram.free_gb < 6. {
        warn.push(format!("Só {} GB de RAM livre agora (< 6 GB): risco de falta de memória.", hw.ram.free_gb));
    }
    if hw.pagefile.total_gb < 16. {
        warn.push(format!("Arquivo de paginação com {} GB (< 16 GB): aumente para evitar falta de memória.", hw.pagefile.total_gb));
    }
    if hw.cpu.avx2 == Some(false) {
        warn.push("CPU sem AVX2 detectado: o build precisa de AVX2.".into());
    }
    if !hw.paths.streamline_present {
        warn.push(format!("Streamline não encontrado em {}: DLSS indisponível.", hw.paths.streamline_configured));
    } else if !hw.paths.streamline_found.eq_ignore_ascii_case(&hw.paths.streamline_configured) {
        warn.push(format!("Streamline não está em {}; usando {}.", hw.paths.streamline_configured, hw.paths.streamline_found));
    }
    if !hw.paths.exe_release_present && !hw.paths.exe_diag_present {
        warn.push("victory.exe não encontrado em target\\release nem target\\diag.".into());
    }
    if !hw.paths.game_valid {
        warn.push(format!("Pasta do jogo inválida: {} não tem {}.", hw.paths.game_dir, crate::paths::GAME_EXE));
    }
    if !hw.victory_running.is_empty() {
        let pids: Vec<String> = hw.victory_running.iter().map(u32::to_string).collect();
        warn.push(format!("victory.exe já está rodando (pid {}).", pids.join(", ")));
    }

    Recommendation {
        settings: Settings {
            console: console.into(),
            dlss: dlss.into(),
            framegen: framegen.into(),
            ray_tracing: false,
            ray_tracing_allowed: rt_allowed,
            mip_drop: mip_drop.into(),
            residency_off: true,
            build: build.into(),
        },
        reasons: why,
        warnings: warn,
    }
}

/// What the user turned on against the recommendation, in the words of the warning before Play
/// (as launcher-sp asks: Series X, frame generation, ray tracing).
pub fn risky(rec: &Settings, console: &str, framegen: &str, ray_tracing: bool) -> Vec<&'static str> {
    let mut v = Vec::new();
    if console == "series-x" && rec.console == "series-s" {
        v.push("Series X");
    }
    if framegen != "0" && rec.framegen == "0" {
        v.push("geração de quadros");
    }
    if ray_tracing && !rec.ray_tracing_allowed {
        v.push("ray tracing");
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hw::{HeavyApp, Hardware};

    fn pc(vram: u32, ram: u32, vendor: &str, gen: u32, hags: bool, streamline: bool) -> Hardware {
        let mut h = Hardware::default();
        h.gpu.vram_class_gb = vram;
        h.ram.class_gb = ram;
        h.ram.free_gb = 10.;
        h.pagefile.total_gb = 20.;
        h.gpu.vendor = vendor.into();
        h.gpu.rtx_generation = gen;
        h.hags = hags;
        h.paths.streamline_present = streamline;
        h.paths.streamline_configured = "C:\\sl".into();
        h.paths.streamline_found = if streamline { "C:\\sl".into() } else { String::new() };
        h.paths.exe_release_present = true;
        h.paths.game_valid = true;
        h
    }

    #[test]
    fn rtx_4060_8gb_16gb_is_the_tested_safe_setup() {
        let r = recommend(&pc(8, 16, "NVIDIA", 40, true, true));
        let s = &r.settings;
        assert_eq!((s.console.as_str(), s.dlss.as_str(), s.framegen.as_str(), s.mip_drop.as_str()), ("series-s", "performance", "0", "1"));
        assert!(!s.ray_tracing && !s.ray_tracing_allowed && s.residency_off);
        assert_eq!(s.build, "release");
        assert!(r.reasons.framegen.contains("RAM 16 GB (< 32)") && r.reasons.framegen.contains("VRAM 8 GB (< 12)"));
        assert!(r.warnings.iter().any(|w| w.starts_with("RAM de 16 GB")));
    }

    #[test]
    fn console_needs_room_on_both() {
        assert_eq!(recommend(&pc(10, 64, "NVIDIA", 40, true, true)).settings.console, "series-s", "VRAM <= 10");
        assert_eq!(recommend(&pc(16, 24, "NVIDIA", 40, true, true)).settings.console, "series-s", "RAM <= 24");
        assert_eq!(recommend(&pc(12, 32, "NVIDIA", 40, true, true)).settings.console, "series-x");
    }

    #[test]
    fn dlss_by_card() {
        let d = |v, vendor: &str, gen, sl| recommend(&pc(v, 32, vendor, gen, true, sl)).settings.dlss;
        assert_eq!(d(8, "NVIDIA", 30, true), "performance");
        assert_eq!(d(12, "NVIDIA", 30, true), "balanced");
        assert_eq!(d(16, "NVIDIA", 40, true), "quality");
        assert_eq!(d(16, "NVIDIA", 0, true), "off", "GTX: no DLSS");
        assert_eq!(d(16, "AMD", 0, true), "off");
        assert_eq!(d(16, "NVIDIA", 40, false), "off", "without Streamline");
        assert!(recommend(&pc(16, 32, "AMD", 0, true, true)).reasons.dlss.contains("GPU AMD"));
    }

    #[test]
    fn frame_generation_only_with_everything() {
        let fg = |v, r, gen, hags| recommend(&pc(v, r, "NVIDIA", gen, hags, true)).settings.framegen;
        assert_eq!(fg(12, 32, 40, true), "2");
        assert_eq!(fg(16, 32, 50, true), "2");
        assert!(recommend(&pc(16, 32, "NVIDIA", 50, true, true)).reasons.framegen.contains("3x/4x"));
        assert_eq!(fg(12, 32, 30, true), "0", "RTX 30");
        assert_eq!(fg(12, 32, 40, false), "0", "no HAGS");
        assert_eq!(fg(12, 16, 40, true), "0", "RAM < 32");
        assert_eq!(fg(8, 32, 40, true), "0", "VRAM < 12");
        assert_eq!(recommend(&pc(16, 32, "NVIDIA", 40, true, false)).settings.framegen, "0", "DLSS off");
    }

    #[test]
    fn ray_tracing_allowed_but_off() {
        let r = recommend(&pc(16, 32, "NVIDIA", 40, true, true));
        assert!(r.settings.ray_tracing_allowed && !r.settings.ray_tracing);
        assert!(!recommend(&pc(16, 16, "NVIDIA", 40, true, true)).settings.ray_tracing_allowed);
        assert!(!recommend(&pc(12, 64, "NVIDIA", 40, true, true)).settings.ray_tracing_allowed);
    }

    #[test]
    fn mip_drop_by_memory() {
        let m = |v, r| recommend(&pc(v, r, "NVIDIA", 40, true, true)).settings.mip_drop;
        assert_eq!(m(6, 32), "2");
        assert_eq!(m(4, 8), "2");
        assert_eq!(m(8, 16), "1");
        assert_eq!(m(8, 32), "auto");
        assert_eq!(m(12, 16), "auto");
    }

    #[test]
    fn build_follows_what_exists() {
        let mut h = pc(8, 16, "NVIDIA", 40, true, true);
        h.paths.exe_release_present = false;
        h.paths.exe_diag_present = true;
        assert_eq!(recommend(&h).settings.build, "diag");
        h.paths.exe_diag_present = false;
        let r = recommend(&h);
        assert_eq!(r.settings.build, "release");
        assert!(r.warnings.iter().any(|w| w.contains("victory.exe não encontrado")));
    }

    #[test]
    fn warnings() {
        let mut h = pc(8, 16, "NVIDIA", 40, false, true);
        h.heavy_apps = vec![HeavyApp { name: "chrome".into(), count: 9, ram_mb: 1800 }, HeavyApp { name: "Code".into(), count: 1, ram_mb: 20 }];
        h.ram.free_gb = 4.2;
        h.pagefile.total_gb = 8.;
        h.cpu.avx2 = Some(false);
        h.victory_running = vec![42];
        let w = recommend(&h).warnings;
        assert!(w[0].contains("chrome ~1800 MB") && !w[0].contains("Code"), "apps under 50 MB are not listed: {}", w[0]);
        for needle in ["HAGS", "4.2 GB de RAM livre", "paginação com 8 GB", "AVX2", "pid 42"] {
            assert!(w.iter().any(|x| x.contains(needle)), "{needle} missing in {w:?}");
        }
        assert!(recommend(&pc(16, 32, "NVIDIA", 40, true, true)).warnings.is_empty());
    }

    #[test]
    fn risky_overrides() {
        let rec = recommend(&pc(8, 16, "NVIDIA", 40, true, true)).settings;
        assert!(risky(&rec, "series-s", "0", false).is_empty());
        assert_eq!(risky(&rec, "series-x", "2", true), ["Series X", "geração de quadros", "ray tracing"]);
    }
}
