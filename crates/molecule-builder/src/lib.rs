//! Independent molecular fragment palettes, valence grafting, hydrogen addition, and positioning.

pub mod templates;

use glam::{DQuat, DVec3};
use molecule_core::Element;
use molecule_model::{Atom, AtomId, BondOrder, Molecule};
use thiserror::Error;

pub use templates::{FragmentCategory, FragmentTemplate, built_in_templates};

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum BuilderError {
    #[error("atom index {0} out of bounds")]
    InvalidAtom(AtomId),
    #[error("fragment '{0}' has no atoms")]
    EmptyFragment(String),
}

/// Inserts a standalone fragment translated so its centroid or attachment point sits at `center`.
pub fn place_fragment(
    mol: &mut Molecule,
    tpl: &FragmentTemplate,
    center: [f64; 3],
) -> Result<Vec<AtomId>, BuilderError> {
    if tpl.atoms.is_empty() {
        return Err(BuilderError::EmptyFragment(tpl.name.clone()));
    }
    let offset = DVec3::from_array(center);
    let mut mapped = Vec::with_capacity(tpl.atoms.len());
    for &(el, pos) in &tpl.atoms {
        let p = DVec3::from_array(pos) + offset;
        mapped.push(mol.add_atom(Atom::new(el, p.to_array())));
    }
    for &(a, b, order) in &tpl.bonds {
        let _ = mol.add_bond(mapped[a], mapped[b], order);
    }
    Ok(mapped)
}

/// Grafts `tpl` onto `target_atom`:
/// - If `target_atom` is a terminal atom with 1 neighbor `host` (e.g. a valence Hydrogen),
///   `target_atom` is replaced by `tpl.attach_atom` oriented along `host -> target_atom`.
/// - Otherwise `tpl` is bonded directly from `target_atom` to `tpl.attach_atom` along the
///   most open valence direction of `target_atom`.
pub fn graft_fragment(
    mol: &mut Molecule,
    target_atom: AtomId,
    tpl: &FragmentTemplate,
) -> Result<Vec<AtomId>, BuilderError> {
    if target_atom >= mol.atoms.len() {
        return Err(BuilderError::InvalidAtom(target_atom));
    }
    if tpl.atoms.is_empty() {
        return Err(BuilderError::EmptyFragment(tpl.name.clone()));
    }

    let neighbors = mol.neighbors(target_atom);
    let replace_terminal = neighbors.len() == 1 && mol.atoms[target_atom].element() == Element::H;

    let (host_idx, host_pos, target_dir) = if replace_terminal {
        let host = neighbors[0];
        let hp = DVec3::from_array(mol.atoms[host].position);
        let tp = DVec3::from_array(mol.atoms[target_atom].position);
        let dir = (tp - hp).normalize_or_zero();
        let dir = if dir.length_squared() < 1e-8 {
            DVec3::X
        } else {
            dir
        };
        (Some(host), hp, dir)
    } else {
        let hp = DVec3::from_array(mol.atoms[target_atom].position);
        let dir = open_valence_direction(mol, target_atom);
        (Some(target_atom), hp, dir)
    };

    let attach_idx = tpl.attach_atom.min(tpl.atoms.len() - 1);
    let attach_local = DVec3::from_array(tpl.atoms[attach_idx].1);
    let local_dir = tpl.attach_dir_hint();
    let rot = DQuat::from_rotation_arc(local_dir.normalize(), target_dir.normalize());

    let host_el = host_idx
        .map(|h| mol.atoms[h].element())
        .unwrap_or(Element::C);
    let attach_el = tpl.atoms[attach_idx].0;
    let bond_len = (host_el.covalent_radius() + attach_el.covalent_radius()).max(1.0);
    let world_attach = host_pos + target_dir * bond_len;

    let mut mapped = Vec::with_capacity(tpl.atoms.len());
    for (i, &(el, pos)) in tpl.atoms.iter().enumerate() {
        let rel = DVec3::from_array(pos) - attach_local;
        let world = world_attach + rot * rel;
        if replace_terminal && i == attach_idx {
            // Reuse target_atom slot in-place to avoid invalidating existing indices.
            mol.atoms[target_atom] = Atom::new(el, world.to_array());
            mapped.push(target_atom);
        } else {
            mapped.push(mol.add_atom(Atom::new(el, world.to_array())));
        }
    }

    for &(a, b, order) in &tpl.bonds {
        let _ = mol.add_bond(mapped[a], mapped[b], order);
    }
    if !replace_terminal && let Some(host) = host_idx {
        let _ = mol.add_bond(host, mapped[attach_idx], BondOrder::Single);
    }

    Ok(mapped)
}

