#![forbid(unsafe_code)]
//! Vibrational normal mode analysis: frequency scaling, isotopologue mass-weighted
//! Hessian diagonalization from imported `.fchk` force constants, and displacement evaluation.

use gaussian_output_parser::{FchkData, NormalMode};
use molecule_core::{Element, angstrom_to_bohr};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Exact conversion factor from `sqrt(Hartree / (Bohr^2 * amu))` to wavenumber (`cm^-1`).
const HESSIAN_TO_CM1: f64 = 5_140.487_143_386;

#[derive(Debug, Error)]
pub enum VibrationError {
    #[error("checkpoint lacks Cartesian Force Constants or coordinates")]
    MissingHessian,
    #[error("Cartesian Force Constants length {actual} does not match 3N*(3N+1)/2 = {expected}")]
    InvalidHessianSize { expected: usize, actual: usize },
    #[error("atom mass list length {actual} does not match atom count {expected}")]
    InvalidMassCount { expected: usize, actual: usize },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScaledMode {
    pub index_1based: usize,
    pub symmetry: String,
    pub raw_frequency_cm1: f64,
    pub scaled_frequency_cm1: f64,
    pub ir_intensity: f64,
    pub raman_activity: f64,
    pub reduced_mass_amu: Option<f64>,
    pub displacements: Vec<[f64; 3]>,
}

impl ScaledMode {
    #[must_use]
    pub fn is_imaginary(&self) -> bool {
        self.scaled_frequency_cm1 < 0.0
    }
}

#[must_use]
pub fn scale_modes(modes: &[NormalMode], scale_factor: f64) -> Vec<ScaledMode> {
    modes
        .iter()
        .map(|m| ScaledMode {
            index_1based: m.index,
            symmetry: m.symmetry.clone(),
            raw_frequency_cm1: m.frequency_cm1,
            scaled_frequency_cm1: m.frequency_cm1 * scale_factor,
            ir_intensity: m.ir_intensity.unwrap_or(0.0),
            raman_activity: m.raman_activity.unwrap_or(0.0),
            reduced_mass_amu: m.reduced_mass,
            displacements: m.displacements.clone(),
        })
        .collect()
}

/// Evaluates atomic positions displaced along a normal mode at phase `sin(phase)`.
#[must_use]
pub fn displaced_positions(
    equilibrium_angstrom: &[[f64; 3]],
    mode_displacements: &[[f64; 3]],
    amplitude_angstrom: f64,
    phase_rad: f64,
) -> Vec<[f64; 3]> {
    let scale = amplitude_angstrom * phase_rad.sin();
    equilibrium_angstrom
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let d = mode_displacements.get(i).copied().unwrap_or([0.0; 3]);
            [
                p[0] + scale * d[0],
                p[1] + scale * d[1],
                p[2] + scale * d[2],
            ]
        })
        .collect()
}

/// Default standard atomic weights (most abundant isotope / IUPAC standard mass in amu).
#[must_use]
pub fn default_atomic_masses(atomic_numbers: &[u8]) -> Vec<f64> {
    atomic_numbers
        .iter()
        .map(|&z| {
            Element::from_atomic_number(z)
                .map(|e| e.standard_mass())
                .unwrap_or(12.0)
                .max(1.0)
        })
        .collect()
}

