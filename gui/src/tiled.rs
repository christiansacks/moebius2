//! An image stored as horizontal strips: GPUs limit a texture's height (8192 on many), and a tall
//! ANSI or a zoomed-in document easily exceeds that.

use eframe::egui::{self, Color32, Pos2, Rect, TextureHandle, TextureOptions, Vec2};
use libtextmode::png::Image;

/// Strip height in pixels; well below every common texture limit.
const STRIP: usize = 4096;

#[derive(Default)]
pub struct Tiled {
    strips: Vec<TextureHandle>,
    width: usize,
    height: usize,
}

impl Tiled {
    pub fn set(&mut self, ctx: &egui::Context, name: &str, img: &Image, opts: TextureOptions) {
        self.width = img.width;
        self.height = img.height;
        let count = img.height.div_ceil(STRIP).max(1);
        self.strips.truncate(count);
        for i in 0..count {
            let y0 = i * STRIP;
            let h = STRIP.min(img.height - y0);
            let rgba = &img.rgba[y0 * img.width * 4..(y0 + h) * img.width * 4];
            let ci = egui::ColorImage::from_rgba_unmultiplied([img.width, h], rgba);
            match self.strips.get_mut(i) {
                Some(t) => t.set(ci, opts),
                None => self
                    .strips
                    .push(ctx.load_texture(format!("{name}{i}"), ci, opts)),
            }
        }
    }

    pub fn size(&self) -> Vec2 {
        Vec2::new(self.width as f32, self.height as f32)
    }

    /// Draw the whole image stretched over `rect`.
    pub fn paint(&self, painter: &egui::Painter, rect: Rect) {
        if self.height == 0 {
            return;
        }
        for (i, t) in self.strips.iter().enumerate() {
            let y0 = i * STRIP;
            let h = STRIP.min(self.height - y0);
            let top = rect.top() + rect.height() * y0 as f32 / self.height as f32;
            let bottom = rect.top() + rect.height() * (y0 + h) as f32 / self.height as f32;
            let dst =
                Rect::from_min_max(Pos2::new(rect.left(), top), Pos2::new(rect.right(), bottom));
            painter.image(
                t.id(),
                dst,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    }
}
