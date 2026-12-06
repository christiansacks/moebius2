//! The text cursor and the select tool: moving, typing, selecting, and the copy / move / paste
//! "operation" that floats a block of cells over the canvas until it is placed.

use crate::ops::Clip;
use crate::undo::CursorUndo;
use crate::{Editor, Ext};
use libtextmode::document::Block;
use libtextmode::edit::{flip_code_x, flip_code_y};
use libtextmode::palette::palette_256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorMode {
    /// A single blinking cell: typing and cursor keys.
    Editing,
    /// A rectangle being dragged out.
    Selection,
    /// A block of cells being carried (copy, move or paste).
    Operation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub sx: i64,
    pub sy: i64,
    pub dx: i64,
    pub dy: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Brush,
    Shifter,
    Line,
    RectangleOutline,
    RectangleFilled,
    EllipseOutline,
    EllipseFilled,
    Fill,
    Sample,
    Font,
}

#[derive(Debug, Clone)]
pub struct Cursor {
    pub x: i64,
    pub y: i64,
    pub mode: CursorMode,
    pub hidden: bool,
    pub selection: Selection,
    pub operation: Option<Clip>,
}

impl Default for Cursor {
    fn default() -> Cursor {
        Cursor {
            x: 0,
            y: 0,
            mode: CursorMode::Editing,
            hidden: true,
            selection: Selection {
                sx: 0,
                sy: 0,
                dx: 0,
                dy: 0,
            },
            operation: None,
        }
    }
}

impl Editor {
    // ---- tool switching ----

    /// Switch the active tool. Choosing Select shows the text cursor; any other tool hides it.
    pub fn start_tool(&mut self, tool: Tool) {
        if self.tool == Some(tool) {
            return;
        }
        self.previous_tool = self.tool;
        self.tool = Some(tool);
        if tool == Tool::Font {
            self.font_tool.reset_history();
        }
        if tool != Tool::Brush {
            self.tab_held_down = false;
        }
        if tool == Tool::Select {
            self.start_editing_mode();
            self.cursor.hidden = false;
        } else {
            if !self.cursor.hidden {
                if let Some(col) = self.collab.as_mut() {
                    col.hide_cursor();
                }
            }
            self.cursor.hidden = true;
        }
    }

    /// Go back to the tool used before the current one (the Sample tool does this after picking).
    pub fn change_to_previous_tool(&mut self) {
        if let Some(t) = self.previous_tool {
            self.start_tool(t);
        }
    }

    fn select_enabled(&self) -> bool {
        self.tool == Some(Tool::Select)
    }

    // ---- movement ----

    /// The canvas was redrawn: keep the text cursor inside it and refresh it (this also tells
    /// other users where the cursor is, twice, exactly as the legacy editor does).
    pub fn new_render(&mut self) {
        let x = self.cursor.x.min(self.doc.columns as i64 - 1);
        let y = self.cursor.y.min(self.doc.rows as i64 - 1);
        self.move_to(x, y);
        self.move_to(self.cursor.x, self.cursor.y);
    }

    pub fn move_to(&mut self, x: i64, y: i64) {
        self.cursor.x = x;
        self.cursor.y = y;
        if self.cursor.mode == CursorMode::Selection {
            self.cursor.selection.dx = x;
            self.cursor.selection.dy = y;
        }
        let mode = self.cursor.mode;
        if let Some(col) = self.collab.as_mut() {
            match mode {
                CursorMode::Editing => col.cursor(x, y),
                CursorMode::Selection => col.selection(x, y),
                CursorMode::Operation => col.operation(x, y),
            }
        }
    }

    pub fn cursor_left(&mut self) {
        self.move_to((self.cursor.x - 1).max(0), self.cursor.y);
    }

    pub fn cursor_up(&mut self) {
        self.move_to(self.cursor.x, (self.cursor.y - 1).max(0));
    }

    pub fn cursor_right(&mut self) {
        self.move_to(
            (self.cursor.x + 1).min(self.doc.columns as i64 - 1),
            self.cursor.y,
        );
    }

    pub fn cursor_down(&mut self) {
        self.move_to(
            self.cursor.x,
            (self.cursor.y + 1).min(self.doc.rows as i64 - 1),
        );
    }

    /// `rows_in_view` is how many text rows fit in the viewport.
    pub fn page_up(&mut self, rows_in_view: i64) {
        self.move_to(self.cursor.x, (self.cursor.y - rows_in_view).max(0));
    }

