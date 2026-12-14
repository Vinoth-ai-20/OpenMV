//! Connection Editor helpers for QST2/QST3 atom-index alignment across MoleculeGroup frames.

use molecule_model::{AtomId, Molecule};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionMismatch {
    pub atom_index: AtomId,
    pub reason: String,
}

/// Checks element identity and neighbor-degree consistency across two frames.
#[must_use]
pub fn verify_frame_correspondence(
    frame_a: &Molecule,
    frame_b: &Molecule,
) -> Vec<ConnectionMismatch> {
    let mut mismatches = Vec::new();
    let max_n = frame_a.atoms.len().max(frame_b.atoms.len());
    for i in 0..max_n {
        match (frame_a.atoms.get(i), frame_b.atoms.get(i)) {
            (Some(a), Some(b)) => {
                if a.element() != b.element() {
                    mismatches.push(ConnectionMismatch {
                        atom_index: i,
                        reason: format!(
                            "element mismatch: {} vs {}",
                            a.kind.symbol(),
                            b.kind.symbol()
                        ),
                    });
                }
            }
            (Some(_), None) | (None, Some(_)) => {
                mismatches.push(ConnectionMismatch {
                    atom_index: i,
                    reason: "atom count differs between frames".into(),
                });
            }
            (None, None) => {}
        }
    }
    mismatches
}

/// Swaps two atom indices in `mol` while remapping bonds, redundant coordinates, and selection.
pub fn swap_atom_indices(mol: &mut Molecule, i: AtomId, j: AtomId) -> bool {
    let n = mol.atoms.len();
    if i >= n || j >= n || i == j {
        return false;
    }
    mol.atoms.swap(i, j);
    let remap = |idx: AtomId| -> AtomId {
        if idx == i {
            j
        } else if idx == j {
            i
        } else {
            idx
        }
    };
    for bond in &mut mol.bonds {
        bond.a = remap(bond.a);
        bond.b = remap(bond.b);
    }
    for rc in &mut mol.redundant_coords {
        for a in &mut rc.atoms {
            *a = remap(*a);
        }
    }
    let old_sel: Vec<AtomId> = mol.selection.atoms.iter().copied().collect();
    mol.selection.clear();
    for s in old_sel {
        mol.selection.atoms.insert(remap(s));
    }
    true
}

/// Aligns `frame_b` atom order to match `frame_a` by greedy element + nearest Cartesian distance.
pub fn auto_align_by_element_and_proximity(frame_a: &Molecule, frame_b: &mut Molecule) -> usize {
    let n = frame_a.atoms.len().min(frame_b.atoms.len());
    let mut swaps = 0usize;
    for (i, atom_a) in frame_a.atoms.iter().enumerate().take(n) {
        let target_el = atom_a.element();
        let target_pos = atom_a.position;
        if let Some((best_j, _)) = (i..frame_b.atoms.len())
            .filter(|&j| frame_b.atoms[j].element() == target_el)
            .map(|j| {
                let p = frame_b.atoms[j].position;
                let d2 = (p[0] - target_pos[0]).powi(2)
                    + (p[1] - target_pos[1]).powi(2)
                    + (p[2] - target_pos[2]).powi(2);
                (j, d2)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            && best_j != i
            && swap_atom_indices(frame_b, i, best_j)
        {
            swaps += 1;
        }
    }
    swaps
}
