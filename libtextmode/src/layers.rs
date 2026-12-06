//! Layers and animation frames, plus compositing.

use crate::blend::{composite_block, NORMAL};
use crate::document::{Block, BLANK};
use crate::json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub opacity: f64,
    pub blend_mode: String,
    pub offset_x: i64,
    pub offset_y: i64,
    /// `columns * rows` cells; `None` is a transparent cell.
    pub data: Vec<Option<Block>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub delay_ms: f64,
    pub reveal: String,
    /// Kept as raw JSON: the legacy files store it untyped.
    pub scene_break: Option<Value>,
    pub layers: Vec<Layer>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Animation {
    pub fps: f64,
    pub frames: Vec<Frame>,
}

pub fn make_layer(name: &str, columns: usize, rows: usize) -> Layer {
    Layer {
        name: name.to_string(),
        visible: true,
        locked: false,
        opacity: 1.0,
        blend_mode: NORMAL.to_string(),
        offset_x: 0,
        offset_y: 0,
        data: vec![None; columns * rows],
    }
}

pub fn composite_cell_at(layers: &[Layer], i: usize, extended: bool) -> Block {
    let mut cell: Option<Block> = None;
    for layer in layers.iter().filter(|l| l.visible) {
        let top = layer.data.get(i).copied().flatten();
        cell = composite_block(top, cell, layer.opacity, &layer.blend_mode, extended);
    }
    cell.unwrap_or(BLANK)
}

pub fn composite_layers(
    layers: &[Layer],
    columns: usize,
    rows: usize,
    extended: bool,
) -> Vec<Block> {
    (0..columns * rows)
        .map(|i| composite_cell_at(layers, i, extended))
        .collect()
}
