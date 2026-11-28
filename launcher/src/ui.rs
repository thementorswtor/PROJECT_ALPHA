//! Every screen. Same shell, spacing and widgets as ScarlettPort's launcher (theme.rs); the text
//! is Brazilian Portuguese.
use crate::app::{self, Action, App, Modal, Page, Pick};
use crate::checks::{Check, Fix, Level};
use crate::config::{self, BUILDS, CONSOLES, DLSS, FRAMEGEN, MIP_DROP};
use crate::history;
use crate::paths;
use crate::saves;
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Align2, Color32, Rect, Sense, Stroke, Ui};
use std::time::Duration;

pub const WINDOW: [f32; 2] = [1180., 720.];

fn level_color(l: Level) -> Color32 {
    match l {
        Level::Ok => SUCCESS,
        Level::Warn => WARNING,
        Level::Bad => DANGER,
    }
}

fn card(p: &egui::Painter, r: Rect, edge: Color32) {
    p.rect_filled(r, RADIUS_MD, BG_100);
    p.rect_stroke(r, RADIUS_MD, Stroke::new(1.0_f32, edge), egui::StrokeKind::Inside);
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

/// Wrapped text inside a rect at `at`, `w` wide; returns its height.
fn para_at(p: &egui::Painter, at: egui::Pos2, w: f32, text: &str, size: f32, color: Color32) -> f32 {
    let g = p.layout(text.to_string(), font(size, "regular"), color, w);
    let h = g.size().y;
    p.galley(at, g, color);
    h
}

fn text_height(ui: &Ui, text: &str, size: f32, w: f32) -> f32 {
    ui.painter().layout(text.to_string(), font(size, "regular"), TEXT, w).size().y
}

/// A small outlined pill at `at` (left centre); returns its width.
fn pill(ui: &Ui, at: egui::Pos2, text: &str, color: Color32) -> f32 {
    let f = font(11., "semibold");
    let w = text_width(ui, text, f.clone()) + 14.;
    let r = Rect::from_min_size(pos2(at.x, at.y - 9.), vec2(w, 18.));
    let p = ui.painter();
    p.rect_filled(r, 9, fade(color, 0.12));
    p.rect_stroke(r, 9, Stroke::new(1.0_f32, fade(color, 0.6)), egui::StrokeKind::Inside);
    p.text(r.center(), Align2::CENTER_CENTER, text, f, color);
    w
}

/// Small segmented buttons ending at `right`; the picked index.
#[allow(clippy::too_many_arguments)]
fn segs(ui: &mut Ui, right: f32, cy: f32, id: &str, labels: &[&str], sel: Option<usize>, enabled: bool, bw: f32) -> Option<usize> {
    let total = labels.len() as f32 * bw + (labels.len().saturating_sub(1)) as f32 * 4.;
    let mut picked = None;
    for (k, label) in labels.iter().enumerate() {
        let r = Rect::from_min_size(pos2(right - total + k as f32 * (bw + 4.), cy - 14.), vec2(bw, 28.));
        let kind = if Some(k) == sel { Kind::Primary } else { Kind::Secondary };
        if button_font(ui, r, (id, k), label, kind, enabled, None, font(12.5, "semibold"), 0.) && Some(k) != sel {
            picked = Some(k);
        }
    }
    picked
}

fn cover(ui: &mut Ui, tex: &egui::TextureHandle, rect: Rect, radius: u8, tint: Color32) {
    let [iw, ih] = tex.size();
    let img_aspect = iw as f32 / ih as f32;
    let aspect = rect.width() / rect.height();
    let (uw, uh) = if aspect > img_aspect { (1., img_aspect / aspect) } else { (aspect / img_aspect, 1.) };
    let uv = Rect::from_min_max(pos2(0.5 - uw / 2., 0.5 - uh / 2.), pos2(0.5 + uw / 2., 0.5 + uh / 2.));
    egui::Image::new((tex.id(), rect.size())).uv(uv).corner_radius(radius).tint(tint).paint_at(ui, rect);
}

fn scrolled(me: &mut App, ui: &mut Ui, rect: Rect, id: &str, f: impl FnOnce(&mut App, &mut Ui, f32)) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0., 8.);
            let w = (ui.available_width() - 14.).max(100.);
            f(me, ui, w);
            ui.add_space(8.);
        });
    });
}

impl App {
    pub fn draw(&mut self, ctx: &egui::Context) {
        let busy = self.running.is_some() || self.job.is_some() || self.detecting;
        ctx.request_repaint_after(Duration::from_millis(if busy { 100 } else { 250 }));
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let r = ui.max_rect();
            let p = ui.painter().clone();
            p.rect_filled(r, RADIUS_WINDOW, BG_000);
            let drag = ui.interact(Rect::from_min_max(pos2(SIDEBAR, 0.), pos2(r.max.x - 90., 44.)), ui.id().with("drag"), Sense::drag());
            if drag.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            self.sidebar(ui, r);
            let title = match self.page {
                Page::Play => "Project Alpha",
                Page::Pc => "Seu PC",
                Page::Checks => "Verificação",
                Page::Prep => "Shaders e pipelines",
                Page::Saves => "Saves",
                Page::Logs => "Logs e histórico",
                Page::Settings => "Configurações",
                Page::Wizard => "Bem-vindo ao Project Alpha",
            };
            p.text(pos2(SIDEBAR + MARGIN, 28.), Align2::LEFT_CENTER, title, font(20., "bold"), TEXT);
            self.top_pills(ui, r);
            let area = Rect::from_min_max(pos2(SIDEBAR + MARGIN, 52.), pos2(r.max.x - MARGIN + 8., r.max.y - 36.));
            match self.page {
                Page::Play => self.play_page(ui, area),
                Page::Pc => scrolled(self, ui, area, "pc", |me, ui, w| me.pc_page(ui, w)),
                Page::Checks => scrolled(self, ui, area, "checks", |me, ui, w| me.checks_page(ui, w)),
                Page::Prep => scrolled(self, ui, area, "prep", |me, ui, w| me.prep_page(ui, w)),
                Page::Saves => scrolled(self, ui, area, "saves", |me, ui, w| me.saves_page(ui, w)),
                Page::Logs => scrolled(self, ui, area, "logs", |me, ui, w| me.logs_page(ui, w)),
                Page::Settings => scrolled(self, ui, area, "settings", |me, ui, w| me.settings_page(ui, w)),
                Page::Wizard => self.wizard_page(ui, area),
            }
            self.status_bar(ui, r);
            if icon_button(ui, Rect::from_min_size(pos2(r.max.x - 76., 12.), vec2(32., 32.)), "win-min", Icon::Minimize, false, "Minimizar") {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            if icon_button(ui, Rect::from_min_size(pos2(r.max.x - 42., 12.), vec2(32., 32.)), "win-close", Icon::Close, true, "Fechar (o jogo continua aberto)") {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            p.rect_stroke(r, RADIUS_WINDOW, Stroke::new(1.0_f32, LINE), egui::StrokeKind::Inside);
        });
        self.draw_modal(ctx);
    }

