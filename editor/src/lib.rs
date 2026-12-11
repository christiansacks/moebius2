//! The editing engine behind the Moebius2 client: what the drawing tools do to a document, the
//! undo history, mirror mode, and the list of edits to send to a collaboration server.
//!
//! There is no UI here. A front end turns pointer and key events into calls on [`Editor`] and
//! paints the result. Every behaviour is checked against the legacy JavaScript (`app/document`)
//! by replaying the same operations; see `tools/gen_editor_oracle.js`.

#![allow(clippy::too_many_arguments)]

pub mod brushes;
mod collab;
mod cursor;
mod fonttool;
mod halfblock;
mod keyboard;
mod layers;
mod mouse;
mod ops;
pub mod tools;
mod transport;
mod undo;

pub use collab::{
    block_from_value, block_to_value, clip_from_share_json, clip_share_json, Collab, Note,
    RemoteCursor, User,
};
pub use cursor::{Cursor, CursorMode, LineCommand, MoveKey, ScrollDir, Selection, Tool};
pub use fonttool::FontTool;
pub use keyboard::KeyEvent;
use libtextmode::document::{Block, Document, BLANK};
use libtextmode::edit::flip_code_x;
use libtextmode::layers::composite_cell_at;
use libtextmode::palette::Rgb;
pub use mouse::{Button, Mouse, Pointer, PointerOutcome, View};
pub use ops::Clip;
pub use tools::{Colors, Mode, Press, PreviewRect, Pt, ShapePreview};
pub use transport::{parse_server, NetEvent, Session, Transport};
use undo::Chunk;
pub use undo::CursorUndo;

/// The optional extended-colour fields of a cell (256-colour index and true-colour RGB).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ext {
    pub fg_rgb: Option<Rgb>,
    pub bg_rgb: Option<Rgb>,
    pub fg_idx: Option<u32>,
    pub bg_idx: Option<u32>,
}

impl Ext {
    pub const NONE: Ext = Ext {
        fg_rgb: None,
        bg_rgb: None,
        fg_idx: None,
        bg_idx: None,
    };

    pub fn of(b: &Block) -> Ext {
        Ext {
            fg_rgb: b.fg_rgb,
            bg_rgb: b.bg_rgb,
            fg_idx: b.fg_idx,
            bg_idx: b.bg_idx,
        }
    }
}

pub struct Editor {
    pub doc: Document,
    pub active_layer: usize,
    pub mirror_mode: bool,
    /// Side length of the square brush (1 = a single cell).
    pub brush_size: i64,
    /// Character the custom-block brush paints (an F-key's character).
    pub custom_block_index: u8,
    /// Whether edits are also queued for a collaboration server.
    pub collaborating: bool,
    /// Set by Escape where the original opens its Select Attribute colour picker; the window
    /// takes it (and clears it) once per frame.
    pub want_select_attribute: bool,
    /// The toolbar's drawing mode and the palette's selected colours.
    pub mode: Mode,
    pub colors: Colors,
    /// Which sides the Colorize mode changes.
    pub colorize_fg: bool,
    pub colorize_bg: bool,
    pub cursor: Cursor,
    pub tool: Option<Tool>,
    pub insert_mode: bool,
    pub overwrite_mode: bool,
    /// Behave like the macOS build (Cmd+arrows, Insert key, menu-owned undo/redo/select-all).
    pub darwin: bool,
    /// Where a shape tool's rubber band currently ends (set by pointer moves during a stroke).
    pub(crate) preview: Option<ShapePreview>,
    /// Characters on the F-keys of the current set.
    pub fkeys: [u8; 12],
    /// All F-key sets and the one in use.
    pub fkey_sets: Vec<[u8; 12]>,
    pub fkey_index: usize,
    pub use_numpad: bool,
    pub use_shift: bool,
    /// A freehand brush stroke is one undo step (legacy `chunked_undo`).
    pub chunked_undo: bool,
    /// The last block copied or cut (what the system clipboard holds).
    pub clipboard: Option<Clip>,
    /// The text our last copy put on the system clipboard.
    pub clipboard_text: String,
    /// The next text pasted from the system clipboard becomes a floating selection.
    pub paste_as_selection_next: bool,
    pub mouse: Mouse,
    pub font_tool: FontTool,
    /// The collaboration session, when connected to a server.
    pub collab: Option<Collab>,
    /// The frame being edited when the document is an animation.
    pub current_frame: usize,
    pub(crate) pending_renders: usize,
    pub(crate) local_notes: Vec<Note>,
    pub view: View,
    pub(crate) previous_tool: Option<Tool>,
    pub(crate) shape_clear: bool,
    pub(crate) tab_held_down: bool,
    pub(crate) last_xy: Option<Pt>,
    pub(crate) pending_fill: Option<(Pt, Press)>,
    /// Edits waiting to be sent: `(x, y, block)`.
    pub outbox: Vec<(usize, usize, Block)>,
    /// Where undo/redo last asked the text cursor to go (taken by the cursor logic).
    pub undo_cursor: Option<(i64, i64)>,
    undo: Vec<Chunk>,
    redo: Vec<Chunk>,
}

