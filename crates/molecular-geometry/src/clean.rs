//! Purely structural molecular-mechanics geometry cleanup (`Clean` tool).
//! Note: This is strictly a structural geometry regularizer, not a quantum chemistry calculation.

use std::collections::HashMap;

use molecule_model::{FreezeState, Molecule};

use crate::{dot, norm, scale, sub};

/// Cleans distorted bond lengths, valence angles, and steric clashes using a damped
/// UFF-inspired structural force field while respecting frozen atoms.
pub fn clean_structure(mol: &mut Molecule, max_iters: usize) -> f64 {
    let n = mol.atoms.len();
    if n < 2 {
        return 0.0;
    }

    // Build sorted adjacency list for angle terms and non-bonded exclusions
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for b in &mol.bonds {
        adj[b.a].push(b.b);
        adj[b.b].push(b.a);
    }
    for list in &mut adj {
        list.sort_unstable();
        list.dedup();
    }

    let is_virtual: Vec<bool> = mol.atoms.iter().map(|a| a.kind.is_virtual()).collect();
    let vdw_radii: Vec<f64> = mol
        .atoms
        .iter()
        .map(|a| a.element().vdw_radius())
        .collect();
    let is_free: Vec<bool> = mol
        .atoms
        .iter()
        .map(|a| a.frozen == FreezeState::Free)
        .collect();
    let bond_terms: Vec<(usize, usize, f64)> = mol
        .bonds
        .iter()
        .map(|b| {
            let r0 = expected_bond_length(
                mol.atoms[b.a].element().covalent_radius(),
                mol.atoms[b.b].element().covalent_radius(),
                b.order.numeric(),
            );
            (b.a, b.b, r0)
        })
        .collect();

    let max_vdw = vdw_radii.iter().copied().fold(1.5_f64, f64::max);
    let cell_size = (2.0 * max_vdw * 0.55 + 0.45).max(2.5);
    let inv_cell = 1.0 / cell_size;
    let mut spatial_grid: HashMap<(i32, i32, i32), Vec<usize>> = if n > 48 {
        HashMap::with_capacity(n)
    } else {
        HashMap::new()
    };

    let mut pos: Vec<[f64; 3]> = mol.atoms.iter().map(|a| a.position).collect();
    let mut forces: Vec<[f64; 3]> = vec![[0.0; 3]; n];
    let mut max_force = 0.0;

    for iter in 0..max_iters {
        forces.fill([0.0; 3]);

        // 1. Harmonic bond stretch
        for &(a, b, r0) in &bond_terms {
            let dv = sub(pos[b], pos[a]);
            let d = norm(dv).max(1e-4);
            let k_bond = 400.0;
            let f_mag = k_bond * (d - r0) / d;
            let f_vec = scale(dv, f_mag);
            for k in 0..3 {
                forces[a][k] += f_vec[k];
                forces[b][k] -= f_vec[k];
            }
        }

        // 2. Angle bend (1-3 cosine target based on neighbor count)
        for center in 0..n {
            let nbrs = &adj[center];
            if nbrs.len() < 2 {
                continue;
            }
            let target_deg: f64 = match nbrs.len() {
                2 | 3 => 120.0,
                4 => 109.471221,
                _ => 90.0,
            };
            let target_rad = target_deg.to_radians();
            let k_ang = 55.0;

            for i_idx in 0..nbrs.len() {
                for j_idx in (i_idx + 1)..nbrs.len() {
                    let a = nbrs[i_idx];
                    let c = nbrs[j_idx];
                    let va = sub(pos[a], pos[center]);
                    let vc = sub(pos[c], pos[center]);
                    let ra = norm(va).max(1e-4);
                    let rc = norm(vc).max(1e-4);
                    let cos_t = (dot(va, vc) / (ra * rc)).clamp(-0.9999, 0.9999);
                    let theta = cos_t.acos();
                    let d_theta = theta - target_rad;
                    let sin_t = theta.sin().max(1e-3);
                    let coeff = k_ang * d_theta / sin_t;

                    for k in 0..3 {
                        let ga = coeff * (vc[k] / (ra * rc) - cos_t * va[k] / (ra * ra));
                        let gc = coeff * (va[k] / (ra * rc) - cos_t * vc[k] / (rc * rc));
                        forces[a][k] += ga;
                        forces[c][k] += gc;
                        forces[center][k] -= ga + gc;
                    }
                }
            }
        }

        // 3. Soft non-bonded steric repulsion (O(N) spatial grid for large molecules)
        if n <= 48 {
            for i in 0..n {
                if is_virtual[i] {
                    continue;
                }
                for j in (i + 1)..n {
                    if is_virtual[j] || adj[i].binary_search(&j).is_ok() {
                        continue;
                    }
                    let dv = sub(pos[j], pos[i]);
                    let d2 = dot(dv, dv);
                    let min_d = (vdw_radii[i] + vdw_radii[j]) * 0.55;
                    if d2 < min_d * min_d {
                        let d = d2.sqrt().max(0.1);
                        let rep = 80.0 * (min_d - d) / d;
                        for k in 0..3 {
                            forces[i][k] -= dv[k] * rep;
                            forces[j][k] += dv[k] * rep;
                        }
                    }
                }
            }
        } else {
            if iter % 4 == 0 {
                for bucket in spatial_grid.values_mut() {
                    bucket.clear();
                }
                for i in 0..n {
                    if is_virtual[i] {
                        continue;
                    }
                    let p = pos[i];
                    if !(p[0].is_finite() && p[1].is_finite() && p[2].is_finite()) {
                        continue;
                    }
                    let key = (
                        (p[0] * inv_cell).floor().clamp(-1e7, 1e7) as i32,
                        (p[1] * inv_cell).floor().clamp(-1e7, 1e7) as i32,
                        (p[2] * inv_cell).floor().clamp(-1e7, 1e7) as i32,
                    );
                    spatial_grid.entry(key).or_default().push(i);
                }
            }
            for i in 0..n {
                if is_virtual[i] {
                    continue;
                }
                let pi = pos[i];
                let cx = (pi[0] * inv_cell).floor().clamp(-1e7, 1e7) as i32;
                let cy = (pi[1] * inv_cell).floor().clamp(-1e7, 1e7) as i32;
                let cz = (pi[2] * inv_cell).floor().clamp(-1e7, 1e7) as i32;
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        for dz in -1..=1 {
                            let Some(bucket) = spatial_grid.get(&(cx + dx, cy + dy, cz + dz)) else {
                                continue;
                            };
                            for &j in bucket {
                                if j <= i || adj[i].binary_search(&j).is_ok() {
                                    continue;
                                }
                                let dv = sub(pos[j], pi);
                                let d2 = dot(dv, dv);
                                let min_d = (vdw_radii[i] + vdw_radii[j]) * 0.55;
                                if d2 < min_d * min_d {
                                    let d = d2.sqrt().max(0.1);
                                    let rep = 80.0 * (min_d - d) / d;
                                    for k in 0..3 {
                                        forces[i][k] -= dv[k] * rep;
                                        forces[j][k] += dv[k] * rep;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Adaptive damped step with per-atom step cap (max 0.08 Å per iteration)
        max_force = 0.0;
        let step_scale = 0.0012;
        for i in 0..n {
            if !is_free[i] {
                continue;
            }
            let fmag = norm(forces[i]);
            if fmag > max_force {
                max_force = fmag;
            }
            let mut disp = scale(forces[i], step_scale);
            let dmag = norm(disp);
            if dmag > 0.08 {
                disp = scale(disp, 0.08 / dmag);
            }
            for k in 0..3 {
                pos[i][k] += disp[k];
            }
        }
        if max_force < 0.05 {
            break;
        }
    }

    for (i, p) in pos.into_iter().enumerate() {
        mol.atoms[i].position = p;
    }
    max_force
}

fn expected_bond_length(r_a: f64, r_b: f64, order: f32) -> f64 {
    let base = (r_a + r_b).max(0.75);
    if order >= 2.8 {
        base * 0.85
    } else if order >= 1.8 {
        base * 0.90
    } else if order >= 1.4 {
        base * 0.93
    } else {
        base
    }
}
