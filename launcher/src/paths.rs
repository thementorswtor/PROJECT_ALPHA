//! Where things are: the repository (victory.exe, the F1 menu's file, NVIDIA's files), VIctory's
//! folders under %LOCALAPPDATA%\victory, and VILauncher's settings and folders when it is installed.
use std::path::{Path, PathBuf};

pub const GAME_EXE: &str = "game_scarlett_master.exe";
/// VILauncher's project whose switches a start uses.
pub const VILAUNCHER_PROJECT: &str = "trustno1-coder/victory-nvidia";
/// VILauncher's folder name for that project (cache and data).
const VILAUNCHER_FOLDER: &str = "trustno1-coder_VIctory-NVIDIA";

pub fn local_appdata() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// %LOCALAPPDATA%\victory: VIctory's own settings, logs, cache and data.
pub fn victory_home() -> PathBuf {
    local_appdata().join("victory")
}

/// The folder the player moved the big folders to (Configurações > Pastas): the shader cache,
/// the data and saves and the logs live in `cache`, `data` and `logs` under it. None: the
/// default places. Set from the settings at start and after a move.
static STORAGE: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

pub fn set_storage(dir: &str) {
    let dir = dir.trim();
    if let Ok(mut s) = STORAGE.write() {
        *s = (!dir.is_empty()).then(|| PathBuf::from(dir));
    }
}

pub fn storage() -> Option<PathBuf> {
    STORAGE.read().ok().and_then(|s| s.clone())
}

pub fn logs_dir() -> PathBuf {
    storage().map(|s| s.join("logs")).unwrap_or_else(|| victory_home().join("logs"))
}

pub fn config_path() -> PathBuf {
    victory_home().join("project-alpha.json")
}

pub fn history_path() -> PathBuf {
    victory_home().join("project-alpha-history.json")
}

/// The mouse and keyboard bindings a start names (VICTORY_MNK_BINDINGS), the file victory.exe
/// itself uses and the F1 menu's MOUSE AND KEYBOARD edits.
pub fn mnk_bindings_path() -> PathBuf {
    victory_home().join("bindings.ini")
}

/// The generic pads' mappings the Controle wizard writes (VICTORY_PAD_MAPPINGS).
pub fn pad_mappings_path() -> PathBuf {
    victory_home().join("gamepad-mappings.txt")
}

pub fn backups_dir() -> PathBuf {
    victory_home().join("save-backups")
}

pub fn reports_dir() -> PathBuf {
    victory_home().join("reports")
}

/// The earlier PowerShell launcher's settings (imported once when this launcher has none of its own).
pub fn launcher_sp_config() -> PathBuf {
    victory_home().join("launcher-sp.json")
}

pub fn vilauncher_settings_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("VILauncher").join("settings.json"))
}

/// Text of a JSON file written by PowerShell 5 or another program: a UTF-8 BOM is dropped.
pub fn read_json(path: &Path) -> Option<serde_json::Value> {
    let bytes = std::fs::read(path).ok()?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&bytes);
    serde_json::from_slice(bytes).ok()
}

pub fn vilauncher_settings() -> Option<serde_json::Value> {
    read_json(&vilauncher_settings_path()?)
}

/// The game folder VILauncher knows (settings.json `game_dir`), or empty.
pub fn vilauncher_game_dir() -> String {
    vilauncher_settings().and_then(|v| v["game_dir"].as_str().map(str::to_string)).unwrap_or_default()
}

/// VILauncher's switches for VIctory-NVIDIA (settings.json `project_launch.<project>.switches`).
pub fn vilauncher_switches() -> Option<String> {
    vilauncher_switches_from(&vilauncher_settings()?)
}

pub fn vilauncher_switches_from(v: &serde_json::Value) -> Option<String> {
    let s = v["project_launch"][VILAUNCHER_PROJECT]["switches"].as_str()?;
    (!s.trim().is_empty()).then(|| s.to_string())
}

/// The shader cache: VILauncher's VIctory-NVIDIA folder when it exists (same shaders), else
/// %LOCALAPPDATA%\victory\cache.
pub fn cache_dir() -> PathBuf {
    if let Some(s) = storage() {
        return s.join("cache");
    }
    let vil = local_appdata().join("VILauncher").join("cache").join(VILAUNCHER_FOLDER);
    if vil.is_dir() { vil } else { victory_home().join("cache") }
}

/// The title's data and saves: VILauncher's VIctory-NVIDIA folder when it exists (your saves),
/// else %LOCALAPPDATA%\victory\data.
pub fn data_dir() -> PathBuf {
    if let Some(s) = storage() {
        return s.join("data");
    }
    let vil = local_appdata().join("VILauncher").join("data").join(VILAUNCHER_FOLDER);
    if vil.is_dir() { vil } else { victory_home().join("data") }
}

