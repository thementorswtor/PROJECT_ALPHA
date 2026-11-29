//! What the PC has (as the earlier PowerShell launcher read it): the GPU and its memory
//! (the driver's registry `HardwareInformation.qwMemorySize`, nvidia-smi as a second opinion), the
//! RTX generation, RAM, the page file, the CPU, Windows, hardware-accelerated GPU scheduling
//! (HAGS), Resizable BAR (nvidia-smi's BAR1 size), heavy apps and the repository's files.
use crate::paths;
use crate::win;
use serde::Serialize;
use std::path::{Path, PathBuf};

const GIB: f64 = 1024. * 1024. * 1024.;
const CLASS_KEY: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";

/// Apps that hold a lot of RAM while the game needs it (process names, no .exe).
pub const HEAVY_APPS: [&str; 28] = [
    "chrome", "msedge", "firefox", "opera", "opera_gx", "brave", "vivaldi", "Discord", "steamwebhelper", "obs64", "obs32", "Spotify", "ms-teams", "Teams",
    "slack", "EpicGamesLauncher", "EpicWebHelper", "Battle.net", "EADesktop", "WhatsApp", "Telegram", "cargo", "rustc", "rust-analyzer", "Code", "devenv",
    "Photoshop", "Adobe Premiere Pro",
];

