//! Inertia-tensor point-group symmetry perception.

use molecule_model::Molecule;

use crate::{add, cross, dot, norm, normalize, rotate_around_axis, sub};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SymmetryTolerance {
    Tight,
    Medium,
    Loose,
    VeryLoose,
}

impl SymmetryTolerance {
    #[must_use]
    pub fn threshold_angstrom(self) -> f64 {
        match self {
            Self::Tight => 0.01,
            Self::Medium => 0.05,
            Self::Loose => 0.15,
            Self::VeryLoose => 0.30,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointGroupInfo {
    pub symbol: String,
    pub highest_proper_order: u8,
    pub has_inversion: bool,
    pub has_mirror: bool,
}

/// Perceives the molecular point group within the given coordinate tolerance.
#[must_use]
pub fn detect_point_group(mol: &Molecule, tol: SymmetryTolerance) -> PointGroupInfo {
    let thresh = tol.threshold_angstrom();
    let real_atoms: Vec<(u8, [f64; 3], f64)> = mol
        .atoms
        .iter()
        .filter(|a| !a.kind.is_virtual())
        .map(|a| {
            (
                a.element().atomic_number(),
                a.position,
                a.effective_mass().max(1.0),
            )
        })
        .collect();

    if real_atoms.is_empty() {
        return PointGroupInfo {
            symbol: "C1".into(),
            highest_proper_order: 1,
            has_inversion: false,
            has_mirror: false,
        };
    }
    if real_atoms.len() == 1 {
        return PointGroupInfo {
            symbol: "Kh".into(),
            highest_proper_order: 0,
            has_inversion: true,
            has_mirror: true,
        };
    }

    // Mass-weighted center of mass
    let mut com = [0.0; 3];
    let mut total_m = 0.0;
    for &(_, p, m) in &real_atoms {
        com[0] += p[0] * m;
        com[1] += p[1] * m;
        com[2] += p[2] * m;
        total_m += m;
    }
    com = [com[0] / total_m, com[1] / total_m, com[2] / total_m];
    let pts: Vec<(u8, [f64; 3])> = real_atoms
        .iter()
        .map(|&(z, p, _)| (z, sub(p, com)))
        .collect();

    // Principal moments of inertia
    let mut inertia = [[0.0; 3]; 3];
    for (idx, &(_, p)) in pts.iter().enumerate() {
        let m = real_atoms[idx].2;
        let r2 = dot(p, p);
        inertia[0][0] += m * (r2 - p[0] * p[0]);
        inertia[1][1] += m * (r2 - p[1] * p[1]);
        inertia[2][2] += m * (r2 - p[2] * p[2]);
        inertia[0][1] -= m * p[0] * p[1];
        inertia[0][2] -= m * p[0] * p[2];
        inertia[1][2] -= m * p[1] * p[2];
    }
    inertia[1][0] = inertia[0][1];
    inertia[2][0] = inertia[0][2];
    inertia[2][1] = inertia[1][2];

    let (evals, axes) = jacobi_eigen_3x3(inertia);
    let has_inversion = check_transform(&pts, thresh, |p| [-p[0], -p[1], -p[2]]);

    // Linear molecule check (one principal moment ~ 0)
    if evals[0] < thresh * thresh * total_m * 0.5 && evals[1] > thresh {
        return PointGroupInfo {
            symbol: if has_inversion {
                "D*h".into()
            } else {
                "C*v".into()
            },
            highest_proper_order: 0,
            has_inversion,
            has_mirror: true,
        };
    }

    // Collect deduplicated candidate symmetry axes: principal axes + atom directions + bond/pair midpoints
    let mut candidate_axes = Vec::with_capacity(32);
    let mut push_axis = |u: [f64; 3]| {
        if !candidate_axes.iter().any(|&a| dot(a, u).abs() > 0.999) {
            candidate_axes.push(u);
        }
    };
    for ax in axes {
        push_axis(ax);
    }
    for &(_, p) in &pts {
        if let Ok(u) = normalize(p) {
            push_axis(u);
        }
    }
    for i in 0..pts.len().min(32) {
        for j in (i + 1)..pts.len().min(32) {
            if pts[i].0 == pts[j].0 {
                if let Ok(u) = normalize([
                    pts[i].1[0] + pts[j].1[0],
                    pts[i].1[1] + pts[j].1[1],
                    pts[i].1[2] + pts[j].1[2],
                ]) {
                    push_axis(u);
                }
                if let Ok(u) = normalize(cross(pts[i].1, pts[j].1)) {
                    push_axis(u);
                }
            }
        }
    }

    // Find highest proper Cn (n in 6,5,4,3,2)
    let mut best_n = 1u8;
    let mut principal_axis = axes[0];
    for &axis in &candidate_axes {
        for n in [6u8, 5, 4, 3, 2] {
            if n <= best_n {
                break;
            }
            let ang = 2.0 * std::f64::consts::PI / f64::from(n);
            if check_transform(&pts, thresh, |p| rotate_around_axis(p, [0.0; 3], axis, ang)) {
                best_n = n;
                principal_axis = axis;
            }
        }
    }

    // Count C2 axes perpendicular to principal_axis (for Dn/Dnh/Dnd) and C3 axes (cubic)
    let c3_count = count_distinct_axes(&pts, &candidate_axes, 3, thresh);
    if c3_count >= 4 {
        let c4_count = count_distinct_axes(&pts, &candidate_axes, 4, thresh);
        let c5_count = count_distinct_axes(&pts, &candidate_axes, 5, thresh);
        let symbol = if c5_count >= 6 {
            if has_inversion { "Ih" } else { "I" }
        } else if c4_count >= 3 {
            if has_inversion { "Oh" } else { "O" }
        } else if has_inversion {
            "Th"
        } else {
            let has_sigma = has_any_mirror(&pts, &candidate_axes, thresh);
            if has_sigma { "Td" } else { "T" }
        };
        return PointGroupInfo {
            symbol: symbol.into(),
            highest_proper_order: if c5_count >= 6 {
                5
            } else if c4_count >= 3 {
                4
            } else {
                3
            },
            has_inversion,
            has_mirror: true,
        };
    }

    if best_n == 1 {
        let has_mirror = has_any_mirror(&pts, &candidate_axes, thresh);
        let symbol = if has_inversion {
            "Ci"
        } else if has_mirror {
            "Cs"
        } else {
            "C1"
        };
        return PointGroupInfo {
            symbol: symbol.into(),
            highest_proper_order: 1,
            has_inversion,
            has_mirror,
        };
    }

    let has_sigma_h = check_mirror(&pts, principal_axis, thresh);
    let perp_c2 = candidate_axes.iter().any(|&ax| {
        dot(ax, principal_axis).abs() < 0.05
            && check_transform(&pts, thresh, |p| {
                rotate_around_axis(p, [0.0; 3], ax, std::f64::consts::PI)
            })
    });
    let has_sigma_v = candidate_axes
        .iter()
        .any(|&ax| dot(ax, principal_axis).abs() < 0.05 && check_mirror(&pts, ax, thresh));

    let symbol = if perp_c2 {
        if has_sigma_h {
            format!("D{best_n}h")
        } else if has_sigma_v {
            format!("D{best_n}d")
        } else {
            format!("D{best_n}")
        }
    } else if has_sigma_h {
        format!("C{best_n}h")
    } else if has_sigma_v {
        format!("C{best_n}v")
    } else {
        // Check improper S_{2n}
        let s2n_ang = std::f64::consts::PI / f64::from(best_n);
        let has_s2n = check_transform(&pts, thresh, |p| {
            let r = rotate_around_axis(p, [0.0; 3], principal_axis, s2n_ang);
            reflect_plane(r, principal_axis)
        });
        if has_s2n {
            format!("S{}", best_n * 2)
        } else {
            format!("C{best_n}")
        }
    };

    PointGroupInfo {
        symbol,
        highest_proper_order: best_n,
        has_inversion,
        has_mirror: has_sigma_h || has_sigma_v,
    }
}

fn check_transform<F>(pts: &[(u8, [f64; 3])], thresh: f64, f: F) -> bool
where
    F: Fn([f64; 3]) -> [f64; 3],
{
    let t2 = thresh * thresh;
    // Fast radial-sorted lookup for larger molecules (isometries preserve ||p|| within thresh).
    if pts.len() > 24 {
        let mut by_r: Vec<(f64, u8, [f64; 3])> =
            pts.iter().map(|&(z, p)| (norm(p), z, p)).collect();
        by_r.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        return by_r.iter().all(|&(r, z, p)| {
            let q = f(p);
            let lo = by_r.partition_point(|x| x.0 < r - thresh);
            let hi = by_r.partition_point(|x| x.0 <= r + thresh);
            by_r[lo..hi].iter().any(|&(_, z2, p2)| {
                if z != z2 {
                    return false;
                }
                let d = sub(q, p2);
                dot(d, d) <= t2
            })
        });
    }
    pts.iter().all(|&(z, p)| {
        let q = f(p);
        pts.iter().any(|&(z2, p2)| {
            if z != z2 {
                return false;
            }
            let d = sub(q, p2);
            dot(d, d) <= t2
        })
    })
}

fn reflect_plane(p: [f64; 3], normal: [f64; 3]) -> [f64; 3] {
    let k = 2.0 * dot(p, normal);
    [
        p[0] - k * normal[0],
        p[1] - k * normal[1],
        p[2] - k * normal[2],
    ]
}

fn check_mirror(pts: &[(u8, [f64; 3])], normal: [f64; 3], thresh: f64) -> bool {
    check_transform(pts, thresh, |p| reflect_plane(p, normal))
}

fn has_any_mirror(pts: &[(u8, [f64; 3])], axes: &[[f64; 3]], thresh: f64) -> bool {
    axes.iter().any(|&ax| check_mirror(pts, ax, thresh))
}

fn count_distinct_axes(
    pts: &[(u8, [f64; 3])],
    candidates: &[[f64; 3]],
    n: u8,
    thresh: f64,
) -> usize {
    let ang = 2.0 * std::f64::consts::PI / f64::from(n);
    let mut found: Vec<[f64; 3]> = Vec::new();
    for &ax in candidates {
        if found.iter().any(|&f| dot(f, ax).abs() > 0.995) {
            continue;
        }
        if check_transform(pts, thresh, |p| rotate_around_axis(p, [0.0; 3], ax, ang)) {
            found.push(ax);
        }
    }
    found.len()
}

fn jacobi_eigen_3x3(mut a: [[f64; 3]; 3]) -> ([f64; 3], [[f64; 3]; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..32 {
        let mut p = 0;
        let mut q = 1;
        let mut max_val = a[0][1].abs();
        if a[0][2].abs() > max_val {
            max_val = a[0][2].abs();
            p = 0;
            q = 2;
        }
        if a[1][2].abs() > max_val {
            max_val = a[1][2].abs();
            p = 1;
            q = 2;
        }
        if max_val < 1e-12 {
            break;
        }
        let app = a[p][p];
        let aqq = a[q][q];
        let apq = a[p][q];
        let tau = (aqq - app) / (2.0 * apq);
        let t = if tau >= 0.0 {
            1.0 / (tau + (1.0 + tau * tau).sqrt())
        } else {
            -1.0 / (-tau + (1.0 + tau * tau).sqrt())
        };
        let c = 1.0 / (1.0 + t * t).sqrt();
        let s = t * c;

        a[p][p] = app - t * apq;
        a[q][q] = aqq + t * apq;
        a[p][q] = 0.0;
        a[q][p] = 0.0;

        for r in 0..3 {
            if r != p && r != q {
                let arp = a[r][p];
                let arq = a[r][q];
                a[r][p] = c * arp - s * arq;
                a[p][r] = a[r][p];
                a[r][q] = s * arp + c * arq;
                a[q][r] = a[r][q];
            }
            let vrp = v[r][p];
            let vrq = v[r][q];
            v[r][p] = c * vrp - s * vrq;
            v[r][q] = s * vrp + c * vrq;
        }
    }
    let mut pairs = [
        (a[0][0], [v[0][0], v[1][0], v[2][0]]),
        (a[1][1], [v[0][1], v[1][1], v[2][1]]),
        (a[2][2], [v[0][2], v[1][2], v[2][2]]),
    ];
    pairs.sort_by(|x, y| x.0.total_cmp(&y.0));
    let _ = norm(pairs[0].1);
    (
        [pairs[0].0, pairs[1].0, pairs[2].0],
        [pairs[0].1, pairs[1].1, pairs[2].1],
    )
}

/// Centers the center-of-mass at `(0, 0, 0)` and aligns inertia principal axes to `(X, Y, Z)`.
/// Guarantees a proper rotation (`det = +1`) so stereocenters are preserved.
pub fn reorient_principal_axes(mol: &mut Molecule) {
    let real: Vec<([f64; 3], f64)> = mol
        .atoms
        .iter()
        .filter(|a| !a.kind.is_virtual())
        .map(|a| (a.position, a.effective_mass().max(1.0)))
        .collect();
    if real.is_empty() {
        return;
    }
    let total_m: f64 = real.iter().map(|(_, m)| *m).sum();
    let mut com = [0.0; 3];
    for &(p, m) in &real {
        com[0] += p[0] * m / total_m;
        com[1] += p[1] * m / total_m;
        com[2] += p[2] * m / total_m;
    }

    let mut inertia = [[0.0; 3]; 3];
    for &(p, m) in &real {
        let r = sub(p, com);
        let r2 = dot(r, r);
        inertia[0][0] += m * (r2 - r[0] * r[0]);
        inertia[1][1] += m * (r2 - r[1] * r[1]);
        inertia[2][2] += m * (r2 - r[2] * r[2]);
        inertia[0][1] -= m * r[0] * r[1];
        inertia[0][2] -= m * r[0] * r[2];
        inertia[1][2] -= m * r[1] * r[2];
    }
    inertia[1][0] = inertia[0][1];
    inertia[2][0] = inertia[0][2];
    inertia[2][1] = inertia[1][2];

    let (_, mut axes) = jacobi_eigen_3x3(inertia);
    // Ensure right-handed basis (det = +1)
    if dot(cross(axes[0], axes[1]), axes[2]) < 0.0 {
        axes[2] = [-axes[2][0], -axes[2][1], -axes[2][2]];
    }

    for atom in &mut mol.atoms {
        let r = sub(atom.position, com);
        atom.position = [dot(r, axes[0]), dot(r, axes[1]), dot(r, axes[2])];
    }
}

/// Snaps near-symmetric Cartesian coordinates onto exact origin mirror planes (`X=0`, `Y=0`, `Z=0`)
/// and inversion center within `tol` after principal-axis alignment, returning perceived point group.
pub fn symmetrize_molecule(mol: &mut Molecule, tol: SymmetryTolerance) -> PointGroupInfo {
    reorient_principal_axes(mol);
    let thresh = tol.threshold_angstrom();
    let n = mol.atoms.len();
    for axis_idx in 0..3 {
        // Snap atoms sitting close to the plane `coord[axis_idx] == 0`.
        for atom in &mut mol.atoms {
            if !atom.kind.is_virtual() && atom.position[axis_idx].abs() < thresh * 0.5 {
                atom.position[axis_idx] = 0.0;
            }
        }
        // Symmetrize symmetric pairs across plane `axis_idx`.
        let mut used = vec![false; n];
        for i in 0..n {
            if used[i] || mol.atoms[i].kind.is_virtual() {
                continue;
            }
            let pi = mol.atoms[i].position;
            let mut target = pi;
            target[axis_idx] = -target[axis_idx];
            let z_i = mol.atoms[i].element().atomic_number();

            let mut best: Option<(usize, f64)> = None;
            for (j, atom_j) in mol.atoms.iter().enumerate() {
                if j <= i || used[j] || atom_j.kind.is_virtual() {
                    continue;
                }
                if atom_j.element().atomic_number() != z_i {
                    continue;
                }
                let d = norm(sub(atom_j.position, target));
                if d <= thresh && best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((j, d));
                }
            }
            if let Some((j, _)) = best {
                let pj = mol.atoms[j].position;
                let mut ref_j = pj;
                ref_j[axis_idx] = -ref_j[axis_idx];
                let avg = [
                    0.5 * (pi[0] + ref_j[0]),
                    0.5 * (pi[1] + ref_j[1]),
                    0.5 * (pi[2] + ref_j[2]),
                ];
                let mut mirror_avg = avg;
                mirror_avg[axis_idx] = -mirror_avg[axis_idx];
                mol.atoms[i].position = avg;
                mol.atoms[j].position = mirror_avg;
                used[i] = true;
                used[j] = true;
            }
        }
    }
    let _ = add([0.0; 3], [0.0; 3]);
    detect_point_group(mol, tol)
}

/// Removes bonds longer than `factor * (r_i + r_j)` (default `1.25` Å scale).
pub fn remove_weak_bonds(mol: &mut Molecule, factor: f64) -> usize {
    let before = mol.bonds.len();
    let atoms = &mol.atoms;
    mol.bonds.retain(|b| {
        let Some(ai) = atoms.get(b.a) else {
            return false;
        };
        let Some(aj) = atoms.get(b.b) else {
            return false;
        };
        let max_len = (ai.element().covalent_radius() + aj.element().covalent_radius()) * factor;
        norm(sub(ai.position, aj.position)) <= max_len
    });
    before.saturating_sub(mol.bonds.len())
}

/// Identifies approximate tetrahedral chiral centers (`R` / `S`) using CIP atomic-number tree priorities.
#[must_use]
pub fn detect_chiral_centers(mol: &Molecule) -> Vec<(usize, char)> {
    let mut out = Vec::new();
    for (idx, atom) in mol.atoms.iter().enumerate() {
        if atom.kind.is_virtual() {
            continue;
        }
        let z = atom.element().atomic_number();
        if !matches!(z, 6 | 7 | 14 | 15) {
            continue;
        }
        let nbrs = mol.neighbors(idx);
        if nbrs.len() != 4 {
            continue;
        }
        let mut ranked: Vec<(u64, [f64; 3])> = nbrs
            .into_iter()
            .map(|n| (cip_priority_score(mol, n, idx, 3), mol.atoms[n].position))
            .collect();
        ranked.sort_by_key(|a| std::cmp::Reverse(a.0));
        // Must have 4 distinct priorities to be stereogenic.
        if ranked.windows(2).any(|w| w[0].0 == w[1].0) {
            continue;
        }
        // Lowest priority group (index 3) defines viewing direction c -> p4.
        let v1 = sub(ranked[0].1, ranked[3].1);
        let v2 = sub(ranked[1].1, ranked[3].1);
        let v3 = sub(ranked[2].1, ranked[3].1);
        let signed_vol = dot(cross(v1, v2), v3);
        if signed_vol.abs() > 1e-4 {
            // Clockwise 1 -> 2 -> 3 looking down center->4 gives R.
            out.push((idx, if signed_vol < 0.0 { 'R' } else { 'S' }));
        }
    }
    out
}

fn cip_priority_score(mol: &Molecule, node: usize, parent: usize, depth: u8) -> u64 {
    let z = u64::from(mol.atoms[node].element().atomic_number());
    if depth == 0 {
        return z;
    }
    let mut children: Vec<u64> = mol
        .neighbors(node)
        .into_iter()
        .filter(|&nbr| nbr != parent)
        .map(|nbr| cip_priority_score(mol, nbr, node, depth - 1))
        .collect();
    children.sort_unstable_by(|a, b| b.cmp(a));
    let mut score = z << 48;
    for (k, c) in children.into_iter().take(3).enumerate() {
        score ^= c.rotate_right(((k + 1) * 12) as u32);
    }
    score
}
