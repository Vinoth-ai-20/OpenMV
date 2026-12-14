//! Typed Calculation Setup Panel (Job Type, Method, Link 0, Title, General, Guess,
//! NBO, Population, PBC, Solvation, Additional Input, Schemes), live `.gjf`/`.inp`
//! preview, and one-click Quick Launch submission.

use std::path::PathBuf;

use crate::icons::{Icon, zed_icon_pill};
use crate::zed_widgets::{zed_pill, zed_status_dot};
use egui::{Color32, CornerRadius, Frame, Margin, RichText, Stroke, Ui};
use external_engine_adapter::{
    ComputationalEngine, EngineStatus, GaussianEngine, OpenQcEngine, OrcaEngine,
};
use gaussian_io::{
    DispersionModel, EspChargeMethod, ExcitedStateKind, GaussianJobSpec, GuessMode, IrcDirection,
    JobTypeSpec, MethodFamily, NboMode, OptTarget, PopLevel, SolvationModel, SpinTreatment,
};
use preferences::CalculationScheme;

use crate::WorkbenchState;
use crate::help_system::{HelpTopic, with_tip};
use crate::jobs_ui::ComputeTargetKind;
use job_manager::BatchTaskInput;
use job_manager::cluster::{K8sClusterSpec, SlurmClusterSpec};
use molecule_model::MoleculeGroup;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupSubTab {
    JobType,
    Method,
    Link0Title,
    GeneralGuess,
    NboPop,
    PbcSolvation,
    SchemesAndExtras,
}

pub struct CalcSetupUiState {
    pub subtab: SetupSubTab,
    pub engine_idx: usize,
    pub spec: GaussianJobSpec,
    pub job_stem: String,
    pub work_dir: String,
    pub new_scheme_name: String,
}

impl Default for CalcSetupUiState {
    fn default() -> Self {
        let work_dir = std::env::temp_dir()
            .join("openqb_jobs")
            .to_string_lossy()
            .into_owned();
        let mut spec = GaussianJobSpec::default();
        spec.link0.mem = Some("512MB".into());
        spec.link0.nprocshared = Some(4);
        Self {
            subtab: SetupSubTab::JobType,
            engine_idx: 0,
            spec,
            job_stem: "calc_job".into(),
            work_dir,
            new_scheme_name: "Custom DFT Opt+Freq".into(),
        }
    }
}

pub fn quick_launch_active_setup(state: &mut WorkbenchState) {
    let target = state.jobs_ui.compute_target;
    submit_calc_setup(state, target, false);
}

