//! Comprehensive Results & Spectra UI: IR (Harmonic & Anharmonic), Raman,
//! SCF/Optimization convergence, TD-DFT UV-Vis, GIAO NMR, Boltzmann Mixture Editor,
//! and FCHK Mass-Weighted Hessian Isotopologue Analyzer.

use std::hash::{Hash, Hasher};

use egui::Ui;
use egui_extras::{Column, TableBuilder};
use egui_plot::{Line, Plot, PlotPoints};
use gaussian_output_parser::NormalMode;
use spectra_viewer::{
    LineShape, MixtureComponent, SpectrumSeries, anharmonic_ir_from_log, boltzmann_weights,
    ecd_spectrum, export_spectra_svg, ir_spectrum_from_modes, mix_spectra, nmr_spectrum,
    raman_spectrum_from_modes, uv_vis_spectrum, vcd_spectrum,
};
use vibration_viewer::{default_atomic_masses, recalculate_isotopologue_modes, scale_modes};

use crate::WorkbenchState;
use crate::graph_3d_ui::draw_3d_results_graph;
use crate::help_system::{HelpTopic, with_tip};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpectraSubTab {
    IrRaman,
    ScfOpt,
    UvVis,
    Nmr,
    Mixture,
    Isotopologues,
    Graph3D,
}

pub struct SpectraUiState {
    pub subtab: SpectraSubTab,
    pub freq_scale: f64,
    pub fwhm_cm1: f64,
    pub line_shape: LineShape,
    pub show_anharmonic: bool,
    pub show_raman: bool,
    pub show_vcd: bool,
    pub traj_playing: bool,
    pub traj_fps: f32,
    pub traj_accum: f32,
    pub uv_hwhm_ev: f64,
    pub uv_min_nm: f64,
    pub uv_max_nm: f64,
    pub nmr_element: String,
    pub nmr_ref_ppm: f64,
    pub nmr_fwhm_ppm: f64,
    pub mixture_temp_k: f64,
    pub mixture: Vec<MixtureComponent>,
    pub custom_masses: Vec<f64>,
    pub isotopologue_modes: Vec<NormalMode>,
    pub ir_cache: Option<(u64, Vec<vibration_viewer::ScaledMode>, Vec<SpectrumSeries>)>,
    pub uv_cache: Option<(u64, SpectrumSeries)>,
    pub nmr_cache: Option<(u64, SpectrumSeries)>,
    pub mix_cache: Option<(u64, Vec<f64>, Option<SpectrumSeries>)>,
}

impl Default for SpectraUiState {
    fn default() -> Self {
        Self {
            subtab: SpectraSubTab::IrRaman,
            freq_scale: 1.0,
            fwhm_cm1: 20.0,
            line_shape: LineShape::Lorentzian,
            show_anharmonic: true,
            show_raman: false,
            show_vcd: false,
            traj_playing: false,
            traj_fps: 6.0,
            traj_accum: 0.0,
            uv_hwhm_ev: 0.30,
            uv_min_nm: 150.0,
            uv_max_nm: 750.0,
            nmr_element: "C".into(),
            nmr_ref_ppm: 184.0,
            nmr_fwhm_ppm: 1.5,
            mixture_temp_k: 298.15,
            mixture: Vec::new(),
            custom_masses: Vec::new(),
            isotopologue_modes: Vec::new(),
            ir_cache: None,
            uv_cache: None,
            nmr_cache: None,
            mix_cache: None,
        }
    }
}

