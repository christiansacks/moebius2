//! The start screen (legacy `splash_screen`): the animated MB4K ANSI art with New, Open,
//! Settings and Connect buttons, laid out like the Electron window (css/splash_screen.css).

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, Vec2,
};
use libtextmode::formats::{self, Format};
use libtextmode::render;
use std::time::Instant;

/// Window size of the start screen.
pub const SIZE: Vec2 = Vec2::new(720.0, 629.0);

pub enum Choice {
    New,
    Open,
    Settings,
    Connect {
        server: String,
        pass: String,
        remember: bool,
    },
}

pub struct Splash {
    tex: TextureHandle,
    cols: usize,
    rows: usize,
    size: Vec2,
    start: Instant,
    pub server: String,
    pub pass: String,
    remembered: crate::passwords::Remembered,
    /// A newer release, once the look-up has found one: shows the "New Version Available" button.
    pub update: Option<crate::update::Release>,
    update_shown: Option<Instant>,
}

/// Cells drawn per second while the art builds up (the legacy loop draws 30 cells per frame).
const CELLS_PER_SECOND: f32 = 1800.0;

impl Splash {
    pub fn new(ctx: &egui::Context, server: &str) -> Splash {
        let bytes = include_bytes!("../assets/ans/MB4K.ans");
        let doc = formats::read(bytes, Format::Ansi, None).expect("splash art");
        let font = render::Font::for_document(&doc);
        let mode = if doc.ice_colors {
            render::Mode::Ice
        } else {
            render::Mode::BlinkOff
        };
        let img = render::render(&doc, &font, mode);
        let size = Vec2::new(img.width as f32, img.height as f32);
        Splash {
            tex: ctx.load_texture("splash", crate::color_image(&img), TextureOptions::NEAREST),
            cols: doc.columns,
            rows: doc.rows,
            size,
            start: Instant::now(),
            server: server.to_string(),
            pass: String::new(),
            remembered: Default::default(),
            update: None,
            update_shown: None,
        }
    }

