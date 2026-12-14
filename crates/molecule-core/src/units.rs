//! CODATA physical constants and unit conversions for computational chemistry.

/// CODATA 2018/2022 Bohr radius in Angstroms.
pub const BOHR_TO_ANGSTROM: f64 = 0.529_177_210_903;
pub const ANGSTROM_TO_BOHR: f64 = 1.0 / BOHR_TO_ANGSTROM;

/// Energy conversions from Hartree (a.u.).
pub const HARTREE_TO_EV: f64 = 27.211_386_245_988;
pub const HARTREE_TO_KCAL_MOL: f64 = 627.509_474_063_1;
pub const HARTREE_TO_KJ_MOL: f64 = 2_625.499_639_479_9;

#[inline]
#[must_use]
pub fn bohr_to_angstrom(bohr: f64) -> f64 {
    bohr * BOHR_TO_ANGSTROM
}

#[inline]
#[must_use]
pub fn angstrom_to_bohr(angstrom: f64) -> f64 {
    angstrom * ANGSTROM_TO_BOHR
}

#[inline]
#[must_use]
pub fn hartree_to_ev(ha: f64) -> f64 {
    ha * HARTREE_TO_EV
}

#[inline]
#[must_use]
pub fn hartree_to_kcal_mol(ha: f64) -> f64 {
    ha * HARTREE_TO_KCAL_MOL
}

#[inline]
#[must_use]
pub fn hartree_to_kj_mol(ha: f64) -> f64 {
    ha * HARTREE_TO_KJ_MOL
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bohr_angstrom_roundtrip() {
        let a = 1.54;
        let b = angstrom_to_bohr(a);
        assert!((bohr_to_angstrom(b) - a).abs() < 1e-12);
    }
}