pub fn submit_calc_setup(state: &mut WorkbenchState, target: ComputeTargetKind, all_frames: bool) {
    let Some(group) = state.active_group().cloned() else {
        state.status_message = "No active molecule to submit".into();
        return;
    };
    let stem = if state.calc_setup_ui.job_stem.trim().is_empty() {
        "calc_job".to_string()
    } else {
        state.calc_setup_ui.job_stem.trim().to_string()
    };
    let work_dir = PathBuf::from(state.calc_setup_ui.work_dir.trim());
    let engines: [&dyn ComputationalEngine; 3] = [&GaussianEngine, &OrcaEngine, &OpenQcEngine];
    let engine = engines[state.calc_setup_ui.engine_idx.min(2)];
    let multi_frame = all_frames && group.frames.len() > 1;

    if target == ComputeTargetKind::LocalWorkstation
        && !matches!(
            engine.probe_installation(&state.prefs.external_engines),
            EngineStatus::Available { .. }
        )
    {
        state.run_engine_auto_detect();
    }

    match target {
        ComputeTargetKind::KubernetesCluster | ComputeTargetKind::SlurmHpcParallel => {
            let mut task_files: Vec<(String, String)> = Vec::new();
            let mut output_ext = "log".to_string();
            let mut input_ext = if engine.id() == "orca" { "inp" } else { "gjf" }.to_string();

            if multi_frame {
                for (idx, frame) in group.frames.iter().enumerate() {
                    let task_stem = format!("{stem}_task_{idx}");
                    let frame_group = MoleculeGroup::new(
                        group.id,
                        format!("{}_{idx}", group.name),
                        frame.clone(),
                    );
                    let generated = match engine.generate_input(
                        &state.calc_setup_ui.spec,
                        &frame_group,
                        &task_stem,
                    ) {
                        Ok(g) => g,
                        Err(e) => {
                            state.status_message =
                                format!("Input generation error (frame {idx}): {e}");
                            return;
                        }
                    };
                    output_ext = generated.output_extension;
                    if let Some(ext) = std::path::Path::new(&generated.filename)
                        .extension()
                        .and_then(|e| e.to_str())
                    {
                        input_ext = ext.to_string();
                    }
                    task_files.push((generated.filename, generated.contents));
                }
            } else {
                let generated =
                    match engine.generate_input(&state.calc_setup_ui.spec, &group, &stem) {
                        Ok(g) => g,
                        Err(e) => {
                            state.status_message = format!("Input generation error: {e}");
                            return;
                        }
                    };
                output_ext = generated.output_extension;
                if let Some(ext) = std::path::Path::new(&generated.filename)
                    .extension()
                    .and_then(|e| e.to_str())
                {
                    input_ext = ext.to_string();
                }
                task_files.push((generated.filename, generated.contents));
            }

            let cli = state.jobs_ui.cluster_cfg.to_cli_config();
            let cfg = &state.jobs_ui.cluster_cfg;
            if target == ComputeTargetKind::KubernetesCluster {
                let spec = K8sClusterSpec {
                    job_stem: stem.clone(),
                    engine_id: engine.id().into(),
                    input_extension: input_ext,
                    output_extension: output_ext,
                    namespace: cfg.k8s_namespace.clone(),
                    container_image: cfg.container_image.clone(),
                    pvc_claim: cfg.pvc_claim.clone(),
                    cpu_cores: cfg.cpu_cores,
                    memory_gi: cfg.memory_gi,
                    gpu_count: cfg.gpu_count,
                    parallelism: cfg.parallelism,
                    task_count: task_files.len(),
                };
                match state
                    .job_manager
                    .submit_kubernetes_job(&spec, work_dir, &task_files, cli)
                {
                    Ok(id) => {
                        state.jobs_ui.selected_job_id = Some(id);
                        state.following_job_id = Some(id);
                        state.follow_running_job = true;
                        state.log_viewer_mode = crate::LogViewerMode::AutoFollowJob;
                        state.open_and_focus_window("os_win_openqb_job_manager");
                        state.open_and_focus_window("os_win_openqb_log_viewer");
                        state.status_message = format!(
                            "Submitted live Kubernetes Job #{id} ({} task(s)) in ns '{}'",
                            task_files.len(),
                            spec.namespace
                        );
                    }
                    Err(e) => {
                        state.status_message = format!("Kubernetes submit error: {e}");
                    }
                }
            } else {
                let spec = SlurmClusterSpec {
                    job_stem: stem.clone(),
                    engine_id: engine.id().into(),
                    input_extension: input_ext,
                    output_extension: output_ext,
                    partition: cfg.slurm_partition.clone(),
                    nodes: cfg.slurm_nodes,
                    tasks_per_node: cfg.slurm_tasks_per_node,
                    cpus_per_task: cfg.cpu_cores,
                    memory_gi: cfg.memory_gi,
                    walltime: cfg.slurm_walltime.clone(),
                    gpu_count: cfg.gpu_count,
                    parallelism: cfg.parallelism,
                    task_count: task_files.len(),
                };
                match state
                    .job_manager
                    .submit_slurm_job(&spec, work_dir, &task_files, cli)
                {
                    Ok(id) => {
                        state.jobs_ui.selected_job_id = Some(id);
                        state.following_job_id = Some(id);
                        state.follow_running_job = true;
                        state.log_viewer_mode = crate::LogViewerMode::AutoFollowJob;
                        state.open_and_focus_window("os_win_openqb_job_manager");
                        state.open_and_focus_window("os_win_openqb_log_viewer");
                        state.status_message = format!(
                            "Submitted Slurm HPC Job #{id} ({} task(s)) on partition '{}'",
                            task_files.len(),
                            spec.partition
                        );
                    }
                    Err(e) => {
                        state.status_message = format!("Slurm submit error: {e}");
                    }
                }
            }
            return;
        }
        ComputeTargetKind::LocalWorkstation => {}
    }

    if multi_frame {
        let mut batch_tasks = Vec::with_capacity(group.frames.len());
        for (idx, frame) in group.frames.iter().enumerate() {
            let task_stem = format!("{stem}_task_{idx}");
            let frame_group =
                MoleculeGroup::new(group.id, format!("{}_{idx}", group.name), frame.clone());
            let generated =
                match engine.generate_input(&state.calc_setup_ui.spec, &frame_group, &task_stem) {
                    Ok(g) => g,
                    Err(e) => {
                        state.status_message = format!("Input generation error (frame {idx}): {e}");
                        return;
                    }
                };
            let input_path = work_dir.join(&generated.filename);
            let output_path = work_dir.join(format!("{task_stem}.{}", generated.output_extension));
            let cmd = match engine.prepare_command(
                &state.prefs.external_engines,
                &work_dir,
                &input_path,
                &output_path,
            ) {
                Ok(c) => c,
                Err(e) => {
                    state.status_message = format!("{e}");
                    return;
                }
            };
            batch_tasks.push(BatchTaskInput {
                name: task_stem,
                input_path,
                input_contents: generated.contents,
                cmd,
            });
        }
        let workers = state.jobs_ui.cluster_cfg.parallelism.max(1) as usize;
        match state.job_manager.submit_local_parallel_batch(
            &stem,
            engine.id(),
            work_dir,
            batch_tasks,
            workers,
        ) {
            Ok(id) => {
                state.jobs_ui.selected_job_id = Some(id);
                state.following_job_id = Some(id);
                state.follow_running_job = true;
                state.log_viewer_mode = crate::LogViewerMode::AutoFollowJob;
                state.open_and_focus_window("os_win_openqb_job_manager");
                state.open_and_focus_window("os_win_openqb_log_viewer");
                state.status_message = format!(
                    "Submitted local parallel batch #{id} ({} frames, {workers} workers)",
                    group.frames.len()
                );
            }
            Err(e) => {
                state.status_message = format!("Parallel batch error: {e}");
            }
        }
        return;
    }

    let generated = match engine.generate_input(&state.calc_setup_ui.spec, &group, &stem) {
        Ok(g) => g,
        Err(e) => {
            state.status_message = format!("Input generation error: {e}");
            return;
        }
    };
    let input_path = work_dir.join(&generated.filename);
    let output_path = work_dir.join(format!("{stem}.{}", generated.output_extension));
    let chk_path = generated.checkpoint_filename.map(|c| work_dir.join(c));

    if engine.id() == "openqc" {
        match OpenQcEngine.probe_installation(&state.prefs.external_engines) {
            EngineStatus::Available { executable } => {
                let backend = state
                    .prefs
                    .external_engines
                    .openqc_backend
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("auto")
                    .to_string();
                match state.job_manager.submit_openqc_rpc(
                    &stem,
                    &executable,
                    work_dir,
                    input_path,
                    &generated.contents,
                    &backend,
                ) {
                    Ok(id) => {
                        state.jobs_ui.selected_job_id = Some(id);
                        state.following_job_id = Some(id);
                        state.follow_running_job = true;
                        state.log_viewer_mode = crate::LogViewerMode::AutoFollowJob;
                        state.open_and_focus_window("os_win_openqb_job_manager");
                        state.open_and_focus_window("os_win_openqb_log_viewer");
                        state.status_message =
                            format!("Submitted live OpenQC-RS RPC job #{id} (backend={backend})");
                    }
                    Err(e) => {
                        state.status_message = format!("Failed to launch OpenQC-RS RPC: {e}");
                    }
                }
            }
            EngineStatus::NotConfigured => {
                state.status_message =
                    "OpenQC-RS executable is not configured (set path or Auto-Detect in Current Jobs -> External Engine Preferences)".into();
            }
            EngineStatus::MissingExecutable(p) => {
                state.status_message = format!(
                    "Configured OpenQC-RS executable does not exist on disk: {}",
                    p.display()
                );
            }
        }
        return;
    }

    match engine.prepare_command(
        &state.prefs.external_engines,
        &work_dir,
        &input_path,
        &output_path,
    ) {
        Ok(cmd) => match state.job_manager.submit_prepared(
            &stem,
            engine.id(),
            input_path,
            &generated.contents,
            chk_path,
            cmd,
        ) {
            Ok(id) => {
                state.jobs_ui.selected_job_id = Some(id);
                state.following_job_id = Some(id);
                state.follow_running_job = true;
                state.log_viewer_mode = crate::LogViewerMode::AutoFollowJob;
                state.open_and_focus_window("os_win_openqb_job_manager");
                state.open_and_focus_window("os_win_openqb_log_viewer");
                state.status_message = format!("Submitted job #{id} via {}", engine.display_name());
            }
            Err(e) => {
                state.status_message = format!("Failed to launch subprocess: {e}");
            }
        },
        Err(e) => {
            state.status_message = format!("{e}");
        }
    }
}