    pub fn show(&mut self, root: &mut egui::Ui) -> Option<Choice> {
        let mut choice = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::BLACK))
            .show(root, |ui| {
                let screen = ui.max_rect();
                let t = self.start.elapsed().as_secs_f32();
                let origin = Pos2::new(screen.center().x - self.size.x / 2.0, screen.top());
                // the art builds up cell by cell
                let total = self.cols * self.rows;
                let shown = ((t * CELLS_PER_SECOND) as usize).min(total);
                let (full_rows, partial) = (shown / self.cols, shown % self.cols);
                let row_h = self.size.y / self.rows as f32;
                let col_w = self.size.x / self.cols as f32;
                let draw = |ui: &egui::Ui, x0: f32, y0: f32, x1: f32, y1: f32| {
                    if x1 > x0 && y1 > y0 {
                        let dst = Rect::from_min_max(
                            origin + Vec2::new(x0, y0),
                            origin + Vec2::new(x1, y1),
                        );
                        let uv = Rect::from_min_max(
                            Pos2::new(x0 / self.size.x, y0 / self.size.y),
                            Pos2::new(x1 / self.size.x, y1 / self.size.y),
                        );
                        ui.painter().image(self.tex.id(), dst, uv, Color32::WHITE);
                    }
                };
                draw(ui, 0.0, 0.0, self.size.x, full_rows as f32 * row_h);
                draw(
                    ui,
                    0.0,
                    full_rows as f32 * row_h,
                    partial as f32 * col_w,
                    (full_rows + 1) as f32 * row_h,
                );
                // buttons slide up into place
                let slide = (t / 0.5).min(1.0);
                let dy = 100.0 * (1.0 - slide) * (1.0 - slide);
                if shown < total || slide < 1.0 {
                    ui.ctx().request_repaint();
                }
                let bottom = screen.bottom() + dy;
                let outline = Stroke::new(1.0, Color32::from_rgb(0xaa, 0xaa, 0xaa));
                let button = |ui: &mut egui::Ui, label: &str, rect: Rect| {
                    let resp = ui.interact(rect, ui.make_persistent_id(label), Sense::click());
                    let stroke = if resp.is_pointer_button_down_on() {
                        Stroke::new(1.0, Color32::WHITE)
                    } else {
                        outline
                    };
                    if resp.hovered() {
                        ui.painter()
                            .rect_filled(rect, 3.0, Color32::from_white_alpha(20));
                    }
                    ui.painter()
                        .rect_stroke(rect, 3.0, stroke, egui::StrokeKind::Inside);
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(13.0),
                        Color32::WHITE,
                    );
                    resp.clicked()
                };
                for (label, x, c) in [
                    ("New", 16.0, Choice::New),
                    ("Open", 132.0, Choice::Open),
                    ("Settings", 248.0, Choice::Settings),
                ] {
                    let r = Rect::from_min_size(
                        Pos2::new(screen.left() + x, bottom - 16.0 - 32.0),
                        Vec2::new(100.0, 32.0),
                    );
                    if button(ui, label, r) {
                        choice = Some(c);
                    }
                }
                // "New Version Available" slides down from the top right and glows
                if let Some(release) = &self.update {
                    let since = *self.update_shown.get_or_insert_with(Instant::now);
                    let a = since.elapsed().as_secs_f32();
                    let slide = (a / 0.5).min(1.0);
                    let top = screen.top() - 32.0 + 47.0 * (1.0 - (1.0 - slide) * (1.0 - slide));
                    let rect = Rect::from_min_size(
                        Pos2::new(screen.right() - 16.0 - 150.0, top),
                        Vec2::new(150.0, 32.0),
                    );
                    let resp =
                        ui.interact(rect, ui.make_persistent_id("new_version"), Sense::click());
                    let pulse = 0.5 + 0.5 * (a * std::f32::consts::TAU).sin();
                    let glow = Color32::from_rgba_unmultiplied(
                        0xff,
                        0xd8,
                        0x4a,
                        (60.0 + 120.0 * pulse) as u8,
                    );
                    ui.painter()
                        .rect_filled(rect.expand(3.0), 5.0, glow.gamma_multiply(0.35));
                    ui.painter()
                        .rect_filled(rect, 3.0, Color32::from_black_alpha(200));
                    ui.painter().rect_stroke(
                        rect,
                        3.0,
                        Stroke::new(1.5, glow),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "New Version Available",
                        FontId::proportional(13.0),
                        Color32::WHITE,
                    );
                    let resp = resp.on_hover_text(format!("Moebius² {}", release.version));
                    if resp.clicked() {
                        ui.ctx()
                            .open_url(egui::OpenUrl::new_tab(release.url.clone()));
                    }
                    ui.ctx().request_repaint();
                }
                // server and password above the Connect button, right aligned
                let mut connect = false;
                let right = screen.right() - 16.0;
                let field =
                    |ui: &mut egui::Ui, label: &str, value: &mut String, secret: bool, top: f32| {
                        let input = Rect::from_min_size(
                            Pos2::new(right - 150.0, top + 4.0),
                            Vec2::new(150.0, 24.0),
                        );
                        ui.painter().text(
                            Pos2::new(input.left() - 8.0, top + 16.0),
                            Align2::RIGHT_CENTER,
                            label,
                            FontId::proportional(12.0),
                            Color32::WHITE,
                        );
                        ui.scope_builder(egui::UiBuilder::new().max_rect(input), |ui| {
                            let v = ui.visuals_mut();
                            v.extreme_bg_color = Color32::from_black_alpha(178);
                            v.widgets.inactive.bg_stroke = outline;
                            v.widgets.hovered.bg_stroke = outline;
                            let r = ui.add_sized(
                                input.size(),
                                egui::TextEdit::singleline(value).password(secret),
                            );
                            r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        })
                        .inner
                    };
                self.remembered.sync(&self.server, &mut self.pass);
                // room for the Remember password checkbox between the fields and Connect
                let fields_bottom = bottom - 49.0 - 22.0;
                if field(ui, "Server:", &mut self.server, false, fields_bottom - 64.0) {
                    connect = true;
                }
                if field(ui, "Password:", &mut self.pass, true, fields_bottom - 32.0) {
                    connect = true;
                }
                let check = Rect::from_min_size(
                    Pos2::new(right - 150.0, fields_bottom + 2.0),
                    Vec2::new(150.0, 20.0),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(check), |ui| {
                    let v = ui.visuals_mut();
                    v.widgets.inactive.bg_stroke = outline;
                    v.widgets.hovered.bg_stroke = outline;
                    ui.checkbox(
                        &mut self.remembered.remember,
                        egui::RichText::new("Remember password").size(12.0),
                    )
                    .on_hover_text("Stored unencrypted on this computer, readable only by you");
                });
                let r = Rect::from_min_size(
                    Pos2::new(right - 150.0, bottom - 16.0 - 32.0),
                    Vec2::new(150.0, 32.0),
                );
                if button(ui, "Connect", r) {
                    connect = true;
                }
                if connect && !self.server.trim().is_empty() {
                    choice = Some(Choice::Connect {
                        server: self.server.trim().to_string(),
                        pass: self.pass.clone(),
                        remember: self.remembered.remember,
                    });
                }
            });
        choice
    }
}
