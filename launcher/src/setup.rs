//! The Instalação flow: the GPU-specific files victory.exe fetches itself from official sources
//! (DLSS for NVIDIA RTX, AMD FSR 3 for the other cards, Microsoft's D3D12 runtime for Windows 10),
//! and the optional developer path: check and install the prerequisites (Git, Rust, the Visual
//! Studio C++ build tools, the Windows SDK, disk space), get the source and build it. Nothing here
//! downloads or installs without the player's click; installers bring their own UAC prompts.
use crate::hw::Hardware;
use std::path::{Path, PathBuf};

pub const REPO_GIT: &str = "https://github.com/thementorswtor/PROJECT_ALPHA.git";
pub const REPO_ZIP: &str = "https://github.com/thementorswtor/PROJECT_ALPHA/archive/refs/heads/main.zip";
/// What a source build needs on disk (toolchain + target folder), in GB.
pub const NEED_GB: f64 = 8.;

// ---------------------------------------------------------------- GPU files

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    Dlss,
    Fsr,
    D3d12,
}

impl Piece {
    /// victory.exe's command that fetches it (never get-mfg).
    pub fn cmd(self) -> &'static str {
        match self {
            Piece::Dlss => "get-dlss",
            Piece::Fsr => "get-fsr",
            Piece::D3d12 => "get-d3d12",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Piece::Dlss => t!("NVIDIA DLSS e geração de quadros (Streamline)", "NVIDIA DLSS and frame generation (Streamline)"),
            Piece::Fsr => t!("AMD FSR 3 (geração de quadros)", "AMD FSR 3 (frame generation)"),
            Piece::D3d12 => t!("Direct3D 12 Agility (Microsoft)", "Direct3D 12 Agility (Microsoft)"),
        }
    }
    pub fn source(self) -> &'static str {
        match self {
            Piece::Dlss => "github.com/NVIDIAGameWorks/Streamline",
            Piece::Fsr => "github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK",
            Piece::D3d12 => "nuget.org (Microsoft.Direct3D.D3D12)",
        }
    }
    pub fn size_mb(self) -> u32 {
        match self {
            Piece::Dlss => 70,
            Piece::Fsr => 30,
            Piece::D3d12 => 22,
        }
    }
    pub fn job(self) -> crate::jobs::Kind {
        match self {
            Piece::Dlss => crate::jobs::Kind::Dlss,
            Piece::Fsr => crate::jobs::Kind::Fsr,
            Piece::D3d12 => crate::jobs::Kind::D3d12,
        }
    }
}

/// Where victory.exe's `get-fsr` puts AMD's files, and the ones it needs.
pub fn fsr_present(exe_dir: Option<&Path>) -> bool {
    const FILES: [&str; 2] = ["amd_fidelityfx_loader_dx12.dll", "amd_fidelityfx_framegeneration_dx12.dll"];
    let mut dirs = vec![crate::paths::victory_home().join("amd-fidelityfx")];
    if let Some(d) = exe_dir {
        dirs.push(d.join("fidelityfx"));
        dirs.push(d.to_path_buf());
    }
    dirs.iter().any(|d| FILES.iter().all(|f| d.join(f).is_file()))
}

/// One GPU file: what, whether this PC needs it (or it is just recommended), whether it is there.
#[derive(Clone, Debug, PartialEq)]
pub struct Need {
    pub piece: Piece,
    pub required: bool,
    pub present: bool,
}

/// The files for this PC: DLSS on an NVIDIA RTX, FSR 3 on any other card, D3D12 on Windows 10
/// (recommended on 11).
pub fn needs(hw: &Hardware, dlss_present: bool, fsr: bool, d3d12_present: bool) -> Vec<Need> {
    let mut v = Vec::new();
    if hw.gpu.vendor == "NVIDIA" && hw.gpu.rtx_generation > 0 {
        v.push(Need { piece: Piece::Dlss, required: true, present: dlss_present });
    } else {
        v.push(Need { piece: Piece::Fsr, required: false, present: fsr });
    }
    let win10 = hw.windows.build_number > 0 && hw.windows.build_number < 22000;
    v.push(Need { piece: Piece::D3d12, required: win10, present: d3d12_present });
    v
}

/// The verdict of `victory.exe upscaler-check`: Ok, a warning, or not run.
pub fn upscaler_verdict(out: &str) -> (bool, String) {
    let low = out.to_ascii_lowercase();
    let bad = ["not supported", "unsupported", "failed", "error", "not found", "missing"].iter().any(|w| low.contains(w));
    let line = out.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(200).collect();
    (!bad && !out.trim().is_empty(), line)
}

