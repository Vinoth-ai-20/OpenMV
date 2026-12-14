//! Selection query filters (by element, PDB residue/chain, ONIOM layer, fragment, or distance sphere).

use std::collections::{BTreeSet, VecDeque};

use molecular_geometry::distance;
use molecule_core::Element;
use molecule_model::{AtomId, FreezeState, Molecule, OniomLayer};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SelectionFilter {
    All,
    Invert,
    ByElement(Element),
    ByPdbChain(char),
    ByPdbResidueName(String),
    ByOniomLayer(OniomLayer),
    ByFragmentGroup(u16),
    FrozenOnly,
    ConnectedFragment(AtomId),
    WithinRadius {
        seeds: Vec<AtomId>,
        radius_angstrom: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionMode {
    Replace,
    Add,
    Subtract,
    Intersect,
}

#[must_use]
pub fn evaluate_filter(mol: &Molecule, filter: &SelectionFilter) -> BTreeSet<AtomId> {
    let mut hits = BTreeSet::new();
    match filter {
        SelectionFilter::All => hits.extend(0..mol.atoms.len()),
        SelectionFilter::Invert => {
            for i in 0..mol.atoms.len() {
                if !mol.selection.contains(i) {
                    hits.insert(i);
                }
            }
        }
        SelectionFilter::ByElement(el) => {
            for (i, a) in mol.atoms.iter().enumerate() {
                if a.element() == *el {
                    hits.insert(i);
                }
            }
        }
        SelectionFilter::ByPdbChain(chain) => {
            for (i, a) in mol.atoms.iter().enumerate() {
                if a.pdb_info.as_ref().is_some_and(|p| p.chain_id == *chain) {
                    hits.insert(i);
                }
            }
        }
        SelectionFilter::ByPdbResidueName(res) => {
            for (i, a) in mol.atoms.iter().enumerate() {
                if a.pdb_info
                    .as_ref()
                    .is_some_and(|p| p.residue_name.eq_ignore_ascii_case(res))
                {
                    hits.insert(i);
                }
            }
        }
        SelectionFilter::ByOniomLayer(layer) => {
            for (i, a) in mol.atoms.iter().enumerate() {
                if a.oniom_layer == Some(*layer) {
                    hits.insert(i);
                }
            }
        }
        SelectionFilter::ByFragmentGroup(fg) => {
            for (i, a) in mol.atoms.iter().enumerate() {
                if a.fragment_group == Some(*fg) {
                    hits.insert(i);
                }
            }
        }
        SelectionFilter::FrozenOnly => {
            for (i, a) in mol.atoms.iter().enumerate() {
                if a.frozen != FreezeState::Free {
                    hits.insert(i);
                }
            }
        }
        SelectionFilter::ConnectedFragment(seed) => {
            if *seed < mol.atoms.len() {
                let mut q = VecDeque::new();
                hits.insert(*seed);
                q.push_back(*seed);
                while let Some(cur) = q.pop_front() {
                    for n in mol.neighbors(cur) {
                        if hits.insert(n) {
                            q.push_back(n);
                        }
                    }
                }
            }
        }
        SelectionFilter::WithinRadius {
            seeds,
            radius_angstrom,
        } => {
            for (i, a) in mol.atoms.iter().enumerate() {
                if seeds.iter().any(|&s| {
                    mol.atoms
                        .get(s)
                        .is_some_and(|sa| distance(a.position, sa.position) <= *radius_angstrom)
                }) {
                    hits.insert(i);
                }
            }
        }
    }
    hits
}

pub fn apply_filter(mol: &mut Molecule, filter: &SelectionFilter, mode: SelectionMode) -> usize {
    let hits = evaluate_filter(mol, filter);
    match mode {
        SelectionMode::Replace => mol.selection.atoms = hits,
        SelectionMode::Add => mol.selection.atoms.extend(hits),
        SelectionMode::Subtract => {
            for id in hits {
                mol.selection.atoms.remove(&id);
            }
        }
        SelectionMode::Intersect => {
            mol.selection.atoms.retain(|id| hits.contains(id));
        }
    }
    mol.selection.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use molecule_model::{Atom, BondOrder};

    #[test]
    fn selection_by_element_and_connected_component() {
        let mut mol = Molecule::new(1, "Mix");
        mol.add_atom(Atom::new(Element::O, [0.0, 0.0, 0.0]));
        mol.add_atom(Atom::new(Element::H, [0.96, 0.0, 0.0]));
        mol.add_atom(Atom::new(Element::C, [5.0, 0.0, 0.0]));
        mol.add_bond(0, 1, BondOrder::Single).unwrap();

        assert_eq!(
            apply_filter(
                &mut mol,
                &SelectionFilter::ConnectedFragment(0),
                SelectionMode::Replace
            ),
            2
        );
        assert_eq!(
            apply_filter(
                &mut mol,
                &SelectionFilter::ByElement(Element::C),
                SelectionMode::Add
            ),
            3
        );
    }
}
