//! The shape tools: line, rectangles, ellipses and flood fill. Each acts when the mouse button is
//! released (the live preview belongs to the UI), using the current drawing mode and colours.

use crate::{Editor, Ext};
use libtextmode::palette::Rgb;

/// What the brush-style tools paint with (the toolbar's mode selector).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    HalfBlock,
    CustomBlock,
    ShadingBlock,
    ReplaceColor,
    Blink,
    Colorize,
}

/// The attribute currently selected in the palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colors {
    pub fg: u8,
    pub bg: u8,
    pub fg_rgb: Option<Rgb>,
    pub bg_rgb: Option<Rgb>,
    pub fg_idx: Option<u32>,
    pub bg_idx: Option<u32>,
}

impl Default for Colors {
    fn default() -> Colors {
        Colors {
            fg: 7,
            bg: 0,
            fg_rgb: None,
            bg_rgb: None,
            fg_idx: None,
            bg_idx: None,
        }
    }
}

/// A mouse position: cell column and row, plus the half-row (two per cell) used by half-block mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pt {
    pub x: i64,
    pub y: i64,
    pub half_y: i64,
}

/// How a stroke was made: which button, and whether Shift (erase) was held.
#[derive(Debug, Clone, Copy)]
pub struct Press {
    pub left: bool,
    pub shift: bool,
}

/// A rectangle of a shape preview: columns and rows, except that rows are half rows in
/// half-block mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PreviewRect {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

/// The rubber band a shape tool shows while the pointer is dragged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapePreview {
    /// Rows count half rows (the half-block drawing mode).
    pub half_block: bool,
    /// Palette index to draw it in (black when erasing).
    pub color: u8,
    pub rects: Vec<PreviewRect>,
}

impl Editor {
    pub(crate) fn is_shape_tool(&self) -> bool {
        use crate::Tool;
        matches!(
            self.tool,
            Some(
                Tool::Line
                    | Tool::RectangleOutline
                    | Tool::RectangleFilled
                    | Tool::EllipseOutline
                    | Tool::EllipseFilled
            )
        )
    }

    /// What the active shape tool is previewing, if a stroke is in progress and has moved. Like
    /// the legacy overlay it is only refreshed when the pointer enters another cell.
    pub fn shape_preview(&self) -> Option<ShapePreview> {
        self.preview.clone().filter(|_| self.mouse.started)
    }

    pub(crate) fn compute_preview(&self, end: Pt) -> Option<ShapePreview> {
        use crate::Tool;
        let (sx, sy, dx, dy) = self.plane(self.mouse.start, end);
        let r = |x, y, w, h| PreviewRect { x, y, w, h };
        let (lx, hx, ly, hy) = (sx.min(dx), sx.max(dx), sy.min(dy), sy.max(dy));
        let mut rects = Vec::new();
        match self.tool? {
            Tool::Line => {
                for (x, y) in crate::brushes::line(sx, sy, dx, dy, false) {
                    rects.push(r(x, y, 1, 1));
                }
            }
            Tool::RectangleFilled => rects.push(r(lx, ly, hx - lx + 1, hy - ly + 1)),
            Tool::RectangleOutline => {
                rects.push(r(lx, ly, hx - lx, 1));
                if hy > ly {
                    rects.push(r(lx, hy, hx - lx, 1));
                    rects.push(r(lx, ly, 1, hy - ly));
                    rects.push(r(hx, ly, 1, hy - ly + 1));
                }
            }
            Tool::EllipseOutline => {
                for (x, y) in ellipse_coords(sx, sy, dx, dy) {
                    rects.push(r(x, y, 1, 1));
                }
            }
            Tool::EllipseFilled => {
                for pair in ellipse_coords(sx, sy, dx, dy).chunks(2) {
                    let (a, b) = (pair[0], pair[1]);
                    rects.push(r(a.0.min(b.0), a.1, (b.0 - a.0).abs(), 1));
                }
            }
            _ => return None,
        }
        rects.retain(|q| q.w > 0 && q.h > 0);
        if rects.is_empty() {
            return None;
        }
        rects.sort();
        let color = if self.shape_clear {
            0
        } else if self.mouse.button == crate::Button::Left {
            self.colors.fg
        } else {
            self.colors.bg
        };
        Some(ShapePreview {
            half_block: self.mode == Mode::HalfBlock,
            color,
            rects,
        })
    }

