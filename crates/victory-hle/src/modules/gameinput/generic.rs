//! Generic gamepads (DirectInput/HID pads XInput does not list: generic USB
//! pads, 8BitDo in D-input mode, Switch Pro, Logitech F310 in D mode, ...),
//! read through WinMM's joystick API (`winmm.dll`, part of Windows: nothing
//! to install). They take the slots XInput and the PlayStation HID reader
//! leave empty. A reader thread polls the open pads every [`TICK`] and looks
//! for new ones every [`SCAN`]; [`pads`] hands out their latest states.
//!
//! WinMM lists XInput pads and PlayStation pads as joysticks too; those are
//! skipped ([`skip`]): Microsoft's vendor id (0x045E), Sony's (0x054C), and
//! any vendor/product pair that has an XInput HID collection (`&ig_` in its
//! device path, so third-party XInput pads too).
//!
//! A pad's buttons and axes come from a mapping in `VICTORY_PAD_MAPPINGS`
//! ([`parse_mappings`], written by the launcher's mapping wizard) or, without
//! one, from the built-in layout `VICTORY_DINPUT_PAD` names ([`Layout`]).
//!
//! The WinMM reading and the built-in layouts (DragonRise/PS-style and
//! Xbox-ordered face buttons, the POV hat as the D-pad, the right stick on
//! Z/R, R/U or U/V) are ported from the RTX 3070 fork of
//! Op-lite/victory-scarlett (`gameinput.rs`, `host::winmm`).

use super::{
    A, B, DOWN, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, PadState, RIGHT, RIGHT_SHOULDER,
    RIGHT_STICK, UP, VIEW, X, Y,
};

/// What `joyGetDevCapsW` says about a pad, as much as we use.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Caps {
    pub vendor: u16,
    pub product: u16,
    /// `wCaps`: which of Z, R, U, V and the POV hat the pad has.
    pub flags: u32,
    /// Ranges of X, Y, Z, R, U, V.
    pub ranges: [(u32, u32); 6],
}

/// One `joyGetPosEx` reading.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Info {
    /// X, Y, Z, R, U, V.
    pub axes: [u32; 6],
    pub buttons: u32,
    /// Hundredths of a degree clockwise from up; 0xFFFF centred.
    pub pov: u32,
}

const HAS_Z: u32 = 0x01;
const HAS_R: u32 = 0x02;
const HAS_U: u32 = 0x04;
const HAS_V: u32 = 0x08;
const HAS_POV: u32 = 0x10;
const POV_CENTERED: u32 = 0xFFFF;
const AXIS_X: usize = 0;
const AXIS_Y: usize = 1;
const AXIS_Z: usize = 2;
const AXIS_R: usize = 3;
const AXIS_U: usize = 4;
const AXIS_V: usize = 5;

/// The dead zone applied to generic pads' sticks when
/// `VICTORY_PAD_DEADZONE` does not set one: their rest is rarely exactly
/// centred (XInput and PlayStation pads get none: titles apply their own).
pub(super) const DEFAULT_DEADZONE: f32 = 0.04;

/// The built-in layout for pads without a mapping (`VICTORY_DINPUT_PAD`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Layout {
    /// The generic path is off.
    Off,
    /// DragonRise / PS-style face buttons: 0=Y, 1=B, 2=A, 3=X (default).
    Ps,
    /// Xbox-ordered face buttons: 0=A, 1=B, 2=X, 3=Y.
    Xbox,
    /// PS-style, with the right stick's axes swapped (R is X, Z is Y) on
    /// four-axis pads.
    SwapRz,
    /// Only pads with a mapping in `VICTORY_PAD_MAPPINGS` give input.
    MappedOnly,
}

impl Layout {
    /// `VICTORY_PAD_GENERIC=0` turns the generic path off; otherwise
    /// `VICTORY_DINPUT_PAD`: `0`/`off`/`false` off, `xbox`, `swap_rz`,
    /// `mapped`, anything else PS-style.
    pub(super) fn from_env(generic: Option<&str>, dinput: Option<&str>) -> Layout {
        if generic.is_some_and(|v| v.trim() == "0") {
            return Layout::Off;
        }
        match dinput.unwrap_or_default().trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" => Layout::Off,
            "xbox" => Layout::Xbox,
            "swap_rz" | "swap-rz" => Layout::SwapRz,
            "mapped" => Layout::MappedOnly,
            _ => Layout::Ps,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Layout::Off => "off",
            Layout::Ps => "ps",
            Layout::Xbox => "xbox",
            Layout::SwapRz => "swap_rz",
            Layout::MappedOnly => "mapped",
        }
    }
}

/// `VICTORY_PAD_DEADZONE=<0..0.5>`, the generic pads' stick dead zone;
/// [`DEFAULT_DEADZONE`] when unset or not a number.
pub(super) fn deadzone_from_env(value: Option<&str>) -> f32 {
    value
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .map_or(DEFAULT_DEADZONE, |v| v.clamp(0.0, 0.5))
}

/// A position in `min..=max` as -1 to 1 (0 to 65535 when the range is empty).
fn norm(value: u32, (min, max): (u32, u32)) -> f32 {
    let (lo, hi) = if max > min { (min, max) } else { (0, 65535) };
    let span = (hi - lo) as f32;
    (((value.clamp(lo, hi) - lo) as f32 / span) * 2.0 - 1.0).clamp(-1.0, 1.0)
}

fn dead(value: f32, deadzone: f32) -> f32 {
    if value.abs() < deadzone { 0.0 } else { value }
}

