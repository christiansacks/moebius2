//! Pointer handling: turns pixel positions into cells and half-rows, tracks the stroke the way the
//! legacy `mouse.js` does (down / draw / to / up, the "same as last" filter), and routes each event
//! to the active tool. Also holds the Brush, Shifter and Sample tools, which are pure pointer tools.

use crate::cursor::CursorMode;
use crate::tools::{Press, Pt};
use crate::{Editor, Ext, Mode, Tool};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    None,
    Left,
    Right,
}

/// Where the canvas sits on screen. `left`/`top` are the canvas origin in pointer coordinates,
/// `font_*` the glyph size in pixels at 100% and `zoom` the current zoom factor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub left: f64,
    pub top: f64,
    pub font_width: f64,
    pub font_height: f64,
    pub zoom: f64,
    /// Rows visible in the viewport (Page Up/Down distance).
    pub rows_in_view: i64,
}

impl Default for View {
    fn default() -> View {
        View {
            left: 0.0,
            top: 0.0,
            font_width: 8.0,
            font_height: 16.0,
            zoom: 1.0,
            rows_in_view: 6,
        }
    }
}

/// A pointer event as the UI delivers it. `button` follows the web convention (0 left, 1 middle,
/// 2 right).
#[derive(Debug, Clone, Copy)]
pub struct Pointer {
    pub x: f64,
    pub y: f64,
    pub button: u8,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

#[derive(Debug, Clone)]
pub struct Mouse {
    pub x: i64,
    pub y: i64,
    pub half_y: i64,
    pub start: Pt,
    pub last: Pt,
    pub button: Button,
    pub started: bool,
    pub drawing: bool,
}

impl Default for Mouse {
    fn default() -> Mouse {
        let p = Pt {
            x: 0,
            y: 0,
            half_y: 0,
        };
        Mouse {
            x: 0,
            y: 0,
            half_y: 0,
            start: p,
            last: p,
            button: Button::None,
            started: false,
            drawing: false,
        }
    }
}

/// What the UI should do after a pointer press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerOutcome {
    Nothing,
    /// Middle button: reset the zoom to 100%.
    ActualSize,
    /// Fill while connected to a server: ask first, then call [`Editor::confirm_fill`].
    ConfirmFill,
}

impl Editor {
    fn cell_at(&self, p: &Pointer) -> (Pt, bool) {
        let v = self.view;
        let x = ((p.x - v.left) / (v.font_width * v.zoom)).floor() as i64;
        let y = ((p.y - v.top) / (v.font_height * v.zoom)).floor() as i64;
        let half_y = ((p.y - v.top) / ((v.font_height / 2.0) * v.zoom)).floor() as i64;
        let legal = x >= 0 && x < self.doc.columns as i64 && y >= 0 && y < self.doc.rows as i64;
        (Pt { x, y, half_y }, legal)
    }

    fn store(&mut self, p: Pt) {
        self.mouse.x = p.x;
        self.mouse.y = p.y;
        self.mouse.half_y = p.half_y;
    }

    pub(crate) fn record_start(&mut self) {
        self.preview = None;
        self.mouse.start = Pt {
            x: self.mouse.x,
            y: self.mouse.y,
            half_y: self.mouse.half_y,
        };
        self.mouse.started = true;
    }

    fn end_stroke(&mut self) {
        self.preview = None;
        self.mouse.button = Button::None;
        self.mouse.started = false;
        self.mouse.drawing = false;
    }

    fn same_as_last(&mut self, p: Pt) -> bool {
        let l = self.mouse.last;
        if l.x == p.x && l.y == p.y && (self.mode != Mode::HalfBlock || l.half_y == p.half_y) {
            return true;
        }
        self.mouse.last = p;
        false
    }

