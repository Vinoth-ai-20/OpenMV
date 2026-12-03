//! Reusable Zed-styled UI components: hairline pills, keybinding chips, breadcrumbs,
//! panel micro-headers, and status indicators.

use egui::{Color32, CornerRadius, Frame, Margin, Response, RichText, Stroke, Ui};

use crate::theme::ZedTokens;

/// Renders a crisp Zed-style toggle pill button with an optional muted shortcut hint.
pub fn zed_pill(
    ui: &mut Ui,
    tokens: &ZedTokens,
    active: bool,
    label: &str,
    shortcut: Option<&str>,
) -> Response {
    let fill = if active {
        tokens.border_selected
    } else {
        tokens.element_bg
    };
    let stroke = if active {
        tokens.border_focused
    } else {
        tokens.border_variant
    };
    let text_col = if active {
        tokens.text
    } else {
        tokens.text_muted
    };

    let mut rt = RichText::new(label).small().color(text_col);
    if active {
        rt = rt.strong();
    }
    let btn = egui::Button::new(rt)
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(CornerRadius::same(4));
    let resp = ui.add(btn);
    if let Some(sc) = shortcut {
        ui.label(
            RichText::new(sc)
                .monospace()
                .size(10.0)
                .color(tokens.text_placeholder),
        );
    }
    resp
}

/// Renders a quiet Zed keybinding chip (e.g. `Ctrl+Shift+P`).
pub fn zed_keycap(ui: &mut Ui, tokens: &ZedTokens, key_text: &str) {
    if key_text.is_empty() {
        return;
    }
    Frame::new()
        .fill(tokens.element_bg)
        .stroke(Stroke::new(1.0, tokens.border_variant))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(key_text)
                    .monospace()
                    .size(10.5)
                    .color(tokens.text_muted),
            );
        });
}

/// Renders a subtle colored status indicator dot followed by muted label text.
pub fn zed_status_dot(ui: &mut Ui, tokens: &ZedTokens, dot_color: Color32, label: &str) -> Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let (dot_rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
        ui.painter()
            .circle_filled(dot_rect.center(), 3.5, dot_color);
        ui.label(RichText::new(label).small().color(tokens.text_muted))
    })
    .response
}

/// Renders a compact Zed breadcrumb trail (`G1: Starter › M1 › C5`).
pub fn zed_breadcrumb(ui: &mut Ui, tokens: &ZedTokens, segments: &[(&str, bool)]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (idx, &(seg, emphasized)) in segments.iter().enumerate() {
            if idx > 0 {
                ui.label(
                    RichText::new("›")
                        .small()
                        .color(tokens.text_placeholder),
                );
            }
            let mut rt = RichText::new(seg).small();
            rt = if emphasized {
                rt.color(tokens.text).strong()
            } else {
                rt.color(tokens.text_muted)
            };
            ui.label(rt);
        }
    });
}

/// Renders a translucent Zed floating HUD card container inside the 3D viewport canvas.
pub fn hud_card_frame(tokens: &ZedTokens) -> Frame {
    let bg = Color32::from_rgba_unmultiplied(
        tokens.elevated_surface_bg.r(),
        tokens.elevated_surface_bg.g(),
        tokens.elevated_surface_bg.b(),
        220,
    );
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(8, 5))
}
