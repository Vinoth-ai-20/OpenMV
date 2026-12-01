#![forbid(unsafe_code)]
//! Core chemical element definitions, physical constants, and unit conversions.

pub mod element;
pub mod units;

pub use element::{Element, ElementData, ElementError};
pub use units::{
    ANGSTROM_TO_BOHR, BOHR_TO_ANGSTROM, HARTREE_TO_EV, HARTREE_TO_KCAL_MOL, HARTREE_TO_KJ_MOL,
    angstrom_to_bohr, bohr_to_angstrom, hartree_to_ev, hartree_to_kcal_mol, hartree_to_kj_mol,
};
