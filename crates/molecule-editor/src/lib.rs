//! Undo/Redo command engine and reversible molecular editing commands.

pub mod connection;

pub use connection::{
    ConnectionMismatch, auto_align_by_element_and_proximity, swap_atom_indices,
    verify_frame_correspondence,
};

use molecule_model::{Atom, AtomId, BondOrder, Molecule, MoleculeGroup};
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum EditError {
    #[error("no active molecule in group")]
    NoActiveMolecule,
    #[error("atom index {0} out of bounds")]
    InvalidAtom(AtomId),
    #[error("model error: {0}")]
    Model(#[from] molecule_model::molecule::ModelError),
}

pub trait EditCommand: Send + Sync {
    fn label(&self) -> &str;
    fn apply(&mut self, group: &mut MoleculeGroup) -> Result<(), EditError>;
    fn revert(&mut self, group: &mut MoleculeGroup) -> Result<(), EditError>;
}

/// Reversible Undo/Redo stack scoped to a `MoleculeGroup`.
#[derive(Default)]
pub struct UndoHistory {
    undo_stack: Vec<Box<dyn EditCommand>>,
    redo_stack: Vec<Box<dyn EditCommand>>,
    max_depth: usize,
}

impl UndoHistory {
    #[must_use]
    pub fn new(max_depth: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_depth: max_depth.max(1),
        }
    }

    pub fn execute(
        &mut self,
        mut cmd: Box<dyn EditCommand>,
        group: &mut MoleculeGroup,
    ) -> Result<(), EditError> {
        cmd.apply(group)?;
        self.redo_stack.clear();
        if self.undo_stack.len() >= self.max_depth {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cmd);
        Ok(())
    }

    pub fn undo(&mut self, group: &mut MoleculeGroup) -> Result<Option<String>, EditError> {
        let Some(mut cmd) = self.undo_stack.pop() else {
            return Ok(None);
        };
        let label = cmd.label().to_string();
        cmd.revert(group)?;
        self.redo_stack.push(cmd);
        Ok(Some(label))
    }

    pub fn redo(&mut self, group: &mut MoleculeGroup) -> Result<Option<String>, EditError> {
        let Some(mut cmd) = self.redo_stack.pop() else {
            return Ok(None);
        };
        let label = cmd.label().to_string();
        cmd.apply(group)?;
        self.undo_stack.push(cmd);
        Ok(Some(label))
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    #[must_use]
    pub fn undo_label(&self) -> Option<&str> {
        self.undo_stack.last().map(|c| c.label())
    }

    #[must_use]
    pub fn redo_label(&self) -> Option<&str> {
        self.redo_stack.last().map(|c| c.label())
    }
}

/// Appends an atom to the active molecule.
pub struct AddAtomCommand {
    pub atom: Atom,
    inserted_id: Option<AtomId>,
}

impl AddAtomCommand {
    #[must_use]
    pub fn new(atom: Atom) -> Self {
        Self {
            atom,
            inserted_id: None,
        }
    }
}

impl EditCommand for AddAtomCommand {
    fn label(&self) -> &str {
        "Add Atom"
    }

    fn apply(&mut self, group: &mut MoleculeGroup) -> Result<(), EditError> {
        let mol = group.active_mut().ok_or(EditError::NoActiveMolecule)?;
        let id = mol.add_atom(self.atom.clone());
        self.inserted_id = Some(id);
        Ok(())
    }

    fn revert(&mut self, group: &mut MoleculeGroup) -> Result<(), EditError> {
        let mol = group.active_mut().ok_or(EditError::NoActiveMolecule)?;
        if let Some(id) = self.inserted_id
            && id + 1 == mol.atoms.len()
        {
            mol.atoms.pop();
            mol.bonds.retain(|b| b.a != id && b.b != id);
        }
        Ok(())
    }
}

/// Updates atomic positions (e.g., after SmartSlide or fragment move).
pub struct MoveAtomsCommand {
    pub label_text: String,
    pub updates: Vec<(AtomId, [f64; 3], [f64; 3])>,
}

impl MoveAtomsCommand {
    #[must_use]
    pub fn new(label: impl Into<String>, updates: Vec<(AtomId, [f64; 3], [f64; 3])>) -> Self {
        Self {
            label_text: label.into(),
            updates,
        }
    }
}

impl EditCommand for MoveAtomsCommand {
    fn label(&self) -> &str {
        &self.label_text
    }

    fn apply(&mut self, group: &mut MoleculeGroup) -> Result<(), EditError> {
        let mol = group.active_mut().ok_or(EditError::NoActiveMolecule)?;
        for &(id, _, new_pos) in &self.updates {
            let atom = mol.atoms.get_mut(id).ok_or(EditError::InvalidAtom(id))?;
            atom.position = new_pos;
        }
        Ok(())
    }

    fn revert(&mut self, group: &mut MoleculeGroup) -> Result<(), EditError> {
        let mol = group.active_mut().ok_or(EditError::NoActiveMolecule)?;
        for &(id, old_pos, _) in &self.updates {
            let atom = mol.atoms.get_mut(id).ok_or(EditError::InvalidAtom(id))?;
            atom.position = old_pos;
        }
        Ok(())
    }
}

/// Replaces the active molecule snapshot (used for Rebond, Clean, or bulk edits).
pub struct ReplaceMoleculeCommand {
    pub label_text: String,
    pub previous: Option<Molecule>,
    pub next: Molecule,
}

impl ReplaceMoleculeCommand {
    #[must_use]
    pub fn new(label: impl Into<String>, next: Molecule) -> Self {
        Self {
            label_text: label.into(),
            previous: None,
            next,
        }
    }
}

impl EditCommand for ReplaceMoleculeCommand {
    fn label(&self) -> &str {
        &self.label_text
    }

    fn apply(&mut self, group: &mut MoleculeGroup) -> Result<(), EditError> {
        let mol = group.active_mut().ok_or(EditError::NoActiveMolecule)?;
        if self.previous.is_none() {
            self.previous = Some(mol.clone());
        }
        *mol = self.next.clone();
        Ok(())
    }

    fn revert(&mut self, group: &mut MoleculeGroup) -> Result<(), EditError> {
        let mol = group.active_mut().ok_or(EditError::NoActiveMolecule)?;
        if let Some(prev) = &self.previous {
            *mol = prev.clone();
        }
        Ok(())
    }
}

/// Sets or updates a bond order between two atoms.
pub struct SetBondCommand {
    pub a: AtomId,
    pub b: AtomId,
    pub new_order: Option<BondOrder>,
    previous_order: Option<BondOrder>,
}

impl SetBondCommand {
    #[must_use]
    pub fn new(a: AtomId, b: AtomId, new_order: Option<BondOrder>) -> Self {
        Self {
            a,
            b,
            new_order,
            previous_order: None,
        }
    }
}

impl EditCommand for SetBondCommand {
    fn label(&self) -> &str {
        if self.new_order.is_some() {
            "Set Bond"
        } else {
            "Remove Bond"
        }
    }

    fn apply(&mut self, group: &mut MoleculeGroup) -> Result<(), EditError> {
        let mol = group.active_mut().ok_or(EditError::NoActiveMolecule)?;
        let (lo, hi) = if self.a < self.b {
            (self.a, self.b)
        } else {
            (self.b, self.a)
        };
        self.previous_order = mol
            .bonds
            .iter()
            .find(|bond| (bond.a == lo && bond.b == hi) || (bond.a == hi && bond.b == lo))
            .map(|bond| bond.order);
        match self.new_order {
            Some(order) => {
                mol.add_bond(self.a, self.b, order)?;
            }
            None => {
                mol.remove_bond(self.a, self.b);
            }
        }
        Ok(())
    }

    fn revert(&mut self, group: &mut MoleculeGroup) -> Result<(), EditError> {
        let mol = group.active_mut().ok_or(EditError::NoActiveMolecule)?;
        match self.previous_order {
            Some(order) => {
                mol.add_bond(self.a, self.b, order)?;
            }
            None => {
                mol.remove_bond(self.a, self.b);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use molecule_core::Element;

    #[test]
    fn undo_redo_roundtrip() {
        let mut group = MoleculeGroup::new(1, "Test", Molecule::new(1, "Water"));
        let mut history = UndoHistory::new(64);
        history
            .execute(
                Box::new(AddAtomCommand::new(Atom::new(Element::O, [0.0, 0.0, 0.0]))),
                &mut group,
            )
            .unwrap();
        history
            .execute(
                Box::new(AddAtomCommand::new(Atom::new(Element::H, [0.96, 0.0, 0.0]))),
                &mut group,
            )
            .unwrap();
        assert_eq!(group.active().unwrap().atoms.len(), 2);

        history.undo(&mut group).unwrap();
        assert_eq!(group.active().unwrap().atoms.len(), 1);
        history.redo(&mut group).unwrap();
        assert_eq!(group.active().unwrap().atoms.len(), 2);
    }
}
