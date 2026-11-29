//! The Controle page's controller art: Kenney's "Input Prompts" (CC0 1.0; assets/pads, see
//! LICENSE-Kenney.txt), rasterised through egui_extras' resvg path at the screen's pixel size
//! and kept per size. The controller silhouette becomes a Liquid Glass object (its white fill
//! turned into a translucent fill with a top highlight, a light rim along every edge, the button
//! holes included, and a soft shadow); the platform's button glyphs sit on it and light up in the
//! magenta-to-violet accent when pressed. Where each part sits: `LAYOUTS`, one table.
use crate::pad::{Kind, State};
use crate::theme::*;
use eframe::egui::{self, epaint::Vertex, pos2, vec2, Color32, Mesh, Pos2, Rect, Ui};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

macro_rules! art {
    ($($dir:literal: [$($name:literal),* $(,)?]),* $(,)?) => {
        /// Every SVG drawn, by Kenney's file name (without ".svg").
        const ART: &[(&str, &str)] = &[$($(($name, include_str!(concat!("../assets/pads/", $dir, "/", $name, ".svg")))),*),*];
    };
}
art! {
    "xbox": [
        "controller_xboxseries", "xbox_button_a", "xbox_button_b", "xbox_button_x", "xbox_button_y", "xbox_lb", "xbox_rb", "xbox_lt", "xbox_rt", "xbox_ls", "xbox_rs",
        "xbox_button_view", "xbox_button_menu", "xbox_guide", "xbox_dpad", "xbox_stick_l_right", "xbox_stick_l_down", "xbox_stick_r_right", "xbox_stick_r_down",
    ],
    "playstation": [
        "controller_playstation5", "playstation_button_cross", "playstation_button_circle", "playstation_button_square", "playstation_button_triangle",
        "playstation_trigger_l1", "playstation_trigger_r1", "playstation_trigger_l2", "playstation_trigger_r2", "playstation_button_l3", "playstation_button_r3",
        "playstation5_button_create", "playstation5_button_options", "playstation_dpad", "playstation_stick_l_right", "playstation_stick_l_down", "playstation_stick_r_right",
        "playstation_stick_r_down",
    ],
    "generic": [
        "controller_generic", "generic_button_circle", "generic_button_trigger_a", "generic_button_trigger_c", "generic_stick", "generic_stick_press", "generic_stick_right",
        "generic_stick_down",
    ],
}

fn svg(name: &str) -> Option<&'static str> {
    ART.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
}

// ---------------------------------------------------------------- where the parts are

/// What a part of the drawing shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    /// A button by its `pad::BUTTONS` name: the glyph lights up while it is held.
    Button(&'static str),
    /// A trigger (true: left): the glyph fills from the bottom by the trigger's value.
    Trigger(bool),
    /// A stick (true: left): a dot inside a ring by the axes; the ring lights up on a click.
    Stick(bool),
    /// The D-pad: the pressed directions' arms light up.
    Dpad,
    /// Shown, never lit (Xbox's guide button: the game does not read it).
    Decor,
}

/// One part: its glyph (Kenney's file name; none for a stick), its centre as a fraction of the
/// controller's box (`Layout::frame`; y below 0 is above the controller: the shoulders) and its
/// size as a fraction of the box's width (a stick: the ring's diameter). `mirror`: drawn flipped
/// left to right (the generic right trigger). `label`: the game's name for it printed on the
/// glyph (the generic pad's blank buttons).
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub spot: Spot,
    pub glyph: &'static str,
    pub at: [f32; 2],
    pub size: f32,
    pub mirror: bool,
    pub label: &'static str,
}

/// A controller: its silhouette and the box the silhouette fills inside the 64x64 SVG (x0, y0,
/// x1, y1 in SVG units), and its parts.
pub struct Layout {
    pub kind: Kind,
    pub art: &'static str,
    pub frame: [f32; 4],
    pub parts: &'static [Part],
}

const fn part(spot: Spot, glyph: &'static str, x: f32, y: f32, size: f32) -> Part {
    Part { spot, glyph, at: [x, y], size, mirror: false, label: "" }
}
const fn mirrored(p: Part) -> Part {
    Part { mirror: true, ..p }
}
const fn labelled(label: &'static str, p: Part) -> Part {
    Part { label, ..p }
}