#[derive(Serialize, Clone, Debug, Default)]
pub struct Gpu {
    pub name: String,
    pub vendor: String,
    pub vram_bytes: u64,
    pub vram_gb: f64,
    pub vram_class_gb: u32,
    pub vram_source: String,
    pub rtx_generation: u32,
    pub driver: String,
    pub others: Vec<String>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Ram {
    pub total_gb: f64,
    pub class_gb: u32,
    pub free_gb: f64,
    pub commit_limit_gb: f64,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Pagefile {
    pub total_gb: f64,
    pub files: Vec<String>,
    pub system_managed: Option<bool>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Cpu {
    pub name: String,
    pub cores: u32,
    pub logical: u32,
    pub avx2: Option<bool>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Windows {
    pub product: String,
    pub version: String,
    pub build: String,
    pub build_number: u32,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct HeavyApp {
    pub name: String,
    pub count: u32,
    pub ram_mb: u64,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Paths {
    pub repo: String,
    pub repo_found: bool,
    pub game_dir: String,
    pub game_valid: bool,
    pub streamline_configured: String,
    pub streamline_found: String,
    pub streamline_present: bool,
    pub exe_release: String,
    pub exe_release_present: bool,
    pub exe_diag: String,
    pub exe_diag_present: bool,
    pub menu_file: String,
    pub menu_file_present: bool,
    pub cache_dir: String,
    pub data_dir: String,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Hardware {
    pub gpu: Gpu,
    pub ram: Ram,
    pub pagefile: Pagefile,
    pub cpu: Cpu,
    pub windows: Windows,
    pub hags: bool,
    pub hags_raw: Option<u64>,
    pub resizable_bar: String,
    pub bar1_mb: u64,
    pub heavy_apps: Vec<HeavyApp>,
    /// Every victory.exe (the game, a preparation and its helper processes).
    pub victory_running: Vec<u32>,
    /// The game alone (`victory.exe run` / `play`), see `game_running`.
    pub game_running: Vec<u32>,
    pub paths: Paths,
}

/// RTX generation from the adapter name (20, 30, 40, 50; 0 when not an RTX), as Get-VnRtxGen:
/// `RTX 4060` 40, `RTX PRO 6000` 50, `RTX 5000 Ada` 40, `RTX A4000` 30, Quadro/TITAN RTX 20.
pub fn rtx_generation(name: &str) -> u32 {
    let up = name.to_ascii_uppercase();
    let afters: Vec<&str> = up.match_indices("RTX").map(|(i, _)| up[i + 3..].trim_start()).collect();
    let digits = |s: &str, n: usize| s.len() >= n && s.as_bytes()[..n].iter().all(u8::is_ascii_digit);
    for a in &afters {
        let b = a.as_bytes();
        if digits(a, 4) && (b'2'..=b'5').contains(&b[0]) && b[1] == b'0' && (b'5'..=b'9').contains(&b[2]) && b[3] == b'0' {
            return (b[0] - b'0') as u32 * 10;
        }
    }
    for a in &afters {
        if let Some(rest) = a.strip_prefix("PRO") {
            if digits(rest.trim_start(), 4) {
                return 50;
            }
        }
    }
    for a in &afters {
        if digits(a, 4) && a[4..].trim_start().starts_with("ADA") {
            return 40;
        }
    }
    for a in &afters {
        if let Some(rest) = a.strip_prefix('A') {
            if digits(rest, 3) {
                return 30;
            }
        }
    }
    let squash: String = up.split_whitespace().collect::<Vec<_>>().join("");
    if squash.contains("QUADRORTX") || squash.contains("TITANRTX") {
        return 20;
    }
    0
}

/// NVIDIA's Windows driver version 32.0.15.6094 is driver 560.94: the last five digits.
pub fn nvidia_driver(wmi: &str) -> String {
    let digits: String = wmi.chars().filter(char::is_ascii_digit).collect();
    if digits.len() < 5 {
        return wmi.to_string();
    }
    let last = &digits[digits.len() - 5..];
    format!("{}.{}", last[..3].parse::<u32>().unwrap_or(0), &last[3..])
}

/// Size in GB rounded to a whole class (8 GB card, 16 GB PC).
pub fn class_gb(bytes: u64) -> u32 {
    (bytes as f64 / GIB).round() as u32
}

fn gb1(bytes: u64) -> f64 {
    (bytes as f64 / GIB * 10.).round() / 10.
}

/// `name, memory.total, driver_version` from `nvidia-smi --query-gpu=... --format=csv,noheader,nounits`.
pub fn parse_smi_query(out: &str) -> Option<(String, u64, String)> {
    let line = out.lines().next()?;
    let f: Vec<&str> = line.split(',').map(str::trim).collect();
    (f.len() >= 3).then(|| (f[0].to_string(), f[1].parse().unwrap_or(0), f[2].to_string()))
}

/// The BAR1 total (MiB) from `nvidia-smi -q -d MEMORY`.
pub fn parse_bar1(out: &str) -> Option<u64> {
    let at = out.find("BAR1 Memory Usage")?;
    let rest = &out[at..];
    let t = rest.find("Total")?;
    let after = rest[t + 5..].trim_start().strip_prefix(':')?.trim_start();
    let num: String = after.chars().take_while(char::is_ascii_digit).collect();
    num.parse().ok()
}

fn vendor_of(device_id: &str) -> (&'static str, String, String) {
    let up = device_id.to_ascii_uppercase();
    let get = |tag: &str| up.find(tag).map(|i| up[i + tag.len()..].chars().take(4).collect::<String>()).unwrap_or_default();
    let (ven, dev) = (get("VEN_"), get("DEV_"));
    let vendor = match ven.as_str() {
        "10DE" => "NVIDIA",
        "1002" => "AMD",
        "8086" => "Intel",
        "1414" => "Microsoft",
        _ => "",
    };
    (vendor, ven, dev)
}

/// Runs a program quietly and returns its standard output, or None (missing, failed, too slow).
pub fn capture(exe: &Path, args: &[&str], timeout: std::time::Duration) -> Option<String> {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new(exe);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    win::quiet(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut out, &mut s);
        s
    });
    let end = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(30)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    reader.join().ok()
}

fn nvidia_smi() -> Option<PathBuf> {
    let windir = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    let pf = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Program Files"));
    let mut cands = vec![windir.join("System32").join("nvidia-smi.exe"), pf.join("NVIDIA Corporation").join("NVSMI").join("nvidia-smi.exe")];
    if let Some(path) = std::env::var_os("PATH") {
        cands.extend(std::env::split_paths(&path).map(|d| d.join("nvidia-smi.exe")));
    }
    cands.into_iter().find(|c| c.is_file())
}

struct ClassEntry {
    desc: String,
    matching: String,
    qw: u64,
    dw: u64,
    driver: String,
    key: String,
}

fn class_entries() -> Vec<ClassEntry> {
    win::reg_subkeys(CLASS_KEY)
        .into_iter()
        .filter(|k| k.len() == 4 && k.chars().all(|c| c.is_ascii_digit()))
        .map(|k| {
            let path = format!("{CLASS_KEY}\\{k}");
            ClassEntry {
                desc: win::reg_text(&path, "DriverDesc").unwrap_or_default(),
                matching: win::reg_text(&path, "MatchingDeviceId").unwrap_or_default().to_ascii_lowercase(),
                qw: win::reg_u64(&path, "HardwareInformation.qwMemorySize").unwrap_or(0),
                dw: win::reg_u64(&path, "HardwareInformation.MemorySize").unwrap_or(0),
                driver: win::reg_text(&path, "DriverVersion").unwrap_or_default(),
                key: k,
            }
        })
        .collect()
}

struct GpuEntry {
    name: String,
    vendor: String,
    pci: bool,
    vram: u64,
    source: String,
    driver_wmi: String,
}

fn gpus() -> Vec<GpuEntry> {
    let class = class_entries();
    let mut list = Vec::new();
    for a in win::adapters() {
        let (vendor, ven, dev) = vendor_of(&a.device_id);
        let tag = format!("ven_{}&dev_{}", ven.to_ascii_lowercase(), dev.to_ascii_lowercase());
        let reg = class.iter().find(|c| !ven.is_empty() && c.matching.contains(&tag)).or_else(|| class.iter().find(|c| c.desc == a.name));
        // The adapter's own video key holds the same HardwareInformation values.
        let vqw = win::reg_u64(&a.key, "HardwareInformation.qwMemorySize").unwrap_or(0);
        let (vram, source) = match reg {
            Some(r) if r.qw > 0 => (r.qw, tf!("registro (qwMemorySize, {})", "registry (qwMemorySize, {})", r.key)),
            _ if vqw > 0 => (vqw, t!("registro (qwMemorySize, chave de vídeo)", "registry (qwMemorySize, video key)").to_string()),
            Some(r) if r.dw > 0 => (r.dw, tf!("registro (MemorySize, {})", "registry (MemorySize, {})", r.key)),
            _ => (0, String::new()),
        };
        let driver_wmi = reg.map(|r| r.driver.clone()).filter(|d| !d.is_empty()).or_else(|| win::reg_text(&a.key, "DriverVersion")).unwrap_or_default();
        list.push(GpuEntry { name: a.name.clone(), vendor: vendor.to_string(), pci: a.device_id.to_ascii_uppercase().starts_with("PCI\\"), vram, source, driver_wmi });
    }
    // Laptops: an NVIDIA GPU without outputs of its own may not be listed as a display adapter.
    if !list.iter().any(|g| g.vendor == "NVIDIA") {
        for c in class.iter().filter(|c| c.matching.contains("ven_10de") && c.qw > 0) {
            list.push(GpuEntry { name: c.desc.clone(), vendor: "NVIDIA".into(), pci: true, vram: c.qw, source: tf!("registro (qwMemorySize, {})", "registry (qwMemorySize, {})", c.key), driver_wmi: c.driver.clone() });
        }
    }
    list
}

/// The heavy apps running now, biggest first (all processes of one name together).
pub fn heavy_apps() -> Vec<HeavyApp> {
    let mut groups: Vec<HeavyApp> = Vec::new();
    for p in win::processes() {
        let stem = p.exe.strip_suffix(".exe").or_else(|| p.exe.strip_suffix(".EXE")).unwrap_or(&p.exe);
        let Some(name) = HEAVY_APPS.iter().find(|n| n.eq_ignore_ascii_case(stem)) else { continue };
        let mb = win::working_set(p.pid) / (1024 * 1024);
        match groups.iter_mut().find(|g| g.name == *name) {
            Some(g) => {
                g.count += 1;
                g.ram_mb += mb;
            }
            None => groups.push(HeavyApp { name: name.to_string(), count: 1, ram_mb: mb }),
        }
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.ram_mb));
    groups
}

/// Every victory.exe: the game, but also a preparation (preload, shaders, warm) and the
/// helper processes warm starts. What must not run beside another one goes by this.
pub fn victory_running() -> Vec<u32> {
    win::pids_named("victory.exe")
}

/// The victory.exe processes that are the game: started as `run` (by this launcher) or `play`.
/// A preparation's processes are not, so a launcher opened while one prepares shaders does not
/// say "Jogando". A command line that cannot be read counts as the game (the safe side).
pub fn game_running() -> Vec<u32> {
    victory_running().into_iter().filter(|&pid| win::command_line(pid).is_none_or(|c| is_game_command(&c))).collect()
}

/// `"C:\x\victory.exe" run "G:\game\x.exe" --execute` -> true; `victory.exe preload G:\game`,
/// `victory.exe warm --used`, a warm helper -> false.
pub fn is_game_command(command_line: &str) -> bool {
    let c = command_line.trim_start();
    // past the program, quoted or not
    let rest = match c.strip_prefix('"') {
        Some(q) => q.split_once('"').map_or("", |(_, r)| r),
        None => c.split_once(char::is_whitespace).map_or("", |(_, r)| r),
    };
    matches!(rest.split_whitespace().next(), Some("run" | "play"))
}

/// The page file size: the commit limit less the RAM (what Windows has set up now), and the
/// files the registry names.
fn pagefile(mem: &win::Memory) -> Pagefile {
    let mm = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";
    let files: Vec<String> = match win::reg_value(mm, "PagingFiles") {
        Some(win::RegValue::Multi(v)) => v,
        Some(v) => v.as_text().into_iter().collect(),
        None => Vec::new(),
    };
    let managed = (!files.is_empty()).then(|| files.iter().any(|f| f.starts_with("?:") || f.trim_end().ends_with(" 0 0")));
    let names = files.iter().map(|f| f.split_whitespace().next().unwrap_or(f).to_string()).collect();
    Pagefile { total_gb: gb1(mem.commit_limit.saturating_sub(mem.total)), files: names, system_managed: managed }
}

/// The paths part, cheap enough to refresh on its own (folders picked, a build finished).
pub fn paths_info(install: Option<&paths::Install>, game_dir: &str, streamline_dir: &str) -> Paths {
    let repo = install.and_then(|i| i.repo());
    let sl_conf = if streamline_dir.trim().is_empty() { paths::default_streamline(repo).display().to_string() } else { streamline_dir.trim().to_string() };
    let sl_found = paths::find_streamline(&sl_conf, repo);
    let rel = install.map(|i| i.victory_exe("release"));
    // a release folder has one victory.exe (release)
    let diag = repo.map(|r| paths::victory_exe(r, "diag"));
    let menu = install.map(|i| i.menu_file());
    let s = |p: &Option<PathBuf>| p.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
    let present = |p: &Option<PathBuf>| p.as_ref().is_some_and(|p| p.is_file());
    Paths {
        repo: install.map(|i| i.dir().display().to_string()).unwrap_or_default(),
        repo_found: install.is_some(),
        game_dir: game_dir.to_string(),
        game_valid: paths::valid_game(Path::new(game_dir)),
        streamline_configured: sl_conf,
        streamline_present: sl_found.is_some(),
        streamline_found: sl_found.map(|p| p.display().to_string()).unwrap_or_default(),
        exe_release_present: present(&rel),
        exe_release: s(&rel),
        exe_diag_present: present(&diag),
        exe_diag: s(&diag),
        menu_file_present: present(&menu),
        menu_file: s(&menu),
        cache_dir: paths::cache_dir().display().to_string(),
        data_dir: paths::data_dir().display().to_string(),
    }
}

/// Everything the panel shows and the rules read.
pub fn detect(install: Option<&paths::Install>, game_dir: &str, streamline_dir: &str) -> Hardware {
    let all = gpus();
    let pci: Vec<&GpuEntry> = all.iter().filter(|g| g.pci && g.vendor != "Microsoft").collect();
    fn best<'a>(v: &[&'a GpuEntry]) -> Option<&'a GpuEntry> {
        v.iter().copied().max_by_key(|g| g.vram)
    }
    let nv: Vec<&GpuEntry> = pci.iter().copied().filter(|g| g.vendor == "NVIDIA").collect();
    let all_refs: Vec<&GpuEntry> = all.iter().collect();
    let gpu = best(&nv).or_else(|| best(&pci)).or_else(|| best(&all_refs));

    let is_nv = gpu.is_some_and(|g| g.vendor == "NVIDIA");
    let smi = if is_nv { nvidia_smi() } else { None };
    let t = std::time::Duration::from_secs(6);
    let query = smi.as_ref().and_then(|e| capture(e, &["--query-gpu=name,memory.total,driver_version", "--format=csv,noheader,nounits"], t)).and_then(|o| parse_smi_query(&o));
    let bar1 = smi.as_ref().and_then(|e| capture(e, &["-q", "-d", "MEMORY"], t)).and_then(|o| parse_bar1(&o)).unwrap_or(0);

    let mut vram = gpu.map_or(0, |g| g.vram);
    let mut vram_src = gpu.map(|g| g.source.clone()).unwrap_or_default();
    if let Some((_, mb, _)) = &query {
        if *mb > 0 && vram <= 4 * 1024 * 1024 * 1024 {
            vram = mb * 1024 * 1024;
            vram_src = "nvidia-smi".into();
        }
    }
    let driver = match (gpu, &query) {
        (Some(_), Some((_, _, d))) if !d.is_empty() => d.clone(),
        (Some(g), _) if g.vendor == "NVIDIA" => nvidia_driver(&g.driver_wmi),
        (Some(g), _) => g.driver_wmi.clone(),
        _ => String::new(),
    };
    let rtx = if is_nv { gpu.map_or(0, |g| rtx_generation(&g.name)) } else { 0 };
    let rebar = if bar1 > 0 { if bar1 > 256 { "ligado" } else { "desligado" } } else { "desconhecido" };

    let mem = win::memory();
    let nt = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build = win::reg_text(nt, "CurrentBuild").unwrap_or_default();
    let build_number: u32 = build.parse().unwrap_or(0);
    let ubr = win::reg_u64(nt, "UBR");
    let mut product = win::reg_text(nt, "ProductName").unwrap_or_default();
    if build_number >= 22000 {
        product = product.replace("Windows 10", "Windows 11");
    }
    let hags_raw = win::reg_u64(r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode");
    let cpu_name = win::reg_text(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").unwrap_or_default();
    let logical = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(0);

    Hardware {
        gpu: Gpu {
            name: gpu.map(|g| g.name.clone()).unwrap_or_else(|| "desconhecida".into()),
            vendor: gpu.map(|g| g.vendor.clone()).unwrap_or_default(),
            vram_bytes: vram,
            vram_gb: gb1(vram),
            vram_class_gb: class_gb(vram),
            vram_source: vram_src,
            rtx_generation: rtx,
            driver,
            others: all.iter().filter(|g| gpu.is_some_and(|b| b.name != g.name)).map(|g| g.name.clone()).collect(),
        },
        ram: Ram { total_gb: gb1(mem.total), class_gb: class_gb(mem.total), free_gb: gb1(mem.free), commit_limit_gb: gb1(mem.commit_limit) },
        pagefile: pagefile(&mem),
        cpu: Cpu { name: cpu_name, cores: win::physical_cores().unwrap_or(0), logical, avx2: Some(std::arch::is_x86_feature_detected!("avx2")) },
        windows: Windows {
            product,
            version: win::reg_text(nt, "DisplayVersion").unwrap_or_default(),
            build: match ubr {
                Some(u) => format!("{build}.{u}"),
                None => build.clone(),
            },
            build_number,
        },
        hags: hags_raw == Some(2),
        hags_raw,
        resizable_bar: rebar.into(),
        bar1_mb: bar1,
        heavy_apps: heavy_apps(),
        victory_running: victory_running(),
        game_running: game_running(),
        paths: paths_info(install, game_dir, streamline_dir),
    }
}

impl Hardware {
    /// Refreshes what changes from one minute to the next (free RAM, heavy apps, victory.exe).
    pub fn refresh_live(&mut self) {
        let mem = win::memory();
        self.ram.free_gb = gb1(mem.free);
        self.heavy_apps = heavy_apps();
        self.victory_running = victory_running();
        self.game_running = game_running();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_is_told_from_a_preparation() {
        // the launcher's start, victory play, the F1 restart (launch.rs: run ... --execute)
        assert!(is_game_command(r#""G:\VN-work\target\release\victory.exe" run "G:\MyGame_v1\PROJECT_ALPHA\game_scarlett_master.exe" --execute --console series-s"#));
        assert!(is_game_command(r"C:\Games\ProjectAlpha\victory.exe play"));
        // a preparation and warm's helper processes (warm.rs: warm --these 1,2,3)
        assert!(!is_game_command(r#""G:\ProjectAlpha-v0.2.1\victory.exe" preload G:\MyGame_v1\PROJECT_ALPHA"#));
        assert!(!is_game_command(r#""G:\x\victory.exe" warm --used"#));
        assert!(!is_game_command(r#""G:\x\victory.exe" warm --these 4,8,15"#));
        assert!(!is_game_command(r#""G:\x\victory.exe" shaders G:\game --jobs 6"#));
        assert!(!is_game_command(r"victory.exe --version"));
        assert!(!is_game_command(""));
        // a game folder named "run" is not the command
        assert!(!is_game_command(r#""G:\run\victory.exe" preload "G:\run""#));
    }

    #[test]
    fn rtx_generations() {
        assert_eq!(rtx_generation("NVIDIA GeForce RTX 4060"), 40);
        assert_eq!(rtx_generation("NVIDIA GeForce RTX 4060 Laptop GPU"), 40);
        assert_eq!(rtx_generation("NVIDIA GeForce RTX 5090"), 50);
        assert_eq!(rtx_generation("NVIDIA GeForce RTX 3050 Ti"), 30);
        assert_eq!(rtx_generation("NVIDIA GeForce RTX 2080 SUPER"), 20);
        assert_eq!(rtx_generation("nvidia geforce rtx 3070"), 30, "case-insensitive, as PowerShell's -match");
        assert_eq!(rtx_generation("NVIDIA RTX PRO 6000 Blackwell"), 50);
        assert_eq!(rtx_generation("NVIDIA RTX 5000 Ada Generation"), 40);
        assert_eq!(rtx_generation("NVIDIA RTX A4000"), 30);
        assert_eq!(rtx_generation("Quadro RTX 5000"), 20);
        assert_eq!(rtx_generation("NVIDIA TITAN RTX"), 20);
        assert_eq!(rtx_generation("NVIDIA GeForce GTX 1660 SUPER"), 0);
        assert_eq!(rtx_generation("AMD Radeon RX 7800 XT"), 0);
        assert_eq!(rtx_generation("NVIDIA GeForce RTX 4000"), 0, "not a GeForce model number");
    }

    #[test]
    fn driver_versions() {
        assert_eq!(nvidia_driver("32.0.15.6094"), "560.94");
        assert_eq!(nvidia_driver("32.0.15.8129"), "581.29");
        assert_eq!(nvidia_driver("31.0.10.0501"), "5.01", "leading zeros dropped, as PowerShell's [int]");
        assert_eq!(nvidia_driver("1.2"), "1.2");
    }

    #[test]
    fn smi_output() {
        assert_eq!(parse_smi_query("NVIDIA GeForce RTX 4060, 8188, 581.29\r\n"), Some(("NVIDIA GeForce RTX 4060".into(), 8188, "581.29".into())));
        assert_eq!(parse_smi_query("garbage"), None);
        let q = "    FB Memory Usage\n        Total                             : 8188 MiB\n    BAR1 Memory Usage\n        Total                             : 8192 MiB\n        Used : 1 MiB\n";
        assert_eq!(parse_bar1(q), Some(8192));
        assert_eq!(parse_bar1("    BAR1 Memory Usage\n        Total : 256 MiB\n"), Some(256));
        assert_eq!(parse_bar1("nothing"), None);
    }

    #[test]
    fn classes_round() {
        assert_eq!(class_gb(8_585_740_288), 8);
        assert_eq!(class_gb(17_064_542_208), 16);
        assert_eq!(class_gb(0), 0);
    }

    #[test]
    fn vendors_from_device_ids() {
        assert_eq!(vendor_of(r"PCI\VEN_10DE&DEV_2882&SUBSYS_00000000&REV_A1").0, "NVIDIA");
        assert_eq!(vendor_of(r"PCI\VEN_10DE&DEV_2882&SUBSYS").2, "2882");
        assert_eq!(vendor_of(r"ROOT\BasicDisplay").0, "");
    }
}
