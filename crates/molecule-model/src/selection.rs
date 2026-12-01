//! SelectionSet over atom indices with boolean set operations.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::molecule::AtomId;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SelectionSet {
    pub atoms: BTreeSet<AtomId>,
}

impl FromIterator<AtomId> for SelectionSet {
    fn from_iter<I: IntoIterator<Item = AtomId>>(iter: I) -> Self {
        Self {
            atoms: iter.into_iter().collect(),
        }
    }
}

impl SelectionSet {
    pub fn toggle(&mut self, id: AtomId) {
        if !self.atoms.remove(&id) {
            self.atoms.insert(id);
        }
    }

    pub fn clear(&mut self) {
        self.atoms.clear();
    }

    #[must_use]
    pub fn contains(&self, id: AtomId) -> bool {
        self.atoms.contains(&id)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.atoms.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.atoms.is_empty()
    }
}