    pub fn page_down(&mut self, rows_in_view: i64) {
        self.move_to(
            self.cursor.x,
            (self.cursor.y + rows_in_view).min(self.doc.rows as i64 - 1),
        );
    }

    pub fn tab(&mut self) {
        self.move_to(
            (self.doc.columns as i64 - 1).min(self.cursor.x + 8),
            self.cursor.y,
        );
    }

    pub fn reverse_tab(&mut self) {
        self.move_to((self.cursor.x - 8).max(0), self.cursor.y);
    }

    pub fn start_of_row(&mut self) {
        self.move_to(0, self.cursor.y);
    }

    pub fn end_of_row(&mut self) {
        let columns = self.doc.columns as i64;
        if self.cursor.mode == CursorMode::Operation {
            let (sx, _, dx, _) = self.reorientate_selection();
            let right_justified_x = columns - (dx - sx + 1);
            if self.cursor.x == right_justified_x {
                self.move_to(columns - 1, self.cursor.y);
            } else {
                self.move_to(right_justified_x, self.cursor.y);
            }
        } else {
            self.move_to(columns - 1, self.cursor.y);
        }
    }

    /// A cursor key as the keyboard delivers it: ignored while the cursor is hidden.
    /// `rows_in_view` is the viewport height in text rows (for page up/down).
    pub fn cursor_key(&mut self, key: MoveKey, rows_in_view: i64) {
        if self.cursor.hidden {
            return;
        }
        match key {
            MoveKey::Left => self.cursor_left(),
            MoveKey::Right => self.cursor_right(),
            MoveKey::Up => self.cursor_up(),
            MoveKey::Down => self.cursor_down(),
            MoveKey::PageUp => self.page_up(rows_in_view),
            MoveKey::PageDown => self.page_down(rows_in_view),
            MoveKey::Tab => self.tab(),
            MoveKey::ReverseTab => self.reverse_tab(),
            MoveKey::StartOfRow => self.start_of_row(),
            MoveKey::EndOfRow => self.end_of_row(),
        }
    }

    pub fn new_line(&mut self) {
        if self.cursor.mode != CursorMode::Editing {
            return;
        }
        if self.insert_mode && self.cursor.y < self.doc.rows as i64 - 1 {
            self.cursor_insert_row(self.cursor.y + 1);
        }
        self.move_to(0, (self.doc.rows as i64 - 1).min(self.cursor.y + 1));
    }

    /// The selection as an ordered rectangle `(sx, sy, dx, dy)`.
    pub fn reorientate_selection(&self) -> (i64, i64, i64, i64) {
        let s = self.cursor.selection;
        let (sx, dx) = if s.dx < s.sx {
            (s.dx, s.sx)
        } else {
            (s.sx, s.dx)
        };
        let (sy, dy) = if s.dy < s.sy {
            (s.dy, s.sy)
        } else {
            (s.sy, s.dy)
        };
        (sx, sy, dx, dy)
    }

    // ---- modes ----

    pub fn start_selection_mode(&mut self) {
        let (x, y) = (self.cursor.x, self.cursor.y);
        self.cursor.selection = Selection {
            sx: x,
            sy: y,
            dx: x,
            dy: y,
        };
        self.cursor.mode = CursorMode::Selection;
    }

    pub fn start_editing_mode(&mut self) {
        if self.cursor.mode == CursorMode::Selection {
            self.cursor.x = self.cursor.selection.sx;
            self.cursor.y = self.cursor.selection.sy;
        }
        self.cursor.mode = CursorMode::Editing;
        // Refreshing the cursor's size also reports its position to other users.
        self.move_to(self.cursor.x, self.cursor.y);
    }

    pub fn deselect(&mut self) {
        if self.cursor.mode == CursorMode::Operation
            && self.cursor.operation.as_ref().is_some_and(|o| o.is_move)
        {
            self.undo();
        }
        self.start_editing_mode();
    }

    pub fn set_operation_mode(&mut self, clip: Clip) {
        if self.cursor.mode == CursorMode::Editing {
            self.start_selection_mode();
        }
        self.cursor.operation = Some(clip);
        self.cursor.mode = CursorMode::Operation;
    }