/// THE table: where every glyph sits on each controller (tweak here). The face buttons, sticks
/// and D-pads sit on the silhouettes' own holes; the shoulders float above the controller,
/// triggers on top.
pub const LAYOUTS: [Layout; 3] = [
    Layout {
        kind: Kind::Xbox,
        art: "controller_xboxseries",
        frame: [8., 15., 56., 48.],
        parts: &[
            part(Spot::Trigger(true), "xbox_lt", 0.198, -0.288, 0.17),
            part(Spot::Trigger(false), "xbox_rt", 0.802, -0.288, 0.17),
            part(Spot::Button("leftshoulder"), "xbox_lb", 0.198, -0.085, 0.19),
            part(Spot::Button("rightshoulder"), "xbox_rb", 0.802, -0.085, 0.19),
            part(Spot::Stick(true), "", 0.260, 0.258, 0.17),
            part(Spot::Stick(false), "", 0.583, 0.515, 0.17),
            part(Spot::Dpad, "xbox_dpad", 0.365, 0.530, 0.17),
            part(Spot::Decor, "xbox_guide", 0.5, 0.152, 0.115),
            part(Spot::Button("back"), "xbox_button_view", 0.4375, 0.318, 0.072),
            part(Spot::Button("start"), "xbox_button_menu", 0.5625, 0.318, 0.072),
            part(Spot::Button("y"), "xbox_button_y", 0.729, 0.182, 0.122),
            part(Spot::Button("x"), "xbox_button_x", 0.646, 0.303, 0.122),
            part(Spot::Button("b"), "xbox_button_b", 0.8125, 0.303, 0.122),
            part(Spot::Button("a"), "xbox_button_a", 0.729, 0.424, 0.122),
        ],
    },
    Layout {
        kind: Kind::PlayStation,
        art: "controller_playstation5",
        frame: [7.75, 16., 56.25, 48.],
        parts: &[
            part(Spot::Trigger(true), "playstation_trigger_l2", 0.180, -0.322, 0.16),
            part(Spot::Trigger(false), "playstation_trigger_r2", 0.820, -0.322, 0.16),
            part(Spot::Button("leftshoulder"), "playstation_trigger_l1", 0.180, -0.105, 0.17),
            part(Spot::Button("rightshoulder"), "playstation_trigger_r1", 0.820, -0.105, 0.17),
            part(Spot::Stick(true), "", 0.356, 0.5, 0.155),
            part(Spot::Stick(false), "", 0.644, 0.5, 0.155),
            part(Spot::Dpad, "playstation_dpad", 0.211, 0.3125, 0.30),
            part(Spot::Button("back"), "playstation5_button_create", 0.304, 0.109, 0.093),
            part(Spot::Button("start"), "playstation5_button_options", 0.696, 0.109, 0.093),
            part(Spot::Button("y"), "playstation_button_triangle", 0.799, 0.234, 0.106),
            part(Spot::Button("x"), "playstation_button_square", 0.737, 0.328, 0.106),
            part(Spot::Button("b"), "playstation_button_circle", 0.861, 0.328, 0.106),
            part(Spot::Button("a"), "playstation_button_cross", 0.799, 0.422, 0.106),
        ],
    },
    Layout {
        kind: Kind::Generic,
        art: "controller_generic",
        frame: [7.85, 14., 56.1, 47.],
        parts: &[
            labelled("LT", part(Spot::Trigger(true), "generic_button_trigger_a", 0.169, -0.297, 0.16)),
            labelled("RT", mirrored(part(Spot::Trigger(false), "generic_button_trigger_a", 0.832, -0.297, 0.16))),
            labelled("LB", part(Spot::Button("leftshoulder"), "generic_button_trigger_c", 0.169, -0.085, 0.16)),
            labelled("RB", part(Spot::Button("rightshoulder"), "generic_button_trigger_c", 0.832, -0.085, 0.16)),
            part(Spot::Stick(true), "", 0.418, 0.615, 0.13),
            part(Spot::Stick(false), "", 0.583, 0.615, 0.13),
            part(Spot::Dpad, "xbox_dpad", 0.293, 0.394, 0.36),
            part(Spot::Button("back"), "generic_button_circle", 0.438, 0.227, 0.06),
            part(Spot::Button("start"), "generic_button_circle", 0.563, 0.227, 0.06),
            labelled("Y", part(Spot::Button("y"), "generic_button_circle", 0.708, 0.273, 0.128)),
            labelled("X", part(Spot::Button("x"), "generic_button_circle", 0.625, 0.394, 0.128)),
            labelled("B", part(Spot::Button("b"), "generic_button_circle", 0.791, 0.394, 0.128)),
            labelled("A", part(Spot::Button("a"), "generic_button_circle", 0.708, 0.515, 0.128)),
        ],
    },
];