pub fn draw_calc_setup(ui: &mut Ui, state: &mut WorkbenchState) {
    let tokens = state.theme_tokens.clone();
    let engines: [&dyn ComputationalEngine; 3] = [&GaussianEngine, &OrcaEngine, &OpenQcEngine];
    let engine_idx = state.calc_setup_ui.engine_idx.min(2);
    let engine = engines[engine_idx];
    let probe = engine.probe_installation(&state.prefs.external_engines);
    let frame_count = state.active_group().map(|g| g.frames.len()).unwrap_or(1);

    // Unified Zed Top Engine & Dispatch Bar
    Frame::new()
        .fill(tokens.toolbar_bg)
        .stroke(Stroke::new(1.0, tokens.border_variant))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Engine:").small().color(tokens.text_muted));
                for (idx, lbl) in [
                    (0, "Gaussian (.gjf)"),
                    (1, "ORCA (.inp)"),
                    (2, "OpenQC-RS (.gjf)"),
                ] {
                    if zed_pill(ui, &tokens, engine_idx == idx, lbl, None).clicked() {
                        state.calc_setup_ui.engine_idx = idx;
                    }
                }
                ui.separator();
                match &probe {
                    EngineStatus::Available { executable } => {
                        zed_status_dot(ui, &tokens, tokens.status_success, "Ready")
                            .on_hover_text(executable.display().to_string());
                    }
                    EngineStatus::NotConfigured => {
                        zed_status_dot(ui, &tokens, tokens.status_warning, "Not Detected");
                    }
                    EngineStatus::MissingExecutable(p) => {
                        zed_status_dot(ui, &tokens, tokens.status_error, "Missing")
                            .on_hover_text(p.display().to_string());
                    }
                }
                if zed_pill(ui, &tokens, false, "Auto-Detect", None).clicked() {
                    state.run_engine_auto_detect();
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let target_short = match state.jobs_ui.compute_target {
                        ComputeTargetKind::LocalWorkstation => "Local",
                        ComputeTargetKind::KubernetesCluster => "K8s",
                        ComputeTargetKind::SlurmHpcParallel => "Slurm",
                    };
                    let r_run = zed_icon_pill(
                        ui,
                        &tokens,
                        true,
                        Icon::RunCalc,
                        &format!("Run ({target_short})"),
                    )
                    .on_hover_text("Launch calculation (F5) and open Live Log Viewer");
                    with_tip(&r_run, ui, HelpTopic::QuickLaunch, &mut state.help_ui);
                    if r_run.clicked() {
                        quick_launch_active_setup(state);
                    }
                    if frame_count > 1
                        && zed_pill(ui, &tokens, false, &format!("Batch ({frame_count})"), None)
                            .clicked()
                    {
                        let target = state.jobs_ui.compute_target;
                        submit_calc_setup(state, target, true);
                    }
                    if zed_pill(ui, &tokens, false, "Jobs", None).clicked() {
                        state.open_and_focus_window("os_win_openqb_job_manager");
                    }
                });
            });
        });

    ui.add_space(6.0);

    let avail_w = ui.available_width();
    let avail_h = ui.available_height().max(420.0);
    let left_w = (avail_w * 0.57).max(360.0);
    let right_w = (avail_w - left_w - 10.0).max(260.0);

    // Balanced Two-Column Layout (Controls + Tabs on Left, Live Deck Preview on Right)
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(left_w, avail_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                // Job Stem, Work Dir & Target Card
                Frame::new()
                    .fill(tokens.elevated_surface_bg)
                    .stroke(Stroke::new(1.0, tokens.border_variant))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        egui::Grid::new("calc_setup_meta_grid")
                            .num_columns(2)
                            .spacing([12.0, 6.0])
                            .show(ui, |ui| {
                                ui.label("Job Stem:");
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(
                                            &mut state.calc_setup_ui.job_stem,
                                        )
                                        .desired_width(140.0),
                                    );
                                    ui.separator();
                                    ui.label(
                                        RichText::new("Target:").small().color(tokens.text_muted),
                                    );
                                    for (t, lbl) in [
                                        (ComputeTargetKind::LocalWorkstation, "Local"),
                                        (ComputeTargetKind::KubernetesCluster, "K8s"),
                                        (ComputeTargetKind::SlurmHpcParallel, "Slurm"),
                                    ] {
                                        if zed_pill(
                                            ui,
                                            &tokens,
                                            state.jobs_ui.compute_target == t,
                                            lbl,
                                            None,
                                        )
                                        .clicked()
                                        {
                                            state.jobs_ui.compute_target = t;
                                        }
                                    }
                                });
                                ui.end_row();

                                ui.label("Work Dir:");
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(
                                            &mut state.calc_setup_ui.work_dir,
                                        )
                                        .desired_width((left_w - 175.0).max(160.0)),
                                    );
                                    if ui.small_button("Browse...").clicked()
                                        && let Some(dir) = rfd::FileDialog::new().pick_folder()
                                    {
                                        state.calc_setup_ui.work_dir =
                                            dir.to_string_lossy().into_owned();
                                    }
                                });
                                ui.end_row();
                            });
                    });

                ui.add_space(6.0);

                // Consistent Zed Sub-Tab Pill Strip
                ui.horizontal_wrapped(|ui| {
                    for (tab, lbl) in [
                        (SetupSubTab::JobType, "Job Type"),
                        (SetupSubTab::Method, "Method"),
                        (SetupSubTab::Link0Title, "Link 0 & Title"),
                        (SetupSubTab::GeneralGuess, "General & Guess"),
                        (SetupSubTab::NboPop, "NBO & Pop"),
                        (SetupSubTab::PbcSolvation, "PBC & Solv"),
                        (SetupSubTab::SchemesAndExtras, "Schemes"),
                    ] {
                        let r_sub =
                            zed_pill(ui, &tokens, state.calc_setup_ui.subtab == tab, lbl, None);
                        with_tip(&r_sub, ui, HelpTopic::GaussianSetup, &mut state.help_ui);
                        if r_sub.clicked() {
                            state.calc_setup_ui.subtab = tab;
                        }
                    }
                    let exp_feats = experimental_spec_features(&state.calc_setup_ui.spec);
                    if !exp_feats.is_empty() {
                        ui.separator();
                        ui.colored_label(egui::Color32::from_rgb(235, 179, 71), "EXPERIMENTAL")
                            .on_hover_text(format!(
                                "EXPERIMENTAL: {} not yet validated against external references",
                                exp_feats.join(", ")
                            ));
                    }
                });

                ui.add_space(6.0);

                // Active Sub-Tab Settings Card
                Frame::new()
                    .fill(tokens.elevated_surface_bg)
                    .stroke(Stroke::new(1.0, tokens.border_variant))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_min_width((left_w - 22.0).max(200.0));
                        match state.calc_setup_ui.subtab {
                            SetupSubTab::JobType => draw_job_type_tab(ui, state),
                            SetupSubTab::Method => draw_method_tab(ui, state),
                            SetupSubTab::Link0Title => draw_link0_title_tab(ui, state),
                            SetupSubTab::GeneralGuess => draw_general_guess_tab(ui, state),
                            SetupSubTab::NboPop => draw_nbo_pop_tab(ui, state),
                            SetupSubTab::PbcSolvation => draw_pbc_solvation_tab(ui, state),
                            SetupSubTab::SchemesAndExtras => draw_schemes_extras_tab(ui, state),
                        }
                    });
            },
        );

        ui.add_space(6.0);

        // Right Column: Full-Height Live Input Deck Preview Card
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
                        if let Some(group) = state.active_group().cloned() {
                            let stem = if state.calc_setup_ui.job_stem.trim().is_empty() {
                                "calc_job"
                            } else {
                                state.calc_setup_ui.job_stem.trim()
                            };
                            if let Some(mol) = group.active() {
                                state.route_draft = state.calc_setup_ui.spec.to_route_string(mol);
                            }
                            if let Ok(generated) = engines[engine_idx].generate_input(
                                &state.calc_setup_ui.spec,
                                &group,
                                stem,
                            ) {
                                ui.horizontal(|ui| {
                                    ui.strong(format!("Input Preview ({})", generated.filename));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if zed_pill(ui, &tokens, false, "Save...", None)
                                                .clicked()
                                                && let Some(path) = rfd::FileDialog::new()
                                                    .set_file_name(&generated.filename)
                                                    .save_file()
                                                && std::fs::write(&path, &generated.contents)
                                                    .is_ok()
                                            {
                                                state.status_message =
                                                    format!("Saved {}", path.display());
                                            }
                                            if zed_pill(ui, &tokens, false, "Open in Log", None)
                                                .clicked()
                                            {
                                                state.log_viewer_mode =
                                                    crate::LogViewerMode::InputDeckPreview;
                                                state.file_viewer_text = generated.contents.clone();
                                                state.open_and_focus_window(
                                                    "os_win_openqb_log_viewer",
                                                );
                                            }
                                        },
                                    );
                                });
                                if let Some(mol) = group.active() {
                                    ui.label(
                                        RichText::new(format!(
                                            "Molecule: {} · {} atoms · Charge {} · Mult {}",
                                            group.name,
                                            mol.atoms.len(),
                                            mol.charge,
                                            mol.multiplicity
                                        ))
                                        .small()
                                        .color(tokens.text_muted),
                                    );
                                }
                                ui.separator();
                                egui::ScrollArea::both()
                                    .id_salt("calc_setup_live_preview")
                                    .auto_shrink([false, false])
                                    .max_height((avail_h - 86.0).max(200.0))
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(generated.contents)
                                                    .monospace()
                                                    .size(12.0)
                                                    .color(tokens.text),
                                            )
                                            .extend(),
                                        );
                                    });
                            }
                        } else {
                            ui.label("No active molecule.");
                        }
                    });
            },
        );
    });
}

