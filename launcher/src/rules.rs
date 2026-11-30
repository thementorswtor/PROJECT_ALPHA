//! The automatic settings and the reason for each (the rules the earlier PowerShell launcher
//! used). Measured on this project's RTX 4060 8 GB / 16 GB RAM / i5-14600KF:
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
        why.console = tf!("VRAM {v} GB / RAM {r} GB: o Series X esgotou a memória nos testes com 8 GB + 16 GB (GPU travou); Series S rodou 23 min estável.", "VRAM {v} GB / RAM {r} GB: Series X ran out of memory in the tests with 8 GB + 16 GB (the GPU hung); Series S ran 23 min stable.");
        "series-s"
    } else {
        why.console = tf!("VRAM {v} GB e RAM {r} GB: folga suficiente para o Series X (imagem maior).", "VRAM {v} GB and RAM {r} GB: enough headroom for Series X (a bigger picture).");
        "series-x"
    };

    let dlss = if !rtx {
        why.dlss = if is_nv {
            t!("DLSS precisa de uma NVIDIA RTX: desligado (use o upscaler do próprio jogo).", "DLSS needs an NVIDIA RTX: off (use the game's own upscaler).").into()
        } else {
            tf!("GPU {} não tem DLSS: desligado (use o upscaler do próprio jogo).", "A {} GPU has no DLSS: off (use the game's own upscaler).", hw.gpu.vendor)
        };
        "off"
    } else if !hw.paths.streamline_present {
        why.dlss = t!("Pasta do Streamline (sl.interposer.dll) não encontrada: DLSS desligado até configurá-la.", "Streamline folder (sl.interposer.dll) not found: DLSS off until it is set.").into();
        "off"
    } else if v <= 8 {
        why.dlss = tf!("RTX com {v} GB: Desempenho com o modelo M do DLSS renderiza menos pixels, economiza VRAM e fica perto da nitidez dos modos maiores (39% mais fps que o Equilibrado nas cenas pesadas).", "RTX with {v} GB: Performance with DLSS's model M renders fewer pixels, saves VRAM and looks close to the larger modes (39% more fps than Balanced in heavy scenes).");
        "performance"
    } else if v <= 12 {
        why.dlss = tf!("RTX com {v} GB: Equilibrado é um meio-termo entre nitidez e memória.", "RTX with {v} GB: Balanced is a middle ground between sharpness and memory.");
        "balanced"
    } else {
        why.dlss = tf!("RTX com {v} GB: memória de sobra para Qualidade.", "RTX with {v} GB: plenty of memory for Quality.");
        "quality"
    };

    let mut fg_miss = Vec::new();
    if !(is_nv && gen >= 40) {
        fg_miss.push(t!("precisa RTX 40/50", "needs RTX 40/50").to_string());
    }
    if !hw.hags {
        fg_miss.push(t!("HAGS desligado", "HAGS off").into());
    }
    if r < 32 {
        fg_miss.push(format!("RAM {r} GB (< 32)"));
    }
    if v < 12 {
        fg_miss.push(format!("VRAM {v} GB (< 12)"));
    }
    if dlss == "off" {
        fg_miss.push(t!("DLSS desligado", "DLSS off").into());
    }
    let framegen = if !fg_miss.is_empty() {
        why.framegen = tf!("Desligada: {}. Nos testes com 8 GB/16 GB ela esgotou a memória.", "Off: {}. In the tests with 8 GB/16 GB it ran out of memory.", fg_miss.join(", "));
        "0"
    } else {
        why.framegen = if gen >= 50 && v >= 16 {
            tf!("RTX 50 com {v} GB: 2x recomendado; 3x/4x permitidos (custam mais memória).", "RTX 50 with {v} GB: 2x recommended; 3x/4x allowed (they cost more memory).")
        } else {
            "RTX 40/50 + HAGS + RAM ≥ 32 GB + VRAM ≥ 12 GB: 2x.".into()
        };
        "2"
    };

    let rt_allowed = v >= 16 && r >= 32;
    why.ray_tracing = if rt_allowed {
        t!("Memória suficiente para testar, mas o ray tracing ainda é lento/quebrado no build: desligado por padrão.", "Enough memory to try, but ray tracing is still slow/broken in the build: off by default.").into()
    } else {
        tf!("Precisa VRAM ≥ 16 GB e RAM ≥ 32 GB (aqui {v} GB / {r} GB); nos testes esgotou a memória.", "Needs VRAM ≥ 16 GB and RAM ≥ 32 GB (here {v} GB / {r} GB); in the tests it ran out of memory.")
    };

    let mip_drop = if v <= 6 {
        why.mip_drop = tf!("VRAM {v} GB: texturas grandes começam 2 níveis abaixo para caber.", "VRAM {v} GB: big textures start 2 levels down to fit.");
        "2"
    } else if v <= 8 {
        // The card's memory is the limit, not the PC's: with 32 GB of RAM an 8 GB card that
        // overflows still moves textures over the bus each frame (an RTX 4060 + 32 GB ran below
        // the same card + 16 GB on "auto", 2026-11-29).
        why.mip_drop = tf!("VRAM {v} GB: 1 nível fixo a menos nas texturas grandes mantém uma placa de 8 GB dentro da memória dela, tenha o PC 16 ou 32 GB de RAM (o que passa da placa vai pela RAM e custa fps).", "VRAM {v} GB: 1 fixed level less on big textures keeps an 8 GB card within its own memory, whether the PC has 16 or 32 GB of RAM (what spills past the card goes through RAM and costs fps).");
        "1"
    } else {
        why.mip_drop = tf!("VRAM {v} GB / RAM {r} GB: adaptativo (o build escolhe 0/1/2 pelo orçamento da placa).", "VRAM {v} GB / RAM {r} GB: adaptive (the build picks 0/1/2 from the card's budget).");
        "auto"
    };

    why.residency_off = t!("Experimental: VICTORY_RESIDENCY_PRIORITY=0 (despejo por prioridade em investigação).", "Experimental: VICTORY_RESIDENCY_PRIORITY=0 (eviction by priority is being investigated).").into();

    let build = if hw.paths.exe_release_present {
        why.build = t!("Build normal (mais rápido).", "Normal build (faster).").into();
        "release"
    } else if hw.paths.exe_diag_present {
        why.build = t!("Só o build diag foi encontrado (mais lento).", "Only the diag build was found (slower).").into();
        "diag"
    } else {
        why.build = t!("Nenhum victory.exe encontrado: compile com cargo build --release.", "No victory.exe found: build it with cargo build --release.").into();
        "release"
    };
    why.bar = t!("Janelas BAR / reserva de render targets: padrão do build (já se adapta a ≤ 20 GiB de RAM / Series S).", "BAR windows / render target reserve: the build's default (it already adapts to ≤ 20 GiB of RAM / Series S).").into();

    let mut warn = Vec::new();
    if r <= 16 {
        let apps: Vec<String> = hw.heavy_apps.iter().filter(|a| a.ram_mb >= 50).map(|a| format!("{} ~{} MB", a.name, a.ram_mb)).collect();
        let list = if apps.is_empty() { t!("nenhum aberto agora", "none open now").to_string() } else { apps.join(", ") };
        warn.push(tf!("RAM de {r} GB: feche Chrome/Discord/etc. antes de jogar ({list}).", "{r} GB of RAM: close Chrome/Discord/etc. before playing ({list})."));
    }
    if !hw.hags {
        warn.push(t!("HAGS (agendamento de GPU acelerado por hardware) desligado: geração de quadros indisponível.", "HAGS (hardware-accelerated GPU scheduling) off: frame generation unavailable.").into());
    }
    if hw.ram.free_gb < 6. {
        warn.push(tf!("Só {} GB de RAM livre agora (< 6 GB): risco de falta de memória.", "Only {} GB of RAM free now (< 6 GB): risk of running out of memory.", hw.ram.free_gb));
    }
    if hw.pagefile.total_gb < 16. {
        warn.push(tf!("Arquivo de paginação com {} GB (< 16 GB): aumente para evitar falta de memória.", "Page file of {} GB (< 16 GB): raise it to avoid running out of memory.", hw.pagefile.total_gb));
    }
    if hw.cpu.avx2 == Some(false) {
        warn.push(t!("CPU sem AVX2 detectado: o build precisa de AVX2.", "CPU without AVX2 detected: the build needs AVX2.").into());
    }
    if !hw.paths.streamline_present {
        warn.push(tf!("Streamline não encontrado em {}: DLSS indisponível.", "Streamline not found in {}: DLSS unavailable.", hw.paths.streamline_configured));
    } else if !hw.paths.streamline_found.eq_ignore_ascii_case(&hw.paths.streamline_configured) {
        warn.push(tf!("Streamline não está em {}; usando {}.", "Streamline is not in {}; using {}.", hw.paths.streamline_configured, hw.paths.streamline_found));
    }
    if !hw.paths.exe_release_present && !hw.paths.exe_diag_present {
        warn.push(t!("victory.exe não encontrado em target\\release nem target\\diag.", "victory.exe not found in target\\release or target\\diag.").into());
    }
    if !hw.paths.game_valid {
        warn.push(tf!("Pasta do jogo inválida: {} não tem {}.", "Invalid game folder: {} has no {}.", hw.paths.game_dir, crate::paths::GAME_EXE));
    }
    if !hw.victory_running.is_empty() {
        let pids: Vec<String> = hw.victory_running.iter().map(u32::to_string).collect();
        warn.push(tf!("victory.exe já está rodando (pid {}).", "victory.exe is already running (pid {}).", pids.join(", ")));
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
/// (Series X, "framegen", ray tracing; the screens name them).
pub fn risky(rec: &Settings, console: &str, framegen: &str, ray_tracing: bool) -> Vec<&'static str> {
    let mut v = Vec::new();
    if console == "series-x" && rec.console == "series-s" {
        v.push("Series X");
    }
    if framegen != "0" && rec.framegen == "0" {
        v.push("framegen");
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
        assert_eq!(m(8, 32), "1", "an 8 GB card's memory is the limit whatever the RAM");
        assert_eq!(m(8, 64), "1");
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
        assert_eq!(risky(&rec, "series-x", "2", true), ["Series X", "framegen", "ray tracing"]);
    }
}
