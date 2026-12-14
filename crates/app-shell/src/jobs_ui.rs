//! Job Manager & Cluster Execution Queue: Local Workstation, Kubernetes (`kubectl`),
//! and Slurm HPC backends with live incremental log tailing, dual SCF/Opt convergence
//! plotting, Cluster config preview, and `formchk` / `cubegen` / OpenQC utilities.

use std::path::PathBuf;

use egui::{CornerRadius, Frame, Margin, RichText, Stroke, Ui};
use egui_extras::{Column, TableBuilder};
use egui_plot::{Legend, Line, Plot, PlotPoints};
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
use crate::prefs_ui::PrefsCategory;
use crate::zed_widgets::{zed_pill, zed_status_dot};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ComputeTargetKind {
    #[default]
    LocalWorkstation,
    KubernetesCluster,
    SlurmHpcParallel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JobsUiTab {
    #[default]
    ExecutionQueue,
    ClusterConfig,
    Utilities,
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
            container_image: String::new(),
            cpu_cores: 8,
            memory_gi: 16,
            gpu_count: 0,
            parallelism: 4,
            pvc_claim: "openqb-scratch-pvc".into(),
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
    pub ui_tab: JobsUiTab,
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
    pub auto_load_completed: bool,
    pub show_telemetry_view: bool,
}

impl Default for JobsUiState {
    fn default() -> Self {
        Self {
            ui_tab: JobsUiTab::ExecutionQueue,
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
            auto_load_completed: true,
            show_telemetry_view: false,
        }
    }
}

pub fn draw_current_jobs_and_prefs(ui: &mut Ui, state: &mut WorkbenchState) {
    let tokens = state.theme_tokens.clone();

    // Unified Zed Toolbar Card (replaces duplicate header + messy multi-row wraps)
    Frame::new()
        .fill(tokens.toolbar_bg)
        .stroke(Stroke::new(1.0, tokens.border_variant))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (tab, lbl) in [
                    (JobsUiTab::ExecutionQueue, "Execution Queue"),
                    (JobsUiTab::ClusterConfig, "Cluster Setup (K8s / Slurm)"),
                    (JobsUiTab::Utilities, "Utilities (formchk / cube)"),
                ] {
                    if zed_pill(ui, &tokens, state.jobs_ui.ui_tab == tab, lbl, None).clicked() {
                        state.jobs_ui.ui_tab = tab;
                    }
                }
                ui.separator();
                ui.label(RichText::new("Target:").small().color(tokens.text_muted));
                for (target, lbl) in [
                    (ComputeTargetKind::LocalWorkstation, "Local"),
                    (ComputeTargetKind::KubernetesCluster, "Kubernetes"),
                    (ComputeTargetKind::SlurmHpcParallel, "Slurm"),
                ] {
                    if zed_pill(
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

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if zed_pill(ui, &tokens, false, "Engine Paths...", None)
                        .on_hover_text("Open External Engine Paths in Preferences")
                        .clicked()
                    {
                        state.prefs_ui.category = PrefsCategory::ExternalEngines;
                        state.open_and_focus_window("os_win_openqb_preferences");
                    }
                    if zed_pill(
                        ui,
                        &tokens,
                        state.win_log_viewer_open,
                        "Log Window",
                        None,
                    )
                    .on_hover_text("Focus Live Log & Output Viewer")
                    .clicked()
                    {
                        state.open_and_focus_window("os_win_openqb_log_viewer");
                    }
                    ui.checkbox(&mut state.jobs_ui.auto_load_completed, "Auto-Load Results")
                        .on_hover_text(
                            "Automatically open .log/.out and .fchk (and pull K8s artifacts) when finished.",
                        );
                });
            });
        });

    ui.add_space(6.0);

    match state.jobs_ui.ui_tab {
        JobsUiTab::ExecutionQueue => draw_execution_queue_view(ui, state),
        JobsUiTab::ClusterConfig => draw_cluster_config_view(ui, state),
        JobsUiTab::Utilities => draw_utilities_view(ui, state),
    }
}