/// The POV hat as D-pad bits; the diagonals (45° apart) press two.
pub(super) fn hat(caps: &Caps, pov: u32) -> u32 {
    if caps.flags & HAS_POV == 0 || pov >= POV_CENTERED || pov > 36000 {
        return 0;
    }
    let mut bits = 0;
    if pov <= 4500 || pov >= 31500 {
        bits |= UP;
    }
    if (4500..=13500).contains(&pov) {
        bits |= RIGHT;
    }
    if (13500..=22500).contains(&pov) {
        bits |= DOWN;
    }
    if (22500..=31500).contains(&pov) {
        bits |= LEFT;
    }
    bits
}

/// The pad by the built-in layout: face buttons by `layout`, 4/5 shoulders,
/// 6/7 the triggers (digital), 8 View, 9 Menu, 10/11 the stick clicks, the
/// hat the D-pad, X/Y the left stick and the right stick where the pad has
/// it.
pub(super) fn convert(info: &Info, caps: &Caps, layout: Layout, deadzone: f32) -> PadState {
    let has = |index: u32| info.buttons & (1 << index) != 0;
    let face = match layout {
        Layout::Xbox => [A, B, X, Y],
        _ => [Y, B, A, X],
    };
    let rest = [
        (4, LEFT_SHOULDER),
        (5, RIGHT_SHOULDER),
        (8, VIEW),
        (9, MENU),
        (10, LEFT_STICK),
        (11, RIGHT_STICK),
    ];
    let buttons = face
        .iter()
        .enumerate()
        .map(|(i, &bit)| (i as u32, bit))
        .chain(rest)
        .filter(|&(index, _)| has(index))
        .fold(hat(caps, info.pov), |all, (_, bit)| all | bit);
    let axis = |index: usize, invert: bool| {
        let v = dead(norm(info.axes[index], caps.ranges[index]), deadzone);
        if invert { -v } else { v }
    };
    let flag = |f: u32| caps.flags & f != 0;
    // Four-axis pads (DragonRise) put the right stick on Z/R, five and
    // six-axis ones on R/U or U/V.
    let (right_x, right_y) = if flag(HAS_Z) && flag(HAS_R) && !flag(HAS_U) {
        if layout == Layout::SwapRz {
            (axis(AXIS_R, false), axis(AXIS_Z, true))
        } else {
            (axis(AXIS_Z, false), axis(AXIS_R, true))
        }
    } else if flag(HAS_U) && flag(HAS_R) {
        (axis(AXIS_U, false), axis(AXIS_R, true))
    } else if flag(HAS_U) && flag(HAS_V) {
        (axis(AXIS_U, false), axis(AXIS_V, true))
    } else {
        (0.0, 0.0)
    };
    PadState {
        buttons,
        left_trigger: if has(6) { 1.0 } else { 0.0 },
        right_trigger: if has(7) { 1.0 } else { 0.0 },
        left_x: axis(AXIS_X, false),
        left_y: axis(AXIS_Y, true),
        right_x,
        right_y,
    }
}

/// Where a mapped input goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Target {
    Button(u32),
    LeftTrigger,
    RightTrigger,
    LeftX,
    /// SDL's convention: down positive.
    LeftY,
    RightX,
    RightY,
    /// A name SDL knows that has no pad button here (guide, paddles, ...).
    Ignored,
}

impl Target {
    fn of(name: &str) -> Option<Target> {
        Some(match name {
            "a" => Target::Button(A),
            "b" => Target::Button(B),
            "x" => Target::Button(X),
            "y" => Target::Button(Y),
            "back" => Target::Button(VIEW),
            "start" => Target::Button(MENU),
            "leftshoulder" => Target::Button(LEFT_SHOULDER),
            "rightshoulder" => Target::Button(RIGHT_SHOULDER),
            "leftstick" => Target::Button(LEFT_STICK),
            "rightstick" => Target::Button(RIGHT_STICK),
            "dpup" => Target::Button(UP),
            "dpdown" => Target::Button(DOWN),
            "dpleft" => Target::Button(LEFT),
            "dpright" => Target::Button(RIGHT),
            "lefttrigger" => Target::LeftTrigger,
            "righttrigger" => Target::RightTrigger,
            "leftx" => Target::LeftX,
            "lefty" => Target::LeftY,
            "rightx" => Target::RightX,
            "righty" => Target::RightY,
            "guide" | "misc1" | "misc2" | "misc3" | "misc4" | "misc5" | "paddle1" | "paddle2"
            | "paddle3" | "paddle4" | "touchpad" => Target::Ignored,
            _ => return None,
        })
    }
}

/// Which part of an axis a mapping reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Half {
    Full,
    Positive,
    Negative,
}

/// A WinMM input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    /// Button bit `n` of `dwButtons` (button n+1 in Windows' Game
    /// Controllers panel).
    Button(u8),
    /// The POV hat: 1 up, 2 right, 4 down, 8 left.
    Hat(u8),
    /// Axis 0-5 (X, Y, Z, R, U, V).
    Axis { index: u8, half: Half, invert: bool },
}

impl Source {
    /// `b<n>`, `h0.<1|2|4|8>`, or `[+|-]<x|y|z|r|u|v|a0..a5>[~]`.
    fn of(text: &str) -> Option<Source> {
        if let Some(n) = text.strip_prefix('b') {
            return n.parse::<u8>().ok().filter(|&n| n < 32).map(Source::Button);
        }
        if let Some(dir) = text.strip_prefix("h0.") {
            return dir.parse::<u8>().ok().filter(|d| [1, 2, 4, 8].contains(d)).map(Source::Hat);
        }
        let (half, rest) = match text.as_bytes().first()? {
            b'+' => (Half::Positive, &text[1..]),
            b'-' => (Half::Negative, &text[1..]),
            _ => (Half::Full, text),
        };
        let (rest, invert) = match rest.strip_suffix('~') {
            Some(r) => (r, true),
            None => (rest, false),
        };
        let index = match rest {
            "x" | "a0" => 0,
            "y" | "a1" => 1,
            "z" | "a2" => 2,
            "r" | "a3" => 3,
            "u" | "a4" => 4,
            "v" | "a5" => 5,
            _ => return None,
        };
        Some(Source::Axis { index, half, invert })
    }

