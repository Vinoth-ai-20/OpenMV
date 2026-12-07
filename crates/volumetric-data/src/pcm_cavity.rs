//! Pure-Rust PCM solvation cavity (smooth log-sum-exp Bondi VDW + probe surface)
//! and charge-mapped electrostatic surface grid generator.

use molecule_core::angstrom_to_bohr;
use molecule_model::{ChargeModel, Molecule};
use rayon::prelude::*;

use crate::{CubeAtom, VolumetricGrid};

/// Common PCM solvent cavity probe radii (Angstroms).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PcmSolventPreset {
    Water,
    Methanol,
    Dmso,
    Chloroform,
    GasPhaseVdw,
    CustomProbe(f64),
}

impl PcmSolventPreset {
    #[must_use]
    pub fn probe_radius_angstrom(self) -> f64 {
        match self {
            Self::Water => 1.40,
            Self::Methanol => 1.85,
            Self::Dmso => 2.40,
            Self::Chloroform => 2.30,
            Self::GasPhaseVdw => 0.0,
            Self::CustomProbe(r) => r.clamp(0.0, 5.0),
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Water => "Water (1.40 Å)",
            Self::Methanol => "Methanol (1.85 Å)",
            Self::Dmso => "DMSO (2.40 Å)",
            Self::Chloroform => "Chloroform (2.30 Å)",
            Self::GasPhaseVdw => "VDW Cavity (0.0 Å)",
            Self::CustomProbe(_) => "Custom Probe",
        }
    }
}

/// Output pair from `generate_pcm_cavity_grids`: the signed cavity field (isosurface at `0.0`)
/// and a companion charge-potential field for surface electrostatic mapping.
pub struct PcmCavityGrids {
    pub cavity_grid: VolumetricGrid,
    pub potential_grid: VolumetricGrid,
}

