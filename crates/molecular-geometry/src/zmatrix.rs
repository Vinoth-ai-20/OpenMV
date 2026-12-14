//! Bidirectional Cartesian <-> Z-Matrix conversion avoiding collinear singularities.

use molecule_model::{Molecule, ZMatrixRow};

use crate::{angle_deg, cross, dihedral_deg, distance, norm, sub};

/// Converts a Cartesian `Molecule` into an ordered Z-Matrix representation.
/// Uses bonded neighbors when available, falling back to nearest placed atoms.
#[must_use]
pub fn cartesian_to_zmatrix(mol: &Molecule) -> Vec<ZMatrixRow> {
    let n = mol.atoms.len();
    let mut rows = Vec::with_capacity(n);

    for i in 0..n {
        let kind = mol.atoms[i].kind;
        let pos_i = mol.atoms[i].position;
        if i == 0 {
            rows.push(ZMatrixRow {
                kind,
                ref_dist_atom: None,
                dist_angstrom: None,
                ref_angle_atom: None,
                angle_deg: None,
                ref_dihedral_atom: None,
                dihedral_deg: None,
            });
            continue;
        }

        let r1 = pick_nearest_ref(mol, i, &[]);
        let d = distance(pos_i, mol.atoms[r1].position);
        if i == 1 {
            rows.push(ZMatrixRow {
                kind,
                ref_dist_atom: Some(r1),
                dist_angstrom: Some(d),
                ref_angle_atom: None,
                angle_deg: None,
                ref_dihedral_atom: None,
                dihedral_deg: None,
            });
            continue;
        }

        let r2 = pick_non_collinear_ref(mol, i, r1, &[r1]);
        let ang = angle_deg(pos_i, mol.atoms[r1].position, mol.atoms[r2].position).unwrap_or(109.5);
        if i == 2 {
            rows.push(ZMatrixRow {
                kind,
                ref_dist_atom: Some(r1),
                dist_angstrom: Some(d),
                ref_angle_atom: Some(r2),
                angle_deg: Some(ang),
                ref_dihedral_atom: None,
                dihedral_deg: None,
            });
            continue;
        }

        let r3 = pick_non_collinear_dihedral_ref(mol, i, r1, r2);
        let dih = dihedral_deg(
            pos_i,
            mol.atoms[r1].position,
            mol.atoms[r2].position,
            mol.atoms[r3].position,
        )
        .unwrap_or(0.0);

        rows.push(ZMatrixRow {
            kind,
            ref_dist_atom: Some(r1),
            dist_angstrom: Some(d),
            ref_angle_atom: Some(r2),
            angle_deg: Some(ang),
            ref_dihedral_atom: Some(r3),
            dihedral_deg: Some(dih),
        });
    }
    rows
}

fn pick_nearest_ref(mol: &Molecule, i: usize, exclude: &[usize]) -> usize {
    let nbrs = mol.neighbors(i);
    if let Some(best_nbr) = nbrs
        .into_iter()
        .filter(|&j| j < i && !exclude.contains(&j))
        .min_by(|&a, &b| {
            distance(mol.atoms[i].position, mol.atoms[a].position)
                .total_cmp(&distance(mol.atoms[i].position, mol.atoms[b].position))
        })
    {
        return best_nbr;
    }
    (0..i)
        .filter(|j| !exclude.contains(j))
        .min_by(|&a, &b| {
            distance(mol.atoms[i].position, mol.atoms[a].position)
                .total_cmp(&distance(mol.atoms[i].position, mol.atoms[b].position))
        })
        .unwrap_or(0)
}

fn pick_non_collinear_ref(mol: &Molecule, i: usize, r1: usize, exclude: &[usize]) -> usize {
    let p_i = mol.atoms[i].position;
    let p_1 = mol.atoms[r1].position;
    let mut best = None;
    for (j, atom_j) in mol.atoms.iter().enumerate().take(i) {
        if exclude.contains(&j) {
            continue;
        }
        let area = norm(cross(sub(p_i, p_1), sub(atom_j.position, p_1)));
        let dist = distance(p_1, atom_j.position);
        if area > 1e-3 && best.is_none_or(|(_, bd)| dist < bd) {
            best = Some((j, dist));
        }
    }
    best.map(|(j, _)| j)
        .unwrap_or_else(|| pick_nearest_ref(mol, i, exclude))
}

fn pick_non_collinear_dihedral_ref(mol: &Molecule, i: usize, r1: usize, r2: usize) -> usize {
    let p1 = mol.atoms[r1].position;
    let p2 = mol.atoms[r2].position;
    let mut best = None;
    for (j, atom_j) in mol.atoms.iter().enumerate().take(i) {
        if j == r1 || j == r2 {
            continue;
        }
        let area = norm(cross(sub(p1, p2), sub(atom_j.position, p2)));
        let dist = distance(p2, atom_j.position);
        if area > 1e-3 && best.is_none_or(|(_, bd)| dist < bd) {
            best = Some((j, dist));
        }
    }
    best.map(|(j, _)| j)
        .unwrap_or_else(|| pick_nearest_ref(mol, i, &[r1, r2]))
}
