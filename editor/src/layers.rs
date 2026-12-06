//! Layers and animation frames: adding, ordering and merging layers, and moving between frames.
//!
//! A document without a layer list is a single layer; the first layer operation gives it a
//! Background layer holding its cells. While a document is an animation, `doc.layers` holds the
//! frame being edited and the other frames keep theirs in `doc.animation`.

use crate::Editor;
use libtextmode::blend::composite_block;
use libtextmode::document::{Block, BLANK};
use libtextmode::json::Value;
use libtextmode::layers::{composite_layers, make_layer, Animation, Frame, Layer};

impl Editor {
    /// Give a plain document its Background layer.
    pub fn ensure_layers(&mut self) {
        if self.doc.layers.is_empty() {
            let mut bg = make_layer("Background", self.doc.columns, self.doc.rows);
            bg.data = self.doc.data.iter().map(|b| Some(*b)).collect();
            self.doc.layers.push(bg);
        }
    }

    /// Number of layers (a plain document has one).
    pub fn layer_count(&self) -> usize {
        self.doc.layers.len().max(1)
    }

    /// Rebuild the flat cells from the layers.
    pub fn recomposite_all(&mut self) {
        if self.doc.layers.len() == 1 {
            self.doc.data = self.doc.layers[0]
                .data
                .iter()
                .map(|c| c.unwrap_or(BLANK))
                .collect();
        } else {
            let ext = self.extended();
            self.doc.data =
                composite_layers(&self.doc.layers, self.doc.columns, self.doc.rows, ext);
        }
    }

    pub fn set_active_layer(&mut self, idx: i64) {
        if idx < 0 || idx as usize >= self.layer_count() {
            return;
        }
        self.ensure_layers();
        self.active_layer = idx as usize;
        self.reset_undos();
    }

    /// Detach the cells of a single-layer document from its layer (the legacy editor shares
    /// them; here that is a no-op, as the flat cells are already separate).
    fn layer_exists(&mut self, idx: i64) -> bool {
        self.ensure_layers();
        idx >= 0 && (idx as usize) < self.doc.layers.len()
    }

    /// Add an empty layer on top and make it the active one (clears undo).
    pub fn add_layer(&mut self, name: Option<&str>) {
        self.ensure_layers();
        let name = name.map_or_else(
            || format!("Layer {}", self.doc.layers.len() + 1),
            str::to_string,
        );
        let layer = make_layer(&name, self.doc.columns, self.doc.rows);
        self.doc.layers.push(layer);
        self.active_layer = self.doc.layers.len() - 1;
        self.reset_undos();
    }

    pub fn duplicate_layer(&mut self) {
        self.ensure_layers();
        let mut copy = self.doc.layers[self.active_layer].clone();
        copy.name = format!("{} copy", copy.name);
        self.doc.layers.insert(self.active_layer + 1, copy);
        self.active_layer += 1;
        self.reset_undos();
        self.recomposite_all();
    }

    pub fn delete_layer(&mut self, idx: i64) {
        self.ensure_layers();
        if self.doc.layers.len() <= 1 || !self.layer_exists(idx) {
            return;
        }
        self.doc.layers.remove(idx as usize);
        if self.active_layer >= self.doc.layers.len() {
            self.active_layer = self.doc.layers.len() - 1;
        }
        self.reset_undos();
        self.recomposite_all();
    }

    pub fn move_layer_up(&mut self, idx: i64) {
        self.ensure_layers();
        if idx < 0 || idx + 1 >= self.doc.layers.len() as i64 {
            return;
        }
        let i = idx as usize;
        self.doc.layers.swap(i, i + 1);
        if self.active_layer == i {
            self.active_layer = i + 1;
        } else if self.active_layer == i + 1 {
            self.active_layer = i;
        }
        self.recomposite_all();
    }

    pub fn move_layer_down(&mut self, idx: i64) {
        self.ensure_layers();
        if idx <= 0 || idx as usize >= self.doc.layers.len() {
            return;
        }
        let i = idx as usize;
        self.doc.layers.swap(i - 1, i);
        if self.active_layer == i {
            self.active_layer = i - 1;
        } else if self.active_layer == i - 1 {
            self.active_layer = i;
        }
        self.recomposite_all();
    }

    pub fn move_layer_to(&mut self, from: i64, to: i64) {
        self.ensure_layers();
        let n = self.doc.layers.len() as i64;
        if from == to || from < 0 || to < 0 || from >= n || to >= n {
            return;
        }
        let layer = self.doc.layers.remove(from as usize);
        self.doc.layers.insert(to as usize, layer);
        let a = self.active_layer as i64;
        if a == from {
            self.active_layer = to as usize;
        } else if from < to && a > from && a <= to {
            self.active_layer -= 1;
        } else if from > to && a >= to && a < from {
            self.active_layer += 1;
        }
        self.reset_undos();
        self.recomposite_all();
    }

    pub fn rename_layer(&mut self, idx: i64, name: &str) {
        if self.layer_exists(idx) {
            self.doc.layers[idx as usize].name = name.to_string();
        }
    }

