//! A 16×16 grid of the 256 characters in the document font, used to pick one.

use eframe::egui::{self, Color32, Pos2, Rect, Sense, TextureHandle, TextureOptions, Vec2};
use libtextmode::document::{Block, Document, PaletteKind, BLANK};
use libtextmode::render;

pub struct CharGrid {
    pub tex: TextureHandle,
    pub glyph: Vec2,
}

impl CharGrid {
    pub fn new(
        ctx: &egui::Context,
        font_name: &str,
        use_9px: bool,
        palette: PaletteKind,
    ) -> CharGrid {
        let mut doc = Document::new(16, 16);
        doc.font_name = font_name.to_string();
        doc.use_9px_font = use_9px;
        doc.palette = palette;
        for (i, b) in doc.data.iter_mut().enumerate() {
            *b = Block {
                code: i as u8,
                fg: 7,
                bg: 0,
                ..BLANK
            };
        }
        let font = render::Font::for_document(&doc);
        let img = render::render(&doc, &font, render::Mode::Ice);
        CharGrid {
            tex: ctx.load_texture(
                "chargrid",
                crate::color_image(&img),
                TextureOptions::NEAREST,
            ),
            glyph: Vec2::new(font.width as f32, font.height as f32),
        }
    }

    /// Draw one character into `rect`.
    pub fn draw(&self, ui: &egui::Ui, rect: Rect, code: u8) {
        let (col, row) = (f32::from(code % 16), f32::from(code / 16));
        let uv = Rect::from_min_max(
            Pos2::new(col / 16.0, row / 16.0),
            Pos2::new((col + 1.0) / 16.0, (row + 1.0) / 16.0),
        );
        ui.painter().image(self.tex.id(), rect, uv, Color32::WHITE);
    }

    /// The whole grid at `scale`; returns the character clicked, and shows the hovered one.
    pub fn show(&self, ui: &mut egui::Ui, scale: f32) -> Option<u8> {
        let cell = self.glyph * scale;
        let (grid, resp) = ui.allocate_exact_size(cell * 16.0, Sense::click());
        ui.painter().image(
            self.tex.id(),
            grid,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        let code_at = |p: Pos2| {
            let rel = p - grid.min;
            ((rel.y / cell.y).max(0.0) as usize * 16 + (rel.x / cell.x).max(0.0) as usize).min(255)
                as u8
        };
        if let Some(p) = resp.hover_pos() {
            let code = code_at(p);
            let (cx, cy) = (f32::from(code % 16), f32::from(code / 16));
            let r = Rect::from_min_size(grid.min + Vec2::new(cx * cell.x, cy * cell.y), cell);
            ui.painter().rect_stroke(
                r,
                0.0,
                egui::Stroke::new(1.0, Color32::YELLOW),
                egui::StrokeKind::Inside,
            );
            ui.label(format!("Character {code}"));
        }
        match (resp.clicked(), resp.interact_pointer_pos()) {
            (true, Some(p)) => Some(code_at(p)),
            _ => None,
        }
    }
}
