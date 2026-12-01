#![forbid(unsafe_code)]
//! GUI-independent molecular domain model for GaussView-OSS.

pub mod molecule;
pub mod group;
pub mod pbc;
pub mod selection;

pub use group::{AtomCorrespondence, MoleculeGroup, MoleculeGroupId};
pub use molecule::{
    Atom, AtomGroup, AtomId, AtomKind, Bond, BondId, BondOrder, BondStereo, ChargeModel,
    FreezeState, Molecule, MoleculeId, MoleculeMetadata, OniomLayer, PdbAtomInfo, RedundantAction,
    RedundantCoord, RedundantCoordKind, ZMatrixRow,
};
pub use pbc::{PbcDimension, UnitCell};
pub use selection::SelectionSet;
