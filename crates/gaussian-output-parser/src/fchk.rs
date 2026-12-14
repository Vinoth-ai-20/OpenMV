//! Gaussian formatted checkpoint (`.fchk` / `.fch`) parser.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use molecular_geometry::rebond;
use molecule_core::{Element, bohr_to_angstrom};
use molecule_model::{Atom, ChargeModel, Molecule};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FchkError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("malformed .fchk file: {0}")]
    Malformed(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FchkData {
    pub title: String,
    pub job_line: String,
    pub charge: i32,
    pub multiplicity: u16,
    pub num_electrons: usize,
    pub num_alpha: usize,
    pub num_beta: usize,
    pub num_basis_functions: usize,
    pub num_independent_functions: usize,
    pub atomic_numbers: Vec<u8>,
    pub coordinates_angstrom: Vec<[f64; 3]>,
    pub alpha_orbital_energies_ha: Vec<f64>,
    pub beta_orbital_energies_ha: Vec<f64>,
    pub alpha_mo_coefficients: Vec<f64>,
    pub beta_mo_coefficients: Vec<f64>,
    pub mulliken_charges: Vec<f64>,
    pub dipole_moment_au: Option<[f64; 3]>,
    pub scf_energy_ha: Option<f64>,
    pub total_energy_ha: Option<f64>,
    pub real_atomic_weights: Vec<f64>,
    pub cartesian_force_constants: Vec<f64>,
    pub vib_frequencies_cm1: Vec<f64>,
    pub vib_modes: Vec<f64>,
    #[serde(default)]
    pub pure_d_shells: bool,
    #[serde(default)]
    pub pure_f_shells: bool,
    #[serde(default)]
    pub shell_types: Vec<i32>,
    #[serde(default)]
    pub primitives_per_shell: Vec<usize>,
    #[serde(default)]
    pub shell_to_atom: Vec<usize>,
    #[serde(default)]
    pub primitive_exponents: Vec<f64>,
    #[serde(default)]
    pub contraction_coeffs: Vec<f64>,
    #[serde(default)]
    pub sp_contraction_coeffs: Vec<f64>,
    #[serde(default)]
    pub shell_coords_bohr: Vec<[f64; 3]>,
    #[serde(default)]
    pub nuclear_charges: Vec<f64>,
    #[serde(default)]
    pub total_scf_density: Vec<f64>,
    #[serde(default)]
    pub spin_scf_density: Vec<f64>,
}

impl FchkData {
    /// Materializes a `Molecule` with coordinates, Mulliken charges, and covalent bonds.
    #[must_use]
    pub fn to_molecule(&self, id: u64) -> Molecule {
        let mut mol = Molecule::new(id, self.title.clone());
        mol.charge = self.charge;
        mol.multiplicity = self.multiplicity;
        mol.metadata.source_format = Some("fchk".into());
        mol.metadata.energy_hartree = self.total_energy_ha.or(self.scf_energy_ha);

        for (i, (&z, &pos)) in self
            .atomic_numbers
            .iter()
            .zip(self.coordinates_angstrom.iter())
            .enumerate()
        {
            let el = Element::from_atomic_number(z).unwrap_or(Element::DUMMY);
            let mut atom = Atom::new(el, pos);
            if let Some(&q) = self.mulliken_charges.get(i) {
                atom.partial_charges.insert(ChargeModel::Mulliken, q);
            }
            mol.add_atom(atom);
        }
        rebond(&mut mol, 0.45);
        mol
    }
}

pub fn parse_fchk_file(path: &Path) -> Result<FchkData, FchkError> {
    let file = File::open(path)?;
    parse_fchk(BufReader::new(file))
}

pub fn parse_fchk<R: BufRead>(mut reader: R) -> Result<FchkData, FchkError> {
    let mut line = String::with_capacity(256);
    line.clear();
    if reader.read_line(&mut line)? == 0 {
        return Err(FchkError::Malformed("missing line 1 title".into()));
    }
    let title = line.trim().to_string();

    line.clear();
    if reader.read_line(&mut line)? == 0 {
        return Err(FchkError::Malformed("missing line 2 job summary".into()));
    }
    let job_line = line.trim().to_string();

    let mut data = FchkData {
        title,
        job_line,
        charge: 0,
        multiplicity: 1,
        num_electrons: 0,
        num_alpha: 0,
        num_beta: 0,
        num_basis_functions: 0,
        num_independent_functions: 0,
        atomic_numbers: Vec::new(),
        coordinates_angstrom: Vec::new(),
        alpha_orbital_energies_ha: Vec::new(),
        beta_orbital_energies_ha: Vec::new(),
        alpha_mo_coefficients: Vec::new(),
        beta_mo_coefficients: Vec::new(),
        mulliken_charges: Vec::new(),
        dipole_moment_au: None,
        scf_energy_ha: None,
        total_energy_ha: None,
        real_atomic_weights: Vec::new(),
        cartesian_force_constants: Vec::new(),
        vib_frequencies_cm1: Vec::new(),
        vib_modes: Vec::new(),
        pure_d_shells: false,
        pure_f_shells: false,
        shell_types: Vec::new(),
        primitives_per_shell: Vec::new(),
        shell_to_atom: Vec::new(),
        primitive_exponents: Vec::new(),
        contraction_coeffs: Vec::new(),
        sp_contraction_coeffs: Vec::new(),
        shell_coords_bohr: Vec::new(),
        nuclear_charges: Vec::new(),
        total_scf_density: Vec::new(),
        spin_scf_density: Vec::new(),
    };

    enum ArrayTarget {
        AtomicNumbers,
        NuclearCharges,
        Coordinates,
        RealAtomicWeights,
        AlphaOrbEnergies,
        BetaOrbEnergies,
        AlphaMoCoeffs,
        BetaMoCoeffs,
        MullikenCharges,
        Dipole,
        CartesianForceConstants,
        VibE2,
        VibModes,
        ShellTypes,
        PrimitivesPerShell,
        ShellToAtom,
        PrimitiveExponents,
        ContractionCoeffs,
        SpContractionCoeffs,
        ShellCoords,
        TotalScfDensity,
        SpinScfDensity,
        Skip,
    }

    struct ActiveFchkArray {
        target: ArrayTarget,
        is_real: bool,
        expected: usize,
        reals: Vec<f64>,
        ints: Vec<i64>,
    }
    let mut active_array: Option<ActiveFchkArray> = None;

    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        if let Some(ref mut active) = active_array {
            for tok in line.split_whitespace() {
                if active.is_real {
                    if let Some(v) = parse_fortran_f64(tok) {
                        active.reals.push(v);
                    }
                } else if let Ok(v) = tok.parse::<i64>() {
                    active.ints.push(v);
                }
            }
            let current_len = if active.is_real {
                active.reals.len()
            } else {
                active.ints.len()
            };
            if current_len >= active.expected {
                let finished = active_array.take().unwrap();
                match finished.target {
                    ArrayTarget::AtomicNumbers => {
                        data.atomic_numbers = finished
                            .ints
                            .into_iter()
                            .map(|v| v.clamp(0, 118) as u8)
                            .collect();
                    }
                    ArrayTarget::NuclearCharges => data.nuclear_charges = finished.reals,
                    ArrayTarget::Coordinates => {
                        data.coordinates_angstrom = finished
                            .reals
                            .as_chunks::<3>()
                            .0
                            .iter()
                            .map(|c| {
                                [
                                    bohr_to_angstrom(c[0]),
                                    bohr_to_angstrom(c[1]),
                                    bohr_to_angstrom(c[2]),
                                ]
                            })
                            .collect();
                    }
                    ArrayTarget::AlphaOrbEnergies => {
                        data.alpha_orbital_energies_ha = finished.reals
                    }
                    ArrayTarget::BetaOrbEnergies => data.beta_orbital_energies_ha = finished.reals,
                    ArrayTarget::AlphaMoCoeffs => data.alpha_mo_coefficients = finished.reals,
                    ArrayTarget::BetaMoCoeffs => data.beta_mo_coefficients = finished.reals,
                    ArrayTarget::MullikenCharges => data.mulliken_charges = finished.reals,
                    ArrayTarget::RealAtomicWeights => data.real_atomic_weights = finished.reals,
                    ArrayTarget::CartesianForceConstants => {
                        data.cartesian_force_constants = finished.reals
                    }
                    ArrayTarget::Dipole if finished.reals.len() >= 3 => {
                        data.dipole_moment_au =
                            Some([finished.reals[0], finished.reals[1], finished.reals[2]]);
                    }
                    ArrayTarget::VibE2 => {
                        // First N_modes entries of Vib-E2 are harmonic frequencies (cm^-1).
                        data.vib_frequencies_cm1 = finished.reals;
                    }
                    ArrayTarget::VibModes => data.vib_modes = finished.reals,
                    ArrayTarget::ShellTypes => {
                        data.shell_types = finished.ints.into_iter().map(|v| v as i32).collect();
                    }
                    ArrayTarget::PrimitivesPerShell => {
                        data.primitives_per_shell = finished
                            .ints
                            .into_iter()
                            .map(|v| v.max(0) as usize)
                            .collect();
                    }
                    ArrayTarget::ShellToAtom => {
                        data.shell_to_atom = finished
                            .ints
                            .into_iter()
                            .map(|v| v.max(0) as usize)
                            .collect();
                    }
                    ArrayTarget::PrimitiveExponents => data.primitive_exponents = finished.reals,
                    ArrayTarget::ContractionCoeffs => data.contraction_coeffs = finished.reals,
                    ArrayTarget::SpContractionCoeffs => data.sp_contraction_coeffs = finished.reals,
                    ArrayTarget::ShellCoords => {
                        data.shell_coords_bohr = finished.reals.as_chunks::<3>().0.to_vec();
                    }
                    ArrayTarget::TotalScfDensity => data.total_scf_density = finished.reals,
                    ArrayTarget::SpinScfDensity => data.spin_scf_density = finished.reals,
                    ArrayTarget::Dipole | ArrayTarget::Skip => {}
                }
            }
            continue;
        }

        // Gaussian .fchk header lines have a 40-char label, type ('I' or 'R' at col 43), optional 'N='.
        if line.len() < 45 {
            continue;
        }
        let label = line.get(0..40).unwrap_or("").trim();
        let rest = line.get(40..).unwrap_or("").trim();
        let mut toks = rest.split_whitespace();
        let (Some(kind), Some(t1)) = (toks.next(), toks.next()) else {
            continue;
        };
        if t1 == "N=" {
            let count: usize = toks.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let is_real = kind == "R";
            let target = match label {
                "Atomic numbers" => ArrayTarget::AtomicNumbers,
                "Nuclear charges" => ArrayTarget::NuclearCharges,
                "Current cartesian coordinates" => ArrayTarget::Coordinates,
                "Real atomic weights" => ArrayTarget::RealAtomicWeights,
                "Alpha Orbital Energies" => ArrayTarget::AlphaOrbEnergies,
                "Beta Orbital Energies" => ArrayTarget::BetaOrbEnergies,
                "Alpha MO coefficients" => ArrayTarget::AlphaMoCoeffs,
                "Beta MO coefficients" => ArrayTarget::BetaMoCoeffs,
                "Mulliken Charges" => ArrayTarget::MullikenCharges,
                "Dipole Moment" => ArrayTarget::Dipole,
                "Cartesian Force Constants" => ArrayTarget::CartesianForceConstants,
                "Vib-E2" => ArrayTarget::VibE2,
                "Vib-Modes" => ArrayTarget::VibModes,
                "Shell types" => ArrayTarget::ShellTypes,
                "Number of primitives per shell" => ArrayTarget::PrimitivesPerShell,
                "Shell to atom map" => ArrayTarget::ShellToAtom,
                "Primitive exponents" => ArrayTarget::PrimitiveExponents,
                "Contraction coefficients" => ArrayTarget::ContractionCoeffs,
                "P(S=P) Contraction coefficients" => ArrayTarget::SpContractionCoeffs,
                "Coordinates of each shell" => ArrayTarget::ShellCoords,
                "Total SCF Density" => ArrayTarget::TotalScfDensity,
                "Spin SCF Density" => ArrayTarget::SpinScfDensity,
                _ => ArrayTarget::Skip,
            };
            if count > 0 {
                let prealloc = count.min(1_048_576);
                active_array = Some(ActiveFchkArray {
                    target,
                    is_real,
                    expected: count,
                    reals: if is_real {
                        Vec::with_capacity(prealloc)
                    } else {
                        Vec::new()
                    },
                    ints: if !is_real {
                        Vec::with_capacity(prealloc)
                    } else {
                        Vec::new()
                    },
                });
            }
        } else {
            match (label, kind) {
                ("Charge", "I") => data.charge = t1.parse().unwrap_or(0),
                ("Multiplicity", "I") => data.multiplicity = t1.parse().unwrap_or(1),
                ("Number of electrons", "I") => data.num_electrons = t1.parse().unwrap_or(0),
                ("Number of alpha electrons", "I") => data.num_alpha = t1.parse().unwrap_or(0),
                ("Number of beta electrons", "I") => data.num_beta = t1.parse().unwrap_or(0),
                ("Number of basis functions", "I") => {
                    data.num_basis_functions = t1.parse().unwrap_or(0)
                }
                ("Number of independent functions", "I") => {
                    data.num_independent_functions = t1.parse().unwrap_or(0)
                }
                ("Pure/Cartesian d shells", "I") => {
                    data.pure_d_shells = t1.parse::<i64>().unwrap_or(0) == 1
                }
                ("Pure/Cartesian f shells", "I") => {
                    data.pure_f_shells = t1.parse::<i64>().unwrap_or(0) == 1
                }
                ("SCF Energy", "R") => data.scf_energy_ha = parse_fortran_f64(t1),
                ("Total Energy", "R") => data.total_energy_ha = parse_fortran_f64(t1),
                _ => {}
            }
        }
    }

    Ok(data)
}

