//! Save backups of VIctory's data folder (VILauncher's VIctory-NVIDIA data folder, or
//! %LOCALAPPDATA%\victory\data). Each title has a folder there (`7952987A`) whose `saves` and
//! `storage` hold the game's saves and settings; `temp` (crash dumps, logs) is left out. A backup
//! is a zip in %LOCALAPPDATA%\victory\save-backups; a restore writes only those folders, after
//! backing up what is there. Nothing outside the data folder is touched.
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

/// What a backup holds of each title's folder.
pub const PARTS: [&str; 2] = ["saves", "storage"];
/// Backups kept (the newest; safety copies made before a restore count too).
pub const KEEP: usize = 20;

#[derive(Debug, Clone, PartialEq)]
pub struct Backup {
    pub path: PathBuf,
    pub name: String,
    pub bytes: u64,
    pub modified: std::time::SystemTime,
}

/// The title folders in the data folder that hold saves or settings.
pub fn titles(data: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(data) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir() && PARTS.iter().any(|part| p.join(part).is_dir())).collect();
    v.sort();
    v
}

fn add_dir(zip: &mut zip::ZipWriter<std::fs::File>, root: &Path, dir: &Path, files: &mut u64) -> std::io::Result<()> {
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let rel = p.strip_prefix(root).map_err(std::io::Error::other)?.to_string_lossy().replace('\\', "/");
        if e.file_type()?.is_dir() {
            zip.add_directory(format!("{rel}/"), opts).map_err(std::io::Error::other)?;
            add_dir(zip, root, &p, files)?;
        } else {
            zip.start_file(rel, opts).map_err(std::io::Error::other)?;
            let mut f = std::fs::File::open(&p)?;
            std::io::copy(&mut f, zip)?;
            *files += 1;
        }
    }
    Ok(())
}

/// Zips every title's `saves` and `storage` into `dest`. Returns the number of files, or
/// Ok(None) when there was nothing to back up (no zip is left then).
pub fn backup(data: &Path, dest: &Path) -> std::io::Result<Option<u64>> {
    let titles = titles(data);
    if titles.is_empty() {
        return Ok(None);
    }
    if let Some(d) = dest.parent() {
        std::fs::create_dir_all(d)?;
    }
    let part = dest.with_extension("zip.part");
    let file = std::fs::File::create(&part)?;
    let mut zip = zip::ZipWriter::new(file);
    let mut files = 0;
    for t in &titles {
        for p in PARTS {
            let d = t.join(p);
            if d.is_dir() {
                add_dir(&mut zip, data, &d, &mut files)?;
            }
        }
    }
    zip.finish().map_err(std::io::Error::other)?;
    if files == 0 {
        let _ = std::fs::remove_file(&part);
        return Ok(None);
    }
    std::fs::rename(&part, dest)?;
    Ok(Some(files))
}

/// `saves-<stamp>.zip` in the backups folder.
pub fn backup_name(stamp: &str, safety: bool) -> String {
    if safety { format!("antes-de-restaurar-{stamp}.zip") } else { format!("saves-{stamp}.zip") }
}

pub fn list(dir: &Path) -> Vec<Backup> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<Backup> = rd
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("zip")))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some(Backup { path: e.path(), name: e.file_name().to_string_lossy().into_owned(), bytes: m.len(), modified: m.modified().ok()? })
        })
        .collect();
    v.sort_by_key(|b| std::cmp::Reverse(b.modified));
    v
}

/// Deletes all but the newest `keep` backups.
pub fn prune(dir: &Path, keep: usize) {
    for b in list(dir).into_iter().skip(keep) {
        let _ = std::fs::remove_file(b.path);
    }
}

/// A zip entry's path when it is `<title>/saves/...` or `<title>/storage/...` with no way out of
/// the data folder; None for anything else.
pub fn allowed_entry(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    let parts: Vec<Component> = p.components().collect();
    if parts.len() < 2 || parts.iter().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    let second = parts[1].as_os_str().to_string_lossy();
    PARTS.contains(&second.as_ref()).then(|| p.to_path_buf())
}

/// The titles and parts a backup holds (`7952987A/saves`).
fn parts_in(names: &[String]) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = names.iter().filter_map(|n| allowed_entry(n)).map(|p| p.iter().take(2).collect()).collect();
    v.sort();
    v.dedup();
    v
}

