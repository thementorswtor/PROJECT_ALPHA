//! Every screen, in the flat dark style of theme.rs: a solid sidebar flush with the window's edge,
//! one content surface under a band of the blurred art, bordered cards, a hero and tabs on Jogar.
//! Text in Brazilian Portuguese.
use crate::app::{self, Action, App, Capture, Modal, Page, Pick};
use crate::checks::{Check, Fix, Level};
use crate::config::{self, CONSOLES, DLSS, FRAMEGEN, MIP_DROP};
use crate::history;
use crate::keys;
use crate::paths;
use crate::saves;
use crate::theme::glass::{self, Brand, Style};
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Align2, Color32, Rect, Sense, Stroke, Ui};
use std::time::Duration;

pub const WINDOW: [f32; 2] = [1280., 800.];
pub const MIN_WINDOW: [f32; 2] = [960., 640.];
/// Below this width the sidebar shows icons only.
const COMPACT_BELOW: f32 = 1100.;

fn level_color(l: Level) -> Color32 {
    match l {
        Level::Ok => SUCCESS,
        Level::Warn => WARNING,
        Level::Bad => DANGER,
    }
}

/// The name of an AI proposal's item ("console", "dlss", ... or a VICTORY_* switch).
fn ai_label(key: &str) -> &str {
    match key {
        "console" => "Console",
        "dlss" => "DLSS",
        "framegen" => t!("Geração de quadros", "Frame generation"),
        "ray_tracing" => "Ray tracing",
        "mip_drop" => "Mip drop",
        "residency" => t!("Despejo por prioridade", "Eviction by priority"),
        "keyboard_mouse" => t!("Teclado e mouse", "Keyboard and mouse"),
        "anisotropy" => t!("Filtro anisotrópico", "Anisotropic filter"),
        "fps_limit" => t!("Limite de fps", "Frame rate cap"),
        "vsync" => "VSync",
        "effects_off" => t!("Efeitos desligados", "Effects off"),
        other => other,
    }
}

fn take(ui: &mut Ui, w: f32, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(w, h), Sense::hover()).0
}

/// Wrapped text `w` wide at the cursor; returns its rect.
fn para(ui: &mut Ui, w: f32, text: &str, size: f32, color: Color32) -> Rect {
    let g = ui.painter().layout(text.to_string(), font(size, "regular"), color, w);
    let r = take(ui, w, g.size().y);
    ui.painter().galley(r.min, g, color);
    r
}

/// Wrapped text at `at`, `w` wide; returns its height.
fn para_at(p: &egui::Painter, at: egui::Pos2, w: f32, text: &str, size: f32, color: Color32) -> f32 {
    let g = p.layout(text.to_string(), font(size, "regular"), color, w);
    let h = g.size().y;
    p.galley(at, g, color);
    h
}

fn text_height(ui: &Ui, text: &str, size: f32, w: f32) -> f32 {
    ui.painter().layout(text.to_string(), font(size, "regular"), TEXT, w).size().y
}

/// A section heading row: the caption on the left, optionally a button on the right.
fn heading(ui: &mut Ui, w: f32, text: &str) -> Rect {
    let r = take(ui, w, 30.);
    caption(ui.painter(), pos2(r.min.x + 4., r.center().y + 2.), Align2::LEFT_CENTER, text);
    r
}

fn cover(ui: &mut Ui, tex: &egui::TextureHandle, rect: Rect, radius: f32, tint: Color32) {
    let [iw, ih] = tex.size();
    let img_aspect = iw as f32 / ih as f32;
    let aspect = rect.width() / rect.height();
    let (uw, uh) = if aspect > img_aspect { (1., img_aspect / aspect) } else { (aspect / img_aspect, 1.) };
    let uv = Rect::from_min_max(pos2(0.5 - uw / 2., 0.5 - uh / 2.), pos2(0.5 + uw / 2., 0.5 + uh / 2.));
    egui::Image::new((tex.id(), rect.size())).uv(uv).corner_radius(radius).tint(tint).paint_at(ui, rect);
}

/// A scrolling column. The scroll area reaches 14 px past `rect` on each side so the cards'
/// shadows are not cut; `f` gets the column's width.
fn scrolled(me: &mut App, ui: &mut Ui, rect: Rect, id: &str, f: impl FnOnce(&mut App, &mut Ui, f32)) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect.expand2(vec2(14., 0.))), |ui| {
        let mut area = egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]);
        if let Some(y) = me.shot_scroll {
            // `--scroll <px>` (screenshots): the page scrolled that far
            area = area.vertical_scroll_offset(y);
        }
        area.show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin { left: 14, right: 14, top: 6, bottom: 28 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0., 14.);
                let w = ui.available_width().max(100.);
                f(me, ui, w);
            });
        });
    });
}

/// A row with a label on the left and a switch; returns true when flipped.
fn toggle_row(ui: &mut Ui, w: f32, id: &str, on: &mut bool, label: &str, note: &str) -> bool {
    let nh = if note.is_empty() { 0. } else { text_height(ui, note, 12.5, w - 70.) + 4. };
    let r = take(ui, w, 30. + nh);
    let c = switch(ui, Rect::from_min_size(pos2(r.max.x - 46., r.min.y + 2.), vec2(46., 28.)), id, on);
    let p = ui.painter().clone();
    p.text(pos2(r.min.x, r.min.y + 16.), Align2::LEFT_CENTER, label, font(14., "semibold"), TEXT);
    if !note.is_empty() {
        para_at(&p, pos2(r.min.x, r.min.y + 32.), w - 70., note, 12.5, TEXT_MUTED);
    }
    c
}

fn hairline(ui: &mut Ui, w: f32) {
    let r = take(ui, w, 1.);
    ui.painter().line_segment([r.left_center(), r.right_center()], Stroke::new(1.0_f32, white(0.09)));
}

/// Rows that belong together on one surface (instead of a stack of identical cards). `add`
/// draws the rows edge to edge; each row but the first draws `row_rule` at its top.
fn group<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let back = ui.painter().add(egui::Shape::Noop);
    let r = ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        add(ui)
    });
    ui.painter().set(back, egui::Shape::Vec(glass::shapes(r.response.rect, RADIUS_CARD, &Style::CARD)));
    r.inner
}

/// The rule between two rows of a `group`, from `indent` to the right edge.
fn row_rule(p: &egui::Painter, r: Rect, indent: f32) {
    p.line_segment([pos2(r.min.x + indent, r.min.y), pos2(r.max.x - 16., r.min.y)], Stroke::new(1.0_f32, white(0.07)));
}

