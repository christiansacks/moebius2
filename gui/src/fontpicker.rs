//! The TheDraw font picker: browse a folder of `.tdf` files, preview a line of text in the chosen
//! font, and hand it to the editor's Font tool. Mirrors `document/ui/font_panel.js`.

use crate::color_image;
use eframe::egui::{self, Color32, RichText, TextureHandle, TextureOptions, Vec2};
use libtextmode::document::{Block, Document, BLANK};
use libtextmode::render;
use libtextmode::tdf::{build_font_index, font_char_to_blocks, get_font, IndexEntry, TdfFont};
use moebius2_editor::Editor;
use std::path::{Path, PathBuf};

pub struct FontPicker {
    pub open: bool,
    root: PathBuf,
    dir: PathBuf,
    path_input: String,
    index: Vec<IndexEntry>,
    loaded: bool,
    search: String,
    preview_text: String,
    current: Option<(IndexEntry, TdfFont)>,
    texture: Option<TextureHandle>,
    preview_key: String,
    message: String,
}

impl FontPicker {
    pub fn new(tdf_dir: &str) -> FontPicker {
        FontPicker {
            open: false,
            root: PathBuf::from(tdf_dir),
            dir: PathBuf::from(tdf_dir),
            path_input: tdf_dir.to_string(),
            index: Vec::new(),
            loaded: false,
            search: String::new(),
            preview_text: String::new(),
            current: None,
            texture: None,
            preview_key: String::new(),
            message: String::new(),
        }
    }

    pub fn root(&self) -> String {
        self.root.to_string_lossy().to_string()
    }

    pub fn current_name(&self) -> Option<&str> {
        self.current.as_ref().map(|(_, f)| f.name.as_str())
    }

    fn navigate(&mut self, dir: &Path) {
        self.dir = dir.to_path_buf();
        self.index = build_font_index(dir);
        self.loaded = true;
        self.search.clear();
    }

    fn select(&mut self, ed: &mut Editor, entry: &IndexEntry) {
        if entry.is_dir {
            self.navigate(&entry.file.clone());
            return;
        }
        if let Some(font) = get_font(entry) {
            ed.set_font(Some(font.clone()));
            self.current = Some((entry.clone(), font));
            self.preview_key.clear();
        }
    }

    fn visible(&self) -> Vec<IndexEntry> {
        let lc = self.search.to_lowercase();
        self.index
            .iter()
            .filter(|e| lc.is_empty() || (!e.is_dir && e.name.to_lowercase().contains(&lc)))
            .cloned()
            .collect()
    }

    fn step(&mut self, ed: &mut Editor, dir: isize) {
        let fonts: Vec<IndexEntry> = self.visible().into_iter().filter(|e| !e.is_dir).collect();
        if fonts.is_empty() {
            return;
        }
        let at = self
            .current
            .as_ref()
            .and_then(|(c, _)| fonts.iter().position(|e| e == c))
            .map_or(-1, |i| i as isize);
        let next = (at + dir).clamp(0, fonts.len() as isize - 1) as usize;
        self.select(ed, &fonts[next]);
    }