pub fn layout(kind: Kind) -> &'static Layout {
    LAYOUTS.iter().find(|l| l.kind == kind).unwrap_or(&LAYOUTS[2])
}

/// The glyph a step of the mapping wizard (an SDL target) shows for a kind of pad: `None` for a
/// generic pad's face button (drawn as the four buttons with that one lit, `face_diamond`).
pub fn glyph_for(kind: Kind, target: &str) -> Option<&'static str> {
    let names: [&'static str; 3] = match target {
        "a" => ["xbox_button_a", "playstation_button_cross", ""],
        "b" => ["xbox_button_b", "playstation_button_circle", ""],
        "x" => ["xbox_button_x", "playstation_button_square", ""],
        "y" => ["xbox_button_y", "playstation_button_triangle", ""],
        "leftshoulder" => ["xbox_lb", "playstation_trigger_l1", "generic_button_trigger_c"],
        "rightshoulder" => ["xbox_rb", "playstation_trigger_r1", "generic_button_trigger_c"],
        "lefttrigger" => ["xbox_lt", "playstation_trigger_l2", "generic_button_trigger_a"],
        "righttrigger" => ["xbox_rt", "playstation_trigger_r2", "generic_button_trigger_a"],
        "leftstick" => ["xbox_ls", "playstation_button_l3", "generic_stick_press"],
        "rightstick" => ["xbox_rs", "playstation_button_r3", "generic_stick_press"],
        "back" => ["xbox_button_view", "playstation5_button_create", "generic_button_circle"],
        "start" => ["xbox_button_menu", "playstation5_button_options", "generic_button_circle"],
        "dpup" | "dpdown" | "dpleft" | "dpright" => ["xbox_dpad", "playstation_dpad", "xbox_dpad"],
        "leftx" => ["xbox_stick_l_right", "playstation_stick_l_right", "generic_stick_right"],
        "lefty" => ["xbox_stick_l_down", "playstation_stick_l_down", "generic_stick_down"],
        "rightx" => ["xbox_stick_r_right", "playstation_stick_r_right", "generic_stick_right"],
        "righty" => ["xbox_stick_r_down", "playstation_stick_r_down", "generic_stick_down"],
        _ => return None,
    };
    let n = names[match kind {
        Kind::Xbox => 0,
        Kind::PlayStation => 1,
        Kind::Generic => 2,
    }];
    (!n.is_empty()).then_some(n)
}

// ---------------------------------------------------------------- textures

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Look {
    /// White, the SVG's coverage as alpha (a tint colours it).
    Mask,
    /// The Liquid Glass object.
    Glass,
    /// A soft ring of light (no SVG): the glow around a lit part.
    Halo,
}