/// Adds explicit hydrogens to satisfy typical valences for heavy atoms.
pub fn add_valence_hydrogens(mol: &mut Molecule) -> usize {
    let orig_len = mol.atoms.len();
    let mut added = 0usize;

    for i in 0..orig_len {
        let atom = &mol.atoms[i];
        if atom.kind.is_virtual() {
            continue;
        }
        let target_val = f32::from(atom.element().data().typical_valence);
        if target_val <= 0.0 {
            continue;
        }
        let used_val: f32 = mol
            .bonds
            .iter()
            .filter(|b| b.a == i || b.b == i)
            .map(|b| b.order.numeric())
            .sum();
        let formal = f32::from(atom.formal_charge);
        let missing = (target_val + formal - used_val).round() as i32;
        if missing <= 0 {
            continue;
        }
        let bond_len = (atom.element().covalent_radius() + Element::H.covalent_radius()).max(0.95);
        for _ in 0..missing {
            let dir = open_valence_direction(mol, i);
            let pos = DVec3::from_array(mol.atoms[i].position) + dir * bond_len;
            let h_id = mol.add_atom(Atom::new(Element::H, pos.to_array()));
            let _ = mol.add_bond(i, h_id, BondOrder::Single);
            added += 1;
        }
    }
    added
}

/// Computes an open 3D unit vector pointing away from existing neighbors of `atom_idx`.
#[must_use]
pub fn open_valence_direction(mol: &Molecule, atom_idx: AtomId) -> DVec3 {
    let center = DVec3::from_array(mol.atoms[atom_idx].position);
    let nbrs = mol.neighbors(atom_idx);
    if nbrs.is_empty() {
        return DVec3::X;
    }
    let mut dirs: Vec<DVec3> = nbrs
        .iter()
        .map(|&n| (DVec3::from_array(mol.atoms[n].position) - center).normalize_or_zero())
        .filter(|d| d.length_squared() > 1e-8)
        .collect();
    if dirs.is_empty() {
        return DVec3::X;
    }
    if dirs.len() == 1 {
        let d = dirs[0];
        let ref_v = if d.x.abs() < 0.8 { DVec3::X } else { DVec3::Y };
        let perp = d.cross(ref_v).normalize();
        // ~109.5° tetrahedral tilt away from existing bond
        let cos_t = -1.0_f64 / 3.0_f64;
        let sin_t = (1.0 - cos_t * cos_t).sqrt();
        return (d * cos_t + perp * sin_t).normalize();
    }
    if dirs.len() == 2 {
        let bisector = -(dirs[0] + dirs[1]);
        if bisector.length_squared() > 1e-6 {
            let plane_n = dirs[0].cross(dirs[1]).normalize_or_zero();
            // Tilt slightly out of plane for sp3, or stay in plane if linear
            return (bisector.normalize() * 0.82 + plane_n * 0.57).normalize();
        }
    }
    let sum: DVec3 = dirs.drain(..).sum();
    let neg = -sum;
    if neg.length_squared() > 1e-6 {
        neg.normalize()
    } else {
        DVec3::Z
    }
}

/// Places a dummy atom (`X`) at the geometric centroid of `selection` (or all atoms if empty).
pub fn place_centroid_dummy(mol: &mut Molecule, selection: &[AtomId]) -> AtomId {
    let indices: Vec<usize> = if selection.is_empty() {
        (0..mol.atoms.len()).collect()
    } else {
        selection
            .iter()
            .copied()
            .filter(|&i| i < mol.atoms.len())
            .collect()
    };
    let mut sum = [0.0; 3];
    if !indices.is_empty() {
        for &i in &indices {
            sum[0] += mol.atoms[i].position[0];
            sum[1] += mol.atoms[i].position[1];
            sum[2] += mol.atoms[i].position[2];
        }
        let inv = 1.0 / indices.len() as f64;
        sum = [sum[0] * inv, sum[1] * inv, sum[2] * inv];
    }
    mol.add_atom(Atom::new(Element::DUMMY, sum))
}

