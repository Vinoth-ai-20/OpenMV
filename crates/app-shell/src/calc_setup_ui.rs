//! Typed Calculation Setup Panel (Job Type, Method, Link 0, Title, General, Guess,
//! NBO, Population, PBC, Solvation, Additional Input, Schemes), live `.gjf`/`.inp`
//! preview, and one-click Quick Launch submission.

use std::path::PathBuf;

use egui::{Color32, RichText, Ui};
use external_engine_adapter::{
    ComputationalEngine, EngineStatus, GaussianEngine, OpenQcEngine, OrcaEngine,
};
use crate::icons::{Icon, paint_icon};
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
            .join("openmv_jobs")
            .to_string_lossy()
            .into_owned();
        let mut spec = GaussianJobSpec::default();
        spec.link0.mem = Some("2GB".into());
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

pub fn submit_calc_setup(
    state: &mut WorkbenchState,
    target: ComputeTargetKind,
    all_frames: bool,
) {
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
                    let frame_group = MoleculeGroup::new(group.id, format!("{}_{idx}", group.name), frame.clone());
                    let generated = match engine.generate_input(&state.calc_setup_ui.spec, &frame_group, &task_stem) {
                        Ok(g) => g,
                        Err(e) => {
                            state.status_message = format!("Input generation error (frame {idx}): {e}");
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
                let generated = match engine.generate_input(&state.calc_setup_ui.spec, &group, &stem) {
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
                match state.job_manager.submit_kubernetes_job(&spec, work_dir, &task_files, cli) {
                    Ok(id) => {
                        state.jobs_ui.selected_job_id = Some(id);
                        state.win_job_manager_open = true;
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
                match state.job_manager.submit_slurm_job(&spec, work_dir, &task_files, cli) {
                    Ok(id) => {
                        state.jobs_ui.selected_job_id = Some(id);
                        state.win_job_manager_open = true;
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
            let frame_group = MoleculeGroup::new(group.id, format!("{}_{idx}", group.name), frame.clone());
            let generated = match engine.generate_input(&state.calc_setup_ui.spec, &frame_group, &task_stem) {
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
                state.win_job_manager_open = true;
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
                    .unwrap_or("auto");
                match state.job_manager.submit_openqc_rpc(
                    &stem,
                    &executable,
                    work_dir,
                    input_path,
                    &generated.contents,
                    backend,
                ) {
                    Ok(id) => {
                        state.jobs_ui.selected_job_id = Some(id);
                        state.win_job_manager_open = true;
                        state.status_message = format!(
                            "Submitted live OpenQC-RS RPC job #{id} (backend={backend})"
                        );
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

    match engine.prepare_command(&state.prefs.external_engines, &work_dir, &input_path, &output_path) {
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
                state.win_job_manager_open = true;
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
    ui.heading("Calculation Setup (External Engines)");

    let engines: [&dyn ComputationalEngine; 3] = [&GaussianEngine, &OrcaEngine, &OpenQcEngine];
    let engine_idx = state.calc_setup_ui.engine_idx.min(2);
    let engine = engines[engine_idx];
    let probe = engine.probe_installation(&state.prefs.external_engines);

    ui.horizontal_wrapped(|ui| {
        ui.label("Engine:");
        ui.selectable_value(&mut state.calc_setup_ui.engine_idx, 0, "Gaussian (.gjf)");
        ui.selectable_value(&mut state.calc_setup_ui.engine_idx, 1, "ORCA (.inp)");
        ui.selectable_value(&mut state.calc_setup_ui.engine_idx, 2, "OpenQC-RS (.gjf)");
        match &probe {
            EngineStatus::Available { executable } => {
                ui.label(
                    RichText::new(format!("[Ready: {}]", executable.display()))
                        .color(Color32::LIGHT_GREEN),
                );
            }
            EngineStatus::NotConfigured => {
                ui.label(RichText::new("[Not Detected - Configure or Auto-Detect]").color(Color32::YELLOW));
            }
            EngineStatus::MissingExecutable(p) => {
                ui.label(RichText::new(format!("[Missing: {}]", p.display())).color(Color32::LIGHT_RED));
            }
        }
        if ui.small_button("Auto-Detect Engines").clicked() {
            state.run_engine_auto_detect();
        }
    });

    ui.horizontal_wrapped(|ui| {
        ui.label("Job Stem:");
        ui.add(egui::TextEdit::singleline(&mut state.calc_setup_ui.job_stem).desired_width(110.0));
        ui.label("Work Dir:");
        ui.add(egui::TextEdit::singleline(&mut state.calc_setup_ui.work_dir).desired_width(195.0));
        if ui.small_button("Browse...").clicked()
            && let Some(dir) = rfd::FileDialog::new().pick_folder()
        {
            state.calc_setup_ui.work_dir = dir.to_string_lossy().into_owned();
        }
        if ui.button("Save Input...").clicked()
            && let Some(group) = state.active_group()
                && let Ok(generated) = engine.generate_input(
                    &state.calc_setup_ui.spec,
                    group,
                    state.calc_setup_ui.job_stem.trim(),
                )
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name(&generated.filename)
                        .save_file()
                        && std::fs::write(&path, generated.contents).is_ok() {
                            state.status_message = format!("Saved {}", path.display());
                        }
    });

    ui.horizontal_wrapped(|ui| {
        let target_short = match state.jobs_ui.compute_target {
            ComputeTargetKind::LocalWorkstation => "Local",
            ComputeTargetKind::KubernetesCluster => "K8s",
            ComputeTargetKind::SlurmHpcParallel => "Slurm",
        };
        let run_label = format!("  Run Calculation ({} · {target_short})  [F5]", engine.display_name());
        let r_ql = ui.horizontal(|ui| {
            let (ir, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
            paint_icon(ui.painter(), ir, Icon::RunCalc, Color32::from_rgb(95, 215, 130));
            ui.add(
                egui::Button::new(RichText::new(run_label).strong().color(Color32::WHITE))
                    .fill(Color32::from_rgb(35, 118, 66)),
            )
        }).inner;
        with_tip(&r_ql, ui, HelpTopic::QuickLaunch, &mut state.help_ui);
        if r_ql.clicked() {
            quick_launch_active_setup(state);
        }

        let frame_count = state.active_group().map(|g| g.frames.len()).unwrap_or(1);
        if frame_count > 1
            && ui
                .button(format!("Run Parallel Batch ({frame_count} frames)"))
                .clicked()
        {
            let target = state.jobs_ui.compute_target;
            submit_calc_setup(state, target, true);
        }
        if ui.button("Open Job Manager...").clicked() {
            state.win_job_manager_open = true;
        }
    });

    ui.separator();
    ui.horizontal_wrapped(|ui| {
        for (tab, lbl) in [
            (SetupSubTab::JobType, "Job Type"),
            (SetupSubTab::Method, "Method"),
            (SetupSubTab::Link0Title, "Link 0 & Title"),
            (SetupSubTab::GeneralGuess, "General & Guess"),
            (SetupSubTab::NboPop, "NBO & Pop"),
            (SetupSubTab::PbcSolvation, "PBC & Solvation"),
            (SetupSubTab::SchemesAndExtras, "Schemes & Add. Input"),
        ] {
            let r_sub = ui.selectable_value(&mut state.calc_setup_ui.subtab, tab, lbl);
            with_tip(&r_sub, ui, HelpTopic::GaussianSetup, &mut state.help_ui);
        }
    });
    ui.separator();

    match state.calc_setup_ui.subtab {
        SetupSubTab::JobType => draw_job_type_tab(ui, state),
        SetupSubTab::Method => draw_method_tab(ui, state),
        SetupSubTab::Link0Title => draw_link0_title_tab(ui, state),
        SetupSubTab::GeneralGuess => draw_general_guess_tab(ui, state),
        SetupSubTab::NboPop => draw_nbo_pop_tab(ui, state),
        SetupSubTab::PbcSolvation => draw_pbc_solvation_tab(ui, state),
        SetupSubTab::SchemesAndExtras => draw_schemes_extras_tab(ui, state),
    }

    ui.separator();
    if let Some(group) = state.active_group().cloned() {
        let stem = if state.calc_setup_ui.job_stem.trim().is_empty() {
            "calc_job"
        } else {
            state.calc_setup_ui.job_stem.trim()
        };
        if let Some(mol) = group.active() {
            state.route_draft = state.calc_setup_ui.spec.to_route_string(mol);
        }
        if let Ok(generated) = engines[state.calc_setup_ui.engine_idx.min(2)]
            .generate_input(&state.calc_setup_ui.spec, &group, stem)
        {
            ui.strong(format!("Live Preview ({})", generated.filename));
            egui::ScrollArea::vertical().max_height(210.0).show(ui, |ui| {
                ui.monospace(generated.contents);
            });
        }
    }
}

fn draw_job_type_tab(ui: &mut Ui, state: &mut WorkbenchState) {
    let jt = &mut state.calc_setup_ui.spec.job_type;
    let cur_kind = match jt {
        JobTypeSpec::Energy => 0,
        JobTypeSpec::Optimization { .. } => 1,
        JobTypeSpec::Frequency { opt_first: true, .. } => 2,
        JobTypeSpec::Frequency { opt_first: false, .. } => 3,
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
    ui.horizontal(|ui| {
        ui.label("Job Type:");
        egui::ComboBox::from_id_salt("calc_job_type_combo")
            .selected_text(labels[cur_kind])
            .show_ui(ui, |ui| {
                for (i, lbl) in labels.iter().enumerate() {
                    ui.selectable_value(&mut next_kind, i, *lbl);
                }
            });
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

    match jt {
        JobTypeSpec::Optimization {
            target,
            tight,
            calc_fc,
            mod_redundant,
        } => {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(target, OptTarget::Minimum, "Minimum");
                ui.selectable_value(target, OptTarget::TsBerny, "TS (Berny)");
                ui.selectable_value(target, OptTarget::Qst2, "QST2");
                ui.selectable_value(target, OptTarget::Qst3, "QST3");
            });
            ui.horizontal(|ui| {
                ui.checkbox(tight, "Tight");
                ui.checkbox(calc_fc, "CalcFC");
                ui.checkbox(mod_redundant, "ModRedundant");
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
            ui.horizontal(|ui| {
                ui.selectable_value(direction, IrcDirection::Both, "Both");
                ui.selectable_value(direction, IrcDirection::Forward, "Forward");
                ui.selectable_value(direction, IrcDirection::Reverse, "Reverse");
                ui.add(egui::DragValue::new(max_points).range(2..=200).prefix("Pts: "));
                ui.add(egui::DragValue::new(step_size).range(1..=50).prefix("Step: "));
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
    let m = &mut state.calc_setup_ui.spec.method;
    ui.horizontal_wrapped(|ui| {
        ui.label("State:");
        let is_gs = matches!(m.excited_state, ExcitedStateKind::GroundState);
        let is_td = matches!(m.excited_state, ExcitedStateKind::TdDft { .. });
        let is_cis = matches!(m.excited_state, ExcitedStateKind::Cis { .. });
        if ui.selectable_label(is_gs, "Ground State").clicked() {
            m.excited_state = ExcitedStateKind::GroundState;
        }
        if ui.selectable_label(is_td, "TD-DFT").clicked() {
            m.excited_state = ExcitedStateKind::TdDft { nstates: 10 };
        }
        if ui.selectable_label(is_cis, "CIS").clicked() {
            m.excited_state = ExcitedStateKind::Cis { nstates: 6 };
        }
        if let ExcitedStateKind::TdDft { nstates } | ExcitedStateKind::Cis { nstates } =
            &mut m.excited_state
        {
            ui.add(egui::DragValue::new(nstates).range(1..=100).prefix("NStates="));
        }
    });

    ui.horizontal_wrapped(|ui| {
        ui.label("Family:");
        for (fam, lbl) in [
            (MethodFamily::Mechanics, "Mechanics"),
            (MethodFamily::SemiEmpirical, "Semi-Emp"),
            (MethodFamily::Hf, "HF"),
            (MethodFamily::Dft, "DFT"),
            (MethodFamily::Mp2, "MP2"),
            (MethodFamily::CcsdT, "CCSD(T)"),
        ] {
            ui.selectable_value(&mut m.family, fam, lbl);
        }
    });

    ui.horizontal(|ui| {
        ui.label("Functional / Model:");
        ui.add(egui::TextEdit::singleline(&mut m.functional).desired_width(110.0));
        for preset in ["B3LYP", "wB97XD", "M062X", "PBEPBE", "APFD"] {
            if ui.small_button(preset).clicked() {
                m.functional = preset.into();
                m.family = MethodFamily::Dft;
            }
        }
    });

    ui.horizontal(|ui| {
        ui.label("Basis Set:");
        ui.add(egui::TextEdit::singleline(&mut m.basis_set).desired_width(120.0));
        for basis in ["STO-3G", "6-31G(d)", "6-311+G(d,p)", "Def2TZVP", "cc-pVTZ"] {
            if ui.small_button(basis).clicked() {
                m.basis_set = basis.into();
            }
        }
    });

    ui.horizontal_wrapped(|ui| {
        ui.label("Dispersion:");
        ui.selectable_value(&mut m.dispersion, DispersionModel::None, "None");
        ui.selectable_value(&mut m.dispersion, DispersionModel::Gd3, "GD3");
        ui.selectable_value(&mut m.dispersion, DispersionModel::Gd3Bj, "GD3BJ");
        ui.separator();
        ui.label("Spin:");
        ui.selectable_value(&mut m.spin, SpinTreatment::Default, "Default");
        ui.selectable_value(&mut m.spin, SpinTreatment::Restricted, "R");
        ui.selectable_value(&mut m.spin, SpinTreatment::Unrestricted, "U");
        ui.selectable_value(&mut m.spin, SpinTreatment::RestrictedOpen, "RO");
    });

    if let Some(mol) = state.active_molecule_mut() {
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut mol.charge).range(-12..=12).prefix("Charge: "));
            ui.add(egui::DragValue::new(&mut mol.multiplicity).range(1..=16).prefix("Mult: "));
            if !mol.is_spin_multiplicity_valid() {
                ui.label(
                    RichText::new("Invalid spin parity for electron count")
                        .color(Color32::LIGHT_RED),
                );
            }
        });
    }
}

fn draw_link0_title_tab(ui: &mut Ui, state: &mut WorkbenchState) {
    let l0 = &mut state.calc_setup_ui.spec.link0;
    let mut chk = l0.chk.clone().unwrap_or_default();
    let mut oldchk = l0.oldchk.clone().unwrap_or_default();
    let mut mem = l0.mem.clone().unwrap_or_default();
    let mut nproc = l0.nprocshared.unwrap_or(0);

    ui.horizontal(|ui| {
        ui.label("%chk=");
        if ui.text_edit_singleline(&mut chk).changed() {
            l0.chk = (!chk.trim().is_empty()).then_some(chk);
        }
        ui.label("%oldchk=");
        if ui.text_edit_singleline(&mut oldchk).changed() {
            l0.oldchk = (!oldchk.trim().is_empty()).then_some(oldchk);
        }
    });
    ui.horizontal(|ui| {
        ui.label("%mem=");
        if ui.add(egui::TextEdit::singleline(&mut mem).desired_width(90.0)).changed() {
            l0.mem = (!mem.trim().is_empty()).then_some(mem);
        }
        ui.label("%nprocshared=");
        if ui.add(egui::DragValue::new(&mut nproc).range(0..=128)).changed() {
            l0.nprocshared = (nproc > 0).then_some(nproc);
        }
    });
    ui.horizontal(|ui| {
        ui.label("Job Title:");
        ui.text_edit_singleline(&mut state.calc_setup_ui.spec.title);
    });
}

fn draw_general_guess_tab(ui: &mut Ui, state: &mut WorkbenchState) {
    let spec = &mut state.calc_setup_ui.spec;
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut spec.general.write_connectivity, "Geom=Connectivity");
        ui.checkbox(&mut spec.general.no_symm, "NoSymm");
        ui.label("IOp:");
        ui.add(egui::TextEdit::singleline(&mut spec.general.iop).desired_width(120.0));
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("Guess:");
        for (m, lbl) in [
            (GuessMode::Default, "Default"),
            (GuessMode::Read, "Read"),
            (GuessMode::Harris, "Harris"),
            (GuessMode::Huckel, "Huckel"),
            (GuessMode::Mix, "Mix"),
            (GuessMode::Only, "Only"),
        ] {
            ui.selectable_value(&mut spec.guess.mode, m, lbl);
        }
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut spec.guess.permute, "Guess=Permute");
        ui.checkbox(&mut spec.guess.fragment_groups, "Guess=Fragment");
        if ui.button("Pull Swaps from MO Editor").clicked()
            && let Some(diag) = &state.mo_ui.diagram {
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
}

fn draw_nbo_pop_tab(ui: &mut Ui, state: &mut WorkbenchState) {
    let spec = &mut state.calc_setup_ui.spec;
    ui.horizontal_wrapped(|ui| {
        ui.label("Population:");
        for (lv, lbl) in [
            (PopLevel::Default, "Default"),
            (PopLevel::None, "None"),
            (PopLevel::Minimal, "Minimal"),
            (PopLevel::Regular, "Regular"),
            (PopLevel::Full, "Full"),
        ] {
            ui.selectable_value(&mut spec.population.level, lv, lbl);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("Atomic Charges / ESP:");
        for (esp, lbl) in [
            (EspChargeMethod::None, "None"),
            (EspChargeMethod::Mk, "MK"),
            (EspChargeMethod::ChelpG, "CHelpG"),
            (EspChargeMethod::Hirshfeld, "Hirshfeld"),
            (EspChargeMethod::Cm5, "CM5"),
        ] {
            ui.selectable_value(&mut spec.population.esp, esp, lbl);
        }
    });
    ui.horizontal(|ui| {
        ui.label("NBO:");
        ui.selectable_value(&mut spec.nbo.mode, NboMode::None, "None");
        ui.selectable_value(&mut spec.nbo.mode, NboMode::Nbo, "NBO");
        ui.selectable_value(&mut spec.nbo.mode, NboMode::Nbo7, "NBO7");
        ui.selectable_value(&mut spec.nbo.mode, NboMode::Npa, "NPA");
        ui.checkbox(&mut spec.nbo.save_nbos, "SaveNBOs");
    });
}

fn draw_pbc_solvation_tab(ui: &mut Ui, state: &mut WorkbenchState) {
    let spec = &mut state.calc_setup_ui.spec;
    ui.horizontal_wrapped(|ui| {
        ui.label("Solvation:");
        for (mdl, lbl) in [
            (SolvationModel::None, "Vacuum (None)"),
            (SolvationModel::Iefpcm, "IEFPCM"),
            (SolvationModel::Cpcm, "CPCM"),
            (SolvationModel::Smd, "SMD"),
            (SolvationModel::Onsager, "Onsager"),
        ] {
            ui.selectable_value(&mut spec.solvation.model, mdl, lbl);
        }
    });
    if spec.solvation.model != SolvationModel::None {
        ui.horizontal_wrapped(|ui| {
            ui.label("Solvent:");
            ui.add(egui::TextEdit::singleline(&mut spec.solvation.solvent).desired_width(120.0));
            for solv in ["Water", "Acetonitrile", "DMSO", "Methanol", "Chloroform", "THF", "Toluene"]
            {
                if ui.small_button(solv).clicked() {
                    spec.solvation.solvent = solv.into();
                }
            }
        });
    }
    ui.checkbox(
        &mut spec.pbc.auto_from_unit_cell,
        "Auto-emit PBC vectors & K-points when UnitCell is present",
    );
}

fn draw_schemes_extras_tab(ui: &mut Ui, state: &mut WorkbenchState) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Calculation Schemes:");
        let schemes = state.prefs.schemes.clone();
        for sc in &schemes {
            if ui.button(&sc.name).clicked() {
                let mut parsed = GaussianJobSpec::from_route_hint(&sc.route);
                parsed.link0.mem = Some(sc.mem_spec.clone());
                parsed.link0.nprocshared = Some(sc.nproc);
                state.calc_setup_ui.spec = parsed;
                state.status_message = format!("Applied scheme: {}", sc.name);
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("Save Current as Scheme:");
        ui.add(
            egui::TextEdit::singleline(&mut state.calc_setup_ui.new_scheme_name)
                .desired_width(170.0),
        );
        if ui.button("Save Scheme").clicked()
            && let Some(mol) = state.active_molecule() {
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
    ui.horizontal(|ui| {
        ui.label("Extra Route Keywords:");
        ui.text_edit_singleline(&mut state.calc_setup_ui.spec.additional_keywords);
    });
    ui.label("Additional Input (Basis / GenECP / $NBO ... $END):");
    ui.add(
        egui::TextEdit::multiline(&mut state.calc_setup_ui.spec.additional_input)
            .desired_rows(3)
            .desired_width(f32::INFINITY),
    );
}