fn draw_execution_queue_view(ui: &mut Ui, state: &mut WorkbenchState) {
    let tokens = state.theme_tokens.clone();
    let frame_count = state
        .active_group()
        .map(|g| g.frames.len())
        .unwrap_or(1)
        .max(1);

    // Compact contextual action bar (only shown when cluster submit or multi-frame batch applies)
    if state.jobs_ui.compute_target != ComputeTargetKind::LocalWorkstation || frame_count > 1 {
        Frame::new()
            .fill(tokens.elevated_surface_bg)
            .stroke(Stroke::new(1.0, tokens.border_variant))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| match state.jobs_ui.compute_target {
                    ComputeTargetKind::KubernetesCluster => {
                        let cfg = &state.jobs_ui.cluster_cfg;
                        ui.label(
                            RichText::new(format!(
                                "K8s: ns='{}' · {} CPU · {} Gi · Image {}",
                                cfg.k8s_namespace,
                                cfg.cpu_cores,
                                cfg.memory_gi,
                                cfg.container_image
                            ))
                            .small()
                            .color(tokens.text_muted),
                        );
                        if zed_pill(ui, &tokens, true, "Submit Live (kubectl apply)", None)
                            .clicked()
                        {
                            submit_calc_setup(state, ComputeTargetKind::KubernetesCluster, false);
                        }
                        if frame_count > 1
                            && zed_pill(
                                ui,
                                &tokens,
                                false,
                                &format!("Submit Indexed Batch ({frame_count} frames)"),
                                None,
                            )
                            .clicked()
                        {
                            submit_calc_setup(state, ComputeTargetKind::KubernetesCluster, true);
                        }
                        if zed_pill(ui, &tokens, false, "Configure K8s...", None).clicked() {
                            state.jobs_ui.ui_tab = JobsUiTab::ClusterConfig;
                        }
                    }
                    ComputeTargetKind::SlurmHpcParallel => {
                        let cfg = &state.jobs_ui.cluster_cfg;
                        ui.label(
                            RichText::new(format!(
                                "Slurm: partition='{}' · {} nodes x {} tasks · {}",
                                cfg.slurm_partition,
                                cfg.slurm_nodes,
                                cfg.slurm_tasks_per_node,
                                cfg.slurm_walltime
                            ))
                            .small()
                            .color(tokens.text_muted),
                        );
                        if zed_pill(ui, &tokens, true, "Submit Live (sbatch)", None).clicked() {
                            submit_calc_setup(state, ComputeTargetKind::SlurmHpcParallel, false);
                        }
                        if frame_count > 1
                            && zed_pill(
                                ui,
                                &tokens,
                                false,
                                &format!("Submit Array Batch ({frame_count} frames)"),
                                None,
                            )
                            .clicked()
                        {
                            submit_calc_setup(state, ComputeTargetKind::SlurmHpcParallel, true);
                        }
                        if zed_pill(ui, &tokens, false, "Configure Slurm...", None).clicked() {
                            state.jobs_ui.ui_tab = JobsUiTab::ClusterConfig;
                        }
                    }
                    ComputeTargetKind::LocalWorkstation => {
                        ui.label(
                            RichText::new("Local Parallel Workers:")
                                .small()
                                .color(tokens.text_muted),
                        );
                        ui.add(
                            egui::DragValue::new(&mut state.jobs_ui.cluster_cfg.parallelism)
                                .range(1..=64),
                        );
                        if zed_pill(
                            ui,
                            &tokens,
                            true,
                            &format!("Run Parallel Batch ({frame_count} frames)"),
                            None,
                        )
                        .clicked()
                        {
                            submit_calc_setup(state, ComputeTargetKind::LocalWorkstation, true);
                        }
                    }
                });
            });
        ui.add_space(6.0);
    }

    if state.job_manager.jobs.is_empty() {
        Frame::new()
            .fill(tokens.elevated_surface_bg)
            .stroke(Stroke::new(1.0, tokens.border_variant))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("No jobs queued or running in this session.")
                            .strong()
                            .color(tokens.text),
                    );
                    ui.label(
                        RichText::new(
                            "Press F5 or open Calculation Setup (Ctrl+G) to launch a local, Kubernetes, or Slurm job.",
                        )
                        .small()
                        .color(tokens.text_muted),
                    );
                    ui.add_space(6.0);
                    if zed_pill(ui, &tokens, true, "Open Calculation Setup...", Some("Ctrl+G"))
                        .clicked()
                    {
                        state.open_and_focus_window("os_win_openqb_calc_setup");
                    }
                });
            });
        return;
    }

    let mut cancel_id: Option<u64> = None;
    let mut pull_id: Option<u64> = None;
    let mut open_log_id: Option<u64> = None;
    let mut open_fchk_path: Option<PathBuf> = None;
    let mut gen_cube_id: Option<u64> = None;

    // Jobs Table Card
    Frame::new()
        .fill(tokens.elevated_surface_bg)
        .stroke(Stroke::new(1.0, tokens.border_variant))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            TableBuilder::new(ui)
                .striped(true)
                .max_scroll_height(155.0)
                .column(Column::auto().at_least(36.0))
                .column(Column::auto().at_least(90.0))
                .column(Column::auto().at_least(130.0))
                .column(Column::auto().at_least(105.0))
                .column(Column::auto().at_least(62.0))
                .column(Column::auto().at_least(105.0))
                .column(Column::remainder())
                .header(20.0, |mut h| {
                    h.col(|ui| { ui.strong("ID"); });
                    h.col(|ui| { ui.strong("Job"); });
                    h.col(|ui| { ui.strong("Engine / Target"); });
                    h.col(|ui| { ui.strong("Status"); });
                    h.col(|ui| { ui.strong("Wall (s)"); });
                    h.col(|ui| { ui.strong("Last SCF (Ha)"); });
                    h.col(|ui| { ui.strong("Actions"); });
                })
                .body(|body| {
                    body.rows(24.0, state.job_manager.jobs.len(), |mut row| {
                        let job = &state.job_manager.jobs[row.index()];
                        let selected = state.jobs_ui.selected_job_id == Some(job.id);
                        row.col(|ui| {
                            if zed_pill(ui, &tokens, selected, &format!("#{}", job.id), None)
                                .clicked()
                            {
                                state.jobs_ui.selected_job_id = Some(job.id);
                            }
                        });
                        row.col(|ui| {
                            ui.label(RichText::new(&job.name).strong().color(tokens.text));
                        });
                        row.col(|ui| {
                            let target_lbl = if let Some(ext_id) = &job.external_job_id {
                                format!("{} ({}: {ext_id})", job.engine_id, job.backend)
                            } else {
                                format!("{} ({})", job.engine_id, job.backend)
                            };
                            ui.label(RichText::new(target_lbl).small().color(tokens.text_muted));
                        });
                        row.col(|ui| {
                            let suffix = job
                                .parallel_progress
                                .map(|(done, total)| format!(" ({done}/{total})"))
                                .unwrap_or_default();
                            let (txt, col) = match job.status {
                                JobStatus::Queued => (format!("Queued{suffix}"), tokens.text_muted),
                                JobStatus::Running => (format!("Running{suffix}"), tokens.status_warning),
                                JobStatus::Cancelling => (format!("Cancelling{suffix}"), tokens.status_warning),
                                JobStatus::Completed => (format!("Completed{suffix}"), tokens.status_success),
                                JobStatus::Failed(c) => (format!("Failed ({c}){suffix}"), tokens.status_error),
                                JobStatus::Cancelled => (format!("Cancelled{suffix}"), tokens.status_warning),
                            };
                            zed_status_dot(ui, &tokens, col, &txt);
                        });
                        row.col(|ui| {
                            ui.monospace(format!("{:.1}", job.elapsed_secs));
                        });
                        row.col(|ui| {
                            if let Some(e) = job.scf_energies_ha.last() {
                                ui.monospace(format!("{e:.6}"));
                            } else {
                                ui.label(RichText::new("-").color(tokens.text_placeholder));
                            }
                        });
                        row.col(|ui| {
                            ui.horizontal(|ui| {
                                let is_running =
                                    matches!(job.status, JobStatus::Running | JobStatus::Queued);
                                if is_running
                                    && zed_pill(ui, &tokens, false, "Cancel", None).clicked()
                                {
                                    cancel_id = Some(job.id);
                                }
                                if job.backend.starts_with("k8s:")
                                    && matches!(job.status, JobStatus::Completed | JobStatus::Running)
                                    && zed_pill(ui, &tokens, false, "Pull Artifacts", None).clicked()
                                {
                                    pull_id = Some(job.id);
                                }
                                let log_ready =
                                    is_running || job.output_path.exists() || !job.live_lines.is_empty();
                                if log_ready {
                                    let log_lbl = if is_running { "Live Log" } else { "Open Log" };
                                    if zed_pill(ui, &tokens, is_running, log_lbl, None).clicked() {
                                        open_log_id = Some(job.id);
                                    }
                                }
                                if let Some(fp) = &job.fchk_path
                                    && fp.exists()
                                    && zed_pill(ui, &tokens, false, "Open .fchk", None).clicked()
                                {
                                    open_fchk_path = Some(fp.clone());
                                }
                                let has_fchk = job.fchk_path.as_ref().is_some_and(|p| p.exists());
                                let has_ochk = job.checkpoint_path.as_ref().is_some_and(|p| {
                                    p.exists()
                                        && p.extension().and_then(|e| e.to_str()) == Some("ochk")
                                });
                                if (has_fchk || has_ochk)
                                    && zed_pill(ui, &tokens, false, "Cube...", None)
                                        .on_hover_text(
                                            "Generate 3D HOMO surface cube & open Surfaces & Contours",
                                        )
                                        .clicked()
                                {
                                    gen_cube_id = Some(job.id);
                                }
                            });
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
    if let Some(id) = pull_id {
        let cli = state.jobs_ui.cluster_cfg.to_cli_config();
        match state.job_manager.pull_kubernetes_artifacts(id, cli) {
            Ok(()) => {
                state.status_message = format!("Pulling Kubernetes pod artifacts for job #{id}...");
            }
            Err(e) => state.status_message = format!("Cluster pull error: {e}"),
        }
    }
    if let Some(id) = open_log_id {
        state.open_job_log(id);
    }
    if let Some(fp) = open_fchk_path {
        state.load_fchk_result(&fp, true);
    }
    if let Some(id) = gen_cube_id {
        state.generate_and_open_job_cube(id);
    }

    ui.add_space(6.0);

    // Side-by-side Live Log Tail & Convergence Plot Cards
    if let Some(sel) = state
        .jobs_ui
        .selected_job_id
        .and_then(|id| state.job_manager.jobs.iter().find(|j| j.id == id))
        .or_else(|| state.job_manager.jobs.last())
        .cloned()
    {
        let avail_w = ui.available_width();
        let avail_h = ui.available_height().max(220.0);
        let left_w = (avail_w * 0.49 - 4.0).max(240.0);
        let right_w = (avail_w - left_w - 10.0).max(240.0);

        ui.horizontal_top(|ui| {
            // Left Card: Live Log Tail
            ui.allocate_ui_with_layout(
                egui::vec2(left_w, avail_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    Frame::new()
                        .fill(tokens.toolbar_bg)
                        .stroke(Stroke::new(1.0, tokens.border_variant))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let has_telemetry = !sel.telemetry_lines.is_empty();
                                ui.strong(format!("Live Log Tail · #{} {}", sel.id, sel.name));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if zed_pill(ui, &tokens, false, "Full Log", None).clicked() {
                                            state.open_job_log(sel.id);
                                        }
                                        if has_telemetry {
                                            if zed_pill(
                                                ui,
                                                &tokens,
                                                state.jobs_ui.show_telemetry_view,
                                                "Telemetry",
                                                None,
                                            )
                                            .on_hover_text(
                                                "Show OpenQC / Execution Telemetry & Benchmark Report",
                                            )
                                            .clicked()
                                            {
                                                state.jobs_ui.show_telemetry_view = true;
                                            }
                                            if zed_pill(
                                                ui,
                                                &tokens,
                                                !state.jobs_ui.show_telemetry_view,
                                                "Tail",
                                                None,
                                            )
                                            .clicked()
                                            {
                                                state.jobs_ui.show_telemetry_view = false;
                                            }
                                        }
                                        ui.label(
                                            RichText::new(format!("{} lines", sel.live_lines.len()))
                                                .small()
                                                .color(tokens.text_muted),
                                        );
                                    },
                                );
                            });
                            ui.horizontal(|ui| {
                                if sel.output_path.exists() {
                                    state.log_index.sync_file(&sel.output_path);
                                    if ui.small_button("Copy all").clicked() {
                                        let all = state.log_index.read_all_text();
                                        if !all.is_empty() {
                                            ui.ctx().copy_text(all);
                                            state.status_message = "Copied full log file to clipboard.".into();
                                        }
                                    }
                                    if ui.small_button("Open log file").clicked() {
                                        #[cfg(target_os = "windows")]
                                        let _ = std::process::Command::new("cmd")
                                            .args(["/C", "start", "", &sel.output_path.to_string_lossy()])
                                            .spawn();
                                        #[cfg(target_os = "macos")]
                                        let _ = std::process::Command::new("open").arg(&sel.output_path).spawn();
                                        #[cfg(all(unix, not(target_os = "macos")))]
                                        let _ = std::process::Command::new("xdg-open").arg(&sel.output_path).spawn();
                                    }
                                }
                                ui.label("Find:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.log_index.find_query)
                                        .desired_width(140.0),
                                );
                            });
                            ui.separator();
                            let log_h = (avail_h - 74.0).max(150.0);
                            if state.jobs_ui.show_telemetry_view && !sel.telemetry_lines.is_empty() {
                                let tail_body = sel.telemetry_lines.join("\n");
                                egui::ScrollArea::both()
                                    .id_salt(("job_tel_scroll", sel.id))
                                    .auto_shrink([false, false])
                                    .max_height(log_h)
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(tail_body)
                                                    .monospace()
                                                    .size(11.5)
                                                    .color(tokens.text),
                                            )
                                            .extend(),
                                        );
                                    });
                            } else if sel.output_path.exists() && state.log_index.total_lines() > 0 {
                                let q = state.log_index.find_query.clone();
                                let row_h = 16.0;
                                if !q.trim().is_empty() {
                                    state.log_index.search_whole_file(&q);
                                    let matches = state.log_index.find_matches.clone();
                                    egui::ScrollArea::vertical()
                                        .id_salt(("job_tail_find_scroll", sel.id))
                                        .auto_shrink([false, false])
                                        .max_height(log_h)
                                        .show_rows(ui, row_h, matches.len(), |ui, row_range| {
                                            for idx in row_range {
                                                let ln = matches[idx];
                                                if let Some(line) = state.log_index.read_line_range(ln, ln + 1).into_iter().next() {
                                                    ui.label(
                                                        RichText::new(format!("{:>6}: {line}", ln + 1))
                                                            .monospace()
                                                            .size(11.5)
                                                            .color(tokens.text_accent),
                                                    );
                                                }
                                            }
                                        });
                                } else {
                                    let total = state.log_index.total_lines();
                                    egui::ScrollArea::vertical()
                                        .id_salt(("job_tail_scroll", sel.id))
                                        .auto_shrink([false, false])
                                        .max_height(log_h)
                                        .stick_to_bottom(matches!(sel.status, JobStatus::Running | JobStatus::Cancelling))
                                        .show_rows(ui, row_h, total, |ui, row_range| {
                                            let lines = state.log_index.read_line_range(row_range.start, row_range.end);
                                            for line in &lines {
                                                ui.label(
                                                    RichText::new(line)
                                                        .monospace()
                                                        .size(11.5)
                                                        .color(tokens.text),
                                                );
                                            }
                                        });
                                }
                            } else {
                                let tail_body = sel.log_tail.join("\n");
                                egui::ScrollArea::both()
                                    .id_salt(("job_tail_scroll_fb", sel.id))
                                    .auto_shrink([false, false])
                                    .max_height(log_h)
                                    .stick_to_bottom(true)
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(tail_body)
                                                    .monospace()
                                                    .size(11.5)
                                                    .color(tokens.text),
                                            )
                                            .extend(),
                                        );
                                    });
                            }
                        });
                },
            );

            ui.add_space(6.0);

            // Right Card: Live SCF & Opt Convergence Plot
            ui.allocate_ui_with_layout(
                egui::vec2(right_w, avail_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    Frame::new()
                        .fill(tokens.toolbar_bg)
                        .stroke(Stroke::new(1.0, tokens.border_variant))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.strong("SCF & Opt Convergence");
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if let Some(e) = sel.scf_energies_ha.last() {
                                            ui.label(
                                                RichText::new(format!("Last: {e:.6} Ha"))
                                                    .monospace()
                                                    .small()
                                                    .color(tokens.text_accent),
                                            );
                                        }
                                    },
                                );
                            });
                            ui.separator();
                            let plot_h = (avail_h - 46.0).max(160.0);
                            if sel.scf_energies_ha.len() >= 2 || sel.opt_energies_ha.len() >= 2 {
                                Plot::new(("live_scf_plot", sel.id))
                                    .height(plot_h)
                                    .legend(Legend::default())
                                    .x_axis_label("Iteration / Step")
                                    .y_axis_label("Energy (Ha)")
                                    .label_formatter(crate::spectra_ui::plot_label_formatter(
                                        "Iter",
                                        "",
                                        "Energy",
                                        "Ha",
                                    ))
                                    .show(ui, |plot_ui| {
                                        if sel.scf_energies_ha.len() >= 2 {
                                            let pts: PlotPoints<'_> = sel
                                                .scf_energies_ha
                                                .iter()
                                                .enumerate()
                                                .map(|(i, &e)| [(i + 1) as f64, e])
                                                .collect();
                                            plot_ui.line(
                                                Line::new("SCF Cycles", pts)
                                                    .color(tokens.text_accent)
                                                    .width(1.6),
                                            );
                                        }
                                        if sel.opt_energies_ha.len() >= 2 {
                                            let scale = if sel.scf_energies_ha.len()
                                                >= sel.opt_energies_ha.len()
                                            {
                                                (sel.scf_energies_ha.len() as f64)
                                                    / (sel.opt_energies_ha.len() as f64)
                                            } else {
                                                1.0
                                            };
                                            let opt_pts: PlotPoints<'_> = sel
                                                .opt_energies_ha
                                                .iter()
                                                .enumerate()
                                                .map(|(i, &e)| [((i + 1) as f64) * scale, e])
                                                .collect();
                                            plot_ui.line(
                                                Line::new("Opt Step Energy", opt_pts)
                                                    .color(tokens.status_success)
                                                    .width(2.2),
                                            );
                                        }
                                    });
                            } else {
                                ui.allocate_ui(egui::vec2(right_w - 16.0, plot_h), |ui| {
                                    ui.centered_and_justified(|ui| {
                                        ui.label(
                                            RichText::new("Waiting for >= 2 SCF energy steps...")
                                                .small()
                                                .color(tokens.text_muted),
                                        );
                                    });
                                });
                            }
                        });
                },
            );
        });
    }
}