pub fn draw_results_and_spectra(ui: &mut Ui, state: &mut WorkbenchState) {
    ui.horizontal_wrapped(|ui| {
        for (tab, lbl, topic) in [
            (
                SpectraSubTab::IrRaman,
                "IR / Raman / Vibrations",
                HelpTopic::IrRamanAnharmonic,
            ),
            (
                SpectraSubTab::ScfOpt,
                "SCF / Opt",
                HelpTopic::MoleculeGroupTable,
            ),
            (
                SpectraSubTab::UvVis,
                "UV-Vis (TD-DFT)",
                HelpTopic::UvVisAndNmr,
            ),
            (SpectraSubTab::Nmr, "NMR (GIAO)", HelpTopic::UvVisAndNmr),
            (
                SpectraSubTab::Mixture,
                "Mixture Editor",
                HelpTopic::MixtureEditor,
            ),
            (
                SpectraSubTab::Isotopologues,
                "Isotopologues (Hessian)",
                HelpTopic::IsotopologueHessian,
            ),
            (
                SpectraSubTab::Graph3D,
                "3D Results Graph (PES / Waterfall)",
                HelpTopic::Graph3DResults,
            ),
        ] {
            let r = ui.selectable_value(&mut state.spectra_ui.subtab, tab, lbl);
            with_tip(&r, ui, topic, &mut state.help_ui);
        }
    });
    ui.separator();

    match state.spectra_ui.subtab {
        SpectraSubTab::IrRaman => draw_ir_raman(ui, state),
        SpectraSubTab::ScfOpt => draw_scf_opt(ui, state),
        SpectraSubTab::UvVis => draw_uv_vis(ui, state),
        SpectraSubTab::Nmr => draw_nmr(ui, state),
        SpectraSubTab::Mixture => draw_mixture(ui, state),
        SpectraSubTab::Isotopologues => draw_isotopologues(ui, state),
        SpectraSubTab::Graph3D => draw_3d_results_graph(ui, state),
    }
}

