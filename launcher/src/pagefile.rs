//! Setting the page file from the launcher (Seu PC > Arquivo de paginação): on which drive and of
//! what size, or back to Windows' own management. Windows keeps it in
//! `Win32_ComputerSystem.AutomaticManagedPagefile` and `Win32_PageFileSetting` (the registry's
//! `PagingFiles`); changing them needs an administrator, so a small PowerShell script runs
//! elevated (Windows asks for permission) and writes what happened to a file. It takes effect
//! at the next restart.
use crate::win;
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;

/// What to set.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    /// Windows manages it (its default: on the system drive, sized as it sees fit).
    Auto,
    /// One page file on `drive` ("D:"), `gb` gigabytes, fixed (initial = maximum: it never has
    /// to grow while the game runs).
    Fixed { drive: String, gb: u32 },
}

/// The sizes offered, in GB.
pub const SIZES: [u32; 4] = [16, 24, 32, 48];

/// A fixed drive and its free space (GB).
#[derive(Clone, Debug)]
pub struct Drive {
    pub letter: String,
    pub free_gb: f64,
}

pub fn drives() -> Vec<Drive> {
    crate::search::fixed_drives()
        .into_iter()
        .filter_map(|root| {
            let letter = root.to_string_lossy().trim_end_matches('\\').to_string();
            let free_gb = crate::setup::free_gb(&root)?;
            Some(Drive { letter, free_gb })
        })
        .collect()
}

/// The registry's `PagingFiles` lines as Windows will use them at the next start
/// ("D:\pagefile.sys 16384 16384"; "?:\pagefile.sys" when Windows manages it).
pub fn configured() -> Vec<String> {
    let mm = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";
    match win::reg_value(mm, "PagingFiles") {
        Some(win::RegValue::Multi(v)) => v.into_iter().filter(|l| !l.trim().is_empty()).collect(),
        Some(v) => v.as_text().into_iter().collect(),
        None => Vec::new(),
    }
}

/// One `PagingFiles` line in words: "D: · 16–16 GB", "C: · tamanho do Windows", or the
/// Windows-managed one.
pub fn describe(line: &str) -> String {
    let mut it = line.split_whitespace();
    let name = it.next().unwrap_or(line);
    let sizes: Vec<u64> = it.filter_map(|n| n.parse().ok()).collect();
    if name.starts_with("?:") {
        return t!("o Windows gerencia (no disco do sistema)", "Windows manages it (on the system drive)").into();
    }
    let drive = name.split('\\').next().unwrap_or(name).to_uppercase();
    match sizes.as_slice() {
        [a, b] if *a > 0 || *b > 0 => {
            let gb = |mb: u64| (mb as f64 / 1024.).round() as u64;
            if gb(*a) == gb(*b) { format!("{drive} · {} GB", gb(*a)) } else { format!("{drive} · {}–{} GB", gb(*a), gb(*b)) }
        }
        _ => tf!("{drive} · tamanho escolhido pelo Windows", "{drive} · size chosen by Windows"),
    }
}

/// The PowerShell script that sets `choice`, writing "ok" or the error to `result`.
pub fn script(choice: &Choice, result: &Path) -> String {
    let out = result.display().to_string().replace('\'', "''");
    let body = match choice {
        Choice::Auto => "  Set-CimInstance -InputObject $cs -Property @{ AutomaticManagedPagefile = $true }\n".to_string(),
        Choice::Fixed { drive, gb } => {
            let mb = gb * 1024;
            let name = format!("{}\\pagefile.sys", drive.trim_end_matches('\\')).replace('\'', "''");
            format!(
                "  if ($cs.AutomaticManagedPagefile) {{ Set-CimInstance -InputObject $cs -Property @{{ AutomaticManagedPagefile = $false }} }}\n\
                 \x20 Get-CimInstance Win32_PageFileSetting | Remove-CimInstance\n\
                 \x20 $pf = New-CimInstance -ClassName Win32_PageFileSetting -Property @{{ Name = '{name}' }}\n\
                 \x20 Set-CimInstance -InputObject $pf -Property @{{ InitialSize = [uint32]{mb}; MaximumSize = [uint32]{mb} }}\n"
            )
        }
    };
    format!(
        "$ErrorActionPreference = 'Stop'\n\
         try {{\n\
         \x20 $cs = Get-CimInstance Win32_ComputerSystem\n\
         {body}\
         \x20 'ok' | Set-Content -Encoding UTF8 -LiteralPath '{out}'\n\
         }} catch {{\n\
         \x20 $_.Exception.Message | Set-Content -Encoding UTF8 -LiteralPath '{out}'\n\
         \x20 exit 1\n\
         }}\n"
    )
}

