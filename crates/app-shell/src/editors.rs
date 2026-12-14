//! Phase 3 Structure Editors: Editable Atom List, Redundant Coordinates, Z-Matrix,
//! Selection Filters, Connection Editor (QST2/QST3), PBC Crystal Editor, and Symmetry.

use egui::Ui;
use egui_extras::{Column, TableBuilder};
use molecular_geometry::{SymmetryTolerance, cartesian_to_zmatrix, detect_point_group};
use molecular_selection::{SelectionFilter, SelectionMode, apply_filter};
use molecule_core::Element;
use molecule_editor::{
    ReplaceMoleculeCommand, auto_align_by_element_and_proximity, swap_atom_indices,
    verify_frame_correspondence,
};
use molecule_model::{
    FreezeState, Molecule, OniomLayer, RedundantAction, RedundantCoord, RedundantCoordKind,
    UnitCell,
};

use crate::WorkbenchState;
use crate::help_system::{HelpTopic, with_tip};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorSubTab {
    AtomList,
    RedundantCoords,
    ZMatrix,
    Selection,
    Connection,
    CrystalPbc,
    Symmetry,
}

pub struct EditorUiState {
    pub active_subtab: EditorSubTab,
    pub filter_element: String,
    pub filter_chain: String,
    pub filter_residue: String,
    pub filter_radius: f64,
    pub scan_steps: u32,
    pub scan_step_size: f64,
    pub conn_frame_a: usize,
    pub conn_frame_b: usize,
    pub conn_swap_i: usize,
    pub conn_swap_j: usize,
    pub pbc_a: f64,
    pub pbc_b: f64,
    pub pbc_c: f64,
    pub pbc_alpha: f64,
    pub pbc_beta: f64,
    pub pbc_gamma: f64,
    pub sym_tol: SymmetryTolerance,
}

impl Default for EditorUiState {
    fn default() -> Self {
        Self {
            active_subtab: EditorSubTab::AtomList,
            filter_element: "C".into(),
            filter_chain: "A".into(),
            filter_residue: "ALA".into(),
            filter_radius: 4.0,
            scan_steps: 10,
            scan_step_size: 0.1,
            conn_frame_a: 0,
            conn_frame_b: 1,
            conn_swap_i: 0,
            conn_swap_j: 1,
            pbc_a: 10.0,
            pbc_b: 10.0,
            pbc_c: 10.0,
            pbc_alpha: 90.0,
            pbc_beta: 90.0,
            pbc_gamma: 90.0,
            sym_tol: SymmetryTolerance::Medium,
        }
    }
}

pub fn draw_structure_editors(
    ui: &mut Ui,
    state: &mut WorkbenchState,
    ui_state: &mut EditorUiState,
) {
    ui.horizontal_wrapped(|ui| {
        for (sub, lbl, topic) in [
            (
                EditorSubTab::AtomList,
                "Atom List",
                HelpTopic::AtomListEditor,
            ),
            (
                EditorSubTab::RedundantCoords,
                "Redundant",
                HelpTopic::RedundantCoordsEditor,
            ),
            (EditorSubTab::ZMatrix, "Z-Matrix", HelpTopic::ZMatrixEditor),
            (
                EditorSubTab::Selection,
                "Select",
                HelpTopic::SelectionFilters,
            ),
            (
                EditorSubTab::Connection,
                "Connection",
                HelpTopic::ConnectionQstEditor,
            ),
            (
                EditorSubTab::CrystalPbc,
                "PBC/Crystal",
                HelpTopic::CrystalPbcEditor,
            ),
            (
                EditorSubTab::Symmetry,
                "Symmetry",
                HelpTopic::ReorientAndSymmetrize,
            ),
        ] {
            let r = ui.selectable_value(&mut ui_state.active_subtab, sub, lbl);
            with_tip(&r, ui, topic, &mut state.help_ui);
        }
    });
    ui.separator();

    match ui_state.active_subtab {
        EditorSubTab::AtomList => draw_atom_list_editor(ui, state),
        EditorSubTab::RedundantCoords => draw_redundant_editor(ui, state, ui_state),
        EditorSubTab::ZMatrix => draw_zmatrix_view(ui, state),
        EditorSubTab::Selection => draw_selection_filters(ui, state, ui_state),
        EditorSubTab::Connection => draw_connection_editor(ui, state, ui_state),
        EditorSubTab::CrystalPbc => draw_pbc_editor(ui, state, ui_state),
        EditorSubTab::Symmetry => draw_symmetry_panel(ui, state, ui_state),
    }
}