type Cache = HashMap<(&'static str, u32, Look), Option<egui::TextureHandle>>;
static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();

/// `name` rasterised `px` pixels square (all of Kenney's files are 64x64), made once per size.
fn texture(ctx: &egui::Context, name: &'static str, px: u32, look: Look) -> Option<egui::TextureId> {
    let px = px.clamp(8, 2048);
    let mut cache = CACHE.get_or_init(Default::default).lock().ok()?;
    if let Some(t) = cache.get(&(name, px, look)) {
        return t.as_ref().map(|t| t.id());
    }
    if cache.len() > 320 {
        // window resizes and DPI changes leave old sizes behind
        cache.clear();
    }
    let n = px as usize;
    let made = if look == Look::Halo { Some(vec![0.; n * n]) } else { coverage(name, px) }.map(|m| {
        let img = match look {
            Look::Mask => egui::ColorImage { size: [n, n], pixels: m.iter().map(|a| white(*a)).collect() },
            Look::Glass => glass_image(&m, n),
            Look::Halo => halo_image(n),
        };
        ctx.load_texture(format!("pad-{name}-{px}-{look:?}"), img, egui::TextureOptions::LINEAR)
    });
    let id = made.as_ref().map(|t| t.id());
    cache.insert((name, px, look), made);
    id
}

/// The SVG's coverage (0..1) per pixel, `px` square, through egui_extras (resvg).
fn coverage(name: &str, px: u32) -> Option<Vec<f32>> {
    let img = egui_extras::image::load_svg_bytes_with_size(svg(name)?.as_bytes(), Some(egui::SizeHint::Size(px, px))).ok()?;
    (img.size == [px as usize, px as usize]).then(|| img.pixels.iter().map(|c| c.a() as f32 / 255.).collect())
}

/// A box blur of radius `r`, `passes` times (edges clamped).
fn blur(src: &[f32], n: usize, r: usize, passes: usize) -> Vec<f32> {
    let mut a = src.to_vec();
    let mut b = vec![0f32; a.len()];
    let k = 1. / (2 * r + 1) as f32;
    for _ in 0..passes {
        // rows
        for y in 0..n {
            let row = &a[y * n..(y + 1) * n];
            let mut sum: f32 = (0..=2 * r).map(|i| row[i.saturating_sub(r).min(n - 1)]).sum();
            for x in 0..n {
                b[y * n + x] = sum * k;
                sum += row[(x + r + 1).min(n - 1)] - row[x.saturating_sub(r)];
            }
        }
        // columns
        for x in 0..n {
            let at = |y: usize| b[y.min(n - 1) * n + x];
            let mut sum: f32 = (0..=2 * r).map(|i| at(i.saturating_sub(r))).sum();
            for y in 0..n {
                a[y * n + x] = sum * k;
                sum += at(y + r + 1) - at(y.saturating_sub(r));
            }
        }
    }
    a
}

/// The silhouette as Liquid Glass, like `theme::glass` surfaces: a soft drop shadow, a faint
/// dark tint and a white fill brighter at the top, a 1-2 px rim along every edge (bright at the
/// top, about a third at the bottom). Premultiplied.
fn glass_image(m: &[f32], n: usize) -> egui::ColorImage {
    const SHADOW: f32 = 0.42;
    const TINT: f32 = 0.30;
    const FILL: f32 = 0.10;
    const SHINE: f32 = 0.12;
    const RIM: f32 = 0.62;
    let k = n as f32 / 64.; // pixels per SVG unit
    let inner = blur(m, n, ((k * 0.2).round() as usize).max(1), 2);
    let soft = blur(m, n, ((k * 0.8).round() as usize).max(2), 3);
    let drop = (k * 0.9).round() as usize;
    let rows: Vec<usize> = (0..n).filter(|y| m[y * n..(y + 1) * n].iter().any(|a| *a > 0.5)).collect();
    let (top, bottom) = (*rows.first().unwrap_or(&0) as f32, *rows.last().unwrap_or(&n.saturating_sub(1)) as f32);
    let tint = [0x0c as f32 / 255., 0x06 as f32 / 255., 0x12 as f32 / 255.];
    let pixels = (0..n * n)
        .map(|i| {
            let (x, y) = (i % n, i / n);
            let a = m[i];
            let t = ((y as f32 - top) / (bottom - top).max(1.)).clamp(0., 1.);
            let s = if y >= drop { soft[(y - drop) * n + x] } else { 0. };
            let edge = ((a - inner[i]) * 2.6).clamp(0., 1.);
            // back to front, premultiplied: (colour, alpha)
            let mut out = [0f32; 4];
            let mut over = |c: [f32; 3], al: f32| {
                let al = al.clamp(0., 1.);
                for j in 0..3 {
                    out[j] = c[j] * al + out[j] * (1. - al);
                }
                out[3] = al + out[3] * (1. - al);
            };
            over([0.; 3], SHADOW * s * (1. - 0.7 * a));
            over(tint, TINT * a);
            over([1.; 3], a * (FILL + SHINE * (1. - t).powf(1.7)));
            over([1.; 3], edge * RIM * (1. - 0.68 * t.powf(0.6)));
            let b = |v: f32| (v * 255.).round().clamp(0., 255.) as u8;
            Color32::from_rgba_premultiplied(b(out[0]), b(out[1]), b(out[2]), b(out[3]))
        })
        .collect();
    egui::ColorImage { size: [n, n], pixels }
}

/// White light strongest on a ring at 45 % of the radius, clear at the centre (a lit glyph's
/// cut-out letter stays dark) and at the edge.
fn halo_image(n: usize) -> egui::ColorImage {
    let smooth = |a: f32, b: f32, x: f32| {
        let t = ((x - a) / (b - a)).clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    let pixels = (0..n * n)
        .map(|i| {
            let (x, y) = ((i % n) as f32 + 0.5, (i / n) as f32 + 0.5);
            let r = (vec2(x, y) - vec2(n as f32, n as f32) / 2.).length() / (n as f32 / 2.);
            white(smooth(0.18, 0.45, r) * (1. - smooth(0.45, 1., r)))
        })
        .collect();
    egui::ColorImage { size: [n, n], pixels }
}

/// The pixel size of `points` on this screen.
fn pixels(ui: &Ui, points: f32) -> u32 {
    (points * ui.ctx().pixels_per_point()).round().max(1.) as u32
}

/// A textured quad, `left`/`right` the colours at its sides (a horizontal gradient).
fn quad(p: &egui::Painter, tex: egui::TextureId, rect: Rect, uv: Rect, left: Color32, right: Color32) {
    let mut mesh = Mesh::with_texture(tex);
    for (pos, uv, color) in [
        (rect.left_top(), uv.left_top(), left),
        (rect.right_top(), uv.right_top(), right),
        (rect.right_bottom(), uv.right_bottom(), right),
        (rect.left_bottom(), uv.left_bottom(), left),
    ] {
        mesh.vertices.push(Vertex { pos, uv, color });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(mesh);
}

/// A textured triangle (points as fractions of `rect`), in one colour.
fn triangle(p: &egui::Painter, tex: egui::TextureId, rect: Rect, pts: [[f32; 2]; 3], color: Color32) {
    let mut mesh = Mesh::with_texture(tex);
    for [u, v] in pts {
        mesh.vertices.push(Vertex { pos: rect.min + vec2(u, v) * rect.size(), uv: pos2(u, v), color });
    }
    mesh.add_triangle(0, 1, 2);
    p.add(mesh);
}

fn uv(mirror: bool) -> Rect {
    if mirror {
        Rect::from_min_max(pos2(1., 0.), pos2(0., 1.))
    } else {
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.))
    }
}

/// A soft accent glow around something `d` across (the colour of the primary capsule's glow),
/// `strength` 0..1.
fn glow(ui: &Ui, c: Pos2, d: f32, strength: f32) {
    if strength <= 0.01 {
        return;
    }
    if let Some(tex) = texture(ui.ctx(), "halo", 128, Look::Halo) {
        let tint = fade(Color32::from_rgb(0xc8, 0x40, 0xff), 0.85 * strength);
        quad(ui.painter(), tex, Rect::from_center_size(c, vec2(d, d) * 1.9), uv(false), tint, tint);
    }
}

// ---------------------------------------------------------------- glyphs

/// A glyph tinted one colour, `size` square, centred at `c`.
pub fn glyph_tinted(ui: &Ui, name: &'static str, c: Pos2, size: f32, tint: Color32, mirror: bool) {
    if let Some(tex) = texture(ui.ctx(), name, pixels(ui, size), Look::Mask) {
        quad(ui.painter(), tex, Rect::from_center_size(c, vec2(size, size)), uv(mirror), tint, tint);
    }
}

/// How far a lit glyph grows: 8 %, with a little overshoot on the way (an ease-out-back); none
/// when Windows asks for less motion.
fn pop(lit: f32) -> f32 {
    if !crate::win::animations_enabled() {
        return 1.;
    }
    let t = lit.clamp(0., 1.) - 1.;
    let back = 1. + 2.70158 * t * t * t + 1.70158 * t * t;
    1. + 0.08 * back
}

/// A glyph white at `alpha`, turning into the accent gradient (with a glow and a small pop) as
/// `lit` goes to 1.
pub fn glyph(ui: &Ui, name: &'static str, c: Pos2, size: f32, lit: f32, alpha: f32, mirror: bool) {
    let s = size * pop(lit);
    let p = ui.painter();
    glow(ui, c, s * 0.8, lit);
    let Some(tex) = texture(ui.ctx(), name, pixels(ui, s), Look::Mask) else { return };
    let rect = Rect::from_center_size(c, vec2(s, s));
    if lit < 0.99 {
        let w = white(alpha * (1. - lit));
        quad(p, tex, rect, uv(mirror), w, w);
    }
    if lit > 0.01 {
        quad(p, tex, rect, uv(mirror), fade(ACCENT_A, lit), fade(ACCENT_B, lit));
    }
}

/// A glyph in the accent gradient with no glow (the wizard's tile, where a glow would drown it).
fn glyph_accent(ui: &Ui, name: &'static str, c: Pos2, size: f32, mirror: bool) {
    if let Some(tex) = texture(ui.ctx(), name, pixels(ui, size), Look::Mask) {
        quad(ui.painter(), tex, Rect::from_center_size(c, vec2(size, size)), uv(mirror), ACCENT_A, ACCENT_B);
    }
}

/// The colour of a label printed on a glyph: dark on the white glyph, white on the lit one.
fn label_color(lit: f32) -> Color32 {
    mix(Color32::from_rgb(0x2a, 0x1f, 0x36), TEXT, lit)
}

/// The game's name for a target, printed on the generic pad's blank glyphs.
fn generic_label(target: &str) -> &'static str {
    match target {
        "a" => "A",
        "b" => "B",
        "x" => "X",
        "y" => "Y",
        "leftshoulder" => "LB",
        "rightshoulder" => "RB",
        "lefttrigger" => "LT",
        "righttrigger" => "RT",
        _ => "",
    }
}

