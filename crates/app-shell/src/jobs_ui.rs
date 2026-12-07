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
use job_manager::cluster::{
    CliCommandSpec, ClusterCliConfig, K8sClusterSpec, SlurmClusterSpec, build_kubernetes_job_yaml,
    build_slurm_sbatch_script,
};
use preferences::AppPreferences;

use crate::WorkbenchState;
use crate::calc_setup_ui::submit_calc_setup;
use crate::help_system::{HelpTopic, with_tip};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ComputeTargetKind {
    #[default]
    LocalWorkstation,
    KubernetesCluster,
    SlurmHpcParallel,
}

#[derive(Debug, Clone)]
pub struct ClusterJobConfig {
    pub k8s_namespace: String,
    pub container_image: String,
    pub cpu_cores: u32,
    pub memory_gi: u32,
    pub gpu_count: u32,
    pub parallelism: u32,
    pub pvc_claim: String,
    pub kubectl_path: String,
    pub slurm_partition: String,
    pub slurm_nodes: u32,
    pub slurm_tasks_per_node: u32,
    pub slurm_walltime: String,
    pub sbatch_path: String,
    pub squeue_path: String,
    pub scancel_path: String,
    pub sacct_path: String,
}

impl Default for ClusterJobConfig {
    fn default() -> Self {
        Self {
            k8s_namespace: "chem-compute".into(),
            container_image: "ghcr.io/vinoth-ai-20/openqc-rs:latest".into(),
            cpu_cores: 8,
            memory_gi: 16,
            gpu_count: 0,
            parallelism: 4,
            pvc_claim: "openmv-scratch-pvc".into(),
            kubectl_path: "kubectl".into(),
            slurm_partition: "compute".into(),
            slurm_nodes: 2,
            slurm_tasks_per_node: 16,
            slurm_walltime: "04:00:00".into(),
            sbatch_path: "sbatch".into(),
            squeue_path: "squeue".into(),
            scancel_path: "scancel".into(),
            sacct_path: "sacct".into(),
        }
    }
}

impl ClusterJobConfig {
    #[must_use]
    pub fn to_cli_config(&self) -> ClusterCliConfig {
        fn spec_or(raw: &str, default: &str) -> CliCommandSpec {
            let trimmed = raw.trim();
            CliCommandSpec::new(if trimmed.is_empty() { default } else { trimmed })
        }
        ClusterCliConfig {
            kubectl: spec_or(&self.kubectl_path, "kubectl"),
            sbatch: spec_or(&self.sbatch_path, "sbatch"),
            squeue: spec_or(&self.squeue_path, "squeue"),
            scancel: spec_or(&self.scancel_path, "scancel"),
            sacct: spec_or(&self.sacct_path, "sacct"),
            ..ClusterCliConfig::default()
        }
    }
}