fn draw_job_type_tab(ui: &mut Ui, state: &mut WorkbenchState) {
    let tokens = state.theme_tokens.clone();
    let is_dft = matches!(state.calc_setup_ui.spec.method.family, MethodFamily::Dft);
    let jt = &mut state.calc_setup_ui.spec.job_type;
    if is_dft && matches!(jt, JobTypeSpec::Nmr { .. }) {
        *jt = JobTypeSpec::Energy;
    }
    let cur_kind = match jt {
        JobTypeSpec::Energy => 0,
        JobTypeSpec::Optimization { .. } => 1,
        JobTypeSpec::Frequency {
            opt_first: true, ..
        } => 2,
        JobTypeSpec::Frequency {
            opt_first: false, ..
        } => 3,
        JobTypeSpec::Irc { .. } => 4,
        JobTypeSpec::Scan { .. } => 5,
        JobTypeSpec::Stability { .. } => 6,
        JobTypeSpec::Nmr { .. } => 7,
        JobTypeSpec::Bomd => 8,
        JobTypeSpec::Admp => 9,
        JobTypeSpec::Force => 10,
    };
    let labels = [
        "Energy",
        "Optimization",
        "Opt + Freq",
        "Frequency",
        "IRC",
        "Scan",
        "Stability",
        "NMR",
        "BOMD",
        "ADMP",
        "Force",
    ];
    let mut next_kind = cur_kind;
    egui::Grid::new("calc_job_type_grid")
        .num_columns(2)
        .spacing([14.0, 8.0])
        .show(ui, |ui| {
            ui.label("Job Type:");
            egui::ComboBox::from_id_salt("calc_job_type_combo")
                .selected_text(labels[cur_kind])
                .show_ui(ui, |ui| {
                    for (i, lbl) in labels.iter().enumerate() {
                        if i == 7 && is_dft {
                            ui.add_enabled_ui(false, |ui| {
                                ui.selectable_value(&mut next_kind, i, "NMR (HF only)");
                            })
                            .response
                            .on_disabled_hover_text(
                                "NMR is disabled for DFT in this release; select Hartree-Fock instead",
                            );
                        } else {
                            ui.selectable_value(&mut next_kind, i, *lbl);
                        }
                    }
                });
            ui.end_row();
        });
    if next_kind != cur_kind {
        *jt = match next_kind {
            0 => JobTypeSpec::Energy,
            1 => JobTypeSpec::Optimization {
                target: OptTarget::Minimum,
                tight: false,
                calc_fc: false,
                mod_redundant: false,
            },
            2 => JobTypeSpec::Frequency {
                opt_first: true,
                anharmonic: false,
                raman: false,
                vcd: false,
            },
            3 => JobTypeSpec::Frequency {
                opt_first: false,
                anharmonic: false,
                raman: false,
                vcd: false,
            },
            4 => JobTypeSpec::Irc {
                direction: IrcDirection::Both,
                max_points: 20,
                step_size: 10,
            },
            5 => JobTypeSpec::Scan { relaxed: true },
            6 => JobTypeSpec::Stability { reopt: false },
            7 => JobTypeSpec::Nmr { csgt: false },
            8 => JobTypeSpec::Bomd,
            9 => JobTypeSpec::Admp,
            _ => JobTypeSpec::Force,
        };
    }

    ui.add_space(6.0);
    match jt {
        JobTypeSpec::Optimization {
            target,
            tight,
            calc_fc,
            mod_redundant,
        } => {
            egui::Grid::new("calc_opt_grid")
                .num_columns(2)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Optimize To:");
                    ui.horizontal_wrapped(|ui| {
                        for (t, lbl) in [
                            (OptTarget::Minimum, "Minimum"),
                            (OptTarget::TsBerny, "TS (Berny)"),
                            (OptTarget::Qst2, "QST2"),
                            (OptTarget::Qst3, "QST3"),
                        ] {
                            if zed_pill(ui, &tokens, *target == t, lbl, None).clicked() {
                                *target = t;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Options:");
                    ui.horizontal(|ui| {
                        ui.checkbox(tight, "Tight");
                        ui.checkbox(calc_fc, "CalcFC");
                        ui.checkbox(mod_redundant, "ModRedundant");
                    });
                    ui.end_row();
                });
        }
        JobTypeSpec::Frequency {
            opt_first: _,
            anharmonic,
            raman,
            vcd,
        } => {
            ui.horizontal(|ui| {
                ui.checkbox(anharmonic, "Anharmonic");
                ui.checkbox(raman, "Raman");
                ui.checkbox(vcd, "VCD");
            });
        }
        JobTypeSpec::Irc {
            direction,
            max_points,
            step_size,
        } => {
            egui::Grid::new("calc_irc_grid")
                .num_columns(2)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Direction:");
                    ui.horizontal(|ui| {
                        for (d, lbl) in [
                            (IrcDirection::Both, "Both"),
                            (IrcDirection::Forward, "Forward"),
                            (IrcDirection::Reverse, "Reverse"),
                        ] {
                            if zed_pill(ui, &tokens, *direction == d, lbl, None).clicked() {
                                *direction = d;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Steps:");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(max_points)
                                .range(2..=200)
                                .prefix("Pts: "),
                        );
                        ui.add(
                            egui::DragValue::new(step_size)
                                .range(1..=50)
                                .prefix("Step: "),
                        );
                    });
                    ui.end_row();
                });
        }
        JobTypeSpec::Scan { relaxed } => {
            ui.checkbox(relaxed, "Relaxed Scan (Opt=ModRedundant)");
        }
        JobTypeSpec::Stability { reopt } => {
            ui.checkbox(reopt, "Reoptimize Unstable Wavefunction (Stable=Opt)");
        }
        JobTypeSpec::Nmr { csgt } => {
            ui.checkbox(csgt, "Use CSGT instead of GIAO");
        }
        _ => {}
    }
}

fn draw_method_tab(ui: &mut Ui, state: &mut WorkbenchState) {
    let tokens = state.theme_tokens.clone();
    let mut charge_mult_err: Option<String> = None;
    egui::Grid::new("calc_method_grid")
        .num_columns(2)
        .spacing([14.0, 8.0])
        .show(ui, |ui| {
            let m = &mut state.calc_setup_ui.spec.method;
            ui.label("State:");
            ui.horizontal_wrapped(|ui| {
                let is_gs = matches!(m.excited_state, ExcitedStateKind::GroundState);
                let is_td = matches!(m.excited_state, ExcitedStateKind::TdDft { .. });
                let is_cis = matches!(m.excited_state, ExcitedStateKind::Cis { .. });
                if zed_pill(ui, &tokens, is_gs, "Ground State", None).clicked() {
                    m.excited_state = ExcitedStateKind::GroundState;
                }
                if zed_pill(ui, &tokens, is_td, "TD-DFT", None).clicked() {
                    m.excited_state = ExcitedStateKind::TdDft { nstates: 10 };
                }
                if zed_pill(ui, &tokens, is_cis, "CIS", None).clicked() {
                    m.excited_state = ExcitedStateKind::Cis { nstates: 6 };
                }
                if let ExcitedStateKind::TdDft { nstates } | ExcitedStateKind::Cis { nstates } =
                    &mut m.excited_state
                {
                    ui.add(
                        egui::DragValue::new(nstates)
                            .range(1..=100)
                            .prefix("NStates="),
                    );
                }
            });
            ui.end_row();

            ui.label("Family:");
            ui.horizontal_wrapped(|ui| {
                for (fam, lbl) in [
                    (MethodFamily::Mechanics, "Mechanics"),
                    (MethodFamily::SemiEmpirical, "Semi-Emp"),
                    (MethodFamily::Hf, "HF"),
                    (MethodFamily::Dft, "DFT"),
                    (MethodFamily::Mp2, "MP2"),
                    (MethodFamily::CcsdT, "CCSD(T)"),
                ] {
                    if zed_pill(ui, &tokens, m.family == fam, lbl, None).clicked() {
                        m.family = fam;
                    }
                }
            });
            ui.end_row();

            ui.label("Functional:");
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut m.functional).desired_width(110.0));
                for preset in ["B3LYP", "wB97XD", "M062X", "PBEPBE", "APFD"] {
                    if zed_pill(ui, &tokens, m.functional == preset, preset, None).clicked() {
                        m.functional = preset.into();
                        m.family = MethodFamily::Dft;
                    }
                }
            });
            ui.end_row();

            ui.label("Basis Set:");
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut m.basis_set).desired_width(110.0));
                for basis in ["STO-3G", "6-31G(d)", "6-311+G(d,p)", "Def2TZVP", "cc-pVTZ"] {
                    if zed_pill(ui, &tokens, m.basis_set == basis, basis, None).clicked() {
                        m.basis_set = basis.into();
                    }
                }
            });
            ui.end_row();

            ui.label("Dispersion:");
            ui.horizontal_wrapped(|ui| {
                let is_openqc = state.calc_setup_ui.engine_idx == 2;
                if is_openqc && m.dispersion == DispersionModel::Gd3Bj {
                    m.dispersion = DispersionModel::None;
                }
                for (d, lbl) in [
                    (DispersionModel::None, "None"),
                    (DispersionModel::Gd3, "GD3"),
                    (DispersionModel::Gd3Bj, "GD3BJ"),
                ] {
                    if is_openqc && d == DispersionModel::Gd3Bj {
                        ui.add_enabled_ui(false, |ui| {
                            let _ = zed_pill(ui, &tokens, false, lbl, None);
                        })
                        .response
                        .on_disabled_hover_text(
                            "D3(BJ) is not available in OpenQC in this release",
                        );
                    } else if zed_pill(ui, &tokens, m.dispersion == d, lbl, None).clicked() {
                        m.dispersion = d;
                    }
                }
                ui.separator();
                ui.label("Spin:");
                for (sp, lbl) in [
                    (SpinTreatment::Default, "Default"),
                    (SpinTreatment::Restricted, "R"),
                    (SpinTreatment::Unrestricted, "U"),
                    (SpinTreatment::RestrictedOpen, "RO"),
                ] {
                    if zed_pill(ui, &tokens, m.spin == sp, lbl, None).clicked() {
                        m.spin = sp;
                    }
                }
            });
            ui.end_row();

            charge_mult_err = if let Some(mol) = state.active_molecule_mut() {
                ui.label("System:");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut mol.charge)
                            .range(-12..=12)
                            .prefix("Charge: "),
                    );
                    ui.add(
                        egui::DragValue::new(&mut mol.multiplicity)
                            .range(1..=16)
                            .prefix("Mult: "),
                    );
                });
                ui.end_row();
                (!mol.is_spin_multiplicity_valid())
                    .then(|| "Invalid spin parity for electron count".to_string())
            } else {
                None
            };
        });
    if let Some(err) = charge_mult_err {
        ui.label(RichText::new(err).small().color(Color32::LIGHT_RED));
    }
}

