//! GaussView-style Results helpers (`Molecule Group Table`, `View / Edit File`)
//! and live 3D `Builder Fragment` preview widget.

use std::sync::Arc;

use egui::{Color32, RichText, Sense, Ui};
use egui_extras::{Column, TableBuilder};
use molecular_renderer::{ArcballCamera, MoleculeRenderCallback, RenderScene};
use molecular_visualization::DisplayOptions;
use molecule_builder::place_fragment;
use molecule_model::Molecule;

use crate::WorkbenchState;
use crate::help_system::{HelpTopic, with_tip};

pub fn draw_builder_fragment_preview(ui: &mut Ui, state: &mut WorkbenchState) {
    let Some(tpl) = state.active_fragment() else {
        return;
    };
    ui.horizontal(|ui| {
        ui.strong("Builder Fragment:");
        ui.label(RichText::new(&tpl.name).color(Color32::from_rgb(165, 210, 255)));
    });

    let mut preview_mol = Molecule::new(0, tpl.name.clone());
    let _ = place_fragment(&mut preview_mol, &tpl, [0.0, 0.0, 0.0]);
    if tpl.id == "el_ghost" {
        for atom in &mut preview_mol.atoms {
            if atom.kind == molecule_model::AtomKind::Dummy {
                atom.kind = molecule_model::AtomKind::Ghost;
            }
        }
    }
    let opts = DisplayOptions::default();
    let scene = Arc::new(RenderScene::from_options(&preview_mol, &opts, None, None, None));
    let mut cam = ArcballCamera::default();
    cam.fit_bounds(scene.center, scene.radius.max(1.2));

    let width = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 130.0), Sense::click());
    with_tip(&resp, ui, HelpTopic::BuilderFragments, &mut state.help_ui);

    let bg = state.theme_tokens.toolbar_bg;
    ui.painter().rect_filled(rect, 4.0, bg);
    ui.painter().add(egui_wgpu::Callback::new_paint_callback(
        rect,
        MoleculeRenderCallback {
            slot_id: 100_001,
            scene,
            camera: cam,
            viewport_size: [rect.width(), rect.height()],
            fog_color_density: [
                f32::from(bg.r()) / 255.0,
                f32::from(bg.g()) / 255.0,
                f32::from(bg.b()) / 255.0,
                0.0,
            ],
            clip_params: [0.0, -0.5, -80.0, 5.0],
        },
    ));
}

pub fn draw_molecule_group_table(ui: &mut Ui, state: &mut WorkbenchState) {
    let Some(group) = state.active_group().cloned() else {
        ui.label("No active Molecule Group.");
        return;
    };
    ui.heading(format!("Molecule Group Table: {} ({} frames)", group.name, group.frames.len()));
    let min_e = group
        .frames
        .iter()
        .filter_map(|m| m.metadata.energy_hartree)
        .fold(f64::INFINITY, f64::min);

    let mut select_frame: Option<usize> = None;
    TableBuilder::new(ui)
        .striped(true)
        .column(Column::auto().at_least(50.0))
        .column(Column::auto().at_least(150.0))
        .column(Column::auto().at_least(55.0))
        .column(Column::auto().at_least(125.0))
        .column(Column::remainder())
        .header(20.0, |mut h| {
            h.col(|ui| { ui.strong("Frame"); });
            h.col(|ui| { ui.strong("Title"); });
            h.col(|ui| { ui.strong("Atoms"); });
            h.col(|ui| { ui.strong("Energy (Ha)"); });
            h.col(|ui| { ui.strong("Rel (kcal/mol)"); });
        })
        .body(|body| {
            body.rows(20.0, group.frames.len(), |mut row| {
                let idx = row.index();
                let m = &group.frames[idx];
                let active = idx == group.active_frame;
                row.col(|ui| {
                    let r = ui.selectable_label(active, format!("M{}", idx + 1));
                    with_tip(&r, ui, HelpTopic::MoleculeGroupTable, &mut state.help_ui);
                    if r.clicked() {
                        select_frame = Some(idx);
                    }
                });
                row.col(|ui| { ui.label(&m.title); });
                row.col(|ui| { ui.label(format!("{}", m.atoms.len())); });
                row.col(|ui| {
                    if let Some(e) = m.metadata.energy_hartree {
                        ui.monospace(format!("{e:.6}"));
                    } else {
                        ui.label("-");
                    }
                });
                row.col(|ui| {
                    if let Some(e) = m.metadata.energy_hartree && min_e.is_finite() {
                        ui.monospace(format!("{:.2}", (e - min_e) * 627.509_474_063_1));
                    } else {
                        ui.label("-");
                    }
                });
            });
        });

    if let Some(f) = select_frame && let Some(g) = state.active_group_mut() {
        g.active_frame = f;
        state.fit_all_cameras();
    }
}

pub fn draw_view_file_panel(ui: &mut Ui, state: &mut WorkbenchState) {
    ui.heading("View / Edit Active Input & Loaded File");
    if let Some(path) = state.last_opened_path.clone() {
        ui.horizontal(|ui| {
            ui.label(format!("Loaded File: {}", path.display()));
            if ui.button("Refresh From Disk").clicked() {
                state.open_path(&path);
            }
        });
    }
    if state.file_viewer_text.is_empty() && let Some(group) = state.active_group() {
        state.file_viewer_text = state.calc_setup_ui.spec.render_gjf(group);
    }
    ui.horizontal(|ui| {
        if ui.button("Generate Active .gjf Deck").clicked()
            && let Some(group) = state.active_group()
        {
            state.file_viewer_text = state.calc_setup_ui.spec.render_gjf(group);
        }
        if ui.button("Save Viewed Text...").clicked()
            && let Some(path) = rfd::FileDialog::new().set_file_name("molecule.gjf").save_file()
            && std::fs::write(&path, &state.file_viewer_text).is_ok()
        {
            state.status_message = format!("Saved {}", path.display());
        }
    });
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.add(
            egui::TextEdit::multiline(&mut state.file_viewer_text)
                .code_editor()
                .desired_width(f32::INFINITY)
                .desired_rows(18),
        );
    });
}