    fn sidebar(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let bar = Rect::from_min_max(r.min, pos2(SIDEBAR, r.max.y));
        p.rect_filled(bar, egui::CornerRadius { nw: RADIUS_WINDOW, sw: RADIUS_WINDOW, ne: 0, se: 0 }, BG_100);
        p.line_segment([pos2(SIDEBAR - 0.5, 0.), pos2(SIDEBAR - 0.5, r.max.y)], Stroke::new(1.0_f32, LINE));
        if let Some(logo) = &self.art.logo {
            let lr = Rect::from_center_size(pos2(SIDEBAR / 2., 30.), vec2(38., 38.));
            egui::Image::new((logo.id(), lr.size())).corner_radius(RADIUS_MD).paint_at(ui, lr);
        }
        let item = |y: f32| Rect::from_center_size(pos2(SIDEBAR / 2., y), vec2(40., 40.));
        let bad = self.hw.is_some() && crate::checks::worst(&self.checks()) == Level::Bad;
        let mut entries = vec![
            (Page::Play, Icon::Play, "Jogar", false),
            (Page::Pc, Icon::Server, "Seu PC", false),
            (Page::Checks, Icon::Shield, "Verificação", bad),
        ];
        if !self.prep_commands().is_empty() {
            entries.push((Page::Prep, Icon::Download, "Shaders e pipelines", false));
        }
        entries.push((Page::Saves, Icon::History, "Saves", false));
        entries.push((Page::Logs, Icon::News, "Logs e histórico", false));
        for (k, (page, icon, tip, warn)) in entries.into_iter().enumerate() {
            let selected = self.page == page;
            if nav_item(ui, item(80. + 48. * k as f32), ("nav", k), icon, tip, selected, warn && !selected) {
                self.page = page;
            }
        }
        if nav_item(ui, item(r.max.y - 84.), "nav-settings", Icon::Gear, "Configurações", self.page == Page::Settings, false) {
            self.page = Page::Settings;
        }
        p.text(pos2(SIDEBAR / 2., r.max.y - 44.), Align2::CENTER_CENTER, "v", font(9.5, "semibold"), TEXT_FAINT);
        p.text(pos2(SIDEBAR / 2., r.max.y - 31.), Align2::CENTER_CENTER, app::VERSION, font(10., "semibold"), TEXT_FAINT);
    }

    fn top_pills(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let mut right = r.max.x - 88.;
        let mut draw_pill = |ui: &mut Ui, label: String, color: Color32, id: &str| -> bool {
            let w = text_width(ui, &label, font(13., "semibold")) + 36.;
            let pill = Rect::from_min_size(pos2(right - w, 12.), vec2(w, 32.));
            right -= w + 8.;
            let hit = ui.interact(pill, ui.id().with(id), Sense::click());
            p.rect_filled(pill, RADIUS_MD, if hit.hovered() { BG_300 } else { BG_100 });
            p.rect_stroke(pill, RADIUS_MD, Stroke::new(1.0_f32, if color == ACCENT { ACCENT } else { LINE }), egui::StrokeKind::Inside);
            dot(&p, pos2(pill.min.x + 15., pill.center().y), color);
            p.text(pos2(pill.min.x + 28., pill.center().y), Align2::LEFT_CENTER, label, font(13., "semibold"), TEXT);
            hand(ui, &hit);
            hit.clicked()
        };
        if let Some(run) = &self.running {
            let fps = self.live_fps.map(|f| format!("  ·  {f:.1} FPS")).unwrap_or_default();
            let label = format!("Jogando {}{fps}", history::duration(run.started.elapsed().as_secs()));
            draw_pill(ui, label, SUCCESS, "pill-run");
        }
        if let Some(Ok(info)) = &self.update {
            if info.has_news() {
                let label = match (&info.release, info.commits_ahead) {
                    (Some((tag, _)), _) => format!("Nova versão {tag}"),
                    (None, Some(n)) => format!("{n} atualização(ões) no GitHub"),
                    _ => String::new(),
                };
                let url = info.release.as_ref().map(|r| r.1.clone()).unwrap_or_else(|| info.commits_url.clone());
                if draw_pill(ui, label, ACCENT, "pill-upd") {
                    paths::open_url(&url);
                }
            }
        }
        if let Some(j) = &self.job {
            let label = format!("{} · {}", j.kind.label(), history::duration(j.started.elapsed().as_secs()));
            if draw_pill(ui, label, WARNING, "pill-job") {
                self.page = if j.kind == crate::jobs::Kind::Prep { Page::Prep } else { Page::Checks };
            }
        }
    }

    fn status_bar(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter();
        let y = r.max.y - 18.;
        let (text, level) = &self.status;
        if text.is_empty() {
            let t = if self.detecting { "Lendo o hardware..." } else { "Pronto." };
            p.text(pos2(SIDEBAR + MARGIN, y), Align2::LEFT_CENTER, t, font(12., "regular"), TEXT_FAINT);
            return;
        }
        dot(p, pos2(SIDEBAR + MARGIN + 4., y), level_color(*level));
        let shown = fit(ui, text, font(12., "regular"), r.max.x - SIDEBAR - MARGIN * 2. - 20.);
        p.text(pos2(SIDEBAR + MARGIN + 14., y), Align2::LEFT_CENTER, shown, font(12., "regular"), TEXT_MUTED);
    }

    // ------------------------------------------------------------------ play

