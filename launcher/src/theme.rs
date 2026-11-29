//! The launcher's design system in code: tokens, fonts and widgets. A flat, dark desktop-app look
//! (in the family of VILauncher): a solid sidebar flush with the window's edge, content on one
//! dark surface under a band of the blurred art, cards that are a 1 px border and a hint of fill,
//! small corners (8 inside, 12 for cards), one solid pink primary action per screen.
//! (The `glass` module keeps its name from the earlier Liquid Glass look; its surfaces are flat.)
//! Keep new UI inside these tokens and the `glass` helpers; add a token before adding a colour.
#![allow(dead_code)]
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontFamily, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui};
use std::sync::OnceLock;

pub use glass::glass_card;

pub const TEXT: Color32 = Color32::from_rgb(0xf4, 0xf2, 0xf6);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0xbd, 0xb6, 0xc4);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(0x8e, 0x87, 0x97);
/// The window's base: the sidebar.
pub const BG: Color32 = Color32::from_rgb(0x17, 0x14, 0x1b);
/// The content surface right of the sidebar.
pub const SURFACE: Color32 = Color32::from_rgb(0x20, 0x1b, 0x25);
/// The primary action's pink (both ends of the accent fill, a touch darker at the right).
pub const ACCENT_A: Color32 = Color32::from_rgb(0xe8, 0x47, 0x9f);
pub const ACCENT_B: Color32 = Color32::from_rgb(0xd9, 0x3c, 0x92);
/// The accent as text, an icon or a thin line (lighter than the fill, for contrast).
pub const ACCENT: Color32 = Color32::from_rgb(0xff, 0x7e, 0xc0);
pub const SUCCESS: Color32 = Color32::from_rgb(0x5c, 0xe6, 0x9e);
pub const WARNING: Color32 = Color32::from_rgb(0xff, 0xc8, 0x57);
pub const DANGER: Color32 = Color32::from_rgb(0xff, 0x6b, 0x6b);
pub const DISCORD: Color32 = Color32::from_rgb(0x58, 0x65, 0xf2);
/// Hairlines inside a glass panel.
pub const LINE: Color32 = Color32::from_rgba_premultiplied(0x1c, 0x1c, 0x1c, 0x1c);
/// The scrolling log's well and other dark insets.
pub const INSET: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 0x55);

pub const RADIUS_SM: f32 = 6.;
/// Inside a card: fields, insets, list items.
pub const RADIUS_MD: f32 = 8.;
/// Buttons (not capsules: a small corner, like the rest).
pub const RADIUS_BTN: f32 = 8.;
/// Cards, the hero cover, popups.
pub const RADIUS_CARD: f32 = 12.;
pub const RADIUS_PANEL: f32 = 12.;
pub const PAD_CARD: f32 = 16.;
/// The space around the floating panels and between cards.
pub const OUTER: f32 = 16.;
pub const GUTTER: f32 = 20.;
pub const CONTROL: f32 = 38.;
/// Hover and colour transitions (seconds).
pub const QUICK: f32 = 0.15;

pub fn font(size: f32, weight: &str) -> FontId {
    FontId::new(size, FontFamily::Name(weight.into()))
}

/// Segoe UI Variable (its default instance, Text Regular) for body text, Segoe UI's static
/// Semibold / Bold / Black for the heavier weights and titles, read from Windows' own fonts
/// folder (the repository keeps no font files); Segoe UI Symbol behind them. egui cannot pick a
/// variable font's other instances (Display), so titles use Segoe UI Bold. A missing file falls
/// back to Segoe UI, then to egui's built-in font.
pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let dir = std::path::Path::new(&windir).join("Fonts");
    for (name, files) in [
        ("regular", &["SegUIVar.ttf", "segoeui.ttf"][..]),
        ("semibold", &["seguisb.ttf", "segoeuib.ttf"][..]),
        ("bold", &["segoeuib.ttf"][..]),
        ("black", &["seguibl.ttf", "segoeuib.ttf"][..]),
        ("symbols", &["seguisym.ttf"][..]),
    ] {
        if let Some(bytes) = files.iter().find_map(|f| std::fs::read(dir.join(f)).ok()) {
            fonts.font_data.insert(name.into(), egui::FontData::from_owned(bytes).into());
        }
    }
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for name in ["regular", "semibold", "bold", "black"] {
        let mut family = Vec::new();
        if fonts.font_data.contains_key(name) {
            family.push(name.to_string());
        }
        if fonts.font_data.contains_key("symbols") {
            family.push("symbols".into());
        }
        family.extend(fallback.iter().cloned());
        fonts.families.insert(FontFamily::Name(name.into()), family.clone());
        if name == "regular" {
            fonts.families.insert(FontFamily::Proportional, family);
        }
    }
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::dark();
    v.panel_fill = SURFACE;
    v.window_fill = Color32::from_rgb(0x26, 0x20, 0x2c);
    v.window_stroke = Stroke::new(1.0_f32, white(0.12));
    v.window_corner_radius = 8.into();
    v.window_shadow = egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(90) };
    v.popup_shadow = v.window_shadow;
    v.menu_corner_radius = 8.into();
    v.extreme_bg_color = INSET;
    v.selection.bg_fill = Color32::from_rgb(0x8c, 0x2c, 0x62);
    v.selection.stroke = Stroke::new(1.0_f32, TEXT);
    v.text_cursor.stroke = Stroke::new(1.5_f32, ACCENT);
    v.hyperlink_color = ACCENT;
    v.override_text_color = Some(TEXT);
    // The scroll bars (and any stock widget): translucent white.
    for (w, a) in [(&mut v.widgets.inactive, 70u8), (&mut v.widgets.hovered, 110), (&mut v.widgets.active, 150)] {
        w.bg_fill = white(a as f32 / 255.);
        w.weak_bg_fill = white(a as f32 / 765.);
        w.fg_stroke = Stroke::new(1.0_f32, white((a as f32 + 60.) / 255.));
    }
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.interaction.tooltip_delay = 0.35;
        s.spacing.tooltip_width = 280.;
        s.animation_time = QUICK;
        s.spacing.scroll = egui::style::ScrollStyle::thin();
    });
    refresh_motion(ctx);
    glass::install_textures(ctx);
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0., 1.);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}
pub fn fade(c: Color32, alpha: f32) -> Color32 {
    c.gamma_multiply(alpha.clamp(0., 1.))
}
/// White at `alpha`, premultiplied in gamma space like every other colour here
/// (egui's from_white_alpha goes through linear space and comes out far brighter).
pub fn white(alpha: f32) -> Color32 {
    let a = (alpha.clamp(0., 1.) * 255.).round() as u8;
    Color32::from_rgba_premultiplied(a, a, a, a)
}
pub fn black(alpha: f32) -> Color32 {
    Color32::from_black_alpha((alpha.clamp(0., 1.) * 255.).round() as u8)
}
pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (1. - t).powi(3)
}
/// Ease-out-quart: decided and calm, for things that arrive (no bounce).
pub fn ease_out_quart(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (1. - t).powi(4)
}

// ---------------------------------------------------------------- motion

static REDUCED_MOTION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Windows' "Show animations" is off: state changes at once.
pub fn reduced_motion() -> bool {
    REDUCED_MOTION.load(std::sync::atomic::Ordering::Relaxed)
}

