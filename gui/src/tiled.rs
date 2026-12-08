//! An image stored as a grid of tiles: GPUs limit a texture's size (8192 on many), and a tall or
//! wide ANSI easily exceeds that.

use eframe::egui::{self, Color32, Pos2, Rect, TextureHandle, TextureOptions, Vec2};
use libtextmode::png::Image;

/// Largest tile edge in pixels; the GPU's own limit may be lower.
const STRIP: usize = 4096;

#[derive(Default)]
pub struct Tiled {
    /// Row-major grid of tiles, `across` per row.
    tiles: Vec<TextureHandle>,
    across: usize,
    tile: usize,
    width: usize,
    height: usize,
}

impl Tiled {
    pub fn set(&mut self, ctx: &egui::Context, name: &str, img: &Image, opts: TextureOptions) {
        self.width = img.width;
        self.height = img.height;
        self.tile = ctx.input(|i| i.max_texture_side).clamp(256, STRIP);
        self.across = img.width.div_ceil(self.tile).max(1);
        let down = img.height.div_ceil(self.tile).max(1);
        self.tiles.truncate(self.across * down);
        for ty in 0..down {
            for tx in 0..self.across {
                let (x0, y0) = (tx * self.tile, ty * self.tile);
                let (w, h) = (
                    self.tile.min(img.width - x0),
                    self.tile.min(img.height - y0),
                );
                let mut rgba = Vec::with_capacity(w * h * 4);
                for y in y0..y0 + h {
                    let start = (y * img.width + x0) * 4;
                    rgba.extend_from_slice(&img.rgba[start..start + w * 4]);
                }
                let ci = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
                let i = ty * self.across + tx;
                match self.tiles.get_mut(i) {
                    Some(t) => t.set(ci, opts),
                    None => self
                        .tiles
                        .push(ctx.load_texture(format!("{name}{i}"), ci, opts)),
                }
            }
        }
    }

    pub fn size(&self) -> Vec2 {
        Vec2::new(self.width as f32, self.height as f32)
    }

    /// Draw the whole image stretched over `rect`.
    pub fn paint(&self, painter: &egui::Painter, rect: Rect) {
        if self.height == 0 || self.width == 0 {
            return;
        }
        let (sx, sy) = (
            rect.width() / self.width as f32,
            rect.height() / self.height as f32,
        );
        for (i, t) in self.tiles.iter().enumerate() {
            let (x0, y0) = ((i % self.across) * self.tile, (i / self.across) * self.tile);
            let (w, h) = (
                self.tile.min(self.width - x0),
                self.tile.min(self.height - y0),
            );
            let dst = Rect::from_min_max(
                Pos2::new(rect.left() + x0 as f32 * sx, rect.top() + y0 as f32 * sy),
                Pos2::new(
                    rect.left() + (x0 + w) as f32 * sx,
                    rect.top() + (y0 + h) as f32 * sy,
                ),
            );
            painter.image(
                t.id(),
                dst,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_images_are_split_into_a_grid() {
        let ctx = egui::Context::default();
        let img = Image {
            width: 9000,
            height: 4100,
            rgba: vec![255; 9000 * 4100 * 4],
        };
        let mut t = Tiled::default();
        t.set(&ctx, "t", &img, TextureOptions::NEAREST);
        // the headless context allows 2048-pixel textures
        assert_eq!((t.across, t.tiles.len()), (5, 15));
        assert_eq!(t.size(), Vec2::new(9000.0, 4100.0));
    }
}