#[inline]
pub(crate) fn parse_fortran_f64(tok: &str) -> Option<f64> {
    if !tok.as_bytes().iter().any(|&b| b == b'D' || b == b'd') {
        tok.parse::<f64>().ok()
    } else {
        tok.replace(['D', 'd'], "E").parse::<f64>().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_example_water_freq_fchk() {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/water_freq.fchk");
        let fchk = parse_fchk_file(&sample).unwrap();
        assert_eq!(fchk.atomic_numbers, vec![8, 1, 1]);
        assert_eq!(fchk.coordinates_angstrom.len(), 3);
        assert_eq!(fchk.num_electrons, 10);
        assert_eq!(fchk.num_basis_functions, 7);
        assert_eq!(fchk.alpha_orbital_energies_ha.len(), 7);
        assert_eq!(fchk.alpha_mo_coefficients.len(), 7 * 7);
        assert_eq!(fchk.mulliken_charges.len(), 3);
        assert_eq!(fchk.real_atomic_weights.len(), 3);
        assert_eq!(fchk.cartesian_force_constants.len(), 45);
        assert!(fchk.dipole_moment_au.is_some());
        assert_eq!(fchk.shell_types.len(), 5);
        assert_eq!(fchk.primitive_exponents.len(), 15);
        assert_eq!(fchk.total_scf_density.len(), 28);

        let mol = fchk.to_molecule(1);
        assert_eq!(mol.atoms.len(), 3);
        assert_eq!(mol.bonds.len(), 2);
    }

    #[test]
    fn handles_malformed_and_truncated_fchk_without_panicking() {
        assert!(matches!(
            parse_fchk("".as_bytes()),
            Err(FchkError::Malformed(_))
        ));
        let malformed_header = "\
Title
SP RHF STO-3G
Atomic numbers                           I   N=   999999999
 6 1 1
";
        let parsed = parse_fchk(malformed_header.as_bytes()).unwrap();
        assert_eq!(parsed.atomic_numbers.len(), 0);
    }
}