    fn play_page(&mut self, ui: &mut Ui, area: Rect) {
        let header = Rect::from_min_max(pos2(area.min.x, area.min.y + 4.), pos2(area.max.x - 8., area.min.y + 284.));
        let p = ui.painter().clone();
        p.rect_filled(header, RADIUS_LG, BG_100);
        if let Some(tex) = self.art.splash.clone() {
            cover(ui, &tex, header, RADIUS_LG, Color32::WHITE);
        }
        vertical_fill(&p, header, RADIUS_LG as f32, |t| Color32::from_black_alpha((((t - 0.45) / 0.55).clamp(0., 1.) * 215.) as u8));
        p.rect_stroke(header, RADIUS_LG, Stroke::new(1.0_f32, LINE), egui::StrokeKind::Inside);

        // readiness, bottom left
        let checks = self.checks();
        let worst = crate::checks::worst(&checks);
        let (head, sub, color) = if let Some(run) = &self.running {
            let fps = self.live_fps.map(|f| format!(" · {f:.1} fps")).unwrap_or_default();
            ("Jogo rodando".to_string(), format!("pid {} · {} · {}{fps}", run.pid, history::duration(run.started.elapsed().as_secs()), run.setup), SUCCESS)
        } else if self.hw.is_none() {
            ("Lendo o hardware...".to_string(), "Um instante.".to_string(), TEXT_MUTED)
        } else if worst == Level::Bad {
            let n = checks.iter().filter(|c| c.level == Level::Bad).count();
            (format!("{n} item(ns) impedem o jogo"), "Veja a Verificação para corrigir.".to_string(), DANGER)
        } else {
            let summary = format!("{}, DLSS {}, geração de quadros {}", config::label(&CONSOLES, &self.cfg.console), config::label(&DLSS, &self.cfg.dlss), config::label(&FRAMEGEN, &self.cfg.framegen));
            ("Pronto para jogar".to_string(), summary, if worst == Level::Warn { WARNING } else { SUCCESS })
        };
        let bl = pos2(header.min.x + 24., header.max.y - 22.);
        dot(&p, pos2(bl.x + 4., bl.y - 26.), color);
        p.text(pos2(bl.x + 16., bl.y - 26.), Align2::LEFT_CENTER, head, font(17., "bold"), TEXT);
        let sub = fit(ui, &sub, font(12.5, "regular"), header.width() - 560.);
        p.text(pos2(bl.x, bl.y - 2.), Align2::LEFT_CENTER, sub, font(12.5, "regular"), mix(TEXT_MUTED, TEXT, 0.4));

        // actions, bottom right
        let play = Rect::from_min_size(pos2(header.max.x - 24. - 190., header.max.y - 24. - 50.), vec2(190., 50.));
        let label = if self.running.is_some() { "RODANDO" } else { "JOGAR" };
        let can = self.running.is_none() && self.hw.is_some();
        if button_font(ui, play, "play", label, Kind::Primary, can, Some(Icon::Play), font(17., "black"), 1.6) {
            self.play(ui.ctx());
        }
        let gh = Rect::from_min_size(pos2(play.min.x - 10. - 104., play.center().y - 18.), vec2(104., 36.));
        if button(ui, gh, "play-gh", "GitHub", Kind::Secondary, true, Some(Icon::Info)) {
            paths::open_url(app::GITHUB_URL);
        }
        let dc = Rect::from_min_size(pos2(gh.min.x - 8. - 112., gh.min.y), vec2(112., 36.));
        if button(ui, dc, "play-dc", "Discord", Kind::Secondary, true, Some(Icon::Friends)) {
            paths::open_url(app::DISCORD_URL);
        }

        let below = Rect::from_min_max(pos2(area.min.x, header.max.y + 12.), area.max);
        scrolled(self, ui, below, "play-rows", |me, ui, w| me.play_rows(ui, w, &checks));
    }

