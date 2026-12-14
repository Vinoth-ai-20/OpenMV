//! Parser for ORCA 5 / 6 `.out` output files into OpenQB's engine-neutral `GaussianLogData`.

use std::io::BufRead;

use molecular_geometry::rebond;
use molecule_core::Element;
use molecule_model::{Atom, ChargeModel, Molecule, MoleculeGroup};

use crate::log::{ElectronicTransition, GaussianLogData, LogError, NormalMode, OptimizationStep};

const HARTREE_TO_EV: f64 = 27.211_386_245_988;

fn next_line<R: BufRead>(reader: &mut R, buf: &mut String) -> Result<bool, LogError> {
    buf.clear();
    Ok(reader.read_line(buf)? > 0)
}

/// Parses an ORCA `.out` stream (with optional already-read first line) into `GaussianLogData`.
pub fn parse_orca_out_reader<R: BufRead>(
    mut reader: R,
    name: &str,
    first_line: Option<&str>,
) -> Result<GaussianLogData, LogError> {
    let mut line = String::with_capacity(256);
    let mut sub = String::with_capacity(256);
    let mut first_pending = first_line.map(str::to_string);

    let mut charge: i32 = 0;
    let mut multiplicity: u16 = 1;
    let mut normal_termination = false;
    let mut frames: Vec<Molecule> = Vec::new();
    let mut scf_energies_ha: Vec<f64> = Vec::new();
    let mut optimization_steps: Vec<OptimizationStep> = Vec::new();
    let mut normal_modes: Vec<NormalMode> = Vec::new();
    let mut excited_states: Vec<ElectronicTransition> = Vec::new();
    let mut dipole_debye: Option<[f64; 3]> = None;
    let mut dipole_total_debye: Option<f64> = None;
    let mut last_mulliken: Vec<f64> = Vec::new();

    loop {
        if let Some(pending) = first_pending.take() {
            line = pending;
        } else if !next_line(&mut reader, &mut line)? {
            break;
        }
        let trimmed = line.trim();

        if let Some(rhs) = trimmed.strip_prefix("Total Charge           Charge")
            && let Some(c) = rhs
                .split_whitespace()
                .last()
                .and_then(|s| s.parse::<i32>().ok())
        {
            charge = c;
            continue;
        }
        if let Some(rhs) = trimmed.strip_prefix("Multiplicity           Mult")
            && let Some(m) = rhs
                .split_whitespace()
                .last()
                .and_then(|s| s.parse::<u16>().ok())
        {
            multiplicity = m;
            continue;
        }

        if trimmed == "CARTESIAN COORDINATES (ANGSTROEM)" {
            let _ = next_line(&mut reader, &mut sub); // ---- line
            let mut mol = Molecule::new((frames.len() + 1) as u64, name);
            mol.charge = charge;
            mol.multiplicity = multiplicity;
            mol.metadata.source_format = Some("orca-out".into());
            while next_line(&mut reader, &mut sub)? {
                let st = sub.trim();
                if st.is_empty() || st.starts_with("----") {
                    break;
                }
                let mut cols = st.split_whitespace();
                if let (Some(sym), Some(sx), Some(sy), Some(sz)) =
                    (cols.next(), cols.next(), cols.next(), cols.next())
                    && let (Ok(el), Ok(x), Ok(y), Ok(z)) = (
                        Element::from_symbol(sym),
                        sx.parse::<f64>(),
                        sy.parse::<f64>(),
                        sz.parse::<f64>(),
                    )
                {
                    mol.add_atom(Atom::new(el, [x, y, z]));
                }
            }
            if !mol.atoms.is_empty() {
                frames.push(mol);
            }
            continue;
        }

        if let Some(rhs) = trimmed.strip_prefix("FINAL SINGLE POINT ENERGY")
            && let Some(e) = rhs
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<f64>().ok())
        {
            scf_energies_ha.push(e);
            if let Some(last) = frames.last_mut() {
                last.metadata.energy_hartree = Some(e);
            }
            optimization_steps.push(OptimizationStep {
                step_index: optimization_steps.len() + 1,
                scf_energy_ha: Some(e),
                max_force: None,
                rms_force: None,
            });
            continue;
        }

        if trimmed == "MULLIKEN ATOMIC CHARGES" {
            let _ = next_line(&mut reader, &mut sub); // ----
            let mut charges = Vec::new();
            while next_line(&mut reader, &mut sub)? {
                let st = sub.trim();
                if st.is_empty() || st.starts_with("Sum of atomic charges") {
                    break;
                }
                if let Some((_, rhs)) = st.split_once(':')
                    && let Ok(q) = rhs.trim().parse::<f64>()
                {
                    charges.push(q);
                }
            }
            if !charges.is_empty() {
                last_mulliken = charges;
            }
            continue;
        }

        if trimmed == "VIBRATIONAL FREQUENCIES" {
            while next_line(&mut reader, &mut sub)? {
                let st = sub.trim();
                if st.is_empty() && !normal_modes.is_empty() {
                    break;
                }
                if st.starts_with("----") || st.starts_with("Scaling factor") {
                    continue;
                }
                if let Some((idx_s, rest)) = st.split_once(':')
                    && let Ok(idx) = idx_s.trim().parse::<usize>()
                    && let Some(freq) = rest
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse::<f64>().ok())
                    && freq.abs() > 1e-3
                {
                    if let Some(existing) = normal_modes.iter_mut().find(|m| m.index == idx) {
                        existing.frequency_cm1 = freq;
                    } else {
                        normal_modes.push(NormalMode {
                            index: idx,
                            symmetry: String::new(),
                            frequency_cm1: freq,
                            reduced_mass: None,
                            force_constant: None,
                            ir_intensity: None,
                            raman_activity: None,
                            vcd_rot_strength: None,
                            displacements: Vec::new(),
                        });
                    }
                }
            }
            continue;
        }

        if trimmed == "IR SPECTRUM" {
            while next_line(&mut reader, &mut sub)? {
                let st = sub.trim();
                if st.starts_with("----") || st.starts_with("Mode") || st.starts_with("cm**-1") {
                    continue;
                }
                if st.is_empty() {
                    if !normal_modes.is_empty() {
                        break;
                    }
                    continue;
                }
                if let Some((idx_s, rest)) = st.split_once(':')
                    && let Ok(idx) = idx_s.trim().parse::<usize>()
                {
                    let toks: Vec<&str> = rest.split_whitespace().collect();
                    // ORCA IR SPECTRUM: freq  eps  Int(km/mol)  T**2 ...
                    if let Some(inten) = toks.get(2).and_then(|s| s.parse::<f64>().ok())
                        && let Some(mode) = normal_modes.iter_mut().find(|m| m.index == idx)
                    {
                        mode.ir_intensity = Some(inten);
                    }
                }
            }
            continue;
        }

        if trimmed == "NORMAL MODES" {
            let n_atoms = frames.last().map(|m| m.atoms.len()).unwrap_or(0);
            let n_coords = n_atoms * 3;
            while next_line(&mut reader, &mut sub)? {
                let st = sub.trim();
                if st.is_empty() && !normal_modes.iter().any(|m| !m.displacements.is_empty()) {
                    continue;
                }
                if st.starts_with("----") || st.starts_with("These modes") {
                    continue;
                }
                if st.is_empty() {
                    break;
                }
                let hdr_cols: Vec<usize> = st
                    .split_whitespace()
                    .filter_map(|t| t.parse::<usize>().ok())
                    .collect();
                if hdr_cols.is_empty() {
                    break;
                }
                let mut block = vec![vec![0.0_f64; hdr_cols.len()]; n_coords.max(1)];
                let mut rows_read = 0usize;
                while next_line(&mut reader, &mut sub)? {
                    let rt = sub.trim();
                    if rt.is_empty() {
                        break;
                    }
                    let mut cols = rt.split_whitespace();
                    let Some(row_idx) = cols.next().and_then(|s| s.parse::<usize>().ok()) else {
                        break;
                    };
                    if row_idx >= block.len() {
                        block.resize(row_idx + 1, vec![0.0; hdr_cols.len()]);
                    }
                    for (j, tok) in cols.enumerate().take(hdr_cols.len()) {
                        if let Ok(v) = tok.parse::<f64>() {
                            block[row_idx][j] = v;
                        }
                    }
                    rows_read = rows_read.max(row_idx + 1);
                    if rows_read >= n_coords && n_coords > 0 {
                        // check if another row follows cleanly on next block
                    }
                }
                for (j, &mode_idx) in hdr_cols.iter().enumerate() {
                    if let Some(m) = normal_modes.iter_mut().find(|m| m.index == mode_idx) {
                        let atoms_count = rows_read / 3;
                        let mut disps = Vec::with_capacity(atoms_count);
                        for a in 0..atoms_count {
                            disps.push([block[a * 3][j], block[a * 3 + 1][j], block[a * 3 + 2][j]]);
                        }
                        m.displacements = disps;
                    }
                }
            }
            continue;
        }

        if trimmed.starts_with("ABSORPTION SPECTRUM VIA TRANSITION ELECTRIC DIPOLE MOMENTS") {
            while next_line(&mut reader, &mut sub)? {
                let st = sub.trim();
                if st.starts_with("----") || st.starts_with("State") || st.starts_with("Energy") {
                    continue;
                }
                if st.is_empty() {
                    if !excited_states.is_empty() {
                        break;
                    }
                    continue;
                }
                let toks: Vec<&str> = st.split_whitespace().collect();
                // Typical ORCA format: State  Energy(cm-1)  Wavelength(nm)  fosc  D2 ...
                if toks.len() >= 4
                    && let (Ok(st_idx), Ok(e_cm1), Ok(wl_nm), Ok(fosc)) = (
                        toks[0].parse::<usize>(),
                        toks[1].parse::<f64>(),
                        toks[2].parse::<f64>(),
                        toks[3].parse::<f64>(),
                    )
                {
                    let e_ev = e_cm1 * (HARTREE_TO_EV / 219_474.631_37);
                    excited_states.push(ElectronicTransition {
                        state_index: st_idx,
                        multiplicity_symmetry: "Singlet".into(),
                        energy_ev: e_ev,
                        wavelength_nm: wl_nm,
                        oscillator_strength: fosc,
                        spin_squared: None,
                        rotatory_strength_cgs: None,
                    });
                }
            }
            continue;
        }

        if let Some(rhs) = trimmed.strip_prefix("Total Dipole Moment")
            && let Some((_, vec_str)) = rhs.split_once(':')
        {
            let nums: Vec<f64> = vec_str
                .split_whitespace()
                .filter_map(|s| s.parse::<f64>().ok())
                .collect();
            if nums.len() >= 3 {
                // Convert a.u. -> Debye (1 a.u. = 2.5417464 Debye)
                let au2d = 2.541_746_4;
                dipole_debye = Some([nums[0] * au2d, nums[1] * au2d, nums[2] * au2d]);
            }
            continue;
        }
        if let Some(rhs) = trimmed.strip_prefix("Magnitude (Debye)")
            && let Some(val) = rhs
                .split(':')
                .nth(1)
                .and_then(|s| s.trim().parse::<f64>().ok())
        {
            dipole_total_debye = Some(val);
            continue;
        }

        if trimmed.contains("ORCA TERMINATED NORMALLY") {
            normal_termination = true;
        }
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
        route: Some("ORCA Output".into()),
        normal_termination,
        group,
        scf_energies_ha,
        optimization_steps,
        pes_scan_points: Vec::new(),
        normal_modes,
        anharmonic_fundamentals: Vec::new(),
        nmr_shieldings: Vec::new(),
        excited_states,
        ord_rotations: Vec::new(),
        pcm_summary: None,
        dipole_debye,
        dipole_total_debye,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    #[test]
    fn parses_synthetic_orca_opt_freq_tddft_output() {
        let orca_out = "\
                                 *****************
                                 * O   R   C   A *
                                 *****************
Total Charge           Charge          ....    0
Multiplicity           Mult            ....    1
---------------------------------
CARTESIAN COORDINATES (ANGSTROEM)
---------------------------------
  O      0.000000    0.000000    0.117300
  H      0.000000    0.757200   -0.469200
  H      0.000000   -0.757200   -0.469200

FINAL SINGLE POINT ENERGY     -76.3421987654
MULLIKEN ATOMIC CHARGES
-----------------------
   0 O :   -0.642000
   1 H :    0.321000
   2 H :    0.321000
Sum of atomic charges:    0.0000000

Total Dipole Moment    :      0.00000       0.00000      -0.72000
Magnitude (Debye)      :      1.83006

VIBRATIONAL FREQUENCIES
-----------------------
   0:       0.00 cm**-1
   6:    1625.40 cm**-1
   7:    3750.10 cm**-1

IR SPECTRUM
-----------
 Mode   freq       eps      Int      T**2         TX        TY        TZ
  6:   1625.40   0.012345  68.42  0.001234  ( 0.000000  0.000000  0.035128)
  7:   3750.10   0.005432  24.15  0.000412  ( 0.000000  0.020298  0.000000)

ABSORPTION SPECTRUM VIA TRANSITION ELECTRIC DIPOLE MOMENTS
---------------------------------------------------------------------------------
State   Energy    Wavelength  fosc         T2        TX        TY        TZ
        (cm-1)      (nm)                 (au**2)    (au)      (au)      (au)
---------------------------------------------------------------------------------
   1   52100.0    191.9      0.0421000   0.264     0.00      0.51      0.00

                             ****ORCA TERMINATED NORMALLY****
";
        let data =
            crate::parse_log_reader(BufReader::new(orca_out.as_bytes()), "orca_water").unwrap();
        assert!(data.normal_termination);
        assert_eq!(data.scf_energies_ha.len(), 1);
        assert!((data.scf_energies_ha[0] + 76.3421987654).abs() < 1e-8);
        let mol = data.group.active().unwrap();
        assert_eq!(mol.atoms.len(), 3);
        assert_eq!(
            mol.atoms[0].partial_charges.get(&ChargeModel::Mulliken),
            Some(&-0.642)
        );
        assert_eq!(data.normal_modes.len(), 2);
        assert_eq!(data.normal_modes[0].ir_intensity, Some(68.42));
        assert_eq!(data.excited_states.len(), 1);
        assert!((data.excited_states[0].wavelength_nm - 191.9).abs() < 1e-2);
        assert_eq!(data.dipole_total_debye, Some(1.83006));
    }
}
