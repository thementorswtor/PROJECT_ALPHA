//! Moving the launcher's big folders to another folder or drive (Configurações > Pastas): the
//! shader cache (gigabytes), the game's data and saves, and the run logs. A move copies
//! everything first and checks it (file count and bytes), then the caller switches the settings
//! to the new place, and only then are the old folders removed. On the same drive a folder is
//! renamed instead of copied. VILauncher's own data folder (its saves, when VILauncher is
//! installed) is copied and left where it is: it belongs to VILauncher.
use crate::paths;
use std::path::{Path, PathBuf};

/// One folder to move.
#[derive(Clone, Debug)]
pub struct Item {
    pub label: &'static str,
    pub from: PathBuf,
    pub to: PathBuf,
    /// Copy only: the source stays (VILauncher's data folder).
    pub keep_source: bool,
}

/// The folders a move to `base` takes, as they are now (`<base>\cache`, `\data`, `\logs`);
/// the ones already there, and the ones that do not exist yet, are left out.
pub fn plan(base: &Path) -> Vec<Item> {
    let vil = paths::local_appdata().join("VILauncher");
    [
        (t!("Cache de shaders", "Shader cache"), paths::cache_dir(), base.join("cache")),
        (t!("Dados e saves", "Data and saves"), paths::data_dir(), base.join("data")),
        ("Logs", paths::logs_dir(), base.join("logs")),
    ]
    .into_iter()
    .filter(|(_, from, to)| from.is_dir() && !same_path(from, to))
    .map(|(label, from, to)| Item { label, keep_source: label != t!("Cache de shaders", "Shader cache") && from.starts_with(&vil), from, to })
    .collect()
}

fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_ascii_lowercase();
    norm(a) == norm(b)
}

/// `C:` of a path (lower case), to tell whether two folders share a drive.
fn drive(p: &Path) -> Option<String> {
    match p.components().next()? {
        std::path::Component::Prefix(pre) => Some(pre.as_os_str().to_string_lossy().to_ascii_lowercase()),
        _ => None,
    }
}

/// Files and bytes under `dir`.
pub fn size(dir: &Path) -> (u64, u64) {
    let mut out = (0, 0);
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            let (f, b) = size(&e.path());
            out.0 += f;
            out.1 += b;
        } else if let Ok(m) = e.metadata() {
            out.0 += 1;
            out.1 += m.len();
        }
    }
    out
}

/// Why a move to `base` cannot go ahead, if it cannot.
pub fn refuse(base: &Path, items: &[Item]) -> Option<String> {
    if !base.is_absolute() {
        return Some(t!("Escolha uma pasta com o caminho completo (por exemplo D:\\ProjectAlpha).", "Choose a folder with its full path (for example D:\\ProjectAlpha).").into());
    }
    for it in items {
        if it.to.starts_with(&it.from) {
            return Some(tf!("A pasta nova não pode ficar dentro de {} ({}).", "The new folder cannot be inside {} ({}).", it.label, it.from.display()));
        }
        if std::fs::read_dir(&it.to).is_ok_and(|mut d| d.next().is_some()) {
            return Some(tf!("{} já existe e não está vazia: escolha outra pasta ou esvazie essa.", "{} already exists and is not empty: choose another folder or empty that one.", it.to.display()));
        }
    }
    None
}

/// The bytes a move writes on the new drive (folders that only get renamed write nothing).
pub fn bytes_to_copy(items: &[Item]) -> u64 {
    items.iter().filter(|it| it.keep_source || drive(&it.from) != drive(&it.to)).map(|it| size(&it.from).1).sum()
}

fn copy_tree(from: &Path, to: &Path, done: &mut (u64, u64), tick: &mut dyn FnMut(u64, u64)) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &target, done, tick)?;
        } else {
            done.1 += std::fs::copy(e.path(), &target)?;
            done.0 += 1;
            if done.0.is_multiple_of(200) {
                tick(done.0, done.1);
            }
        }
    }
    Ok(())
}