fn draw_ir_raman(ui: &mut Ui, state: &mut WorkbenchState) {
    let Some(log) = &state.active_log else {
        ui.label("Open a Gaussian `.log` / `.out` / `.log.gz` file to view normal modes, harmonic/anharmonic IR, and Raman spectra.");
        return;
    };

    let mut h = std::collections::hash_map::DefaultHasher::new();
    log.normal_modes.len().hash(&mut h);
    if let Some(m) = log.normal_modes.first() {
        m.frequency_cm1.to_bits().hash(&mut h);
    }
    log.anharmonic_fundamentals.len().hash(&mut h);
    state.spectra_ui.freq_scale.to_bits().hash(&mut h);
    state.spectra_ui.fwhm_cm1.to_bits().hash(&mut h);
    (state.spectra_ui.line_shape as u8).hash(&mut h);
    state.spectra_ui.show_raman.hash(&mut h);
    state.spectra_ui.show_vcd.hash(&mut h);
    state.spectra_ui.show_anharmonic.hash(&mut h);
    let sig = h.finish();

    if state
        .spectra_ui
        .ir_cache
        .as_ref()
        .is_none_or(|(s, _, _)| *s != sig)
    {
        let scaled = scale_modes(&log.normal_modes, state.spectra_ui.freq_scale);
        let mut series_to_plot: Vec<SpectrumSeries> = Vec::new();
        if !scaled.is_empty() {
            if state.spectra_ui.show_vcd {
                series_to_plot.push(vcd_spectrum(
                    "VCD",
                    &log.normal_modes,
                    state.spectra_ui.freq_scale,
                    state.spectra_ui.fwhm_cm1,
                    state.spectra_ui.line_shape,
                ));
            } else if state.spectra_ui.show_raman {
                series_to_plot.push(raman_spectrum_from_modes(
                    "Raman",
                    &scaled,
                    state.spectra_ui.fwhm_cm1,
                    state.spectra_ui.line_shape,
                ));
            } else {
                series_to_plot.push(ir_spectrum_from_modes(
                    "Harmonic IR",
                    &scaled,
                    state.spectra_ui.fwhm_cm1,
                    state.spectra_ui.line_shape,
                ));
                if state.spectra_ui.show_anharmonic
                    && let Some(anh) = anharmonic_ir_from_log(
                        log,
                        state.spectra_ui.fwhm_cm1,
                        state.spectra_ui.line_shape,
                    )
                {
                    series_to_plot.push(anh);
                }
            }
        }
        state.spectra_ui.ir_cache = Some((sig, scaled, series_to_plot));
    }
    let (_, ref scaled, ref series_to_plot) = *state.spectra_ui.ir_cache.as_ref().unwrap();

    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut state.animate_mode, "Animate Mode");
        ui.add(egui::Slider::new(&mut state.spectra_ui.freq_scale, 0.85..=1.10).text("Scale"));
        ui.add(egui::Slider::new(&mut state.spectra_ui.fwhm_cm1, 4.0..=60.0).text("FWHM cm⁻¹"));
        ui.checkbox(&mut state.spectra_ui.show_raman, "Raman");
        if log
            .normal_modes
            .iter()
            .any(|m| m.vcd_rot_strength.is_some())
        {
            ui.checkbox(&mut state.spectra_ui.show_vcd, "VCD");
        }
        if !state.spectra_ui.show_raman
            && !state.spectra_ui.show_vcd
            && !log.anharmonic_fundamentals.is_empty()
        {
            ui.checkbox(&mut state.spectra_ui.show_anharmonic, "Anharmonic Overlay");
        }
        ui.selectable_value(
            &mut state.spectra_ui.line_shape,
            LineShape::Lorentzian,
            "Lorentz",
        );
        ui.selectable_value(
            &mut state.spectra_ui.line_shape,
            LineShape::Gaussian,
            "Gauss",
        );

        if !series_to_plot.is_empty() && ui.button("Export SVG...").clicked() {
            let refs: Vec<&SpectrumSeries> = series_to_plot.iter().collect();
            export_svg_dialog(&refs, "Vibrational Spectrum", &mut state.status_message);
        }
        if let Some(first) = series_to_plot.first()
            && ui.button("+ Mixture").clicked()
        {
            let energy = log.scf_energies_ha.last().copied().unwrap_or(0.0);
            let label = format!(
                "Log #{} ({})",
                state.spectra_ui.mixture.len() + 1,
                first.name
            );
            state.spectra_ui.mixture.push(MixtureComponent {
                label,
                energy_ha: energy,
                degeneracy: 1,
                manual_weight: None,
                series: first.clone(),
            });
            state.status_message = "Added spectrum to Mixture Editor".into();
        }
    });

    ui.columns(2, |cols| {
        if !scaled.is_empty() {
            TableBuilder::new(&mut cols[0])
                .striped(true)
                .column(Column::auto().at_least(38.0))
                .column(Column::auto().at_least(86.0))
                .column(Column::remainder())
                .header(18.0, |mut h| {
                    h.col(|ui| {
                        ui.strong("Mode");
                    });
                    h.col(|ui| {
                        ui.strong("Freq (cm⁻¹)");
                    });
                    h.col(|ui| {
                        ui.strong("IR Inten");
                    });
                })
                .body(|body| {
                    body.rows(18.0, scaled.len(), |mut row| {
                        let idx = row.index();
                        let m = &scaled[idx];
                        let sel = state.selected_mode_index == Some(idx);
                        row.col(|ui| {
                            if ui
                                .selectable_label(sel, format!("{}", m.index_1based))
                                .clicked()
                            {
                                state.selected_mode_index = Some(idx);
                            }
                        });
                        row.col(|ui| {
                            ui.monospace(format!("{:.2}", m.scaled_frequency_cm1));
                        });
                        row.col(|ui| {
                            ui.monospace(format!("{:.2}", m.ir_intensity));
                        });
                    });
                });
        }

        if !series_to_plot.is_empty() {
            Plot::new("ir_raman_plot")
                .x_axis_label("Wavenumber (cm⁻¹)")
                .y_axis_label("Intensity")
                .label_formatter(plot_label_formatter("Wavenumber", "cm⁻¹", "Intensity", ""))
                .show(&mut cols[1], |plot_ui| {
                    for s in series_to_plot {
                        let pts: PlotPoints<'_> = s.curve.iter().copied().collect();
                        plot_ui.line(Line::new(&s.name, pts));
                    }
                });
        }
    });
}