pub fn valid_game(dir: &Path) -> bool {
    !dir.as_os_str().is_empty() && dir.join(GAME_EXE).is_file()
}

/// Walks up from a picked folder so choosing a subfolder still finds the game folder.
pub fn normalize_game(dir: &Path) -> Option<PathBuf> {
    let mut d = dir.to_path_buf();
    for _ in 0..4 {
        if valid_game(&d) {
            return Some(d);
        }
        if !d.pop() {
            break;
        }
    }
    None
}

/// A VIctory repository: its workspace manifest and the `victory` app.
pub fn is_repo(dir: &Path) -> bool {
    dir.join("Cargo.toml").is_file() && dir.join("apps").join("victory").is_dir()
}

/// The repository: the configured folder, `VICTORY_REPO`, or the first folder holding one
/// upward from this program (it is built in `<repo>\launcher\target\release`).
pub fn find_repo(configured: &str) -> Option<PathBuf> {
    let configured = configured.trim();
    if !configured.is_empty() && is_repo(Path::new(configured)) {
        return Some(PathBuf::from(configured));
    }
    if let Some(v) = std::env::var_os("VICTORY_REPO").map(PathBuf::from).filter(|p| is_repo(p)) {
        return Some(v);
    }
    let starts = [std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)), std::env::current_dir().ok()];
    for start in starts.into_iter().flatten() {
        let mut d = start;
        for _ in 0..8 {
            if is_repo(&d) {
                return Some(d);
            }
            if !d.pop() {
                break;
            }
        }
    }
    None
}

/// The F1 menu's file of saved switches.
pub fn menu_file(repo: &Path) -> PathBuf {
    repo.join("victory-settings.txt")
}

/// Where victory.exe lives: the repository (built there), or a release folder with victory.exe
/// beside this program (portable mode: no sources, no Rust).
#[derive(Clone, Debug, PartialEq)]
pub enum Install {
    Repo(PathBuf),
    Portable(PathBuf),
}

impl Install {
    pub fn dir(&self) -> &Path {
        match self {
            Install::Repo(d) | Install::Portable(d) => d,
        }
    }

    pub fn repo(&self) -> Option<&Path> {
        match self {
            Install::Repo(d) => Some(d),
            Install::Portable(_) => None,
        }
    }

    pub fn portable(&self) -> bool {
        matches!(self, Install::Portable(_))
    }

    /// The repository's `target\<build>\victory.exe`, or the release folder's victory.exe
    /// (`bin\victory.exe` accepted too).
    pub fn victory_exe(&self, build: &str) -> PathBuf {
        match self {
            Install::Repo(r) => victory_exe(r, build),
            Install::Portable(d) => portable_exe(d),
        }
    }

    /// The F1 menu's file: the repository's, or beside victory.exe when that folder can be
    /// written (else %LOCALAPPDATA%\victory, e.g. under Program Files).
    pub fn menu_file(&self) -> PathBuf {
        match self {
            Install::Repo(r) => menu_file(r),
            Install::Portable(d) if writable(d) => d.join("victory-settings.txt"),
            Install::Portable(_) => victory_home().join("victory-settings.txt"),
        }
    }
}

fn portable_exe(dir: &Path) -> PathBuf {
    let beside = dir.join("victory.exe");
    let bin = dir.join("bin").join("victory.exe");
    if !beside.is_file() && bin.is_file() { bin } else { beside }
}

/// A release folder: this program's folder when victory.exe is beside it (or in `bin\`).
pub fn portable_dir() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    portable_exe(&dir).is_file().then_some(dir)
}

/// Whether a file can be made in `dir` (asked once per folder).
pub fn writable(dir: &Path) -> bool {
    static SEEN: std::sync::Mutex<Vec<(PathBuf, bool)>> = std::sync::Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, w)) = seen.iter().find(|(d, _)| d == dir) {
        return *w;
    }
    let probe = dir.join(format!(".project-alpha-write-test-{}", std::process::id()));
    let w = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    seen.push((dir.to_path_buf(), w));
    w
}

/// The repository (it takes precedence), else the release folder this program sits in.
pub fn find_install(configured: &str) -> Option<Install> {
    find_repo(configured).map(Install::Repo).or_else(|| portable_dir().map(Install::Portable))
}

/// `<repo>\target\<build>\victory.exe` (build: release or diag).
pub fn victory_exe(repo: &Path, build: &str) -> PathBuf {
    repo.join("target").join(if build == "diag" { "diag" } else { "release" }).join("victory.exe")
}

/// Where Get-NVIDIA-DLSS.cmd puts NVIDIA's Streamline files.
pub fn default_streamline(repo: Option<&Path>) -> PathBuf {
    match repo {
        Some(r) => r.join("nvidia-sdk").join("Streamline").join("bin").join("x64"),
        None => victory_home().join("nvidia-sdk").join("Streamline").join("bin").join("x64"),
    }
}