    /// Lift the selected block so it can be moved (`is_move`, leaving a hole) or copied.
    pub fn start_operation_mode(&mut self, is_move: bool) {
        let (sx, sy, dx, dy) = self.reorientate_selection();
        let mut clip = self.get_clip(sx, sy, dx, dy);
        clip.is_move = is_move;
        self.set_operation_mode(clip);
        if let Some(col) = self.collab.as_mut() {
            col.operation(sx, sy);
        }
        if is_move {
            self.erase(sx, sy, dx, dy);
        }
        self.move_to(sx, sy);
    }

    /// Erase the selection.
    pub fn erase_selection(&mut self) {
        let (sx, sy, dx, dy) = self.reorientate_selection();
        self.erase(sx, sy, dx, dy);
        self.start_editing_mode();
    }

    /// Fill the selection with the foreground colour.
    pub fn fill_selection(&mut self) {
        let (sx, sy, dx, dy) = self.reorientate_selection();
        self.fill_rect(sx, sy, dx, dy, self.colors.fg);
        self.start_editing_mode();
    }

    pub fn start_selection(&mut self) {
        if self.cursor.mode == CursorMode::Editing {
            self.start_selection_mode();
        }
    }

    pub fn start_selection_hotkey(&mut self) {
        if self.cursor.mode == CursorMode::Editing {
            self.start_selection_mode();
            self.move_to(self.cursor.x, self.cursor.y);
        }
    }

    pub fn select_all(&mut self) {
        self.start_tool(Tool::Select);
        if self.cursor.mode != CursorMode::Editing {
            self.start_editing_mode();
        }
        self.move_to(0, 0);
        self.start_selection_mode();
        self.move_to(self.doc.columns as i64 - 1, self.doc.rows as i64 - 1);
    }

    // ---- operations on the carried block ----

    fn op_cells(&mut self, f: impl FnOnce(&mut Clip)) {
        if let Some(op) = self.cursor.operation.as_mut() {
            f(op);
        }
    }

    pub fn op_rotate(&mut self) {
        self.op_cells(rotate_clip);
        if self.cursor.operation.is_some() {
            if let Some(col) = self.collab.as_mut() {
                col.rotate();
            }
        }
    }

    pub fn op_flip_x(&mut self) {
        self.op_cells(flip_clip_x);
        if self.cursor.operation.is_some() {
            if let Some(col) = self.collab.as_mut() {
                col.flip_x();
            }
        }
    }

    pub fn op_flip_y(&mut self) {
        self.op_cells(flip_clip_y);
        if self.cursor.operation.is_some() {
            if let Some(col) = self.collab.as_mut() {
                col.flip_y();
            }
        }
    }

    /// Centre the carried block horizontally.
    pub fn op_center(&mut self) {
        let columns = self.doc.columns as i64;
        let w = self
            .cursor
            .operation
            .as_ref()
            .map_or(0, |o| o.columns as i64);
        self.move_to(((columns - w).div_euclid(2)).max(0), self.cursor.y);
    }

    pub fn op_transparent(&mut self, value: bool) {
        self.op_cells(|op| {
            if value {
                op.underneath = false;
            }
            op.transparent = value;
        });
    }

    pub fn op_over(&mut self, value: bool) {
        self.op_cells(|op| {
            if value {
                op.transparent = false;
                op.underneath = false;
            } else {
                op.underneath = true;
            }
        });
    }

    pub fn op_underneath(&mut self, value: bool) {
        self.op_cells(|op| {
            if value {
                op.transparent = false;
            }
            op.underneath = value;
        });
    }

    /// The canvas cells under the carried block.
    pub fn blocks_in_operation(&self) -> Clip {
        let op = self.cursor.operation.as_ref().expect("operation");
        self.get_clip(
            self.cursor.x,
            self.cursor.y,
            (self.doc.columns as i64 - 1).min(self.cursor.x + op.columns as i64 - 1),
            (self.doc.rows as i64 - 1).min(self.cursor.y + op.rows as i64 - 1),
        )
    }

    /// Stamp the carried block onto the canvas without leaving operation mode.
    pub fn stamp(&mut self) {
        let Some(op) = self.cursor.operation.clone() else {
            return;
        };
        let clip = if op.underneath {
            merge_clips(&op, &self.blocks_in_operation())
        } else {
            op.clone()
        };
        self.place(&clip, self.cursor.x, self.cursor.y, op.is_move);
        if op.is_move {
            self.op_cells(|o| o.is_move = false);
        }
    }

    pub fn place_operation(&mut self) {
        self.stamp();
        self.start_editing_mode();
    }