fn commit_molecule_edit(state: &mut WorkbenchState, label: &str, next: Molecule) {
    let idx = state.project.active_group_index;
    if let Some(group) = state.project.groups.get_mut(idx) {
        let _ = state
            .history
            .execute(Box::new(ReplaceMoleculeCommand::new(label, next)), group);
        state.status_message = label.to_string();
    }
}

pub fn draw_atom_list_editor(ui: &mut Ui, state: &mut WorkbenchState) {
    enum AtomListOp {
        ClearSelection,
        ToggleSelection(usize),
        SetCoord(usize, usize, f64),
        SetFreeze(usize, bool),
        CycleOniom(usize),
        AssignSelectedOniom(Option<OniomLayer>),
        AutoPartitionOniom,
        CycleFragment(usize),
        AssignSelectedFragment(Option<u16>),
        AutoPartitionFragments,
    }

    let mut pending_op: Option<AtomListOp> = None;
    {
        let Some(mol_orig) = state.active_molecule() else {
            ui.label("No active molecule.");
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "Atoms: {} | Bonds: {} | Selected: {}",
                mol_orig.atoms.len(),
                mol_orig.bonds.len(),
                mol_orig.selection.atoms.len()
            ));
            if !mol_orig.selection.atoms.is_empty() && ui.small_button("Clear Selection").clicked()
            {
                pending_op = Some(AtomListOp::ClearSelection);
            }
            ui.separator();
            ui.label("Atom Groups (BSSE / Fragment):");
            if ui.small_button("Auto-Partition Connected").clicked() {
                pending_op = Some(AtomListOp::AutoPartitionFragments);
            }
            if !mol_orig.selection.atoms.is_empty() {
                if ui.small_button("Sel -> Frag 1").clicked() {
                    pending_op = Some(AtomListOp::AssignSelectedFragment(Some(1)));
                }
                if ui.small_button("Sel -> Frag 2").clicked() {
                    pending_op = Some(AtomListOp::AssignSelectedFragment(Some(2)));
                }
                if ui.small_button("Clear Frags").clicked() {
                    pending_op = Some(AtomListOp::AssignSelectedFragment(None));
                }
            }
            ui.separator();
            ui.label("ONIOM:");
            if ui.small_button("Auto Core H/L").clicked() {
                pending_op = Some(AtomListOp::AutoPartitionOniom);
            }
            if !mol_orig.selection.atoms.is_empty() {
                if ui.small_button("Sel -> High").clicked() {
                    pending_op = Some(AtomListOp::AssignSelectedOniom(Some(OniomLayer::High)));
                }
                if ui.small_button("Sel -> Med").clicked() {
                    pending_op = Some(AtomListOp::AssignSelectedOniom(Some(OniomLayer::Medium)));
                }
                if ui.small_button("Sel -> Low").clicked() {
                    pending_op = Some(AtomListOp::AssignSelectedOniom(Some(OniomLayer::Low)));
                }
                if ui.small_button("Clear ONIOM").clicked() {
                    pending_op = Some(AtomListOp::AssignSelectedOniom(None));
                }
            }
        });
        ui.separator();

        TableBuilder::new(ui)
            .striped(true)
            .column(Column::auto().at_least(32.0))
            .column(Column::auto().at_least(36.0))
            .column(Column::auto().at_least(68.0))
            .column(Column::auto().at_least(68.0))
            .column(Column::auto().at_least(68.0))
            .column(Column::auto().at_least(44.0))
            .column(Column::auto().at_least(48.0))
            .column(Column::remainder())
            .header(20.0, |mut h| {
                h.col(|ui| {
                    ui.strong("#");
                });
                h.col(|ui| {
                    ui.strong("El");
                });
                h.col(|ui| {
                    ui.strong("X (Å)");
                });
                h.col(|ui| {
                    ui.strong("Y (Å)");
                });
                h.col(|ui| {
                    ui.strong("Z (Å)");
                });
                h.col(|ui| {
                    ui.strong("Frz");
                });
                h.col(|ui| {
                    ui.strong("ONIOM");
                });
                h.col(|ui| {
                    ui.strong("Frag");
                });
            })
            .body(|body| {
                body.rows(20.0, mol_orig.atoms.len(), |mut row| {
                    let idx = row.index();
                    let atom = &mol_orig.atoms[idx];
                    row.col(|ui| {
                        let selected = mol_orig.selection.contains(idx);
                        if ui
                            .selectable_label(selected, format!("{}", idx + 1))
                            .clicked()
                        {
                            pending_op = Some(AtomListOp::ToggleSelection(idx));
                        }
                    });
                    row.col(|ui| {
                        ui.label(atom.kind.symbol());
                    });
                    for (axis, &orig_val) in atom.position.iter().enumerate() {
                        row.col(|ui| {
                            let mut val = orig_val;
                            if ui
                                .add(egui::DragValue::new(&mut val).speed(0.01).max_decimals(4))
                                .changed()
                            {
                                pending_op = Some(AtomListOp::SetCoord(idx, axis, val));
                            }
                        });
                    }
                    row.col(|ui| {
                        let mut frz = atom.frozen == FreezeState::Frozen;
                        if ui.checkbox(&mut frz, "").changed() {
                            pending_op = Some(AtomListOp::SetFreeze(idx, frz));
                        }
                    });
                    row.col(|ui| {
                        let label = match atom.oniom_layer {
                            Some(OniomLayer::High) => "H",
                            Some(OniomLayer::Medium) => "M",
                            Some(OniomLayer::Low) => "L",
                            None => "-",
                        };
                        if ui.small_button(label).clicked() {
                            pending_op = Some(AtomListOp::CycleOniom(idx));
                        }
                    });
                    row.col(|ui| {
                        let frag_lbl = atom
                            .fragment_group
                            .map(|f| format!("F{f}"))
                            .unwrap_or_else(|| "-".into());
                        if ui.small_button(frag_lbl).clicked() {
                            pending_op = Some(AtomListOp::CycleFragment(idx));
                        }
                    });
                });
            });
    }

    if let Some(op) = pending_op {
        match op {
            AtomListOp::ClearSelection => {
                if let Some(m) = state.active_molecule_mut() {
                    m.selection.clear();
                }
            }
            AtomListOp::ToggleSelection(idx) => {
                if let Some(m) = state.active_molecule_mut() {
                    m.selection.toggle(idx);
                }
            }
            AtomListOp::SetCoord(idx, axis, val) => {
                if let Some(mut next) = state.active_molecule().cloned() {
                    next.atoms[idx].position[axis] = val;
                    commit_molecule_edit(state, "Edit Atom Coordinate", next);
                }
            }
            AtomListOp::SetFreeze(idx, frz) => {
                if let Some(mut next) = state.active_molecule().cloned() {
                    next.atoms[idx].frozen = if frz {
                        FreezeState::Frozen
                    } else {
                        FreezeState::Free
                    };
                    commit_molecule_edit(state, "Toggle Freeze", next);
                }
            }
            AtomListOp::CycleOniom(idx) => {
                if let Some(mut next) = state.active_molecule().cloned() {
                    next.atoms[idx].oniom_layer = match next.atoms[idx].oniom_layer {
                        None => Some(OniomLayer::High),
                        Some(OniomLayer::High) => Some(OniomLayer::Medium),
                        Some(OniomLayer::Medium) => Some(OniomLayer::Low),
                        Some(OniomLayer::Low) => None,
                    };
                    commit_molecule_edit(state, "Cycle ONIOM Layer", next);
                }
            }
            AtomListOp::AssignSelectedOniom(layer) => {
                if let Some(mut next) = state.active_molecule().cloned() {
                    let sel: Vec<usize> = next.selection.atoms.iter().copied().collect();
                    for idx in sel {
                        if let Some(a) = next.atoms.get_mut(idx) {
                            a.oniom_layer = layer;
                        }
                    }
                    let msg = match layer {
                        Some(OniomLayer::High) => "Assigned Selection to ONIOM High Layer",
                        Some(OniomLayer::Medium) => "Assigned Selection to ONIOM Medium Layer",
                        Some(OniomLayer::Low) => "Assigned Selection to ONIOM Low Layer",
                        None => "Cleared Selection ONIOM Layers",
                    };
                    commit_molecule_edit(state, msg, next);
                }
            }
            AtomListOp::AutoPartitionOniom => {
                if let Some(mut next) = state.active_molecule().cloned()
                    && !next.atoms.is_empty()
                {
                    let c = next.centroid();
                    let mut dists: Vec<(usize, f64)> = next
                        .atoms
                        .iter()
                        .enumerate()
                        .map(|(i, a)| {
                            let dx = a.position[0] - c[0];
                            let dy = a.position[1] - c[1];
                            let dz = a.position[2] - c[2];
                            (i, (dx * dx + dy * dy + dz * dz).sqrt())
                        })
                        .collect();
                    dists.sort_by(|a, b| a.1.total_cmp(&b.1));
                    let n = dists.len();
                    let hi_cut = (n / 3).max(1);
                    let med_cut = ((n * 2) / 3).max(hi_cut);
                    for (rank, (idx, _)) in dists.into_iter().enumerate() {
                        next.atoms[idx].oniom_layer = if rank < hi_cut {
                            Some(OniomLayer::High)
                        } else if rank < med_cut {
                            Some(OniomLayer::Medium)
                        } else {
                            Some(OniomLayer::Low)
                        };
                    }
                    commit_molecule_edit(
                        state,
                        "Auto-Partitioned Core H / Mid M / Outer L ONIOM",
                        next,
                    );
                }
            }
            AtomListOp::CycleFragment(idx) => {
                if let Some(mut next) = state.active_molecule().cloned() {
                    next.atoms[idx].fragment_group = match next.atoms[idx].fragment_group {
                        None => Some(1),
                        Some(1) => Some(2),
                        Some(2) => Some(3),
                        _ => None,
                    };
                    commit_molecule_edit(state, "Cycle Atom Fragment Group", next);
                }
            }
            AtomListOp::AssignSelectedFragment(frag) => {
                if let Some(mut next) = state.active_molecule().cloned() {
                    for &idx in &next.selection.atoms {
                        if let Some(atom) = next.atoms.get_mut(idx) {
                            atom.fragment_group = frag;
                        }
                    }
                    commit_molecule_edit(state, "Assign Atom Fragment Group", next);
                }
            }
            AtomListOp::AutoPartitionFragments => {
                if let Some(mut next) = state.active_molecule().cloned() {
                    let n = next.atoms.len();
                    let mut adj = vec![Vec::new(); n];
                    for b in &next.bonds {
                        if b.a < n && b.b < n {
                            adj[b.a].push(b.b);
                            adj[b.b].push(b.a);
                        }
                    }
                    let mut visited = vec![false; n];
                    let mut frag_id = 0u16;
                    for start in 0..n {
                        if visited[start] {
                            continue;
                        }
                        frag_id = frag_id.saturating_add(1);
                        let mut stack = vec![start];
                        visited[start] = true;
                        while let Some(u) = stack.pop() {
                            next.atoms[u].fragment_group = Some(frag_id);
                            for &v in &adj[u] {
                                if !visited[v] {
                                    visited[v] = true;
                                    stack.push(v);
                                }
                            }
                        }
                    }
                    commit_molecule_edit(
                        state,
                        &format!("Auto-Partitioned {frag_id} Fragment Group(s)"),
                        next,
                    );
                }
            }
        }
    }
}

