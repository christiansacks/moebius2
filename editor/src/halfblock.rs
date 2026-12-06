//! Half-block painting: each text cell is two vertically stacked pixels (upper and lower half),
//! drawn with the ▀ ▄ █ characters.

use crate::{Editor, Ext};
use libtextmode::palette::Rgb;

/// What a cell looks like when read as half-block pixels.
#[derive(Debug, Clone, Copy)]
pub struct HalfBlock {
    pub x: i64,
    pub text_y: i64,
    pub is_top: bool,
    pub is_blocky: bool,
    pub is_vertically_blocky: bool,
    pub upper: Pix,
    pub lower: Pix,
    pub left: Pix,
    pub right: Pix,
    pub bg: Pix,
}

/// A colour with its optional 256-colour index and RGB.
#[derive(Debug, Clone, Copy, Default)]
pub struct Pix {
    pub color: u8,
    pub rgb: Option<Rgb>,
    pub idx: Option<u32>,
}

fn same_color(a: u8, a_rgb: Option<Rgb>, b: u8, b_rgb: Option<Rgb>) -> bool {
    if a_rgb.is_some() || b_rgb.is_some() {
        matches!((a_rgb, b_rgb), (Some(x), Some(y)) if x == y)
    } else {
        a == b
    }
}

impl Editor {
    pub fn get_half_block(&self, x: i64, y: i64) -> HalfBlock {
        let text_y = y.div_euclid(2);
        let is_top = y.rem_euclid(2) == 0;
        let block = self.doc.data[self.doc.columns * text_y as usize + x as usize];
        let fgp = Pix {
            color: block.fg,
            rgb: block.fg_rgb,
            idx: block.fg_idx,
        };
        let bgp = Pix {
            color: block.bg,
            rgb: block.bg_rgb,
            idx: block.bg_idx,
        };
        let (mut upper, mut lower) = (Pix::default(), Pix::default());
        let (mut left, mut right) = (Pix::default(), Pix::default());
        let (mut is_blocky, mut is_vertically_blocky) = (false, false);
        match block.code {
            0 | 32 | 255 => {
                upper = bgp;
                lower = bgp;
                is_blocky = true;
            }
            220 => {
                upper = bgp;
                lower = fgp;
                is_blocky = true;
            }
            223 => {
                upper = fgp;
                lower = bgp;
                is_blocky = true;
            }
            219 => {
                upper = fgp;
                lower = fgp;
                is_blocky = true;
            }
            221 => {
                left = fgp;
                right = bgp;
                is_vertically_blocky = true;
            }
            222 => {
                left = bgp;
                right = fgp;
                is_vertically_blocky = true;
            }
            _ => {
                if block.fg == block.bg {
                    is_blocky = true;
                    upper = fgp;
                    lower = fgp;
                }
            }
        }
        HalfBlock {
            x,
            text_y,
            is_top,
            is_blocky,
            is_vertically_blocky,
            upper,
            lower,
            left,
            right,
            bg: bgp,
        }
    }

    /// Paint one half-block pixel. `y` counts half rows (two per text row).
    pub fn set_half_block(
        &mut self,
        x: i64,
        y: i64,
        col: u8,
        col_rgb: Option<Rgb>,
        col_idx: Option<u32>,
    ) {
        if x < 0 || y < 0 || x >= self.doc.columns as i64 || y >= self.doc.rows as i64 * 2 {
            return;
        }
        let b = self.get_half_block(x, y);
        let new = Ext {
            fg_rgb: col_rgb,
            fg_idx: col_idx,
            bg_rgb: None,
            bg_idx: None,
        };
        let with_bg = |p: Pix| Ext {
            fg_rgb: col_rgb,
            fg_idx: col_idx,
            bg_rgb: p.rgb,
            bg_idx: p.idx,
        };
        if b.is_blocky {
            let hit = if b.is_top {
                same_color(col, col_rgb, b.lower.color, b.lower.rgb)
            } else {
                same_color(col, col_rgb, b.upper.color, b.upper.rgb)
            };
            if hit {
                self.change_data(x, b.text_y, 219, col, 0, None, true, new);
            } else if b.is_top {
                self.change_data(
                    x,
                    b.text_y,
                    223,
                    col,
                    b.lower.color,
                    None,
                    true,
                    with_bg(b.lower),
                );
            } else {
                self.change_data(
                    x,
                    b.text_y,
                    220,
                    col,
                    b.upper.color,
                    None,
                    true,
                    with_bg(b.upper),
                );
            }
        } else if b.is_top {
            self.change_data(x, b.text_y, 223, col, b.bg.color, None, true, with_bg(b.bg));
        } else {
            self.change_data(x, b.text_y, 220, col, b.bg.color, None, true, with_bg(b.bg));
        }
        self.optimize_block(b.x, b.text_y);
    }

    /// Rewrite a cell into its simplest equivalent (e.g. black-on-black becomes a space).
    pub fn optimize_block(&mut self, x: i64, y: i64) {
        let Some(block) = self.at(x, y) else { return };
        if block.fg_rgb.is_some() || block.bg_rgb.is_some() {
            return;
        }
        let swap = |ed: &mut Editor| match block.code {
            220 => ed.change_data(x, y, 223, block.bg, block.fg, None, true, Ext::NONE),
            223 => ed.change_data(x, y, 220, block.bg, block.fg, None, true, Ext::NONE),
            _ => {}
        };
        if block.fg == 0 {
            if block.bg == 0 || block.code == 219 {
                self.change_data(x, y, 32, 7, 0, None, true, Ext::NONE);
            } else {
                swap(self);
            }
        } else if block.fg < 8 && block.bg >= 8 {
            // Faithful to the legacy editor, which passes the text row where a half row is expected.
            let hb = self.get_half_block(x, y);
            if hb.is_blocky {
                swap(self);
            } else if hb.is_vertically_blocky {
                match block.code {
                    221 => self.change_data(x, y, 222, block.bg, block.fg, None, true, Ext::NONE),
                    222 => self.change_data(x, y, 221, block.bg, block.fg, None, true, Ext::NONE),
                    _ => {}
                }
            }
        }
    }
}
