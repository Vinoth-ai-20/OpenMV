#![forbid(unsafe_code)]
//! Structural file I/O for XYZ, PDB, CIF, MOL2, and MDL V2000 MOL/SDF formats.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use molecule_core::Element;
use molecule_model::{Atom, BondOrder, Molecule, MoleculeGroup, PdbAtomInfo, UnitCell};
use molecular_geometry::rebond;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StructureIoError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("parse error at line {line}: {reason}")]
    Parse { line: usize, reason: String },
    #[error("unsupported file extension: {0}")]
    UnsupportedExtension(String),
}

/// Parses single-frame or multi-frame `.xyz` text into a `MoleculeGroup`.
pub fn parse_xyz(text: &str, group_name: &str) -> Result<MoleculeGroup, StructureIoError> {
    let lines: Vec<&str> = text.lines().collect();
    let mut cursor = 0usize;
    let mut frames = Vec::new();
    let mut frame_id = 1u64;

    while cursor < lines.len() {
        while cursor < lines.len() && lines[cursor].trim().is_empty() {
            cursor += 1;
        }
        if cursor >= lines.len() {
            break;
        }
        let natoms: usize = lines[cursor].trim().parse().map_err(|_| StructureIoError::Parse {
            line: cursor + 1,
            reason: "expected XYZ atom count integer".into(),
        })?;
        cursor += 1;
        if cursor >= lines.len() {
            return Err(StructureIoError::Parse {
                line: cursor + 1,
                reason: "missing XYZ comment line".into(),
            });
        }
        let comment = lines[cursor].trim().to_string();
        cursor += 1;

        let mut mol = Molecule::new(frame_id, if comment.is_empty() { group_name.to_string() } else { comment.clone() });
        mol.metadata.source_format = Some("xyz".into());
        if !comment.is_empty() {
            mol.metadata.comments.push(comment);
        }
        for _ in 0..natoms {
            if cursor >= lines.len() {
                return Err(StructureIoError::Parse {
                    line: cursor + 1,
                    reason: "unexpected EOF inside XYZ atom block".into(),
                });
            }
            let raw = lines[cursor];
            let parts: Vec<&str> = raw.split_whitespace().collect();
            if parts.len() < 4 {
                return Err(StructureIoError::Parse {
                    line: cursor + 1,
                    reason: "expected 'Element X Y Z'".into(),
                });
            }
            let el = Element::from_symbol(parts[0]).map_err(|e| StructureIoError::Parse {
                line: cursor + 1,
                reason: e.to_string(),
            })?;
            let x: f64 = parts[1].parse().map_err(|_| StructureIoError::Parse {
                line: cursor + 1,
                reason: "invalid X coordinate".into(),
            })?;
            let y: f64 = parts[2].parse().map_err(|_| StructureIoError::Parse {
                line: cursor + 1,
                reason: "invalid Y coordinate".into(),
            })?;
            let z: f64 = parts[3].parse().map_err(|_| StructureIoError::Parse {
                line: cursor + 1,
                reason: "invalid Z coordinate".into(),
            })?;
            mol.add_atom(Atom::new(el, [x, y, z]));
            cursor += 1;
        }
        rebond(&mut mol, 0.45);
        frames.push(mol);
        frame_id += 1;
    }

    if frames.is_empty() {
        return Err(StructureIoError::Parse {
            line: 1,
            reason: "empty XYZ input".into(),
        });
    }

    let mut group = MoleculeGroup::new(1, group_name, frames[0].clone());
    group.frames = frames;
    Ok(group)
}

#[must_use]
pub fn write_xyz(mol: &Molecule) -> String {
    let real_atoms: Vec<&Atom> = mol.atoms.iter().filter(|a| !a.kind.is_virtual()).collect();
    let mut out = String::new();
    let _ = writeln!(out, "{}", real_atoms.len());
    let _ = writeln!(out, "{}", mol.title);
    for atom in real_atoms {
        let _ = writeln!(
            out,
            "{:<3} {:14.8} {:14.8} {:14.8}",
            atom.kind.symbol(),
            atom.position[0],
            atom.position[1],
            atom.position[2]
        );
    }
    out
}