    pub fn set_layer_visible(&mut self, idx: i64, visible: bool) {
        if self.layer_exists(idx) {
            self.doc.layers[idx as usize].visible = visible;
            self.recomposite_all();
        }
    }

    pub fn set_layer_locked(&mut self, idx: i64, locked: bool) {
        if self.layer_exists(idx) {
            self.doc.layers[idx as usize].locked = locked;
        }
    }

    pub fn set_layer_opacity(&mut self, idx: i64, opacity: f64) {
        if self.layer_exists(idx) {
            self.doc.layers[idx as usize].opacity = opacity.clamp(0.0, 1.0);
            self.recomposite_all();
        }
    }

    pub fn set_layer_blend_mode(&mut self, idx: i64, mode: &str) {
        if self.layer_exists(idx) {
            self.doc.layers[idx as usize].blend_mode = mode.to_string();
            self.recomposite_all();
        }
    }

    pub fn merge_layer_down(&mut self, idx: i64) {
        if idx <= 0 || !self.layer_exists(idx) {
            return;
        }
        let ext = self.extended();
        let top = self.doc.layers.remove(idx as usize);
        let bot = &mut self.doc.layers[idx as usize - 1];
        for i in 0..bot.data.len() {
            bot.data[i] = Some(
                composite_block(top.data[i], bot.data[i], top.opacity, &top.blend_mode, ext)
                    .unwrap_or(BLANK),
            );
        }
        if self.active_layer >= self.doc.layers.len() {
            self.active_layer = self.doc.layers.len() - 1;
        }
        self.reset_undos();
        self.recomposite_all();
    }

    /// Merge every layer into one Background layer.
    pub fn merge_all_layers(&mut self) {
        self.ensure_layers();
        let ext = self.extended();
        let merged: Vec<Block> =
            composite_layers(&self.doc.layers, self.doc.columns, self.doc.rows, ext);
        let mut bg = make_layer("Background", self.doc.columns, self.doc.rows);
        bg.data = merged.iter().map(|b| Some(*b)).collect();
        self.doc.layers = vec![bg];
        self.doc.data = merged;
        self.active_layer = 0;
        self.reset_undos();
    }

    pub fn flatten(&mut self) {
        self.merge_all_layers();
    }

    // ---- animation ----

    /// Store the frame being edited back into the animation.
    pub(crate) fn sync_frame(&mut self) {
        let cur = self.current_frame;
        if let Some(anim) = self.doc.animation.as_mut() {
            if let Some(f) = anim.frames.get_mut(cur) {
                f.layers = self.doc.layers.clone();
            }
        }
    }

    /// The layers of a frame (the live ones for the frame being edited).
    pub fn frame_layers(&self, idx: usize) -> Option<&[Layer]> {
        let anim = self.doc.animation.as_ref()?;
        if idx == self.current_frame {
            return Some(&self.doc.layers);
        }
        anim.frames.get(idx).map(|f| f.layers.as_slice())
    }

    pub fn frame_count(&self) -> usize {
        self.doc.animation.as_ref().map_or(0, |a| a.frames.len())
    }

    pub fn enable_animation_mode(&mut self) {
        if self.doc.animation.is_some() {
            return;
        }
        self.ensure_layers();
        self.doc.animation = Some(Animation {
            fps: 8.0,
            frames: vec![Frame {
                delay_ms: 0.0,
                reveal: String::new(),
                scene_break: Some(Value::Bool(true)),
                layers: self.doc.layers.clone(),
            }],
        });
        self.current_frame = 0;
        self.collab_note("doc.animation_changed", vec![]);
    }

    pub fn disable_animation_mode(&mut self) {
        if self.doc.animation.take().is_some() {
            self.current_frame = 0;
            self.collab_note("doc.animation_changed", vec![]);
        }
    }

    /// Show a frame without saving the one being left (used after frames were rearranged).
    pub(crate) fn load_frame(&mut self, idx: usize) {
        let Some(anim) = self.doc.animation.as_ref() else {
            return;
        };
        if idx >= anim.frames.len() {
            return;
        }
        self.current_frame = idx;
        self.doc.layers = anim.frames[idx].layers.clone();
        self.active_layer = self.active_layer.min(self.doc.layers.len() - 1);
        self.reset_undos();
        self.recomposite_all();
    }

    pub fn goto_frame(&mut self, idx: i64) {
        let Some(anim) = self.doc.animation.as_ref() else {
            return;
        };
        if idx < 0 || idx as usize >= anim.frames.len() {
            return;
        }
        self.sync_frame();
        self.load_frame(idx as usize);
        self.pending_renders += 1;
    }

