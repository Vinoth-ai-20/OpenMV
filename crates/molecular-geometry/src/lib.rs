#![forbid(unsafe_code)]
//! Molecular geometry calculations, SmartSlide transforms, Z-matrix conversion, and spatial-grid rebonding.

pub mod clean;
pub mod symmetry;
pub mod zmatrix;

pub use clean::clean_structure;
pub use symmetry::{
    PointGroupInfo, SymmetryTolerance, detect_chiral_centers, detect_point_group,
    remove_weak_bonds, reorient_principal_axes, symmetrize_molecule,
};
pub use zmatrix::cartesian_to_zmatrix;

use std::collections::{HashMap, HashSet, VecDeque};

use molecule_model::{Atom, AtomId, AtomKind, Bond, BondOrder, BondStereo, Molecule, ZMatrixRow};
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq)]
pub enum GeometryError {
    #[error("atom index {0} out of bounds")]
    InvalidAtom(AtomId),
    #[error("degenerate vector (collinear or coincident atoms)")]
    DegenerateGeometry,
    #[error("invalid Z-matrix reference at atom {0}")]
    InvalidZMatrixRef(usize),
}

#[inline]
#[must_use]
pub fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
#[must_use]
pub fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
#[must_use]
pub fn scale(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

#[inline]
#[must_use]
pub fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
#[must_use]
pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
#[must_use]
pub fn norm(v: [f64; 3]) -> f64 {
    dot(v, v).sqrt()
}

pub fn normalize(v: [f64; 3]) -> Result<[f64; 3], GeometryError> {
    let n = norm(v);
    if n < 1e-12 {
        Err(GeometryError::DegenerateGeometry)
    } else {
        Ok([v[0] / n, v[1] / n, v[2] / n])
    }
}

/// Rotates point `p` around axis `(origin, dir_unit)` by `angle_rad` using Rodrigues' formula.
#[must_use]
pub fn rotate_around_axis(
    p: [f64; 3],
    origin: [f64; 3],
    axis_unit: [f64; 3],
    angle_rad: f64,
) -> [f64; 3] {
    let v = sub(p, origin);
    let cos_a = angle_rad.cos();
    let sin_a = angle_rad.sin();
    let k_cross_v = cross(axis_unit, v);
    let k_dot_v = dot(axis_unit, v);
    let rotated = [
        v[0] * cos_a + k_cross_v[0] * sin_a + axis_unit[0] * k_dot_v * (1.0 - cos_a),
        v[1] * cos_a + k_cross_v[1] * sin_a + axis_unit[1] * k_dot_v * (1.0 - cos_a),
        v[2] * cos_a + k_cross_v[2] * sin_a + axis_unit[2] * k_dot_v * (1.0 - cos_a),
    ];
    add(origin, rotated)
}

#[must_use]
pub fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    norm(sub(a, b))
}