static MOTION_FROZEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// No motion at all, whatever Windows says (screenshots).
pub fn freeze_motion() {
    MOTION_FROZEN.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Reads Windows' setting again and applies it to egui's own transitions (hover, toggles).
pub fn refresh_motion(ctx: &egui::Context) {
    #[cfg(windows)]
    let reduced = !crate::win::animations_enabled();
    #[cfg(not(windows))]
    let reduced = false;
    let reduced = reduced || MOTION_FROZEN.load(std::sync::atomic::Ordering::Relaxed);
    REDUCED_MOTION.store(reduced, std::sync::atomic::Ordering::Relaxed);
    ctx.style_mut(|s| s.animation_time = if reduced { 0. } else { QUICK });
}

/// Arrivals: a page, a wizard step, a popup.
pub const ARRIVE: f32 = 0.20;

/// 0 -> 1 (eased) over `secs` from the first frame `id` is drawn after a frame it was not, so
/// it plays each time the thing appears. (egui's animate_bool starts at its target the first
/// time an id is seen, so an entrance built on it never moves.) 1 at once with reduced motion.
pub fn appear(ctx: &egui::Context, id: egui::Id, secs: f32) -> f32 {
    if reduced_motion() || secs <= 0. {
        return 1.;
    }
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    let key = id.with("appear");
    // (start, the pass after the last one it was drawn in): still showing when that is this
    // pass (or it is drawn twice in one pass)
    let (start, next) = ctx.data(|d| d.get_temp::<(f64, u64)>(key)).unwrap_or((now, u64::MAX));
    let start = if next == pass || next == pass + 1 { start } else { now };
    ctx.data_mut(|d| d.insert_temp(key, (start, pass + 1)));
    let t = ((now - start) as f32 / secs).clamp(0., 1.);
    if t < 1. {
        ctx.request_repaint();
    }
    ease_out_quart(t)
}
fn anim(ui: &Ui, id: egui::Id, on: bool) -> f32 {
    ui.ctx().animate_bool_with_time(id, on, QUICK)
}
pub fn text_width(ui: &Ui, text: &str, f: FontId) -> f32 {
    ui.painter().layout_no_wrap(text.into(), f, TEXT).size().x
}
/// Text with letter spacing.
pub fn spaced(p: &egui::Painter, at: Pos2, align: Align2, text: &str, f: FontId, color: Color32, spacing: f32) -> Rect {
    let mut job = egui::text::LayoutJob::default();
    job.append(text, 0., egui::TextFormat { font_id: f, color, extra_letter_spacing: spacing, ..Default::default() });
    let galley = p.layout_job(job);
    let rect = align.anchor_size(at, galley.size());
    p.galley(rect.min, galley, color);
    rect
}
/// One line of text elided with "…" to fit `width`.
pub fn fit(ui: &Ui, text: &str, f: FontId, width: f32) -> String {
    if text_width(ui, text, f.clone()) <= width {
        return text.into();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let s: String = chars[..mid].iter().collect::<String>() + "…";
        if text_width(ui, &s, f.clone()) <= width { lo = mid } else { hi = mid - 1 }
    }
    chars[..lo].iter().collect::<String>() + "…"
}
/// Same, keeping the END of the text (paths).
pub fn fit_end(ui: &Ui, text: &str, f: FontId, width: f32) -> String {
    if text_width(ui, text, f.clone()) <= width {
        return text.into();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut start = 0;
    while start < chars.len() {
        let s: String = "…".to_string() + &chars[start..].iter().collect::<String>();
        if text_width(ui, &s, f.clone()) <= width {
            return s;
        }
        start += 1;
    }
    String::new()
}
pub fn hand(ui: &Ui, r: &egui::Response) {
    if r.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}
/// Hover lights a control (the caller's job); a press sinks it a little (tactile feedback).
fn feel(ui: &Ui, rect: Rect, id: egui::Id, r: &egui::Response, enabled: bool) -> (Rect, f32) {
    let h = anim(ui, id.with("h"), r.hovered() && enabled);
    let down = ui.ctx().animate_bool_with_time(id.with("d"), r.is_pointer_button_down_on() && enabled, 0.08);
    let s = 1. - 0.02 * down;
    (Rect::from_center_size(rect.center(), rect.size() * s), h)
}

// ---------------------------------------------------------------- icons

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Play,
    Stop,
    Friends,
    Gear,
    Folder,
    Shield,
    Warning,
    Download,
    User,
    Check,
    Chevron,
    /// A chevron pointing left (Back).
    Back,
    Close,
    Minimize,
    Server,
    Refresh,
    Info,
    Plus,
    Mods,
    History,
    News,
    Keyboard,
    Link,
    Search,
    Gamepad,
    Sparkle,
    Display,
}
pub fn icon(p: &egui::Painter, icon: Icon, c: Pos2, size: f32, color: Color32) {
    let s = size / 18.;
    let st = Stroke::new(1.7 * s.max(0.8), color);
    let v = |x: f32, y: f32| c + vec2(x * s, y * s);
    match icon {
        Icon::Play => {
            p.add(Shape::convex_polygon(vec![v(-4.5, -6.5), v(6.5, 0.), v(-4.5, 6.5)], color, Stroke::NONE));
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_center_size(c, vec2(10. * s, 10. * s)), 2, color);
        }
        Icon::Friends => {
            p.circle_stroke(v(-2., -3.5), 3.3 * s, st);
            p.add(Shape::line((0..=12).map(|i| {
                let a = std::f32::consts::PI * (1. + i as f32 / 12.);
                v(-2. + 5.8 * a.cos(), 7. + 4.5 * a.sin())
            }).collect(), st));
            p.add(Shape::line(vec![v(4.5, -6.8), v(6.8, -5.), v(6.8, -2.), v(4.5, -0.3)], st));
            p.add(Shape::line(vec![v(6.5, 2.8), v(8.3, 4.6), v(8.8, 7.)], st));
        }
        Icon::Gear => {
            for i in 0..8 {
                let a = (i as f32 * 45.).to_radians();
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 5.5 * s, c + d * 8. * s], Stroke::new(2.4 * s, color));
            }
            p.circle_stroke(c, 5.6 * s, st);
            p.circle_stroke(c, 2.2 * s, st);
        }
        Icon::Folder => {
            p.add(Shape::closed_line(vec![v(-8., -5.5), v(-2.5, -5.5), v(-0.5, -3.5), v(8., -3.5), v(8., 6.), v(-8., 6.)], st));
        }
        Icon::Shield => {
            p.add(Shape::closed_line(vec![v(0., -8.), v(7., -5.5), v(7., 0.), v(5., 4.5), v(0., 8.), v(-5., 4.5), v(-7., 0.), v(-7., -5.5)], st));
        }
        Icon::Warning => {
            p.add(Shape::closed_line(vec![v(0., -7.5), v(8., 7.), v(-8., 7.)], st));
            p.line_segment([v(0., -2.), v(0., 2.5)], st);
            p.circle_filled(v(0., 4.8), 1.05 * s, color);
        }
        Icon::Download => {
            p.line_segment([v(0., -7.), v(0., 3.)], st);
            p.add(Shape::line(vec![v(-4.5, -1.5), v(0., 3.), v(4.5, -1.5)], st));
            p.line_segment([v(-7., 7.), v(7., 7.)], st);
        }
        Icon::User => {
            p.circle_stroke(v(0., -3.), 3.6 * s, st);
            p.add(Shape::line((0..=12).map(|i| {
                let a = std::f32::consts::PI * (1. + i as f32 / 12.);
                v(6.5 * a.cos(), 8. + 5. * a.sin())
            }).collect(), st));
        }
        Icon::Check => {
            p.add(Shape::line(vec![v(-5., 0.), v(-1.5, 3.8), v(5.5, -4.)], Stroke::new(2. * s, color)));
        }
        Icon::Chevron => {
            p.add(Shape::line(vec![v(-2., -5.), v(3., 0.), v(-2., 5.)], st));
        }
        Icon::Back => {
            p.add(Shape::line(vec![v(2., -5.), v(-3., 0.), v(2., 5.)], st));
        }
        Icon::Close => {
            p.line_segment([v(-5., -5.), v(5., 5.)], st);
            p.line_segment([v(-5., 5.), v(5., -5.)], st);
        }
        Icon::Minimize => {
            p.line_segment([v(-5.5, 0.), v(5.5, 0.)], st);
        }
        Icon::Display => {
            // a screen on a stand
            p.rect_stroke(Rect::from_center_size(v(0., -1.5), vec2(16. * s, 10.5 * s)), 2, st, egui::StrokeKind::Middle);
            p.line_segment([v(0., 3.75), v(0., 7.)], st);
            p.line_segment([v(-4., 7.), v(4., 7.)], st);
        }
        Icon::Server => {
            for y in [-4., 3.5] {
                p.rect_stroke(Rect::from_center_size(v(0., y), vec2(15. * s, 6. * s)), 2, st, egui::StrokeKind::Middle);
                p.circle_filled(v(-4., y), 1.1 * s, color);
            }
        }
        Icon::Refresh => {
            p.add(Shape::line((0..=18).map(|i| {
                let a = (40. + i as f32 * 15.).to_radians();
                v(6.5 * a.cos(), 6.5 * a.sin())
            }).collect(), st));
            p.add(Shape::line(vec![v(5., -8.5), v(5.8, -4.2), v(1.5, -3.8)], st));
        }
        Icon::Info => {
            p.circle_stroke(c, 7.5 * s, st);
            p.line_segment([v(0., -0.5), v(0., 4.)], st);
            p.circle_filled(v(0., -3.5), 1.05 * s, color);
        }
        Icon::Plus => {
            p.line_segment([v(0., -6.), v(0., 6.)], st);
            p.line_segment([v(-6., 0.), v(6., 0.)], st);
        }
        Icon::History => {
            p.circle_stroke(c, 7.5 * s, st);
            p.line_segment([v(0., -4.5), v(0., 0.)], st);
            p.line_segment([v(0., 0.), v(3.5, 2.)], st);
        }
        Icon::News => {
            p.rect_stroke(Rect::from_center_size(v(0., 0.), vec2(14. * s, 12. * s)), 2., st, egui::StrokeKind::Middle);
            for y in [-2.5, 0.5, 3.5] {
                p.line_segment([v(-4., y), v(4., y)], st);
            }
        }
        Icon::Mods => {
            for (x, y) in [(-4., -4.), (4., -4.), (-4., 4.)] {
                p.rect_stroke(Rect::from_center_size(v(x, y), vec2(6. * s, 6. * s)), 1.5, st, egui::StrokeKind::Middle);
            }
            p.rect_filled(Rect::from_center_size(v(4.5, 3.5), vec2(6. * s, 6. * s)), 1.5, color);
        }
        Icon::Keyboard => {
            p.rect_stroke(Rect::from_center_size(c, vec2(17. * s, 11. * s)), 2.5 * s, st, egui::StrokeKind::Middle);
            for (x, y) in [(-5., -2.), (-1.7, -2.), (1.7, -2.), (5., -2.)] {
                p.circle_filled(v(x, y), 1.1 * s, color);
            }
            p.line_segment([v(-4., 2.2), v(4., 2.2)], st);
        }
        Icon::Search => {
            p.circle_stroke(v(-1.5, -1.5), 5.5 * s, st);
            p.line_segment([v(2.6, 2.6), v(7., 7.)], Stroke::new(2.2 * s, color));
        }
        Icon::Gamepad => {
            let body = vec![v(-8.5, -1.), v(-6., -5.), v(6., -5.), v(8.5, -1.), v(8., 5.), v(5., 6.), v(3., 3.), v(-3., 3.), v(-5., 6.), v(-8., 5.)];
            p.add(Shape::closed_line(body, st));
            p.line_segment([v(-5.5, -1.), v(-2.5, -1.)], st);
            p.line_segment([v(-4., -2.5), v(-4., 0.5)], st);
            p.circle_filled(v(3.5, -2.), 1.1 * s, color);
            p.circle_filled(v(5.5, 0.), 1.1 * s, color);
        }
        Icon::Sparkle => {
            let star = |cx: f32, cy: f32, r: f32| {
                let pts: Vec<Pos2> = (0..8).map(|i| {
                    let a = std::f32::consts::PI * i as f32 / 4.;
                    let k = if i % 2 == 0 { r } else { r * 0.32 };
                    v(cx + k * a.sin(), cy - k * a.cos())
                }).collect();
                Shape::convex_polygon(pts, color, Stroke::NONE)
            };
            p.add(star(-1.5, 1., 7.));
            p.add(star(5.5, -5., 3.2));
        }
        Icon::Link => {
            p.add(Shape::line(vec![v(-1., -6.), v(6., -6.), v(6., 1.)], st));
            p.line_segment([v(6., -6.), v(-1., 1.)], st);
            p.add(Shape::line(vec![v(-2., -4.), v(-6., -4.), v(-6., 6.), v(4., 6.), v(4., 2.)], st));
        }
    }
}