    /// Copy the selection or carried block. Returns the block for the system clipboard.
    pub fn copy(&mut self) -> Option<Clip> {
        if self.cursor.mode == CursorMode::Editing {
            return None;
        }
        if self.cursor.mode == CursorMode::Selection {
            self.start_operation_mode(false);
        }
        let clip = self.cursor.operation.clone();
        self.start_editing_mode();
        self.clipboard = clip.clone();
        clip
    }

    pub fn cut(&mut self) -> Option<Clip> {
        let (sx, sy, dx, dy) = self.reorientate_selection();
        let clip = self.copy();
        self.erase(sx, sy, dx, dy);
        self.start_editing_mode();
        clip
    }

    /// Paste a block at the cursor.
    pub fn paste(&mut self, clip: &Clip) {
        self.place(clip, self.cursor.x, self.cursor.y, false);
    }

    pub fn paste_as_selection(&mut self, clip: Clip) {
        if let Some(col) = self.collab.as_mut() {
            col.paste_as_selection(&clip);
        }
        self.set_operation_mode(clip);
    }

    // ---- typing ----

    pub fn key_typed(&mut self, code: u8) {
        if self.cursor.hidden || self.cursor.mode != CursorMode::Editing {
            return;
        }
        self.start_undo();
        let y = self.cursor.y;
        if self.insert_mode {
            for x in (self.cursor.x + 1..self.doc.columns as i64).rev() {
                if let Some(b) = self.at(x - 1, y) {
                    self.change_data(x, y, b.code, b.fg, b.bg, None, true, Ext::of(&b));
                }
            }
        }
        let x = self.cursor.x;
        if !self.overwrite_mode {
            self.cursor_right();
        }
        let c = self.colors;
        let cu = CursorUndo {
            prev_x: x,
            prev_y: y,
            post_x: self.cursor.x,
            post_y: self.cursor.y,
        };
        let ext = Ext {
            fg_rgb: c.fg_rgb,
            bg_rgb: c.bg_rgb,
            fg_idx: c.fg_idx,
            bg_idx: c.bg_idx,
        };
        self.change_data(x, y, code, c.fg, c.bg, Some(cu), true, ext);
    }

    pub fn f_key(&mut self, num: usize) {
        if let Some(&code) = self.fkeys.get(num) {
            self.key_typed(code);
        }
    }

    pub fn backspace(&mut self) {
        if self.cursor.hidden || self.cursor.mode != CursorMode::Editing {
            return;
        }
        if self.cursor.x > 0 {
            self.start_undo();
            let (x, y) = (self.cursor.x, self.cursor.y);
            self.cursor_left();
            let cu = CursorUndo {
                prev_x: x,
                prev_y: y,
                post_x: self.cursor.x,
                post_y: self.cursor.y,
            };
            self.clear_at(x - 1, y, Some(cu));
        }
    }

    pub fn delete_key(&mut self) {
        if self.cursor.hidden || self.cursor.mode == CursorMode::Operation {
            return;
        }
        if self.cursor.mode == CursorMode::Selection {
            self.erase_selection();
            return;
        }
        self.start_undo();
        let (cx, y) = (self.cursor.x, self.cursor.y);
        for x in cx..self.doc.columns as i64 - 1 {
            if let Some(b) = self.at(x + 1, y) {
                self.change_data(x, y, b.code, b.fg, b.bg, None, true, Ext::of(&b));
            }
        }
        let cu = CursorUndo {
            prev_x: cx,
            prev_y: y,
            post_x: self.cursor.x,
            post_y: self.cursor.y,
        };
        self.clear_at(self.doc.columns as i64 - 1, y, Some(cu));
    }

    // ---- row / column commands bound to the cursor ----

    fn editing_visible(&self) -> bool {
        !self.cursor.hidden && self.cursor.mode == CursorMode::Editing
    }

    fn cursor_insert_row(&mut self, y: i64) {
        if self.editing_visible() {
            self.insert_row(y as usize);
        }
    }

    pub fn cursor_insert_row_here(&mut self) {
        self.cursor_insert_row(self.cursor.y);
    }

    pub fn cursor_delete_row_here(&mut self) {
        if self.editing_visible() {
            self.delete_row(self.cursor.y as usize);
        }
    }

    pub fn cursor_insert_column_here(&mut self) {
        if self.editing_visible() {
            self.insert_column(self.cursor.x as usize);
        }
    }

