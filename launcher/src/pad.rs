//! Controllers for the Controle page: which pads are connected and of which kind (XInput ->
//! Xbox, Sony's vendor id -> PlayStation, anything else WinMM lists -> generic, exactly as the
//! runtime's generic reader decides: crates/victory-hle/src/modules/gameinput/generic.rs), their
//! live state for the test diagram, and the mapping file `VICTORY_PAD_MAPPINGS` the wizard writes
//! (one pad per line: `VVVV:PPPP[,Name],target:source,...` over WinMM's raw inputs).
use std::path::Path;

pub const MICROSOFT: u16 = 0x045E;
pub const SONY: u16 = 0x054C;
/// The runtime's default stick dead zone for generic pads (`VICTORY_PAD_DEADZONE`).
pub const DEFAULT_DEADZONE: f32 = 0.04;

const HAS_Z: u32 = 0x01;
const HAS_R: u32 = 0x02;
const HAS_U: u32 = 0x04;
const HAS_V: u32 = 0x08;
const HAS_POV: u32 = 0x10;
const POV_CENTERED: u32 = 0xFFFF;

/// What joyGetDevCapsW says about a pad.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Caps {
    pub vendor: u16,
    pub product: u16,
    pub flags: u32,
    /// X, Y, Z, R, U, V.
    pub ranges: [(u32, u32); 6],
    pub buttons: u32,
}

/// One joyGetPosEx reading.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Info {
    pub axes: [u32; 6],
    pub buttons: u32,
    pub pov: u32,
}

/// A pad's state for the diagram (sticks -1..1, up positive; triggers 0..1).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    /// Bits by `BUTTONS` order.
    pub buttons: u32,
    pub lt: f32,
    pub rt: f32,
    pub lx: f32,
    pub ly: f32,
    pub rx: f32,
    pub ry: f32,
}

/// The pad buttons the diagram shows, in bit order.
pub const BUTTONS: [&str; 14] = ["a", "b", "x", "y", "leftshoulder", "rightshoulder", "back", "start", "leftstick", "rightstick", "dpup", "dpdown", "dpleft", "dpright"];

fn bit(name: &str) -> u32 {
    BUTTONS.iter().position(|b| *b == name).map_or(0, |i| 1 << i)
}

impl State {
    pub fn pressed(&self, name: &str) -> bool {
        self.buttons & bit(name) != 0
    }

