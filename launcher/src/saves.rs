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

// ---------------------------------------------------------------- import

/// The game's title id: the folder of the data folder that holds its saves.
pub const TITLE: &str = "7952987A";
/// The game keeps its own settings (picture, controls, sound) in save containers of this name:
/// an import never brings someone else's, and the player's own are kept (as the F1 menu does).
const SETTINGS: &str = "SettingsProfileSettings";

fn is_title(name: &str) -> bool {
    name.len() == 8 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Where a file of an imported save goes: the title, and `saves/...` or `storage/...` under it.
/// `saves` or `storage` must be among the path's first three parts (a save folder, a title
/// folder, an export's folder around it: VILauncher's saves are `<name>\7952987A\saves`); the
/// title is the folder just before it when that is a title id, else [`TITLE`]. The game's
/// settings, and any name that could reach out of the folder: None.
pub fn import_place(parts: &[&str]) -> Option<(String, PathBuf)> {
    let parts: Vec<&str> = parts.iter().copied().filter(|p| !p.is_empty() && *p != ".").collect();
    if parts.iter().any(|p| *p == ".." || p.chars().any(|c| c.is_control() || r#"<>:"|?*"#.contains(c)) || p.starts_with(SETTINGS)) {
        return None;
    }
    let at = parts.iter().take(3).position(|p| PARTS.iter().any(|k| p.eq_ignore_ascii_case(k)))?;
    if at + 1 >= parts.len() {
        return None;
    }
    let kind = PARTS.iter().find(|k| parts[at].eq_ignore_ascii_case(k))?;
    let title = if at > 0 && is_title(parts[at - 1]) { parts[at - 1].to_ascii_uppercase() } else { TITLE.to_string() };
    let mut rel = PathBuf::from(kind);
    rel.extend(&parts[at + 1..]);
    Some((title, rel))
}

enum Bytes {
    File(PathBuf),
    Data(Vec<u8>),
}

fn files_in(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf, Bytes)>) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir)?.filter_map(Result::ok) {
        let path = e.path();
        if e.file_type()?.is_dir() {
            files_in(root, &path, out)?;
            continue;
        }
        let rel = path.strip_prefix(root).map_err(std::io::Error::other)?.to_string_lossy().into_owned();
        let parts: Vec<&str> = rel.split(['\\', '/']).collect();
        if let Some((title, at)) = import_place(&parts) {
            out.push((title, at, Bytes::File(path)));
        }
    }
    Ok(())
}

fn files_in_zip(zip_path: &Path) -> Result<Vec<(String, PathBuf, Bytes)>, String> {
    let file = std::fs::File::open(zip_path).map_err(|e| format!("{}: {e}", zip_path.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| tf!("zip ilegível: {e}", "unreadable zip: {e}"))?;
    let mut out = Vec::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        let name = f.name().to_string();
        let parts: Vec<&str> = name.split(['\\', '/']).collect();
        if let Some((title, at)) = import_place(&parts) {
            let mut buf = Vec::new();
            f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
            out.push((title, at, Bytes::Data(buf)));
        }
    }
    Ok(out)
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.filter_map(Result::ok) {
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &target)?;
        } else {
            std::fs::copy(e.path(), &target)?;
        }
    }
    Ok(())
}

/// Moves the game's settings containers in `old` to the same places in `new` (which has none).
fn keep_settings(old: &Path, new: &Path) -> std::io::Result<()> {
    for e in std::fs::read_dir(old)?.filter_map(Result::ok) {
        if !e.file_type()?.is_dir() {
            continue;
        }
        let target = new.join(e.file_name());
        if e.file_name().to_string_lossy().starts_with(SETTINGS) {
            if !target.exists() {
                std::fs::create_dir_all(new)?;
                if std::fs::rename(e.path(), &target).is_err() {
                    copy_dir(&e.path(), &target)?;
                }
            }
        } else {
            keep_settings(&e.path(), &target)?;
        }
    }
    Ok(())
}