fn draw_cluster_config_view(ui: &mut Ui, state: &mut WorkbenchState) {
    let tokens = state.theme_tokens.clone();
    if state.jobs_ui.compute_target == ComputeTargetKind::LocalWorkstation {
        Frame::new()
            .fill(tokens.elevated_surface_bg)
            .stroke(Stroke::new(1.0, tokens.border_variant))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Select a cluster target above or switch directly:");
                    if zed_pill(ui, &tokens, false, "Configure Kubernetes", None).clicked() {
                        state.jobs_ui.compute_target = ComputeTargetKind::KubernetesCluster;
                    }
                    if zed_pill(ui, &tokens, false, "Configure Slurm HPC", None).clicked() {
                        state.jobs_ui.compute_target = ComputeTargetKind::SlurmHpcParallel;
                    }
                });
            });
        return;
    }

    match state.jobs_ui.compute_target {
        ComputeTargetKind::KubernetesCluster => draw_kubernetes_planner(ui, state),
        ComputeTargetKind::SlurmHpcParallel => draw_slurm_planner(ui, state),
        ComputeTargetKind::LocalWorkstation => {}
    }
}

fn draw_utilities_view(ui: &mut Ui, state: &mut WorkbenchState) {
    let tokens = state.theme_tokens.clone();

    Frame::new()
        .fill(tokens.elevated_surface_bg)
        .stroke(Stroke::new(1.0, tokens.border_variant))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("Engine Discovery");
                if zed_pill(
                    ui,
                    &tokens,
                    true,
                    "Auto-Detect All (Gaussian / ORCA / OpenQC)",
                    None,
                )
                .clicked()
                {
                    state.run_engine_auto_detect();
                }
                if zed_pill(ui, &tokens, false, "Detect OpenQC Only", None).clicked() {
                    if let Some(found) = discover_openqc_executable() {
                        state.prefs.external_engines.openqc_executable =
                            Some(found.to_string_lossy().into_owned());
                        state.openqc_detected = true;
                        state.status_message = format!("Detected openqc at {}", found.display());
                    } else {
                        state.status_message =
                            "openqc executable not found on OPENQC_BIN or PATH".into();
                    }
                }
                if zed_pill(ui, &tokens, false, "Save Preferences TOML", None).clicked() {
                    let path = AppPreferences::default_config_path();
                    match state.prefs.save_to_file(&path) {
                        Ok(()) => {
                            state.status_message =
                                format!("Saved preferences to {}", path.display());
                        }
                        Err(e) => {
                            state.status_message = format!("Save preferences error: {e}");
                        }
                    }
                }
            });

            ui.add_space(6.0);
            let cfg = &mut state.prefs.external_engines;
            ui.horizontal_wrapped(|ui| {
                let mut backend = cfg.openqc_backend.clone().unwrap_or_else(|| "auto".into());
                ui.label("OpenQC-RS Backend:");
                for b in ["auto", "cpu", "cuda"] {
                    if zed_pill(ui, &tokens, backend == b, b, None).clicked() {
                        cfg.openqc_backend = Some(b.to_string());
                        backend = b.to_string();
                    }
                }
                if zed_pill(ui, &tokens, false, "Probe Backends", None).clicked() {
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

            ui.separator();
            let cfg = &mut state.prefs.external_engines;
            egui::Grid::new("jobs_engine_paths_grid")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    draw_path_row_grid(
                        ui,
                        "OpenQC-RS (openqc):",
                        &mut cfg.openqc_executable,
                        false,
                    );
                    draw_path_row_grid(
                        ui,
                        "Gaussian (external program you already have; not included):",
                        &mut cfg.gaussian_executable,
                        false,
                    );
                    draw_path_row_grid(ui, "formchk:", &mut cfg.formchk_executable, false);
                    draw_path_row_grid(ui, "cubegen:", &mut cfg.cubegen_executable, false);
                    draw_path_row_grid(ui, "ORCA:", &mut cfg.orca_executable, false);
                    draw_path_row_grid(ui, "GAUSS_EXEDIR:", &mut cfg.gauss_exedir, true);
                    draw_path_row_grid(ui, "GAUSS_SCRDIR:", &mut cfg.scratch_dir, true);
                });
        });

    ui.add_space(8.0);

    // Utility Bridges Card
    Frame::new()
        .fill(tokens.elevated_surface_bg)
        .stroke(Stroke::new(1.0, tokens.border_variant))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.strong("Checkpoint & Volumetric Cube Bridges");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(".chk:");
                ui.add(
                    egui::TextEdit::singleline(&mut state.jobs_ui.formchk_chk_path)
                        .desired_width(220.0),
                );
                if ui.small_button("Browse .chk...").clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .add_filter("Checkpoint", &["chk"])
                        .pick_file()
                {
                    state.jobs_ui.formchk_chk_path = p.to_string_lossy().into_owned();
                }
                let r_fc = ui.button("Run formchk & Load");
                with_tip(&r_fc, ui, HelpTopic::FormchkAndCubegen, &mut state.help_ui);
                if r_fc.clicked() {
                    let chk = PathBuf::from(state.jobs_ui.formchk_chk_path.trim());
                    let fchk = chk.with_extension("fchk");
                    match run_formchk(&state.prefs.external_engines, &chk, &fchk) {
                        Ok(()) => {
                            state.load_fchk_result(&fchk, true);
                            state.status_message = format!("Generated & loaded {}", fchk.display());
                        }
                        Err(e) => state.status_message = format!("formchk error: {e}"),
                    }
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Surface Kind:");
                for (idx, lbl) in [
                    (0, "HOMO"),
                    (1, "LUMO"),
                    (2, "MO #"),
                    (3, "Density"),
                    (4, "ESP"),
                    (5, "Spin"),
                ] {
                    if zed_pill(
                        ui,
                        &tokens,
                        state.jobs_ui.cubegen_kind_idx == idx,
                        lbl,
                        None,
                    )
                    .clicked()
                    {
                        state.jobs_ui.cubegen_kind_idx = idx;
                    }
                }
                if state.jobs_ui.cubegen_kind_idx == 2 {
                    ui.add(
                        egui::DragValue::new(&mut state.jobs_ui.cubegen_mo_index).range(1..=9999),
                    );
                }
                for (q, lbl) in [
                    (CubegenQuality::Coarse, "Coarse"),
                    (CubegenQuality::Medium, "Medium"),
                    (CubegenQuality::Fine, "Fine"),
                ] {
                    if zed_pill(ui, &tokens, state.jobs_ui.cubegen_quality == q, lbl, None)
                        .clicked()
                    {
                        state.jobs_ui.cubegen_quality = q;
                    }
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(".fchk:");
                ui.add(
                    egui::TextEdit::singleline(&mut state.jobs_ui.cubegen_fchk_path)
                        .desired_width(220.0),
                );
                if ui.small_button("Browse .fchk...").clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .add_filter("Formatted Ckp", &["fchk", "fch"])
                        .pick_file()
                {
                    state.jobs_ui.cubegen_fchk_path = p.to_string_lossy().into_owned();
                }
                if ui.button("Run cubegen & Load").clicked() {
                    let fchk = PathBuf::from(state.jobs_ui.cubegen_fchk_path.trim());
                    let kind = selected_cubegen_kind(&state.jobs_ui);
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
                            state.open_and_focus_window("os_win_openqb_surfaces");
                            state.status_message = format!("Generated & loaded {}", cube.display());
                        }
                        Err(e) => state.status_message = format!("cubegen error: {e}"),
                    }
                }
            });

            ui.horizontal_wrapped(|ui| {
                ui.label(".ochk:");
                ui.add(
                    egui::TextEdit::singleline(&mut state.jobs_ui.openqc_ochk_path)
                        .desired_width(220.0),
                );
                if ui.small_button("Browse .ochk...").clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .add_filter("OpenQC Checkpoint", &["ochk"])
                        .pick_file()
                {
                    state.jobs_ui.openqc_ochk_path = p.to_string_lossy().into_owned();
                }
                if ui.button("Run OpenQC Cube & Load").clicked() {
                    let ochk = PathBuf::from(state.jobs_ui.openqc_ochk_path.trim());
                    let kind = selected_cubegen_kind(&state.jobs_ui);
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
                            state.open_and_focus_window("os_win_openqb_surfaces");
                            state.status_message =
                                format!("Generated & loaded OpenQC cube {}", cube.display());
                        }
                        Err(e) => state.status_message = format!("OpenQC cube error: {e}"),
                    }
                }
            });
        });
}