/// Recomputes harmonic vibrational frequencies and normal modes from an imported `.fchk`
/// `Cartesian Force Constants` lower-triangular Hessian using custom isotopologue masses (amu).
pub fn recalculate_isotopologue_modes(
    fchk: &FchkData,
    custom_masses_amu: &[f64],
) -> Result<Vec<NormalMode>, VibrationError> {
    let n_atoms = fchk.coordinates_angstrom.len();
    if n_atoms == 0 || fchk.cartesian_force_constants.is_empty() {
        return Err(VibrationError::MissingHessian);
    }
    if custom_masses_amu.len() != n_atoms {
        return Err(VibrationError::InvalidMassCount {
            expected: n_atoms,
            actual: custom_masses_amu.len(),
        });
    }
    let dim = 3 * n_atoms;
    let expected = dim * (dim + 1) / 2;
    if fchk.cartesian_force_constants.len() != expected {
        return Err(VibrationError::InvalidHessianSize {
            expected,
            actual: fchk.cartesian_force_constants.len(),
        });
    }

    // Unpack lower-triangular Cartesian Hessian into mass-weighted symmetric matrix H_mw.
    let mut inv_sqrt_m = vec![0.0_f64; dim];
    for (a, &mass) in custom_masses_amu.iter().enumerate() {
        let m = mass.max(0.1);
        let w = 1.0 / m.sqrt();
        inv_sqrt_m[3 * a] = w;
        inv_sqrt_m[3 * a + 1] = w;
        inv_sqrt_m[3 * a + 2] = w;
    }

    let mut h_mw = vec![0.0_f64; dim * dim];
    let mut k = 0usize;
    for i in 0..dim {
        for j in 0..=i {
            let val = fchk.cartesian_force_constants[k] * inv_sqrt_m[i] * inv_sqrt_m[j];
            h_mw[i * dim + j] = val;
            h_mw[j * dim + i] = val;
            k += 1;
        }
    }

    // Build orthonormal translational & rotational Eckart vectors in mass-weighted coordinates.
    let tr_basis = build_tr_basis(&fchk.coordinates_angstrom, custom_masses_amu);

    // Project out global translations and rotations: H_proj = (I - P) * H_mw * (I - P).
    let mut h_proj = project_out_subspace(&h_mw, &tr_basis, dim);
    let eigvecs = jacobi_eigen_symmetric(&mut h_proj, dim, 120);

    // Collect modes paired with their overlap with the translational/rotational subspace.
    struct RawEigenMode {
        eigenvalue: f64,
        tr_overlap: f64,
        mw_vec: Vec<f64>,
    }
    let mut all_modes: Vec<RawEigenMode> = (0..dim)
        .map(|col| {
            let mw_vec: Vec<f64> = (0..dim).map(|r| eigvecs[r * dim + col]).collect();
            let tr_overlap: f64 = tr_basis
                .iter()
                .map(|b| {
                    let dot: f64 = b.iter().zip(&mw_vec).map(|(x, y)| x * y).sum();
                    dot * dot
                })
                .sum();
            RawEigenMode {
                eigenvalue: h_proj[col * dim + col],
                tr_overlap,
                mw_vec,
            }
        })
        .collect();

    // Discard the `tr_basis.len()` modes most aligned with external translation/rotation.
    all_modes.sort_by(|a, b| b.tr_overlap.total_cmp(&a.tr_overlap));
    let n_tr = tr_basis.len().min(all_modes.len());
    let mut vib_modes: Vec<RawEigenMode> = all_modes.into_iter().skip(n_tr).collect();
    vib_modes.sort_by(|a, b| a.eigenvalue.total_cmp(&b.eigenvalue));

    Ok(vib_modes
        .into_iter()
        .enumerate()
        .map(|(idx, raw)| {
            let freq = if raw.eigenvalue < 0.0 {
                -(-raw.eigenvalue).sqrt() * HESSIAN_TO_CM1
            } else {
                raw.eigenvalue.sqrt() * HESSIAN_TO_CM1
            };

            // Convert mass-weighted eigenvector l_mw back to Cartesian displacements d = M^{-1/2} l_mw
            // and normalize to unit Euclidean norm (matching Gaussian convention).
            let mut cart = vec![[0.0_f64; 3]; n_atoms];
            let mut norm_sq = 0.0_f64;
            for a in 0..n_atoms {
                let mut sum_c2 = 0.0_f64;
                for c in 0..3 {
                    let v = raw.mw_vec[3 * a + c] * inv_sqrt_m[3 * a + c];
                    cart[a][c] = v;
                    sum_c2 += v * v;
                }
                norm_sq += sum_c2;
            }
            let red_mass = if norm_sq > 1e-18 {
                Some(1.0 / norm_sq)
            } else {
                None
            };
            let inv_norm = if norm_sq > 1e-18 {
                1.0 / norm_sq.sqrt()
            } else {
                1.0
            };
            for c in &mut cart {
                c[0] *= inv_norm;
                c[1] *= inv_norm;
                c[2] *= inv_norm;
            }

            NormalMode {
                index: idx + 1,
                symmetry: String::new(),
                frequency_cm1: freq,
                reduced_mass: red_mass,
                force_constant: None,
                ir_intensity: None,
                raman_activity: None,
                vcd_rot_strength: None,
                displacements: cart,
            }
        })
        .collect())
}

