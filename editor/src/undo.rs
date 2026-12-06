use libtextmode::document::Block;

/// Where the text cursor was before and after an edit, so undo can put it back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorUndo {
    pub prev_x: i64,
    pub prev_y: i64,
    pub post_x: i64,
    pub post_y: i64,
}

#[derive(Debug, Clone)]
pub(crate) struct UndoCell {
    pub x: usize,
    pub y: usize,
    pub block: Block,
    /// The cell was transparent on a layer (restoring it empties the cell again).
    pub transparent: bool,
    pub cursor: Option<CursorUndo>,
}

/// One undo step. Structural edits store the row/column they pushed off the canvas.
#[derive(Debug, Clone)]
pub(crate) enum Chunk {
    Individual(Vec<UndoCell>),
    InsertRow {
        y: usize,
        blocks: Vec<Block>,
    },
    DeleteRow {
        y: usize,
        blocks: Vec<Block>,
    },
    InsertColumn {
        x: usize,
        blocks: Vec<Block>,
    },
    DeleteColumn {
        x: usize,
        blocks: Vec<Block>,
    },
    /// The whole canvas as it was before a resize.
    Resize(libtextmode::document::Blocks),
    ScrollUp,
    ScrollDown,
    ScrollLeft,
    ScrollRight,
}
