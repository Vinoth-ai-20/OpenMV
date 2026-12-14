//! Independent geometric vector icons painted via `egui::Painter` so every menu item,
//! toolbar button, dock rail, and floating window renders crisply across platforms
//! with automatic `ZedTokens` theme tinting and zero external font-glyph gaps.

use egui::{
    Color32, CornerRadius, Frame, Margin, Pos2, Rect, Response, RichText, Sense, Stroke, Ui,
};

use crate::theme::ZedTokens;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    FileNew,
    FileOpen,
    FileSave,
    ImageExport,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    Orbit,
    SelectClick,
    BoxSelect,
    BrushSelect,
    Inquire,
    BuildAtom,
    PeriodicTable,
    AtomList,
    Clean,
    AddH,
    Rebond,
    Symmetrize,
    Preferences,
    Surfaces,
    Orbitals,
    Spectra,
    Graph3D,
    CalcSetup,
    JobCluster,
    LogFile,
    Palette,
    QuickGo,
    ThemeToggle,
    WindowLayout,
    Help,
    RunCalc,
}

/// Paints a crisp geometric vector icon inside `rect`.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.5;
    let stroke = Stroke::new(1.35, color);
    let thin = Stroke::new(1.0, color);

    match icon {
        Icon::FileNew => {
            let doc = Rect::from_center_size(c, egui::vec2(s * 1.15, s * 1.45));
            painter.rect_stroke(doc, 1.5, stroke, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.28, 0.0),
                    c + egui::vec2(s * 0.28, 0.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(0.0, -s * 0.28),
                    c + egui::vec2(0.0, s * 0.28),
                ],
                stroke,
            );
        }
        Icon::FileOpen => {
            let body = Rect::from_min_max(
                Pos2::new(c.x - s * 0.7, c.y - s * 0.35),
                Pos2::new(c.x + s * 0.7, c.y + s * 0.55),
            );
            painter.rect_stroke(body, 1.5, stroke, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    Pos2::new(c.x - s * 0.7, c.y - s * 0.35),
                    Pos2::new(c.x - s * 0.2, c.y - s * 0.6),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - s * 0.2, c.y - s * 0.6),
                    Pos2::new(c.x + s * 0.25, c.y - s * 0.35),
                ],
                stroke,
            );
        }
        Icon::FileSave => {
            let box_r = Rect::from_center_size(c, egui::vec2(s * 1.35, s * 1.35));
            painter.rect_stroke(box_r, 1.5, stroke, egui::StrokeKind::Middle);
            let slot = Rect::from_min_max(
                Pos2::new(c.x - s * 0.35, box_r.top()),
                Pos2::new(c.x + s * 0.35, c.y - s * 0.1),
            );
            painter.rect_stroke(slot, 0.5, thin, egui::StrokeKind::Middle);
        }
        Icon::ImageExport => {
            let frame = Rect::from_center_size(c, egui::vec2(s * 1.45, s * 1.15));
            painter.rect_stroke(frame, 1.5, stroke, egui::StrokeKind::Middle);
            painter.circle_stroke(c + egui::vec2(-s * 0.3, -s * 0.18), s * 0.15, thin);
            painter.line_segment(
                [
                    Pos2::new(frame.left() + 2.0, frame.bottom() - 2.0),
                    c + egui::vec2(0.0, -s * 0.05),
                ],
                thin,
            );
            painter.line_segment(
                [
                    c + egui::vec2(0.0, -s * 0.05),
                    Pos2::new(frame.right() - 2.0, frame.bottom() - 2.0),
                ],
                thin,
            );
        }
        Icon::Undo => {
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.55, -s * 0.1),
                    c + egui::vec2(s * 0.45, -s * 0.1),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(s * 0.45, -s * 0.1),
                    c + egui::vec2(s * 0.45, s * 0.45),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.55, -s * 0.1),
                    c + egui::vec2(-s * 0.15, -s * 0.48),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.55, -s * 0.1),
                    c + egui::vec2(-s * 0.15, s * 0.28),
                ],
                stroke,
            );
        }
        Icon::Redo => {
            painter.line_segment(
                [
                    c + egui::vec2(s * 0.55, -s * 0.1),
                    c + egui::vec2(-s * 0.45, -s * 0.1),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.45, -s * 0.1),
                    c + egui::vec2(-s * 0.45, s * 0.45),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(s * 0.55, -s * 0.1),
                    c + egui::vec2(s * 0.15, -s * 0.48),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(s * 0.55, -s * 0.1),
                    c + egui::vec2(s * 0.15, s * 0.28),
                ],
                stroke,
            );
        }
        Icon::Cut => {
            painter.circle_stroke(c + egui::vec2(-s * 0.35, s * 0.35), s * 0.22, thin);
            painter.circle_stroke(c + egui::vec2(s * 0.35, s * 0.35), s * 0.22, thin);
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.25, s * 0.18),
                    c + egui::vec2(s * 0.4, -s * 0.55),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(s * 0.25, s * 0.18),
                    c + egui::vec2(-s * 0.4, -s * 0.55),
                ],
                stroke,
            );
        }
        Icon::Copy => {
            let back = Rect::from_center_size(
                c + egui::vec2(-s * 0.18, -s * 0.18),
                egui::vec2(s * 0.9, s * 1.1),
            );
            let front = Rect::from_center_size(
                c + egui::vec2(s * 0.18, s * 0.18),
                egui::vec2(s * 0.9, s * 1.1),
            );
            painter.rect_stroke(back, 1.0, thin, egui::StrokeKind::Middle);
            painter.rect_stroke(front, 1.0, stroke, egui::StrokeKind::Middle);
        }
        Icon::Paste => {
            let board =
                Rect::from_center_size(c + egui::vec2(0.0, s * 0.1), egui::vec2(s * 1.1, s * 1.25));
            painter.rect_stroke(board, 1.5, stroke, egui::StrokeKind::Middle);
            let clip = Rect::from_center_size(
                c + egui::vec2(0.0, -s * 0.55),
                egui::vec2(s * 0.55, s * 0.25),
            );
            painter.rect_filled(clip, 1.0, color);
        }
        Icon::Delete => {
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.48, -s * 0.48),
                    c + egui::vec2(s * 0.48, s * 0.48),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.48, s * 0.48),
                    c + egui::vec2(s * 0.48, -s * 0.48),
                ],
                stroke,
            );
        }
        Icon::Orbit => {
            painter.circle_stroke(c, s * 0.65, stroke);
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.72, 0.0),
                    c + egui::vec2(s * 0.72, 0.0),
                ],
                thin,
            );
            painter.circle_filled(c, s * 0.18, color);
        }
        Icon::SelectClick => {
            let tip = c + egui::vec2(-s * 0.35, -s * 0.55);
            painter.line_segment([tip, c + egui::vec2(-s * 0.35, s * 0.55)], stroke);
            painter.line_segment([tip, c + egui::vec2(s * 0.45, s * 0.05)], stroke);
            painter.line_segment(
                [
                    c + egui::vec2(s * 0.45, s * 0.05),
                    c + egui::vec2(0.0, s * 0.12),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(0.0, s * 0.12),
                    c + egui::vec2(s * 0.28, s * 0.6),
                ],
                stroke,
            );
        }
        Icon::BoxSelect => {
            let r = Rect::from_center_size(c, egui::vec2(s * 1.25, s * 1.05));
            let tl = r.left_top();
            let tr = r.right_top();
            let bl = r.left_bottom();
            let br = r.right_bottom();
            let d = s * 0.32;
            for (p, dx, dy) in [(tl, d, d), (tr, -d, d), (bl, d, -d), (br, -d, -d)] {
                painter.line_segment([p, p + egui::vec2(dx, 0.0)], stroke);
                painter.line_segment([p, p + egui::vec2(0.0, dy)], stroke);
            }
            painter.rect_stroke(
                r.shrink(2.0),
                0.5,
                Stroke::new(0.8, color.gamma_multiply(0.6)),
                egui::StrokeKind::Middle,
            );
        }
        Icon::BrushSelect => {
            painter.circle_stroke(c, s * 0.58, stroke);
            painter.circle_filled(c, s * 0.2, color);
        }
        Icon::Inquire => {
            let p1 = c + egui::vec2(-s * 0.55, s * 0.45);
            let p2 = c + egui::vec2(s * 0.55, -s * 0.45);
            painter.line_segment([p1, p2], stroke);
            painter.circle_filled(p1, s * 0.17, color);
            painter.circle_filled(p2, s * 0.17, color);
        }
        Icon::BuildAtom => {
            let a = c + egui::vec2(-s * 0.45, 0.0);
            let b = c + egui::vec2(s * 0.45, -s * 0.38);
            let d = c + egui::vec2(s * 0.45, s * 0.38);
            painter.line_segment([a, b], stroke);
            painter.line_segment([a, d], stroke);
            painter.circle_filled(a, s * 0.24, color);
            painter.circle_stroke(b, s * 0.19, stroke);
            painter.circle_stroke(d, s * 0.19, stroke);
        }
        Icon::PeriodicTable => {
            let grid = Rect::from_center_size(c, egui::vec2(s * 1.45, s * 1.1));
            painter.rect_stroke(grid, 1.0, stroke, egui::StrokeKind::Middle);
            painter.line_segment(
                [Pos2::new(grid.left(), c.y), Pos2::new(grid.right(), c.y)],
                thin,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - s * 0.22, grid.top()),
                    Pos2::new(c.x - s * 0.22, grid.bottom()),
                ],
                thin,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x + s * 0.22, grid.top()),
                    Pos2::new(c.x + s * 0.22, grid.bottom()),
                ],
                thin,
            );
        }
        Icon::AtomList => {
            let box_r = Rect::from_center_size(c, egui::vec2(s * 1.35, s * 1.25));
            painter.rect_stroke(box_r, 1.0, stroke, egui::StrokeKind::Middle);
            for y_off in [-0.25_f32, 0.05, 0.35] {
                painter.line_segment(
                    [
                        Pos2::new(box_r.left() + 2.5, c.y + s * y_off),
                        Pos2::new(box_r.right() - 2.5, c.y + s * y_off),
                    ],
                    thin,
                );
            }
        }
        Icon::Clean => {
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.5, s * 0.5),
                    c + egui::vec2(s * 0.45, -s * 0.45),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(s * 0.1, -s * 0.55),
                    c + egui::vec2(s * 0.55, -s * 0.1),
                ],
                stroke,
            );
            painter.circle_filled(c + egui::vec2(-s * 0.38, -s * 0.32), s * 0.14, color);
        }
        Icon::AddH => {
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.55, 0.0),
                    c + egui::vec2(-s * 0.05, 0.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.3, -s * 0.25),
                    c + egui::vec2(-s * 0.3, s * 0.25),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(s * 0.15, -s * 0.45),
                    c + egui::vec2(s * 0.15, s * 0.45),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(s * 0.55, -s * 0.45),
                    c + egui::vec2(s * 0.55, s * 0.45),
                ],
                stroke,
            );
            painter.line_segment(
                [c + egui::vec2(s * 0.15, 0.0), c + egui::vec2(s * 0.55, 0.0)],
                stroke,
            );
        }
        Icon::Rebond => {
            let p1 = c + egui::vec2(-s * 0.45, 0.0);
            let p2 = c + egui::vec2(s * 0.45, 0.0);
            painter.line_segment(
                [
                    p1 + egui::vec2(0.0, -s * 0.12),
                    p2 + egui::vec2(0.0, -s * 0.12),
                ],
                thin,
            );
            painter.line_segment(
                [
                    p1 + egui::vec2(0.0, s * 0.12),
                    p2 + egui::vec2(0.0, s * 0.12),
                ],
                thin,
            );
            painter.circle_filled(p1, s * 0.2, color);
            painter.circle_filled(p2, s * 0.2, color);
        }
        Icon::Symmetrize => {
            painter.line_segment(
                [
                    c + egui::vec2(0.0, -s * 0.65),
                    c + egui::vec2(0.0, s * 0.65),
                ],
                thin,
            );
            painter.circle_stroke(c + egui::vec2(-s * 0.42, 0.0), s * 0.2, stroke);
            painter.circle_filled(c + egui::vec2(s * 0.42, 0.0), s * 0.2, color);
        }
        Icon::Preferences => {
            for (y_off, knob_x) in [(-0.35_f32, -0.2_f32), (0.0, 0.25), (0.35, -0.1)] {
                painter.line_segment(
                    [
                        c + egui::vec2(-s * 0.6, s * y_off),
                        c + egui::vec2(s * 0.6, s * y_off),
                    ],
                    thin,
                );
                painter.circle_filled(c + egui::vec2(s * knob_x, s * y_off), s * 0.18, color);
            }
        }
        Icon::Surfaces => {
            let r = Rect::from_center_size(c, egui::vec2(s * 1.15, s * 1.15));
            painter.rect_stroke(r, 2.0, stroke, egui::StrokeKind::Middle);
            painter.circle_stroke(c, s * 0.3, thin);
        }
        Icon::Orbitals => {
            painter.circle_stroke(c + egui::vec2(-s * 0.28, 0.0), s * 0.34, stroke);
            painter.circle_filled(
                c + egui::vec2(s * 0.28, 0.0),
                s * 0.34,
                color.gamma_multiply(0.65),
            );
        }
        Icon::Spectra => {
            let pts = [
                c + egui::vec2(-s * 0.65, s * 0.4),
                c + egui::vec2(-s * 0.3, s * 0.4),
                c + egui::vec2(-s * 0.1, -s * 0.55),
                c + egui::vec2(s * 0.1, s * 0.4),
                c + egui::vec2(s * 0.35, -s * 0.25),
                c + egui::vec2(s * 0.65, s * 0.4),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], stroke);
            }
        }
        Icon::Graph3D => {
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.5, -s * 0.55),
                    c + egui::vec2(-s * 0.5, s * 0.5),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.5, s * 0.5),
                    c + egui::vec2(s * 0.6, s * 0.5),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.5, s * 0.5),
                    c + egui::vec2(s * 0.05, -s * 0.15),
                ],
                thin,
            );
            painter.circle_filled(c + egui::vec2(s * 0.25, -s * 0.25), s * 0.18, color);
        }
        Icon::CalcSetup => {
            painter.circle_stroke(c, s * 0.52, stroke);
            painter.circle_filled(c, s * 0.18, color);
        }
        Icon::JobCluster => {
            let top = Rect::from_center_size(
                c + egui::vec2(0.0, -s * 0.32),
                egui::vec2(s * 1.3, s * 0.46),
            );
            let bot = Rect::from_center_size(
                c + egui::vec2(0.0, s * 0.32),
                egui::vec2(s * 1.3, s * 0.46),
            );
            painter.rect_stroke(top, 1.0, stroke, egui::StrokeKind::Middle);
            painter.rect_stroke(bot, 1.0, stroke, egui::StrokeKind::Middle);
            painter.circle_filled(top.left_center() + egui::vec2(3.5, 0.0), 1.5, color);
            painter.circle_filled(bot.left_center() + egui::vec2(3.5, 0.0), 1.5, color);
        }
        Icon::LogFile => {
            let doc = Rect::from_center_size(c, egui::vec2(s * 1.15, s * 1.4));
            painter.rect_stroke(doc, 1.5, stroke, egui::StrokeKind::Middle);
            for y_off in [-0.28_f32, 0.0, 0.28] {
                painter.line_segment(
                    [
                        c + egui::vec2(-s * 0.3, s * y_off),
                        c + egui::vec2(s * 0.3, s * y_off),
                    ],
                    thin,
                );
            }
        }
        Icon::Palette => {
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.45, -s * 0.4),
                    c + egui::vec2(-s * 0.05, 0.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.05, 0.0),
                    c + egui::vec2(-s * 0.45, s * 0.4),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    c + egui::vec2(s * 0.05, s * 0.42),
                    c + egui::vec2(s * 0.55, s * 0.42),
                ],
                stroke,
            );
        }
        Icon::QuickGo => {
            painter.circle_stroke(c + egui::vec2(-s * 0.1, -s * 0.1), s * 0.45, stroke);
            painter.line_segment(
                [
                    c + egui::vec2(s * 0.22, s * 0.22),
                    c + egui::vec2(s * 0.6, s * 0.6),
                ],
                stroke,
            );
        }
        Icon::ThemeToggle => {
            painter.circle_stroke(c, s * 0.55, stroke);
            painter.circle_filled(c + egui::vec2(-s * 0.15, 0.0), s * 0.28, color);
        }
        Icon::WindowLayout => {
            let r = Rect::from_center_size(c, egui::vec2(s * 1.4, s * 1.15));
            painter.rect_stroke(r, 1.0, stroke, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    Pos2::new(c.x + s * 0.08, r.top()),
                    Pos2::new(c.x + s * 0.08, r.bottom()),
                ],
                thin,
            );
        }
        Icon::Help => {
            painter.circle_stroke(c, s * 0.62, stroke);
            painter.circle_filled(c + egui::vec2(0.0, s * 0.32), s * 0.11, color);
            painter.line_segment(
                [c + egui::vec2(0.0, -s * 0.28), c + egui::vec2(0.0, s * 0.1)],
                stroke,
            );
        }
        Icon::RunCalc => {
            let pts = vec![
                c + egui::vec2(-s * 0.42, -s * 0.52),
                c + egui::vec2(s * 0.56, 0.0),
                c + egui::vec2(-s * 0.42, s * 0.52),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
    }
}