fn build_tr_basis(coords_ang: &[[f64; 3]], masses: &[f64]) -> Vec<Vec<f64>> {
    let n = coords_ang.len();
    let dim = 3 * n;
    let total_mass: f64 = masses.iter().sum::<f64>().max(1e-9);
    let mut com = [0.0_f64; 3];
    for (p, &m) in coords_ang.iter().zip(masses) {
        let pb = [
            angstrom_to_bohr(p[0]),
            angstrom_to_bohr(p[1]),
            angstrom_to_bohr(p[2]),
        ];
        com[0] += m * pb[0] / total_mass;
        com[1] += m * pb[1] / total_mass;
        com[2] += m * pb[2] / total_mass;
    }

    let shifted: Vec<[f64; 3]> = coords_ang
        .iter()
        .map(|p| {
            [
                angstrom_to_bohr(p[0]) - com[0],
                angstrom_to_bohr(p[1]) - com[1],
                angstrom_to_bohr(p[2]) - com[2],
            ]
        })
        .collect();

    // Principal axes via 3x3 inertia tensor.
    let mut inertia = [0.0_f64; 9];
    for (r, &m) in shifted.iter().zip(masses) {
        let r2 = r[0] * r[0] + r[1] * r[1] + r[2] * r[2];
        for a in 0..3 {
            for b in 0..3 {
                let delta = if a == b { r2 } else { 0.0 };
                inertia[a * 3 + b] += m * (delta - r[a] * r[b]);
            }
        }
    }
    let axes = jacobi_eigen_symmetric(&mut inertia, 3, 40);

    let mut raw_vecs: Vec<Vec<f64>> = Vec::with_capacity(6);
    for alpha in 0..3 {
        let mut v = vec![0.0_f64; dim];
        for (i, &m) in masses.iter().enumerate() {
            v[3 * i + alpha] = m.sqrt();
        }
        raw_vecs.push(v);
    }
    for beta in 0..3 {
        let ax = [axes[beta], axes[3 + beta], axes[6 + beta]];
        let mut v = vec![0.0_f64; dim];
        for (i, (r, &m)) in shifted.iter().zip(masses).enumerate() {
            let sq = m.sqrt();
            // r x ax
            v[3 * i] = sq * (r[1] * ax[2] - r[2] * ax[1]);
            v[3 * i + 1] = sq * (r[2] * ax[0] - r[0] * ax[2]);
            v[3 * i + 2] = sq * (r[0] * ax[1] - r[1] * ax[0]);
        }
        raw_vecs.push(v);
    }

    // Modified Gram-Schmidt orthonormalization (drops zero rotational vector for linear molecules).
    let mut ortho: Vec<Vec<f64>> = Vec::new();
    for mut v in raw_vecs {
        for q in &ortho {
            let dot: f64 = q.iter().zip(&v).map(|(a, b)| a * b).sum();
            for (vi, &qi) in v.iter_mut().zip(q) {
                *vi -= dot * qi;
            }
        }
        let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt();
        if norm > 1e-6 {
            for vi in &mut v {
                *vi /= norm;
            }
            ortho.push(v);
        }
    }
    ortho
}

fn project_out_subspace(h: &[f64], basis: &[Vec<f64>], dim: usize) -> Vec<f64> {
    // Compute P = I - sum_k b_k b_k^T and return P * H * P.
    let mut p = vec![0.0_f64; dim * dim];
    for i in 0..dim {
        p[i * dim + i] = 1.0;
    }
    for b in basis {
        for i in 0..dim {
            for j in 0..dim {
                p[i * dim + j] -= b[i] * b[j];
            }
        }
    }

    let mut hp = vec![0.0_f64; dim * dim];
    for i in 0..dim {
        for j in 0..dim {
            let mut sum = 0.0;
            for l in 0..dim {
                sum += h[i * dim + l] * p[l * dim + j];
            }
            hp[i * dim + j] = sum;
        }
    }

    let mut php = vec![0.0_f64; dim * dim];
    for i in 0..dim {
        for j in 0..=i {
            let mut sum = 0.0;
            for l in 0..dim {
                sum += p[i * dim + l] * hp[l * dim + j];
            }
            php[i * dim + j] = sum;
            php[j * dim + i] = sum;
        }
    }
    php
}