/// A generic pad's face buttons for one of them (an SDL target): four circles, that one lit
/// and named.
pub fn face_diamond(ui: &Ui, c: Pos2, size: f32, target: &str) {
    let d = size * 0.44;
    let o = size * 0.34;
    for (name, off) in [("y", vec2(0., -o)), ("x", vec2(-o, 0.)), ("b", vec2(o, 0.)), ("a", vec2(0., o))] {
        if name == target {
            glyph_accent(ui, "generic_button_circle", c + off, d * 1.2, false);
            ui.painter().text(c + off, egui::Align2::CENTER_CENTER, generic_label(name), font(d * 0.45, "bold"), label_color(1.));
        } else {
            glyph_tinted(ui, "generic_button_circle", c + off, d, white(0.35), false);
        }
    }
}

/// The glyph of a wizard step for this kind of pad, lit, `size` square at `c`.
pub fn prompt_glyph(ui: &Ui, kind: Kind, target: &str, c: Pos2, size: f32) {
    match glyph_for(kind, target) {
        None => face_diamond(ui, c, size, target),
        Some(name) if name.ends_with("dpad") => dpad(ui, name, c, size, |d| if d == target { 1. } else { 0. }, 0.55),
        Some(name) => {
            glyph_accent(ui, name, c, size, target == "righttrigger" && kind == Kind::Generic);
            let label = if kind == Kind::Generic { generic_label(target) } else { "" };
            if !label.is_empty() {
                ui.painter().text(c, egui::Align2::CENTER_CENTER, label, font(size * 0.28, "bold"), label_color(1.));
            }
        }
    }
}