/// Runs the script elevated and waits for it. Ok, or why not (the permission refused, an error).
pub fn apply(choice: &Choice) -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("project-alpha-pagefile-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (ps1, result) = (dir.join("set-pagefile.ps1"), dir.join("result.txt"));
    let _ = std::fs::remove_file(&result);
    // with a BOM, so Windows PowerShell reads the accents in a path right
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend(script(choice, &result).into_bytes());
    std::fs::write(&ps1, bytes).map_err(|e| e.to_string())?;
    let file = ps1.display().to_string().replace('\'', "''");
    let launcher = format!("try {{ $p = Start-Process powershell -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-File','\"{file}\"'); exit $p.ExitCode }} catch {{ exit 1223 }}");
    let status = win::quiet(std::process::Command::new("powershell").args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &launcher])).status().map_err(|e| e.to_string())?;
    let said = std::fs::read_to_string(&result).map(|s| s.trim_start_matches('\u{feff}').trim().to_string()).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    match (status.code(), said.as_str()) {
        (Some(0), "ok") => Ok(()),
        (Some(1223), _) => Err(t!("A permissão de administrador foi recusada; nada mudou.", "Administrator permission was refused; nothing changed.").into()),
        (_, "") => Err(tf!("O Windows não confirmou a mudança (código {:?}).", "Windows did not confirm the change (code {:?}).", status.code())),
        (_, e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result_path_example() -> PathBuf {
        PathBuf::from(r"C:\Temp\result.txt")
    }

    #[test]
    fn the_script_sets_one_fixed_file_or_gives_it_back_to_windows() {
        let s = script(&Choice::Fixed { drive: "D:".into(), gb: 24 }, &result_path_example());
        assert!(s.contains("AutomaticManagedPagefile = $false"));
        assert!(s.contains("Get-CimInstance Win32_PageFileSetting | Remove-CimInstance"));
        assert!(s.contains("Name = 'D:\\pagefile.sys'"));
        assert!(s.contains("InitialSize = [uint32]24576; MaximumSize = [uint32]24576"));
        assert!(s.contains(r"-LiteralPath 'C:\Temp\result.txt'"));
        let a = script(&Choice::Auto, &result_path_example());
        assert!(a.contains("AutomaticManagedPagefile = $true"));
        assert!(!a.contains("Remove-CimInstance"));
        // a quote in a path cannot end the PowerShell string
        let q = script(&Choice::Auto, Path::new(r"C:\Users\O'Neil\r.txt"));
        assert!(q.contains(r"'C:\Users\O''Neil\r.txt'"));
    }

    /// Writes both scripts into `PA_SCRIPT_DIR` (to check them with PowerShell's parser without
    /// running them); not run by default.
    #[test]
    #[ignore]
    fn write_the_scripts() {
        let Some(dir) = std::env::var_os("PA_SCRIPT_DIR").map(PathBuf::from) else { return };
        std::fs::write(dir.join("fixed.ps1"), script(&Choice::Fixed { drive: "D:".into(), gb: 32 }, &dir.join("r.txt"))).unwrap();
        std::fs::write(dir.join("auto.ps1"), script(&Choice::Auto, &dir.join("r.txt"))).unwrap();
    }

    #[test]
    fn lines_in_words() {
        assert_eq!(describe(r"D:\pagefile.sys 16384 16384"), "D: · 16 GB");
        assert_eq!(describe(r"c:\pagefile.sys 8192 32768"), "C: · 8–32 GB");
        assert!(describe(r"?:\pagefile.sys").contains("Windows"));
        assert!(describe(r"E:\pagefile.sys 0 0").starts_with("E: · "));
    }
}