/// Computes valence angle A-B-C in degrees `[0, 180]`.
pub fn angle_deg(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> Result<f64, GeometryError> {
    let ba = normalize(sub(a, b))?;
    let bc = normalize(sub(c, b))?;
    let cos_theta = dot(ba, bc).clamp(-1.0, 1.0);
    Ok(cos_theta.acos().to_degrees())
}

/// Computes signed dihedral angle A-B-C-D in degrees `(-180, 180]`.
pub fn dihedral_deg(
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
    d: [f64; 3],
) -> Result<f64, GeometryError> {
    let b0 = scale(sub(b, a), -1.0);
    let b1 = normalize(sub(c, b))?;
    let b2 = sub(d, c);

    let v = sub(b0, scale(b1, dot(b0, b1)));
    let w = sub(b2, scale(b1, dot(b2, b1)));
    if norm(v) < 1e-12 || norm(w) < 1e-12 {
        return Err(GeometryError::DegenerateGeometry);
    }
    let x = dot(v, w);
    let y = dot(cross(b1, v), w);
    Ok(y.atan2(x).to_degrees())
}

/// Recomputes covalent bonds in $O(N)$ expected time via a 3D spatial hash grid,
/// matching covalent radii sums plus `tolerance_angstrom` (default ~0.45 Å).
pub fn rebond(mol: &mut Molecule, tolerance_angstrom: f64) {
    mol.bonds.clear();
    let n = mol.atoms.len();
    if n < 2 {
        return;
    }

    let mut max_radius = 0.5_f64;
    for atom in &mol.atoms {
        if !atom.kind.is_virtual() {
            max_radius = max_radius.max(atom.element().covalent_radius());
        }
    }
    let cell_size = (2.0 * max_radius + tolerance_angstrom.max(0.0)).max(2.0);
    let inv_cell = 1.0 / cell_size;

    let cell_of = |p: [f64; 3]| -> (i32, i32, i32) {
        (
            (p[0] * inv_cell).floor().clamp(-1e7, 1e7) as i32,
            (p[1] * inv_cell).floor().clamp(-1e7, 1e7) as i32,
            (p[2] * inv_cell).floor().clamp(-1e7, 1e7) as i32,
        )
    };

    let mut grid: HashMap<(i32, i32, i32), Vec<usize>> = HashMap::with_capacity(n);
    for (i, atom) in mol.atoms.iter().enumerate() {
        if atom.kind.is_virtual() {
            continue;
        }
        let [x, y, z] = atom.position;
        if !(x.is_finite() && y.is_finite() && z.is_finite()) {
            continue;
        }
        grid.entry(cell_of(atom.position)).or_default().push(i);
    }

    let min_dist_sq = 0.35 * 0.35;
    for (i, atom_i) in mol.atoms.iter().enumerate() {
        if atom_i.kind.is_virtual() {
            continue;
        }
        let p_i = atom_i.position;
        if !(p_i[0].is_finite() && p_i[1].is_finite() && p_i[2].is_finite()) {
            continue;
        }
        let ri = atom_i.element().covalent_radius();
        let (cx, cy, cz) = cell_of(p_i);

        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(bucket) = grid.get(&(cx + dx, cy + dy, cz + dz)) else {
                        continue;
                    };
                    for &j in bucket {
                        if j <= i {
                            continue;
                        }
                        let atom_j = &mol.atoms[j];
                        let p_j = atom_j.position;
                        let vx = p_i[0] - p_j[0];
                        let vy = p_i[1] - p_j[1];
                        let vz = p_i[2] - p_j[2];
                        let d2 = vx * vx + vy * vy + vz * vz;
                        let max_d = ri + atom_j.element().covalent_radius() + tolerance_angstrom;
                        if d2 > min_dist_sq && d2 <= max_d * max_d {
                            mol.bonds.push(Bond {
                                a: i,
                                b: j,
                                order: BondOrder::Single,
                                stereo: BondStereo::None,
                            });
                        }
                    }
                }
            }
        }
    }
}

/// Collects connected component reachable from `start` without crossing `blocked`.
#[must_use]
pub fn collect_subtree(mol: &Molecule, start: AtomId, blocked: AtomId) -> Vec<AtomId> {
    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    visited.insert(blocked);
    visited.insert(start);
    queue.push_back(start);
    let mut result = Vec::new();
    while let Some(curr) = queue.pop_front() {
        result.push(curr);
        for nbr in mol.neighbors(curr) {
            if visited.insert(nbr) {
                queue.push_back(nbr);
            }
        }
    }
    result
}

/// SmartSlide bond length change: translates `moving` (and optionally its subtree) along `anchor -> moving`.
pub fn set_bond_length(
    mol: &mut Molecule,
    anchor: AtomId,
    moving: AtomId,
    target_length: f64,
    move_group: bool,
) -> Result<(), GeometryError> {
    let p_anchor = mol
        .atoms
        .get(anchor)
        .ok_or(GeometryError::InvalidAtom(anchor))?
        .position;
    let p_moving = mol
        .atoms
        .get(moving)
        .ok_or(GeometryError::InvalidAtom(moving))?
        .position;
    let dir = normalize(sub(p_moving, p_anchor))?;
    let curr_len = distance(p_anchor, p_moving);
    let delta = scale(dir, target_length - curr_len);

    if move_group {
        for idx in collect_subtree(mol, moving, anchor) {
            mol.atoms[idx].position = add(mol.atoms[idx].position, delta);
        }
    } else {
        mol.atoms[moving].position = add(p_moving, delta);
    }
    Ok(())
}