/// The D-pad glyph white at `alpha`, each arm lit by `lit` (0..1, by `pad::BUTTONS` name).
fn dpad(ui: &Ui, name: &'static str, c: Pos2, size: f32, lit: impl Fn(&str) -> f32, alpha: f32) {
    let Some(tex) = texture(ui.ctx(), name, pixels(ui, size), Look::Mask) else { return };
    let p = ui.painter();
    let rect = Rect::from_center_size(c, vec2(size, size));
    let w = white(alpha);
    quad(p, tex, rect, uv(false), w, w);
    // each arm is the quarter between the diagonals
    for (dir, pts) in [
        ("dpup", [[0., 0.], [1., 0.], [0.5, 0.5]]),
        ("dpright", [[1., 0.], [1., 1.], [0.5, 0.5]]),
        ("dpdown", [[1., 1.], [0., 1.], [0.5, 0.5]]),
        ("dpleft", [[0., 1.], [0., 0.], [0.5, 0.5]]),
    ] {
        let l = lit(dir);
        if l > 0.01 {
            triangle(p, tex, rect, pts, fade(mix(ACCENT_A, ACCENT_B, 0.35), l));
        }
    }
}

/// The small controller of a kind of pad (the list's icon), `size` wide at `c`.
pub fn controller_icon(ui: &Ui, kind: Kind, c: Pos2, size: f32, tint: Color32) {
    let l = layout(kind);
    // the silhouette fills `frame` of the 64-unit square
    let scale = size / (l.frame[2] - l.frame[0]);
    let square = 64. * scale;
    let mid = pos2((l.frame[0] + l.frame[2]) / 2., (l.frame[1] + l.frame[3]) / 2.);
    let min = c - vec2(mid.x, mid.y) * scale;
    glyph_tinted(ui, l.art, min + vec2(square, square) / 2., square, tint, false);
}

// ---------------------------------------------------------------- the controller

