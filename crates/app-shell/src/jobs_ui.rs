//! Current Jobs monitor (live `.log` tail, SCF convergence trace, process-tree cancel),
//! Engine Paths preferences, and external `formchk` / `cubegen` utilities launcher.

use std::path::PathBuf;

use egui::{Color32, RichText, Ui};
use egui_extras::{Column, TableBuilder};
use egui_plot::{Line, Plot, PlotPoints};
use external_engine_adapter::{
    CubegenKind, CubegenQuality, discover_openqc_executable, run_cubegen, run_formchk,
    run_openqc_capabilities, run_openqc_cube,
};
use job_manager::JobStatus;
use preferences::AppPreferences;

use crate::WorkbenchState;
use crate::help_system::{HelpTopic, with_tip};

pub struct JobsUiState {
    pub selected_job_id: Option<u64>,
    pub cubegen_kind_idx: usize,
    pub cubegen_mo_index: usize,
    pub cubegen_quality: CubegenQuality,
    pub cubegen_fchk_path: String,
    pub formchk_chk_path: String,
    pub openqc_ochk_path: String,
    pub openqc_capabilities: Vec<String>,
}

impl Default for JobsUiState {
    fn default() -> Self {
        Self {
            selected_job_id: None,
            cubegen_kind_idx: 0,
            cubegen_mo_index: 1,
            cubegen_quality: CubegenQuality::Medium,
            cubegen_fchk_path: String::new(),
            formchk_chk_path: String::new(),
            openqc_ochk_path: String::new(),
            openqc_capabilities: Vec::new(),
        }
    }
}