    pub fn clone_frame(&mut self, idx: i64) {
        if self.doc.animation.is_none() || idx < 0 || idx as usize >= self.frame_count() {
            return;
        }
        self.sync_frame();
        let anim = self.doc.animation.as_mut().unwrap();
        let src = &anim.frames[idx as usize];
        let clone = Frame {
            layers: src.layers.clone(),
            delay_ms: src.delay_ms,
            reveal: String::new(),
            scene_break: Some(Value::Bool(false)),
        };
        let delay = src.delay_ms;
        let cells: Vec<Block> = src.layers[0]
            .data
            .iter()
            .map(|c| c.unwrap_or(BLANK))
            .collect();
        anim.frames.insert(idx as usize + 1, clone);
        self.load_frame(idx as usize + 1);
        self.pending_renders += 1;
        self.collab_note("doc.animation_changed", vec![]);
        let (columns, rows) = (self.doc.columns, self.doc.rows);
        if let Some(c) = self.collab.as_mut().filter(|c| c.animation_server) {
            let doc = Value::Obj(vec![
                ("columns".into(), Value::Num(columns as f64)),
                ("rows".into(), Value::Num(rows as f64)),
                (
                    "compressed_data".into(),
                    libtextmode::edit::compress_cells(&cells),
                ),
            ]);
            c.frame_clone(idx, delay, doc);
        }
    }

    pub fn add_blank_frame(&mut self, after_idx: i64, scene_break: bool) {
        if self.doc.animation.is_none() || after_idx < -1 || after_idx >= self.frame_count() as i64
        {
            return;
        }
        self.sync_frame();
        let mut bg = make_layer("Background", self.doc.columns, self.doc.rows);
        bg.data = vec![Some(BLANK); bg.data.len()];
        let anim = self.doc.animation.as_mut().unwrap();
        anim.frames.insert(
            (after_idx + 1) as usize,
            Frame {
                layers: vec![bg],
                delay_ms: 0.0,
                reveal: String::new(),
                scene_break: Some(Value::Bool(scene_break)),
            },
        );
        self.load_frame((after_idx + 1) as usize);
        self.pending_renders += 1;
        self.collab_note("doc.animation_changed", vec![]);
        if let Some(c) = self.collab.as_mut().filter(|c| c.animation_server) {
            c.frame_add(after_idx, scene_break);
        }
    }

    pub fn delete_frame(&mut self, idx: i64) {
        let n = self.frame_count() as i64;
        if n <= 1 || idx < 0 || idx >= n {
            return;
        }
        self.sync_frame();
        let anim = self.doc.animation.as_mut().unwrap();
        anim.frames.remove(idx as usize);
        let new_idx = (idx as usize).min(anim.frames.len() - 1);
        self.load_frame(new_idx);
        self.pending_renders += 1;
        self.collab_note("doc.animation_changed", vec![]);
        if let Some(c) = self.collab.as_mut().filter(|c| c.animation_server) {
            c.frame_delete(idx);
        }
    }

    pub fn move_frame(&mut self, from: i64, drop_before: i64) {
        let n = self.frame_count() as i64;
        if self.doc.animation.is_none() || from < 0 || from >= n {
            return;
        }
        if drop_before == from || drop_before == from + 1 || drop_before < 0 || drop_before > n {
            return;
        }
        self.sync_frame();
        let anim = self.doc.animation.as_mut().unwrap();
        let frame = anim.frames.remove(from as usize);
        let insert_at = if drop_before > from {
            drop_before - 1
        } else {
            drop_before
        } as usize;
        anim.frames.insert(insert_at, frame);
        self.load_frame(insert_at);
        self.pending_renders += 1;
        self.collab_note("doc.animation_changed", vec![]);
        if let Some(c) = self.collab.as_mut().filter(|c| c.animation_server) {
            c.frame_move(from, drop_before);
        }
    }

    pub fn set_frame_delay(&mut self, idx: i64, delay_ms: f64) {
        let Some(f) = self.frame_mut(idx) else { return };
        f.delay_ms = delay_ms.max(0.0);
        self.collab_note("doc.animation_changed", vec![]);
        if let Some(c) = self.collab.as_mut().filter(|c| c.animation_server) {
            c.frame_meta(idx, vec![("delay_ms", Value::Num(delay_ms))]);
        }
    }

    pub fn set_frame_reveal(&mut self, idx: i64, reveal: &str) {
        let Some(f) = self.frame_mut(idx) else { return };
        f.reveal = reveal.to_string();
        self.collab_note("doc.animation_changed", vec![]);
        if let Some(c) = self.collab.as_mut().filter(|c| c.animation_server) {
            c.frame_meta(idx, vec![("reveal", Value::Str(reveal.to_string()))]);
        }
    }

    pub fn set_scene_break(&mut self, idx: i64, value: bool) {
        if idx == 0 {
            return;
        }
        let Some(f) = self.frame_mut(idx) else { return };
        f.scene_break = Some(Value::Bool(value));
        self.collab_note("doc.animation_changed", vec![]);
        if let Some(c) = self.collab.as_mut().filter(|c| c.animation_server) {
            c.frame_meta(idx, vec![("scene_break", Value::Bool(value))]);
        }
    }

    pub fn set_animation_fps(&mut self, fps: f64) {
        let Some(a) = self.doc.animation.as_mut() else {
            return;
        };
        a.fps = fps.clamp(1.0, 60.0);
        self.collab_note("doc.animation_changed", vec![]);
    }

    fn frame_mut(&mut self, idx: i64) -> Option<&mut Frame> {
        let anim = self.doc.animation.as_mut()?;
        if idx < 0 {
            return None;
        }
        anim.frames.get_mut(idx as usize)
    }
}
