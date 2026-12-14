//! Parser for Gaussian `.esp` files (`ESP FILE - ATOMIC UNITS`), extracting coordinates,
//! ESP-fitted atomic charges, dipole/quadrupole moments, and surface ESP grid points.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use molecular_geometry::rebond;
use molecule_core::{Element, bohr_to_angstrom};
use molecule_model::{Atom, ChargeModel, Molecule};
use serde::{Deserialize, Serialize};

use crate::fchk::parse_fortran_f64;
use crate::log::LogError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EspGridPoint {
    pub potential_au: f64,
    pub position_bohr: [f64; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EspFileData {
    pub charge: i32,
    pub multiplicity: u16,
    pub molecule: Molecule,
    pub dipole_au: Option<[f64; 3]>,
    pub dipole_total_au: Option<f64>,
    pub grid_points: Vec<EspGridPoint>,
}

pub fn parse_esp_file(path: &Path) -> Result<EspFileData, LogError> {
    let file = File::open(path)?;
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("ESP");
    parse_esp_reader(BufReader::new(file), name)
}

pub fn parse_esp_reader<R: BufRead>(mut reader: R, name: &str) -> Result<EspFileData, LogError> {
    let mut line = String::with_capacity(256);
    let mut charge = 0i32;
    let mut multiplicity = 1u16;
    let mut expected_atoms = 0usize;
    let mut in_atoms = false;
    let mut in_points = false;
    let mut dipole_au = None;

    let mut mol = Molecule::new(1, name);
    mol.metadata.source_format = Some("esp".into());
    let mut grid_points = Vec::new();

    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if trimmed.starts_with("CHARGE =") {
            let toks: Vec<&str> = trimmed.split_whitespace().collect();
            for i in 0..toks.len() {
                if toks[i] == "CHARGE" && i + 2 < toks.len() {
                    charge = toks[i + 2].parse().unwrap_or(0);
                } else if toks[i] == "MULTIPLICITY" && i + 2 < toks.len() {
                    multiplicity = toks[i + 2].parse().unwrap_or(1);
                }
            }
            mol.charge = charge;
            mol.multiplicity = multiplicity;
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("ATOMIC COORDINATES AND ESP CHARGES. #ATOMS =") {
            expected_atoms = rest.trim().parse().unwrap_or(0);
            in_atoms = true;
            in_points = false;
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("ESP VALUES AND GRID POINT COORDINATES. #POINTS =")
        {
            let expected_points: usize = rest.trim().parse().unwrap_or(0);
            grid_points.reserve(expected_points.min(1_000_000));
            in_atoms = false;
            in_points = true;
            continue;
        }

        if trimmed.starts_with("DIPOLE MOMENT:") {
            in_atoms = false;
            let mut dline = String::new();
            if reader.read_line(&mut dline)? > 0 {
                let vals: Vec<f64> = dline
                    .split_whitespace()
                    .filter_map(|t| {
                        let tok = t.split('=').next_back().unwrap_or(t);
                        parse_fortran_f64(tok)
                    })
                    .collect();
                if vals.len() >= 3 {
                    dipole_au = Some([vals[0], vals[1], vals[2]]);
                }
            }
            continue;
        }

        if trimmed.starts_with("TRACELESS QUADRUPOLE") || trimmed.starts_with("XX=") {
            continue;
        }

        if in_atoms {
            let mut cols = trimmed.split_whitespace();
            if let (Some(sym), Some(sx), Some(sy), Some(sz), Some(sq)) = (
                cols.next(),
                cols.next(),
                cols.next(),
                cols.next(),
                cols.next(),
            ) && let (Ok(el), Some(xb), Some(yb), Some(zb), Some(q)) = (
                Element::from_symbol(sym),
                parse_fortran_f64(sx),
                parse_fortran_f64(sy),
                parse_fortran_f64(sz),
                parse_fortran_f64(sq),
            ) {
                let mut atom = Atom::new(
                    el,
                    [
                        bohr_to_angstrom(xb),
                        bohr_to_angstrom(yb),
                        bohr_to_angstrom(zb),
                    ],
                );
                atom.partial_charges.insert(ChargeModel::Esp, q);
                mol.add_atom(atom);
                if expected_atoms > 0 && mol.atoms.len() >= expected_atoms {
                    in_atoms = false;
                }
            }
            continue;
        }

        if in_points {
            let mut cols = trimmed.split_whitespace();
            if let (Some(sv), Some(sx), Some(sy), Some(sz)) =
                (cols.next(), cols.next(), cols.next(), cols.next())
                && let (Some(v), Some(xb), Some(yb), Some(zb)) = (
                    parse_fortran_f64(sv),
                    parse_fortran_f64(sx),
                    parse_fortran_f64(sy),
                    parse_fortran_f64(sz),
                )
            {
                grid_points.push(EspGridPoint {
                    potential_au: v,
                    position_bohr: [xb, yb, zb],
                });
            }
        }
    }

    rebond(&mut mol, 0.45);
    let dipole_total_au = dipole_au.map(|[x, y, z]| (x * x + y * y + z * z).sqrt());
    Ok(EspFileData {
        charge,
        multiplicity,
        molecule: mol,
        dipole_au,
        dipole_total_au,
        grid_points,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_example_water_esp_file() {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/water_esp.esp");
        let esp = parse_esp_file(&sample).unwrap();
        assert_eq!(esp.charge, 0);
        assert_eq!(esp.multiplicity, 1);
        assert_eq!(esp.molecule.atoms.len(), 3);
        assert_eq!(esp.grid_points.len(), 4);
        assert!(esp.dipole_total_au.is_some());
        let q_o = esp.molecule.atoms[0]
            .partial_charges
            .get(&ChargeModel::Esp)
            .copied()
            .unwrap();
        assert!((q_o + 0.82).abs() < 1e-6);
    }
}