/// SmartSlide valence angle change for `a - vertex - moving`.
pub fn set_valence_angle(
    mol: &mut Molecule,
    a: AtomId,
    vertex: AtomId,
    moving: AtomId,
    target_deg: f64,
    move_group: bool,
) -> Result<(), GeometryError> {
    let pa = mol
        .atoms
        .get(a)
        .ok_or(GeometryError::InvalidAtom(a))?
        .position;
    let pv = mol
        .atoms
        .get(vertex)
        .ok_or(GeometryError::InvalidAtom(vertex))?
        .position;
    let pm = mol
        .atoms
        .get(moving)
        .ok_or(GeometryError::InvalidAtom(moving))?
        .position;
    let curr = angle_deg(pa, pv, pm)?;
    let axis = normalize(cross(sub(pa, pv), sub(pm, pv)))?;
    let delta_rad = (target_deg - curr).to_radians();

    if move_group {
        for idx in collect_subtree(mol, moving, vertex) {
            mol.atoms[idx].position =
                rotate_around_axis(mol.atoms[idx].position, pv, axis, delta_rad);
        }
    } else {
        mol.atoms[moving].position = rotate_around_axis(pm, pv, axis, delta_rad);
    }
    Ok(())
}

/// SmartSlide dihedral angle change for `a - b - c - d`, rotating `d`'s subtree around `b -> c`.
pub fn set_dihedral_angle(
    mol: &mut Molecule,
    a: AtomId,
    b: AtomId,
    c: AtomId,
    d: AtomId,
    target_deg: f64,
    move_group: bool,
) -> Result<(), GeometryError> {
    let pa = mol
        .atoms
        .get(a)
        .ok_or(GeometryError::InvalidAtom(a))?
        .position;
    let pb = mol
        .atoms
        .get(b)
        .ok_or(GeometryError::InvalidAtom(b))?
        .position;
    let pc = mol
        .atoms
        .get(c)
        .ok_or(GeometryError::InvalidAtom(c))?
        .position;
    let pd = mol
        .atoms
        .get(d)
        .ok_or(GeometryError::InvalidAtom(d))?
        .position;
    let curr = dihedral_deg(pa, pb, pc, pd)?;
    let axis = normalize(sub(pc, pb))?;
    let delta_rad = (target_deg - curr).to_radians();

    if move_group {
        for idx in collect_subtree(mol, d, c) {
            mol.atoms[idx].position =
                rotate_around_axis(mol.atoms[idx].position, pc, axis, delta_rad);
        }
    } else {
        mol.atoms[d].position = rotate_around_axis(pd, pc, axis, delta_rad);
    }
    Ok(())
}