fn selected_cubegen_kind(jobs_ui: &JobsUiState) -> CubegenKind {
    match jobs_ui.cubegen_kind_idx {
        0 => CubegenKind::MoHomo,
        1 => CubegenKind::MoLumo,
        2 => CubegenKind::MoIndex(jobs_ui.cubegen_mo_index),
        3 => CubegenKind::DensityScf,
        4 => CubegenKind::PotentialScf,
        _ => CubegenKind::SpinScf,
    }
}

fn draw_path_row_grid(ui: &mut Ui, label: &str, target: &mut Option<String>, is_dir: bool) {
    ui.label(label);
    let mut val = target.clone().unwrap_or_default();
    ui.horizontal(|ui| {
        if ui
            .add(egui::TextEdit::singleline(&mut val).desired_width(300.0))
            .changed()
        {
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
    ui.end_row();
}

fn active_engine_extensions(engine_idx: usize) -> (&'static str, &'static str, &'static str) {
    match engine_idx {
        1 => ("orca", "inp", "out"),
        2 => ("openqc", "gjf", "log"),
        _ => ("gaussian", "gjf", "log"),
    }
}

fn draw_kubernetes_planner(ui: &mut Ui, state: &mut WorkbenchState) {
    let tokens = state.theme_tokens.clone();
    let frame_count = state
        .active_group()
        .map(|g| g.frames.len())
        .unwrap_or(1)
        .max(1);
    let (engine_id, input_ext, output_ext) =
        active_engine_extensions(state.calc_setup_ui.engine_idx);
    let stem = state.calc_setup_ui.job_stem.trim().to_string();
    let job_name = if stem.is_empty() {
        "openqb-qc-job".to_string()
    } else {
        stem
    };

    let (k8s_spec, yaml) = {
        let cfg = &state.jobs_ui.cluster_cfg;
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
        (k8s_spec, yaml)
    };
    let _ = k8s_spec;

    let avail_w = ui.available_width();
    let avail_h = ui.available_height().max(320.0);
    let left_w = (avail_w * 0.50).max(280.0);
    let right_w = (avail_w - left_w - 10.0).max(240.0);
    let mut submit_mode: Option<bool> = None;

    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(left_w, avail_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                Frame::new()
                    .fill(tokens.elevated_surface_bg)
                    .stroke(Stroke::new(1.0, tokens.border_variant))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.strong("Kubernetes Batch Job Spec");
                        ui.add_space(6.0);
                        let cfg = &mut state.jobs_ui.cluster_cfg;
                        egui::Grid::new("k8s_cfg_grid")
                            .num_columns(2)
                            .spacing([12.0, 6.0])
                            .show(ui, |ui| {
                                ui.label("Namespace:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut cfg.k8s_namespace)
                                        .desired_width(200.0),
                                );
                                ui.end_row();
                                ui.label("Container Image:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut cfg.container_image)
                                        .desired_width(240.0),
                                );
                                ui.end_row();
                                ui.label("Scratch PVC:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut cfg.pvc_claim)
                                        .desired_width(200.0),
                                );
                                ui.end_row();
                                ui.label("kubectl Path:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut cfg.kubectl_path)
                                        .desired_width(200.0),
                                );
                                ui.end_row();
                                ui.label("Resources:");
                                ui.horizontal_wrapped(|ui| {
                                    ui.add(
                                        egui::DragValue::new(&mut cfg.cpu_cores)
                                            .range(1..=256)
                                            .prefix("CPU "),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut cfg.memory_gi)
                                            .range(1..=1024)
                                            .prefix("RAM ")
                                            .suffix("Gi"),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut cfg.gpu_count)
                                            .range(0..=16)
                                            .prefix("GPU "),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut cfg.parallelism)
                                            .range(1..=128)
                                            .prefix("Par "),
                                    );
                                });
                                ui.end_row();
                            });

                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            if zed_pill(ui, &tokens, true, "Submit Live (kubectl apply)", None)
                                .clicked()
                            {
                                submit_mode = Some(false);
                            }
                            if frame_count > 1
                                && zed_pill(
                                    ui,
                                    &tokens,
                                    false,
                                    &format!("Indexed Batch ({frame_count} frames)"),
                                    None,
                                )
                                .clicked()
                            {
                                submit_mode = Some(true);
                            }
                            if ui.button("Export YAML...").clicked()
                                && let Some(path) = rfd::FileDialog::new()
                                    .set_file_name(format!("{job_name}_k8s_job.yaml"))
                                    .save_file()
                            {
                                match std::fs::write(&path, &yaml) {
                                    Ok(()) => {
                                        state.status_message =
                                            format!("Exported K8s manifest to {}", path.display())
                                    }
                                    Err(e) => {
                                        state.status_message = format!("K8s export error: {e}")
                                    }
                                }
                            }
                        });
                    });
            },
        );
        ui.add_space(6.0);
        ui.allocate_ui_with_layout(
            egui::vec2(right_w, avail_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                Frame::new()
                    .fill(tokens.toolbar_bg)
                    .stroke(Stroke::new(1.0, tokens.border_variant))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.strong("Kubernetes Job YAML Preview");
                        ui.separator();
                        egui::ScrollArea::both()
                            .auto_shrink([false, false])
                            .max_height((avail_h - 48.0).max(200.0))
                            .show(ui, |ui| {
                                ui.monospace(yaml);
                            });
                    });
            },
        );
    });

    if let Some(all_frames) = submit_mode {
        submit_calc_setup(state, ComputeTargetKind::KubernetesCluster, all_frames);
        state.jobs_ui.ui_tab = JobsUiTab::ExecutionQueue;
    }
}