/// Parses a PDB file (`ATOM`, `HETATM`, `CRYST1`, `CONECT`, `MODEL`/`ENDMDL`).
pub fn parse_pdb(text: &str, name: &str) -> Result<MoleculeGroup, StructureIoError> {
    let mut frames = Vec::new();
    let mut mol = Molecule::new(1, name);
    mol.metadata.source_format = Some("pdb".into());
    let mut serial_to_idx = std::collections::HashMap::<u32, usize>::new();

    for (line_no, line) in text.lines().enumerate() {
        if line.starts_with("CRYST1") && line.len() >= 54 {
            let a = line[6..15].trim().parse::<f64>().unwrap_or(10.0);
            let b = line[15..24].trim().parse::<f64>().unwrap_or(10.0);
            let c = line[24..33].trim().parse::<f64>().unwrap_or(10.0);
            let alpha = line[33..40].trim().parse::<f64>().unwrap_or(90.0);
            let beta = line[40..47].trim().parse::<f64>().unwrap_or(90.0);
            let gamma = line[47..54].trim().parse::<f64>().unwrap_or(90.0);
            let mut cell = UnitCell::from_parameters(a, b, c, alpha, beta, gamma);
            if line.len() >= 66 {
                let sg = line[55..66].trim();
                if !sg.is_empty() {
                    cell.space_group = Some(sg.to_string());
                }
            }
            mol.unit_cell = Some(cell);
        } else if line.starts_with("ATOM  ") || line.starts_with("HETATM") {
            if line.len() < 54 {
                return Err(StructureIoError::Parse {
                    line: line_no + 1,
                    reason: "truncated PDB ATOM/HETATM record".into(),
                });
            }
            let is_hetatm = line.starts_with("HETATM");
            let serial: u32 = line[6..11].trim().parse().unwrap_or((mol.atoms.len() + 1) as u32);
            let atom_name = line[12..16].trim().to_string();
            let alt_loc = line.as_bytes().get(16).copied().map(char::from).filter(|&c| c != ' ');
            let residue_name = line[17..20].trim().to_string();
            let chain_id = line.as_bytes().get(21).copied().map(char::from).unwrap_or(' ');
            let residue_seq: i32 = line[22..26].trim().parse().unwrap_or(1);
            let insertion_code = line.as_bytes().get(26).copied().map(char::from).filter(|&c| c != ' ');
            let x: f64 = line[30..38].trim().parse().map_err(|_| StructureIoError::Parse {
                line: line_no + 1,
                reason: "invalid PDB X coordinate".into(),
            })?;
            let y: f64 = line[38..46].trim().parse().map_err(|_| StructureIoError::Parse {
                line: line_no + 1,
                reason: "invalid PDB Y coordinate".into(),
            })?;
            let z: f64 = line[46..54].trim().parse().map_err(|_| StructureIoError::Parse {
                line: line_no + 1,
                reason: "invalid PDB Z coordinate".into(),
            })?;
            let occupancy: f32 = line.get(54..60).and_then(|s| s.trim().parse().ok()).unwrap_or(1.0);
            let b_factor: f32 = line.get(60..66).and_then(|s| s.trim().parse().ok()).unwrap_or(0.0);
            let elem_raw = line
                .get(76..78)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| atom_name.trim_start_matches(|c: char| c.is_ascii_digit()));
            let el = Element::from_symbol(elem_raw)
                .or_else(|_| Element::from_symbol(&elem_raw[..elem_raw.len().min(1)]))
                .unwrap_or(Element::C);

            let mut atom = Atom::new(el, [x, y, z]);
            atom.pdb_info = Some(PdbAtomInfo {
                serial,
                atom_name,
                alt_loc,
                residue_name,
                chain_id,
                residue_seq,
                insertion_code,
                occupancy,
                b_factor,
                is_hetatm,
            });
            let idx = mol.add_atom(atom);
            serial_to_idx.insert(serial, idx);
        } else if let Some(rest) = line.strip_prefix("CONECT") {
            let fields: Vec<u32> = rest
                .split_whitespace()
                .filter_map(|s| s.parse::<u32>().ok())
                .collect();
            if let Some(&src_serial) = fields.first()
                && let Some(&a) = serial_to_idx.get(&src_serial) {
                    for &dst_serial in &fields[1..] {
                        if let Some(&b) = serial_to_idx.get(&dst_serial) {
                            let _ = mol.add_bond(a, b, BondOrder::Single);
                        }
                    }
                }
        } else if line.starts_with("ENDMDL") && !mol.atoms.is_empty() {
            if mol.bonds.is_empty() {
                rebond(&mut mol, 0.45);
            }
            frames.push(mol);
            let next_id = (frames.len() + 1) as u64;
            mol = Molecule::new(next_id, name);
            mol.metadata.source_format = Some("pdb".into());
            serial_to_idx.clear();
        }
    }

    if !mol.atoms.is_empty() {
        if mol.bonds.is_empty() {
            rebond(&mut mol, 0.45);
        }
        frames.push(mol);
    }

    if frames.is_empty() {
        return Err(StructureIoError::Parse {
            line: 1,
            reason: "no ATOM/HETATM records found in PDB".into(),
        });
    }
    let mut group = MoleculeGroup::new(1, name, frames[0].clone());
    group.frames = frames;
    Ok(group)
}