fn draw_link0_title_tab(ui: &mut Ui, state: &mut WorkbenchState) {
    let l0 = &mut state.calc_setup_ui.spec.link0;
    let mut chk = l0.chk.clone().unwrap_or_default();
    let mut oldchk = l0.oldchk.clone().unwrap_or_default();
    let mut mem = l0.mem.clone().unwrap_or_default();
    let mut nproc = l0.nprocshared.unwrap_or(0);

    egui::Grid::new("calc_link0_grid")
        .num_columns(2)
        .spacing([14.0, 8.0])
        .show(ui, |ui| {
            ui.label("%chk=");
            if ui
                .add(egui::TextEdit::singleline(&mut chk).desired_width(240.0))
                .changed()
            {
                l0.chk = (!chk.trim().is_empty()).then_some(chk);
            }
            ui.end_row();

            ui.label("%oldchk=");
            if ui
                .add(egui::TextEdit::singleline(&mut oldchk).desired_width(240.0))
                .changed()
            {
                l0.oldchk = (!oldchk.trim().is_empty()).then_some(oldchk);
            }
            ui.end_row();

            ui.label("%mem=");
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut mem)
                            .desired_width(110.0)
                            .hint_text("512MB"),
                    )
                    .on_hover_text(
                        "Include unit (e.g. 512MB, 1GB); bare numbers mean 8-byte words.",
                    )
                    .changed()
                {
                    l0.mem = (!mem.trim().is_empty()).then_some(mem);
                }
                ui.label(
                    RichText::new("e.g. 512MB, 1GB")
                        .small()
                        .color(Color32::GRAY),
                );
            });
            ui.end_row();

            ui.label("%nprocshared=");
            if ui
                .add(egui::DragValue::new(&mut nproc).range(0..=128))
                .changed()
            {
                l0.nprocshared = (nproc > 0).then_some(nproc);
            }
            ui.end_row();

            ui.label("Job Title:");
            ui.add(
                egui::TextEdit::singleline(&mut state.calc_setup_ui.spec.title)
                    .desired_width(260.0),
            );
            ui.end_row();
        });
}