/// Phase 1 of a move: every folder copied (or, on the same drive, renamed) to its new place and
/// checked. On a failure what was copied is removed, what was renamed goes back, and nothing
/// else changed. `progress` gets a line to show now and then.
pub fn copy_all(items: &[Item], progress: &mut dyn FnMut(String)) -> Result<(), String> {
    let mut placed: Vec<(&Item, bool)> = Vec::new(); // (item, renamed)
    let undo = |placed: &[(&Item, bool)]| {
        for (it, renamed) in placed {
            if *renamed {
                let _ = std::fs::rename(&it.to, &it.from);
            } else {
                let _ = std::fs::remove_dir_all(&it.to);
            }
        }
    };
    for it in items {
        if let Some(up) = it.to.parent() {
            if let Err(e) = std::fs::create_dir_all(up) {
                undo(&placed);
                return Err(format!("{}: {e}", up.display()));
            }
        }
        // an empty folder left by an earlier try is fine to replace
        let _ = std::fs::remove_dir(&it.to);
        if !it.keep_source && drive(&it.from) == drive(&it.to) && std::fs::rename(&it.from, &it.to).is_ok() {
            placed.push((it, true));
            continue;
        }
        let want = size(&it.from);
        let mut done = (0, 0);
        let label = it.label;
        let r = copy_tree(&it.from, &it.to, &mut done, &mut |n, b| progress(tf!("{label}: {n} de {} arquivos ({:.1} de {:.1} GB)", "{label}: {n} of {} files ({:.1} of {:.1} GB)", want.0, b as f64 / 1e9, want.1 as f64 / 1e9)));
        placed.push((it, false));
        if let Err(e) = r {
            undo(&placed);
            return Err(tf!("{label}: a cópia falhou ({e}). Nada foi mudado.", "{label}: the copy failed ({e}). Nothing was changed."));
        }
        let got = size(&it.to);
        if got != want {
            undo(&placed);
            return Err(tf!("{label}: a cópia não confere ({} de {} arquivos). Nada foi mudado.", "{label}: the copy does not match ({} of {} files). Nothing was changed.", got.0, want.0));
        }
    }
    Ok(())
}

/// Phase 3, after the settings point at the new place: the old folders that were copied (not
/// renamed, not VILauncher's) removed. The ones that could not be removed (a file in use).
pub fn remove_sources(items: &[Item]) -> Vec<PathBuf> {
    items.iter().filter(|it| !it.keep_source && it.from.exists()).filter(|it| std::fs::remove_dir_all(&it.from).is_err()).map(|it| it.from.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pa-storage-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn put(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    #[test]
    fn a_move_copies_checks_and_removes_only_what_it_may() {
        let root = tmp("move");
        let (cache, data) = (root.join("old/cache"), root.join("old/vil-data"));
        put(&cache.join("a/b.bin"), "shaders");
        put(&cache.join("c.bin"), "more");
        put(&data.join("7952987A/saves/x"), "save");
        let base = root.join("new");
        let items = vec![
            Item { label: "cache", from: cache.clone(), to: base.join("cache"), keep_source: false },
            Item { label: "data", from: data.clone(), to: base.join("data"), keep_source: true },
        ];
        assert_eq!(refuse(&base, &items), None);
        copy_all(&items, &mut |_| {}).unwrap();
        assert_eq!(std::fs::read_to_string(base.join("cache/a/b.bin")).unwrap(), "shaders");
        assert_eq!(std::fs::read_to_string(base.join("data/7952987A/saves/x")).unwrap(), "save");
        assert!(remove_sources(&items).is_empty());
        assert!(!cache.exists(), "moved (renamed on the same drive, or copied and removed)");
        assert!(data.join("7952987A/saves/x").is_file(), "VILauncher's data stays where it was");
        // a second move into a folder that is not empty: refused
        assert!(refuse(&base, &[Item { label: "cache", from: base.join("cache"), to: base.join("data"), keep_source: false }]).is_some());
        // inside the folder being moved: refused
        assert!(refuse(&base.join("cache/sub"), &[Item { label: "cache", from: base.join("cache"), to: base.join("cache/sub/cache"), keep_source: false }]).is_some());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn drives_compare_by_letter() {
        assert_eq!(drive(Path::new(r"C:\Users\x")), drive(Path::new(r"c:\other")));
        assert_ne!(drive(Path::new(r"C:\a")), drive(Path::new(r"D:\a")));
    }
}