pub struct JobsUiState {
    pub compute_target: ComputeTargetKind,
    pub cluster_cfg: ClusterJobConfig,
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
            compute_target: ComputeTargetKind::LocalWorkstation,
            cluster_cfg: ClusterJobConfig::default(),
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
    let tokens = state.theme_tokens.clone();
    ui.horizontal(|ui| {
        let (ir, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
        crate::icons::paint_icon(ui.painter(), ir, crate::icons::Icon::JobCluster, tokens.text_accent);
        ui.heading("Job Manager & Cluster Backends");
    });

    ui.horizontal_wrapped(|ui| {
        for (target, lbl) in [
            (ComputeTargetKind::LocalWorkstation, "Local Workstation"),
            (ComputeTargetKind::KubernetesCluster, "Kubernetes Cluster (Batch Job)"),
            (ComputeTargetKind::SlurmHpcParallel, "HPC Parallel (Slurm / MPI)"),
        ] {
            if crate::zed_widgets::zed_pill(
                ui,
                &tokens,
                state.jobs_ui.compute_target == target,
                lbl,
                None,
            )
            .clicked()
            {
                state.jobs_ui.compute_target = target;
            }
        }
    });
    ui.separator();

    let frame_count = state.active_group().map(|g| g.frames.len()).unwrap_or(0);
    match state.jobs_ui.compute_target {
        ComputeTargetKind::KubernetesCluster => {
            draw_kubernetes_planner(ui, state);
            ui.separator();
        }
        ComputeTargetKind::SlurmHpcParallel => {
            draw_slurm_planner(ui, state);
            ui.separator();
        }
        ComputeTargetKind::LocalWorkstation => {
            ui.horizontal_wrapped(|ui| {
                ui.label("Local Parallel Workers:");
                ui.add(egui::DragValue::new(&mut state.jobs_ui.cluster_cfg.parallelism).range(1..=64));
                let batch_enabled = frame_count > 1;
                let batch_btn = ui.add_enabled(
                    batch_enabled,
                    egui::Button::new(format!("Run Parallel Frame Batch ({frame_count} frames)")),
                );
                if batch_btn.clicked() {
                    submit_calc_setup(state, ComputeTargetKind::LocalWorkstation, true);
                }
                if !batch_enabled {
                    ui.label(
                        RichText::new("Multi-frame ensembles/scans enable parallel worker batching.")
                            .small()
                            .color(tokens.text_muted),
                    );
                }
            });
            ui.separator();
        }
    }

    egui::CollapsingHeader::new("External Engine Preferences & Utilities (OpenQC-RS / Gaussian / ORCA / formchk / cubegen)")
        .default_open(false)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Auto-Detect All Engines (Gaussian / ORCA / OpenQC)").clicked() {
                    state.run_engine_auto_detect();
                }
                if ui.small_button("Auto-Detect OpenQC Only").clicked() {
                    if let Some(found) = discover_openqc_executable() {
                        state.prefs.external_engines.openqc_executable =
                            Some(found.to_string_lossy().into_owned());
                        state.openqc_detected = true;
                        state.status_message = format!("Detected openqc at {}", found.display());
                    } else {
                        state.status_message = "openqc executable not found on OPENQC_BIN or PATH".into();
                    }
                }
            });
            let cfg = &mut state.prefs.external_engines;
            draw_path_row(ui, "OpenQC-RS (openqc):", &mut cfg.openqc_executable, false);
            ui.horizontal_wrapped(|ui| {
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
        .column(Column::auto().at_least(95.0))
        .column(Column::auto().at_least(110.0))
        .column(Column::auto().at_least(100.0))
        .column(Column::auto().at_least(65.0))
        .column(Column::auto().at_least(105.0))
        .column(Column::remainder())
        .header(18.0, |mut h| {
            h.col(|ui| { ui.strong("ID"); });
            h.col(|ui| { ui.strong("Name"); });
            h.col(|ui| { ui.strong("Engine / Target"); });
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
                row.col(|ui| {
                    let target_lbl = if let Some(ext_id) = &job.external_job_id {
                        format!("{} ({}: {ext_id})", job.engine_id, job.backend)
                    } else {
                        format!("{} ({})", job.engine_id, job.backend)
                    };
                    ui.label(target_lbl);
                });
                row.col(|ui| {
                    let suffix = job
                        .parallel_progress
                        .map(|(done, total)| format!(" ({done}/{total})"))
                        .unwrap_or_default();
                    let (txt, col) = match job.status {
                        JobStatus::Queued => (format!("Queued{suffix}"), Color32::GRAY),
                        JobStatus::Running => (format!("Running{suffix}"), Color32::LIGHT_BLUE),
                        JobStatus::Completed => (format!("Completed{suffix}"), Color32::LIGHT_GREEN),
                        JobStatus::Failed(c) => (format!("Failed ({c}){suffix}"), Color32::LIGHT_RED),
                        JobStatus::Cancelled => (format!("Cancelled{suffix}"), Color32::YELLOW),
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
                        if matches!(job.status, JobStatus::Running | JobStatus::Queued)
                            && ui.small_button("Cancel").clicked()
                        {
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

fn active_engine_extensions(engine_idx: usize) -> (&'static str, &'static str, &'static str) {
    match engine_idx {
        1 => ("orca", "inp", "out"),
        2 => ("openqc", "gjf", "log"),
        _ => ("gaussian", "gjf", "log"),
    }
}

fn draw_kubernetes_planner(ui: &mut Ui, state: &mut WorkbenchState) {
    ui.strong("Kubernetes Batch Job Execution & Manifest Builder");
    let frame_count = state.active_group().map(|g| g.frames.len()).unwrap_or(1).max(1);
    let (engine_id, input_ext, output_ext) = active_engine_extensions(state.calc_setup_ui.engine_idx);
    let stem = state.calc_setup_ui.job_stem.trim().to_string();
    let job_name = if stem.is_empty() {
        "openmv-qc-job".to_string()
    } else {
        stem
    };

    let cfg = &mut state.jobs_ui.cluster_cfg;
    ui.horizontal_wrapped(|ui| {
        ui.label("Namespace:");
        ui.add(egui::TextEdit::singleline(&mut cfg.k8s_namespace).desired_width(110.0));
        ui.label("Image:");
        ui.add(egui::TextEdit::singleline(&mut cfg.container_image).desired_width(220.0));
        ui.label("Scratch PVC:");
        ui.add(egui::TextEdit::singleline(&mut cfg.pvc_claim).desired_width(130.0));
        ui.label("kubectl:");
        ui.add(egui::TextEdit::singleline(&mut cfg.kubectl_path).desired_width(110.0));
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("CPU Cores:");
        ui.add(egui::DragValue::new(&mut cfg.cpu_cores).range(1..=256));
        ui.label("RAM (Gi):");
        ui.add(egui::DragValue::new(&mut cfg.memory_gi).range(1..=1024));
        ui.label("GPUs:");
        ui.add(egui::DragValue::new(&mut cfg.gpu_count).range(0..=16));
        ui.label("Parallelism:");
        ui.add(egui::DragValue::new(&mut cfg.parallelism).range(1..=128));
    });

    let k8s_spec = K8sClusterSpec {
        job_stem: job_name.clone(),
        engine_id: engine_id.into(),
        input_extension: input_ext.into(),
        output_extension: output_ext.into(),
        namespace: cfg.k8s_namespace.clone(),
        container_image: cfg.container_image.clone(),
        pvc_claim: cfg.pvc_claim.clone(),
        cpu_cores: cfg.cpu_cores,
        memory_gi: cfg.memory_gi,
        gpu_count: cfg.gpu_count,
        parallelism: cfg.parallelism,
        task_count: frame_count,
    };
    let yaml = build_kubernetes_job_yaml(&k8s_spec);

    let mut submit_mode: Option<bool> = None;
    ui.horizontal_wrapped(|ui| {
        if ui.button("Submit Live to K8s (kubectl apply)").clicked() {
            submit_mode = Some(false);
        }
        let batch_btn = ui.add_enabled(
            frame_count > 1,
            egui::Button::new(format!("Submit K8s Indexed Batch ({frame_count} frames)")),
        );
        if batch_btn.clicked() {
            submit_mode = Some(true);
        }
        if ui.button("Export K8s Job YAML...").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_file_name(format!("{job_name}_k8s_job.yaml"))
                .save_file()
        {
            match std::fs::write(&path, &yaml) {
                Ok(()) => state.status_message = format!("Exported K8s manifest to {}", path.display()),
                Err(e) => state.status_message = format!("K8s export error: {e}"),
            }
        }
        if ui.button("Preview in Log/File Window").clicked() {
            state.file_viewer_text = yaml.clone();
        }
    });
    if let Some(all_frames) = submit_mode {
        submit_calc_setup(state, ComputeTargetKind::KubernetesCluster, all_frames);
    }
    egui::ScrollArea::vertical().max_height(145.0).show(ui, |ui| {
        ui.monospace(yaml);
    });
}

fn draw_slurm_planner(ui: &mut Ui, state: &mut WorkbenchState) {
    ui.strong("HPC Parallel Scheduler (Slurm / MPI / OpenMP Live Submission)");
    let frame_count = state.active_group().map(|g| g.frames.len()).unwrap_or(1).max(1);
    let (engine_id, input_ext, output_ext) = active_engine_extensions(state.calc_setup_ui.engine_idx);
    let stem = state.calc_setup_ui.job_stem.trim().to_string();
    let job_name = if stem.is_empty() {
        "openmv_hpc".to_string()
    } else {
        stem
    };

    let cfg = &mut state.jobs_ui.cluster_cfg;
    ui.horizontal_wrapped(|ui| {
        ui.label("Partition:");
        ui.add(egui::TextEdit::singleline(&mut cfg.slurm_partition).desired_width(100.0));
        ui.label("Nodes:");
        ui.add(egui::DragValue::new(&mut cfg.slurm_nodes).range(1..=128));
        ui.label("Tasks/Node:");
        ui.add(egui::DragValue::new(&mut cfg.slurm_tasks_per_node).range(1..=256));
        ui.label("Walltime:");
        ui.add(egui::TextEdit::singleline(&mut cfg.slurm_walltime).desired_width(85.0));
        ui.label("GPUs/Node:");
        ui.add(egui::DragValue::new(&mut cfg.gpu_count).range(0..=16));
        ui.label("Array Conc.:");
        ui.add(egui::DragValue::new(&mut cfg.parallelism).range(1..=128));
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("sbatch:");
        ui.add(egui::TextEdit::singleline(&mut cfg.sbatch_path).desired_width(110.0));
        ui.label("squeue:");
        ui.add(egui::TextEdit::singleline(&mut cfg.squeue_path).desired_width(110.0));
        ui.label("scancel:");
        ui.add(egui::TextEdit::singleline(&mut cfg.scancel_path).desired_width(110.0));
    });

    let slurm_spec = SlurmClusterSpec {
        job_stem: job_name.clone(),
        engine_id: engine_id.into(),
        input_extension: input_ext.into(),
        output_extension: output_ext.into(),
        partition: cfg.slurm_partition.clone(),
        nodes: cfg.slurm_nodes,
        tasks_per_node: cfg.slurm_tasks_per_node,
        cpus_per_task: cfg.cpu_cores,
        memory_gi: cfg.memory_gi,
        walltime: cfg.slurm_walltime.clone(),
        gpu_count: cfg.gpu_count,
        parallelism: cfg.parallelism,
        task_count: frame_count,
    };
    let sbatch = build_slurm_sbatch_script(&slurm_spec);

    let mut submit_mode: Option<bool> = None;
    ui.horizontal_wrapped(|ui| {
        if ui.button("Submit Live to Slurm (sbatch)").clicked() {
            submit_mode = Some(false);
        }
        let batch_btn = ui.add_enabled(
            frame_count > 1,
            egui::Button::new(format!("Submit Slurm Array Batch ({frame_count} frames)")),
        );
        if batch_btn.clicked() {
            submit_mode = Some(true);
        }
        if ui.button("Export Slurm .sbatch...").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_file_name(format!("{job_name}.sbatch"))
                .save_file()
        {
            match std::fs::write(&path, &sbatch) {
                Ok(()) => state.status_message = format!("Exported Slurm script to {}", path.display()),
                Err(e) => state.status_message = format!("Slurm export error: {e}"),
            }
        }
        if ui.button("Preview in Log/File Window").clicked() {
            state.file_viewer_text = sbatch.clone();
        }
    });
    if let Some(all_frames) = submit_mode {
        submit_calc_setup(state, ComputeTargetKind::SlurmHpcParallel, all_frames);
    }
    egui::ScrollArea::vertical().max_height(145.0).show(ui, |ui| {
        ui.monospace(sbatch);
    });
}