fn draw_scf_opt(ui: &mut Ui, state: &mut WorkbenchState) {
    if let Some((total, cur_idx)) = state
        .active_group()
        .filter(|g| g.frames.len() > 1)
        .map(|g| (g.frames.len(), g.active_frame))
    {
        let mut idx = cur_idx + 1;
        let mut new_frame: Option<usize> = None;
        ui.horizontal_wrapped(|ui| {
            let play_lbl = if state.spectra_ui.traj_playing {
                "Pause Trajectory"
            } else {
                "Play Trajectory"
            };
            if ui.button(play_lbl).clicked() {
                state.spectra_ui.traj_playing = !state.spectra_ui.traj_playing;
            }
            if ui
                .add(egui::Slider::new(&mut idx, 1..=total).text("Frame"))
                .changed()
            {
                new_frame = Some(idx.saturating_sub(1).min(total - 1));
            }
            ui.add(egui::Slider::new(&mut state.spectra_ui.traj_fps, 1.0..=24.0).text("FPS"));
        });
        if let Some(nf) = new_frame
            && let Some(group) = state.active_group_mut()
        {
            group.active_frame = nf;
        }
        ui.separator();
    }

    let Some(log) = &state.active_log else {
        ui.label("Open a Gaussian `.log` / `.out` file to view SCF / optimization / IRC curves.");
        return;
    };
    ui.label(format!(
        "Termination: {} | SCF steps: {} | Opt steps: {} | PES Scan pts: {}",
        if log.normal_termination {
            "Normal"
        } else {
            "Incomplete"
        },
        log.scf_energies_ha.len(),
        log.optimization_steps.len(),
        log.pes_scan_points.len()
    ));
    if !log.pes_scan_points.is_empty() {
        let pts: PlotPoints<'_> = log
            .pes_scan_points
            .iter()
            .map(|p| {
                [
                    p.coord_values.first().copied().unwrap_or(p.step as f64),
                    p.scf_energy_ha,
                ]
            })
            .collect();
        Plot::new("pes_scan_1d_plot")
            .x_axis_label("Scan Coordinate")
            .y_axis_label("Energy (Hartree)")
            .label_formatter(plot_label_formatter("Coord", "", "Energy", "Ha"))
            .show(ui, |plot_ui| {
                plot_ui.line(Line::new("1D PES Scan", pts));
            });
    } else if !log.scf_energies_ha.is_empty() {
        let pts: PlotPoints<'_> = log
            .scf_energies_ha
            .iter()
            .enumerate()
            .map(|(i, &e)| [(i + 1) as f64, e])
            .collect();
        Plot::new("scf_opt_plot")
            .x_axis_label("Step")
            .y_axis_label("Energy (Hartree)")
            .label_formatter(plot_label_formatter("Step", "", "Energy", "Ha"))
            .show(ui, |plot_ui| {
                plot_ui.line(Line::new("SCF Energy", pts));
            });
    }
}