fn draw_redundant_editor(ui: &mut Ui, state: &mut WorkbenchState, ui_state: &mut EditorUiState) {
    let Some(mut next_mol) = state.active_molecule().cloned() else {
        return;
    };
    let sel: Vec<usize> = next_mol.selection.atoms.iter().copied().collect();
    ui.label(format!(
        "Selected atoms ({}): {:?}",
        sel.len(),
        sel.iter().map(|i| i + 1).collect::<Vec<_>>()
    ));

    ui.horizontal(|ui| {
        ui.add(egui::DragValue::new(&mut ui_state.scan_steps).prefix("Steps: "));
        ui.add(
            egui::DragValue::new(&mut ui_state.scan_step_size)
                .speed(0.01)
                .prefix("Step: "),
        );
    });

    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        let kind_opt = match sel.len() {
            1 => Some(RedundantCoordKind::CartesianAll),
            2 => Some(RedundantCoordKind::Bond),
            3 => Some(RedundantCoordKind::Angle),
            4 => Some(RedundantCoordKind::Dihedral),
            _ => None,
        };
        if let Some(kind) = kind_opt {
            if ui.button("Freeze (F)").clicked() {
                next_mol.redundant_coords.push(RedundantCoord {
                    kind,
                    atoms: sel.clone(),
                    action: RedundantAction::Freeze,
                });
                changed = true;
            }
            if ui.button("Kill (K)").clicked() {
                next_mol.redundant_coords.push(RedundantCoord {
                    kind,
                    atoms: sel.clone(),
                    action: RedundantAction::Kill,
                });
                changed = true;
            }
            if ui.button("Scan (S)").clicked() {
                next_mol.redundant_coords.push(RedundantCoord {
                    kind,
                    atoms: sel.clone(),
                    action: RedundantAction::Scan {
                        steps: ui_state.scan_steps,
                        step_size: ui_state.scan_step_size,
                    },
                });
                changed = true;
            }
        } else {
            ui.label("Select 1-4 atoms in 3D to add a redundant coordinate.");
        }
    });

    ui.separator();
    let mut remove_idx = None;
    for (i, rc) in next_mol.redundant_coords.iter().enumerate() {
        ui.horizontal(|ui| {
            let idxs: Vec<String> = rc.atoms.iter().map(|a| (a + 1).to_string()).collect();
            ui.monospace(format!(
                "{:?} [{}] -> {:?}",
                rc.kind,
                idxs.join(","),
                rc.action
            ));
            if ui.small_button("X").clicked() {
                remove_idx = Some(i);
            }
        });
    }
    if let Some(ri) = remove_idx {
        next_mol.redundant_coords.remove(ri);
        changed = true;
    }
    if changed {
        commit_molecule_edit(state, "Update Redundant Coordinates", next_mol);
    }
}