impl App {
    pub fn draw(&mut self, ctx: &egui::Context) {
        let busy = self.running.is_some() || self.job.is_some() || self.detecting;
        ctx.request_repaint_after(Duration::from_millis(if busy { 100 } else { 250 }));
        // Windows' "Show animations" can change while the launcher is open: looked at every 5 s
        let now = ctx.input(|i| i.time);
        let motion_key = egui::Id::new("motion-checked");
        if ctx.data(|d| d.get_temp::<f64>(motion_key)).is_none_or(|at| now - at >= 5.) {
            ctx.data_mut(|d| d.insert_temp(motion_key, now));
            refresh_motion(ctx);
        }
        if self.capture.is_some() {
            // a key being captured must not also type, tab or click
            ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_))));
        }
        if self.last_page != Some(self.page) {
            if self.page == Page::Keys && !self.keys_dirty() {
                self.keys_reload();
            }
            if self.page != Page::Keys {
                self.capture = None;
            }
            self.last_page = Some(self.page);
        }
        if self.page == Page::Ai && self.ai_preview.is_none() && self.hw.is_some() {
            // (again once the detection is done)
            self.ai_build_preview();
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let r = ui.max_rect();
            let compact = r.width() < COMPACT_BELOW;
            // the sidebar is flush with the window's left, top and bottom edges
            let side = Rect::from_min_max(r.min, pos2(r.min.x + if compact { 72. } else { 236. }, r.max.y));
            self.backdrop(ui, r, side.max.x);
            let left = side.max.x + 32.;
            let drag = ui.interact(Rect::from_min_max(pos2(side.max.x, 0.), pos2(r.max.x - 300., 84.)), ui.id().with("drag"), Sense::click_and_drag());
            if drag.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if drag.double_clicked() {
                let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
            }
            self.sidebar(ui, side, compact);
            let title = match self.page {
                Page::Play => "Project Alpha",
                Page::Pc => t!("Seu PC", "Your PC"),
                Page::Gfx => t!("Gráficos", "Graphics"),
                Page::Checks => t!("Verificação", "Checks"),
                Page::Prep => t!("Shaders e pipelines", "Shaders and pipelines"),
                Page::Saves => "Saves",
                Page::Logs => t!("Logs e histórico", "Logs and history"),
                Page::Settings => t!("Configurações", "Settings"),
                Page::Keys => t!("Teclado e mouse", "Keyboard and mouse"),
                Page::Advanced => t!("Avançado", "Advanced"),
                Page::Ai => t!("Configurar com IA", "Set up with AI"),
                Page::Pad => t!("Controle", "Controller"),
                Page::Setup => t!("Instalação", "Setup"),
                Page::About => t!("Sobre", "About"),
                Page::Wizard => t!("Bem-vindo ao Project Alpha", "Welcome to Project Alpha"),
            };
            let title_right = self.top_bar(ui, r);
            // Jogar has no page title: its hero carries the game's name
            if self.page != Page::Play {
                let tf = font(28., "bold");
                spaced(ui.painter(), pos2(left, 54.), Align2::LEFT_CENTER, &fit(ui, title, tf.clone(), title_right - left - 16.), tf, TEXT, -0.3);
            }
            let top = if self.page == Page::Play { 44. } else { 92. };
            let area = Rect::from_min_max(pos2(left, top), pos2(r.max.x - 32., r.max.y - 44.));
            // a page arrives: fades in and settles 8 px up (200 ms, ease-out); at once when
            // Windows' animations are off
            let t = appear(ctx, egui::Id::new(("page", self.page)), ARRIVE);
            let area = area.translate(vec2(0., 8. * (1. - t)));
            ui.scope(|ui| {
            ui.set_opacity(t);
            match self.page {
                Page::Play => self.play_page(ui, area),
                Page::Pc => scrolled(self, ui, area, "pc", |me, ui, w| me.pc_page(ui, w)),
                Page::Gfx => scrolled(self, ui, area, "gfx", |me, ui, w| me.gfx_page(ui, w)),
                Page::Checks => scrolled(self, ui, area, "checks", |me, ui, w| me.checks_page(ui, w)),
                Page::Prep => scrolled(self, ui, area, "prep", |me, ui, w| me.prep_page(ui, w)),
                Page::Saves => scrolled(self, ui, area, "saves", |me, ui, w| me.saves_page(ui, w)),
                Page::Logs => scrolled(self, ui, area, "logs", |me, ui, w| me.logs_page(ui, w)),
                Page::Settings => scrolled(self, ui, area, "settings", |me, ui, w| me.settings_page(ui, w)),
                Page::Keys => scrolled(self, ui, area, "keys", |me, ui, w| me.keys_page(ui, w)),
                Page::Advanced => scrolled(self, ui, area, "advanced", |me, ui, w| me.advanced_page(ui, w)),
                Page::Ai => scrolled(self, ui, area, "ai", |me, ui, w| me.ai_page(ui, w)),
                Page::Pad => scrolled(self, ui, area, "pad", |me, ui, w| me.pad_page(ui, w)),
                Page::Setup => scrolled(self, ui, area, "setup", |me, ui, w| me.setup_page(ui, w)),
                Page::About => scrolled(self, ui, area, "about", |me, ui, w| me.about_page(ui, w)),
                Page::Wizard => self.wizard_page(ui, area),
            }
            });
            self.status_bar(ui, Rect::from_min_max(pos2(left, r.max.y - 34.), pos2(r.max.x - 40., r.max.y - 10.)));
            self.toast(ui, r);
            self.resize_grips(ui, r);
            ui.painter().rect_stroke(r, 0., Stroke::new(1.0_f32, white(0.10)), egui::StrokeKind::Inside);
        });
        self.draw_modal(ctx);
    }

    /// The flat content surface, and over its top a band of the blurred art that fades into it
    /// (taller on Jogar, where it sits behind the hero).
    fn backdrop(&self, ui: &mut Ui, r: Rect, x0: f32) {
        let p = ui.painter().clone();
        p.rect_filled(r, 0., SURFACE);
        let tall = self.page == Page::Play;
        let band = Rect::from_min_max(pos2(x0, r.min.y), pos2(r.max.x, r.min.y + if tall { (r.height() * 0.62).clamp(380., 520.) } else { 230. }));
        if let Some(tex) = &self.art.backdrop {
            cover(ui, tex, band, 0., if tall { Color32::WHITE } else { Color32::from_gray(150) });
        }
        // a faint pink wash (the art's own colour), into the surface at the bottom, a little
        // darker at the top behind the window controls
        glass::ramp(&p, band, 0., fade(ACCENT_A, if tall { 0.10 } else { 0.06 }), 0.8);
        glass::ramp(&p, band, 0., SURFACE, -0.85);
        glass::ramp(&p, band, 0., black(0.25), 0.35);
    }

    /// Resize handles on the right and bottom edges and the corner (the window has no frame).
    fn resize_grips(&self, ui: &mut Ui, r: Rect) {
        use egui::{CursorIcon, ResizeDirection, ViewportCommand};
        if ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        for (rect, dir, cursor, id) in [
            (Rect::from_min_max(pos2(r.max.x - 18., r.max.y - 18.), r.max), ResizeDirection::SouthEast, CursorIcon::ResizeNwSe, "rz-se"),
            (Rect::from_min_max(pos2(r.max.x - 5., 60.), pos2(r.max.x, r.max.y - 18.)), ResizeDirection::East, CursorIcon::ResizeHorizontal, "rz-e"),
            (Rect::from_min_max(pos2(260., r.max.y - 5.), pos2(r.max.x - 18., r.max.y)), ResizeDirection::South, CursorIcon::ResizeVertical, "rz-s"),
        ] {
            let resp = ui.interact(rect, ui.id().with(id), Sense::drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(cursor);
            }
            if resp.drag_started() {
                ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(dir));
            }
        }
        let p = ui.painter();
        for k in 0..3 {
            let o = 5. + 4. * k as f32;
            p.line_segment([pos2(r.max.x - o, r.max.y - 3.), pos2(r.max.x - 3., r.max.y - o)], Stroke::new(1.0_f32, white(0.22)));
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, side: Rect, compact: bool) {
        let p = ui.painter().clone();
        p.rect_filled(side, 0., BG);
        p.line_segment([pos2(side.max.x - 0.5, side.min.y), pos2(side.max.x - 0.5, side.max.y)], Stroke::new(1.0_f32, white(0.07)));
        let head = side.min + vec2(if compact { (side.width() - 36.) / 2. } else { 18. }, 18.);
        if let Some(logo) = &self.art.logo {
            let lr = Rect::from_min_size(head, vec2(36., 36.));
            egui::Image::new((logo.id(), lr.size())).corner_radius(RADIUS_MD).paint_at(ui, lr);
            glass::rim(&p, lr, RADIUS_MD, Color32::WHITE, 0.25);
        }
        if !compact {
            p.text(pos2(head.x + 48., head.y + 10.), Align2::LEFT_CENTER, "Project Alpha", font(15.5, "bold"), TEXT);
            p.text(pos2(head.x + 48., head.y + 27.), Align2::LEFT_CENTER, format!("Launcher {}", app::VERSION), font(11.5, "regular"), TEXT_FAINT);
        }
        let bad = self.hw.is_some() && crate::checks::worst(&self.checks()) == Level::Bad;
        let setup_warn = self.hw.is_some() && self.gpu_needs().iter().any(|n| n.required && !n.present);
        let mut entries = vec![(Page::Play, Icon::Play, t!("Jogar", "Play"), false), (Page::Pc, Icon::Server, t!("Seu PC", "Your PC"), false), (Page::Gfx, Icon::Display, t!("Gráficos", "Graphics"), false), (Page::Setup, Icon::Folder, t!("Instalação", "Setup"), setup_warn), (Page::Checks, Icon::Shield, t!("Verificação", "Checks"), bad)];
        if !self.prep_commands().is_empty() {
            entries.push((Page::Prep, Icon::Download, t!("Shaders e pipelines", "Shaders and pipelines"), false));
        }
        entries.push((Page::Keys, Icon::Keyboard, t!("Teclado e mouse", "Keyboard and mouse"), false));
        entries.push((Page::Pad, Icon::Gamepad, t!("Controle", "Controller"), false));
        entries.push((Page::Ai, Icon::Sparkle, t!("Configurar com IA", "Set up with AI"), false));
        entries.push((Page::Saves, Icon::History, "Saves", false));
        entries.push((Page::Logs, Icon::News, t!("Logs e histórico", "Logs and history"), false));
        let bottom = [(Page::Advanced, Icon::Mods, t!("Avançado", "Advanced")), (Page::Settings, Icon::Gear, t!("Configurações", "Settings")), (Page::About, Icon::Info, t!("Sobre", "About"))];
        // the items share the height there is (a short window packs them closer)
        let top = side.min.y + 76.;
        let room = side.height() - 76. - 14.;
        let step = (room / (entries.len() + bottom.len()) as f32 - 0.5).clamp(34., 42.);
        let ih = step - 4.;
        let item = |k: f32| Rect::from_min_size(pos2(side.min.x + 10., top + step * k), vec2(side.width() - 20., ih));
        for (k, (page, icon, label, warn)) in entries.into_iter().enumerate() {
            let selected = self.page == page;
            if nav_item(ui, item(k as f32), ("nav", k), icon, label, compact, selected, warn && !selected) {
                self.page = page;
            }
        }
        let n = bottom.len();
        // a hairline above the bottom group
        let rule_y = side.max.y - 14. - ih - step * (n - 1) as f32 - 8.;
        p.line_segment([pos2(side.min.x + 18., rule_y), pos2(side.max.x - 18., rule_y)], Stroke::new(1.0_f32, white(0.06)));
        for (k, (page, icon, label)) in bottom.into_iter().enumerate() {
            let rect = Rect::from_min_size(pos2(side.min.x + 10., side.max.y - 14. - ih - step * (n - 1 - k) as f32), vec2(side.width() - 20., ih));
            if nav_item(ui, rect, ("nav-b", k), icon, label, compact, self.page == page, false) {
                self.page = page;
            }
        }
    }

    /// Window controls, Discord and GitHub, and the state chips, right to left. Returns the x
    /// the title must stay left of.
    fn top_bar(&mut self, ui: &mut Ui, r: Rect) -> f32 {
        let ctx = ui.ctx().clone();
        // Windows-style controls in the very corner
        let wb = |k: f32| Rect::from_min_size(pos2(r.max.x - 46. * (k + 1.), r.min.y), vec2(46., 32.));
        if window_button(ui, wb(0.), "win-close", Icon::Close, true, t!("Fechar (o jogo continua aberto)", "Close (the game keeps running)")) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if window_button(ui, wb(1.), "win-min", Icon::Minimize, false, t!("Minimizar", "Minimize")) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        // the title row: Discord, GitHub and the state chips, right to left
        let cy = 54.;
        let mut right = r.max.x - 32.;
        let b = |right: f32, d: f32| Rect::from_min_size(pos2(right - d, cy - d / 2.), vec2(d, d));
        if glass::brand_button(ui, b(right, 36.), "top-gh", Brand::GitHub, "GitHub") {
            paths::open_url(app::GITHUB_URL);
        }
        right -= 44.;
        if glass::brand_button(ui, b(right, 36.), "top-dc", Brand::Discord, "Discord") {
            paths::open_url(app::DISCORD_URL);
        }
        right -= 36. + 14.;
        let mut chip_button = |ui: &mut Ui, label: String, tone: Color32, id: &str| -> bool {
            // measured in the font it is drawn in: dot at 15, text from 26, 14 to the right edge
            let w = text_width(ui, &label, font(12.5, "semibold")) + 26. + 14.;
            let rect = Rect::from_min_size(pos2(right - w, cy - 16.), vec2(w, 32.));
            right -= w + 8.;
            let hit = ui.interact(rect, ui.id().with(id), Sense::click());
            let h = ui.ctx().animate_bool_with_time(ui.id().with((id, "h")), hit.hovered(), QUICK);
            let p = ui.painter().clone();
            p.rect_filled(rect, RADIUS_BTN, Color32::from_rgba_premultiplied(0x10, 0x0d, 0x12, 0xa0));
            p.rect_filled(rect, RADIUS_BTN, fade(tone, 0.12 + 0.06 * h));
            glass::rim(&p, rect, RADIUS_BTN, tone, 0.5 + 0.3 * h);
            dot(&p, pos2(rect.min.x + 15., rect.center().y), tone);
            p.text(pos2(rect.min.x + 26., rect.center().y), Align2::LEFT_CENTER, label, font(12.5, "semibold"), TEXT);
            hand(ui, &hit);
            hit.clicked()
        };
        if let Some(run) = &self.running {
            let fps = self.live_fps.map(|f| format!(" · {f:.1} FPS")).unwrap_or_default();
            if chip_button(ui, tf!("Jogando {}{fps}", "Playing {}{fps}", history::duration(run.started.elapsed().as_secs())), SUCCESS, "pill-run") {
                self.page = Page::Play;
            }
        }
        // updates: the release zip -> a newer launcher (opens its page); from source -> the
        // commits this repository lacks (Instalação, where "Atualizar código-fonte" is)
        if let Some(Ok(info)) = self.update.clone() {
            if let Some((tag, url)) = &info.release {
                if chip_button(ui, tf!("Atualizar launcher · {tag}", "Update the launcher · {tag}"), ACCENT, "pill-upd") {
                    paths::open_url(url);
                }
            }
            if let Some(n) = info.commits_ahead.filter(|n| *n > 0) {
                if chip_button(ui, tf!("Atualizar código · {n} commit(s)", "Update the code · {n} commit(s)"), ACCENT, "pill-upd-src") {
                    self.use_source = true;
                    self.page = Page::Setup;
                }
            }
        }
        if let Some(j) = &self.job {
            // a preparation shows what is left once it knows; other tasks their elapsed time
            let left = (j.kind == crate::jobs::Kind::Prep).then(|| self.prep.remaining(std::time::Instant::now())).flatten();
            let label = match left {
                Some(d) => format!("{} · {}", j.kind.label(), crate::prep::eta_short(d)),
                None => format!("{} · {}", j.kind.label(), history::duration(j.started.elapsed().as_secs())),
            };
            let page = if j.kind == crate::jobs::Kind::Prep { Page::Prep } else { Page::Checks };
            if chip_button(ui, label, WARNING, "pill-job") {
                self.page = page;
            }
        }
        right
    }

    fn status_bar(&mut self, ui: &mut Ui, bar: Rect) {
        let (text, level) = self.status.clone();
        let (shown, color, dotc) = if text.is_empty() {
            ((if self.detecting { t!("Lendo o hardware...", "Reading the hardware...") } else { t!("Pronto.", "Ready.") }).to_string(), TEXT_FAINT, None)
        } else {
            (text, TEXT_MUTED, Some(level_color(level)))
        };
        // a quiet line at the foot of the content, no box
        let f = font(12.5, "regular");
        let shown = fit(ui, &shown, f.clone(), bar.width() - 40.);
        let p = ui.painter().clone();
        let mut x = bar.min.x;
        if let Some(c) = dotc {
            p.circle_filled(pos2(x + 4., bar.center().y), 3.5, c);
            x += 14.;
        }
        p.text(pos2(x, bar.center().y), Align2::LEFT_CENTER, shown, f, color);
    }

    // ------------------------------------------------------------------ play

    fn play_page(&mut self, ui: &mut Ui, area: Rect) {
        let p = ui.painter().clone();
        // the hero, over the art band: the cover, a status line, the game's name, then PLAY
        let size = if area.height() < 560. { 88. } else { 112. };
        let top = area.min.y + if area.height() < 560. { 30. } else { 64. };
        let cov = Rect::from_min_size(pos2(area.min.x, top), vec2(size, size));
        p.add(egui::epaint::Shadow { offset: [0, 10], blur: 28, spread: 0, color: black(0.45) }.as_shape(cov, RADIUS_CARD + 4.));
        if let Some(tex) = self.art.cover.clone() {
            cover(ui, &tex, cov, RADIUS_CARD + 4., Color32::WHITE);
        }
        glass::rim(&p, cov, RADIUS_CARD + 4., Color32::WHITE, 0.30);

        let checks = self.checks();
        let worst = crate::checks::worst(&checks);
        let (state, head, sub, color) = if let Some(run) = &self.running {
            let fps = self.live_fps.map(|f| format!(" · {f:.1} fps")).unwrap_or_default();
            (t!("Rodando", "Running"), t!("Jogo rodando", "Game running").to_string(), format!("pid {} · {} · {}{fps}", run.pid, history::duration(run.started.elapsed().as_secs()), run.setup), SUCCESS)
        } else if self.hw.is_none() {
            (t!("Lendo", "Reading"), t!("Lendo o hardware...", "Reading the hardware...").to_string(), t!("Um instante.", "One moment.").to_string(), TEXT_MUTED)
        } else if worst == Level::Bad {
            let n = checks.iter().filter(|c| c.level == Level::Bad).count();
            (t!("Bloqueado", "Blocked"), tf!("{n} item(ns) impedem o jogo", "{n} item(s) stop the game"), t!("Veja a Verificação para corrigir.", "See Checks to fix them.").to_string(), DANGER)
        } else {
            let summary = tf!("{}, DLSS {}, geração de quadros {}", "{}, DLSS {}, frame generation {}", config::label(&CONSOLES, &self.cfg.console), config::label(&DLSS, &self.cfg.dlss), config::label(&FRAMEGEN, &self.cfg.framegen));
            (if worst == Level::Warn { t!("Com avisos", "With warnings") } else { t!("Pronto", "Ready") }, t!("Pronto para jogar", "Ready to play").to_string(), summary, if worst == Level::Warn { WARNING } else { SUCCESS })
        };
        let x = cov.max.x + 24.;
        let text_w = area.max.x - x - 8.;
        let chip = glass::chip(&p, pos2(x, cov.min.y + size * 0.24), state, Some(color));
        let hf = font(14., "semibold");
        p.text(pos2(chip.max.x + 10., chip.center().y), Align2::LEFT_CENTER, fit(ui, &head, hf.clone(), area.max.x - chip.max.x - 18.), hf, mix(TEXT_MUTED, TEXT, 0.4));
        let tf = font(if size < 100. { 40. } else { 50. }, "black");
        spaced(&p, pos2(x - 2., cov.min.y + size * 0.66), Align2::LEFT_CENTER, &fit(ui, "Project Alpha", tf.clone(), text_w), tf, TEXT, -1.0);

        // the one primary action, with two quiet square buttons beside it
        let row = cov.max.y + 22.;
        let play = Rect::from_min_size(pos2(area.min.x, row), vec2(200., 50.));
        let label = if self.running.is_some() { t!("Rodando", "Running") } else { t!("Jogar", "Play") };
        let can = self.running.is_none() && self.hw.is_some();
        if button_font(ui, play, "play", label, Kind::Primary, can, Some(Icon::Play), font(17., "bold"), 0.2) {
            self.play(ui.ctx());
        }
        let sq = |k: f32| Rect::from_min_size(pos2(play.max.x + 10. + 60. * k, row), vec2(50., 50.));
        let game_dir = self.cfg.game_dir.clone();
        if icon_button(ui, sq(0.), "play-folder", Icon::Folder, false, t!("Abrir a pasta do jogo", "Open the game folder")) && !game_dir.is_empty() {
            paths::open_folder(std::path::Path::new(&game_dir));
        }
        if icon_button(ui, sq(1.), "play-pc", Icon::Gear, false, t!("Configurações do jogo (Seu PC)", "Game settings (Your PC)")) {
            self.page = Page::Pc;
        }
        let sf = font(13.5, "regular");
        p.text(pos2(area.min.x, play.max.y + 22.), Align2::LEFT_CENTER, fit(ui, &sub, sf.clone(), area.width()), sf, TEXT_MUTED);

        // the tabs under the hero, then the chosen tab's content
        let strip = Rect::from_min_max(pos2(area.min.x, play.max.y + 40.), pos2(area.max.x, play.max.y + 80.));
        let names = [t!("Visão geral", "Overview"), t!("Seu PC", "Your PC"), t!("Histórico", "History")];
        if let Some(k) = tabs(ui, strip, "play-tabs", &names, self.play_tab.min(2)) {
            self.play_tab = k;
        }
        let below = Rect::from_min_max(pos2(area.min.x, strip.max.y + 14.), area.max);
        match self.play_tab {
            1 => scrolled(self, ui, below, "play-pc", |me, ui, w| me.play_pc(ui, w)),
            2 => scrolled(self, ui, below, "play-history", |me, ui, w| me.play_history(ui, w)),
            _ => scrolled(self, ui, below, "play-rows", |me, ui, w| me.play_rows(ui, w, &checks)),
        }
    }

    /// Jogar > Seu PC: what was read, how the install stands, and the way to change it all.
    fn play_pc(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1000.);
        let r = heading(ui, w, t!("Hardware", "Hardware"));
        if button(ui, Rect::from_min_size(pos2(r.max.x - 196., r.center().y - 18.), vec2(196., 36.)), "play-pc-open", t!("Mudar configurações", "Change settings"), Kind::Secondary, true, Some(Icon::Gear)) {
            self.page = Page::Pc;
        }
        self.hardware_summary(ui, w, false);
        ui.add_space(2.);
        heading(ui, w, t!("Instalação", "Setup"));
        self.summary_card(ui, w);
    }

    /// Jogar > Histórico: every session kept, or a word on what will show here.
    fn play_history(&mut self, ui: &mut Ui, w: f32) {
        if self.history.is_empty() {
            para(ui, w.min(720.), t!("Nenhuma sessão ainda. Depois que você jogar, cada sessão aparece aqui com a duração, o FPS médio e o motivo de ter terminado.", "No sessions yet. Once you play, each session shows up here with its length, the average FPS and why it ended."), 14., TEXT_MUTED);
            return;
        }
        self.history_table(ui, w, history::KEEP, false);
    }

    fn play_rows(&mut self, ui: &mut Ui, w: f32, checks: &[Check]) {
        self.ai_auto_card(ui, w);
        let rh = 68.;
        if let Some(Ok(info)) = self.update.clone() {
            if let Some((tag, url)) = &info.release {
                let r = take(ui, w, rh);
                let title = tf!("Nova versão do launcher: {tag}", "New launcher version: {tag}");
                let meta = t!("Baixe o zip novo e extraia por cima desta pasta (configurações e saves ficam). Depois, prepare os shaders de novo.", "Download the new zip and extract it over this folder (settings and saves stay). Then prepare the shaders again.");
                if section_row(ui, r, "row-upd", Icon::Download, &title, meta, Status { text: t!("Baixar", "Download"), color: Some(ACCENT) }, true) {
                    paths::open_url(url);
                }
            }
            if let Some(n) = info.commits_ahead.filter(|n| *n > 0) {
                let r = take(ui, w, rh);
                let title = tf!("Código novo no GitHub: {n} commit(s)", "New code on GitHub: {n} commit(s)");
                let meta = tf!("O branch {} tem mudanças que este repositório não tem. Em Instalação, \"Atualizar código-fonte\" baixa e compila.", "Branch {} has changes this repository lacks. In Setup, \"Update the source\" pulls and builds.", info.branch);
                if section_row(ui, r, "row-upd-src", Icon::Refresh, &title, &meta, Status { text: t!("Atualizar", "Update"), color: Some(ACCENT) }, true) {
                    self.use_source = true;
                    self.page = Page::Setup;
                }
            }
        }
        if let Some(j) = &self.job {
            let r = take(ui, w, rh);
            let prep_text = (j.kind == crate::jobs::Kind::Prep).then(|| self.prep.text(std::time::Instant::now())).flatten();
            let last = prep_text.unwrap_or_else(|| self.job_log.back().cloned().unwrap_or_default());
            let title = format!("{} · {}", j.title, history::duration(j.started.elapsed().as_secs()));
            let page = if j.kind == crate::jobs::Kind::Prep { Page::Prep } else { Page::Checks };
            if section_row(ui, r, "row-job", Icon::Refresh, &title, &last, Status { text: t!("Ver saída", "See output"), color: Some(WARNING) }, true) {
                self.page = page;
            }
        }
        // what PLAY depends on: one list on one surface (not a grid of identical cards)
        let lh = 58.;
        let list = take(ui, w, lh * 4.);
        glass::paint(ui.painter(), list, RADIUS_CARD, &Style::CARD);
        for k in 1..4 {
            let y = list.min.y + lh * k as f32;
            ui.painter().line_segment([pos2(list.min.x + 58., y), pos2(list.max.x - 16., y)], Stroke::new(1.0_f32, white(0.07)));
        }
        let line = |k: usize| Rect::from_min_size(pos2(list.min.x, list.min.y + lh * k as f32), vec2(w, lh));
        let game_ok = paths::valid_game(std::path::Path::new(&self.cfg.game_dir));
        let game_meta = if self.cfg.game_dir.is_empty() { tf!("Escolha a pasta com {}", "Choose the folder with {}", paths::GAME_EXE) } else { self.cfg.game_dir.clone() };
        let st = if game_ok { Status { text: t!("Pronto", "Ready"), color: Some(SUCCESS) } } else { Status { text: t!("Falta", "Missing"), color: Some(DANGER) } };
        if list_row(ui, line(0), "row-game", Icon::Folder, t!("Jogo", "Game"), &game_meta, st) {
            self.page = Page::Settings;
        }
        let portable = self.install.as_ref().is_some_and(|i| i.portable());
        let exe_meta = match (&self.runtime_version, self.exe()) {
            (Some(v), _) if portable => v.clone(),
            (_, Some(e)) => e.display().to_string(),
            _ => t!("victory.exe não encontrado", "victory.exe not found").into(),
        };
        let st = match (self.exe_present(), portable) {
            (true, true) => Status { text: t!("Incluído na versão", "Included in the release"), color: Some(SUCCESS) },
            (true, false) => Status { text: t!("Compilado", "Built"), color: Some(SUCCESS) },
            _ => Status { text: t!("Falta", "Missing"), color: Some(DANGER) },
        };
        let exe_title = if portable { "victory.exe".to_string() } else { format!("victory.exe ({})", self.cfg.build) };
        if list_row(ui, line(1), "row-exe", Icon::Server, &exe_title, &exe_meta, st) {
            self.page = Page::Checks;
        }
        let recommended = self.rec.as_ref().is_some_and(|r| self.cfg.is_recommended(r));
        let set_meta = format!(
            "{} · DLSS {} · FG {} · mip {}{}{}",
            self.cfg.console,
            config::label(&DLSS, &self.cfg.dlss),
            config::label(&FRAMEGEN, &self.cfg.framegen),
            config::label(&MIP_DROP, &self.cfg.mip_drop),
            if self.cfg.ray_tracing { " · RT" } else { "" },
            if self.cfg.mnk { t!(" · teclado e mouse", " · keyboard and mouse") } else { "" }
        );
        let st = if recommended { Status { text: t!("Recomendado", "Recommended"), color: Some(SUCCESS) } } else { Status { text: t!("Alterado", "Changed"), color: Some(WARNING) } };
        if list_row(ui, line(2), "row-set", Icon::Gear, t!("Configuração", "Settings"), &set_meta, st) {
            self.page = Page::Pc;
        }
        let bad = checks.iter().filter(|c| c.level == Level::Bad).count();
        let warn = checks.iter().filter(|c| c.level == Level::Warn).count();
        let (txt, col) = if bad > 0 { (tf!("{bad} problema(s)", "{bad} problem(s)"), DANGER) } else if warn > 0 { (tf!("{warn} aviso(s)", "{warn} warning(s)"), WARNING) } else { (t!("Tudo certo", "All good").to_string(), SUCCESS) };
        let meta = checks.iter().filter(|c| c.level != Level::Ok).map(|c| c.title.clone()).collect::<Vec<_>>().join(", ");
        let meta = if meta.is_empty() { t!("Jogo, build, DLSS, RAM, paginação", "Game, build, DLSS, RAM, page file").to_string() } else { meta };
        if list_row(ui, line(3), "row-checks", Icon::Shield, t!("Verificação", "Checks"), &meta, Status { text: &txt, color: Some(col) }) {
            self.page = Page::Checks;
        }
        if let Some(last) = self.history.first().cloned() {
            ui.add_space(2.);
            heading(ui, w, t!("Última sessão", "Last session"));
            let col = if last.reason.is_normal() { SUCCESS } else if last.reason.kind == "suspended" { WARNING } else { DANGER };
            glass_card(ui, w, |ui, iw| {
                let r = take(ui, iw, 26.);
                let p = ui.painter().clone();
                dot(&p, pos2(r.min.x + 5., r.center().y), col);
                let fps = last.fps.map(|f| tf!(" · média {:.1} fps (mín {:.0}, máx {:.0})", " · average {:.1} fps (min {:.0}, max {:.0})", f.average, f.min, f.max)).unwrap_or_default();
                let meta = format!("{} · {}{fps}", last.started, history::duration(last.seconds));
                let mf = font(12.5, "regular");
                let mw = text_width(ui, &meta, mf.clone()).min(iw * 0.55);
                p.text(pos2(r.max.x, r.center().y), Align2::RIGHT_CENTER, fit(ui, &meta, mf.clone(), mw), mf, TEXT_MUTED);
                let tf = font(16., "semibold");
                p.text(pos2(r.min.x + 20., r.center().y), Align2::LEFT_CENTER, fit(ui, &crate::exitreason::title(&last.reason), tf.clone(), iw - mw - 40.), tf, TEXT);
                ui.add_space(-6.);
                para(ui, iw, &app::reason_body(&last.reason), 13., TEXT_MUTED);
            });
            // the rest of the sessions are in the Histórico tab
            if self.history.len() > 1 {
                let r = take(ui, w, 20.);
                if link(ui, pos2(r.min.x + 4., r.center().y), Align2::LEFT_CENTER, "play-more-history", &tf!("Ver as {} sessões no Histórico", "See all {} sessions in History", self.history.len())) {
                    self.play_tab = 2;
                }
            }
        }
    }

    fn history_table(&mut self, ui: &mut Ui, w: f32, n: usize, with_heading: bool) {
        if self.history.is_empty() {
            return;
        }
        if with_heading {
            heading(ui, w, t!("Histórico", "History"));
        }
        let rows = self.history.len().min(n);
        let history = self.history.clone();
        glass_card(ui, w, |ui, iw| {
            let r = take(ui, iw, 30. * rows as f32 + 26.);
            let p = ui.painter().clone();
            let wide = iw > 700.;
            let cols = if wide {
                vec![r.min.x, r.min.x + 128., r.min.x + 214., r.min.x + 300., r.min.x + 0.62 * iw]
            } else {
                vec![r.min.x, r.min.x + 118., r.min.x + 196., r.min.x + 270., r.max.x + 1.]
            };
            let labels = [t!("Quando", "When"), t!("Duração", "Duration"), t!("Média", "Average"), t!("Motivo", "Reason"), t!("Configuração", "Settings")];
            for (x, t) in cols.iter().zip(labels) {
                if *x < r.max.x {
                    p.text(pos2(*x, r.min.y + 9.), Align2::LEFT_CENTER, t, font(12., "semibold"), TEXT_FAINT);
                }
            }
            for (k, h) in history.iter().take(rows).enumerate() {
                let y = r.min.y + 26. + 30. * k as f32 + 15.;
                p.line_segment([pos2(r.min.x, y - 15.), pos2(r.max.x, y - 15.)], Stroke::new(1.0_f32, white(0.08)));
                let col = match h.reason.kind.as_str() {
                    "closed" | "menu_restart" => SUCCESS,
                    "suspended" => WARNING,
                    _ => DANGER,
                };
                let f = font(13., "regular");
                p.text(pos2(cols[0], y), Align2::LEFT_CENTER, &h.started, f.clone(), TEXT_MUTED);
                p.text(pos2(cols[1], y), Align2::LEFT_CENTER, history::duration(h.seconds), f.clone(), TEXT_MUTED);
                let fps = h.fps.map(|f| format!("{:.1} fps", f.average)).unwrap_or_else(|| "—".into());
                p.text(pos2(cols[2], y), Align2::LEFT_CENTER, fps, f.clone(), TEXT_MUTED);
                p.circle_filled(pos2(cols[3] + 4., y), 3.5, col);
                let reason_w = cols[4].min(r.max.x) - cols[3] - 24.;
                p.text(pos2(cols[3] + 14., y), Align2::LEFT_CENTER, fit(ui, &crate::exitreason::title(&h.reason), f.clone(), reason_w), f.clone(), TEXT);
                if cols[4] < r.max.x {
                    p.text(pos2(cols[4], y), Align2::LEFT_CENTER, fit(ui, &h.setup, f.clone(), r.max.x - cols[4]), f, TEXT_FAINT);
                }
            }
        });
    }

    // ------------------------------------------------------------------ your PC

    fn kv(ui: &mut Ui, w: f32, key: &str, value: &str, color: Color32) {
        let kw = (w * 0.3).clamp(150., 220.);
        let vw = w - kw;
        let h = text_height(ui, value, 13.5, vw).max(20.);
        let r = take(ui, w, h);
        let p = ui.painter();
        p.text(pos2(r.min.x, r.min.y + 10.), Align2::LEFT_CENTER, key, font(13., "semibold"), TEXT_MUTED);
        para_at(p, pos2(r.min.x + kw, r.min.y + 1.), vw, value, 13.5, color);
    }

    pub(crate) fn hardware_summary(&mut self, ui: &mut Ui, w: f32, full: bool) {
        let Some(hw) = self.hw.clone() else {
            glass_card(ui, w, |ui, iw| para(ui, iw, t!("Lendo o hardware...", "Reading the hardware..."), 13.5, TEXT_MUTED));
            return;
        };
        glass_card(ui, w, |ui, w| {
            ui.spacing_mut().item_spacing.y = 10.;
            let g = &hw.gpu;
            let rtx = if g.rtx_generation > 0 { tf!(" · geração RTX {}", " · RTX generation {}", g.rtx_generation) } else { String::new() };
            Self::kv(ui, w, "GPU", &format!("{} ({}){rtx}", g.name, if g.vendor.is_empty() { "?" } else { &g.vendor }), TEXT);
            Self::kv(ui, w, t!("Memória de vídeo", "Video memory"), &tf!("{:.1} GB (classe {} GB) · {}", "{:.1} GB ({} GB class) · {}", g.vram_gb, g.vram_class_gb, g.vram_source), TEXT);
            Self::kv(ui, w, "RAM", &tf!("{:.1} GB (classe {} GB) · {:.1} GB livres agora", "{:.1} GB ({} GB class) · {:.1} GB free now", hw.ram.total_gb, hw.ram.class_gb, hw.ram.free_gb), if hw.ram.free_gb < 6. { WARNING } else { TEXT });
            Self::kv(ui, w, t!("Arquivo de paginação", "Page file"), &format!("{:.1} GB{}", hw.pagefile.total_gb, if hw.pagefile.system_managed == Some(true) { t!(" (gerenciado pelo sistema)", " (system managed)") } else { "" }), if hw.pagefile.total_gb < 16. { WARNING } else { TEXT });
            Self::kv(ui, w, "HAGS", if hw.hags { t!("ligado", "on") } else { t!("desligado (geração de quadros indisponível)", "off (frame generation unavailable)") }, if hw.hags { TEXT } else { WARNING });
            if full {
                Self::kv(ui, w, "Driver", if g.driver.is_empty() { "?" } else { &g.driver }, TEXT);
                Self::kv(ui, w, "Resizable BAR", &format!("{}{}", match hw.resizable_bar.as_str() { "ligado" => t!("ligado", "on"), "desligado" => t!("desligado", "off"), _ => t!("desconhecido", "unknown") }, if hw.bar1_mb > 0 { format!(" (BAR1 {} MiB)", hw.bar1_mb) } else { String::new() }), TEXT);
                let avx = match hw.cpu.avx2 {
                    Some(true) => "AVX2",
                    Some(false) => t!("sem AVX2", "no AVX2"),
                    None => "AVX2 ?",
                };
                Self::kv(ui, w, "CPU", &tf!("{} · {} núcleos / {} threads · {avx}", "{} · {} cores / {} threads · {avx}", hw.cpu.name, hw.cpu.cores, hw.cpu.logical), if hw.cpu.avx2 == Some(false) { DANGER } else { TEXT });
                Self::kv(ui, w, "Windows", &format!("{} {} (build {})", hw.windows.product, hw.windows.version, hw.windows.build), TEXT);
                if !g.others.is_empty() {
                    Self::kv(ui, w, t!("Outros adaptadores", "Other adapters"), &g.others.join(", "), TEXT_MUTED);
                }
                let apps: Vec<String> = hw.heavy_apps.iter().map(|a| format!("{} ~{} MB", a.name, a.ram_mb)).collect();
                Self::kv(ui, w, t!("Apps pesados abertos", "Heavy apps open"), &if apps.is_empty() { t!("nenhum", "none").to_string() } else { apps.join(", ") }, if apps.is_empty() { TEXT } else { WARNING });
            }
        });
    }

    /// Seu PC > Arquivo de paginação: what there is now, what Windows will use after a restart,
    /// and a drive and size to set (as administrator).
    fn pagefile_card(&mut self, ui: &mut Ui, w: f32) {
        use crate::pagefile::{self, Choice, SIZES};
        heading(ui, w, t!("Arquivo de paginação", "Page file"));
        let drives = pagefile::drives();
        let configured = pagefile::configured();
        if self.pf_drive.is_empty() || !drives.iter().any(|d| d.letter.eq_ignore_ascii_case(&self.pf_drive)) {
            // where the page file is set now, else the drive with the most room
            let now = configured.first().and_then(|l| l.get(..2)).filter(|d| !d.starts_with('?')).map(str::to_uppercase);
            self.pf_drive = now.filter(|n| drives.iter().any(|d| d.letter.eq_ignore_ascii_case(n))).or_else(|| drives.iter().max_by(|a, b| a.free_gb.total_cmp(&b.free_gb)).map(|d| d.letter.clone())).unwrap_or_else(|| "C:".into());
        }
        if self.pf_gb == 0 {
            self.pf_gb = 32;
        }
        let total = self.hw.as_ref().map(|h| h.pagefile.total_gb);
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 12.;
            let after = if configured.is_empty() { t!("nenhum", "none").to_string() } else { configured.iter().map(|l| pagefile::describe(l)).collect::<Vec<_>>().join(", ") };
            let now = total.map(|t| tf!("{t:.1} GB em uso agora", "{t:.1} GB in use now")).unwrap_or_default();
            para(ui, iw, &tf!("{now} · configurado: {after}", "{now} · set: {after}"), 13.5, if total.is_some_and(|t| t < 16.) { WARNING } else { TEXT });
            para(ui, iw, t!("Com 16 GB de RAM o jogo precisa de um arquivo de paginação de pelo menos 16 GB, senão pode fechar por falta de memória. Se o disco do Windows estiver cheio, coloque-o em outro disco (de preferência um SSD).", "With 16 GB of RAM the game needs a page file of at least 16 GB, or it may close for lack of memory. If the Windows drive is full, put it on another drive (an SSD, ideally)."), 13., TEXT_MUTED);
            let r = take(ui, iw, 36.);
            ui.painter().text(pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, t!("Disco", "Drive"), font(14., "semibold"), TEXT);
            let labels: Vec<String> = drives.iter().map(|d| tf!("{} · {:.0} GB livres", "{} · {:.0} GB free", d.letter, d.free_gb)).collect();
            let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
            let sel = drives.iter().position(|d| d.letter.eq_ignore_ascii_case(&self.pf_drive));
            let seg_w = (iw - 110.).min(170. * drives.len().max(1) as f32);
            if let Some(k) = segmented(ui, Rect::from_min_size(pos2(r.max.x - seg_w, r.min.y), vec2(seg_w, 36.)), "pf-drive", &label_refs, sel, !self.pf_busy) {
                self.pf_drive = drives[k].letter.clone();
            }
            let r = take(ui, iw, 36.);
            ui.painter().text(pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, t!("Tamanho", "Size"), font(14., "semibold"), TEXT);
            let sizes: Vec<String> = SIZES.iter().map(|g| format!("{g} GB")).collect();
            let size_refs: Vec<&str> = sizes.iter().map(String::as_str).collect();
            let seg_w = (iw - 110.).min(400.);
            if let Some(k) = segmented(ui, Rect::from_min_size(pos2(r.max.x - seg_w, r.min.y), vec2(seg_w, 36.)), "pf-size", &size_refs, SIZES.iter().position(|g| *g == self.pf_gb), !self.pf_busy) {
                self.pf_gb = SIZES[k];
            }
            // room for it on that drive (the page file there now counts as room)
            let free = drives.iter().find(|d| d.letter.eq_ignore_ascii_case(&self.pf_drive)).map(|d| d.free_gb).unwrap_or(0.);
            let there_now = configured.iter().any(|l| l.to_uppercase().starts_with(&self.pf_drive.to_uppercase()));
            let fits = there_now || free >= self.pf_gb as f64 * 1.074 + 2.;
            if !fits {
                para(ui, iw, &tf!("{} não tem espaço para {} GB: escolha outro disco ou um tamanho menor.", "{} has no room for {} GB: choose another drive or a smaller size.", self.pf_drive, self.pf_gb), 13., WARNING);
            }
            let apply = if self.pf_busy { t!("Aplicando...", "Applying...") } else { t!("Aplicar", "Apply") };
            match Self::button_row(ui, iw, "pf", &[(apply, Kind::Secondary, fits && !self.pf_busy, Some(Icon::Shield)), (t!("Deixar o Windows gerenciar", "Let Windows manage it"), Kind::Ghost, !self.pf_busy, None)]) {
                Some(0) => self.ask_pagefile(Choice::Fixed { drive: self.pf_drive.clone(), gb: self.pf_gb }),
                Some(1) => self.ask_pagefile(Choice::Auto),
                _ => {}
            }
            para(ui, iw, t!("Pede permissão de administrador e vale depois de reiniciar o PC. Sem arquivo de paginação no C:, o Windows não grava o relatório de memória quando trava (não afeta o jogo).", "It asks for administrator permission and takes effect after restarting the PC. With no page file on C:, Windows writes no memory dump when it crashes (the game is not affected)."), 12.5, TEXT_FAINT);
            if !self.pf_note.is_empty() {
                let note = self.pf_note.clone();
                para(ui, iw, &note, 13., TEXT);
            }
        });
    }

    fn pc_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1000.);
        let r = heading(ui, w, t!("Hardware detectado", "Detected hardware"));
        let label = if self.detecting { t!("Lendo...", "Reading...") } else { t!("Atualizar detecção", "Detect again") };
        if button(ui, Rect::from_min_size(pos2(r.max.x - 196., r.center().y - 18.), vec2(196., 36.)), "pc-detect", label, Kind::Secondary, !self.detecting, Some(Icon::Refresh)) {
            self.detect();
        }
        self.hardware_summary(ui, w, true);
        ui.add_space(4.);
        self.pagefile_card(ui, w);
        ui.add_space(4.);
        let r = heading(ui, w, t!("Configurações automáticas", "Automatic settings"));
        let recommended = self.rec.as_ref().is_some_and(|rec| self.cfg.is_recommended(rec));
        if button(ui, Rect::from_min_size(pos2(r.max.x - 226., r.center().y - 18.), vec2(226., 36.)), "pc-restore", t!("Restaurar recomendado", "Restore recommended"), Kind::Secondary, !recommended && self.rec.is_some(), Some(Icon::Refresh)) {
            self.restore_recommended();
        }
        if let Some(install) = self.install.clone() {
            let (_, from, _, _) = crate::launch::plan(&self.cfg, &install);
            if !from.is_empty() {
                para(ui, w, &tf!("O menu F1 do jogo salvou depois do launcher: no próximo início valem os valores dele para {}. Mudar algo aqui volta a valer o launcher.", "The game's F1 menu saved after the launcher: at the next start its values for {} apply. Changing something here makes the launcher's apply again.", from.join(", ")), 13., WARNING);
            }
        }
        self.settings_cards(ui, w, true);
        if let Some(rec) = self.rec.clone() {
            if !rec.warnings.is_empty() {
                heading(ui, w, t!("Avisos", "Warnings"));
                glass::glass_card_styled(ui, w, PAD_CARD, Style::CARD.rimmed(WARNING), |ui, iw| {
                    ui.spacing_mut().item_spacing.y = 6.;
                    for warn in &rec.warnings {
                        para(ui, iw, &format!("• {warn}"), 13., WARNING);
                    }
                });
            }
        }
    }

    /// The choice cards with their reasons; `edit`: the controls work.
    pub(crate) fn settings_cards(&mut self, ui: &mut Ui, w: f32, edit: bool) {
        let Some(rec) = self.rec.clone() else {
            glass_card(ui, w, |ui, iw| para(ui, iw, t!("As recomendações aparecem quando a detecção terminar.", "The recommendations show once the detection finishes."), 13.5, TEXT_MUTED));
            return;
        };
        let s = &rec.settings;
        let why = &rec.reasons;
        let mut changed = false;
        let idle = edit && self.running.is_none();
        let first = std::cell::Cell::new(true);
        let row = |ui: &mut Ui, title: &str, list: &[(&str, &'static str)], value: &mut String, rec_value: &str, reason: &str, bw: f32| -> bool {
            let seg_w = (list.len() as f32 * bw + 6.).min(w * 0.6);
            let text_w = w - 44.;
            let h = 72. + text_height(ui, reason, 13., text_w);
            let r = take(ui, w, h);
            let p = ui.painter().clone();
            if !first.replace(false) {
                row_rule(&p, r, 22.);
            }
            let tf = font(15.5, "semibold");
            let title_w = r.width() - seg_w - 60.;
            p.text(pos2(r.min.x + 22., r.min.y + 30.), Align2::LEFT_CENTER, fit(ui, title, tf.clone(), title_w), tf.clone(), TEXT);
            let tw = text_width(ui, title, tf).min(title_w);
            if value != rec_value {
                let chip = tf!("recomendado: {}", "recommended: {}", config::label(list, rec_value));
                if tw + 40. + glass::chip_width(ui, &chip, true) < r.width() - seg_w - 30. {
                    glass::chip(ui.painter(), pos2(r.min.x + 34. + tw, r.min.y + 30.), &chip, Some(WARNING));
                }
            }
            para_at(&p, pos2(r.min.x + 22., r.min.y + 54.), text_w, reason, 13., TEXT_MUTED);
            let labels: Vec<&str> = list.iter().map(|(_, l)| config::tr_label(l)).collect();
            let sel = list.iter().position(|(k, _)| *k == value.as_str());
            let seg = Rect::from_min_size(pos2(r.max.x - 18. - seg_w, r.min.y + 13.), vec2(seg_w, 34.));
            if let Some(k) = segmented(ui, seg, ("seg", title), &labels, sel, idle) {
                *value = list[k].0.to_string();
                return true;
            }
            false
        };
        group(ui, |ui| {
        let mut v = self.cfg.console.clone();
        let short_consoles = [("series-s", "Series S"), ("series-x", "Series X")];
        if row(ui, "Console", &short_consoles, &mut v, &s.console, &why.console, 96.) {
            self.cfg.console = v;
            changed = true;
        }
        let mut v = self.cfg.dlss.clone();
        if row(ui, "DLSS", &DLSS, &mut v, &s.dlss, &why.dlss, 92.) {
            self.cfg.dlss = v;
            changed = true;
        }
        let mut v = self.cfg.framegen.clone();
        if row(ui, t!("Geração de quadros", "Frame generation"), &FRAMEGEN, &mut v, &s.framegen, &why.framegen, 70.) {
            self.cfg.framegen = v;
            changed = true;
        }
        let mut v = self.cfg.mip_drop.clone();
        let mips = [("auto", t!("Adaptativo", "Adaptive")), ("0", "0"), ("1", "1"), ("2", "2"), ("3", "3")];
        if row(ui, t!("Mip drop (texturas)", "Mip drop (textures)"), &mips, &mut v, &s.mip_drop, &why.mip_drop, 58.) {
            self.cfg.mip_drop = v;
            changed = true;
        }
        let mut v = (if self.cfg.ray_tracing { "1" } else { "0" }).to_string();
        let rt_rec = if s.ray_tracing { "1" } else { "0" };
        let rt = [("0", t!("Desligado", "Off")), ("1", t!("Ligado", "On"))];
        if row(ui, "Ray tracing", &rt, &mut v, rt_rec, &tf!("{} (VICTORY_BVH_BUILDER=1, lento, ainda quebrado)", "{} (VICTORY_BVH_BUILDER=1, slow, still broken)", why.ray_tracing), 96.) {
            self.cfg.ray_tracing = v == "1";
            changed = true;
        }
        let mut v = (if self.cfg.residency_off { "1" } else { "0" }).to_string();
        let res = [("0", t!("Padrão", "Default")), ("1", t!("Desligar", "Turn off"))];
        if row(ui, t!("Despejo por prioridade", "Eviction by priority"), &res, &mut v, if s.residency_off { "1" } else { "0" }, &why.residency_off, 96.) {
            self.cfg.residency_off = v == "1";
            changed = true;
        }
        let mut v = self.cfg.build.clone();
        let builds = [("release", "release"), ("diag", "diag")];
        if row(ui, "Build", &builds, &mut v, &s.build, &why.build, 84.) {
            self.cfg.build = v;
            changed = true;
        }
        });
        if changed {
            self.save_choices();
            self.refresh_paths();
        }
    }

    // ------------------------------------------------------------------ graphics

    /// Gráficos: the VRAM estimate, the presets, then one row per item.
    fn gfx_page(&mut self, ui: &mut Ui, w: f32) {
        use crate::graphics::{self as gx, Gfx, Preset, PRESETS};
        let w = w.min(1000.);
        let (Some(hw), Some(rec)) = (self.hw.clone(), self.rec.clone()) else {
            glass_card(ui, w, |ui, iw| para(ui, iw, t!("As opções aparecem quando a detecção terminar.", "The options show once the detection finishes."), 13.5, TEXT_MUTED));
            return;
        };
        self.insight_ask();
        let g = Gfx::of(&self.cfg);
        let caps = gx::caps(&hw, &rec);
        let idle = self.running.is_none();
        self.ai_auto_card(ui, w);
        self.vram_card(ui, w, &g, &hw);

        // presets
        ui.add_space(2.);
        let r = heading(ui, w, t!("Nível predefinido", "Preset"));
        let recommended = self.cfg.is_recommended(&rec);
        if button(ui, Rect::from_min_size(pos2(r.max.x - 226., r.center().y - 18.), vec2(226., 36.)), "gfx-restore", t!("Restaurar recomendado", "Restore recommended"), Kind::Secondary, !recommended && idle, Some(Icon::Refresh)) {
            self.restore_recommended();
        }
        let current = gx::which(&g, &hw, &rec);
        let mut picked = None;
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 8.;
            let labels = [PRESETS[0].label(), PRESETS[1].label(), PRESETS[2].label(), PRESETS[3].label(), "Custom"];
            let sel = current.and_then(|p| PRESETS.iter().position(|q| *q == p)).unwrap_or(4);
            let seg = take(ui, iw, 40.);
            if let Some(k) = segmented(ui, seg, "gfx-preset", &labels, Some(sel), idle) {
                picked = PRESETS.get(k).copied();
            }
            // the recommendation under its segment
            let row = take(ui, iw, 24.);
            let sw = (seg.width() - 6.) / labels.len() as f32;
            let rec_label = t!("Recomendado", "Recommended");
            let cw = glass::chip_width(ui, rec_label, true);
            glass::chip(ui.painter(), pos2(seg.min.x + 3. + sw + (sw - cw) / 2., row.center().y), rec_label, Some(SUCCESS));
            para(ui, iw, &tf!("Balanced é o que as regras do launcher escolhem para este PC (VRAM {} GB / RAM {} GB), as mesmas da página Seu PC. Mudar qualquer item abaixo vira Custom. Vale no próximo início do jogo; o que estiver em Avançado vale por último.", "Balanced is what the launcher's rules pick for this PC (VRAM {} GB / RAM {} GB), the same as on the Your PC page. Changing any item below makes it Custom. Applies at the next game start; anything set in Advanced applies last.", hw.gpu.vram_class_gb, hw.ram.class_gb), 12.5, TEXT_MUTED);
        });
        if let Some(p) = picked {
            self.set_gfx(&gx::preset(p, &hw, &rec));
            self.set_status(tf!("Gráficos: {} (vale no próximo início).", "Graphics: {} (applies at the next start).", p.label()), Level::Ok);
            return;
        }
        if let Some(install) = self.install.clone() {
            let (_, from, _, _) = crate::launch::plan(&self.cfg, &install);
            let ours = ["console", "dlss", "framegen", "ray_tracing", "mip_drop", "fps_limit", "heat_decals"];
            let mine: Vec<&str> = from.iter().copied().filter(|f| ours.contains(f)).collect();
            if !mine.is_empty() {
                para(ui, w, &tf!("O menu F1 do jogo salvou depois do launcher: no próximo início valem os valores dele para {}. Mudar algo aqui volta a valer o launcher.", "The game's F1 menu saved after the launcher: at the next start its values for {} apply. Changing something here makes the launcher's apply again.", mine.join(", ")), 13., WARNING);
            }
        }

        // the items
        heading(ui, w, t!("Itens", "Items"));
        let balanced = gx::preset(Preset::Balanced, &hw, &rec);
        let big = (t!("VRAM: grande", "VRAM: large"), DANGER);
        let mid = (t!("VRAM: média", "VRAM: medium"), WARNING);
        let none = (t!("VRAM: nenhuma", "VRAM: none"), SUCCESS);
        let perf_high = (t!("Desempenho: alto", "Performance: high"), DANGER);
        let perf_low = (t!("Desempenho: baixo", "Performance: low"), SUCCESS);
        let mut next = g.clone();
        let mut changed = false;

        let consoles = [("series-s", "Series S"), ("series-x", "Series X")];
        let row = GfxRow { id: "gfx-console", title: t!("Perfil de console", "Console profile"), list: &consoles, value: &g.console, rec: &balanced.console, bw: 100., enabled: idle, vram: big, perf: perf_high, text: t!("O jogo escolhe a qualidade pelo console: o Series X desenha mais detalhes em 1440p; o Series S, em 1080p, é o perfil que rodou estável em 8 GB.", "The game picks its quality by console: Series X draws more detail at 1440p; Series S, at 1080p, is the profile that ran stable on 8 GB.").into(), note: self.gfx_overridden(&[]) };
        if let Some(v) = gfx_row(ui, w, &row) {
            next.console = v.into();
            changed = true;
        }

        let textures = [("auto", t!("Auto", "Auto")), ("3", t!("Baixo", "Low")), ("2", t!("Médio", "Medium")), ("1", t!("Alto", "High")), ("0", "Ultra")];
        let row = GfxRow { id: "gfx-tex", title: t!("Qualidade das texturas", "Texture quality"), list: &textures, value: &g.mip_drop, rec: &balanced.mip_drop, bw: 80., enabled: idle, vram: big, perf: perf_low, text: t!("Ultra usa as texturas completas; cada nível abaixo começa as texturas grandes um mip menor (VICTORY_TEXTURE_MIP_DROP 0 a 3). Auto: o runtime escolhe 0, 1 ou 2 pelo orçamento da placa.", "Ultra uses the full textures; each level below starts the big textures one mip smaller (VICTORY_TEXTURE_MIP_DROP 0 to 3). Auto: the runtime picks 0, 1 or 2 from the card's budget.").into(), note: self.gfx_overridden(&["VICTORY_TEXTURE_MIP_DROP", "VICTORY_TEXTURE_DROP_MIPS"]) };
        if let Some(v) = gfx_row(ui, w, &row) {
            next.mip_drop = v.into();
            changed = true;
        }

        let upscalers = [("dlaa", "DLAA"), ("quality", t!("Qualidade", "Quality")), ("balanced", t!("Equilibrado", "Balanced")), ("performance", t!("Desempenho", "Performance")), ("off", t!("FSR do jogo", "Game's FSR"))];
        let mut text = t!("O DLSS renderiza menos pixels e reconstrói a imagem (NVIDIA RTX); o DLAA reconstrói sem reduzir. Sem DLSS, o FSR do próprio jogo amplia a imagem do console. (Nitidez: o DLSS atual ignora esse ajuste e o runtime não tem um.)", "DLSS renders fewer pixels and rebuilds the picture (NVIDIA RTX); DLAA rebuilds it without reducing. Without DLSS the game's own FSR scales the console's picture up. (Sharpness: current DLSS ignores that setting and the runtime has none.)").to_string();
        if !caps.dlss {
            text = format!("{text} {}", rec.reasons.dlss);
        }
        let row = GfxRow { id: "gfx-up", title: "Upscaler", list: &upscalers, value: &g.dlss, rec: &balanced.dlss, bw: 96., enabled: idle && caps.dlss, vram: mid, perf: perf_high, text, note: self.gfx_overridden(&["VICTORY_DLSS", "VICTORY_DLSS_MODE", "VICTORY_FSR_PATH"]) };
        if let Some(v) = gfx_row(ui, w, &row) {
            next.dlss = v.into();
            if v == "off" {
                next.framegen = "0".into();
            }
            changed = true;
        }

        let fg_all = [("0", t!("Desligada", "Off")), ("2", "2x"), ("3", "3x"), ("4", "4x")];
        let fg_list: &[(&str, &str)] = if caps.fg_max == 2 { &fg_all[..2] } else { &fg_all };
        let fg_on = caps.fg_max >= 2 && g.dlss != "off";
        let mut text = t!("Gera quadros entre os renderizados (DLSS Frame Generation: 2x nas RTX 40, até 4x nas RTX 50). Custa 1,5 a 2 GB de VRAM, precisa do DLSS ligado e aumenta a latência.", "Makes frames between the rendered ones (DLSS Frame Generation: 2x on RTX 40, up to 4x on RTX 50). Costs 1.5 to 2 GB of VRAM, needs DLSS on and adds latency.").to_string();
        if rec.settings.framegen == "0" {
            text = format!("{text} {}", rec.reasons.framegen);
        }
        let row = GfxRow { id: "gfx-fg", title: t!("Geração de quadros", "Frame generation"), list: fg_list, value: &g.framegen, rec: &balanced.framegen, bw: 84., enabled: idle && fg_on, vram: big, perf: (t!("Desempenho: +fps", "Performance: +fps"), SUCCESS), text, note: self.gfx_overridden(&["VICTORY_FRAMEGEN", "VICTORY_FRAMEGEN_X", "VICTORY_FSR_FRAMEGEN"]) };
        if let Some(v) = gfx_row(ui, w, &row) {
            next.framegen = v.into();
            changed = true;
        }

        let onoff = [("0", t!("Desligado", "Off")), ("1", t!("Ligado", "On"))];
        let rt = if g.ray_tracing { "1" } else { "0" };
        let rt_rec = if balanced.ray_tracing { "1" } else { "0" };
        let row = GfxRow { id: "gfx-rt", title: "Ray tracing", list: &onoff, value: rt, rec: rt_rec, bw: 100., enabled: idle, vram: big, perf: perf_high, text: tf!("Constrói as estruturas de ray tracing (VICTORY_BVH_BUILDER=1). {}", "Builds the ray tracing structures (VICTORY_BVH_BUILDER=1). {}", rec.reasons.ray_tracing), note: self.gfx_overridden(&["VICTORY_BVH_BUILDER"]) };
        if let Some(v) = gfx_row(ui, w, &row) {
            next.ray_tracing = v == "1";
            changed = true;
        }

        let aniso = [("", t!("Do jogo", "Game's")), ("2", "2x"), ("4", "4x"), ("8", "8x"), ("16", "16x")];
        let row = GfxRow { id: "gfx-af", title: t!("Filtro anisotrópico", "Anisotropic filter"), list: &aniso, value: &g.anisotropy, rec: &balanced.anisotropy, bw: 80., enabled: idle, vram: none, perf: perf_low, text: t!("Deixa nítidas ao longe as texturas vistas de lado (chão, ruas). Do jogo: o filtro que o próprio jogo escolheu. Novo no runtime (VICTORY_ANISOTROPY): o efeito no jogo ainda não foi medido.", "Keeps textures seen at an angle (floors, streets) sharp in the distance. Game's: the filter the game itself chose. New in the runtime (VICTORY_ANISOTROPY): its effect in the game is not measured yet.").into(), note: self.gfx_overridden(&["VICTORY_ANISOTROPY"]) };
        if let Some(v) = gfx_row(ui, w, &row) {
            next.anisotropy = v.into();
            changed = true;
        }

        let fps = [("", t!("30 (jogo)", "30 (game)")), ("40", "40"), ("60", "60"), ("120", "120"), ("none", t!("Sem limite", "No cap"))];
        let row = GfxRow { id: "gfx-fps", title: t!("Limite de fps", "Frame rate cap"), list: &fps, value: &g.fps_limit, rec: &balanced.fps_limit, bw: 86., enabled: idle, vram: none, perf: (t!("Desempenho: só o teto", "Performance: the ceiling only"), TEXT_MUTED), text: t!("O jogo se limita a 30 fps. Os outros valores dão ao runtime esse intervalo de quadros (VICTORY_FRAME_INTERVAL_US, como o FRAME RATE CAP do menu F1); só ajudam se a placa passar de 30.", "The game holds itself to 30 fps. The other values give the runtime that frame interval (VICTORY_FRAME_INTERVAL_US, as the F1 menu's FRAME RATE CAP does); they only help if the card goes past 30.").into(), note: self.gfx_overridden(&["VICTORY_FRAME_INTERVAL_US", "VICTORY_FRAME_INTERVAL_MS", "VICTORY_TITLE_FPS"]) };
        if let Some(v) = gfx_row(ui, w, &row) {
            next.fps_limit = v.into();
            changed = true;
        }

        let yesno = [("0", t!("Não", "No")), ("1", t!("Sim", "Yes"))];
        let row = GfxRow { id: "gfx-vsync", title: "VSync", list: &yesno, value: if g.vsync { "1" } else { "0" }, rec: if balanced.vsync { "1" } else { "0" }, bw: 90., enabled: idle, vram: none, perf: (t!("Desempenho: baixo (latência)", "Performance: low (latency)"), SUCCESS), text: t!("Cada quadro espera a atualização do monitor: sem tearing, mas o fps fica preso à taxa do monitor ou a frações dela. Com geração de quadros fica desligado (VICTORY_VSYNC, novo no runtime).", "Each frame waits for the monitor's refresh: no tearing, but the frame rate is held to the monitor's rate or fractions of it. Stays off with frame generation (VICTORY_VSYNC, new in the runtime).").into(), note: self.gfx_overridden(&["VICTORY_VSYNC"]) };
        if let Some(v) = gfx_row(ui, w, &row) {
            next.vsync = v == "1";
            changed = true;
        }

        let heat = [("0", t!("Desligados", "Off")), ("1", t!("Ligados", "On"))];
        let row = GfxRow { id: "gfx-heat", title: t!("Calor/distorção e decalques", "Heat haze and decals"), list: &heat, value: if g.heat_decals { "1" } else { "0" }, rec: if balanced.heat_decals { "1" } else { "0" }, bw: 104., enabled: idle, vram: none, perf: (t!("Desempenho: alto (11,85 ms)", "Performance: high (11.85 ms)"), DANGER), text: t!("Os shaders de distorção de calor e de desfragmentação de decalques custaram 11,85 ms por quadro e borram a imagem: por padrão ficam de fora, com o mesmo valor do HEAT HAZE AND DECAL DEFRAG do menu F1 (VICTORY_LEAVE_OUT).", "The heat haze and decal defrag shaders cost 11.85 ms a frame and smear the picture: by default they are left out, with the same value as the F1 menu's HEAT HAZE AND DECAL DEFRAG (VICTORY_LEAVE_OUT).").into(), note: self.gfx_overridden(&["VICTORY_LEAVE_OUT"]) };
        if let Some(v) = gfx_row(ui, w, &row) {
            next.heat_decals = v == "1";
            changed = true;
        }

        // the engine's own settings (VIctory-Hydra's patches)
        heading(ui, w, t!("Motor do jogo", "Game engine"));
        para(ui, w, t!("Ajustes do próprio motor do jogo, aplicados antes de ele começar (da VIctory-Hydra). Mudam o que o jogo desenha: sombras menores, menos detalhe ao longe, menos objetos pequenos. Numa RTX 4060, onde o jogo é limitado pelo processador, não mudaram o fps; ajudam mais em placas de vídeo mais fracas. Só valem na versão 1.0.2.1 do jogo: em outra, o jogo fica como está. Vale no próximo início.", "Settings of the game's own engine, applied before it starts (from VIctory-Hydra). They change what the game draws: smaller shadows, less detail in the distance, fewer small objects. On an RTX 4060, where the game is limited by the processor, they did not change the fps; they help more on weaker graphics cards. Only for version 1.0.2.1 of the game: on another, the game stays as it is. Applies at the next start."), 12.5, TEXT_MUTED);
        let eng_note = self.gfx_overridden(&["VICTORY_LOW_SHADOWS", "VICTORY_LOD_SCALE", "VICTORY_SMALL_CULL", "VICTORY_LOW_VOLUMETRIC"]);
        let gpu_perf = (t!("Desempenho: placa de vídeo", "Performance: graphics card"), WARNING);
        let shadow_list = [("", t!("Do jogo", "Game's")), ("2048", "2048"), ("1536", "1536"), ("1280", "1280"), ("1024", "1024")];
        let row = GfxRow { id: "gfx-eng-shadows", title: t!("Resolução das sombras", "Shadow resolution"), list: &shadow_list, value: &g.engine.shadows, rec: &balanced.engine.shadows, bw: 80., enabled: idle, vram: mid, perf: gpu_perf, text: t!("O tamanho do mapa de sombras do sol, em pixels. Menor deixa as bordas das sombras mais serrilhadas e alivia a placa de vídeo (VICTORY_LOW_SHADOWS).", "The size of the sun's shadow map, in pixels. Smaller makes shadow edges more jagged and eases the graphics card (VICTORY_LOW_SHADOWS).").into(), note: eng_note.clone() };
        if let Some(v) = gfx_row(ui, w, &row) {
            next.engine.shadows = v.into();
            changed = true;
        }
        let lod_list = [("", t!("Do jogo", "Game's")), ("0.35", t!("Média", "Medium")), ("0.25", t!("Baixa", "Low"))];
        let row = GfxRow { id: "gfx-eng-lod", title: t!("Distância de detalhe", "Detail distance"), list: &lod_list, value: &g.engine.lod, rec: &balanced.engine.lod, bw: 96., enabled: idle, vram: none, perf: gpu_perf, text: t!("Até onde o jogo desenha os modelos detalhados. Média: 382 m em vez dos 525 m do jogo; baixa: ainda menos. Ao longe as coisas trocam de modelo mais cedo (VICTORY_LOD_SCALE).", "How far the game draws the detailed models. Medium: 382 m instead of the game's 525 m; low: less still. In the distance things switch models sooner (VICTORY_LOD_SCALE).").into(), note: eng_note.clone() };
        if let Some(v) = gfx_row(ui, w, &row) {
            next.engine.lod = v.into();
            changed = true;
        }
        let cull_list = [("", t!("Do jogo", "Game's")), ("2.5", t!("Mais", "More")), ("4.5", t!("Máximo", "Most"))];
        let row = GfxRow { id: "gfx-eng-cull", title: t!("Objetos pequenos ao longe", "Small distant objects"), list: &cull_list, value: &g.engine.small_cull, rec: &balanced.engine.small_cull, bw: 96., enabled: idle, vram: none, perf: gpu_perf, text: t!("Some com mais objetos pequenos distantes (lixo, placas, detalhes). Menos coisas para desenhar por quadro (VICTORY_SMALL_CULL).", "Hides more small distant objects (litter, signs, details). Fewer things to draw each frame (VICTORY_SMALL_CULL).").into(), note: eng_note.clone() };
        if let Some(v) = gfx_row(ui, w, &row) {
            next.engine.small_cull = v.into();
            changed = true;
        }
        let vol_list = [("0", t!("Do jogo", "Game's")), ("1", t!("Baixo", "Low"))];
        let row = GfxRow { id: "gfx-eng-vol", title: t!("Neblina e luz volumétrica", "Volumetric fog and light"), list: &vol_list, value: if g.engine.volumetric_low { "1" } else { "0" }, rec: if balanced.engine.volumetric_low { "1" } else { "0" }, bw: 100., enabled: idle, vram: none, perf: gpu_perf, text: t!("O mapa da neblina e da luz no ar em 128 px em vez de 256: mais simples, mais leve (VICTORY_LOW_VOLUMETRIC).", "The map of fog and light in the air at 128 px instead of 256: simpler, lighter (VICTORY_LOW_VOLUMETRIC).").into(), note: eng_note };
        if let Some(v) = gfx_row(ui, w, &row) {
            next.engine.volumetric_low = v == "1";
            changed = true;
        }

        // the optional effects: on unless left out (VICTORY_LEAVE_OUT_NAMES)
        heading(ui, w, t!("Efeitos", "Effects"));
        para(ui, w, t!("Efeitos que o jogo desenha e que dá para desligar sem estragar a imagem, testados numa bateria de 48 sessões numa RTX 4060. Ficaram de fora os que quebram a imagem (sombras do sol, neblina volumétrica, bloom). Vale no próximo início.", "Effects the game draws that can be turned off without breaking the picture, tested in a 48-session run on an RTX 4060. The ones that break it (sun shadows, volumetric fog, bloom) are not offered. Applies at the next start."), 12.5, TEXT_MUTED);
        let fx_list = [("1", t!("Ligado", "On")), ("0", t!("Desligado", "Off"))];
        let fx_note = self.gfx_overridden(&["VICTORY_LEAVE_OUT_NAMES"]);
        for e in gx::EFFECTS.iter() {
            let on = !g.effects_off.iter().any(|k| k == e.key);
            let rec_on = !balanced.effects_off.iter().any(|k| k == e.key);
            let perf = if e.key == "ao" { (t!("Desempenho: ~2%", "Performance: ~2%"), WARNING) } else { (t!("Desempenho: ruído", "Performance: noise"), TEXT_MUTED) };
            let id = match e.key {
                "ao" => "gfx-fx-ao",
                "volbeams" => "gfx-fx-volbeams",
                "glare" => "gfx-fx-glare",
                "heathaze" => "gfx-fx-heathaze",
                "farshadow" => "gfx-fx-farshadow",
                "rtshadow" => "gfx-fx-rtshadow",
                _ => "gfx-fx-waterlight",
            };
            let row = GfxRow { id, title: e.title(), list: &fx_list, value: if on { "1" } else { "0" }, rec: if rec_on { "1" } else { "0" }, bw: 100., enabled: idle, vram: none, perf, text: e.text().into(), note: fx_note.clone() };
            if let Some(v) = gfx_row(ui, w, &row) {
                let mut off: Vec<String> = next.effects_off.iter().filter(|k| *k != e.key).cloned().collect();
                if v == "0" {
                    off.push(e.key.into());
                }
                next.effects_off = gx::tidy(&off);
                changed = true;
            }
        }

        if changed {
            self.set_gfx(&next);
        }
    }

    /// The Avançado overrides of an item's variables, as a note (None: none).
    fn gfx_overridden(&self, vars: &[&str]) -> Option<String> {
        let set: Vec<String> = vars.iter().filter_map(|k| self.cfg.overrides.get(*k).map(|v| format!("{k}={}", if v.is_empty() { t!("(removida)", "(removed)") } else { v }))).collect();
        (!set.is_empty()).then(|| tf!("Avançado substitui este item: {} (vale por último).", "Advanced overrides this item: {} (it applies last).", set.join(", ")))
    }

    /// The VRAM estimate: the total against the card's budget, a bar by part, the verdict, and
    /// what the community measured.
    fn vram_card(&mut self, ui: &mut Ui, w: f32, g: &crate::graphics::Gfx, hw: &crate::hw::Hardware) {
        use crate::graphics::{self as gx, dec1, Fill};
        let budget = gx::budget_gb(hw.gpu.vram_gb);
        let e = gx::estimate(g, budget);
        let total = e.total();
        let (tone, verdict) = match e.fill() {
            Fill::Room => (SUCCESS, t!("Cabe com folga.", "Fits with room to spare.")),
            Fill::Tight => (WARNING, t!("No limite: a guarda de VRAM reduz mips quando aperta.", "At the limit: the VRAM guard trims mips when it gets tight.")),
            Fill::Over => (DANGER, t!("Acima do orçamento: o excesso vai para a memória compartilhada (RAM travada) e o jogo pode travar.", "Over the budget: the rest goes to shared memory (locked RAM) and the game may hang.")),
        };
        let insight = self.insight.clone();
        glass::glass_card_styled(ui, w, 20., Style::CARD.rimmed(tone), |ui, iw| {
            ui.spacing_mut().item_spacing.y = 10.;
            let r = take(ui, iw, 26.);
            let p = ui.painter().clone();
            icon(&p, Icon::Display, pos2(r.min.x + 10., r.center().y), 18., tone);
            p.text(pos2(r.min.x + 30., r.center().y), Align2::LEFT_CENTER, t!("Memória de vídeo", "Video memory"), font(15.5, "semibold"), TEXT);
            let head = tf!("Estimativa: ~{} GB de {} GB (orçamento da placa)", "Estimate: ~{} GB of {} GB (the card's budget)", dec1(total), dec1(budget));
            let hf = font(14.5, "semibold");
            let title_w = text_width(ui, t!("Memória de vídeo", "Video memory"), font(15.5, "semibold")) + 50.;
            p.text(pos2(r.max.x, r.center().y), Align2::RIGHT_CENTER, fit(ui, &head, hf.clone(), iw - title_w), hf, mix(tone, TEXT, 0.35));
            // the bar: a part per colour, the budget as a line, what is over it tinted
            let bar = take(ui, iw, 22.);
            let scale = total.max(budget) * 1.06;
            let x_of = |gb: f32| bar.min.x + bar.width() * (gb / scale).clamp(0., 1.);
            p.rect_filled(bar, 11., black(0.32));
            let mut at = 0.;
            let n = e.parts.len();
            for (k, (part, gb)) in e.parts.iter().enumerate() {
                let seg = Rect::from_min_max(pos2(x_of(at), bar.min.y), pos2(x_of(at + gb), bar.max.y));
                let cr = egui::CornerRadius { nw: if k == 0 { 11 } else { 0 }, sw: if k == 0 { 11 } else { 0 }, ne: if k + 1 == n { 11 } else { 0 }, se: if k + 1 == n { 11 } else { 0 } };
                p.rect_filled(seg, cr, part_color(*part));
                at += gb;
            }
            if total > budget {
                let over = Rect::from_min_max(pos2(x_of(budget), bar.min.y), pos2(x_of(total), bar.max.y));
                p.rect_filled(over, egui::CornerRadius { nw: 0, sw: 0, ne: 11, se: 11 }, fade(DANGER, 0.45));
            }
            p.rect_stroke(bar, 11., Stroke::new(1.0_f32, white(0.14)), egui::StrokeKind::Inside);
            let bx = x_of(budget);
            p.line_segment([pos2(bx, bar.min.y - 5.), pos2(bx, bar.max.y + 5.)], Stroke::new(2.0_f32, TEXT));
            // the legend
            let lf = font(12.5, "regular");
            let items: Vec<(egui::Color32, String)> = e
                .parts
                .iter()
                .map(|(part, gb)| {
                    let name = match (part, e.auto_mip) {
                        (crate::graphics::Part::Textures, Some(m)) => tf!("{} (auto ≈ mip {m})", "{} (auto ≈ mip {m})", part.label()),
                        _ => part.label().to_string(),
                    };
                    (part_color(*part), format!("{name} {} GB", dec1(*gb)))
                })
                .chain(std::iter::once((TEXT, tf!("orçamento {} GB", "budget {} GB", dec1(budget)))))
                .collect();
            let mut rows: Vec<Vec<(egui::Color32, String, f32)>> = vec![Vec::new()];
            let mut x = 0.;
            for (c, t) in items {
                let tw = text_width(ui, &t, lf.clone()) + 18.;
                if x + tw > iw && x > 0. {
                    rows.push(Vec::new());
                    x = 0.;
                }
                x += tw + 14.;
                if let Some(last) = rows.last_mut() {
                    last.push((c, t, tw));
                }
            }
            for row in rows {
                let r = take(ui, iw, 18.);
                let mut x = r.min.x;
                for (c, t, tw) in row {
                    if c == TEXT {
                        p.line_segment([pos2(x + 5., r.min.y + 3.), pos2(x + 5., r.max.y - 3.)], Stroke::new(2.0_f32, c));
                    } else {
                        p.rect_filled(Rect::from_center_size(pos2(x + 5., r.center().y), vec2(10., 10.)), 3., c);
                    }
                    p.text(pos2(x + 16., r.center().y), Align2::LEFT_CENTER, t, lf.clone(), TEXT_MUTED);
                    x += tw + 14.;
                }
            }
            para(ui, iw, verdict, 13.5, tone);
            para(ui, iw, t!("É uma estimativa do launcher, não uma medição: os números vêm das medições do projeto numa RTX 4060 8 GB (Series S + mip 1 + DLSS Desempenho fica no orçamento de ~7,1 GB; Series X, geração de quadros ou ray tracing o esgotaram). O uso real muda com a cena; o filtro anisotrópico, o limite de fps e o VSync não pesam na VRAM.", "This is the launcher's estimate, not a measurement: the numbers come from the project's measurements on an RTX 4060 8 GB (Series S + mip 1 + DLSS Performance sits at the ~7.1 GB budget; Series X, frame generation or ray tracing ran out of it). Real use changes with the scene; the anisotropic filter, the frame rate cap and VSync do not weigh on VRAM."), 12.5, TEXT_FAINT);
            if let Some(i) = &insight {
                let console = if i.console == "series-x" { "Series X" } else { "Series S" };
                let fg = if i.framegen != "0" && !i.framegen.is_empty() { tf!(" · geração {}x", " · frame generation {}x", i.framegen) } else { String::new() };
                let fps = i.median_fps.map(|f| tf!(", {} fps de mediana", ", {} fps median", dec1(f as f32))).unwrap_or_default();
                let line = tf!(
                    "Medido pela comunidade ({} sessões em PCs com VRAM {} GB / RAM {} GB): a combinação mais estável é {console} · DLSS {} · mip {}{fg}{fps}, {}% das sessões terminaram em falha.",
                    "Measured by the community ({} sessions on PCs with VRAM {} GB / RAM {} GB): the most stable combination is {console} · DLSS {} · mip {}{fg}{fps}, {}% of the sessions ended in a failure.",
                    i.sessions,
                    i.vram_class,
                    i.ram_class,
                    config::label(&DLSS, &i.dlss),
                    i.mip_drop,
                    dec1((i.crash_rate * 100.) as f32)
                );
                para(ui, iw, &line, 12.5, ACCENT);
            }
        });
    }

    // ------------------------------------------------------------------ checks

    pub(crate) fn check_cards(&mut self, ui: &mut Ui, w: f32) {
        if self.hw.is_none() {
            glass_card(ui, w, |ui, iw| para(ui, iw, t!("Lendo o hardware...", "Reading the hardware..."), 13.5, TEXT_MUTED));
            return;
        }
        let busy = self.job.is_some();
        let checks = self.checks();
        group(ui, |ui| {
        for (k, c) in checks.into_iter().enumerate() {
            let has_fix = c.fix != Fix::None;
            let fix_w = if has_fix { (text_width(ui, &c.fix_label, font(14., "semibold")) + 44.).max(120.) } else { 0. };
            let text_w = w - 64. - if has_fix { fix_w + 20. } else { 0. };
            let h = (48. + text_height(ui, &c.detail, 13., text_w)).max(66.);
            let r = take(ui, w, h);
            let p = ui.painter().clone();
            if k > 0 {
                row_rule(&p, r, 44.);
            }
            if c.level == Level::Bad {
                // a problem lights its own line red, the rest of the list stays calm
                p.rect_filled(r.shrink2(vec2(6., 4.)), RADIUS_MD, fade(DANGER, 0.10));
            }
            let col = level_color(c.level);
            dot(&p, pos2(r.min.x + 26., r.min.y + 26.), col);
            p.text(pos2(r.min.x + 44., r.min.y + 26.), Align2::LEFT_CENTER, &c.title, font(15., "semibold"), TEXT);
            para_at(&p, pos2(r.min.x + 44., r.min.y + 40.), text_w, &c.detail, 13., TEXT_MUTED);
            if has_fix {
                let b = Rect::from_min_size(pos2(r.max.x - 18. - fix_w, r.center().y - 18.), vec2(fix_w, 36.));
                let enabled = !busy || matches!(c.fix, Fix::PickGame | Fix::PickRepo | Fix::OpenGraphicsSettings | Fix::OpenPagefileSettings | Fix::CloseApps);
                if button(ui, b, ("fix", k), &c.fix_label, if c.level == Level::Bad { Kind::Primary } else { Kind::Secondary }, enabled, None) {
                    self.fix(&c.fix);
                }
            }
        }
        });
    }

    fn checks_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1000.);
        let r = heading(ui, w, t!("Antes de jogar", "Before playing"));
        if button(ui, Rect::from_min_size(pos2(r.max.x - 190., r.center().y - 18.), vec2(190., 36.)), "chk-again", t!("Verificar de novo", "Check again"), Kind::Secondary, !self.detecting, Some(Icon::Refresh)) {
            self.refresh_live(true);
            self.detect();
        }
        self.check_cards(ui, w);
        let apps = self.hw.as_ref().map(|h| h.heavy_apps.clone()).unwrap_or_default();
        if !apps.is_empty() {
            heading(ui, w, t!("Apps pesados abertos", "Heavy apps open"));
            for (k, a) in apps.iter().enumerate() {
                let r = take(ui, w, 56.);
                let p = ui.painter().clone();
                glass::panel(&p, r);
                p.text(pos2(r.min.x + 22., r.center().y), Align2::LEFT_CENTER, tf!("{} · {} processo(s) · ~{} MB", "{} · {} process(es) · ~{} MB", a.name, a.count, a.ram_mb), font(14., "regular"), TEXT);
                if button(ui, Rect::from_min_size(pos2(r.max.x - 120., r.center().y - 17.), vec2(104., 34.)), ("close-app", k), t!("Fechar", "Close"), Kind::Secondary, true, None) {
                    self.modal = Some(Modal::Confirm {
                        title: tf!("Fechar {}?", "Close {}?", a.name),
                        body: tf!("{} processo(s), ~{} MB de RAM.\n\nAbas, chamadas e trabalho não salvo nesse app podem ser perdidos.", "{} process(es), ~{} MB of RAM.\n\nTabs, calls and unsaved work in that app can be lost.", a.count, a.ram_mb),
                        yes: t!("Fechar", "Close").into(),
                        no: None,
                        action: Action::CloseApp(a.clone()),
                    });
                }
            }
        }
        if matches!(self.job.as_ref().map(|j| j.kind), Some(crate::jobs::Kind::Build | crate::jobs::Kind::Dlss | crate::jobs::Kind::D3d12)) || (self.job.is_none() && self.job_result.is_some()) {
            self.job_panel(ui, w);
        }
    }

    // ------------------------------------------------------------------ jobs

    fn job_panel(&mut self, ui: &mut Ui, w: f32) {
        glass_card(ui, w, |ui, w| {
            ui.spacing_mut().item_spacing.y = 12.;
            let r = take(ui, w, 36.);
            let p = ui.painter().clone();
            match &self.job {
                Some(j) => {
                    p.text(pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, format!("{} · {}", j.title, history::duration(j.started.elapsed().as_secs())), font(15., "semibold"), TEXT);
                    if button(ui, Rect::from_min_size(pos2(r.max.x - 116., r.min.y), vec2(116., 36.)), "job-stop", t!("Parar", "Stop"), Kind::Secondary, true, Some(Icon::Stop)) {
                        self.stop_job();
                    }
                }
                None => match &self.job_result {
                    Some((ok, text)) => {
                        dot(&p, pos2(r.min.x + 5., r.center().y), if *ok { SUCCESS } else { WARNING });
                        p.text(pos2(r.min.x + 20., r.center().y), Align2::LEFT_CENTER, fit(ui, text, font(14., "semibold"), w - 30.), font(14., "semibold"), TEXT);
                    }
                    None => {
                        p.text(pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, t!("Saída da última tarefa", "Output of the last task"), font(15., "semibold"), TEXT);
                    }
                },
            }
            if self.job.is_some() {
                // a preparation shows its phase, count and remaining time, and fills the bar
                // with the real fraction; other tasks keep the moving bar
                let prep = self.job.as_ref().is_some_and(|j| j.kind == crate::jobs::Kind::Prep);
                if prep {
                    if let Some(text) = self.prep.text(std::time::Instant::now()) {
                        let r = take(ui, w, 20.);
                        let f = font(13.5, "semibold");
                        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, fit(ui, &text, f.clone(), w), f, TEXT_MUTED);
                    }
                    // the countdown moves between victory.exe's lines
                    ui.ctx().request_repaint_after(Duration::from_secs(1));
                }
                let pr = take(ui, w, 6.);
                progress(ui.painter(), pr, if prep { self.prep.fraction() } else { None }, ui.input(|i| i.time) as f32);
            }
            let r = take(ui, w, 250.);
            ui.painter().rect_filled(r, RADIUS_MD, INSET);
            ui.painter().rect_stroke(r, RADIUS_MD, Stroke::new(1.0_f32, white(0.08)), egui::StrokeKind::Inside);
            ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink(12.)), |ui| {
                egui::ScrollArea::vertical().id_salt("job-log").stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0., 1.);
                    if self.job_log.is_empty() {
                        ui.label(egui::RichText::new(t!("A saída da tarefa aparece aqui.", "The task's output shows here.")).color(TEXT_FAINT).font(egui::FontId::monospace(11.5)));
                    }
                    for l in &self.job_log {
                        ui.add(egui::Label::new(egui::RichText::new(l).color(TEXT_MUTED).font(egui::FontId::monospace(11.5))).wrap());
                    }
                });
            });
        });
    }

    fn prep_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1000.);
        para(ui, w, t!("Prepara de antemão os shaders traduzidos e as pipelines do driver, para o jogo não engasgar compilando na hora. Usa os comandos do próprio victory.exe; parado no meio, continua de onde estava na próxima vez. Precisa de novo depois de atualizar o tradutor ou o driver.", "Prepares the translated shaders and the driver's pipelines ahead of time, so the game does not stutter compiling them on the spot. Uses victory.exe's own commands; stopped halfway, it continues where it was next time. Needed again after updating the translator or the driver."), 13.5, TEXT_MUTED);
        let cmds = self.prep_commands();
        if cmds.is_empty() {
            para(ui, w, t!("Este victory.exe não tem comandos de preparação.", "This victory.exe has no preparation commands."), 13.5, WARNING);
            return;
        }
        let game_ok = paths::valid_game(std::path::Path::new(&self.cfg.game_dir));
        let idle = self.job.is_none() && self.running.is_none() && game_ok;
        // the quick preparation first (it needs both commands), then victory.exe's own
        let mut options: Vec<&str> = Vec::new();
        if cmds.contains(&"shaders") && cmds.contains(&"warm") {
            options.push("quick");
        }
        options.extend(cmds.iter().copied());
        for (k, cmd) in options.iter().enumerate() {
            let (title, desc) = match *cmd {
                "quick" => (t!("Preparação rápida (recomendado)", "Quick preparation (recommended)"), t!("Traduz os shaders e monta só as pipelines que o jogo já usou nas suas sessões. Leva uns 6 minutos (medido numa RTX 4060; depende do processador) e cobre o que você já jogou; lugares novos compilam na primeira vez que aparecem.", "Translates the shaders and builds only the pipelines the game has used in your sessions. It takes about 6 minutes (measured on an RTX 4060; it depends on the processor) and covers what you have played; new places compile the first time they show up.")),
                "preload" => (t!("Preparação completa (preload)", "Full preparation (preload)"), t!("Shaders e todas as pipelines que o jogo já criou (dezenas de milhares), mais as do carregamento na biblioteca que os inícios usam. O mesmo que o PRELOAD SHADERS do menu F1. Pode levar meia hora ou mais.", "Shaders and every pipeline the game has ever created (tens of thousands), plus the loading ones in the library the starts use. The same as the F1 menu's PRELOAD SHADERS. It can take half an hour or more.")),
                "shaders" => (t!("Só os shaders", "Only the shaders"), t!("Traduz todos os shaders do jogo para o cache: alguns minutos, uma vez por mudança do tradutor.", "Translates all of the game's shaders into the cache: a few minutes, once per translator change.")),
                _ => (t!("Só as pipelines (warm)", "Only the pipelines (warm)"), t!("Cria no cache do driver as pipelines que as sessões anteriores anotaram (VICTORY_PIPELINE_BOOK=1). Continua de onde parou.", "Creates in the driver's cache the pipelines earlier sessions noted (VICTORY_PIPELINE_BOOK=1). Continues where it stopped.")),
            };
            let text_w = w - 220.;
            let h = (52. + text_height(ui, desc, 13., text_w)).max(78.);
            let r = take(ui, w, h);
            let p = ui.painter().clone();
            glass::panel(&p, r);
            p.text(pos2(r.min.x + 22., r.min.y + 26.), Align2::LEFT_CENTER, title, font(15.5, "semibold"), TEXT);
            para_at(&p, pos2(r.min.x + 22., r.min.y + 42.), text_w, desc, 13., TEXT_MUTED);
            let b = Rect::from_min_size(pos2(r.max.x - 20. - 156., r.center().y - 20.), vec2(156., 40.));
            if button(ui, b, ("prep", k), t!("Iniciar", "Start"), if k == 0 { Kind::Primary } else { Kind::Secondary }, idle, Some(Icon::Play)) {
                if *cmd == "quick" {
                    self.start_prep_quick();
                } else {
                    self.start_prep(cmd);
                }
            }
        }
        if !game_ok {
            para(ui, w, t!("Escolha a pasta do jogo primeiro (Configurações).", "Choose the game folder first (Settings)."), 13., WARNING);
        }
        // what victory.exe can fetch itself, from the official sources (asked before downloading)
        let exe_dir = self.exe().and_then(|e| e.parent().map(std::path::Path::to_path_buf));
        let need_d3d12 = exe_dir.as_ref().is_some_and(|d| !d.join("D3D12").join("D3D12Core.dll").is_file()) && self.has_command("get-d3d12");
        let need_dlss = paths::find_streamline(&self.cfg.streamline_dir, self.repo.as_deref()).is_none() && (self.has_command("get-dlss") || self.repo.is_some());
        if need_d3d12 || need_dlss {
            let busy = self.job.is_some();
            let mut fetch = None;
            glass_card(ui, w, |ui, iw| {
                ui.spacing_mut().item_spacing.y = 10.;
                let hr = take(ui, iw, 22.);
                ui.painter().text(hr.left_center(), Align2::LEFT_CENTER, t!("Arquivos que faltam", "Missing files"), font(15., "semibold"), TEXT);
                para(ui, iw, t!("O victory.exe baixa estes arquivos das fontes oficiais, só quando você clica (o tamanho e a origem aparecem antes).", "victory.exe downloads these files from their official sources, only when you click (the size and the source show first)."), 12.5, TEXT_MUTED);
                let mut items: Vec<(&str, Kind, bool, Option<Icon>)> = Vec::new();
                if need_dlss {
                    items.push((t!("DLSS · NVIDIA GitHub · ~70 MB", "DLSS · NVIDIA GitHub · ~70 MB"), Kind::Secondary, !busy, Some(Icon::Download)));
                }
                if need_d3d12 {
                    items.push((t!("Direct3D 12 · nuget.org (Microsoft) · ~22 MB", "Direct3D 12 · nuget.org (Microsoft) · ~22 MB"), Kind::Secondary, !busy, Some(Icon::Download)));
                }
                if let Some(k) = Self::button_row(ui, iw, "prep-fetch", &items) {
                    fetch = Some(if need_dlss && k == 0 { Fix::FetchDlss } else { Fix::FetchD3d12 });
                }
            });
            if let Some(f) = fetch {
                self.fix(&f);
            }
        }
        let mut light = self.cfg.prep_light;
        let changed = glass_card(ui, w, |ui, iw| toggle_row(ui, iw, "prep-light", &mut light, t!("Deixar metade da CPU livre (--jobs)", "Leave half of the CPU free (--jobs)"), ""));
        if changed {
            self.cfg.prep_light = light;
            self.save();
        }
        self.job_panel(ui, w);
    }

    // ------------------------------------------------------------------ saves, logs

    /// A row of buttons: (label, kind, enabled, icon) each; returns the index clicked.
    fn button_row(ui: &mut Ui, w: f32, id: &str, items: &[(&str, Kind, bool, Option<Icon>)]) -> Option<usize> {
        let f = font(14., "semibold");
        let widths: Vec<f32> = items.iter().map(|(l, _, _, i)| text_width(ui, l, f.clone()) + if i.is_some() { 66. } else { 44. }).collect();
        let total: f32 = widths.iter().sum::<f32>() + 10. * (items.len().saturating_sub(1)) as f32;
        let lines = if total > w { items.len() } else { 1 };
        let r = take(ui, w, 40. * lines as f32 + 8. * (lines - 1) as f32);
        let mut picked = None;
        let mut x = r.min.x;
        let mut y = r.min.y;
        for (k, ((label, kind, enabled, icon), bw)) in items.iter().zip(&widths).enumerate() {
            if lines > 1 && k > 0 {
                x = r.min.x;
                y += 48.;
            }
            if button(ui, Rect::from_min_size(pos2(x, y), vec2(*bw, 40.)), (id, k), label, *kind, *enabled, *icon) {
                picked = Some(k);
            }
            x += bw + 10.;
        }
        picked
    }

    fn saves_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1000.);
        let data = paths::data_dir();
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 12.;
            para(ui, iw, &tf!("Pasta de dados do jogo: {}", "Game data folder: {}", data.display()), 13.5, TEXT);
            para(ui, iw, t!("O backup guarda as pastas saves e storage de cada título (sem temp, dumps e logs). Nada fora dessa pasta é alterado.", "The backup keeps each title's saves and storage folders (no temp, dumps or logs). Nothing outside that folder is changed."), 13., TEXT_MUTED);
            let backup = if self.saves_busy { t!("Trabalhando...", "Working...") } else { t!("Fazer backup agora", "Back up now") };
            match Self::button_row(ui, iw, "sv", &[(backup, Kind::Primary, !self.saves_busy, Some(Icon::Download)), (t!("Abrir pasta de dados", "Open data folder"), Kind::Secondary, true, Some(Icon::Folder)), (t!("Abrir pasta de backups", "Open backups folder"), Kind::Secondary, true, Some(Icon::Folder))]) {
                Some(0) => self.backup_saves(),
                Some(1) => paths::open_folder(&data),
                Some(2) => paths::open_folder(&paths::backups_dir()),
                _ => {}
            }
            if !self.saves_note.is_empty() {
                let note = self.saves_note.clone();
                para(ui, iw, &note, 13., TEXT);
            }
            let titles = saves::titles(&data);
            para(ui, iw, &tf!("Títulos com saves: {}", "Titles with saves: {}", if titles.is_empty() { t!("nenhum", "none").to_string() } else { titles.iter().filter_map(|t| t.file_name()).map(|n| n.to_string_lossy().into_owned()).collect::<Vec<_>>().join(", ") }), 13., TEXT_MUTED);
        });
        heading(ui, w, t!("Importar um save", "Import a save"));
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 12.;
            para(ui, iw, t!("Uma pasta ou um zip com um save: de outro PC, do menu F1 do jogo (EXPORT SAVE) ou do VILauncher (a pasta com 7952987A dentro). Antes de importar é feito um backup do save atual, e as suas configurações do jogo (imagem, controles, som) ficam.", "A folder or a zip with a save: from another PC, from the game's F1 menu (EXPORT SAVE) or from VILauncher (the folder with 7952987A inside). The current save is backed up before the import, and your game settings (picture, controls, sound) stay."), 13., TEXT_MUTED);
            match Self::button_row(ui, iw, "sv-imp", &[(t!("Importar pasta...", "Import a folder..."), Kind::Secondary, !self.saves_busy, Some(Icon::Folder)), (t!("Importar zip...", "Import a zip..."), Kind::Secondary, !self.saves_busy, Some(Icon::Download))]) {
                Some(0) => self.pick_import(true),
                Some(1) => self.pick_import(false),
                _ => {}
            }
        });
        heading(ui, w, "Backups");
        if self.backups.is_empty() {
            glass_card(ui, w, |ui, iw| para(ui, iw, t!("Nenhum backup ainda.", "No backup yet."), 13.5, TEXT_FAINT));
        }
        for (k, b) in self.backups.clone().into_iter().enumerate() {
            let r = take(ui, w, 58.);
            let p = ui.painter().clone();
            glass::panel(&p, r);
            p.text(pos2(r.min.x + 22., r.center().y), Align2::LEFT_CENTER, &b.name, font(14., "semibold"), TEXT);
            p.text(pos2(r.max.x - 150., r.center().y), Align2::RIGHT_CENTER, saves::human(b.bytes), font(12.5, "regular"), TEXT_MUTED);
            if button(ui, Rect::from_min_size(pos2(r.max.x - 134., r.center().y - 17.), vec2(116., 34.)), ("sv-restore", k), t!("Restaurar", "Restore"), Kind::Secondary, !self.saves_busy, None) {
                self.ask_restore(b.path.clone());
            }
        }
    }

    fn logs_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1040.);
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 12.;
            para(ui, iw, t!("Exportar logs junta num .zip os logs da última sessão, as variáveis usadas, o hardware detectado, as configurações e o histórico, para anexar num relato de problema. Pastas e nome de usuário são trocados por marcadores.", "Export logs puts the last session's logs, the variables used, the detected hardware, the settings and the history into a .zip to attach to a problem report. Folders and the user name are replaced by placeholders."), 13.5, TEXT_MUTED);
            let export = if self.report_busy { t!("Exportando...", "Exporting...") } else { t!("Exportar logs", "Export logs") };
            match Self::button_row(ui, iw, "lg", &[(export, Kind::Primary, !self.report_busy, Some(Icon::Download)), (t!("Abrir pasta de logs", "Open logs folder"), Kind::Secondary, true, Some(Icon::Folder)), (t!("Abrir pasta de pacotes", "Open packages folder"), Kind::Secondary, true, Some(Icon::Folder))]) {
                Some(0) => self.export_report(),
                Some(1) => paths::open_folder(&paths::logs_dir()),
                Some(2) => paths::open_folder(&paths::reports_dir()),
                _ => {}
            }
            if !self.report_note.is_empty() {
                let n = self.report_note.clone();
                para(ui, iw, &n, 13., TEXT);
            }
            if let Some((log, err, sw)) = crate::launch::last_logs() {
                let size = |p: &std::path::Path| std::fs::metadata(p).map(|m| saves::human(m.len())).unwrap_or_else(|_| "—".into());
                para(ui, iw, &tf!("Última sessão:\n{} ({})\n{} ({})\n{} ({})", "Last session:\n{} ({})\n{} ({})\n{} ({})", err.display(), size(&err), log.display(), size(&log), sw.display(), size(&sw)), 12.5, TEXT_FAINT);
            }
        });
        self.history_table(ui, w, history::KEEP, true);
        if self.job.is_some() || !self.job_log.is_empty() {
            self.job_panel(ui, w);
        }
    }

    // ------------------------------------------------------------------ settings

    fn folder_row(&mut self, ui: &mut Ui, w: f32, what: Pick, label: &str, ok: bool, note: &str) {
        let r = take(ui, w, 50.);
        let field = Rect::from_min_size(r.min, vec2(w - 140., 50.));
        let value = match what {
            Pick::Game => &mut self.game_edit,
            Pick::Repo => &mut self.repo_edit,
            Pick::Streamline => &mut self.sl_edit,
            // (moved with its own button, not typed)
            Pick::Storage => return,
        };
        let resp = text_field(ui, field, ("fld", label), value, label, Some(Icon::Folder), true);
        if resp.lost_focus() {
            let v = value.trim().to_string();
            let current = match what {
                Pick::Game => self.cfg.game_dir.clone(),
                Pick::Repo => self.repo.as_ref().map(|r| r.display().to_string()).unwrap_or_default(),
                Pick::Streamline => self.cfg.streamline_dir.clone(),
                Pick::Storage => return,
            };
            if v != current {
                self.use_folder(what, std::path::PathBuf::from(v));
            }
        }
        if button(ui, Rect::from_min_size(pos2(field.max.x + 12., r.center().y - CONTROL / 2.), vec2(128., CONTROL)), ("browse", label), t!("Procurar", "Browse"), Kind::Secondary, true, Some(Icon::Folder)) {
            self.pick(what);
        }
        ui.add_space(-6.);
        para(ui, w, note, 12.5, if ok { TEXT_MUTED } else { WARNING });
    }

    fn game_folder_block(&mut self, ui: &mut Ui, w: f32) {
        let ok = paths::valid_game(std::path::Path::new(&self.cfg.game_dir));
        let note = if ok { tf!("{} encontrado.", "{} found.", paths::GAME_EXE) } else { tf!("A pasta precisa ter {}.", "The folder must have {}.", paths::GAME_EXE) };
        self.folder_row(ui, w, Pick::Game, t!("Pasta do jogo", "Game folder"), ok, &note);
        let r = take(ui, w, 36.);
        let searching = self.search.is_some();
        if button(ui, Rect::from_min_size(r.min, vec2(244., 36.)), "search", if searching { t!("Procurando...", "Searching...") } else { t!("Procurar automaticamente", "Search automatically") }, Kind::Ghost, !searching, Some(Icon::Refresh)) {
            self.start_search();
        }
        let vil = paths::vilauncher_game_dir();
        if !vil.is_empty() && vil != self.cfg.game_dir && button(ui, Rect::from_min_size(pos2(r.min.x + 254., r.min.y), vec2(234., 36.)), "use-vil", t!("Usar a pasta do VILauncher", "Use VILauncher's folder"), Kind::Ghost, true, None) {
            self.use_folder(Pick::Game, std::path::PathBuf::from(vil));
        }
        for (k, g) in self.found_games.clone().into_iter().enumerate() {
            let r = take(ui, w, 56.);
            if section_row(ui, r, ("found", k), Icon::Folder, &g.display().to_string(), t!("Encontrado", "Found"), Status { text: t!("Usar", "Use"), color: Some(ACCENT) }, true) {
                self.use_folder(Pick::Game, g);
            }
        }
    }

    fn settings_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(940.);
        heading(ui, w, t!("Pastas", "Folders"));
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 12.;
            self.game_folder_block(ui, iw);
            let repo_ok = self.repo.is_some();
            let portable_dir = self.install.as_ref().filter(|i| i.portable()).map(|i| i.dir().display().to_string());
            let note = if let (false, Some(d)) = (repo_ok, &portable_dir) {
                tf!("Opcional. Modo portátil: victory.exe em {d} (o da versão). Escolha um repositório só para compilar do código.", "Optional. Portable mode: victory.exe in {d} (the release's). Choose a repository only to build from source.")
            } else if repo_ok { t!("Repositório do Project Alpha (victory.exe em target\\release, menu F1 em victory-settings.txt).", "Project Alpha repository (victory.exe in target\\release, F1 menu in victory-settings.txt).").to_string() } else { t!("Repositório não encontrado: escolha a pasta com Cargo.toml e apps\\victory.", "Repository not found: choose the folder with Cargo.toml and apps\\victory.").to_string() };
            self.folder_row(ui, iw, Pick::Repo, t!("Repositório", "Repository"), repo_ok || portable_dir.is_some(), &note);
            let sl = paths::find_streamline(&self.cfg.streamline_dir, self.repo.as_deref());
            let note = match &sl {
                Some(p) => tf!("Streamline em uso: {}", "Streamline in use: {}", p.display()),
                None => tf!("sl.interposer.dll não encontrado (padrão: {}). Vazio = padrão.", "sl.interposer.dll not found (default: {}). Empty = default.", paths::default_streamline(self.repo.as_deref()).display()),
            };
            self.folder_row(ui, iw, Pick::Streamline, t!("Pasta do Streamline (DLSS)", "Streamline folder (DLSS)"), sl.is_some(), &note);
            hairline(ui, iw);
            // where the big folders live, and the way to move them off a full drive
            let r = take(ui, iw, 22.);
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, t!("Cache de shaders, saves e logs", "Shader cache, saves and logs"), font(14., "semibold"), TEXT);
            para(ui, iw, &tf!("Cache de shaders: {}\nDados e saves: {}\nLogs: {}", "Shader cache: {}\nData and saves: {}\nLogs: {}", paths::cache_dir().display(), paths::data_dir().display(), paths::logs_dir().display()), 12.5, TEXT_FAINT);
            para(ui, iw, t!("O cache de shaders passa de 3 GB. Se o disco do Windows estiver cheio, mova tudo para outro disco: o launcher copia, confere e só depois apaga o original. A pasta do jogo é escolhida acima e pode ficar em qualquer disco.", "The shader cache goes past 3 GB. If the Windows drive is full, move it all to another drive: the launcher copies, checks and only then removes the original. The game folder is chosen above and can be on any drive."), 12.5, TEXT_MUTED);
            let label = if self.storage_busy { t!("Movendo...", "Moving...") } else { t!("Mover para outra pasta...", "Move to another folder...") };
            let r = take(ui, iw, 38.);
            if button(ui, Rect::from_min_size(r.min, vec2(250., 38.)), "storage-move", label, Kind::Secondary, !self.storage_busy, Some(Icon::Folder)) {
                self.pick(Pick::Storage);
            }
            if !self.storage_note.is_empty() {
                let note = self.storage_note.clone();
                para(ui, iw, &note, 13., if self.storage_busy { TEXT_MUTED } else { TEXT });
            }
        });

        heading(ui, w, t!("Opções", "Options"));
        let mut c = self.cfg.clone();
        let mut lang_pick = None;
        let (changed, mnk_flip, wizard) = glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 14.;
            let r = take(ui, iw, 36.);
            ui.painter().text(pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, "Idioma / Language", font(14., "semibold"), TEXT);
            let sel = usize::from(crate::i18n::en());
            if let Some(k) = segmented(ui, Rect::from_min_size(pos2(r.max.x - 260., r.min.y), vec2(260., 36.)), "opt-lang", &["Português", "English"], Some(sel), true) {
                lang_pick = Some(if k == 1 { crate::i18n::Lang::En } else { crate::i18n::Lang::PtBr });
            }
            hairline(ui, iw);
            let mut changed = toggle_row(ui, iw, "opt-upd", &mut c.check_updates, t!("Procurar atualizações no GitHub ao abrir", "Check GitHub for updates at start"), "");
            hairline(ui, iw);
            changed |= toggle_row(ui, iw, "opt-min", &mut c.minimize_on_play, t!("Minimizar o launcher enquanto o jogo roda", "Minimize the launcher while the game runs"), "");
            hairline(ui, iw);
            changed |= toggle_row(ui, iw, "opt-light", &mut c.prep_light, t!("Preparação de shaders deixa metade da CPU livre", "Shader preparation leaves half of the CPU free"), "");
            hairline(ui, iw);
            let mnk_flip = toggle_row(ui, iw, "opt-mnk", &mut c.mnk, t!("Jogar com teclado e mouse", "Play with keyboard and mouse"), t!("Liga VICTORY_MNK e usa as teclas da página Teclado e mouse. Vale no próximo início.", "Turns on VICTORY_MNK and uses the keys of the Keyboard and mouse page. Applies at the next start."));
            let r = take(ui, iw, 40.);
            let wizard = button(ui, Rect::from_min_size(r.min, vec2(244., 40.)), "wiz-again", t!("Abrir o assistente inicial", "Open the first-run wizard"), Kind::Secondary, true, Some(Icon::Info));
            (changed, mnk_flip, wizard)
        });
        if changed {
            self.cfg.check_updates = c.check_updates;
            self.cfg.minimize_on_play = c.minimize_on_play;
            self.cfg.prep_light = c.prep_light;
            self.save();
        }
        if mnk_flip {
            self.set_mnk(c.mnk);
        }
        if let Some(l) = lang_pick {
            self.set_lang(l);
        }
        if wizard {
            self.wizard_step = 0;
            self.page = Page::Wizard;
        }

        heading(ui, w, t!("Relatórios das sessões", "Session reports"));
        self.sessions_card(ui, w);

        heading(ui, w, t!("Atualizações", "Updates"));
        let text = match &self.update {
            _ if self.update_busy => t!("Procurando...", "Searching...").to_string(),
            None => t!("Ainda não verificado.", "Not checked yet.").to_string(),
            Some(Err(e)) => tf!("Não foi possível verificar: {e}", "Could not check: {e}"),
            Some(Ok(i)) if i.has_news() => match (&i.release, i.commits_ahead) {
                (Some((tag, _)), _) => tf!("Nova versão do launcher disponível: {tag}.", "New launcher version available: {tag}."),
                (None, Some(n)) => tf!("{n} commit(s) novos no GitHub (branch {}).", "{n} new commit(s) on GitHub (branch {}).", i.branch),
                _ => String::new(),
            },
            Some(Ok(i)) => match i.commits_ahead {
                Some(_) => tf!("Em dia com o GitHub (branch {}).", "Up to date with GitHub (branch {}).", i.branch),
                None if self.repo.is_none() => t!("Em dia: nenhuma versão nova no GitHub.", "Up to date: no new version on GitHub.").to_string(),
                None => t!("Nenhuma versão nova. (Commits locais não comparados: branch ou commit desconhecido no GitHub.)", "No new version. (Local commits not compared: branch or commit unknown to GitHub.)").to_string(),
            },
        };
        let page = match &self.update {
            Some(Ok(i)) => i.release.as_ref().map(|r| r.1.clone()).unwrap_or_else(|| i.commits_url.clone()),
            _ => format!("{}/releases", app::GITHUB_URL),
        };
        let busy = self.update_busy;
        let picked = glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 12.;
            para(ui, iw, &text, 13.5, TEXT);
            Self::button_row(ui, iw, "upd", &[(t!("Verificar agora", "Check now"), Kind::Secondary, !busy, Some(Icon::Refresh)), (t!("Abrir página", "Open page"), Kind::Secondary, true, Some(Icon::Link))])
        });
        match picked {
            Some(0) => self.check_update(),
            Some(1) => paths::open_url(&page),
            _ => {}
        }
    }

    // ------------------------------------------------------------------ installation

    fn setup_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1000.);
        if self.prereqs.is_none() && self.use_source && !self.prereqs_busy {
            self.check_prereqs();
        }
        self.gpu_card(ui, w);
        heading(ui, w, t!("Como você usa o Project Alpha", "How you use Project Alpha"));
        let r = take(ui, w, 38.);
        let portable = self.install.as_ref().is_some_and(|i| i.portable());
        let sel = usize::from(self.use_source || (!portable && self.repo.is_some() && self.use_source));
        if let Some(k) = segmented(ui, Rect::from_min_size(r.min, vec2(520f32.min(w), 38.)), "setup-mode", &[t!("Versão pronta (recomendado)", "Ready-made release (recommended)"), t!("Código-fonte (desenvolvedor)", "Source code (developer)")], Some(sel), true) {
            self.use_source = k == 1;
            if self.use_source && self.prereqs.is_none() {
                self.check_prereqs();
            }
        }
        if self.use_source {
            self.source_card(ui, w);
        } else {
            glass_card(ui, w, |ui, iw| {
                let text = match (&self.install, &self.runtime_version) {
                    (Some(i), Some(v)) if i.portable() => tf!("A versão pronta já traz o victory.exe ({v}). Não precisa de Rust nem de compilar.", "The ready-made release already includes victory.exe ({v}). No Rust or building needed."),
                    (Some(i), _) if !i.portable() => tf!("Usando o código-fonte em {}.", "Using the source in {}.", i.dir().display()),
                    _ => t!("Baixe a versão pronta na página de versões do GitHub e extraia o .zip inteiro numa pasta (fora de Arquivos de Programas).", "Download the ready-made release from the GitHub releases page and extract the whole .zip into a folder (outside Program Files).").to_string(),
                };
                para(ui, iw, &text, 13.5, TEXT_MUTED);
            });
        }
        heading(ui, w, t!("Tudo pronto?", "All set?"));
        self.summary_card(ui, w);
        if self.job.is_some() || !self.job_log.is_empty() {
            self.job_panel(ui, w);
        }
    }

    /// The GPU files: what this card needs, from where, how big, installed or not.
    fn gpu_card(&mut self, ui: &mut Ui, w: f32) {
        let needs = self.gpu_needs();
        let missing = self.gpu_missing();
        let total: u32 = missing.iter().map(|p| p.size_mb()).sum();
        let busy = self.job.is_some();
        let mut act = None;
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 10.;
            let r = take(ui, iw, 24.);
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, t!("Arquivos da placa de vídeo", "Graphics card files"), font(16., "semibold"), TEXT);
            para(ui, iw, t!("O victory.exe baixa estes arquivos das fontes oficiais (NVIDIA, AMD, Microsoft), só quando você clica.", "victory.exe downloads these files from their official sources (NVIDIA, AMD, Microsoft), only when you click."), 12.5, TEXT_MUTED);
            if needs.is_empty() {
                para(ui, iw, t!("Lendo o hardware...", "Reading the hardware..."), 13., TEXT_MUTED);
            }
            for n in &needs {
                hairline(ui, iw);
                let r = take(ui, iw, 40.);
                let p = ui.painter().clone();
                let tf = font(14., "semibold");
                p.text(pos2(r.min.x, r.min.y + 11.), Align2::LEFT_CENTER, n.piece.title(), tf, TEXT);
                let sub = tf!("{} · ~{} MB · victory.exe {}", "{} · ~{} MB · victory.exe {}", n.piece.source(), n.piece.size_mb(), n.piece.cmd());
                p.text(pos2(r.min.x, r.min.y + 30.), Align2::LEFT_CENTER, sub, font(12., "regular"), TEXT_FAINT);
                let (txt, tone) = match (n.present, n.required) {
                    (true, _) => (t!("Instalado", "Installed"), SUCCESS),
                    (false, true) => (t!("Falta", "Missing"), DANGER),
                    (false, false) => (t!("Recomendado", "Recommended"), WARNING),
                };
                let cw = glass::chip_width(ui, txt, true);
                glass::chip(&p, pos2(r.max.x - cw, r.center().y), txt, Some(tone));
            }
            if let Some((ok, line)) = &self.upscaler {
                hairline(ui, iw);
                para(ui, iw, &tf!("Verificação do DLSS (victory.exe upscaler-check): {}", "DLSS check (victory.exe upscaler-check): {}", if *ok { t!("OK", "OK") } else { t!("com avisos", "with warnings") }), 13., if *ok { SUCCESS } else { WARNING });
                para(ui, iw, line, 12., TEXT_FAINT);
            }
            let install = if missing.is_empty() { t!("Tudo instalado", "All installed").to_string() } else { tf!("Instalar tudo que falta (~{total} MB)", "Install everything missing (~{total} MB)") };
            let has_dlss = needs.iter().any(|n| n.piece == crate::setup::Piece::Dlss && n.present);
            let items: Vec<(&str, Kind, bool, Option<Icon>)> = vec![
                (&install, Kind::Primary, !missing.is_empty() && !busy, Some(Icon::Download)),
                (if self.upscaler_busy { t!("Verificando...", "Checking...") } else { t!("Verificar DLSS", "Check DLSS") }, Kind::Secondary, has_dlss && !self.upscaler_busy && self.has_command("upscaler-check"), Some(Icon::Check)),
            ];
            act = Self::button_row(ui, iw, "gpu-act", &items);
        });
        match act {
            Some(0) => self.ask_install_missing(),
            Some(1) => self.verify_gpu(),
            _ => {}
        }
    }

    /// The developer path: prerequisites, the source folder, get/build/update.
    fn source_card(&mut self, ui: &mut Ui, w: f32) {
        let mut act: Option<(u8, String)> = None;
        let prereqs = self.prereqs.clone();
        let busy = self.job.is_some();
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 10.;
            let r = take(ui, iw, 30.);
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, t!("Pré-requisitos", "Prerequisites"), font(16., "semibold"), TEXT);
            if button(ui, Rect::from_min_size(pos2(r.max.x - 150., r.min.y - 3.), vec2(150., 36.)), "pre-again", if self.prereqs_busy { t!("Verificando...", "Checking...") } else { t!("Verificar de novo", "Check again") }, Kind::Ghost, !self.prereqs_busy, Some(Icon::Refresh)) {
                act = Some((0, String::new()));
            }
            match &prereqs {
                None => {
                    para(ui, iw, t!("Verificando Git, Rust, Visual Studio Build Tools e o Windows SDK...", "Checking Git, Rust, Visual Studio Build Tools and the Windows SDK..."), 13., TEXT_MUTED);
                }
                Some(p) => {
                    for t in &p.tools {
                        hairline(ui, iw);
                        let r = take(ui, iw, 40.);
                        let pnt = ui.painter().clone();
                        pnt.text(pos2(r.min.x, r.min.y + 11.), Align2::LEFT_CENTER, t.name, font(14., "semibold"), TEXT);
                        let sub = t.found.clone().unwrap_or_else(|| t.page.to_string());
                        pnt.text(pos2(r.min.x, r.min.y + 30.), Align2::LEFT_CENTER, fit(ui, &sub, font(12., "regular"), iw - 260.), font(12., "regular"), TEXT_FAINT);
                        if t.found.is_some() {
                            let cw = glass::chip_width(ui, t!("Instalado", "Installed"), true);
                            glass::chip(&pnt, pos2(r.max.x - cw, r.center().y), t!("Instalado", "Installed"), Some(SUCCESS));
                        } else if t.id != "cargo" {
                            let label = if t.winget.is_some() && p.winget.is_some() { t!("Instalar", "Install") } else { t!("Abrir página", "Open page") };
                            if button(ui, Rect::from_min_size(pos2(r.max.x - 150., r.center().y - 17.), vec2(150., 34.)), ("pre-inst", t.id), label, Kind::Secondary, !busy, Some(Icon::Download)) {
                                act = Some((1, t.id.to_string()));
                            }
                        } else {
                            let cw = glass::chip_width(ui, t!("Vem com o Rust", "Comes with Rust"), true);
                            glass::chip(&pnt, pos2(r.max.x - cw, r.center().y), t!("Vem com o Rust", "Comes with Rust"), Some(WARNING));
                        }
                    }
                    hairline(ui, iw);
                    let disk = match p.free_gb {
                        Some(g) => tf!("Espaço livre: {g:.0} GB (precisa de ~{:.0} GB)", "Free space: {g:.0} GB (needs ~{:.0} GB)", crate::setup::NEED_GB),
                        None => t!("Espaço livre: ?", "Free space: ?").to_string(),
                    };
                    para(ui, iw, &disk, 13., if p.free_gb.is_some_and(|g| g < crate::setup::NEED_GB) { WARNING } else { TEXT_MUTED });
                    if p.all_found() {
                        para(ui, iw, t!("Tudo pronto para compilar.", "Everything is ready to build."), 13., SUCCESS);
                    }
                    if p.winget.is_none() {
                        para(ui, iw, t!("winget não encontrado: \"Abrir página\" leva aos instaladores oficiais.", "winget not found: \"Open page\" takes you to the official installers."), 12., TEXT_FAINT);
                    }
                    para(ui, iw, t!("O canal do Rust vem do rust-toolchain.toml do repositório: o rustup o instala na primeira compilação.", "The Rust channel comes from the repository's rust-toolchain.toml: rustup installs it on the first build."), 12., TEXT_FAINT);
                }
            }
        });
        let repo = self.repo.clone();
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 10.;
            let r = take(ui, iw, 50.);
            text_field(ui, Rect::from_min_size(r.min, vec2(iw, 50.)), "src-dir", &mut self.source_edit, t!("Pasta do código-fonte", "Source folder"), Some(Icon::Folder), !busy);
            let has_src = std::path::Path::new(self.source_edit.trim()).join("Cargo.toml").is_file();
            let get = if has_src { t!("Compilar", "Build") } else { t!("Baixar e compilar", "Get and build") };
            let items: Vec<(&str, Kind, bool, Option<Icon>)> = vec![
                (get, Kind::Primary, !busy, Some(Icon::Download)),
                (t!("Atualizar código-fonte", "Update the source"), Kind::Secondary, repo.is_some() && !busy, Some(Icon::Refresh)),
            ];
            match Self::button_row(ui, iw, "src-act", &items) {
                Some(0) => act = Some((2, String::new())),
                Some(1) => act = Some((3, String::new())),
                _ => {}
            }
            para(ui, iw, t!("Baixar: git clone --depth 1 de github.com/thementorswtor/PROJECT_ALPHA (ou o .zip do GitHub sem o Git). Compilar: cargo build --release -p victory --locked, alguns minutos e bastante CPU/RAM. Atualizar: git pull --ff-only (nada local é descartado) e compila de novo.", "Get: git clone --depth 1 from github.com/thementorswtor/PROJECT_ALPHA (or GitHub's .zip without Git). Build: cargo build --release -p victory --locked, a few minutes and a lot of CPU/RAM. Update: git pull --ff-only (nothing local is discarded) and build again."), 12., TEXT_FAINT);
            // a build's progress
            if self.job.as_ref().is_some_and(|j| j.kind == crate::jobs::Kind::Build) && self.build_total > 0 {
                let done = self.build_done.min(self.build_total);
                let f = done as f32 / self.build_total as f32;
                let secs = self.job.as_ref().map_or(0, |j| j.started.elapsed().as_secs());
                let eta = if done > 10 { (secs as f32 / f.max(0.01) - secs as f32).max(0.) as u64 } else { 0 };
                let pr = take(ui, iw, 8.);
                progress(ui.painter(), pr, Some(f), 0.);
                let line = if eta > 0 { tf!("{done} de ~{} pacotes · faltam ~{}", "{done} of ~{} packages · ~{} left", self.build_total, history::duration(eta)) } else { tf!("{done} de ~{} pacotes", "{done} of ~{} packages", self.build_total) };
                para(ui, iw, &line, 12.5, TEXT_MUTED);
            }
            // a failure: the last lines, a fix, copy
            if let Some((false, _)) = &self.job_result {
                let lines: Vec<String> = self.job_log.iter().rev().take(12).rev().cloned().collect();
                if let Some(h) = crate::setup::build_hint(&lines) {
                    para(ui, iw, h, 13., WARNING);
                }
                let r = take(ui, iw, 36.);
                if button(ui, Rect::from_min_size(r.min, vec2(160., 36.)), "copy-err", t!("Copiar erro", "Copy error"), Kind::Ghost, !lines.is_empty(), Some(Icon::Link)) {
                    ui.ctx().copy_text(lines.join("\n"));
                }
            }
        });
        if !self.setup_note.0.is_empty() {
            let (t, l) = self.setup_note.clone();
            para(ui, w, &t, 13., level_color(l));
        }
        match act {
            Some((0, _)) => {
                self.prereqs = None;
                self.check_prereqs();
            }
            Some((1, id)) => self.install_tool(&id),
            Some((2, _)) => self.get_source(),
            Some((3, _)) => self.update_source(),
            _ => {}
        }
    }

    /// "Tudo pronto": game, victory.exe, upscaler, D3D12, controller, settings; Jogar.
    fn summary_card(&mut self, ui: &mut Ui, w: f32) {
        let game_ok = paths::valid_game(std::path::Path::new(&self.cfg.game_dir));
        let exe = match (&self.install, self.exe_present()) {
            (Some(i), true) if i.portable() => tf!("incluído na versão ({})", "included in the release ({})", self.runtime_version.clone().unwrap_or_else(|| "?".into())),
            (Some(i), true) => tf!("compilado no commit {}", "built at commit {}", i.repo().and_then(crate::update::local_head).map(|(_, s)| s.chars().take(12).collect::<String>()).unwrap_or_else(|| "?".into())),
            _ => t!("não encontrado", "not found").into(),
        };
        let needs = self.gpu_needs();
        let up = needs.iter().find(|n| n.piece != crate::setup::Piece::D3d12);
        let up_text = match (up, &self.upscaler) {
            (Some(n), Some((true, _))) if n.present => tf!("{} instalado e verificado", "{} installed and checked", n.piece.title()),
            (Some(n), _) if n.present => tf!("{} instalado", "{} installed", n.piece.title()),
            (Some(n), _) => tf!("{} não instalado", "{} not installed", n.piece.title()),
            _ => "?".into(),
        };
        let d3d = needs.iter().find(|n| n.piece == crate::setup::Piece::D3d12).map(|n| if n.present { t!("instalado", "installed") } else if n.required { t!("falta (necessário no Windows 10)", "missing (needed on Windows 10)") } else { t!("o do Windows (opcional)", "Windows' own (optional)") }).unwrap_or("?");
        let pad = self.pads.first().map(|p| p.name.clone()).unwrap_or_else(|| if self.cfg.mnk { t!("teclado e mouse", "keyboard and mouse").into() } else { t!("nenhum conectado", "none connected").into() });
        let settings = format!("{}, DLSS {}, {} {}", self.cfg.console, config::label(&DLSS, &self.cfg.dlss), t!("geração de quadros", "frame generation"), config::label(&FRAMEGEN, &self.cfg.framegen));
        let rows = [
            (t!("Pasta do jogo", "Game folder"), if game_ok { self.cfg.game_dir.clone() } else { t!("não escolhida", "not chosen").into() }, game_ok),
            ("victory.exe", exe, self.exe_present()),
            (t!("Upscaler", "Upscaler"), up_text, up.is_some_and(|n| n.present)),
            ("Direct3D 12", d3d.to_string(), needs.iter().any(|n| n.piece == crate::setup::Piece::D3d12 && (n.present || !n.required))),
            (t!("Controle", "Controller"), pad, true),
            (t!("Configurações", "Settings"), settings, true),
        ];
        // No PLAY here: playing belongs to Jogar and to the wizard's last step, after the shaders
        // (PRODUCT.md: one step at a time, nothing that skips ahead).
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 8.;
            for (k, v, ok) in &rows {
                let r = take(ui, iw, 24.);
                let p = ui.painter().clone();
                dot(&p, pos2(r.min.x + 5., r.center().y), if *ok { SUCCESS } else { WARNING });
                p.text(pos2(r.min.x + 20., r.center().y), Align2::LEFT_CENTER, *k, font(13.5, "semibold"), TEXT);
                p.text(pos2(r.min.x + 180., r.center().y), Align2::LEFT_CENTER, fit(ui, v, font(13., "regular"), iw - 190.), font(13., "regular"), TEXT_MUTED);
            }
        });
    }

    // ------------------------------------------------------------------ session reports

    /// The session-report switch (on by default), what is sent, the preview, "Apagar meus dados".
    fn sessions_card(&mut self, ui: &mut Ui, w: f32) {
        let mut on = self.cfg.share_sessions;
        let mut act = None;
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 12.;
            if toggle_row(
                ui,
                iw,
                "share-sessions",
                &mut on,
                t!("Enviar relatórios das sessões para ajudar a otimizar o Project Alpha", "Send session reports to help optimize Project Alpha"),
                t!(
                    "Ligado por padrão; desligue quando quiser. Depois de cada sessão vai para o servidor do projeto: o hardware (GPU, VRAM, RAM, CPU, Windows), as configurações usadas, o tipo de controle, a duração, o motivo do fim, o FPS, a VRAM usada e um trecho do log (avisos, erros e o final). Sem nome de usuário, nome do PC, pastas ou e-mails: são trocados por marcadores antes de sair.",
                    "On by default; turn it off any time. After each session it goes to the project's server: the hardware (GPU, VRAM, RAM, CPU, Windows), the settings used, the controller type, the duration, why it ended, the FPS, the VRAM used and part of the log (warnings, errors and the end). No user name, PC name, folders or e-mails: they are replaced by placeholders before anything leaves."
                ),
            ) {
                act = Some(0);
            }
            let label = if self.report_preview.is_some() { t!("Esconder", "Hide") } else { t!("Ver o que será enviado", "See what will be sent") };
            match Self::button_row(ui, iw, "sess", &[(label, Kind::Secondary, true, Some(Icon::Info)), (t!("Apagar meus dados", "Delete my data"), Kind::Ghost, !self.ai_server().is_empty(), Some(Icon::Close))]) {
                Some(0) => act = Some(1),
                Some(1) => act = Some(2),
                _ => {}
            }
            if !self.sessions_note.0.is_empty() {
                let (t, l) = self.sessions_note.clone();
                para(ui, iw, &t, 12.5, level_color(l));
            }
            if let Some(text) = &self.report_preview {
                let r = take(ui, iw, 280.);
                ui.painter().rect_filled(r, RADIUS_MD, INSET);
                ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink(12.)), |ui| {
                    egui::ScrollArea::vertical().id_salt("sess-preview").auto_shrink([false, false]).show(ui, |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(text).color(TEXT_MUTED).font(egui::FontId::monospace(11.5))).wrap());
                    });
                });
            }
        });
        match act {
            Some(0) => self.set_share_sessions(on),
            Some(1) => {
                if self.report_preview.is_some() {
                    self.report_preview = None;
                } else {
                    self.sessions_preview();
                }
            }
            Some(2) => self.sessions_delete(),
            _ => {}
        }
    }

    // ------------------------------------------------------------------ about

    fn about_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(940.);
        let text = tf!(
            "Launcher do fork Project Alpha, baseado no VIctory-NVIDIA (trustno1-coder) e para placas de 8 GB e PCs de 16 GB.\n\nAdaptado do launcher do ScarlettPort (ZigZagBoi1/ScarlettPort, GPL): verificação, saves, atualizações e relatório. Licença GPL-3.0-or-later.\nO DLSS e o Streamline são da NVIDIA e o D3D12 Agility é da Microsoft, sob as licenças deles; o launcher só os baixa quando você pede.\n\nÍcones do Discord e do GitHub: Simple Icons (CC0 1.0). Versão {}.",
            "Launcher of the Project Alpha fork, based on VIctory-NVIDIA (trustno1-coder) and made for 8 GB cards and 16 GB PCs.\n\nAdapted from ScarlettPort's launcher (ZigZagBoi1/ScarlettPort, GPL): checks, saves, updates and report. Licence GPL-3.0-or-later.\nDLSS and Streamline are NVIDIA's and the D3D12 Agility runtime is Microsoft's, under their licences; the launcher only downloads them when you ask.\n\nDiscord and GitHub icons: Simple Icons (CC0 1.0). Version {}.",
            app::VERSION
        );
        let cover_tex = self.art.cover.clone();
        glass::glass_card_styled(ui, w, PAD_CARD, Style::CARD, |ui, iw| {
            let img = if iw > 640. { 200. } else { 140. };
            let tx = img + 28.;
            let tw = iw - tx;
            let th = text_height(ui, &text, 13.5, tw);
            let r = take(ui, iw, (th + 120.).max(img));
            let p = ui.painter().clone();
            if let Some(tex) = &cover_tex {
                let ir = Rect::from_min_size(r.min, vec2(img, img));
                p.add(egui::epaint::Shadow { offset: [0, 8], blur: 22, spread: 0, color: black(0.45) }.as_shape(ir, 18.));
                cover(ui, tex, ir, RADIUS_CARD, Color32::WHITE);
                glass::rim(&p, ir, RADIUS_CARD, Color32::WHITE, 0.4);
            }
            p.text(pos2(r.min.x + tx, r.min.y + 14.), Align2::LEFT_CENTER, "Project Alpha", font(24., "bold"), TEXT);
            para_at(&p, pos2(r.min.x + tx, r.min.y + 40.), tw, &text, 13.5, TEXT_MUTED);
            let by = r.max.y - 46.;
            let mut x = r.min.x + tx;
            if glass::brand_button(ui, Rect::from_min_size(pos2(x, by), vec2(46., 46.)), "about-dc", Brand::Discord, "Discord") {
                paths::open_url(app::DISCORD_URL);
            }
            x += 56.;
            if glass::brand_button(ui, Rect::from_min_size(pos2(x, by), vec2(46., 46.)), "about-gh", Brand::GitHub, "GitHub") {
                paths::open_url(app::GITHUB_URL);
            }
            x += 66.;
            for (k, (label, url)) in [("VIctory-NVIDIA", app::VICTORY_URL), ("ScarlettPort", app::SCARLETTPORT_URL)].into_iter().enumerate() {
                let bw = text_width(ui, label, font(14., "semibold")) + 64.;
                if x + bw > r.max.x {
                    break;
                }
                if button(ui, Rect::from_min_size(pos2(x, by + 3.), vec2(bw, 40.)), ("about", k), label, Kind::Secondary, true, Some(Icon::Link)) {
                    paths::open_url(url);
                }
                x += bw + 10.;
            }
        });
    }

    // ------------------------------------------------------------------ advanced

    fn advanced_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1040.);
        glass::glass_card_styled(ui, w, PAD_CARD, Style::CARD.rimmed(WARNING), |ui, iw| {
            let r = take(ui, iw, 24.);
            icon(ui.painter(), Icon::Warning, pos2(r.min.x + 9., r.center().y), 17., WARNING);
            ui.painter().text(pos2(r.min.x + 28., r.center().y), Align2::LEFT_CENTER, t!("Para quem sabe o que está mudando", "For those who know what they are changing"), font(15., "semibold"), WARNING);
            ui.add_space(-4.);
            para(ui, iw, t!("Toda variável VICTORY_* que o runtime lê, com a descrição tirada do código. Os valores daqui valem por último, por cima das regras do launcher, do VILauncher e do menu F1. Mudanças sem saber o efeito podem quebrar o jogo ou esgotar a memória: em dúvida, \"Restaurar tudo\".", "Every VICTORY_* variable the runtime reads, with the description taken from the code. Values set here apply last, over the launcher's rules, VILauncher and the F1 menu. Changes without knowing their effect can break the game or run out of memory: when in doubt, \"Restore all\"."), 13., TEXT_MUTED);
        });
        let r = take(ui, w, 40.);
        if button(ui, Rect::from_min_size(r.min, vec2(330., 40.)), "adv-source", t!("Usar o código-fonte (desenvolvedor)", "Use the source code (developer)"), Kind::Secondary, true, Some(Icon::Folder)) {
            self.use_source = true;
            self.page = Page::Setup;
            self.prereqs = None;
        }
        let n_over = self.cfg.overrides.len();
        let r = take(ui, w, 50.);
        let reset = tf!("Restaurar tudo ({n_over})", "Restore all ({n_over})");
        let bw = [118., 118., text_width(ui, &reset, font(14., "semibold")) + 66.];
        let field_w = (r.width() - bw.iter().sum::<f32>() - 36.).max(200.);
        text_field(ui, Rect::from_min_size(r.min, vec2(field_w, 50.)), "adv-search", &mut self.adv_search, t!("Procurar (nome ou descrição)", "Search (name or description)"), Some(Icon::Search), true);
        let mut x = r.min.x + field_w + 12.;
        if button(ui, Rect::from_min_size(pos2(x, r.center().y - 20.), vec2(bw[0], 40.)), "adv-export", t!("Exportar", "Export"), Kind::Secondary, n_over > 0, Some(Icon::Download)) {
            self.export_preset();
        }
        x += bw[0] + 12.;
        if button(ui, Rect::from_min_size(pos2(x, r.center().y - 20.), vec2(bw[1], 40.)), "adv-import", t!("Importar", "Import"), Kind::Secondary, true, Some(Icon::Folder)) {
            self.import_preset();
        }
        x += bw[1] + 12.;
        if button(ui, Rect::from_min_size(pos2(x, r.center().y - 20.), vec2(bw[2], 40.)), "adv-reset", &reset, Kind::Ghost, n_over > 0, Some(Icon::Refresh)) {
            self.confirm(t!("Restaurar todas as variáveis?", "Restore all variables?"), &tf!("As {n_over} variável(is) alteradas aqui voltam ao que as regras, o VILauncher e o menu F1 decidem.", "The {n_over} variable(s) changed here go back to what the rules, VILauncher and the F1 menu decide."), t!("Restaurar tudo", "Restore all"), Action::ResetOverrides);
        }

        let cat = crate::switches::catalog();
        if cat.is_empty() {
            glass_card(ui, w, |ui, iw| para(ui, iw, t!("O catálogo de variáveis está vazio (gere com ProjectAlpha.exe --gen-switches <repo>).", "The variable catalog is empty (make it with ProjectAlpha.exe --gen-switches <repo>)."), 13.5, WARNING));
            return;
        }
        let q = self.adv_search.trim().to_lowercase();
        let hit = |s: &crate::switches::Switch| q.is_empty() || s.name.to_lowercase().contains(&q) || s.description.to_lowercase().contains(&q);
        // overrides not in the catalog first, so they can be cleared too
        let unknown: Vec<(String, String)> = self.cfg.overrides.iter().filter(|(k, _)| crate::switches::find(k).is_none()).map(|(k, v)| (k.clone(), v.clone())).collect();
        if !unknown.is_empty() {
            heading(ui, w, t!("Fora do catálogo", "Not in the catalog"));
            glass_card(ui, w, |ui, iw| {
                for (k, v) in &unknown {
                    let r = take(ui, iw, 36.);
                    let f = font(13.5, "semibold");
                    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, format!("{k} = {v}"), f, TEXT);
                    if button(ui, Rect::from_min_size(pos2(r.max.x - 104., r.min.y + 2.), vec2(104., 32.)), ("adv-unk", k), t!("Tirar", "Remove"), Kind::Ghost, true, None) {
                        self.set_override(k, None);
                    }
                }
            });
        }
        let (base, menu) = self.adv_base();
        let mut groups: Vec<(&str, Vec<&crate::switches::Switch>)> = Vec::new();
        for s in cat.iter().filter(|s| hit(s)) {
            match groups.last_mut() {
                Some((g, v)) if *g == s.group => v.push(s),
                _ => groups.push((&s.group, vec![s])),
            }
        }
        let shown: usize = groups.iter().map(|(_, v)| v.len()).sum();
        let r = take(ui, w, 20.);
        ui.painter().text(pos2(r.min.x + 4., r.center().y), Align2::LEFT_CENTER, tf!("{shown} de {} variáveis · {} grupos · {n_over} alterada(s)", "{shown} of {} variables · {} groups · {n_over} changed", cat.len(), groups.len()), font(12.5, "regular"), TEXT_FAINT);
        let searching = !q.is_empty();
        let mut budget = 120; // rows drawn at most while searching broadly
        for (g, items) in groups {
            let over = items.iter().filter(|s| self.cfg.overrides.contains_key(&s.name)).count();
            let open = self.adv_open.contains(g) || (searching && items.len() <= 40);
            let r = take(ui, w, 52.);
            let id = ui.id().with(("adv-g", g));
            let resp = ui.interact(r, id, Sense::click());
            let h = ui.ctx().animate_bool_with_time(id, resp.hovered(), QUICK);
            let p = ui.painter().clone();
            glass::paint(&p, r, RADIUS_CARD, &Style::CARD.hovered(h));
            let chev = r.min.x + 24.;
            if open {
                p.add(egui::Shape::line(vec![pos2(chev - 5., r.center().y - 2.), pos2(chev, r.center().y + 3.), pos2(chev + 5., r.center().y - 2.)], Stroke::new(1.7_f32, TEXT_MUTED)));
            } else {
                icon(&p, Icon::Chevron, pos2(chev, r.center().y), 13., TEXT_MUTED);
            }
            p.text(pos2(r.min.x + 44., r.center().y), Align2::LEFT_CENTER, g, font(14.5, "semibold"), TEXT);
            let mut cx = r.max.x - 16.;
            let count = format!("{}", items.len());
            cx -= glass::chip_width(ui, &count, false);
            glass::chip(&p, pos2(cx, r.center().y), &count, None);
            if over > 0 {
                let t = tf!("{over} alterada(s)", "{over} changed");
                cx -= glass::chip_width(ui, &t, true) + 8.;
                glass::chip(&p, pos2(cx, r.center().y), &t, Some(ACCENT));
            }
            hand(ui, &resp);
            if resp.clicked() {
                if self.adv_open.contains(g) {
                    self.adv_open.remove(g);
                } else {
                    self.adv_open.insert(g.to_string());
                }
            }
            if !open {
                continue;
            }
            glass_card(ui, w, |ui, iw| {
                ui.spacing_mut().item_spacing.y = 10.;
                for (n, s) in items.iter().enumerate() {
                    if budget == 0 {
                        para(ui, iw, t!("… mais resultados: refine a busca.", "… more results: narrow the search."), 12.5, TEXT_FAINT);
                        break;
                    }
                    budget -= 1;
                    if n > 0 {
                        hairline(ui, iw);
                    }
                    self.switch_row(ui, iw, s, &base, &menu);
                }
            });
        }
    }

    /// One variable: name and badges, the editor on the right, the description (click: whole).
    fn switch_row(&mut self, ui: &mut Ui, w: f32, s: &crate::switches::Switch, base: &crate::env::Vars, menu: &crate::env::Vars) {
        let name = s.name.as_str();
        let over = self.cfg.overrides.get(name).cloned();
        let ed_w = if s.kind == "onoff" { 252. } else { 300. };
        let left_w = w - ed_w - 16.;
        let full = self.adv_full.contains(name);
        let desc = if s.description.is_empty() { t!("(sem descrição no código)", "(no description in the code)").to_string() } else { s.description.clone() };
        let mut job = egui::text::LayoutJob::simple(desc.clone(), font(12.5, "regular"), TEXT_MUTED, left_w);
        if !full {
            job.wrap.max_rows = 2;
            job.wrap.overflow_character = Some('…');
        }
        let galley = ui.painter().layout_job(job);
        let extra = if full { tf!("padrão: {} · {}", "default: {} · {}", s.default.clone().unwrap_or_else(|| t!("não dito no código", "not stated in the code").into()), s.at) } else { String::new() };
        let h = 30. + galley.size().y + if full { 20. } else { 0. };
        let r = take(ui, w, h.max(42.));
        let p = ui.painter().clone();
        let nf = font(13.5, "semibold");
        p.text(pos2(r.min.x, r.min.y + 11.), Align2::LEFT_CENTER, name, nf.clone(), if over.is_some() { ACCENT } else { TEXT });
        let mut x = r.min.x + text_width(ui, name, nf).min(left_w) + 10.;
        let mut badge = |text: &str, tone: Option<Color32>| {
            let cw = glass::chip_width(ui, text, tone.is_some());
            if x + cw < r.min.x + left_w {
                glass::chip(&p, pos2(x, r.min.y + 11.), text, tone);
                x += cw + 6.;
            }
        };
        if over.is_some() {
            badge(t!("alterado", "changed"), Some(ACCENT));
        }
        if s.experimental {
            badge("experimental", Some(WARNING));
        }
        if let Some(v) = base.get(name) {
            let from = if menu.get(name).is_some() { "F1" } else { t!("regras", "rules") };
            badge(&format!("{from}: {}", if v.is_empty() { t!("(vazio)", "(empty)") } else { v }), None);
        }
        let dr = Rect::from_min_size(pos2(r.min.x, r.min.y + 26.), galley.size());
        p.galley(dr.min, galley, TEXT_MUTED);
        if full {
            p.text(pos2(r.min.x, dr.max.y + 10.), Align2::LEFT_CENTER, extra, font(11.5, "regular"), TEXT_FAINT);
        }
        let dresp = ui.interact(dr, ui.id().with(("adv-d", name)), Sense::click());
        if dresp.clicked() {
            if full {
                self.adv_full.remove(name);
            } else {
                self.adv_full.insert(name.to_string());
            }
        }
        hand(ui, &dresp);
        // the editor
        let er = Rect::from_min_size(pos2(r.max.x - ed_w, r.min.y), vec2(ed_w, 34.));
        if s.kind == "onoff" {
            let sel = match over.as_deref() {
                None => 0,
                Some("0") => 2,
                Some(_) => 1,
            };
            if let Some(k) = segmented(ui, er, ("adv-s", name), &[t!("Padrão", "Default"), t!("Ligado", "On"), t!("Desligado", "Off")], Some(sel), true) {
                self.set_override(name, match k {
                    1 => Some("1".into()),
                    2 => Some("0".into()),
                    _ => None,
                });
            }
        } else {
            let fw = ed_w - 112.;
            let mut v = self.adv_edit.get(name).cloned().unwrap_or_else(|| over.clone().unwrap_or_default());
            let hint = match &s.default {
                Some(d) => tf!("padrão {d}", "default {d}"),
                None => if s.kind == "number" { t!("número", "number").into() } else { t!("valor", "value").into() },
            };
            let resp = text_field(ui, Rect::from_min_size(er.min - vec2(0., 4.), vec2(fw, 42.)), ("adv-t", name), &mut v, &hint, None, true);
            if resp.changed() {
                self.adv_edit.insert(name.to_string(), v.clone());
            }
            if resp.lost_focus() {
                let t = v.trim().to_string();
                let bad_number = s.kind == "number" && !t.is_empty() && t.parse::<f64>().is_err();
                if bad_number {
                    self.set_status(tf!("{name}: \"{t}\" não é um número.", "{name}: \"{t}\" is not a number."), Level::Warn);
                    self.adv_edit.remove(name);
                } else if t.is_empty() {
                    if over.is_some() {
                        self.set_override(name, None);
                    }
                } else if over.as_deref() != Some(t.as_str()) {
                    self.set_override(name, Some(t));
                    self.adv_edit.remove(name);
                }
            }
            if button(ui, Rect::from_min_size(pos2(er.max.x - 100., er.min.y), vec2(100., 34.)), ("adv-r", name), t!("Padrão", "Default"), Kind::Ghost, over.is_some(), Some(Icon::Refresh)) {
                self.set_override(name, None);
            }
        }
    }

    // ------------------------------------------------------------------ AI

    fn ai_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1000.);
        glass_card(ui, w, |ui, iw| {
            let r = take(ui, iw, 26.);
            icon(ui.painter(), Icon::Sparkle, pos2(r.min.x + 10., r.center().y), 18., ACCENT);
            ui.painter().text(pos2(r.min.x + 30., r.center().y), Align2::LEFT_CENTER, t!("Uma segunda opinião sobre as configurações", "A second opinion on the settings"), font(16., "semibold"), TEXT);
            ui.add_space(-4.);
            para(ui, iw, t!("O Claude (Anthropic) lê o hardware detectado, as configurações atuais e as últimas sessões, e propõe ajustes com o motivo de cada um. Nada muda sem você marcar e aplicar. Sem servidor, sem chave ou sem internet, as regras do launcher continuam valendo.", "Claude (Anthropic) reads the detected hardware, the current settings and the last sessions, and proposes changes with the reason for each. Nothing changes until you tick and apply it. Without a server, a key or the internet, the launcher's rules stay in charge."), 13., TEXT_MUTED);
        });

        // where the request goes
        let mut byok = self.cfg.ai_byok;
        let r = take(ui, w, 38.);
        if let Some(k) = segmented(ui, Rect::from_min_size(r.min, vec2(440f32.min(w), 38.)), "ai-mode", &[t!("Servidor do projeto", "Project server"), t!("Minha chave (avançado)", "My own key (advanced)")], Some(usize::from(byok)), !self.ai_busy) {
            byok = k == 1;
            self.cfg.ai_byok = byok;
            self.save();
        }
        if !byok {
            // The server's address is never shown (PROJECT_ALPHA_SERVER or project-alpha.json
            // can still point elsewhere).
            glass_card(ui, w, |ui, iw| {
                para(ui, iw, t!("Usa o servidor do Project Alpha, sem configurar nada. A chave da API fica no servidor, nunca neste PC. O servidor tem um limite diário de pedidos.", "Uses the Project Alpha server, with nothing to set up. The API key stays on the server, never on this PC. The server has a daily request limit."), 13., TEXT_MUTED);
            });
        } else {
            let has_key = !self.cfg.api_key.is_empty();
            let env_key = std::env::var("ANTHROPIC_API_KEY").ok().filter(|k| !k.trim().is_empty());
            let model_now = self.cfg.ai_model.clone();
            let mut fallbacks = self.cfg.ai_fallbacks;
            let (fb_flip, model_pick) = glass_card(ui, w, |ui, iw| {
                ui.spacing_mut().item_spacing.y = 12.;
                let r = take(ui, iw, 50.);
                let field = Rect::from_min_size(r.min, vec2(iw - 140., 50.));
                Self::secret_field(ui, field, "ai-key", &mut self.ai_key_edit, if has_key { t!("Chave da API Anthropic (salva; cole outra para trocar)", "Anthropic API key (saved; paste another to replace it)") } else { t!("Chave da API Anthropic (sk-ant-...)", "Anthropic API key (sk-ant-...)") });
                if button(ui, Rect::from_min_size(pos2(r.max.x - 128., r.center().y - 19.), vec2(128., 38.)), "ai-key-save", t!("Salvar", "Save"), Kind::Secondary, !self.ai_key_edit.trim().is_empty(), Some(Icon::Check)) {
                    let k = self.ai_key_edit.clone();
                    self.ai_save_key(&k);
                }
                let mut items: Vec<(&str, Kind, bool, Option<Icon>)> = vec![(t!("Testar chave", "Test key"), Kind::Secondary, has_key, Some(Icon::Refresh)), (t!("Apagar chave", "Delete key"), Kind::Ghost, has_key, Some(Icon::Close))];
                if env_key.is_some() {
                    items.push((t!("Usar ANTHROPIC_API_KEY", "Use ANTHROPIC_API_KEY"), Kind::Ghost, true, Some(Icon::Download)));
                }
                match Self::button_row(ui, iw, "ai-keyrow", &items) {
                    Some(0) => self.ai_test_key(),
                    Some(1) => {
                        self.cfg.api_key.clear();
                        self.save();
                        self.ai_note = (t!("Chave apagada.", "Key deleted.").into(), Level::Ok);
                    }
                    Some(2) => {
                        if let Some(k) = env_key.clone() {
                            self.ai_save_key(&k);
                        }
                    }
                    _ => {}
                }
                para(ui, iw, t!("Guardada criptografada para este usuário do Windows (DPAPI); nunca vai para logs nem para o Exportar logs. O custo dos pedidos vai para a sua conta da Anthropic.", "Stored encrypted for this Windows user (DPAPI); it never goes into logs or Export logs. The requests are billed to your Anthropic account."), 12.5, TEXT_MUTED);
                hairline(ui, iw);
                let r = take(ui, iw, 24.);
                ui.painter().text(r.left_center(), Align2::LEFT_CENTER, t!("Modelo", "Model"), font(14., "semibold"), TEXT);
                let labels: Vec<String> = crate::ai::MODELS.iter().map(|m| format!("{} · ${}/${}", m.1, m.2, m.3)).collect();
                let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
                let sel = crate::ai::MODELS.iter().position(|m| m.0 == model_now);
                let mr = take(ui, iw, 36.);
                let pick = segmented(ui, Rect::from_min_size(mr.min, vec2(iw.min(620.), 36.)), "ai-model", &labels, sel, true);
                para(ui, iw, t!("Preço por milhão de tokens (entrada/saída). Opus é o padrão; Sonnet e Haiku custam menos.", "Price per million tokens (input/output). Opus is the default; Sonnet and Haiku cost less."), 12., TEXT_FAINT);
                let fb = toggle_row(ui, iw, "ai-fb", &mut fallbacks, t!("Reencaminhar recusas para outro modelo", "Send refusals on to another model"), t!("Se o modelo recusar por política, a Anthropic tenta outro modelo na mesma chamada (fallbacks do servidor; não existe no Haiku).", "If the model declines on policy grounds, Anthropic tries another model in the same call (server-side fallbacks; not on Haiku)."));
                (fb, pick)
            });
            if fb_flip {
                self.cfg.ai_fallbacks = fallbacks;
                self.save();
            }
            if let Some(k) = model_pick {
                self.cfg.ai_model = crate::ai::MODELS[k].0.to_string();
                self.save();
            }
        }
        self.ai_ask_section(ui, w, false);
    }

    /// The recommendation the launcher asked for by itself (first start, a new card, driver or
    /// version), as on the NVIDIA App: what would change and why, "Aplicar" (only what is within
    /// this PC's rules), the details on the AI page, or "Agora não".
    fn ai_auto_card(&mut self, ui: &mut Ui, w: f32) {
        if !self.ai_auto_card {
            return;
        }
        let gpu = self.hw.as_ref().map(|h| h.gpu.name.clone()).unwrap_or_default();
        if self.ai_busy {
            glass_card(ui, w, |ui, iw| {
                let r = take(ui, iw, 24.);
                icon(ui.painter(), Icon::Sparkle, pos2(r.min.x + 10., r.center().y), 18., ACCENT);
                ui.painter().text(pos2(r.min.x + 30., r.center().y), Align2::LEFT_CENTER, tf!("A IA está analisando o seu PC ({gpu})...", "The AI is looking at your PC ({gpu})..."), font(14.5, "semibold"), TEXT_MUTED);
            });
            return;
        }
        let Some(Ok(res)) = &self.ai_result else { return };
        let show = |key: &str, v: &str| -> String {
            match key {
                "effects_off" if v.is_empty() => t!("nenhum", "none").to_string(),
                "effects_off" => v.split(',').filter_map(|k| crate::graphics::EFFECTS.iter().find(|e| e.key == k).map(|e| e.title())).collect::<Vec<_>>().join(", "),
                "vsync" | "ray_tracing" | "keyboard_mouse" => (if v == "1" { t!("ligado", "on") } else { t!("desligado", "off") }).to_string(),
                _ if v.is_empty() => t!("padrão do jogo", "game's default").to_string(),
                _ => v.to_string(),
            }
        };
        let lines: Vec<String> = res.items.iter().filter(|i| i.checked).map(|i| format!("• {}: {} → {}", ai_label(&i.key), show(&i.key, &i.current), show(&i.key, &i.proposed))).collect();
        let summary = res.summary.clone();
        let idle = self.running.is_none();
        let mut act = None;
        glass::glass_card_styled(ui, w, PAD_CARD, Style::CARD.rimmed(ACCENT), |ui, iw| {
            ui.spacing_mut().item_spacing.y = 8.;
            let r = take(ui, iw, 26.);
            icon(ui.painter(), Icon::Sparkle, pos2(r.min.x + 10., r.center().y), 18., ACCENT);
            let title = tf!("Recomendado para a sua {gpu}", "Recommended for your {gpu}");
            let tf_ = font(15.5, "semibold");
            ui.painter().text(pos2(r.min.x + 30., r.center().y), Align2::LEFT_CENTER, fit(ui, &title, tf_.clone(), iw - 40.), tf_, TEXT);
            para(ui, iw, &summary, 13., TEXT_MUTED);
            if lines.is_empty() {
                para(ui, iw, t!("As suas configurações já são as que a IA recomenda.", "Your settings are already what the AI recommends."), 13., SUCCESS);
            } else {
                for l in &lines {
                    para(ui, iw, l, 13., TEXT);
                }
            }
            let row = take(ui, iw, 40.);
            let mut x = row.min.x;
            if !lines.is_empty() {
                if button(ui, Rect::from_min_size(pos2(x, row.min.y), vec2(180., 40.)), "ai-auto-apply", t!("Aplicar", "Apply"), Kind::Primary, idle, Some(Icon::Check)) {
                    act = Some(0);
                }
                x += 192.;
            }
            if button(ui, Rect::from_min_size(pos2(x, row.min.y), vec2(180., 40.)), "ai-auto-see", t!("Ver detalhes", "See details"), Kind::Secondary, true, Some(Icon::Info)) {
                act = Some(1);
            }
            x += 192.;
            if button(ui, Rect::from_min_size(pos2(x, row.min.y), vec2(150., 40.)), "ai-auto-later", if lines.is_empty() { t!("Fechar", "Close") } else { t!("Agora não", "Not now") }, Kind::Ghost, true, None) {
                act = Some(2);
            }
        });
        match act {
            Some(0) => {
                self.ai_auto_card = false;
                self.ai_apply(false);
            }
            Some(1) => self.page = Page::Ai,
            Some(2) => self.ai_auto_card = false,
            _ => {}
        }
    }

    /// The wizard's Seu PC step: the AI sets the settings and the switches itself (only what is
    /// within this PC's rules), with what changed and why, and an undo.
    fn ai_wizard_card(&mut self, ui: &mut Ui, w: f32) {
        // no box and no title of its own: the button already says what it does; one line says
        // what happens (PRODUCT.md: the why in one sentence)
        para(ui, w, t!("Opcional: o Claude ajusta as configurações e as variáveis para este PC e explica cada uma. O que passar das regras seguras não é aplicado.", "Optional: Claude adjusts the settings and variables for this PC and explains each one. Anything above the safe rules is not applied."), 13., TEXT_MUTED);
        self.ai_ask_section(ui, w, true);
        let Some(res) = self.ai_applied.clone() else { return };
        let mut undo = false;
        glass::glass_card_styled(ui, w, PAD_CARD, Style::CARD.rimmed(SUCCESS), |ui, iw| {
            ui.spacing_mut().item_spacing.y = 8.;
            para(ui, iw, &res.summary, 14., TEXT);
            let applied: Vec<&crate::ai::Item> = res.items.iter().filter(|i| i.checked).collect();
            let skipped: Vec<&crate::ai::Item> = res.items.iter().filter(|i| !i.checked).collect();
            if applied.is_empty() {
                para(ui, iw, t!("Nada a mudar: a IA concorda com as configurações atuais.", "Nothing to change: the AI agrees with the current settings."), 13., SUCCESS);
            }
            let show = |v: &str| if v.is_empty() { t!("(padrão)", "(default)").to_string() } else { v.to_string() };
            for it in &applied {
                let line = format!("✓ {}: {} → {}{}", ai_label(&it.key), show(&it.current), show(&it.proposed), if it.reason.is_empty() { String::new() } else { format!(" · {}", it.reason) });
                para(ui, iw, &line, 12.5, TEXT_MUTED);
            }
            for it in &skipped {
                para(ui, iw, &tf!("Não aplicado (acima das regras seguras): {} → {} · {}", "Not applied (above the safe rules): {} → {} · {}", ai_label(&it.key), show(&it.proposed), it.reason), 12.5, WARNING);
            }
            for warn in &res.warnings {
                para(ui, iw, &format!("• {warn}"), 12.5, WARNING);
            }
            if !applied.is_empty() {
                let r = take(ui, iw, 38.);
                undo = button(ui, Rect::from_min_size(r.min, vec2(150., 38.)), "ai-undo", t!("Desfazer", "Undo"), Kind::Secondary, true, Some(Icon::Refresh));
            }
        });
        if undo {
            self.ai_undo();
        }
    }

    /// The ask button, what is sent and the answer. `auto` (the wizard): the answer is applied
    /// as it arrives instead of waiting for the player's ticks.
    fn ai_ask_section(&mut self, ui: &mut Ui, w: f32, auto: bool) {
        let en = !self.portuguese();
        if !self.ai_note.0.is_empty() {
            let (t, l) = self.ai_note.clone();
            para(ui, w, &t, 13., level_color(l));
        }

        // what is sent
        let r = take(ui, w, 44.);
        let ready = self.ai_ready() && !self.ai_busy;
        let label = match (self.ai_busy, auto) {
            (true, _) => t!("Perguntando...", "Asking..."),
            (false, true) => t!("Configurar com IA", "Set up with AI"),
            (false, false) => t!("Pedir recomendação", "Ask for a recommendation"),
        };
        // in the wizard "Próximo" is the screen's one primary action; the AI is an option
        let kind = if auto { Kind::Secondary } else { Kind::Primary };
        if button(ui, Rect::from_min_size(r.min, vec2(250., 44.)), "ai-ask", label, kind, ready, Some(Icon::Sparkle)) {
            self.ai_auto = auto;
            self.ai_applied = None;
            self.ai_ask();
        }
        let label = if self.ai_show_preview { t!("Esconder o que será enviado", "Hide what will be sent") } else { t!("Ver o que será enviado", "See what will be sent") };
        if button(ui, Rect::from_min_size(pos2(r.min.x + 262., r.min.y + 2.), vec2(256., 40.)), "ai-prev", label, Kind::Ghost, true, Some(Icon::Info)) {
            self.ai_show_preview = !self.ai_show_preview;
            if self.ai_preview.is_none() {
                self.ai_build_preview();
            }
        }
        if self.ai_busy {
            let pr = take(ui, w, 6.);
            progress(ui.painter(), pr, None, ui.input(|i| i.time) as f32);
        }
        if self.ai_show_preview {
            let text = match &self.ai_preview {
                Some(v) => serde_json::to_string_pretty(v).unwrap_or_default(),
                None => t!("Montando...", "Gathering...").into(),
            };
            let extra = if self.cfg.ai_byok {
                tf!("\n\nCom a sua chave isso vai como a mensagem do usuário para {}, junto com instruções fixas e o catálogo de {} variáveis (parte em cache). Sem nome de usuário nem pastas.", "\n\nWith your key this goes as the user message to {}, along with fixed instructions and the catalog of {} variables (the cached part). No user name, no folders.", crate::ai::API_URL, crate::switches::catalog().len())
            } else {
                t!("\n\nPara o servidor do Project Alpha. Sem nome de usuário nem pastas.", "\n\nTo the Project Alpha server. No user name, no folders.").to_string()
            };
            glass_card(ui, w, |ui, iw| {
                let r = take(ui, iw, 300.);
                ui.painter().rect_filled(r, RADIUS_MD, INSET);
                ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink(12.)), |ui| {
                    egui::ScrollArea::vertical().id_salt("ai-preview").auto_shrink([false, false]).show(ui, |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(&text).color(TEXT_MUTED).font(egui::FontId::monospace(11.5))).wrap());
                    });
                });
                para(ui, iw, extra.trim(), 12.5, TEXT_FAINT);
            });
        }

        // the answer
        let mut apply: Option<bool> = None;
        let mut cancel = false;
        let mut retry = false;
        match &mut self.ai_result {
            None => {}
            Some(Err(f)) => {
                let t = f.text(en);
                let can_retry = f.retry_helps();
                glass::glass_card_styled(ui, w, PAD_CARD, Style::CARD.rimmed(WARNING), |ui, iw| {
                    para(ui, iw, &t, 13.5, WARNING);
                    if can_retry {
                        let r = take(ui, iw, 38.);
                        retry = button(ui, Rect::from_min_size(r.min, vec2(160., 38.)), "ai-retry", t!("Tentar de novo", "Try again"), Kind::Secondary, true, Some(Icon::Refresh));
                    }
                });
            }
            Some(Ok(res)) => {
                heading(ui, w, t!("Proposta", "Proposal"));
                glass_card(ui, w, |ui, iw| {
                    ui.spacing_mut().item_spacing.y = 10.;
                    para(ui, iw, &res.summary, 14., TEXT);
                    let mut meta = tf!("Modelo: {}", "Model: {}", if res.model.is_empty() { "?" } else { &res.model });
                    if res.cached == Some(true) {
                        meta += t!(" · resposta em cache do servidor", " · the server's cached answer");
                    }
                    if let Some(u) = &res.usage {
                        meta += &tf!(" · {} tokens de entrada ({} do cache), {} de saída · ~US$ {:.4}", " · {} input tokens ({} from the cache), {} output · ~US$ {:.4}", u.input + u.cache_read + u.cache_write, u.cache_read, u.output, u.cost(&res.model));
                    }
                    para(ui, iw, &meta, 12., TEXT_FAINT);
                    for warn in &res.warnings {
                        para(ui, iw, &format!("• {warn}"), 13., WARNING);
                    }
                    if !res.dropped.is_empty() {
                        para(ui, iw, &tf!("Ignorado (fora do catálogo ou do formato): {}", "Ignored (not in the catalog or the format): {}", res.dropped.join(", ")), 12., TEXT_FAINT);
                    }
                });
                if res.items.is_empty() {
                    glass_card(ui, w, |ui, iw| para(ui, iw, t!("Nada a mudar: a IA concorda com as configurações atuais.", "Nothing to change: the AI agrees with the current settings."), 13.5, SUCCESS));
                } else {
                    glass_card(ui, w, |ui, iw| {
                        ui.spacing_mut().item_spacing.y = 8.;
                        for (n, it) in res.items.iter_mut().enumerate() {
                            if n > 0 {
                                hairline(ui, iw);
                            }
                            let label = ai_label(&it.key);
                            let show = |v: &str| if v.is_empty() { t!("(padrão)", "(default)").to_string() } else { v.to_string() };
                            let rh = text_height(ui, &it.reason, 12.5, iw - 60.);
                            let r = take(ui, iw, 26. + rh);
                            let mut on = it.checked;
                            let cb = Rect::from_min_size(pos2(r.min.x, r.min.y + 1.), vec2(40., 24.));
                            if switch(ui, cb, ("ai-it", n), &mut on) {
                                it.checked = on;
                            }
                            let p = ui.painter().clone();
                            let x = r.min.x + 54.;
                            let lf = font(14., "semibold");
                            p.text(pos2(x, r.min.y + 13.), Align2::LEFT_CENTER, label, lf.clone(), TEXT);
                            let mut cx = x + text_width(ui, label, lf).min(iw * 0.4) + 12.;
                            let change = format!("{}  →  {}", show(&it.current), show(&it.proposed));
                            p.text(pos2(cx, r.min.y + 13.), Align2::LEFT_CENTER, &change, font(13., "regular"), ACCENT);
                            cx += text_width(ui, &change, font(13., "regular")) + 12.;
                            if it.risky {
                                glass::chip(&p, pos2(cx, r.min.y + 13.), t!("acima das regras para este PC", "above the rules for this PC"), Some(WARNING));
                            }
                            para_at(&p, pos2(x, r.min.y + 26.), iw - 60., &it.reason, 12.5, TEXT_MUTED);
                        }
                    });
                    let n = res.items.iter().filter(|i| i.checked).count();
                    let sel = tf!("Aplicar selecionados ({n})", "Apply selected ({n})");
                    match Self::button_row(ui, w, "ai-apply", &[(&sel, Kind::Primary, n > 0, Some(Icon::Check)), (t!("Aplicar tudo", "Apply all"), Kind::Secondary, true, None), (t!("Cancelar", "Cancel"), Kind::Ghost, true, None)]) {
                        Some(0) => apply = Some(false),
                        Some(1) => apply = Some(true),
                        Some(2) => cancel = true,
                        _ => {}
                    }
                }
            }
        }
        if let Some(all) = apply {
            self.ai_apply(all);
        }
        if cancel {
            self.ai_result = None;
        }
        if retry {
            self.ai_ask();
        }
    }

    /// A masked text field in the inset glass style.
    fn secret_field(ui: &mut Ui, rect: Rect, id: &str, value: &mut String, label: &str) {
        let p = ui.painter().clone();
        p.rect_filled(rect, RADIUS_MD, black(0.30));
        p.rect_stroke(rect, RADIUS_MD, Stroke::new(1.0_f32, white(0.16)), egui::StrokeKind::Inside);
        icon(&p, Icon::Shield, pos2(rect.min.x + 24., rect.center().y), 16., TEXT_MUTED);
        p.text(pos2(rect.min.x + 44., rect.min.y + 13.), Align2::LEFT_CENTER, label, font(11., "semibold"), TEXT_MUTED);
        let inner = Rect::from_min_max(pos2(rect.min.x + 44., rect.center().y - 2.), pos2(rect.max.x - 14., rect.center().y + 18.));
        ui.put(inner, egui::TextEdit::singleline(value).id_salt(id).password(true).frame(false).margin(egui::Margin::ZERO).desired_width(inner.width()).font(font(14., "regular")).text_color(TEXT));
    }

    // ------------------------------------------------------------------ controllers

    /// A notice in the bottom right for 12 s (a generic pad was connected).
    fn toast(&mut self, ui: &mut Ui, r: Rect) {
        let Some((text, at, map)) = self.toast.clone() else { return };
        let age = at.elapsed().as_secs_f32();
        if age > 12. {
            self.toast = None;
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_millis(200));
        let t = ease((age / 0.25).min(1.)) * (1. - ((age - 11.6) / 0.4).clamp(0., 1.));
        let f = font(13.5, "semibold");
        let w = (text_width(ui, &text, f.clone()) + if map { 200. } else { 70. }).min(r.width() - 340.);
        let rect = Rect::from_min_size(pos2(r.max.x - OUTER - 6. - w, r.max.y - OUTER - 64. + 12. * (1. - t)), vec2(w, 54.));
        let p = ui.painter().clone();
        glass::paint(&p, rect, RADIUS_CARD, &Style::MODAL.faded(t));
        icon(&p, Icon::Gamepad, pos2(rect.min.x + 26., rect.center().y), 18., fade(ACCENT, t));
        p.text(pos2(rect.min.x + 46., rect.center().y), Align2::LEFT_CENTER, fit(ui, &text, f.clone(), w - if map { 230. } else { 100. }), f, fade(TEXT, t));
        if map && button(ui, Rect::from_min_size(pos2(rect.max.x - 178., rect.center().y - 17.), vec2(124., 34.)), "toast-map", t!("Mapear", "Map"), Kind::Primary, true, Some(Icon::Gamepad)) {
            if let Some(p) = self.pads.iter().find(|p| p.kind == crate::pad::Kind::Generic && self.pad_mapped(p).is_none()).cloned() {
                self.wizard_start(p);
            }
            self.toast = None;
        }
        if icon_button(ui, Rect::from_min_size(pos2(rect.max.x - 44., rect.center().y - 15.), vec2(30., 30.)), "toast-x", Icon::Close, false, "") {
            self.toast = None;
        }
    }

    /// Controle: the pads and the live test first (or the mapping wizard), the options after.
    fn pad_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1000.);
        if !self.pad_note.0.is_empty() {
            let (t, l) = self.pad_note.clone();
            para(ui, w, &t, 13., level_color(l));
        }
        if self.pad_wizard.is_some() {
            self.wizard_card(ui, w);
        } else {
            self.pad_live(ui, w);
        }
        heading(ui, w, t!("Opções", "Options"));
        self.pad_options(ui, w);
    }

    fn pad_options(&mut self, ui: &mut Ui, w: f32) {
        let mut generic = self.cfg.pad_generic;
        let layout_now = self.cfg.pad_layout.clone();
        let mut dz = self.cfg.pad_deadzone;
        let (flip, layout_pick, dz_changed) = glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 12.;
            let flip = toggle_row(ui, iw, "pad-generic", &mut generic, t!("Controles genéricos", "Generic controllers"), t!("Lê controles DirectInput/USB genéricos pelo WinMM, nas posições que o XInput (Xbox) e o leitor de PlayStation deixam livres. Desligado: VICTORY_PAD_GENERIC=0.", "Reads generic DirectInput/USB controllers through WinMM, in the slots XInput (Xbox) and the PlayStation reader leave free. Off: VICTORY_PAD_GENERIC=0."));
            hairline(ui, iw);
            let r = take(ui, iw, 36.);
            ui.painter().text(pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, t!("Botões sem mapeamento", "Buttons without a mapping"), font(14., "semibold"), TEXT);
            let sel = if layout_now == "xbox" { 1 } else { 0 };
            let pick = segmented(ui, Rect::from_min_size(pos2(r.max.x - 360f32.min(iw * 0.6), r.min.y), vec2(360f32.min(iw * 0.6), 36.)), "pad-layout", &[t!("Estilo PlayStation", "PlayStation style"), t!("Estilo Xbox", "Xbox style")], Some(sel), generic);
            // which game button each numbered button presses, in the game's (Xbox) glyphs
            let r = take(ui, iw, 34.);
            let order: [&'static str; 4] = if layout_now == "xbox" { ["a", "b", "x", "y"] } else { ["y", "b", "a", "x"] };
            let alpha = if generic { 1. } else { 0.45 };
            let mut x = r.min.x;
            for (k, target) in order.iter().enumerate() {
                let f = font(13., "semibold");
                let label = tf!("Botão {}", "Button {}", k + 1);
                let lw = text_width(ui, &label, f.clone());
                ui.painter().text(pos2(x, r.center().y), Align2::LEFT_CENTER, &label, f, fade(TEXT_MUTED, alpha));
                icon(ui.painter(), Icon::Chevron, pos2(x + lw + 12., r.center().y), 11., fade(TEXT_FAINT, alpha));
                if let Some(g) = crate::padart::glyph_for(crate::pad::Kind::Xbox, target) {
                    crate::padart::glyph_tinted(ui, g, pos2(x + lw + 34., r.center().y), 28., fade(TEXT, alpha), false);
                }
                x += lw + 70.;
            }
            para(ui, iw, t!("O botão do jogo que cada botão numerado de um controle genérico aperta. O estilo PlayStation é o comum em controles genéricos; um controle mapeado no assistente usa o mapeamento.", "The game button each numbered button of a generic controller presses. PlayStation style is the usual one on generic controllers; a controller mapped in the wizard uses its mapping."), 12.5, TEXT_MUTED);
            hairline(ui, iw);
            let r = take(ui, iw, 24.);
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, t!("Zona morta dos analógicos", "Stick dead zone"), font(14., "semibold"), TEXT);
            ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, format!("{:.2}", dz), font(14., "semibold"), ACCENT);
            let sr = take(ui, iw, 28.);
            let ch = slider(ui, sr, "pad-dz", &mut dz, 0.0..=0.5, false);
            para(ui, iw, t!("Só para controles genéricos (VICTORY_PAD_DEADZONE; padrão 0,04). Aumente se o personagem anda sozinho.", "Generic controllers only (VICTORY_PAD_DEADZONE; default 0.04). Raise it if the character walks on its own."), 12.5, TEXT_MUTED);
            (flip, pick, ch)
        });
        if flip {
            self.cfg.pad_generic = generic;
            self.save_choices();
        }
        if let Some(k) = layout_pick {
            self.cfg.pad_layout = if k == 1 { "xbox" } else { "ps" }.into();
            self.save_choices();
        }
        if dz_changed {
            self.cfg.pad_deadzone = (dz * 100.).round() / 100.;
            self.save_choices();
        }
    }

    /// The connected pads and the live test (the controllers it knows when none is connected).
    fn pad_live(&mut self, ui: &mut Ui, w: f32) {
        heading(ui, w, t!("Controles conectados", "Connected controllers"));
        if self.pads.is_empty() {
            glass_card(ui, w, |ui, iw| para(ui, iw, t!("Nenhum controle encontrado. Conecte um controle (a lista se atualiza sozinha a cada segundo).", "No controller found. Connect one (the list refreshes itself every second)."), 13.5, TEXT_MUTED));
            // the controllers it knows, to look at until one is connected
            heading(ui, w, t!("Teste ao vivo", "Live test"));
            let mut kind = self.pad_preview;
            let top = ui.cursor().min.y;
            glass_card(ui, w, |ui, iw| {
                ui.spacing_mut().item_spacing.y = 10.;
                let r = take(ui, iw, 36.);
                let sw = 420f32.min(iw);
                let kinds = [crate::pad::Kind::Xbox, crate::pad::Kind::PlayStation, crate::pad::Kind::Generic];
                let sel = kinds.iter().position(|k| *k == kind);
                if let Some(k) = segmented(ui, Rect::from_center_size(r.center(), vec2(sw, 36.)), "pad-preview", &["Xbox", "PlayStation", t!("Genérico", "Generic")], sel, true) {
                    kind = kinds[k];
                }
                let area = take(ui, iw, live_height(iw));
                let s = if self.pad_demo { crate::pad::State::demo() } else { crate::pad::State::default() };
                crate::padart::controller(ui, area, kind, &s, ui.id().with("pad-art"));
                let r = take(ui, iw, 20.);
                ui.painter().text(r.center(), Align2::CENTER_CENTER, t!("Conecte um controle para ver os botões acenderem aqui.", "Connect a controller to see its buttons light up here."), font(13., "regular"), TEXT_MUTED);
            });
            self.pad_preview = kind;
            self.live_scroll(ui, top);
            return;
        }
        let pads = self.pads.clone();
        for (k, p) in pads.iter().enumerate() {
            let (kind, tone) = match p.kind {
                crate::pad::Kind::Xbox => ("Xbox / XInput", SUCCESS),
                crate::pad::Kind::PlayStation => ("PlayStation", SUCCESS),
                crate::pad::Kind::Generic => (t!("Genérico", "Generic"), WARNING),
            };
            let mapped = self.pad_mapped(p).is_some();
            let meta = match p.kind {
                crate::pad::Kind::Xbox => t!("Lido pelo XInput do jogo; não precisa de mapeamento.", "Read by the game's XInput; no mapping needed.").to_string(),
                crate::pad::Kind::PlayStation => tf!("{} · lido pelo leitor de PlayStation (HID) do jogo.", "{} · read by the game's PlayStation (HID) reader.", p.id()),
                crate::pad::Kind::Generic => format!("{} · GUID SDL {} · {}", p.id(), crate::pad::sdl_guid(p.vendor, p.product), if mapped { t!("mapeado no assistente", "mapped in the wizard") } else { t!("sem mapeamento (usa o estilo em Opções)", "no mapping (uses the style in Options)") }),
            };
            let r = take(ui, w, 70.);
            let id = ui.id().with(("pad", k));
            let resp = ui.interact(r, id, Sense::click());
            let h = ui.ctx().animate_bool_with_time(id, resp.hovered(), QUICK);
            let sel = k == self.pad_sel;
            let style = if sel { Style::CARD.hovered(1.).rimmed(ACCENT) } else { Style::CARD.hovered(h) };
            let pnt = ui.painter().clone();
            glass::paint(&pnt, r, RADIUS_CARD, &style);
            let tc = pos2(r.min.x + 36., r.center().y);
            let glow = if sel { 1. } else { h };
            glass::paint(&pnt, Rect::from_center_size(tc, vec2(44., 44.)), RADIUS_MD, &Style { fill: 0.06 + 0.04 * glow, rim: 0.14 + 0.08 * glow, ..Style::GLASS });
            crate::padart::controller_icon(ui, p.kind, tc + vec2(0., 1.), 30., if sel { TEXT } else { mix(TEXT_MUTED, TEXT, h) });
            let chip_w = glass::chip_width(ui, kind, true);
            glass::chip(&pnt, pos2(r.max.x - 18. - chip_w, r.center().y), kind, Some(tone));
            let tw = r.width() - 68. - chip_w - 40.;
            let tf = font(15., "semibold");
            pnt.text(pos2(r.min.x + 68., r.center().y - 10.), Align2::LEFT_CENTER, fit(ui, &p.name, tf.clone(), tw), tf, TEXT);
            let mf = font(12.5, "regular");
            pnt.text(pos2(r.min.x + 68., r.center().y + 11.), Align2::LEFT_CENTER, fit(ui, &meta, mf.clone(), tw), mf, TEXT_MUTED);
            hand(ui, &resp);
            if resp.clicked() {
                self.pad_sel = k;
            }
        }

        // live test
        let Some(p) = pads.get(self.pad_sel).cloned() else { return };
        heading(ui, w, t!("Teste ao vivo", "Live test"));
        ui.ctx().request_repaint();
        let state = if self.pad_demo { Some((crate::pad::State::demo(), None)) } else { self.pad_state(&p) };
        let generic = p.kind == crate::pad::Kind::Generic;
        let mut start = false;
        let top = ui.cursor().min.y;
        glass_card(ui, w, |ui, iw| {
            let area = take(ui, iw, live_height(iw));
            let s = state.map(|(s, _)| s).unwrap_or_default();
            crate::padart::controller(ui, area, p.kind, &s, ui.id().with("pad-art"));
            if let Some((_, Some(info))) = state {
                let pressed: Vec<String> = (0..32).filter(|b| info.buttons & (1 << b) != 0).map(|b| format!("b{b}")).collect();
                let axes: Vec<String> = ["x", "y", "z", "r", "u", "v"].iter().zip(info.axes).map(|(n, v)| format!("{n} {v}")).collect();
                let pov = if info.pov >= 0xFFFF { t!("centro", "centred").to_string() } else { format!("{}°", info.pov / 100) };
                para(ui, iw, &tf!("Entradas brutas (WinMM): botões [{}] · eixos {} · direcional {pov}", "Raw inputs (WinMM): buttons [{}] · axes {} · hat {pov}", pressed.join(" "), axes.join(", ")), 12., TEXT_FAINT);
            }
            if generic {
                let r = take(ui, iw, 42.);
                start = button(ui, Rect::from_min_size(r.min, vec2(260., 42.)), "pad-map", if self.pad_mapped(&p).is_some() { t!("Mapear de novo", "Map again") } else { t!("Mapear este controle", "Map this controller") }, Kind::Primary, true, Some(Icon::Gamepad));
            }
        });
        self.live_scroll(ui, top);
        if start {
            self.wizard_start(p);
        }
    }

    /// `--pad-scroll` (screenshots): keeps the live test card, from `top` to here, in view.
    fn live_scroll(&self, ui: &mut Ui, top: f32) {
        if self.pad_scroll {
            let r = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().min.y);
            ui.scroll_to_rect(r, Some(egui::Align::Max));
        }
    }

    fn wizard_card(&mut self, ui: &mut Ui, w: f32) {
        let Some(wz) = &self.pad_wizard else { return };
        let total = crate::pad::STEPS.len();
        let step = wz.step;
        let name = wz.pad.name.clone();
        let kind = wz.pad.kind;
        let done = step >= total;
        let settle = wz.settle;
        let got = wz.got.clone();
        let mut action = None;
        heading(ui, w, &tf!("Mapear: {name}", "Map: {name}"));
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 12.;
            let pr = take(ui, iw, 6.);
            progress(ui.painter(), pr, Some(step as f32 / total as f32), 0.);
            if done {
                para(ui, iw, t!("Pronto. Confira e salve: a linha vai para gamepad-mappings.txt e o jogo a usa no próximo início (VICTORY_PAD_MAPPINGS).", "Done. Check and save: the line goes into gamepad-mappings.txt and the game uses it at the next start (VICTORY_PAD_MAPPINGS)."), 14., TEXT);
            } else {
                let target = crate::pad::STEPS[step];
                let prompt = crate::pad::prompt(target, kind);
                let r = take(ui, iw, 72.);
                // the button's glyph in a glass tile, the step and the prompt beside it
                let tc = pos2(r.min.x + 36., r.center().y);
                glass::paint(ui.painter(), Rect::from_center_size(tc, vec2(72., 72.)), RADIUS_CARD, &Style { fill: 0.06, rim: 0.20, shadow: 0.3, ..Style::GLASS });
                crate::padart::prompt_glyph(ui, kind, target, tc, 50.);
                ui.painter().text(pos2(r.min.x + 92., r.center().y - 15.), Align2::LEFT_CENTER, tf!("Passo {} de {total}", "Step {} of {total}", step + 1), font(13., "semibold"), TEXT_MUTED);
                let t = ui.input(|i| i.time) as f32;
                let pulse = 0.6 + 0.4 * (t * 3.).sin().abs();
                let pf = font(22., "bold");
                let shown = fit(ui, &format!("{prompt}…"), pf.clone(), iw - 96.);
                ui.painter().text(pos2(r.min.x + 92., r.center().y + 11.), Align2::LEFT_CENTER, shown, pf, fade(TEXT, if settle { 0.5 } else { pulse }));
                para(ui, iw, if settle { t!("Solte o controle…", "Let go of the controller…") } else { t!("Esperando o controle (as teclas não contam). Se ele não tiver esse botão, pule.", "Waiting for the controller (keys do not count). If it has no such button, skip.") }, 12.5, TEXT_MUTED);
                let _ = target;
            }
            if !got.is_empty() {
                let line = got.iter().map(|(t, r)| format!("{t}:{}", r.text())).collect::<Vec<_>>().join(", ");
                para(ui, iw, &line, 12., TEXT_FAINT);
            }
            let items: Vec<(&str, Kind, bool, Option<Icon>)> = if done {
                vec![(t!("Salvar mapeamento", "Save mapping"), Kind::Primary, !got.is_empty(), Some(Icon::Check)), (t!("Voltar", "Back"), Kind::Ghost, true, None), (t!("Cancelar", "Cancel"), Kind::Ghost, true, None)]
            } else {
                vec![(t!("Pular", "Skip"), Kind::Secondary, true, Some(Icon::Chevron)), (t!("Voltar", "Back"), Kind::Ghost, step > 0, None), (t!("Cancelar", "Cancel"), Kind::Ghost, true, None)]
            };
            action = Self::button_row(ui, iw, "pad-wiz", &items);
        });
        match (done, action) {
            (true, Some(0)) => self.wizard_save(),
            (false, Some(0)) => {
                if let Some(wz) = &mut self.pad_wizard {
                    wz.step += 1;
                    wz.settle = false;
                    wz.rest = None;
                }
            }
            (_, Some(1)) => {
                if let Some(wz) = &mut self.pad_wizard {
                    wz.step = wz.step.saturating_sub(1);
                    let t = crate::pad::STEPS[wz.step];
                    wz.got.retain(|(x, _)| x != t);
                    wz.settle = false;
                    wz.rest = None;
                }
            }
            (_, Some(2)) => self.pad_wizard = None,
            _ => {}
        }
    }

    // ------------------------------------------------------------------ mouse and keyboard

    fn keys_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1000.);
        let path = paths::mnk_bindings_path();
        let mut on = self.cfg.mnk;
        let flip = glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 10.;
            let flip = toggle_row(ui, iw, "keys-mnk", &mut on, t!("Jogar com teclado e mouse", "Play with keyboard and mouse"), t!("Para quem joga sem controle: liga VICTORY_MNK=1 e passa este arquivo em VICTORY_MNK_BINDINGS. O mouse move a câmera (analógico direito).", "For playing without a controller: turns on VICTORY_MNK=1 and passes this file in VICTORY_MNK_BINDINGS. The mouse moves the camera (right stick)."));
            hairline(ui, iw);
            para(ui, iw, t!("As mudanças valem no próximo início do jogo. No jogo, F1 → MOUSE AND KEYBOARD edita o mesmo arquivo.", "Changes apply at the next game start. In the game, F1 → MOUSE AND KEYBOARD edits the same file."), 13., TEXT_MUTED);
            let r = take(ui, iw, 24.);
            let f = font(12.5, "regular");
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, fit_end(ui, &path.display().to_string(), f.clone(), iw - 130.), f, TEXT_FAINT);
            if link(ui, r.right_center(), Align2::RIGHT_CENTER, "keys-open", t!("Abrir pasta", "Open folder")) {
                paths::open_folder(&paths::victory_home());
            }
            flip
        });
        if flip {
            self.set_mnk(on);
        }

        // actions
        let dirty = self.keys_dirty();
        let r = take(ui, w, 42.);
        if button(ui, Rect::from_min_size(r.min, vec2(132., 42.)), "keys-save", t!("Salvar", "Save"), Kind::Primary, dirty, Some(Icon::Check)) {
            self.keys_save();
        }
        if button(ui, Rect::from_min_size(pos2(r.min.x + 144., r.min.y), vec2(186., 42.)), "keys-defaults", t!("Restaurar padrão", "Restore defaults"), Kind::Secondary, self.binds != keys::defaults(), Some(Icon::Refresh)) {
            self.keys_defaults();
        }
        if button(ui, Rect::from_min_size(pos2(r.min.x + 342., r.min.y), vec2(150., 42.)), "keys-reload", t!("Descartar", "Discard"), Kind::Ghost, dirty && self.binds_error.is_none(), None) {
            self.keys_reload();
            self.binds_note = (t!("Lido de novo do arquivo.", "Read again from the file.").into(), Level::Ok);
        }
        if dirty && r.width() > 640. {
            let cw = glass::chip_width(ui, t!("Alterações não salvas", "Unsaved changes"), true);
            glass::chip(ui.painter(), pos2(r.max.x - cw, r.center().y), t!("Alterações não salvas", "Unsaved changes"), Some(WARNING));
        }
        if !self.binds_note.0.is_empty() {
            let (t, l) = self.binds_note.clone();
            para(ui, w, &t, 13., if l == Level::Ok { TEXT_MUTED } else { level_color(l) });
        }
        if let Some(e) = self.binds_error.clone() {
            glass::glass_card_styled(ui, w, PAD_CARD, Style::CARD.rimmed(WARNING), |ui, iw| {
                para(ui, iw, &tf!("O arquivo atual não é lido pelo jogo ({e}): o teclado e mouse ficaria desligado. A tela mostra o padrão; Salvar substitui o arquivo.", "The current file does not read in the game ({e}): keyboard and mouse would stay off. The screen shows the defaults; Save replaces the file."), 13., WARNING);
            });
        }

        // sensitivity
        let mut sens = self.binds.sensitivity;
        let changed = glass_card(ui, w, |ui, iw| {
            let r = take(ui, iw, 24.);
            let p = ui.painter().clone();
            p.text(r.left_center(), Align2::LEFT_CENTER, t!("Sensibilidade do mouse", "Mouse sensitivity"), font(15., "semibold"), TEXT);
            p.text(r.right_center(), Align2::RIGHT_CENTER, format!("{:.3}", sens), font(15., "semibold"), ACCENT);
            let sr = take(ui, iw, 28.);
            let (lo, hi) = keys::SENSITIVITY_RANGE;
            let changed = slider(ui, sr, "keys-sens", &mut sens, lo..=hi, true);
            para(ui, iw, t!("Quanto o analógico direito se move por pixel do mouse (padrão 0,135; o F1 do jogo anda em passos de 0,015).", "How far the right stick moves per mouse pixel (default 0.135; the game's F1 menu steps by 0.015)."), 12.5, TEXT_MUTED);
            changed
        });
        if changed {
            self.binds.sensitivity = (sens * 1000.).round() / 1000.;
        }

        // conflicts
        let conflicts = keys::conflicts(&self.binds);
        if !conflicts.is_empty() {
            glass::glass_card_styled(ui, w, PAD_CARD, Style::CARD.rimmed(WARNING), |ui, iw| {
                ui.spacing_mut().item_spacing.y = 6.;
                para(ui, iw, t!("Teclas em mais de um controle (as duas ações disparam juntas):", "Keys on more than one control (both actions fire together):"), 13.5, WARNING);
                for (k, cs) in &conflicts {
                    let names: Vec<String> = cs.iter().map(|c| format!("{} ({})", keys::control_label(*c), keys::CONTROLS[*c])).collect();
                    para(ui, iw, &format!("• {}: {}", keys::key_label(*k), names.join(", ")), 13., TEXT);
                }
            });
        }
        let conflicted: Vec<u8> = conflicts.iter().map(|(k, _)| *k).collect();

        // the controls, by group
        let mut zone = Rect::NOTHING;
        for (title, items) in keys::groups() {
            heading(ui, w, title);
            glass_card(ui, w, |ui, iw| {
                ui.spacing_mut().item_spacing.y = 8.;
                for (n, (c, label)) in items.iter().enumerate() {
                    if n > 0 {
                        hairline(ui, iw);
                    }
                    if let Some(z) = self.binding_row(ui, iw, *c, label, &conflicted) {
                        zone = z;
                    }
                }
            });
        }
        let ctx = ui.ctx().clone();
        self.capture_poll(&ctx, zone);
    }

    /// One control: its label and pad name, its keys as chips with ×, then + (or the capture).
    /// Returns the capture chip's rect when this control is capturing.
    fn binding_row(&mut self, ui: &mut Ui, w: f32, c: usize, label: &str, conflicted: &[u8]) -> Option<Rect> {
        let lw = (w * 0.4).clamp(200., 330.);
        let kx = lw + 8.;
        let kw = w - kx;
        let kf = font(13., "semibold");
        let capturing = self.capture.as_ref().is_some_and(|cap| cap.control == c);
        // lay the chips out first (they wrap)
        let mut items: Vec<(f32, Option<u8>)> = self.binds.keys[c].iter().map(|k| (text_width(ui, &keys::key_label(*k), kf.clone()) + 46., Some(*k))).collect();
        let cap_label = t!("Pressione uma tecla ou botão…", "Press a key or button…");
        items.push((if capturing { text_width(ui, cap_label, kf.clone()) + 32. } else { 32. }, None));
        let mut placed = Vec::new();
        let (mut x, mut line) = (0f32, 0usize);
        for (iw, k) in &items {
            if x > 0. && x + iw > kw {
                x = 0.;
                line += 1;
            }
            placed.push((x, line, *iw, *k));
            x += iw + 8.;
        }
        let cancel_w = 104.;
        let lines = line + 1 + usize::from(capturing && placed.last().is_some_and(|(x, _, iw, _)| x + iw + 8. + cancel_w > kw));
        let h = (lines as f32 * 38. - 6.).max(32.);
        let r = take(ui, w, h);
        let p = ui.painter().clone();
        let lf = font(14.5, "semibold");
        let pad = keys::CONTROLS[c];
        let pw = glass::chip_width(ui, pad, false);
        p.text(pos2(r.min.x, r.min.y + 16.), Align2::LEFT_CENTER, fit(ui, label, lf.clone(), lw - pw - 16.), lf.clone(), TEXT);
        let lx = r.min.x + text_width(ui, label, lf).min(lw - pw - 16.) + 10.;
        glass::chip(&p, pos2(lx, r.min.y + 16.), pad, None);
        let mut zone = None;
        let mut remove = None;
        let mut last_end = (0., 0usize);
        for (x, line, iw, k) in placed {
            let rect = Rect::from_min_size(pos2(r.min.x + kx + x, r.min.y + 2. + 38. * line as f32), vec2(iw, 28.));
            last_end = (x + iw, line);
            match k {
                Some(k) => {
                    let id = ui.id().with(("kchip", c, k));
                    let resp = ui.interact(rect, id, Sense::hover());
                    let h = ui.ctx().animate_bool_with_time(id, resp.hovered(), QUICK);
                    let warn = conflicted.contains(&k);
                    glass::paint(&p, rect, RADIUS_MD, &Style { fill: 0.07 + 0.05 * h, rim: 0.24, ..Style::GLASS });
                    if warn {
                        p.rect_filled(rect, RADIUS_MD, fade(WARNING, 0.18));
                        glass::rim(&p, rect, RADIUS_MD, WARNING, 0.7);
                    }
                    p.text(pos2(rect.min.x + 14., rect.center().y), Align2::LEFT_CENTER, keys::key_label(k), kf.clone(), if warn { mix(WARNING, TEXT, 0.4) } else { TEXT });
                    let xr = Rect::from_center_size(pos2(rect.max.x - 15., rect.center().y), vec2(20., 20.));
                    let xh = ui.interact(xr, id.with("x"), Sense::click());
                    if xh.hovered() {
                        p.circle_filled(xr.center(), 9., fade(DANGER, 0.85));
                    }
                    icon(&p, Icon::Close, xr.center(), 10., if xh.hovered() { TEXT } else { TEXT_MUTED });
                    hand(ui, &xh);
                    if xh.clicked() {
                        remove = Some(k);
                    }
                    xh.on_hover_text(tf!("Tirar {}", "Remove {}", keys::key_label(k)));
                }
                None if capturing => {
                    let t = ui.input(|i| i.time) as f32;
                    let pulse = 0.55 + 0.35 * (t * 4.).sin().abs();
                    p.rect_filled(rect, RADIUS_MD, fade(ACCENT_A, 0.22));
                    glass::rim(&p, rect, RADIUS_MD, ACCENT, pulse);
                    p.text(rect.center(), Align2::CENTER_CENTER, cap_label, kf.clone(), TEXT);
                    zone = Some(rect);
                }
                None => {
                    if icon_button(ui, rect, ("kadd", c), Icon::Plus, false, t!("Adicionar tecla ou botão do mouse", "Add a key or mouse button")) {
                        let was = crate::win::keys_held();
                        self.capture = Some(Capture { control: c, was });
                    }
                }
            }
        }
        if capturing {
            let (ex, line) = last_end;
            let (cx, cl) = if ex + 8. + cancel_w > kw { (0., line + 1) } else { (ex + 8., line) };
            let cr = Rect::from_min_size(pos2(r.min.x + kx + cx, r.min.y + 2. + 38. * cl as f32), vec2(cancel_w, 28.));
            if button(ui, cr, ("kcancel", c), t!("Cancelar", "Cancel"), Kind::Ghost, true, None) {
                self.capture = None;
            }
        }
        if let Some(k) = remove {
            self.binds.keys[c].retain(|x| *x != k);
        }
        zone
    }

    // ------------------------------------------------------------------ first run

    fn wizard_page(&mut self, ui: &mut Ui, area: Rect) {
        let steps: [&str; 7] = [t!("Pasta do jogo", "Game folder"), t!("Seu PC", "Your PC"), t!("Instalação", "Setup"), t!("Verificação", "Checks"), "Shaders", t!("Relatórios", "Reports"), t!("Pronto", "Ready")];
        let last = steps.len() - 1;
        let step = self.wizard_step.min(last);
        // the steps as a tab strip: done = a green check before the label, current = the only
        // bright label with the pink underline, ahead = faint. A hairline runs under all of
        // them; the underline slides to the step (egui's own transition, instant when
        // animations are off).
        let p = ui.painter().clone();
        let bar = Rect::from_min_size(pos2(area.min.x, area.min.y), vec2(area.width(), 40.));
        let label_font = |k: usize| if k == step { font(14., "semibold") } else { font(13.5, "semibold") };
        // packed from the left with a fixed gap; when they do not fit, equal columns with the
        // labels shortened
        let gap = 30.;
        let full: f32 = steps.iter().enumerate().map(|(k, s)| text_width(ui, s, label_font(k)) + 24.).sum::<f32>() + gap * last as f32;
        let col = bar.width() / steps.len() as f32;
        let mut x = bar.min.x;
        let tabs: Vec<(String, Rect)> = steps
            .iter()
            .enumerate()
            .map(|(k, s)| {
                let l = if full <= bar.width() { s.to_string() } else { fit(ui, s, label_font(k), col - 44.) };
                let w = text_width(ui, &l, label_font(k)) + 24.;
                let at = if full <= bar.width() { x } else { bar.min.x + col * k as f32 };
                x = at + w + gap;
                (l, Rect::from_min_size(pos2(at, bar.min.y), vec2(w, bar.height())))
            })
            .collect();
        p.line_segment([pos2(bar.min.x, bar.max.y), pos2(bar.max.x, bar.max.y)], Stroke::new(1.0_f32, white(0.08)));
        for (k, (label, r)) in tabs.iter().enumerate() {
            let cy = r.center().y - 2.;
            let c = pos2(r.min.x + 9., cy);
            if k < step {
                p.circle_filled(c, 9., fade(SUCCESS, 0.18));
                icon(&p, Icon::Check, c, 11., SUCCESS);
            } else {
                p.text(c, Align2::CENTER_CENTER, format!("{}", k + 1), font(12.5, "bold"), if k == step { ACCENT } else { TEXT_FAINT });
            }
            let color = if k == step { TEXT } else if k < step { TEXT_MUTED } else { TEXT_FAINT };
            p.text(pos2(r.min.x + 24., cy), Align2::LEFT_CENTER, label.clone(), label_font(k), color);
        }
        let at = ui.ctx().animate_value_with_time(egui::Id::new("wiz-tab-x"), tabs[step].1.min.x, 0.22);
        let aw = ui.ctx().animate_value_with_time(egui::Id::new("wiz-tab-w"), tabs[step].1.width(), 0.22);
        p.rect_filled(Rect::from_min_size(pos2(at, bar.max.y - 2.), vec2(aw, 2.)), 1., ACCENT_A);
        let body = Rect::from_min_max(pos2(area.min.x, bar.max.y + 22.), pos2(area.max.x, area.max.y - 60.));
        let wiz_id = format!("wiz-{step}");
        // a step arrives the way a page does
        let t = appear(ui.ctx(), egui::Id::new(("wiz-step", step)), ARRIVE);
        let body = body.translate(vec2(0., 8. * (1. - t)));
        let old_opacity = ui.opacity();
        ui.set_opacity(old_opacity * t);
        scrolled(self, ui, body, &wiz_id, |me, ui, w| match step {
            0 => me.wizard_game(ui, w),
            1 => {
                let w = w.min(1000.);
                para(ui, w, t!("O launcher leu o seu PC e escolheu as configurações com regras testadas numa RTX 4060 8 GB com 16 GB de RAM. Cada uma diz por quê; dá para mudar agora ou depois em Seu PC.", "The launcher read your PC and picked the settings with rules tested on an RTX 4060 8 GB with 16 GB of RAM. Each one says why; you can change them now or later in Your PC."), 13.5, TEXT_MUTED);
                me.hardware_summary(ui, w, false);
                me.ai_wizard_card(ui, w);
                me.settings_cards(ui, w, true);
            }
            2 => {
                let w = w.min(1000.);
                me.setup_wizard(ui, w);
            }
            3 => {
                let w = w.min(1000.);
                para(ui, w, t!("O que pode impedir o jogo ou derrubá-lo. Itens em vermelho precisam de correção; amarelos são avisos.", "What can stop the game or bring it down. Red items need fixing; yellow ones are warnings."), 13.5, TEXT_MUTED);
                me.check_cards(ui, w);
                if me.job.is_some() || me.job_result.is_some() {
                    me.job_panel(ui, w);
                }
            }
            4 => {
                let w = w.min(1000.);
                me.wizard_shaders(ui, w);
            }
            5 => {
                let w = w.min(1000.);
                me.sessions_card(ui, w);
            }
            _ => {
                let w = w.min(940.);
                let ok = me.hw.is_some() && crate::checks::worst(&me.checks()) != Level::Bad;
                // the last step says it in a title and one line, not in a box
                let (title, text) = if ok {
                    (t!("Tudo pronto", "All set"), t!("Aperte JOGAR. No jogo, F1 abre o menu de configurações do VIctory (SAVE AND RESTART reinicia por este launcher) e F3 mostra as estatísticas.", "Press PLAY. In the game, F1 opens VIctory's settings menu (SAVE AND RESTART restarts through this launcher) and F3 shows the statistics."))
                } else {
                    (t!("Quase lá", "Almost there"), t!("Ainda há itens em vermelho na Verificação. Você pode concluir o assistente e corrigir depois.", "There are still red items in Checks. You can finish the wizard and fix them later."))
                };
                let r = take(ui, w, 34.);
                ui.painter().text(pos2(r.min.x + 2., r.center().y), Align2::LEFT_CENTER, title, font(24., "bold"), if ok { TEXT } else { WARNING });
                para(ui, w, text, 14., TEXT_MUTED);
                me.summary_card(ui, w);
            }
        });
        ui.set_opacity(old_opacity);
        // the footer: Back on the left (a real button, with its arrow); on the right the way
        // forward, with "skip" as the quiet option beside it
        let foot = Rect::from_min_max(pos2(area.min.x, area.max.y - 46.), area.max);
        if step > 0 && button(ui, Rect::from_min_size(foot.min, vec2(128., 44.)), "wiz-back", t!("Voltar", "Back"), Kind::Secondary, true, Some(Icon::Back)) {
            self.wizard_step -= 1;
        }
        let next = Rect::from_min_size(pos2(foot.max.x - 190., foot.min.y), vec2(190., 44.));
        let skip_w = text_width(ui, t!("Pular assistente", "Skip the wizard"), font(14., "semibold")) + 44.;
        if step < last && button(ui, Rect::from_min_size(pos2(next.min.x - 12. - skip_w, foot.min.y), vec2(skip_w, 44.)), "wiz-skip", t!("Pular assistente", "Skip the wizard"), Kind::Ghost, true, None) {
            self.finish_wizard();
        }
        match step {
            0 => {
                let ok = paths::valid_game(std::path::Path::new(&self.cfg.game_dir));
                if button(ui, next, "wiz-next", t!("Próximo", "Next"), Kind::Primary, ok, Some(Icon::Chevron)) {
                    self.wizard_step = 1;
                }
            }
            1 => {
                if button(ui, next, "wiz-next", t!("Próximo", "Next"), Kind::Primary, self.rec.is_some(), Some(Icon::Chevron)) {
                    self.save_choices();
                    self.wizard_step = 2;
                }
            }
            s if s < last => {
                if button(ui, next, "wiz-next", t!("Próximo", "Next"), Kind::Primary, true, Some(Icon::Chevron)) {
                    self.wizard_step = step + 1;
                }
            }
            _ => {
                let ok = self.hw.is_some() && crate::checks::worst(&self.checks()) != Level::Bad;
                if button(ui, next, "wiz-play", t!("JOGAR", "PLAY"), Kind::Primary, ok, Some(Icon::Play)) {
                    self.finish_wizard();
                    self.play(ui.ctx());
                }
                if button(ui, Rect::from_min_size(pos2(next.min.x - 176., next.min.y), vec2(164., 44.)), "wiz-done", t!("Concluir", "Finish"), Kind::Secondary, true, Some(Icon::Check)) {
                    self.finish_wizard();
                }
            }
        }
    }

    /// The wizard's Shaders step: the preparation before the first play (recommended, can be
    /// skipped). On a fresh install `preload` does what `shaders` does (no session has noted
    /// pipelines yet); later it also warms the pipelines.
    fn wizard_shaders(&mut self, ui: &mut Ui, w: f32) {
        para(ui, w, t!("Os shaders são os pequenos programas que desenham cada efeito do jogo. Os do console precisam ser traduzidos para a sua placa, e o driver ainda precisa montar cada combinação (as pipelines). Sem preparar, isso acontece durante o jogo: as primeiras sessões travam, coisas aparecem atrasadas e, com 16 GB de RAM, sobra menos memória (já derrubou o driver num teste). Preparando agora, o jogo já abre com tudo traduzido.", "Shaders are the small programs that draw each of the game's effects. The console's have to be translated for your card, and the driver still has to build each combination (the pipelines). Without preparing, this happens while you play: the first sessions stutter, things show up late and, with 16 GB of RAM, less memory is left (it brought the driver down in a test). Preparing now, the game opens with everything translated."), 13.5, TEXT_MUTED);
        Self::shaders_learn_more(ui, w);
        let cmds = self.prep_commands();
        if cmds.is_empty() {
            glass_card(ui, w, |ui, iw| para(ui, iw, t!("Este victory.exe não tem o comando de preparação: o jogo vai traduzir os shaders enquanto roda (as primeiras sessões travam mais). Pode seguir.", "This victory.exe has no preparation command: the game will translate the shaders while it runs (the first sessions stutter more). You can go on."), 13.5, WARNING));
            return;
        }
        // the quick preparation when this victory.exe has both of its commands
        let quick = cmds.contains(&"shaders") && cmds.contains(&"warm");
        let cmd = if cmds.contains(&"preload") { "preload" } else { "shaders" };
        let game_ok = paths::valid_game(std::path::Path::new(&self.cfg.game_dir));
        let idle = self.job.is_none() && self.running.is_none() && game_ok;
        let mut light = self.cfg.prep_light;
        let (start, light_flip) = glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 10.;
            let r = take(ui, iw, 24.);
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, t!("Preparar os shaders agora (recomendado)", "Prepare the shaders now (recommended)"), font(15.5, "semibold"), TEXT);
            para(ui, iw, t!("Traduz os shaders e monta as pipelines que o jogo já usou nas suas sessões: leva uns 6 minutos (depende do processador) e só precisa de novo depois de atualizar o tradutor ou o driver de vídeo. Pode parar quando quiser: da próxima vez continua de onde parou. Dá para avançar no assistente enquanto prepara; só não abra o jogo junto.", "Translates the shaders and builds the pipelines the game has used in your sessions: it takes about 6 minutes (it depends on the processor) and is only needed again after updating the translator or the graphics driver. You can stop whenever you want: next time it goes on from where it stopped. You can move on in the wizard while it prepares; just do not open the game at the same time."), 13., TEXT_MUTED);
            let r = take(ui, iw, 44.);
            let start = button(ui, Rect::from_min_size(r.min, vec2(230., 44.)), "wiz-prep", t!("Preparar agora", "Prepare now"), Kind::Primary, idle, Some(Icon::Play));
            let flip = toggle_row(ui, iw, "wiz-prep-light", &mut light, t!("Deixar metade da CPU livre", "Leave half of the CPU free"), t!("Demora mais, mas o PC continua usável enquanto prepara.", "Takes longer, but the PC stays usable while it prepares."));
            (start, flip)
        });
        if light_flip {
            self.cfg.prep_light = light;
            self.save();
        }
        if start {
            if quick {
                self.start_prep_quick();
            } else {
                self.start_prep(cmd);
            }
        }
        if !game_ok {
            para(ui, w, t!("Escolha a pasta do jogo primeiro (passo 1).", "Choose the game folder first (step 1)."), 13., WARNING);
        }
        para(ui, w, t!("Depois de jogar uma ou duas vezes, rode a preparação rápida de novo em Shaders e pipelines: ela passa a montar também o que essas sessões usaram. A preparação completa, com todas as pipelines, fica lá para quando houver tempo.", "After playing once or twice, run the quick preparation again in Shaders and pipelines: it then also builds what those sessions used. The full preparation, with every pipeline, is there for when there is time."), 12.5, TEXT_FAINT);
        if self.job.is_some() || self.job_result.is_some() {
            self.job_panel(ui, w);
        }
    }

    /// "Saiba mais" in the wizard's Shaders step: what shaders are and how to play without
    /// stutter, for any player (open or closed is kept for the session in egui's memory).
    fn shaders_learn_more(ui: &mut Ui, w: f32) {
        let id = egui::Id::new("wiz-shaders-more");
        let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        let r = take(ui, w, 40.);
        let label = if open { t!("Mostrar menos", "Show less") } else { t!("Saiba mais", "Learn more") };
        if button(ui, Rect::from_min_size(r.min, vec2(180., 40.)), "wiz-shaders-more", label, Kind::Ghost, true, Some(Icon::Info)) {
            ui.data_mut(|d| d.insert_temp(id, !open));
        }
        if !open {
            return;
        }
        let sections: [(&str, &[&str]); 4] = [
            (
                t!("O que é um shader?", "What is a shader?"),
                &[t!("Cada coisa que você vê no jogo (luz, sombra, água, fumaça, a pele de um personagem) é desenhada por um pequeno programa chamado shader. Um jogo tem milhares deles.", "Everything you see in the game (light, shadow, water, smoke, a character's skin) is drawn by a small program called a shader. A game has thousands of them.")],
            ),
            (
                t!("Por que eles precisam ser preparados?", "Why do they need preparing?"),
                &[
                    t!("Os shaders deste jogo foram feitos para o console, numa \"língua\" que a sua placa de vídeo não entende. Antes de usar cada um, o Project Alpha precisa:", "This game's shaders were made for the console, in a \"language\" your graphics card does not understand. Before using each one, Project Alpha has to:"),
                    t!("1. Traduzir o shader do console para a língua da sua placa.", "1. Translate the console's shader into your card's language."),
                    t!("2. Montar cada combinação de shader com o jeito de desenhar (uma pipeline). Quem monta é o driver da sua placa de vídeo.", "2. Build each combination of a shader with the way it draws (a pipeline). Your graphics driver does the building."),
                    t!("É como receber um livro de receitas em outra língua: primeiro alguém traduz, depois a cozinha separa os ingredientes de cada prato.", "It is like getting a recipe book in another language: first someone translates it, then the kitchen gets each dish's ingredients ready."),
                ],
            ),
            (
                t!("E se eu não preparar antes?", "And if I do not prepare first?"),
                &[
                    t!("O jogo abre mesmo assim, mas faz esse trabalho na hora, enquanto você joga:", "The game opens anyway, but does this work on the spot, while you play:"),
                    t!("• Travadinhas, principalmente nas primeiras sessões e em lugares novos.", "• Stutter, above all in the first sessions and in new places."),
                    t!("• Coisas que aparecem atrasadas (um efeito ou uma luz que surge segundos depois).", "• Things that show up late (an effect or a light that appears seconds later)."),
                    t!("• Mais uso de memória. Em PCs com 16 GB de RAM, traduzir tudo durante o jogo já fez o driver de vídeo cair num teste.", "• More memory use. On PCs with 16 GB of RAM, translating everything during play brought the graphics driver down in a test."),
                    t!("O resultado fica guardado no seu PC. Só é preciso preparar de novo quando o Project Alpha atualizar o tradutor ou quando você atualizar o driver da placa de vídeo.", "The result is kept on your PC. You only need to prepare again when Project Alpha updates the translator or when you update your graphics driver."),
                ],
            ),
            (
                t!("O jeito mais liso de jogar", "The smoothest way to play"),
                &[
                    t!("1. Antes da primeira vez: clique em Preparar agora, aqui. Leva uns 6 minutos. Não abra o jogo ao mesmo tempo (os dois juntos esgotam a memória). Se precisar parar, pode: da próxima vez continua de onde parou.", "1. Before the first time: click Prepare now, here. It takes about 6 minutes. Do not open the game at the same time (both together run out of memory). If you need to stop, you can: next time it goes on from where it stopped."),
                    t!("2. Jogue uma ou duas sessões. Durante o jogo, o Project Alpha anota quais pipelines o jogo realmente usa.", "2. Play once or twice. While you play, Project Alpha notes which pipelines the game really uses."),
                    t!("3. Depois rode a \"Preparação rápida\" de novo em Shaders e pipelines. Ela monta antes as pipelines que essas sessões usaram, em uns 6 minutos, e o começo das próximas sessões fica bem mais liso. A \"Preparação completa\" monta todas as que o jogo já criou (dezenas de milhares): bom para deixar rodando quando houver tempo.", "3. Then run the \"Quick preparation\" again in Shaders and pipelines. It builds ahead of time the pipelines those sessions used, in about 6 minutes, and the start of the next sessions gets much smoother. The \"Full preparation\" builds every one the game has created (tens of thousands): good to leave running when there is time."),
                    t!("4. Depois de atualizar o Project Alpha ou o driver de vídeo: rode a preparação de novo, pelo launcher ou no jogo com F1 → PRELOAD SHADERS (essa é a completa: o jogo fecha, prepara numa janela e abre de novo sozinho).", "4. After updating Project Alpha or the graphics driver: run the preparation again, from the launcher or in the game with F1 → PRELOAD SHADERS (that one is the full one: the game closes, prepares in a window and opens again by itself)."),
                    t!("Dicas: com 16 GB de RAM, feche o navegador e outros programas pesados antes de preparar e antes de jogar. Para usar o PC enquanto prepara, ligue \"Deixar metade da CPU livre\": demora mais, mas o PC não fica lento.", "Tips: with 16 GB of RAM, close the browser and other heavy programs before preparing and before playing. To use the PC while it prepares, turn on \"Leave half of the CPU free\": it takes longer, but the PC does not slow down."),
                ],
            ),
        ];
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 6.;
            for (k, (title, lines)) in sections.iter().enumerate() {
                if k > 0 {
                    ui.add_space(4.);
                    hairline(ui, iw);
                    ui.add_space(4.);
                }
                let r = take(ui, iw, 22.);
                ui.painter().text(r.left_center(), Align2::LEFT_CENTER, *title, font(14.5, "semibold"), TEXT);
                for line in lines.iter() {
                    para(ui, iw, line, 13., TEXT_MUTED);
                }
            }
        });
    }

    /// The wizard's Instalação step: the GPU files and the choice of release or source.
    fn setup_wizard(&mut self, ui: &mut Ui, w: f32) {
        para(ui, w, t!("Os arquivos da sua placa de vídeo e, se você quiser, o caminho do código-fonte. A versão pronta é o recomendado.", "Your graphics card's files and, if you want, the source path. The ready-made release is the recommended one."), 13.5, TEXT_MUTED);
        self.setup_page(ui, w);
    }

    fn finish_wizard(&mut self) {
        self.cfg.wizard_done = true;
        if self.cfg.saved_at.is_none() {
            self.save_choices();
        } else {
            self.save();
        }
        // the recommendation card, unless the wizard's own AI step already answered
        self.ai_auto_maybe();
        self.page = Page::Play;
    }

    fn wizard_game(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1000.);
        let cover_tex = self.art.cover.clone();
        // the introduction sits on the surface (no box): the cover, a title, two short paragraphs
        {
            let iw = w;
            let img = 156.;
            let r = take(ui, iw, img + 6.);
            let cr = Rect::from_min_size(r.min, vec2(img, img));
            if let Some(tex) = &cover_tex {
                ui.painter().add(egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: black(0.40) }.as_shape(cr, RADIUS_CARD + 4.));
                cover(ui, tex, cr, RADIUS_CARD + 4., Color32::WHITE);
                glass::rim(ui.painter(), cr, RADIUS_CARD + 4., Color32::WHITE, 0.30);
            }
            let p = ui.painter().clone();
            spaced(&p, pos2(r.min.x + img + 28., r.min.y + 16.), Align2::LEFT_CENTER, t!("Vamos preparar o Project Alpha", "Let's set up Project Alpha"), font(24., "bold"), TEXT, -0.3);
            para_at(
                &p,
                pos2(r.min.x + img + 28., r.min.y + 42.),
                iw - img - 28.,
                t!("Este launcher inicia o jogo pelo victory.exe do repositório, com as configurações certas para o seu PC: detecta GPU, memória de vídeo, RAM, paginação e HAGS, escolhe console, DLSS, geração de quadros e texturas, e verifica tudo antes de jogar.\n\nPrimeiro, a pasta do jogo: a que tem game_scarlett_master.exe. Se o VILauncher já conhece uma, ela vem preenchida.", "This launcher starts the game through the repository's victory.exe with the right settings for your PC: it detects the GPU, video memory, RAM, page file and HAGS, picks the console, DLSS, frame generation and textures, and checks everything before playing.\n\nFirst, the game folder: the one with game_scarlett_master.exe. If VILauncher already knows one, it is filled in."),
                13.5,
                TEXT_MUTED,
            );
        }
        ui.add_space(6.);
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 12.;
            self.game_folder_block(ui, iw);
            if self.install.is_none() {
                self.folder_row(ui, iw, Pick::Repo, t!("Repositório", "Repository"), false, t!("Repositório não encontrado: escolha a pasta com Cargo.toml e apps\\victory.", "Repository not found: choose the folder with Cargo.toml and apps\\victory."));
            }
        });
    }

    // ------------------------------------------------------------------ modal

    fn draw_modal(&mut self, ctx: &egui::Context) {
        let Some(m) = &self.modal else { return };
        let (title, body, yes, no, is_confirm) = match m {
            Modal::Confirm { title, body, yes, no, .. } => (title.clone(), body.clone(), yes.clone(), no.clone(), true),
            Modal::Info { title, body } => (title.clone(), body.clone(), "OK".to_string(), None, false),
        };
        let width = 580.;
        let th = ctx.fonts(|f| f.layout(body.clone(), font(13.5, "regular"), TEXT, width - 56.).size().y);
        let size = vec2(width, (th + 200.).min(ctx.screen_rect().height() - 60.));
        let mut answer: Option<Option<bool>> = None;
        let closed = modal(ctx, "modal", size, &title, "", true, |ui, body_rect, foot| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(body_rect), |ui| {
                egui::ScrollArea::vertical().id_salt("modal-body").auto_shrink([false, false]).show(ui, |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&body).font(font(13.5, "regular")).color(TEXT_MUTED)).wrap());
                });
            });
            let bw = (text_width(ui, &yes, font(14., "semibold")) + 48.).max(120.);
            let yr = Rect::from_min_size(pos2(foot.max.x - bw, foot.center().y - 20.), vec2(bw, 40.));
            if button(ui, yr, "modal-yes", &yes, Kind::Primary, true, None) {
                answer = Some(Some(true));
            }
            let mut x = yr.min.x - 10.;
            if let Some(n) = &no {
                let nw = (text_width(ui, n, font(14., "semibold")) + 44.).max(104.);
                if button(ui, Rect::from_min_size(pos2(x - nw, yr.min.y), vec2(nw, 40.)), "modal-no", n, Kind::Secondary, true, None) {
                    answer = Some(Some(false));
                }
                x -= nw + 10.;
            }
            if is_confirm && button(ui, Rect::from_min_size(pos2(x - 116., yr.min.y), vec2(116., 40.)), "modal-cancel", t!("Cancelar", "Cancel"), Kind::Ghost, true, None) {
                answer = Some(None);
            }
        });
        if closed && answer.is_none() {
            answer = Some(None);
        }
        if let Some(a) = answer {
            self.answer(ctx, a);
        }
    }

    /// `--screenshot FILE`: renders the window to a PNG after the page's work settled, then exits.
    pub fn screenshot(&mut self, ctx: &egui::Context) {
        let settled = self.hw.is_some() && !self.detecting;
        let Some((path, frames)) = &mut self.shot else { return };
        if settled || *frames > 600 {
            *frames += 1;
        }
        if *frames == 30 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        let image = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = image {
            let [w, h] = img.size;
            if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, img.as_raw().to_vec()) {
                if let Some(d) = std::path::Path::new(&*path).parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                let _ = buf.save(&*path);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint();
    }
}

