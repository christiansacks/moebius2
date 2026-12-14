//! The in-app file browser used for Save As, the exports and the folder choosers (the Open
//! dialog is `filepicker`). Laid out like a native dialog: places sidebar, breadcrumb bar with
//! New Folder, a full-height file list and the buttons pinned to the bottom, so the program needs
//! no native dialog library.

use crate::filepicker::{heading, home, item};
use crate::popup;
use crate::{DARK_BORDER, DARK_VIEW};
use eframe::egui::{self, Align2, Color32, FontId, Key, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::path::{Component, Path, PathBuf};

pub enum Outcome {
    Chosen(PathBuf),
    Cancelled,
}

struct Entry {
    name: String,
    is_dir: bool,
    size: u64,
}

pub struct FileBrowser {
    title: String,
    saving: bool,
    /// Lower-case extensions to list (empty = all files).
    filter: Vec<String>,
    default_ext: String,
    dir: PathBuf,
    path_text: String,
    editing_path: bool,
    name: String,
    entries: Vec<Entry>,
    /// A folder highlighted in the list (folder chooser: what "Select" returns).
    selected_dir: Option<String>,
    show_hidden: bool,
    all_files: bool,
    confirm_overwrite: Option<PathBuf>,
    /// `Some` while the New Folder name field is open.
    new_folder: Option<String>,
    error: String,
    focus_name: bool,
    dir_mode: bool,
    places: Vec<(String, PathBuf)>,
    devices: Vec<(String, PathBuf)>,
}

fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / 1024.0 / 1024.0)
    }
}

/// The sidebar's "Places": the usual folders under the home folder that exist.
fn places() -> Vec<(String, PathBuf)> {
    let h = home();
    let mut v = vec![("Home".to_string(), h.clone())];
    for n in ["Desktop", "Documents", "Downloads", "Pictures"] {
        let p = h.join(n);
        if p.is_dir() {
            v.push((n.to_string(), p));
        }
    }
    v
}

/// Drives on Windows, the filesystem root and mounted volumes elsewhere.
fn devices() -> Vec<(String, PathBuf)> {
    let mut v = Vec::new();
    if cfg!(windows) {
        for letter in b'A'..=b'Z' {
            let root = PathBuf::from(format!("{}:\\", letter as char));
            if std::fs::read_dir(&root).is_ok() {
                v.push((format!("{}:", letter as char), root));
            }
        }
        return v;
    }
    v.push(("File System".to_string(), PathBuf::from("/")));
    let user = std::env::var("USER").unwrap_or_default();
    let mut roots = vec![PathBuf::from("/Volumes"), PathBuf::from("/mnt")];
    if !user.is_empty() {
        roots.push(PathBuf::from(format!("/run/media/{user}")));
        roots.push(PathBuf::from(format!("/media/{user}")));
    }
    for r in roots {
        if let Ok(rd) = std::fs::read_dir(&r) {
            let mut found: Vec<_> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            found.sort();
            for p in found {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                if !name.starts_with('.') {
                    v.push((name, p));
                }
            }
        }
    }
    v
}

/// Check a New Folder name: one plain path component.
fn valid_folder_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Enter a folder name".into());
    }
    if name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
        return Err(format!("\"{name}\" is not a valid folder name"));
    }
    Ok(())
}

impl FileBrowser {
    pub fn new(
        title: &str,
        saving: bool,
        start: &str,
        suggested: &str,
        filter: &[&str],
        default_ext: &str,
    ) -> FileBrowser {
        let mut dir = PathBuf::from(start);
        if !dir.is_dir() {
            dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        }
        let mut b = FileBrowser {
            title: title.to_string(),
            saving,
            filter: filter.iter().map(|s| s.to_string()).collect(),
            default_ext: default_ext.to_string(),
            path_text: String::new(),
            editing_path: false,
            dir,
            name: suggested.to_string(),
            entries: Vec::new(),
            selected_dir: None,
            show_hidden: false,
            all_files: filter.is_empty(),
            confirm_overwrite: None,
            new_folder: None,
            error: String::new(),
            focus_name: true,
            dir_mode: false,
            places: places(),
            devices: devices(),
        };
        b.reload();
        b
    }

