//! Purely structural molecular-mechanics geometry cleanup (`Clean` tool).
//! Note: This is strictly a structural geometry regularizer, not a quantum chemistry calculation.

use molecule_model::{FreezeState, Molecule};

use crate::{dot, norm, scale, sub};

/// Cleans distorted bond lengths, valence angles, and steric clashes using a damped
/// UFF-inspired structural force field while respecting frozen atoms.
pub fn clean_structure(mol: &mut Molecule, max_iters: usize) -> f64 {
    let n = mol.atoms.len();
    if n < 2 {
        return 0.0;
    }

    // Build adjacency list for angle terms and non-bonded exclusions
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for b in &mol.bonds {
        adj[b.a].push(b.b);
        adj[b.b].push(b.a);
    }

    let mut pos: Vec<[f64; 3]> = mol.atoms.iter().map(|a| a.position).collect();
    let mut forces: Vec<[f64; 3]> = vec![[0.0; 3]; n];
    let mut max_force = 0.0;

    for _iter in 0..max_iters {
        forces.fill([0.0; 3]);

        // 1. Harmonic bond stretch
        for b in &mol.bonds {
            let r0 = expected_bond_length(
                mol.atoms[b.a].element().covalent_radius(),
                mol.atoms[b.b].element().covalent_radius(),
                b.order.numeric(),
            );
            let dv = sub(pos[b.b], pos[b.a]);
            let d = norm(dv).max(1e-4);
            let k_bond = 400.0;
            let f_mag = k_bond * (d - r0) / d;
            let f_vec = scale(dv, f_mag);
            for k in 0..3 {
                forces[b.a][k] += f_vec[k];
                forces[b.b][k] -= f_vec[k];
            }
        }

        // 2. Angle bend (1-3 cosine target based on neighbor count)
        for center in 0..n {
            let nbrs = &adj[center];
            if nbrs.len() < 2 {
                continue;
            }
            let target_deg: f64 = match nbrs.len() {
                2 => 120.0,
                3 => 120.0,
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

        // 3. Soft non-bonded steric repulsion (for pairs not directly bonded)
        for i in 0..n {
            if mol.atoms[i].kind.is_virtual() {
                continue;
            }
            for j in (i + 1)..n {
                if mol.atoms[j].kind.is_virtual() || adj[i].contains(&j) {
                    continue;
                }
                let dv = sub(pos[j], pos[i]);
                let d2 = dot(dv, dv);
                let min_d = (mol.atoms[i].element().vdw_radius()
                    + mol.atoms[j].element().vdw_radius())
                    * 0.55;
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

        // Adaptive damped step with per-atom step cap (max 0.08 Å per iteration)
        max_force = 0.0;
        let step_scale = 0.0012;
        for i in 0..n {
            if mol.atoms[i].frozen != FreezeState::Free {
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