// ---------------------------------------------------------------- buttons

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The one accent action on a screen: solid pink.
    Primary,
    /// Every other action: a faint fill inside a 1 px border.
    Secondary,
    /// Back, Cancel, tertiary actions: text that gains a fill on hover.
    Ghost,
}
pub fn button(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash, text: &str, kind: Kind, enabled: bool, lead: Option<Icon>) -> bool {
    button_font(ui, rect, id, text, kind, enabled, lead, font(14., "semibold"), 0.)
}
#[allow(clippy::too_many_arguments)]
pub fn button_font(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash, text: &str, kind: Kind, enabled: bool, lead: Option<Icon>, f: FontId, tracking: f32) -> bool {
    let id = egui::Id::new(id);
    let r = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    let (draw, h) = feel(ui, rect, id, &r, enabled);
    let p = ui.painter().clone();
    let alpha = if enabled { 1. } else { 0.42 };
    let radius = RADIUS_BTN.min(draw.height() / 2.);
    let color = match kind {
        Kind::Primary if !enabled => {
            // a disabled primary action is a plain outlined button, not a dimmed pink
            glass::paint(&p, draw, radius, &glass::Style { fill: 0.05, rim: 0.22, ..glass::Style::GLASS });
            fade(TEXT, 0.45)
        }
        Kind::Primary => {
            glass::accent_capsule(&p, draw, radius, h, r.is_pointer_button_down_on() && enabled, alpha);
            fade(Color32::WHITE, alpha)
        }
        Kind::Secondary => {
            let style = glass::Style { fill: 0.05 + 0.05 * h, rim: 0.22 + 0.14 * h, ..glass::Style::GLASS };
            glass::paint(&p, draw, radius, &style.faded(alpha));
            fade(TEXT, alpha)
        }
        Kind::Ghost => {
            // always shaped (a faint outline), so it reads as a button and not as loose text
            glass::paint(&p, draw, radius, &glass::Style { fill: 0.05 * h, rim: 0.12 + 0.14 * h, ..glass::Style::GLASS }.faded(alpha));
            fade(mix(TEXT_MUTED, TEXT, h), alpha)
        }
    };
    let label = p.layout_no_wrap(text.into(), f.clone(), color);
    let tw = label.size().x + tracking * text.chars().count() as f32;
    let total = tw + if lead.is_some() { 24. } else { 0. };
    let x0 = draw.center().x - total / 2.;
    // the forward chevron trails the label ("Próximo ›"); every other icon leads it
    let trailing = lead == Some(Icon::Chevron);
    if let Some(i) = lead {
        let ix = if trailing { x0 + tw + 16. } else { x0 + 8. };
        icon(&p, i, pos2(ix, draw.center().y), 16., color);
    }
    spaced(&p, pos2(x0 + if lead.is_some() && !trailing { 24. } else { 0. }, draw.center().y), Align2::LEFT_CENTER, text, f, color, tracking);
    if r.has_focus() {
        p.rect_stroke(draw.expand(3.), radius + 3., Stroke::new(2.0_f32, fade(ACCENT, 0.8)), egui::StrokeKind::Middle);
    }
    if enabled {
        hand(ui, &r);
    }
    enabled && r.clicked()
}
/// A text link in the accent colour.
pub fn link(ui: &mut Ui, at: Pos2, align: Align2, id: impl std::hash::Hash, text: &str) -> bool {
    let f = font(13., "semibold");
    let size = vec2(text_width(ui, text, f.clone()), 18.);
    let rect = align.anchor_size(at, size);
    let r = ui.interact(rect, egui::Id::new(id), Sense::click());
    let p = ui.painter();
    p.text(rect.left_center(), Align2::LEFT_CENTER, text, f, if r.hovered() { mix(ACCENT, TEXT, 0.4) } else { ACCENT });
    hand(ui, &r);
    r.clicked()
}
/// A square outlined icon button (popup close, row actions).
pub fn icon_button(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash, i: Icon, danger: bool, tip: &str) -> bool {
    let id = egui::Id::new(id);
    let r = ui.interact(rect, id, Sense::click());
    let (draw, h) = feel(ui, rect, id, &r, true);
    let p = ui.painter().clone();
    let radius = RADIUS_BTN.min(draw.height() / 2.);
    glass::paint(&p, draw, radius, &glass::Style { fill: 0.04 + 0.06 * h, rim: 0.18 + 0.14 * h, ..glass::Style::GLASS });
    if danger && h > 0. {
        p.rect_filled(draw, radius, fade(Color32::from_rgb(0xe8, 0x3b, 0x4f), 0.9 * h));
    }
    icon(&p, i, draw.center(), 15., mix(TEXT_MUTED, TEXT, h));
    hand(ui, &r);
    let clicked = r.clicked();
    if !tip.is_empty() {
        r.on_hover_text(tip);
    }
    clicked
}

