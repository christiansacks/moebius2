//! The TheDraw font picker: browse a folder of `.tdf` files, preview a line of text in the chosen
//! font, and hand it to the editor's Font tool. Mirrors `document/ui/font_panel.js`.

use crate::color_image;
use crate::filebrowser::{FileBrowser, Outcome};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, TextureHandle, TextureOptions, Vec2};
use libtextmode::document::{Block, Document, BLANK};
use libtextmode::render;
use libtextmode::tdf::{build_font_index, font_char_to_blocks, get_font, IndexEntry, TdfFont};
use moebius2_editor::Editor;
use std::path::{Path, PathBuf};

pub struct FontPicker {
    pub open: bool,
    root: PathBuf,
    dir: PathBuf,
    index: Vec<IndexEntry>,
    loaded: bool,
    search: String,
    preview_text: String,
    current: Option<(IndexEntry, TdfFont)>,
    texture: Option<TextureHandle>,
    preview_key: String,
    was_open: bool,
    browse: Option<Box<FileBrowser>>,
    scroll_to_current: bool,
}

impl FontPicker {
    pub fn new(tdf_dir: &str) -> FontPicker {
        FontPicker {
            open: false,
            root: PathBuf::from(tdf_dir),
            dir: PathBuf::from(tdf_dir),
            index: Vec::new(),
            loaded: false,
            search: String::new(),
            preview_text: String::new(),
            current: None,
            texture: None,
            preview_key: String::new(),
            was_open: false,
            browse: None,
            scroll_to_current: false,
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

    pub fn is_color_font(&self) -> bool {
        self.current.as_ref().is_some_and(|(_, f)| f.kind == 2)
    }

    /// Draw the dialog (legacy `#font_picker_dialog`). Returns the new TDF folder when the user
    /// chose one with Browse (to be saved).
    pub fn show(&mut self, ctx: &egui::Context, ed: &mut Editor) -> Option<String> {
        if !self.open {
            self.was_open = false;
            self.browse = None;
            return None;
        }
        let mut chosen = None;
        let just_opened = !self.was_open;
        self.was_open = true;
        if (!self.loaded || just_opened) && !self.root.as_os_str().is_empty() {
            if !self.loaded {
                let root = self.root.clone();
                self.navigate(&root);
            }
            if self.current.is_none() {
                if let Some(first) = self.index.iter().find(|e| !e.is_dir).cloned() {
                    self.select(ed, &first);
                }
            }
        }
        // Arrow keys step through the fonts wherever the focus is; Escape closes.
        if self.browse.is_none() {
            let (down, up, esc) = ctx.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                )
            });
            if down {
                self.step(ed, 1);
                self.scroll_to_current = true;
            }
            if up {
                self.step(ed, -1);
                self.scroll_to_current = true;
            }
            if esc {
                self.open = false;
            }
        }
        let frame = egui::Frame::new()
            .fill(Color32::from_rgb(0x1e, 0x20, 0x28))
            .stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(38)))
            .corner_radius(6.0)
            .shadow(egui::epaint::Shadow {
                offset: [0, 8],
                blur: 32,
                spread: 0,
                color: Color32::from_black_alpha(150),
            });
        let screen = ctx.content_rect();
        let size = Vec2::new(760.0, (screen.height() * 0.8).clamp(300.0, 470.0));
        let mut close = false;
        let mut browse_clicked = false;
        egui::Window::new("tdf_font_picker")
            .title_bar(false)
            .frame(frame)
            .fixed_size(size)
            .default_pos(screen.center() - size / 2.0)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let full = ui.max_rect();
                // header
                let head = Rect::from_min_size(full.min, Vec2::new(full.width(), 40.0));
                ui.painter().hline(
                    full.x_range(),
                    head.bottom(),
                    egui::Stroke::new(1.0, Color32::from_white_alpha(26)),
                );
                ui.painter().text(
                    head.left_center() + Vec2::new(14.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    "TDF Fonts",
                    egui::FontId::proportional(13.0),
                    Color32::from_gray(0xdd),
                );
                let close_rect = Rect::from_center_size(
                    head.right_center() - Vec2::new(24.0, 0.0),
                    Vec2::new(24.0, 22.0),
                );
                let close_resp = ui.interact(
                    close_rect,
                    ui.make_persistent_id("tdf_close"),
                    egui::Sense::click(),
                );
                if close_resp.hovered() {
                    ui.painter()
                        .rect_filled(close_rect, 3.0, Color32::from_white_alpha(26));
                }
                ui.painter().text(
                    close_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "✕",
                    egui::FontId::proportional(14.0),
                    if close_resp.hovered() {
                        Color32::WHITE
                    } else {
                        Color32::from_gray(0x88)
                    },
                );
                if close_resp.clicked() {
                    close = true;
                }
                let browse_rect = Rect::from_center_size(
                    head.right_center() - Vec2::new(120.0, 0.0),
                    Vec2::new(110.0, 24.0),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(browse_rect), |ui| {
                    if ui
                        .add_sized(browse_rect.size(), egui::Button::new("Browse folder…"))
                        .clicked()
                    {
                        browse_clicked = true;
                    }
                });
                // body
                let body = Rect::from_min_max(
                    Pos2::new(full.left(), head.bottom() + 1.0),
                    full.right_bottom(),
                );
                let left = Rect::from_min_size(body.min, Vec2::new(200.0, body.height()));
                ui.painter().vline(
                    left.right(),
                    body.y_range(),
                    egui::Stroke::new(1.0, Color32::from_white_alpha(26)),
                );
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(left.shrink2(Vec2::new(0.0, 0.0))),
                    |ui| self.left_pane(ui, ed),
                );
                let right = Rect::from_min_max(
                    Pos2::new(left.right() + 1.0, body.top()),
                    body.right_bottom(),
                )
                .shrink(10.0);
                ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
                    self.right_pane(ui, ed, just_opened)
                });
            });
        if browse_clicked {
            let start = if self.root.as_os_str().is_empty() {
                std::env::var("HOME").unwrap_or_default()
            } else {
                self.root()
            };
            self.browse = Some(Box::new(FileBrowser::new_dir(
                "Select TDF Fonts Folder",
                &start,
            )));
        }
        if let Some(b) = self.browse.as_mut() {
            match b.show(ctx) {
                Some(Outcome::Chosen(p)) => {
                    self.root = p.clone();
                    self.navigate(&p);
                    self.current = None;
                    if let Some(first) = self.index.iter().find(|e| !e.is_dir).cloned() {
                        self.select(ed, &first);
                    }
                    chosen = Some(self.root());
                    self.browse = None;
                }
                Some(Outcome::Cancelled) => self.browse = None,
                None => {}
            }
        }
        if close {
            self.open = false;
        }
        chosen
    }

    fn left_pane(&mut self, ui: &mut egui::Ui, ed: &mut Editor) {
        let rect = ui.max_rect();
        let search_rect = Rect::from_min_size(
            rect.min + Vec2::splat(8.0),
            Vec2::new(rect.width() - 16.0, 26.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(search_rect), |ui| {
            let before = self.search.clone();
            ui.add_sized(
                search_rect.size(),
                egui::TextEdit::singleline(&mut self.search).hint_text("Search fonts…"),
            );
            let _ = before;
        });
        let list = Rect::from_min_max(
            Pos2::new(rect.left(), search_rect.bottom() + 8.0),
            rect.right_bottom(),
        );
        let mut picked: Option<IndexEntry> = None;
        let mut up = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let note = |ui: &mut egui::Ui, t: &str| {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(t)
                                .italics()
                                .size(12.0)
                                .color(Color32::from_gray(0x66)),
                        );
                    };
                    if self.root.as_os_str().is_empty() {
                        note(ui, "Click \"Browse folder…\" to locate your TDF fonts");
                        return;
                    }
                    let item = |ui: &mut egui::Ui,
                                label: &str,
                                selected: bool,
                                dir: bool,
                                scroll: bool|
                     -> bool {
                        let (r, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 25.0),
                            egui::Sense::click(),
                        );
                        if selected {
                            ui.painter().rect_filled(
                                r,
                                0.0,
                                Color32::from_rgba_unmultiplied(96, 130, 200, 89),
                            );
                            if scroll {
                                resp.scroll_to_me(None);
                            }
                        } else if resp.hovered() {
                            ui.painter()
                                .rect_filled(r, 0.0, Color32::from_white_alpha(18));
                        }
                        let col = if selected || resp.hovered() {
                            Color32::WHITE
                        } else if dir {
                            Color32::from_rgb(0x7e, 0xb8, 0xf7)
                        } else {
                            Color32::from_gray(0xbb)
                        };
                        ui.painter().with_clip_rect(r).text(
                            Pos2::new(r.left() + 12.0, r.center().y),
                            egui::Align2::LEFT_CENTER,
                            label,
                            egui::FontId::proportional(12.0),
                            col,
                        );
                        resp.clicked()
                    };
                    if self.dir != self.root && item(ui, "[..]", false, true, false) {
                        up = true;
                    }
                    let current = self.current.as_ref().map(|(c, _)| c.clone());
                    let visible = self.visible();
                    if visible.is_empty() && self.search.is_empty() && self.dir == self.root {
                        note(ui, "No .TDF files found in that folder");
                    }
                    for e in visible {
                        let label = if e.is_dir {
                            format!("[{}]", e.name)
                        } else {
                            e.name.clone()
                        };
                        let sel = current.as_ref() == Some(&e);
                        if item(ui, &label, sel, e.is_dir, sel && self.scroll_to_current) {
                            picked = Some(e);
                        }
                    }
                });
        });
        self.scroll_to_current = false;
        if up {
            if let Some(parent) = self.dir.parent().map(Path::to_path_buf) {
                self.navigate(&parent);
            }
        }
        if let Some(e) = picked {
            self.select(ed, &e);
        }
    }

    fn right_pane(&mut self, ui: &mut egui::Ui, ed: &Editor, focus: bool) {
        let rect = ui.max_rect();
        let text_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 30.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(text_rect), |ui| {
            let r = ui.add_sized(
                text_rect.size(),
                egui::TextEdit::singleline(&mut self.preview_text).hint_text("Moebius Rulez"),
            );
            if focus {
                r.request_focus();
            }
        });
        let canvas = Rect::from_min_max(
            Pos2::new(rect.left(), text_rect.bottom() + 8.0),
            rect.right_bottom(),
        );
        ui.painter().rect_filled(canvas, 3.0, Color32::BLACK);
        self.paint_preview(ui, ed, canvas);
    }

    fn paint_preview(&mut self, ui: &mut egui::Ui, ed: &Editor, canvas: Rect) {
        let Some((entry, font)) = self.current.as_ref() else {
            ui.painter().text(
                canvas.center(),
                egui::Align2::CENTER_CENTER,
                "Select a font to preview",
                egui::FontId::monospace(12.0),
                Color32::from_gray(0x55),
            );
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
            self.texture = preview_document(text, font, ed).map(|doc| {
                let img = render::render(
                    &doc,
                    &render::Font::named("IBM VGA", false),
                    render::Mode::Ice,
                );
                let ci = color_image(&img);
                match self.texture.take() {
                    Some(mut t) => {
                        t.set(ci, TextureOptions::NEAREST);
                        t
                    }
                    None => ui
                        .ctx()
                        .load_texture("font_preview", ci, TextureOptions::NEAREST),
                }
            });
        }
        let painter = ui.painter().with_clip_rect(canvas);
        if let Some(t) = self.texture.as_ref() {
            // scaled to the full width of the preview area, drawn from the top
            let s = t.resolution_vec2();
            let w = canvas.width();
            let r = Rect::from_min_size(canvas.min, Vec2::new(w, (s.y * w / s.x).max(1.0)));
            painter.image(
                t.id(),
                r,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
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
        let galley = painter.layout_no_wrap(
            format!("{file}  ·  {rows} rows"),
            egui::FontId::monospace(13.0),
            Color32::from_rgba_unmultiplied(170, 170, 170, 230),
        );
        let box_rect = Rect::from_min_size(
            canvas.right_bottom() - galley.size() - Vec2::new(14.0 + 8.0, 14.0 + 3.0),
            galley.size() + Vec2::new(16.0, 6.0),
        );
        painter.rect_filled(box_rect, 3.0, Color32::from_black_alpha(166));
        painter.galley(box_rect.min + Vec2::new(8.0, 3.0), galley, Color32::WHITE);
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