pub fn draw_current_jobs_and_prefs(ui: &mut Ui, state: &mut WorkbenchState) {
    ui.heading("Current Jobs & External Engine Utilities");

    egui::CollapsingHeader::new("External Engine Preferences & Utilities (OpenQC-RS / formchk / cubegen)")
        .default_open(false)
        .show(ui, |ui| {
            let cfg = &mut state.prefs.external_engines;
            draw_path_row(ui, "OpenQC-RS (openqc):", &mut cfg.openqc_executable, false);
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("Auto-Detect OpenQC").clicked() {
                    if let Some(found) = discover_openqc_executable() {
                        cfg.openqc_executable = Some(found.to_string_lossy().into_owned());
                        state.status_message = format!("Detected openqc at {}", found.display());
                    } else {
                        state.status_message = "openqc executable not found on OPENQC_BIN or PATH".into();
                    }
                }
                let mut backend = cfg
                    .openqc_backend
                    .clone()
                    .unwrap_or_else(|| "auto".into());
                ui.label("Backend:");
                for b in ["auto", "cpu", "cuda"] {
                    if ui.selectable_value(&mut backend, b.to_string(), b).changed() {
                        cfg.openqc_backend = Some(backend.clone());
                    }
                }
                if ui.small_button("Probe Backends").clicked() {
                    match run_openqc_capabilities(cfg) {
                        Ok(caps) => {
                            state.jobs_ui.openqc_capabilities = caps;
                            state.status_message = "Probed OpenQC-RS compute backends".into();
                        }
                        Err(e) => state.status_message = format!("OpenQC probe error: {e}"),
                    }
                }
            });
            for cap_line in &state.jobs_ui.openqc_capabilities {
                ui.monospace(format!("  {cap_line}"));
            }

            let cfg = &mut state.prefs.external_engines;
            draw_path_row(ui, "Gaussian (g16/g09):", &mut cfg.gaussian_executable, false);
            draw_path_row(ui, "formchk:", &mut cfg.formchk_executable, false);
            draw_path_row(ui, "cubegen:", &mut cfg.cubegen_executable, false);
            draw_path_row(ui, "ORCA:", &mut cfg.orca_executable, false);
            draw_path_row(ui, "GAUSS_EXEDIR:", &mut cfg.gauss_exedir, true);
            draw_path_row(ui, "GAUSS_SCRDIR:", &mut cfg.scratch_dir, true);

            ui.horizontal(|ui| {
                if ui.button("Save Preferences TOML").clicked() {
                    let path = AppPreferences::default_config_path();
                    match state.prefs.save_to_file(&path) {
                        Ok(()) => state.status_message = format!("Saved preferences to {}", path.display()),
                        Err(e) => state.status_message = format!("Save preferences error: {e}"),
                    }
                }
            });

            ui.separator();
            ui.strong("Gaussian Utility Bridges");
            ui.horizontal_wrapped(|ui| {
                ui.label(".chk:");
                ui.add(egui::TextEdit::singleline(&mut state.jobs_ui.formchk_chk_path).desired_width(180.0));
                if ui.button("Browse .chk...").clicked()
                    && let Some(p) = rfd::FileDialog::new().add_filter("Checkpoint", &["chk"]).pick_file() {
                        state.jobs_ui.formchk_chk_path = p.to_string_lossy().into_owned();
                    }
                let r_fc = ui.button("Run formchk & Load");
                with_tip(&r_fc, ui, HelpTopic::FormchkAndCubegen, &mut state.help_ui);
                if r_fc.clicked() {
                    let chk = PathBuf::from(state.jobs_ui.formchk_chk_path.trim());
                    let fchk = chk.with_extension("fchk");
                    match run_formchk(&state.prefs.external_engines, &chk, &fchk) {
                        Ok(()) => {
                            state.open_path(&fchk);
                            state.status_message = format!("Generated & loaded {}", fchk.display());
                        }
                        Err(e) => state.status_message = format!("formchk error: {e}"),
                    }
                }
            });

            ui.horizontal_wrapped(|ui| {
                ui.label(".fchk:");
                ui.add(egui::TextEdit::singleline(&mut state.jobs_ui.cubegen_fchk_path).desired_width(170.0));
                if ui.button("Browse .fchk...").clicked()
                    && let Some(p) = rfd::FileDialog::new().add_filter("Formatted Ckp", &["fchk", "fch"]).pick_file() {
                        state.jobs_ui.cubegen_fchk_path = p.to_string_lossy().into_owned();
                    }
                for (idx, lbl) in [(0, "HOMO"), (1, "LUMO"), (2, "MO #"), (3, "Density"), (4, "ESP"), (5, "Spin")] {
                    ui.selectable_value(&mut state.jobs_ui.cubegen_kind_idx, idx, lbl);
                }
                if state.jobs_ui.cubegen_kind_idx == 2 {
                    ui.add(egui::DragValue::new(&mut state.jobs_ui.cubegen_mo_index).range(1..=9999));
                }
                ui.selectable_value(&mut state.jobs_ui.cubegen_quality, CubegenQuality::Coarse, "Coarse");
                ui.selectable_value(&mut state.jobs_ui.cubegen_quality, CubegenQuality::Medium, "Medium");
                ui.selectable_value(&mut state.jobs_ui.cubegen_quality, CubegenQuality::Fine, "Fine");

                if ui.button("Run cubegen & Load").clicked() {
                    let fchk = PathBuf::from(state.jobs_ui.cubegen_fchk_path.trim());
                    let kind = match state.jobs_ui.cubegen_kind_idx {
                        0 => CubegenKind::MoHomo,
                        1 => CubegenKind::MoLumo,
                        2 => CubegenKind::MoIndex(state.jobs_ui.cubegen_mo_index),
                        3 => CubegenKind::DensityScf,
                        4 => CubegenKind::PotentialScf,
                        _ => CubegenKind::SpinScf,
                    };
                    let cube = fchk.with_extension("cub");
                    let nproc = state.calc_setup_ui.spec.link0.nprocshared.unwrap_or(4);
                    match run_cubegen(
                        &state.prefs.external_engines,
                        nproc,
                        &kind,
                        &fchk,
                        &cube,
                        state.jobs_ui.cubegen_quality,
                    ) {
                        Ok(()) => {
                            state.open_path(&cube);
                            state.status_message = format!("Generated & loaded {}", cube.display());
                        }
                        Err(e) => state.status_message = format!("cubegen error: {e}"),
                    }
                }
            });

            ui.separator();
            ui.strong("OpenQC-RS Native Cube Bridge (.ochk -> .cub)");
            ui.horizontal_wrapped(|ui| {
                ui.label(".ochk:");
                ui.add(egui::TextEdit::singleline(&mut state.jobs_ui.openqc_ochk_path).desired_width(170.0));
                if ui.button("Browse .ochk...").clicked()
                    && let Some(p) = rfd::FileDialog::new().add_filter("OpenQC Checkpoint", &["ochk"]).pick_file()
                {
                    state.jobs_ui.openqc_ochk_path = p.to_string_lossy().into_owned();
                }
                if ui.button("Run OpenQC Cube & Load").clicked() {
                    let ochk = PathBuf::from(state.jobs_ui.openqc_ochk_path.trim());
                    let kind = match state.jobs_ui.cubegen_kind_idx {
                        0 => CubegenKind::MoHomo,
                        1 => CubegenKind::MoLumo,
                        2 => CubegenKind::MoIndex(state.jobs_ui.cubegen_mo_index),
                        3 => CubegenKind::DensityScf,
                        4 => CubegenKind::PotentialScf,
                        _ => CubegenKind::SpinScf,
                    };
                    let cube = ochk.with_extension("cub");
                    match run_openqc_cube(
                        &state.prefs.external_engines,
                        &kind,
                        &ochk,
                        &cube,
                        state.jobs_ui.cubegen_quality,
                    ) {
                        Ok(()) => {
                            state.open_path(&cube);
                            state.status_message = format!("Generated & loaded OpenQC cube {}", cube.display());
                        }
                        Err(e) => state.status_message = format!("OpenQC cube error: {e}"),
                    }
                }
            });
        });

    ui.separator();
    if state.job_manager.jobs.is_empty() {
        ui.label("No external jobs submitted in this session. Configure engine paths above and click `Quick Launch` in Calculation Setup.");
        return;
    }

    let mut cancel_id: Option<u64> = None;
    let mut open_path: Option<PathBuf> = None;

    TableBuilder::new(ui)
        .striped(true)
        .max_scroll_height(150.0)
        .column(Column::auto().at_least(35.0))
        .column(Column::auto().at_least(100.0))
        .column(Column::auto().at_least(85.0))
        .column(Column::auto().at_least(85.0))
        .column(Column::auto().at_least(70.0))
        .column(Column::auto().at_least(110.0))
        .column(Column::remainder())
        .header(18.0, |mut h| {
            h.col(|ui| { ui.strong("ID"); });
            h.col(|ui| { ui.strong("Name"); });
            h.col(|ui| { ui.strong("Engine"); });
            h.col(|ui| { ui.strong("Status"); });
            h.col(|ui| { ui.strong("Wall (s)"); });
            h.col(|ui| { ui.strong("Last SCF (Ha)"); });
            h.col(|ui| { ui.strong("Actions"); });
        })
        .body(|body| {
            body.rows(22.0, state.job_manager.jobs.len(), |mut row| {
                let job = &state.job_manager.jobs[row.index()];
                let selected = state.jobs_ui.selected_job_id == Some(job.id);
                row.col(|ui| {
                    if ui.selectable_label(selected, format!("#{}", job.id)).clicked() {
                        state.jobs_ui.selected_job_id = Some(job.id);
                    }
                });
                row.col(|ui| { ui.label(&job.name); });
                row.col(|ui| { ui.label(&job.engine_id); });
                row.col(|ui| {
                    let (txt, col) = match job.status {
                        JobStatus::Queued => ("Queued".into(), Color32::GRAY),
                        JobStatus::Running => ("Running".into(), Color32::LIGHT_BLUE),
                        JobStatus::Completed => ("Completed".into(), Color32::LIGHT_GREEN),
                        JobStatus::Failed(c) => (format!("Failed ({c})"), Color32::LIGHT_RED),
                        JobStatus::Cancelled => ("Cancelled".into(), Color32::YELLOW),
                    };
                    ui.label(RichText::new(txt).color(col));
                });
                row.col(|ui| { ui.monospace(format!("{:.1}", job.elapsed_secs)); });
                row.col(|ui| {
                    if let Some(e) = job.scf_energies_ha.last() {
                        ui.monospace(format!("{e:.6}"));
                    } else {
                        ui.label("-");
                    }
                });
                row.col(|ui| {
                    ui.horizontal(|ui| {
                        if job.status == JobStatus::Running && ui.small_button("Cancel Tree").clicked() {
                            cancel_id = Some(job.id);
                        }
                        if job.output_path.exists() && ui.small_button("Open Log").clicked() {
                            open_path = Some(job.output_path.clone());
                        }
                        if let Some(fp) = &job.fchk_path
                            && fp.exists()
                            && ui.small_button("Open .fchk").clicked()
                        {
                            open_path = Some(fp.clone());
                        }
                        if let Some(cp) = &job.checkpoint_path
                            && cp.exists()
                            && cp.extension().and_then(|e| e.to_str()) == Some("ochk")
                            && ui.small_button("Cube...").clicked()
                        {
                            state.jobs_ui.openqc_ochk_path = cp.to_string_lossy().into_owned();
                        }
                    });
                });
            });
        });

    if let Some(id) = cancel_id {
        match state.job_manager.cancel_job(id) {
            Ok(()) => state.status_message = format!("Cancelled job #{id} process tree"),
            Err(e) => state.status_message = format!("Cancel error: {e}"),
        }
    }
    if let Some(p) = open_path {
        state.open_path(&p);
    }

    if let Some(sel) = state
        .jobs_ui
        .selected_job_id
        .and_then(|id| state.job_manager.jobs.iter().find(|j| j.id == id))
        .or_else(|| state.job_manager.jobs.last())
    {
        ui.separator();
        ui.columns(2, |cols| {
            cols[0].strong(format!("Live Log Tail ({})", sel.output_path.display()));
            egui::ScrollArea::vertical().max_height(180.0).stick_to_bottom(true).show(&mut cols[0], |ui| {
                ui.monospace(sel.log_tail.join("\n"));
            });

            if sel.scf_energies_ha.len() >= 2 {
                let pts: PlotPoints<'_> = sel
                    .scf_energies_ha
                    .iter()
                    .enumerate()
                    .map(|(i, &e)| [(i + 1) as f64, e])
                    .collect();
                Plot::new("live_scf_plot")
                    .x_axis_label("SCF Cycle")
                    .y_axis_label("Energy (Ha)")
                    .show(&mut cols[1], |plot_ui| {
                        plot_ui.line(Line::new("SCF", pts));
                    });
            } else {
                cols[1].label("Waiting for >= 2 SCF energy steps...");
            }
        });
    }
}

fn draw_path_row(ui: &mut Ui, label: &str, target: &mut Option<String>, is_dir: bool) {
    let mut val = target.clone().unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label(label);
        if ui.add(egui::TextEdit::singleline(&mut val).desired_width(220.0)).changed() {
            *target = (!val.trim().is_empty()).then_some(val);
        }
        if ui.small_button("Browse...").clicked() {
            let picked = if is_dir {
                rfd::FileDialog::new().pick_folder()
            } else {
                rfd::FileDialog::new().pick_file()
            };
            if let Some(p) = picked {
                *target = Some(p.to_string_lossy().into_owned());
            }
        }
    });
}
