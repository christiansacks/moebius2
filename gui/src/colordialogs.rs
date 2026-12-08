//! The 256-colour / true-colour picker popup and the "Select Attribute" dialog.

use crate::popup;
use eframe::egui::{self, Color32, Rect, Sense, Stroke, Vec2};
use libtextmode::palette::{palette_256, Rgb};
use moebius2_editor::Editor;

const CELL: f32 = 12.0;
const GAP: f32 = 1.0;
const SG: f32 = 4.0;

fn rgb32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

fn cell_pos(i: usize) -> Vec2 {
    let (col, row) = (i % 16, i / 16);
    Vec2::new(
        col as f32 * (CELL + GAP),
        row as f32 * (CELL + GAP) + if row > 0 { SG } else { 0.0 },
    )
}

#[derive(Default)]
pub struct ColorPicker {
    pub open: bool,
    tc_fg: [u8; 3],
    tc_bg: [u8; 3],
}

impl ColorPicker {
    pub fn new() -> ColorPicker {
        ColorPicker {
            open: false,
            tc_fg: [0xaa; 3],
            tc_bg: [0; 3],
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, ed: &mut Editor) {
        if !self.open {
            return;
        }
        let pal = palette_256();
        let mut close = false;
        if popup::show(
            ctx,
            "colors256",
            "256 Colors",
            Vec2::new(226.0, 318.0),
            false,
            true,
            |ui| {
                let size = Vec2::new(16.0 * (CELL + GAP), 16.0 * (CELL + GAP) + SG);
                let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                let mut hover = None;
                for (i, c) in pal.iter().enumerate() {
                    let r = Rect::from_min_size(rect.min + cell_pos(i), Vec2::splat(CELL));
                    ui.painter().rect_filled(r, 0.0, rgb32(*c));
                    if ed.colors.fg_idx == Some(i as u32) {
                        ui.painter().rect_stroke(
                            r.shrink(0.75),
                            0.0,
                            Stroke::new(1.5, Color32::WHITE),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if ed.colors.bg_idx == Some(i as u32) {
                        ui.painter().rect_stroke(
                            r.shrink(2.5),
                            0.0,
                            Stroke::new(1.0, Color32::YELLOW),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if resp.hover_pos().is_some_and(|p| r.contains(p)) {
                        hover = Some(i);
                    }
                }
                let ctrl = ui.input(|i| i.modifiers.command);
                if let Some(i) = hover {
                    if resp.clicked_by(egui::PointerButton::Primary) && !ctrl {
                        ed.set_extended_fg(i as u32);
                        self.tc_fg = [pal[i].r, pal[i].g, pal[i].b];
                    } else if resp.clicked_by(egui::PointerButton::Secondary)
                        || (resp.clicked() && ctrl)
                    {
                        ed.set_extended_bg(i as u32);
                        self.tc_bg = [pal[i].r, pal[i].g, pal[i].b];
                    }
                    let c = pal[i];
                    ui.label(format!("#{i}  rgb({},{},{})", c.r, c.g, c.b));
                } else {
                    ui.label("\u{a0}");
                }
                ui.label("L=fg  R=bg");
                ui.horizontal(|ui| {
                    ui.label("Custom:");
                    if ui.color_edit_button_srgb(&mut self.tc_fg).changed() {
                        ed.set_truecolor_fg(self.tc_fg[0], self.tc_fg[1], self.tc_fg[2]);
                    }
                    ui.label("FG");
                    if ui.color_edit_button_srgb(&mut self.tc_bg).changed() {
                        ed.set_truecolor_bg(self.tc_bg[0], self.tc_bg[1], self.tc_bg[2]);
                    }
                    ui.label("BG");
                });
                if ui.button("Close").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
            },
        ) {
            close = true;
        }
        if close {
            self.open = false;
        }
    }
}

/// Paint the Select Attribute grid: arrow keys change fg (up/down) and bg (left/right).
#[allow(clippy::needless_range_loop)]
pub fn select_attribute(ctx: &egui::Context, ed: &mut Editor, palette: &[Color32; 16]) -> bool {
    let mut done = false;
    if popup::show(
        ctx,
        "selattr",
        "Select Attribute",
        Vec2::new(400.0, 430.0),
        false,
        true,
        |ui| {
            ui.input(|i| {
                for e in &i.events {
                    if let egui::Event::Key {
                        key, pressed: true, ..
                    } = e
                    {
                        let (fg, bg) = (ed.colors.fg, ed.colors.bg);
                        match key {
                            egui::Key::ArrowUp => ed.set_fg(if fg == 0 { 15 } else { fg - 1 }),
                            egui::Key::ArrowDown => ed.set_fg(if fg == 15 { 0 } else { fg + 1 }),
                            egui::Key::ArrowLeft => {
                                let v = if bg == 0 { 15 } else { bg - 1 };
                                ed.set_bg(v);
                                ed.collab_set_bg(v);
                            }
                            egui::Key::ArrowRight => {
                                let v = if bg == 15 { 0 } else { bg + 1 };
                                ed.set_bg(v);
                                ed.collab_set_bg(v);
                            }
                            egui::Key::Escape | egui::Key::Enter => done = true,
                            _ => {}
                        }
                    }
                }
            });
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(340.0), Sense::hover());
            let p = ui.painter();
            let (fg, bg) = (
                usize::from(ed.colors.fg & 15),
                usize::from(ed.colors.bg & 15),
            );
            let at = |x: f32, y: f32| rect.min + Vec2::new(x, y);
            let mut py = 0.0;
            for y in 0..16 {
                if y == fg {
                    py += 20.0;
                } else {
                    p.rect_filled(
                        Rect::from_min_size(at(bg as f32 * 20.0 + 10.0, py), Vec2::splat(20.0)),
                        0.0,
                        palette[y],
                    );
                }
                py += 20.0;
            }
            let mut px = 0.0;
            for x in 0..16 {
                if x == bg {
                    px += 20.0;
                } else {
                    p.rect_filled(
                        Rect::from_min_size(at(px, fg as f32 * 20.0 + 10.0), Vec2::splat(20.0)),
                        0.0,
                        palette[x],
                    );
                }
                px += 20.0;
            }
            let big =
                Rect::from_min_size(at(bg as f32 * 20.0, fg as f32 * 20.0), Vec2::splat(40.0));
            p.rect_filled(big, 0.0, palette[bg]);
            p.rect_stroke(
                big,
                0.0,
                Stroke::new(1.0, Color32::BLACK),
                egui::StrokeKind::Inside,
            );
            p.rect_filled(big.shrink(8.0), 0.0, palette[fg]);
            ui.label("Arrow keys: foreground ↑↓, background ←→. Enter closes.");
        },
    ) {
        done = true;
    }
    done
}