/// Parses an MDL V2000 `.mol` / `.sdf` structure (first molecule or multi-record SDfile).
pub fn parse_mol_sdf(text: &str, name: &str) -> Result<MoleculeGroup, StructureIoError> {
    let mut frames = Vec::new();
    for (idx, record) in text.split("$$$$").enumerate() {
        if record.trim().is_empty() {
            continue;
        }
        let lines: Vec<&str> = record.lines().collect();
        if lines.len() < 4 {
            continue;
        }
        let counts = lines[3];
        let natoms: usize = counts
            .get(0..3)
            .and_then(|s| s.trim().parse().ok())
            .or_else(|| counts.split_whitespace().next().and_then(|s| s.parse().ok()))
            .ok_or_else(|| StructureIoError::Parse {
                line: 4,
                reason: "invalid V2000 atom count".into(),
            })?;
        let nbonds: usize = counts
            .get(3..6)
            .and_then(|s| s.trim().parse().ok())
            .or_else(|| counts.split_whitespace().nth(1).and_then(|s| s.parse().ok()))
            .unwrap_or(0);

        let title = lines[0].trim();
        let mut mol = Molecule::new(
            (idx + 1) as u64,
            if title.is_empty() { name.to_string() } else { title.to_string() },
        );
        mol.metadata.source_format = Some("sdf".into());

        for a_i in 0..natoms {
            let line = lines.get(4 + a_i).ok_or_else(|| StructureIoError::Parse {
                line: 5 + a_i,
                reason: "truncated V2000 atom block".into(),
            })?;
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 4 {
                return Err(StructureIoError::Parse {
                    line: 5 + a_i,
                    reason: "invalid V2000 atom line".into(),
                });
            }
            let x: f64 = parts[0].parse().unwrap_or(0.0);
            let y: f64 = parts[1].parse().unwrap_or(0.0);
            let z: f64 = parts[2].parse().unwrap_or(0.0);
            let el = Element::from_symbol(parts[3]).unwrap_or(Element::C);
            mol.add_atom(Atom::new(el, [x, y, z]));
        }

        for b_i in 0..nbonds {
            if let Some(line) = lines.get(4 + natoms + b_i) {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 3
                    && let (Ok(a1), Ok(b1), Ok(ord)) = (
                        parts[0].parse::<usize>(),
                        parts[1].parse::<usize>(),
                        parts[2].parse::<u8>(),
                    )
                        && a1 >= 1 && b1 >= 1 {
                            let order = match ord {
                                1 => BondOrder::Single,
                                2 => BondOrder::Double,
                                3 => BondOrder::Triple,
                                4 => BondOrder::Aromatic,
                                _ => BondOrder::Single,
                            };
                            let _ = mol.add_bond(a1 - 1, b1 - 1, order);
                        }
            }
        }
        frames.push(mol);
    }

    if frames.is_empty() {
        return Err(StructureIoError::Parse {
            line: 1,
            reason: "empty MOL/SDF input".into(),
        });
    }
    let mut group = MoleculeGroup::new(1, name, frames[0].clone());
    group.frames = frames;
    Ok(group)
}

pub fn load_structure_file(path: &Path) -> Result<MoleculeGroup, StructureIoError> {
    let text = fs::read_to_string(path)?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Molecule");
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "xyz" => parse_xyz(&text, stem),
        "pdb" | "ent" => parse_pdb(&text, stem),
        "mol" | "sdf" => parse_mol_sdf(&text, stem),
        "mol2" | "ml2" => parse_mol2(&text, stem),
        "cif" | "mmcif" => parse_cif(&text, stem),
        other => Err(StructureIoError::UnsupportedExtension(other.to_string())),
    }
}