// ---------------------------------------------------------------- the developer path

/// PATH as the registry has it now (machine + user, %VARS% expanded), so a tool installed a
/// minute ago is found without a restart. `PROJECT_ALPHA_SETUP_PATH` replaces it (tests).
pub fn fresh_path() -> String {
    if let Ok(p) = std::env::var("PROJECT_ALPHA_SETUP_PATH") {
        return p;
    }
    let machine = crate::win::reg_text(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment", "Path").unwrap_or_default();
    let user = crate::win::reg_text_user("Environment", "Path").unwrap_or_default();
    let joined = [machine, user, std::env::var("PATH").unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(";");
    expand(&joined)
}

/// `%NAME%` replaced by the environment variable (left as is when unset).
pub fn expand(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('%') {
        out += &rest[..a];
        let after = &rest[a + 1..];
        match after.find('%') {
            Some(z) if z > 0 => {
                let name = &after[..z];
                match std::env::var(name) {
                    Ok(v) => out += &v,
                    Err(_) => out += &format!("%{name}%"),
                }
                rest = &after[z + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out + rest
}

/// A program on `path` (with .exe), or one of the extra places.
pub fn which(name: &str, path: &str, extra: &[PathBuf]) -> Option<PathBuf> {
    let file = if name.ends_with(".exe") { name.to_string() } else { format!("{name}.exe") };
    std::env::split_paths(path).chain(extra.iter().cloned()).map(|d| d.join(&file)).find(|p| p.is_file())
}

/// The first line a program prints for `args` (stdout, then stderr), with a 15 s limit.
pub fn first_line(program: &Path, args: &[&str], path: &str) -> Option<String> {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new(program);
    cmd.args(args).env("PATH", path).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    crate::win::quiet(&mut cmd);
    let child = cmd.spawn().ok()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    let out = rx.recv_timeout(std::time::Duration::from_secs(15)).ok()?.ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    text.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| l.chars().take(120).collect())
}

/// One prerequisite.
#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub id: &'static str,
    pub name: &'static str,
    /// What it reported (`git version 2.47.1`), the path found, or None when missing.
    pub found: Option<String>,
    /// winget's package id, when winget can install it.
    pub winget: Option<&'static str>,
    /// The official download page.
    pub page: &'static str,
}

/// What a source build needs, checked now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prereqs {
    pub tools: Vec<Tool>,
    pub winget: Option<String>,
    pub free_gb: Option<f64>,
    pub target: PathBuf,
}

impl Prereqs {
    pub fn tool(&self, id: &str) -> Option<&Tool> {
        self.tools.iter().find(|t| t.id == id)
    }
    pub fn all_found(&self) -> bool {
        self.tools.iter().all(|t| t.found.is_some()) && self.free_gb.is_none_or(|g| g >= NEED_GB)
    }
}

pub fn vswhere() -> PathBuf {
    let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
    PathBuf::from(pf86).join("Microsoft Visual Studio").join("Installer").join("vswhere.exe")
}

/// The Windows 10/11 SDK's include folder, when one is installed.
pub fn windows_sdk() -> Option<String> {
    let key = r"SOFTWARE\Microsoft\Windows Kits\Installed Roots";
    let root = crate::win::reg_text(key, "KitsRoot10").or_else(|| crate::win::reg_text(r"SOFTWARE\WOW6432Node\Microsoft\Windows Kits\Installed Roots", "KitsRoot10"))?;
    let inc = Path::new(&root).join("Include");
    let mut versions: Vec<String> = std::fs::read_dir(&inc).ok()?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("10.")).collect();
    versions.sort();
    versions.pop().map(|v| format!("Windows SDK {v}"))
}

/// Free space on the drive of `dir` (or its nearest existing parent), in GB.
pub fn free_gb(dir: &Path) -> Option<f64> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let mut d = dir.to_path_buf();
    while !d.exists() {
        if !d.pop() {
            return None;
        }
    }
    let w: Vec<u16> = d.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
    let mut free = 0u64;
    // SAFETY: a plain query with a NUL-terminated path.
    let ok = unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then(|| free as f64 / 1e9)
}

/// The default source folder: %USERPROFILE%\ProjectAlpha-src.
pub fn default_source_dir() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\")).join("ProjectAlpha-src")
}

