#![forbid(unsafe_code)]
//! Molecular orbital energy diagram analysis, orbital permutation (`Guess=Permute`),
//! CAS active-space selection, and publication-quality SVG diagram export.

use gaussian_output_parser::FchkData;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

pub mod cube_gen;
pub use cube_gen::{CubeGenError, NativeCubeKind, NativeCubeQuality, generate_cube_from_fchk};

pub const HARTREE_TO_EV: f64 = 27.211_386_245_988;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpinChannel {
    Alpha,
    Beta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrbitalOccupancy {
    DoublyOccupied,
    SinglyOccupied,
    Virtual,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MolecularOrbital {
    /// 1-based orbital index (original checkpoint index, or reordered slot index).
    pub index_1based: usize,
    /// Original 1-based MO index before `Guess=Permute` swaps.
    pub source_index_1based: usize,
    pub spin: SpinChannel,
    pub energy_ha: f64,
    pub occupancy: OrbitalOccupancy,
    /// Shared identifier for degenerate orbitals within `1e-4` Ha so diagrams offset them cleanly.
    pub degeneracy_group: usize,
    pub degeneracy_slot: usize,
    pub degeneracy_count: usize,
}

impl MolecularOrbital {
    #[must_use]
    pub fn energy_ev(&self) -> f64 {
        self.energy_ha * HARTREE_TO_EV
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MoDiagram {
    pub title: String,
    pub is_unrestricted: bool,
    pub alpha_orbitals: Vec<MolecularOrbital>,
    pub beta_orbitals: Vec<MolecularOrbital>,
    pub homo_alpha: Option<usize>,
    pub lumo_alpha: Option<usize>,
    pub homo_beta: Option<usize>,
    pub lumo_beta: Option<usize>,
    /// Optional active space inclusive 1-based MO range `(start_mo, end_mo)`.
    pub active_space: Option<(usize, usize)>,
    /// Recorded orbital swap pairs `(orb_a, orb_b)` for Gaussian `Guess=Permute`.
    pub permutation_swaps: Vec<(usize, usize)>,
}

impl MoDiagram {
    #[must_use]
    pub fn from_fchk(fchk: &FchkData) -> Self {
        let is_unrestricted =
            !fchk.beta_mo_coefficients.is_empty() || !fchk.beta_orbital_energies_ha.is_empty();
        let occ_kind = if is_unrestricted || fchk.num_alpha != fchk.num_beta {
            OrbitalOccupancy::SinglyOccupied
        } else {
            OrbitalOccupancy::DoublyOccupied
        };

        let mut alpha_orbitals = build_channel(
            &fchk.alpha_orbital_energies_ha,
            fchk.num_alpha,
            SpinChannel::Alpha,
            occ_kind,
        );
        assign_degeneracies(&mut alpha_orbitals, 1.5e-4);

        let mut beta_orbitals = if fchk.beta_orbital_energies_ha.is_empty() {
            Vec::new()
        } else {
            build_channel(
                &fchk.beta_orbital_energies_ha,
                fchk.num_beta,
                SpinChannel::Beta,
                OrbitalOccupancy::SinglyOccupied,
            )
        };
        assign_degeneracies(&mut beta_orbitals, 1.5e-4);

        let homo_alpha = (fchk.num_alpha > 0 && fchk.num_alpha <= alpha_orbitals.len())
            .then_some(fchk.num_alpha);
        let lumo_alpha = (fchk.num_alpha < alpha_orbitals.len()).then_some(fchk.num_alpha + 1);
        let homo_beta =
            (fchk.num_beta > 0 && fchk.num_beta <= beta_orbitals.len()).then_some(fchk.num_beta);
        let lumo_beta = (fchk.num_beta < beta_orbitals.len()).then_some(fchk.num_beta + 1);

        Self {
            title: fchk.title.clone(),
            is_unrestricted,
            alpha_orbitals,
            beta_orbitals,
            homo_alpha,
            lumo_alpha,
            homo_beta,
            lumo_beta,
            active_space: None,
            permutation_swaps: Vec::new(),
        }
    }

    #[must_use]
    pub fn homo_lumo_gap_ha(&self) -> Option<f64> {
        let h = self.homo_alpha?;
        let l = self.lumo_alpha?;
        let eh = self.alpha_orbitals.get(h - 1)?.energy_ha;
        let el = self.alpha_orbitals.get(l - 1)?.energy_ha;
        Some(el - eh)
    }

    #[must_use]
    pub fn homo_lumo_gap_ev(&self) -> Option<f64> {
        self.homo_lumo_gap_ha().map(|d| d * HARTREE_TO_EV)
    }

    /// Swaps two alpha orbitals in place (GaussView MO Editor "Alter / Permute" workflow).
    pub fn swap_alpha_orbitals(&mut self, a_1based: usize, b_1based: usize) {
        if a_1based == b_1based
            || a_1based == 0
            || b_1based == 0
            || a_1based > self.alpha_orbitals.len()
            || b_1based > self.alpha_orbitals.len()
        {
            return;
        }
        let ia = a_1based - 1;
        let ib = b_1based - 1;
        let ea = self.alpha_orbitals[ia].energy_ha;
        let eb = self.alpha_orbitals[ib].energy_ha;
        let sa = self.alpha_orbitals[ia].source_index_1based;
        let sb = self.alpha_orbitals[ib].source_index_1based;
        self.alpha_orbitals[ia].energy_ha = eb;
        self.alpha_orbitals[ib].energy_ha = ea;
        self.alpha_orbitals[ia].source_index_1based = sb;
        self.alpha_orbitals[ib].source_index_1based = sa;
        self.permutation_swaps.push((a_1based, b_1based));
        assign_degeneracies(&mut self.alpha_orbitals, 1.5e-4);
    }

    /// Formats the permutation input lines appended after Gaussian molecular specification for `Guess=Permute`.
    #[must_use]
    pub fn guess_permute_block(&self) -> String {
        if self.permutation_swaps.is_empty() {
            return String::new();
        }
        let mut out = String::from("! Gaussian Guess=Permute orbital swap sequence\n");
        for (a, b) in &self.permutation_swaps {
            let _ = writeln!(out, "{a} {b}");
        }
        out.push('\n');
        out
    }

    pub fn set_active_space(&mut self, start_1based: usize, end_1based: usize) {
        if self.alpha_orbitals.is_empty() || start_1based == 0 || end_1based == 0 {
            self.active_space = None;
            return;
        }
        let max_mo = self.alpha_orbitals.len();
        let lo = start_1based.min(end_1based).clamp(1, max_mo);
        let hi = start_1based.max(end_1based).clamp(1, max_mo);
        self.active_space = Some((lo, hi));
    }

    /// Returns `(active_electrons, active_orbitals)` for CASSCF active space selection.
    #[must_use]
    pub fn active_electrons_and_orbitals(&self) -> Option<(usize, usize)> {
        let (lo, hi) = self.active_space?;
        let n_orbs = hi.saturating_sub(lo) + 1;
        let mut n_elec = 0usize;
        for mo in self
            .alpha_orbitals
            .iter()
            .filter(|m| m.index_1based >= lo && m.index_1based <= hi)
        {
            n_elec += match mo.occupancy {
                OrbitalOccupancy::DoublyOccupied => 2,
                OrbitalOccupancy::SinglyOccupied => 1,
                OrbitalOccupancy::Virtual => 0,
            };
        }
        if self.is_unrestricted {
            for mo in self
                .beta_orbitals
                .iter()
                .filter(|m| m.index_1based >= lo && m.index_1based <= hi)
            {
                if mo.occupancy != OrbitalOccupancy::Virtual {
                    n_elec += 1;
                }
            }
        }
        Some((n_elec, n_orbs))
    }

    #[must_use]
    pub fn label_for_alpha(&self, index_1based: usize) -> String {
        if Some(index_1based) == self.homo_alpha {
            format!("MO {index_1based} (HOMO)")
        } else if Some(index_1based) == self.lumo_alpha {
            format!("MO {index_1based} (LUMO)")
        } else if let Some(h) = self.homo_alpha {
            if index_1based < h {
                format!("MO {index_1based} (HOMO-{})", h - index_1based)
            } else if let Some(l) = self.lumo_alpha {
                format!("MO {index_1based} (LUMO+{})", index_1based - l)
            } else {
                format!("MO {index_1based}")
            }
        } else {
            format!("MO {index_1based}")
        }
    }

    /// Exports the MO energy diagram as a crisp SVG document.
    #[must_use]
    pub fn to_svg(&self, min_ev: f64, max_ev: f64, width: f32, height: f32) -> String {
        let margin_l = 70.0_f32;
        let margin_r = 40.0_f32;
        let margin_t = 36.0_f32;
        let margin_b = 36.0_f32;
        let plot_w = (width - margin_l - margin_r).max(120.0);
        let plot_h = (height - margin_t - margin_b).max(120.0);
        let span = (max_ev - min_ev).max(0.5);

        let y_of = |ev: f64| -> f32 {
            let t = ((ev - min_ev) / span).clamp(-0.05, 1.05) as f32;
            margin_t + plot_h * (1.0 - t)
        };

        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">\n\
             <rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>\n\
             <text x=\"{}\" y=\"22\" font-family=\"sans-serif\" font-size=\"14\" font-weight=\"bold\" fill=\"#111827\">MO Energy Diagram: {}</text>\n\
             <line x1=\"{margin_l}\" y1=\"{margin_t}\" x2=\"{margin_l}\" y2=\"{}\" stroke=\"#374151\" stroke-width=\"1.2\"/>\n",
            margin_l,
            escape_xml(&self.title),
            margin_t + plot_h
        );

        let n_ticks = 6;
        for t_i in 0..=n_ticks {
            let ev = min_ev + span * (t_i as f64 / n_ticks as f64);
            let y = y_of(ev);
            let _ = writeln!(
                svg,
                "<line x1=\"{}\" y1=\"{y:.1}\" x2=\"{margin_l}\" y2=\"{y:.1}\" stroke=\"#374151\" stroke-width=\"1\"/>\n\
                 <text x=\"{}\" y=\"{:.1}\" text-anchor=\"end\" font-family=\"sans-serif\" font-size=\"10\" fill=\"#4b5563\">{ev:.1} eV</text>",
                margin_l - 5.0,
                margin_l - 9.0,
                y + 3.5
            );
        }

        let draw_channel = |svg: &mut String, orbs: &[MolecularOrbital], cx: f32| {
            for mo in orbs {
                let ev = mo.energy_ev();
                if ev < min_ev || ev > max_ev {
                    continue;
                }
                let y = y_of(ev);
                let count = mo.degeneracy_count.max(1) as f32;
                let slot = mo.degeneracy_slot as f32;
                let lvl_w = (44.0 / count.sqrt()).max(18.0);
                let gap = 8.0_f32;
                let total_w = count * lvl_w + (count - 1.0) * gap;
                let x0 = cx - total_w * 0.5 + slot * (lvl_w + gap);
                let x1 = x0 + lvl_w;
                let color = match mo.occupancy {
                    OrbitalOccupancy::DoublyOccupied | OrbitalOccupancy::SinglyOccupied => {
                        "#1d4ed8"
                    }
                    OrbitalOccupancy::Virtual => "#dc2626",
                };
                let _ = writeln!(
                    svg,
                    "<line x1=\"{x0:.1}\" y1=\"{y:.1}\" x2=\"{x1:.1}\" y2=\"{y:.1}\" stroke=\"{color}\" stroke-width=\"2.2\"/>"
                );
                if mo.occupancy != OrbitalOccupancy::Virtual {
                    let mid = (x0 + x1) * 0.5;
                    let _ = writeln!(
                        svg,
                        "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#0f172a\" stroke-width=\"1.4\"/>",
                        mid - 3.0,
                        y + 5.0,
                        mid - 3.0,
                        y - 6.0
                    );
                    if mo.occupancy == OrbitalOccupancy::DoublyOccupied {
                        let _ = writeln!(
                            svg,
                            "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#0f172a\" stroke-width=\"1.4\"/>",
                            mid + 3.0,
                            y - 6.0,
                            mid + 3.0,
                            y + 5.0
                        );
                    }
                }
            }
        };

        if self.beta_orbitals.is_empty() {
            draw_channel(&mut svg, &self.alpha_orbitals, margin_l + plot_w * 0.5);
        } else {
            draw_channel(&mut svg, &self.alpha_orbitals, margin_l + plot_w * 0.32);
            draw_channel(&mut svg, &self.beta_orbitals, margin_l + plot_w * 0.68);
        }

        if let Some(gap) = self.homo_lumo_gap_ev() {
            let _ = writeln!(
                svg,
                "<text x=\"{}\" y=\"{}\" text-anchor=\"end\" font-family=\"sans-serif\" font-size=\"11\" fill=\"#111827\">HOMO-LUMO gap: {gap:.2} eV</text>",
                width - margin_r,
                height - 10.0
            );
        }

        svg.push_str("</svg>\n");
        svg
    }
}

fn build_channel(
    energies_ha: &[f64],
    n_occ: usize,
    spin: SpinChannel,
    occ_kind: OrbitalOccupancy,
) -> Vec<MolecularOrbital> {
    energies_ha
        .iter()
        .enumerate()
        .map(|(i, &e)| {
            let idx = i + 1;
            MolecularOrbital {
                index_1based: idx,
                source_index_1based: idx,
                spin,
                energy_ha: e,
                occupancy: if idx <= n_occ {
                    occ_kind
                } else {
                    OrbitalOccupancy::Virtual
                },
                degeneracy_group: idx,
                degeneracy_slot: 0,
                degeneracy_count: 1,
            }
        })
        .collect()
}

fn assign_degeneracies(orbs: &mut [MolecularOrbital], tol_ha: f64) {
    if orbs.is_empty() {
        return;
    }
    let mut order: Vec<usize> = (0..orbs.len()).collect();
    order.sort_by(|&a, &b| orbs[a].energy_ha.total_cmp(&orbs[b].energy_ha));

    let mut group_id = 0usize;
    let mut i = 0;
    while i < order.len() {
        let base_e = orbs[order[i]].energy_ha;
        let mut j = i + 1;
        while j < order.len() && (orbs[order[j]].energy_ha - base_e).abs() <= tol_ha {
            j += 1;
        }
        let count = j - i;
        for (slot, &idx) in order[i..j].iter().enumerate() {
            orbs[idx].degeneracy_group = group_id;
            orbs[idx].degeneracy_slot = slot;
            orbs[idx].degeneracy_count = count;
        }
        group_id += 1;
        i = j;
    }
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use gaussian_output_parser::parse_fchk_file;
    use std::path::Path;

    #[test]
    fn mo_diagram_from_water_fchk() {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/water_freq.fchk");
        let fchk = parse_fchk_file(&sample).unwrap();
        let mut diag = MoDiagram::from_fchk(&fchk);

        assert!(!diag.is_unrestricted);
        assert_eq!(diag.alpha_orbitals.len(), 7);
        assert_eq!(diag.homo_alpha, Some(5));
        assert_eq!(diag.lumo_alpha, Some(6));
        let gap = diag.homo_lumo_gap_ev().unwrap();
        assert!(
            (gap - 26.514_652).abs() < 1e-3,
            "unexpected HOMO-LUMO gap: {gap}"
        );

        diag.set_active_space(4, 7);
        assert_eq!(diag.active_electrons_and_orbitals(), Some((4, 4)));

        let lumo_before = diag.alpha_orbitals[5].energy_ha;
        diag.swap_alpha_orbitals(5, 6);
        assert!((diag.alpha_orbitals[4].energy_ha - lumo_before).abs() < 1e-12);
        assert!(diag.guess_permute_block().contains("5 6"));

        let svg = diag.to_svg(-35.0, 20.0, 480.0, 640.0);
        assert!(svg.contains("<svg") && svg.contains("HOMO-LUMO gap"));
    }
}
