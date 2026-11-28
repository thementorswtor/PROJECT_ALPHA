//! Every screen, in the Liquid Glass style of theme.rs: the blurred art behind everything, a
//! floating glass sidebar, glass cards with gutters, capsule buttons. Text in Brazilian
//! Portuguese.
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
        egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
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

impl App {
    pub fn draw(&mut self, ctx: &egui::Context) {
        let busy = self.running.is_some() || self.job.is_some() || self.detecting;
        ctx.request_repaint_after(Duration::from_millis(if busy { 100 } else { 250 }));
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
            self.backdrop(ui, r);
            let compact = r.width() < COMPACT_BELOW;
            let side = Rect::from_min_max(pos2(OUTER, OUTER), pos2(OUTER + if compact { 76. } else { 228. }, r.max.y - OUTER));
            let left = side.max.x + GUTTER + 6.;
            let drag = ui.interact(Rect::from_min_max(pos2(left, 0.), pos2(r.max.x - 140., 76.)), ui.id().with("drag"), Sense::click_and_drag());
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
                Page::Pc => "Seu PC",
                Page::Checks => "Verificação",
                Page::Prep => "Shaders e pipelines",
                Page::Saves => "Saves",
                Page::Logs => "Logs e histórico",
                Page::Settings => "Configurações",
                Page::Keys => "Teclado e mouse",
                Page::Advanced => "Avançado",
                Page::Ai => "Configurar com IA",
                Page::Pad => "Controle",
                Page::About => "Sobre",
                Page::Wizard => "Bem-vindo ao Project Alpha",
            };
            let title_right = self.top_bar(ui, r);
            let tf = font(30., "bold");
            ui.painter().text(pos2(left, 46.), Align2::LEFT_CENTER, fit(ui, title, tf.clone(), title_right - left - 16.), tf, TEXT);
            let area = Rect::from_min_max(pos2(left, 86.), pos2(r.max.x - OUTER - 6., r.max.y - 66.));
            match self.page {
                Page::Play => self.play_page(ui, area),
                Page::Pc => scrolled(self, ui, area, "pc", |me, ui, w| me.pc_page(ui, w)),
                Page::Checks => scrolled(self, ui, area, "checks", |me, ui, w| me.checks_page(ui, w)),
                Page::Prep => scrolled(self, ui, area, "prep", |me, ui, w| me.prep_page(ui, w)),
                Page::Saves => scrolled(self, ui, area, "saves", |me, ui, w| me.saves_page(ui, w)),
                Page::Logs => scrolled(self, ui, area, "logs", |me, ui, w| me.logs_page(ui, w)),
                Page::Settings => scrolled(self, ui, area, "settings", |me, ui, w| me.settings_page(ui, w)),
                Page::Keys => scrolled(self, ui, area, "keys", |me, ui, w| me.keys_page(ui, w)),
                Page::Advanced => scrolled(self, ui, area, "advanced", |me, ui, w| me.advanced_page(ui, w)),
                Page::Ai => scrolled(self, ui, area, "ai", |me, ui, w| me.ai_page(ui, w)),
                Page::Pad => scrolled(self, ui, area, "pad", |me, ui, w| me.pad_page(ui, w)),
                Page::About => scrolled(self, ui, area, "about", |me, ui, w| me.about_page(ui, w)),
                Page::Wizard => self.wizard_page(ui, area),
            }
            self.status_bar(ui, Rect::from_min_max(pos2(left, r.max.y - OUTER - 36.), pos2(r.max.x - OUTER - 30., r.max.y - OUTER)));
            self.toast(ui, r);
            self.resize_grips(ui, r);
            ui.painter().rect_stroke(r, 0., Stroke::new(1.0_f32, white(0.10)), egui::StrokeKind::Inside);
        });
        self.draw_modal(ctx);
    }

    /// The blurred art, cover-fitted, a little darker at the top behind the title.
    fn backdrop(&self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(r, 0., Color32::from_rgb(0x1a, 0x10, 0x24));
        if let Some(tex) = &self.art.backdrop {
            cover(ui, tex, r, 0., Color32::WHITE);
        }
        glass::ramp(&p, r, 0., black(0.30), 0.22);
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
        glass::paint(&p, side, RADIUS_PANEL, &Style::PANEL);
        let head = side.min + vec2(if compact { (side.width() - 44.) / 2. } else { 16. }, 18.);
        if let Some(logo) = &self.art.logo {
            let lr = Rect::from_min_size(head, vec2(44., 44.));
            p.add(egui::epaint::Shadow { offset: [0, 4], blur: 12, spread: 0, color: black(0.35) }.as_shape(lr, 12.));
            egui::Image::new((logo.id(), lr.size())).corner_radius(12.).paint_at(ui, lr);
            glass::rim(&p, lr, 12., Color32::WHITE, 0.45);
        }
        if !compact {
            p.text(pos2(head.x + 58., head.y + 14.), Align2::LEFT_CENTER, "Project Alpha", font(16., "bold"), TEXT);
            p.text(pos2(head.x + 58., head.y + 33.), Align2::LEFT_CENTER, format!("Launcher {}", app::VERSION), font(12., "regular"), TEXT_FAINT);
        }
        let bad = self.hw.is_some() && crate::checks::worst(&self.checks()) == Level::Bad;
        let mut entries = vec![(Page::Play, Icon::Play, "Jogar", false), (Page::Pc, Icon::Server, "Seu PC", false), (Page::Checks, Icon::Shield, "Verificação", bad)];
        if !self.prep_commands().is_empty() {
            entries.push((Page::Prep, Icon::Download, "Shaders e pipelines", false));
        }
        entries.push((Page::Keys, Icon::Keyboard, "Teclado e mouse", false));
        entries.push((Page::Pad, Icon::Gamepad, "Controle", false));
        entries.push((Page::Ai, Icon::Sparkle, "Configurar com IA", false));
        entries.push((Page::Saves, Icon::History, "Saves", false));
        entries.push((Page::Logs, Icon::News, "Logs e histórico", false));
        let bottom = [(Page::Advanced, Icon::Mods, "Avançado"), (Page::Settings, Icon::Gear, "Configurações"), (Page::About, Icon::Info, "Sobre")];
        // the items share the height there is (a short window packs them closer)
        let top = side.min.y + 86.;
        let room = side.height() - 86. - 14.;
        let step = (room / (entries.len() + bottom.len()) as f32 - 0.5).clamp(36., 48.);
        let ih = step - 6.;
        let item = |k: f32| Rect::from_min_size(pos2(side.min.x + 10., top + step * k), vec2(side.width() - 20., ih));
        for (k, (page, icon, label, warn)) in entries.into_iter().enumerate() {
            let selected = self.page == page;
            if nav_item(ui, item(k as f32), ("nav", k), icon, label, compact, selected, warn && !selected) {
                self.page = page;
            }
        }
        let n = bottom.len();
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
        let cy = 46.;
        let mut right = r.max.x - OUTER - 4.;
        let b = |right: f32, d: f32| Rect::from_min_size(pos2(right - d, cy - d / 2.), vec2(d, d));
        if icon_button(ui, b(right, 34.), "win-close", Icon::Close, true, "Fechar (o jogo continua aberto)") {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        right -= 42.;
        if icon_button(ui, b(right, 34.), "win-min", Icon::Minimize, false, "Minimizar") {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        right -= 34. + 22.;
        if glass::brand_button(ui, b(right, 38.), "top-gh", Brand::GitHub, "GitHub") {
            paths::open_url(app::GITHUB_URL);
        }
        right -= 46.;
        if glass::brand_button(ui, b(right, 38.), "top-dc", Brand::Discord, "Discord") {
            paths::open_url(app::DISCORD_URL);
        }
        right -= 38. + 14.;
        let mut chip_button = |ui: &mut Ui, label: String, tone: Color32, id: &str| -> bool {
            let w = glass::chip_width(ui, &label, true) + 8.;
            let rect = Rect::from_min_size(pos2(right - w, cy - 15.), vec2(w, 30.));
            right -= w + 8.;
            let hit = ui.interact(rect, ui.id().with(id), Sense::click());
            let h = ui.ctx().animate_bool_with_time(ui.id().with((id, "h")), hit.hovered(), QUICK);
            let p = ui.painter().clone();
            glass::paint(&p, rect, 15., &Style { fill: 0.10 + 0.06 * h, rim: 0.0, shine: 0.10, shadow: 0.3, ..Style::CARD });
            p.rect_filled(rect, 15., fade(tone, 0.16));
            glass::rim(&p, rect, 15., tone, 0.6 + 0.3 * h);
            dot(&p, pos2(rect.min.x + 15., rect.center().y), tone);
            p.text(pos2(rect.min.x + 26., rect.center().y), Align2::LEFT_CENTER, label, font(12.5, "semibold"), TEXT);
            hand(ui, &hit);
            hit.clicked()
        };
        if let Some(run) = &self.running {
            let fps = self.live_fps.map(|f| format!(" · {f:.1} FPS")).unwrap_or_default();
            if chip_button(ui, format!("Jogando {}{fps}", history::duration(run.started.elapsed().as_secs())), SUCCESS, "pill-run") {
                self.page = Page::Play;
            }
        }
        if let Some(Ok(info)) = &self.update {
            if info.has_news() {
                let label = match (&info.release, info.commits_ahead) {
                    (Some((tag, _)), _) => format!("Nova versão {tag}"),
                    (None, Some(n)) => format!("{n} atualização(ões) no GitHub"),
                    _ => String::new(),
                };
                let url = info.release.as_ref().map(|r| r.1.clone()).unwrap_or_else(|| info.commits_url.clone());
                if chip_button(ui, label, ACCENT, "pill-upd") {
                    paths::open_url(&url);
                }
            }
        }
        if let Some(j) = &self.job {
            let label = format!("{} · {}", j.kind.label(), history::duration(j.started.elapsed().as_secs()));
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
            ((if self.detecting { "Lendo o hardware..." } else { "Pronto." }).to_string(), TEXT_FAINT, None)
        } else {
            (text, TEXT_MUTED, Some(level_color(level)))
        };
        let f = font(12.5, "regular");
        let shown = fit(ui, &shown, f.clone(), bar.width() - 60.);
        let w = (text_width(ui, &shown, f.clone()) + if dotc.is_some() { 48. } else { 32. }).min(bar.width());
        let rect = Rect::from_min_size(bar.min, vec2(w, bar.height()));
        let p = ui.painter().clone();
        glass::paint(&p, rect, rect.height() / 2., &Style { fill: 0.08, shine: 0.06, rim: 0.22, shadow: 0.3, ..Style::PANEL });
        let mut x = rect.min.x + 16.;
        if let Some(c) = dotc {
            dot(&p, pos2(x + 2., rect.center().y), c);
            x += 16.;
        }
        p.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, shown, f, color);
    }

    // ------------------------------------------------------------------ play

    fn play_page(&mut self, ui: &mut Ui, area: Rect) {
        let bh = (area.height() * 0.5).clamp(230., 340.);
        let banner = Rect::from_min_max(pos2(area.min.x, area.min.y + 4.), pos2(area.max.x, area.min.y + 4. + bh));
        let p = ui.painter().clone();
        p.add(egui::epaint::Shadow { offset: [0, 14], blur: 36, spread: 0, color: black(0.45) }.as_shape(banner, RADIUS_PANEL));
        p.rect_filled(banner, RADIUS_PANEL, Color32::from_rgb(0x20, 0x14, 0x2c));
        if let Some(tex) = self.art.splash.clone() {
            cover(ui, &tex, banner, RADIUS_PANEL, Color32::WHITE);
        }
        glass::ramp(&p, banner, RADIUS_PANEL, black(0.86), -0.64);
        glass::ramp(&p, banner, RADIUS_PANEL, white(0.10), 0.3);
        glass::rim(&p, banner, RADIUS_PANEL, Color32::WHITE, 0.45);

        // readiness, bottom left
        let checks = self.checks();
        let worst = crate::checks::worst(&checks);
        let (state, head, sub, color) = if let Some(run) = &self.running {
            let fps = self.live_fps.map(|f| format!(" · {f:.1} fps")).unwrap_or_default();
            ("Rodando", "Jogo rodando".to_string(), format!("pid {} · {} · {}{fps}", run.pid, history::duration(run.started.elapsed().as_secs()), run.setup), SUCCESS)
        } else if self.hw.is_none() {
            ("Lendo", "Lendo o hardware...".to_string(), "Um instante.".to_string(), TEXT_MUTED)
        } else if worst == Level::Bad {
            let n = checks.iter().filter(|c| c.level == Level::Bad).count();
            ("Bloqueado", format!("{n} item(ns) impedem o jogo"), "Veja a Verificação para corrigir.".to_string(), DANGER)
        } else {
            let summary = format!("{}, DLSS {}, geração de quadros {}", config::label(&CONSOLES, &self.cfg.console), config::label(&DLSS, &self.cfg.dlss), config::label(&FRAMEGEN, &self.cfg.framegen));
            (if worst == Level::Warn { "Com avisos" } else { "Pronto" }, "Pronto para jogar".to_string(), summary, if worst == Level::Warn { WARNING } else { SUCCESS })
        };
        let play_w = 216.;
        let text_w = banner.width() - play_w - 28. * 3.;
        let x = banner.min.x + 28.;
        glass::chip(&p, pos2(x, banner.max.y - 96.), state, Some(color));
        let hf = font(26., "bold");
        p.text(pos2(x, banner.max.y - 60.), Align2::LEFT_CENTER, fit(ui, &head, hf.clone(), text_w), hf, TEXT);
        let sf = font(13.5, "regular");
        p.text(pos2(x, banner.max.y - 31.), Align2::LEFT_CENTER, fit(ui, &sub, sf.clone(), text_w), sf, mix(TEXT_MUTED, TEXT, 0.35));

        // the one primary action, bottom right
        let play = Rect::from_min_size(pos2(banner.max.x - 28. - play_w, banner.max.y - 28. - 60.), vec2(play_w, 60.));
        let label = if self.running.is_some() { "RODANDO" } else { "JOGAR" };
        let can = self.running.is_none() && self.hw.is_some();
        if button_font(ui, play, "play", label, Kind::Primary, can, Some(Icon::Play), font(19., "black"), 1.4) {
            self.play(ui.ctx());
        }

        let below = Rect::from_min_max(pos2(area.min.x, banner.max.y + 12.), area.max);
        scrolled(self, ui, below, "play-rows", |me, ui, w| me.play_rows(ui, w, &checks));
    }

    fn play_rows(&mut self, ui: &mut Ui, w: f32, checks: &[Check]) {
        let gap = 16.;
        let half = (w - gap) / 2.;
        let rh = 68.;
        if let Some(Ok(info)) = self.update.clone() {
            if info.has_news() {
                let r = take(ui, w, rh);
                let (title, meta, url) = match &info.release {
                    Some((tag, url)) => (format!("Nova versão: {tag}"), "Abra a página para ver o que mudou e baixar.".to_string(), url.clone()),
                    None => (
                        format!("{} atualização(ões) novas no GitHub", info.commits_ahead.unwrap_or(0)),
                        format!("O branch {} tem commits que este repositório ainda não tem: git pull e compile de novo.", info.branch),
                        info.commits_url.clone(),
                    ),
                };
                if section_row(ui, r, "row-upd", Icon::Download, &title, &meta, Status { text: "Abrir página", color: Some(ACCENT) }, true) {
                    paths::open_url(&url);
                }
            }
        }
        if let Some(j) = &self.job {
            let r = take(ui, w, rh);
            let last = self.job_log.back().cloned().unwrap_or_default();
            let title = format!("{} · {}", j.title, history::duration(j.started.elapsed().as_secs()));
            let page = if j.kind == crate::jobs::Kind::Prep { Page::Prep } else { Page::Checks };
            if section_row(ui, r, "row-job", Icon::Refresh, &title, &last, Status { text: "Ver saída", color: Some(WARNING) }, true) {
                self.page = page;
            }
        }
        let row = take(ui, w, rh);
        let left = Rect::from_min_size(row.min, vec2(half, rh));
        let right = Rect::from_min_size(pos2(row.min.x + half + gap, row.min.y), vec2(half, rh));
        let game_ok = paths::valid_game(std::path::Path::new(&self.cfg.game_dir));
        let game_meta = if self.cfg.game_dir.is_empty() { format!("Escolha a pasta com {}", paths::GAME_EXE) } else { self.cfg.game_dir.clone() };
        let st = if game_ok { Status { text: "Pronto", color: Some(SUCCESS) } } else { Status { text: "Falta", color: Some(DANGER) } };
        if section_row(ui, left, "row-game", Icon::Folder, "Jogo", &game_meta, st, true) {
            self.page = Page::Settings;
        }
        let exe_meta = self.exe().map(|e| e.display().to_string()).unwrap_or_else(|| "Repositório não encontrado".into());
        let st = if self.exe_present() { Status { text: "Compilado", color: Some(SUCCESS) } } else { Status { text: "Falta", color: Some(DANGER) } };
        if section_row(ui, right, "row-exe", Icon::Server, &format!("victory.exe ({})", self.cfg.build), &exe_meta, st, true) {
            self.page = Page::Checks;
        }
        let row = take(ui, w, rh);
        let left = Rect::from_min_size(row.min, vec2(half, rh));
        let right = Rect::from_min_size(pos2(row.min.x + half + gap, row.min.y), vec2(half, rh));
        let recommended = self.rec.as_ref().is_some_and(|r| self.cfg.is_recommended(r));
        let set_meta = format!(
            "{} · DLSS {} · FG {} · mip {}{}{}",
            self.cfg.console,
            config::label(&DLSS, &self.cfg.dlss),
            config::label(&FRAMEGEN, &self.cfg.framegen),
            config::label(&MIP_DROP, &self.cfg.mip_drop),
            if self.cfg.ray_tracing { " · RT" } else { "" },
            if self.cfg.mnk { " · teclado e mouse" } else { "" }
        );
        let st = if recommended { Status { text: "Recomendado", color: Some(SUCCESS) } } else { Status { text: "Alterado", color: Some(WARNING) } };
        if section_row(ui, left, "row-set", Icon::Gear, "Configuração", &set_meta, st, true) {
            self.page = Page::Pc;
        }
        let bad = checks.iter().filter(|c| c.level == Level::Bad).count();
        let warn = checks.iter().filter(|c| c.level == Level::Warn).count();
        let (txt, col) = if bad > 0 { (format!("{bad} problema(s)"), DANGER) } else if warn > 0 { (format!("{warn} aviso(s)"), WARNING) } else { ("Tudo certo".to_string(), SUCCESS) };
        let meta = checks.iter().filter(|c| c.level != Level::Ok).map(|c| c.title.clone()).collect::<Vec<_>>().join(", ");
        let meta = if meta.is_empty() { "Jogo, build, DLSS, RAM, paginação".to_string() } else { meta };
        if section_row(ui, right, "row-checks", Icon::Shield, "Verificação", &meta, Status { text: &txt, color: Some(col) }, true) {
            self.page = Page::Checks;
        }
        if let Some(last) = self.history.first().cloned() {
            ui.add_space(2.);
            heading(ui, w, "Última sessão");
            let col = if last.reason.is_normal() { SUCCESS } else if last.reason.kind == "suspended" { WARNING } else { DANGER };
            glass_card(ui, w, |ui, iw| {
                let r = take(ui, iw, 26.);
                let p = ui.painter().clone();
                dot(&p, pos2(r.min.x + 5., r.center().y), col);
                let fps = last.fps.map(|f| format!(" · média {:.1} fps (mín {:.0}, máx {:.0})", f.average, f.min, f.max)).unwrap_or_default();
                let meta = format!("{} · {}{fps}", last.started, history::duration(last.seconds));
                let mf = font(12.5, "regular");
                let mw = text_width(ui, &meta, mf.clone()).min(iw * 0.55);
                p.text(pos2(r.max.x, r.center().y), Align2::RIGHT_CENTER, fit(ui, &meta, mf.clone(), mw), mf, TEXT_MUTED);
                let tf = font(16., "semibold");
                p.text(pos2(r.min.x + 20., r.center().y), Align2::LEFT_CENTER, fit(ui, &last.reason.title, tf.clone(), iw - mw - 40.), tf, TEXT);
                ui.add_space(-6.);
                para(ui, iw, &app::reason_body(&last.reason), 13., TEXT_MUTED);
            });
            self.history_table(ui, w, 5);
        }
    }

    fn history_table(&mut self, ui: &mut Ui, w: f32, n: usize) {
        if self.history.is_empty() {
            return;
        }
        heading(ui, w, "Histórico");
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
            let labels = ["Quando", "Duração", "Média", "Motivo", "Configuração"];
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
                p.text(pos2(cols[3] + 14., y), Align2::LEFT_CENTER, fit(ui, &h.reason.title, f.clone(), reason_w), f.clone(), TEXT);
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
            glass_card(ui, w, |ui, iw| para(ui, iw, "Lendo o hardware...", 13.5, TEXT_MUTED));
            return;
        };
        glass_card(ui, w, |ui, w| {
            ui.spacing_mut().item_spacing.y = 10.;
            let g = &hw.gpu;
            let rtx = if g.rtx_generation > 0 { format!(" · geração RTX {}", g.rtx_generation) } else { String::new() };
            Self::kv(ui, w, "GPU", &format!("{} ({}){rtx}", g.name, if g.vendor.is_empty() { "?" } else { &g.vendor }), TEXT);
            Self::kv(ui, w, "Memória de vídeo", &format!("{:.1} GB (classe {} GB) · {}", g.vram_gb, g.vram_class_gb, g.vram_source), TEXT);
            Self::kv(ui, w, "RAM", &format!("{:.1} GB (classe {} GB) · {:.1} GB livres agora", hw.ram.total_gb, hw.ram.class_gb, hw.ram.free_gb), if hw.ram.free_gb < 6. { WARNING } else { TEXT });
            Self::kv(ui, w, "Arquivo de paginação", &format!("{:.1} GB{}", hw.pagefile.total_gb, if hw.pagefile.system_managed == Some(true) { " (gerenciado pelo sistema)" } else { "" }), if hw.pagefile.total_gb < 16. { WARNING } else { TEXT });
            Self::kv(ui, w, "HAGS", if hw.hags { "ligado" } else { "desligado (geração de quadros indisponível)" }, if hw.hags { TEXT } else { WARNING });
            if full {
                Self::kv(ui, w, "Driver", if g.driver.is_empty() { "?" } else { &g.driver }, TEXT);
                Self::kv(ui, w, "Resizable BAR", &format!("{}{}", hw.resizable_bar, if hw.bar1_mb > 0 { format!(" (BAR1 {} MiB)", hw.bar1_mb) } else { String::new() }), TEXT);
                let avx = match hw.cpu.avx2 {
                    Some(true) => "AVX2",
                    Some(false) => "sem AVX2",
                    None => "AVX2 ?",
                };
                Self::kv(ui, w, "CPU", &format!("{} · {} núcleos / {} threads · {avx}", hw.cpu.name, hw.cpu.cores, hw.cpu.logical), if hw.cpu.avx2 == Some(false) { DANGER } else { TEXT });
                Self::kv(ui, w, "Windows", &format!("{} {} (build {})", hw.windows.product, hw.windows.version, hw.windows.build), TEXT);
                if !g.others.is_empty() {
                    Self::kv(ui, w, "Outros adaptadores", &g.others.join(", "), TEXT_MUTED);
                }
                let apps: Vec<String> = hw.heavy_apps.iter().map(|a| format!("{} ~{} MB", a.name, a.ram_mb)).collect();
                Self::kv(ui, w, "Apps pesados abertos", &if apps.is_empty() { "nenhum".to_string() } else { apps.join(", ") }, if apps.is_empty() { TEXT } else { WARNING });
            }
        });
    }

    fn pc_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1000.);
        let r = heading(ui, w, "Hardware detectado");
        let label = if self.detecting { "Lendo..." } else { "Atualizar detecção" };
        if button(ui, Rect::from_min_size(pos2(r.max.x - 196., r.center().y - 18.), vec2(196., 36.)), "pc-detect", label, Kind::Secondary, !self.detecting, Some(Icon::Refresh)) {
            self.detect();
        }
        self.hardware_summary(ui, w, true);
        ui.add_space(4.);
        let r = heading(ui, w, "Configurações automáticas");
        let recommended = self.rec.as_ref().is_some_and(|rec| self.cfg.is_recommended(rec));
        if button(ui, Rect::from_min_size(pos2(r.max.x - 226., r.center().y - 18.), vec2(226., 36.)), "pc-restore", "Restaurar recomendado", Kind::Secondary, !recommended && self.rec.is_some(), Some(Icon::Refresh)) {
            self.restore_recommended();
        }
        if let Some(repo) = self.repo.clone() {
            let (_, from, _, _) = crate::launch::plan(&self.cfg, &repo);
            if !from.is_empty() {
                para(ui, w, &format!("O menu F1 do jogo salvou depois do launcher: no próximo início valem os valores dele para {}. Mudar algo aqui volta a valer o launcher.", from.join(", ")), 13., WARNING);
            }
        }
        self.settings_cards(ui, w, true);
        if let Some(rec) = self.rec.clone() {
            if !rec.warnings.is_empty() {
                heading(ui, w, "Avisos");
                glass::glass_card_styled(ui, w, 20., Style::CARD.rimmed(WARNING), |ui, iw| {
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
            glass_card(ui, w, |ui, iw| para(ui, iw, "As recomendações aparecem quando a detecção terminar.", 13.5, TEXT_MUTED));
            return;
        };
        let s = &rec.settings;
        let why = &rec.reasons;
        let mut changed = false;
        let idle = edit && self.running.is_none();
        let row = |ui: &mut Ui, title: &str, list: &[(&str, &str)], value: &mut String, rec_value: &str, reason: &str, bw: f32| -> bool {
            let seg_w = (list.len() as f32 * bw + 6.).min(w * 0.6);
            let text_w = w - 44.;
            let h = 72. + text_height(ui, reason, 13., text_w);
            let r = take(ui, w, h);
            let p = ui.painter().clone();
            glass::panel(&p, r);
            let tf = font(15.5, "semibold");
            let title_w = r.width() - seg_w - 60.;
            p.text(pos2(r.min.x + 22., r.min.y + 30.), Align2::LEFT_CENTER, fit(ui, title, tf.clone(), title_w), tf.clone(), TEXT);
            let tw = text_width(ui, title, tf).min(title_w);
            if value != rec_value {
                let chip = format!("recomendado: {}", config::label(list, rec_value));
                if tw + 40. + glass::chip_width(ui, &chip, true) < r.width() - seg_w - 30. {
                    glass::chip(ui.painter(), pos2(r.min.x + 34. + tw, r.min.y + 30.), &chip, Some(WARNING));
                }
            }
            para_at(&p, pos2(r.min.x + 22., r.min.y + 54.), text_w, reason, 13., TEXT_MUTED);
            let labels: Vec<&str> = list.iter().map(|(_, l)| *l).collect();
            let sel = list.iter().position(|(k, _)| *k == value.as_str());
            let seg = Rect::from_min_size(pos2(r.max.x - 18. - seg_w, r.min.y + 13.), vec2(seg_w, 34.));
            if let Some(k) = segmented(ui, seg, ("seg", title), &labels, sel, idle) {
                *value = list[k].0.to_string();
                return true;
            }
            false
        };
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
        if row(ui, "Geração de quadros", &FRAMEGEN, &mut v, &s.framegen, &why.framegen, 70.) {
            self.cfg.framegen = v;
            changed = true;
        }
        let mut v = self.cfg.mip_drop.clone();
        let mips = [("auto", "Adaptativo"), ("0", "0"), ("1", "1"), ("2", "2"), ("3", "3")];
        if row(ui, "Mip drop (texturas)", &mips, &mut v, &s.mip_drop, &why.mip_drop, 58.) {
            self.cfg.mip_drop = v;
            changed = true;
        }
        let mut v = (if self.cfg.ray_tracing { "1" } else { "0" }).to_string();
        let rt_rec = if s.ray_tracing { "1" } else { "0" };
        let rt = [("0", "Desligado"), ("1", "Ligado")];
        if row(ui, "Ray tracing", &rt, &mut v, rt_rec, &format!("{} (VICTORY_BVH_BUILDER=1, lento, ainda quebrado)", why.ray_tracing), 96.) {
            self.cfg.ray_tracing = v == "1";
            changed = true;
        }
        let mut v = (if self.cfg.residency_off { "1" } else { "0" }).to_string();
        let res = [("0", "Padrão"), ("1", "Desligar")];
        if row(ui, "Despejo por prioridade", &res, &mut v, if s.residency_off { "1" } else { "0" }, &why.residency_off, 96.) {
            self.cfg.residency_off = v == "1";
            changed = true;
        }
        let mut v = self.cfg.build.clone();
        let builds = [("release", "release"), ("diag", "diag")];
        if row(ui, "Build", &builds, &mut v, &s.build, &why.build, 84.) {
            self.cfg.build = v;
            changed = true;
        }
        if changed {
            self.save_choices();
            self.refresh_paths();
        }
    }

    // ------------------------------------------------------------------ checks

    pub(crate) fn check_cards(&mut self, ui: &mut Ui, w: f32) {
        if self.hw.is_none() {
            glass_card(ui, w, |ui, iw| para(ui, iw, "Lendo o hardware...", 13.5, TEXT_MUTED));
            return;
        }
        let busy = self.job.is_some();
        for (k, c) in self.checks().into_iter().enumerate() {
            let has_fix = c.fix != Fix::None;
            let fix_w = if has_fix { (text_width(ui, &c.fix_label, font(14., "semibold")) + 44.).max(120.) } else { 0. };
            let text_w = w - 64. - if has_fix { fix_w + 20. } else { 0. };
            let h = (48. + text_height(ui, &c.detail, 13., text_w)).max(66.);
            let r = take(ui, w, h);
            let p = ui.painter().clone();
            let style = if c.level == Level::Bad { Style::CARD.rimmed(DANGER) } else { Style::CARD };
            glass::paint(&p, r, RADIUS_CARD, &style);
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
    }

    fn checks_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1000.);
        let r = heading(ui, w, "Antes de jogar");
        if button(ui, Rect::from_min_size(pos2(r.max.x - 190., r.center().y - 18.), vec2(190., 36.)), "chk-again", "Verificar de novo", Kind::Secondary, !self.detecting, Some(Icon::Refresh)) {
            self.refresh_live(true);
            self.detect();
        }
        self.check_cards(ui, w);
        let apps = self.hw.as_ref().map(|h| h.heavy_apps.clone()).unwrap_or_default();
        if !apps.is_empty() {
            heading(ui, w, "Apps pesados abertos");
            for (k, a) in apps.iter().enumerate() {
                let r = take(ui, w, 56.);
                let p = ui.painter().clone();
                glass::panel(&p, r);
                p.text(pos2(r.min.x + 22., r.center().y), Align2::LEFT_CENTER, format!("{} · {} processo(s) · ~{} MB", a.name, a.count, a.ram_mb), font(14., "regular"), TEXT);
                if button(ui, Rect::from_min_size(pos2(r.max.x - 120., r.center().y - 17.), vec2(104., 34.)), ("close-app", k), "Fechar", Kind::Secondary, true, None) {
                    self.modal = Some(Modal::Confirm {
                        title: format!("Fechar {}?", a.name),
                        body: format!("{} processo(s), ~{} MB de RAM.\n\nAbas, chamadas e trabalho não salvo nesse app podem ser perdidos.", a.count, a.ram_mb),
                        yes: "Fechar".into(),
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
                    if button(ui, Rect::from_min_size(pos2(r.max.x - 116., r.min.y), vec2(116., 36.)), "job-stop", "Parar", Kind::Secondary, true, Some(Icon::Stop)) {
                        self.stop_job();
                    }
                }
                None => match &self.job_result {
                    Some((ok, text)) => {
                        dot(&p, pos2(r.min.x + 5., r.center().y), if *ok { SUCCESS } else { WARNING });
                        p.text(pos2(r.min.x + 20., r.center().y), Align2::LEFT_CENTER, fit(ui, text, font(14., "semibold"), w - 30.), font(14., "semibold"), TEXT);
                    }
                    None => {
                        p.text(pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, "Saída da última tarefa", font(15., "semibold"), TEXT);
                    }
                },
            }
            if self.job.is_some() {
                let pr = take(ui, w, 6.);
                progress(ui.painter(), pr, None, ui.input(|i| i.time) as f32);
            }
            let r = take(ui, w, 250.);
            ui.painter().rect_filled(r, RADIUS_MD, INSET);
            ui.painter().rect_stroke(r, RADIUS_MD, Stroke::new(1.0_f32, white(0.08)), egui::StrokeKind::Inside);
            ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink(12.)), |ui| {
                egui::ScrollArea::vertical().id_salt("job-log").stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0., 1.);
                    if self.job_log.is_empty() {
                        ui.label(egui::RichText::new("A saída da tarefa aparece aqui.").color(TEXT_FAINT).font(egui::FontId::monospace(11.5)));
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
        para(ui, w, "Prepara de antemão os shaders traduzidos e as pipelines do driver, para o jogo não engasgar compilando na hora. Usa os comandos do próprio victory.exe; parado no meio, continua de onde estava na próxima vez. Precisa de novo depois de atualizar o tradutor ou o driver.", 13.5, TEXT_MUTED);
        let cmds = self.prep_commands();
        if cmds.is_empty() {
            para(ui, w, "Este victory.exe não tem comandos de preparação.", 13.5, WARNING);
            return;
        }
        let game_ok = paths::valid_game(std::path::Path::new(&self.cfg.game_dir));
        let idle = self.job.is_none() && self.running.is_none() && game_ok;
        for (k, cmd) in cmds.iter().enumerate() {
            let (title, desc) = match *cmd {
                "preload" => ("Preparar tudo (preload)", "shaders e depois warm sobre a pasta do jogo, mais as pipelines do carregamento guardadas na biblioteca que os inícios usam. O mesmo que o PRELOAD SHADERS do menu F1. Pode demorar."),
                "shaders" => ("Só os shaders", "Traduz todos os shaders do jogo para o cache: alguns minutos, uma vez por mudança do tradutor."),
                _ => ("Só as pipelines (warm)", "Cria no cache do driver as pipelines que as sessões anteriores anotaram (VICTORY_PIPELINE_BOOK=1). Continua de onde parou."),
            };
            let text_w = w - 220.;
            let h = (52. + text_height(ui, desc, 13., text_w)).max(78.);
            let r = take(ui, w, h);
            let p = ui.painter().clone();
            glass::panel(&p, r);
            p.text(pos2(r.min.x + 22., r.min.y + 26.), Align2::LEFT_CENTER, title, font(15.5, "semibold"), TEXT);
            para_at(&p, pos2(r.min.x + 22., r.min.y + 42.), text_w, desc, 13., TEXT_MUTED);
            let b = Rect::from_min_size(pos2(r.max.x - 20. - 156., r.center().y - 20.), vec2(156., 40.));
            if button(ui, b, ("prep", k), "Iniciar", if k == 0 { Kind::Primary } else { Kind::Secondary }, idle, Some(Icon::Play)) {
                self.start_prep(cmd);
            }
        }
        if !game_ok {
            para(ui, w, "Escolha a pasta do jogo primeiro (Configurações).", 13., WARNING);
        }
        let mut light = self.cfg.prep_light;
        let changed = glass_card(ui, w, |ui, iw| toggle_row(ui, iw, "prep-light", &mut light, "Deixar metade da CPU livre (--jobs)", ""));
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
            para(ui, iw, &format!("Pasta de dados do jogo: {}", data.display()), 13.5, TEXT);
            para(ui, iw, "O backup guarda as pastas saves e storage de cada título (sem temp, dumps e logs). Nada fora dessa pasta é alterado.", 13., TEXT_MUTED);
            let backup = if self.saves_busy { "Trabalhando..." } else { "Fazer backup agora" };
            match Self::button_row(ui, iw, "sv", &[(backup, Kind::Primary, !self.saves_busy, Some(Icon::Download)), ("Abrir pasta de dados", Kind::Secondary, true, Some(Icon::Folder)), ("Abrir pasta de backups", Kind::Secondary, true, Some(Icon::Folder))]) {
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
            para(ui, iw, &format!("Títulos com saves: {}", if titles.is_empty() { "nenhum".to_string() } else { titles.iter().filter_map(|t| t.file_name()).map(|n| n.to_string_lossy().into_owned()).collect::<Vec<_>>().join(", ") }), 13., TEXT_MUTED);
        });
        heading(ui, w, "Backups");
        if self.backups.is_empty() {
            glass_card(ui, w, |ui, iw| para(ui, iw, "Nenhum backup ainda.", 13.5, TEXT_FAINT));
        }
        for (k, b) in self.backups.clone().into_iter().enumerate() {
            let r = take(ui, w, 58.);
            let p = ui.painter().clone();
            glass::panel(&p, r);
            p.text(pos2(r.min.x + 22., r.center().y), Align2::LEFT_CENTER, &b.name, font(14., "semibold"), TEXT);
            p.text(pos2(r.max.x - 150., r.center().y), Align2::RIGHT_CENTER, saves::human(b.bytes), font(12.5, "regular"), TEXT_MUTED);
            if button(ui, Rect::from_min_size(pos2(r.max.x - 134., r.center().y - 17.), vec2(116., 34.)), ("sv-restore", k), "Restaurar", Kind::Secondary, !self.saves_busy, None) {
                self.ask_restore(b.path.clone());
            }
        }
    }

    fn logs_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1040.);
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 12.;
            para(ui, iw, "Exportar logs junta num .zip os logs da última sessão, as variáveis usadas, o hardware detectado, as configurações e o histórico, para anexar num relato de problema. Pastas e nome de usuário são trocados por marcadores.", 13.5, TEXT_MUTED);
            let export = if self.report_busy { "Exportando..." } else { "Exportar logs" };
            match Self::button_row(ui, iw, "lg", &[(export, Kind::Primary, !self.report_busy, Some(Icon::Download)), ("Abrir pasta de logs", Kind::Secondary, true, Some(Icon::Folder)), ("Abrir pasta de pacotes", Kind::Secondary, true, Some(Icon::Folder))]) {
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
                para(ui, iw, &format!("Última sessão:\n{} ({})\n{} ({})\n{} ({})", err.display(), size(&err), log.display(), size(&log), sw.display(), size(&sw)), 12.5, TEXT_FAINT);
            }
        });
        self.history_table(ui, w, history::KEEP);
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
        };
        let resp = text_field(ui, field, ("fld", label), value, label, Some(Icon::Folder), true);
        if resp.lost_focus() {
            let v = value.trim().to_string();
            let current = match what {
                Pick::Game => self.cfg.game_dir.clone(),
                Pick::Repo => self.repo.as_ref().map(|r| r.display().to_string()).unwrap_or_default(),
                Pick::Streamline => self.cfg.streamline_dir.clone(),
            };
            if v != current {
                self.use_folder(what, std::path::PathBuf::from(v));
            }
        }
        if button(ui, Rect::from_min_size(pos2(field.max.x + 12., r.center().y - CONTROL / 2.), vec2(128., CONTROL)), ("browse", label), "Procurar", Kind::Secondary, true, Some(Icon::Folder)) {
            self.pick(what);
        }
        ui.add_space(-6.);
        para(ui, w, note, 12.5, if ok { TEXT_MUTED } else { WARNING });
    }

    fn game_folder_block(&mut self, ui: &mut Ui, w: f32) {
        let ok = paths::valid_game(std::path::Path::new(&self.cfg.game_dir));
        let note = if ok { format!("{} encontrado.", paths::GAME_EXE) } else { format!("A pasta precisa ter {}.", paths::GAME_EXE) };
        self.folder_row(ui, w, Pick::Game, "Pasta do jogo", ok, &note);
        let r = take(ui, w, 36.);
        let searching = self.search.is_some();
        if button(ui, Rect::from_min_size(r.min, vec2(244., 36.)), "search", if searching { "Procurando..." } else { "Procurar automaticamente" }, Kind::Ghost, !searching, Some(Icon::Refresh)) {
            self.start_search();
        }
        let vil = paths::vilauncher_game_dir();
        if !vil.is_empty() && vil != self.cfg.game_dir && button(ui, Rect::from_min_size(pos2(r.min.x + 254., r.min.y), vec2(234., 36.)), "use-vil", "Usar a pasta do VILauncher", Kind::Ghost, true, None) {
            self.use_folder(Pick::Game, std::path::PathBuf::from(vil));
        }
        for (k, g) in self.found_games.clone().into_iter().enumerate() {
            let r = take(ui, w, 56.);
            if section_row(ui, r, ("found", k), Icon::Folder, &g.display().to_string(), "Encontrado", Status { text: "Usar", color: Some(ACCENT) }, true) {
                self.use_folder(Pick::Game, g);
            }
        }
    }

    fn settings_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(940.);
        heading(ui, w, "Pastas");
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 12.;
            self.game_folder_block(ui, iw);
            let repo_ok = self.repo.is_some();
            let note = if repo_ok { "Repositório do Project Alpha (victory.exe em target\\release, menu F1 em victory-settings.txt).".to_string() } else { "Repositório não encontrado: escolha a pasta com Cargo.toml e apps\\victory.".to_string() };
            self.folder_row(ui, iw, Pick::Repo, "Repositório", repo_ok, &note);
            let sl = paths::find_streamline(&self.cfg.streamline_dir, self.repo.as_deref());
            let note = match &sl {
                Some(p) => format!("Streamline em uso: {}", p.display()),
                None => format!("sl.interposer.dll não encontrado (padrão: {}). Vazio = padrão.", paths::default_streamline(self.repo.as_deref()).display()),
            };
            self.folder_row(ui, iw, Pick::Streamline, "Pasta do Streamline (DLSS)", sl.is_some(), &note);
            para(ui, iw, &format!("Cache de shaders: {}\nDados e saves: {}\nLogs: {}", paths::cache_dir().display(), paths::data_dir().display(), paths::logs_dir().display()), 12.5, TEXT_FAINT);
        });

        heading(ui, w, "Opções");
        let mut c = self.cfg.clone();
        let (changed, mnk_flip, wizard) = glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 14.;
            let mut changed = toggle_row(ui, iw, "opt-upd", &mut c.check_updates, "Procurar atualizações no GitHub ao abrir", "");
            hairline(ui, iw);
            changed |= toggle_row(ui, iw, "opt-min", &mut c.minimize_on_play, "Minimizar o launcher enquanto o jogo roda", "");
            hairline(ui, iw);
            changed |= toggle_row(ui, iw, "opt-light", &mut c.prep_light, "Preparação de shaders deixa metade da CPU livre", "");
            hairline(ui, iw);
            let mnk_flip = toggle_row(ui, iw, "opt-mnk", &mut c.mnk, "Jogar com teclado e mouse", "Liga VICTORY_MNK e usa as teclas da página Teclado e mouse. Vale no próximo início.");
            let r = take(ui, iw, 40.);
            let wizard = button(ui, Rect::from_min_size(r.min, vec2(244., 40.)), "wiz-again", "Abrir o assistente inicial", Kind::Secondary, true, Some(Icon::Info));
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
        if wizard {
            self.wizard_step = 0;
            self.page = Page::Wizard;
        }

        heading(ui, w, "Atualizações");
        let text = match &self.update {
            _ if self.update_busy => "Procurando...".to_string(),
            None => "Ainda não verificado.".to_string(),
            Some(Err(e)) => format!("Não foi possível verificar: {e}"),
            Some(Ok(i)) if i.has_news() => match (&i.release, i.commits_ahead) {
                (Some((tag, _)), _) => format!("Nova versão disponível: {tag}."),
                (None, Some(n)) => format!("{n} commit(s) novos no GitHub (branch {}).", i.branch),
                _ => String::new(),
            },
            Some(Ok(i)) => match i.commits_ahead {
                Some(_) => format!("Em dia com o GitHub (branch {}).", i.branch),
                None => "Nenhuma versão nova. (Commits locais não comparados: branch ou commit desconhecido no GitHub.)".to_string(),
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
            Self::button_row(ui, iw, "upd", &[("Verificar agora", Kind::Secondary, !busy, Some(Icon::Refresh)), ("Abrir página", Kind::Secondary, true, Some(Icon::Link))])
        });
        match picked {
            Some(0) => self.check_update(),
            Some(1) => paths::open_url(&page),
            _ => {}
        }
    }

    // ------------------------------------------------------------------ about

    fn about_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(940.);
        let text = format!(
            "Launcher do fork Project Alpha, baseado no VIctory-NVIDIA (trustno1-coder) e para placas de 8 GB e PCs de 16 GB.\n\nAdaptado do launcher do ScarlettPort (ZigZagBoi1/ScarlettPort, GPL): verificação, saves, atualizações e relatório. Licença GPL-3.0-or-later.\nO DLSS e o Streamline são da NVIDIA e o D3D12 Agility é da Microsoft, sob as licenças deles; o launcher só os baixa quando você pede.\n\nÍcones do Discord e do GitHub: Simple Icons (CC0 1.0). Versão {}.",
            app::VERSION
        );
        let cover_tex = self.art.cover.clone();
        glass::glass_card_styled(ui, w, 24., Style::CARD, |ui, iw| {
            let img = if iw > 640. { 200. } else { 140. };
            let tx = img + 28.;
            let tw = iw - tx;
            let th = text_height(ui, &text, 13.5, tw);
            let r = take(ui, iw, (th + 120.).max(img));
            let p = ui.painter().clone();
            if let Some(tex) = &cover_tex {
                let ir = Rect::from_min_size(r.min, vec2(img, img));
                p.add(egui::epaint::Shadow { offset: [0, 8], blur: 22, spread: 0, color: black(0.45) }.as_shape(ir, 18.));
                cover(ui, tex, ir, 18., Color32::WHITE);
                glass::rim(&p, ir, 18., Color32::WHITE, 0.4);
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
        glass::glass_card_styled(ui, w, 20., Style::CARD.rimmed(WARNING), |ui, iw| {
            let r = take(ui, iw, 24.);
            icon(ui.painter(), Icon::Warning, pos2(r.min.x + 9., r.center().y), 17., WARNING);
            ui.painter().text(pos2(r.min.x + 28., r.center().y), Align2::LEFT_CENTER, "Para quem sabe o que está mudando", font(15., "semibold"), WARNING);
            ui.add_space(-4.);
            para(ui, iw, "Toda variável VICTORY_* que o runtime lê, com a descrição tirada do código. Os valores daqui valem por último, por cima das regras do launcher, do VILauncher e do menu F1. Mudanças sem saber o efeito podem quebrar o jogo ou esgotar a memória: em dúvida, \"Restaurar tudo\".", 13., TEXT_MUTED);
        });
        let n_over = self.cfg.overrides.len();
        let r = take(ui, w, 50.);
        let reset = format!("Restaurar tudo ({n_over})");
        let bw = [118., 118., text_width(ui, &reset, font(14., "semibold")) + 66.];
        let field_w = (r.width() - bw.iter().sum::<f32>() - 36.).max(200.);
        text_field(ui, Rect::from_min_size(r.min, vec2(field_w, 50.)), "adv-search", &mut self.adv_search, "Procurar (nome ou descrição)", Some(Icon::Search), true);
        let mut x = r.min.x + field_w + 12.;
        if button(ui, Rect::from_min_size(pos2(x, r.center().y - 20.), vec2(bw[0], 40.)), "adv-export", "Exportar", Kind::Secondary, n_over > 0, Some(Icon::Download)) {
            self.export_preset();
        }
        x += bw[0] + 12.;
        if button(ui, Rect::from_min_size(pos2(x, r.center().y - 20.), vec2(bw[1], 40.)), "adv-import", "Importar", Kind::Secondary, true, Some(Icon::Folder)) {
            self.import_preset();
        }
        x += bw[1] + 12.;
        if button(ui, Rect::from_min_size(pos2(x, r.center().y - 20.), vec2(bw[2], 40.)), "adv-reset", &reset, Kind::Ghost, n_over > 0, Some(Icon::Refresh)) {
            self.confirm("Restaurar todas as variáveis?", &format!("As {n_over} variável(is) alteradas aqui voltam ao que as regras, o VILauncher e o menu F1 decidem."), "Restaurar tudo", Action::ResetOverrides);
        }

        let cat = crate::switches::catalog();
        if cat.is_empty() {
            glass_card(ui, w, |ui, iw| para(ui, iw, "O catálogo de variáveis está vazio (gere com ProjectAlpha.exe --gen-switches <repo>).", 13.5, WARNING));
            return;
        }
        let q = self.adv_search.trim().to_lowercase();
        let hit = |s: &crate::switches::Switch| q.is_empty() || s.name.to_lowercase().contains(&q) || s.description.to_lowercase().contains(&q);
        // overrides not in the catalog first, so they can be cleared too
        let unknown: Vec<(String, String)> = self.cfg.overrides.iter().filter(|(k, _)| crate::switches::find(k).is_none()).map(|(k, v)| (k.clone(), v.clone())).collect();
        if !unknown.is_empty() {
            heading(ui, w, "Fora do catálogo");
            glass_card(ui, w, |ui, iw| {
                for (k, v) in &unknown {
                    let r = take(ui, iw, 36.);
                    let f = font(13.5, "semibold");
                    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, format!("{k} = {v}"), f, TEXT);
                    if button(ui, Rect::from_min_size(pos2(r.max.x - 104., r.min.y + 2.), vec2(104., 32.)), ("adv-unk", k), "Tirar", Kind::Ghost, true, None) {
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
        ui.painter().text(pos2(r.min.x + 4., r.center().y), Align2::LEFT_CENTER, format!("{shown} de {} variáveis · {} grupos · {n_over} alterada(s)", cat.len(), groups.len()), font(12.5, "regular"), TEXT_FAINT);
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
            glass::paint(&p, r, 18., &Style::CARD.hovered(h));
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
                let t = format!("{over} alterada(s)");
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
                        para(ui, iw, "… mais resultados: refine a busca.", 12.5, TEXT_FAINT);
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
        let desc = if s.description.is_empty() { "(sem descrição no código)".to_string() } else { s.description.clone() };
        let mut job = egui::text::LayoutJob::simple(desc.clone(), font(12.5, "regular"), TEXT_MUTED, left_w);
        if !full {
            job.wrap.max_rows = 2;
            job.wrap.overflow_character = Some('…');
        }
        let galley = ui.painter().layout_job(job);
        let extra = if full { format!("padrão: {} · {}", s.default.clone().unwrap_or_else(|| "não dito no código".into()), s.at) } else { String::new() };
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
            badge("alterado", Some(ACCENT));
        }
        if s.experimental {
            badge("experimental", Some(WARNING));
        }
        if let Some(v) = base.get(name) {
            let from = if menu.get(name).is_some() { "F1" } else { "regras" };
            badge(&format!("{from}: {}", if v.is_empty() { "(vazio)" } else { v }), None);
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
            if let Some(k) = segmented(ui, er, ("adv-s", name), &["Padrão", "Ligado", "Desligado"], Some(sel), true) {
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
                Some(d) => format!("padrão {d}"),
                None => if s.kind == "number" { "número".into() } else { "valor".into() },
            };
            let resp = text_field(ui, Rect::from_min_size(er.min - vec2(0., 4.), vec2(fw, 42.)), ("adv-t", name), &mut v, &hint, None, true);
            if resp.changed() {
                self.adv_edit.insert(name.to_string(), v.clone());
            }
            if resp.lost_focus() {
                let t = v.trim().to_string();
                let bad_number = s.kind == "number" && !t.is_empty() && t.parse::<f64>().is_err();
                if bad_number {
                    self.set_status(format!("{name}: \"{t}\" não é um número."), Level::Warn);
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
            if button(ui, Rect::from_min_size(pos2(er.max.x - 100., er.min.y), vec2(100., 34.)), ("adv-r", name), "Padrão", Kind::Ghost, over.is_some(), Some(Icon::Refresh)) {
                self.set_override(name, None);
            }
        }
    }

    // ------------------------------------------------------------------ AI

    fn ai_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1000.);
        let en = !self.portuguese();
        glass_card(ui, w, |ui, iw| {
            let r = take(ui, iw, 26.);
            icon(ui.painter(), Icon::Sparkle, pos2(r.min.x + 10., r.center().y), 18., ACCENT);
            ui.painter().text(pos2(r.min.x + 30., r.center().y), Align2::LEFT_CENTER, "Uma segunda opinião sobre as configurações", font(16., "semibold"), TEXT);
            ui.add_space(-4.);
            para(ui, iw, "O Claude (Anthropic) lê o hardware detectado, as configurações atuais e as últimas sessões, e propõe ajustes com o motivo de cada um. Nada muda sem você marcar e aplicar. Sem servidor, sem chave ou sem internet, as regras do launcher continuam valendo.", 13., TEXT_MUTED);
        });

        // where the request goes
        let mut byok = self.cfg.ai_byok;
        let r = take(ui, w, 38.);
        if let Some(k) = segmented(ui, Rect::from_min_size(r.min, vec2(440f32.min(w), 38.)), "ai-mode", &["Servidor do projeto", "Minha chave (avançado)"], Some(usize::from(byok)), !self.ai_busy) {
            byok = k == 1;
            self.cfg.ai_byok = byok;
            self.save();
        }
        if !byok {
            let env_url = std::env::var("PROJECT_ALPHA_SERVER").ok().filter(|s| !s.trim().is_empty());
            glass_card(ui, w, |ui, iw| {
                ui.spacing_mut().item_spacing.y = 10.;
                let r = take(ui, iw, 50.);
                let resp = text_field(ui, Rect::from_min_size(r.min, vec2(iw - 140., 50.)), "ai-server", &mut self.ai_server_edit, "Endereço do servidor (https://...)", Some(Icon::Server), env_url.is_none());
                let save = button(ui, Rect::from_min_size(pos2(r.max.x - 128., r.center().y - 19.), vec2(128., 38.)), "ai-server-save", "Salvar", Kind::Secondary, self.ai_server_edit.trim() != self.cfg.server_url, Some(Icon::Check));
                if save || (resp.lost_focus() && self.ai_server_edit.trim() != self.cfg.server_url) {
                    self.cfg.server_url = self.ai_server_edit.trim().trim_end_matches('/').to_string();
                    self.ai_server_edit = self.cfg.server_url.clone();
                    self.save();
                }
                let note = match (&env_url, self.ai_server().is_empty()) {
                    (Some(u), _) => format!("Usando PROJECT_ALPHA_SERVER = {u}."),
                    (None, true) => "Nenhum servidor configurado: as regras do launcher continuam valendo.".to_string(),
                    (None, false) => "A chave da API fica no servidor, nunca neste PC. O servidor tem um limite diário de pedidos.".to_string(),
                };
                para(ui, iw, &note, 12.5, if self.ai_server().is_empty() { WARNING } else { TEXT_MUTED });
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
                Self::secret_field(ui, field, "ai-key", &mut self.ai_key_edit, if has_key { "Chave da API Anthropic (salva; cole outra para trocar)" } else { "Chave da API Anthropic (sk-ant-...)" });
                if button(ui, Rect::from_min_size(pos2(r.max.x - 128., r.center().y - 19.), vec2(128., 38.)), "ai-key-save", "Salvar", Kind::Secondary, !self.ai_key_edit.trim().is_empty(), Some(Icon::Check)) {
                    let k = self.ai_key_edit.clone();
                    self.ai_save_key(&k);
                }
                let mut items: Vec<(&str, Kind, bool, Option<Icon>)> = vec![("Testar chave", Kind::Secondary, has_key, Some(Icon::Refresh)), ("Apagar chave", Kind::Ghost, has_key, Some(Icon::Close))];
                if env_key.is_some() {
                    items.push(("Usar ANTHROPIC_API_KEY", Kind::Ghost, true, Some(Icon::Download)));
                }
                match Self::button_row(ui, iw, "ai-keyrow", &items) {
                    Some(0) => self.ai_test_key(),
                    Some(1) => {
                        self.cfg.api_key.clear();
                        self.save();
                        self.ai_note = ("Chave apagada.".into(), Level::Ok);
                    }
                    Some(2) => {
                        if let Some(k) = env_key.clone() {
                            self.ai_save_key(&k);
                        }
                    }
                    _ => {}
                }
                para(ui, iw, "Guardada criptografada para este usuário do Windows (DPAPI); nunca vai para logs nem para o Exportar logs. O custo dos pedidos vai para a sua conta da Anthropic.", 12.5, TEXT_MUTED);
                hairline(ui, iw);
                let r = take(ui, iw, 24.);
                ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "Modelo", font(14., "semibold"), TEXT);
                let labels: Vec<String> = crate::ai::MODELS.iter().map(|m| format!("{} · ${}/${}", m.1, m.2, m.3)).collect();
                let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
                let sel = crate::ai::MODELS.iter().position(|m| m.0 == model_now);
                let mr = take(ui, iw, 36.);
                let pick = segmented(ui, Rect::from_min_size(mr.min, vec2(iw.min(620.), 36.)), "ai-model", &labels, sel, true);
                para(ui, iw, "Preço por milhão de tokens (entrada/saída). Opus é o padrão; Sonnet e Haiku custam menos.", 12., TEXT_FAINT);
                let fb = toggle_row(ui, iw, "ai-fb", &mut fallbacks, "Reencaminhar recusas para outro modelo", "Se o modelo recusar por política, a Anthropic tenta outro modelo na mesma chamada (fallbacks do servidor; não existe no Haiku).");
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
        if !self.ai_note.0.is_empty() {
            let (t, l) = self.ai_note.clone();
            para(ui, w, &t, 13., level_color(l));
        }

        // what is sent
        let r = take(ui, w, 44.);
        let ready = self.ai_ready() && !self.ai_busy;
        if button(ui, Rect::from_min_size(r.min, vec2(250., 44.)), "ai-ask", if self.ai_busy { "Perguntando..." } else { "Pedir recomendação" }, Kind::Primary, ready, Some(Icon::Sparkle)) {
            self.ai_ask();
        }
        let label = if self.ai_show_preview { "Esconder o que será enviado" } else { "Ver o que será enviado" };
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
                None => "Montando...".into(),
            };
            let extra = if self.cfg.ai_byok {
                format!("\n\nCom a sua chave isso vai como a mensagem do usuário para {}, junto com instruções fixas e o catálogo de {} variáveis (parte em cache). Sem nome de usuário nem pastas.", crate::ai::API_URL, crate::switches::catalog().len())
            } else {
                format!("\n\nPara {}/v1/recommend. Sem nome de usuário nem pastas.", if self.ai_server().is_empty() { "<servidor>".into() } else { self.ai_server() })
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
                glass::glass_card_styled(ui, w, 20., Style::CARD.rimmed(WARNING), |ui, iw| {
                    para(ui, iw, &t, 13.5, WARNING);
                    let r = take(ui, iw, 38.);
                    retry = button(ui, Rect::from_min_size(r.min, vec2(160., 38.)), "ai-retry", "Tentar de novo", Kind::Secondary, true, Some(Icon::Refresh));
                });
            }
            Some(Ok(res)) => {
                heading(ui, w, "Proposta");
                glass_card(ui, w, |ui, iw| {
                    ui.spacing_mut().item_spacing.y = 10.;
                    para(ui, iw, &res.summary, 14., TEXT);
                    let mut meta = format!("Modelo: {}", if res.model.is_empty() { "?" } else { &res.model });
                    if res.cached == Some(true) {
                        meta += " · resposta em cache do servidor";
                    }
                    if let Some(u) = &res.usage {
                        meta += &format!(" · {} tokens de entrada ({} do cache), {} de saída · ~US$ {:.4}", u.input + u.cache_read + u.cache_write, u.cache_read, u.output, u.cost(&res.model));
                    }
                    para(ui, iw, &meta, 12., TEXT_FAINT);
                    for warn in &res.warnings {
                        para(ui, iw, &format!("• {warn}"), 13., WARNING);
                    }
                    if !res.dropped.is_empty() {
                        para(ui, iw, &format!("Ignorado (fora do catálogo ou do formato): {}", res.dropped.join(", ")), 12., TEXT_FAINT);
                    }
                });
                if res.items.is_empty() {
                    glass_card(ui, w, |ui, iw| para(ui, iw, "Nada a mudar: a IA concorda com as configurações atuais.", 13.5, SUCCESS));
                } else {
                    glass_card(ui, w, |ui, iw| {
                        ui.spacing_mut().item_spacing.y = 8.;
                        for (n, it) in res.items.iter_mut().enumerate() {
                            if n > 0 {
                                hairline(ui, iw);
                            }
                            let label = match it.key.as_str() {
                                "console" => "Console",
                                "dlss" => "DLSS",
                                "framegen" => "Geração de quadros",
                                "ray_tracing" => "Ray tracing",
                                "mip_drop" => "Mip drop",
                                "residency" => "Despejo por prioridade",
                                "keyboard_mouse" => "Teclado e mouse",
                                other => other,
                            };
                            let show = |v: &str| if v.is_empty() { "(padrão)".to_string() } else { v.to_string() };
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
                                glass::chip(&p, pos2(cx, r.min.y + 13.), "acima das regras para este PC", Some(WARNING));
                            }
                            para_at(&p, pos2(x, r.min.y + 26.), iw - 60., &it.reason, 12.5, TEXT_MUTED);
                        }
                    });
                    let n = res.items.iter().filter(|i| i.checked).count();
                    let sel = format!("Aplicar selecionados ({n})");
                    match Self::button_row(ui, w, "ai-apply", &[(&sel, Kind::Primary, n > 0, Some(Icon::Check)), ("Aplicar tudo", Kind::Secondary, true, None), ("Cancelar", Kind::Ghost, true, None)]) {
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
        glass::paint(&p, rect, 27., &Style { tint: fade(Color32::from_rgb(0x22, 0x14, 0x30), 0.85 * t), ..Style::MODAL.faded(t) });
        icon(&p, Icon::Gamepad, pos2(rect.min.x + 26., rect.center().y), 18., fade(ACCENT, t));
        p.text(pos2(rect.min.x + 46., rect.center().y), Align2::LEFT_CENTER, fit(ui, &text, f.clone(), w - if map { 230. } else { 100. }), f, fade(TEXT, t));
        if map && button(ui, Rect::from_min_size(pos2(rect.max.x - 178., rect.center().y - 17.), vec2(124., 34.)), "toast-map", "Mapear", Kind::Primary, true, Some(Icon::Gamepad)) {
            if let Some(p) = self.pads.iter().find(|p| p.kind == crate::pad::Kind::Generic && self.pad_mapped(p).is_none()).cloned() {
                self.wizard_start(p);
            }
            self.toast = None;
        }
        if icon_button(ui, Rect::from_min_size(pos2(rect.max.x - 44., rect.center().y - 15.), vec2(30., 30.)), "toast-x", Icon::Close, false, "") {
            self.toast = None;
        }
    }

    fn pad_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1000.);
        // options
        let mut generic = self.cfg.pad_generic;
        let layout_now = self.cfg.pad_layout.clone();
        let mut dz = self.cfg.pad_deadzone;
        let (flip, layout_pick, dz_changed) = glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 12.;
            let flip = toggle_row(ui, iw, "pad-generic", &mut generic, "Controles genéricos", "Lê controles DirectInput/USB genéricos pelo WinMM, nas posições que o XInput (Xbox) e o leitor de PlayStation deixam livres. Desligado: VICTORY_PAD_GENERIC=0.");
            hairline(ui, iw);
            let r = take(ui, iw, 36.);
            ui.painter().text(pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, "Botões sem mapeamento", font(14., "semibold"), TEXT);
            let sel = if layout_now == "xbox" { 1 } else { 0 };
            let pick = segmented(ui, Rect::from_min_size(pos2(r.max.x - 360f32.min(iw * 0.6), r.min.y), vec2(360f32.min(iw * 0.6), 36.)), "pad-layout", &["Estilo PlayStation", "Estilo Xbox"], Some(sel), generic);
            para(ui, iw, "Estilo PlayStation: botão 1 = Y, 2 = B, 3 = A, 4 = X (o comum em controles genéricos). Estilo Xbox: 1 = A, 2 = B, 3 = X, 4 = Y. Um controle mapeado no assistente usa o mapeamento.", 12.5, TEXT_MUTED);
            hairline(ui, iw);
            let r = take(ui, iw, 24.);
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "Zona morta dos analógicos", font(14., "semibold"), TEXT);
            ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, format!("{:.2}", dz), font(14., "semibold"), ACCENT);
            let sr = take(ui, iw, 28.);
            let ch = slider(ui, sr, "pad-dz", &mut dz, 0.0..=0.5, false);
            para(ui, iw, "Só para controles genéricos (VICTORY_PAD_DEADZONE; padrão 0,04). Aumente se o personagem anda sozinho.", 12.5, TEXT_MUTED);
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
        if !self.pad_note.0.is_empty() {
            let (t, l) = self.pad_note.clone();
            para(ui, w, &t, 13., level_color(l));
        }
        if self.pad_wizard.is_some() {
            self.wizard_card(ui, w);
            return;
        }

        // the pads
        heading(ui, w, "Controles conectados");
        if self.pads.is_empty() {
            glass_card(ui, w, |ui, iw| para(ui, iw, "Nenhum controle encontrado. Conecte um controle (a lista se atualiza sozinha a cada segundo).", 13.5, TEXT_MUTED));
            return;
        }
        let pads = self.pads.clone();
        for (k, p) in pads.iter().enumerate() {
            let (kind, tone) = match p.kind {
                crate::pad::Kind::Xbox => ("Xbox / XInput", SUCCESS),
                crate::pad::Kind::PlayStation => ("PlayStation", SUCCESS),
                crate::pad::Kind::Generic => ("Genérico", WARNING),
            };
            let mapped = self.pad_mapped(p).is_some();
            let meta = match p.kind {
                crate::pad::Kind::Xbox => "Lido pelo XInput do jogo; não precisa de mapeamento.".to_string(),
                crate::pad::Kind::PlayStation => format!("{} · lido pelo leitor de PlayStation (HID) do jogo.", p.id()),
                crate::pad::Kind::Generic => format!("{} · GUID SDL {} · {}", p.id(), crate::pad::sdl_guid(p.vendor, p.product), if mapped { "mapeado no assistente" } else { "sem mapeamento (usa o estilo acima)" }),
            };
            let r = take(ui, w, 70.);
            let id = ui.id().with(("pad", k));
            let resp = ui.interact(r, id, Sense::click());
            let h = ui.ctx().animate_bool_with_time(id, resp.hovered(), QUICK);
            let sel = k == self.pad_sel;
            let style = if sel { Style::CARD.hovered(1.).rimmed(ACCENT) } else { Style::CARD.hovered(h) };
            let pnt = ui.painter().clone();
            glass::paint(&pnt, r, RADIUS_CARD - 2., &style);
            icon_tile(&pnt, pos2(r.min.x + 36., r.center().y), 40., Icon::Gamepad, TEXT, if sel { 1. } else { h });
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
        heading(ui, w, "Teste ao vivo");
        ui.ctx().request_repaint();
        let state = self.pad_state(&p);
        let generic = p.kind == crate::pad::Kind::Generic;
        let mut start = false;
        glass_card(ui, w, |ui, iw| {
            let r = take(ui, iw, 250.);
            let s = state.map(|(s, _)| s).unwrap_or_default();
            pad_diagram(ui.painter(), Rect::from_center_size(r.center(), vec2(r.width().min(520.), 240.)), &s);
            if let Some((_, Some(info))) = state {
                let pressed: Vec<String> = (0..32).filter(|b| info.buttons & (1 << b) != 0).map(|b| format!("b{b}")).collect();
                let axes: Vec<String> = ["x", "y", "z", "r", "u", "v"].iter().zip(info.axes).map(|(n, v)| format!("{n} {v}")).collect();
                let pov = if info.pov >= 0xFFFF { "centro".to_string() } else { format!("{}°", info.pov / 100) };
                para(ui, iw, &format!("Entradas brutas (WinMM): botões [{}] · eixos {} · direcional {pov}", pressed.join(" "), axes.join(", ")), 12., TEXT_FAINT);
            }
            if generic {
                let r = take(ui, iw, 42.);
                start = button(ui, Rect::from_min_size(r.min, vec2(260., 42.)), "pad-map", if self.pad_mapped(&p).is_some() { "Mapear de novo" } else { "Mapear este controle" }, Kind::Primary, true, Some(Icon::Gamepad));
            }
        });
        if start {
            self.wizard_start(p);
        }
    }

    fn wizard_card(&mut self, ui: &mut Ui, w: f32) {
        let Some(wz) = &self.pad_wizard else { return };
        let total = crate::pad::STEPS.len();
        let step = wz.step;
        let name = wz.pad.name.clone();
        let done = step >= total;
        let settle = wz.settle;
        let got = wz.got.clone();
        let mut action = None;
        heading(ui, w, &format!("Mapear: {name}"));
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 12.;
            let pr = take(ui, iw, 6.);
            progress(ui.painter(), pr, Some(step as f32 / total as f32), 0.);
            if done {
                para(ui, iw, "Pronto. Confira e salve: a linha vai para gamepad-mappings.txt e o jogo a usa no próximo início (VICTORY_PAD_MAPPINGS).", 14., TEXT);
            } else {
                let (target, prompt) = crate::pad::STEPS[step];
                let r = take(ui, iw, 40.);
                ui.painter().text(pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, format!("Passo {} de {total}", step + 1), font(13., "semibold"), TEXT_MUTED);
                let t = ui.input(|i| i.time) as f32;
                let pulse = 0.6 + 0.4 * (t * 3.).sin().abs();
                let pf = font(22., "bold");
                ui.painter().text(pos2(r.min.x + 120., r.center().y), Align2::LEFT_CENTER, format!("{prompt}…"), pf, fade(TEXT, if settle { 0.5 } else { pulse }));
                para(ui, iw, if settle { "Solte o controle…" } else { "Esperando o controle (as teclas não contam). Se ele não tiver esse botão, pule." }, 12.5, TEXT_MUTED);
                let _ = target;
            }
            if !got.is_empty() {
                let line = got.iter().map(|(t, r)| format!("{t}:{}", r.text())).collect::<Vec<_>>().join(", ");
                para(ui, iw, &line, 12., TEXT_FAINT);
            }
            let items: Vec<(&str, Kind, bool, Option<Icon>)> = if done {
                vec![("Salvar mapeamento", Kind::Primary, !got.is_empty(), Some(Icon::Check)), ("Voltar", Kind::Ghost, true, None), ("Cancelar", Kind::Ghost, true, None)]
            } else {
                vec![("Pular", Kind::Secondary, true, Some(Icon::Chevron)), ("Voltar", Kind::Ghost, step > 0, None), ("Cancelar", Kind::Ghost, true, None)]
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
                    let t = crate::pad::STEPS[wz.step].0;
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
            let flip = toggle_row(ui, iw, "keys-mnk", &mut on, "Jogar com teclado e mouse", "Para quem joga sem controle: liga VICTORY_MNK=1 e passa este arquivo em VICTORY_MNK_BINDINGS. O mouse move a câmera (analógico direito).");
            hairline(ui, iw);
            para(ui, iw, "As mudanças valem no próximo início do jogo. No jogo, F1 → MOUSE AND KEYBOARD edita o mesmo arquivo.", 13., TEXT_MUTED);
            let r = take(ui, iw, 24.);
            let f = font(12.5, "regular");
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, fit_end(ui, &path.display().to_string(), f.clone(), iw - 130.), f, TEXT_FAINT);
            if link(ui, r.right_center(), Align2::RIGHT_CENTER, "keys-open", "Abrir pasta") {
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
        if button(ui, Rect::from_min_size(r.min, vec2(132., 42.)), "keys-save", "Salvar", Kind::Primary, dirty, Some(Icon::Check)) {
            self.keys_save();
        }
        if button(ui, Rect::from_min_size(pos2(r.min.x + 144., r.min.y), vec2(186., 42.)), "keys-defaults", "Restaurar padrão", Kind::Secondary, self.binds != keys::defaults(), Some(Icon::Refresh)) {
            self.keys_defaults();
        }
        if button(ui, Rect::from_min_size(pos2(r.min.x + 342., r.min.y), vec2(150., 42.)), "keys-reload", "Descartar", Kind::Ghost, dirty && self.binds_error.is_none(), None) {
            self.keys_reload();
            self.binds_note = ("Lido de novo do arquivo.".into(), Level::Ok);
        }
        if dirty && r.width() > 640. {
            let cw = glass::chip_width(ui, "Alterações não salvas", true);
            glass::chip(ui.painter(), pos2(r.max.x - cw, r.center().y), "Alterações não salvas", Some(WARNING));
        }
        if !self.binds_note.0.is_empty() {
            let (t, l) = self.binds_note.clone();
            para(ui, w, &t, 13., if l == Level::Ok { TEXT_MUTED } else { level_color(l) });
        }
        if let Some(e) = self.binds_error.clone() {
            glass::glass_card_styled(ui, w, 20., Style::CARD.rimmed(WARNING), |ui, iw| {
                para(ui, iw, &format!("O arquivo atual não é lido pelo jogo ({e}): o teclado e mouse ficaria desligado. A tela mostra o padrão; Salvar substitui o arquivo."), 13., WARNING);
            });
        }

        // sensitivity
        let mut sens = self.binds.sensitivity;
        let changed = glass_card(ui, w, |ui, iw| {
            let r = take(ui, iw, 24.);
            let p = ui.painter().clone();
            p.text(r.left_center(), Align2::LEFT_CENTER, "Sensibilidade do mouse", font(15., "semibold"), TEXT);
            p.text(r.right_center(), Align2::RIGHT_CENTER, format!("{:.3}", sens), font(15., "semibold"), ACCENT);
            let sr = take(ui, iw, 28.);
            let (lo, hi) = keys::SENSITIVITY_RANGE;
            let changed = slider(ui, sr, "keys-sens", &mut sens, lo..=hi, true);
            para(ui, iw, "Quanto o analógico direito se move por pixel do mouse (padrão 0,135; o F1 do jogo anda em passos de 0,015).", 12.5, TEXT_MUTED);
            changed
        });
        if changed {
            self.binds.sensitivity = (sens * 1000.).round() / 1000.;
        }

        // conflicts
        let conflicts = keys::conflicts(&self.binds);
        if !conflicts.is_empty() {
            glass::glass_card_styled(ui, w, 20., Style::CARD.rimmed(WARNING), |ui, iw| {
                ui.spacing_mut().item_spacing.y = 6.;
                para(ui, iw, "Teclas em mais de um controle (as duas ações disparam juntas):", 13.5, WARNING);
                for (k, cs) in &conflicts {
                    let names: Vec<String> = cs.iter().map(|c| format!("{} ({})", keys::control_label(*c), keys::CONTROLS[*c])).collect();
                    para(ui, iw, &format!("• {}: {}", keys::key_label(*k), names.join(", ")), 13., TEXT);
                }
            });
        }
        let conflicted: Vec<u8> = conflicts.iter().map(|(k, _)| *k).collect();

        // the controls, by group
        let mut zone = Rect::NOTHING;
        for (title, items) in keys::GROUPS {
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
        let cap_label = "Pressione uma tecla ou botão…";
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
                    glass::paint(&p, rect, 14., &Style { fill: 0.13 + 0.05 * h, rim: 0.34, shine: 0.12, shadow: 0.25, ..Style::CARD });
                    if warn {
                        p.rect_filled(rect, 14., fade(WARNING, 0.18));
                        glass::rim(&p, rect, 14., WARNING, 0.7);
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
                    xh.on_hover_text(format!("Tirar {}", keys::key_label(k)));
                }
                None if capturing => {
                    let t = ui.input(|i| i.time) as f32;
                    let pulse = 0.55 + 0.35 * (t * 4.).sin().abs();
                    p.rect_filled(rect, 14., fade(ACCENT_A, 0.22));
                    glass::rim(&p, rect, 14., ACCENT, pulse);
                    p.text(rect.center(), Align2::CENTER_CENTER, cap_label, kf.clone(), TEXT);
                    zone = Some(rect);
                }
                None => {
                    if icon_button(ui, rect, ("kadd", c), Icon::Plus, false, "Adicionar tecla ou botão do mouse") {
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
            if button(ui, cr, ("kcancel", c), "Cancelar", Kind::Ghost, true, None) {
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
        const STEPS: [&str; 4] = ["Pasta do jogo", "Seu PC", "Verificação", "Pronto"];
        let step = self.wizard_step.min(3);
        let p = ui.painter().clone();
        let bar = Rect::from_min_size(pos2(area.min.x, area.min.y + 4.), vec2(area.width(), 40.));
        let sw = (bar.width() - 30.) / 4.;
        for (k, s) in STEPS.iter().enumerate() {
            let r = Rect::from_min_size(pos2(bar.min.x + (sw + 10.) * k as f32, bar.min.y), vec2(sw, 40.));
            let (tone, fill) = if k < step { (SUCCESS, 0.10) } else if k == step { (ACCENT, 0.20) } else { (TEXT_FAINT, 0.06) };
            glass::paint(&p, r, 20., &Style { fill, rim: if k == step { 0.5 } else { 0.22 }, shine: 0.08, shadow: 0.3, ..Style::CARD });
            let c = pos2(r.min.x + 22., r.center().y);
            p.circle_filled(c, 11., fade(tone, if k <= step { 0.9 } else { 0.35 }));
            if k < step {
                icon(&p, Icon::Check, c, 12., Color32::from_rgb(0x10, 0x20, 0x18));
            } else {
                p.text(c, Align2::CENTER_CENTER, format!("{}", k + 1), font(12., "bold"), if k == step { Color32::from_rgb(0x2a, 0x0a, 0x30) } else { TEXT });
            }
            let f = font(13.5, "semibold");
            p.text(pos2(r.min.x + 42., r.center().y), Align2::LEFT_CENTER, fit(ui, s, f.clone(), sw - 52.), f, if k == step { TEXT } else { TEXT_MUTED });
        }
        let body = Rect::from_min_max(pos2(area.min.x, bar.max.y + 16.), pos2(area.max.x, area.max.y - 60.));
        let wiz_id = format!("wiz-{step}");
        scrolled(self, ui, body, &wiz_id, |me, ui, w| match step {
            0 => me.wizard_game(ui, w),
            1 => {
                let w = w.min(1000.);
                para(ui, w, "O launcher leu o seu PC e escolheu as configurações com regras testadas numa RTX 4060 8 GB com 16 GB de RAM. Cada uma diz por quê; dá para mudar agora ou depois em Seu PC.", 13.5, TEXT_MUTED);
                me.hardware_summary(ui, w, false);
                me.settings_cards(ui, w, true);
            }
            2 => {
                let w = w.min(1000.);
                para(ui, w, "O que pode impedir o jogo ou derrubá-lo. Itens em vermelho precisam de correção; amarelos são avisos.", 13.5, TEXT_MUTED);
                me.check_cards(ui, w);
                if me.job.is_some() || me.job_result.is_some() {
                    me.job_panel(ui, w);
                }
            }
            _ => {
                let w = w.min(940.);
                let ok = me.hw.is_some() && crate::checks::worst(&me.checks()) != Level::Bad;
                let text = if ok {
                    "Tudo pronto. Aperte JOGAR. No jogo, F1 abre o menu de configurações do VIctory (SAVE AND RESTART reinicia por este launcher) e F3 mostra as estatísticas."
                } else {
                    "Ainda há itens em vermelho na Verificação. Você pode concluir o assistente e corrigir depois."
                };
                let cover_tex = me.art.cover.clone();
                glass_card(ui, w, |ui, iw| {
                    para(ui, iw, text, 15., if ok { TEXT } else { WARNING });
                    if let Some(tex) = &cover_tex {
                        let r = take(ui, iw, 240.);
                        cover(ui, tex, Rect::from_min_size(r.min, vec2(240., 240.)), 18., Color32::WHITE);
                    }
                });
            }
        });
        let foot = Rect::from_min_max(pos2(area.min.x, area.max.y - 46.), area.max);
        if step > 0 && button(ui, Rect::from_min_size(foot.min, vec2(116., 44.)), "wiz-back", "Voltar", Kind::Ghost, true, None) {
            self.wizard_step -= 1;
        }
        if step < 3 && button(ui, Rect::from_min_size(pos2(foot.min.x + 126., foot.min.y), vec2(180., 44.)), "wiz-skip", "Pular assistente", Kind::Ghost, true, None) {
            self.finish_wizard();
        }
        let next = Rect::from_min_size(pos2(foot.max.x - 190., foot.min.y), vec2(190., 44.));
        match step {
            0 => {
                let ok = paths::valid_game(std::path::Path::new(&self.cfg.game_dir));
                if button(ui, next, "wiz-next", "Próximo", Kind::Primary, ok, Some(Icon::Chevron)) {
                    self.wizard_step = 1;
                }
            }
            1 => {
                if button(ui, next, "wiz-next", "Próximo", Kind::Primary, self.rec.is_some(), Some(Icon::Chevron)) {
                    self.save_choices();
                    self.wizard_step = 2;
                }
            }
            2 => {
                if button(ui, next, "wiz-next", "Próximo", Kind::Primary, true, Some(Icon::Chevron)) {
                    self.wizard_step = 3;
                }
            }
            _ => {
                let ok = self.hw.is_some() && crate::checks::worst(&self.checks()) != Level::Bad;
                if button(ui, next, "wiz-play", "JOGAR", Kind::Primary, ok, Some(Icon::Play)) {
                    self.finish_wizard();
                    self.play(ui.ctx());
                }
                if button(ui, Rect::from_min_size(pos2(next.min.x - 176., next.min.y), vec2(164., 44.)), "wiz-done", "Concluir", Kind::Secondary, true, Some(Icon::Check)) {
                    self.finish_wizard();
                }
            }
        }
    }

    fn finish_wizard(&mut self) {
        self.cfg.wizard_done = true;
        if self.cfg.saved_at.is_none() {
            self.save_choices();
        } else {
            self.save();
        }
        self.page = Page::Play;
    }

    fn wizard_game(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1000.);
        let cover_tex = self.art.cover.clone();
        glass_card(ui, w, |ui, iw| {
            let img = 180.;
            let r = take(ui, iw, img);
            if let Some(tex) = &cover_tex {
                cover(ui, tex, Rect::from_min_size(r.min, vec2(img, img)), 18., Color32::WHITE);
            }
            let p = ui.painter().clone();
            p.text(pos2(r.min.x + img + 24., r.min.y + 14.), Align2::LEFT_CENTER, "Vamos preparar o Project Alpha", font(22., "bold"), TEXT);
            para_at(
                &p,
                pos2(r.min.x + img + 24., r.min.y + 40.),
                iw - img - 24.,
                "Este launcher inicia o jogo pelo victory.exe do repositório, com as configurações certas para o seu PC: detecta GPU, memória de vídeo, RAM, paginação e HAGS, escolhe console, DLSS, geração de quadros e texturas, e verifica tudo antes de jogar.\n\nPrimeiro, a pasta do jogo: a que tem game_scarlett_master.exe. Se o VILauncher já conhece uma, ela vem preenchida.",
                13.5,
                TEXT_MUTED,
            );
        });
        glass_card(ui, w, |ui, iw| {
            ui.spacing_mut().item_spacing.y = 12.;
            self.game_folder_block(ui, iw);
            if self.repo.is_none() {
                self.folder_row(ui, iw, Pick::Repo, "Repositório", false, "Repositório não encontrado: escolha a pasta com Cargo.toml e apps\\victory.");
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
            if is_confirm && button(ui, Rect::from_min_size(pos2(x - 116., yr.min.y), vec2(116., 40.)), "modal-cancel", "Cancelar", Kind::Ghost, true, None) {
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

/// A glass controller lighting what is pressed.
fn pad_diagram(p: &egui::Painter, r: Rect, s: &crate::pad::State) {
    let c = r.center();
    let lit = |on: bool| if on { ACCENT_A } else { white(0.10) };
    // the body: one glass capsule
    let body = Rect::from_center_size(c + vec2(0., 14.), vec2(r.width() * 0.8, r.height() * 0.7));
    glass::paint(p, body, body.height() * 0.5, &Style { fill: 0.12, shadow: 0.5, ..Style::CARD });
    // triggers and shoulders
    for (gx, tv, sh) in [(-1f32, s.lt, s.pressed("leftshoulder")), (1., s.rt, s.pressed("rightshoulder"))] {
        let x = c.x + gx * r.width() * 0.27;
        let tr = Rect::from_center_size(pos2(x, r.min.y + 14.), vec2(64., 18.));
        p.rect_filled(tr, 9., white(0.08));
        p.rect_stroke(tr, 9., Stroke::new(1.0_f32, white(0.25)), egui::StrokeKind::Inside);
        if tv > 0.02 {
            glass::accent_fill(p, Rect::from_min_size(tr.min, vec2(tr.width() * tv.clamp(0., 1.), tr.height())), 9., Color32::WHITE);
        }
        p.text(tr.center(), Align2::CENTER_CENTER, if gx < 0. { "LT" } else { "RT" }, font(10.5, "bold"), TEXT);
        let sr = Rect::from_center_size(pos2(x, r.min.y + 40.), vec2(84., 14.));
        p.rect_filled(sr, 7., lit(sh));
        p.rect_stroke(sr, 7., Stroke::new(1.0_f32, white(0.3)), egui::StrokeKind::Inside);
        p.text(sr.center(), Align2::CENTER_CENTER, if gx < 0. { "LB" } else { "RB" }, font(9.5, "bold"), TEXT);
    }
    // face buttons
    let fc = pos2(c.x + r.width() * 0.25, c.y - 6.);
    for (name, off, label) in [("y", vec2(0., -26.), "Y"), ("a", vec2(0., 26.), "A"), ("x", vec2(-26., 0.), "X"), ("b", vec2(26., 0.), "B")] {
        let on = s.pressed(name);
        p.circle_filled(fc + off, 13., lit(on));
        p.circle_stroke(fc + off, 13., Stroke::new(1.0_f32, white(if on { 0.7 } else { 0.3 })));
        p.text(fc + off, Align2::CENTER_CENTER, label, font(12., "bold"), TEXT);
    }
    // d-pad
    let dc = pos2(c.x - r.width() * 0.25, c.y - 6.);
    for (name, off) in [("dpup", vec2(0., -20.)), ("dpdown", vec2(0., 20.)), ("dpleft", vec2(-20., 0.)), ("dpright", vec2(20., 0.))] {
        let rr = Rect::from_center_size(dc + off, vec2(20., 20.));
        p.rect_filled(rr, 5., lit(s.pressed(name)));
        p.rect_stroke(rr, 5., Stroke::new(1.0_f32, white(0.3)), egui::StrokeKind::Inside);
    }
    // view / menu
    for (name, gx) in [("back", -1f32), ("start", 1.)] {
        let rr = Rect::from_center_size(pos2(c.x + gx * 26., c.y - 22.), vec2(26., 12.));
        p.rect_filled(rr, 6., lit(s.pressed(name)));
        p.rect_stroke(rr, 6., Stroke::new(1.0_f32, white(0.3)), egui::StrokeKind::Inside);
    }
    // sticks
    for (gx, x, y, name) in [(-1f32, s.lx, s.ly, "leftstick"), (1., s.rx, s.ry, "rightstick")] {
        let sc = pos2(c.x + gx * r.width() * 0.11, c.y + r.height() * 0.17);
        p.circle_filled(sc, 26., black(0.3));
        p.circle_stroke(sc, 26., Stroke::new(1.0_f32, white(0.25)));
        let knob = sc + vec2(x, -y) * 14.;
        let on = s.pressed(name);
        p.circle_filled(knob, 15., if on { ACCENT_A } else { white(0.22) });
        p.circle_stroke(knob, 15., Stroke::new(1.0_f32, white(0.5)));
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
        self.draw(ctx);
        self.screenshot(ctx);
    }
}