    /// A folder chooser: lists folders only and returns the chosen folder.
    pub fn new_dir(title: &str, start: &str) -> FileBrowser {
        let mut b = FileBrowser::new(title, false, start, "", &[], "");
        b.dir_mode = true;
        b.reload();
        b
    }

    fn reload(&mut self) {
        self.path_text = self.dir.display().to_string();
        self.entries.clear();
        self.selected_dir = None;
        match std::fs::read_dir(&self.dir) {
            Ok(rd) => {
                self.error.clear();
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if !self.show_hidden && name.starts_with('.') {
                        continue;
                    }
                    let meta = e.metadata().ok();
                    let is_dir = e.path().is_dir();
                    if self.dir_mode && !is_dir {
                        continue;
                    }
                    if !is_dir && !self.all_files && !self.matches(&name) {
                        continue;
                    }
                    self.entries.push(Entry {
                        name,
                        is_dir,
                        size: meta.map_or(0, |m| m.len()),
                    });
                }
                self.entries.sort_by(|a, b| {
                    b.is_dir
                        .cmp(&a.is_dir)
                        .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                });
            }
            Err(e) => self.error = format!("{}: {e}", self.dir.display()),
        }
    }

    fn matches(&self, name: &str) -> bool {
        let ext = Path::new(name)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        self.filter.contains(&ext)
    }

    fn enter(&mut self, dir: PathBuf) {
        if dir.is_dir() {
            self.dir = dir;
            self.editing_path = false;
            self.reload();
        } else {
            self.error = format!("{} is not a folder", dir.display());
        }
    }

    fn target(&self) -> Option<PathBuf> {
        let name = self.name.trim();
        if name.is_empty() {
            return None;
        }
        let mut p = PathBuf::from(name);
        if p.is_relative() {
            p = self.dir.join(p);
        }
        if self.saving && p.extension().is_none() && !self.default_ext.is_empty() {
            p.set_extension(&self.default_ext);
        }
        Some(p)
    }

    /// Create the New Folder under the current folder and go into it.
    fn create_folder(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        valid_folder_name(name)?;
        let p = self.dir.join(name);
        if p.exists() {
            return Err(format!("\"{name}\" already exists"));
        }
        std::fs::create_dir(&p).map_err(|e| format!("Could not create \"{name}\": {e}"))?;
        self.enter(p);
        Ok(())
    }

    /// The breadcrumb segments of the current folder: label and the folder each leads to.
    fn crumbs(&self) -> Vec<(String, PathBuf)> {
        let mut v: Vec<(String, PathBuf)> = Vec::new();
        let mut built = PathBuf::new();
        for c in self.dir.components() {
            built.push(c.as_os_str());
            match c {
                // "C:" and "C:\" are one crumb on Windows
                Component::RootDir if cfg!(windows) => {
                    if let Some(last) = v.last_mut() {
                        *last = (last.0.clone(), built.clone());
                    }
                }
                Component::RootDir => v.push(("/".to_string(), built.clone())),
                other => v.push((
                    other.as_os_str().to_string_lossy().to_string(),
                    built.clone(),
                )),
            }
        }
        v
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, go: &mut Option<PathBuf>) {
        heading(ui, "Places");
        for (label, p) in &self.places {
            if item(ui, label, *p == self.dir, Some(p.display().to_string())) {
                *go = Some(p.clone());
            }
        }
        if !self.devices.is_empty() {
            heading(ui, if cfg!(windows) { "Drives" } else { "Devices" });
            for (label, p) in &self.devices {
                if item(ui, label, *p == self.dir, Some(p.display().to_string())) {
                    *go = Some(p.clone());
                }
            }
        }
    }

    /// The bar above the list: up, breadcrumbs (or the path field), New Folder.
    fn path_bar(&mut self, ui: &mut egui::Ui, go: &mut Option<PathBuf>) {
        ui.horizontal_centered(|ui| {
            if ui.button("⬆").on_hover_text("Parent folder").clicked() {
                *go = self.dir.parent().map(Path::to_path_buf);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("New Folder").clicked() {
                    self.new_folder = Some(String::new());
                    self.error.clear();
                }
                if ui
                    .selectable_label(self.editing_path, "✎")
                    .on_hover_text("Type a path (Ctrl+L)")
                    .clicked()
                {
                    self.editing_path = !self.editing_path;
                    self.path_text = self.dir.display().to_string();
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if self.editing_path {
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut self.path_text)
                                .desired_width(f32::INFINITY),
                        );
                        if !r.has_focus() && !r.lost_focus() {
                            r.request_focus();
                        }
                        if r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                            self.editing_path = false;
                        } else if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            *go = Some(PathBuf::from(self.path_text.trim()));
                        } else if r.lost_focus() {
                            self.editing_path = false;
                        }
                    } else {
                        egui::ScrollArea::horizontal()
                            .id_salt("crumbs")
                            .stick_to_right(true)
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                            )
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                let crumbs = self.crumbs();
                                let n = crumbs.len();
                                for (i, (label, p)) in crumbs.into_iter().enumerate() {
                                    let last = i + 1 == n;
                                    let text = RichText::new(label);
                                    let text = if last { text.strong() } else { text };
                                    if ui.add(egui::Button::new(text).frame(false)).clicked() {
                                        *go = Some(p);
                                    }
                                    if !last {
                                        ui.label(
                                            RichText::new("›").color(Color32::from_white_alpha(90)),
                                        );
                                    }
                                }
                            });
                    }
                });
            });
        });
    }

    /// The folder / file list. Returns a folder to enter and whether a file was double-clicked.
    fn list(&mut self, ui: &mut egui::Ui, go: &mut Option<PathBuf>, accept: &mut bool) {
        if self.new_folder.is_some() {
            let mut create: Option<String> = None;
            let mut cancel = false;
            ui.horizontal(|ui| {
                ui.label("New folder");
                if let Some(text) = self.new_folder.as_mut() {
                    let r = ui.add(egui::TextEdit::singleline(text).desired_width(220.0));
                    if !r.has_focus() && !r.lost_focus() {
                        r.request_focus();
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        create = Some(text.clone());
                    } else if r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                        cancel = true;
                    }
                    if ui.button("Create").clicked() {
                        create = Some(text.clone());
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                }
            });
            if let Some(name) = create {
                match self.create_folder(&name) {
                    Ok(()) => {
                        self.new_folder = None;
                        self.error.clear();
                    }
                    Err(e) => self.error = e,
                }
            } else if cancel {
                self.new_folder = None;
                self.error.clear();
            }
            ui.add_space(2.0);
        }
        let row_h = 22.0;
        let n = self.entries.len();
        let size_w = if self.dir_mode { 0.0 } else { 80.0 };
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, row_h, n, |ui, range| {
                for i in range {
                    let (name, is_dir, size) = {
                        let e = &self.entries[i];
                        (e.name.clone(), e.is_dir, e.size)
                    };
                    let selected = if is_dir {
                        self.selected_dir.as_deref() == Some(name.as_str())
                    } else {
                        self.name == name
                    };
                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), row_h),
                        Sense::click(),
                    );
                    if selected {
                        ui.painter().rect_filled(
                            rect,
                            3.0,
                            Color32::from_rgba_unmultiplied(100, 140, 255, 64),
                        );
                    } else if resp.hovered() {
                        ui.painter()
                            .rect_filled(rect, 3.0, Color32::from_white_alpha(20));
                    }
                    let colour = if is_dir {
                        Color32::from_rgb(140, 190, 255)
                    } else {
                        Color32::from_white_alpha(210)
                    };
                    let clip = ui.painter().with_clip_rect(Rect::from_min_max(
                        rect.min,
                        Pos2::new(rect.right() - size_w, rect.bottom()),
                    ));
                    clip.text(
                        Pos2::new(rect.left() + 8.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        format!("{} {name}", if is_dir { "📁" } else { "  " }),
                        FontId::proportional(13.0),
                        colour,
                    );
                    if !is_dir && size_w > 0.0 {
                        ui.painter().text(
                            Pos2::new(rect.right() - 8.0, rect.center().y),
                            Align2::RIGHT_CENTER,
                            format_size(size),
                            FontId::proportional(12.0),
                            Color32::from_white_alpha(110),
                        );
                    }
                    if resp.double_clicked() {
                        if is_dir {
                            *go = Some(self.dir.join(&name));
                        } else if !self.dir_mode {
                            self.name = name;
                            *accept = true;
                        }
                    } else if resp.clicked() {
                        if is_dir {
                            self.selected_dir = Some(name);
                        } else if !self.dir_mode {
                            self.name = name;
                        }
                    }
                }
            });
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<Outcome> {
        let mut result = None;
        let mut go_dir: Option<PathBuf> = None;
        let mut accept = false;
        let title = self.title.clone();
        if popup::show(
            ctx,
            &format!("fb_{title}"),
            &title,
            Vec2::new(720.0, 500.0),
            // fixed size: tiling window managers then float the dialog instead of tiling it
            false,
            false,
            |ui| {
                if ui.input(|i| i.modifiers.command && i.key_pressed(Key::L)) {
                    self.editing_path = true;
                    self.path_text = self.dir.display().to_string();
                }
                let typing = self.editing_path || self.new_folder.is_some();
                if !typing && ui.input(|i| i.key_pressed(Key::Escape)) {
                    result = Some(Outcome::Cancelled);
                }
                let full = ui.available_rect_before_wrap();
                let bar_h = 38.0;
                let foot_h = if self.dir_mode { 64.0 } else { 92.0 };
                let bar = Rect::from_min_size(full.min, Vec2::new(full.width(), bar_h));
                let foot = Rect::from_min_max(
                    Pos2::new(full.left(), full.bottom() - foot_h),
                    full.right_bottom(),
                );
                let body = Rect::from_min_max(
                    Pos2::new(full.left(), bar.bottom()),
                    Pos2::new(full.right(), foot.top()),
                );
                let side = Rect::from_min_size(body.min, Vec2::new(150.0, body.height()));
                let center = Rect::from_min_max(side.right_top(), body.right_bottom());
                ui.painter().rect_filled(side, 0.0, DARK_VIEW);
                ui.painter()
                    .hline(full.x_range(), bar.bottom(), Stroke::new(1.0, DARK_BORDER));
                ui.painter()
                    .vline(side.right(), body.y_range(), Stroke::new(1.0, DARK_BORDER));
                ui.painter()
                    .hline(full.x_range(), foot.top(), Stroke::new(1.0, DARK_BORDER));
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(bar.shrink2(Vec2::new(8.0, 4.0))),
                    |ui| self.path_bar(ui, &mut go_dir),
                );
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(side.shrink2(Vec2::new(4.0, 0.0))),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("fb_side")
                            .show(ui, |ui| self.sidebar(ui, &mut go_dir));
                    },
                );
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(center.shrink2(Vec2::new(6.0, 4.0))),
                    |ui| self.list(ui, &mut go_dir, &mut accept),
                );
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(foot.shrink2(Vec2::new(10.0, 6.0))),
                    |ui| {
                        if !self.error.is_empty() {
                            ui.label(RichText::new(&self.error).color(Color32::LIGHT_RED));
                        }
                        if self.dir_mode {
                            let pick = self
                                .selected_dir
                                .as_ref()
                                .map_or_else(|| self.dir.clone(), |n| self.dir.join(n));
                            ui.horizontal(|ui| {
                                ui.label(format!("Folder: {}", pick.display()));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.button("Select Folder").clicked() {
                                            result = Some(Outcome::Chosen(pick.clone()));
                                        }
                                        if ui.button("Cancel").clicked() {
                                            result = Some(Outcome::Cancelled);
                                        }
                                    },
                                );
                            });
                            return;
                        }
                        ui.horizontal(|ui| {
                            ui.label(if self.saving { "File name" } else { "File" });
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut self.name)
                                    .desired_width(f32::INFINITY),
                            );
                            if self.focus_name {
                                r.request_focus();
                                self.focus_name = false;
                            }
                            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                accept = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            if !self.filter.is_empty()
                                && ui.checkbox(&mut self.all_files, "All files").changed()
                            {
                                self.reload();
                            }
                            if ui.checkbox(&mut self.show_hidden, "Hidden files").changed() {
                                self.reload();
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if let Some(p) = self.confirm_overwrite.clone() {
                                        if ui.button("Overwrite").clicked() {
                                            result = Some(Outcome::Chosen(p.clone()));
                                        }
                                        if ui.button("No").clicked() {
                                            self.confirm_overwrite = None;
                                        }
                                        ui.label(format!(
                                            "{} exists. Overwrite?",
                                            p.file_name().map_or_else(
                                                || p.display().to_string(),
                                                |n| n.to_string_lossy().to_string()
                                            )
                                        ));
                                    } else {
                                        let can = !self.name.trim().is_empty();
                                        if ui
                                            .add_enabled(
                                                can,
                                                egui::Button::new(if self.saving {
                                                    "Save"
                                                } else {
                                                    "Open"
                                                }),
                                            )
                                            .clicked()
                                        {
                                            accept = true;
                                        }
                                        if ui.button("Cancel").clicked() {
                                            result = Some(Outcome::Cancelled);
                                        }
                                    }
                                },
                            );
                        });
                    },
                );
            },
        ) {
            result = Some(Outcome::Cancelled);
        }
        if let Some(d) = go_dir {
            self.enter(d);
        }
        if accept {
            if let Some(p) = self.target() {
                if p.is_dir() {
                    self.enter(p);
                    self.name.clear();
                } else if self.saving && p.exists() {
                    self.confirm_overwrite = Some(p);
                } else if !self.saving && !p.exists() {
                    self.error = format!("{} does not exist", p.display());
                } else {
                    result = Some(Outcome::Chosen(p));
                }
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_and_filters() {
        let dir = std::env::temp_dir().join(format!("m2fb{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.ans"), b"x").unwrap();
        std::fs::write(dir.join("b.png"), b"x").unwrap();
        std::fs::write(dir.join(".hidden.ans"), b"x").unwrap();
        let b = FileBrowser::new("t", false, dir.to_str().unwrap(), "", &["ans"], "");
        let names: Vec<_> = b.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["sub", "a.ans"]);
        let mut b = FileBrowser::new("t", true, dir.to_str().unwrap(), "new", &["ans"], "ans");
        assert_eq!(b.target().unwrap(), dir.join("new.ans"));
        b.name = "x.png".into();
        assert_eq!(b.target().unwrap(), dir.join("x.png"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn new_folder_and_folder_mode() {
        let dir = std::env::temp_dir().join(format!("m2fbn{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("f.ans"), b"x").unwrap();
        let mut b = FileBrowser::new_dir("t", dir.to_str().unwrap());
        assert!(b.entries.is_empty(), "folder mode hides files");
        b.create_folder("fresh").unwrap();
        assert_eq!(b.dir, dir.join("fresh"), "goes into the new folder");
        assert!(dir.join("fresh").is_dir());
        b.dir = dir.clone();
        b.reload();
        assert!(b.create_folder("fresh").is_err(), "already exists");
        assert!(b.create_folder("a/b").is_err());
        assert!(b.create_folder("..").is_err());
        assert!(b.create_folder("  ").is_err());
        let mut ro = FileBrowser::new_dir("t", "/proc");
        assert!(
            ro.create_folder("nope").is_err(),
            "creation failure is reported"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn crumbs_lead_to_each_ancestor() {
        let mut b = FileBrowser::new_dir("t", "/");
        b.dir = PathBuf::from("/usr/share");
        let c = b.crumbs();
        if !cfg!(windows) {
            assert_eq!(c.len(), 3);
            assert_eq!(c[0].1, PathBuf::from("/"));
            assert_eq!(c[1].1, PathBuf::from("/usr"));
            assert_eq!(c[2].0, "share");
        }
    }
}