/// Checks every prerequisite (runs `git --version` and friends: call it off the UI thread).
pub fn check(target: &Path) -> Prereqs {
    let path = fresh_path();
    let cargo_home = std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(".cargo").join("bin"));
    let extra: Vec<PathBuf> = cargo_home.into_iter().collect();
    let ver = |name: &str, args: &[&str]| which(name, &path, &extra).and_then(|p| first_line(&p, args, &path));
    let vs = {
        let w = vswhere();
        if w.is_file() {
            first_line(&w, &["-products", "*", "-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property", "installationPath"], &path).filter(|l| !l.is_empty())
        } else {
            None
        }
    };
    let tools = vec![
        Tool { id: "git", name: "Git", found: ver("git", &["--version"]), winget: Some("Git.Git"), page: "https://git-scm.com/download/win" },
        Tool { id: "rustup", name: "Rust (rustup)", found: ver("rustup", &["--version"]), winget: Some("Rustlang.Rustup"), page: "https://rustup.rs" },
        Tool { id: "cargo", name: "Cargo", found: ver("cargo", &["--version"]), winget: None, page: "https://rustup.rs" },
        Tool { id: "vs", name: "Visual Studio Build Tools (C++)", found: vs, winget: Some("Microsoft.VisualStudio.2022.BuildTools"), page: "https://visualstudio.microsoft.com/visual-cpp-build-tools/" },
        Tool { id: "sdk", name: "Windows SDK", found: windows_sdk(), winget: None, page: "https://developer.microsoft.com/windows/downloads/windows-sdk/" },
    ];
    Prereqs { tools, winget: ver("winget", &["--version"]), free_gb: free_gb(target), target: target.to_path_buf() }
}

/// winget's arguments for a package. `accept`: the license acceptance flags, only after the
/// player saw that they accept the packages' licenses.
pub fn winget_args(id: &str, accept: bool) -> Vec<String> {
    let mut a: Vec<String> = vec!["install".into(), "--id".into(), id.into(), "-e".into()];
    if id == "Microsoft.VisualStudio.2022.BuildTools" {
        a.extend(["--override".into(), "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended".into()]);
    }
    if accept {
        a.extend(["--accept-source-agreements".into(), "--accept-package-agreements".into()]);
    }
    a
}

/// How many packages a lock file names (the build's progress denominator).
pub fn lock_packages(repo: &Path) -> usize {
    std::fs::read_to_string(repo.join("Cargo.lock")).map(|t| t.matches("[[package]]").count()).unwrap_or(0)
}

/// Common build failures and what to do, from the output's last lines.
pub fn build_hint(lines: &[String]) -> Option<&'static str> {
    let text = lines.join("\n").to_ascii_lowercase();
    if text.contains("link.exe") && (text.contains("not found") || text.contains("failed")) || text.contains("msvc") && text.contains("not found") {
        Some(t!("Falta o compilador C++ da Microsoft (link.exe): instale o Visual Studio Build Tools com a carga \"Desenvolvimento para desktop com C++\".", "Microsoft's C++ compiler is missing (link.exe): install Visual Studio Build Tools with the \"Desktop development with C++\" workload."))
    } else if text.contains("os error 112") || text.contains("no space left") || text.contains("not enough space") {
        Some(t!("Disco cheio: libere espaço (a compilação precisa de cerca de 8 GB) e tente de novo.", "Disk full: free some space (the build needs about 8 GB) and try again."))
    } else if text.contains("windows.h") || text.contains("kernel32.lib") || text.contains("windows sdk") {
        Some(t!("Falta o Windows SDK: instale-o pelo Visual Studio Installer (componente Windows 11 SDK).", "The Windows SDK is missing: install it from the Visual Studio Installer (Windows 11 SDK component)."))
    } else if text.contains("could not compile") {
        Some(t!("Um pacote não compilou: veja as últimas linhas; atualizar o código-fonte (git pull) costuma resolver.", "A package did not build: see the last lines; updating the source (git pull) often fixes it."))
    } else {
        None
    }
}

/// What a `git pull --ff-only` that failed says.
pub fn pull_blocked(lines: &[String]) -> bool {
    let t = lines.join("\n").to_ascii_lowercase();
    t.contains("would be overwritten") || t.contains("not possible to fast-forward") || t.contains("diverging") || t.contains("please commit your changes")
}

/// Extracts GitHub's branch zip (one top folder) into `dest`.
pub fn unzip_source(zip_path: &Path, dest: &Path) -> Result<usize, String> {
    let f = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    let mut n = 0;
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(|e| e.to_string())?;
        let Some(name) = e.enclosed_name() else { continue };
        let rel: PathBuf = name.components().skip(1).collect();
        if rel.as_os_str().is_empty() {
            continue;
        }
        let out = dest.join(rel);
        if e.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        } else {
            if let Some(p) = out.parent() {
                std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            let mut o = std::fs::File::create(&out).map_err(|e| e.to_string())?;
            std::io::copy(&mut e, &mut o).map_err(|e| e.to_string())?;
            n += 1;
        }
    }
    Ok(n)
}