    /// What `--pad-demo` shows (screenshots): A held, RT at 60 %, the left stick up and right.
    pub fn demo() -> State {
        State { buttons: bit("a"), rt: 0.6, lx: 0.7, ly: 0.7, ..State::default() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Xbox,
    PlayStation,
    Generic,
}

/// Where a pad is read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    XInput(u32),
    WinMM(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pad {
    pub kind: Kind,
    pub name: String,
    pub vendor: u16,
    pub product: u16,
    pub from: Source,
    pub caps: Caps,
}

impl Pad {
    pub fn id(&self) -> String {
        format!("{:04X}:{:04X}", self.vendor, self.product)
    }

    /// `--pad-demo`'s pads, one of each kind (for screenshots; their state is `State::demo`).
    pub fn demos() -> Vec<Pad> {
        let winmm = |kind, vendor, product| Pad { kind, name: friendly_name(vendor, product, None, None), vendor, product, from: Source::WinMM(15), caps: Caps { vendor, product, ..Caps::default() } };
        vec![
            Pad { kind: Kind::Xbox, name: tf!("Controle Xbox (XInput, posição {})", "Xbox controller (XInput, slot {})", 1), vendor: MICROSOFT, product: 0, from: Source::XInput(3), caps: Caps::default() },
            winmm(Kind::PlayStation, SONY, 0x0CE6),
            winmm(Kind::Generic, 0x0079, 0x0006),
        ]
    }
}

/// A friendly name for well-known pads (WinMM only gives its localized driver name).
pub fn known_name(vendor: u16, product: u16) -> Option<&'static str> {
    Some(match (vendor, product) {
        (0x054C, 0x0CE6) => "DualSense",
        (0x054C, 0x0DF2) => "DualSense Edge",
        (0x054C, 0x05C4) | (0x054C, 0x09CC) => "DualShock 4",
        (0x054C, _) => "PlayStation",
        (MICROSOFT, _) => t!("Controle Xbox", "Xbox controller"),
        (0x057E, 0x2009) => "Nintendo Switch Pro Controller",
        (0x2DC8, _) => "8BitDo",
        (0x046D, 0xC216) => "Logitech F310 (D)",
        (0x046D, 0xC218) => "Logitech F510 (D)",
        (0x046D, 0xC219) => "Logitech F710 (D)",
        (0x0079, 0x0006) => "DragonRise",
        _ => return None,
    })
}

/// The name shown, in the order Windows' own Game Controllers panel (joy.cpl) would agree with:
/// the registry's OEMName, else the HID product string, else the table above, else "Controle
/// genérico VVVV:PPPP". One function, so the runtime can name pads the same way.
pub fn friendly_name(vendor: u16, product: u16, oem_name: Option<String>, hid_product: Option<String>) -> String {
    let clean = |s: Option<String>| s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if let Some(n) = clean(oem_name) {
        return n;
    }
    if let Some(n) = clean(hid_product) {
        return n;
    }
    match known_name(vendor, product) {
        Some(n) => n.to_string(),
        None => tf!("Controle genérico {:04X}:{:04X}", "Generic controller {:04X}:{:04X}", vendor, product),
    }
}

/// The registry key joy.cpl reads a pad's name from (`OEMName`), HKCU first, then HKLM.
pub fn oem_key(vendor: u16, product: u16) -> String {
    format!(r"System\CurrentControlSet\Control\MediaProperties\PrivateProperties\Joystick\OEM\VID_{vendor:04X}&PID_{product:04X}")
}

/// SDL's GUID for a USB pad (bus 3, version 0), as SDL_GameControllerDB lists DirectInput pads.
pub fn sdl_guid(vendor: u16, product: u16) -> String {
    let [v0, v1] = vendor.to_le_bytes();
    let [p0, p1] = product.to_le_bytes();
    format!("03000000{v0:02x}{v1:02x}0000{p0:02x}{p1:02x}000000000000")
}

/// The vendor/product pairs of HID device paths that are XInput collections (`&ig_`).
pub fn xinput_ids<S: AsRef<str>>(paths: &[S]) -> Vec<(u16, u16)> {
    let id = |path: &str, key: &str| {
        let at = path.find(key)? + key.len();
        u16::from_str_radix(path.get(at..at + 4)?, 16).ok()
    };
    let mut ids = Vec::new();
    for path in paths {
        let path = path.as_ref().to_ascii_lowercase();
        if !path.contains("&ig_") {
            continue;
        }
        if let (Some(v), Some(p)) = (id(&path, "vid_"), id(&path, "pid_")) {
            if !ids.contains(&(v, p)) {
                ids.push((v, p));
            }
        }
    }
    ids
}

/// What a WinMM pad is, as the runtime sees it: None when another reader has it (Microsoft's
/// vendor id, or an XInput collection).
pub fn classify(vendor: u16, product: u16, xinput: &[(u16, u16)]) -> Option<Kind> {
    match vendor {
        MICROSOFT => None,
        _ if xinput.contains(&(vendor, product)) => None,
        SONY => Some(Kind::PlayStation),
        _ => Some(Kind::Generic),
    }
}

fn norm(value: u32, (min, max): (u32, u32)) -> f32 {
    let (lo, hi) = if max > min { (min, max) } else { (0, 65535) };
    ((((value.clamp(lo, hi) - lo) as f32) / (hi - lo) as f32) * 2.0 - 1.0).clamp(-1.0, 1.0)
}

fn hat_bits(caps: &Caps, pov: u32) -> u32 {
    if caps.flags & HAS_POV == 0 || pov >= POV_CENTERED || pov > 36000 {
        return 0;
    }
    let mut b = 0;
    if pov <= 4500 || pov >= 31500 {
        b |= bit("dpup");
    }
    if (4500..=13500).contains(&pov) {
        b |= bit("dpright");
    }
    if (13500..=22500).contains(&pov) {
        b |= bit("dpdown");
    }
    if (22500..=31500).contains(&pov) {
        b |= bit("dpleft");
    }
    b
}

/// The built-in layout (`VICTORY_DINPUT_PAD`: "ps" default, "xbox"), as the runtime reads it.
pub fn by_layout(info: &Info, caps: &Caps, layout: &str) -> State {
    let has = |i: u32| info.buttons & (1 << i) != 0;
    let face = match layout {
        "xbox" => ["a", "b", "x", "y"],
        // Sony's own DirectInput order: square, cross, circle, triangle
        "sony" => ["x", "a", "b", "y"],
        _ => ["y", "b", "a", "x"],
    };
    let mut buttons = hat_bits(caps, info.pov);
    for (i, name) in face.iter().enumerate() {
        if has(i as u32) {
            buttons |= bit(name);
        }
    }
    for (i, name) in [(4, "leftshoulder"), (5, "rightshoulder"), (8, "back"), (9, "start"), (10, "leftstick"), (11, "rightstick")] {
        if has(i) {
            buttons |= bit(name);
        }
    }
    let axis = |i: usize| norm(info.axes[i], caps.ranges[i]);
    let f = |x: u32| caps.flags & x != 0;
    let (rx, ry) = if f(HAS_Z) && f(HAS_R) && !f(HAS_U) {
        if layout == "swap_rz" { (axis(3), -axis(2)) } else { (axis(2), -axis(3)) }
    } else if f(HAS_U) && f(HAS_R) {
        (axis(4), -axis(3))
    } else if f(HAS_U) && f(HAS_V) {
        (axis(4), -axis(5))
    } else {
        (0., 0.)
    };
    let (rx, ry, lt, rt) = if layout == "sony" {
        // right stick on Z/R, the triggers on U/V (rest at -1)
        (axis(2), -axis(3), ((axis(4) + 1.) / 2.).max(f32::from(u8::from(has(6)))), ((axis(5) + 1.) / 2.).max(f32::from(u8::from(has(7)))))
    } else {
        (rx, ry, f32::from(u8::from(has(6))), f32::from(u8::from(has(7))))
    };
    State { buttons, lt, rt, lx: axis(0), ly: -axis(1), rx, ry }
}

// ---------------------------------------------------------------- mapping file

/// A raw WinMM input as the mapping file writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raw {
    Button(u8),
    Hat(u8),
    /// Axis 0-5 (x y z r u v); `half`: Some(true) "+", Some(false) "-"; `invert`: "~".
    Axis { index: u8, half: Option<bool>, invert: bool },
}

const AXES: [&str; 6] = ["x", "y", "z", "r", "u", "v"];

impl Raw {
    pub fn text(self) -> String {
        match self {
            Raw::Button(n) => format!("b{n}"),
            Raw::Hat(d) => format!("h0.{d}"),
            Raw::Axis { index, half, invert } => format!("{}{}{}", match half {
                Some(true) => "+",
                Some(false) => "-",
                None => "",
            }, AXES[index as usize], if invert { "~" } else { "" }),
        }
    }

