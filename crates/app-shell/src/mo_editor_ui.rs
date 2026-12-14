//! Interactive Molecular Orbital (MO) Energy Diagram, `Guess=Permute` swapper,
//! CASSCF active-space selector, and SVG diagram export.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui};
use egui_extras::{Column, TableBuilder};
use molecular_orbitals::{
    HARTREE_TO_EV, MoDiagram, NativeCubeKind, NativeCubeQuality, OrbitalOccupancy,
    generate_cube_from_fchk,
};

use crate::WorkbenchState;
use crate::help_system::{HelpTopic, with_tip};

pub struct MoEditorUiState {
    pub diagram: Option<MoDiagram>,
    pub selected_mo: Option<usize>,
    pub swap_partner_mo: Option<usize>,
    pub min_ev: f64,
    pub max_ev: f64,
    pub cas_start_mo: usize,
    pub cas_end_mo: usize,
}

impl Default for MoEditorUiState {
    fn default() -> Self {
        Self {
            diagram: None,
            selected_mo: None,
            swap_partner_mo: None,
            min_ev: -25.0,
            max_ev: 10.0,
            cas_start_mo: 1,
            cas_end_mo: 2,
        }
    }
}

impl MoEditorUiState {
    pub fn load_from_fchk(&mut self, fchk: &gaussian_output_parser::FchkData) {
        let diag = MoDiagram::from_fchk(fchk);
        if let (Some(h), Some(l)) = (diag.homo_alpha, diag.lumo_alpha) {
            self.selected_mo = Some(h);
            self.swap_partner_mo = Some(l);
            self.cas_start_mo = h.saturating_sub(1).max(1);
            self.cas_end_mo = l.min(diag.alpha_orbitals.len());
        }
        self.auto_fit_window(&diag);
        self.diagram = Some(diag);
    }

    pub fn auto_fit_window(&mut self, diag: &MoDiagram) {
        let homo_idx = diag.homo_alpha.unwrap_or(1);
        let lo_idx = homo_idx.saturating_sub(8);
        let hi_idx = (homo_idx + 8).min(diag.alpha_orbitals.len());
        let mut lo_ev = f64::INFINITY;
        let mut hi_ev = f64::NEG_INFINITY;
        for mo in diag
            .alpha_orbitals
            .iter()
            .skip(lo_idx)
            .take(hi_idx.saturating_sub(lo_idx) + 1)
        {
            let e = mo.energy_ev();
            lo_ev = lo_ev.min(e);
            hi_ev = hi_ev.max(e);
        }
        if lo_ev.is_finite() {
            self.min_ev = (lo_ev - 4.0).floor();
            self.max_ev = (hi_ev + 4.0).ceil();
        }
    }
}

