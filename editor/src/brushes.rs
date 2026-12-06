//! The freehand brush modes. Each takes a line from one mouse sample to the next and applies the
//! brush along it (Bresenham), over a square footprint of `brush_size` cells.

use crate::{Editor, Ext};
use libtextmode::palette::Rgb;

/// Cells on the line between two points, both ends included. Matches the legacy float error term.
pub fn line(mut x0: i64, mut y0: i64, x1: i64, y1: i64, skip_first: bool) -> Vec<(i64, i64)> {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = (y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = (if dx > dy { dx } else { -dy }) as f64 / 2.0;
    let mut coords = Vec::new();
    loop {
        coords.push((x0, y0));
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = err;
        if e2 > -(dx as f64) {
            err -= dy as f64;
            x0 += sx;
        }
        if e2 < dy as f64 {
            err += dx as f64;
            y0 += sy;
        }
    }
    if skip_first && coords.len() > 1 {
        coords.remove(0);
    }
    coords
}

fn color_matches(
    val: u8,
    idx: Option<u32>,
    rgb: Option<Rgb>,
    from: u8,
    from_idx: Option<u32>,
    from_rgb: Option<Rgb>,
) -> bool {
    if from_idx.is_some() {
        return idx == from_idx;
    }
    if let Some(f) = from_rgb {
        return rgb == Some(f);
    }
    val == from
}

impl Editor {
    /// Offsets covered by the brush around a point, in the legacy iteration order (x outer).
    fn footprint(&self) -> Vec<(i64, i64)> {
        let start = -self.brush_size.div_euclid(2);
        let mut v = Vec::new();
        for x in start..start + self.brush_size {
            for y in start..start + self.brush_size {
                v.push((x, y));
            }
        }
        v
    }

    pub fn half_block_line(
        &mut self,
        sx: i64,
        sy: i64,
        dx: i64,
        dy: i64,
        col: u8,
        skip_first: bool,
        col_rgb: Option<Rgb>,
        col_idx: Option<u32>,
    ) {
        let offs = self.footprint();
        for (cx, cy) in line(sx, sy, dx, dy, skip_first) {
            for &(ox, oy) in &offs {
                self.set_half_block(cx + ox, cy + oy, col, col_rgb, col_idx);
            }
        }
    }

    pub fn custom_block_line(
        &mut self,
        sx: i64,
        sy: i64,
        dx: i64,
        dy: i64,
        fg: u8,
        bg: u8,
        skip_first: bool,
        ext: Ext,
    ) {
        let offs = self.footprint();
        let code = self.custom_block_index;
        for (cx, cy) in line(sx, sy, dx, dy, skip_first) {
            for &(ox, oy) in &offs {
                self.change_data(cx + ox, cy + oy, code, fg, bg, None, true, ext);
            }
        }
    }

    pub fn shading_block(&mut self, x: i64, y: i64, fg: u8, bg: u8, reduce: bool, ext: Ext) {
        let Some(block) = self.at(x, y) else { return };
        let set = |ed: &mut Editor, code: u8| ed.change_data(x, y, code, fg, bg, None, true, ext);
        if reduce {
            match block.code {
                176 => set(self, 32),
                177 => set(self, 176),
                178 => set(self, 177),
                219 if block.fg == fg => set(self, 178),
                _ => {}
            }
        } else {
            match block.code {
                219 => {
                    if block.fg != fg {
                        set(self, 176);
                    }
                }
                178 => set(self, 219),
                177 => set(self, 178),
                176 => set(self, 177),
                _ => set(self, 176),
            }
        }
    }

    pub fn shading_block_line(
        &mut self,
        sx: i64,
        sy: i64,
        dx: i64,
        dy: i64,
        fg: u8,
        bg: u8,
        reduce: bool,
        skip_first: bool,
        ext: Ext,
    ) {
        let offs = self.footprint();
        for (cx, cy) in line(sx, sy, dx, dy, skip_first) {
            for &(ox, oy) in &offs {
                self.shading_block(cx + ox, cy + oy, fg, bg, reduce, ext);
            }
        }
    }

    pub fn clear_block_line(&mut self, sx: i64, sy: i64, dx: i64, dy: i64, skip_first: bool) {
        let offs = self.footprint();
        for (cx, cy) in line(sx, sy, dx, dy, skip_first) {
            for &(ox, oy) in &offs {
                self.change_data(cx + ox, cy + oy, 32, 7, 0, None, true, Ext::NONE);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn replace_block(
        &mut self,
        bx: i64,
        by: i64,
        to: u8,
        from: u8,
        to_rgb: Option<Rgb>,
        to_idx: Option<u32>,
        from_rgb: Option<Rgb>,
        from_idx: Option<u32>,
    ) {
        let Some(block) = self.at(bx, by) else { return };
        let fg_match = color_matches(
            block.fg,
            block.fg_idx,
            block.fg_rgb,
            from,
            from_idx,
            from_rgb,
        );
        let bg_match = color_matches(
            block.bg,
            block.bg_idx,
            block.bg_rgb,
            from,
            from_idx,
            from_rgb,
        );
        if !fg_match && !bg_match {
            return;
        }
        let ext = Ext {
            fg_rgb: if fg_match { to_rgb } else { block.fg_rgb },
            fg_idx: if fg_match { to_idx } else { block.fg_idx },
            bg_rgb: if bg_match { to_rgb } else { block.bg_rgb },
            bg_idx: if bg_match { to_idx } else { block.bg_idx },
        };
        self.change_data(
            bx,
            by,
            block.code,
            if fg_match { to } else { block.fg },
            if bg_match { to } else { block.bg },
            None,
            true,
            ext,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn replace_color_line(
        &mut self,
        sx: i64,
        sy: i64,
        dx: i64,
        dy: i64,
        to: u8,
        from: u8,
        skip_first: bool,
        to_rgb: Option<Rgb>,
        to_idx: Option<u32>,
        from_rgb: Option<Rgb>,
        from_idx: Option<u32>,
    ) {
        let offs = self.footprint();
        for (cx, cy) in line(sx, sy, dx, dy, skip_first) {
            for &(ox, oy) in &offs {
                self.replace_block(
                    cx + ox,
                    cy + oy,
                    to,
                    from,
                    to_rgb,
                    to_idx,
                    from_rgb,
                    from_idx,
                );
            }
        }
    }

    pub fn blink_line(
        &mut self,
        sx: i64,
        sy: i64,
        dx: i64,
        dy: i64,
        unblink: bool,
        skip_first: bool,
    ) {
        let offs = self.footprint();
        for (cx, cy) in line(sx, sy, dx, dy, skip_first) {
            for &(ox, oy) in &offs {
                let (x, y) = (cx + ox, cy + oy);
                let Some(b) = self.at(x, y) else { continue };
                let flips = if unblink { b.bg >= 8 } else { b.bg < 8 };
                if flips && b.code != 0 && b.code != 32 && b.code != 255 {
                    let bg = if unblink { b.bg - 8 } else { b.bg + 8 };
                    self.change_data(x, y, b.code, b.fg, bg, None, true, Ext::of(&b));
                }
            }
        }
    }

    /// Recolour cells without changing their characters. `None` leaves that side alone.
    #[allow(clippy::too_many_arguments)]
    pub fn colorize_line(
        &mut self,
        sx: i64,
        sy: i64,
        dx: i64,
        dy: i64,
        fg: Option<u8>,
        bg: Option<u8>,
        skip_first: bool,
        fg_rgb: Option<Rgb>,
        bg_rgb: Option<Rgb>,
        fg_idx: Option<u32>,
        bg_idx: Option<u32>,
    ) {
        let coords = line(sx, sy, dx, dy, skip_first);
        // Footprint cells are the outer loop here, unlike the other modes.
        for (ox, oy) in self.footprint() {
            for &(cx, cy) in &coords {
                let (x, y) = (cx + ox, cy + oy);
                let Some(b) = self.at(x, y) else { continue };
                let ext = Ext {
                    fg_rgb: if fg.is_some() { fg_rgb } else { b.fg_rgb },
                    bg_rgb: if bg.is_some() { bg_rgb } else { b.bg_rgb },
                    fg_idx: if fg.is_some() { fg_idx } else { b.fg_idx },
                    bg_idx: if bg.is_some() { bg_idx } else { b.bg_idx },
                };
                self.change_data(
                    x,
                    y,
                    b.code,
                    fg.unwrap_or(b.fg),
                    bg.unwrap_or(b.bg),
                    None,
                    true,
                    ext,
                );
            }
        }
    }
}

/// The single-cell-wide variants used by the line, rectangle and ellipse tools (no brush size).
impl Editor {
    pub fn single_half_block_line(
        &mut self,
        sx: i64,
        sy: i64,
        dx: i64,
        dy: i64,
        col: u8,
        skip_first: bool,
        col_rgb: Option<Rgb>,
        col_idx: Option<u32>,
    ) {
        for (x, y) in line(sx, sy, dx, dy, skip_first) {
            self.set_half_block(x, y, col, col_rgb, col_idx);
        }
    }

    pub fn single_custom_block_line(
        &mut self,
        sx: i64,
        sy: i64,
        dx: i64,
        dy: i64,
        fg: u8,
        bg: u8,
        skip_first: bool,
        ext: Ext,
    ) {
        let code = self.custom_block_index;
        for (x, y) in line(sx, sy, dx, dy, skip_first) {
            self.change_data(x, y, code, fg, bg, None, true, ext);
        }
    }

    pub fn single_shading_block_line(
        &mut self,
        sx: i64,
        sy: i64,
        dx: i64,
        dy: i64,
        fg: u8,
        bg: u8,
        reduce: bool,
        skip_first: bool,
        ext: Ext,
    ) {
        for (x, y) in line(sx, sy, dx, dy, skip_first) {
            self.shading_block(x, y, fg, bg, reduce, ext);
        }
    }

    pub fn single_clear_block_line(
        &mut self,
        sx: i64,
        sy: i64,
        dx: i64,
        dy: i64,
        skip_first: bool,
    ) {
        for (x, y) in line(sx, sy, dx, dy, skip_first) {
            self.change_data(x, y, 32, 7, 0, None, true, Ext::NONE);
        }
    }

    pub fn single_replace_color_line(
        &mut self,
        sx: i64,
        sy: i64,
        dx: i64,
        dy: i64,
        to: u8,
        from: u8,
        skip_first: bool,
        to_rgb: Option<Rgb>,
        to_idx: Option<u32>,
        from_rgb: Option<Rgb>,
        from_idx: Option<u32>,
    ) {
        for (x, y) in line(sx, sy, dx, dy, skip_first) {
            self.replace_block(x, y, to, from, to_rgb, to_idx, from_rgb, from_idx);
        }
    }

    pub fn single_blink_line(
        &mut self,
        sx: i64,
        sy: i64,
        dx: i64,
        dy: i64,
        unblink: bool,
        skip_first: bool,
    ) {
        for (x, y) in line(sx, sy, dx, dy, skip_first) {
            let Some(b) = self.at(x, y) else { continue };
            let flips = if unblink { b.bg >= 8 } else { b.bg < 8 };
            if flips && b.code != 0 && b.code != 32 && b.code != 255 {
                let bg = if unblink { b.bg - 8 } else { b.bg + 8 };
                self.change_data(x, y, b.code, b.fg, bg, None, true, Ext::of(&b));
            }
        }
    }

    pub fn single_colorize_line(
        &mut self,
        sx: i64,
        sy: i64,
        dx: i64,
        dy: i64,
        fg: Option<u8>,
        bg: Option<u8>,
        skip_first: bool,
        fg_rgb: Option<Rgb>,
        bg_rgb: Option<Rgb>,
        fg_idx: Option<u32>,
        bg_idx: Option<u32>,
    ) {
        for (x, y) in line(sx, sy, dx, dy, skip_first) {
            let Some(b) = self.at(x, y) else { continue };
            let ext = Ext {
                fg_rgb: if fg.is_some() { fg_rgb } else { b.fg_rgb },
                bg_rgb: if bg.is_some() { bg_rgb } else { b.bg_rgb },
                fg_idx: if fg.is_some() { fg_idx } else { b.fg_idx },
                bg_idx: if bg.is_some() { bg_idx } else { b.bg_idx },
            };
            self.change_data(
                x,
                y,
                b.code,
                fg.unwrap_or(b.fg),
                bg.unwrap_or(b.bg),
                None,
                true,
                ext,
            );
        }
    }
}