    fn play_rows(&mut self, ui: &mut Ui, w: f32, checks: &[Check]) {
        let half = (w - 8.) / 2.;
        // update notice
        if let Some(Ok(info)) = self.update.clone() {
            if info.has_news() {
                let r = take(ui, w, 52.);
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
            let r = take(ui, w, 52.);
            let last = self.job_log.back().cloned().unwrap_or_default();
            let title = format!("{} · {}", j.title, history::duration(j.started.elapsed().as_secs()));
            let page = if j.kind == crate::jobs::Kind::Prep { Page::Prep } else { Page::Checks };
            if section_row(ui, r, "row-job", Icon::Refresh, &title, &last, Status { text: "Ver saída", color: Some(WARNING) }, true) {
                self.page = page;
            }
        }
        // two rows side by side: game + victory.exe, settings + checks
        let row = take(ui, w, 56.);
        let left = Rect::from_min_size(row.min, vec2(half, 56.));
        let right = Rect::from_min_size(pos2(row.min.x + half + 8., row.min.y), vec2(half, 56.));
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
        let row = take(ui, w, 56.);
        let left = Rect::from_min_size(row.min, vec2(half, 56.));
        let right = Rect::from_min_size(pos2(row.min.x + half + 8., row.min.y), vec2(half, 56.));
        let recommended = self.rec.as_ref().is_some_and(|r| self.cfg.is_recommended(r));
        let set_meta = format!(
            "{} · DLSS {} · FG {} · mip {}{}",
            self.cfg.console,
            config::label(&DLSS, &self.cfg.dlss),
            config::label(&FRAMEGEN, &self.cfg.framegen),
            config::label(&MIP_DROP, &self.cfg.mip_drop),
            if self.cfg.ray_tracing { " · RT" } else { "" }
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
        // last run and the history
        if let Some(last) = self.history.first().cloned() {
            ui.add_space(4.);
            let r = take(ui, w, 18.);
            caption(ui.painter(), r.min, Align2::LEFT_TOP, "Última sessão");
            let body = app::reason_body(&last.reason);
            let h = 70. + text_height(ui, &body, 12.5, w - 40.);
            let r = take(ui, w, h);
            let col = if last.reason.is_normal() { SUCCESS } else if last.reason.kind == "suspended" { WARNING } else { DANGER };
            let p = ui.painter().clone();
            card(&p, r, LINE);
            dot(&p, pos2(r.min.x + 22., r.min.y + 24.), col);
            p.text(pos2(r.min.x + 34., r.min.y + 24.), Align2::LEFT_CENTER, &last.reason.title, font(15., "semibold"), TEXT);
            let fps = last.fps.map(|f| format!(" · média {:.1} fps (mín {:.0}, máx {:.0})", f.average, f.min, f.max)).unwrap_or_default();
            let meta = format!("{} · {}{fps}", last.started, history::duration(last.seconds));
            p.text(pos2(r.max.x - 18., r.min.y + 24.), Align2::RIGHT_CENTER, meta, font(12., "regular"), TEXT_MUTED);
            para_at(&p, pos2(r.min.x + 20., r.min.y + 46.), w - 40., &body, 12.5, TEXT_MUTED);
            self.history_table(ui, w, 5);
        }
    }

    fn history_table(&mut self, ui: &mut Ui, w: f32, n: usize) {
        if self.history.is_empty() {
            return;
        }
        let r = take(ui, w, 18.);
        caption(ui.painter(), r.min, Align2::LEFT_TOP, "Histórico");
        let p = ui.painter().clone();
        let rows = self.history.len().min(n);
        let r = take(ui, w, 30. * rows as f32 + 34.);
        card(&p, r, LINE);
        let cols = [r.min.x + 16., r.min.x + 150., r.min.x + 250., r.min.x + 340., r.min.x + 600.];
        let hy = r.min.y + 17.;
        for (x, t) in cols.iter().zip(["Quando", "Duração", "Média", "Motivo", "Configuração"]) {
            p.text(pos2(*x, hy), Align2::LEFT_CENTER, t, font(11.5, "semibold"), TEXT_FAINT);
        }
        for (k, h) in self.history.iter().take(rows).enumerate() {
            let y = r.min.y + 34. + 30. * k as f32 + 15.;
            p.line_segment([pos2(r.min.x + 12., y - 15.), pos2(r.max.x - 12., y - 15.)], Stroke::new(1.0_f32, LINE));
            let col = match h.reason.kind.as_str() {
                "closed" | "menu_restart" => SUCCESS,
                "suspended" => WARNING,
                _ => DANGER,
            };
            let f = font(12.5, "regular");
            p.text(pos2(cols[0], y), Align2::LEFT_CENTER, &h.started, f.clone(), TEXT_MUTED);
            p.text(pos2(cols[1], y), Align2::LEFT_CENTER, history::duration(h.seconds), f.clone(), TEXT_MUTED);
            let fps = h.fps.map(|f| format!("{:.1} fps", f.average)).unwrap_or_else(|| "—".into());
            p.text(pos2(cols[2], y), Align2::LEFT_CENTER, fps, f.clone(), TEXT_MUTED);
            dot(&p, pos2(cols[3] + 3., y), col);
            p.text(pos2(cols[3] + 12., y), Align2::LEFT_CENTER, fit(ui, &h.reason.title, f.clone(), cols[4] - cols[3] - 20.), f.clone(), TEXT);
            p.text(pos2(cols[4], y), Align2::LEFT_CENTER, fit(ui, &h.setup, f.clone(), r.max.x - cols[4] - 14.), f, TEXT_FAINT);
        }
    }

    // ------------------------------------------------------------------ your PC

    fn kv(ui: &mut Ui, w: f32, key: &str, value: &str, color: Color32) {
        let vw = w - 220.;
        let h = text_height(ui, value, 13., vw).max(18.);
        let r = take(ui, w, h);
        let p = ui.painter();
        p.text(pos2(r.min.x, r.min.y + 9.), Align2::LEFT_CENTER, key, font(13., "semibold"), TEXT_MUTED);
        para_at(p, pos2(r.min.x + 200., r.min.y), vw, value, 13., color);
    }

    pub(crate) fn hardware_summary(&mut self, ui: &mut Ui, w: f32, full: bool) {
        let Some(hw) = self.hw.clone() else {
            para(ui, w, "Lendo o hardware...", 13., TEXT_MUTED);
            return;
        };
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
    }

    fn pc_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(980.);
        let r = take(ui, w, 36.);
        caption(ui.painter(), pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, "Hardware detectado");
        let label = if self.detecting { "Lendo..." } else { "Atualizar detecção" };
        if button(ui, Rect::from_min_size(pos2(r.max.x - 180., r.min.y), vec2(180., 34.)), "pc-detect", label, Kind::Secondary, !self.detecting, Some(Icon::Refresh)) {
            self.detect();
        }
        self.hardware_summary(ui, w, true);
        ui.add_space(10.);
        let r = take(ui, w, 36.);
        caption(ui.painter(), pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, "Configurações automáticas");
        let recommended = self.rec.as_ref().is_some_and(|rec| self.cfg.is_recommended(rec));
        if button(ui, Rect::from_min_size(pos2(r.max.x - 210., r.min.y), vec2(210., 34.)), "pc-restore", "Restaurar recomendado", Kind::Secondary, !recommended && self.rec.is_some(), Some(Icon::Refresh)) {
            self.restore_recommended();
        }
        if let Some(repo) = self.repo.clone() {
            let (_, from, _, _) = crate::launch::plan(&self.cfg, &repo);
            if !from.is_empty() {
                para(ui, w, &format!("O menu F1 do jogo salvou depois do launcher: no próximo início valem os valores dele para {}. Mudar algo aqui volta a valer o launcher.", from.join(", ")), 12.5, WARNING);
            }
        }
        self.settings_cards(ui, w, true);
        if let Some(rec) = self.rec.clone() {
            if !rec.warnings.is_empty() {
                ui.add_space(6.);
                let r = take(ui, w, 18.);
                caption(ui.painter(), r.min, Align2::LEFT_TOP, "Avisos");
                for warn in &rec.warnings {
                    para(ui, w, &format!("• {warn}"), 12.5, WARNING);
                }
            }
        }
    }

    /// The choice cards with their reasons; `edit`: the controls work.
    pub(crate) fn settings_cards(&mut self, ui: &mut Ui, w: f32, edit: bool) {
        let Some(rec) = self.rec.clone() else {
            para(ui, w, "As recomendações aparecem quando a detecção terminar.", 13., TEXT_MUTED);
            return;
        };
        let s = &rec.settings;
        let why = &rec.reasons;
        let mut changed = false;
        let idle = edit && self.running.is_none();
        let row = |ui: &mut Ui, title: &str, list: &[(&str, &str)], value: &mut String, rec_value: &str, reason: &str, bw: f32| {
            let text_w = w - 36.;
            let h = 56. + text_height(ui, reason, 12.5, text_w);
            let r = take(ui, w, h);
            let p = ui.painter().clone();
            card(&p, r, LINE);
            p.text(pos2(r.min.x + 18., r.min.y + 24.), Align2::LEFT_CENTER, title, font(14.5, "semibold"), TEXT);
            let tw = text_width(ui, title, font(14.5, "semibold"));
            if value != rec_value {
                pill(ui, pos2(r.min.x + 30. + tw, r.min.y + 24.), &format!("recomendado: {}", config::label(list, rec_value)), WARNING);
            }
            para_at(&p, pos2(r.min.x + 18., r.min.y + 44.), text_w, reason, 12.5, TEXT_MUTED);
            let labels: Vec<&str> = list.iter().map(|(_, l)| *l).collect();
            let sel = list.iter().position(|(k, _)| *k == value.as_str());
            if let Some(k) = segs(ui, r.max.x - 14., r.min.y + 24., title, &labels, sel, idle, bw) {
                *value = list[k].0.to_string();
                return true;
            }
            false
        };
        let mut v = self.cfg.console.clone();
        let short_consoles = [("series-s", "Series S"), ("series-x", "Series X")];
        if row(ui, "Console", &short_consoles, &mut v, &s.console, &why.console, 92.) {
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
        if row(ui, "Mip drop (texturas)", &mips, &mut v, &s.mip_drop, &why.mip_drop, 54.) {
            self.cfg.mip_drop = v;
            changed = true;
        }
        let mut v = (if self.cfg.ray_tracing { "1" } else { "0" }).to_string();
        let rt_rec = if s.ray_tracing { "1" } else { "0" };
        let rt = [("0", "Desligado"), ("1", "Ligado")];
        if row(ui, "Ray tracing", &rt, &mut v, rt_rec, &format!("{} (VICTORY_BVH_BUILDER=1, lento, ainda quebrado)", why.ray_tracing), 92.) {
            self.cfg.ray_tracing = v == "1";
            changed = true;
        }
        let mut v = (if self.cfg.residency_off { "1" } else { "0" }).to_string();
        let res = [("0", "Padrão"), ("1", "Desligar")];
        if row(ui, "Despejo por prioridade", &res, &mut v, if s.residency_off { "1" } else { "0" }, &why.residency_off, 92.) {
            self.cfg.residency_off = v == "1";
            changed = true;
        }
        let mut v = self.cfg.build.clone();
        let builds = [("release", "release"), ("diag", "diag")];
        if row(ui, "Build", &builds, &mut v, &s.build, &why.build, 80.) {
            self.cfg.build = v;
            changed = true;
        }
        let _ = BUILDS;
        if changed {
            self.save_choices();
            self.refresh_paths();
        }
    }

    // ------------------------------------------------------------------ checks

    pub(crate) fn check_cards(&mut self, ui: &mut Ui, w: f32) {
        if self.hw.is_none() {
            para(ui, w, "Lendo o hardware...", 13., TEXT_MUTED);
            return;
        }
        let busy = self.job.is_some();
        for (k, c) in self.checks().into_iter().enumerate() {
            let has_fix = c.fix != Fix::None;
            let text_w = w - 60. - if has_fix { 140. } else { 0. };
            let h = (38. + text_height(ui, &c.detail, 12.5, text_w)).max(52.);
            let r = take(ui, w, h);
            let p = ui.painter().clone();
            card(&p, r, if c.level == Level::Bad { fade(DANGER, 0.5) } else { LINE });
            let col = level_color(c.level);
            dot(&p, pos2(r.min.x + 20., r.min.y + 20.), col);
            p.text(pos2(r.min.x + 34., r.min.y + 20.), Align2::LEFT_CENTER, &c.title, font(14., "semibold"), TEXT);
            para_at(&p, pos2(r.min.x + 34., r.min.y + 32.), text_w, &c.detail, 12.5, TEXT_MUTED);
            if has_fix {
                let b = Rect::from_min_size(pos2(r.max.x - 14. - 124., r.center().y - 17.), vec2(124., 34.));
                let enabled = !busy || matches!(c.fix, Fix::PickGame | Fix::PickRepo | Fix::OpenGraphicsSettings | Fix::OpenPagefileSettings | Fix::CloseApps);
                if button(ui, b, ("fix", k), &c.fix_label, if c.level == Level::Bad { Kind::Primary } else { Kind::Secondary }, enabled, None) {
                    self.fix(&c.fix);
                }
            }
        }
    }

    fn checks_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(980.);
        let r = take(ui, w, 36.);
        caption(ui.painter(), pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, "Antes de jogar");
        if button(ui, Rect::from_min_size(pos2(r.max.x - 180., r.min.y), vec2(180., 34.)), "chk-again", "Verificar de novo", Kind::Secondary, !self.detecting, Some(Icon::Refresh)) {
            self.refresh_live(true);
            self.detect();
        }
        self.check_cards(ui, w);
        // heavy apps, one by one
        let apps = self.hw.as_ref().map(|h| h.heavy_apps.clone()).unwrap_or_default();
        if !apps.is_empty() {
            ui.add_space(6.);
            let r = take(ui, w, 18.);
            caption(ui.painter(), r.min, Align2::LEFT_TOP, "Apps pesados abertos");
            for (k, a) in apps.iter().enumerate() {
                let r = take(ui, w, 44.);
                let p = ui.painter().clone();
                card(&p, r, LINE);
                p.text(pos2(r.min.x + 18., r.center().y), Align2::LEFT_CENTER, format!("{} · {} processo(s) · ~{} MB", a.name, a.count, a.ram_mb), font(13., "regular"), TEXT);
                if button(ui, Rect::from_min_size(pos2(r.max.x - 110., r.center().y - 15.), vec2(96., 30.)), ("close-app", k), "Fechar", Kind::Secondary, true, None) {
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
            ui.add_space(6.);
            self.job_panel(ui, w);
        }
    }

    // ------------------------------------------------------------------ jobs

    fn job_panel(&mut self, ui: &mut Ui, w: f32) {
        let r = take(ui, w, 36.);
        let p = ui.painter().clone();
        match &self.job {
            Some(j) => {
                p.text(pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, format!("{} · {}", j.title, history::duration(j.started.elapsed().as_secs())), font(14., "semibold"), TEXT);
                if button(ui, Rect::from_min_size(pos2(r.max.x - 110., r.min.y), vec2(110., 34.)), "job-stop", "Parar", Kind::Secondary, true, Some(Icon::Stop)) {
                    self.stop_job();
                }
            }
            None => {
                if let Some((ok, text)) = &self.job_result {
                    dot(&p, pos2(r.min.x + 4., r.center().y), if *ok { SUCCESS } else { WARNING });
                    p.text(pos2(r.min.x + 16., r.center().y), Align2::LEFT_CENTER, fit(ui, text, font(13.5, "semibold"), w - 30.), font(13.5, "semibold"), TEXT);
                }
            }
        }
        if self.job.is_some() {
            let pr = take(ui, w, 6.);
            progress(ui.painter(), pr, None, ui.input(|i| i.time) as f32);
        }
        let r = take(ui, w, 260.);
        card(ui.painter(), r, LINE);
        ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink(10.)), |ui| {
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
    }

    fn prep_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(980.);
        para(ui, w, "Prepara de antemão os shaders traduzidos e as pipelines do driver, para o jogo não engasgar compilando na hora. Usa os comandos do próprio victory.exe; parado no meio, continua de onde estava na próxima vez. Precisa de novo depois de atualizar o tradutor ou o driver.", 13., TEXT_MUTED);
        let cmds = self.prep_commands();
        if cmds.is_empty() {
            para(ui, w, "Este victory.exe não tem comandos de preparação.", 13., WARNING);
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
            let text_w = w - 200.;
            let h = (40. + text_height(ui, desc, 12.5, text_w)).max(60.);
            let r = take(ui, w, h);
            let p = ui.painter().clone();
            card(&p, r, LINE);
            p.text(pos2(r.min.x + 18., r.min.y + 20.), Align2::LEFT_CENTER, title, font(14.5, "semibold"), TEXT);
            para_at(&p, pos2(r.min.x + 18., r.min.y + 34.), text_w, desc, 12.5, TEXT_MUTED);
            let b = Rect::from_min_size(pos2(r.max.x - 14. - 150., r.center().y - 18.), vec2(150., 36.));
            if button(ui, b, ("prep", k), "Iniciar", if k == 0 { Kind::Primary } else { Kind::Secondary }, idle, Some(Icon::Play)) {
                self.start_prep(cmd);
            }
        }
        if !game_ok {
            para(ui, w, "Escolha a pasta do jogo primeiro (Configurações).", 12.5, WARNING);
        }
        let r = take(ui, w, 30.);
        let mut light = self.cfg.prep_light;
        if switch(ui, Rect::from_min_size(pos2(r.min.x, r.center().y - 12.), vec2(40., 24.)), "prep-light", &mut light) {
            self.cfg.prep_light = light;
            self.save();
        }
        ui.painter().text(pos2(r.min.x + 52., r.center().y), Align2::LEFT_CENTER, "Deixar metade da CPU livre (--jobs)", font(13., "regular"), TEXT);
        ui.add_space(6.);
        self.job_panel(ui, w);
    }

    // ------------------------------------------------------------------ saves, logs

    fn saves_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(980.);
        let data = paths::data_dir();
        para(ui, w, &format!("Pasta de dados do jogo: {}\nO backup guarda as pastas saves e storage de cada título (sem temp, dumps e logs). Nada fora dessa pasta é alterado.", data.display()), 13., TEXT_MUTED);
        let r = take(ui, w, 38.);
        if button(ui, Rect::from_min_size(r.min, vec2(170., 36.)), "sv-backup", if self.saves_busy { "Trabalhando..." } else { "Fazer backup agora" }, Kind::Primary, !self.saves_busy, Some(Icon::Download)) {
            self.backup_saves();
        }
        if button(ui, Rect::from_min_size(pos2(r.min.x + 180., r.min.y), vec2(170., 36.)), "sv-open", "Abrir pasta de dados", Kind::Secondary, true, Some(Icon::Folder)) {
            paths::open_folder(&data);
        }
        if button(ui, Rect::from_min_size(pos2(r.min.x + 360., r.min.y), vec2(190., 36.)), "sv-open-b", "Abrir pasta de backups", Kind::Secondary, true, Some(Icon::Folder)) {
            paths::open_folder(&paths::backups_dir());
        }
        if !self.saves_note.is_empty() {
            let note = self.saves_note.clone();
            para(ui, w, &note, 12.5, TEXT);
        }
        let titles = saves::titles(&data);
        para(ui, w, &format!("Títulos com saves: {}", if titles.is_empty() { "nenhum".to_string() } else { titles.iter().filter_map(|t| t.file_name()).map(|n| n.to_string_lossy().into_owned()).collect::<Vec<_>>().join(", ") }), 12.5, TEXT_MUTED);
        ui.add_space(4.);
        let r = take(ui, w, 18.);
        caption(ui.painter(), r.min, Align2::LEFT_TOP, "Backups");
        if self.backups.is_empty() {
            para(ui, w, "Nenhum backup ainda.", 13., TEXT_FAINT);
        }
        for (k, b) in self.backups.clone().into_iter().enumerate() {
            let r = take(ui, w, 46.);
            let p = ui.painter().clone();
            card(&p, r, LINE);
            p.text(pos2(r.min.x + 18., r.center().y), Align2::LEFT_CENTER, &b.name, font(13., "semibold"), TEXT);
            p.text(pos2(r.max.x - 140., r.center().y), Align2::RIGHT_CENTER, saves::human(b.bytes), font(12., "regular"), TEXT_MUTED);
            if button(ui, Rect::from_min_size(pos2(r.max.x - 124., r.center().y - 15.), vec2(110., 30.)), ("sv-restore", k), "Restaurar", Kind::Secondary, !self.saves_busy, None) {
                self.ask_restore(b.path.clone());
            }
        }
    }

    fn logs_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(1040.);
        para(ui, w, "Exportar logs junta num .zip os logs da última sessão, as variáveis usadas, o hardware detectado, as configurações e o histórico, para anexar num relato de problema. Pastas e nome de usuário são trocados por marcadores.", 13., TEXT_MUTED);
        let r = take(ui, w, 38.);
        if button(ui, Rect::from_min_size(r.min, vec2(160., 36.)), "lg-export", if self.report_busy { "Exportando..." } else { "Exportar logs" }, Kind::Primary, !self.report_busy, Some(Icon::Download)) {
            self.export_report();
        }
        if button(ui, Rect::from_min_size(pos2(r.min.x + 170., r.min.y), vec2(180., 36.)), "lg-open", "Abrir pasta de logs", Kind::Secondary, true, Some(Icon::Folder)) {
            paths::open_folder(&paths::logs_dir());
        }
        if button(ui, Rect::from_min_size(pos2(r.min.x + 360., r.min.y), vec2(190., 36.)), "lg-reports", "Abrir pasta de pacotes", Kind::Secondary, true, Some(Icon::Folder)) {
            paths::open_folder(&paths::reports_dir());
        }
        if !self.report_note.is_empty() {
            let n = self.report_note.clone();
            para(ui, w, &n, 12.5, TEXT);
        }
        if let Some((log, err, sw)) = crate::launch::last_logs() {
            let size = |p: &std::path::Path| std::fs::metadata(p).map(|m| saves::human(m.len())).unwrap_or_else(|_| "—".into());
            para(ui, w, &format!("Última sessão:\n{} ({})\n{} ({})\n{} ({})", err.display(), size(&err), log.display(), size(&log), sw.display(), size(&sw)), 12.5, TEXT_MUTED);
        }
        ui.add_space(4.);
        self.history_table(ui, w, history::KEEP);
        if self.job.is_some() || !self.job_log.is_empty() {
            ui.add_space(6.);
            self.job_panel(ui, w);
        }
    }

