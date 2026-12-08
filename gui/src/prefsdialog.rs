//! The Preferences dialog, including the function-key character set editor.

use crate::chargrid::CharGrid;
use crate::popup;
use crate::prefs::Prefs;
use eframe::egui::{self, Color32, Sense, Stroke, Vec2};

pub enum Result {
    Save(Box<Prefs>),
    Cancel,
}

pub struct PrefsDialog {
    pub draft: Prefs,
    set: usize,
    slot: usize,
    grid: CharGrid,
    defaults: Vec<[u8; 12]>,
}

impl PrefsDialog {
    pub fn new(
        ctx: &egui::Context,
        prefs: &Prefs,
        current_sets: &[[u8; 12]],
        defaults: &[[u8; 12]],
        grid: CharGrid,
    ) -> PrefsDialog {
        let _ = ctx;
        let mut draft = prefs.clone();
        if draft.fkeys.is_none() {
            draft.fkeys = Some(current_sets.to_vec());
        }
        PrefsDialog {
            draft,
            set: prefs
                .default_fkeys
                .min(current_sets.len().saturating_sub(1)),
            slot: 0,
            grid,
            defaults: defaults.to_vec(),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<Result> {
        let mut result = None;
        if popup::show(
            ctx,
            "prefs",
            "Preferences",
            Vec2::new(640.0, 700.0),
            false,
            true,
            |ui| {
                let mut d = std::mem::take(&mut self.draft);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(290.0);
                        egui::Grid::new("prefs").num_columns(2).show(ui, |ui| {
                            ui.label("Nickname");
                            ui.add(egui::TextEdit::singleline(&mut d.nick).desired_width(150.0));
                            ui.end_row();
                            ui.label("Group");
                            ui.add(egui::TextEdit::singleline(&mut d.group).desired_width(150.0));
                            ui.end_row();
                            ui.label("Rows for New Documents");
                            ui.add(
                                egui::DragValue::new(&mut d.new_document_rows).range(1..=100_000),
                            );
                            ui.end_row();
                        });
                        ui.checkbox(&mut d.use_numpad, "Use Numpad Keys as Function Keys");
                        ui.checkbox(&mut d.use_shift, "Use Shift and Movement to Select");
                        ui.checkbox(&mut d.use_flashing_cursor, "Use Flashing Box-type Cursor");
                        ui.checkbox(&mut d.hide_scrollbars, "Hide Scrollbars");
                        ui.checkbox(&mut d.unsaved_changes, "Reminders for Unsaved Changes");
                        ui.checkbox(&mut d.use_pixel_aliasing, "Smooth Blocks When Zooming");
                        ui.checkbox(&mut d.smallscale_guide, "80×25 Guide Turned on by Default");
                    });
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.label("Function key character sets");
                        let n = d.fkeys.as_ref().map_or(0, Vec::len);
                        ui.horizontal(|ui| {
                            ui.label("Set");
                            egui::ComboBox::from_id_salt("fkset")
                                .selected_text(format!("{}", self.set + 1))
                                .show_ui(ui, |ui| {
                                    for i in 0..n {
                                        ui.selectable_value(&mut self.set, i, format!("{}", i + 1));
                                    }
                                });
                            ui.label("Default set");
                            ui.add(
                                egui::DragValue::new(&mut d.default_fkeys)
                                    .range(0..=n.saturating_sub(1)),
                            );
                        });
                        let scale = 2.0;
                        let g = self.grid.glyph * scale;
                        let current = d
                            .fkeys
                            .as_ref()
                            .and_then(|s| s.get(self.set))
                            .copied()
                            .unwrap_or([32; 12]);
                        ui.horizontal(|ui| {
                            for (i, code) in current.iter().enumerate() {
                                ui.vertical(|ui| {
                                    ui.label(format!("F{}", i + 1));
                                    let (r, resp) = ui.allocate_exact_size(g, Sense::click());
                                    ui.painter().rect_filled(r, 0.0, Color32::BLACK);
                                    self.grid.draw(ui, r, *code);
                                    if i == self.slot {
                                        ui.painter().rect_stroke(
                                            r.expand(2.0),
                                            0.0,
                                            Stroke::new(2.0, Color32::YELLOW),
                                            egui::StrokeKind::Outside,
                                        );
                                    }
                                    if resp.clicked() {
                                        self.slot = i;
                                    }
                                });
                            }
                        });
                        ui.label(format!("Pick a character for F{}:", self.slot + 1));
                        if let Some(code) = self.grid.show(ui, scale) {
                            if let Some(set) = d.fkeys.as_mut().and_then(|s| s.get_mut(self.set)) {
                                set[self.slot] = code;
                                self.slot = (self.slot + 1) % 12;
                            }
                        }
                    });
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Reset Function Key Definitions").clicked() {
                        d.fkeys = Some(self.defaults.clone());
                    }
                    if ui.button("Save").clicked() {
                        result = Some(Result::Save(Box::new(d.clone())));
                    }
                    if ui.button("Cancel").clicked() {
                        result = Some(Result::Cancel);
                    }
                });
                self.draft = d;
            },
        ) {
            result = Some(Result::Cancel);
        }
        result
    }
}
