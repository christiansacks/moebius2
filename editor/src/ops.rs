//! Document-level operations behind the selection and cursor tools: erase, fill, place, line
//! justification, row/column insertion and canvas scrolling.

use crate::undo::Chunk;
use crate::{Editor, Ext};
use libtextmode::document::Block;
use libtextmode::edit as e;

/// A rectangle of cells being copied, moved or pasted. `None` cells are transparent (they come from
/// a layer) and leave whatever is underneath alone when placed.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub columns: usize,
    pub rows: usize,
    pub data: Vec<Option<Block>>,
    /// Space characters on a black background do not overwrite when placed.
    pub transparent: bool,
    /// The clip is drawn under the existing artwork instead of over it.
    pub underneath: bool,
    /// Cut-and-move: the original area was erased and is restored if the move is cancelled.
    pub is_move: bool,
}

impl Clip {
    pub fn from_blocks(b: &libtextmode::document::Blocks) -> Clip {
        Clip {
            columns: b.columns,
            rows: b.rows,
            data: b.data.iter().map(|c| Some(*c)).collect(),
            transparent: false,
            underneath: false,
            is_move: false,
        }
    }
}

impl Clip {
    /// The plain text form put on the system clipboard (CP437 mapped to Unicode, transparent cells
    /// as spaces, lines joined with `\n`).
    pub fn to_text(&self) -> String {
        let mut out = String::with_capacity((self.columns + 1) * self.rows);
        for y in 0..self.rows {
            if y > 0 {
                out.push('\n');
            }
            for x in 0..self.columns {
                out.push(match self.data[y * self.columns + x] {
                    Some(b) => libtextmode::encodings::cp437_to_unicode(b.code),
                    None => ' ',
                });
            }
        }
        out
    }

    /// A clip of the lines in `text`, painted in the given colours; short lines are padded with
    /// spaces and characters CP437 does not have become spaces. `None` for empty text.
    pub fn from_text(text: &str, colors: &crate::Colors) -> Option<Clip> {
        let mut lines: Vec<Vec<char>> = text
            .split('\n')
            .map(|l| l.trim_end_matches('\r').chars().collect())
            .collect();
        if lines.len() > 1 && lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        let columns = lines.iter().map(Vec::len).max().unwrap_or(0);
        if columns == 0 {
            return None;
        }
        let mut data = Vec::with_capacity(columns * lines.len());
        for line in &lines {
            for x in 0..columns {
                let code = line.get(x).map_or(32, |&c| {
                    match libtextmode::encodings::unicode_to_cp437(c as u32) {
                        0 => 32,
                        n => n,
                    }
                });
                data.push(Some(Block {
                    code,
                    fg: colors.fg,
                    bg: colors.bg,
                    fg_rgb: colors.fg_rgb,
                    bg_rgb: colors.bg_rgb,
                    fg_idx: colors.fg_idx,
                    bg_idx: colors.bg_idx,
                }));
            }
        }
        Some(Clip {
            columns,
            rows: lines.len(),
            data,
            transparent: false,
            underneath: false,
            is_move: false,
        })
    }
}

impl Editor {
    /// Remember (and return) the text a copy put on the system clipboard, so pasting it back
    /// restores the colours instead of rebuilding the block from plain text.
    pub fn remember_clipboard_text(&mut self, clip: &Clip) -> String {
        self.clipboard_text = clip.to_text();
        self.clipboard_text.clone()
    }

    /// What to save next to the system clipboard text after a copy (see `paste_text`).
    pub fn clipboard_share(&self) -> Option<String> {
        let clip = self.clipboard.as_ref()?;
        Some(crate::clip_share_json(&self.clipboard_text, clip))
    }

