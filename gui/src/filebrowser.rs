//! A small in-app file browser used for every open / save / export dialog, so the program needs
//! no native dialog library.

use crate::popup;
use eframe::egui::{self, RichText, Vec2};
use std::path::{Path, PathBuf};

pub enum Outcome {
    Chosen(PathBuf),
    Cancelled,
}

pub struct FileBrowser {
    title: String,
    saving: bool,
    /// Lower-case extensions to list (empty = all files).
    filter: Vec<String>,
    default_ext: String,
    dir: PathBuf,
    dir_text: String,
    name: String,
    entries: Vec<(String, bool)>,
    show_hidden: bool,
    all_files: bool,
    confirm_overwrite: Option<PathBuf>,
    error: String,
    focus_name: bool,
    dir_mode: bool,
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
            dir_text: String::new(),
            dir,
            name: suggested.to_string(),
            entries: Vec::new(),
            show_hidden: false,
            all_files: filter.is_empty(),
            confirm_overwrite: None,
            error: String::new(),
            focus_name: true,
            dir_mode: false,
        };
        b.reload();
        b
    }

    /// A folder chooser: lists folders only and returns the folder being shown.
    pub fn new_dir(title: &str, start: &str) -> FileBrowser {
        let mut b = FileBrowser::new(title, false, start, "", &[], "");
        b.dir_mode = true;
        b.reload();
        b
    }

    fn reload(&mut self) {
        self.dir_text = self.dir.display().to_string();
        self.entries.clear();
        match std::fs::read_dir(&self.dir) {
            Ok(rd) => {
                self.error.clear();
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if !self.show_hidden && name.starts_with('.') {
                        continue;
                    }
                    let is_dir = e.path().is_dir();
                    if self.dir_mode && !is_dir {
                        continue;
                    }
                    if !is_dir && !self.all_files && !self.matches(&name) {
                        continue;
                    }
                    self.entries.push((name, is_dir));
                }
                self.entries.sort_by(|a, b| {
                    b.1.cmp(&a.1)
                        .then(a.0.to_lowercase().cmp(&b.0.to_lowercase()))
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
            self.reload();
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

    pub fn show(&mut self, ctx: &egui::Context) -> Option<Outcome> {
        let mut result = None;
        let mut go_dir: Option<PathBuf> = None;
        let mut accept = false;
        if popup::show(
            ctx,
            &format!("fb_{}", self.title),
            &self.title.clone(),
            Vec2::new(580.0, 470.0),
            false,
            true,
            |ui| {
                ui.horizontal(|ui| {
                    if ui.button("⬆").on_hover_text("Parent folder").clicked() {
                        go_dir = self.dir.parent().map(Path::to_path_buf);
                    }
                    if ui.button("⌂").on_hover_text("Home folder").clicked() {
                        go_dir = std::env::var_os("HOME")
                            .or_else(|| std::env::var_os("USERPROFILE"))
                            .map(PathBuf::from);
                    }
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.dir_text).desired_width(f32::INFINITY),
                    );
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        go_dir = Some(PathBuf::from(self.dir_text.clone()));
                    }
                });
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (name, is_dir) in self.entries.clone() {
                            let label = if is_dir {
                                format!("📁 {name}")
                            } else {
                                name.clone()
                            };
                            let selected = !is_dir && self.name == name;
                            let r = ui.selectable_label(selected, label);
                            if r.clicked() {
                                if is_dir {
                                    go_dir = Some(self.dir.join(&name));
                                } else {
                                    self.name = name.clone();
                                }
                            }
                            if r.double_clicked() && !is_dir {
                                self.name = name;
                                accept = true;
                            }
                        }
                    });
                if !self.error.is_empty() {
                    ui.label(RichText::new(&self.error).color(egui::Color32::LIGHT_RED));
                }
                if self.dir_mode {
                    ui.label(self.dir.display().to_string());
                    ui.horizontal(|ui| {
                        if ui.button("Select this folder").clicked() {
                            result = Some(Outcome::Chosen(self.dir.clone()));
                        }
                        if ui.button("Cancel").clicked() {
                            result = Some(Outcome::Cancelled);
                        }
                    });
                    return;
                }
                ui.horizontal(|ui| {
                    ui.label(if self.saving { "File name" } else { "File" });
                    let r = ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(280.0));
                    if self.focus_name {
                        r.request_focus();
                        self.focus_name = false;
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        accept = true;
                    }
                    if !self.filter.is_empty()
                        && ui.checkbox(&mut self.all_files, "All files").changed()
                    {
                        self.reload();
                    }
                    if ui.checkbox(&mut self.show_hidden, "Hidden").changed() {
                        self.reload();
                    }
                });
                if let Some(p) = self.confirm_overwrite.clone() {
                    ui.label(format!("{} exists. Overwrite?", p.display()));
                    ui.horizontal(|ui| {
                        if ui.button("Overwrite").clicked() {
                            result = Some(Outcome::Chosen(p));
                        }
                        if ui.button("No").clicked() {
                            self.confirm_overwrite = None;
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        if ui
                            .button(if self.saving { "Save" } else { "Open" })
                            .clicked()
                        {
                            accept = true;
                        }
                        if ui.button("Cancel").clicked() {
                            result = Some(Outcome::Cancelled);
                        }
                    });
                }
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
        let names: Vec<_> = b.entries.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(names, ["sub", "a.ans"]);
        let mut b = FileBrowser::new("t", true, dir.to_str().unwrap(), "new", &["ans"], "ans");
        assert_eq!(b.target().unwrap(), dir.join("new.ans"));
        b.name = "x.png".into();
        assert_eq!(b.target().unwrap(), dir.join("x.png"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