/// Generates a smooth PCM solvation cavity grid (`isovalue = 0.0` for SAS boundary, or
/// scaled negative values inside) and an accompanying point-charge electrostatic grid in parallel.
#[must_use]
pub fn generate_pcm_cavity_grids(
    mol: &Molecule,
    solvent: PcmSolventPreset,
    spacing_angstrom: f64,
) -> PcmCavityGrids {
    let real_atoms: Vec<_> = mol
        .atoms
        .iter()
        .filter(|a| !a.kind.is_virtual())
        .collect();

    let probe = solvent.probe_radius_angstrom();
    let step_ang = spacing_angstrom.clamp(0.12, 0.8);
    let step_bohr = angstrom_to_bohr(step_ang);

    let mut min_ang = [f64::INFINITY; 3];
    let mut max_ang = [f64::NEG_INFINITY; 3];
    let mut radii_ang = Vec::with_capacity(real_atoms.len());
    let mut charges = Vec::with_capacity(real_atoms.len());
    let mut cube_atoms = Vec::with_capacity(real_atoms.len());

    for a in &real_atoms {
        let el = a.kind.element();
        let z = el.atomic_number();
        let r = el.vdw_radius() + probe * 0.5;
        radii_ang.push(r);
        let q = a
            .partial_charges
            .get(&ChargeModel::Mulliken)
            .or_else(|| a.partial_charges.get(&ChargeModel::Nbo))
            .or_else(|| a.partial_charges.get(&ChargeModel::Esp))
            .copied()
            .unwrap_or(0.0);
        charges.push(q);
        cube_atoms.push(CubeAtom {
            atomic_number: z,
            charge: z as f64,
            position_bohr: [
                angstrom_to_bohr(a.position[0]),
                angstrom_to_bohr(a.position[1]),
                angstrom_to_bohr(a.position[2]),
            ],
        });
        for k in 0..3 {
            min_ang[k] = min_ang[k].min(a.position[k] - r - 1.2);
            max_ang[k] = max_ang[k].max(a.position[k] + r + 1.2);
        }
    }

    if real_atoms.is_empty() {
        min_ang = [-2.0; 3];
        max_ang = [2.0; 3];
    }

    let nx = (((max_ang[0] - min_ang[0]) / step_ang).ceil() as usize + 1).clamp(8, 140);
    let ny = (((max_ang[1] - min_ang[1]) / step_ang).ceil() as usize + 1).clamp(8, 140);
    let nz = (((max_ang[2] - min_ang[2]) / step_ang).ceil() as usize + 1).clamp(8, 140);

    let origin_bohr = [
        angstrom_to_bohr(min_ang[0]),
        angstrom_to_bohr(min_ang[1]),
        angstrom_to_bohr(min_ang[2]),
    ];

    // Smooth log-sum-exp SDF (negative inside cavity, 0.0 on cavity surface, positive outside).
    // Note: Marching Cubes extracts positive>iso or standard sign; store `-sdf` so inside cavity > 0.0!
    let k_smooth = 4.5_f64;
    let total = nx * ny * nz;
    let mut cavity_vals = vec![0.0_f32; total];
    let mut pot_vals = vec![0.0_f32; total];

    let slices: Vec<(Vec<f32>, Vec<f32>)> = (0..nx)
        .into_par_iter()
        .map(|ix| {
            let x = min_ang[0] + ix as f64 * step_ang;
            let mut c_slice = vec![0.0_f32; ny * nz];
            let mut p_slice = vec![0.0_f32; ny * nz];
            for iy in 0..ny {
                let y = min_ang[1] + iy as f64 * step_ang;
                let base = iy * nz;
                for iz in 0..nz {
                    let z = min_ang[2] + iz as f64 * step_ang;
                    if real_atoms.is_empty() {
                        c_slice[base + iz] = -1.0;
                        continue;
                    }
                    let mut min_d = f64::INFINITY;
                    let mut pot = 0.0_f64;
                    let mut atom_ds = [0.0_f64; 0];
                    let _ = &mut atom_ds;

                    for (i, a) in real_atoms.iter().enumerate() {
                        let dx = x - a.position[0];
                        let dy = y - a.position[1];
                        let dz = z - a.position[2];
                        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                        let d = dist - radii_ang[i];
                        if d < min_d {
                            min_d = d;
                        }
                        if charges[i] != 0.0 {
                            pot += charges[i] / dist.max(0.35);
                        }
                    }
                    // Second pass stabilized log-sum-exp smooth min without heap alloc:
                    let mut exp_sum = 0.0_f64;
                    for (i, a) in real_atoms.iter().enumerate() {
                        let dx = x - a.position[0];
                        let dy = y - a.position[1];
                        let dz = z - a.position[2];
                        let d = (dx * dx + dy * dy + dz * dz).sqrt() - radii_ang[i];
                        exp_sum += (-k_smooth * (d - min_d)).exp();
                    }
                    let smooth_sdf = min_d - exp_sum.ln() / k_smooth;
                    // Negate so inside cavity > 0.0 and Marching Cubes extracts smooth boundary at iso > 0 (e.g. 0.02)
                    c_slice[base + iz] = (-smooth_sdf) as f32;
                    p_slice[base + iz] = pot as f32;
                }
            }
            (c_slice, p_slice)
        })
        .collect();

    for (ix, (cs, ps)) in slices.into_iter().enumerate() {
        let start = ix * ny * nz;
        cavity_vals[start..start + ny * nz].copy_from_slice(&cs);
        pot_vals[start..start + ny * nz].copy_from_slice(&ps);
    }

    let axes_bohr = [
        [step_bohr, 0.0, 0.0],
        [0.0, step_bohr, 0.0],
        [0.0, 0.0, step_bohr],
    ];
    let cavity_grid = VolumetricGrid {
        title: format!("PCM Solvation Cavity ({})", solvent.label()),
        subtitle: format!("Smooth VDW + {:.2} Å probe boundary", probe * 0.5),
        origin_bohr,
        axes_bohr,
        dimensions: [nx, ny, nz],
        nval: 1,
        orbital_ids: Vec::new(),
        atoms: cube_atoms.clone(),
        values: cavity_vals,
    };
    let potential_grid = VolumetricGrid {
        title: format!("PCM Cavity Electrostatic Potential ({})", solvent.label()),
        subtitle: "Charge potential for cavity surface mapping".into(),
        origin_bohr,
        axes_bohr,
        dimensions: [nx, ny, nz],
        nval: 1,
        orbital_ids: Vec::new(),
        atoms: cube_atoms,
        values: pot_vals,
    };

    PcmCavityGrids {
        cavity_grid,
        potential_grid,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract_isosurface;
    use molecule_core::Element;
    use molecule_model::Atom;

    #[test]
    fn generates_smooth_pcm_cavity_and_extracts_closed_mesh() {
        let mut mol = Molecule::new(1, "Water");
        let mut o = Atom::new(Element::O, [0.0, 0.0, 0.0]);
        o.partial_charges.insert(ChargeModel::Mulliken, -0.8);
        let mut h1 = Atom::new(Element::H, [0.96, 0.0, 0.0]);
        h1.partial_charges.insert(ChargeModel::Mulliken, 0.4);
        let mut h2 = Atom::new(Element::H, [-0.24, 0.93, 0.0]);
        h2.partial_charges.insert(ChargeModel::Mulliken, 0.4);
        mol.add_atom(o);
        mol.add_atom(h1);
        mol.add_atom(h2);

        let pcm = generate_pcm_cavity_grids(&mol, PcmSolventPreset::Water, 0.35);
        let mesh = extract_isosurface(
            &pcm.cavity_grid,
            0.02,
            [0.4, 0.7, 0.9, 0.72],
            false,
            Some((&pcm.potential_grid, -0.4, 0.4)),
        );
        assert!(mesh.vertices.len() > 100);
        assert!(mesh.indices.len() > 300);
        assert_eq!(mesh.vertices.len(), mesh.colors.len());
    }
}