    /// One line segment in the current mode and colours, exactly as the shape tools apply it.
    /// In half-block mode the coordinates are half rows; otherwise cell rows.
    fn segment(&mut self, p: Press, sx: i64, sy: i64, dx: i64, dy: i64) {
        let c = self.colors;
        let ext = Ext {
            fg_rgb: c.fg_rgb,
            bg_rgb: c.bg_rgb,
            fg_idx: c.fg_idx,
            bg_idx: c.bg_idx,
        };
        if self.mode == Mode::HalfBlock {
            if p.shift {
                self.single_half_block_line(sx, sy, dx, dy, 0, false, None, None);
            } else if p.left {
                self.single_half_block_line(sx, sy, dx, dy, c.fg, false, c.fg_rgb, c.fg_idx);
            } else {
                self.single_half_block_line(sx, sy, dx, dy, c.bg, false, c.bg_rgb, c.bg_idx);
            }
        } else if p.shift {
            self.single_clear_block_line(sx, sy, dx, dy, false);
        } else {
            match self.mode {
                Mode::CustomBlock => {
                    self.single_custom_block_line(sx, sy, dx, dy, c.fg, c.bg, false, ext)
                }
                Mode::ShadingBlock => {
                    self.single_shading_block_line(sx, sy, dx, dy, c.fg, c.bg, !p.left, false, ext)
                }
                Mode::ReplaceColor => self.single_replace_color_line(
                    sx, sy, dx, dy, c.fg, c.bg, false, c.fg_rgb, c.fg_idx, c.bg_rgb, c.bg_idx,
                ),
                Mode::Blink => self.single_blink_line(sx, sy, dx, dy, !p.left, false),
                Mode::Colorize => {
                    let (cf, cb) = (self.colorize_fg, self.colorize_bg);
                    self.single_colorize_line(
                        sx,
                        sy,
                        dx,
                        dy,
                        cf.then_some(c.fg),
                        cb.then_some(c.bg),
                        false,
                        cf.then_some(c.fg_rgb).flatten(),
                        cb.then_some(c.bg_rgb).flatten(),
                        cf.then_some(c.fg_idx).flatten(),
                        cb.then_some(c.bg_idx).flatten(),
                    );
                }
                Mode::HalfBlock => {}
            }
        }
    }

    /// Mouse coordinates for the current mode.
    fn plane(&self, a: Pt, b: Pt) -> (i64, i64, i64, i64) {
        if self.mode == Mode::HalfBlock {
            (a.x, a.half_y, b.x, b.half_y)
        } else {
            (a.x, a.y, b.x, b.y)
        }
    }

    /// Line tool, on mouse-up. Unlike the other shapes, an erase in a non-half-block mode uses the
    /// brush-sized clear.
    pub fn tool_line(&mut self, start: Pt, end: Pt, p: Press) {
        self.start_undo();
        let (sx, sy, dx, dy) = self.plane(start, end);
        if p.shift && self.mode != Mode::HalfBlock {
            self.clear_block_line(sx, sy, dx, dy, false);
        } else {
            self.segment(p, sx, sy, dx, dy);
        }
    }

    pub fn tool_rectangle_filled(&mut self, start: Pt, end: Pt, p: Press) {
        self.start_undo();
        let (sx, sy, dx, dy) = self.plane(start, end);
        let (sx, dx) = (sx.min(dx), sx.max(dx));
        let (sy, dy) = (sy.min(dy), sy.max(dy));
        for y in sy..=dy {
            self.segment(p, sx, y, dx, y);
        }
    }

    pub fn tool_rectangle_outline(&mut self, start: Pt, end: Pt, p: Press) {
        self.start_undo();
        let (sx, sy, dx, dy) = self.plane(start, end);
        let (sx, dx) = (sx.min(dx), sx.max(dx));
        let (sy, dy) = (sy.min(dy), sy.max(dy));
        self.segment(p, sx, sy, dx, sy);
        if dy > sy {
            self.segment(p, sx, dy, dx, dy);
            if dy > sy + 1 {
                self.segment(p, sx, sy + 1, sx, dy - 1);
                self.segment(p, dx, sy + 1, dx, dy - 1);
            }
        }
    }

    pub fn tool_ellipse_outline(&mut self, start: Pt, end: Pt, p: Press) {
        self.start_undo();
        let (sx, sy, dx, dy) = self.plane(start, end);
        for (x, y) in ellipse_coords(sx, sy, dx, dy) {
            self.segment(p, x, y, x, y);
        }
    }

    pub fn tool_ellipse_filled(&mut self, start: Pt, end: Pt, p: Press) {
        self.start_undo();
        let (sx, sy, dx, dy) = self.plane(start, end);
        let coords = ellipse_coords(sx, sy, dx, dy);
        for pair in coords.chunks(2) {
            self.segment(p, pair[0].0 - 1, pair[0].1, pair[1].0, pair[1].1);
        }
    }

    /// Flood fill from a half-block pixel. Returns `false` (and does nothing) when connected to a
    /// server and `confirmed` is not set: the caller should ask the user first.
    pub fn tool_fill(&mut self, at: Pt, p: Press, confirmed: bool) -> bool {
        let (col, col_rgb, col_idx) = if p.shift {
            (0, None, None)
        } else if p.left {
            (self.colors.fg, self.colors.fg_rgb, self.colors.fg_idx)
        } else {
            (self.colors.bg, self.colors.bg_rgb, self.colors.bg_idx)
        };
        self.fill(at.x, at.half_y, col, col_rgb, col_idx, confirmed)
    }