/// Downloads the main branch's zip from GitHub into `dest` (when Git is missing).
pub fn download_source(dest: &Path) -> Result<usize, String> {
    let resp = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(600)).build().get(REPO_ZIP).set("User-Agent", "ProjectAlpha-Launcher").call().map_err(|e| e.to_string())?;
    let tmp = std::env::temp_dir().join(format!("project-alpha-src-{}.zip", std::process::id()));
    {
        let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        std::io::copy(&mut resp.into_reader(), &mut f).map_err(|e| e.to_string())?;
    }
    let r = unzip_source(&tmp, dest);
    let _ = std::fs::remove_file(&tmp);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_files_per_card() {
        let mut hw = Hardware::default();
        hw.gpu.vendor = "NVIDIA".into();
        hw.gpu.rtx_generation = 40;
        hw.windows.build_number = 22631;
        let n = needs(&hw, false, false, false);
        assert_eq!(n[0], Need { piece: Piece::Dlss, required: true, present: false });
        assert!(!n[1].required, "D3D12 only recommended on Windows 11");
        hw.gpu.vendor = "AMD".into();
        hw.gpu.rtx_generation = 0;
        hw.windows.build_number = 19045;
        let n = needs(&hw, false, true, false);
        assert_eq!(n[0].piece, Piece::Fsr);
        assert!(n[0].present);
        assert!(n[1].required, "Windows 10 needs the D3D12 runtime");
        hw.gpu.vendor = "NVIDIA".into(); // a GTX: no DLSS
        assert_eq!(needs(&hw, false, false, false)[0].piece, Piece::Fsr);
        for p in [Piece::Dlss, Piece::Fsr, Piece::D3d12] {
            assert_ne!(p.cmd(), "get-mfg");
        }
    }

    #[test]
    fn missing_tools_with_an_empty_path() {
        let path = "";
        assert_eq!(which("git", path, &[]), None);
        let empty = std::env::temp_dir().join(format!("pa-nopath-{}", std::process::id()));
        std::fs::create_dir_all(&empty).unwrap();
        assert_eq!(which("cargo", &empty.display().to_string(), &[]), None);
        let fake = empty.join("git.exe");
        std::fs::write(&fake, b"").unwrap();
        assert_eq!(which("git", &empty.display().to_string(), &[]), Some(fake));
        let _ = std::fs::remove_dir_all(empty);
        std::env::set_var("PA_SETUP_TEST_VAR", "C:\\x");
        assert_eq!(expand("%PA_SETUP_TEST_VAR%\\bin;%NOPE_NOT_SET%;50%"), "C:\\x\\bin;%NOPE_NOT_SET%;50%");
    }

    #[test]
    fn installs_and_hints() {
        assert_eq!(winget_args("Git.Git", false), ["install", "--id", "Git.Git", "-e"]);
        let vs = winget_args("Microsoft.VisualStudio.2022.BuildTools", true);
        assert!(vs.contains(&"--override".to_string()) && vs.last().unwrap() == "--accept-package-agreements");
        assert!(build_hint(&["error: linker `link.exe` not found".into()]).is_some());
        assert!(build_hint(&["error: failed to write (os error 112)".into()]).is_some());
        assert!(pull_blocked(&["error: Your local changes to the following files would be overwritten by merge:".into()]));
        assert!(!pull_blocked(&["Already up to date.".into()]));
        let (ok, _) = upscaler_verdict("DLSS: supported\nDLSS Frame Generation: supported");
        assert!(ok);
        assert!(!upscaler_verdict("DLSS Frame Generation: not supported on this GPU").0);
        assert!(!upscaler_verdict("").0);
    }

    #[test]
    fn prerequisites_on_this_pc() {
        // whatever this PC has: the check runs and names every tool
        let p = check(&std::env::temp_dir());
        let ids: Vec<&str> = p.tools.iter().map(|t| t.id).collect();
        assert_eq!(ids, ["git", "rustup", "cargo", "vs", "sdk"]);
        assert!(p.free_gb.is_some());
        // with nothing on PATH the command-line tools are missing
        std::env::set_var("PROJECT_ALPHA_SETUP_PATH", "");
        let p = check(&std::env::temp_dir());
        std::env::remove_var("PROJECT_ALPHA_SETUP_PATH");
        assert!(p.tool("git").unwrap().found.is_none());
    }
}
