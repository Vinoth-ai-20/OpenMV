//! MoleculeGroup container for multi-frame ensembles, QST2/QST3, scans, and trajectories.

use serde::{Deserialize, Serialize};

use crate::molecule::{AtomId, Molecule};

pub type MoleculeGroupId = u64;

/// Maps atom indices between frames (used by Connection Editor for QST2/QST3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtomCorrespondence {
    pub frame_a: usize,
    pub frame_b: usize,
    /// `mapping[i]` gives the atom index in `frame_b` corresponding to atom `i` in `frame_a`.
    pub mapping: Vec<AtomId>,
}

/// Ordered collection of molecular structures sharing workspace views and job context.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MoleculeGroup {
    pub id: MoleculeGroupId,
    pub name: String,
    pub frames: Vec<Molecule>,
    pub active_frame: usize,
    pub correspondence: Option<AtomCorrespondence>,
}

impl MoleculeGroup {
    #[must_use]
    pub fn new(id: MoleculeGroupId, name: impl Into<String>, initial: Molecule) -> Self {
        Self {
            id,
            name: name.into(),
            frames: vec![initial],
            active_frame: 0,
            correspondence: None,
        }
    }

    #[must_use]
    pub fn active(&self) -> Option<&Molecule> {
        self.frames.get(self.active_frame)
    }

    pub fn active_mut(&mut self) -> Option<&mut Molecule> {
        self.frames.get_mut(self.active_frame)
    }
}