    pub fn parse(t: &str) -> Option<Raw> {
        let t = t.trim().to_ascii_lowercase();
        if let Some(n) = t.strip_prefix('b') {
            return n.parse::<u8>().ok().filter(|n| *n < 32).map(Raw::Button);
        }
        if let Some(d) = t.strip_prefix("h0.") {
            return d.parse::<u8>().ok().filter(|d| [1, 2, 4, 8].contains(d)).map(Raw::Hat);
        }
        let (half, rest) = match t.as_bytes().first()? {
            b'+' => (Some(true), &t[1..]),
            b'-' => (Some(false), &t[1..]),
            _ => (None, &t[..]),
        };
        let (rest, invert) = match rest.strip_suffix('~') {
            Some(r) => (r, true),
            None => (rest, false),
        };
        let index = AXES.iter().position(|a| *a == rest).or_else(|| rest.strip_prefix('a').and_then(|n| n.parse::<usize>().ok()).filter(|n| *n < 6))?;
        Some(Raw::Axis { index: index as u8, half, invert })
    }

    /// Its value now: -1..1 for a full axis, 0..1 otherwise.
    pub fn value(self, info: &Info, caps: &Caps) -> f32 {
        match self {
            Raw::Button(n) => f32::from(u8::from(info.buttons & (1 << n) != 0)),
            Raw::Hat(d) => {
                let name = match d {
                    1 => "dpup",
                    2 => "dpright",
                    4 => "dpdown",
                    _ => "dpleft",
                };
                f32::from(u8::from(hat_bits(caps, info.pov) & bit(name) != 0))
            }
            Raw::Axis { index, half, invert } => {
                let v = norm(info.axes[index as usize], caps.ranges[index as usize]);
                let v = if invert { -v } else { v };
                match half {
                    None => v,
                    Some(true) => v.max(0.),
                    Some(false) => (-v).max(0.),
                }
            }
        }
    }
}

/// The SDL targets the runtime takes.
pub const TARGETS: [&str; 20] = [
    "a", "b", "x", "y", "back", "start", "leftshoulder", "rightshoulder", "lefttrigger", "righttrigger", "leftstick", "rightstick", "dpup", "dpdown", "dpleft", "dpright", "leftx", "lefty", "rightx", "righty",
];

/// One pad's mapping.
#[derive(Clone, Debug, PartialEq)]
pub struct Mapping {
    pub vendor: u16,
    pub product: u16,
    pub name: String,
    pub inputs: Vec<(String, Raw)>,
}

/// THE mapping line (kept in one place so the format is easy to adjust):
/// `VVVV:PPPP,Name,target:source,...` (the name loses commas and colons).
pub fn mapping_line(vendor: u16, product: u16, name: &str, inputs: &[(String, Raw)]) -> String {
    let name: String = name.chars().filter(|c| !matches!(c, ',' | ':' | '#') && !c.is_control()).collect();
    let mut s = format!("{vendor:04X}:{product:04X}");
    if !name.trim().is_empty() {
        s += &format!(",{}", name.trim());
    }
    for (t, r) in inputs {
        s += &format!(",{t}:{}", r.text());
    }
    s
}

/// A line read with the runtime's rules (None: not a mapping line).
pub fn parse_line(line: &str) -> Option<Mapping> {
    let line = line.split('#').next()?.trim();
    if line.is_empty() {
        return None;
    }
    let mut fields = line.split(',').map(str::trim);
    let (v, p) = fields.next()?.split_once(':')?;
    let hex = |s: &str| (s.len() == 4).then(|| u16::from_str_radix(s, 16).ok()).flatten();
    let mut m = Mapping { vendor: hex(v)?, product: hex(p)?, name: String::new(), inputs: Vec::new() };
    for (i, f) in fields.enumerate() {
        if f.is_empty() {
            continue;
        }
        match f.split_once(':') {
            None if i == 0 => m.name = f.to_string(),
            None => return None,
            Some((k, _)) if k.trim().eq_ignore_ascii_case("platform") => {}
            Some((k, val)) => {
                let k = k.trim().to_ascii_lowercase();
                let ignored = ["guide", "misc1", "paddle1", "paddle2", "paddle3", "paddle4", "touchpad"].contains(&k.as_str());
                if !TARGETS.contains(&k.as_str()) && !ignored {
                    return None;
                }
                let r = Raw::parse(val)?;
                if !ignored {
                    m.inputs.push((k, r));
                }
            }
        }
    }
    Some(m)
}

/// The mappings of a file (a later line for a pad replaces an earlier one).
pub fn parse_file(text: &str) -> Vec<Mapping> {
    let mut v: Vec<Mapping> = Vec::new();
    for m in text.lines().filter_map(parse_line) {
        v.retain(|o| (o.vendor, o.product) != (m.vendor, m.product));
        v.push(m);
    }
    v
}

/// `text` with `line` as the pad's only line (its earlier lines dropped, comments and other
/// pads kept), ending in a newline.
pub fn upsert(text: &str, vendor: u16, product: u16, line: &str) -> String {
    let mut out: Vec<String> = text.lines().filter(|l| parse_line(l).is_none_or(|m| (m.vendor, m.product) != (vendor, product))).map(str::to_string).collect();
    if out.is_empty() {
        out.push(t!("# Project Alpha: controles genéricos (VICTORY_PAD_MAPPINGS). Uma linha por controle.", "# Project Alpha: generic controllers (VICTORY_PAD_MAPPINGS). One line per controller.").into());
    }
    out.push(line.to_string());
    out.join("\r\n") + "\r\n"
}

pub fn save_mapping(path: &Path, vendor: u16, product: u16, line: &str) -> std::io::Result<()> {
    let old = std::fs::read_to_string(path).unwrap_or_default();
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(path, upsert(&old, vendor, product, line))
}

/// The pad by its mapping (as the runtime's `apply`).
pub fn by_mapping(m: &Mapping, info: &Info, caps: &Caps) -> State {
    let mut s = State::default();
    let further = |a: f32, b: f32| if b.abs() > a.abs() { b } else { a };
    for (t, r) in &m.inputs {
        let v = r.value(info, caps);
        let full = matches!(r, Raw::Axis { half: None, .. });
        let trig = if full { (v + 1.) / 2. } else { v }.clamp(0., 1.);
        match t.as_str() {
            "lefttrigger" => s.lt = s.lt.max(trig),
            "righttrigger" => s.rt = s.rt.max(trig),
            "leftx" => s.lx = further(s.lx, v),
            "lefty" => s.ly = further(s.ly, -v),
            "rightx" => s.rx = further(s.rx, v),
            "righty" => s.ry = further(s.ry, -v),
            name if v > 0.5 => s.buttons |= bit(name),
            _ => {}
        }
    }
    s
}

// ---------------------------------------------------------------- the wizard

/// The wizard's steps, in order (SDL target names).
pub const STEPS: [&str; 20] = [
    "a", "b", "x", "y", "leftshoulder", "rightshoulder", "lefttrigger", "righttrigger", "leftstick", "rightstick", "back", "start", "dpup", "dpdown", "dpleft", "dpright", "leftx", "lefty", "rightx", "righty",
];

/// What the wizard asks for a target, in the names the kind of pad prints on its buttons.
pub fn prompt(target: &str, kind: Kind) -> &'static str {
    if kind == Kind::PlayStation {
        let ps = match target {
            "a" => Some(t!("Pressione ✕ (o botão de baixo)", "Press ✕ (the bottom button)")),
            "b" => Some(t!("Pressione ○ (o botão da direita)", "Press ○ (the right button)")),
            "x" => Some(t!("Pressione □ (o botão da esquerda)", "Press □ (the left button)")),
            "y" => Some(t!("Pressione △ (o botão de cima)", "Press △ (the top button)")),
            "leftshoulder" => Some(t!("Pressione L1 (ombro esquerdo)", "Press L1 (left shoulder)")),
            "rightshoulder" => Some(t!("Pressione R1 (ombro direito)", "Press R1 (right shoulder)")),
            "lefttrigger" => Some(t!("Aperte L2 (gatilho esquerdo)", "Pull L2 (left trigger)")),
            "righttrigger" => Some(t!("Aperte R2 (gatilho direito)", "Pull R2 (right trigger)")),
            "leftstick" => Some(t!("Clique o analógico esquerdo (L3)", "Click the left stick (L3)")),
            "rightstick" => Some(t!("Clique o analógico direito (R3)", "Click the right stick (R3)")),
            "back" => Some(t!("Pressione Create", "Press Create")),
            "start" => Some(t!("Pressione Options", "Press Options")),
            _ => None,
        };
        if let Some(p) = ps {
            return p;
        }
    }
    match target {
        "a" => t!("Pressione A (o botão de baixo)", "Press A (the bottom button)"),
        "b" => t!("Pressione B (o botão da direita)", "Press B (the right button)"),
        "x" => t!("Pressione X (o botão da esquerda)", "Press X (the left button)"),
        "y" => t!("Pressione Y (o botão de cima)", "Press Y (the top button)"),
        "leftshoulder" => t!("Pressione LB (ombro esquerdo)", "Press LB (left shoulder)"),
        "rightshoulder" => t!("Pressione RB (ombro direito)", "Press RB (right shoulder)"),
        "lefttrigger" => t!("Aperte LT (gatilho esquerdo)", "Pull LT (left trigger)"),
        "righttrigger" => t!("Aperte RT (gatilho direito)", "Pull RT (right trigger)"),
        "leftstick" => t!("Clique o analógico esquerdo (LS)", "Click the left stick (LS)"),
        "rightstick" => t!("Clique o analógico direito (RS)", "Click the right stick (RS)"),
        "back" if kind == Kind::Xbox => t!("Pressione View", "Press View"),
        "start" if kind == Kind::Xbox => t!("Pressione Menu", "Press Menu"),
        "back" => t!("Pressione View / Select / Share", "Press View / Select / Share"),
        "start" => t!("Pressione Menu / Start / Options", "Press Menu / Start / Options"),
        "dpup" => t!("Direcional para cima", "D-pad up"),
        "dpdown" => t!("Direcional para baixo", "D-pad down"),
        "dpleft" => t!("Direcional para a esquerda", "D-pad left"),
        "dpright" => t!("Direcional para a direita", "D-pad right"),
        "leftx" => t!("Mova o analógico esquerdo para a DIREITA", "Move the left stick RIGHT"),
        "lefty" => t!("Mova o analógico esquerdo para BAIXO", "Move the left stick DOWN"),
        "rightx" => t!("Mova o analógico direito para a DIREITA", "Move the right stick RIGHT"),
        _ => t!("Mova o analógico direito para BAIXO", "Move the right stick DOWN"),
    }
}