    pub fn pointer_down(&mut self, ev: Pointer) -> PointerOutcome {
        if self.mouse.started || self.mouse.drawing {
            return PointerOutcome::Nothing;
        }
        if ev.button == 1 {
            return PointerOutcome::ActualSize;
        }
        let (p, legal) = self.cell_at(&ev);
        if ev.alt {
            if !legal {
                return PointerOutcome::Nothing;
            }
            let b = self.get_half_block(p.x, p.half_y);
            let color = if b.is_blocky {
                if b.is_top {
                    b.upper.color
                } else {
                    b.lower.color
                }
            } else {
                self.at(p.x, p.y).map_or(0, |c| c.fg)
            };
            if ev.button == 0 {
                self.set_fg(color);
            } else {
                self.set_bg(color);
            }
            return PointerOutcome::Nothing;
        }
        self.store(p);
        self.mouse.start = p;
        if ev.button == 2 || ev.ctrl {
            self.mouse.button = Button::Right;
        } else if ev.button == 0 {
            self.mouse.button = Button::Left;
        }
        let outcome = self.tool_down(p, legal, ev.shift);
        self.mouse.last = p;
        outcome
    }

    pub fn pointer_move(&mut self, ev: Pointer) {
        let (p, legal) = self.cell_at(&ev);
        if self.mouse.x == p.x && self.mouse.y == p.y && self.mouse.half_y == p.half_y {
            return;
        }
        if self.mouse.drawing {
            if !self.same_as_last(p) {
                self.tool_draw(p, ev.shift);
                self.store(p);
            }
        } else if self.mouse.started {
            if !self.same_as_last(p) {
                self.tool_to(p);
                if self.is_shape_tool() {
                    self.preview = self.compute_preview(p);
                }
            }
        } else {
            self.store(p);
            self.tool_move(p, legal);
        }
    }

    pub fn pointer_up(&mut self, ev: Pointer) {
        let (p, _) = self.cell_at(&ev);
        if self.mouse.drawing || self.mouse.started {
            let single = self.mouse.start == p;
            self.tool_up(p, single);
            self.end_stroke();
        }
    }

    /// Escape key or the pointer leaving the window: abandon the stroke in progress.
    pub fn pointer_escape(&mut self) {
        if self.mouse.drawing || self.mouse.started {
            self.end_stroke();
        }
    }

    // ---- per-tool event routing ----

    fn press(&self) -> Press {
        Press {
            left: self.mouse.button == Button::Left,
            shift: self.shape_clear,
        }
    }

    fn tool_down(&mut self, p: Pt, legal: bool, shift: bool) -> PointerOutcome {
        let left = self.mouse.button == Button::Left;
        match self.tool {
            Some(Tool::Select) => self.select_mouse_down(p.x, p.y, legal),
            Some(Tool::Fill) if legal => {
                if !self.tool_fill(p, Press { left, shift }, false) {
                    self.pending_fill = Some((p, Press { left, shift }));
                    return PointerOutcome::ConfirmFill;
                }
            }
            Some(
                Tool::Line
                | Tool::RectangleOutline
                | Tool::RectangleFilled
                | Tool::EllipseOutline
                | Tool::EllipseFilled,
            ) => {
                self.shape_clear = shift;
                self.record_start();
            }
            Some(Tool::Brush) => self.brush_stroke(p, left, shift, false),
            Some(Tool::Shifter) => self.shifter_down(p, left, shift),
            Some(Tool::Sample) if legal => self.sample_down(p),
            Some(Tool::Font) => self.font_mouse_down(p, legal),
            _ => {}
        }
        PointerOutcome::Nothing
    }

    fn tool_draw(&mut self, p: Pt, shift: bool) {
        if self.tool == Some(Tool::Brush) {
            let left = self.mouse.button == Button::Left;
            self.brush_stroke(p, left, shift, true);
        }
    }

    fn tool_to(&mut self, p: Pt) {
        if self.tool == Some(Tool::Select) {
            self.select_mouse_to(p.x, p.y);
        }
    }

    fn tool_move(&mut self, p: Pt, _legal: bool) {
        if self.tool == Some(Tool::Select) {
            self.select_mouse_move(p.x, p.y);
        }
    }

