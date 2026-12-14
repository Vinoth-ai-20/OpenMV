//! Exact GaussView 6 viewport mouse gesture handling:
//! - LMB Drag: Orbit X/Y (or Rubberband / Brush / Shift-Translate / Ctrl-Z-Roll / Alt-Move Selection)
//! - MMB Drag: Translate / Pan X/Y
//! - RMB Drag: Vertical Zoom In/Out, Horizontal Z-Roll (or Alt+RMB Rotate Selection)
//! - RMB Click (no drag): Viewport Context Menu
//! - LMB Double-Click: Connected Fragment Selection
//! - LMB Click: Build Place/Graft, Select Toggle, or Inquire

use egui::{Pos2, Rect, Response, Sense, Ui};
use glam::{Quat, Vec3};
use molecular_geometry::{
    SymmetryTolerance, collect_subtree, reorient_principal_axes, symmetrize_molecule,
};
use molecular_renderer::{ArcballCamera, pick_atom};
use molecule_builder::{
    FragmentCategory, add_valence_hydrogens, graft_fragment, invert_atoms, place_centroid_dummy,
    place_fragment,
};
use molecule_model::AtomKind;

use crate::calc_setup_ui::quick_launch_active_setup;
use crate::help_system::HelpTopic;
use crate::icons::{Icon, icon_button};
use crate::{DockTab, ToolMode, ViewportState, WorkbenchState};

pub struct MouseContextActions {
    pub camera_moved: bool,
    pub open_display_prefs: bool,
    pub open_calc_setup: bool,
}