    fn fill(
        &mut self,
        x: i64,
        y: i64,
        col: u8,
        col_rgb: Option<Rgb>,
        col_idx: Option<u32>,
        confirmed: bool,
    ) -> bool {
        let block = self.get_half_block(x, y);
        if !block.is_blocky {
            return true;
        }
        let target = if block.is_top {
            block.upper
        } else {
            block.lower
        };
        let same = |a: u8, a_rgb: Option<Rgb>, b: u8, b_rgb: Option<Rgb>| {
            if a_rgb.is_some() || b_rgb.is_some() {
                matches!((a_rgb, b_rgb), (Some(p), Some(q)) if p == q)
            } else {
                a == b
            }
        };
        if same(target.color, target.rgb, col, col_rgb) {
            return true;
        }
        if self.collaborating && !confirmed {
            return false;
        }
        self.start_undo();
        let (columns, rows) = (self.doc.columns as i64, self.doc.rows as i64);
        // (to, from)
        let mut queue = vec![((x, y), (x, y))];
        while let Some(((tx, ty), (fx, fy))) = queue.pop() {
            let b = self.get_half_block(tx, ty);
            let ext = |p: crate::halfblock::Pix| Ext {
                fg_rgb: col_rgb,
                fg_idx: col_idx,
                bg_rgb: p.rgb,
                bg_idx: p.idx,
            };
            let pix = if b.is_top { b.upper } else { b.lower };
            if b.is_blocky && same(pix.color, pix.rgb, target.color, target.rgb) {
                self.set_half_block(tx, ty, col, col_rgb, col_idx);
                if tx > 0 {
                    queue.push(((tx - 1, ty), (tx, ty)));
                }
                if ty > 0 {
                    queue.push(((tx, ty - 1), (tx, ty)));
                }
                if tx < columns - 1 {
                    queue.push(((tx + 1, ty), (tx, ty)));
                }
                if ty < rows * 2 - 1 {
                    queue.push(((tx, ty + 1), (tx, ty)));
                }
            } else if b.is_vertically_blocky {
                let l = same(b.left.color, b.left.rgb, target.color, target.rgb);
                let r = same(b.right.color, b.right.rgb, target.color, target.rgb);
                let put_left = |ed: &mut Editor| {
                    ed.change_data(
                        tx,
                        b.text_y,
                        221,
                        col,
                        b.right.color,
                        None,
                        true,
                        ext(b.right),
                    )
                };
                let put_right = |ed: &mut Editor| {
                    ed.change_data(
                        tx,
                        b.text_y,
                        222,
                        col,
                        b.left.color,
                        None,
                        true,
                        ext(b.left),
                    )
                };
                // Same order as the legacy tool; neighbours above/below win over left/right.
                if fy == ty - 1 && l {
                    put_left(self);
                } else if (fy == ty - 1 && r) || (fy == ty + 1 && r) {
                    put_right(self);
                } else if (fy == ty + 1 && l) || (fx == tx - 1 && l) {
                    put_left(self);
                } else if fx == tx + 1 && r {
                    put_right(self);
                }
            }
        }
        true
    }
}

fn ellipse_outline(sx: i64, sy: i64, width: i64, height: i64) -> Vec<(i64, i64)> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let (a2, b2) = (width * width, height * height);
    let (fa2, fb2) = (4 * a2, 4 * b2);
    let mut coords = Vec::new();
    let (mut px, mut py, mut sigma) = (0, height, 2 * b2 + a2 * (1 - 2 * height));
    while b2 * px <= a2 * py {
        coords.extend([
            (sx + px, sy + py),
            (sx - px, sy + py),
            (sx + px, sy - py),
            (sx - px, sy - py),
        ]);
        if sigma >= 0 {
            sigma += fa2 * (1 - py);
            py -= 1;
        }
        sigma += b2 * (4 * px + 6);
        px += 1;
    }
    let (mut px, mut py, mut sigma) = (width, 0, 2 * a2 + b2 * (1 - 2 * width));
    while a2 * py <= b2 * px {
        coords.extend([
            (sx + px, sy + py),
            (sx - px, sy + py),
            (sx + px, sy - py),
            (sx - px, sy - py),
        ]);
        if sigma >= 0 {
            sigma += fb2 * (1 - px);
            px -= 1;
        }
        sigma += a2 * (4 * py + 6);
        py += 1;
    }
    coords
}

/// Ellipse cells for a bounding corner pair, as the legacy tool computes them (radius = distance
/// from the first click, centred on it).
fn ellipse_coords(sx: i64, sy: i64, dx: i64, dy: i64) -> Vec<(i64, i64)> {
    let (rx, ry) = ((dx - sx).abs(), (dy - sy).abs());
    let ox = if sx < dx {
        sx + (sx - dx)
    } else {
        sx + (dx - sx)
    };
    let oy = if sy < dy {
        sy + (sy - dy)
    } else {
        sy + (dy - sy)
    };
    ellipse_outline(ox + rx, oy + ry, rx, ry)
}