fn draw_uv_vis(ui: &mut Ui, state: &mut WorkbenchState) {
    let Some(log) = &state.active_log else {
        ui.label("Open a Gaussian TD-DFT `.log` / `.out` file with Excited State transitions.");
        return;
    };
    if log.excited_states.is_empty() {
        ui.label("No TD-DFT `Excited State` transitions were found in the active log.");
        return;
    }

    let mut h = std::collections::hash_map::DefaultHasher::new();
    log.excited_states.len().hash(&mut h);
    if let Some(es) = log.excited_states.first() {
        es.energy_ev.to_bits().hash(&mut h);
    }
    state.spectra_ui.uv_min_nm.to_bits().hash(&mut h);
    state.spectra_ui.uv_max_nm.to_bits().hash(&mut h);
    state.spectra_ui.uv_hwhm_ev.to_bits().hash(&mut h);
    let sig = h.finish();
    if state
        .spectra_ui
        .uv_cache
        .as_ref()
        .is_none_or(|(s, _)| *s != sig)
    {
        let uv = uv_vis_spectrum(
            "TD-DFT UV-Vis",
            &log.excited_states,
            state.spectra_ui.uv_min_nm,
            state.spectra_ui.uv_max_nm,
            state.spectra_ui.uv_hwhm_ev,
        );
        state.spectra_ui.uv_cache = Some((sig, uv));
    }
    let uv = &state.spectra_ui.uv_cache.as_ref().unwrap().1;

    let mut add_to_mix = false;
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::Slider::new(&mut state.spectra_ui.uv_hwhm_ev, 0.05..=0.8).text("HWHM (eV)"));
        if ui.button("Export SVG...").clicked() {
            export_svg_dialog(&[uv], "UV-Vis Spectrum", &mut state.status_message);
        }
        if ui.button("+ Mixture").clicked() {
            add_to_mix = true;
        }
    });
    if add_to_mix {
        let energy = log.scf_energies_ha.last().copied().unwrap_or(0.0);
        let series = uv.clone();
        state.spectra_ui.mixture.push(MixtureComponent {
            label: format!("TD-DFT #{}", state.spectra_ui.mixture.len() + 1),
            energy_ha: energy,
            degeneracy: 1,
            manual_weight: None,
            series,
        });
    }

    let uv = &state.spectra_ui.uv_cache.as_ref().unwrap().1;
    let has_ecd = log
        .excited_states
        .iter()
        .any(|e| e.rotatory_strength_cgs.is_some());
    let ecd = has_ecd.then(|| {
        ecd_spectrum(
            "TD-DFT ECD",
            &log.excited_states,
            state.spectra_ui.uv_min_nm,
            state.spectra_ui.uv_max_nm,
            state.spectra_ui.uv_hwhm_ev,
        )
    });
    if !log.ord_rotations.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.strong("Optical Rotation (ORD):");
            for ord in &log.ord_rotations {
                ui.monospace(format!(
                    "{:.1} nm: [alpha] = {:.2} deg",
                    ord.wavelength_nm, ord.specific_rotation_deg
                ));
            }
        });
    }
    Plot::new("uv_vis_plot")
        .x_axis_label("Wavelength (nm)")
        .y_axis_label(if has_ecd {
            "Absorptivity / ECD R"
        } else {
            "Molar Absorptivity"
        })
        .label_formatter(plot_label_formatter("Wavelength", "nm", "Intensity", ""))
        .show(ui, |plot_ui| {
            let pts: PlotPoints<'_> = uv.curve.iter().copied().collect();
            plot_ui.line(Line::new(&uv.name, pts));
            if let Some(ref ecd_series) = ecd {
                let ecd_pts: PlotPoints<'_> = ecd_series.curve.iter().copied().collect();
                plot_ui.line(Line::new(&ecd_series.name, ecd_pts));
            }
        });
}

fn draw_nmr(ui: &mut Ui, state: &mut WorkbenchState) {
    let Some(log) = &state.active_log else {
        ui.label("Open a Gaussian GIAO NMR `.log` / `.out` file.");
        return;
    };
    if log.nmr_shieldings.is_empty() {
        ui.label("No `SCF GIAO Magnetic shielding tensor` block was found in the active log.");
        return;
    }

    ui.horizontal_wrapped(|ui| {
        ui.label("Nucleus:");
        ui.selectable_value(&mut state.spectra_ui.nmr_element, "C".into(), "13C");
        ui.selectable_value(&mut state.spectra_ui.nmr_element, "H".into(), "1H");
        ui.add(
            egui::DragValue::new(&mut state.spectra_ui.nmr_ref_ppm)
                .speed(0.5)
                .prefix("Ref ppm: "),
        );
        ui.add(egui::Slider::new(&mut state.spectra_ui.nmr_fwhm_ppm, 0.1..=6.0).text("FWHM ppm"));
    });

    let mut h = std::collections::hash_map::DefaultHasher::new();
    log.nmr_shieldings.len().hash(&mut h);
    if let Some(sh) = log.nmr_shieldings.first() {
        sh.isotropic_ppm.to_bits().hash(&mut h);
    }
    state.spectra_ui.nmr_element.hash(&mut h);
    state.spectra_ui.nmr_ref_ppm.to_bits().hash(&mut h);
    state.spectra_ui.nmr_fwhm_ppm.to_bits().hash(&mut h);
    (state.spectra_ui.line_shape as u8).hash(&mut h);
    let sig = h.finish();
    if state
        .spectra_ui
        .nmr_cache
        .as_ref()
        .is_none_or(|(s, _)| *s != sig)
    {
        let nmr = nmr_spectrum(
            format!("{} NMR", state.spectra_ui.nmr_element),
            &log.nmr_shieldings,
            &state.spectra_ui.nmr_element,
            state.spectra_ui.nmr_ref_ppm,
            state.spectra_ui.nmr_fwhm_ppm,
            state.spectra_ui.line_shape,
        );
        state.spectra_ui.nmr_cache = Some((sig, nmr));
    }
    let nmr = &state.spectra_ui.nmr_cache.as_ref().unwrap().1;
    Plot::new("nmr_plot")
        .x_axis_label("Chemical Shift (ppm)")
        .y_axis_label("Intensity")
        .label_formatter(plot_label_formatter("Shift", "ppm", "Intensity", ""))
        .show(ui, |plot_ui| {
            let pts: PlotPoints<'_> = nmr.curve.iter().copied().collect();
            plot_ui.line(Line::new(&nmr.name, pts));
        });
}

