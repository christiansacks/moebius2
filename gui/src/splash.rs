//! The start screen (legacy `splash_screen`): the animated MB4K ANSI art with New, Open,
//! Settings and Connect buttons.

use eframe::egui::{
    self, Align2, Color32, FontId, Order, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions,
    Vec2,
};
use libtextmode::formats::{self, Format};
use libtextmode::render;
use std::time::Instant;

pub enum Choice {
    New,
    Open,
    Settings,
    Connect { server: String, pass: String },
}

pub struct Splash {
    tex: TextureHandle,
    cols: usize,
    rows: usize,
    size: Vec2,
    start: Instant,
    pub server: String,
    pub pass: String,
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
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<Choice> {
        let screen = ctx.content_rect();
        let mut choice = None;
        egui::Area::new(splash_id())
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                ui.allocate_rect(screen, Sense::click_and_drag());
                ui.painter().rect_filled(screen, 0.0, Color32::BLACK);
                let total_h = self.size.y + 110.0;
                let origin = Pos2::new(
                    screen.center().x - self.size.x / 2.0,
                    (screen.center().y - total_h / 2.0).max(screen.top()),
                );
                // the art builds up cell by cell
                let shown = ((self.start.elapsed().as_secs_f32() * CELLS_PER_SECOND) as usize)
                    .min(self.cols * self.rows);
                let (full_rows, partial) = (shown / self.cols, shown % self.cols);
                let row_h = self.size.y / self.rows as f32;
                let col_w = self.size.x / self.cols as f32;
                let uv = |x0: f32, y0: f32, x1: f32, y1: f32| {
                    Rect::from_min_max(
                        Pos2::new(x0 / self.size.x, y0 / self.size.y),
                        Pos2::new(x1 / self.size.x, y1 / self.size.y),
                    )
                };
                let draw = |ui: &egui::Ui, x0: f32, y0: f32, x1: f32, y1: f32| {
                    if x1 > x0 && y1 > y0 {
                        let dst = Rect::from_min_max(
                            origin + Vec2::new(x0, y0),
                            origin + Vec2::new(x1, y1),
                        );
                        ui.painter()
                            .image(self.tex.id(), dst, uv(x0, y0, x1, y1), Color32::WHITE);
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
                if shown < self.cols * self.rows {
                    ui.ctx().request_repaint();
                }
                // connection fields
                let fields_y = origin.y + self.size.y + 12.0;
                let mut connect = false;
                let field_rect = Rect::from_min_size(
                    Pos2::new(origin.x + 16.0, fields_y),
                    Vec2::new(self.size.x - 32.0, 24.0),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(field_rect), |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Server:");
                        let a = ui
                            .add(egui::TextEdit::singleline(&mut self.server).desired_width(220.0));
                        ui.label("Password:");
                        let b = ui.add(
                            egui::TextEdit::singleline(&mut self.pass)
                                .password(true)
                                .desired_width(160.0),
                        );
                        for r in [a, b] {
                            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                connect = true;
                            }
                        }
                    });
                });
                // buttons: 100 x 32 at 16, 132, 248 and 364 px from the left
                let by = fields_y + 40.0;
                let buttons = [
                    ("New", 16.0, Choice::New),
                    ("Open", 132.0, Choice::Open),
                    ("Settings", 248.0, Choice::Settings),
                    (
                        "Connect",
                        364.0,
                        Choice::Connect {
                            server: String::new(),
                            pass: String::new(),
                        },
                    ),
                ];
                for (label, x, c) in buttons {
                    let r =
                        Rect::from_min_size(Pos2::new(origin.x + x, by), Vec2::new(100.0, 32.0));
                    let resp = ui.interact(r, ui.make_persistent_id(label), Sense::click());
                    if resp.hovered() {
                        ui.painter()
                            .rect_filled(r, 3.0, Color32::from_white_alpha(25));
                    }
                    ui.painter().rect_stroke(
                        r,
                        3.0,
                        Stroke::new(1.0, Color32::from_rgb(0xaa, 0xaa, 0xaa)),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(13.0),
                        Color32::WHITE,
                    );
                    if resp.clicked() {
                        if matches!(c, Choice::Connect { .. }) {
                            connect = true;
                        } else {
                            choice = Some(c);
                        }
                    }
                }
                if connect && !self.server.trim().is_empty() {
                    choice = Some(Choice::Connect {
                        server: self.server.trim().to_string(),
                        pass: self.pass.clone(),
                    });
                }
            });
        choice
    }
}

#[allow(deprecated)]
fn splash_id() -> egui::Id {
    egui::Id::new("splash")
}