impl Editor {
    pub fn new(doc: Document) -> Editor {
        Editor {
            doc,
            active_layer: 0,
            mirror_mode: false,
            brush_size: 1,
            custom_block_index: 176,
            collaborating: false,
            want_select_attribute: false,
            mode: Mode::HalfBlock,
            colors: Colors::default(),
            colorize_fg: true,
            colorize_bg: true,
            cursor: Cursor::default(),
            tool: None,
            insert_mode: false,
            overwrite_mode: false,
            darwin: false,
            preview: None,
            fkeys: [0; 12],
            fkey_sets: Vec::new(),
            fkey_index: 0,
            use_numpad: false,
            use_shift: true,
            chunked_undo: true,
            clipboard: None,
            clipboard_text: String::new(),
            paste_as_selection_next: false,
            mouse: Mouse::default(),
            font_tool: FontTool::default(),
            collab: None,
            current_frame: 0,
            pending_renders: 0,
            local_notes: Vec::new(),
            view: View::default(),
            previous_tool: None,
            shape_clear: false,
            tab_held_down: false,
            last_xy: None,
            pending_fill: None,
            outbox: Vec::new(),
            undo_cursor: None,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    fn layered(&self) -> bool {
        self.doc.layers.len() > 1
    }

    fn extended(&self) -> bool {
        self.doc.extended_colors.unwrap_or(false)
    }

    /// The (composited) cell at a position, or `None` outside the canvas.
    pub fn at(&self, x: i64, y: i64) -> Option<Block> {
        if x < 0 || y < 0 || x >= self.doc.columns as i64 || y >= self.doc.rows as i64 {
            return None;
        }
        self.doc
            .data
            .get(y as usize * self.doc.columns + x as usize)
            .copied()
    }

    // ---- undo ----

    /// Begin a new undo step; later edits are recorded into it. Clears the redo history.
    pub fn start_undo(&mut self) {
        self.redo.clear();
        self.undo.push(Chunk::Individual(Vec::new()));
    }

    pub fn reset_undos(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    /// Number of undo steps / redo steps currently stored.
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_depth(&self) -> usize {
        self.redo.len()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Whether the newest undo step already holds a change to this cell.
    pub fn latest_undo_has_block(&self, x: usize, y: usize) -> bool {
        match self.undo.last() {
            Some(Chunk::Individual(cells)) => cells.iter().any(|c| c.x == x && c.y == y),
            _ => false,
        }
    }

    pub fn undo(&mut self) {
        if let Some(chunk) = self.undo.pop() {
            let inverse = self.apply_chunk(chunk, false);
            self.redo.push(inverse);
            self.follow_undo_cursor();
        }
    }

    pub fn redo(&mut self) {
        if let Some(chunk) = self.redo.pop() {
            let inverse = self.apply_chunk(chunk, true);
            self.undo.push(inverse);
            self.follow_undo_cursor();
        }
    }

    /// Reverse a step against the canvas and return the step that reverses it back.
    fn apply_chunk(&mut self, chunk: Chunk, redo: bool) -> Chunk {
        use libtextmode::edit as e;
        match chunk {
            Chunk::Individual(cells) => Chunk::Individual(self.swap_cells(&cells, redo)),
            Chunk::InsertRow { y, blocks } => Chunk::DeleteRow {
                y,
                blocks: e::delete_row(&mut self.doc, y, Some(&blocks)),
            },
            Chunk::DeleteRow { y, blocks } => Chunk::InsertRow {
                y,
                blocks: e::insert_row(&mut self.doc, y, Some(&blocks)),
            },
            Chunk::InsertColumn { x, blocks } => Chunk::DeleteColumn {
                x,
                blocks: e::delete_column(&mut self.doc, x, Some(&blocks)),
            },
            Chunk::DeleteColumn { x, blocks } => Chunk::InsertColumn {
                x,
                blocks: e::insert_column(&mut self.doc, x, Some(&blocks)),
            },
            Chunk::Resize(blocks) => {
                let before = e::get_all_blocks(&self.doc);
                self.doc.columns = blocks.columns;
                self.doc.rows = blocks.rows;
                self.doc.data = blocks.data;
                if self.doc.layers.len() == 1 {
                    self.doc.layers[0].data = self.doc.data.iter().map(|b| Some(*b)).collect();
                }
                self.pending_renders += 1;
                Chunk::Resize(before)
            }
            Chunk::ScrollUp => {
                e::scroll_canvas_down(&mut self.doc);
                Chunk::ScrollDown
            }
            Chunk::ScrollDown => {
                e::scroll_canvas_up(&mut self.doc);
                Chunk::ScrollUp
            }
            Chunk::ScrollLeft => {
                e::scroll_canvas_right(&mut self.doc);
                Chunk::ScrollRight
            }
            Chunk::ScrollRight => {
                e::scroll_canvas_left(&mut self.doc);
                Chunk::ScrollLeft
            }
        }
    }

    /// Apply a recorded step in reverse order, returning the inverse step. The text cursor is
    /// sent to where it was before (undo) or after (redo) the last edit that recorded a position.
    fn swap_cells(&mut self, cells: &[undo::UndoCell], redo: bool) -> Vec<undo::UndoCell> {
        let mut inverse = Vec::with_capacity(cells.len());
        for c in cells.iter().rev() {
            let i = self.doc.columns * c.y + c.x;
            if self.layered() {
                let layer = &mut self.doc.layers[self.active_layer].data;
                let cur = layer[i];
                inverse.push(match cur {
                    Some(b) => undo::UndoCell {
                        x: c.x,
                        y: c.y,
                        block: b,
                        transparent: false,
                        cursor: c.cursor,
                    },
                    None => undo::UndoCell {
                        x: c.x,
                        y: c.y,
                        block: BLANK,
                        transparent: true,
                        cursor: c.cursor,
                    },
                });
                layer[i] = if c.transparent { None } else { Some(c.block) };
                let composited = composite_cell_at(&self.doc.layers, i, self.extended());
                self.doc.data[i] = composited;
                self.queue(c.x, c.y, composited);
            } else {
                let cur = self.doc.data[i];
                inverse.push(undo::UndoCell {
                    x: c.x,
                    y: c.y,
                    block: cur,
                    transparent: false,
                    cursor: c.cursor,
                });
                self.doc.data[i] = c.block;
                if self.doc.layers.len() == 1 {
                    self.doc.layers[0].data[i] = Some(c.block);
                }
                self.queue(c.x, c.y, c.block);
            }
            if let Some(cu) = c.cursor {
                self.undo_cursor = Some(if redo {
                    (cu.post_x, cu.post_y)
                } else {
                    (cu.prev_x, cu.prev_y)
                });
            }
        }
        inverse
    }

    fn record(
        &mut self,
        x: usize,
        y: usize,
        block: Block,
        transparent: bool,
        cursor: Option<CursorUndo>,
    ) {
        if !matches!(self.undo.last(), Some(Chunk::Individual(_))) {
            self.start_undo();
        }
        if let Some(Chunk::Individual(cells)) = self.undo.last_mut() {
            cells.push(undo::UndoCell {
                x,
                y,
                block,
                transparent,
                cursor,
            });
        }
    }

    fn queue(&mut self, x: usize, y: usize, block: Block) {
        if self.collaborating {
            self.outbox.push((x, y, block));
        }
        let frame = self.current_frame;
        if let Some(c) = self.collab.as_mut() {
            c.draw(x, y, &block, frame);
        }
    }

    // ---- editing primitives ----

    /// Set one cell. `cursor` carries the text cursor's before/after position for the undo step.
    /// With mirror mode on, the horizontally opposite cell is set to the mirrored character.
    #[allow(clippy::too_many_arguments)]
    pub fn change_data(
        &mut self,
        x: i64,
        y: i64,
        code: u8,
        fg: u8,
        bg: u8,
        cursor: Option<CursorUndo>,
        mirrored: bool,
        ext: Ext,
    ) {
        if x < 0 || y < 0 || x >= self.doc.columns as i64 || y >= self.doc.rows as i64 {
            return;
        }
        let (ux, uy) = (x as usize, y as usize);
        let i = self.doc.columns * uy + ux;
        let block = Block {
            code,
            fg,
            bg,
            fg_rgb: ext.fg_rgb,
            bg_rgb: ext.bg_rgb,
            fg_idx: ext.fg_idx,
            bg_idx: ext.bg_idx,
        };
        if self.layered() {
            let prev = self.doc.layers[self.active_layer].data[i];
            match prev {
                Some(p) => self.record(ux, uy, p, false, cursor),
                None => self.record(ux, uy, BLANK, true, cursor),
            }
            self.doc.layers[self.active_layer].data[i] = Some(block);
            let composited = composite_cell_at(&self.doc.layers, i, self.extended());
            self.doc.data[i] = composited;
            self.queue(ux, uy, block);
        } else {
            let prev = self.doc.data[i];
            self.record(ux, uy, prev, false, cursor);
            self.doc.data[i] = block;
            if self.doc.layers.len() == 1 {
                self.doc.layers[0].data[i] = Some(block);
            }
            self.queue(ux, uy, block);
        }
        if self.mirror_mode && mirrored {
            let columns = self.doc.columns as i64;
            let opposing = columns / 2 - (x - (columns + 1) / 2) - 1;
            self.change_data(opposing, y, flip_code_x(code), fg, bg, None, false, ext);
        }
    }

    pub fn clear_at(&mut self, x: i64, y: i64, cursor: Option<CursorUndo>) {
        self.change_data(x, y, 32, 7, 0, cursor, true, Ext::NONE);
    }
}
