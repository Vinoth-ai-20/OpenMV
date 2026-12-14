//! Core Molecule, Atom, Bond, ONIOM, RedundantCoord, and Z-Matrix models.

use std::collections::BTreeMap;

use molecule_core::Element;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::pbc::UnitCell;
use crate::selection::SelectionSet;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ModelError {
    #[error("atom index {0} out of bounds (len={1})")]
    AtomIndexOutOfBounds(usize, usize),
    #[error("cannot create a self-bond on atom {0}")]
    SelfBond(usize),
    #[error("bond index {0} out of bounds (len={1})")]
    BondIndexOutOfBounds(usize, usize),
}

pub type MoleculeId = u64;
pub type AtomId = usize;
pub type BondId = usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AtomKind {
    Element(Element),
    Dummy,
    Ghost,
    TranslationVector,
}

impl AtomKind {
    #[must_use]
    pub fn element(self) -> Element {
        match self {
            Self::Element(el) => el,
            Self::Dummy | Self::Ghost | Self::TranslationVector => Element::DUMMY,
        }
    }

    #[must_use]
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Element(el) => el.symbol(),
            Self::Dummy => "X",
            Self::Ghost => "Bq",
            Self::TranslationVector => "Tv",
        }
    }

    #[must_use]
    pub fn is_virtual(self) -> bool {
        !matches!(self, Self::Element(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ChargeModel {
    Mulliken,
    Nbo,
    Apt,
    Esp,
    Hirshfeld,
    Cm5,
    User,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OniomLayer {
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FreezeState {
    #[default]
    Free,
    Frozen,
    CartesianFrozen,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PdbAtomInfo {
    pub serial: u32,
    pub atom_name: String,
    pub alt_loc: Option<char>,
    pub residue_name: String,
    pub chain_id: char,
    pub residue_seq: i32,
    pub insertion_code: Option<char>,
    pub occupancy: f32,
    pub b_factor: f32,
    pub is_hetatm: bool,
}

/// A single atom or virtual site (`X`, `Bq`, `Tv`) in Cartesian Angstrom coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Atom {
    pub kind: AtomKind,
    /// Cartesian coordinates in Angstroms.
    pub position: [f64; 3],
    pub isotope_mass: Option<f64>,
    pub formal_charge: i8,
    pub partial_charges: BTreeMap<ChargeModel, f64>,
    pub oniom_layer: Option<OniomLayer>,
    pub link_atom_host: Option<AtomId>,
    pub frozen: FreezeState,
    pub pdb_info: Option<PdbAtomInfo>,
    pub fragment_group: Option<u16>,
    pub label: Option<String>,
}

impl Atom {
    #[must_use]
    pub fn new(element: Element, position: [f64; 3]) -> Self {
        let kind = if element == Element::DUMMY {
            AtomKind::Dummy
        } else {
            AtomKind::Element(element)
        };
        Self {
            kind,
            position,
            isotope_mass: None,
            formal_charge: 0,
            partial_charges: BTreeMap::new(),
            oniom_layer: None,
            link_atom_host: None,
            frozen: FreezeState::Free,
            pdb_info: None,
            fragment_group: None,
            label: None,
        }
    }

    #[must_use]
    pub fn translation_vector(position: [f64; 3]) -> Self {
        Self {
            kind: AtomKind::TranslationVector,
            ..Self::new(Element::DUMMY, position)
        }
    }

    #[must_use]
    pub fn element(&self) -> Element {
        self.kind.element()
    }

    #[must_use]
    pub fn effective_mass(&self) -> f64 {
        self.isotope_mass
            .unwrap_or_else(|| self.element().standard_mass())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum BondOrder {
    Single,
    Double,
    Triple,
    Quadruple,
    Aromatic,
    Half,
    Dative,
    Custom(f32),
}

impl BondOrder {
    #[must_use]
    pub fn numeric(self) -> f32 {
        match self {
            Self::Single => 1.0,
            Self::Double => 2.0,
            Self::Triple => 3.0,
            Self::Quadruple => 4.0,
            Self::Aromatic => 1.5,
            Self::Half => 0.5,
            Self::Dative => 1.0,
            Self::Custom(v) => v,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BondStereo {
    #[default]
    None,
    Up,
    Down,
    Either,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bond {
    pub a: AtomId,
    pub b: AtomId,
    pub order: BondOrder,
    pub stereo: BondStereo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RedundantCoordKind {
    Bond,
    Angle,
    Dihedral,
    CartesianX,
    CartesianY,
    CartesianZ,
    CartesianAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum RedundantAction {
    Freeze,
    Kill,
    Add,
    Scan { steps: u32, step_size: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RedundantCoord {
    pub kind: RedundantCoordKind,
    pub atoms: Vec<AtomId>,
    pub action: RedundantAction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZMatrixRow {
    pub kind: AtomKind,
    pub ref_dist_atom: Option<AtomId>,
    pub dist_angstrom: Option<f64>,
    pub ref_angle_atom: Option<AtomId>,
    pub angle_deg: Option<f64>,
    pub ref_dihedral_atom: Option<AtomId>,
    pub dihedral_deg: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtomGroup {
    pub id: u16,
    pub name: String,
    pub charge: Option<i32>,
    pub multiplicity: Option<u16>,
    pub atoms: SelectionSet,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct MoleculeMetadata {
    pub source_path: Option<String>,
    pub source_format: Option<String>,
    pub comments: Vec<String>,
    pub preserved_extras: BTreeMap<String, String>,
    pub energy_hartree: Option<f64>,
}

/// Complete molecular system frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Molecule {
    pub id: MoleculeId,
    pub title: String,
    pub charge: i32,
    pub multiplicity: u16,
    pub atoms: Vec<Atom>,
    pub bonds: Vec<Bond>,
    pub unit_cell: Option<UnitCell>,
    pub redundant_coords: Vec<RedundantCoord>,
    pub atom_groups: Vec<AtomGroup>,
    pub selection: SelectionSet,
    pub named_selections: BTreeMap<String, SelectionSet>,
    pub metadata: MoleculeMetadata,
}

impl Molecule {
    #[must_use]
    pub fn new(id: MoleculeId, title: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            charge: 0,
            multiplicity: 1,
            atoms: Vec::new(),
            bonds: Vec::new(),
            unit_cell: None,
            redundant_coords: Vec::new(),
            atom_groups: Vec::new(),
            selection: SelectionSet::default(),
            named_selections: BTreeMap::new(),
            metadata: MoleculeMetadata::default(),
        }
    }

    pub fn add_atom(&mut self, atom: Atom) -> AtomId {
        let id = self.atoms.len();
        self.atoms.push(atom);
        id
    }

    pub fn add_bond(
        &mut self,
        a: AtomId,
        b: AtomId,
        order: BondOrder,
    ) -> Result<BondId, ModelError> {
        let n = self.atoms.len();
        if a >= n {
            return Err(ModelError::AtomIndexOutOfBounds(a, n));
        }
        if b >= n {
            return Err(ModelError::AtomIndexOutOfBounds(b, n));
        }
        if a == b {
            return Err(ModelError::SelfBond(a));
        }
        let (lo, hi) = if a < b { (a, b) } else { (b, a) };
        if let Some((idx, existing)) = self
            .bonds
            .iter_mut()
            .enumerate()
            .find(|(_, bond)| (bond.a == lo && bond.b == hi) || (bond.a == hi && bond.b == lo))
        {
            existing.order = order;
            return Ok(idx);
        }
        let id = self.bonds.len();
        self.bonds.push(Bond {
            a: lo,
            b: hi,
            order,
            stereo: BondStereo::None,
        });
        Ok(id)
    }

    pub fn remove_bond(&mut self, a: AtomId, b: AtomId) -> bool {
        let (lo, hi) = if a < b { (a, b) } else { (b, a) };
        if let Some(pos) = self
            .bonds
            .iter()
            .position(|bond| (bond.a == lo && bond.b == hi) || (bond.a == hi && bond.b == lo))
        {
            self.bonds.remove(pos);
            true
        } else {
            false
        }
    }

    #[must_use]
    pub fn neighbors(&self, atom: AtomId) -> Vec<AtomId> {
        self.bonds
            .iter()
            .filter_map(|bond| {
                if bond.a == atom {
                    Some(bond.b)
                } else if bond.b == atom {
                    Some(bond.a)
                } else {
                    None
                }
            })
            .collect()
    }

    #[must_use]
    pub fn centroid(&self) -> [f64; 3] {
        if self.atoms.is_empty() {
            return [0.0, 0.0, 0.0];
        }
        let mut sum = [0.0; 3];
        for atom in &self.atoms {
            sum[0] += atom.position[0];
            sum[1] += atom.position[1];
            sum[2] += atom.position[2];
        }
        let inv = 1.0 / self.atoms.len() as f64;
        [sum[0] * inv, sum[1] * inv, sum[2] * inv]
    }

    /// Computes total electron count from atomic numbers and molecular charge.
    #[must_use]
    pub fn electron_count(&self) -> i32 {
        let z_sum: i32 = self
            .atoms
            .iter()
            .map(|a| i32::from(a.element().atomic_number()))
            .sum();
        z_sum - self.charge
    }

    /// Verifies spin parity: `(electrons % 2) == ((multiplicity - 1) % 2)`.
    #[must_use]
    pub fn is_spin_multiplicity_valid(&self) -> bool {
        let e = self.electron_count();
        if e < 0 || self.multiplicity == 0 {
            return false;
        }
        (e % 2) == (i32::from(self.multiplicity - 1) % 2)
    }
}