fn draw_general_guess_tab(ui: &mut Ui, state: &mut WorkbenchState) {
    let tokens = state.theme_tokens.clone();
    let spec = &mut state.calc_setup_ui.spec;
    egui::Grid::new("calc_general_grid")
        .num_columns(2)
        .spacing([14.0, 8.0])
        .show(ui, |ui| {
            ui.label("General:");
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut spec.general.write_connectivity, "Geom=Connectivity");
                ui.checkbox(&mut spec.general.no_symm, "NoSymm");
                ui.label("IOp:");
                ui.add(egui::TextEdit::singleline(&mut spec.general.iop).desired_width(120.0));
            });
            ui.end_row();

            ui.label("Guess Mode:");
            ui.horizontal_wrapped(|ui| {
                for (m, lbl) in [
                    (GuessMode::Default, "Default"),
                    (GuessMode::Read, "Read"),
                    (GuessMode::Harris, "Harris"),
                    (GuessMode::Huckel, "Huckel"),
                    (GuessMode::Mix, "Mix"),
                    (GuessMode::Only, "Only"),
                ] {
                    if zed_pill(ui, &tokens, spec.guess.mode == m, lbl, None).clicked() {
                        spec.guess.mode = m;
                    }
                }
            });
            ui.end_row();

            ui.label("Orbitals:");
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut spec.guess.permute, "Guess=Permute");
                ui.checkbox(&mut spec.guess.fragment_groups, "Guess=Fragment");
                if zed_pill(ui, &tokens, false, "Pull Swaps from MO Editor", None).clicked()
                    && let Some(diag) = &state.mo_ui.diagram
                {
                    let mut lines = String::new();
                    for (a, b) in &diag.permutation_swaps {
                        lines.push_str(&format!("{a} {b}\n"));
                    }
                    if !lines.is_empty() {
                        spec.guess.permute = true;
                        spec.permute_block = lines;
                        state.status_message = "Synced orbital swap block from MO Editor".into();
                    }
                }
            });
            ui.end_row();
        });
}