/// One item of the Gráficos page: its choices (value, label), the value now and the
/// recommended one, the impact badges, the explanation and a note (Avançado).
struct GfxRow<'a> {
    id: &'static str,
    title: &'a str,
    list: &'a [(&'a str, &'a str)],
    value: &'a str,
    rec: &'a str,
    /// The width of one choice.
    bw: f32,
    enabled: bool,
    vram: (&'a str, Color32),
    perf: (&'a str, Color32),
    text: String,
    note: Option<String>,
}

/// Draws a [`GfxRow`]; the value picked, if one was.
fn gfx_row<'a>(ui: &mut Ui, w: f32, row: &GfxRow<'a>) -> Option<&'a str> {
    let seg_w = (row.list.len() as f32 * row.bw + 6.).min(w * 0.58);
    let text_w = w - 44.;
    let note_h = row.note.as_ref().map_or(0., |n| text_height(ui, n, 12.5, text_w) + 6.);
    let text_h = text_height(ui, &row.text, 13., text_w);
    let r = take(ui, w, 96. + text_h + note_h);
    let p = ui.painter().clone();
    glass::panel(&p, r);
    let tf = font(15.5, "semibold");
    p.text(pos2(r.min.x + 22., r.min.y + 30.), Align2::LEFT_CENTER, fit(ui, row.title, tf.clone(), r.width() - seg_w - 60.), tf, TEXT);
    // the badges, then the recommendation when the value is another
    let mut x = r.min.x + 22.;
    let y = r.min.y + 62.;
    let label_of = |v: &str| row.list.iter().find(|(k, _)| *k == v).map(|(_, l)| *l);
    let rec_chip = (row.value != row.rec).then(|| label_of(row.rec).map(|l| tf!("recomendado: {l}", "recommended: {l}"))).flatten();
    for (text, tone) in [(row.vram.0.to_string(), row.vram.1), (row.perf.0.to_string(), row.perf.1)].into_iter().chain(rec_chip.map(|c| (c, WARNING))) {
        let cw = glass::chip_width(ui, &text, true);
        if x + cw > r.max.x - 18. {
            break;
        }
        glass::chip(&p, pos2(x, y), &text, Some(tone));
        x += cw + 8.;
    }
    para_at(&p, pos2(r.min.x + 22., r.min.y + 84.), text_w, &row.text, 13., TEXT_MUTED);
    if let Some(n) = &row.note {
        para_at(&p, pos2(r.min.x + 22., r.min.y + 90. + text_h), text_w, n, 12.5, WARNING);
    }
    let labels: Vec<&str> = row.list.iter().map(|(_, l)| *l).collect();
    let sel = row.list.iter().position(|(k, _)| *k == row.value);
    let seg = Rect::from_min_size(pos2(r.max.x - 18. - seg_w, r.min.y + 13.), vec2(seg_w, 34.));
    segmented(ui, seg, (row.id, "seg"), &labels, sel, row.enabled).map(|k| row.list[k].0)
}

/// The colour of a part of the VRAM estimate.
fn part_color(part: crate::graphics::Part) -> Color32 {
    use crate::graphics::Part;
    match part {
        Part::Base => Color32::from_rgb(0x8a, 0x82, 0xa8),
        Part::Textures => ACCENT_B,
        Part::Upscaler => ACCENT_A,
        Part::FrameGen => Color32::from_rgb(0x4f, 0xc3, 0xf7),
        Part::RayTracing => Color32::from_rgb(0xff, 0x9f, 0x43),
    }
}

/// The height of the Teste ao vivo drawing for a card `w` wide.
fn live_height(w: f32) -> f32 {
    (w * 0.40).clamp(250., 340.)
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
        self.draw(ctx);
        self.screenshot(ctx);
    }
}
