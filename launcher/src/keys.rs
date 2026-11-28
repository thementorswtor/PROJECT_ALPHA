//! Mouse and keyboard bindings (`VICTORY_MNK_BINDINGS`, the repository's `bindings.ini` format):
//! `Sensitivity = 0.135` and one `Control = key[, key...]` line per pad control. Keys are read
//! with the runtime's own rules (crates/victory-hle/src/modules/mnk.rs): A-Z, 0-9, a few names,
//! or Windows virtual-key codes such as 0xA2. Kept as virtual-key codes here.
use std::path::Path;

/// The repository's defaults (what victory.exe writes the first time, too).
pub const DEFAULTS: &str = include_str!("../../bindings.ini");

/// The pad controls in the file's order.
pub const CONTROLS: [&str; 20] = [
    "MoveUp", "MoveDown", "MoveLeft", "MoveRight", "RT", "LT", "A", "B", "X", "Y", "LB", "RB", "LS", "RS", "Menu", "View", "DpadUp", "DpadDown", "DpadLeft", "DpadRight",
];

/// The sensitivity the runtime uses when the file sets none.
pub const RUNTIME_SENSITIVITY: f32 = 0.045;
/// The F1 menu's bounds for the sensitivity.
pub const SENSITIVITY_RANGE: (f32, f32) = (0.015, 1.5);

/// The groups the page shows: title, then (control index, label), in the current language.
pub fn groups() -> [(&'static str, Vec<(usize, &'static str)>); 5] {
    [
        (t!("Movimento", "Movement"), vec![(0, t!("Andar para frente", "Move forward")), (1, t!("Andar para trás", "Move back")), (2, t!("Andar para a esquerda", "Move left")), (3, t!("Andar para a direita", "Move right"))]),
        (t!("Gatilhos e ombros", "Triggers and shoulders"), vec![(4, t!("Atirar", "Shoot")), (5, t!("Mirar", "Aim")), (10, t!("Ombro esquerdo", "Left shoulder")), (11, t!("Ombro direito", "Right shoulder"))]),
        (
            t!("Botões", "Buttons"),
            vec![(6, t!("Pular / correr", "Jump / sprint")), (7, t!("Voltar / cancelar", "Back / cancel")), (8, t!("Botão X", "X button")), (9, t!("Botão Y", "Y button")), (12, t!("Clique do analógico esquerdo", "Left stick click")), (13, t!("Clique do analógico direito", "Right stick click"))],
        ),
        (t!("Direcional", "D-pad"), vec![(16, t!("Direcional para cima", "D-pad up")), (17, t!("Direcional para baixo", "D-pad down")), (18, t!("Direcional para a esquerda", "D-pad left")), (19, t!("Direcional para a direita", "D-pad right"))]),
        (t!("Sistema", "System"), vec![(14, t!("Menu / pausa", "Menu / pause")), (15, t!("Visualizar (View)", "View"))]),
    ]
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bindings {
    pub sensitivity: f32,
    /// Virtual-key codes per control, in `CONTROLS` order.
    pub keys: [Vec<u8>; 20],
}

const NAMED: [(&str, u8); 17] = [
    ("Mouse1", 1),
    ("Mouse2", 2),
    ("Mouse3", 4),
    ("Mouse4", 5),
    ("Mouse5", 6),
    ("Backspace", 8),
    ("Tab", 9),
    ("Enter", 13),
    ("Shift", 16),
    ("Ctrl", 17),
    ("Alt", 18),
    ("Esc", 27),
    ("Space", 32),
    ("Left", 37),
    ("Up", 38),
    ("Right", 39),
    ("Down", 40),
];

/// A key as the runtime reads it (`key()` in mnk.rs).
pub fn key_code(name: &str) -> Option<u8> {
    let name = name.trim().to_ascii_uppercase();
    if name.len() == 1 && name.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(name.as_bytes()[0]);
    }
    if let Some(hex) = name.strip_prefix("0X") {
        return u8::from_str_radix(hex, 16).ok().filter(|v| *v > 0 && *v < 255);
    }
    NAMED.iter().find(|(n, _)| n.eq_ignore_ascii_case(&name)).map(|(_, v)| *v)
}

/// A key as the file writes it: the letter, digit or name the runtime knows, else `0xNN`.
pub fn key_name(vk: u8) -> String {
    if vk.is_ascii_uppercase() || vk.is_ascii_digit() {
        return (vk as char).to_string();
    }
    match NAMED.iter().find(|(_, v)| *v == vk) {
        Some((n, _)) => n.to_string(),
        None => format!("0x{vk:02X}"),
    }
}