/// Inverts coordinates across the centroid (`r -> 2*c - r`, chiral/spatial inversion).
pub fn invert_atoms(mol: &mut Molecule, selection: &[AtomId]) {
    let indices: Vec<usize> = if selection.is_empty() {
        (0..mol.atoms.len()).collect()
    } else {
        selection
            .iter()
            .copied()
            .filter(|&i| i < mol.atoms.len())
            .collect()
    };
    if indices.is_empty() {
        return;
    }
    let mut c = [0.0; 3];
    for &i in &indices {
        c[0] += mol.atoms[i].position[0];
        c[1] += mol.atoms[i].position[1];
        c[2] += mol.atoms[i].position[2];
    }
    let inv = 1.0 / indices.len() as f64;
    c = [c[0] * inv, c[1] * inv, c[2] * inv];
    for &i in &indices {
        let p = &mut mol.atoms[i].position;
        p[0] = 2.0 * c[0] - p[0];
        p[1] = 2.0 * c[1] - p[1];
        p[2] = 2.0 * c[2] - p[2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graft_phenyl_and_saturate_hydrogens() {
        let templates = built_in_templates();
        let methane = templates.iter().find(|t| t.id == "c_tet").unwrap();
        let phenyl = templates.iter().find(|t| t.id == "r_phenyl").unwrap();

        let mut mol = Molecule::new(1, "Toluene");
        let ids = place_fragment(&mut mol, methane, [0.0, 0.0, 0.0]).unwrap();
        // Graft phenyl onto first H atom (index 1)
        let h_target = ids[1];
        graft_fragment(&mut mol, h_target, phenyl).unwrap();
        assert!(mol.atoms.len() >= 15);
        assert!(mol.bonds.len() >= 15);
    }

    #[test]
    fn add_valence_fills_carbon() {
        let mut mol = Molecule::new(1, "Ethane");
        let c1 = mol.add_atom(Atom::new(Element::C, [0.0, 0.0, 0.0]));
        let c2 = mol.add_atom(Atom::new(Element::C, [1.54, 0.0, 0.0]));
        mol.add_bond(c1, c2, BondOrder::Single).unwrap();
        let added = add_valence_hydrogens(&mut mol);
        assert_eq!(added, 6);
        assert_eq!(mol.atoms.len(), 8);
    }

    #[test]
    fn biological_nucleobase_templates_have_accurate_stoichiometry() {
        let templates = built_in_templates();
        let count_el = |id: &str, el: Element| {
            let tpl = templates.iter().find(|t| t.id == id).unwrap();
            tpl.atoms.iter().filter(|(e, _)| *e == el).count()
        };
        let total_atoms = |id: &str| templates.iter().find(|t| t.id == id).unwrap().atoms.len();
        let total_bonds = |id: &str| templates.iter().find(|t| t.id == id).unwrap().bonds.len();

        // Adenine: C5 H5 N5 (15 atoms, bicyclic purine = 16 bonds)
        assert_eq!(total_atoms("bio_da"), 15);
        assert_eq!(count_el("bio_da", Element::C), 5);
        assert_eq!(count_el("bio_da", Element::N), 5);
        assert_eq!(count_el("bio_da", Element::H), 5);
        assert_eq!(total_bonds("bio_da"), 16);

        // Guanine: C5 H5 N5 O (16 atoms, bicyclic purine = 17 bonds)
        assert_eq!(total_atoms("bio_dg"), 16);
        assert_eq!(count_el("bio_dg", Element::C), 5);
        assert_eq!(count_el("bio_dg", Element::N), 5);
        assert_eq!(count_el("bio_dg", Element::O), 1);
        assert_eq!(count_el("bio_dg", Element::H), 5);
        assert_eq!(total_bonds("bio_dg"), 17);

        // Cytosine: C4 H5 N3 O (13 atoms, 13 bonds)
        assert_eq!(total_atoms("bio_dc"), 13);
        assert_eq!(count_el("bio_dc", Element::C), 4);
        assert_eq!(count_el("bio_dc", Element::N), 3);
        assert_eq!(count_el("bio_dc", Element::O), 1);
        assert_eq!(count_el("bio_dc", Element::H), 5);
        assert_eq!(total_bonds("bio_dc"), 13);

        // Thymine: C5 H6 N2 O2 (15 atoms, 15 bonds)
        assert_eq!(total_atoms("bio_dt"), 15);
        assert_eq!(count_el("bio_dt", Element::C), 5);
        assert_eq!(count_el("bio_dt", Element::N), 2);
        assert_eq!(count_el("bio_dt", Element::O), 2);
        assert_eq!(count_el("bio_dt", Element::H), 6);
        assert_eq!(total_bonds("bio_dt"), 15);

        // Uracil: C4 H4 N2 O2 (12 atoms, 12 bonds)
        assert_eq!(total_atoms("bio_ru"), 12);
        assert_eq!(count_el("bio_ru", Element::C), 4);
        assert_eq!(count_el("bio_ru", Element::N), 2);
        assert_eq!(count_el("bio_ru", Element::O), 2);
        assert_eq!(count_el("bio_ru", Element::H), 4);
        assert_eq!(total_bonds("bio_ru"), 12);
    }
}