    // ------------------------------------------------------------------ settings

    fn folder_row(&mut self, ui: &mut Ui, w: f32, what: Pick, label: &str, ok: bool, note: &str) {
        let r = take(ui, w, 46.);
        let field = Rect::from_min_size(r.min, vec2(w - 130., 46.));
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
        if button(ui, Rect::from_min_size(pos2(field.max.x + 10., r.center().y - CONTROL / 2.), vec2(120., CONTROL)), ("browse", label), "Procurar", Kind::Secondary, true, Some(Icon::Folder)) {
            self.pick(what);
        }
        para(ui, w, note, 12., if ok { TEXT_MUTED } else { WARNING });
    }

    fn game_folder_block(&mut self, ui: &mut Ui, w: f32) {
        let ok = paths::valid_game(std::path::Path::new(&self.cfg.game_dir));
        let note = if ok { format!("{} encontrado.", paths::GAME_EXE) } else { format!("A pasta precisa ter {}.", paths::GAME_EXE) };
        self.folder_row(ui, w, Pick::Game, "Pasta do jogo", ok, &note);
        let r = take(ui, w, 34.);
        let searching = self.search.is_some();
        if button(ui, Rect::from_min_size(r.min, vec2(230., 32.)), "search", if searching { "Procurando..." } else { "Procurar automaticamente" }, Kind::Ghost, !searching, Some(Icon::Refresh)) {
            self.start_search();
        }
        let vil = paths::vilauncher_game_dir();
        if !vil.is_empty() && vil != self.cfg.game_dir && button(ui, Rect::from_min_size(pos2(r.min.x + 240., r.min.y), vec2(220., 32.)), "use-vil", "Usar a pasta do VILauncher", Kind::Ghost, true, None) {
            self.use_folder(Pick::Game, std::path::PathBuf::from(vil));
        }
        for (k, g) in self.found_games.clone().into_iter().enumerate() {
            let r = take(ui, w, 40.);
            if section_row(ui, r, ("found", k), Icon::Folder, &g.display().to_string(), "Encontrado", Status { text: "Usar", color: Some(ACCENT) }, true) {
                self.use_folder(Pick::Game, g);
            }
        }
    }