/// A key as the page shows it (Portuguese, friendlier than the file's code).
pub fn key_label(vk: u8) -> String {
    let s = match vk {
        1 => t!("Mouse esq.", "Left mouse"),
        2 => t!("Mouse dir.", "Right mouse"),
        4 => t!("Mouse meio", "Middle mouse"),
        5 => "Mouse 4",
        6 => "Mouse 5",
        8 => "Backspace",
        9 => "Tab",
        13 => "Enter",
        16 => "Shift",
        17 => "Ctrl",
        18 => "Alt",
        20 => "Caps Lock",
        27 => "Esc",
        32 => t!("Espaço", "Space"),
        33 => "Page Up",
        34 => "Page Down",
        35 => "End",
        36 => "Home",
        37 => t!("Seta ←", "Arrow ←"),
        38 => t!("Seta ↑", "Arrow ↑"),
        39 => t!("Seta →", "Arrow →"),
        40 => t!("Seta ↓", "Arrow ↓"),
        45 => "Insert",
        46 => "Delete",
        0x60..=0x69 => return format!("Num {}", vk - 0x60),
        0x6A => "Num *",
        0x6B => "Num +",
        0x6D => "Num -",
        0x6E => "Num ,",
        0x6F => "Num /",
        0x70..=0x87 => return format!("F{}", vk - 0x6F),
        0xA0 => t!("Shift esq.", "Left Shift"),
        0xA1 => t!("Shift dir.", "Right Shift"),
        0xA2 => t!("Ctrl esq.", "Left Ctrl"),
        0xA3 => t!("Ctrl dir.", "Right Ctrl"),
        0xA4 => t!("Alt esq.", "Left Alt"),
        0xA5 => t!("Alt dir.", "Right Alt"),
        0xBA => t!("Ç", "Ç"),
        0xBB => "=",
        0xBC => ",",
        0xBD => "-",
        0xBE => ".",
        0xBF => ";",
        0xC0 => "'",
        0xDB => t!("´", "´"),
        0xDC => "]",
        0xDD => "[",
        0xDE => "~",
        0xE2 => "\\",
        _ => return key_name(vk),
    };
    s.to_string()
}

/// Keys a capture never takes: Esc cancels it, F1 opens the game's menu, the left/right
/// modifier codes (Shift/Ctrl/Alt come as their plain codes first), IME packets.
pub fn capturable(vk: u8) -> bool {
    !matches!(vk, 0 | 0x1B | 0x70 | 0xA0..=0xA5 | 0xE5 | 0xE7 | 0xFF)
}

/// The file read with the runtime's rules (a line it would refuse is an error here too).
pub fn parse(text: &str) -> Result<Bindings, String> {
    let mut b = Bindings { sensitivity: RUNTIME_SENSITIVITY, keys: Default::default() };
    for (i, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let err = || tf!("linha {}: \"{}\" não é válida", "line {}: \"{}\" is not valid", i + 1, line);
        let (out, input) = line.split_once('=').ok_or_else(err)?;
        let out = out.trim();
        if out.eq_ignore_ascii_case("Sensitivity") {
            b.sensitivity = input.trim().parse::<f32>().ok().filter(|s| s.is_finite() && *s > 0.0).ok_or_else(err)?;
            continue;
        }
        let keys = input.split(',').map(|k| key_code(k).ok_or_else(err)).collect::<Result<Vec<_>, _>>()?;
        let index = CONTROLS.iter().position(|c| c.eq_ignore_ascii_case(out)).ok_or_else(err)?;
        for k in keys {
            if !b.keys[index].contains(&k) {
                b.keys[index].push(k);
            }
        }
    }
    Ok(b)
}

/// The file text: the defaults' comment header, the sensitivity, then each control that has a
/// key (a control with none is left out: the runtime refuses an empty list).
pub fn serialize(b: &Bindings) -> String {
    let mut out = String::new();
    for line in DEFAULTS.lines().take_while(|l| l.trim_start().starts_with('#')) {
        out += line.trim_end();
        out.push('\n');
    }
    out += &format!("Sensitivity = {}\n", b.sensitivity);
    for (name, keys) in CONTROLS.iter().zip(&b.keys) {
        if !keys.is_empty() {
            out += &format!("{name} = {}\n", keys.iter().map(|k| key_name(*k)).collect::<Vec<_>>().join(", "));
        }
    }
    out
}

pub fn defaults() -> Bindings {
    parse(DEFAULTS).expect("the repository's bindings.ini reads")
}

/// Keys bound to more than one control: (key, control indexes).
pub fn conflicts(b: &Bindings) -> Vec<(u8, Vec<usize>)> {
    let mut seen: Vec<(u8, Vec<usize>)> = Vec::new();
    for (c, keys) in b.keys.iter().enumerate() {
        for k in keys {
            match seen.iter_mut().find(|(x, _)| x == k) {
                Some((_, v)) => v.push(c),
                None => seen.push((*k, vec![c])),
            }
        }
    }
    seen.retain(|(_, v)| v.len() > 1);
    seen
}