/// A window control in the top right corner: a bare glyph, a fill on hover (red for close).
pub fn window_button(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash, i: Icon, danger: bool, tip: &str) -> bool {
    let id = egui::Id::new(id);
    let r = ui.interact(rect, id, Sense::click());
    let h = anim(ui, id.with("h"), r.hovered());
    let p = ui.painter().clone();
    if h > 0. {
        let fill = if danger { fade(Color32::from_rgb(0xd9, 0x2b, 0x3e), h) } else { white(0.08 * h) };
        p.rect_filled(rect, 0., fill);
    }
    icon(&p, i, rect.center(), 13., mix(TEXT_MUTED, TEXT, h));
    let clicked = r.clicked();
    if !tip.is_empty() {
        r.on_hover_text(tip);
    }
    clicked
}

// ---------------------------------------------------------------- inputs

/// Inset glass text field with a floating label. Returns the TextEdit response.
pub fn text_field(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash, value: &mut String, label: &str, lead: Option<Icon>, enabled: bool) -> egui::Response {
    let id = egui::Id::new(id);
    let edit_id = id.with("edit");
    let focused = ui.memory(|m| m.has_focus(edit_id));
    let f = anim(ui, id.with("f"), focused);
    let h = anim(ui, id.with("h"), ui.rect_contains_pointer(rect) && enabled);
    let up = ui.ctx().animate_bool_with_time(id.with("up"), focused || !value.is_empty(), 0.2);
    let p = ui.painter().clone();
    p.rect_filled(rect, RADIUS_MD, black(0.24));
    if f > 0. {
        p.rect_stroke(rect.expand(2.), RADIUS_MD + 2., Stroke::new(3.0_f32, fade(ACCENT_A, 0.25 * f)), egui::StrokeKind::Middle);
    }
    let border = mix(white(0.12 + 0.08 * h), fade(ACCENT, 0.9), f);
    p.rect_stroke(rect, RADIUS_MD, Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);
    let mut left = rect.min.x + 16.;
    if let Some(i) = lead {
        icon(&p, i, pos2(left + 8., rect.center().y), 16., if focused { TEXT } else { TEXT_MUTED });
        left += 28.;
    }
    let label_y = egui::lerp(rect.center().y..=rect.min.y + 13., up);
    let label_size = egui::lerp(14.0..=11., up);
    p.text(pos2(left, label_y), Align2::LEFT_CENTER, label, font(label_size, if up > 0.5 { "semibold" } else { "regular" }), if focused { mix(TEXT_MUTED, TEXT, 0.4) } else { TEXT_MUTED });
    let inner = Rect::from_min_max(pos2(left, rect.center().y - 2.), pos2(rect.max.x - 14., rect.center().y + 18.));
    let r = ui.put(
        inner,
        egui::TextEdit::singleline(value)
            .id(edit_id)
            .frame(false)
            .interactive(enabled)
            .margin(egui::Margin::ZERO)
            .desired_width(inner.width())
            .font(font(14., "regular"))
            .text_color(if enabled { TEXT } else { TEXT_MUTED }),
    );
    if enabled && ui.rect_contains_pointer(rect) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
    if enabled && !focused && ui.interact(rect, id.with("well"), Sense::click()).clicked() {
        ui.memory_mut(|m| m.request_focus(edit_id));
    }
    r
}
/// A 46x28 switch: a glass track off, the accent gradient on, a white knob.
pub fn switch(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash, on: &mut bool) -> bool {
    let id = egui::Id::new(id);
    let r = ui.interact(rect, id, Sense::click());
    if r.clicked() {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool_with_time(id.with("t"), *on, 0.2);
    let h = anim(ui, id.with("h"), r.hovered());
    let p = ui.painter().clone();
    let radius = rect.height() / 2.;
    p.rect_filled(rect, radius, black(0.32));
    p.rect_stroke(rect, radius, Stroke::new(1.0_f32, white(0.18 + 0.1 * h)), egui::StrokeKind::Inside);
    if t > 0. {
        glass::accent_fill(&p, rect, radius, fade(Color32::WHITE, t));
    }
    let knob = egui::lerp(rect.min.x + radius..=rect.max.x - radius, ease(t));
    let kc = pos2(knob, rect.center().y);
    p.add(egui::epaint::Shadow { offset: [0, 2], blur: 6, spread: 0, color: black(0.35) }.as_shape(Rect::from_center_size(kc, vec2(radius * 2. - 6., radius * 2. - 6.)), radius));
    p.circle_filled(kc, radius - 3., TEXT);
    hand(ui, &r);
    r.clicked()
}
/// A segmented control: a dark capsule track, the picked segment a bright glass pill.
pub fn segmented(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash, labels: &[&str], sel: Option<usize>, enabled: bool) -> Option<usize> {
    let id = egui::Id::new(id);
    let p = ui.painter().clone();
    let radius = RADIUS_MD;
    p.rect_filled(rect, radius, black(0.24));
    p.rect_stroke(rect, radius, Stroke::new(1.0_f32, white(0.10)), egui::StrokeKind::Inside);
    let n = labels.len().max(1) as f32;
    let sw = (rect.width() - 6.) / n;
    let mut picked = None;
    for (k, label) in labels.iter().enumerate() {
        let seg = Rect::from_min_size(pos2(rect.min.x + 3. + sw * k as f32, rect.min.y + 3.), vec2(sw, rect.height() - 6.));
        let r = ui.interact(seg, id.with(k), if enabled { Sense::click() } else { Sense::hover() });
        let h = anim(ui, id.with(("h", k)), r.hovered() && enabled);
        let on = Some(k) == sel;
        let alpha = if enabled { 1. } else { 0.45 };
        if on {
            glass::paint(&p, seg, RADIUS_SM, &glass::Style { fill: 0.13, rim: 0.20, shadow: 0.25, ..glass::Style::GLASS }.faded(alpha));
        } else if h > 0. {
            p.rect_filled(seg, RADIUS_SM, white(0.05 * h));
        }
        let f = font(12.5, "semibold");
        let shown = fit(ui, label, f.clone(), seg.width() - 10.);
        p.text(seg.center(), Align2::CENTER_CENTER, shown, f, fade(if on { TEXT } else { mix(TEXT_MUTED, TEXT, h) }, alpha));
        if enabled {
            hand(ui, &r);
        }
        if enabled && r.clicked() && !on {
            picked = Some(k);
        }
    }
    picked
}
/// A slider on a capsule track, the filled part in the accent gradient. `log`: logarithmic.
/// Returns true when the value changed.
pub fn slider(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash, value: &mut f32, range: std::ops::RangeInclusive<f32>, log: bool) -> bool {
    let id = egui::Id::new(id);
    let r = ui.interact(rect.expand2(vec2(0., 8.)), id, Sense::click_and_drag());
    let (lo, hi) = (*range.start(), *range.end());
    let to_t = |v: f32| if log { (v.max(lo).ln() - lo.ln()) / (hi.ln() - lo.ln()) } else { (v - lo) / (hi - lo) };
    let from_t = |t: f32| if log { (lo.ln() + t * (hi.ln() - lo.ln())).exp() } else { lo + t * (hi - lo) };
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 22., 6.));
    let mut changed = false;
    if let Some(pos) = r.interact_pointer_pos() {
        if r.dragged() || r.clicked() {
            let t = ((pos.x - track.min.x) / track.width()).clamp(0., 1.);
            let v = from_t(t);
            if (v - *value).abs() > f32::EPSILON {
                *value = v;
                changed = true;
            }
        }
    }
    let t = to_t(*value).clamp(0., 1.);
    let h = anim(ui, id.with("h"), r.hovered() || r.dragged());
    let p = ui.painter().clone();
    p.rect_filled(track, 3., black(0.35));
    p.rect_stroke(track, 3., Stroke::new(1.0_f32, white(0.12)), egui::StrokeKind::Inside);
    let filled = Rect::from_min_max(track.min, pos2(track.min.x + track.width() * t, track.max.y));
    if filled.width() > 1. {
        glass::accent_fill(&p, filled, 3., Color32::WHITE);
    }
    let kc = pos2(filled.max.x, track.center().y);
    let kr = 10. + 1.5 * h;
    p.add(egui::epaint::Shadow { offset: [0, 2], blur: 8, spread: 0, color: black(0.4) }.as_shape(Rect::from_center_size(kc, vec2(kr * 2., kr * 2.)), kr));
    p.circle_filled(kc, kr, TEXT);
    hand(ui, &r);
    changed
}