fn draw_mixture(ui: &mut Ui, state: &mut WorkbenchState) {
    ui.horizontal(|ui| {
        ui.add(
            egui::Slider::new(&mut state.spectra_ui.mixture_temp_k, 10.0..=1000.0)
                .text("Temperature (K)"),
        );
        if !state.spectra_ui.mixture.is_empty() && ui.button("Clear Mixture").clicked() {
            state.spectra_ui.mixture.clear();
        }
    });

    if state.spectra_ui.mixture.is_empty() {
        ui.label("Use `+ Mixture` from the IR/Raman or UV-Vis tab across conformers to build a Boltzmann-weighted spectrum.");
        return;
    }

    let weights = boltzmann_weights(&state.spectra_ui.mixture, state.spectra_ui.mixture_temp_k);
    for (i, comp) in state.spectra_ui.mixture.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.label(format!("{}:", comp.label));
            ui.add(
                egui::DragValue::new(&mut comp.energy_ha)
                    .speed(0.0001)
                    .prefix("E(Ha): "),
            );
            ui.add(
                egui::DragValue::new(&mut comp.degeneracy)
                    .range(1..=32)
                    .prefix("g="),
            );
            ui.strong(format!("Weight: {:.1}%", weights[i] * 100.0));
        });
    }

    if let Some(mixed) = mix_spectra(&state.spectra_ui.mixture, state.spectra_ui.mixture_temp_k) {
        if ui.button("Export Mixture SVG...").clicked() {
            export_svg_dialog(
                &[&mixed],
                "Boltzmann Mixture Spectrum",
                &mut state.status_message,
            );
        }
        Plot::new("mixture_plot")
            .x_axis_label(&mixed.x_label)
            .y_axis_label(&mixed.y_label)
            .label_formatter(plot_label_formatter("X", "", "Y", ""))
            .show(ui, |plot_ui| {
                let pts: PlotPoints<'_> = mixed.curve.iter().copied().collect();
                plot_ui.line(Line::new(&mixed.name, pts));
                for (comp, &w) in state.spectra_ui.mixture.iter().zip(&weights) {
                    let sub_pts: PlotPoints<'_> =
                        comp.series.curve.iter().map(|&[x, y]| [x, y * w]).collect();
                    plot_ui.line(Line::new(&comp.label, sub_pts));
                }
            });
    }
}