/// The Portuguese label of a control.
pub fn control_label(c: usize) -> &'static str {
    groups().into_iter().flat_map(|(_, l)| l).find(|(i, _)| *i == c).map_or(CONTROLS[c], |(_, l)| l)
}

/// Writes the defaults when there is no file yet.
pub fn ensure_file(path: &Path) -> std::io::Result<()> {
    if path.is_file() {
        return Ok(());
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(path, DEFAULTS.replace("\r\n", "\n"))
}

/// The file read (Ok(None): there is none).
pub fn load(path: &Path) -> Result<Option<Bindings>, String> {
    match std::fs::read(path) {
        Ok(bytes) => {
            let text = String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&bytes)).into_owned();
            parse(&text).map(Some)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Writes the file (through a temporary file) and reads it back with the runtime's rules.
pub fn save(path: &Path, b: &Bindings) -> Result<(), String> {
    let text = serialize(b);
    let back = parse(&text)?;
    if back != *b {
        return Err(t!("o arquivo gerado não lê de volta igual", "the file written does not read back the same").into());
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("ini.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip_exactly() {
        let d = defaults();
        assert_eq!(d.sensitivity, 0.135);
        assert_eq!(d.keys[4], [1], "RT = Mouse1");
        assert_eq!(d.keys[5], [2], "LT = Mouse2");
        assert_eq!(d.keys[6], [16, 13], "A = Shift, Enter");
        assert_eq!(d.keys[9], [b'F']);
        assert_eq!(serialize(&d), DEFAULTS.replace("\r\n", "\n"));
        assert!(conflicts(&d).is_empty());
    }

    #[test]
    fn runtime_rules() {
        assert_eq!(key_code("w"), Some(b'W'));
        assert_eq!(key_code(" 7 "), Some(b'7'));
        assert_eq!(key_code("0xa2"), Some(0xA2));
        assert_eq!(key_code("0XFF"), None);
        assert_eq!(key_code("0x00"), None);
        assert_eq!(key_code("mouse3"), Some(4));
        assert_eq!(key_code("F1"), None, "function keys go as codes");
        assert_eq!(key_code(""), None);
        assert!(parse("RT = NotAKey").is_err());
        assert!(parse("Jump = Space").is_err());
        assert!(parse("A =").is_err(), "an empty list is refused");
        assert!(parse("Sensitivity = -1").is_err());
        let b = parse("# c\nsensitivity=0.2 # x\nrt = mouse1\nRT = 0x70, Mouse1\n\nmoveup=W,0xA2").unwrap();
        assert_eq!(b.sensitivity, 0.2);
        assert_eq!(b.keys[4], [1, 0x70], "lines of one control add up, without repeats");
        assert_eq!(b.keys[0], [b'W', 0xA2]);
        assert_eq!(parse("").unwrap().sensitivity, RUNTIME_SENSITIVITY);
    }

    #[test]
    fn names_codes_and_files() {
        for vk in 1..=254u8 {
            assert_eq!(key_code(&key_name(vk)), Some(vk), "{vk:#x} writes back to itself");
        }
        assert_eq!(key_name(0x70), "0x70");
        assert_eq!(key_label(0x70), "F1");
        assert_eq!(key_label(0x63), "Num 3");
        assert_eq!(key_label(b'Q'), "Q");
        let mut b = defaults();
        b.keys[4] = vec![1, 0xA2, 0x7B];
        b.keys[15].clear();
        b.keys[8].push(b'F');
        b.sensitivity = 0.27;
        let text = serialize(&b);
        assert!(text.contains("RT = Mouse1, 0xA2, 0x7B\n"));
        assert!(!text.contains("View ="), "no keys, no line");
        assert!(text.contains("Sensitivity = 0.27\n"));
        assert_eq!(parse(&text).unwrap(), b);
        assert_eq!(conflicts(&b), vec![(b'F', vec![8, 9])]);
        let d = std::env::temp_dir().join(format!("pa-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let p = d.join("bindings.ini");
        assert_eq!(load(&p).unwrap(), None);
        ensure_file(&p).unwrap();
        assert_eq!(load(&p).unwrap(), Some(defaults()));
        save(&p, &b).unwrap();
        assert_eq!(load(&p).unwrap(), Some(b.clone()));
        ensure_file(&p).unwrap();
        assert_eq!(load(&p).unwrap(), Some(b), "an existing file is kept");
        std::fs::write(&p, "RT = ?").unwrap();
        assert!(load(&p).unwrap_err().contains("linha 1"));
        let _ = std::fs::remove_dir_all(d);
    }
}