/// Renders an inline menu/list item with a crisp left vector icon.
pub fn icon_button(ui: &mut Ui, icon: Icon, text: &str, color: Color32) -> Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (icon_rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
        paint_icon(ui.painter(), icon_rect, icon, color);
        ui.button(text)
    })
    .inner
}

/// Renders a crisp Zed pill button with a leading vector icon.
pub fn zed_icon_pill(
    ui: &mut Ui,
    tokens: &ZedTokens,
    active: bool,
    icon: Icon,
    label: &str,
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
    let fg = if active {
        tokens.text
    } else {
        tokens.text_muted
    };
    let icon_col = if active { tokens.text_accent } else { fg };

    let resp = Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (ir, _) = ui.allocate_exact_size(egui::vec2(13.0, 13.0), Sense::hover());
                paint_icon(ui.painter(), ir, icon, icon_col);
                if !label.is_empty() {
                    let mut rt = RichText::new(label).small().color(fg);
                    if active {
                        rt = rt.strong();
                    }
                    ui.label(rt);
                }
            });
        })
        .response
        .interact(Sense::click());

    if resp.hovered() && !active {
        ui.painter().rect_stroke(
            resp.rect,
            4.0,
            Stroke::new(1.0, tokens.border),
            egui::StrokeKind::Inside,
        );
    }
    resp
}