    /// -1 to 1 for a full axis, 0 to 1 for anything else.
    fn value(self, info: &Info, caps: &Caps) -> f32 {
        match self {
            Source::Button(n) => f32::from(u8::from(info.buttons & (1 << n) != 0)),
            Source::Hat(dir) => {
                let bit = match dir {
                    1 => UP,
                    2 => RIGHT,
                    4 => DOWN,
                    _ => LEFT,
                };
                f32::from(u8::from(hat(caps, info.pov) & bit != 0))
            }
            Source::Axis { index, half, invert } => {
                let i = usize::from(index);
                let v = norm(info.axes[i], caps.ranges[i]);
                let v = if invert { -v } else { v };
                match half {
                    Half::Full => v,
                    Half::Positive => v.max(0.0),
                    Half::Negative => (-v).max(0.0),
                }
            }
        }
    }

    fn is_full_axis(self) -> bool {
        matches!(self, Source::Axis { half: Half::Full, .. })
    }
}

/// One pad's mapping from `VICTORY_PAD_MAPPINGS`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Mapping {
    pub vendor: u16,
    pub product: u16,
    pub name: String,
    pub inputs: Vec<(Target, Source)>,
}

/// Parses a `VICTORY_PAD_MAPPINGS` file: one pad per line, SDL's mapping
/// syntax with WinMM's inputs.
///
/// ```text
/// # comment
/// 0079:0006,DragonRise pad,a:b2,b:b1,x:b3,y:b0,leftshoulder:b4,rightshoulder:b5,
///     lefttrigger:b6,righttrigger:b7,back:b8,start:b9,leftstick:b10,rightstick:b11,
///     dpup:h0.1,dpright:h0.2,dpdown:h0.4,dpleft:h0.8,leftx:x,lefty:y,rightx:z,righty:r,
/// ```
///
/// (one line in the file). The first field is the vendor and product id in
/// hex; the second, if it has no `:`, a name. Then `<target>:<source>`:
/// targets are SDL's names (`a b x y back start leftshoulder rightshoulder
/// lefttrigger righttrigger leftstick rightstick dpup dpdown dpleft dpright
/// leftx lefty rightx righty`; `guide`, `misc1`, `paddle1`.. are accepted and
/// ignored); sources are `b<n>` (button bit n, 0-31: button n+1 in Windows'
/// Game Controllers panel), `h0.<1|2|4|8>` (the POV hat up, right, down,
/// left), or an axis `x y z r u v` (also `a0`..`a5`) with an optional `+`
/// or `-` before it (that half only, 0 to 1) and `~` after it (inverted).
/// Like SDL, `lefty`/`righty` are positive downwards. A target may be listed
/// more than once (buttons are pressed by any, sticks and triggers take the
/// input pushed furthest). `platform:` and empty fields are ignored. A later
/// line for the same pad replaces an earlier one; a line that does not parse
/// is skipped, with its error in the second list.
pub(super) fn parse_mappings(text: &str) -> (Vec<Mapping>, Vec<String>) {
    let mut mappings: Vec<Mapping> = Vec::new();
    let mut errors = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        match parse_line(line) {
            Ok(m) => {
                mappings.retain(|o| (o.vendor, o.product) != (m.vendor, m.product));
                mappings.push(m);
            }
            Err(e) => errors.push(format!("line {}: {e}", number + 1)),
        }
    }
    (mappings, errors)
}

fn parse_line(line: &str) -> Result<Mapping, String> {
    let mut fields = line.split(',').map(str::trim);
    let id = fields.next().unwrap_or_default();
    let (vendor, product) = id
        .split_once(':')
        .and_then(|(v, p)| {
            let hex = |s: &str| (s.len() == 4).then(|| u16::from_str_radix(s, 16).ok()).flatten();
            Some((hex(v)?, hex(p)?))
        })
        .ok_or_else(|| format!("`{id}` is not <vendor>:<product> in hex (0079:0006)"))?;
    let mut mapping = Mapping { vendor, product, name: String::new(), inputs: Vec::new() };
    for (i, field) in fields.enumerate() {
        if field.is_empty() {
            continue;
        }
        let Some((key, value)) = field.split_once(':') else {
            if i == 0 {
                mapping.name = field.to_owned();
                continue;
            }
            return Err(format!("`{field}` is not <target>:<source>"));
        };
        let key = key.trim().to_ascii_lowercase();
        if key == "platform" {
            continue;
        }
        let target = Target::of(&key).ok_or_else(|| format!("unknown target `{key}`"))?;
        let value = value.trim().to_ascii_lowercase();
        let source = Source::of(&value).ok_or_else(|| format!("unknown source `{value}` for `{key}`"))?;
        if target != Target::Ignored {
            mapping.inputs.push((target, source));
        }
    }
    Ok(mapping)
}

