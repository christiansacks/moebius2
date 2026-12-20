//! The menu bar, keyboard accelerators and the commands behind them (legacy `menu.js`).

use crate::filebrowser::FileBrowser;
use crate::font_menu::FONT_MENU;
use crate::prefs::Prefs;
use crate::prefsdialog::PrefsDialog;
use crate::{App, Dialog, PathKind, Pending, DEFAULT_FKEYS};
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};
use libtextmode::document::BLANK;
use libtextmode::document::{Document, EncodeOptions};
use moebius2_editor::Clip;

pub const OPEN_EXTS: &[&str] = &[
    "ans", "xb", "bin", "diz", "asc", "txt", "nfo", "mob", "icy", "msg",
];
use libtextmode::formats::{self, Format};
use moebius2_editor::{Colors, CursorMode, LineCommand, ScrollDir};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cmd {
    New,
    NewCurrent,
    Open,
    OpenCurrent,
    Save,
    SaveAs,
    SaveWithoutSauce,
    ShareOnline,
    Duplicate,
    Revert,
    ShowInFolder,
    ExportPng,
    ExportApng,
    ExportUtf8,
    EditSauce,
    Quit,
    ImportSelection,
    ExportSelection,
    Crop,
    RemoveIce,
    Preferences,
    SelectAttribute,
    OpenReference,
    ToggleReference,
    ClearReference,
    ToggleInsert,
    ToggleOverwrite,
    ToggleMirror,
    PasteAsSelection,
    Line(LineCommandId),
    InsertRow,
    DeleteRow,
    InsertColumn,
    DeleteColumn,
    Scroll(ScrollId),
    CanvasSize,
    SelectAll,
    Deselect,
    StartSelection,
    MoveBlock,
    CopyBlock,
    FillSelection,
    EraseSelection,
    Stamp,
    Place,
    Rotate,
    FlipX,
    FlipY,
    Center,
    Tool(ToolId),
    ZoomIn,
    ZoomOut,
    ActualSize,
    PrevCharSet,
    NextCharSet,
    DefaultCharSet,
    BrushBigger,
    BrushSmaller,
    BrushReset,
    Use9px,
    AttributeUnderCursor,
    PrevFg,
    NextFg,
    PrevBg,
    NextBg,
    DefaultColor,
    SwitchColors,
    IceColors,
    ExtendedColors,
    XtermBase16,
    ChooseFont,
    Connect,
    ToggleStatus,
    ToggleToolbar,
    TogglePreview,
    ToggleLayersPanel,
    ToggleAnimation,
    ToggleChat,
    ScrollWithCursor,
    Fullscreen,
    LayerAdd,
    LayerDuplicate,
    LayerDelete,
    LayerUp,
    LayerDown,
    MergeDown,
    Flatten,
    OpTransparent,
    OpOver,
    OpUnderneath,
    About,
    Art(ArtId),
    Url(&'static str),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ArtId {
    Cheatsheet,
    Numpad,
    Acknowledgements,
    Changelog,
}

/// `LineCommand` and `ScrollDir` are not `PartialEq` in the engine; these mirror them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LineCommandId {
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScrollId {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToolId {
    Keyboard,
    Brush,
    Shifter,
    Fill,
}

const CTRL: Modifiers = Modifiers::COMMAND;

fn sc(m: Modifiers, k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(m, k)
}

/// Accelerators the editor's own keyboard handling does not cover. Longer modifier lists first.
fn shortcuts() -> Vec<(KeyboardShortcut, Cmd)> {
    use Cmd::*;
    let ca = Modifiers::COMMAND | Modifiers::ALT;
    let cs = Modifiers::COMMAND | Modifiers::SHIFT;
    let mut list = vec![
        (sc(cs, Key::S), SaveAs),
        (sc(cs, Key::E), ExportPng),
        (sc(cs, Key::U), ExportUtf8),
        (sc(cs, Key::X), SwitchColors),
        (sc(ca, Key::C), CanvasSize),
        (sc(ca, Key::O), ToggleOverwrite),
        (sc(ca, Key::M), ToggleMirror),
        (sc(ca, Key::V), PasteAsSelection),
        (sc(ca, Key::Num0), ActualSize),
        (sc(ca, Key::ArrowUp), Scroll(ScrollId::Up)),
        (sc(ca, Key::ArrowDown), Scroll(ScrollId::Down)),
        (sc(ca, Key::ArrowLeft), Scroll(ScrollId::Left)),
        (sc(ca, Key::ArrowRight), Scroll(ScrollId::Right)),
        (sc(CTRL, Key::N), New),
        (sc(ca, Key::N), NewCurrent),
        (sc(cs, Key::Comma), Preferences),
        (sc(Modifiers::ALT, Key::A), SelectAttribute),
        (sc(CTRL, Key::K), Crop),
        (sc(CTRL, Key::O), Open),
        (sc(cs, Key::O), OpenCurrent),
        (sc(CTRL, Key::S), Save),
        (sc(CTRL, Key::I), EditSauce),
        (sc(CTRL, Key::E), IceColors),
        (sc(cs, Key::Y), XtermBase16),
        // Ctrl+Shift+= / Ctrl++ and Ctrl+Shift+- zoom the canvas too (egui's own interface zoom is off)
        (sc(cs, Key::Equals), ZoomIn),
        (sc(cs, Key::Plus), ZoomIn),
        (sc(cs, Key::Minus), ZoomOut),
        (sc(CTRL, Key::F), Use9px),
        (sc(CTRL, Key::D), DefaultColor),
        (sc(CTRL, Key::Equals), ZoomIn),
        (sc(CTRL, Key::Plus), ZoomIn),
        (sc(CTRL, Key::Minus), ZoomOut),
        (sc(CTRL, Key::ArrowUp), PrevFg),
        (sc(CTRL, Key::ArrowDown), NextFg),
        (sc(CTRL, Key::ArrowLeft), PrevBg),
        (sc(CTRL, Key::ArrowRight), NextBg),
        (sc(Modifiers::ALT, Key::L), Line(LineCommandId::LeftJustify)),
        (
            sc(Modifiers::ALT, Key::R),
            Line(LineCommandId::RightJustify),
        ),
        (sc(Modifiers::ALT, Key::C), Line(LineCommandId::Center)),
        (sc(Modifiers::ALT, Key::E), Line(LineCommandId::EraseLine)),
        (
            sc(Modifiers::ALT, Key::Home),
            Line(LineCommandId::EraseToStartOfLine),
        ),
        (
            sc(Modifiers::ALT, Key::End),
            Line(LineCommandId::EraseToEndOfLine),
        ),
        (
            sc(Modifiers::ALT, Key::PageUp),
            Line(LineCommandId::EraseToStartOfColumn),
        ),
        (
            sc(Modifiers::ALT, Key::PageDown),
            Line(LineCommandId::EraseToEndOfColumn),
        ),
        (sc(Modifiers::ALT, Key::U), AttributeUnderCursor),
        (sc(Modifiers::ALT, Key::B), StartSelection),
        (sc(Modifiers::ALT, Key::Equals), BrushBigger),
        (sc(Modifiers::ALT, Key::Minus), BrushSmaller),
        (sc(Modifiers::ALT, Key::Num0), BrushReset),
        (sc(cs, Key::T), ChooseFont),
        (sc(cs, Key::A), ExportApng),
        (sc(cs, Key::L), ToggleLayersPanel),
        (sc(cs, Key::M), ToggleAnimation),
        (sc(cs, Key::N), LayerAdd),
        (sc(cs, Key::D), MergeDown),
        (sc(cs, Key::F), Flatten),
        (sc(ca, Key::P), TogglePreview),
        (sc(ca, Key::S), Connect),
        (sc(ca, Key::F), Fullscreen),
        (sc(CTRL, Key::J), LayerDuplicate),
        (sc(CTRL, Key::PageUp), LayerUp),
        (sc(CTRL, Key::PageDown), LayerDown),
        (sc(CTRL, Key::OpenBracket), ToggleChat),
        (sc(CTRL, Key::R), ScrollWithCursor),
        (sc(CTRL, Key::T), ToggleToolbar),
        (sc(CTRL, Key::Tab), ToggleReference),
        (sc(CTRL, Key::Comma), PrevCharSet),
        (sc(CTRL, Key::Period), NextCharSet),
        (sc(CTRL, Key::Slash), DefaultCharSet),
        (sc(CTRL, Key::Slash), ToggleStatus),
        (
            sc(Modifiers::ALT | Modifiers::SHIFT, Key::E),
            Line(LineCommandId::EraseColumn),
        ),
        (sc(Modifiers::NONE, Key::Insert), ToggleInsert),
        // single-key accelerators: only live in the modes where the legacy menu enables them
        (sc(Modifiers::NONE, Key::C), CopyBlock),
        (sc(Modifiers::NONE, Key::M), MoveBlock),
        (sc(Modifiers::NONE, Key::F), FillSelection),
        (sc(Modifiers::NONE, Key::E), EraseSelection),
        (sc(Modifiers::NONE, Key::S), Stamp),
        (sc(Modifiers::NONE, Key::Enter), Place),
        (sc(Modifiers::NONE, Key::R), Rotate),
        (sc(Modifiers::NONE, Key::X), FlipX),
        (sc(Modifiers::NONE, Key::Y), FlipY),
        (sc(Modifiers::NONE, Key::Equals), Center),
        (sc(Modifiers::NONE, Key::T), OpTransparent),
        (sc(Modifiers::NONE, Key::O), OpOver),
        (sc(Modifiers::NONE, Key::U), OpUnderneath),
        (sc(Modifiers::NONE, Key::K), Tool(ToolId::Keyboard)),
        (sc(Modifiers::NONE, Key::B), Tool(ToolId::Brush)),
        (sc(Modifiers::NONE, Key::I), Tool(ToolId::Shifter)),
        (sc(Modifiers::NONE, Key::P), Tool(ToolId::Fill)),
    ];
    // egui ignores an extra Shift when matching, so more specific shortcuts must be tried first
    let weight = |m: Modifiers| u8::from(m.command || m.ctrl) + u8::from(m.alt) + u8::from(m.shift);
    list.sort_by_key(|(s, _)| std::cmp::Reverse(weight(s.modifiers)));
    list
}

impl App {
    /// Consume this frame's accelerators (before the editor sees the keys).
    pub(crate) fn run_shortcuts(&mut self, ctx: &egui::Context) {
        if !matches!(self.dialog, Dialog::None) || ctx.egui_wants_keyboard_input() {
            return;
        }
        for (shortcut, cmd) in shortcuts() {
            if !self.shortcut_enabled(cmd) {
                continue;
            }
            if ctx.input_mut(|i| i.consume_shortcut(&shortcut)) {
                if shortcut.modifiers == Modifiers::NONE {
                    // the key's text must not also be typed into the canvas
                    ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
                }
                self.run(cmd);
            }
        }
    }

    /// The legacy menu enables and disables accelerators with the tool and cursor mode; the
    /// single-letter ones would otherwise swallow typing.
    fn shortcut_enabled(&self, cmd: Cmd) -> bool {
        use moebius2_editor::Tool;
        use Cmd::*;
        let mode = self.ed.cursor.mode;
        let tool = self.ed.tool;
        let selecting = tool == Some(Tool::Select) && mode == CursorMode::Selection;
        let operating = mode == CursorMode::Operation;
        let editing =
            (tool == Some(Tool::Select) && mode == CursorMode::Editing) || tool == Some(Tool::Font);
        match cmd {
            MoveBlock | CopyBlock | FillSelection | EraseSelection => selecting,
            Stamp | Place | Rotate | FlipX | FlipY | Center | OpTransparent | OpOver
            | OpUnderneath => operating,
            Tool(_) => !matches!(tool, Some(Tool::Select) | Some(Tool::Font)),
            PrevCharSet | NextCharSet | DefaultCharSet | Line(_) | Scroll(_) => editing,
            ToggleStatus => !editing,
            ToggleInsert => true,
            _ => true,
        }
    }

    pub(crate) fn handle_path(&mut self, kind: PathKind, path: &str) {
        match kind {
            PathKind::ReferenceImage => return self.load_reference(path),
            PathKind::ImportSelection => {
                match crate::load_document(path) {
                    Ok(doc) => {
                        self.ed.start_tool(moebius2_editor::Tool::Select);
                        let blocks = libtextmode::document::Blocks {
                            columns: doc.columns,
                            rows: doc.rows,
                            data: doc.data,
                        };
                        self.ed.set_operation_mode(Clip::from_blocks(&blocks));
                    }
                    Err(e) => self.dialog = Dialog::Message(format!("Could not read {path}: {e}")),
                }
                return;
            }
            _ => {}
        }
        let mut options = EncodeOptions {
            date: formats::today(),
            ..Default::default()
        };
        let mut export_doc = None;
        let format = match kind {
            PathKind::ExportPng => Format::Png,
            PathKind::ExportApng => Format::Apng,
            PathKind::ExportUtf8 => {
                options.utf8 = true;
                Format::Ansi
            }
            PathKind::SaveWithoutSauce => {
                options.save_without_sauce = true;
                Format::from_path(Path::new(path))
            }
            PathKind::ExportSelection => {
                let (sx, sy, dx, dy) = self.ed.reorientate_selection();
                export_doc = Some(self.clip_document(&self.ed.get_clip(sx, sy, dx, dy)));
                Format::from_path(Path::new(path))
            }
            _ => Format::from_path(Path::new(path)),
        };
        let doc = export_doc.as_ref().unwrap_or(&self.ed.doc);
        let result = formats::write(doc, format, &options)
            .map_err(|e| e.to_string())
            .and_then(|bytes| std::fs::write(path, bytes).map_err(|e| e.to_string()));
        match result {
            Ok(()) => {
                if kind == PathKind::SaveAs {
                    self.path = Some(path.to_string());
                    self.saved_hash = self.hash;
                }
                self.remember_dir(path);
            }
            Err(e) => self.dialog = Dialog::Message(format!("Could not save {path}: {e}")),
        }
    }

    fn remember_dir(&mut self, path: &str) {
        if let Some(d) = Path::new(path).parent() {
            self.prefs.last_dir = d.display().to_string();
            self.prefs.save();
        }
    }

    /// A document with this document's settings and the clip's cells (used by crop / export).
    pub(crate) fn clip_document(&self, clip: &Clip) -> Document {
        let mut d = Document::new(clip.columns, clip.rows);
        d.palette = self.ed.doc.palette;
        d.font_name = self.ed.doc.font_name.clone();
        d.use_9px_font = self.ed.doc.use_9px_font;
        d.ice_colors = self.ed.doc.ice_colors;
        d.title = self.ed.doc.title.clone();
        d.author = self.ed.doc.author.clone();
        d.group = self.ed.doc.group.clone();
        d.data = clip.data.iter().map(|c| c.unwrap_or(BLANK)).collect();
        d
    }

    fn browse(
        &mut self,
        kind: PathKind,
        saving: bool,
        filter: &[&str],
        ext: &str,
        suggested: &str,
    ) {
        let (title, start) = (
            match kind {
                PathKind::SaveAs => "Save As",
                PathKind::SaveWithoutSauce => "Save Without SAUCE Info",
                PathKind::ExportPng => "Export As PNG",
                PathKind::ExportApng => "Export As Animated PNG",
                PathKind::ExportUtf8 => "Export As UTF-8",
                PathKind::ImportSelection => "Import Selection",
                PathKind::ExportSelection => "Export Selection",
                PathKind::ReferenceImage => "Open Reference Image",
            },
            self.path
                .as_deref()
                .and_then(|p| Path::new(p).parent())
                .map(|d| d.display().to_string())
                .unwrap_or_else(|| self.prefs.last_dir.clone()),
        );
        let b = FileBrowser::new(title, saving, &start, suggested, filter, ext);
        self.dialog = Dialog::File(kind, Box::new(b));
    }

    fn save_dialog(&mut self, kind: PathKind, ext: &str) {
        let stem = self
            .path
            .as_deref()
            .and_then(|p| Path::new(p).file_stem())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "untitled".into());
        let name = if kind == PathKind::SaveAs {
            self.path
                .as_deref()
                .and_then(|p| Path::new(p).file_name())
                .map_or_else(
                    || format!("{stem}.{ext}"),
                    |n| n.to_string_lossy().to_string(),
                )
        } else {
            format!("{stem}.{ext}")
        };
        self.browse(kind, true, &[], ext, &name);
    }

    pub(crate) fn is_dirty(&self) -> bool {
        // A shared document lives on the server, so (as in the legacy app) it is never "unsaved".
        self.session.is_none() && self.hash != self.saved_hash
    }

    pub(crate) fn proceed(&mut self, pending: Pending) {
        match pending {
            Pending::Quit => {
                self.allow_close = true;
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Pending::New => self.new_document(),
            Pending::Open => {
                let start = self
                    .path
                    .as_deref()
                    .and_then(|p| Path::new(p).parent())
                    .map(|d| d.display().to_string())
                    .unwrap_or_else(|| self.prefs.last_dir.clone());
                let p =
                    crate::filepicker::FilePicker::new(&self.ctx, &start, &self.prefs.recent_files);
                self.dialog = Dialog::Picker(Box::new(p));
            }
        }
    }

    pub(crate) fn save_then(&mut self, pending: Pending) {
        match self.path.clone() {
            Some(p) => {
                self.handle_path(PathKind::SaveAs, &p);
                if matches!(self.dialog, Dialog::None) {
                    self.proceed(pending);
                }
            }
            None => self.save_dialog(PathKind::SaveAs, "ans"),
        }
    }

    fn guard(&mut self, pending: Pending) {
        if self.is_dirty() && self.prefs.unsaved_changes {
            self.dialog = Dialog::Unsaved(pending);
        } else {
            self.proceed(pending);
        }
    }

    pub(crate) fn new_document(&mut self) {
        let mut doc = Document::new(80, self.prefs.new_document_rows);
        // like the legacy app, new documents are credited to the nickname and group in the preferences
        doc.author = self.prefs.nick.clone();
        doc.group = self.prefs.group.clone();
        self.replace_document(doc, None);
    }

    pub(crate) fn apply_prefs(&mut self, p: Prefs) {
        self.ed.use_numpad = p.use_numpad;
        self.ed.use_shift = p.use_shift;
        self.ed.chunked_undo = p.chunked_undo;
        if let Some(sets) = &p.fkeys {
            let index = self.ed.fkey_index;
            self.ed.fkey_sets = sets.clone();
            self.ed
                .change_fkeys(index.min(sets.len().saturating_sub(1)));
        }
        self.fkeys_key.2 = usize::MAX;
        self.prefs = p;
        self.prefs.save();
        self.hash = 0;
    }

    /// Close handling: ask first when there are unsaved changes.
    pub(crate) fn handle_close(&mut self, ctx: &egui::Context) {
        let requested = ctx.input(|i| i.viewport().close_requested());
        if !(requested || self.quit) || self.allow_close {
            return;
        }
        self.quit = false;
        if self.is_dirty() && self.prefs.unsaved_changes {
            if requested {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            self.dialog = Dialog::Unsaved(Pending::Quit);
        } else {
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub(crate) fn update_title(&mut self, ctx: &egui::Context) {
        let name = self
            .path
            .as_deref()
            .and_then(|p| Path::new(p).file_name())
            .map_or_else(
                || "Untitled".to_string(),
                |n| n.to_string_lossy().to_string(),
            );
        let title = format!(
            "{}{} — Moebius²",
            name,
            if self.is_dirty() { " *" } else { "" }
        );
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    pub(crate) fn load_reference(&mut self, path: &str) {
        let loaded = std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|b| image::load_from_memory(&b).map_err(|e| e.to_string()));
        match loaded {
            Ok(img) => {
                // GPUs cap texture sizes; shrink huge images and remember the factor
                let longest = img.width().max(img.height());
                let (img, scale) = if longest > 8000 {
                    let f = 8000.0 / longest as f32;
                    let (w, h) = (
                        ((img.width() as f32 * f).round() as u32).max(1),
                        ((img.height() as f32 * f).round() as u32).max(1),
                    );
                    (
                        img.resize_exact(w, h, image::imageops::FilterType::Triangle),
                        1.0 / f,
                    )
                } else {
                    (img, 1.0)
                };
                self.ref_scale = scale;
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let ci = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                self.ref_tex = Some(self.ctx.load_texture(
                    "reference",
                    ci,
                    egui::TextureOptions::LINEAR,
                ));
                self.ref_pos = egui::Vec2::ZERO;
                self.ref_visible = true;
            }
            Err(e) => self.dialog = Dialog::Message(format!("Could not open {path}: {e}")),
        }
    }

    pub(crate) fn clear_reference(&mut self) {
        self.ref_tex = None;
        self.move_ref = false;
        self.ref_pos = egui::Vec2::ZERO;
    }

    pub(crate) fn run(&mut self, cmd: Cmd) {
        use Cmd::*;
        match cmd {
            New => {
                // like the legacy "New": a blank document in another window
                let started = std::process::Command::new(
                    std::env::current_exe().unwrap_or_else(|_| "moebius2".into()),
                )
                .arg("--start-new")
                .spawn();
                if let Err(e) = started {
                    self.dialog = Dialog::Message(format!("Could not start a new window: {e}"));
                }
            }
            NewCurrent => self.guard(Pending::New),
            Open => {
                // like the legacy "Open…": the file opens in another window
                self.open_in_new = true;
                self.proceed(Pending::Open);
            }
            OpenCurrent => {
                self.open_in_new = false;
                self.guard(Pending::Open);
            }
            Save => match self.path.clone() {
                Some(p) => self.handle_path(PathKind::SaveAs, &p),
                None => self.save_dialog(PathKind::SaveAs, "ans"),
            },
            Duplicate => {
                let doc = self.ed.doc.clone();
                self.replace_document(doc, None);
            }
            Revert => {
                if let Some(p) = self.path.clone() {
                    self.open_path(&p);
                }
            }
            ShowInFolder => {
                if let Some(d) = self.path.as_deref().and_then(|p| Path::new(p).parent()) {
                    self.ctx
                        .open_url(egui::OpenUrl::new_tab(format!("file://{}", d.display())));
                }
            }
            SaveAs => self.save_dialog(PathKind::SaveAs, "ans"),
            SaveWithoutSauce => self.save_dialog(PathKind::SaveWithoutSauce, "ans"),
            ShareOnline => {
                // classic ANSI when the palette is the standard one, XBin otherwise
                let plain = libtextmode::palette::has_ansi_palette(
                    &libtextmode::render::display_palette(&self.ed.doc),
                );
                let (format, ext) = if plain {
                    (Format::Ansi, "ans")
                } else {
                    (Format::XBin, "xb")
                };
                let options = EncodeOptions {
                    date: formats::today(),
                    ..Default::default()
                };
                match formats::write(&self.ed.doc, format, &options) {
                    Ok(bytes) => {
                        let name = self
                            .path
                            .as_deref()
                            .and_then(|p| Path::new(p).file_name())
                            .map_or_else(
                                || format!("unknown.{ext}"),
                                |n| n.to_string_lossy().to_string(),
                            );
                        self.share_rx = Some(crate::online::share(
                            bytes,
                            ext,
                            name,
                            self.prefs.retention.clone(),
                        ));
                    }
                    Err(e) => self.dialog = Dialog::Message(format!("Could not share online: {e}")),
                }
            }
            ExportPng => self.save_dialog(PathKind::ExportPng, "png"),
            ExportApng => self.save_dialog(PathKind::ExportApng, "png"),
            ExportUtf8 => self.save_dialog(PathKind::ExportUtf8, "txt"),
            ImportSelection => self.browse(PathKind::ImportSelection, false, OPEN_EXTS, "", ""),
            ExportSelection => {
                if self.ed.cursor.mode != CursorMode::Editing {
                    self.save_dialog(PathKind::ExportSelection, "ans");
                }
            }
            Crop => {
                if self.ed.cursor.mode == CursorMode::Selection {
                    self.ed.start_operation_mode(false);
                }
                if self.ed.cursor.mode == CursorMode::Operation {
                    if let Some(op) = self.ed.cursor.operation.clone() {
                        let doc = self.clip_document(&op);
                        self.ed.deselect();
                        self.replace_document(doc, None);
                    }
                }
            }
            RemoveIce => {
                let doc = self.ed.doc.without_ice_colors();
                self.replace_document(doc, None);
            }
            Preferences => {
                let doc = &self.ed.doc;
                let grid = crate::chargrid::CharGrid::new(
                    &self.ctx,
                    &doc.font_name,
                    doc.use_9px_font,
                    doc.palette,
                );
                let d = PrefsDialog::new(
                    &self.ctx,
                    &self.prefs,
                    &self.ed.fkey_sets,
                    &DEFAULT_FKEYS,
                    grid,
                );
                self.dialog = Dialog::Prefs(Box::new(d));
            }
            SelectAttribute => self.dialog = Dialog::SelectAttribute,
            OpenReference => self.browse(
                PathKind::ReferenceImage,
                false,
                &["png", "jpg", "jpeg"],
                "",
                "",
            ),
            ToggleReference => self.ref_visible = !self.ref_visible,
            ClearReference => self.clear_reference(),
            EditSauce => {
                let d = &self.ed.doc;
                self.dialog = Dialog::Sauce {
                    title: d.title.clone(),
                    author: d.author.clone(),
                    group: d.group.clone(),
                    comments: d.comments.clone(),
                };
            }
            Quit => self.quit = true,
            ToggleInsert => {
                self.ed.insert_mode = !self.ed.insert_mode;
                self.ed.overwrite_mode = false;
            }
            ToggleOverwrite => {
                self.ed.overwrite_mode = !self.ed.overwrite_mode;
                self.ed.insert_mode = false;
            }
            ToggleMirror => self.ed.mirror_mode = !self.ed.mirror_mode,
            PasteAsSelection => {
                // the system clipboard arrives as an Event::Paste on the next frame
                self.ed.paste_as_selection_next = true;
                self.ctx
                    .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            Line(c) => self.ed.cursor_line_command(match c {
                LineCommandId::LeftJustify => LineCommand::LeftJustify,
                LineCommandId::RightJustify => LineCommand::RightJustify,
                LineCommandId::Center => LineCommand::Center,
                LineCommandId::EraseLine => LineCommand::EraseLine,
                LineCommandId::EraseToStartOfLine => LineCommand::EraseToStartOfLine,
                LineCommandId::EraseToEndOfLine => LineCommand::EraseToEndOfLine,
                LineCommandId::EraseColumn => LineCommand::EraseColumn,
                LineCommandId::EraseToStartOfColumn => LineCommand::EraseToStartOfColumn,
                LineCommandId::EraseToEndOfColumn => LineCommand::EraseToEndOfColumn,
            }),
            InsertRow => self.ed.cursor_insert_row_here(),
            DeleteRow => self.ed.cursor_delete_row_here(),
            InsertColumn => self.ed.cursor_insert_column_here(),
            DeleteColumn => self.ed.cursor_delete_column_here(),
            Scroll(d) => self.ed.cursor_scroll_canvas(match d {
                ScrollId::Up => ScrollDir::Up,
                ScrollId::Down => ScrollDir::Down,
                ScrollId::Left => ScrollDir::Left,
                ScrollId::Right => ScrollDir::Right,
            }),
            CanvasSize => {
                self.dialog = Dialog::CanvasSize {
                    columns: self.ed.doc.columns,
                    rows: self.ed.doc.rows,
                }
            }
            SelectAll => self.ed.select_all(),
            Deselect => self.ed.deselect(),
            StartSelection => self.ed.start_selection_hotkey(),
            MoveBlock => self.ed.start_operation_mode(true),
            CopyBlock => self.ed.start_operation_mode(false),
            FillSelection => self.ed.fill_selection(),
            EraseSelection => self.ed.erase_selection(),
            Stamp => self.ed.stamp(),
            Place => self.ed.place_operation(),
            Rotate => self.ed.op_rotate(),
            FlipX => self.ed.op_flip_x(),
            FlipY => self.ed.op_flip_y(),
            Center => self.ed.op_center(),
            Tool(t) => self.ed.start_tool(match t {
                ToolId::Keyboard => moebius2_editor::Tool::Select,
                ToolId::Brush => moebius2_editor::Tool::Brush,
                ToolId::Shifter => moebius2_editor::Tool::Shifter,
                ToolId::Fill => moebius2_editor::Tool::Fill,
            }),
            ZoomIn => self.zoom = (self.zoom * 1.25).min(8.0),
            ZoomOut => self.zoom = (self.zoom / 1.25).max(0.25),
            ActualSize => self.zoom = 1.0,
            PrevCharSet => {
                let n = self.ed.fkey_sets.len().max(1);
                let i = self.ed.fkey_index;
                self.ed.change_fkeys(if i == 0 { n - 1 } else { i - 1 });
            }
            NextCharSet => {
                let n = self.ed.fkey_sets.len().max(1);
                let i = self.ed.fkey_index;
                self.ed.change_fkeys(if i + 1 >= n { 0 } else { i + 1 });
            }
            DefaultCharSet => self.ed.change_fkeys(5),
            BrushBigger => self.ed.brush_size = (self.ed.brush_size + 1).min(9),
            BrushSmaller => self.ed.brush_size = (self.ed.brush_size - 1).max(1),
            BrushReset => self.ed.brush_size = 1,
            Use9px => {
                let v = !self.ed.doc.use_9px_font;
                self.ed.set_use_9px_font(v);
            }
            AttributeUnderCursor => self.ed.attribute_under_cursor(),
            PrevFg => {
                let v = self.ed.colors.fg;
                self.ed.set_fg(if v == 0 { 15 } else { v - 1 });
            }
            NextFg => {
                let v = self.ed.colors.fg;
                self.ed.set_fg(if v >= 15 { 0 } else { v + 1 });
            }
            PrevBg => {
                let v = self.ed.colors.bg;
                self.ed.set_bg(if v == 0 { 15 } else { v - 1 });
            }
            NextBg => {
                let v = self.ed.colors.bg;
                self.ed.set_bg(if v >= 15 { 0 } else { v + 1 });
            }
            DefaultColor => {
                self.ed.colors = Colors::default();
                self.ed.collab_set_bg(0);
            }
            SwitchColors => {
                let c = self.ed.colors;
                self.ed.colors = Colors {
                    fg: c.bg,
                    bg: c.fg,
                    fg_rgb: c.bg_rgb,
                    bg_rgb: c.fg_rgb,
                    fg_idx: c.bg_idx,
                    bg_idx: c.fg_idx,
                };
                self.ed.collab_set_bg(c.fg);
            }
            IceColors => {
                let v = !self.ed.doc.ice_colors;
                self.ed.set_ice_colors(v);
            }
            ExtendedColors => {
                let v = !self.ed.doc.has_extended_colors();
                self.ed.doc.extended_colors = Some(v);
            }
            XtermBase16 => self.ed.doc.xterm_base16 = !self.ed.doc.xterm_base16,
            ChooseFont => {
                // The picker only lives while the Font tool is active (main.rs closes it
                // otherwise), so a menu or shortcut request has to switch to that tool first.
                self.ed.start_tool(moebius2_editor::Tool::Font);
                self.picker.open = true;
            }
            ToggleStatus => self.show_status = !self.show_status,
            ToggleToolbar => self.show_toolbar = !self.show_toolbar,
            TogglePreview => self.show_preview = !self.show_preview,
            ToggleLayersPanel => self.show_layers = !self.show_layers,
            ToggleChat => {
                if self.session.is_some() {
                    self.show_chat = !self.show_chat;
                }
            }
            ScrollWithCursor => self.scroll_with_cursor = !self.scroll_with_cursor,
            ToggleAnimation => {
                if self.ed.doc.animation.is_none() {
                    self.ed.enable_animation_mode();
                } else {
                    self.anim.stop();
                    self.ed.disable_animation_mode();
                }
            }
            Fullscreen => {
                let on = self.ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                self.ctx
                    .send_viewport_cmd(egui::ViewportCommand::Fullscreen(!on));
            }
            LayerAdd => {
                self.ed.ensure_layers();
                self.ed.add_layer(None);
            }
            LayerDuplicate => self.ed.duplicate_layer(),
            LayerDelete => {
                if self.ed.layer_count() > 1 {
                    self.ed.delete_layer(self.ed.active_layer as i64);
                }
            }
            LayerUp => {
                let a = self.ed.active_layer as i64;
                if a + 1 < self.ed.layer_count() as i64 {
                    self.ed.move_layer_up(a);
                }
            }
            LayerDown => {
                let a = self.ed.active_layer as i64;
                if a > 0 {
                    self.ed.move_layer_down(a);
                }
            }
            MergeDown => {
                let a = self.ed.active_layer as i64;
                if a > 0 {
                    self.ed.merge_layer_down(a);
                }
            }
            Flatten => {
                if self.ed.layer_count() > 1 {
                    self.ed.merge_all_layers();
                }
            }
            OpTransparent => {
                let t = self
                    .ed
                    .cursor
                    .operation
                    .as_ref()
                    .is_some_and(|o| o.transparent);
                self.ed.op_transparent(!t);
            }
            OpOver => self.ed.op_over(true),
            OpUnderneath => {
                let u = self
                    .ed
                    .cursor
                    .operation
                    .as_ref()
                    .is_some_and(|o| o.underneath);
                self.ed.op_underneath(!u);
            }
            Connect => {
                self.dialog = Dialog::Connect {
                    server: if self.prefs.server.trim().is_empty() {
                        "localhost".into()
                    } else {
                        self.prefs.server.clone()
                    },
                    nick: self.prefs.nick.clone(),
                    group: self.prefs.group.clone(),
                    pass: String::new(),
                    remembered: Default::default(),
                }
            }
            About => {
                if cfg!(target_os = "macos") {
                    native_about();
                } else {
                    self.dialog = Dialog::About;
                }
            }
            Art(id) => {
                let (title, bytes): (&str, &[u8]) = match id {
                    ArtId::Cheatsheet => {
                        ("Cheatsheet", include_bytes!("../assets/ans/cheatsheet.ans"))
                    }
                    ArtId::Numpad => (
                        "Numpad Mappings",
                        include_bytes!("../assets/ans/numpad_mappings.ans"),
                    ),
                    ArtId::Acknowledgements => (
                        "Acknowledgements",
                        include_bytes!("../assets/ans/anst-moebius.ans"),
                    ),
                    ArtId::Changelog => {
                        ("Changelog", include_bytes!("../assets/ans/changelog.ans"))
                    }
                };
                match formats::read(bytes, Format::Ansi, None) {
                    Ok(doc) => {
                        let font = libtextmode::render::Font::for_document(&doc);
                        let img = libtextmode::render::render(
                            &doc,
                            &font,
                            libtextmode::render::Mode::Ice,
                        );
                        let mut art = crate::tiled::Tiled::default();
                        art.set(&self.ctx, title, &img, egui::TextureOptions::NEAREST);
                        self.dialog = Dialog::Art(title.to_string(), art);
                    }
                    Err(e) => self.dialog = Dialog::Message(format!("{title}: {e}")),
                }
            }
            Url(u) => self.ctx.open_url(egui::OpenUrl::new_tab(u)),
        }
    }

    fn item(&mut self, ui: &mut egui::Ui, label: &str, cmd: Cmd) {
        let text = match shortcuts().iter().find(|(_, c)| *c == cmd) {
            Some((s, _)) => egui::Button::new(label).shortcut_text(ui.ctx().format_shortcut(s)),
            None => egui::Button::new(label),
        };
        if ui.add(text).clicked() {
            self.run(cmd);
            ui.close();
        }
    }

    fn item_if(&mut self, ui: &mut egui::Ui, enabled: bool, label: &str, cmd: Cmd) {
        let text = match shortcuts().iter().find(|(_, c)| *c == cmd) {
            Some((s, _)) => egui::Button::new(label).shortcut_text(ui.ctx().format_shortcut(s)),
            None => egui::Button::new(label),
        };
        if ui.add_enabled(enabled, text).clicked() {
            self.run(cmd);
            ui.close();
        }
    }

    fn check(&mut self, ui: &mut egui::Ui, label: &str, on: bool, cmd: Cmd) {
        let mut v = on;
        if ui.checkbox(&mut v, label).changed() {
            self.run(cmd);
            ui.close();
        }
    }

    pub(crate) fn menu_bar(&mut self, ui: &mut egui::Ui) {
        use Cmd::*;
        let op = self.ed.cursor.mode == CursorMode::Operation;
        let sel = self.ed.cursor.mode == CursorMode::Selection;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| scroll_menu(ui, |ui| {
                self.item(ui, "New", New);
                self.item(ui, "New in Current Window", NewCurrent);
                self.item(ui, "Duplicate as New Document", Duplicate);
                ui.separator();
                self.item(ui, "Open…", Open);
                self.item(ui, "Open in Current Window…", OpenCurrent);
                self.item_if(ui, self.path.is_some(), "Revert to Last Save", Revert);
                self.item_if(ui, self.path.is_some(), "Show File in Folder", ShowInFolder);
                ui.separator();
                self.item(ui, "Edit SAUCE Info…", EditSauce);
                ui.separator();
                self.item(ui, "Save", Save);
                self.item(ui, "Save As…", SaveAs);
                self.item(ui, "Save Without SAUCE Info…", SaveWithoutSauce);
                ui.separator();
                let plain = !self.ed.doc.has_extended_colors();
                self.item_if(ui, plain && self.share_rx.is_none(), "Share Online", ShareOnline);
                ui.separator();
                self.item(ui, "Export As PNG…", ExportPng);
                self.item(ui, "Export As Animated PNG…", ExportApng);
                self.item(ui, "Export As UTF-8…", ExportUtf8);
                ui.separator();
                self.item(ui, "Preferences…", Preferences);
                ui.separator();
                self.item(ui, "Quit", Quit);
            }));
            ui.menu_button("Edit", |ui| scroll_menu(ui, |ui| {
                if ui
                    .add_enabled(self.ed.can_undo(), egui::Button::new("Undo"))
                    .clicked()
                {
                    self.ed.undo();
                    ui.close();
                }
                if ui
                    .add_enabled(self.ed.can_redo(), egui::Button::new("Redo"))
                    .clicked()
                {
                    self.ed.redo();
                    ui.close();
                }
                ui.separator();
                self.check(ui, "Insert Mode", self.ed.insert_mode, ToggleInsert);
                self.check(
                    ui,
                    "Overwrite Mode",
                    self.ed.overwrite_mode,
                    ToggleOverwrite,
                );
                self.check(ui, "Mirror Mode", self.ed.mirror_mode, ToggleMirror);
                ui.separator();
                if ui.button("Cut").clicked() {
                    let clip = self.ed.cut();
                    crate::input::copy_to_system(&self.ctx, &mut self.ed, clip);
                    ui.close();
                }
                if ui.button("Copy").clicked() {
                    let clip = self.ed.copy();
                    crate::input::copy_to_system(&self.ctx, &mut self.ed, clip);
                    ui.close();
                }
                if ui.button("Paste").clicked() {
                    // the system clipboard arrives as an Event::Paste on the next frame
                    self.ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                    ui.close();
                }
                self.item(ui, "Paste As Selection", PasteAsSelection);
                ui.separator();
                self.item(ui, "Left Justify Line", Line(LineCommandId::LeftJustify));
                self.item(ui, "Right Justify Line", Line(LineCommandId::RightJustify));
                self.item(ui, "Center Line", Line(LineCommandId::Center));
                ui.separator();
                self.item(ui, "Insert Row", InsertRow);
                self.item(ui, "Delete Row", DeleteRow);
                ui.separator();
                self.item(ui, "Insert Column", InsertColumn);
                self.item(ui, "Delete Column", DeleteColumn);
                ui.separator();
                self.item(ui, "Erase Row", Line(LineCommandId::EraseLine));
                self.item(
                    ui,
                    "Erase to Start of Row",
                    Line(LineCommandId::EraseToStartOfLine),
                );
                self.item(
                    ui,
                    "Erase to End of Row",
                    Line(LineCommandId::EraseToEndOfLine),
                );
                ui.separator();
                self.item(ui, "Erase Column", Line(LineCommandId::EraseColumn));
                self.item(
                    ui,
                    "Erase to Start of Column",
                    Line(LineCommandId::EraseToStartOfColumn),
                );
                self.item(
                    ui,
                    "Erase to End of Column",
                    Line(LineCommandId::EraseToEndOfColumn),
                );
                ui.separator();
                self.item(ui, "Scroll Canvas Up", Scroll(ScrollId::Up));
                self.item(ui, "Scroll Canvas Down", Scroll(ScrollId::Down));
                self.item(ui, "Scroll Canvas Right", Scroll(ScrollId::Right));
                self.item(ui, "Scroll Canvas Left", Scroll(ScrollId::Left));
                ui.separator();
                self.item(ui, "Set Canvas Size…", CanvasSize);
            }));
            ui.menu_button("Selection", |ui| scroll_menu(ui, |ui| {
                self.item(ui, "Select All", SelectAll);
                self.item_if(ui, sel || op, "Deselect", Deselect);
                ui.separator();
                self.item(ui, "Start Selection", StartSelection);
                ui.separator();
                self.item(ui, "Import…", ImportSelection);
                self.item_if(ui, sel || op, "Export…", ExportSelection);
                ui.separator();
                self.item_if(ui, sel, "Move Block", MoveBlock);
                self.item_if(ui, sel, "Copy Block", CopyBlock);
                ui.separator();
                self.item_if(ui, sel, "Fill", FillSelection);
                self.item_if(ui, sel, "Erase", EraseSelection);
                self.item_if(ui, op, "Stamp", Stamp);
                self.item_if(ui, op, "Place", Place);
                self.item_if(ui, op, "Rotate", Rotate);
                self.item_if(ui, op, "Flip X", FlipX);
                self.item_if(ui, op, "Flip Y", FlipY);
                self.item_if(ui, op, "Center", Center);
                self.item_if(ui, sel || op, "Crop", Crop);
                ui.separator();
                let (transparent, underneath) = self
                    .ed
                    .cursor
                    .operation
                    .as_ref()
                    .map_or((false, false), |o| (o.transparent, o.underneath));
                ui.add_enabled_ui(op, |ui| {
                    let mut t = transparent;
                    if ui.checkbox(&mut t, "Transparent").changed() {
                        self.ed.op_transparent(t);
                    }
                    let mut o = !transparent && !underneath;
                    if ui.checkbox(&mut o, "Over").changed() {
                        self.ed.op_over(o);
                    }
                    let mut u = underneath;
                    if ui.checkbox(&mut u, "Underneath").changed() {
                        self.ed.op_underneath(u);
                    }
                });
            }));
            ui.menu_button("Colors", |ui| scroll_menu(ui, |ui| {
                self.item(ui, "Select Attribute", SelectAttribute);
                ui.separator();
                self.item(ui, "Use Attribute Under Cursor", AttributeUnderCursor);
                ui.separator();
                self.item(ui, "Previous Foreground Color", PrevFg);
                self.item(ui, "Next Foreground Color", NextFg);
                ui.separator();
                self.item(ui, "Previous Background Color", PrevBg);
                self.item(ui, "Next Background Color", NextBg);
                ui.separator();
                self.item(ui, "Default Color", DefaultColor);
                self.item(ui, "Switch Foreground / Background", SwitchColors);
                ui.separator();
                self.check(ui, "Use iCE Colors", self.ed.doc.ice_colors, IceColors);
                self.check(
                    ui,
                    "Extended Colors (256/True-Color)",
                    self.ed.doc.has_extended_colors(),
                    ExtendedColors,
                );
                ui.separator();
                self.check(
                    ui,
                    "Interpret base-16 as xterm (legacy)",
                    self.ed.doc.xterm_base16,
                    XtermBase16,
                );
                ui.separator();
                self.item(ui, "Remove iCE Colors as New Document", RemoveIce);
            }));
            ui.menu_button("View", |ui| scroll_menu(ui, |ui| {
                self.item(ui, "Keyboard Mode", Tool(ToolId::Keyboard));
                self.item(ui, "Brush Mode", Tool(ToolId::Brush));
                self.item(ui, "Shifter Mode", Tool(ToolId::Shifter));
                self.item(ui, "Paintbucket Mode", Tool(ToolId::Fill));
                ui.separator();
                self.check(ui, "Show Status Bar", self.show_status, ToggleStatus);
                self.check(ui, "Show Tool Bar", self.show_toolbar, ToggleToolbar);
                self.check(ui, "Show Preview", self.show_preview, TogglePreview);
                self.check(
                    ui,
                    "Scroll Document With Cursor",
                    self.scroll_with_cursor,
                    ScrollWithCursor,
                );
                self.check(ui, "Show Layers Panel", self.show_layers, ToggleLayersPanel);
                self.check(
                    ui,
                    "Animation Mode",
                    self.ed.doc.animation.is_some(),
                    ToggleAnimation,
                );
                ui.separator();
                self.item(ui, "Previous Character Set", PrevCharSet);
                self.item(ui, "Next Character Set", NextCharSet);
                self.item(ui, "Default Character Set", DefaultCharSet);
                ui.separator();
                self.item(ui, "Increase Brush Size", BrushBigger);
                self.item(ui, "Decrease Brush Size", BrushSmaller);
                self.item(ui, "Reset Brush Size", BrushReset);
                ui.separator();
                self.check(ui, "Use 9px Font", self.ed.doc.use_9px_font, Use9px);
                ui.separator();
                self.item(ui, "Actual Size", ActualSize);
                self.item(ui, "Zoom In", ZoomIn);
                self.item(ui, "Zoom Out", ZoomOut);
                ui.separator();
                ui.menu_button("Change Font", |ui| scroll_menu(ui, |ui| {
                    for (title, fonts) in FONT_MENU {
                        ui.menu_button(*title, |ui| scroll_menu(ui, |ui| {
                            for (name, h) in *fonts {
                                let on = self.ed.doc.font_name == *name;
                                if ui.selectable_label(on, format!("{name} (8×{h})")).clicked() {
                                    self.ed.set_font_name(name);
                                    ui.close();
                                }
                            }
                        }));
                    }
                }));
                ui.separator();
                self.item(ui, "Open Reference Image…", OpenReference);
                self.item_if(
                    ui,
                    self.ref_tex.is_some(),
                    "Toggle Reference Image",
                    ToggleReference,
                );
                self.item_if(ui, self.ref_tex.is_some(), "Clear", ClearReference);
                ui.separator();
                ui.menu_button("Guides", |ui| scroll_menu(ui, |ui| {
                    for (i, label) in [
                        "Smallscale (80×25)",
                        "Square (80×40)",
                        "Instagram (80×50)",
                        "File ID (44×22)",
                    ]
                    .iter()
                    .enumerate()
                    {
                        ui.checkbox(&mut self.guides[i], *label);
                    }
                    ui.separator();
                    for n in [4i64, 6, 8, 12, 16] {
                        let mut on = self.grid == Some(n);
                        if ui
                            .checkbox(&mut on, format!("Drawing grid {n}x{}", n / 2))
                            .changed()
                        {
                            self.grid = if on { Some(n) } else { None };
                        }
                    }
                }));
            }));
            ui.menu_button("Layer", |ui| scroll_menu(ui, |ui| {
                let n = self.ed.layer_count();
                let active = self.ed.active_layer as i64;
                self.item(ui, "Add Layer", LayerAdd);
                self.item(ui, "Duplicate Layer", LayerDuplicate);
                self.item_if(ui, n > 1, "Delete Layer", LayerDelete);
                ui.separator();
                self.item_if(ui, active + 1 < n as i64, "Move Layer Up", LayerUp);
                self.item_if(ui, active > 0, "Move Layer Down", LayerDown);
                ui.separator();
                self.item_if(ui, active > 0, "Merge Down", MergeDown);
                self.item_if(ui, n > 1, "Flatten All Layers", Flatten);
            }));
            ui.menu_button("Font", |ui| scroll_menu(ui, |ui| {
                let name = self
                    .picker
                    .current_name()
                    .unwrap_or("No font selected")
                    .to_string();
                ui.add_enabled(false, egui::Button::new(name));
                ui.separator();
                self.item(ui, "Choose Font…", ChooseFont);
            }));
            ui.menu_button("Network", |ui| scroll_menu(ui, |ui| {
                self.item(ui, "Connect to Server…", Connect);
                ui.add_enabled_ui(self.session.is_some(), |ui| {
                    self.check(ui, "Toggle Chat Window", self.show_chat, ToggleChat);
                });
            }));
            ui.menu_button("Help", |ui| scroll_menu(ui, |ui| {
                self.item(
                    ui,
                    "How to Start a Server",
                    Url("https://github.com/christiansacks/moebius2/blob/main/README.md#moebius-server"),
                );
                ui.separator();
                self.item(ui, "Cheatsheet", Art(ArtId::Cheatsheet));
                self.item(ui, "Show Numpad Mappings", Art(ArtId::Numpad));
                ui.separator();
                self.item(ui, "Acknowledgements", Art(ArtId::Acknowledgements));
                ui.separator();
                self.item(ui, "ANSI Art Tutorials at 16Colors", Url("https://16colo.rs/tags/content/tutorial"));
                self.item(ui, "Moebius Homepage", Url("https://blocktronics.github.io/moebius/"));
                self.item(ui, "Source Code at GitHub", Url("https://github.com/christiansacks/moebius2"));
                self.item(ui, "Raise an Issue at GitHub", Url("https://github.com/christiansacks/moebius2/issues"));
                self.item(ui, "Chat on Matrix", Url("https://matrix.to/#/#moebius:erb.pw"));
                ui.separator();
                self.item(ui, "Changelog", Art(ArtId::Changelog));
                ui.separator();
                self.item(ui, "About Moebius²", About);
            }));
        });
    }
}

/// Menu bodies taller than the window scroll: with the mouse wheel, or by holding the pointer
/// near the top or bottom edge (like the legacy menus).
/// macOS: the standard About panel, the same one the application menu opens (it reads the
/// name, icon, version and copyright from the bundle's `Info.plist`).
#[cfg(target_os = "macos")]
fn native_about() {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    let sender: *const AnyObject = std::ptr::null();
    // SAFETY: both selectors exist on NSApplication and this runs on the main (UI) thread.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, orderFrontStandardAboutPanel: sender];
    }
}

#[cfg(not(target_os = "macos"))]
fn native_about() {}

fn scroll_menu(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    const EDGE: f32 = 20.0;
    let max_h = (ui.ctx().content_rect().bottom() - ui.max_rect().top() - 8.0).max(100.0);
    // The popup only offers the menu the height it had measured last time; say how tall it may
    // really be, or a long menu scrolls in a window with plenty of room.
    ui.set_max_height(max_h);
    // A solid (non-floating) bar takes its own strip, so it no longer covers the shortcut text.
    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
    // Never wrap labels: the menu grows to fit them plus the bar instead.
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    egui::ScrollArea::vertical()
        .max_height(max_h)
        .auto_shrink([true, true])
        .show(ui, |ui| {
            add(ui);
            let view = ui.clip_rect();
            if ui.min_rect().height() <= view.height() + 1.0 {
                return;
            }
            let Some(p) = ui.ctx().pointer_hover_pos() else {
                return;
            };
            if p.x < view.left() || p.x > view.right() {
                return;
            }
            let d = if p.y >= view.top() && p.y < view.top() + EDGE {
                EDGE - (p.y - view.top())
            } else if p.y <= view.bottom() && p.y > view.bottom() - EDGE {
                -(EDGE - (view.bottom() - p.y))
            } else {
                0.0
            };
            if d != 0.0 {
                ui.scroll_with_delta(egui::vec2(0.0, d));
                ui.ctx().request_repaint();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn more_specific_shortcuts_are_tried_first() {
        let list = shortcuts();
        let at = |m: Modifiers, k: Key| {
            list.iter()
                .position(|(s, _)| s.modifiers == m && s.logical_key == k)
                .unwrap()
        };
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        // egui ignores an extra Shift, so Ctrl+Shift+O must not be taken by Ctrl+O
        assert!(at(cs, Key::O) < at(Modifiers::COMMAND, Key::O));
        assert!(at(cs, Key::N) < at(Modifiers::COMMAND, Key::N));
        assert!(at(Modifiers::ALT | Modifiers::SHIFT, Key::E) < at(Modifiers::ALT, Key::E));
    }
}
