#![forbid(unsafe_code)]
//! Scientific spectra broadening (IR/Raman/Anharmonic/UV-Vis/NMR), Boltzmann-weighted
//! conformational Mixture Editor, 3D PES/Waterfall graph meshes, and publication SVG export.

pub mod graph_3d;

pub use graph_3d::{
    Surface3DMesh, build_pes_3d_surface, build_waterfall_3d_surface, colormap_viridis_like,
    sample_demo_pes_2d,
};

use gaussian_output_parser::{ElectronicTransition, GaussianLogData, NmrShielding};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use vibration_viewer::ScaledMode;

const HARTREE_TO_KJ_MOL: f64 = 2_625.499_639_479_9;
const GAS_CONST_KJ_MOL_K: f64 = 0.008_314_462_618;
const EV_NM_CONST: f64 = 1_239.841_984_332;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineShape {
    Lorentzian,
    Gaussian,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StickPeak {
    pub position: f64,
    pub intensity: f64,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpectrumSeries {
    pub name: String,
    pub x_label: String,
    pub y_label: String,
    pub invert_x: bool,
    pub curve: Vec<[f64; 2]>,
    pub sticks: Vec<StickPeak>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MixtureComponent {
    pub label: String,
    pub energy_ha: f64,
    pub degeneracy: usize,
    pub manual_weight: Option<f64>,
    pub series: SpectrumSeries,
}

#[must_use]
pub fn broaden_peaks(
    sticks: &[StickPeak],
    x_min: f64,
    x_max: f64,
    step: f64,
    fwhm: f64,
    shape: LineShape,
) -> Vec<[f64; 2]> {
    let step = step.max(0.01);
    let fwhm = fwhm.max(0.05);
    let hwhm = fwhm * 0.5;
    let hwhm2 = hwhm * hwhm;
    let inv_w2 = (4.0 * std::f64::consts::LN_2) / (fwhm * fwhm);
    let n_pts = (((x_max - x_min).max(step)) / step).round() as usize + 1;
    let mut curve: Vec<[f64; 2]> = (0..n_pts).map(|i| [x_min + i as f64 * step, 0.0]).collect();

    // Support window: Gaussian decays < 1e-77 past 8*FWHM; Lorentzian < 1e-4 past 60*FWHM.
    let cutoff = match shape {
        LineShape::Gaussian => fwhm * 8.0,
        LineShape::Lorentzian => fwhm * 60.0,
    };

    for s in sticks {
        if s.intensity == 0.0 {
            continue;
        }
        let lo = s.position - cutoff;
        let hi = s.position + cutoff;
        let start = if lo <= x_min {
            0
        } else {
            ((lo - x_min) / step).floor() as usize
        };
        let end = if hi >= x_max {
            n_pts.saturating_sub(1)
        } else {
            (((hi - x_min) / step).ceil() as usize).min(n_pts.saturating_sub(1))
        };
        if start > end {
            continue;
        }
        for pt in &mut curve[start..=end] {
            let dx = pt[0] - s.position;
            let dx2 = dx * dx;
            let contrib = match shape {
                LineShape::Lorentzian => hwhm2 / (dx2 + hwhm2),
                LineShape::Gaussian => (-inv_w2 * dx2).exp(),
            };
            pt[1] += s.intensity * contrib;
        }
    }
    curve
}

#[must_use]
pub fn ir_spectrum_from_modes(
    name: impl Into<String>,
    modes: &[ScaledMode],
    fwhm_cm1: f64,
    shape: LineShape,
) -> SpectrumSeries {
    let sticks: Vec<StickPeak> = modes
        .iter()
        .filter(|m| m.scaled_frequency_cm1 > 0.0)
        .map(|m| StickPeak {
            position: m.scaled_frequency_cm1,
            intensity: m.ir_intensity.max(0.0),
            label: format!(
                "Mode {} ({:.1} cm^-1)",
                m.index_1based, m.scaled_frequency_cm1
            ),
        })
        .collect();
    let curve = broaden_peaks(&sticks, 400.0, 4000.0, 4.0, fwhm_cm1, shape);
    SpectrumSeries {
        name: name.into(),
        x_label: "Wavenumber (cm^-1)".into(),
        y_label: "IR Intensity (km/mol)".into(),
        invert_x: true,
        curve,
        sticks,
    }
}

#[must_use]
pub fn raman_spectrum_from_modes(
    name: impl Into<String>,
    modes: &[ScaledMode],
    fwhm_cm1: f64,
    shape: LineShape,
) -> SpectrumSeries {
    let sticks: Vec<StickPeak> = modes
        .iter()
        .filter(|m| m.scaled_frequency_cm1 > 0.0)
        .map(|m| StickPeak {
            position: m.scaled_frequency_cm1,
            intensity: m.raman_activity.max(0.0),
            label: format!(
                "Mode {} ({:.1} cm^-1)",
                m.index_1based, m.scaled_frequency_cm1
            ),
        })
        .collect();
    let curve = broaden_peaks(&sticks, 400.0, 4000.0, 4.0, fwhm_cm1, shape);
    SpectrumSeries {
        name: name.into(),
        x_label: "Raman Shift (cm^-1)".into(),
        y_label: "Raman Activity (A^4/amu)".into(),
        invert_x: true,
        curve,
        sticks,
    }
}

/// Computes signed Vibrational Circular Dichroism (VCD) spectra from `Rot. str.` values.
#[must_use]
pub fn vcd_spectrum(
    name: impl Into<String>,
    modes: &[gaussian_output_parser::NormalMode],
    scale_factor: f64,
    fwhm_cm1: f64,
    shape: LineShape,
) -> SpectrumSeries {
    let sticks: Vec<StickPeak> = modes
        .iter()
        .filter(|m| m.frequency_cm1 > 0.0)
        .filter_map(|m| {
            let rot = m.vcd_rot_strength?;
            Some(StickPeak {
                position: m.frequency_cm1 * scale_factor,
                intensity: rot,
                label: format!(
                    "Mode {} ({:.1} cm^-1)",
                    m.index,
                    m.frequency_cm1 * scale_factor
                ),
            })
        })
        .collect();
    let curve = broaden_peaks(&sticks, 400.0, 4000.0, 4.0, fwhm_cm1, shape);
    SpectrumSeries {
        name: name.into(),
        x_label: "Wavenumber (cm^-1)".into(),
        y_label: "VCD Rot. Strength (10^-44 esu^2 cm^2)".into(),
        invert_x: true,
        curve,
        sticks,
    }
}

#[must_use]
pub fn anharmonic_ir_from_log(
    log: &GaussianLogData,
    fwhm_cm1: f64,
    shape: LineShape,
) -> Option<SpectrumSeries> {
    if log.anharmonic_fundamentals.is_empty() {
        return None;
    }
    // Match each anharmonic fundamental frequency to the closest harmonic mode's IR intensity.
    let mut sticks = Vec::with_capacity(log.anharmonic_fundamentals.len());
    for band in &log.anharmonic_fundamentals {
        let best_ir = log
            .normal_modes
            .iter()
            .min_by(|a, b| {
                (a.frequency_cm1 - band.harmonic_cm1)
                    .abs()
                    .total_cmp(&(b.frequency_cm1 - band.harmonic_cm1).abs())
            })
            .and_then(|m| m.ir_intensity)
            .unwrap_or(10.0);
        if band.anharmonic_cm1 > 0.0 {
            sticks.push(StickPeak {
                position: band.anharmonic_cm1,
                intensity: best_ir.max(0.0),
                label: format!("{} ({:.1} cm^-1)", band.mode_label, band.anharmonic_cm1),
            });
        }
    }
    let curve = broaden_peaks(&sticks, 400.0, 4000.0, 4.0, fwhm_cm1, shape);
    Some(SpectrumSeries {
        name: "Anharmonic IR (VPT2)".into(),
        x_label: "Wavenumber (cm^-1)".into(),
        y_label: "IR Intensity (km/mol)".into(),
        invert_x: true,
        curve,
        sticks,
    })
}

#[must_use]
pub fn uv_vis_spectrum(
    name: impl Into<String>,
    transitions: &[ElectronicTransition],
    x_min_nm: f64,
    x_max_nm: f64,
    hwhm_ev: f64,
) -> SpectrumSeries {
    electronic_spectrum_impl(name, transitions, x_min_nm, x_max_nm, hwhm_ev, false)
}

/// Computes signed Electronic Circular Dichroism (ECD) spectra from TD-DFT rotatory strengths `R`.
#[must_use]
pub fn ecd_spectrum(
    name: impl Into<String>,
    transitions: &[ElectronicTransition],
    x_min_nm: f64,
    x_max_nm: f64,
    hwhm_ev: f64,
) -> SpectrumSeries {
    electronic_spectrum_impl(name, transitions, x_min_nm, x_max_nm, hwhm_ev, true)
}

fn electronic_spectrum_impl(
    name: impl Into<String>,
    transitions: &[ElectronicTransition],
    x_min_nm: f64,
    x_max_nm: f64,
    hwhm_ev: f64,
    is_ecd: bool,
) -> SpectrumSeries {
    let hwhm_ev = hwhm_ev.max(0.05);
    let sticks: Vec<StickPeak> = transitions
        .iter()
        .filter(|t| t.wavelength_nm > 0.0)
        .filter_map(|t| {
            let intensity = if is_ecd {
                t.rotatory_strength_cgs?
            } else {
                t.oscillator_strength * 40_000.0
            };
            let label = if is_ecd {
                format!(
                    "S{} ({:.1} nm, R={:.2})",
                    t.state_index, t.wavelength_nm, intensity
                )
            } else {
                format!(
                    "S{} ({:.1} nm, f={:.3})",
                    t.state_index, t.wavelength_nm, t.oscillator_strength
                )
            };
            Some(StickPeak {
                position: t.wavelength_nm,
                intensity,
                label,
            })
        })
        .collect();

    let step = 1.0_f64;
    let n_pts = (((x_max_nm - x_min_nm).max(step)) / step).round() as usize + 1;
    let ln2 = std::f64::consts::LN_2;
    let curve: Vec<[f64; 2]> = (0..n_pts)
        .map(|i| {
            let nm = x_min_nm + i as f64 * step;
            let e_ev = EV_NM_CONST / nm.max(1.0);
            let mut val = 0.0_f64;
            for t in transitions {
                let amp = if is_ecd {
                    t.rotatory_strength_cgs.unwrap_or(0.0)
                } else {
                    t.oscillator_strength * 40_000.0
                };
                if amp == 0.0 {
                    continue;
                }
                let de = e_ev - t.energy_ev;
                let gauss = (-ln2 * (de / hwhm_ev).powi(2)).exp();
                val += amp * gauss;
            }
            [nm, val]
        })
        .collect();

    SpectrumSeries {
        name: name.into(),
        x_label: "Wavelength (nm)".into(),
        y_label: if is_ecd {
            "Rotatory Strength R (10^-40 cgs)".into()
        } else {
            "Molar Absorptivity (L/(mol*cm))".into()
        },
        invert_x: false,
        curve,
        sticks,
    }
}

/// Computes NMR chemical shifts `delta = sigma_ref - sigma_calc` for a selected nucleus (`"C"`, `"H"`, etc.).
#[must_use]
pub fn nmr_spectrum(
    name: impl Into<String>,
    shieldings: &[NmrShielding],
    element_symbol: &str,
    tms_reference_ppm: f64,
    fwhm_ppm: f64,
    shape: LineShape,
) -> SpectrumSeries {
    let sticks: Vec<StickPeak> = shieldings
        .iter()
        .filter(|s| s.element_symbol.eq_ignore_ascii_case(element_symbol))
        .map(|s| {
            let delta = tms_reference_ppm - s.isotropic_ppm;
            StickPeak {
                position: delta,
                intensity: 1.0,
                label: format!(
                    "{}{} ({:.2} ppm)",
                    s.element_symbol, s.atom_index_1based, delta
                ),
            }
        })
        .collect();

    let (x_min, x_max, step) = if element_symbol.eq_ignore_ascii_case("H") {
        (-1.0, 14.0, 0.02)
    } else if element_symbol.eq_ignore_ascii_case("C") {
        (-10.0, 220.0, 0.25)
    } else {
        let min_s = sticks
            .iter()
            .map(|s| s.position)
            .fold(f64::INFINITY, f64::min);
        let max_s = sticks
            .iter()
            .map(|s| s.position)
            .fold(f64::NEG_INFINITY, f64::max);
        if min_s.is_finite() {
            (min_s - 20.0, max_s + 20.0, 0.5)
        } else {
            (-10.0, 200.0, 0.5)
        }
    };

    let curve = broaden_peaks(&sticks, x_min, x_max, step, fwhm_ppm, shape);
    SpectrumSeries {
        name: name.into(),
        x_label: format!("{element_symbol} Chemical Shift (ppm)"),
        y_label: "Relative Intensity".into(),
        invert_x: true,
        curve,
        sticks,
    }
}

/// Evaluates normalized Boltzmann populations at `temperature_k` (K), honoring `manual_weight` if all manual.
#[must_use]
pub fn boltzmann_weights(components: &[MixtureComponent], temperature_k: f64) -> Vec<f64> {
    if components.is_empty() {
        return Vec::new();
    }
    if components.iter().all(|c| c.manual_weight.is_some()) {
        let raw: Vec<f64> = components
            .iter()
            .map(|c| c.manual_weight.unwrap_or(0.0).max(0.0))
            .collect();
        let sum: f64 = raw.iter().sum();
        return if sum > 1e-12 {
            raw.into_iter().map(|w| w / sum).collect()
        } else {
            vec![1.0 / components.len() as f64; components.len()]
        };
    }

    let t = temperature_k.max(1.0);
    let min_e = components
        .iter()
        .map(|c| c.energy_ha)
        .fold(f64::INFINITY, f64::min);
    let kt = GAS_CONST_KJ_MOL_K * t;
    let raw: Vec<f64> = components
        .iter()
        .map(|c| {
            let d_kj = (c.energy_ha - min_e) * HARTREE_TO_KJ_MOL;
            (c.degeneracy.max(1) as f64) * (-d_kj / kt).exp()
        })
        .collect();
    let sum: f64 = raw.iter().sum::<f64>().max(1e-30);
    raw.into_iter().map(|w| w / sum).collect()
}

/// Blends multiple spectra by Boltzmann populations onto the first component's X grid.
#[must_use]
pub fn mix_spectra(components: &[MixtureComponent], temperature_k: f64) -> Option<SpectrumSeries> {
    let first = components.first()?;
    if first.series.curve.is_empty() {
        return None;
    }
    let weights = boltzmann_weights(components, temperature_k);
    let mut mixed_curve = vec![[0.0_f64; 2]; first.series.curve.len()];
    for (idx, &[x, _]) in first.series.curve.iter().enumerate() {
        let mut y_acc = 0.0_f64;
        for (comp, &w) in components.iter().zip(&weights) {
            y_acc += w * sample_curve_linear(&comp.series.curve, x);
        }
        mixed_curve[idx] = [x, y_acc];
    }

    let mut mixed_sticks = Vec::new();
    for (comp, &w) in components.iter().zip(&weights) {
        for s in &comp.series.sticks {
            mixed_sticks.push(StickPeak {
                position: s.position,
                intensity: s.intensity * w,
                label: format!("{} ({:.0}%): {}", comp.label, w * 100.0, s.label),
            });
        }
    }

    Some(SpectrumSeries {
        name: format!("Boltzmann Mixture ({temperature_k:.1} K)"),
        x_label: first.series.x_label.clone(),
        y_label: first.series.y_label.clone(),
        invert_x: first.series.invert_x,
        curve: mixed_curve,
        sticks: mixed_sticks,
    })
}

fn sample_curve_linear(curve: &[[f64; 2]], x: f64) -> f64 {
    if curve.is_empty() {
        return 0.0;
    }
    if x <= curve[0][0] {
        return curve[0][1];
    }
    let last = curve[curve.len() - 1];
    if x >= last[0] {
        return last[1];
    }
    let idx = curve.partition_point(|pt| pt[0] < x);
    if idx == 0 {
        return curve[0][1];
    }
    let [x0, y0] = curve[idx - 1];
    let [x1, y1] = curve[idx];
    let dx = x1 - x0;
    if dx.abs() < 1e-12 {
        y0
    } else {
        y0 + (y1 - y0) * ((x - x0) / dx)
    }
}

/// Renders one or more `SpectrumSeries` into a crisp publication SVG figure.
#[must_use]
pub fn export_spectra_svg(
    series_list: &[&SpectrumSeries],
    title: &str,
    width: f32,
    height: f32,
) -> String {
    let ml = 68.0_f32;
    let mr = 28.0_f32;
    let mt = 40.0_f32;
    let mb = 52.0_f32;
    let pw = (width - ml - mr).max(100.0);
    let ph = (height - mt - mb).max(80.0);

    let mut x_min = f64::INFINITY;
    let mut x_max = f64::NEG_INFINITY;
    let mut y_max = 1e-6_f64;
    for s in series_list {
        for &[x, y] in &s.curve {
            x_min = x_min.min(x);
            x_max = x_max.max(x);
            y_max = y_max.max(y);
        }
    }
    if !x_min.is_finite() {
        x_min = 0.0;
        x_max = 1.0;
    }
    if (x_max - x_min).abs() < 1e-6 {
        x_max = x_min + 1.0;
    }
    y_max *= 1.08;
    let invert_x = series_list.first().is_some_and(|s| s.invert_x);

    let map_x = |x: f64| -> f32 {
        let t = ((x - x_min) / (x_max - x_min)) as f32;
        let u = if invert_x { 1.0 - t } else { t };
        ml + u * pw
    };
    let map_y = |y: f64| -> f32 {
        let t = (y / y_max).clamp(0.0, 1.0) as f32;
        mt + ph * (1.0 - t)
    };

    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">\n\
         <rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>\n\
         <text x=\"{:.1}\" y=\"24\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"15\" font-weight=\"bold\" fill=\"#111827\">{}</text>\n\
         <rect x=\"{ml}\" y=\"{mt}\" width=\"{pw}\" height=\"{ph}\" fill=\"none\" stroke=\"#374151\" stroke-width=\"1.2\"/>\n",
        ml + pw * 0.5,
        escape_xml(title)
    );

    let palette = ["#1d4ed8", "#dc2626", "#059669", "#7c3aed", "#d97706"];
    for (idx, s) in series_list.iter().enumerate() {
        let col = palette[idx % palette.len()];
        if !s.curve.is_empty() {
            svg.push_str("<polyline fill=\"none\" stroke=\"");
            svg.push_str(col);
            svg.push_str("\" stroke-width=\"1.8\" points=\"");
            for (pi, &[x, y]) in s.curve.iter().enumerate() {
                if pi > 0 {
                    svg.push(' ');
                }
                let _ = write!(svg, "{:.1},{:.1}", map_x(x), map_y(y));
            }
            svg.push_str("\"/>\n");
        }
        let ly = mt + 14.0 + idx as f32 * 16.0;
        let _ = writeln!(
            svg,
            "<line x1=\"{:.1}\" y1=\"{ly:.1}\" x2=\"{:.1}\" y2=\"{ly:.1}\" stroke=\"{col}\" stroke-width=\"2.2\"/>\n\
             <text x=\"{:.1}\" y=\"{:.1}\" font-family=\"sans-serif\" font-size=\"11\" fill=\"#111827\">{}</text>",
            ml + pw - 160.0,
            ml + pw - 140.0,
            ml + pw - 134.0,
            ly + 4.0,
            escape_xml(&s.name)
        );
    }

    if let Some(first) = series_list.first() {
        let _ = writeln!(
            svg,
            "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"12\" fill=\"#111827\">{}</text>",
            ml + pw * 0.5,
            height - 12.0,
            escape_xml(&first.x_label)
        );
    }

    svg.push_str("</svg>\n");
    svg
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use gaussian_output_parser::{parse_log_file, parse_log_reader};
    use std::path::Path;
    use vibration_viewer::scale_modes;

    #[test]
    fn harmonic_ir_spectrum_from_water_example() {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/water_freq.log");
        let log = parse_log_file(&sample).unwrap();
        let scaled = scale_modes(&log.normal_modes, 0.968);
        let ir = ir_spectrum_from_modes("Water Harmonic", &scaled, 18.0, LineShape::Lorentzian);
        assert_eq!(ir.sticks.len(), 3);
        assert!(ir.curve.len() > 800);

        let svg = export_spectra_svg(&[&ir], "Water IR", 900.0, 500.0);
        assert!(svg.contains("<svg") && svg.contains("polyline"));
    }

    #[test]
    fn boltzmann_mixture_and_nmr_uv_vis() {
        let log_txt = "\
 SCF GIAO Magnetic shielding tensor (ppm):
    1  C    Isotropic =    50.0   Anisotropy = 10.0
    2  H    Isotropic =    29.5   Anisotropy = 4.0
 Leave Link 1002
 Excited State   1:      Singlet-A      4.50 eV  275.52 nm  f=0.1200  <S**2>=0.000
";
        let log = parse_log_reader(std::io::BufReader::new(log_txt.as_bytes()), "test").unwrap();
        let nmr = nmr_spectrum(
            "13C NMR",
            &log.nmr_shieldings,
            "C",
            184.0,
            1.0,
            LineShape::Lorentzian,
        );
        assert!((nmr.sticks[0].position - 134.0).abs() < 1e-6);

        let uv = uv_vis_spectrum("UV-Vis", &log.excited_states, 180.0, 400.0, 0.3);
        let peak_y = uv.curve.iter().map(|p| p[1]).fold(0.0_f64, f64::max);
        assert!(peak_y > 4000.0);

        let m1 = MixtureComponent {
            label: "Conf A".into(),
            energy_ha: -100.000,
            degeneracy: 1,
            manual_weight: None,
            series: uv.clone(),
        };
        let m2 = MixtureComponent {
            label: "Conf B".into(),
            energy_ha: -99.995, // ~13.1 kJ/mol higher -> small Boltzmann population at 298 K
            degeneracy: 1,
            manual_weight: None,
            series: uv,
        };
        let w = boltzmann_weights(&[m1.clone(), m2.clone()], 298.15);
        assert!(w[0] > 0.99 && (w[0] + w[1] - 1.0).abs() < 1e-9);
        let mixed = mix_spectra(&[m1, m2], 298.15).unwrap();
        assert_eq!(mixed.sticks.len(), 2);

        let (xs, ys, es) = sample_demo_pes_2d(10, 10);
        let mesh = build_pes_3d_surface(&xs, &ys, &es, "Phi (deg)", "Psi (deg)");
        assert_eq!(mesh.vertices.len(), 100);
        assert_eq!(mesh.indices.len(), 9 * 9 * 6);
        assert!(mesh.val_max > 0.5);
    }
}