    fn settings_page(&mut self, ui: &mut Ui, w: f32) {
        let w = w.min(900.);
        let r = take(ui, w, 18.);
        caption(ui.painter(), r.min, Align2::LEFT_TOP, "Pastas");
        self.game_folder_block(ui, w);
        let repo_ok = self.repo.is_some();
        let note = if repo_ok { "Repositório do Project Alpha (victory.exe em target\\release, menu F1 em victory-settings.txt).".to_string() } else { "Repositório não encontrado: escolha a pasta com Cargo.toml e apps\\victory.".to_string() };
        self.folder_row(ui, w, Pick::Repo, "Repositório", repo_ok, &note);
        let sl = paths::find_streamline(&self.cfg.streamline_dir, self.repo.as_deref());
        let note = match &sl {
            Some(p) => format!("Streamline em uso: {}", p.display()),
            None => format!("sl.interposer.dll não encontrado (padrão: {}). Vazio = padrão.", paths::default_streamline(self.repo.as_deref()).display()),
        };
        self.folder_row(ui, w, Pick::Streamline, "Pasta do Streamline (DLSS)", sl.is_some(), &note);
        para(ui, w, &format!("Cache de shaders: {}\nDados e saves: {}\nLogs: {}", paths::cache_dir().display(), paths::data_dir().display(), paths::logs_dir().display()), 12., TEXT_FAINT);

        ui.add_space(8.);
        let r = take(ui, w, 18.);
        caption(ui.painter(), r.min, Align2::LEFT_TOP, "Opções");
        let toggle = |ui: &mut Ui, id: &str, on: &mut bool, label: &str| -> bool {
            let r = take(ui, w, 32.);
            let c = switch(ui, Rect::from_min_size(pos2(r.min.x, r.center().y - 12.), vec2(40., 24.)), id, on);
            ui.painter().text(pos2(r.min.x + 52., r.center().y), Align2::LEFT_CENTER, label, font(13., "regular"), TEXT);
            c
        };
        let mut c = self.cfg.clone();
        let mut changed = toggle(ui, "opt-upd", &mut c.check_updates, "Procurar atualizações no GitHub ao abrir");
        changed |= toggle(ui, "opt-min", &mut c.minimize_on_play, "Minimizar o launcher enquanto o jogo roda");
        changed |= toggle(ui, "opt-light", &mut c.prep_light, "Preparação de shaders deixa metade da CPU livre");
        if changed {
            self.cfg.check_updates = c.check_updates;
            self.cfg.minimize_on_play = c.minimize_on_play;
            self.cfg.prep_light = c.prep_light;
            self.save();
        }
        let r = take(ui, w, 38.);
        if button(ui, Rect::from_min_size(r.min, vec2(220., 36.)), "wiz-again", "Abrir o assistente inicial", Kind::Secondary, true, Some(Icon::Info)) {
            self.wizard_step = 0;
            self.page = Page::Wizard;
        }

        ui.add_space(8.);
        let r = take(ui, w, 18.);
        caption(ui.painter(), r.min, Align2::LEFT_TOP, "Atualizações");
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
        para(ui, w, &text, 13., TEXT);
        let r = take(ui, w, 38.);
        if button(ui, Rect::from_min_size(r.min, vec2(170., 36.)), "upd-now", "Verificar agora", Kind::Secondary, !self.update_busy, Some(Icon::Refresh)) {
            self.check_update();
        }
        let page = match &self.update {
            Some(Ok(i)) => i.release.as_ref().map(|r| r.1.clone()).unwrap_or_else(|| i.commits_url.clone()),
            _ => format!("{}/releases", app::GITHUB_URL),
        };
        if button(ui, Rect::from_min_size(pos2(r.min.x + 180., r.min.y), vec2(150., 36.)), "upd-page", "Abrir página", Kind::Secondary, true, Some(Icon::Info)) {
            paths::open_url(&page);
        }
        ui.add_space(8.);
        self.about(ui, w);
    }

