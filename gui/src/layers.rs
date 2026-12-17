//! The layers panel (legacy `layers_panel.js`): list, visibility and lock toggles, rename,
//! reorder by dragging, blend mode and opacity, plus a context menu.

use eframe::egui::{self, Align, Color32, Layout, RichText, Sense, Stroke, Vec2};
use moebius2_editor::Editor;

const BLENDS: [(&str, &str); 4] = [
    ("normal", "Normal"),
    ("multiply", "Multiply"),
    ("screen", "Screen"),
    ("overlay", "Overlay"),
];

#[derive(Default)]
pub struct LayersState {
    renaming: Option<(usize, String)>,
    drag: Option<usize>,
}

fn small_button(ui: &mut egui::Ui, glyph: &str, tip: &str, enabled: bool) -> bool {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(glyph).size(12.0)).small(),
    )
    .on_hover_text(tip)
    .clicked()
}

pub fn show(ui: &mut egui::Ui, ed: &mut Editor, st: &mut LayersState) {
    let count = ed.layer_count().max(1);
    let active = ed.active_layer.min(count - 1);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Layers").strong().size(11.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if small_button(ui, "×", "Delete Layer", count > 1) {
                ed.delete_layer(active as i64);
            }
            if small_button(ui, "⊞", "Flatten All Layers", count > 1) {
                ed.merge_all_layers();
            }
            if small_button(ui, "⊕", "Merge Down", active > 0) {
                ed.merge_layer_down(active as i64);
            }
            if small_button(ui, "▼", "Move Layer Down", active > 0) {
                ed.move_layer_down(active as i64);
            }
            if small_button(ui, "▲", "Move Layer Up", active + 1 < count) {
                ed.move_layer_up(active as i64);
            }
            if small_button(ui, "+", "Add Layer", true) {
                ed.ensure_layers();
                ed.add_layer(None);
            }
        });
    });
    let (blend, opacity) = ed
        .doc
        .layers
        .get(active)
        .map_or(("normal".to_string(), 1.0), |l| {
            (l.blend_mode.clone(), l.opacity)
        });
    ui.horizontal(|ui| {
        let shown = BLENDS
            .iter()
            .find(|(k, _)| *k == blend)
            .map_or("Normal", |(_, n)| *n);
        egui::ComboBox::from_id_salt("blend")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (key, name) in BLENDS {
                    if ui.selectable_label(blend == key, name).clicked() {
                        ed.ensure_layers();
                        ed.set_layer_blend_mode(active as i64, key);
                    }
                }
            });
        let mut pct = (opacity * 100.0).round() as f32;
        let r = ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).show_value(false));
        if r.changed() {
            ed.ensure_layers();
            ed.set_layer_opacity(active as i64, f64::from(pct) / 100.0);
        }
        ui.label(format!("{pct:.0} %"));
    });
    ui.separator();
    if ed.collab.is_some() {
        // the collaboration protocol shares one flat canvas: drawing on any layer sends the
        // cells, but the layers themselves (and changes to them) stay on this computer
        ui.label(
            RichText::new(
                "Layers are local to you in a shared session. Everyone else sees the combined canvas.",
            )
            .size(11.0)
            .italics()
            .color(Color32::from_white_alpha(140)),
        );
        ui.add_space(2.0);
    }

    // Highest layer on top. Plain documents show their one implicit layer.
    let mut rows: Vec<egui::Rect> = Vec::new();
    let mut ctx_action: Option<(usize, &'static str)> = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for i in (0..count).rev() {
                let (name, visible, locked) = match ed.doc.layers.get(i) {
                    Some(l) => (l.name.clone(), l.visible, l.locked),
                    None => ("Background".to_string(), true, false),
                };
                let (rect, resp) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 22.0),
                    Sense::click_and_drag(),
                );
                rows.push(rect);
                if i == active {
                    ui.painter()
                        .rect_filled(rect, 2.0, Color32::from_white_alpha(28));
                } else if resp.hovered() {
                    ui.painter()
                        .rect_filled(rect, 2.0, Color32::from_white_alpha(12));
                }
                let dot =
                    egui::Rect::from_min_size(rect.min + Vec2::new(4.0, 2.0), Vec2::splat(18.0));
                let lock = dot.translate(Vec2::new(20.0, 0.0));
                let dim = Color32::from_gray(90);
                ui.painter().text(
                    dot.center(),
                    egui::Align2::CENTER_CENTER,
                    "●",
                    egui::FontId::proportional(12.0),
                    if visible {
                        Color32::from_gray(210)
                    } else {
                        dim
                    },
                );
                ui.painter().text(
                    lock.center(),
                    egui::Align2::CENTER_CENTER,
                    if locked { "■" } else { "□" },
                    egui::FontId::proportional(12.0),
                    if locked { Color32::from_gray(210) } else { dim },
                );
                let name_pos = rect.min + Vec2::new(48.0, 4.0);
                let renaming_here = st.renaming.as_ref().is_some_and(|(r, _)| *r == i);
                if renaming_here {
                    if let Some((_, text)) = st.renaming.as_mut() {
                        let edit_rect = egui::Rect::from_min_size(
                            name_pos - Vec2::new(0.0, 3.0),
                            Vec2::new(rect.width() - 52.0, 20.0),
                        );
                        let r = ui.put(edit_rect, egui::TextEdit::singleline(text));
                        // Ask for focus only when the field has not got it yet: asking again in the
                        // frame Enter was pressed cancels the lost-focus that ends the edit.
                        if !r.has_focus() && !r.lost_focus() {
                            r.request_focus();
                        }
                        let done = r.lost_focus();
                        let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        if done || cancel {
                            let t = text.trim().to_string();
                            if !cancel && !t.is_empty() {
                                ed.ensure_layers();
                                ed.rename_layer(i as i64, &t);
                            }
                            st.renaming = None;
                        }
                    }
                } else {
                    ui.painter().text(
                        name_pos,
                        egui::Align2::LEFT_TOP,
                        &name,
                        egui::FontId::proportional(12.0),
                        Color32::from_gray(215),
                    );
                }
                if resp.clicked() && !renaming_here {
                    let x = resp
                        .interact_pointer_pos()
                        .map_or(0.0, |p| p.x - rect.min.x);
                    if x < 24.0 {
                        ed.ensure_layers();
                        ed.set_layer_visible(i as i64, !visible);
                    } else if x < 44.0 {
                        ed.ensure_layers();
                        ed.set_layer_locked(i as i64, !locked);
                    } else {
                        ed.set_active_layer(i as i64);
                    }
                }
                if resp.double_clicked() {
                    st.renaming = Some((i, name.clone()));
                }
                if resp.drag_started() {
                    st.drag = Some(i);
                }
                resp.context_menu(|ui| {
                    ed.set_active_layer(i as i64);
                    for (label, key, enabled) in [
                        ("Rename", "rename", true),
                        ("Duplicate", "duplicate", true),
                        ("Move Up", "up", i + 1 < count),
                        ("Move Down", "down", i > 0),
                        ("Merge Down", "merge", i > 0),
                        ("Delete", "delete", count > 1),
                    ] {
                        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                            ctx_action = Some((i, key));
                            ui.close();
                        }
                    }
                });
            }
        });
    if let Some(from) = st.drag {
        if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
            // gap index counted from the top, as in the legacy drop indicator
            let gap = rows
                .iter()
                .position(|r| p.y < r.center().y)
                .unwrap_or(rows.len());
            let y = if gap == 0 {
                rows.first().map_or(p.y, |r| r.top())
            } else {
                rows.get(gap - 1).map_or(p.y, |r| r.bottom())
            };
            if let Some(r) = rows.first() {
                ui.painter().line_segment(
                    [egui::pos2(r.left(), y), egui::pos2(r.right(), y)],
                    Stroke::new(2.0, Color32::from_rgb(96, 130, 200)),
                );
            }
            if ui.input(|i| i.pointer.any_released()) {
                let n = count as i64;
                let to = (n - 1 - gap as i64).clamp(0, n - 1);
                if to != from as i64 && count > 1 {
                    ed.move_layer_to(from as i64, to);
                }
                st.drag = None;
            }
        } else {
            st.drag = None;
        }
    }
    if let Some((i, key)) = ctx_action {
        match key {
            "rename" => {
                let name = ed
                    .doc
                    .layers
                    .get(i)
                    .map(|l| l.name.clone())
                    .unwrap_or_default();
                st.renaming = Some((i, name));
            }
            "duplicate" => ed.duplicate_layer(),
            "up" => ed.move_layer_up(i as i64),
            "down" => ed.move_layer_down(i as i64),
            "merge" => ed.merge_layer_down(i as i64),
            "delete" => ed.delete_layer(i as i64),
            _ => {}
        }
    }
}