fn draw_zmatrix_view(ui: &mut Ui, state: &WorkbenchState) {
    let Some(mol) = state.active_molecule() else {
        return;
    };
    let rows = cartesian_to_zmatrix(mol);
    egui::ScrollArea::vertical().show(ui, |ui| {
        for (i, r) in rows.iter().enumerate() {
            let mut line = format!("{:>3} {:<3}", i + 1, r.kind.symbol());
            if let (Some(a1), Some(d)) = (r.ref_dist_atom, r.dist_angstrom) {
                line.push_str(&format!("  {:>3} {:8.4}", a1 + 1, d));
            }
            if let (Some(a2), Some(ang)) = (r.ref_angle_atom, r.angle_deg) {
                line.push_str(&format!("  {:>3} {:8.3}", a2 + 1, ang));
            }
            if let (Some(a3), Some(dih)) = (r.ref_dihedral_atom, r.dihedral_deg) {
                line.push_str(&format!("  {:>3} {:9.3}", a3 + 1, dih));
            }
            ui.monospace(line);
        }
    });
}

fn draw_selection_filters(ui: &mut Ui, state: &mut WorkbenchState, ui_state: &mut EditorUiState) {
    let Some(mut next) = state.active_molecule().cloned() else {
        return;
    };
    let mut changed = false;

    ui.horizontal(|ui| {
        ui.label("Element:");
        ui.text_edit_singleline(&mut ui_state.filter_element);
        if ui.button("Select").clicked()
            && let Ok(el) = Element::from_symbol(&ui_state.filter_element)
        {
            apply_filter(
                &mut next,
                &SelectionFilter::ByElement(el),
                SelectionMode::Replace,
            );
            changed = true;
        }
    });
    ui.horizontal(|ui| {
        ui.label("PDB Chain:");
        ui.text_edit_singleline(&mut ui_state.filter_chain);
        if ui.button("Select").clicked()
            && let Some(ch) = ui_state.filter_chain.chars().next()
        {
            apply_filter(
                &mut next,
                &SelectionFilter::ByPdbChain(ch),
                SelectionMode::Replace,
            );
            changed = true;
        }
    });
    ui.horizontal(|ui| {
        ui.label("PDB Residue:");
        ui.text_edit_singleline(&mut ui_state.filter_residue);
        if ui.button("Select").clicked() {
            apply_filter(
                &mut next,
                &SelectionFilter::ByPdbResidueName(ui_state.filter_residue.clone()),
                SelectionMode::Replace,
            );
            changed = true;
        }
    });
    ui.horizontal(|ui| {
        ui.add(
            egui::DragValue::new(&mut ui_state.filter_radius)
                .speed(0.1)
                .prefix("Within Å: "),
        );
        if ui.button("Expand Sphere").clicked() {
            let seeds: Vec<usize> = next.selection.atoms.iter().copied().collect();
            apply_filter(
                &mut next,
                &SelectionFilter::WithinRadius {
                    seeds,
                    radius_angstrom: ui_state.filter_radius,
                },
                SelectionMode::Add,
            );
            changed = true;
        }
    });
    ui.horizontal(|ui| {
        if ui.button("Select Connected").clicked()
            && let Some(&first) = next.selection.atoms.iter().next()
        {
            apply_filter(
                &mut next,
                &SelectionFilter::ConnectedFragment(first),
                SelectionMode::Replace,
            );
            changed = true;
        }
        if ui.button("Invert").clicked() {
            apply_filter(&mut next, &SelectionFilter::Invert, SelectionMode::Replace);
            changed = true;
        }
        if ui.button("Clear").clicked() {
            next.selection.clear();
            changed = true;
        }
    });

    if changed {
        commit_molecule_edit(state, "Apply Selection Filter", next);
    }
}

