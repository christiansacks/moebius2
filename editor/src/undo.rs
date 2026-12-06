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

/// One undo step. Only cell-by-cell edits exist so far; canvas resizes and row/column
/// operations join them as those tools are ported.
#[derive(Debug, Clone)]
pub(crate) enum Chunk {
    Individual(Vec<UndoCell>),
}