/// A tab strip across `rect`: the labels packed from the left, the chosen one bright with a pink
/// underline that slides to it, a hairline under all of them. Returns the tab clicked (only a
/// different one than `sel`).
pub fn tabs(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash, labels: &[&str], sel: usize) -> Option<usize> {
    let id = egui::Id::new(id);
    let p = ui.painter().clone();
    p.line_segment([pos2(rect.min.x, rect.max.y - 0.5), pos2(rect.max.x, rect.max.y - 0.5)], Stroke::new(1.0_f32, white(0.08)));
    let f = font(14.5, "semibold");
    let mut x = rect.min.x;
    let mut picked = None;
    let mut under = None;
    for (k, label) in labels.iter().enumerate() {
        let w = text_width(ui, label, f.clone());
        let hit = Rect::from_min_max(pos2(x - 6., rect.min.y), pos2(x + w + 6., rect.max.y));
        let r = ui.interact(hit, id.with(k), Sense::click());
        let h = anim(ui, id.with(("h", k)), r.hovered());
        let on = k == sel;
        let color = if on { TEXT } else { mix(TEXT_FAINT, TEXT_MUTED, 0.4 + 0.6 * h) };
        p.text(pos2(x, rect.center().y - 1.), Align2::LEFT_CENTER, *label, f.clone(), color);
        if r.has_focus() {
            p.rect_stroke(hit.shrink2(vec2(0., 6.)), RADIUS_SM, Stroke::new(2.0_f32, fade(ACCENT, 0.8)), egui::StrokeKind::Middle);
        }
        if on {
            under = Some((x, w));
        }
        hand(ui, &r);
        if r.clicked() && !on {
            picked = Some(k);
        }
        x += w + 30.;
    }
    if let Some((ux, uw)) = under {
        let ux = ui.ctx().animate_value_with_time(id.with("ux"), ux, 0.22);
        let uw = ui.ctx().animate_value_with_time(id.with("uw"), uw, 0.22);
        p.rect_filled(Rect::from_min_size(pos2(ux, rect.max.y - 2.), vec2(uw, 2.)), 1., ACCENT_A);
    }
    picked
}

// ---------------------------------------------------------------- rows, nav, progress

pub struct Status<'a> {
    pub text: &'a str,
    /// A state colour (success/warning/danger/accent) or None for a neutral chip.
    pub color: Option<Color32>,
}
/// A rounded square tile holding an icon.
pub fn icon_tile(p: &egui::Painter, c: Pos2, d: f32, i: Icon, color: Color32, glow: f32) {
    let tile = Rect::from_center_size(c, vec2(d, d));
    glass::paint(p, tile, RADIUS_MD, &glass::Style { fill: 0.06 + 0.04 * glow, rim: 0.14 + 0.08 * glow, ..glass::Style::GLASS });
    icon(p, i, c, d * 0.45, color);
}

/// A glass row: icon tile, title, meta line, a status chip on the right, a chevron on hover.
#[allow(clippy::too_many_arguments)]
pub fn section_row(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash, i: Icon, title: &str, meta: &str, status: Status, clickable: bool) -> bool {
    let id = egui::Id::new(id);
    let r = ui.interact(rect, id, if clickable { Sense::click() } else { Sense::hover() });
    let h = anim(ui, id.with("h"), r.hovered() && clickable);
    let down = ui.ctx().animate_bool_with_time(id.with("d"), r.is_pointer_button_down_on() && clickable, 0.08);
    let draw = Rect::from_center_size(rect.center(), rect.size() * (1. - 0.012 * down));
    let p = ui.painter().clone();
    glass::paint(&p, draw, RADIUS_CARD, &glass::Style::CARD.hovered(h));
    icon_tile(&p, pos2(draw.min.x + 36., draw.center().y), 40., i, mix(TEXT_MUTED, TEXT, 0.5 + 0.5 * h), h);
    let right = draw.max.x - 18. - 18. * h;
    let cw = glass::chip_width(ui, status.text, status.color.is_some());
    let chip_rect = glass::chip(ui.painter(), pos2(right - cw, draw.center().y), status.text, status.color);
    let text_x = draw.min.x + 68.;
    let text_w = (chip_rect.min.x - 14.) - text_x;
    let tf = font(15., "semibold");
    p.text(pos2(text_x, draw.center().y - 10.), Align2::LEFT_CENTER, fit(ui, title, tf.clone(), text_w), tf, TEXT);
    let mf = font(12.5, "regular");
    // paths keep their end, other text its start
    let shown = if meta.contains(['\\', '/']) { fit_end(ui, meta, mf.clone(), text_w) } else { fit(ui, meta, mf.clone(), text_w) };
    p.text(pos2(text_x, draw.center().y + 10.), Align2::LEFT_CENTER, shown, mf, TEXT_MUTED);
    if h > 0. {
        icon(&p, Icon::Chevron, pos2(draw.max.x - 20. + 4. * (1. - h), draw.center().y), 14., fade(TEXT, h));
    }
    if clickable {
        hand(ui, &r);
    }
    clickable && r.clicked()
}

/// One line of a status list that shares a single surface with its neighbours (no box of its
/// own): a plain icon, title, meta, the state chip; the line lights a little under the pointer.
#[allow(clippy::too_many_arguments)]
pub fn list_row(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash, i: Icon, title: &str, meta: &str, status: Status) -> bool {
    let id = egui::Id::new(id);
    let r = ui.interact(rect, id, Sense::click());
    let h = anim(ui, id.with("h"), r.hovered());
    let p = ui.painter().clone();
    if h > 0. {
        p.rect_filled(rect.shrink2(vec2(6., 4.)), RADIUS_MD, white(0.05 * h));
    }
    icon(&p, i, pos2(rect.min.x + 30., rect.center().y), 18., mix(TEXT_MUTED, TEXT, h));
    let right = rect.max.x - 16. - 16. * h;
    let cw = glass::chip_width(ui, status.text, status.color.is_some());
    let chip_rect = glass::chip(ui.painter(), pos2(right - cw, rect.center().y), status.text, status.color);
    let text_x = rect.min.x + 58.;
    let text_w = (chip_rect.min.x - 14.) - text_x;
    let tf = font(14.5, "semibold");
    p.text(pos2(text_x, rect.center().y - 9.), Align2::LEFT_CENTER, fit(ui, title, tf.clone(), text_w), tf, TEXT);
    let mf = font(12.5, "regular");
    let shown = if meta.contains(['\\', '/']) { fit_end(ui, meta, mf.clone(), text_w) } else { fit(ui, meta, mf.clone(), text_w) };
    p.text(pos2(text_x, rect.center().y + 10.), Align2::LEFT_CENTER, shown, mf, TEXT_MUTED);
    if h > 0. {
        icon(&p, Icon::Chevron, pos2(rect.max.x - 18. + 4. * (1. - h), rect.center().y), 13., fade(TEXT, h));
    }
    hand(ui, &r);
    r.clicked()
}
/// A sidebar item: icon and label; the selected one sits on a light fill with its icon in pink.
/// `compact`: icon only (the label becomes the tooltip). `warn`: amber icon and dot.
#[allow(clippy::too_many_arguments)]
pub fn nav_item(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash, i: Icon, label: &str, compact: bool, selected: bool, warn: bool) -> bool {
    let id = egui::Id::new(id);
    let r = ui.interact(rect, id, Sense::click());
    let h = anim(ui, id.with("h"), r.hovered());
    let s = anim(ui, id.with("s"), selected);
    let p = ui.painter().clone();
    let radius = RADIUS_MD;
    if s > 0. {
        p.rect_filled(rect, radius, white(0.075 * s));
    }
    if h > 0. && !selected {
        p.rect_filled(rect, radius, white(0.04 * h));
    }
    let color = if warn { WARNING } else { mix(TEXT_MUTED, TEXT, h.max(s)) };
    let ic = if compact { rect.center() } else { pos2(rect.min.x + 20., rect.center().y) };
    icon(&p, i, ic, 17., if warn { WARNING } else { mix(color, ACCENT, s) });
    if !compact {
        let f = font(14., "semibold");
        p.text(pos2(rect.min.x + 40., rect.center().y), Align2::LEFT_CENTER, fit(ui, label, f.clone(), rect.width() - 58.), f, if warn { WARNING } else { color });
    }
    if warn {
        p.circle_filled(if compact { pos2(rect.max.x - 10., rect.min.y + 10.) } else { pos2(rect.max.x - 16., rect.center().y) }, 3.5, WARNING);
    }
    hand(ui, &r);
    let clicked = r.clicked();
    if compact {
        r.on_hover_text(label);
    }
    clicked
}
/// A capsule track. `fraction` None = indeterminate.
pub fn progress(p: &egui::Painter, rect: Rect, fraction: Option<f32>, time: f32) {
    let radius = rect.height() / 2.;
    p.rect_filled(rect, radius, black(0.32));
    let fill = match fraction {
        Some(f) => {
            let f = f.clamp(0., 1.);
            if f <= 0. {
                return;
            }
            Rect::from_min_max(rect.min, pos2(rect.min.x + (rect.width() * f).max(rect.height()), rect.max.y))
        }
        None => {
            let t = (time / 1.2).fract();
            let t = if t < 0.5 { 2. * t * t } else { 1. - (-2. * t + 2.).powi(2) / 2. };
            let w = rect.width() * 0.3;
            let x = rect.min.x - w + (rect.width() + w) * t;
            Rect::from_min_max(pos2(x.max(rect.min.x), rect.min.y), pos2((x + w).min(rect.max.x), rect.max.y))
        }
    };
    if fill.width() > 0.5 {
        glass::accent_fill(p, fill, radius, Color32::WHITE);
    }
}
pub fn dot(p: &egui::Painter, c: Pos2, color: Color32) {
    p.circle_filled(c, 7., fade(color, 0.18));
    p.circle_filled(c, 3.5, color);
}
/// A section heading above cards.
pub fn caption(p: &egui::Painter, at: Pos2, align: Align2, text: &str) {
    spaced(p, at, align, text, font(13., "semibold"), TEXT_FAINT, 0.1);
}