/// Where the drawing goes in `area`: the 64-unit square's rect and the controller box's rect.
pub fn placement(l: &Layout, area: Rect) -> (Rect, Rect) {
    let [x0, y0, x1, y1] = l.frame;
    let (fw, fh) = (x1 - x0, y1 - y0);
    // everything drawn, in SVG units
    let mut b = Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
    for p in l.parts {
        let c = pos2(x0 + p.at[0] * fw, y0 + p.at[1] * fh);
        b = b.union(Rect::from_center_size(c, vec2(p.size * fw, p.size * fw)));
    }
    let b = b.expand(1.5);
    let unit = (area.width() / b.width()).min(area.height() / b.height());
    let origin = area.center() - b.center().to_vec2() * unit;
    let square = Rect::from_min_size(origin, vec2(64., 64.) * unit);
    let frame = Rect::from_min_max(origin + vec2(x0, y0) * unit, origin + vec2(x1, y1) * unit);
    (square, frame)
}

/// The controller of `kind` as large as fits in `area`, showing `s` live. `id` keys the press
/// animations.
pub fn controller(ui: &Ui, area: Rect, kind: Kind, s: &State, id: egui::Id) {
    let l = layout(kind);
    let (square, frame) = placement(l, area);
    let p = ui.painter();
    if let Some(tex) = texture(ui.ctx(), l.art, pixels(ui, square.width()), Look::Glass) {
        quad(p, tex, square, uv(false), Color32::WHITE, Color32::WHITE);
    }
    let ctx = ui.ctx();
    let anim = |key: &str, on: bool| ctx.animate_bool_with_time(id.with((kind as u8, key)), on, 0.14);
    for part in l.parts {
        let c = frame.min + vec2(part.at[0], part.at[1]) * frame.size();
        let size = part.size * frame.width();
        match part.spot {
            Spot::Button(name) => glyph(ui, part.glyph, c, size, anim(name, s.pressed(name)), 0.85, part.mirror),
            Spot::Decor => glyph(ui, part.glyph, c, size, 0., 0.5, part.mirror),
            Spot::Trigger(left) => trigger(ui, part, c, size, if left { s.lt } else { s.rt }),
            Spot::Stick(left) => {
                let (x, y, name) = if left { (s.lx, s.ly, "leftstick") } else { (s.rx, s.ry, "rightstick") };
                stick(ui, c, size / 2., x, y, anim(name, s.pressed(name)));
            }
            Spot::Dpad => dpad(ui, part.glyph, c, size, |d| anim(d, s.pressed(d)), 0.85),
        }
        if !part.label.is_empty() {
            let lit = match part.spot {
                Spot::Button(name) => anim(name, s.pressed(name)),
                _ => 0.,
            };
            // on the shape's middle (the triggers' shapes sit a little high in their box)
            let at = c + vec2(0., if matches!(part.spot, Spot::Trigger(_)) { -size * 0.02 } else { 0. });
            p.text(at, egui::Align2::CENTER_CENTER, part.label, font(size * 0.3 * pop(lit), "bold"), label_color(lit));
        }
    }
}

/// A trigger: the glyph, the accent filling it from the bottom by `value` (0..1).
fn trigger(ui: &Ui, part: &Part, c: Pos2, size: f32, value: f32) {
    let v = value.clamp(0., 1.);
    let full = if v > 0.98 { 1. } else { 0. };
    glyph(ui, part.glyph, c, size, full, 0.62, part.mirror);
    if v <= 0.01 || full > 0. {
        return;
    }
    let Some(tex) = texture(ui.ctx(), part.glyph, pixels(ui, size), Look::Mask) else { return };
    let rect = Rect::from_center_size(c, vec2(size, size));
    // the glyphs' shapes span about 9..55 of the 64 units
    let (a, b) = (9. / 64., 55. / 64.);
    let top = b - (b - a) * v;
    let fill = Rect::from_min_max(pos2(rect.min.x, rect.min.y + top * size), rect.max);
    let u = uv(part.mirror);
    let sub = Rect::from_min_max(pos2(u.min.x, top), pos2(u.max.x, 1.));
    quad(ui.painter(), tex, fill, sub, ACCENT_A, ACCENT_B);
}