fn draw_isotopologues(ui: &mut Ui, state: &mut WorkbenchState) {
    let Some(fchk) = &state.active_fchk else {
        ui.label("Open a `.fchk` file containing `Cartesian Force Constants` (such as `examples/water_freq.fchk`) to perform mass-weighted Hessian isotopologue analysis.");
        return;
    };
    if fchk.cartesian_force_constants.is_empty() {
        ui.label(
            "The active `.fchk` does not contain a `Cartesian Force Constants` Hessian block.",
        );
        return;
    }

    if state.spectra_ui.custom_masses.len() != fchk.atomic_numbers.len() {
        state.spectra_ui.custom_masses =
            if fchk.real_atomic_weights.len() == fchk.atomic_numbers.len() {
                fchk.real_atomic_weights.clone()
            } else {
                default_atomic_masses(&fchk.atomic_numbers)
            };
    }

    ui.horizontal_wrapped(|ui| {
        if ui.button("Compute Isotopologue Frequencies").clicked() {
            match recalculate_isotopologue_modes(fchk, &state.spectra_ui.custom_masses) {
                Ok(modes) => {
                    state.spectra_ui.isotopologue_modes = modes;
                    state.status_message =
                        "Recomputed Hessian normal modes for isotopologue".into();
                }
                Err(e) => {
                    state.status_message = format!("Hessian diagonalization error: {e}");
                }
            }
        }
        if ui.button("Perdeuterate (All H -> D)").clicked() {
            for (i, &z) in fchk.atomic_numbers.iter().enumerate() {
                if z == 1 {
                    state.spectra_ui.custom_masses[i] = 2.014_101_78;
                }
            }
        }
        if ui.button("Reset Standard Masses").clicked() {
            state.spectra_ui.custom_masses = default_atomic_masses(&fchk.atomic_numbers);
        }
    });

    ui.columns(2, |cols| {
        TableBuilder::new(&mut cols[0])
            .striped(true)
            .column(Column::auto().at_least(45.0))
            .column(Column::auto().at_least(55.0))
            .column(Column::remainder())
            .header(18.0, |mut h| {
                h.col(|ui| {
                    ui.strong("Atom");
                });
                h.col(|ui| {
                    ui.strong("Z");
                });
                h.col(|ui| {
                    ui.strong("Mass (amu)");
                });
            })
            .body(|body| {
                body.rows(20.0, fchk.atomic_numbers.len(), |mut row| {
                    let i = row.index();
                    row.col(|ui| {
                        ui.label(format!("#{}", i + 1));
                    });
                    row.col(|ui| {
                        ui.label(format!("{}", fchk.atomic_numbers[i]));
                    });
                    row.col(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut state.spectra_ui.custom_masses[i])
                                .speed(0.01)
                                .range(0.5..=300.0),
                        );
                    });
                });
            });

        if !state.spectra_ui.isotopologue_modes.is_empty() {
            TableBuilder::new(&mut cols[1])
                .striped(true)
                .column(Column::auto().at_least(50.0))
                .column(Column::remainder())
                .header(18.0, |mut h| {
                    h.col(|ui| {
                        ui.strong("Mode");
                    });
                    h.col(|ui| {
                        ui.strong("Isotopologue Freq (cm⁻¹)");
                    });
                })
                .body(|body| {
                    body.rows(
                        18.0,
                        state.spectra_ui.isotopologue_modes.len(),
                        |mut row| {
                            let m = &state.spectra_ui.isotopologue_modes[row.index()];
                            row.col(|ui| {
                                ui.label(format!("{}", m.index));
                            });
                            row.col(|ui| {
                                ui.monospace(format!("{:.2}", m.frequency_cm1));
                            });
                        },
                    );
                });
        }
    });
}

fn export_svg_dialog(series: &[&SpectrumSeries], title: &str, status: &mut String) {
    if let Some(path) = rfd::FileDialog::new()
        .set_file_name("spectrum.svg")
        .save_file()
    {
        let svg = export_spectra_svg(series, title, 920.0, 520.0);
        if std::fs::write(&path, svg).is_ok() {
            *status = format!("Exported spectrum SVG to {}", path.display());
        }
    }
}

pub(crate) fn plot_label_formatter(
    x_label: &'static str,
    x_unit: &'static str,
    y_label: &'static str,
    y_unit: &'static str,
) -> impl Fn(&egui_plot::HoverPosition<'_>) -> Option<String> {
    move |pos| {
        let xu = if x_unit.is_empty() {
            String::new()
        } else {
            format!(" {x_unit}")
        };
        let yu = if y_unit.is_empty() {
            String::new()
        } else {
            format!(" {y_unit}")
        };
        Some(match pos {
            egui_plot::HoverPosition::NearDataPoint {
                plot_name,
                position,
                ..
            } if !plot_name.is_empty() => format!(
                "{plot_name}\n{x_label}: {:.4}{xu}\n{y_label}: {:.6}{yu}",
                position.x, position.y
            ),
            egui_plot::HoverPosition::NearDataPoint { position, .. }
            | egui_plot::HoverPosition::Elsewhere { position } => {
                format!(
                    "{x_label}: {:.4}{xu}\n{y_label}: {:.6}{yu}",
                    position.x, position.y
                )
            }
        })
    }
}