pub fn handle_viewport_interaction(
    ui: &mut Ui,
    rect: Rect,
    response: &Response,
    vp: &mut ViewportState,
    state: &mut WorkbenchState,
    requested_tab: &mut Option<DockTab>,
) -> bool {
    let mut camera_moved = false;
    let modifiers = ui.input(|i| i.modifiers);
    let pointer_pos = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()));

    // 1. Alt + Drag: Independent Translation (Alt+LMB) or Rotation (Alt+RMB) of Selected Atoms
    if modifiers.alt && (response.drag_started() || response.dragged() || response.drag_stopped()) {
        if response.drag_started() {
            state.alt_drag_snapshot = state.active_molecule().cloned();
        }
        if response.dragged()
            && let Some(mol) = state.active_molecule_mut()
        {
            let d = response.drag_delta();
            let targets: Vec<usize> = if mol.selection.atoms.is_empty() {
                (0..mol.atoms.len()).collect()
            } else {
                mol.selection.atoms.iter().copied().collect()
            };
            if response.dragged_by(egui::PointerButton::Primary) {
                let scale = vp.camera.distance * 0.0022;
                let right = vp.camera.orientation * Vec3::X;
                let up = vp.camera.orientation * Vec3::Y;
                let delta = right * (d.x * scale) - up * (d.y * scale);
                for idx in targets {
                    mol.atoms[idx].position[0] += f64::from(delta.x);
                    mol.atoms[idx].position[1] += f64::from(delta.y);
                    mol.atoms[idx].position[2] += f64::from(delta.z);
                }
            } else if response.dragged_by(egui::PointerButton::Secondary) && !targets.is_empty() {
                let mut cent = [0.0_f64; 3];
                for &idx in &targets {
                    cent[0] += mol.atoms[idx].position[0];
                    cent[1] += mol.atoms[idx].position[1];
                    cent[2] += mol.atoms[idx].position[2];
                }
                let inv = 1.0 / targets.len() as f64;
                let c = Vec3::new(
                    (cent[0] * inv) as f32,
                    (cent[1] * inv) as f32,
                    (cent[2] * inv) as f32,
                );
                let ax_y = vp.camera.orientation * Vec3::Y;
                let ax_x = vp.camera.orientation * Vec3::X;
                let q = Quat::from_axis_angle(ax_y.normalize(), d.x * 0.012)
                    * Quat::from_axis_angle(ax_x.normalize(), d.y * 0.012);
                for idx in targets {
                    let p = Vec3::new(
                        mol.atoms[idx].position[0] as f32,
                        mol.atoms[idx].position[1] as f32,
                        mol.atoms[idx].position[2] as f32,
                    );
                    let np = c + q * (p - c);
                    mol.atoms[idx].position = [f64::from(np.x), f64::from(np.y), f64::from(np.z)];
                }
            }
        }
        if response.drag_stopped()
            && let (Some(prev), Some(next)) = (
                state.alt_drag_snapshot.take(),
                state.active_molecule().cloned(),
            )
        {
            if let Some(mol) = state.active_molecule_mut() {
                *mol = prev;
            }
            state.apply_molecule_edit("Move/Rotate Fragment (Alt+Drag)", next);
        }
        return false;
    }

    // 2. Rubberband & Brush Selection LMB Drags (rendered post-3D-pass in draw_viewport)
    if state.tool_mode != ToolMode::SelectRubberband {
        state.rubberband_start = None;
        state.rubberband_current = None;
    }
    if state.tool_mode == ToolMode::SelectBrush {
        state.brush_cursor =
            if response.hovered() || response.dragged_by(egui::PointerButton::Primary) {
                pointer_pos
            } else {
                None
            };
    } else {
        state.brush_cursor = None;
    }

    if state.tool_mode == ToolMode::SelectRubberband {
        if response.drag_started_by(egui::PointerButton::Primary) {
            state.rubberband_start = response.interact_pointer_pos().or(pointer_pos);
            state.rubberband_current = state.rubberband_start;
        }
        if response.dragged_by(egui::PointerButton::Primary)
            && let Some(p1) = pointer_pos.or_else(|| response.interact_pointer_pos())
        {
            state.rubberband_current = Some(p1);
        }
        if response.drag_stopped_by(egui::PointerButton::Primary) {
            let start = state.rubberband_start.take();
            let end = pointer_pos
                .or_else(|| response.interact_pointer_pos())
                .or_else(|| state.rubberband_current.take());
            state.rubberband_current = None;
            if let (Some(p0), Some(p1)) = (start, end) {
                let sel_rect = Rect::from_two_pos(p0, p1);
                apply_box_selection(sel_rect, rect, vp, state, modifiers);
                sync_camera_target_after_selection(vp, state);
            }
        }
    } else if state.tool_mode == ToolMode::SelectBrush
        && response.dragged_by(egui::PointerButton::Primary)
        && let Some(pos) = pointer_pos
    {
        apply_brush_selection(pos, 24.0, rect, vp, state, modifiers);
        sync_camera_target_after_selection(vp, state);
    } else if response.dragged_by(egui::PointerButton::Primary) {
        // 3. GaussView LMB Drag: Rotate X/Y, Shift+LMB: Translate, Ctrl+LMB: Z-Roll
        // Keep orbit centered on active selection centroid whenever atoms are selected.
        if !modifiers.shift
            && !modifiers.ctrl
            && response.drag_started_by(egui::PointerButton::Primary)
        {
            snap_pivot_to_selection_if_any(vp, state);
        }
        let d = response.drag_delta();
        if modifiers.shift {
            vp.camera.pan(d.x, d.y, rect.height());
        } else if modifiers.ctrl {
            roll_camera_z(&mut vp.camera, d.x * 0.008);
        } else {
            vp.camera.orbit(d.x, d.y);
        }
        camera_moved = true;
    }

    // 4. GaussView MMB Drag: Pan / Translate
    if response.dragged_by(egui::PointerButton::Middle) {
        let d = response.drag_delta();
        vp.camera.pan(d.x, d.y, rect.height());
        camera_moved = true;
    }

    // 5. GaussView RMB Drag: Vertical = Zoom In/Out, Horizontal = Z-axis in-plane Roll
    if response.dragged_by(egui::PointerButton::Secondary) {
        if response.drag_started_by(egui::PointerButton::Secondary) {
            snap_pivot_to_selection_if_any(vp, state);
        }
        let d = response.drag_delta();
        if d.y.abs() > 0.01 {
            let factor = (1.0 + d.y * 0.007).clamp(0.75, 1.35);
            vp.camera.zoom(factor);
        }
        if d.x.abs() > 0.01 {
            roll_camera_z(&mut vp.camera, -d.x * 0.008);
        }
        camera_moved = true;
    }

    // 6. Scroll Wheel Zoom
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.1 {
            snap_pivot_to_selection_if_any(vp, state);
            let factor = (1.0 - scroll * 0.0015).clamp(0.75, 1.35);
            vp.camera.zoom(factor);
            camera_moved = true;
        }
    }

    // 7. RMB Click (without drag) -> Atom-aware GaussView Viewport Context Menu
    if response.secondary_clicked() {
        state.context_atom = response.interact_pointer_pos().and_then(|pos| {
            state.active_molecule().and_then(|mol| {
                pick_atom(
                    mol,
                    &vp.camera,
                    vp.options.style,
                    vp.options.show_hydrogens,
                    vp.options.show_dummy_atoms,
                    rect,
                    pos,
                )
            })
        });
    }
    response.context_menu(|ui| {
        if let Some(atom_idx) = state.context_atom
            && let Some((sym, is_sel)) = state.active_molecule().and_then(|m| {
                m.atoms.get(atom_idx).map(|a| {
                    (
                        a.kind.symbol().to_string(),
                        m.selection.atoms.contains(&atom_idx),
                    )
                })
            })
        {
            let atom_lbl = format!(
                "{} Atom {}{}",
                if is_sel { "Deselect" } else { "Select" },
                sym,
                atom_idx + 1
            );
            if ui.button(atom_lbl).clicked() {
                ui.close();
                if let Some(mol) = state.active_molecule_mut() {
                    mol.selection.toggle(atom_idx);
                }
                sync_camera_target_after_selection(vp, state);
            }
            let frag_lbl = format!(
                "{} Fragment of Atom {}{}",
                if is_sel { "Deselect" } else { "Select" },
                sym,
                atom_idx + 1
            );
            if ui.button(frag_lbl).clicked() {
                ui.close();
                if let Some(mol) = state.active_molecule_mut() {
                    let comp = collect_subtree(mol, atom_idx, atom_idx);
                    if is_sel {
                        for id in comp {
                            mol.selection.atoms.remove(&id);
                        }
                    } else {
                        mol.selection.atoms.extend(comp);
                    }
                }
                sync_camera_target_after_selection(vp, state);
            }
            ui.separator();
        }

        let tint = state.theme_tokens.text;

        ui.menu_button("File", |ui| {
            if icon_button(ui, Icon::FileOpen, "Open File...", tint).clicked() {
                ui.close();
                state.open_file_dialog();
            }
            if icon_button(ui, Icon::FileSave, "Save Gaussian Input (.gjf)...", tint).clicked() {
                ui.close();
                state.save_gjf_dialog();
            }
            if icon_button(ui, Icon::Preferences, "Preferences...", tint).clicked() {
                ui.close();
                *requested_tab = Some(DockTab::Preferences);
            }
        });

        ui.menu_button("Edit", |ui| {
            if icon_button(ui, Icon::Cut, "Cut\tCtrl+X", tint).clicked() {
                ui.close();
                state.copy_selection_to_clipboard(true);
            }
            if icon_button(ui, Icon::Copy, "Copy\tCtrl+C", tint).clicked() {
                ui.close();
                state.copy_selection_to_clipboard(false);
            }
            if icon_button(ui, Icon::Delete, "Delete Selected\tDel", tint).clicked() {
                ui.close();
                state.delete_selected_atoms();
            }
            ui.separator();
            if icon_button(ui, Icon::AtomList, "Atom List Editor...", tint).clicked() {
                ui.close();
                *requested_tab = Some(DockTab::AtomListEditor);
            }
            ui.separator();
            if icon_button(ui, Icon::Symmetrize, "Symmetrize", tint).clicked() {
                ui.close();
                if let Some(mut next) = state.active_molecule().cloned() {
                    let pg = symmetrize_molecule(&mut next, SymmetryTolerance::Loose);
                    state.apply_molecule_edit(&format!("Symmetrize ({})", pg.symbol), next);
                }
            }
            if icon_button(ui, Icon::Orbit, "Reorient", tint).clicked() {
                ui.close();
                if let Some(mut next) = state.active_molecule().cloned() {
                    reorient_principal_axes(&mut next);
                    state.apply_molecule_edit("Reorient Principal Axes", next);
                }
            }
            if icon_button(ui, Icon::Rebond, "Rebond", tint).clicked() {
                ui.close();
                state.rebond_active();
            }
            if icon_button(ui, Icon::Clean, "Clean", tint).clicked() {
                ui.close();
                state.clean_active();
            }
            if icon_button(ui, Icon::Delete, "Mirror Invert", tint).clicked() {
                ui.close();
                if let Some(mut next) = state.active_molecule().cloned() {
                    let sel: Vec<usize> = next.selection.atoms.iter().copied().collect();
                    invert_atoms(&mut next, &sel);
                    state.apply_molecule_edit("Mirror Invert", next);
                }
            }
        });

        ui.menu_button("Tools", |ui| {
            if icon_button(
                ui,
                Icon::PeriodicTable,
                "Molecule Builder & Periodic Table...",
                tint,
            )
            .clicked()
            {
                ui.close();
                *requested_tab = Some(DockTab::BuilderPalette);
            }
            if icon_button(ui, Icon::AtomList, "Atom List Editor...", tint).clicked() {
                ui.close();
                *requested_tab = Some(DockTab::AtomListEditor);
            }
            if icon_button(ui, Icon::CalcSetup, "Gaussian / ORCA Calc Setup...", tint).clicked() {
                ui.close();
                *requested_tab = Some(DockTab::CalcSetup);
            }
            if icon_button(ui, Icon::JobCluster, "Job Manager & Clusters...", tint).clicked() {
                ui.close();
                *requested_tab = Some(DockTab::CurrentJobs);
            }
            if icon_button(ui, Icon::WindowLayout, "Molecule Group Table...", tint).clicked() {
                ui.close();
                *requested_tab = Some(DockTab::MoleculeGroupTable);
            }
        });

        ui.menu_button("Builder", |ui| {
            for (icon, lbl, cat) in [
                (
                    Icon::PeriodicTable,
                    "Element Fragment...",
                    FragmentCategory::ElementHybrid,
                ),
                (Icon::Clean, "Ring Fragment...", FragmentCategory::Ring),
                (
                    Icon::Rebond,
                    "R-Group Fragment...",
                    FragmentCategory::RGroup,
                ),
                (
                    Icon::Symmetrize,
                    "Biological Fragment...",
                    FragmentCategory::Biological,
                ),
                (
                    Icon::BuildAtom,
                    "Custom Fragment...",
                    FragmentCategory::Custom,
                ),
            ] {
                if icon_button(ui, icon, lbl, tint).clicked() {
                    ui.close();
                    state.active_category = cat;
                    state.armed_custom_fragment = None;
                    if let Some(first_idx) = state.templates.iter().position(|t| t.category == cat)
                    {
                        state.active_template_idx = first_idx;
                    }
                    state.tool_mode = ToolMode::BuildFragment;
                    *requested_tab = Some(DockTab::BuilderPalette);
                }
            }
            ui.separator();
            if icon_button(
                ui,
                Icon::SelectClick,
                "Place Fragment at Centroid of Selected Atoms",
                tint,
            )
            .clicked()
            {
                ui.close();
                if let Some(mut next) = state.active_molecule().cloned() {
                    let sel: Vec<usize> = next.selection.atoms.iter().copied().collect();
                    place_centroid_dummy(&mut next, &sel);
                    state.apply_molecule_edit("Place Centroid Dummy", next);
                }
            }
            if icon_button(
                ui,
                Icon::BuildAtom,
                "Modify Bond / Angle / Dihedral...",
                tint,
            )
            .clicked()
            {
                ui.close();
                *requested_tab = Some(DockTab::StructureEditors);
            }
            if icon_button(ui, Icon::Inquire, "Inquire...", tint).clicked() {
                ui.close();
                state.tool_mode = ToolMode::Inquire;
            }
            ui.separator();
            if icon_button(ui, Icon::AddH, "Add Valence", tint).clicked() {
                ui.close();
                if let Some(mut next) = state.active_molecule().cloned() {
                    let added = add_valence_hydrogens(&mut next);
                    state.apply_molecule_edit(&format!("Add Valence ({added} H)"), next);
                }
            }
            if icon_button(ui, Icon::Delete, "Delete Atom", tint).clicked() {
                ui.close();
                if let Some(atom_idx) = state.context_atom
                    && let Some(mol) = state.active_molecule_mut()
                    && atom_idx < mol.atoms.len()
                {
                    mol.selection.atoms.clear();
                    mol.selection.atoms.insert(atom_idx);
                }
                state.delete_selected_atoms();
            }
            if icon_button(ui, Icon::Delete, "Invert Atom", tint).clicked() {
                ui.close();
                if let Some(mut next) = state.active_molecule().cloned() {
                    let sel: Vec<usize> = if next.selection.atoms.is_empty() {
                        state.context_atom.into_iter().collect()
                    } else {
                        next.selection.atoms.iter().copied().collect()
                    };
                    invert_atoms(&mut next, &sel);
                    state.apply_molecule_edit("Invert Coordinates", next);
                }
            }
            ui.separator();
            if icon_button(ui, Icon::SelectClick, "Select Atoms by Clicking", tint).clicked() {
                ui.close();
                state.tool_mode = ToolMode::SelectClick;
            }
            if icon_button(ui, Icon::BoxSelect, "Select Atoms by Rubberband", tint).clicked() {
                ui.close();
                state.tool_mode = ToolMode::SelectRubberband;
            }
            if icon_button(ui, Icon::BrushSelect, "Select Atoms by Brush", tint).clicked() {
                ui.close();
                state.tool_mode = ToolMode::SelectBrush;
            }
            if icon_button(ui, Icon::SelectClick, "Deselect All Atoms", tint).clicked() {
                ui.close();
                if let Some(mol) = state.active_molecule_mut() {
                    mol.selection.clear();
                }
                sync_camera_target_after_selection(vp, state);
            }
            if icon_button(ui, Icon::BoxSelect, "Select All Atoms", tint).clicked() {
                ui.close();
                if let Some(mol) = state.active_molecule_mut() {
                    let n = mol.atoms.len();
                    mol.selection.atoms.extend(0..n);
                }
                sync_camera_target_after_selection(vp, state);
            }
        });

        ui.menu_button("View", |ui| {
            if icon_button(ui, Icon::Orbit, "Isometric View (Ortho)", tint).clicked() {
                ui.close();
                vp.camera.set_isometric();
                if let Some(mol) = state.active_molecule() {
                    let s = molecular_renderer::RenderScene::from_options(
                        mol,
                        &vp.options,
                        None,
                        None,
                        None,
                    );
                    vp.camera.fit_bounds(s.center, s.radius);
                }
            }
            if icon_button(ui, Icon::Orbit, "Center / Fit View", tint).clicked() {
                ui.close();
                if let Some(mol) = state.active_molecule() {
                    let s = molecular_renderer::RenderScene::from_options(
                        mol,
                        &vp.options,
                        None,
                        None,
                        None,
                    );
                    vp.camera.fit_bounds(s.center, s.radius);
                }
            }
            ui.checkbox(
                &mut vp.options.show_xy_plane,
                "Show XY Reference Plane Grid",
            );
            let mut iso = !vp.camera.perspective;
            if ui
                .checkbox(&mut iso, "Isometric / Orthographic Projection")
                .changed()
            {
                vp.camera.perspective = !iso;
            }
            ui.checkbox(&mut vp.options.show_hydrogens, "Hydrogens");
            ui.checkbox(&mut vp.options.show_dummy_atoms, "Dummies / Tv");
            ui.checkbox(&mut vp.options.show_bond_lengths, "Bond Lengths");
            if icon_button(
                ui,
                Icon::Preferences,
                "Display Format / Preferences...",
                tint,
            )
            .clicked()
            {
                ui.close();
                *requested_tab = Some(DockTab::Preferences);
            }
        });

        ui.menu_button("Calculate", |ui| {
            if icon_button(ui, Icon::RunCalc, "Run Calculation Now\tF5", tint).clicked() {
                ui.close();
                quick_launch_active_setup(state);
            }
            if icon_button(
                ui,
                Icon::CalcSetup,
                "Gaussian / ORCA / OpenQC Setup...\tCtrl+G",
                tint,
            )
            .clicked()
            {
                ui.close();
                *requested_tab = Some(DockTab::CalcSetup);
            }
            if icon_button(ui, Icon::QuickGo, "Auto-Detect Installed Engines", tint).clicked() {
                ui.close();
                state.run_engine_auto_detect();
            }
            if icon_button(
                ui,
                Icon::JobCluster,
                "Job Manager & Clusters...\tCtrl+J",
                tint,
            )
            .clicked()
            {
                ui.close();
                *requested_tab = Some(DockTab::CurrentJobs);
            }
        });

        ui.menu_button("Results", |ui| {
            if icon_button(ui, Icon::LogFile, "Summary & Inspector...", tint).clicked() {
                ui.close();
                *requested_tab = Some(DockTab::InspectorAndGjf);
            }
            if icon_button(ui, Icon::Surfaces, "Surfaces / Contours...", tint).clicked() {
                ui.close();
                *requested_tab = Some(DockTab::SurfacesAndContours);
            }
            if icon_button(ui, Icon::Spectra, "Vibrations & Spectra...", tint).clicked() {
                ui.close();
                *requested_tab = Some(DockTab::ResultsAndSpectra);
            }
            if icon_button(ui, Icon::Graph3D, "3D Results Visualizer...", tint).clicked() {
                ui.close();
                *requested_tab = Some(DockTab::Graph3D);
            }
            if icon_button(ui, Icon::LogFile, "Log & Output Viewer...", tint).clicked() {
                ui.close();
                *requested_tab = Some(DockTab::ViewFile);
            }
        });

        ui.menu_button("Help", |ui| {
            if icon_button(ui, Icon::Help, "Interactive Tutorials (F1)...", tint).clicked() {
                ui.close();
                state.help_ui.active_topic = HelpTopic::MouseNavigation;
                state.help_ui.open_tutorial_requested = true;
            }
        });
    });

    // 8. LMB Double-Click -> Select Whole Connected Component
    if response.double_clicked_by(egui::PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos()
    {
        let hit = state.active_molecule().and_then(|mol| {
            pick_atom(
                mol,
                &vp.camera,
                vp.options.style,
                vp.options.show_hydrogens,
                vp.options.show_dummy_atoms,
                rect,
                pos,
            )
        });
        if let Some(atom_id) = hit
            && let Some(mol) = state.active_molecule_mut()
        {
            let comp = collect_subtree(mol, atom_id, atom_id);
            mol.selection.atoms.extend(comp);
            state.status_message = "Selected connected fragment".into();
        }
        sync_camera_target_after_selection(vp, state);
        return camera_moved;
    }

    // 9. LMB Single-Click -> Build Graft/Place or Atom Selection Toggle
    if response.clicked_by(egui::PointerButton::Primary)
        && let Some(pos) = response.interact_pointer_pos()
    {
        let hit = state.active_molecule().and_then(|mol| {
            pick_atom(
                mol,
                &vp.camera,
                vp.options.style,
                vp.options.show_hydrogens,
                vp.options.show_dummy_atoms,
                rect,
                pos,
            )
        });
        match state.tool_mode {
            ToolMode::BuildFragment => {
                if let Some(tpl) = state.active_fragment()
                    && let Some(mut next) = state.active_molecule().cloned()
                {
                    let placed = if let Some(target_id) = hit {
                        graft_fragment(&mut next, target_id, &tpl).unwrap_or_default()
                    } else {
                        let c = vp.camera.target;
                        let offset = if next.atoms.is_empty() {
                            [f64::from(c.x), f64::from(c.y), f64::from(c.z)]
                        } else {
                            let cent = next.centroid();
                            [cent[0] + 3.2, cent[1], cent[2]]
                        };
                        place_fragment(&mut next, &tpl, offset).unwrap_or_default()
                    };
                    if tpl.id == "el_ghost" {
                        for id in placed {
                            if let Some(atom) = next.atoms.get_mut(id)
                                && atom.kind == AtomKind::Dummy
                            {
                                atom.kind = AtomKind::Ghost;
                            }
                        }
                    }
                    let act = if hit.is_some() { "Graft" } else { "Place" };
                    state.apply_molecule_edit(&format!("{act} {}", tpl.name), next);
                }
            }
            ToolMode::ViewOrbit
            | ToolMode::SelectClick
            | ToolMode::SelectRubberband
            | ToolMode::SelectBrush
            | ToolMode::Inquire => {
                if let Some(atom_id) = hit {
                    if let Some(mol) = state.active_molecule_mut() {
                        mol.selection.toggle(atom_id);
                    }
                } else if !modifiers.shift
                    && let Some(mol) = state.active_molecule_mut()
                {
                    mol.selection.clear();
                }
                sync_camera_target_after_selection(vp, state);
            }
        }
    }

    let _ = Sense::click();
    camera_moved
}