// ---------------------------------------------------------------- modal

/// A decision popup: a scrim, a floating glass window, title, body, a footer with actions.
/// `content(ui, body, footer)` draws the body, then right-aligned actions in the footer.
/// Returns true when closed by the X, Esc, or a click on the scrim.
pub fn modal(ctx: &egui::Context, id: &str, size: egui::Vec2, title: &str, description: &str, closable: bool, content: impl FnOnce(&mut Ui, Rect, Rect)) -> bool {
    let screen = ctx.screen_rect();
    let mut closed = false;
    egui::Area::new(egui::Id::new(id)).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        ui.set_min_size(screen.size());
        let t = appear(ui.ctx(), egui::Id::new(id).with("in"), ARRIVE);
        let p = ui.painter().clone();
        let scrim = ui.interact(screen, egui::Id::new(id).with("scrim"), Sense::click());
        p.rect_filled(screen, 0., black(0.55 * t));
        let win = Rect::from_center_size(screen.center(), size * (0.96 + 0.04 * t));
        ui.set_opacity(t);
        let p = ui.painter().clone();
        glass::paint(&p, win, RADIUS_PANEL, &glass::Style::MODAL);
        let foot = Rect::from_min_max(pos2(win.min.x, win.max.y - 72.), win.max);
        p.line_segment([pos2(win.min.x + 24., foot.min.y), pos2(win.max.x - 24., foot.min.y)], Stroke::new(1.0_f32, white(0.10)));
        p.text(win.min + vec2(28., 28.), Align2::LEFT_TOP, title, font(21., "bold"), TEXT);
        let mut top = win.min.y + 64.;
        if !description.is_empty() {
            p.text(pos2(win.min.x + 28., top), Align2::LEFT_TOP, description, font(13., "regular"), TEXT_MUTED);
            top += 24.;
        }
        ui.interact(win, egui::Id::new(id).with("win"), Sense::click());
        if closable {
            let x = Rect::from_center_size(pos2(win.max.x - 36., win.min.y + 38.), vec2(30., 30.));
            if icon_button(ui, x, (id, "x"), Icon::Close, false, "") {
                closed = true;
            }
            let outside = scrim.clicked() && !ui.input(|i| i.pointer.interact_pos().is_some_and(|q| win.contains(q)));
            closed |= outside || ui.input(|i| i.key_pressed(egui::Key::Escape));
        }
        content(
            ui,
            Rect::from_min_max(pos2(win.min.x + 28., top + 6.), pos2(win.max.x - 28., foot.min.y - 14.)),
            Rect::from_min_max(pos2(win.min.x + 28., foot.min.y + 16.), pos2(win.max.x - 24., foot.max.y - 16.)),
        );
    });
    closed
}

// ---------------------------------------------------------------- glass

pub mod glass {
    //! Surfaces: an optional soft shadow, a dark tint and a faint white fill, inside an even
    //! 1 px border. (Named for the Liquid Glass look it replaced; `shine` is kept in the style
    //! for old call sites and is no longer painted.)
    use super::*;
    use egui::epaint::{RectShape, Shadow};
    use egui::TextureHandle;

    struct Textures {
        /// 256x1: the accent gradient, left to right.
        accent: TextureHandle,
        /// 1x256: white, opaque at the top, eased to clear at the bottom.
        ramp: TextureHandle,
    }
    static TEXTURES: OnceLock<Textures> = OnceLock::new();

    pub(super) fn install_textures(ctx: &egui::Context) {
        if TEXTURES.get().is_some() {
            return;
        }
        let accent: Vec<Color32> = (0..256).map(|i| lerp_rgb(ACCENT_A, ACCENT_B, i as f32 / 255.)).collect();
        let ramp: Vec<Color32> = (0..256)
            .map(|i| {
                let t = i as f32 / 255.;
                white((1. - t).powf(1.7))
            })
            .collect();
        let opts = egui::TextureOptions::LINEAR;
        let accent = ctx.load_texture("glass-accent", egui::ColorImage { size: [256, 1], pixels: accent }, opts);
        let ramp = ctx.load_texture("glass-ramp", egui::ColorImage { size: [1, 256], pixels: ramp }, opts);
        let _ = TEXTURES.set(Textures { accent, ramp });
    }

    fn lerp_rgb(a: Color32, b: Color32, t: f32) -> Color32 {
        let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
        Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
    }

    /// How a glass surface looks (alphas, 0..1).
    #[derive(Clone, Copy, Debug)]
    pub struct Style {
        /// White over the backdrop.
        pub fill: f32,
        /// A dark tint under the white (modals, so busy content behind stays readable).
        pub tint: Color32,
        /// The rim at the top; the bottom is about a third of it.
        pub rim: f32,
        /// The top highlight.
        pub shine: f32,
        /// The drop shadow's strength (0 = none).
        pub shadow: f32,
        /// The rim's colour (white, or a state colour for an alarming card).
        pub rim_color: Color32,
    }
    impl Style {
        /// Content surfaces (sections, rows, lists): no highlight, no shadow, a faint rim and a
        /// little dark under a little white, so text stays legible over the art. Content sits
        /// on the surface; glass is kept for what floats (PRODUCT.md, "glass with purpose").
        pub const CARD: Style = Style { fill: 0.025, tint: Color32::from_rgba_premultiplied(0x10, 0x0d, 0x12, 0x80), rim: 0.16, shine: 0.0, shadow: 0.0, rim_color: Color32::WHITE };
        /// Controls and other small things: a faint fill, a border, no shadow.
        pub const GLASS: Style = Style { fill: 0.06, tint: Color32::TRANSPARENT, rim: 0.20, shine: 0.0, shadow: 0.0, rim_color: Color32::WHITE };
        pub const PANEL: Style = Style { fill: 0.0, tint: BG, rim: 0.12, shine: 0.0, shadow: 0.0, rim_color: Color32::WHITE };
        /// Popups and toasts: opaque, lifted on a shadow.
        pub const MODAL: Style = Style { fill: 0.03, tint: Color32::from_rgb(0x24, 0x1f, 0x2a), rim: 0.20, shine: 0.0, shadow: 1.0, rim_color: Color32::WHITE };
        /// Brighter under the pointer.
        pub fn hovered(self, h: f32) -> Style {
            Style { fill: self.fill + 0.03 * h, rim: self.rim + 0.10 * h, ..self }
        }
        /// A disabled control.
        pub fn faded(self, alpha: f32) -> Style {
            Style { fill: self.fill * alpha, rim: self.rim * alpha, shine: self.shine * alpha, shadow: self.shadow * alpha, tint: fade(self.tint, alpha), ..self }
        }
        /// A rim in a state colour (an item that needs attention).
        pub fn rimmed(self, c: Color32) -> Style {
            Style { rim_color: c, rim: 0.55, tint: Color32::from_rgba_premultiplied(c.r() / 12, c.g() / 12, c.b() / 12, 0x60), ..self }
        }
    }