/// The pad by its mapping.
pub(super) fn apply(mapping: &Mapping, info: &Info, caps: &Caps, deadzone: f32) -> PadState {
    let mut pad = PadState::default();
    let further = |a: f32, b: f32| if b.abs() > a.abs() { b } else { a };
    for &(target, source) in &mapping.inputs {
        let v = source.value(info, caps);
        let stick = if source.is_full_axis() { dead(v, deadzone) } else { v };
        // A full axis is a trigger from one end to the other.
        let trigger = if source.is_full_axis() { (v + 1.0) / 2.0 } else { v }.clamp(0.0, 1.0);
        match target {
            Target::Button(bit) if v > 0.5 => pad.buttons |= bit,
            Target::Button(_) | Target::Ignored => {}
            Target::LeftTrigger => pad.left_trigger = pad.left_trigger.max(trigger),
            Target::RightTrigger => pad.right_trigger = pad.right_trigger.max(trigger),
            Target::LeftX => pad.left_x = further(pad.left_x, stick),
            Target::LeftY => pad.left_y = further(pad.left_y, -stick),
            Target::RightX => pad.right_x = further(pad.right_x, stick),
            Target::RightY => pad.right_y = further(pad.right_y, -stick),
        }
    }
    pad
}

const MICROSOFT: u16 = 0x045E;
const SONY: u16 = 0x054C;

/// Why WinMM's joystick is not read as a generic pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Skip {
    /// Microsoft's: an XInput pad.
    Microsoft,
    /// Sony's: the PlayStation HID reader's.
    Sony,
    /// A pad with an XInput HID collection.
    XInput,
}

/// Whether to leave the pad `vendor`:`product` to the XInput or PlayStation
/// reader; `xinput` lists the vendor/product pairs with an XInput collection
/// ([`xinput_ids`]).
pub(super) fn skip(vendor: u16, product: u16, xinput: &[(u16, u16)]) -> Option<Skip> {
    match vendor {
        MICROSOFT => Some(Skip::Microsoft),
        SONY => Some(Skip::Sony),
        _ if xinput.contains(&(vendor, product)) => Some(Skip::XInput),
        _ => None,
    }
}

/// The vendor/product pairs of the HID device paths that are XInput
/// collections (`...vid_046d&pid_c21d&ig_00...`).
pub(super) fn xinput_ids<S: AsRef<str>>(paths: &[S]) -> Vec<(u16, u16)> {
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
        if let (Some(v), Some(p)) = (id(&path, "vid_"), id(&path, "pid_"))
            && !ids.contains(&(v, p))
        {
            ids.push((v, p));
        }
    }
    ids
}

/// SDL's GUID for a USB pad with this vendor and product (bus 3, version
/// 0), as SDL_GameControllerDB lists DirectInput pads: for looking the pad
/// up there.
pub(super) fn sdl_guid(vendor: u16, product: u16) -> String {
    let [v0, v1] = vendor.to_le_bytes();
    let [p0, p1] = product.to_le_bytes();
    format!("03000000{v0:02x}{v1:02x}0000{p0:02x}{p1:02x}000000000000")
}

#[cfg(windows)]
pub(super) use host::{name, pads, rumble};

#[cfg(windows)]
fn layout() -> Layout {
    static LAYOUT: std::sync::LazyLock<Layout> = std::sync::LazyLock::new(|| {
        let var = |name| std::env::var(name).ok();
        Layout::from_env(var("VICTORY_PAD_GENERIC").as_deref(), var("VICTORY_DINPUT_PAD").as_deref())
    });
    *LAYOUT
}

/// Whether generic pads are read at all (`VICTORY_PAD_GENERIC`,
/// `VICTORY_DINPUT_PAD`).
#[cfg(windows)]
pub(super) fn enabled() -> bool {
    layout() != Layout::Off
}

#[cfg(windows)]
mod host {
    use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Devices::HumanInterfaceDevice::joyConfigChanged;
    use windows_sys::Win32::Media::Multimedia::{
        JOYCAPSW, JOYINFOEX, joyGetDevCapsW, joyGetNumDevs, joyGetPosEx,
    };

    use super::{
        Caps, Info, Layout, Mapping, PadState, Skip, apply, convert, deadzone_from_env, layout,
        parse_mappings, sdl_guid, skip, xinput_ids,
    };

    /// How often the open pads are read: as often as the input poll.
    const TICK: Duration = Duration::from_millis(8);
    /// How often to look for pads that came or went.
    const SCAN: Duration = Duration::from_secs(2);
    /// WinMM's joystick ids.
    const MAX_JOYSTICKS: u32 = 16;
    /// `JOY_RETURNALL`: every axis, the buttons and the hat.
    const RETURN_ALL: u32 = 0xFF;

    struct Pad {
        /// This connection's: a pad that reconnects gets a new one.
        id: u64,
        name: String,
        state: PadState,
        /// The title asked it to rumble, which WinMM cannot (logged once).
        rumble_logged: bool,
    }

    static PADS: Mutex<Vec<Pad>> = Mutex::new(Vec::new());

    fn lock() -> MutexGuard<'static, Vec<Pad>> {
        PADS.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The open generic pads' latest states with their connection ids,
    /// oldest connection first; the first call starts the reader.
    pub(in super::super) fn pads() -> Vec<(u64, PadState)> {
        static STARTED: LazyLock<()> = LazyLock::new(|| {
            if let Err(error) = std::thread::Builder::new().name("generic pad reader".into()).spawn(read) {
                tracing::warn!(%error, "could not start the generic pad reader");
            }
        });
        LazyLock::force(&STARTED);
        lock().iter().map(|pad| (pad.id, pad.state)).collect()
    }

    /// The name of generic pad `id`, for the log.
    pub(in super::super) fn name(id: u64) -> Option<String> {
        lock().iter().find(|pad| pad.id == id).map(|pad| pad.name.clone())
    }