/// A stick: a dark well with a ring, the dot at the axes (-1..1, up positive); the ring lights up
/// while the stick is clicked (`click` 0..1).
fn stick(ui: &Ui, c: Pos2, r: f32, x: f32, y: f32, click: f32) {
    let p = ui.painter();
    p.circle_filled(c, r, black(0.34));
    let hair = egui::Stroke::new(1.0_f32, white(0.07));
    p.line_segment([c - vec2(r * 0.7, 0.), c + vec2(r * 0.7, 0.)], hair);
    p.line_segment([c - vec2(0., r * 0.7), c + vec2(0., r * 0.7)], hair);
    glow(ui, c, r * 1.7, click);
    p.circle_stroke(c, r - 0.75, egui::Stroke::new(1.5_f32, mix(white(0.42), ACCENT, click)));
    let mut d = vec2(x, -y);
    if d.length() > 1. {
        d = d.normalized();
    }
    let dot = r * 0.36;
    let at = c + d * (r - dot - 2.5);
    let moved = (d.length() * 1.6).min(1.).max(click);
    p.add(egui::epaint::Shadow { offset: [0, 2], blur: 8, spread: 0, color: black(0.45) }.as_shape(Rect::from_center_size(at, vec2(dot * 2., dot * 2.)), dot));
    p.circle_filled(at, dot, mix(TEXT, ACCENT_A, moved));
    p.circle_stroke(at, dot, egui::Stroke::new(1.0_f32, white(0.55)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_is_in_the_art() {
        for l in &LAYOUTS {
            assert!(svg(l.art).is_some(), "{}", l.art);
            for p in l.parts {
                assert!(p.glyph.is_empty() == matches!(p.spot, Spot::Stick(_)), "{:?}", p.spot);
                assert!(p.glyph.is_empty() || svg(p.glyph).is_some(), "{}", p.glyph);
            }
        }
        for kind in [Kind::Xbox, Kind::PlayStation, Kind::Generic] {
            for t in crate::pad::STEPS {
                if let Some(g) = glyph_for(kind, t) {
                    assert!(svg(g).is_some(), "{g}");
                } else {
                    assert!(kind == Kind::Generic && ["a", "b", "x", "y"].contains(&t), "{kind:?} {t}");
                }
            }
        }
    }

    #[test]
    fn every_button_has_a_place() {
        for l in &LAYOUTS {
            for b in crate::pad::BUTTONS {
                let on = l.parts.iter().any(|p| match p.spot {
                    Spot::Button(n) => n == b,
                    Spot::Dpad => b.starts_with("dp"),
                    Spot::Stick(left) => b == if left { "leftstick" } else { "rightstick" },
                    _ => false,
                });
                assert!(on, "{:?} has no {b}", l.kind);
            }
            assert!(l.parts.iter().any(|p| p.spot == Spot::Trigger(true)) && l.parts.iter().any(|p| p.spot == Spot::Trigger(false)));
        }
    }

    #[test]
    fn art_is_kenneys_plain_svg() {
        for (name, text) in ART {
            assert!(text.starts_with("<svg width=\"64\" height=\"64\""), "{name}");
            assert!(!text.contains("<script") && !text.contains("href=") && !text.contains("base64"), "{name}");
            assert!(text.len() < 4096, "{name}");
        }
    }

    #[test]
    fn rasterises_and_glasses() {
        let m = coverage("controller_xboxseries", 128).expect("resvg");
        assert_eq!(m.len(), 128 * 128);
        // the body is filled, a corner is not, a face button is a hole: (43, 29) of 64
        assert!(m[64 * 128 + 64] > 0.9 && m[0] == 0. && m[58 * 128 + 86] < 0.1);
        let g = glass_image(&m, 128);
        let body = g.pixels[64 * 128 + 64];
        assert!(body.a() > 40 && body.a() < 160, "translucent: {body:?}");
        // under the controller: only shadow (dark)
        let under = g.pixels[80 * 128 + 64];
        assert!(under.r() == 0 && under.a() > 0, "{under:?}");
        let b = blur(&[1.; 25], 5, 1, 2);
        assert!(b.iter().all(|v| (v - 1.).abs() < 1e-5));
    }

    #[test]
    fn placement_keeps_everything_inside() {
        let area = Rect::from_min_size(pos2(10., 20.), vec2(600., 300.));
        for l in &LAYOUTS {
            let (square, frame) = placement(l, area);
            assert!(frame.width() > 200.);
            for p in l.parts {
                let c = frame.min + vec2(p.at[0], p.at[1]) * frame.size();
                let r = Rect::from_center_size(c, vec2(1., 1.) * p.size * frame.width());
                assert!(area.expand(0.5).contains_rect(r), "{:?} {:?} {r:?}", l.kind, p.spot);
            }
            assert!((square.width() - square.height()).abs() < 1e-3);
        }
    }
}