/// Parses Sybyl MOL2 (`@<TRIPOS>MOLECULE`, `@<TRIPOS>ATOM`, `@<TRIPOS>BOND`).
pub fn parse_mol2(text: &str, name: &str) -> Result<MoleculeGroup, StructureIoError> {
    enum Section {
        None,
        Molecule,
        Atom,
        Bond,
    }
    let mut section = Section::None;
    let mut mol = Molecule::new(1, name);
    mol.metadata.source_format = Some("mol2".into());
    let mut mol_line_idx = 0usize;

    for (line_no, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with("@<TRIPOS>") {
            section = match trimmed {
                "@<TRIPOS>MOLECULE" => {
                    mol_line_idx = 0;
                    Section::Molecule
                }
                "@<TRIPOS>ATOM" => Section::Atom,
                "@<TRIPOS>BOND" => Section::Bond,
                _ => Section::None,
            };
            continue;
        }
        match section {
            Section::Molecule => {
                if mol_line_idx == 0 && !trimmed.starts_with('*') {
                    mol.title = trimmed.to_string();
                }
                mol_line_idx += 1;
            }
            Section::Atom => {
                let cols: Vec<&str> = trimmed.split_whitespace().collect();
                if cols.len() < 6 {
                    return Err(StructureIoError::Parse {
                        line: line_no + 1,
                        reason: "invalid MOL2 ATOM line".into(),
                    });
                }
                let x: f64 = cols[2].parse().unwrap_or(0.0);
                let y: f64 = cols[3].parse().unwrap_or(0.0);
                let z: f64 = cols[4].parse().unwrap_or(0.0);
                let type_sym = cols[5].split('.').next().unwrap_or(cols[1]);
                let el = Element::from_symbol(type_sym).unwrap_or(Element::C);
                let mut atom = Atom::new(el, [x, y, z]);
                if let Some(q_str) = cols.get(8)
                    && let Ok(q) = q_str.parse::<f64>() {
                        atom.partial_charges.insert(molecule_model::ChargeModel::User, q);
                    }
                mol.add_atom(atom);
            }
            Section::Bond => {
                let cols: Vec<&str> = trimmed.split_whitespace().collect();
                if cols.len() >= 4
                    && let (Ok(a), Ok(b)) = (cols[1].parse::<usize>(), cols[2].parse::<usize>())
                        && a >= 1 && b >= 1 {
                            let order = match cols[3].to_ascii_lowercase().as_str() {
                                "1" => BondOrder::Single,
                                "2" => BondOrder::Double,
                                "3" => BondOrder::Triple,
                                "ar" | "am" => BondOrder::Aromatic,
                                _ => BondOrder::Single,
                            };
                            let _ = mol.add_bond(a - 1, b - 1, order);
                        }
            }
            Section::None => {}
        }
    }

    if mol.atoms.is_empty() {
        return Err(StructureIoError::Parse {
            line: 1,
            reason: "no atoms found in MOL2 file".into(),
        });
    }
    Ok(MoleculeGroup::new(1, name, mol))
}