pub fn draw_mo_editor(ui: &mut Ui, state: &mut WorkbenchState) {
    ui.heading("Molecular Orbital (MO) Editor");
    if state.mo_ui.diagram.is_none()
        && let Some(fchk) = state.active_fchk.clone()
    {
        state.mo_ui.load_from_fchk(&fchk);
    }
    let Some(mut diag) = state.mo_ui.diagram.clone() else {
        ui.label("Open a `.fchk` file (such as `examples/water_freq.fchk`) to inspect orbital energies, HOMO-LUMO gap, active space, or prepare `Guess=Permute`.");
        return;
    };

    ui.horizontal_wrapped(|ui| {
        if let Some(gap) = diag.homo_lumo_gap_ev() {
            ui.strong(format!("HOMO-LUMO Gap: {gap:.2} eV"));
        }
        ui.label(format!(
            "| Alpha MOs: {} | {}",
            diag.alpha_orbitals.len(),
            if diag.is_unrestricted {
                "Unrestricted (Alpha/Beta)"
            } else {
                "Restricted"
            }
        ));
        if ui.button("Fit HOMO/LUMO Window").clicked() {
            state.mo_ui.auto_fit_window(&diag);
        }
        if ui.button("Export SVG...").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_file_name("mo_diagram.svg")
                .save_file()
        {
            let svg = diag.to_svg(state.mo_ui.min_ev, state.mo_ui.max_ev, 560.0, 680.0);
            if std::fs::write(&path, svg).is_ok() {
                state.status_message = format!("Exported MO SVG to {}", path.display());
            }
        }
    });

    ui.horizontal(|ui| {
        ui.label("Window (eV):");
        ui.add(egui::DragValue::new(&mut state.mo_ui.min_ev).speed(0.5));
        ui.label("to");
        ui.add(egui::DragValue::new(&mut state.mo_ui.max_ev).speed(0.5));
    });

    ui.separator();
    ui.horizontal_wrapped(|ui| {
        let mut a = state.mo_ui.selected_mo.unwrap_or(1);
        let mut b = state.mo_ui.swap_partner_mo.unwrap_or(2);
        let max_mo = diag.alpha_orbitals.len().max(1);
        ui.label("Permute MOs:");
        ui.add(egui::DragValue::new(&mut a).range(1..=max_mo));
        ui.label("<->");
        ui.add(egui::DragValue::new(&mut b).range(1..=max_mo));
        state.mo_ui.selected_mo = Some(a);
        state.mo_ui.swap_partner_mo = Some(b);
        let r_swap = ui.button("Swap (Guess=Permute)");
        with_tip(&r_swap, ui, HelpTopic::MoEditor, &mut state.help_ui);
        if r_swap.clicked() {
            diag.swap_alpha_orbitals(a, b);
            state.status_message = format!("Swapped MO {a} <-> {b} for Guess=Permute");
        }
        if ui.button("Reset Swaps").clicked()
            && let Some(fchk) = state.active_fchk.clone()
        {
            diag = MoDiagram::from_fchk(&fchk);
            state.status_message = "Reset MO diagram permutations".into();
        }

        ui.separator();
        ui.label("CAS Range:");
        ui.add(egui::DragValue::new(&mut state.mo_ui.cas_start_mo).range(1..=max_mo));
        ui.label("..");
        ui.add(egui::DragValue::new(&mut state.mo_ui.cas_end_mo).range(1..=max_mo));
        let r_cas = ui.button("Set Active Space");
        with_tip(&r_cas, ui, HelpTopic::MoEditor, &mut state.help_ui);
        if r_cas.clicked() {
            diag.set_active_space(state.mo_ui.cas_start_mo, state.mo_ui.cas_end_mo);
        }
        if let Some((ne, no)) = diag.active_electrons_and_orbitals() {
            ui.strong(format!("CAS({ne},{no})"));
        }
        if let Some(fchk) = state.active_fchk.clone() {
            ui.separator();
            let sel_mo = state.mo_ui.selected_mo.unwrap_or(1);
            if ui.button(format!("Render 3D MO #{sel_mo}")).clicked() {
                match generate_cube_from_fchk(
                    &fchk,
                    NativeCubeKind::MoAlpha(sel_mo),
                    NativeCubeQuality::Medium,
                ) {
                    Ok(grid) => {
                        state.surface_ui.push_cube(grid);
                        state.surface_ui.mapped_idx = None;
                        state.surface_ui.dual_lobe = true;
                        state.surface_ui.isovalue = 0.03;
                        state.win_surfaces_open = true;
                        state.status_message =
                            format!("Rendered 3D MO #{sel_mo} directly from .fchk");
                    }
                    Err(e) => state.status_message = format!("MO cube error: {e}"),
                }
            }
        }
    });

    ui.separator();
    ui.columns(2, |cols| {
        // Left: Interactive Painter Diagram
        let desired = egui::vec2(cols[0].available_width(), 340.0);
        let (rect, resp) = cols[0].allocate_exact_size(desired, Sense::click());
        let painter = cols[0].painter_at(rect);
        painter.rect_filled(rect, 4.0, Color32::from_rgb(20, 24, 32));

        let ml = 56.0_f32;
        let mr = 16.0_f32;
        let mt = 18.0_f32;
        let mb = 18.0_f32;
        let pw = (rect.width() - ml - mr).max(40.0);
        let ph = (rect.height() - mt - mb).max(40.0);
        let span = (state.mo_ui.max_ev - state.mo_ui.min_ev).max(0.5);

        let y_of = |ev: f64| -> f32 {
            let t = ((ev - state.mo_ui.min_ev) / span).clamp(-0.02, 1.02) as f32;
            rect.top() + mt + ph * (1.0 - t)
        };

        painter.line_segment(
            [
                Pos2::new(rect.left() + ml, rect.top() + mt),
                Pos2::new(rect.left() + ml, rect.top() + mt + ph),
            ],
            Stroke::new(1.0, Color32::GRAY),
        );
        for t_i in 0..=4 {
            let ev = state.mo_ui.min_ev + span * (t_i as f64 / 4.0);
            let y = y_of(ev);
            painter.text(
                Pos2::new(rect.left() + ml - 6.0, y),
                egui::Align2::RIGHT_CENTER,
                format!("{ev:.1}"),
                egui::FontId::monospace(10.0),
                Color32::LIGHT_GRAY,
            );
        }

        let pointer = resp
            .clicked()
            .then(|| resp.interact_pointer_pos())
            .flatten();
        let mut clicked_mo = None;

        let cx = rect.left()
            + ml
            + pw * (if diag.beta_orbitals.is_empty() {
                0.5
            } else {
                0.34
            });
        for mo in &diag.alpha_orbitals {
            let ev = mo.energy_ev();
            if ev < state.mo_ui.min_ev || ev > state.mo_ui.max_ev {
                continue;
            }
            let y = y_of(ev);
            let count = mo.degeneracy_count.max(1) as f32;
            let slot = mo.degeneracy_slot as f32;
            let w = (46.0 / count.sqrt()).max(18.0);
            let gap = 8.0_f32;
            let total = count * w + (count - 1.0) * gap;
            let x0 = cx - total * 0.5 + slot * (w + gap);
            let x1 = x0 + w;

            let is_sel = state.mo_ui.selected_mo == Some(mo.index_1based);
            let col = if is_sel {
                Color32::YELLOW
            } else {
                match mo.occupancy {
                    OrbitalOccupancy::DoublyOccupied | OrbitalOccupancy::SinglyOccupied => {
                        Color32::from_rgb(90, 165, 255)
                    }
                    OrbitalOccupancy::Virtual => Color32::from_rgb(245, 110, 95),
                }
            };
            painter.line_segment([Pos2::new(x0, y), Pos2::new(x1, y)], Stroke::new(2.5, col));

            if let Some(pos) = pointer {
                let hit =
                    Rect::from_min_max(Pos2::new(x0 - 3.0, y - 5.0), Pos2::new(x1 + 3.0, y + 5.0));
                if hit.contains(pos) {
                    clicked_mo = Some(mo.index_1based);
                }
            }
        }
        if let Some(m) = clicked_mo {
            state.mo_ui.selected_mo = Some(m);
        }

        // Right: Orbital Energy Table + Guess=Permute Block
        TableBuilder::new(&mut cols[1])
            .striped(true)
            .max_scroll_height(240.0)
            .column(Column::auto().at_least(110.0))
            .column(Column::auto().at_least(75.0))
            .column(Column::remainder())
            .header(18.0, |mut h| {
                h.col(|ui| {
                    ui.strong("Orbital");
                });
                h.col(|ui| {
                    ui.strong("Occ");
                });
                h.col(|ui| {
                    ui.strong("Energy (eV)");
                });
            })
            .body(|body| {
                let len = diag.alpha_orbitals.len();
                body.rows(18.0, len, |mut row| {
                    // Display highest energy / LUMO down toward core
                    let mo = &diag.alpha_orbitals[len - 1 - row.index()];
                    let selected = state.mo_ui.selected_mo == Some(mo.index_1based);
                    row.col(|ui| {
                        let lbl = diag.label_for_alpha(mo.index_1based);
                        if ui.selectable_label(selected, lbl).clicked() {
                            state.mo_ui.selected_mo = Some(mo.index_1based);
                        }
                    });
                    row.col(|ui| {
                        let occ = match mo.occupancy {
                            OrbitalOccupancy::DoublyOccupied => "2 e",
                            OrbitalOccupancy::SinglyOccupied => "1 e",
                            OrbitalOccupancy::Virtual => "0",
                        };
                        ui.label(occ);
                    });
                    row.col(|ui| {
                        ui.monospace(format!(
                            "{:.3} ({:.4} Ha)",
                            mo.energy_ha * HARTREE_TO_EV,
                            mo.energy_ha
                        ));
                    });
                });
            });

        let perm_txt = diag.guess_permute_block();
        if !perm_txt.is_empty() {
            cols[1].separator();
            cols[1].strong("Gaussian Guess=Permute Input");
            cols[1].monospace(perm_txt);
        }
    });

    state.mo_ui.diagram = Some(diag);
}
