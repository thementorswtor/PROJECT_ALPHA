//! "Exportar logs": a zip of the last run's logs and switches, the detected hardware, the
//! recommendation, the launcher's settings and the run history, for a bug report. Every text is
//! scrubbed: the game folder, the repository, %LOCALAPPDATA%, the user folder and the user name
//! become placeholders. Only files under %LOCALAPPDATA%\victory are read.
use std::io::Write;
use std::path::{Path, PathBuf};

/// `text` with each folder (and the user folder and name) replaced by its placeholder.
/// Case-insensitive, with either slash.
pub fn scrub(text: &str, folders: &[(String, &str)]) -> String {
    let mut out = text.to_string();
    let mut subs: Vec<(String, String)> = folders.iter().filter(|(p, _)| p.len() > 3).map(|(p, r)| (p.trim_end_matches(['\\', '/']).to_string(), r.to_string())).collect();
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        subs.push((l.to_string_lossy().into_owned(), "%LOCALAPPDATA%".into()));
    }
    if let Some(a) = std::env::var_os("APPDATA") {
        subs.push((a.to_string_lossy().into_owned(), "%APPDATA%".into()));
    }
    if let Some(home) = std::env::var_os("USERPROFILE") {
        subs.push((home.to_string_lossy().into_owned(), "%USERPROFILE%".into()));
    }
    // the longest first, so a folder inside another is replaced whole
    subs.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
    for (from, to) in &subs {
        out = replace_ci(&out, from, to);
        out = replace_ci(&out, &from.replace('\\', "/"), to);
    }
    if let Some(user) = std::env::var_os("USERNAME").map(|u| u.to_string_lossy().into_owned()).filter(|u| u.len() >= 3) {
        out = replace_ci(&out, &user, "<user>");
    }
    out
}

/// ASCII-case-insensitive replace (byte offsets are kept, so non-ASCII text matches itself).
pub fn replace_ci(text: &str, from: &str, to: &str) -> String {
    if from.is_empty() {
        return text.to_string();
    }
    let lower = text.to_ascii_lowercase();
    let needle = from.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(j) = lower[i..].find(&needle) {
        out.push_str(&text[i..i + j]);
        out.push_str(to);
        i += j + needle.len();
    }
    out.push_str(&text[i..]);
    out
}

/// One file to put in the report: its name in the zip and its (already scrubbed) text.
pub struct Entry {
    pub name: String,
    pub text: String,
}

/// A log file read and scrubbed (colour codes removed); large logs keep their last `max` bytes.
pub fn log_entry(path: &Path, name: &str, folders: &[(String, &str)], max: u64) -> Option<Entry> {
    if !path.is_file() || !path.starts_with(crate::paths::victory_home()) {
        return None;
    }
    let len = std::fs::metadata(path).ok()?.len();
    let mut text = crate::exitreason::read_tail(path, max);
    if len > max {
        text = format!("[... {} MB do início omitidos; últimos {} MB ...]\n{text}", (len - max) / (1024 * 1024), max / (1024 * 1024));
    }
    Some(Entry { name: name.to_string(), text: scrub(&text, folders) })
}

/// Writes the zip; returns its path.
pub fn write_zip(dest: &Path, entries: &[Entry]) -> std::io::Result<PathBuf> {
    if let Some(d) = dest.parent() {
        std::fs::create_dir_all(d)?;
    }
    let f = std::fs::File::create(dest)?;
    let mut zip = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for e in entries {
        zip.start_file(e.name.as_str(), opts).map_err(std::io::Error::other)?;
        zip.write_all(e.text.as_bytes())?;
    }
    zip.finish().map_err(std::io::Error::other)?;
    Ok(dest.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_and_user_are_scrubbed() {
        let folders = vec![("G:\\MyGame_v1\\PROJECT_ALPHA".to_string(), "<game>"), ("G:\\VN-work".to_string(), "<repo>")];
        let s = scrub("run \"g:\\mygame_v1\\project_alpha\\game_scarlett_master.exe\" from G:/VN-work/target", &folders);
        assert_eq!(s, "run \"<game>\\game_scarlett_master.exe\" from <repo>/target");
        if let Some(home) = std::env::var_os("USERPROFILE") {
            let h = home.to_string_lossy().into_owned();
            let s = scrub(&format!("{h}\\AppData\\Local\\victory\\logs"), &[]);
            assert!(!s.to_ascii_lowercase().contains(&h.to_ascii_lowercase()), "{s}");
            assert!(s.starts_with("%LOCALAPPDATA%") || s.starts_with("%USERPROFILE%"), "{s}");
        }
        if let Some(user) = std::env::var_os("USERNAME").map(|u| u.to_string_lossy().into_owned()).filter(|u| u.len() >= 3) {
            assert!(!scrub(&format!("user {user} here"), &[]).contains(&user));
        }
    }

    #[test]
    fn replace_keeps_other_text() {
        assert_eq!(replace_ci("AbcABCabc", "abc", "x"), "xxx");
        assert_eq!(replace_ci("Zoë abc", "ABC", "1"), "Zoë 1");
        assert_eq!(replace_ci("text", "", "x"), "text");
    }

    #[test]
    fn zips() {
        let d = std::env::temp_dir().join(format!("pa-report-{}", std::process::id()));
        let p = write_zip(&d.join("r.zip"), &[Entry { name: "hardware.json".into(), text: "{}".into() }]).unwrap();
        let z = zip::ZipArchive::new(std::fs::File::open(&p).unwrap()).unwrap();
        assert_eq!(z.len(), 1);
        let _ = std::fs::remove_dir_all(d);
    }
}