fn draw_nbo_pop_tab(ui: &mut Ui, state: &mut WorkbenchState) {
    let tokens = state.theme_tokens.clone();
    let spec = &mut state.calc_setup_ui.spec;
    egui::Grid::new("calc_nbo_grid")
        .num_columns(2)
        .spacing([14.0, 8.0])
        .show(ui, |ui| {
            ui.label("Population:");
            ui.horizontal_wrapped(|ui| {
                for (lv, lbl) in [
                    (PopLevel::Default, "Default"),
                    (PopLevel::None, "None"),
                    (PopLevel::Minimal, "Minimal"),
                    (PopLevel::Regular, "Regular"),
                    (PopLevel::Full, "Full"),
                ] {
                    if zed_pill(ui, &tokens, spec.population.level == lv, lbl, None).clicked() {
                        spec.population.level = lv;
                    }
                }
            });
            ui.end_row();

            ui.label("ESP / Charges:");
            ui.horizontal_wrapped(|ui| {
                for (esp, lbl) in [
                    (EspChargeMethod::None, "None"),
                    (EspChargeMethod::Mk, "MK"),
                    (EspChargeMethod::ChelpG, "CHelpG"),
                    (EspChargeMethod::Hirshfeld, "Hirshfeld"),
                    (EspChargeMethod::Cm5, "CM5"),
                ] {
                    if zed_pill(ui, &tokens, spec.population.esp == esp, lbl, None).clicked() {
                        spec.population.esp = esp;
                    }
                }
            });
            ui.end_row();

            ui.label("NBO:");
            ui.horizontal_wrapped(|ui| {
                for (nbo, lbl) in [
                    (NboMode::None, "None"),
                    (NboMode::Nbo, "NBO"),
                    (NboMode::Nbo7, "NBO7"),
                    (NboMode::Npa, "NPA"),
                ] {
                    if zed_pill(ui, &tokens, spec.nbo.mode == nbo, lbl, None).clicked() {
                        spec.nbo.mode = nbo;
                    }
                }
                ui.checkbox(&mut spec.nbo.save_nbos, "SaveNBOs");
            });
            ui.end_row();
        });
}