fn draw_connection_editor(ui: &mut Ui, state: &mut WorkbenchState, ui_state: &mut EditorUiState) {
    let group_idx = state.project.active_group_index;
    let Some(group) = state.project.groups.get_mut(group_idx) else {
        return;
    };
    if group.frames.len() < 2 {
        ui.label("Connection Editor requires 2+ frames in the Molecule Group (e.g. Reactant/Product for QST2).");
        return;
    }
    let max_f = group.frames.len() - 1;
    ui_state.conn_frame_a = ui_state.conn_frame_a.min(max_f);
    ui_state.conn_frame_b = ui_state.conn_frame_b.min(max_f);

    ui.horizontal(|ui| {
        ui.add(
            egui::DragValue::new(&mut ui_state.conn_frame_a)
                .range(0..=max_f)
                .prefix("Frame A: "),
        );
        ui.add(
            egui::DragValue::new(&mut ui_state.conn_frame_b)
                .range(0..=max_f)
                .prefix("Frame B: "),
        );
    });

    let mismatches = verify_frame_correspondence(
        &group.frames[ui_state.conn_frame_a],
        &group.frames[ui_state.conn_frame_b],
    );
    ui.label(format!("Mismatches detected: {}", mismatches.len()));
    for m in mismatches.iter().take(8) {
        ui.colored_label(
            egui::Color32::LIGHT_RED,
            format!("Atom {}: {}", m.atom_index + 1, m.reason),
        );
    }

    ui.horizontal(|ui| {
        if ui.button("Auto-Align Frame B to A").clicked()
            && ui_state.conn_frame_a != ui_state.conn_frame_b
        {
            let fa = group.frames[ui_state.conn_frame_a].clone();
            let swaps =
                auto_align_by_element_and_proximity(&fa, &mut group.frames[ui_state.conn_frame_b]);
            state.status_message = format!("Auto-aligned Frame B ({swaps} swaps)");
        }
    });
    ui.horizontal(|ui| {
        ui.add(egui::DragValue::new(&mut ui_state.conn_swap_i).prefix("Swap i (0-based): "));
        ui.add(egui::DragValue::new(&mut ui_state.conn_swap_j).prefix("j: "));
        if ui.button("Swap in Frame B").clicked() {
            swap_atom_indices(
                &mut group.frames[ui_state.conn_frame_b],
                ui_state.conn_swap_i,
                ui_state.conn_swap_j,
            );
        }
    });
}