/// Converts a Z-Matrix specification into Cartesian atoms (Angstroms).
pub fn zmatrix_to_cartesian(rows: &[ZMatrixRow]) -> Result<Vec<Atom>, GeometryError> {
    let mut positions: Vec<[f64; 3]> = Vec::with_capacity(rows.len());
    let mut atoms = Vec::with_capacity(rows.len());

    for (i, row) in rows.iter().enumerate() {
        let pos = match i {
            0 => [0.0, 0.0, 0.0],
            1 => {
                let d = row
                    .dist_angstrom
                    .ok_or(GeometryError::InvalidZMatrixRef(i))?;
                let r1 = row
                    .ref_dist_atom
                    .ok_or(GeometryError::InvalidZMatrixRef(i))?;
                if r1 >= i {
                    return Err(GeometryError::InvalidZMatrixRef(i));
                }
                add(positions[r1], [0.0, 0.0, d])
            }
            2 => {
                let r1 = row
                    .ref_dist_atom
                    .ok_or(GeometryError::InvalidZMatrixRef(i))?;
                let d = row
                    .dist_angstrom
                    .ok_or(GeometryError::InvalidZMatrixRef(i))?;
                let r2 = row
                    .ref_angle_atom
                    .ok_or(GeometryError::InvalidZMatrixRef(i))?;
                let ang = row
                    .angle_deg
                    .ok_or(GeometryError::InvalidZMatrixRef(i))?
                    .to_radians();
                if r1 >= i || r2 >= i || r1 == r2 {
                    return Err(GeometryError::InvalidZMatrixRef(i));
                }
                let p1 = positions[r1];
                let p2 = positions[r2];
                let axis_z = normalize(sub(p2, p1))?;
                let mut ref_x = [1.0, 0.0, 0.0];
                if dot(axis_z, ref_x).abs() > 0.99 {
                    ref_x = [0.0, 1.0, 0.0];
                }
                let perp = normalize(cross(axis_z, ref_x))?;
                add(
                    p1,
                    add(scale(axis_z, d * ang.cos()), scale(perp, d * ang.sin())),
                )
            }
            _ => {
                let r1 = row
                    .ref_dist_atom
                    .ok_or(GeometryError::InvalidZMatrixRef(i))?;
                let d = row
                    .dist_angstrom
                    .ok_or(GeometryError::InvalidZMatrixRef(i))?;
                let r2 = row
                    .ref_angle_atom
                    .ok_or(GeometryError::InvalidZMatrixRef(i))?;
                let ang = row
                    .angle_deg
                    .ok_or(GeometryError::InvalidZMatrixRef(i))?
                    .to_radians();
                let r3 = row
                    .ref_dihedral_atom
                    .ok_or(GeometryError::InvalidZMatrixRef(i))?;
                let dih = row
                    .dihedral_deg
                    .ok_or(GeometryError::InvalidZMatrixRef(i))?
                    .to_radians();
                if r1 >= i || r2 >= i || r3 >= i {
                    return Err(GeometryError::InvalidZMatrixRef(i));
                }
                let p1 = positions[r1];
                let p2 = positions[r2];
                let p3 = positions[r3];
                let bc = normalize(sub(p1, p2))?;
                let ab = sub(p2, p3);
                let n = normalize(cross(ab, bc))?;
                let m = cross(n, bc);
                // Natural Extension Reference Frame (NERF) placement.
                let dx = -d * ang.cos();
                let dy = d * ang.sin() * dih.cos();
                let dz = d * ang.sin() * dih.sin();
                add(p1, add(add(scale(bc, dx), scale(m, dy)), scale(n, dz)))
            }
        };
        positions.push(pos);
        let atom = match row.kind {
            AtomKind::Element(el) => Atom::new(el, pos),
            AtomKind::Dummy => Atom::new(molecule_core::Element::DUMMY, pos),
            AtomKind::Ghost => Atom {
                kind: AtomKind::Ghost,
                ..Atom::new(molecule_core::Element::DUMMY, pos)
            },
            AtomKind::TranslationVector => Atom::translation_vector(pos),
        };
        atoms.push(atom);
    }

    Ok(atoms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use molecule_core::Element;

    #[test]
    fn water_zmatrix_and_geometry() {
        let rows = vec![
            ZMatrixRow {
                kind: AtomKind::Element(Element::O),
                ref_dist_atom: None,
                dist_angstrom: None,
                ref_angle_atom: None,
                angle_deg: None,
                ref_dihedral_atom: None,
                dihedral_deg: None,
            },
            ZMatrixRow {
                kind: AtomKind::Element(Element::H),
                ref_dist_atom: Some(0),
                dist_angstrom: Some(0.96),
                ref_angle_atom: None,
                angle_deg: None,
                ref_dihedral_atom: None,
                dihedral_deg: None,
            },
            ZMatrixRow {
                kind: AtomKind::Element(Element::H),
                ref_dist_atom: Some(0),
                dist_angstrom: Some(0.96),
                ref_angle_atom: Some(1),
                angle_deg: Some(109.471221),
                ref_dihedral_atom: None,
                dihedral_deg: None,
            },
        ];
        let atoms = zmatrix_to_cartesian(&rows).unwrap();
        assert!((distance(atoms[0].position, atoms[1].position) - 0.96).abs() < 1e-6);
        assert!((distance(atoms[0].position, atoms[2].position) - 0.96).abs() < 1e-6);
        assert!(
            (angle_deg(atoms[1].position, atoms[0].position, atoms[2].position).unwrap()
                - 109.471221)
                .abs()
                < 1e-5
        );

        let mut mol = Molecule::new(1, "Water");
        for a in atoms {
            mol.add_atom(a);
        }
        rebond(&mut mol, 0.45);
        assert_eq!(
            detect_point_group(&mol, SymmetryTolerance::Medium).symbol,
            "C2v"
        );
        let zrows = cartesian_to_zmatrix(&mol);
        let rebuilt = zmatrix_to_cartesian(&zrows).unwrap();
        assert!((distance(rebuilt[0].position, rebuilt[1].position) - 0.96).abs() < 1e-5);
    }

    #[test]
    fn clean_relaxes_stretched_bond() {
        let mut mol = Molecule::new(1, "Stretched H2");
        mol.add_atom(Atom::new(Element::H, [0.0, 0.0, 0.0]));
        mol.add_atom(Atom::new(Element::H, [2.2, 0.0, 0.0]));
        mol.add_bond(0, 1, BondOrder::Single).unwrap();
        clean_structure(&mut mol, 250);
        let d = distance(mol.atoms[0].position, mol.atoms[1].position);
        assert!(d < 1.2 && d > 0.5, "cleaned H-H distance was {d}");
    }

    #[test]
    fn spatial_rebond_10k_atoms() {
        // 22 x 22 x 21 = 10,164 Carbon atoms spaced at 1.54 A on a 3D simple cubic lattice.
        let mut mol = Molecule::new(99, "10k Carbon Lattice");
        let [nx, ny, nz] = [22usize, 22, 21];
        for ix in 0..nx {
            for iy in 0..ny {
                for iz in 0..nz {
                    mol.add_atom(Atom::new(
                        Element::C,
                        [ix as f64 * 1.54, iy as f64 * 1.54, iz as f64 * 1.54],
                    ));
                }
            }
        }
        assert_eq!(mol.atoms.len(), 10_164);
        rebond(&mut mol, 0.45);
        let expected_bonds = (nx - 1) * ny * nz + nx * (ny - 1) * nz + nx * ny * (nz - 1);
        assert_eq!(mol.bonds.len(), expected_bonds);
    }

    #[test]
    fn reorient_symmetrize_and_chiral_detection() {
        let mut h2o = Molecule::new(1, "Skewed Water");
        h2o.add_atom(Atom::new(Element::O, [5.0, 2.0, -3.0]));
        h2o.add_atom(Atom::new(Element::H, [5.96, 2.02, -3.0]));
        h2o.add_atom(Atom::new(Element::H, [4.75, 2.93, -3.0]));
        let pg = symmetrize_molecule(&mut h2o, SymmetryTolerance::Loose);
        assert_eq!(pg.symbol, "C2v");
        let com = h2o.centroid();
        assert!(norm(com) < 1.0);

        // Chiral CHFClBr-like tetrahedral center
        let mut chiral = Molecule::new(2, "Bromochlorofluoromethane");
        let c = chiral.add_atom(Atom::new(Element::C, [0.0, 0.0, 0.0]));
        let br = chiral.add_atom(Atom::new(
            Element::from_symbol("Br").unwrap(),
            [0.0, 0.0, 1.9],
        ));
        let cl = chiral.add_atom(Atom::new(Element::CL, [1.7, 0.0, -0.5]));
        let f = chiral.add_atom(Atom::new(Element::F, [-0.6, 1.2, -0.5]));
        let h = chiral.add_atom(Atom::new(Element::H, [-0.6, -0.9, -0.5]));
        for nbr in [br, cl, f, h] {
            chiral.add_bond(c, nbr, BondOrder::Single).unwrap();
        }
        let centers = detect_chiral_centers(&chiral);
        assert_eq!(centers.len(), 1);
        assert!(centers[0].1 == 'R' || centers[0].1 == 'S');
    }

    #[test]
    fn clean_large_spatial_grid_relaxes_steric_clashes() {
        let mut mol = Molecule::new(3, "Large Clash Cluster");
        for i in 0..64 {
            // Place 64 carbons in a crowded line (0.7 A spacing, below vdw clash cutoff)
            mol.add_atom(Atom::new(
                Element::C,
                [i as f64 * 0.7, (i % 3) as f64 * 0.1, 0.0],
            ));
        }
        let d0 = distance(mol.atoms[0].position, mol.atoms[1].position);
        clean_structure(&mut mol, 80);
        let d1 = distance(mol.atoms[0].position, mol.atoms[1].position);
        assert!(
            d1 > d0,
            "expected steric repulsion to separate clashing atoms: {d0} -> {d1}"
        );
    }
}