/// Imports a save from anywhere: a folder or a zip, laid out as the game's data folder, the F1
/// menu's exports or VILauncher's save folders (see [`import_place`]). What is there now is
/// backed up to `safety` first; then each part the import has (saves, storage) takes the place
/// of the current one, keeping the player's game settings. Returns the files imported.
pub fn import(src: &Path, data: &Path, safety: &Path) -> Result<u64, String> {
    let files = if src.is_dir() {
        let mut v = Vec::new();
        files_in(src, src, &mut v).map_err(|e| format!("{}: {e}", src.display()))?;
        v
    } else {
        files_in_zip(src)?
    };
    if !files.iter().any(|(_, at, _)| at.starts_with(PARTS[0])) {
        return Err(t!("Não há um save aí: falta a pasta saves (o launcher procura saves, <título>\\saves ou <pasta>\\<título>\\saves).", "There is no save there: the saves folder is missing (the launcher looks for saves, <title>\\saves or <folder>\\<title>\\saves).").into());
    }
    backup(data, safety).map_err(|e| tf!("Não foi possível fazer a cópia de segurança antes de importar: {e}", "Could not make the safety copy before importing: {e}"))?;
    let mut titles: Vec<String> = files.iter().map(|(t, _, _)| t.clone()).collect();
    titles.sort();
    titles.dedup();
    let mut written = 0;
    for title in &titles {
        // written whole beside the save first, then swapped in part by part
        let staging = data.join(title).join("import-launcher");
        let _ = std::fs::remove_dir_all(&staging);
        for (_, at, bytes) in files.iter().filter(|(t, _, _)| t == title) {
            let out = staging.join(at);
            if let Some(up) = out.parent() {
                std::fs::create_dir_all(up).map_err(|e| format!("{}: {e}", up.display()))?;
            }
            match bytes {
                Bytes::File(p) => std::fs::copy(p, &out).map(|_| ()),
                Bytes::Data(d) => std::fs::write(&out, d),
            }
            .map_err(|e| {
                let _ = std::fs::remove_dir_all(&staging);
                format!("{}: {e}", out.display())
            })?;
            written += 1;
        }
        for part in PARTS {
            let new = staging.join(part);
            if !new.is_dir() {
                continue;
            }
            let old = data.join(title).join(part);
            if old.is_dir() {
                keep_settings(&old, &new).map_err(|e| e.to_string())?;
                std::fs::remove_dir_all(&old).map_err(|e| format!("{}: {e}", old.display()))?;
            }
            if std::fs::rename(&new, &old).is_err() {
                copy_dir(&new, &old).map_err(|e| format!("{}: {e}", old.display()))?;
            }
        }
        let _ = std::fs::remove_dir_all(&staging);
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

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }
    const SLOT: &str = "saves/0009000000000001/00000000-0000-0000-0000-00007952987a/Player~333dc56ddffd8ea0/v16/0";
    const SET: &str = "saves/0009000000000001/00000000-0000-0000-0000-00007952987a/SettingsProfileSettings~0b4e25fca06268d0/v18/0";

    #[test]
    fn import_places() {
        let p = |s: &str| import_place(&s.split('/').collect::<Vec<_>>()).map(|(t, at)| (t, at.to_string_lossy().replace('\\', "/")));
        assert_eq!(p("saves/a/b"), Some(("7952987A".into(), "saves/a/b".into())));
        assert_eq!(p("7952987A/saves/a"), Some(("7952987A".into(), "saves/a".into())));
        assert_eq!(p("VILauncher Save/7952987A/saves/a"), Some(("7952987A".into(), "saves/a".into())));
        assert_eq!(p("export/storage/x"), Some(("7952987A".into(), "storage/x".into())));
        assert_eq!(p("a/b/c/saves/x"), None, "too deep to be sure");
        assert_eq!(p("saves/../evil"), None);
        assert_eq!(p("x/saves/C:/evil"), None);
        assert_eq!(p(SET), None, "the game's settings stay the player's");
        assert_eq!(p("readme.txt"), None);
    }

    /// The layout VILauncher saves in: `<name>\7952987A\saves\...`, as a folder and zipped.
    #[test]
    fn a_vilauncher_save_imports_from_its_folder_and_from_a_zip() {
        let (data, src, safety) = (tmp("imp-data"), tmp("imp-src"), tmp("imp-safety"));
        put(&data.join(TITLE).join(SLOT), "mine");
        put(&data.join(TITLE).join(SET), "my settings");
        put(&data.join(TITLE).join("storage/x"), "my storage");
        let vil = src.join("VILauncher Save");
        put(&vil.join(TITLE).join(SLOT), "from vilauncher");
        put(&vil.join(TITLE).join(SET), "their settings");
        let n = import(&vil, &data, &safety.join("a.zip")).unwrap();
        assert_eq!(n, 1, "the slot; their settings left out");
        assert_eq!(read(&data.join(TITLE).join(SLOT)), "from vilauncher");
        assert_eq!(read(&data.join(TITLE).join(SET)), "my settings");
        assert_eq!(read(&data.join(TITLE).join("storage/x")), "my storage", "a part the import lacks is kept");
        assert!(safety.join("a.zip").is_file(), "backed up first");
        assert!(!data.join(TITLE).join("import-launcher").exists());
        // the same folder zipped whole, with Windows' backslashes
        let zip_path = src.join("vil.zip");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
            let opts = zip::write::SimpleFileOptions::default();
            z.start_file(format!("VILauncher Save\\{TITLE}\\{}", SLOT.replace('/', "\\")), opts).unwrap();
            z.write_all(b"zipped").unwrap();
            z.finish().unwrap();
        }
        import(&zip_path, &data, &safety.join("b.zip")).unwrap();
        assert_eq!(read(&data.join(TITLE).join(SLOT)), "zipped");
        assert_eq!(read(&data.join(TITLE).join(SET)), "my settings");
        // no save in it: refused, nothing touched
        let empty = tmp("imp-empty");
        put(&empty.join("notes.txt"), "x");
        assert!(import(&empty, &data, &safety.join("c.zip")).is_err());
        assert!(!safety.join("c.zip").exists());
        assert_eq!(read(&data.join(TITLE).join(SLOT)), "zipped");
        for d in [data, src, safety, empty] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// The real save given for testing (`PA_TEST_SAVE`, a folder or zip), into a scratch data
    /// folder; not run by default.
    #[test]
    #[ignore]
    fn the_given_save_imports() {
        let Some(src) = std::env::var_os("PA_TEST_SAVE").map(PathBuf::from) else { return };
        let (data, safety) = (tmp("given-data"), tmp("given-safety"));
        put(&data.join(TITLE).join(SET), "my settings");
        let n = import(&src, &data, &safety.join("s.zip")).unwrap();
        assert!(n > 0);
        assert!(data.join(TITLE).join("saves").join("0009000000000001").is_dir());
        assert_eq!(read(&data.join(TITLE).join(SET)), "my settings");
        println!("imported {n} files into {}", data.display());
        let _ = std::fs::remove_dir_all(safety);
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