/// What changed from `rest` (the pad at rest when the step began) to `now`, as the source for
/// `target`: a new button, a hat direction, or an axis pushed past half. Stick targets take the
/// axis (inverted when it went the other way: the step asks right/down, the positive sides);
/// button and trigger targets take an axis half (`+z`/`-z`).
pub fn detect(target: &str, rest: &Info, now: &Info, caps: &Caps) -> Option<Raw> {
    let stick = matches!(target, "leftx" | "lefty" | "rightx" | "righty");
    if !stick {
        let new = now.buttons & !rest.buttons;
        if new != 0 {
            return Some(Raw::Button(new.trailing_zeros() as u8));
        }
        if caps.flags & HAS_POV != 0 && now.pov != rest.pov && now.pov < POV_CENTERED && now.pov <= 36000 {
            let d = match now.pov {
                p if p <= 2250 || p >= 33750 => 1,
                p if p < 11250 => 2,
                p if p < 20250 => 4,
                p if p < 29250 => 8,
                _ => 1,
            };
            return Some(Raw::Hat(d));
        }
    }
    // the axis that moved furthest from where it rested
    let mut best: Option<(usize, f32)> = None;
    for i in 0..6 {
        let present = match i {
            0 | 1 => true,
            2 => caps.flags & HAS_Z != 0,
            3 => caps.flags & HAS_R != 0,
            4 => caps.flags & HAS_U != 0,
            _ => caps.flags & HAS_V != 0,
        };
        if !present {
            continue;
        }
        let d = norm(now.axes[i], caps.ranges[i]) - norm(rest.axes[i], caps.ranges[i]);
        if d.abs() > 0.5 && best.is_none_or(|(_, b)| d.abs() > b.abs()) {
            best = Some((i, d));
        }
    }
    let (i, d) = best?;
    let at = norm(now.axes[i], caps.ranges[i]);
    Some(if stick {
        Raw::Axis { index: i as u8, half: None, invert: d < 0. }
    } else {
        Raw::Axis { index: i as u8, half: Some(at > 0.), invert: false }
    })
}

