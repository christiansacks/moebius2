//! Dialogs as real OS windows (egui viewports) instead of floating egui windows: they get the
//! window manager's own title bar, can be moved outside the main window, and are centred over it.

use eframe::egui::{self, Context, Pos2, Ui, Vec2, ViewportBuilder, ViewportId};

#[allow(deprecated)]
fn key(s: &str) -> egui::Id {
    egui::Id::new(s)
}

/// Forget remembered window positions, so the next dialogs are centred over the main window again.
pub fn reset(ctx: &Context) {
    ctx.data_mut(|d| {
        let g = d.get_temp::<u32>(key("popup_gen")).unwrap_or(0);
        d.insert_temp(key("popup_gen"), g + 1);
    });
}

/// Show `body` in its own window of `size` (inner, in points). Returns true when the user closed
/// the window with the window manager's close button.
pub fn show(
    ctx: &Context,
    id: &str,
    title: &str,
    size: Vec2,
    resizable: bool,
    margin: bool,
    mut body: impl FnMut(&mut Ui),
) -> bool {
    let gen = ctx.data(|d| d.get_temp::<u32>(key("popup_gen")).unwrap_or(0));
    let pos_key = key(&format!("popup_pos_{id}_{gen}"));
    // (reading the input inside `data_mut` would deadlock on the context lock)
    let main = ctx.input(|i| i.viewport().outer_rect);
    let pos = ctx.data_mut(|d| {
        if let Some(p) = d.get_temp::<Pos2>(pos_key) {
            return Some(p);
        }
        let p = main?.center() - size / 2.0;
        d.insert_temp(pos_key, p);
        Some(p)
    });
    let mut builder = ViewportBuilder::default()
        .with_title(title)
        .with_inner_size(size)
        .with_resizable(resizable)
        .with_minimize_button(false)
        .with_maximize_button(false)
        .with_window_type(egui::X11WindowType::Dialog);
    if let Some(p) = pos {
        builder = builder.with_position(p);
    }
    // Windows and macOS do not stack a new top-level window above its siblings reliably (a dialog
    // opened while the main window is still being created lands behind it), so ask for focus
    // during the first few frames of every newly opened dialog.
    let seen_key = key(&format!("popup_seen_{id}"));
    let now = ctx.cumulative_frame_nr();
    let opened = ctx.data_mut(|d| {
        let (last, count) = d.get_temp::<(u64, u32)>(seen_key).unwrap_or((0, 0));
        let count = if last + 1 >= now && last != 0 {
            count + 1
        } else {
            0
        };
        d.insert_temp(seen_key, (now, count));
        count
    });
    if opened < 10 {
        ctx.request_repaint();
    }
    ctx.show_viewport_immediate(ViewportId::from_hash_of(id), builder, |ui, _class| {
        if opened < 10 {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        let frame = if margin {
            egui::Frame::central_panel(ui.style())
        } else {
            egui::Frame::NONE.fill(ui.visuals().panel_fill)
        };
        egui::CentralPanel::default()
            .frame(frame)
            .show(ui, |ui| body(ui));
        ui.input(|i| i.viewport().close_requested())
    })
}