    fn tool_up(&mut self, p: Pt, single: bool) {
        let press = self.press();
        let start = self.mouse.start;
        match self.tool {
            Some(Tool::Line) => self.tool_line(start, p, press),
            Some(Tool::RectangleFilled) => self.tool_rectangle_filled(start, p, press),
            Some(Tool::RectangleOutline) => self.tool_rectangle_outline(start, p, press),
            Some(Tool::EllipseFilled) => self.tool_ellipse_filled(start, p, press),
            Some(Tool::EllipseOutline) => self.tool_ellipse_outline(start, p, press),
            Some(Tool::Brush) => self.brush_up(p, single),
            _ => {}
        }
    }

    /// Carry out a fill the user has just confirmed.
    pub fn confirm_fill(&mut self) {
        if let Some((p, press)) = self.pending_fill.take() {
            self.tool_fill(p, press, true);
        }
    }

    // ---- keys that depend on the active tool ----

    /// Escape: the select tool leaves selection mode (or, while typing, asks for the Select
    /// Attribute picker, as do the brush, fill, sample and shifter tools); shape tools abandon a
    /// stroke in progress.
    pub fn escape_key(&mut self) {
        match self.tool {
            Some(Tool::Select) if self.cursor.mode == CursorMode::Editing => {
                self.want_select_attribute = true
            }
            Some(Tool::Select) => self.select_escape(),
            Some(Tool::Brush | Tool::Fill | Tool::Sample | Tool::Shifter) => {
                self.want_select_attribute = true
            }
            Some(
                Tool::Line
                | Tool::RectangleOutline
                | Tool::RectangleFilled
                | Tool::EllipseOutline
                | Tool::EllipseFilled,
            ) if self.mouse.started => self.pointer_escape(),
            _ => {}
        }
    }

    /// An F-key: types its character with the select tool, picks it as the custom brush with the
    /// brush and shape tools.
    pub fn f_key_pressed(&mut self, num: usize) {
        match self.tool {
            Some(Tool::Select) => self.f_key(num),
            Some(
                Tool::Brush
                | Tool::Line
                | Tool::RectangleOutline
                | Tool::RectangleFilled
                | Tool::EllipseOutline
                | Tool::EllipseFilled,
            ) => self.change_custom_brush(num),
            _ => {}
        }
    }

    pub fn change_custom_brush(&mut self, num: usize) {
        self.mode = Mode::CustomBlock;
        if let Some(&code) = self.fkeys.get(num) {
            self.custom_block_index = code;
        }
    }

    /// The Tab key going down or up: with the brush, Tab + click draws a straight line from the
    /// previous click.
    pub fn tab_key(&mut self, down: bool) {
        if self.tool == Some(Tool::Brush) {
            self.tab_held_down = down;
        }
    }

    // ---- Brush ----

    fn brush_stroke(&mut self, p: Pt, left: bool, shift: bool, skip_first: bool) {
        if !self.chunked_undo || !skip_first {
            self.start_undo();
        }
        self.mouse.drawing = true;
        let c = self.colors;
        let ext = Ext {
            fg_rgb: c.fg_rgb,
            bg_rgb: c.bg_rgb,
            fg_idx: c.fg_idx,
            bg_idx: c.bg_idx,
        };
        let (mx, my, mhy) = (self.mouse.x, self.mouse.y, self.mouse.half_y);
        if self.mode == Mode::HalfBlock {
            if shift {
                self.half_block_line(mx, mhy, p.x, p.half_y, 0, skip_first, None, None);
            } else if left {
                self.half_block_line(mx, mhy, p.x, p.half_y, c.fg, skip_first, c.fg_rgb, c.fg_idx);
            } else {
                self.half_block_line(mx, mhy, p.x, p.half_y, c.bg, skip_first, c.bg_rgb, c.bg_idx);
            }
        } else if shift {
            self.clear_block_line(mx, my, p.x, p.y, false);
        } else {
            self.brush_line(mx, my, p.x, p.y, left, skip_first, ext);
        }
    }