// ---------------------------------------------------------------- reading the hardware

#[cfg(windows)]
mod host {
    use super::*;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    };
    use windows_sys::Win32::Devices::HumanInterfaceDevice::{HidD_GetHidGuid, HidD_GetProductString};
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows_sys::Win32::Media::Multimedia::{joyGetDevCapsW, joyGetNumDevs, joyGetPosEx, JOYCAPSW, JOYINFOEX};
    use windows_sys::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};

    const RETURN_ALL: u32 = 0xFF;

    pub fn info(joy: u32) -> Option<Info> {
        let mut raw = JOYINFOEX { dwSize: size_of::<JOYINFOEX>() as u32, dwFlags: RETURN_ALL, ..Default::default() };
        // SAFETY: a sized JOYINFOEX.
        if unsafe { joyGetPosEx(joy, &mut raw) } != 0 {
            return None;
        }
        Some(Info { axes: [raw.dwXpos, raw.dwYpos, raw.dwZpos, raw.dwRpos, raw.dwUpos, raw.dwVpos], buttons: raw.dwButtons, pov: raw.dwPOV })
    }

    pub fn caps(joy: u32) -> Option<(Caps, String)> {
        let mut raw = JOYCAPSW::default();
        // SAFETY: room for the caps, as long as we say.
        if unsafe { joyGetDevCapsW(joy as usize, &mut raw, size_of::<JOYCAPSW>() as u32) } != 0 {
            return None;
        }
        let name = raw.szPname;
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        let caps = Caps {
            vendor: raw.wMid,
            product: raw.wPid,
            flags: raw.wCaps,
            ranges: [(raw.wXmin, raw.wXmax), (raw.wYmin, raw.wYmax), (raw.wZmin, raw.wZmax), (raw.wRmin, raw.wRmax), (raw.wUmin, raw.wUmax), (raw.wVmin, raw.wVmax)],
            buttons: raw.wNumButtons,
        };
        Some((caps, String::from_utf16_lossy(&name[..end]).trim().to_string()))
    }

    pub fn xinput(slot: u32) -> Option<State> {
        let mut st: XINPUT_STATE = unsafe { std::mem::zeroed() };
        // SAFETY: a plain query into our struct.
        if unsafe { XInputGetState(slot, &mut st) } != 0 {
            return None;
        }
        let g = st.Gamepad;
        let w = g.wButtons;
        let mut buttons = 0;
        for (mask, name) in [(0x1000, "a"), (0x2000, "b"), (0x4000, "x"), (0x8000, "y"), (0x0100, "leftshoulder"), (0x0200, "rightshoulder"), (0x0020, "back"), (0x0010, "start"), (0x0040, "leftstick"), (0x0080, "rightstick"), (0x0001, "dpup"), (0x0002, "dpdown"), (0x0004, "dpleft"), (0x0008, "dpright")] {
            if w & mask != 0 {
                buttons |= bit(name);
            }
        }
        let s = |v: i16| (v as f32 / 32767.).clamp(-1., 1.);
        Some(State { buttons, lt: g.bLeftTrigger as f32 / 255., rt: g.bRightTrigger as f32 / 255., lx: s(g.sThumbLX), ly: s(g.sThumbLY), rx: s(g.sThumbRX), ry: s(g.sThumbRY) })
    }

    pub fn hid_paths() -> Vec<String> {
        let mut paths = Vec::new();
        // SAFETY: plain queries into buffers we own; the list is destroyed before returning.
        unsafe {
            let mut guid = std::mem::zeroed();
            HidD_GetHidGuid(&mut guid);
            let set = SetupDiGetClassDevsW(&guid, std::ptr::null(), std::ptr::null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
            if set == INVALID_HANDLE_VALUE as isize {
                return paths;
            }
            for index in 0.. {
                let mut interface = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..std::mem::zeroed() };
                if SetupDiEnumDeviceInterfaces(set, std::ptr::null(), &guid, index, &mut interface) == 0 {
                    break;
                }
                let mut size = 0;
                SetupDiGetDeviceInterfaceDetailW(set, &interface, std::ptr::null_mut(), 0, &mut size, std::ptr::null_mut());
                if size == 0 {
                    continue;
                }
                let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
                let detail = buffer.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
                (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                if SetupDiGetDeviceInterfaceDetailW(set, &interface, detail, size, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                    continue;
                }
                let start = std::ptr::addr_of!((*detail).DevicePath).cast::<u16>();
                let room = (size as usize - std::mem::offset_of!(SP_DEVICE_INTERFACE_DETAIL_DATA_W, DevicePath)) / 2;
                let wide = std::slice::from_raw_parts(start, room);
                let end = wide.iter().position(|&c| c == 0).unwrap_or(room);
                paths.push(String::from_utf16_lossy(&wide[..end]));
            }
            SetupDiDestroyDeviceInfoList(set);
        }
        paths
    }

    /// The product string of the first HID device path for this vendor/product.
    fn hid_product(paths: &[String], vendor: u16, product: u16) -> Option<String> {
        let tag = format!("vid_{vendor:04x}&pid_{product:04x}");
        let path = paths.iter().find(|p| p.to_ascii_lowercase().contains(&tag))?;
        let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        // SAFETY: opened without access rights (a query only), closed below.
        let h = unsafe { CreateFileW(wide.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut()) };
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut buf = [0u16; 128];
        // SAFETY: the buffer's size in bytes.
        let ok = unsafe { HidD_GetProductString(h, buf.as_mut_ptr().cast(), (buf.len() * 2) as u32) };
        unsafe { CloseHandle(h) };
        if !ok {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }

    /// The pads connected now.
    pub fn scan() -> Vec<Pad> {
        let mut pads = Vec::new();
        for slot in 0..4 {
            if xinput(slot).is_some() {
                pads.push(Pad { kind: Kind::Xbox, name: tf!("Controle Xbox (XInput, posição {})", "Xbox controller (XInput, slot {})", slot + 1), vendor: MICROSOFT, product: 0, from: Source::XInput(slot), caps: Caps::default() });
            }
        }
        let paths = hid_paths();
        let xi = xinput_ids(&paths);
        // SAFETY: plain query.
        let n = unsafe { joyGetNumDevs() }.min(16);
        for joy in 0..n {
            if info(joy).is_none() {
                continue;
            }
            let Some((caps, _driver_name)) = caps(joy) else { continue };
            if let Some(kind) = classify(caps.vendor, caps.product, &xi) {
                let key = oem_key(caps.vendor, caps.product);
                let oem = crate::win::reg_text_user(&key, "OEMName").or_else(|| crate::win::reg_text(&key, "OEMName"));
                let name = friendly_name(caps.vendor, caps.product, oem, hid_product(&paths, caps.vendor, caps.product));
                pads.push(Pad { kind, name, vendor: caps.vendor, product: caps.product, from: Source::WinMM(joy), caps });
            }
        }
        pads
    }
}

#[cfg(windows)]
pub use host::{info, scan, xinput};

#[cfg(test)]
mod tests {
    use super::*;

    fn dragonrise() -> Caps {
        Caps { vendor: 0x0079, product: 0x0006, flags: HAS_Z | HAS_R | HAS_POV, ranges: [(0, 65535); 6], buttons: 12 }
    }
    fn idle() -> Info {
        Info { axes: [32767; 6], buttons: 0, pov: POV_CENTERED }
    }

    #[test]
    fn line_builder_matches_the_runtime_format() {
        let inputs: Vec<(String, Raw)> = vec![
            ("a".into(), Raw::Button(2)),
            ("dpup".into(), Raw::Hat(1)),
            ("lefttrigger".into(), Raw::Axis { index: 2, half: Some(true), invert: false }),
            ("righttrigger".into(), Raw::Axis { index: 2, half: Some(false), invert: false }),
            ("leftx".into(), Raw::Axis { index: 0, half: None, invert: false }),
            ("righty".into(), Raw::Axis { index: 3, half: None, invert: true }),
        ];
        let line = mapping_line(0x0079, 0x0006, "Dragon,Rise: pad", &inputs);
        assert_eq!(line, "0079:0006,DragonRise pad,a:b2,dpup:h0.1,lefttrigger:+z,righttrigger:-z,leftx:x,righty:r~");
        let m = parse_line(&line).unwrap();
        assert_eq!((m.vendor, m.product, m.name.as_str()), (0x79, 6, "DragonRise pad"));
        assert_eq!(m.inputs, inputs);
        assert_eq!(mapping_line(0x0E8F, 0x0003, "", &[]), "0E8F:0003");
        let example = "0079:0006,DragonRise,a:b2,b:b1,x:b3,y:b0,leftshoulder:b4,rightshoulder:b5,lefttrigger:b6,righttrigger:b7,back:b8,start:b9,leftstick:b10,rightstick:b11,dpup:h0.1,dpright:h0.2,dpdown:h0.4,dpleft:h0.8,leftx:x,lefty:y,rightx:z,righty:r";
        let m = parse_line(example).unwrap();
        assert_eq!(m.inputs.len(), 20);
        assert_eq!(mapping_line(m.vendor, m.product, &m.name, &m.inputs), example, "the runtime's example round-trips");
        assert!(parse_line("# only a comment").is_none() && parse_line("zz:0006,a:b1").is_none() && parse_line("0079:0006,jump:b1").is_none());
        assert_eq!(Raw::parse("a3"), Some(Raw::Axis { index: 3, half: None, invert: false }));
    }

    #[test]
    fn file_upsert_replaces_only_that_pad() {
        let text = "# mine\r\n0079:0006,Old,a:b0\r\n0E8F:0003,Other,a:b1\r\n0079:0006,Older,a:b3\r\n";
        let out = upsert(text, 0x0079, 0x0006, "0079:0006,New,a:b2");
        assert_eq!(out, "# mine\r\n0E8F:0003,Other,a:b1\r\n0079:0006,New,a:b2\r\n");
        let fresh = upsert("", 0x0079, 0x0006, "0079:0006,a:b2");
        assert!(fresh.starts_with('#') && fresh.ends_with("0079:0006,a:b2\r\n"));
        let all = parse_file(&out);
        assert_eq!(all.len(), 2);
        assert_eq!(all.iter().find(|m| m.vendor == 0x79).unwrap().name, "New");
        let d = std::env::temp_dir().join(format!("pa-pad-{}", std::process::id()));
        let p = d.join("gamepad-mappings.txt");
        save_mapping(&p, 0x0079, 0x0006, "0079:0006,A,a:b2").unwrap();
        save_mapping(&p, 0x0079, 0x0006, "0079:0006,B,a:b1").unwrap();
        let back = parse_file(&std::fs::read_to_string(&p).unwrap());
        assert_eq!((back.len(), back[0].name.as_str()), (1, "B"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn kinds_like_the_runtime() {
        let paths = [r"\\?\hid#vid_046d&pid_c21d&ig_00#8&2b1e5e8&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}"];
        let xi = xinput_ids(&paths);
        assert_eq!(xi, [(0x046D, 0xC21D)]);
        assert_eq!(classify(0x045E, 0x028E, &xi), None);
        assert_eq!(classify(0x046D, 0xC21D, &xi), None);
        assert_eq!(classify(0x054C, 0x0CE6, &xi), Some(Kind::PlayStation));
        assert_eq!(classify(0x0079, 0x0006, &xi), Some(Kind::Generic));
        assert_eq!(sdl_guid(0x0079, 0x0006), "03000000790000000600000000000000");
        assert_eq!(friendly_name(0x054C, 0x0CE6, Some("DualSense Wireless Controller".into()), Some("Wireless Controller".into())), "DualSense Wireless Controller");
        assert_eq!(friendly_name(0x054C, 0x0CE6, None, Some("Wireless Controller".into())), "Wireless Controller");
        assert_eq!(friendly_name(0x054C, 0x0CE6, Some(" ".into()), None), "DualSense");
        assert_eq!(friendly_name(0x1234, 0x5678, None, None), "Controle genérico 1234:5678");
        assert_eq!(oem_key(0x054c, 0x0ce6), r"System\CurrentControlSet\Control\MediaProperties\PrivateProperties\Joystick\OEM\VID_054C&PID_0CE6");
    }

    #[test]
    fn wizard_detection_and_states() {
        let c = dragonrise();
        let rest = idle();
        let mut now = rest;
        now.buttons = 1 << 2;
        assert_eq!(detect("a", &rest, &now, &c), Some(Raw::Button(2)));
        let mut now = rest;
        now.pov = 9000;
        assert_eq!(detect("dpright", &rest, &now, &c), Some(Raw::Hat(2)));
        let mut now = rest;
        now.axes[2] = 65535;
        assert_eq!(detect("lefttrigger", &rest, &now, &c), Some(Raw::Axis { index: 2, half: Some(true), invert: false }));
        now.axes[2] = 0;
        assert_eq!(detect("righttrigger", &rest, &now, &c), Some(Raw::Axis { index: 2, half: Some(false), invert: false }));
        let mut now = rest;
        now.axes[1] = 0;
        assert_eq!(detect("lefty", &rest, &now, &c), Some(Raw::Axis { index: 1, half: None, invert: true }), "pushed up when asked down: inverted");
        now.axes[1] = 65535;
        assert_eq!(detect("lefty", &rest, &now, &c), Some(Raw::Axis { index: 1, half: None, invert: false }));
        assert_eq!(detect("a", &rest, &rest, &c), None);
        let mut now = rest;
        now.axes[4] = 65535;
        assert_eq!(detect("rightx", &rest, &now, &c), None, "an axis the pad does not have");
        let mut i = idle();
        i.buttons = 1 << 2 | 1 << 9;
        i.axes[0] = 65535;
        i.pov = 0;
        let s = by_layout(&i, &c, "ps");
        assert!(s.pressed("a") && s.pressed("start") && s.pressed("dpup") && s.lx > 0.99);
        assert!(by_layout(&i, &c, "xbox").pressed("x"));
        let m = parse_line("0079:0006,a:b2,lefttrigger:+z,lefty:y").unwrap();
        let mut i = idle();
        i.buttons = 1 << 2;
        i.axes[2] = 65535;
        i.axes[1] = 0;
        let s = by_mapping(&m, &i, &c);
        assert!(s.pressed("a") && s.lt > 0.99 && s.ly > 0.99);
    }
}