fn draw_pbc_editor(ui: &mut Ui, state: &mut WorkbenchState, ui_state: &mut EditorUiState) {
    let Some(mut next) = state.active_molecule().cloned() else {
        return;
    };
    ui.horizontal(|ui| {
        ui.add(
            egui::DragValue::new(&mut ui_state.pbc_a)
                .speed(0.1)
                .prefix("a (Å): "),
        );
        ui.add(
            egui::DragValue::new(&mut ui_state.pbc_b)
                .speed(0.1)
                .prefix("b (Å): "),
        );
        ui.add(
            egui::DragValue::new(&mut ui_state.pbc_c)
                .speed(0.1)
                .prefix("c (Å): "),
        );
    });
    ui.horizontal(|ui| {
        ui.add(
            egui::DragValue::new(&mut ui_state.pbc_alpha)
                .speed(0.5)
                .prefix("α (°): "),
        );
        ui.add(
            egui::DragValue::new(&mut ui_state.pbc_beta)
                .speed(0.5)
                .prefix("β (°): "),
        );
        ui.add(
            egui::DragValue::new(&mut ui_state.pbc_gamma)
                .speed(0.5)
                .prefix("γ (°): "),
        );
    });
    ui.horizontal(|ui| {
        if ui.button("Apply 3D Unit Cell").clicked() {
            next.unit_cell = Some(UnitCell::from_parameters(
                ui_state.pbc_a,
                ui_state.pbc_b,
                ui_state.pbc_c,
                ui_state.pbc_alpha,
                ui_state.pbc_beta,
                ui_state.pbc_gamma,
            ));
            commit_molecule_edit(state, "Set PBC Unit Cell", next.clone());
        }
        if next.unit_cell.is_some() && ui.button("Remove PBC").clicked() {
            next.unit_cell = None;
            commit_molecule_edit(state, "Remove PBC Unit Cell", next.clone());
        }
    });
    if let Some(cell) = &next.unit_cell {
        ui.separator();
        ui.strong("Translation Vectors (Tv, Å)");
        for (i, v) in cell.vectors.iter().enumerate() {
            ui.monospace(format!(
                "Tv{}: {:9.4} {:9.4} {:9.4}",
                i + 1,
                v[0],
                v[1],
                v[2]
            ));
        }
    }
}

fn draw_symmetry_panel(ui: &mut Ui, state: &WorkbenchState, ui_state: &mut EditorUiState) {
    let Some(mol) = state.active_molecule() else {
        return;
    };
    ui.horizontal(|ui| {
        ui.label("Tolerance:");
        ui.selectable_value(
            &mut ui_state.sym_tol,
            SymmetryTolerance::Tight,
            "Tight (0.01)",
        );
        ui.selectable_value(
            &mut ui_state.sym_tol,
            SymmetryTolerance::Medium,
            "Medium (0.05)",
        );
        ui.selectable_value(
            &mut ui_state.sym_tol,
            SymmetryTolerance::Loose,
            "Loose (0.15)",
        );
    });
    let info = detect_point_group(mol, ui_state.sym_tol);
    ui.separator();
    ui.heading(format!("Point Group: {}", info.symbol));
    ui.label(format!(
        "Highest Cn: {} | Inversion: {} | Mirror: {}",
        info.highest_proper_order, info.has_inversion, info.has_mirror
    ));
}