    pub fn cursor_delete_column_here(&mut self) {
        if self.editing_visible() {
            self.delete_column(self.cursor.x as usize);
        }
    }

    pub fn cursor_scroll_canvas(&mut self, dir: ScrollDir) {
        if self.editing_visible() {
            match dir {
                ScrollDir::Up => self.scroll_canvas_up(),
                ScrollDir::Down => self.scroll_canvas_down(),
                ScrollDir::Left => self.scroll_canvas_left(),
                ScrollDir::Right => self.scroll_canvas_right(),
            }
        }
    }

    /// Line commands: only in editing mode, on the cursor's row.
    pub fn cursor_line_command(&mut self, cmd: LineCommand) {
        if self.cursor.mode != CursorMode::Editing {
            return;
        }
        let (x, y) = (self.cursor.x, self.cursor.y);
        match cmd {
            LineCommand::LeftJustify => self.left_justify_line(y as usize),
            LineCommand::RightJustify => self.right_justify_line(y as usize),
            LineCommand::Center => self.center_line(y as usize),
            LineCommand::EraseLine => self.erase_line(y),
            LineCommand::EraseToStartOfLine => self.erase_to_start_of_line(x, y),
            LineCommand::EraseToEndOfLine => self.erase_to_end_of_line(x, y),
            LineCommand::EraseColumn => self.erase_column(x),
            LineCommand::EraseToStartOfColumn => self.erase_to_start_of_column(x, y),
            LineCommand::EraseToEndOfColumn => self.erase_to_end_of_column(x, y),
        }
    }

    /// Pick up the colours of the cell under the cursor (or the mouse, when the cursor is hidden).
    pub fn attribute_under_cursor(&mut self) {
        let (x, y) = if self.cursor.hidden {
            (self.mouse.x, self.mouse.y)
        } else {
            (self.cursor.x, self.cursor.y)
        };
        if let Some(b) = self.at(x, y) {
            self.pick_colors_from(&b);
        }
    }

    pub(crate) fn pick_colors_from(&mut self, b: &libtextmode::document::Block) {
        match (b.fg_idx, b.fg_rgb) {
            (Some(i), _) => self.set_extended_fg(i),
            (None, Some(c)) => self.set_truecolor_fg(c.r, c.g, c.b),
            _ => self.set_fg(b.fg),
        }
        match (b.bg_idx, b.bg_rgb) {
            (Some(i), _) => self.set_extended_bg(i),
            (None, Some(c)) => self.set_truecolor_bg(c.r, c.g, c.b),
            _ => self.set_bg(b.bg),
        }
    }

    // ---- the select tool's mouse handling ----

    pub fn select_mouse_down(&mut self, x: i64, y: i64, is_legal: bool) {
        if !self.select_enabled() || !is_legal {
            return;
        }
        match self.cursor.mode {
            CursorMode::Editing => {
                self.record_start();
                self.move_to(x, y);
            }
            CursorMode::Selection => {
                self.start_editing_mode();
                self.record_start();
                self.move_to(x, y);
            }
            CursorMode::Operation => {
                self.move_to(x, y);
                self.place_operation();
            }
        }
    }

    pub fn select_mouse_to(&mut self, x: i64, y: i64) {
        if !self.select_enabled() {
            return;
        }
        let x = x.min(self.doc.columns as i64 - 1).max(0);
        let y = y.min(self.doc.rows as i64 - 1).max(0);
        match self.cursor.mode {
            CursorMode::Editing => {
                self.start_selection_mode();
                self.move_to(x, y);
            }
            CursorMode::Selection => self.move_to(x, y),
            CursorMode::Operation => {}
        }
    }

    pub fn select_mouse_move(&mut self, x: i64, y: i64) {
        if !self.select_enabled() {
            return;
        }
        let x = x.min(self.doc.columns as i64 - 1).max(0);
        let y = y.min(self.doc.rows as i64 - 1).max(0);
        if self.cursor.mode == CursorMode::Operation {
            self.move_to(x, y);
        }
    }

    /// Escape in the select tool: leave selection/operation mode.
    pub fn select_escape(&mut self) {
        if self.select_enabled() && self.cursor.mode != CursorMode::Editing {
            self.deselect();
        }
    }

    // ---- palette ----

    pub fn set_fg(&mut self, v: u8) {
        self.colors.fg = v;
        self.colors.fg_rgb = None;
        self.colors.fg_idx = None;
    }

