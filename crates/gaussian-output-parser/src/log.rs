//! Streaming Gaussian `.log` / `.out` / `.log.gz` parser.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use flate2::read::GzDecoder;
use molecule_core::Element;
use molecule_model::{Atom, ChargeModel, Molecule, MoleculeGroup};
use molecular_geometry::rebond;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LogError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OptimizationStep {
    pub step_index: usize,
    pub scf_energy_ha: Option<f64>,
    pub max_force: Option<f64>,
    pub rms_force: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NormalMode {
    pub index: usize,
    pub symmetry: String,
    pub frequency_cm1: f64,
    pub reduced_mass: Option<f64>,
    pub force_constant: Option<f64>,
    pub ir_intensity: Option<f64>,
    pub raman_activity: Option<f64>,
    /// Atomic displacement vectors `[x, y, z]` per atom.
    pub displacements: Vec<[f64; 3]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnharmonicBand {
    pub mode_label: String,
    pub harmonic_cm1: f64,
    pub anharmonic_cm1: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NmrShielding {
    pub atom_index_1based: usize,
    pub element_symbol: String,
    pub isotropic_ppm: f64,
    pub anisotropy_ppm: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ElectronicTransition {
    pub state_index: usize,
    pub multiplicity_symmetry: String,
    pub energy_ev: f64,
    pub wavelength_nm: f64,
    pub oscillator_strength: f64,
    pub spin_squared: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanPoint {
    pub step: usize,
    pub coord_values: Vec<f64>,
    pub scf_energy_ha: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GaussianLogData {
    pub route: Option<String>,
    pub normal_termination: bool,
    pub group: MoleculeGroup,
    pub scf_energies_ha: Vec<f64>,
    pub optimization_steps: Vec<OptimizationStep>,
    pub pes_scan_points: Vec<ScanPoint>,
    pub normal_modes: Vec<NormalMode>,
    pub anharmonic_fundamentals: Vec<AnharmonicBand>,
    pub nmr_shieldings: Vec<NmrShielding>,
    pub excited_states: Vec<ElectronicTransition>,
    pub dipole_debye: Option<[f64; 3]>,
    pub dipole_total_debye: Option<f64>,
}

pub fn parse_log_file(path: &Path) -> Result<GaussianLogData, LogError> {
    let file = File::open(path)?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Gaussian Log");
    let is_gz = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gz"));
    if is_gz {
        let gz = GzDecoder::new(file);
        parse_log_reader(BufReader::new(gz), name)
    } else {
        parse_log_reader(BufReader::new(file), name)
    }
}

pub fn parse_log_reader<R: BufRead>(reader: R, name: &str) -> Result<GaussianLogData, LogError> {
    let mut lines = reader.lines();
    let mut route: Option<String> = None;
    let mut normal_termination = false;
    let mut charge: i32 = 0;
    let mut multiplicity: u16 = 1;
    let mut frames: Vec<Molecule> = Vec::new();
    let mut scf_energies_ha: Vec<f64> = Vec::new();
    let mut optimization_steps: Vec<OptimizationStep> = Vec::new();
    let mut pes_scan_points: Vec<ScanPoint> = Vec::new();
    let mut normal_modes: Vec<NormalMode> = Vec::new();
    let mut anharmonic_fundamentals: Vec<AnharmonicBand> = Vec::new();
    let mut nmr_shieldings: Vec<NmrShielding> = Vec::new();
    let mut excited_states: Vec<ElectronicTransition> = Vec::new();
    let mut dipole_debye: Option<[f64; 3]> = None;
    let mut dipole_total_debye: Option<f64> = None;
    let mut last_mulliken: Vec<f64> = Vec::new();

    // Pending HPmodes or standard frequency block state
    let mut in_freq_section = false;
    let mut in_nmr_section = false;
    let mut saw_hp_modes = false;
    let mut pending_modes: Vec<NormalMode> = Vec::new();

    while let Some(line_res) = lines.next() {
        let line = line_res?;
        let trimmed = line.trim();

        if route.is_none() && trimmed.starts_with('#') {
            route = Some(trimmed.to_string());
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("Charge =") {
            let toks: Vec<&str> = rest.split_whitespace().collect();
            if let Some(c) = toks.first().and_then(|s| s.parse::<i32>().ok()) {
                charge = c;
            }
            if let Some(pos) = toks.iter().position(|&t| t == "Multiplicity")
                && let Some(m) = toks.get(pos + 2).and_then(|s| s.parse::<u16>().ok()) {
                    multiplicity = m;
                }
            continue;
        }

        if trimmed.starts_with("Input orientation:") || trimmed.starts_with("Standard orientation:") {
            // Skip 4 header lines: ---- / Center Atomic ... / Coordinates ... / ----
            for _ in 0..4 {
                if lines.next().is_none() {
                    break;
                }
            }
            let mut mol = Molecule::new((frames.len() + 1) as u64, name);
            mol.charge = charge;
            mol.multiplicity = multiplicity;
            mol.metadata.source_format = Some("log".into());
            while let Some(Ok(atom_line)) = lines.next() {
                let at = atom_line.trim();
                if at.starts_with("----") {
                    break;
                }
                let cols: Vec<&str> = at.split_whitespace().collect();
                if cols.len() >= 6
                    && let (Ok(z), Ok(x), Ok(y), Ok(z_coord)) = (
                        cols[1].parse::<u8>(),
                        cols[3].parse::<f64>(),
                        cols[4].parse::<f64>(),
                        cols[5].parse::<f64>(),
                    ) {
                        let el = Element::from_atomic_number(z).unwrap_or(Element::DUMMY);
                        mol.add_atom(Atom::new(el, [x, y, z_coord]));
                    }
            }
            if !mol.atoms.is_empty() {
                frames.push(mol);
            }
            continue;
        }

        if trimmed.starts_with("SCF Done:") {
            if let Some((_, rhs)) = trimmed.split_once('=')
                && let Some(e) = rhs.split_whitespace().next().and_then(|s| s.parse::<f64>().ok()) {
                    scf_energies_ha.push(e);
                    if let Some(last) = frames.last_mut() {
                        last.metadata.energy_hartree = Some(e);
                    }
                }
            continue;
        }

        if trimmed.starts_with("Maximum Force") {
            let max_f = trimmed.split_whitespace().nth(2).and_then(|s| s.parse::<f64>().ok());
            let mut rms_f = None;
            if let Some(Ok(next_line)) = lines.next()
                && (next_line.trim().starts_with("RMS     Force") || next_line.trim().starts_with("RMS Force")) {
                    rms_f = next_line.split_whitespace().nth(2).and_then(|s| s.parse::<f64>().ok());
                }
            optimization_steps.push(OptimizationStep {
                step_index: optimization_steps.len() + 1,
                scf_energy_ha: scf_energies_ha.last().copied(),
                max_force: max_f,
                rms_force: rms_f,
            });
            continue;
        }

        if trimmed.starts_with("Mulliken charges:") || trimmed.starts_with("Mulliken atomic charges:") {
            let _ = lines.next(); // column header
            let mut charges = Vec::new();
            while let Some(Ok(qline)) = lines.next() {
                let qt = qline.trim();
                if qt.starts_with("Sum of Mulliken") || qt.is_empty() {
                    break;
                }
                let cols: Vec<&str> = qt.split_whitespace().collect();
                if cols.len() >= 3
                    && let Ok(q) = cols[2].parse::<f64>() {
                        charges.push(q);
                    }
            }
            if !charges.is_empty() {
                last_mulliken = charges;
            }
            continue;
        }

        if trimmed.starts_with("Dipole moment (field-independent basis, Debye):") {
            if let Some(Ok(dline)) = lines.next() {
                let toks: Vec<&str> = dline.split_whitespace().collect();
                // X= ... Y= ... Z= ... Tot= ...
                if toks.len() >= 8
                    && let (Ok(x), Ok(y), Ok(z), Ok(tot)) = (
                        toks[1].parse::<f64>(),
                        toks[3].parse::<f64>(),
                        toks[5].parse::<f64>(),
                        toks[7].parse::<f64>(),
                    ) {
                        dipole_debye = Some([x, y, z]);
                        dipole_total_debye = Some(tot);
                    }
            }
            continue;
        }

        if trimmed.starts_with("Harmonic frequencies (cm**-1)") {
            // Note: Gaussian with HPmodes prints HPmodes block first, then standard 3-col block.
            // Prefer keeping the first complete set if already populated, or replace with standard.
            in_freq_section = true;
            if !normal_modes.is_empty() {
                // Already parsed HPmodes; skip duplicate standard block to avoid doubling modes.
                in_freq_section = false;
            }
            continue;
        }

        if in_freq_section {
            if trimmed.starts_with("Frequencies ---") || trimmed.starts_with("Frequencies --") {
                let is_hp = trimmed.starts_with("Frequencies ---");
                if is_hp {
                    saw_hp_modes = true;
                } else if saw_hp_modes {
                    in_freq_section = false;
                    continue;
                }
                let sep = if is_hp { "---" } else { "--" };
                if let Some((_, rhs)) = trimmed.split_once(sep) {
                    let freqs: Vec<f64> = rhs
                        .split_whitespace()
                        .filter_map(|s| s.parse::<f64>().ok())
                        .collect();
                    let start_idx = normal_modes.len() + 1;
                    pending_modes = freqs
                        .into_iter()
                        .enumerate()
                        .map(|(k, f)| NormalMode {
                            index: start_idx + k,
                            symmetry: String::new(),
                            frequency_cm1: f,
                            reduced_mass: None,
                            force_constant: None,
                            ir_intensity: None,
                            raman_activity: None,
                            displacements: Vec::new(),
                        })
                        .collect();
                }
                continue;
            }
            if !pending_modes.is_empty() {
                if let Some((_, rhs)) = trimmed.split_once("---").or_else(|| trimmed.split_once("--")) {
                    let vals: Vec<f64> = rhs
                        .split_whitespace()
                        .filter_map(|s| s.parse::<f64>().ok())
                        .collect();
                    if trimmed.starts_with("Reduced masses") || trimmed.starts_with("Red. masses") {
                        for (m, v) in pending_modes.iter_mut().zip(vals) {
                            m.reduced_mass = Some(v);
                        }
                    } else if trimmed.starts_with("Force constants") || trimmed.starts_with("Frc consts") {
                        for (m, v) in pending_modes.iter_mut().zip(vals) {
                            m.force_constant = Some(v);
                        }
                    } else if trimmed.starts_with("IR Intensities") || trimmed.starts_with("IR Inten") {
                        for (m, v) in pending_modes.iter_mut().zip(vals) {
                            m.ir_intensity = Some(v);
                        }
                    } else if trimmed.starts_with("Raman Activ") {
                        for (m, v) in pending_modes.iter_mut().zip(vals) {
                            m.raman_activity = Some(v);
                        }
                    }
                    continue;
                }
                if trimmed.starts_with("Coord Atom Element:") {
                    // HPmodes format: Coord (1,2,3) AtomIdx Z val0 val1 ...
                    let n_pending = pending_modes.len();
                    let mut per_mode_vecs: Vec<Vec<[f64; 3]>> = vec![Vec::new(); n_pending];
                    while let Some(Ok(vline)) = lines.next() {
                        let vt = vline.trim();
                        if vt.is_empty() {
                            break;
                        }
                        if vt.starts_with("Harmonic") {
                            in_freq_section = false;
                            break;
                        }
                        let cols: Vec<&str> = vt.split_whitespace().collect();
                        if cols.len() < 3 + n_pending {
                            break;
                        }
                        let Ok(coord_axis) = cols[0].parse::<usize>() else {
                            break;
                        };
                        let Ok(atom_idx) = cols[1].parse::<usize>() else {
                            break;
                        };
                        if !(1..=3).contains(&coord_axis) || atom_idx == 0 {
                            break;
                        }
                        for m_i in 0..n_pending {
                            if per_mode_vecs[m_i].len() < atom_idx {
                                per_mode_vecs[m_i].resize(atom_idx, [0.0; 3]);
                            }
                            if let Ok(v) = cols[3 + m_i].parse::<f64>() {
                                per_mode_vecs[m_i][atom_idx - 1][coord_axis - 1] = v;
                            }
                        }
                    }
                    for (m_i, mode) in pending_modes.drain(..).enumerate() {
                        let mut m = mode;
                        m.displacements = std::mem::take(&mut per_mode_vecs[m_i]);
                        normal_modes.push(m);
                    }
                    continue;
                }
                if trimmed.starts_with("Atom  AN") || trimmed.starts_with("Atom AN") {
                    let n_pending = pending_modes.len();
                    let mut per_mode_vecs: Vec<Vec<[f64; 3]>> = vec![Vec::new(); n_pending];
                    while let Some(Ok(vline)) = lines.next() {
                        let vt = vline.trim();
                        let cols: Vec<&str> = vt.split_whitespace().collect();
                        if cols.len() < 2 + 3 * n_pending {
                            break;
                        }
                        if cols[0].parse::<usize>().is_err() {
                            break;
                        }
                        for (mode_vecs, xyz) in per_mode_vecs
                            .iter_mut()
                            .zip(cols[2..].as_chunks::<3>().0)
                            .take(n_pending)
                        {
                            let dx = xyz[0].parse::<f64>().unwrap_or(0.0);
                            let dy = xyz[1].parse::<f64>().unwrap_or(0.0);
                            let dz = xyz[2].parse::<f64>().unwrap_or(0.0);
                            mode_vecs.push([dx, dy, dz]);
                        }
                    }
                    for (m_i, mut mode) in pending_modes.drain(..).enumerate() {
                        mode.displacements = std::mem::take(&mut per_mode_vecs[m_i]);
                        normal_modes.push(mode);
                    }
                    continue;
                }
            }
            if trimmed.starts_with("-------------------") && !normal_modes.is_empty() {
                in_freq_section = false;
            }
        }

        if trimmed.starts_with("Fundamental Bands (DE w.r.t. Ground State)") {
            while let Some(Ok(aline)) = lines.next() {
                let at = aline.trim();
                if at.is_empty() || at.starts_with("Overtones") || at.starts_with("Combination") {
                    break;
                }
                let cols: Vec<&str> = at.split_whitespace().collect();
                if cols.len() >= 3
                    && let (Ok(eh), Ok(ea)) = (cols[1].parse::<f64>(), cols[2].parse::<f64>()) {
                        anharmonic_fundamentals.push(AnharmonicBand {
                            mode_label: cols[0].to_string(),
                            harmonic_cm1: eh,
                            anharmonic_cm1: ea,
                        });
                    }
            }
            continue;
        }

        if trimmed.starts_with("SCF GIAO Magnetic shielding tensor") {
            nmr_shieldings.clear();
            in_nmr_section = true;
            continue;
        }
        if in_nmr_section {
            if trimmed.starts_with("Leave Link")
                || trimmed.starts_with("****")
                || trimmed.starts_with("----")
            {
                in_nmr_section = false;
            } else if trimmed.contains("Isotropic =") {
                if let Some(sh) = parse_nmr_isotropic_line(trimmed) {
                    nmr_shieldings.push(sh);
                }
                continue;
            }
        }

        if trimmed.starts_with("Excited State ") {
            if let Some(tr) = parse_excited_state_line(trimmed) {
                excited_states.push(tr);
            }
            continue;
        }

        if trimmed.starts_with("Summary of the potential surface scan:") {
            let mut saw_header = false;
            while let Some(Ok(sline)) = lines.next() {
                let st = sline.trim();
                if st.starts_with("----") {
                    if saw_header && !pes_scan_points.is_empty() {
                        break;
                    }
                    saw_header = true;
                    continue;
                }
                if st.is_empty() {
                    break;
                }
                let cols: Vec<&str> = st.split_whitespace().collect();
                if cols.len() >= 3 && let Ok(step) = cols[0].parse::<usize>() {
                    let vals: Vec<f64> = cols[1..]
                        .iter()
                        .filter_map(|c| c.parse::<f64>().ok())
                        .collect();
                    if vals.len() >= 2 {
                        let scf_energy_ha = vals[vals.len() - 1];
                        let coord_values = vals[..vals.len() - 1].to_vec();
                        pes_scan_points.push(ScanPoint {
                            step,
                            coord_values,
                            scf_energy_ha,
                        });
                    }
                }
            }
            continue;
        }

        if trimmed.starts_with("Normal termination") {
            normal_termination = true;
        }
    }

    if !pending_modes.is_empty() {
        normal_modes.extend(pending_modes);
    }

    if frames.is_empty() {
        frames.push(Molecule::new(1, name));
    }
    for mol in &mut frames {
        rebond(mol, 0.45);
    }
    if let Some(last) = frames.last_mut() {
        for (i, &q) in last_mulliken.iter().enumerate() {
            if let Some(atom) = last.atoms.get_mut(i) {
                atom.partial_charges.insert(ChargeModel::Mulliken, q);
            }
        }
    }

    let mut group = MoleculeGroup::new(1, name, frames[0].clone());
    group.active_frame = frames.len().saturating_sub(1);
    group.frames = frames;

    Ok(GaussianLogData {
        route,
        normal_termination,
        group,
        scf_energies_ha,
        optimization_steps,
        pes_scan_points,
        normal_modes,
        anharmonic_fundamentals,
        nmr_shieldings,
        excited_states,
        dipole_debye,
        dipole_total_debye,
    })
}

fn parse_nmr_isotropic_line(trimmed: &str) -> Option<NmrShielding> {
    let cols: Vec<&str> = trimmed.split_whitespace().collect();
    if cols.len() < 8 {
        return None;
    }
    let atom_index_1based = cols[0].parse::<usize>().ok()?;
    let element_symbol = cols[1].to_string();
    let iso_pos = cols.iter().position(|&c| c == "Isotropic")?;
    let isotropic_ppm = cols
        .get(iso_pos + 2)
        .and_then(|s| s.parse::<f64>().ok())?;
    let aniso_ppm = cols
        .iter()
        .position(|&c| c == "Anisotropy")
        .and_then(|p| cols.get(p + 2))
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    Some(NmrShielding {
        atom_index_1based,
        element_symbol,
        isotropic_ppm,
        anisotropy_ppm: aniso_ppm,
    })
}

fn parse_excited_state_line(trimmed: &str) -> Option<ElectronicTransition> {
    let rest = trimmed.strip_prefix("Excited State")?.trim();
    let (idx_str, body) = rest.split_once(':')?;
    let state_index = idx_str.trim().parse::<usize>().ok()?;
    let toks: Vec<&str> = body.split_whitespace().collect();
    if toks.len() < 6 {
        return None;
    }
    let multiplicity_symmetry = toks[0].to_string();
    let ev_pos = toks.iter().position(|&t| t == "eV")?;
    let energy_ev = toks.get(ev_pos.checked_sub(1)?)?.parse::<f64>().ok()?;
    let nm_pos = toks.iter().position(|&t| t == "nm")?;
    let wavelength_nm = toks.get(nm_pos.checked_sub(1)?)?.parse::<f64>().ok()?;
    let oscillator_strength = toks
        .iter()
        .find_map(|t| t.strip_prefix("f=").and_then(|v| v.parse::<f64>().ok()))
        .unwrap_or(0.0);
    let spin_squared = toks
        .iter()
        .find_map(|t| t.strip_prefix("<S**2>=").and_then(|v| v.parse::<f64>().ok()));

    Some(ElectronicTransition {
        state_index,
        multiplicity_symmetry,
        energy_ev,
        wavelength_nm,
        oscillator_strength,
        spin_squared,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_sample_anisoles0_out() {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../Sample Files/anisoles0.out");
        let log = parse_log_file(&sample).unwrap();
        assert!(log.normal_termination);
        assert!(log.route.as_deref().unwrap_or("").contains("B3LYP"));
        assert!(!log.scf_energies_ha.is_empty());
        assert_eq!(log.normal_modes.len(), 42);
        assert_eq!(log.anharmonic_fundamentals.len(), 42);
        assert_eq!(log.normal_modes[0].displacements.len(), 16);
        assert!(log.dipole_total_debye.is_some());
    }

    #[test]
    fn parse_sample_test0000_log_gz() {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../Sample Files/test0000.log.gz");
        let log = parse_log_file(&sample).unwrap();
        assert!(log.normal_termination);
        assert!(!log.group.frames.is_empty());
        assert!(!log.scf_energies_ha.is_empty());
    }

    #[test]
    fn parse_synthetic_nmr_and_tddft_blocks() {
        let log_txt = "\
 #P B3LYP/6-31G(d) TD NMR
 SCF GIAO Magnetic shielding tensor (ppm):
    1  C    Isotropic =   140.1234   Anisotropy =    21.5000
   Eigenvalues:   120.0   145.0   155.37
    2  H    Isotropic =    28.6000   Anisotropy =     4.2000
 Leave Link 1002
 Excited State   1:      Singlet-A      4.8123 eV  257.64 nm  f=0.0412  <S**2>=0.000
 Excited State   2:      Singlet-A      6.1500 eV  201.60 nm  f=0.2210  <S**2>=0.000
 Normal termination of Gaussian 16
";
        let data = parse_log_reader(std::io::BufReader::new(log_txt.as_bytes()), "nmr_td").unwrap();
        assert!(data.normal_termination);
        assert_eq!(data.nmr_shieldings.len(), 2);
        assert!((data.nmr_shieldings[0].isotropic_ppm - 140.1234).abs() < 1e-4);
        assert_eq!(data.nmr_shieldings[1].element_symbol, "H");
        assert_eq!(data.excited_states.len(), 2);
        assert!((data.excited_states[1].wavelength_nm - 201.60).abs() < 1e-3);
        assert!((data.excited_states[1].oscillator_strength - 0.2210).abs() < 1e-4);
    }
}