/// Restores a backup into the data folder: what is there now is backed up to `safety` first,
/// then each title part the backup holds is replaced by the backup's. Returns the files written.
pub fn restore(zip_path: &Path, data: &Path, safety: &Path) -> Result<u64, String> {
    let file = std::fs::File::open(zip_path).map_err(|e| format!("{}: {e}", zip_path.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| tf!("backup ilegível: {e}", "unreadable backup: {e}"))?;
    let names: Vec<String> = (0..zip.len()).filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_string())).collect();
    let parts = parts_in(&names);
    if parts.is_empty() {
        return Err(t!("O arquivo não tem saves do jogo (pastas <título>/saves ou <título>/storage).", "The file has no game saves (<title>/saves or <title>/storage folders).").into());
    }
    backup(data, safety).map_err(|e| tf!("Não foi possível fazer a cópia de segurança antes de restaurar: {e}", "Could not make the safety copy before restoring: {e}"))?;
    for part in &parts {
        let d = data.join(part);
        if d.exists() {
            std::fs::remove_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
    }
    let mut written = 0;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = allowed_entry(f.name()) else { continue };
        let out = data.join(&rel);
        if f.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        let mut o = std::fs::File::create(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        o.write_all(&buf).map_err(|e| e.to_string())?;
        written += 1;
    }
    Ok(written)
}

pub fn human(bytes: u64) -> String {
    const MB: f64 = 1024. * 1024.;
    if bytes as f64 >= MB * 1024. {
        format!("{:.1} GB", bytes as f64 / MB / 1024.)
    } else if bytes as f64 >= MB {
        format!("{:.1} MB", bytes as f64 / MB)
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pa-saves-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn entries_stay_inside() {
        assert!(allowed_entry("7952987A/saves/slot/a.bin").is_some());
        assert!(allowed_entry("7952987A/storage/settings").is_some());
        assert!(allowed_entry("7952987A/temp/x.dmp").is_none());
        assert!(allowed_entry("../7952987A/saves/a").is_none());
        assert!(allowed_entry("7952987A/saves/../../evil").is_none());
        assert!(allowed_entry("/abs/saves/a").is_none());
        assert!(allowed_entry("C:/x/saves/a").is_none());
        assert!(allowed_entry("saves").is_none());
    }

    #[test]
    fn backup_and_restore_only_touch_saves() {
        let data = tmp("data");
        let t = data.join("7952987A");
        std::fs::create_dir_all(t.join("saves/0009")).unwrap();
        std::fs::create_dir_all(t.join("storage/settings")).unwrap();
        std::fs::create_dir_all(t.join("temp")).unwrap();
        std::fs::write(t.join("saves/0009/slot.bin"), b"one").unwrap();
        std::fs::write(t.join("storage/settings/a"), b"set").unwrap();
        std::fs::write(t.join("temp/big.dmp"), b"dump").unwrap();
        std::fs::write(t.join("crashes.log"), b"log").unwrap();
        let out = tmp("out");
        let zip = out.join(backup_name("1", false));
        assert_eq!(backup(&data, &zip).unwrap(), Some(2));
        // the game writes on; then the backup is restored
        std::fs::write(t.join("saves/0009/slot.bin"), b"two").unwrap();
        std::fs::write(t.join("saves/0009/new.bin"), b"new").unwrap();
        let safety = out.join(backup_name("2", true));
        assert_eq!(restore(&zip, &data, &safety).unwrap(), 2);
        assert_eq!(std::fs::read(t.join("saves/0009/slot.bin")).unwrap(), b"one");
        assert!(!t.join("saves/0009/new.bin").exists(), "the part is replaced as it was");
        assert_eq!(std::fs::read(t.join("temp/big.dmp")).unwrap(), b"dump", "temp is never touched");
        assert_eq!(std::fs::read(t.join("crashes.log")).unwrap(), b"log");
        assert!(safety.is_file(), "what was there is kept");
        assert_eq!(list(&out).len(), 2);
        prune(&out, 1);
        assert_eq!(list(&out).len(), 1);
        let empty = tmp("empty");
        assert_eq!(backup(&empty, &out.join("none.zip")).unwrap(), None);
        assert!(!out.join("none.zip").exists());
        for d in [data, out, empty] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn sizes() {
        assert_eq!(human(1), "1 KB");
        assert_eq!(human(5 * 1024 * 1024), "5.0 MB");
    }
}