    /// Paste the system clipboard's text. A block this window copied last keeps its colours; so does
    /// one another Moebius window saved (`shared` holds what `clipboard_share` produced there); any
    /// other text becomes a block in the current colours.
    pub fn paste_text(&mut self, text: &str, shared: Option<&str>) {
        let norm = |s: &str| s.replace("\r\n", "\n");
        let own = self.clipboard.is_some() && norm(text) == norm(&self.clipboard_text);
        let clip = if own {
            self.clipboard.clone()
        } else {
            shared
                .and_then(|j| crate::clip_from_share_json(j, text))
                .or_else(|| Clip::from_text(text, &self.colors))
        };
        // "Paste As Selection" asked for the clipboard; the text arrives a frame later
        let as_selection = std::mem::take(&mut self.paste_as_selection_next);
        if let Some(c) = clip {
            if as_selection {
                self.paste_as_selection(c);
            } else {
                self.paste(&c);
            }
        }
    }

    /// Copy a rectangle of the active layer (or the canvas when there is one layer).
    pub fn get_clip(&self, sx: i64, sy: i64, dx: i64, dy: i64) -> Clip {
        let dx = dx.min(self.doc.columns as i64 - 1);
        let dy = dy.min(self.doc.rows as i64 - 1);
        let columns = (dx - sx + 1).max(0) as usize;
        let rows = (dy - sy + 1).max(0) as usize;
        let mut data = Vec::with_capacity(columns * rows);
        for y in sy..=dy {
            for x in sx..=dx {
                let i = y as usize * self.doc.columns + x as usize;
                data.push(if self.doc.layers.len() > 1 {
                    self.doc.layers[self.active_layer].data[i]
                } else {
                    self.doc.data.get(i).copied()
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

    pub fn place(&mut self, clip: &Clip, dx: i64, dy: i64, single_undo: bool) {
        let mid = self.doc.columns as i64 / 2;
        let dont_mirror = dx < mid && dx + clip.columns as i64 > mid;
        if !single_undo {
            self.start_undo();
        }
        let (mut y, cols, rows) = (0i64, self.doc.columns as i64, self.doc.rows as i64);
        while y + dy < rows && y < clip.rows as i64 {
            let mut x = 0i64;
            while x + dx < cols && x < clip.columns as i64 {
                if let Some(b) = clip.data[y as usize * clip.columns + x as usize] {
                    if !clip.transparent || b.code != 32 || b.bg != 0 {
                        self.change_data(
                            dx + x,
                            dy + y,
                            b.code,
                            b.fg,
                            b.bg,
                            None,
                            !dont_mirror,
                            Ext::of(&b),
                        );
                    }
                }
                x += 1;
            }
            y += 1;
        }
    }

    pub fn fill_with_code(&mut self, sx: i64, sy: i64, dx: i64, dy: i64, code: u8, fg: u8, bg: u8) {
        self.start_undo();
        for y in sy..=dy {
            for x in sx..=dx {
                self.change_data(x, y, code, fg, bg, None, true, Ext::NONE);
            }
        }
    }

    /// Erase a rectangle: spaces on a single-layer canvas, transparency on a layered one.
    pub fn erase(&mut self, sx: i64, sy: i64, dx: i64, dy: i64) {
        if self.doc.layers.len() > 1 {
            self.start_undo();
            for y in sy..=dy {
                for x in sx..=dx {
                    let i = self.doc.columns * y as usize + x as usize;
                    let Some(prev) = self.doc.layers[self.active_layer].data[i] else {
                        continue;
                    };
                    self.record(x as usize, y as usize, prev, false, None);
                    self.doc.layers[self.active_layer].data[i] = None;
                    let c = libtextmode::layers::composite_cell_at(
                        &self.doc.layers,
                        i,
                        self.doc.extended_colors.unwrap_or(false),
                    );
                    self.doc.data[i] = c;
                }
            }
        } else {
            self.fill_with_code(sx, sy, dx, dy, 32, 7, 0);
        }
    }

    /// Fill a rectangle with a solid colour (colour 0 erases).
    pub fn fill_rect(&mut self, sx: i64, sy: i64, dx: i64, dy: i64, col: u8) {
        if col == 0 {
            self.erase(sx, sy, dx, dy);
        } else {
            self.fill_with_code(sx, sy, dx, dy, 219, col, 0);
        }
    }

    fn blank_line_edge(&self, y: usize, from_right: bool) -> usize {
        let columns = self.doc.columns;
        for x in 0..columns {
            let cx = if from_right { columns - 1 - x } else { x };
            let hb = self.get_half_block(cx as i64, y as i64 * 2);
            // (the legacy test checks the lower colour twice; the upper one is never consulted)
            if !hb.is_blocky || hb.lower.color != 0 {
                return x;
            }
        }
        0
    }

    pub fn left_justify_line(&mut self, y: usize) {
        let count = self.blank_line_edge(y, false);
        if count == 0 {
            return;
        }
        self.start_undo();
        let columns = self.doc.columns;
        for x in 0..columns - count {
            let b = self.doc.data[y * columns + x + count];
            self.change_data(
                x as i64,
                y as i64,
                b.code,
                b.fg,
                b.bg,
                None,
                true,
                Ext::of(&b),
            );
        }
        for x in columns - count..columns {
            self.change_data(x as i64, y as i64, 32, 7, 0, None, true, Ext::NONE);
        }
    }

    pub fn right_justify_line(&mut self, y: usize) {
        let count = self.blank_line_edge(y, true);
        if count == 0 {
            return;
        }
        self.start_undo();
        let columns = self.doc.columns;
        for x in (count..columns).rev() {
            let b = self.doc.data[y * columns + x - count];
            // Background and its extended colour are dropped, as in the legacy editor.
            self.change_data(
                x as i64,
                y as i64,
                b.code,
                b.fg,
                0,
                None,
                true,
                Ext {
                    fg_rgb: b.fg_rgb,
                    fg_idx: b.fg_idx,
                    ..Ext::NONE
                },
            );
        }
        for x in (0..count).rev() {
            self.change_data(x as i64, y as i64, 32, 7, 0, None, true, Ext::NONE);
        }
    }

    pub fn center_line(&mut self, y: usize) {
        let left = self.blank_line_edge(y, false);
        let right = self.blank_line_edge(y, true);
        if left == 0 && right == 0 {
            return;
        }
        self.start_undo();
        let columns = self.doc.columns;
        let blocks: Vec<Block> = (0..columns.saturating_sub(right + left))
            .map(|i| self.doc.data[y * columns + left + i])
            .collect();
        let new_left = (left + right) / 2;
        for x in 0..new_left {
            self.change_data(x as i64, y as i64, 32, 7, 0, None, true, Ext::NONE);
        }
        for (x, b) in blocks.iter().enumerate() {
            self.change_data(
                (new_left + x) as i64,
                y as i64,
                b.code,
                b.fg,
                b.bg,
                None,
                true,
                Ext::of(b),
            );
        }
        for x in 0..columns.saturating_sub(new_left + blocks.len()) {
            self.change_data(
                (new_left + blocks.len() + x) as i64,
                y as i64,
                32,
                7,
                0,
                None,
                true,
                Ext::NONE,
            );
        }
    }

    pub fn erase_line(&mut self, y: i64) {
        self.erase_cells((0..self.doc.columns as i64).map(|x| (x, y)).collect());
    }

    pub fn erase_to_start_of_line(&mut self, x: i64, y: i64) {
        self.erase_cells((0..=x).map(|dx| (dx, y)).collect());
    }

    pub fn erase_to_end_of_line(&mut self, x: i64, y: i64) {
        self.erase_cells((x..self.doc.columns as i64).map(|dx| (dx, y)).collect());
    }

    pub fn erase_column(&mut self, x: i64) {
        self.erase_cells((0..self.doc.rows as i64).map(|y| (x, y)).collect());
    }

    pub fn erase_to_start_of_column(&mut self, x: i64, y: i64) {
        self.erase_cells((0..=y).map(|dy| (x, dy)).collect());
    }

    pub fn erase_to_end_of_column(&mut self, x: i64, y: i64) {
        self.erase_cells((y..self.doc.rows as i64).map(|dy| (x, dy)).collect());
    }

    fn erase_cells(&mut self, cells: Vec<(i64, i64)>) {
        self.start_undo();
        for (x, y) in cells {
            self.change_data(x, y, 32, 7, 0, None, true, Ext::NONE);
        }
    }

    // ---- structural edits (not available while collaborating) ----

    fn push_chunk(&mut self, chunk: Chunk) {
        self.redo.clear();
        self.undo.push(chunk);
    }

    /// Change the canvas size, keeping the top-left overlap. Alone, it can be undone; while
    /// collaborating the undo history is dropped and the new size is announced instead.
    pub fn resize(&mut self, columns: usize, rows: usize) {
        if self.collab.is_none() {
            let blocks = e::get_all_blocks(&self.doc);
            self.push_chunk(Chunk::Resize(blocks));
        } else {
            self.reset_undos();
        }
        if self.doc.layers.len() > 1 {
            let (old_columns, old_rows) = (self.doc.columns, self.doc.rows);
            for layer in &mut self.doc.layers {
                let mut data = vec![None; columns * rows];
                for y in 0..old_rows.min(rows) {
                    for x in 0..old_columns.min(columns) {
                        data[y * columns + x] = layer.data[y * old_columns + x];
                    }
                }
                layer.data = data;
            }
            self.doc.columns = columns;
            self.doc.rows = rows;
            let extended = self.doc.extended_colors.unwrap_or(false);
            self.doc.data =
                libtextmode::layers::composite_layers(&self.doc.layers, columns, rows, extended);
        } else {
            e::resize_canvas(&mut self.doc, columns, rows);
        }
        self.pending_renders += 1;
        if let Some(c) = self.collab.as_mut() {
            c.set_canvas_size(columns, rows);
        }
    }

    pub fn insert_row(&mut self, y: usize) {
        if self.collaborating {
            return;
        }
        let blocks = e::insert_row(&mut self.doc, y, None);
        self.push_chunk(Chunk::InsertRow { y, blocks });
    }

    pub fn delete_row(&mut self, y: usize) {
        if self.collaborating {
            return;
        }
        let blocks = e::delete_row(&mut self.doc, y, None);
        self.push_chunk(Chunk::DeleteRow { y, blocks });
    }

    pub fn insert_column(&mut self, x: usize) {
        if self.collaborating {
            return;
        }
        let blocks = e::insert_column(&mut self.doc, x, None);
        self.push_chunk(Chunk::InsertColumn { x, blocks });
    }

    pub fn delete_column(&mut self, x: usize) {
        if self.collaborating {
            return;
        }
        let blocks = e::delete_column(&mut self.doc, x, None);
        self.push_chunk(Chunk::DeleteColumn { x, blocks });
    }

    pub fn scroll_canvas_up(&mut self) {
        if !self.collaborating {
            e::scroll_canvas_up(&mut self.doc);
            self.push_chunk(Chunk::ScrollUp);
        }
    }

    pub fn scroll_canvas_down(&mut self) {
        if !self.collaborating {
            e::scroll_canvas_down(&mut self.doc);
            self.push_chunk(Chunk::ScrollDown);
        }
    }

    pub fn scroll_canvas_left(&mut self) {
        if !self.collaborating {
            e::scroll_canvas_left(&mut self.doc);
            self.push_chunk(Chunk::ScrollLeft);
        }
    }

    pub fn scroll_canvas_right(&mut self) {
        if !self.collaborating {
            e::scroll_canvas_right(&mut self.doc);
            self.push_chunk(Chunk::ScrollRight);
        }
    }
}