/// Parses basic crystallographic `.cif` cell parameters and `_atom_site_` fractional/Cartesian atoms.
pub fn parse_cif(text: &str, name: &str) -> Result<MoleculeGroup, StructureIoError> {
    let mut a = 10.0_f64;
    let mut b = 10.0_f64;
    let mut c = 10.0_f64;
    let mut alpha = 90.0_f64;
    let mut beta = 90.0_f64;
    let mut gamma = 90.0_f64;

    let lines: Vec<&str> = text.lines().collect();
    for line in &lines {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.len() >= 2 {
            let val = |s: &str| s.split('(').next().unwrap_or(s).parse::<f64>();
            match toks[0] {
                "_cell_length_a" => { if let Ok(v) = val(toks[1]) { a = v; } }
                "_cell_length_b" => { if let Ok(v) = val(toks[1]) { b = v; } }
                "_cell_length_c" => { if let Ok(v) = val(toks[1]) { c = v; } }
                "_cell_angle_alpha" => { if let Ok(v) = val(toks[1]) { alpha = v; } }
                "_cell_angle_beta" => { if let Ok(v) = val(toks[1]) { beta = v; } }
                "_cell_angle_gamma" => { if let Ok(v) = val(toks[1]) { gamma = v; } }
                _ => {}
            }
        }
    }

    let cell = UnitCell::from_parameters(a, b, c, alpha, beta, gamma);
    let mut mol = Molecule::new(1, name);
    mol.unit_cell = Some(cell.clone());
    mol.metadata.source_format = Some("cif".into());

    // Parse _atom_site_ loop
    let mut i = 0usize;
    while i < lines.len() {
        if lines[i].trim().eq_ignore_ascii_case("loop_") {
            i += 1;
            let mut headers = Vec::new();
            while i < lines.len() && lines[i].trim().starts_with('_') {
                headers.push(lines[i].trim().to_string());
                i += 1;
            }
            let sym_col = headers.iter().position(|h| h == "_atom_site_type_symbol" || h == "_atom_site_label");
            let fx_col = headers.iter().position(|h| h == "_atom_site_fract_x");
            let fy_col = headers.iter().position(|h| h == "_atom_site_fract_y");
            let fz_col = headers.iter().position(|h| h == "_atom_site_fract_z");
            let cx_col = headers.iter().position(|h| h == "_atom_site_Cartn_x");
            let cy_col = headers.iter().position(|h| h == "_atom_site_Cartn_y");
            let cz_col = headers.iter().position(|h| h == "_atom_site_Cartn_z");

            let is_atom_loop = sym_col.is_some() && ((fx_col.is_some() && fy_col.is_some() && fz_col.is_some()) || (cx_col.is_some() && cy_col.is_some() && cz_col.is_some()));
            if is_atom_loop {
                while i < lines.len() {
                    let t = lines[i].trim();
                    if t.is_empty() || t.starts_with('_') || t.eq_ignore_ascii_case("loop_") || t.starts_with("data_") {
                        break;
                    }
                    let cols: Vec<&str> = t.split_whitespace().collect();
                    if cols.len() >= headers.len() {
                        let sym = cols[sym_col.unwrap()].trim_end_matches(|ch: char| !ch.is_ascii_alphabetic());
                        let el = Element::from_symbol(sym).unwrap_or(Element::C);
                        let pos = if let (Some(ix), Some(iy), Some(iz)) = (fx_col, fy_col, fz_col) {
                            let parse_c = |s: &str| s.split('(').next().unwrap_or(s).parse::<f64>().unwrap_or(0.0);
                            cell.fractional_to_cartesian([parse_c(cols[ix]), parse_c(cols[iy]), parse_c(cols[iz])])
                        } else {
                            let parse_c = |s: &str| s.split('(').next().unwrap_or(s).parse::<f64>().unwrap_or(0.0);
                            [parse_c(cols[cx_col.unwrap()]), parse_c(cols[cy_col.unwrap()]), parse_c(cols[cz_col.unwrap()])]
                        };
                        mol.add_atom(Atom::new(el, pos));
                    }
                    i += 1;
                }
            }
        }
        i += 1;
    }

    if mol.atoms.is_empty() {
        return Err(StructureIoError::Parse {
            line: 1,
            reason: "no _atom_site_ records found in CIF".into(),
        });
    }
    rebond(&mut mol, 0.45);
    Ok(MoleculeGroup::new(1, name, mol))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xyz_multi_frame_roundtrip() {
        let xyz = "3\nWater 1\nO 0.0 0.0 0.0\nH 0.96 0.0 0.0\nH -0.24 0.93 0.0\n3\nWater 2\nO 0.0 0.0 0.1\nH 0.96 0.0 0.1\nH -0.24 0.93 0.1\n";
        let group = parse_xyz(xyz, "water").unwrap();
        assert_eq!(group.frames.len(), 2);
        assert_eq!(group.frames[0].bonds.len(), 2);
        let serialized = write_xyz(&group.frames[0]);
        let reparsed = parse_xyz(&serialized, "water").unwrap();
        assert_eq!(reparsed.frames[0].atoms.len(), 3);
    }

    #[test]
    fn parse_sample_cif_and_mol2() {
        let cif = "data_cubic\n_cell_length_a 5.0\n_cell_length_b 5.0\n_cell_length_c 5.0\n_cell_angle_alpha 90.0\n_cell_angle_beta 90.0\n_cell_angle_gamma 90.0\nloop_\n_atom_site_type_symbol\n_atom_site_fract_x\n_atom_site_fract_y\n_atom_site_fract_z\nFe 0.0 0.0 0.0\nFe 0.5 0.5 0.5\n";
        let g = parse_cif(cif, "iron").unwrap();
        let m = g.active().unwrap();
        assert!(m.unit_cell.is_some());
        assert_eq!(m.atoms.len(), 2);
        assert!((m.atoms[1].position[0] - 2.5).abs() < 1e-6);

        let mol2 = "@<TRIPOS>MOLECULE\nbenzene_frag\n 2 1 0 0 0\nSMALL\nUSER_CHARGES\n@<TRIPOS>ATOM\n 1 C1 0.0 0.0 0.0 C.ar 1 RES 0.1\n 2 C2 1.4 0.0 0.0 C.ar 1 RES -0.1\n@<TRIPOS>BOND\n 1 1 2 ar\n";
        let gm = parse_mol2(mol2, "frag").unwrap();
        assert_eq!(gm.active().unwrap().bonds[0].order, BondOrder::Aromatic);
    }
}