    /// WinMM has no force feedback: the title's rumble for a generic pad is
    /// dropped (said once per connection), and its input carries on.
    pub(in super::super) fn rumble(id: u64, low: u16, high: u16) {
        if (low, high) == (0, 0) {
            return;
        }
        if let Some(pad) = lock().iter_mut().find(|pad| pad.id == id)
            && !pad.rumble_logged
        {
            pad.rumble_logged = true;
            tracing::info!(pad = %pad.name, "generic pad: no rumble through WinMM");
        }
    }

    /// How a joystick id is read.
    enum Joy {
        /// Nothing there when last looked.
        Empty,
        /// A pad another reader has, or one with no mapping.
        Skipped { vendor: u16, product: u16 },
        Open { id: u64, caps: Caps, vendor: u16, product: u16, how: How },
    }

    enum How {
        Layout(Layout),
        Mapped(Arc<Mapping>),
    }

    fn info(joy: u32) -> Option<Info> {
        let mut raw = JOYINFOEX {
            dwSize: size_of::<JOYINFOEX>() as u32,
            dwFlags: RETURN_ALL,
            ..Default::default()
        };
        // SAFETY: a sized JOYINFOEX.
        if unsafe { joyGetPosEx(joy, &mut raw) } != 0 {
            return None;
        }
        Some(Info {
            axes: [raw.dwXpos, raw.dwYpos, raw.dwZpos, raw.dwRpos, raw.dwUpos, raw.dwVpos],
            buttons: raw.dwButtons,
            pov: raw.dwPOV,
        })
    }

    fn caps(joy: u32) -> Option<(Caps, String)> {
        // SAFETY: plain data, all zeros valid.
        let mut raw: JOYCAPSW = unsafe { std::mem::zeroed() };
        // SAFETY: room for the caps, as long as we say.
        if unsafe { joyGetDevCapsW(joy as usize, &mut raw, size_of::<JOYCAPSW>() as u32) } != 0 {
            return None;
        }
        // Copies: the struct is packed.
        let name = raw.szPname;
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        let caps = Caps {
            vendor: raw.wMid,
            product: raw.wPid,
            flags: raw.wCaps,
            ranges: [
                (raw.wXmin, raw.wXmax),
                (raw.wYmin, raw.wYmax),
                (raw.wZmin, raw.wZmax),
                (raw.wRmin, raw.wRmax),
                (raw.wUmin, raw.wUmax),
                (raw.wVmin, raw.wVmax),
            ],
        };
        Some((caps, String::from_utf16_lossy(&name[..end]).trim().to_owned()))
    }