pub fn has_streamline(dir: &Path) -> bool {
    !dir.as_os_str().is_empty() && dir.join("sl.interposer.dll").is_file()
}

/// The Streamline folder: the configured one, the repository's nvidia-sdk, or where
/// `victory get-dlss` puts them (%LOCALAPPDATA%\victory\nvidia-sdk).
pub fn find_streamline(configured: &str, repo: Option<&Path>) -> Option<PathBuf> {
    let mut cands = Vec::new();
    if !configured.trim().is_empty() {
        cands.push(PathBuf::from(configured.trim()));
    }
    cands.push(default_streamline(repo));
    cands.push(default_streamline(None));
    cands.into_iter().find(|c| has_streamline(c))
}

/// Folders that may hold a D3D12 Agility runtime (`D3D12Core.dll`) to copy beside victory.exe.
pub fn d3d12_sources(repo: Option<&Path>, build: &str) -> Vec<PathBuf> {
    let mut v = vec![local_appdata().join("VILauncher").join("cache").join("agility").join("D3D12")];
    if let Some(r) = repo {
        for b in ["release", "diag"] {
            if b != build {
                v.push(r.join("target").join(b).join("D3D12"));
            }
        }
    }
    v.push(victory_home().join("D3D12"));
    v.into_iter().filter(|d| d.join("D3D12Core.dll").is_file()).collect()
}

/// cargo: on PATH or in the user's .cargo\bin.
pub fn cargo_exe() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PATH") {
        for d in std::env::split_paths(&path) {
            let c = d.join("cargo.exe");
            if c.is_file() {
                return Some(c);
            }
        }
    }
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from)?;
    Some(home.join(".cargo").join("bin").join("cargo.exe")).filter(|c| c.is_file())
}

/// This program's own path (the F1 menu restarts it with `--play`).
pub fn self_exe() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("ProjectAlpha.exe"))
}

/// Opens a folder (created when missing) in Explorer.
pub fn open_folder(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
}

/// Opens Explorer with `file` selected.
pub fn reveal(file: &Path) {
    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", file.display())).spawn();
}

/// Opens a URL or an ms-settings: page with the shell.
pub fn open_url(url: &str) {
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_come_from_the_project() {
        let v: serde_json::Value = serde_json::json!({
            "project_launch": { "trustno1-coder/victory-nvidia": { "switches": "VICTORY_A=1\nVICTORY_B=2" }, "other/x": { "switches": "VICTORY_C=3" } }
        });
        assert_eq!(vilauncher_switches_from(&v).as_deref(), Some("VICTORY_A=1\nVICTORY_B=2"));
        assert!(vilauncher_switches_from(&serde_json::json!({ "project_launch": {} })).is_none());
        let blank = serde_json::json!({ "project_launch": { "trustno1-coder/victory-nvidia": { "switches": "  " } } });
        assert!(vilauncher_switches_from(&blank).is_none(), "blank switches use the embedded list");
    }

    #[test]
    fn bom_json_parses() {
        let d = std::env::temp_dir().join(format!("pa-json-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("a.json");
        std::fs::write(&p, b"\xEF\xBB\xBF{\"game_dir\": \"D:\\\\G\"}").unwrap();
        assert_eq!(read_json(&p).unwrap()["game_dir"].as_str(), Some("D:\\G"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn portable_install() {
        let d = std::env::temp_dir().join(format!("pa-portable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("bin")).unwrap();
        let p = Install::Portable(d.clone());
        assert!(p.portable() && p.repo().is_none());
        assert_eq!(p.victory_exe("release"), d.join("victory.exe"), "beside, when neither is there");
        std::fs::write(d.join("bin").join("victory.exe"), b"").unwrap();
        assert_eq!(p.victory_exe("diag"), d.join("bin").join("victory.exe"));
        std::fs::write(d.join("victory.exe"), b"").unwrap();
        assert_eq!(p.victory_exe("release"), d.join("victory.exe"), "beside wins");
        assert_eq!(p.menu_file(), d.join("victory-settings.txt"));
        let r = Install::Repo("G:\\repo".into());
        assert_eq!(r.victory_exe("diag"), Path::new("G:\\repo\\target\\diag\\victory.exe"));
        assert_eq!(r.menu_file(), Path::new("G:\\repo\\victory-settings.txt"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn exe_paths_per_build() {
        let r = Path::new("G:\\repo");
        assert_eq!(victory_exe(r, "release"), Path::new("G:\\repo\\target\\release\\victory.exe"));
        assert_eq!(victory_exe(r, "diag"), Path::new("G:\\repo\\target\\diag\\victory.exe"));
        assert_eq!(victory_exe(r, "anything"), Path::new("G:\\repo\\target\\release\\victory.exe"));
    }
}