    /// One brush-sized line in the current (non half-block) mode.
    fn brush_line(
        &mut self,
        sx: i64,
        sy: i64,
        dx: i64,
        dy: i64,
        left: bool,
        skip_first: bool,
        ext: Ext,
    ) {
        let c = self.colors;
        match self.mode {
            Mode::CustomBlock => {
                self.custom_block_line(sx, sy, dx, dy, c.fg, c.bg, skip_first, ext)
            }
            Mode::ShadingBlock => {
                self.shading_block_line(sx, sy, dx, dy, c.fg, c.bg, !left, skip_first, ext)
            }
            Mode::ReplaceColor => self.replace_color_line(
                sx, sy, dx, dy, c.fg, c.bg, skip_first, c.fg_rgb, c.fg_idx, c.bg_rgb, c.bg_idx,
            ),
            Mode::Blink => self.blink_line(sx, sy, dx, dy, !left, skip_first),
            Mode::Colorize => {
                let (cf, cb) = (self.colorize_fg, self.colorize_bg);
                self.colorize_line(
                    sx,
                    sy,
                    dx,
                    dy,
                    cf.then_some(c.fg),
                    cb.then_some(c.bg),
                    skip_first,
                    cf.then_some(c.fg_rgb).flatten(),
                    cb.then_some(c.bg_rgb).flatten(),
                    cf.then_some(c.fg_idx).flatten(),
                    cb.then_some(c.bg_idx).flatten(),
                );
            }
            Mode::HalfBlock => {}
        }
    }

    fn brush_up(&mut self, p: Pt, single_point: bool) {
        if self.tab_held_down && single_point {
            if let Some(l) = self.last_xy {
                let left = self.mouse.button == Button::Left;
                let c = self.colors;
                let ext = Ext {
                    fg_rgb: c.fg_rgb,
                    bg_rgb: c.bg_rgb,
                    fg_idx: c.fg_idx,
                    bg_idx: c.bg_idx,
                };
                if self.mode == Mode::HalfBlock {
                    let (col, rgb, idx) = if left {
                        (c.fg, c.fg_rgb, c.fg_idx)
                    } else {
                        (c.bg, c.bg_rgb, c.bg_idx)
                    };
                    self.half_block_line(l.x, l.half_y, p.x, p.half_y, col, false, rgb, idx);
                } else {
                    self.brush_line(l.x, l.y, p.x, p.y, left, false, ext);
                }
            }
        }
        self.last_xy = Some(p);
    }

    // ---- Shifter ----

    fn shifter_down(&mut self, p: Pt, left: bool, shift: bool) {
        if shift {
            self.start_undo();
            self.change_data(p.x, p.y, 32, 7, 0, None, true, Ext::NONE);
            return;
        }
        let Some(block) = self.at(p.x, p.y) else {
            return;
        };
        let block_ext = Ext::of(&block);
        match block.code {
            0 | 32 | 255 => {
                self.start_undo();
                let c = self.colors;
                let ext = Ext {
                    fg_rgb: c.fg_rgb,
                    fg_idx: c.fg_idx,
                    bg_rgb: block.bg_rgb,
                    bg_idx: block.bg_idx,
                };
                self.change_data(
                    p.x,
                    p.y,
                    if left { 222 } else { 221 },
                    c.fg,
                    block.bg,
                    None,
                    true,
                    ext,
                );
            }
            219 | 220 | 223 => {
                self.start_undo();
                self.change_data(
                    p.x,
                    p.y,
                    if left { 221 } else { 222 },
                    block.fg,
                    block.bg,
                    None,
                    true,
                    block_ext,
                );
            }
            221 => {
                self.start_undo();
                self.change_data(
                    p.x,
                    p.y,
                    if left { 32 } else { 219 },
                    block.fg,
                    block.bg,
                    None,
                    true,
                    block_ext,
                );
            }
            222 => {
                self.start_undo();
                self.change_data(
                    p.x,
                    p.y,
                    if left { 219 } else { 32 },
                    block.fg,
                    block.bg,
                    None,
                    true,
                    block_ext,
                );
            }
            _ => {}
        }
    }

    // ---- Sample ----

    fn sample_down(&mut self, p: Pt) {
        let Some(block) = self.at(p.x, p.y) else {
            return;
        };
        self.change_to_previous_tool();
        self.pick_colors_from(&block);
    }
}