    /// `VICTORY_PAD_MAPPINGS`, read once.
    fn mappings() -> Vec<Arc<Mapping>> {
        let Some(path) = std::env::var_os("VICTORY_PAD_MAPPINGS").filter(|p| !p.is_empty()) else {
            return Vec::new();
        };
        let shown = std::path::Path::new(&path).display().to_string();
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                tracing::warn!(file = %shown, %error, "VICTORY_PAD_MAPPINGS: could not read the pad mappings");
                return Vec::new();
            }
        };
        let (mappings, errors) = parse_mappings(&text);
        for error in errors {
            tracing::warn!(file = %shown, %error, "VICTORY_PAD_MAPPINGS: line skipped");
        }
        tracing::info!(file = %shown, pads = mappings.len(), "generic pad mappings loaded");
        mappings.into_iter().map(Arc::new).collect()
    }

    /// The reader: reads the open pads every tick and, every [`SCAN`],
    /// looks at the empty and skipped joystick ids again.
    fn read() {
        let layout = layout();
        let deadzone = deadzone_from_env(std::env::var("VICTORY_PAD_DEADZONE").ok().as_deref());
        let mappings = mappings();
        // SAFETY: plain query.
        let count = unsafe { joyGetNumDevs() }.min(MAX_JOYSTICKS);
        if count == 0 {
            tracing::info!("generic pads: WinMM has no joystick driver");
            return;
        }
        tracing::info!(layout = layout.name(), deadzone, "generic pads read through WinMM");
        let mut joys: Vec<Joy> = (0..count).map(|_| Joy::Empty).collect();
        let mut next_id = 0u64;
        let mut next_scan = Instant::now();
        let mut hid_devices: Option<usize> = None;
        let mut xinput: Vec<(u16, u16)> = Vec::new();
        loop {
            let now = Instant::now();
            let scan = now >= next_scan;
            if scan {
                next_scan = now + SCAN;
                let paths: Vec<String> = super::super::playstation::hid_paths()
                    .iter()
                    .map(|p| String::from_utf16_lossy(p))
                    .collect();
                if hid_devices != Some(paths.len()) {
                    // A device came or went: WinMM reloads its joystick list
                    // (it may not see a pad plugged in after it started).
                    if hid_devices.is_some() {
                        // SAFETY: plain call.
                        unsafe { joyConfigChanged(0) };
                        recheck_open(&mut joys);
                    }
                    hid_devices = Some(paths.len());
                    xinput = xinput_ids(&paths);
                }
            }
            let mut states = Vec::new();
            for (joy, slot) in joys.iter_mut().enumerate() {
                let joy = joy as u32;
                match slot {
                    Joy::Open { id, caps, how, .. } => match info(joy) {
                        Some(info) => {
                            let state = match how {
                                How::Layout(layout) => convert(&info, caps, *layout, deadzone),
                                How::Mapped(m) => apply(m, &info, caps, deadzone),
                            };
                            states.push((*id, state));
                        }
                        None => {
                            let id = *id;
                            let name = lock().iter().find(|p| p.id == id).map(|p| p.name.clone());
                            tracing::info!(joystick = joy, pad = name.unwrap_or_default(), "generic pad disconnected");
                            lock().retain(|p| p.id != id);
                            *slot = Joy::Empty;
                        }
                    },
                    Joy::Skipped { .. } if scan && info(joy).is_none() => *slot = Joy::Empty,
                    Joy::Skipped { .. } => {}
                    Joy::Empty if scan && info(joy).is_some() => {
                        *slot = open(joy, layout, &mappings, &xinput, &mut next_id);
                    }
                    Joy::Empty => {}
                }
            }
            {
                let mut pads = lock();
                for (id, state) in states {
                    if let Some(pad) = pads.iter_mut().find(|p| p.id == id) {
                        pad.state = state;
                    }
                }
            }
            std::thread::sleep(TICK);
        }
    }

    /// After WinMM reloaded its list a joystick id may name another pad:
    /// one whose vendor or product changed is looked at as new.
    fn recheck_open(joys: &mut [Joy]) {
        for (joy, slot) in joys.iter_mut().enumerate() {
            let same = |vendor: u16, product: u16| {
                caps(joy as u32).is_some_and(|(c, _)| (c.vendor, c.product) == (vendor, product))
            };
            match slot {
                Joy::Open { id, vendor, product, .. } if !same(*vendor, *product) => {
                    let id = *id;
                    tracing::info!(joystick = joy, "generic pad gone after WinMM reloaded its joysticks");
                    lock().retain(|p| p.id != id);
                    *slot = Joy::Empty;
                }
                Joy::Skipped { vendor, product } if !same(*vendor, *product) => *slot = Joy::Empty,
                _ => {}
            }
        }
    }

    /// A joystick that just answered: skipped, or open with its mapping
    /// or the built-in layout. Logged once either way.
    fn open(
        joy: u32,
        layout: Layout,
        mappings: &[Arc<Mapping>],
        xinput: &[(u16, u16)],
        next_id: &mut u64,
    ) -> Joy {
        let Some((caps, name)) = caps(joy) else {
            tracing::info!(joystick = joy, "WinMM joystick skipped: could not read its capabilities");
            return Joy::Skipped { vendor: 0, product: 0 };
        };
        let (vendor, product) = (caps.vendor, caps.product);
        let vid = format!("{vendor:04X}");
        let pid = format!("{product:04X}");
        let guid = sdl_guid(vendor, product);
        if let Some(why) = skip(vendor, product, xinput) {
            let reader = match why {
                Skip::Microsoft | Skip::XInput => "XInput",
                Skip::Sony => "the PlayStation HID reader",
            };
            tracing::info!(joystick = joy, pad = %name, %vid, %pid, reason = ?why, "WinMM joystick left to {reader}");
            return Joy::Skipped { vendor, product };
        }
        let mapping = mappings.iter().find(|m| (m.vendor, m.product) == (vendor, product));
        let how = match (mapping, layout) {
            (Some(m), _) => How::Mapped(Arc::clone(m)),
            (None, Layout::MappedOnly) => {
                tracing::info!(
                    joystick = joy, pad = %name, %vid, %pid, %guid,
                    "generic pad has no mapping: map it in the launcher (no input from it until then)"
                );
                return Joy::Skipped { vendor, product };
            }
            (None, layout) => How::Layout(layout),
        };
        let id = *next_id;
        *next_id += 1;
        match &how {
            How::Mapped(m) => tracing::info!(
                joystick = joy, id, pad = %name, %vid, %pid, %guid, mapping = %m.name,
                "generic pad connected through WinMM, mapped by VICTORY_PAD_MAPPINGS"
            ),
            How::Layout(layout) => tracing::info!(
                joystick = joy, id, pad = %name, %vid, %pid, %guid, layout = layout.name(),
                "generic pad connected through WinMM, built-in layout (buttons wrong? map it in the launcher)"
            ),
        }
        lock().push(Pad { id, name, state: PadState::default(), rumble_logged: false });
        Joy::Open { id, caps, vendor, product, how }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A four-axis DragonRise pad (VID_0079&PID_0006): Z, R and the hat.
    fn dragonrise() -> Caps {
        Caps {
            vendor: 0x0079,
            product: 0x0006,
            flags: HAS_Z | HAS_R | HAS_POV,
            ranges: [(0, 65535); 6],
        }
    }

    fn idle() -> Info {
        Info { axes: [32767; 6], buttons: 0, pov: POV_CENTERED }
    }

    // Ported from the RTX 3070 fork's `winmm_dragonrise_maps_buttons_sticks_triggers_and_pov`.
    #[test]
    fn the_built_in_layout_reads_a_dragonrise_pad() {
        let caps = dragonrise();
        assert_eq!(convert(&idle(), &caps, Layout::Ps, DEFAULT_DEADZONE), PadState::default());
        // Button 3 (bit 2) A, 7 and 8 the triggers, 10 Menu, the hat up-right,
        // the left stick up-right, the right stick down-left.
        let active = Info {
            axes: [65535, 0, 0, 65535, 32767, 32767],
            buttons: (1 << 2) | (1 << 6) | (1 << 7) | (1 << 9),
            pov: 4500,
        };
        let p = convert(&active, &caps, Layout::Ps, DEFAULT_DEADZONE);
        assert_eq!(p.buttons, A | MENU | UP | RIGHT);
        assert_eq!((p.left_trigger, p.right_trigger), (1.0, 1.0));
        assert_eq!((p.left_x, p.left_y, p.right_x, p.right_y), (1.0, 1.0, -1.0, -1.0));
        // Xbox order: bit 0 is A, not Y.
        let first = Info { buttons: 1, ..idle() };
        assert_eq!(convert(&first, &caps, Layout::Xbox, 0.0).buttons, A);
        assert_eq!(convert(&first, &caps, Layout::Ps, 0.0).buttons, Y);
        // swap_rz: R is the right stick's X.
        let r = Info { axes: [32767, 32767, 32767, 65535, 32767, 32767], ..idle() };
        assert_eq!(convert(&r, &caps, Layout::SwapRz, 0.0).right_x, 1.0);
        assert_eq!(convert(&r, &caps, Layout::Ps, 0.0).right_y, -1.0);
    }

    #[test]
    fn sticks_use_the_dead_zone_and_the_pads_ranges() {
        let mut caps = dragonrise();
        caps.ranges[AXIS_X] = (0, 255);
        let near = Info { axes: [133, 32767, 32767, 32767, 0, 0], ..idle() };
        // 133 of 0..255 is 0.043 right: under 0.05, over 0.04.
        assert_eq!(convert(&near, &caps, Layout::Ps, 0.05).left_x, 0.0);
        assert!(convert(&near, &caps, Layout::Ps, 0.04).left_x > 0.04);
        // Five and six-axis pads: the right stick on U/R, or U/V.
        let mut six = dragonrise();
        six.flags = HAS_Z | HAS_R | HAS_U | HAS_V;
        let info = Info { axes: [32767, 32767, 32767, 0, 65535, 32767], ..idle() };
        let p = convert(&info, &six, Layout::Ps, 0.0);
        assert_eq!((p.right_x, p.right_y), (1.0, 1.0));
        six.flags = HAS_U | HAS_V;
        let info = Info { axes: [32767, 32767, 32767, 32767, 0, 65535], ..idle() };
        let p = convert(&info, &six, Layout::Ps, 0.0);
        assert_eq!((p.right_x, p.right_y), (-1.0, -1.0));
    }

    #[test]
    fn the_hat_is_the_d_pad() {
        let caps = dragonrise();
        let cases = [
            (0, UP),
            (4500, UP | RIGHT),
            (9000, RIGHT),
            (13500, RIGHT | DOWN),
            (18000, DOWN),
            (22500, DOWN | LEFT),
            (27000, LEFT),
            (31500, LEFT | UP),
            (POV_CENTERED, 0),
            (36001, 0),
        ];
        for (pov, bits) in cases {
            assert_eq!(hat(&caps, pov), bits, "pov {pov}");
        }
        // A pad without a hat has no D-pad from it.
        let no_hat = Caps { flags: HAS_Z | HAS_R, ..caps };
        assert_eq!(hat(&no_hat, 0), 0);
    }

    #[test]
    fn a_mapping_file_parses() {
        let text = "# a comment\n\
            0079:0006,DragonRise,a:b2,b:b1,x:b3,y:b0,dpup:h0.1,leftx:x,lefty:y,rightx:z,righty:r~,\
            lefttrigger:+v,righttrigger:-v,guide:b12,platform:Windows,\n\
            \n\
            057e:2009,Switch Pro,a:b1,start:b9   # trailing comment\n\
            zzzz:0001,bad,a:b0\n\
            0079:0007,a:q3\n\
            0079:0008,Two,a:b0,dpleft:b40\n\
            0079:0006,Again,a:b0\n";
        let (mappings, errors) = parse_mappings(text);
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert!(errors[0].starts_with("line 5:"));
        assert!(errors[1].contains("unknown source `q3`"));
        assert!(errors[2].contains("b40"));
        // The later DragonRise line replaced the first.
        assert_eq!(mappings.len(), 2);
        assert_eq!((mappings[0].vendor, mappings[0].product, mappings[0].name.as_str()), (0x057E, 0x2009, "Switch Pro"));
        assert_eq!(mappings[0].inputs, [(Target::Button(A), Source::Button(1)), (Target::Button(MENU), Source::Button(9))]);
        assert_eq!(mappings[1].name, "Again");
        // The first DragonRise line on its own: every kind of source, guide ignored.
        let (first, _) = parse_mappings(text.lines().nth(1).unwrap());
        let inputs = &first[0].inputs;
        assert_eq!(inputs.len(), 11);
        assert_eq!(inputs[4], (Target::Button(UP), Source::Hat(1)));
        assert_eq!(inputs[8], (Target::RightY, Source::Axis { index: 3, half: Half::Full, invert: true }));
        assert_eq!(inputs[9], (Target::LeftTrigger, Source::Axis { index: 5, half: Half::Positive, invert: false }));
        assert_eq!(inputs[10], (Target::RightTrigger, Source::Axis { index: 5, half: Half::Negative, invert: false }));
        // Axis aliases, unnamed pads, upper case.
        let (m, e) = parse_mappings("0079:0006,LEFTX:A2,a:B0");
        assert!(e.is_empty());
        assert_eq!(m[0].name, "");
        assert_eq!(m[0].inputs[0], (Target::LeftX, Source::Axis { index: 2, half: Half::Full, invert: false }));
    }

    #[test]
    fn a_mapping_turns_winmm_inputs_into_pad_state() {
        let caps = dragonrise();
        let (m, _) = parse_mappings(
            "0079:0006,Pad,a:b2,b:b1,dpup:h0.1,dpup:b12,leftx:x,lefty:y,rightx:z,righty:r,\
             lefttrigger:+u,righttrigger:b7,back:-v,",
        );
        let m = &m[0];
        assert_eq!(apply(m, &idle(), &caps, DEFAULT_DEADZONE), PadState { left_trigger: 0.0, ..PadState::default() });
        let info = Info {
            // Left stick right and up (WinMM's Y grows downwards), right
            // stick left, U half way to its positive end, V at its negative end.
            axes: [65535, 0, 0, 32767, 49151, 0],
            buttons: (1 << 2) | (1 << 7),
            pov: 0,
        };
        let p = apply(m, &info, &caps, DEFAULT_DEADZONE);
        assert_eq!(p.buttons, A | UP | VIEW);
        assert_eq!((p.left_x, p.left_y, p.right_x, p.right_y), (1.0, 1.0, -1.0, 0.0));
        assert!((p.left_trigger - 0.5).abs() < 0.01);
        assert_eq!(p.right_trigger, 1.0);
        // The D-pad from a button as well as from the hat.
        let button = Info { buttons: 1 << 12, ..idle() };
        assert_eq!(apply(m, &button, &caps, 0.0).buttons, UP);
        // A full axis as a trigger: from one end (0) to the other (1).
        let (t, _) = parse_mappings("0079:0006,lefttrigger:z");
        let rest = Info { axes: [32767, 32767, 0, 32767, 32767, 32767], ..idle() };
        assert_eq!(apply(&t[0], &rest, &caps, 0.0).left_trigger, 0.0);
        let full = Info { axes: [32767, 32767, 65535, 32767, 32767, 32767], ..idle() };
        assert_eq!(apply(&t[0], &full, &caps, 0.0).left_trigger, 1.0);
    }

    #[test]
    fn pads_other_readers_have_are_skipped() {
        let xinput = xinput_ids(&[
            r"\\?\hid#vid_046d&pid_c21d&ig_00#8&2b1e5e8&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
            r"\\?\HID#VID_2DC8&PID_3106&IG_00#9&1c8b7f6&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
            r"\\?\hid#vid_0079&pid_0006#7&3a1f2b0&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
            r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0002057e_pid&2009#9&1&0#{4d1e55b2}",
        ]);
        assert_eq!(xinput, [(0x046D, 0xC21D), (0x2DC8, 0x3106)]);
        assert_eq!(skip(0x045E, 0x028E, &xinput), Some(Skip::Microsoft));
        assert_eq!(skip(0x054C, 0x0CE6, &xinput), Some(Skip::Sony));
        assert_eq!(skip(0x046D, 0xC21D, &xinput), Some(Skip::XInput));
        // The same Logitech pad in D mode is another product: generic.
        assert_eq!(skip(0x046D, 0xC216, &xinput), None);
        assert_eq!(skip(0x0079, 0x0006, &xinput), None);
        assert_eq!(skip(0x057E, 0x2009, &xinput), None);
    }

    #[test]
    fn switches_and_guid() {
        assert_eq!(Layout::from_env(None, None), Layout::Ps);
        assert_eq!(Layout::from_env(Some("1"), Some("xbox")), Layout::Xbox);
        assert_eq!(Layout::from_env(Some("0"), Some("xbox")), Layout::Off);
        assert_eq!(Layout::from_env(None, Some("OFF")), Layout::Off);
        assert_eq!(Layout::from_env(None, Some("swap-rz")), Layout::SwapRz);
        assert_eq!(Layout::from_env(None, Some("mapped")), Layout::MappedOnly);
        assert_eq!(deadzone_from_env(None), DEFAULT_DEADZONE);
        assert_eq!(deadzone_from_env(Some("0.2")), 0.2);
        assert_eq!(deadzone_from_env(Some("2")), 0.5);
        assert_eq!(deadzone_from_env(Some("-1")), 0.0);
        assert_eq!(deadzone_from_env(Some("x")), DEFAULT_DEADZONE);
        // As SDL_GameControllerDB lists the DragonRise pad.
        assert_eq!(sdl_guid(0x0079, 0x0006), "03000000790000000600000000000000");
        assert_eq!(sdl_guid(0x057E, 0x2009), "030000007e0500000920000000000000");
    }

    /// With a generic pad connected: prints every change of the generic
    /// pads' states for `VICTORY_PAD_SECONDS` (default 20); the log (with
    /// `RUST_LOG=info`) says which WinMM joysticks were skipped and why.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs a pad: cargo test -p victory-hle connected_generic_pads -- --ignored --nocapture"]
    fn connected_generic_pads() {
        use std::time::{Duration, Instant};
        let _ = tracing_subscriber_init();
        let seconds = std::env::var("VICTORY_PAD_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(20);
        let end = Instant::now() + Duration::from_secs(seconds);
        let mut last = Vec::new();
        while Instant::now() < end {
            let now = pads();
            if now != last {
                for (id, pad) in &now {
                    eprintln!(
                        "pad {id}: buttons {:#06x} lt {:.2} rt {:.2} left ({:.2}, {:.2}) right ({:.2}, {:.2})",
                        pad.buttons, pad.left_trigger, pad.right_trigger, pad.left_x, pad.left_y, pad.right_x, pad.right_y
                    );
                }
                last = now;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    /// Log lines on stderr, if no subscriber is set yet.
    #[cfg(windows)]
    fn tracing_subscriber_init() -> Result<(), tracing::subscriber::SetGlobalDefaultError> {
        struct Stderr;
        impl tracing::Subscriber for Stderr {
            fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
                *m.level() <= tracing::Level::INFO
            }
            fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
                tracing::span::Id::from_u64(1)
            }
            fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
            fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
            fn event(&self, e: &tracing::Event<'_>) {
                struct Fields(String);
                impl tracing::field::Visit for Fields {
                    fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn std::fmt::Debug) {
                        self.0.push_str(&format!(" {}={v:?}", f.name()));
                    }
                }
                let mut fields = Fields(String::new());
                e.record(&mut fields);
                eprintln!("{}{}", e.metadata().level(), fields.0);
            }
            fn enter(&self, _: &tracing::span::Id) {}
            fn exit(&self, _: &tracing::span::Id) {}
        }
        tracing::subscriber::set_global_default(Stderr)
    }
}