    /// A rounded rectangle's outline (clockwise from the top left), for gradient strokes.
    pub fn outline(rect: Rect, radius: f32) -> Vec<Pos2> {
        let r = radius.min(rect.width() / 2.).min(rect.height() / 2.).max(0.);
        let n = ((r * 0.6).round() as usize).clamp(3, 18);
        let corners = [
            (pos2(rect.min.x + r, rect.min.y + r), 180_f32),
            (pos2(rect.max.x - r, rect.min.y + r), 270.),
            (pos2(rect.max.x - r, rect.max.y - r), 0.),
            (pos2(rect.min.x + r, rect.max.y - r), 90.),
        ];
        let mut points = Vec::with_capacity(4 * (n + 1));
        for (c, start) in corners {
            for s in 0..=n {
                let a = (start + 90. * s as f32 / n as f32).to_radians();
                points.push(c + vec2(a.cos(), a.sin()) * r);
            }
        }
        points
    }

    /// `color` (premultiplied) as a vertical ramp over `rect`: full at the top edge, clear at
    /// `reach` of the height; a negative `reach` runs from the bottom edge up.
    pub fn ramp(p: &egui::Painter, rect: Rect, radius: f32, color: Color32, reach: f32) {
        if let Some(s) = ramp_shape(rect, radius, color, reach) {
            p.add(s);
        }
    }
    fn ramp_shape(rect: Rect, radius: f32, color: Color32, reach: f32) -> Option<Shape> {
        let t = TEXTURES.get()?;
        let k = 1. / reach.abs().max(0.01);
        let uv = if reach >= 0. { Rect { min: pos2(0.5, 0.), max: pos2(0.5, k) } } else { Rect { min: pos2(0.5, k), max: pos2(0.5, 0.) } };
        Some(RectShape::filled(rect, radius, color).with_texture(t.ramp.id(), uv).into())
    }

    /// A rounded rectangle in the accent gradient, multiplied by `tint`.
    pub fn accent_fill(p: &egui::Painter, rect: Rect, radius: f32, tint: Color32) {
        match TEXTURES.get() {
            Some(t) => {
                p.add(RectShape::filled(rect, radius, tint).with_texture(t.accent.id(), Rect { min: pos2(0., 0.5), max: pos2(1., 0.5) }));
            }
            None => {
                p.rect_filled(rect, radius, ACCENT_A);
            }
        }
    }

