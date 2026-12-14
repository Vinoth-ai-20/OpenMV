#![forbid(unsafe_code)]
//! Gaussian `.gjf` / `.com` input file parser, writer, and typed Calculation Setup AST.

pub mod job_spec;

pub use job_spec::{
    DispersionModel, EspChargeMethod, ExcitedStateKind, GaussianJobSpec, GeneralOptions, GuessMode,
    GuessOptions, IrcDirection, JobTypeSpec, MethodFamily, MethodSpec, NboMode, NboOptions,
    OptTarget, PbcJobOptions, PopLevel, PopulationOptions, SolvationModel, SolvationOptions,
    SpinTreatment,
};

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use molecular_geometry::{rebond, zmatrix_to_cartesian};
use molecule_core::Element;
use molecule_model::{
    Atom, AtomKind, BondOrder, FreezeState, Molecule, MoleculeGroup, OniomLayer, RedundantAction,
    RedundantCoordKind, ZMatrixRow,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GaussianIoError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid Gaussian input at line {line}: {reason}")]
    Parse { line: usize, reason: String },
    #[error("geometry error: {0}")]
    Geometry(#[from] molecular_geometry::GeometryError),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Link0Directives {
    pub chk: Option<String>,
    pub oldchk: Option<String>,
    pub mem: Option<String>,
    pub nprocshared: Option<u32>,
    pub nproclinda: Option<u32>,
    pub kjob: Option<String>,
    pub raw_extras: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GaussianJobFile {
    pub link0: Link0Directives,
    pub route: String,
    pub title: String,
    pub group: MoleculeGroup,
    pub additional_input: String,
}

/// Parses a `.gjf` / `.com` file (Link 0, route, title, charge/mult, Cartesian or Z-Matrix).
pub fn parse_gjf(text: &str, default_name: &str) -> Result<GaussianJobFile, GaussianIoError> {
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0usize;

    let mut link0 = Link0Directives::default();
    let mut route_lines = Vec::new();

    // 1. Link 0 (%) + Route (#)
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() {
            if !route_lines.is_empty() {
                i += 1;
                break;
            }
            i += 1;
            continue;
        }
        if trimmed.starts_with('%') && route_lines.is_empty() {
            let lower = trimmed.to_ascii_lowercase();
            if let Some(val) = trimmed
                .strip_prefix("%chk=")
                .or_else(|| trimmed.strip_prefix("%CHK="))
            {
                link0.chk = Some(val.trim().to_string());
            } else if let Some(val) = trimmed.strip_prefix("%oldchk=") {
                link0.oldchk = Some(val.trim().to_string());
            } else if let Some(val) = trimmed.strip_prefix("%mem=") {
                link0.mem = Some(val.trim().to_string());
            } else if lower.starts_with("%nprocshared=") || lower.starts_with("%nproc=") {
                if let Some((_, rhs)) = trimmed.split_once('=')
                    && let Ok(n) = rhs.trim().parse::<u32>()
                {
                    link0.nprocshared = Some(n);
                }
            } else {
                link0.raw_extras.push(trimmed.to_string());
            }
            i += 1;
            continue;
        }
        if trimmed.starts_with('#') || !route_lines.is_empty() {
            route_lines.push(trimmed.to_string());
            i += 1;
            continue;
        }
        break;
    }

    if route_lines.is_empty() {
        return Err(GaussianIoError::Parse {
            line: 1,
            reason: "missing Gaussian route line ('#...')".into(),
        });
    }
    let route = route_lines.join(" ");

    // 2. Title section
    let mut title_lines = Vec::new();
    while i < lines.len() {
        let trimmed = lines[i].trim();
        i += 1;
        if trimmed.is_empty() {
            if !title_lines.is_empty() {
                break;
            }
        } else {
            title_lines.push(trimmed.to_string());
        }
    }
    let title = if title_lines.is_empty() {
        default_name.to_string()
    } else {
        title_lines.join(" ")
    };

    // 3. Charge & Multiplicity
    while i < lines.len() && lines[i].trim().is_empty() {
        i += 1;
    }
    let cm_line = lines.get(i).ok_or(GaussianIoError::Parse {
        line: i + 1,
        reason: "missing charge and multiplicity line".into(),
    })?;
    let cm_parts: Vec<&str> = cm_line.split_whitespace().collect();
    if cm_parts.len() < 2 {
        return Err(GaussianIoError::Parse {
            line: i + 1,
            reason: "expected '<charge> <multiplicity>'".into(),
        });
    }
    let charge: i32 = cm_parts[0].parse().map_err(|_| GaussianIoError::Parse {
        line: i + 1,
        reason: "invalid molecular charge".into(),
    })?;
    let multiplicity: u16 = cm_parts[1].parse().map_err(|_| GaussianIoError::Parse {
        line: i + 1,
        reason: "invalid spin multiplicity".into(),
    })?;
    i += 1;

    // 4. Geometry block (until blank line)
    let mut geom_lines = Vec::new();
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() {
            i += 1;
            break;
        }
        geom_lines.push((i + 1, trimmed));
        i += 1;
    }

    // 5. Optional Variables / Constants or Additional Input
    let mut vars: HashMap<String, f64> = HashMap::new();
    let remaining_start = i;
    let mut is_zmat = false;
    if let Some((_, first_geom)) = geom_lines.first() {
        let toks: Vec<&str> = first_geom.split_whitespace().collect();
        // A Z-matrix first line normally has 1 token (e.g. "O") or 0 numeric coords.
        if toks.len() == 1 {
            is_zmat = true;
        }
    }
    if is_zmat {
        // Parse Variables: / Constants: if immediately following blank line
        while i < lines.len() {
            let trimmed = lines[i].trim();
            if trimmed.is_empty() {
                i += 1;
                break;
            }
            if trimmed.eq_ignore_ascii_case("variables:")
                || trimmed.eq_ignore_ascii_case("constants:")
            {
                i += 1;
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=').or_else(|| trimmed.split_once(' '))
                && let Ok(num) = v.trim().parse::<f64>()
            {
                vars.insert(k.trim().to_ascii_lowercase(), num);
                i += 1;
                continue;
            }
            break;
        }
    } else {
        i = remaining_start;
    }

    let mut mol = Molecule::new(1, title.clone());
    mol.charge = charge;
    mol.multiplicity = multiplicity;
    mol.metadata.source_format = Some("gjf".into());

    if is_zmat {
        let mut zrows = Vec::with_capacity(geom_lines.len());
        let mut zfrags = Vec::with_capacity(geom_lines.len());
        for (line_no, line) in &geom_lines {
            let toks: Vec<&str> = line.split_whitespace().collect();
            let kind = parse_atom_kind(toks[0]).map_err(|reason| GaussianIoError::Parse {
                line: *line_no,
                reason,
            })?;
            zfrags.push(parse_fragment_group(toks[0]));
            let ref_dist_atom = toks
                .get(1)
                .map(|s| s.parse::<usize>().map(|n| n.saturating_sub(1)))
                .transpose()
                .map_err(|_| GaussianIoError::Parse {
                    line: *line_no,
                    reason: "invalid Z-matrix bond ref".into(),
                })?;
            let dist_angstrom = toks
                .get(2)
                .map(|s| resolve_var(s, &vars))
                .transpose()
                .map_err(|reason| GaussianIoError::Parse {
                    line: *line_no,
                    reason,
                })?;
            let ref_angle_atom = toks
                .get(3)
                .map(|s| s.parse::<usize>().map(|n| n.saturating_sub(1)))
                .transpose()
                .map_err(|_| GaussianIoError::Parse {
                    line: *line_no,
                    reason: "invalid Z-matrix angle ref".into(),
                })?;
            let angle_deg = toks
                .get(4)
                .map(|s| resolve_var(s, &vars))
                .transpose()
                .map_err(|reason| GaussianIoError::Parse {
                    line: *line_no,
                    reason,
                })?;
            let ref_dihedral_atom = toks
                .get(5)
                .map(|s| s.parse::<usize>().map(|n| n.saturating_sub(1)))
                .transpose()
                .map_err(|_| GaussianIoError::Parse {
                    line: *line_no,
                    reason: "invalid Z-matrix dihedral ref".into(),
                })?;
            let dihedral_deg = toks
                .get(6)
                .map(|s| resolve_var(s, &vars))
                .transpose()
                .map_err(|reason| GaussianIoError::Parse {
                    line: *line_no,
                    reason,
                })?;
            zrows.push(ZMatrixRow {
                kind,
                ref_dist_atom,
                dist_angstrom,
                ref_angle_atom,
                angle_deg,
                ref_dihedral_atom,
                dihedral_deg,
            });
        }
        mol.atoms = zmatrix_to_cartesian(&zrows)?;
        for (atom, fg) in mol.atoms.iter_mut().zip(zfrags) {
            atom.fragment_group = fg;
        }
    } else {
        for (line_no, line) in &geom_lines {
            let toks: Vec<&str> = line.split_whitespace().collect();
            if toks.len() < 4 {
                return Err(GaussianIoError::Parse {
                    line: *line_no,
                    reason: "expected Cartesian atom line 'Elem [Freeze] X Y Z'".into(),
                });
            }
            let kind = parse_atom_kind(toks[0]).map_err(|reason| GaussianIoError::Parse {
                line: *line_no,
                reason,
            })?;
            let fragment_group = parse_fragment_group(toks[0]);
            // Optional integer freeze flag (`0` or `-1`) before X Y Z
            let (frozen, coord_start) =
                if toks.len() >= 5 && toks[1].parse::<i32>().is_ok() && toks[2].contains('.') {
                    let flag = toks[1].parse::<i32>().unwrap_or(0);
                    (
                        if flag == -1 {
                            FreezeState::Frozen
                        } else {
                            FreezeState::Free
                        },
                        2usize,
                    )
                } else {
                    (FreezeState::Free, 1usize)
                };
            let x: f64 = toks[coord_start]
                .parse()
                .map_err(|_| GaussianIoError::Parse {
                    line: *line_no,
                    reason: "invalid X coord".into(),
                })?;
            let y: f64 = toks[coord_start + 1]
                .parse()
                .map_err(|_| GaussianIoError::Parse {
                    line: *line_no,
                    reason: "invalid Y coord".into(),
                })?;
            let z: f64 = toks[coord_start + 2]
                .parse()
                .map_err(|_| GaussianIoError::Parse {
                    line: *line_no,
                    reason: "invalid Z coord".into(),
                })?;
            let mut atom = match kind {
                AtomKind::Element(el) => Atom::new(el, [x, y, z]),
                AtomKind::Dummy => Atom::new(Element::DUMMY, [x, y, z]),
                AtomKind::Ghost => Atom {
                    kind: AtomKind::Ghost,
                    ..Atom::new(Element::DUMMY, [x, y, z])
                },
                AtomKind::TranslationVector => Atom::translation_vector([x, y, z]),
            };
            atom.frozen = frozen;
            atom.fragment_group = fragment_group;
            if let Some(layer_tok) = toks.get(coord_start + 3) {
                atom.oniom_layer = match layer_tok.to_ascii_uppercase().as_str() {
                    "H" => Some(OniomLayer::High),
                    "M" => Some(OniomLayer::Medium),
                    "L" => Some(OniomLayer::Low),
                    _ => None,
                };
            }
            mol.add_atom(atom);
        }
    }

    let mut parsed_connectivity = false;
    if i < lines.len() {
        let mut conn_end = i;
        let mut temp_bonds: Vec<(usize, usize, BondOrder)> = Vec::new();
        let n_atoms = mol.atoms.len();
        while conn_end < lines.len() {
            let trimmed = lines[conn_end].trim();
            if trimmed.is_empty() {
                break;
            }
            let toks: Vec<&str> = trimmed.split_whitespace().collect();
            let Ok(idx1) = toks[0].parse::<usize>() else {
                break;
            };
            if idx1 == 0 || idx1 > n_atoms || !(toks.len() - 1).is_multiple_of(2) {
                break;
            }
            let mut valid_line = true;
            for pair in toks[1..].as_chunks::<2>().0 {
                let (Ok(idx2), Ok(ord)) = (pair[0].parse::<usize>(), pair[1].parse::<f32>()) else {
                    valid_line = false;
                    break;
                };
                if idx2 == 0 || idx2 > n_atoms || ord <= 0.0 {
                    valid_line = false;
                    break;
                }
                let bo = if (ord - 1.5).abs() < 0.2 {
                    BondOrder::Aromatic
                } else if (ord - 2.0).abs() < 0.25 {
                    BondOrder::Double
                } else if (ord - 3.0).abs() < 0.25 {
                    BondOrder::Triple
                } else {
                    BondOrder::Single
                };
                temp_bonds.push((idx1 - 1, idx2 - 1, bo));
            }
            if !valid_line {
                break;
            }
            conn_end += 1;
        }
        if conn_end > i
            && (conn_end == i + n_atoms || route.to_ascii_lowercase().contains("connectivity"))
        {
            parsed_connectivity = true;
            for (a, b, bo) in temp_bonds {
                let _ = mol.add_bond(a, b, bo);
            }
            i = conn_end;
            while i < lines.len() && lines[i].trim().is_empty() {
                i += 1;
            }
        }
    }
    if !parsed_connectivity {
        rebond(&mut mol, 0.45);
    }
    let additional_input = if i < lines.len() {
        lines[i..].join("\n").trim().to_string()
    } else {
        String::new()
    };

    Ok(GaussianJobFile {
        link0,
        route,
        title,
        group: MoleculeGroup::new(1, default_name, mol),
        additional_input,
    })
}

/// Formats a `Molecule` and job specification into a valid Gaussian `.gjf` input string.
#[must_use]
pub fn write_gjf(
    link0: &Link0Directives,
    route: &str,
    mol: &Molecule,
    additional_input: &str,
) -> String {
    let mut out = String::new();
    if let Some(chk) = &link0.chk {
        let _ = writeln!(out, "%chk={chk}");
    }
    if let Some(oldchk) = &link0.oldchk {
        let _ = writeln!(out, "%oldchk={oldchk}");
    }
    if let Some(mem) = &link0.mem {
        let _ = writeln!(out, "%mem={mem}");
    }
    if let Some(nproc) = link0.nprocshared {
        let _ = writeln!(out, "%nprocshared={nproc}");
    }
    for extra in &link0.raw_extras {
        let _ = writeln!(out, "{extra}");
    }
    let route_line = if route.trim().starts_with('#') {
        route.trim().to_string()
    } else {
        format!("#P {}", route.trim())
    };
    let _ = writeln!(out, "{route_line}");
    let _ = writeln!(out);
    let title = if mol.title.trim().is_empty() {
        "Generated by OpenQB"
    } else {
        mol.title.trim()
    };
    let _ = writeln!(out, "{title}");
    let _ = writeln!(out);
    let _ = writeln!(out, "{} {}", mol.charge, mol.multiplicity);
    for atom in &mol.atoms {
        let mut sym = atom.kind.symbol().to_string();
        if let Some(fg) = atom.fragment_group {
            sym = format!("{sym}(Fragment={fg})");
        }
        let layer_suffix = match atom.oniom_layer {
            Some(OniomLayer::High) => " H",
            Some(OniomLayer::Medium) => " M",
            Some(OniomLayer::Low) => " L",
            None => "",
        };
        if atom.frozen == FreezeState::Frozen {
            let _ = writeln!(
                out,
                " {:<16} {:2} {:14.8} {:14.8} {:14.8}{layer_suffix}",
                sym, -1, atom.position[0], atom.position[1], atom.position[2]
            );
        } else {
            let _ = writeln!(
                out,
                " {:<16} {:14.8} {:14.8} {:14.8}{layer_suffix}",
                sym, atom.position[0], atom.position[1], atom.position[2]
            );
        }
    }
    if let Some(cell) = &mol.unit_cell {
        let dims = cell.dimension as usize;
        for v in cell.vectors.iter().take(dims) {
            let _ = writeln!(
                out,
                " {:<16} {:14.8} {:14.8} {:14.8}",
                "Tv", v[0], v[1], v[2]
            );
        }
    }
    let _ = writeln!(out);
    if !mol.redundant_coords.is_empty() {
        for rc in &mol.redundant_coords {
            let code = match rc.kind {
                RedundantCoordKind::Bond => "B",
                RedundantCoordKind::Angle => "A",
                RedundantCoordKind::Dihedral => "D",
                RedundantCoordKind::CartesianX
                | RedundantCoordKind::CartesianY
                | RedundantCoordKind::CartesianZ
                | RedundantCoordKind::CartesianAll => "X",
            };
            let idxs: Vec<String> = rc.atoms.iter().map(|a| (a + 1).to_string()).collect();
            let act = match rc.action {
                RedundantAction::Freeze => "F".to_string(),
                RedundantAction::Kill => "K".to_string(),
                RedundantAction::Add => "A".to_string(),
                RedundantAction::Scan { steps, step_size } => format!("S {steps} {step_size:.6}"),
            };
            let _ = writeln!(out, "{code} {} {act}", idxs.join(" "));
        }
        let _ = writeln!(out);
    }
    if !additional_input.trim().is_empty() {
        let _ = writeln!(out, "{}", additional_input.trim());
        let _ = writeln!(out);
    }
    out
}

pub fn load_gjf_file(path: &Path) -> Result<GaussianJobFile, GaussianIoError> {
    let text = fs::read_to_string(path)?;
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Job");
    parse_gjf(&text, name)
}

fn parse_fragment_group(tok: &str) -> Option<u16> {
    let lower = tok.to_ascii_lowercase();
    let idx = lower.find("fragment=")?;
    let rest = &lower[idx + "fragment=".len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u16>().ok()
}

fn parse_atom_kind(tok: &str) -> Result<AtomKind, String> {
    let base = tok.split(['-', '(', '_']).next().unwrap_or(tok).trim();
    if base.eq_ignore_ascii_case("Tv") {
        return Ok(AtomKind::TranslationVector);
    }
    if base.eq_ignore_ascii_case("Bq") {
        return Ok(AtomKind::Ghost);
    }
    if base.eq_ignore_ascii_case("X") || base.eq_ignore_ascii_case("XX") {
        return Ok(AtomKind::Dummy);
    }
    Element::from_symbol(base)
        .map(AtomKind::Element)
        .map_err(|e| e.to_string())
}

fn resolve_var(tok: &str, vars: &HashMap<String, f64>) -> Result<f64, String> {
    if let Ok(v) = tok.parse::<f64>() {
        return Ok(v);
    }
    let neg = tok.starts_with('-');
    let key = tok.trim_start_matches(['-', '+']).to_ascii_lowercase();
    vars.get(&key)
        .map(|&v| if neg { -v } else { v })
        .ok_or_else(|| format!("unresolved Z-matrix variable '{tok}'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_example_water_sp_gjf() {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/water_sp.gjf");
        let job = load_gjf_file(&sample).unwrap();
        assert!(job.route.contains("RHF/6-31G(d)"));
        let mol = job.group.active().unwrap();
        assert_eq!(mol.charge, 0);
        assert_eq!(mol.multiplicity, 1);
        assert_eq!(mol.atoms.len(), 3);
        assert_eq!(mol.bonds.len(), 2);

        let gjf_out = write_gjf(&job.link0, &job.route, mol, "");
        let reparsed = parse_gjf(&gjf_out, "water").unwrap();
        assert_eq!(reparsed.group.active().unwrap().atoms.len(), 3);
    }

    #[test]
    fn roundtrips_fragment_group_assignments_in_gjf() {
        let mut mol = Molecule::new(1, "Dimer");
        let mut a1 = Atom::new(Element::O, [0.0, 0.0, 0.0]);
        a1.fragment_group = Some(1);
        let mut a2 = Atom::new(Element::O, [2.9, 0.0, 0.0]);
        a2.fragment_group = Some(2);
        mol.add_atom(a1);
        mol.add_atom(a2);

        let gjf = write_gjf(
            &Link0Directives::default(),
            "#P B3LYP/6-31G(d) Counterpoise=2",
            &mol,
            "",
        );
        assert!(gjf.contains("O(Fragment=1)"));
        assert!(gjf.contains("O(Fragment=2)"));
        let reparsed = parse_gjf(&gjf, "dimer").unwrap();
        let rm = reparsed.group.active().unwrap();
        assert_eq!(rm.atoms[0].fragment_group, Some(1));
        assert_eq!(rm.atoms[1].fragment_group, Some(2));
    }
}