fn snap_pivot_to_selection_if_any(vp: &mut ViewportState, state: &WorkbenchState) {
    let Some(mol) = state.active_molecule() else {
        return;
    };
    if let Some(c) = selection_centroid(mol) {
        vp.camera.target = c;
    }
}

fn sync_camera_target_after_selection(vp: &mut ViewportState, state: &WorkbenchState) {
    let Some(mol) = state.active_molecule() else {
        return;
    };
    if let Some(c) = selection_centroid(mol) {
        vp.camera.target = c;
    } else if !mol.atoms.is_empty() {
        let mc = mol.centroid();
        vp.camera.target = Vec3::new(mc[0] as f32, mc[1] as f32, mc[2] as f32);
    }
}

fn selection_centroid(mol: &molecule_model::Molecule) -> Option<Vec3> {
    let mut sum = [0.0_f64; 3];
    let mut count = 0usize;
    for &idx in &mol.selection.atoms {
        if let Some(atom) = mol.atoms.get(idx) {
            sum[0] += atom.position[0];
            sum[1] += atom.position[1];
            sum[2] += atom.position[2];
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    let inv = 1.0 / count as f64;
    Some(Vec3::new(
        (sum[0] * inv) as f32,
        (sum[1] * inv) as f32,
        (sum[2] * inv) as f32,
    ))
}

fn roll_camera_z(camera: &mut ArcballCamera, angle_rad: f32) {
    let fwd = (camera.orientation * Vec3::Z).normalize_or_zero();
    if fwd.length_squared() > 1e-6 {
        camera.orientation =
            (Quat::from_axis_angle(fwd, angle_rad) * camera.orientation).normalize();
    }
}

fn apply_box_selection(
    sel_rect: Rect,
    viewport_rect: Rect,
    vp: &ViewportState,
    state: &mut WorkbenchState,
    modifiers: egui::Modifiers,
) {
    let Some(mol) = state.active_molecule_mut() else {
        return;
    };
    if !modifiers.shift && !modifiers.ctrl {
        mol.selection.clear();
    }
    let vp_mat = vp.camera.view_proj_matrix(viewport_rect);
    for (i, atom) in mol.atoms.iter().enumerate() {
        let p = Vec3::new(
            atom.position[0] as f32,
            atom.position[1] as f32,
            atom.position[2] as f32,
        );
        if let Some(sp) =
            molecular_renderer::ArcballCamera::project_point_with_vp(&vp_mat, p, viewport_rect)
            && sel_rect.contains(sp)
        {
            if modifiers.ctrl {
                mol.selection.atoms.remove(&i);
            } else {
                mol.selection.atoms.insert(i);
            }
        }
    }
}

fn apply_brush_selection(
    cursor: Pos2,
    radius_px: f32,
    viewport_rect: Rect,
    vp: &ViewportState,
    state: &mut WorkbenchState,
    modifiers: egui::Modifiers,
) {
    let Some(mol) = state.active_molecule_mut() else {
        return;
    };
    let r2 = radius_px * radius_px;
    let vp_mat = vp.camera.view_proj_matrix(viewport_rect);
    for (i, atom) in mol.atoms.iter().enumerate() {
        let p = Vec3::new(
            atom.position[0] as f32,
            atom.position[1] as f32,
            atom.position[2] as f32,
        );
        if let Some(sp) =
            molecular_renderer::ArcballCamera::project_point_with_vp(&vp_mat, p, viewport_rect)
            && sp.distance_sq(cursor) <= r2
        {
            if modifiers.ctrl {
                mol.selection.atoms.remove(&i);
            } else {
                mol.selection.atoms.insert(i);
            }
        }
    }
}