    pub fn set_bg(&mut self, v: u8) {
        self.colors.bg = v;
        self.colors.bg_rgb = None;
        self.colors.bg_idx = None;
    }

    fn mark_extended(&mut self) {
        if !self.doc.extended_colors.unwrap_or(false) {
            self.doc.extended_colors = Some(true);
        }
    }

    pub fn set_extended_fg(&mut self, idx: u32) {
        self.colors.fg_idx = Some(idx);
        self.colors.fg_rgb = palette_256().get(idx as usize).copied();
        self.mark_extended();
    }

    pub fn set_extended_bg(&mut self, idx: u32) {
        self.colors.bg_idx = Some(idx);
        self.colors.bg_rgb = palette_256().get(idx as usize).copied();
        self.mark_extended();
    }

    pub fn set_truecolor_fg(&mut self, r: u8, g: u8, b: u8) {
        self.colors.fg_idx = None;
        self.colors.fg_rgb = Some(libtextmode::palette::Rgb { r, g, b });
        self.mark_extended();
    }

    pub fn set_truecolor_bg(&mut self, r: u8, g: u8, b: u8) {
        self.colors.bg_idx = None;
        self.colors.bg_rgb = Some(libtextmode::palette::Rgb { r, g, b });
        self.mark_extended();
    }

    /// Move the text cursor where undo/redo last asked (only when it is visible and editing).
    pub(crate) fn follow_undo_cursor(&mut self) {
        if let Some((x, y)) = self.undo_cursor.take() {
            if !self.cursor.hidden && self.cursor.mode == CursorMode::Editing {
                self.move_to(x, y);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveKey {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Tab,
    ReverseTab,
    StartOfRow,
    EndOfRow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollDir {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineCommand {
    LeftJustify,
    RightJustify,
    Center,
    EraseLine,
    EraseToStartOfLine,
    EraseToEndOfLine,
    EraseColumn,
    EraseToStartOfColumn,
    EraseToEndOfColumn,
}

fn rotate_code(code: u8) -> u8 {
    match code {
        220 => 221,
        221 => 223,
        222 => 220,
        187 => 188,
        223 => 222,
        c => c,
    }
}

/// Lay `under` out with `over` on top; blank cells (space on black) in `over` let `under` show.
fn merge_clips(under: &Clip, over: &Clip) -> Clip {
    let columns = under.columns.max(over.columns);
    let rows = under.rows.max(over.rows);
    let mut data = Vec::with_capacity(columns * rows);
    for y in 0..rows {
        for x in 0..columns {
            let u: Option<Block> = if y < under.rows && x < under.columns {
                under.data[y * under.columns + x]
            } else {
                None
            };
            let o: Option<Block> = if y < over.rows && x < over.columns {
                over.data[y * over.columns + x]
            } else {
                None
            };
            data.push(match o {
                None => u,
                Some(b) if b.code == 32 && b.bg == 0 => u,
                some => some,
            });
        }
    }
    Clip {
        columns,
        rows,
        data,
        transparent: false,
        underneath: false,
        is_move: false,
    }
}

/// Turn a block a quarter turn clockwise, rotating the characters that have a rotated form.
pub fn rotate_clip(op: &mut Clip) {
    let (new_columns, new_rows) = (op.rows, op.columns);
    let mut out = Vec::with_capacity(op.data.len());
    for y in 0..new_rows {
        for x in 0..new_columns {
            let mut b = op.data[(new_columns - 1 - x) * op.columns + y];
            if let Some(b) = b.as_mut() {
                b.code = rotate_code(b.code);
            }
            out.push(b);
        }
    }
    op.data = out;
    op.columns = new_columns;
    op.rows = new_rows;
}

pub fn flip_clip_x(op: &mut Clip) {
    let mut out = op.data.clone();
    for y in 0..op.rows {
        for x in 0..op.columns {
            let mut b = op.data[y * op.columns + x];
            if let Some(b) = b.as_mut() {
                b.code = flip_code_x(b.code);
            }
            out[y * op.columns + op.columns - 1 - x] = b;
        }
    }
    op.data = out;
}

pub fn flip_clip_y(op: &mut Clip) {
    let mut out = op.data.clone();
    for y in 0..op.rows {
        for x in 0..op.columns {
            let mut b = op.data[y * op.columns + x];
            if let Some(b) = b.as_mut() {
                b.code = flip_code_y(b.code);
            }
            out[(op.rows - 1 - y) * op.columns + x] = b;
        }
    }
    op.data = out;
}