    /// Draw the dialog. Returns the new TDF folder when the user chose one (to be saved).
    pub fn show(&mut self, ctx: &egui::Context, ed: &mut Editor) -> Option<String> {
        if !self.open {
            return None;
        }
        let mut chosen = None;
        if !self.loaded && !self.root.as_os_str().is_empty() {
            let root = self.root.clone();
            self.navigate(&root);
            if self.current.is_none() {
                if let Some(first) = self.index.iter().find(|e| !e.is_dir).cloned() {
                    self.select(ed, &first);
                }
            }
        }
        let mut open = true;
        egui::Window::new("Select Font")
            .open(&mut open)
            .collapsible(false)
            .default_width(460.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Folder");
                    let r = ui
                        .add(egui::TextEdit::singleline(&mut self.path_input).desired_width(300.0));
                    let go = ui.button("Load").clicked()
                        || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                    if go {
                        let p = PathBuf::from(self.path_input.trim());
                        if p.is_dir() {
                            self.root = p.clone();
                            self.navigate(&p);
                            self.message.clear();
                            chosen = Some(self.root());
                        } else {
                            self.message = "That folder does not exist".into();
                        }
                    }
                });
                if !self.message.is_empty() {
                    ui.label(RichText::new(&self.message).color(Color32::from_rgb(230, 120, 120)));
                }
                let search = ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Search fonts")
                        .desired_width(f32::INFINITY),
                );
                if search.has_focus() {
                    if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                        self.step(ed, 1);
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                        self.step(ed, -1);
                    }
                }
                let mut picked: Option<IndexEntry> = None;
                let mut up = false;
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.root.as_os_str().is_empty() {
                            ui.label(
                                RichText::new("Enter the folder that holds your TDF fonts")
                                    .italics(),
                            );
                        } else if self.dir != self.root
                            && ui.selectable_label(false, "[..]").clicked()
                        {
                            up = true;
                        }
                        let current = self.current.as_ref().map(|(c, _)| c.clone());
                        for e in self.visible() {
                            let label = if e.is_dir {
                                format!("[{}]", e.name)
                            } else {
                                e.name.clone()
                            };
                            if ui
                                .selectable_label(current.as_ref() == Some(&e), label)
                                .clicked()
                            {
                                picked = Some(e);
                            }
                        }
                    });
                if up {
                    if let Some(parent) = self.dir.parent().map(Path::to_path_buf) {
                        self.navigate(&parent);
                    }
                }
                if let Some(e) = picked {
                    self.select(ed, &e);
                }
                ui.separator();
                ui.add(
                    egui::TextEdit::singleline(&mut self.preview_text)
                        .hint_text("Moebius Rulez")
                        .desired_width(f32::INFINITY),
                );
                self.paint_preview(ui, ed);
            });
        if !open {
            self.open = false;
        }
        chosen
    }

    fn paint_preview(&mut self, ui: &mut egui::Ui, ed: &Editor) {
        let Some((entry, font)) = self.current.as_ref() else {
            ui.label(RichText::new("Select a font to preview").italics());
            return;
        };
        let text = if self.preview_text.is_empty() {
            "Moebius Rulez"
        } else {
            &self.preview_text
        };
        let c = ed.colors;
        let key = format!(
            "{}|{}|{}|{}|{:?}|{:?}",
            entry.file.display(),
            entry.font_index,
            text,
            c.fg * 16 + c.bg,
            c.fg_rgb,
            c.bg_rgb
        );
        if key != self.preview_key {
            self.preview_key = key;
            if let Some(doc) = preview_document(text, font, ed) {
                let img = render::render(
                    &doc,
                    &render::Font::named("IBM VGA", false),
                    render::Mode::Ice,
                );
                let ci = color_image(&img);
                match self.texture.as_mut() {
                    Some(t) => t.set(ci, TextureOptions::NEAREST),
                    None => {
                        self.texture = Some(ui.ctx().load_texture(
                            "font_preview",
                            ci,
                            TextureOptions::NEAREST,
                        ))
                    }
                }
            } else {
                self.texture = None;
            }
        }
        let width = ui.available_width();
        match self.texture.as_ref() {
            Some(t) => {
                let s = t.resolution_vec2();
                let scale = width / s.x;
                ui.image((t.id(), Vec2::new(width, (s.y * scale).max(1.0))));
            }
            None => {
                ui.allocate_space(Vec2::new(width, 40.0));
            }
        }
        let rows = font
            .chars
            .values()
            .map(Vec::len)
            .max()
            .unwrap_or(usize::from(font.block_size));
        let file = entry
            .file
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default();
        ui.label(
            RichText::new(format!("{}  ·  {file}  ·  {rows} rows", font.name))
                .size(11.0)
                .color(Color32::from_gray(140)),
        );
    }
}

/// One line of text in a font, as a small document (the legacy `build_font_preview_doc`).
fn preview_document(text: &str, font: &TdfFont, ed: &Editor) -> Option<Document> {
    let block_size = if font.block_size == 0 {
        8
    } else {
        usize::from(font.block_size)
    };
    let spacing = usize::from(font.spacing);
    let is_color = font.kind == 2;
    let c = ed.colors;
    let mut stamps = Vec::new();
    let mut total = 0usize;
    for ch in text.chars() {
        let rows = u8::try_from(ch as u32)
            .ok()
            .and_then(|b| font.chars.get(&b))
            .filter(|r| !r.is_empty());
        match rows {
            Some(rows) => {
                let s = font_char_to_blocks(
                    rows,
                    font.block_size,
                    c.fg,
                    c.bg,
                    is_color,
                    c.fg_rgb,
                    c.bg_rgb,
                );
                total += s.columns + spacing;
                stamps.push(Some(s));
            }
            None => {
                total += spacing.max(1);
                stamps.push(None);
            }
        }
    }
    if total == 0 {
        return None;
    }
    let mut doc = Document::new(total, block_size);
    let mut x = 0;
    for s in stamps {
        let Some(s) = s else {
            x += spacing.max(1);
            continue;
        };
        for r in 0..s.rows.min(block_size) {
            for col in 0..s.columns {
                if let Some(b) = s.data[r * s.columns + col] {
                    doc.data[r * total + x + col] = b;
                }
            }
        }
        x += s.columns + spacing;
    }
    let _: Block = BLANK;
    Some(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use libtextmode::tdf::TdfCell;
    use std::collections::BTreeMap;

    #[test]
    fn preview_lays_glyphs_side_by_side_with_spacing() {
        let cell = |code| TdfCell { code, fg: 7, bg: 0 };
        let mut chars = BTreeMap::new();
        chars.insert(b'A', vec![vec![cell(65), cell(66)], vec![cell(67)]]);
        let font = TdfFont {
            name: "T".into(),
            kind: 1,
            spacing: 1,
            block_size: 3,
            chars,
        };
        let ed = Editor::new(Document::new(10, 5));
        let doc = preview_document("A A", &font, &ed).unwrap();
        // glyph (2 wide + 1 spacing) + space (spacing 1) + glyph (3)
        assert_eq!((doc.columns, doc.rows), (7, 3));
        assert_eq!(doc.data[0].code, 65);
        assert_eq!(doc.data[1].code, 66);
        assert_eq!(doc.data[7].code, 67);
        assert_eq!(doc.data[4].code, 65);
        assert!(preview_document("", &font, &ed).is_none());
    }
}