    fn about(&mut self, ui: &mut Ui, w: f32) {
        let r = take(ui, w, 18.);
        caption(ui.painter(), r.min, Align2::LEFT_TOP, "Sobre");
        let text = format!(
            "Project Alpha {}\nLauncher do fork Project Alpha, baseado no VIctory-NVIDIA (trustno1-coder) e para placas de 8 GB e PCs de 16 GB.\n\nAdaptado do launcher do ScarlettPort (ZigZagBoi1/ScarlettPort, GPL): sistema visual, verificação, saves, atualizações e relatório. Licença GPL-3.0-or-later.\nO DLSS e o Streamline são da NVIDIA e o D3D12 Agility é da Microsoft, sob as licenças deles; o launcher só os baixa quando você pede.",
            app::VERSION
        );
        let th = text_height(ui, &text, 12.5, w - 230.);
        let r = take(ui, w, th.max(190.) + 50.);
        let p = ui.painter().clone();
        card(&p, r, LINE);
        if let Some(tex) = self.art.cover.clone() {
            let img = Rect::from_min_size(r.min + vec2(14., 14.), vec2(180., 180.));
            cover(ui, &tex, img, RADIUS_MD, Color32::WHITE);
        }
        para_at(&p, pos2(r.min.x + 210., r.min.y + 16.), w - 230., &text, 12.5, TEXT_MUTED);
        let by = r.max.y - 46.;
        let mut x = r.min.x + 210.;
        for (k, (label, url, icon)) in [("Discord", app::DISCORD_URL, Icon::Friends), ("GitHub", app::GITHUB_URL, Icon::Info), ("VIctory-NVIDIA", app::VICTORY_URL, Icon::Info), ("ScarlettPort", app::SCARLETTPORT_URL, Icon::Info)].into_iter().enumerate() {
            let bw = text_width(ui, label, font(14., "semibold")) + 50.;
            if button(ui, Rect::from_min_size(pos2(x, by), vec2(bw, 34.)), ("about", k), label, if k == 0 { Kind::Primary } else { Kind::Secondary }, true, Some(icon)) {
                paths::open_url(url);
            }
            x += bw + 8.;
        }
    }

    // ------------------------------------------------------------------ first run