/// Pure-Rust cyclic Jacobi eigensolver for real symmetric matrices `a` (`n x n`).
/// Overwrites diagonal of `a` with eigenvalues and returns eigenvector matrix `V` (`V^T A V = D`).
fn jacobi_eigen_symmetric(a: &mut [f64], n: usize, max_sweeps: usize) -> Vec<f64> {
    let mut v = vec![0.0_f64; n * n];
    for i in 0..n {
        v[i * n + i] = 1.0;
    }
    if n <= 1 {
        return v;
    }

    for _ in 0..max_sweeps {
        let mut max_off = 0.0_f64;
        for p in 0..n {
            for q in (p + 1)..n {
                let apq = a[p * n + q];
                max_off = max_off.max(apq.abs());
                if apq.abs() <= 1e-13 {
                    continue;
                }
                let app = a[p * n + p];
                let aqq = a[q * n + q];
                let tau = (aqq - app) / (2.0 * apq);
                let t = if tau >= 0.0 {
                    1.0 / (tau + (1.0 + tau * tau).sqrt())
                } else {
                    -1.0 / (-tau + (1.0 + tau * tau).sqrt())
                };
                let c = 1.0 / (1.0 + t * t).sqrt();
                let s = t * c;
                let rho = s / (1.0 + c);

                a[p * n + p] = app - t * apq;
                a[q * n + q] = aqq + t * apq;
                a[p * n + q] = 0.0;
                a[q * n + p] = 0.0;

                for r in 0..n {
                    if r != p && r != q {
                        let arp = a[r * n + p];
                        let arq = a[r * n + q];
                        let nrp = arp - s * (arq + rho * arp);
                        let nrq = arq + s * (arp - rho * arq);
                        a[r * n + p] = nrp;
                        a[p * n + r] = nrp;
                        a[r * n + q] = nrq;
                        a[q * n + r] = nrq;
                    }
                    let vrp = v[r * n + p];
                    let vrq = v[r * n + q];
                    v[r * n + p] = c * vrp - s * vrq;
                    v[r * n + q] = s * vrp + c * vrq;
                }
            }
        }
        if max_off < 1e-12 {
            break;
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use gaussian_output_parser::parse_fchk_file;
    use std::path::Path;

    #[test]
    fn isotopologue_hessian_matches_fchk_and_shifts_deuterium() {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/water_freq.fchk");
        let fchk = parse_fchk_file(&sample).unwrap();

        let ref_freqs: Vec<f64> = fchk.vib_frequencies_cm1.iter().copied().take(3).collect();
        let recomputed = recalculate_isotopologue_modes(&fchk, &fchk.real_atomic_weights).unwrap();
        assert_eq!(recomputed.len(), 3);
        for (calc, exact) in recomputed.iter().zip(&ref_freqs) {
            assert!(
                (calc.frequency_cm1 - exact).abs() < 2.0,
                "freq mismatch: calc={} vs fchk={}",
                calc.frequency_cm1,
                exact
            );
        }

        // Substitute all H with Deuterium (2.01410178 amu): H2O -> D2O.
        let mut d2o_masses = fchk.real_atomic_weights.clone();
        for (i, &z) in fchk.atomic_numbers.iter().enumerate() {
            if z == 1 {
                d2o_masses[i] = 2.014_101_78;
            }
        }
        let deuterated = recalculate_isotopologue_modes(&fchk, &d2o_masses).unwrap();
        let oh_h = recomputed.last().unwrap().frequency_cm1;
        let od_d = deuterated.last().unwrap().frequency_cm1;
        assert!(
            oh_h > 4000.0 && od_d < 3400.0 && od_d > 2800.0,
            "OH={oh_h}, OD={od_d}"
        );
    }
}