    /// An even 1 px border at `alpha` (the earlier look faded it towards the bottom).
    pub fn rim(p: &egui::Painter, rect: Rect, radius: f32, color: Color32, alpha: f32) {
        p.add(rim_shape(rect, radius, color, alpha));
    }
    fn rim_shape(rect: Rect, radius: f32, color: Color32, alpha: f32) -> Shape {
        // a white border at 0.16 reads like VILauncher's hairlines on the dark surface
        let a = (alpha * 0.6).clamp(0., 1.);
        let c = if color == Color32::WHITE { white(a) } else { Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), (a * 255.) as u8) };
        RectShape::stroke(rect, radius, Stroke::new(1.0_f32, c), egui::StrokeKind::Inside).into()
    }

    /// One glass surface's shapes.
    pub fn shapes(rect: Rect, radius: f32, s: &Style) -> Vec<Shape> {
        let mut out = Vec::with_capacity(5);
        if s.shadow > 0. {
            let a = (s.shadow * 90.).round().clamp(0., 255.) as u8;
            out.push(Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(a) }.as_shape(rect, radius).into());
        }
        if s.tint != Color32::TRANSPARENT {
            out.push(RectShape::filled(rect, radius, s.tint).into());
        }
        if s.fill > 0. {
            out.push(RectShape::filled(rect, radius, white(s.fill)).into());
        }
        if s.rim > 0. {
            out.push(rim_shape(rect, radius, s.rim_color, s.rim));
        }
        out
    }

    /// One glass surface.
    pub fn paint(p: &egui::Painter, rect: Rect, radius: f32, s: &Style) {
        p.extend(shapes(rect, radius, s));
    }

    /// A standard card at a fixed rect.
    pub fn panel(p: &egui::Painter, rect: Rect) {
        paint(p, rect, RADIUS_CARD, &Style::CARD);
    }

    /// A card around whatever `add` draws: `pad` inside, `w` wide, its height from the content.
    pub fn glass_card<R>(ui: &mut Ui, w: f32, add: impl FnOnce(&mut Ui, f32) -> R) -> R {
        glass_card_styled(ui, w, PAD_CARD, Style::CARD, add)
    }
    pub fn glass_card_styled<R>(ui: &mut Ui, w: f32, pad: f32, style: Style, add: impl FnOnce(&mut Ui, f32) -> R) -> R {
        let back = ui.painter().add(Shape::Noop);
        let inner_w = (w - 2. * pad).max(10.);
        let r = egui::Frame::NONE.inner_margin(pad).show(ui, |ui| {
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            add(ui, inner_w)
        });
        // painted behind the content, now that its height is known
        ui.painter().set(back, Shape::Vec(shapes(r.response.rect, RADIUS_CARD, &style)));
        r.inner
    }

    /// The primary button: solid pink, lighter under the pointer, darker while pressed, with a
    /// soft pink shadow only on hover.
    pub fn accent_capsule(p: &egui::Painter, rect: Rect, radius: f32, hover: f32, pressed: bool, alpha: f32) {
        if hover > 0. {
            let glow = (alpha * 70. * hover).round() as u8;
            p.add(Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_rgba_unmultiplied(0xe8, 0x47, 0x9f, glow) }.as_shape(rect, radius));
        }
        let tint = if pressed { Color32::from_gray(210) } else { Color32::WHITE };
        accent_fill(p, rect, radius, fade(tint, alpha));
        if hover > 0. {
            p.rect_filled(rect, radius, white(0.08 * hover * alpha));
        }
    }

    /// A glass capsule button (secondary action).
    pub fn capsule_button(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash, text: &str, lead: Option<Icon>, enabled: bool) -> bool {
        button(ui, rect, id, text, Kind::Secondary, enabled, lead)
    }
    /// The primary action.
    pub fn accent_button(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash, text: &str, lead: Option<Icon>, enabled: bool) -> bool {
        button(ui, rect, id, text, Kind::Primary, enabled, lead)
    }

    pub fn chip_width(ui: &Ui, text: &str, with_dot: bool) -> f32 {
        text_width(ui, text, font(12., "semibold")) + if with_dot { 32. } else { 22. }
    }
    /// A small glass capsule starting at `at` (left centre): tinted by a state colour with a dot,
    /// or neutral. Returns its rect.
    pub fn chip(p: &egui::Painter, at: Pos2, text: &str, tone: Option<Color32>) -> Rect {
        let f = font(12., "semibold");
        let tw = p.layout_no_wrap(text.into(), f.clone(), TEXT).size().x;
        let w = tw + if tone.is_some() { 32. } else { 22. };
        let r = Rect::from_min_size(pos2(at.x, at.y - 12.), vec2(w, 24.));
        match tone {
            Some(c) => {
                p.rect_filled(r, RADIUS_SM, fade(c, 0.14));
                rim(p, r, RADIUS_SM, c, 0.45);
                p.circle_filled(pos2(r.min.x + 12., r.center().y), 3.5, c);
                p.text(pos2(r.min.x + 21., r.center().y), Align2::LEFT_CENTER, text, f, mix(c, TEXT, 0.40));
            }
            None => {
                p.rect_filled(r, RADIUS_SM, white(0.07));
                rim(p, r, RADIUS_SM, Color32::WHITE, 0.20);
                p.text(r.center(), Align2::CENTER_CENTER, text, f, TEXT_MUTED);
            }
        }
        r
    }

    // ------------------------------------------------------------ brand icons

    /// Discord's and GitHub's marks from Simple Icons (CC0 1.0), assets/icons.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Brand {
        Discord,
        GitHub,
    }
    const DISCORD_SVG: &str = include_str!("../assets/icons/discord.svg");
    const GITHUB_SVG: &str = include_str!("../assets/icons/github.svg");

    /// The mark filled white (so a tint colours it), as an image source.
    fn brand_source(b: Brand) -> egui::ImageSource<'static> {
        static WHITE: OnceLock<(String, String)> = OnceLock::new();
        let (d, g) = WHITE.get_or_init(|| (white_fill(DISCORD_SVG), white_fill(GITHUB_SVG)));
        match b {
            Brand::Discord => egui::ImageSource::Bytes { uri: "bytes://brand-discord.svg".into(), bytes: d.as_bytes().into() },
            Brand::GitHub => egui::ImageSource::Bytes { uri: "bytes://brand-github.svg".into(), bytes: g.as_bytes().into() },
        }
    }
    pub fn white_fill(svg: &str) -> String {
        svg.replacen("<svg ", "<svg fill=\"#ffffff\" ", 1)
    }

    /// The mark alone, `size` square, centred at `c`.
    pub fn brand_mark(ui: &Ui, b: Brand, c: Pos2, size: f32, tint: Color32) {
        let rect = Rect::from_center_size(c, vec2(size, size));
        egui::Image::new(brand_source(b)).fit_to_exact_size(rect.size()).tint(tint).paint_at(ui, rect);
    }

    /// A square outlined button with a brand's mark: white, the brand's colours on hover
    /// (Discord blurple; GitHub white with the black mark).
    pub fn brand_button(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash, b: Brand, tip: &str) -> bool {
        let id = egui::Id::new(id);
        let r = ui.interact(rect, id, Sense::click());
        let (draw, h) = feel(ui, rect, id, &r, true);
        let p = ui.painter().clone();
        let radius = RADIUS_BTN;
        paint(&p, draw, radius, &Style { fill: 0.04, rim: 0.20, ..Style::GLASS });
        let (fill, mark) = match b {
            Brand::Discord => (DISCORD, Color32::WHITE),
            Brand::GitHub => (Color32::from_rgb(0xf6, 0xf6, 0xf8), Color32::from_rgb(0x18, 0x17, 0x17)),
        };
        if h > 0. {
            p.rect_filled(draw, radius, fade(fill, h));
        }
        brand_mark(ui, b, draw.center(), draw.height() * 0.48, mix(Color32::WHITE, mark, h));
        hand(ui, &r);
        let clicked = r.clicked();
        r.on_hover_text(tip);
        clicked
    }

    // ------------------------------------------------------------ backdrop

    /// The art blurred for the window's backdrop: the frame cropped off, scaled to 480 px wide,
    /// three box-blur passes (~ a 40 px Gaussian at 960 px), darkened, with a vignette.
    pub fn backdrop(img: &image::DynamicImage) -> egui::ColorImage {
        let (w0, h0) = (img.width(), img.height());
        let (cx, cy) = (w0 / 50, h0 / 50);
        let cropped = img.crop_imm(cx, cy, w0 - 2 * cx, h0 - 2 * cy);
        let w = 480u32;
        let h = (w * cropped.height() / cropped.width()).max(1);
        let small = cropped.resize_exact(w, h, image::imageops::FilterType::Triangle).to_rgb8();
        let (w, h) = (w as usize, h as usize);
        let mut buf: Vec<[f32; 3]> = small.pixels().map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect();
        for _ in 0..3 {
            box_blur(&mut buf, w, h, 14);
        }
        let pixels = buf
            .iter()
            .enumerate()
            .map(|(i, px)| {
                let (x, y) = ((i % w) as f32 / w as f32 - 0.5, (i / w) as f32 / h as f32 - 0.5);
                let d = (x * x + y * y) * 4.; // 0 centre, ~2 in the corners
                let k = 0.60 * (1. - 0.30 * d.min(2.)) * (1. - 0.18 * (y + 0.5));
                let c = |v: f32| (v * k).round().clamp(0., 255.) as u8;
                Color32::from_rgb(c(px[0]), c(px[1]), c(px[2]))
            })
            .collect();
        egui::ColorImage { size: [w, h], pixels }
    }

    /// A separable box blur of radius `r` (edges clamped), in place.
    pub fn box_blur(buf: &mut [[f32; 3]], w: usize, h: usize, r: usize) {
        let mut tmp = vec![[0f32; 3]; buf.len()];
        let n = (2 * r + 1) as f32;
        let pass = |src: &[[f32; 3]], dst: &mut [[f32; 3]], len: usize, lines: usize, at: &dyn Fn(usize, usize) -> usize| {
            for line in 0..lines {
                let mut sum = [0f32; 3];
                for k in 0..=2 * r {
                    let i = k.saturating_sub(r).min(len - 1);
                    let px = src[at(line, i)];
                    for c in 0..3 {
                        sum[c] += px[c];
                    }
                }
                for i in 0..len {
                    dst[at(line, i)] = [sum[0] / n, sum[1] / n, sum[2] / n];
                    let out = src[at(line, i.saturating_sub(r))];
                    let inn = src[at(line, (i + r + 1).min(len - 1))];
                    for c in 0..3 {
                        sum[c] += inn[c] - out[c];
                    }
                }
            }
        };
        pass(buf, &mut tmp, w, h, &|line, i| line * w + i);
        pass(&tmp, buf, h, w, &|line, i| i * w + line);
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn box_blur_keeps_flat_and_spreads_a_spike() {
            let (w, h) = (9, 7);
            let mut flat = vec![[100f32, 50., 10.]; w * h];
            box_blur(&mut flat, w, h, 2);
            assert!(flat.iter().all(|p| (p[0] - 100.).abs() < 1e-3 && (p[2] - 10.).abs() < 1e-3));
            let mut spike = vec![[0f32; 3]; w * h];
            spike[3 * w + 4] = [250., 0., 0.];
            box_blur(&mut spike, w, h, 1);
            assert!((spike[3 * w + 4][0] - 250. / 9.).abs() < 1e-3);
            assert!((spike[2 * w + 3][0] - 250. / 9.).abs() < 1e-3);
            assert_eq!(spike[0][0], 0.);
            let total: f32 = spike.iter().map(|p| p[0]).sum();
            assert!((total - 250.).abs() < 1e-2, "an inner spike keeps its energy");
        }

        #[test]
        fn outline_is_closed_round_trip() {
            let pts = outline(Rect::from_min_size(pos2(0., 0.), vec2(100., 40.)), 20.);
            assert!(pts.iter().all(|p| p.x >= -0.01 && p.x <= 100.01 && p.y >= -0.01 && p.y <= 40.01));
            assert!(pts.len() > 16);
        }

        #[test]
        fn marks_are_simple_icons_paths_made_white() {
            for svg in [DISCORD_SVG, GITHUB_SVG] {
                assert!(svg.contains("viewBox=\"0 0 24 24\"") && svg.contains("<path d=\""));
                assert!(white_fill(svg).starts_with("<svg fill=\"#ffffff\" "));
            }
        }
    }
}

#[cfg(test)]
mod motion_tests {
    use super::*;

    /// One pass at `time` seconds that draws (or not) the thing whose arrival is animated.
    fn pass(ctx: &egui::Context, time: f64, draw: bool) -> Option<f32> {
        let mut out = None;
        let _ = ctx.run(egui::RawInput { time: Some(time), ..Default::default() }, |ctx| {
            if draw {
                out = Some(appear(ctx, egui::Id::new("thing"), ARRIVE));
            }
        });
        out
    }

    #[test]
    fn an_arrival_moves_from_zero_and_plays_again_after_it_was_gone() {
        let ctx = egui::Context::default();
        assert_eq!(pass(&ctx, 0.0, true), Some(0.0), "starts at 0 (egui's animate_bool would start at 1)");
        let mid = pass(&ctx, 0.1, true).unwrap();
        assert!(mid > 0.5 && mid < 1.0, "halfway in time is past halfway in motion (ease-out): {mid}");
        assert_eq!(pass(&ctx, 0.25, true), Some(1.0), "done after ARRIVE");
        assert_eq!(pass(&ctx, 0.5, true), Some(1.0), "stays done while it is shown");
        pass(&ctx, 0.6, false);
        assert_eq!(pass(&ctx, 0.7, true), Some(0.0), "gone for a frame, then back: plays again");
    }

    #[test]
    fn easing_has_no_overshoot() {
        for k in 0..=100 {
            let v = ease_out_quart(k as f32 / 100.);
            assert!((0.0..=1.0).contains(&v));
        }
        assert_eq!(ease_out_quart(1.0), 1.0);
    }
}