    fn wizard_page(&mut self, ui: &mut Ui, area: Rect) {
        const STEPS: [&str; 4] = ["Pasta do jogo", "Seu PC", "Verificação", "Pronto"];
        let step = self.wizard_step.min(3);
        let p = ui.painter().clone();
        let bar = Rect::from_min_size(pos2(area.min.x, area.min.y + 4.), vec2(area.width() - 8., 30.));
        let sw = bar.width() / 4.;
        for (k, s) in STEPS.iter().enumerate() {
            let x = bar.min.x + sw * k as f32;
            let col = if k < step { SUCCESS } else if k == step { ACCENT } else { TEXT_FAINT };
            p.rect_filled(Rect::from_min_size(pos2(x, bar.min.y), vec2(sw - 8., 3.)), 2, col);
            p.text(pos2(x, bar.min.y + 18.), Align2::LEFT_CENTER, format!("{}. {s}", k + 1), font(12.5, "semibold"), if k == step { TEXT } else { TEXT_MUTED });
        }
        let body = Rect::from_min_max(pos2(area.min.x, bar.max.y + 12.), pos2(area.max.x, area.max.y - 56.));
        let wiz_id = format!("wiz-{step}");
        scrolled(self, ui, body, &wiz_id, |me, ui, w| match step {
            0 => me.wizard_game(ui, w),
            1 => {
                let w = w.min(980.);
                para(ui, w, "O launcher leu o seu PC e escolheu as configurações com as mesmas regras do launcher-sp (testadas numa RTX 4060 8 GB com 16 GB de RAM). Cada uma diz por quê; dá para mudar agora ou depois em Seu PC.", 13., TEXT_MUTED);
                me.hardware_summary(ui, w, false);
                ui.add_space(6.);
                me.settings_cards(ui, w, true);
            }
            2 => {
                let w = w.min(980.);
                para(ui, w, "O que pode impedir o jogo ou derrubá-lo. Itens em vermelho precisam de correção; amarelos são avisos.", 13., TEXT_MUTED);
                me.check_cards(ui, w);
                if me.job.is_some() || me.job_result.is_some() {
                    me.job_panel(ui, w);
                }
            }
            _ => {
                let w = w.min(900.);
                let ok = me.hw.is_some() && crate::checks::worst(&me.checks()) != Level::Bad;
                let text = if ok {
                    "Tudo pronto. Aperte JOGAR. No jogo, F1 abre o menu de configurações do VIctory (SAVE AND RESTART reinicia por este launcher) e F3 mostra as estatísticas."
                } else {
                    "Ainda há itens em vermelho na Verificação. Você pode concluir o assistente e corrigir depois."
                };
                para(ui, w, text, 14., if ok { TEXT } else { WARNING });
                if let Some(tex) = me.art.cover.clone() {
                    let r = take(ui, w, 260.);
                    cover(ui, &tex, Rect::from_min_size(r.min, vec2(260., 260.)), RADIUS_LG, Color32::WHITE);
                }
            }
        });
        let foot = Rect::from_min_max(pos2(area.min.x, area.max.y - 46.), pos2(area.max.x - 8., area.max.y));
        if step > 0 && button(ui, Rect::from_min_size(foot.min, vec2(110., 40.)), "wiz-back", "Voltar", Kind::Ghost, true, None) {
            self.wizard_step -= 1;
        }
        if step < 3 && button(ui, Rect::from_min_size(pos2(foot.min.x + 120., foot.min.y), vec2(170., 40.)), "wiz-skip", "Pular assistente", Kind::Ghost, true, None) {
            self.finish_wizard();
        }
        let next = Rect::from_min_size(pos2(foot.max.x - 180., foot.min.y), vec2(180., 40.));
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
                if button(ui, Rect::from_min_size(pos2(next.min.x - 170., next.min.y), vec2(160., 40.)), "wiz-done", "Concluir", Kind::Secondary, true, Some(Icon::Check)) {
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
        let w = w.min(980.);
        let r = take(ui, w, 200.);
        if let Some(tex) = self.art.cover.clone() {
            cover(ui, &tex, Rect::from_min_size(r.min, vec2(200., 200.)), RADIUS_LG, Color32::WHITE);
        }
        let p = ui.painter().clone();
        p.text(pos2(r.min.x + 224., r.min.y + 14.), Align2::LEFT_CENTER, "Vamos preparar o Project Alpha", font(20., "bold"), TEXT);
        para_at(
            &p,
            pos2(r.min.x + 224., r.min.y + 40.),
            w - 240.,
            "Este launcher inicia o jogo pelo victory.exe do repositório, com as configurações certas para o seu PC: detecta GPU, memória de vídeo, RAM, paginação e HAGS, escolhe console, DLSS, geração de quadros e texturas, e verifica tudo antes de jogar.\n\nPrimeiro, a pasta do jogo: a que tem game_scarlett_master.exe. Se o VILauncher já conhece uma, ela vem preenchida.",
            13.,
            TEXT_MUTED,
        );
        ui.add_space(6.);
        self.game_folder_block(ui, w);
        if self.repo.is_none() {
            self.folder_row(ui, w, Pick::Repo, "Repositório", false, "Repositório não encontrado: escolha a pasta com Cargo.toml e apps\\victory.");
        }
    }

    // ------------------------------------------------------------------ modal

    fn draw_modal(&mut self, ctx: &egui::Context) {
        let Some(m) = &self.modal else { return };
        let (title, body, yes, no, is_confirm) = match m {
            Modal::Confirm { title, body, yes, no, .. } => (title.clone(), body.clone(), yes.clone(), no.clone(), true),
            Modal::Info { title, body } => (title.clone(), body.clone(), "OK".to_string(), None, false),
        };
        let width = 560.;
        let th = ctx.fonts(|f| f.layout(body.clone(), font(13., "regular"), TEXT, width - 48.).size().y);
        let size = vec2(width, (th + 190.).min(WINDOW[1] - 60.));
        let mut answer: Option<Option<bool>> = None;
        let closed = modal(ctx, "modal", size, &title, "", true, |ui, body_rect, foot| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(body_rect), |ui| {
                egui::ScrollArea::vertical().id_salt("modal-body").auto_shrink([false, false]).show(ui, |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&body).font(font(13., "regular")).color(TEXT_MUTED)).wrap());
                });
            });
            let bw = (text_width(ui, &yes, font(14., "semibold")) + 40.).max(110.);
            let yr = Rect::from_min_size(pos2(foot.max.x - bw, foot.center().y - 18.), vec2(bw, 36.));
            if button(ui, yr, "modal-yes", &yes, Kind::Primary, true, None) {
                answer = Some(Some(true));
            }
            let mut x = yr.min.x - 10.;
            if let Some(n) = &no {
                let nw = (text_width(ui, n, font(14., "semibold")) + 40.).max(100.);
                if button(ui, Rect::from_min_size(pos2(x - nw, yr.min.y), vec2(nw, 36.)), "modal-no", n, Kind::Secondary, true, None) {
                    answer = Some(Some(false));
                }
                x -= nw + 10.;
            }
            if is_confirm && button(ui, Rect::from_min_size(pos2(x - 110., yr.min.y), vec2(110., 36.)), "modal-cancel", "Cancelar", Kind::Ghost, true, None) {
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

    /// `--screenshot=FILE`: renders the window to a PNG after the page's work settled, then exits.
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
                let _ = buf.save(&*path);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint();
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
        self.draw(ctx);
        self.screenshot(ctx);
    }
}
