//! Finding the game folder on its own (ported from ScarlettPort's launcher, firstrun.rs): a
//! breadth-first look through the drives' likely folders, bounded in depth and time.
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long the automatic search may take before it stops by itself.
pub const LIMIT: Duration = Duration::from_secs(25);

/// Folder names under a drive root (or a user folder) worth a deeper look.
pub const LIKELY: [&str; 11] = ["Games", "XboxGames", "Xbox Games", "Jogos", "Dumps", "Dump", "Xbox", "Series", "MyGame_v1", "Downloads", "Desktop"];
/// Folders never searched (system, caches, packages).
const SKIP: [&str; 14] = [
    "windows",
    "$recycle.bin",
    "system volume information",
    "programdata",
    "appdata",
    "recovery",
    "perflogs",
    "$windows.~bt",
    "$windows.~ws",
    "windowsapps",
    "node_modules",
    ".git",
    "target",
    "msocache",
];

fn skipped(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with('.') || SKIP.contains(&n.as_str())
}

/// Where to look and how deep: every drive root (2 levels), the likely folders on it
/// (3 levels below them), and the user's Downloads, Desktop and Documents (3 levels).
pub fn starts(drives: &[PathBuf], home: Option<&Path>) -> Vec<(PathBuf, u32)> {
    let mut out: Vec<(PathBuf, u32)> = Vec::new();
    if let Some(h) = home {
        for d in ["Downloads", "Desktop", "Documents"] {
            out.push((h.join(d), 3));
        }
    }
    for root in drives {
        for n in LIKELY {
            out.push((root.join(n), 3));
        }
        out.push((root.clone(), 2));
    }
    out
}

/// Breadth-first search of `starts` for folders holding `exe`, until `deadline` or `cancel`.
/// A found folder is not searched further. Returns true when the search ran to the end.
pub fn search(starts: &[(PathBuf, u32)], exe: &str, deadline: Instant, cancel: &AtomicBool, mut found: impl FnMut(PathBuf)) -> bool {
    let mut seen = std::collections::HashSet::new();
    let mut queue: VecDeque<(PathBuf, u32)> = starts.iter().cloned().collect();
    while let Some((dir, depth)) = queue.pop_front() {
        if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
            return false;
        }
        let key = dir.to_string_lossy().to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        if dir.join(exe).is_file() {
            found(dir);
            continue;
        }
        if depth == 0 {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            // file_type does not follow links: a junction loop is never walked
            if e.file_type().is_ok_and(|t| t.is_dir()) && !skipped(&e.file_name().to_string_lossy()) {
                queue.push_back((e.path(), depth - 1));
            }
        }
    }
    true
}

/// Fixed drives (`C:\`, `D:\`, ...).
pub fn fixed_drives() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLogicalDrives() -> u32;
            fn GetDriveTypeW(root: *const u16) -> u32;
        }
        let mask = unsafe { GetLogicalDrives() };
        (0..26u8)
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| format!("{}:\\", (b'A' + i) as char))
            .filter(|r| {
                let w: Vec<u16> = r.encode_utf16().chain(std::iter::once(0)).collect();
                // SAFETY: a NUL-terminated wide string.
                unsafe { GetDriveTypeW(w.as_ptr()) == 3 }
            })
            .map(PathBuf::from)
            .collect()
    }
    #[cfg(not(windows))]
    {
        vec![PathBuf::from("/")]
    }
}

pub fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pa-search-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn finds_games_within_depth_and_skips_system_folders() {
        let d = tmp("find");
        let exe = "game_scarlett_master.exe";
        for p in ["Games/A/Content", "Other/B", "Windows/C", "deep/1/2/3/D"] {
            std::fs::create_dir_all(d.join(p)).unwrap();
            std::fs::write(d.join(p).join(exe), "x").unwrap();
        }
        let cancel = AtomicBool::new(false);
        let mut got = Vec::new();
        let done = search(&starts(&[d.clone()], None), exe, Instant::now() + Duration::from_secs(10), &cancel, |p| got.push(p));
        assert!(done);
        let names: Vec<String> = got.iter().map(|p| p.strip_prefix(&d).unwrap().to_string_lossy().replace('\\', "/")).collect();
        assert!(names.contains(&"Games/A/Content".to_string()), "{names:?}");
        assert!(names.contains(&"Other/B".to_string()));
        assert!(!names.iter().any(|n| n.starts_with("Windows")), "system folders are skipped");
        assert!(!names.iter().any(|n| n.starts_with("deep")), "too deep under a plain root");
        assert_eq!(names.len(), 2, "each folder once: {names:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn search_stops_on_cancel_and_deadline() {
        let d = tmp("cancel");
        let cancel = AtomicBool::new(true);
        assert!(!search(&[(d.clone(), 2)], "x.exe", Instant::now() + Duration::from_secs(5), &cancel, |_| {}));
        let cancel = AtomicBool::new(false);
        assert!(!search(&[(d.clone(), 2)], "x.exe", Instant::now() - Duration::from_secs(1), &cancel, |_| {}));
        let _ = std::fs::remove_dir_all(&d);
    }

}