fn draw_slurm_planner(ui: &mut Ui, state: &mut WorkbenchState) {
    let tokens = state.theme_tokens.clone();
    let frame_count = state
        .active_group()
        .map(|g| g.frames.len())
        .unwrap_or(1)
        .max(1);
    let (engine_id, input_ext, output_ext) =
        active_engine_extensions(state.calc_setup_ui.engine_idx);
    let stem = state.calc_setup_ui.job_stem.trim().to_string();
    let job_name = if stem.is_empty() {
        "openqb_hpc".to_string()
    } else {
        stem
    };

    let sbatch = {
        let cfg = &state.jobs_ui.cluster_cfg;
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
        build_slurm_sbatch_script(&slurm_spec)
    };

    let avail_w = ui.available_width();
    let avail_h = ui.available_height().max(320.0);
    let left_w = (avail_w * 0.50).max(280.0);
    let right_w = (avail_w - left_w - 10.0).max(240.0);
    let mut submit_mode: Option<bool> = None;

    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(left_w, avail_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                Frame::new()
                    .fill(tokens.elevated_surface_bg)
                    .stroke(Stroke::new(1.0, tokens.border_variant))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.strong("Slurm HPC Scheduler Spec");
                        ui.add_space(6.0);
                        let cfg = &mut state.jobs_ui.cluster_cfg;
                        egui::Grid::new("slurm_cfg_grid")
                            .num_columns(2)
                            .spacing([12.0, 6.0])
                            .show(ui, |ui| {
                                ui.label("Partition:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut cfg.slurm_partition)
                                        .desired_width(160.0),
                                );
                                ui.end_row();
                                ui.label("Walltime:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut cfg.slurm_walltime)
                                        .desired_width(120.0),
                                );
                                ui.end_row();
                                ui.label("Topology:");
                                ui.horizontal_wrapped(|ui| {
                                    ui.add(
                                        egui::DragValue::new(&mut cfg.slurm_nodes)
                                            .range(1..=128)
                                            .prefix("Nodes "),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut cfg.slurm_tasks_per_node)
                                            .range(1..=256)
                                            .prefix("Tasks/Node "),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut cfg.gpu_count)
                                            .range(0..=16)
                                            .prefix("GPU "),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut cfg.parallelism)
                                            .range(1..=128)
                                            .prefix("Array "),
                                    );
                                });
                                ui.end_row();
                                ui.label("sbatch:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut cfg.sbatch_path)
                                        .desired_width(180.0),
                                );
                                ui.end_row();
                                ui.label("squeue:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut cfg.squeue_path)
                                        .desired_width(180.0),
                                );
                                ui.end_row();
                                ui.label("scancel:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut cfg.scancel_path)
                                        .desired_width(180.0),
                                );
                                ui.end_row();
                            });

                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            if zed_pill(ui, &tokens, true, "Submit Live (sbatch)", None).clicked() {
                                submit_mode = Some(false);
                            }
                            if frame_count > 1
                                && zed_pill(
                                    ui,
                                    &tokens,
                                    false,
                                    &format!("Array Batch ({frame_count} frames)"),
                                    None,
                                )
                                .clicked()
                            {
                                submit_mode = Some(true);
                            }
                            if ui.button("Export .sbatch...").clicked()
                                && let Some(path) = rfd::FileDialog::new()
                                    .set_file_name(format!("{job_name}.sbatch"))
                                    .save_file()
                            {
                                match std::fs::write(&path, &sbatch) {
                                    Ok(()) => {
                                        state.status_message =
                                            format!("Exported Slurm script to {}", path.display())
                                    }
                                    Err(e) => {
                                        state.status_message = format!("Slurm export error: {e}")
                                    }
                                }
                            }
                        });
                    });
            },
        );
        ui.add_space(6.0);
        ui.allocate_ui_with_layout(
            egui::vec2(right_w, avail_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                Frame::new()
                    .fill(tokens.toolbar_bg)
                    .stroke(Stroke::new(1.0, tokens.border_variant))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.strong("Slurm .sbatch Script Preview");
                        ui.separator();
                        egui::ScrollArea::both()
                            .auto_shrink([false, false])
                            .max_height((avail_h - 48.0).max(200.0))
                            .show(ui, |ui| {
                                ui.monospace(sbatch);
                            });
                    });
            },
        );
    });

    if let Some(all_frames) = submit_mode {
        submit_calc_setup(state, ComputeTargetKind::SlurmHpcParallel, all_frames);
        state.jobs_ui.ui_tab = JobsUiTab::ExecutionQueue;
    }
}