fn draw_pbc_solvation_tab(ui: &mut Ui, state: &mut WorkbenchState) {
    let tokens = state.theme_tokens.clone();
    let spec = &mut state.calc_setup_ui.spec;
    egui::Grid::new("calc_pbc_solv_grid")
        .num_columns(2)
        .spacing([14.0, 8.0])
        .show(ui, |ui| {
            ui.label("Solvation:");
            ui.horizontal_wrapped(|ui| {
                for (mdl, lbl) in [
                    (SolvationModel::None, "Vacuum (None)"),
                    (SolvationModel::Iefpcm, "IEFPCM"),
                    (SolvationModel::Cpcm, "CPCM"),
                    (SolvationModel::Smd, "SMD"),
                    (SolvationModel::Onsager, "Onsager"),
                ] {
                    if zed_pill(ui, &tokens, spec.solvation.model == mdl, lbl, None).clicked() {
                        spec.solvation.model = mdl;
                    }
                }
            });
            ui.end_row();

            if spec.solvation.model != SolvationModel::None {
                ui.label("Solvent:");
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut spec.solvation.solvent)
                            .desired_width(110.0),
                    );
                    for solv in [
                        "Water",
                        "Acetonitrile",
                        "DMSO",
                        "Methanol",
                        "Chloroform",
                        "THF",
                        "Toluene",
                    ] {
                        if zed_pill(ui, &tokens, spec.solvation.solvent == solv, solv, None)
                            .clicked()
                        {
                            spec.solvation.solvent = solv.into();
                        }
                    }
                });
                ui.end_row();
            }

            ui.label("Periodic:");
            ui.checkbox(
                &mut spec.pbc.auto_from_unit_cell,
                "Auto-emit PBC vectors & K-points when UnitCell is present",
            );
            ui.end_row();
        });
}

fn draw_schemes_extras_tab(ui: &mut Ui, state: &mut WorkbenchState) {
    let tokens = state.theme_tokens.clone();
    egui::Grid::new("calc_schemes_grid")
        .num_columns(2)
        .spacing([14.0, 8.0])
        .show(ui, |ui| {
            ui.label("Presets:");
            ui.horizontal_wrapped(|ui| {
                let schemes = state.prefs.schemes.clone();
                for sc in &schemes {
                    if zed_pill(ui, &tokens, false, &sc.name, None).clicked() {
                        let mut parsed = GaussianJobSpec::from_route_hint(&sc.route);
                        parsed.link0.mem = Some(sc.mem_spec.clone());
                        parsed.link0.nprocshared = Some(sc.nproc);
                        state.calc_setup_ui.spec = parsed;
                        state.status_message = format!("Applied scheme: {}", sc.name);
                    }
                }
            });
            ui.end_row();

            ui.label("Save Scheme:");
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut state.calc_setup_ui.new_scheme_name)
                        .desired_width(160.0),
                );
                if zed_pill(ui, &tokens, false, "Save", None).clicked()
                    && let Some(mol) = state.active_molecule()
                {
                    let route = state.calc_setup_ui.spec.to_route_string(mol);
                    state.prefs.schemes.push(CalculationScheme {
                        name: state.calc_setup_ui.new_scheme_name.trim().to_string(),
                        route,
                        mem_spec: state
                            .calc_setup_ui
                            .spec
                            .link0
                            .mem
                            .clone()
                            .unwrap_or_else(|| "2GB".into()),
                        nproc: state.calc_setup_ui.spec.link0.nprocshared.unwrap_or(4),
                    });
                    state.status_message = "Saved new calculation scheme to Preferences".into();
                }
            });
            ui.end_row();

            ui.label("Extra Route:");
            ui.add(
                egui::TextEdit::singleline(&mut state.calc_setup_ui.spec.additional_keywords)
                    .desired_width(260.0),
            );
            ui.end_row();
        });

    ui.add_space(6.0);
    ui.label("Additional Input (Basis / GenECP / $NBO ... $END):");
    ui.add(
        egui::TextEdit::multiline(&mut state.calc_setup_ui.spec.additional_input)
            .desired_rows(3)
            .desired_width(f32::INFINITY),
    );
}

fn experimental_spec_features(spec: &GaussianJobSpec) -> Vec<&'static str> {
    let mut out = Vec::new();
    let func_low = spec.method.functional.to_ascii_lowercase();
    if func_low.contains("ccsd(t)") {
        out.push("CCSD(T)");
    }
    if func_low.contains("casscf") || func_low.contains("cas(") {
        out.push("CASSCF");
    }
    if !matches!(spec.method.excited_state, ExcitedStateKind::GroundState) {
        out.push("Excited states (CIS/TD-DFT)");
    }
    if matches!(spec.solvation.model, SolvationModel::Smd) {
        out.push("SMD");
    }
    match spec.job_type {
        JobTypeSpec::Frequency {
            anharmonic, raman, ..
        } => {
            if anharmonic {
                out.push("Anharmonic");
            }
            if raman {
                out.push("Raman");
            }
        }
        JobTypeSpec::Irc { .. } => out.push("IRC"),
        JobTypeSpec::Optimization {
            target: OptTarget::Qst2 | OptTarget::Qst3,
            ..
        } => out.push("QST2/QST3"),
        JobTypeSpec::Nmr { .. } => out.push("HF NMR (common gauge origin, not GIAO)"),
        _ => {}
    }
    let basis_low = spec.method.basis_set.to_ascii_lowercase();
    if basis_low.contains("lanl2dz")
        || basis_low.contains("genecp")
        || basis_low == "sdd"
        || spec.additional_input.to_ascii_lowercase().contains("ecp")
    {
        out.push("ECP/GenECP");
    }
    if !matches!(spec.nbo.mode, NboMode::None) {
        out.push("NBO-style population analysis");
    }
    out
}
