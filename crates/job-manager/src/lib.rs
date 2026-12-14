#![forbid(unsafe_code)]
//! Subprocess lifecycle supervisor (`JobManager`) for external computational engines,
//! Kubernetes (`kubectl`) batch jobs, Slurm (`sbatch`/`squeue`/`scancel`) HPC arrays,
//! and multi-worker local parallel batches featuring live `.log` tailing, JSON-RPC 2.0
//! live SCF/Opt event streaming (`OpenQC-RS`), and cross-platform cancellation.

use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use external_engine_adapter::PreparedCommand;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use tracing::info;

pub mod cluster;
pub mod telemetry;

use telemetry::{CompletedTelemetry, TelemetryFinalize, TelemetryHandle};

use cluster::{
    ClusterCliConfig, ClusterPollUpdate, K8sClusterSpec, SlurmClusterSpec,
    build_kubernetes_job_yaml, build_slurm_sbatch_script, kubectl_apply_job, kubectl_delete_job,
    kubectl_pull_job_artifacts, sanitize_k8s_name, sbatch_submit_script, slurm_cancel_job,
    spawn_k8s_poller, spawn_slurm_poller,
};

#[derive(Debug, Error)]
pub enum JobError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("job {0} not found")]
    NotFound(u64),
    #[error("cluster command failed ({command}): {details}")]
    ClusterCommand { command: String, details: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JobStatus {
    Queued,
    Running,
    Cancelling,
    Completed,
    Failed(i32),
    Cancelled,
}

/// One task unit for local parallel execution (e.g. a single conformer frame or scan step).
#[derive(Debug, Clone)]
pub struct BatchTaskInput {
    pub name: String,
    pub input_path: PathBuf,
    pub input_contents: String,
    pub cmd: PreparedCommand,
}

#[derive(Debug, Clone)]
pub struct JobRecord {
    pub id: u64,
    pub name: String,
    pub engine_id: String,
    pub backend: String,
    pub external_job_id: Option<String>,
    pub parallel_progress: Option<(usize, usize)>,
    pub work_dir: PathBuf,
    pub input_path: PathBuf,
    pub output_path: PathBuf,
    pub checkpoint_path: Option<PathBuf>,
    pub fchk_path: Option<PathBuf>,
    pub pid: Option<u32>,
    pub status: JobStatus,
    pub started_at: Instant,
    pub elapsed_secs: f64,
    pub scf_energies_ha: Vec<f64>,
    pub opt_energies_ha: Vec<f64>,
    pub log_tail: Vec<String>,
    pub live_lines: VecDeque<String>,
    pub telemetry_lines: Vec<String>,
    log_read_offset: u64,
}

enum RpcStreamEvent {
    ScfCycle {
        step: u64,
        energy_ha: f64,
        delta_e: f64,
        rms_dp: f64,
    },
    OptStep {
        step: u64,
        energy_ha: f64,
        max_force: f64,
        rms_force: f64,
        converged: bool,
    },
    InfoLine(String),
    Finished {
        status: JobStatus,
        fchk_path: Option<PathBuf>,
        checkpoint_path: Option<PathBuf>,
    },
}

enum ActiveKind {
    Subprocess {
        child: Child,
    },
    OpenQcRpc {
        rpc_job_id: String,
        child: Child,
        stdin: Option<ChildStdin>,
        rx: Receiver<RpcStreamEvent>,
        finalized_by_rpc: Option<JobStatus>,
        cancelling_since: Option<Instant>,
    },
    Kubernetes {
        k8s_job_name: String,
        namespace: String,
        cli: ClusterCliConfig,
        stop_flag: Arc<AtomicBool>,
        rx: Receiver<ClusterPollUpdate>,
    },
    Slurm {
        slurm_job_id: String,
        cli: ClusterCliConfig,
        stop_flag: Arc<AtomicBool>,
        rx: Receiver<ClusterPollUpdate>,
    },
    LocalParallel {
        stop_flag: Arc<AtomicBool>,
        rx: Receiver<ClusterPollUpdate>,
    },
}

/// Completion event emitted after a non-blocking cluster Pod artifact pull finishes.
#[derive(Debug, Clone)]
pub struct ArtifactPullEvent {
    pub job_id: u64,
    pub copied_files: Vec<PathBuf>,
    pub error: Option<String>,
}

pub struct JobManager {
    next_id: u64,
    pub stream_revision: u64,
    pub jobs: Vec<JobRecord>,
    active: HashMap<u64, ActiveKind>,
    telemetry_handles: HashMap<u64, TelemetryHandle>,
    telemetry_tx: Sender<CompletedTelemetry>,
    telemetry_rx: Receiver<CompletedTelemetry>,
    newly_completed: Vec<u64>,
    pull_tx: Sender<ArtifactPullEvent>,
    pull_rx: Receiver<ArtifactPullEvent>,
    pull_events: Vec<ArtifactPullEvent>,
    pending_pulls: usize,
}

impl Default for JobManager {
    fn default() -> Self {
        Self::new()
    }
}

impl JobManager {
    #[must_use]
    pub fn new() -> Self {
        let (pull_tx, pull_rx) = mpsc::channel();
        let (telemetry_tx, telemetry_rx) = mpsc::channel();
        Self {
            next_id: 1,
            stream_revision: 0,
            jobs: Vec::new(),
            active: HashMap::new(),
            telemetry_handles: HashMap::new(),
            telemetry_tx,
            telemetry_rx,
            newly_completed: Vec::new(),
            pull_tx,
            pull_rx,
            pull_events: Vec::new(),
            pending_pulls: 0,
        }
    }

    /// Drains job IDs that transitioned to `JobStatus::Completed` since the last drain.
    pub fn take_completed_jobs(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.newly_completed)
    }

    /// Drains finished background cluster artifact pull events since the last drain.
    pub fn take_pull_events(&mut self) -> Vec<ArtifactPullEvent> {
        std::mem::take(&mut self.pull_events)
    }

    /// Spawns a non-blocking `kubectl cp` pull for result artifacts belonging to a Kubernetes job.
    pub fn pull_kubernetes_artifacts(
        &mut self,
        id: u64,
        cli: ClusterCliConfig,
    ) -> Result<(), JobError> {
        let rec = self
            .jobs
            .iter_mut()
            .find(|j| j.id == id)
            .ok_or(JobError::NotFound(id))?;
        let Some(namespace) = rec.backend.strip_prefix("k8s:").map(str::to_string) else {
            return Err(JobError::ClusterCommand {
                command: "kubectl cp".into(),
                details: format!("job #{id} is not a Kubernetes cluster job"),
            });
        };
        let Some(k8s_job_name) = rec.external_job_id.clone() else {
            return Err(JobError::ClusterCommand {
                command: "kubectl cp".into(),
                details: format!("job #{id} has no Kubernetes job name"),
            });
        };

        let mut candidates: Vec<String> = Vec::new();
        let mut push_unique = |name: String| {
            if !name.is_empty() && !candidates.iter().any(|c| c == &name) {
                candidates.push(name);
            }
        };
        if let Some(fname) = rec.output_path.file_name().and_then(|s| s.to_str()) {
            push_unique(fname.to_string());
        }
        push_unique(format!("{}.fchk", rec.name));
        push_unique(format!("{}.chk", rec.name));
        push_unique(format!("{}.ochk", rec.name));
        push_unique(format!("{}.esp", rec.name));
        push_unique(format!("{}.cub", rec.name));
        if let Some(fp) = &rec.fchk_path
            && let Some(fname) = fp.file_name().and_then(|s| s.to_str())
        {
            push_unique(fname.to_string());
        }
        if let Some(cp) = &rec.checkpoint_path
            && let Some(fname) = cp.file_name().and_then(|s| s.to_str())
        {
            push_unique(fname.to_string());
        }

        let work_dir = rec.work_dir.clone();
        append_job_line(
            rec,
            format!("Pulling Kubernetes artifacts from pod for job '{k8s_job_name}'..."),
        );

        self.pending_pulls += 1;
        let tx = self.pull_tx.clone();
        let _ = thread::Builder::new()
            .name(format!("openqb-k8s-pull-{k8s_job_name}"))
            .spawn(move || {
                let ev = match kubectl_pull_job_artifacts(
                    &cli,
                    &k8s_job_name,
                    &namespace,
                    &work_dir,
                    &candidates,
                ) {
                    Ok(copied_files) => ArtifactPullEvent {
                        job_id: id,
                        copied_files,
                        error: None,
                    },
                    Err(e) => ArtifactPullEvent {
                        job_id: id,
                        copied_files: Vec::new(),
                        error: Some(e.to_string()),
                    },
                };
                let _ = tx.send(ev);
            });
        Ok(())
    }

    pub fn has_running_jobs(&self) -> bool {
        !self.active.is_empty() || self.pending_pulls > 0 || !self.telemetry_handles.is_empty()
    }

    /// Writes `input_contents` to `input_path`, launches `cmd`, redirects stdout/stderr to `cmd.stdout_log_path`,
    /// and tracks the subprocess for live tailing & process-tree cancellation.
    pub fn submit_prepared(
        &mut self,
        name: impl Into<String>,
        engine_id: impl Into<String>,
        input_path: PathBuf,
        input_contents: &str,
        checkpoint_path: Option<PathBuf>,
        cmd: PreparedCommand,
    ) -> Result<u64, JobError> {
        fs::create_dir_all(&cmd.work_dir)?;
        if let Some(parent) = input_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&input_path, input_contents)?;

        let mut proc_cmd = build_process_command(&cmd)?;
        let child = proc_cmd.spawn()?;
        let pid = child.id();
        let id = self.next_id;
        self.next_id += 1;

        let name = name.into();
        let engine_id = engine_id.into();
        info!(job_id = id, pid, engine = %engine_id, "Launched external calculation");

        if engine_id != "openqc" {
            let requested_nproc = telemetry::parse_requested_nproc(input_contents);
            let th = telemetry::spawn_job_telemetry_sampler(
                id,
                name.clone(),
                engine_id.clone(),
                "local".to_string(),
                Some(pid),
                requested_nproc,
                self.telemetry_tx.clone(),
            );
            self.telemetry_handles.insert(id, th);
        }

        self.jobs.push(JobRecord {
            id,
            name,
            engine_id,
            backend: "local".into(),
            external_job_id: None,
            parallel_progress: None,
            work_dir: cmd.work_dir,
            input_path,
            output_path: cmd.stdout_log_path,
            checkpoint_path,
            fchk_path: None,
            pid: Some(pid),
            status: JobStatus::Running,
            started_at: Instant::now(),
            elapsed_secs: 0.0,
            scf_energies_ha: Vec::new(),
            opt_energies_ha: Vec::new(),
            log_tail: Vec::new(),
            live_lines: VecDeque::new(),
            telemetry_lines: Vec::new(),
            log_read_offset: 0,
        });
        self.active.insert(id, ActiveKind::Subprocess { child });
        self.stream_revision = self.stream_revision.wrapping_add(1);
        Ok(id)
    }

    /// Launches `openqc --rpc`, streams live `event.scf_cycle` / `event.opt_step` JSON-RPC 2.0
    /// notifications into `JobRecord` in real time, and persists `.log`, `.fchk`, and `.ochk` artifacts.
    pub fn submit_openqc_rpc(
        &mut self,
        name: impl Into<String>,
        executable: &Path,
        work_dir: PathBuf,
        input_path: PathBuf,
        gjf_contents: &str,
        backend: &str,
    ) -> Result<u64, JobError> {
        fs::create_dir_all(&work_dir)?;
        if let Some(parent) = input_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&input_path, gjf_contents)?;

        let id = self.next_id;
        self.next_id += 1;
        let stem = input_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("openqc_job")
            .to_string();
        let rpc_job_id = format!("{stem}_{id}");
        let output_log = work_dir.join(format!("{rpc_job_id}.log"));
        let expected_fchk = work_dir.join(format!("{rpc_job_id}.fchk"));
        let expected_ochk = work_dir.join(format!("{rpc_job_id}.ochk"));

        let mut proc_cmd = Command::new(executable);
        proc_cmd
            .arg("--rpc")
            .current_dir(&work_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(exe_dir) = executable.parent().filter(|p| !p.as_os_str().is_empty()) {
            let mut dirs = vec![exe_dir.to_path_buf()];
            if let Some(existing) = std::env::var_os("PATH") {
                dirs.extend(std::env::split_paths(&existing));
            }
            if let Ok(joined) = std::env::join_paths(dirs) {
                proc_cmd.env("PATH", joined);
            }
        }
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            proc_cmd.creation_flags(0x0800_0000);
        }

        let mut child = proc_cmd.spawn()?;
        let pid = child.id();
        let mut stdin = child.stdin.take();
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| std::io::Error::other("missing stdout pipe for openqc --rpc"))?;
        let stderr = child.stderr.take();

        let req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "job.submit",
            "params": {
                "job_id": rpc_job_id,
                "gjf_text": gjf_contents,
                "work_dir": work_dir.to_string_lossy(),
                "backend": backend,
                "emit_fchk": true,
            }
        });
        if let Some(ref mut pipe_in) = stdin {
            writeln!(pipe_in, "{req}")?;
            pipe_in.flush()?;
        }

        let (tx, rx) = mpsc::channel();
        let tx_out = tx.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if let Some(ev) = parse_openqc_rpc_line(&line)
                    && tx_out.send(ev).is_err()
                {
                    break;
                }
            }
        });
        if let Some(err_pipe) = stderr {
            std::thread::spawn(move || {
                let reader = BufReader::new(err_pipe);
                for line in reader.lines().map_while(Result::ok) {
                    let trimmed = line.trim();
                    if !trimmed.is_empty()
                        && tx
                            .send(RpcStreamEvent::InfoLine(format!("[openqc] {trimmed}")))
                            .is_err()
                    {
                        break;
                    }
                }
            });
        }

        let name = name.into();
        info!(
            job_id = id,
            pid,
            engine = "openqc",
            "Launched OpenQC-RS JSON-RPC session"
        );

        self.jobs.push(JobRecord {
            id,
            name,
            engine_id: "openqc".into(),
            backend: "local-rpc".into(),
            external_job_id: Some(rpc_job_id.clone()),
            parallel_progress: None,
            work_dir,
            input_path,
            output_path: output_log,
            checkpoint_path: Some(expected_ochk),
            fchk_path: Some(expected_fchk),
            pid: Some(pid),
            status: JobStatus::Running,
            started_at: Instant::now(),
            elapsed_secs: 0.0,
            scf_energies_ha: Vec::new(),
            opt_energies_ha: Vec::new(),
            log_tail: vec!["Submitted via OpenQC-RS JSON-RPC 2.0...".into()],
            live_lines: VecDeque::from(["Submitted via OpenQC-RS JSON-RPC 2.0...".into()]),
            telemetry_lines: Vec::new(),
            log_read_offset: 0,
        });
        self.active.insert(
            id,
            ActiveKind::OpenQcRpc {
                rpc_job_id,
                child,
                stdin,
                rx,
                finalized_by_rpc: None,
                cancelling_since: None,
            },
        );
        self.stream_revision = self.stream_revision.wrapping_add(1);
        Ok(id)
    }

    /// Writes input file(s) and a Kubernetes Job YAML manifest (Indexed when `tasks.len() > 1`),
    /// invokes `kubectl apply`, and tracks live Pod/Job completion & logs asynchronously.
    pub fn submit_kubernetes_job(
        &mut self,
        spec: &K8sClusterSpec,
        work_dir: PathBuf,
        tasks: &[(String, String)],
        cli: ClusterCliConfig,
    ) -> Result<u64, JobError> {
        fs::create_dir_all(&work_dir)?;
        for (rel_name, contents) in tasks {
            let p = work_dir.join(rel_name);
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(p, contents)?;
        }

        let mut resolved_spec = spec.clone();
        resolved_spec.task_count = tasks.len().max(1);
        let yaml = build_kubernetes_job_yaml(&resolved_spec);
        let manifest_path = work_dir.join(format!("{}_k8s_job.yaml", resolved_spec.job_stem));
        fs::write(&manifest_path, &yaml)?;

        let fallback_name = sanitize_k8s_name(&resolved_spec.job_stem);
        let k8s_job_name = kubectl_apply_job(
            &cli,
            &manifest_path,
            &resolved_spec.namespace,
            &fallback_name,
        )?;

        let id = self.next_id;
        self.next_id += 1;
        let primary_input = tasks
            .first()
            .map(|(n, _)| work_dir.join(n))
            .unwrap_or_else(|| {
                work_dir.join(format!(
                    "{}.{}",
                    resolved_spec.job_stem, resolved_spec.input_extension
                ))
            });
        let primary_output = if resolved_spec.task_count > 1 {
            work_dir.join(format!(
                "{}_task_0.{}",
                resolved_spec.job_stem, resolved_spec.output_extension
            ))
        } else {
            work_dir.join(format!(
                "{}.{}",
                resolved_spec.job_stem, resolved_spec.output_extension
            ))
        };

        let stop_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        spawn_k8s_poller(
            cli.clone(),
            k8s_job_name.clone(),
            resolved_spec.namespace.clone(),
            primary_output.clone(),
            resolved_spec.task_count,
            Arc::clone(&stop_flag),
            tx,
        );

        let progress = (resolved_spec.task_count > 1).then_some((0, resolved_spec.task_count));
        info!(job_id = id, k8s_job = %k8s_job_name, "Submitted live Kubernetes batch job");

        self.jobs.push(JobRecord {
            id,
            name: resolved_spec.job_stem.clone(),
            engine_id: resolved_spec.engine_id.clone(),
            backend: format!("k8s:{}", resolved_spec.namespace),
            external_job_id: Some(k8s_job_name.clone()),
            parallel_progress: progress,
            work_dir,
            input_path: primary_input,
            output_path: primary_output,
            checkpoint_path: None,
            fchk_path: None,
            pid: None,
            status: JobStatus::Queued,
            started_at: Instant::now(),
            elapsed_secs: 0.0,
            scf_energies_ha: Vec::new(),
            opt_energies_ha: Vec::new(),
            log_tail: vec![
                format!(
                    "Submitted Kubernetes job '{k8s_job_name}' in ns '{}'",
                    resolved_spec.namespace
                ),
                format!("Manifest: {}", manifest_path.display()),
            ],
            live_lines: VecDeque::from([
                format!(
                    "Submitted Kubernetes job '{k8s_job_name}' in ns '{}'",
                    resolved_spec.namespace
                ),
                format!("Manifest: {}", manifest_path.display()),
            ]),
            telemetry_lines: Vec::new(),
            log_read_offset: 0,
        });
        self.active.insert(
            id,
            ActiveKind::Kubernetes {
                k8s_job_name,
                namespace: resolved_spec.namespace,
                cli,
                stop_flag,
                rx,
            },
        );
        self.stream_revision = self.stream_revision.wrapping_add(1);
        Ok(id)
    }

    /// Writes input file(s) and a Slurm `.sbatch` script (`--array` when `tasks.len() > 1`),
    /// invokes `sbatch --parsable`, and tracks live `squeue` / `sacct` status + logs asynchronously.
    pub fn submit_slurm_job(
        &mut self,
        spec: &SlurmClusterSpec,
        work_dir: PathBuf,
        tasks: &[(String, String)],
        cli: ClusterCliConfig,
    ) -> Result<u64, JobError> {
        fs::create_dir_all(&work_dir)?;
        let mut task_outputs = Vec::with_capacity(tasks.len().max(1));
        for (idx, (rel_name, contents)) in tasks.iter().enumerate() {
            let p = work_dir.join(rel_name);
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&p, contents)?;
            let out_name = if tasks.len() > 1 {
                format!("{}_task_{idx}.{}", spec.job_stem, spec.output_extension)
            } else {
                format!("{}.{}", spec.job_stem, spec.output_extension)
            };
            task_outputs.push(work_dir.join(out_name));
        }
        if task_outputs.is_empty() {
            task_outputs
                .push(work_dir.join(format!("{}.{}", spec.job_stem, spec.output_extension)));
        }

        let mut resolved_spec = spec.clone();
        resolved_spec.task_count = tasks.len().max(1);
        let sbatch_text = build_slurm_sbatch_script(&resolved_spec);
        let script_path = work_dir.join(format!("{}.sbatch", resolved_spec.job_stem));
        fs::write(&script_path, &sbatch_text)?;

        let slurm_job_id = sbatch_submit_script(&cli, &work_dir, &script_path)?;

        let id = self.next_id;
        self.next_id += 1;
        let primary_input = tasks
            .first()
            .map(|(n, _)| work_dir.join(n))
            .unwrap_or_else(|| {
                work_dir.join(format!(
                    "{}.{}",
                    resolved_spec.job_stem, resolved_spec.input_extension
                ))
            });
        let primary_output = task_outputs[0].clone();

        let stop_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        spawn_slurm_poller(
            cli.clone(),
            slurm_job_id.clone(),
            task_outputs,
            Arc::clone(&stop_flag),
            tx,
        );

        let progress = (resolved_spec.task_count > 1).then_some((0, resolved_spec.task_count));
        info!(job_id = id, slurm_id = %slurm_job_id, "Submitted Slurm HPC job");

        self.jobs.push(JobRecord {
            id,
            name: resolved_spec.job_stem.clone(),
            engine_id: resolved_spec.engine_id.clone(),
            backend: format!("slurm:{}", resolved_spec.partition),
            external_job_id: Some(slurm_job_id.clone()),
            parallel_progress: progress,
            work_dir,
            input_path: primary_input,
            output_path: primary_output,
            checkpoint_path: None,
            fchk_path: None,
            pid: None,
            status: JobStatus::Queued,
            started_at: Instant::now(),
            elapsed_secs: 0.0,
            scf_energies_ha: Vec::new(),
            opt_energies_ha: Vec::new(),
            log_tail: vec![
                format!(
                    "Submitted Slurm job #{slurm_job_id} on partition '{}'",
                    resolved_spec.partition
                ),
                format!("Script: {}", script_path.display()),
            ],
            live_lines: VecDeque::from([
                format!(
                    "Submitted Slurm job #{slurm_job_id} on partition '{}'",
                    resolved_spec.partition
                ),
                format!("Script: {}", script_path.display()),
            ]),
            telemetry_lines: Vec::new(),
            log_read_offset: 0,
        });
        self.active.insert(
            id,
            ActiveKind::Slurm {
                slurm_job_id,
                cli,
                stop_flag,
                rx,
            },
        );
        self.stream_revision = self.stream_revision.wrapping_add(1);
        Ok(id)
    }

    /// Executes multiple tasks (e.g. conformer frames or scan steps) across up to `max_workers`
    /// concurrent local worker threads without blocking the UI thread.
    pub fn submit_local_parallel_batch(
        &mut self,
        batch_name: impl Into<String>,
        engine_id: impl Into<String>,
        work_dir: PathBuf,
        tasks: Vec<BatchTaskInput>,
        max_workers: usize,
    ) -> Result<u64, JobError> {
        fs::create_dir_all(&work_dir)?;
        let total = tasks.len();
        if total == 0 {
            return Err(JobError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "parallel batch requires at least 1 task",
            )));
        }

        for t in &tasks {
            fs::create_dir_all(&t.cmd.work_dir)?;
            if let Some(parent) = t.input_path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&t.input_path, &t.input_contents)?;
        }

        let batch_name = batch_name.into();
        let engine_id = engine_id.into();
        let primary_input = tasks[0].input_path.clone();
        let summary_log = work_dir.join(format!("{batch_name}_parallel.log"));

        let id = self.next_id;
        self.next_id += 1;
        let worker_count = max_workers.max(1).min(total);
        let stop_flag = Arc::new(AtomicBool::new(false));
        let completed_count = Arc::new(AtomicUsize::new(0));
        let failed_code = Arc::new(Mutex::new(None::<i32>));
        let queue = Arc::new(Mutex::new(VecDeque::from(tasks)));
        let (tx, rx) = mpsc::channel();

        let workers_alive = Arc::new(AtomicUsize::new(worker_count));
        for w in 0..worker_count {
            let queue = Arc::clone(&queue);
            let stop_flag = Arc::clone(&stop_flag);
            let completed_count = Arc::clone(&completed_count);
            let failed_code = Arc::clone(&failed_code);
            let workers_alive = Arc::clone(&workers_alive);
            let tx = tx.clone();
            let summary_log = summary_log.clone();

            let _ = thread::Builder::new()
                .name(format!("openqb-par-{id}-w{w}"))
                .spawn(move || {
                    while !stop_flag.load(Ordering::Relaxed) {
                        let next_task = {
                            let mut guard = match queue.lock() {
                                Ok(g) => g,
                                Err(_) => break,
                            };
                            guard.pop_front()
                        };
                        let Some(task) = next_task else {
                            break;
                        };

                        let task_exit = run_single_batch_task(&task, &stop_flag);
                        let done = completed_count.fetch_add(1, Ordering::SeqCst) + 1;
                        if let Err(code) = task_exit
                            && let Ok(mut fg) = failed_code.lock()
                            && fg.is_none()
                        {
                            *fg = Some(code);
                        }

                        let summary_line = match task_exit {
                            Ok(()) => format!("[{done}/{total}] Finished {}", task.name),
                            Err(code) => {
                                format!("[{done}/{total}] Failed {} (exit {code})", task.name)
                            }
                        };
                        if let Ok(mut lf) = fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(&summary_log)
                        {
                            let _ = writeln!(lf, "{summary_line}");
                        }

                        let _ = tx.send(ClusterPollUpdate {
                            status: JobStatus::Running,
                            parallel_progress: Some((done, total)),
                            log_lines: None,
                            append_info: Some(summary_line),
                            scf_energies: None,
                            is_terminal: false,
                        });
                    }

                    if workers_alive.fetch_sub(1, Ordering::SeqCst) == 1 {
                        let cancelled = stop_flag.load(Ordering::Relaxed);
                        let err_code = failed_code.lock().ok().and_then(|g| *g);
                        let final_status = if cancelled {
                            JobStatus::Cancelled
                        } else if let Some(code) = err_code {
                            JobStatus::Failed(code)
                        } else {
                            JobStatus::Completed
                        };
                        let done = completed_count.load(Ordering::SeqCst);
                        let _ = tx.send(ClusterPollUpdate {
                            status: final_status,
                            parallel_progress: Some((done, total)),
                            log_lines: None,
                            append_info: Some(format!(
                                "Parallel batch finished: {done}/{total} tasks."
                            )),
                            scf_energies: None,
                            is_terminal: true,
                        });
                    }
                });
        }

        info!(
            job_id = id,
            workers = worker_count,
            total_tasks = total,
            "Launched local parallel batch"
        );

        self.jobs.push(JobRecord {
            id,
            name: batch_name,
            engine_id,
            backend: format!("local-par({worker_count}w)"),
            external_job_id: None,
            parallel_progress: Some((0, total)),
            work_dir,
            input_path: primary_input,
            output_path: summary_log,
            checkpoint_path: None,
            fchk_path: None,
            pid: None,
            status: JobStatus::Running,
            started_at: Instant::now(),
            elapsed_secs: 0.0,
            scf_energies_ha: Vec::new(),
            opt_energies_ha: Vec::new(),
            log_tail: vec![format!(
                "Started local parallel batch ({total} tasks on {worker_count} workers)..."
            )],
            live_lines: VecDeque::from([format!(
                "Started local parallel batch ({total} tasks on {worker_count} workers)..."
            )]),
            telemetry_lines: Vec::new(),
            log_read_offset: 0,
        });
        self.active
            .insert(id, ActiveKind::LocalParallel { stop_flag, rx });
        self.stream_revision = self.stream_revision.wrapping_add(1);
        Ok(id)
    }

    /// Polls running processes without blocking, refreshes incremental log tails + SCF/Opt energies,
    /// and returns `true` if any job state, log stream, or pull event changed.
    pub fn poll_updates_changed(&mut self) -> bool {
        let before = self.stream_revision;
        self.poll_updates();
        self.stream_revision != before
    }

    /// Polls running processes without blocking and refreshes log tails + SCF energies.
    pub fn poll_updates(&mut self) {
        let mut finished: Vec<(u64, JobStatus)> = Vec::new();
        let mut touched = false;
        for (&id, active) in &mut self.active {
            match active {
                ActiveKind::Subprocess { child } => match child.try_wait() {
                    Ok(Some(status)) => {
                        let st = if status.success() {
                            JobStatus::Completed
                        } else {
                            JobStatus::Failed(status.code().unwrap_or(-1))
                        };
                        finished.push((id, st));
                    }
                    Ok(None) => {}
                    Err(_) => finished.push((id, JobStatus::Failed(-1))),
                },
                ActiveKind::OpenQcRpc {
                    child,
                    stdin,
                    rx,
                    finalized_by_rpc,
                    cancelling_since,
                    ..
                } => {
                    while let Ok(ev) = rx.try_recv() {
                        touched = true;
                        if let Some(rec) = self.jobs.iter_mut().find(|j| j.id == id) {
                            match ev {
                                RpcStreamEvent::ScfCycle {
                                    step,
                                    energy_ha,
                                    delta_e,
                                    rms_dp,
                                } => {
                                    rec.scf_energies_ha.push(energy_ha);
                                    append_job_line(
                                        rec,
                                        format!(
                                            "SCF Cycle {step:>3}: E = {energy_ha:18.12} Eh  dE={delta_e:10.3e}  RMS(dP)={rms_dp:9.2e}"
                                        ),
                                    );
                                }
                                RpcStreamEvent::OptStep {
                                    step,
                                    energy_ha,
                                    max_force,
                                    rms_force,
                                    converged,
                                } => {
                                    rec.opt_energies_ha.push(energy_ha);
                                    append_job_line(
                                        rec,
                                        format!(
                                            "Opt Step {step:>3}: E = {energy_ha:16.10} Eh  MaxF={max_force:.6}  RMSF={rms_force:.6}  Conv={converged}"
                                        ),
                                    );
                                }
                                RpcStreamEvent::InfoLine(line) => {
                                    append_job_line(rec, line);
                                }
                                RpcStreamEvent::Finished {
                                    status,
                                    fchk_path,
                                    checkpoint_path,
                                } => {
                                    if fchk_path.is_some() {
                                        rec.fchk_path = fchk_path;
                                    }
                                    if checkpoint_path.is_some() {
                                        rec.checkpoint_path = checkpoint_path;
                                    }
                                    *finalized_by_rpc = Some(status);
                                }
                            }
                        }
                    }

                    if let Some(st) = *finalized_by_rpc {
                        // Drop stdin so `openqc --rpc` EOFs and exits cleanly.
                        let _ = stdin.take();
                        let _ = child.try_wait();
                        finished.push((id, st));
                    } else if cancelling_since
                        .is_some_and(|t0| t0.elapsed() >= Duration::from_secs(10))
                    {
                        let _ = stdin.take();
                        let pid = child.id();
                        kill_process_tree(pid, child);
                        finished.push((id, JobStatus::Cancelled));
                    } else if let Ok(Some(status)) = child.try_wait() {
                        let st = if cancelling_since.is_some() {
                            JobStatus::Cancelled
                        } else if status.success() {
                            JobStatus::Completed
                        } else {
                            JobStatus::Failed(status.code().unwrap_or(-1))
                        };
                        finished.push((id, st));
                    }
                }
                ActiveKind::Kubernetes { rx, .. }
                | ActiveKind::Slurm { rx, .. }
                | ActiveKind::LocalParallel { rx, .. } => {
                    while let Ok(upd) = rx.try_recv() {
                        touched = true;
                        if let Some(rec) = self.jobs.iter_mut().find(|j| j.id == id) {
                            rec.status = upd.status;
                            if upd.parallel_progress.is_some() {
                                rec.parallel_progress = upd.parallel_progress;
                            }
                            if let Some(lines) = upd.log_lines {
                                rec.live_lines = lines.iter().cloned().collect();
                                rec.log_tail = lines;
                            }
                            if let Some(info) = upd.append_info {
                                append_job_line(rec, info);
                            }
                            if let Some(scf) = upd.scf_energies
                                && !scf.is_empty()
                            {
                                rec.scf_energies_ha = scf;
                            }
                        }
                        if upd.is_terminal {
                            finished.push((id, upd.status));
                        }
                    }
                }
            }
        }

        for (id, st) in finished {
            touched = true;
            match self.active.remove(&id) {
                Some(ActiveKind::OpenQcRpc {
                    mut child,
                    mut stdin,
                    ..
                }) => {
                    let _ = stdin.take();
                    let _ = child.wait();
                }
                Some(ActiveKind::Kubernetes { stop_flag, .. })
                | Some(ActiveKind::Slurm { stop_flag, .. })
                | Some(ActiveKind::LocalParallel { stop_flag, .. }) => {
                    stop_flag.store(true, Ordering::Relaxed);
                }
                _ => {}
            }
            if let Some(rec) = self.jobs.iter_mut().find(|j| j.id == id) {
                rec.status = st;
                rec.elapsed_secs = rec.started_at.elapsed().as_secs_f64();
                if rec.backend == "local" {
                    let _ = refresh_log_tail(rec, 80);
                }
                if rec.output_path.exists()
                    && let Ok(txt) = fs::read_to_string(&rec.output_path)
                {
                    let parsed = telemetry::extract_telemetry_report_lines(&txt);
                    if !parsed.is_empty() {
                        rec.telemetry_lines = parsed.clone();
                        if rec.backend == "local-rpc" {
                            for line in parsed {
                                append_job_line(rec, line);
                            }
                        }
                    }
                }
                if let Some(th) = self.telemetry_handles.remove(&id) {
                    th.stop_flag.store(true, Ordering::Relaxed);
                    let status_label = match st {
                        JobStatus::Completed => "Completed".to_string(),
                        JobStatus::Failed(code) => format!("Failed (exit {code})"),
                        JobStatus::Cancelled => "Cancelled".to_string(),
                        JobStatus::Queued => "Queued".to_string(),
                        JobStatus::Running => "Running".to_string(),
                        JobStatus::Cancelling => "Cancelling".to_string(),
                    };
                    let _ = th.finish_tx.send(TelemetryFinalize {
                        status_label,
                        wall_secs: rec.elapsed_secs,
                        pid: rec.pid,
                    });
                }
            }
            if st == JobStatus::Completed {
                self.newly_completed.push(id);
            }
        }

        while let Ok(done) = self.telemetry_rx.try_recv() {
            touched = true;
            if let Some(rec) = self.jobs.iter_mut().find(|j| j.id == done.job_id)
                && rec.engine_id != "openqc"
                && rec.telemetry_lines.is_empty()
                && !telemetry::log_has_telemetry_report(&rec.output_path)
            {
                if rec.backend == "local" || rec.output_path.exists() {
                    telemetry::append_telemetry_lines_to_log(&rec.output_path, &done.lines);
                }
                rec.telemetry_lines = done.lines.clone();
                for line in done.lines {
                    append_job_line(rec, line);
                }
            }
        }

        while let Ok(ev) = self.pull_rx.try_recv() {
            touched = true;
            self.pending_pulls = self.pending_pulls.saturating_sub(1);
            if let Some(rec) = self.jobs.iter_mut().find(|j| j.id == ev.job_id) {
                if let Some(ref err) = ev.error {
                    append_job_line(rec, format!("Artifact pull failed: {err}"));
                } else {
                    for p in &ev.copied_files {
                        match p.extension().and_then(|e| e.to_str()) {
                            Some("fchk") => rec.fchk_path = Some(p.clone()),
                            Some("chk" | "ochk") => rec.checkpoint_path = Some(p.clone()),
                            Some("log" | "out") if !rec.output_path.exists() => {
                                rec.output_path = p.clone();
                                rec.log_read_offset = 0;
                            }
                            _ => {}
                        }
                    }
                    let _ = refresh_log_tail(rec, 80);
                    append_job_line(
                        rec,
                        format!(
                            "Pulled {} artifact(s) from cluster pod.",
                            ev.copied_files.len()
                        ),
                    );
                }
            }
            self.pull_events.push(ev);
        }

        for rec in &mut self.jobs {
            if matches!(
                rec.status,
                JobStatus::Running | JobStatus::Queued | JobStatus::Cancelling
            ) {
                rec.elapsed_secs = rec.started_at.elapsed().as_secs_f64();
            }
            if rec.backend == "local"
                && (rec.status == JobStatus::Running || rec.log_tail.is_empty())
                && refresh_log_tail(rec, 80)
            {
                touched = true;
            }
        }
        if touched {
            self.stream_revision = self.stream_revision.wrapping_add(1);
        }
    }

    /// Terminates a running job (local process tree, OpenQC-RS RPC, Kubernetes Job, Slurm ID,
    /// or local parallel batch) so computational workers are never orphaned.
    pub fn cancel_job(&mut self, id: u64) -> Result<(), JobError> {
        if let Some(ActiveKind::OpenQcRpc {
            rpc_job_id,
            stdin,
            cancelling_since,
            ..
        }) = self.active.get_mut(&id)
        {
            if let Some(pipe_in) = stdin.as_mut() {
                let cancel_req = json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "job.cancel",
                    "params": { "job_id": rpc_job_id }
                });
                let _ = writeln!(pipe_in, "{cancel_req}");
                let _ = pipe_in.flush();
            }
            if cancelling_since.is_none() {
                *cancelling_since = Some(Instant::now());
            }
            if let Some(rec) = self.jobs.iter_mut().find(|j| j.id == id) {
                rec.status = JobStatus::Cancelling;
                rec.elapsed_secs = rec.started_at.elapsed().as_secs_f64();
                append_job_line(rec, "Cancellation requested via OpenQC-RS RPC...".into());
            }
            self.stream_revision = self.stream_revision.wrapping_add(1);
            return Ok(());
        }

        let Some(handle) = self.active.remove(&id) else {
            if self.jobs.iter().any(|j| j.id == id) {
                return Ok(());
            }
            return Err(JobError::NotFound(id));
        };

        let mut cancel_msg: Option<&str> = None;
        match handle {
            ActiveKind::Subprocess { mut child } => {
                let pid = child.id();
                kill_process_tree(pid, &mut child);
            }
            ActiveKind::OpenQcRpc {
                rpc_job_id,
                mut child,
                mut stdin,
                ..
            } => {
                if let Some(ref mut pipe_in) = stdin {
                    let cancel_req = json!({
                        "jsonrpc": "2.0",
                        "id": 2,
                        "method": "job.cancel",
                        "params": { "job_id": rpc_job_id }
                    });
                    let _ = writeln!(pipe_in, "{cancel_req}");
                    let _ = pipe_in.flush();
                }
                let _ = stdin.take();
                let pid = child.id();
                kill_process_tree(pid, &mut child);
                cancel_msg = Some("Cancelled via OpenQC-RS RPC.");
            }
            ActiveKind::Kubernetes {
                k8s_job_name,
                namespace,
                cli,
                stop_flag,
                ..
            } => {
                stop_flag.store(true, Ordering::Relaxed);
                kubectl_delete_job(&cli, &k8s_job_name, &namespace);
                cancel_msg = Some("Cancelled and deleted Kubernetes batch Job.");
            }
            ActiveKind::Slurm {
                slurm_job_id,
                cli,
                stop_flag,
                ..
            } => {
                stop_flag.store(true, Ordering::Relaxed);
                slurm_cancel_job(&cli, &slurm_job_id);
                cancel_msg = Some("Cancelled Slurm HPC job via scancel.");
            }
            ActiveKind::LocalParallel { stop_flag, .. } => {
                stop_flag.store(true, Ordering::Relaxed);
                cancel_msg = Some("Cancelled local parallel batch.");
            }
        }

        if let Some(rec) = self.jobs.iter_mut().find(|j| j.id == id) {
            rec.status = JobStatus::Cancelled;
            rec.elapsed_secs = rec.started_at.elapsed().as_secs_f64();
            if let Some(msg) = cancel_msg {
                append_job_line(rec, msg.into());
            } else {
                let _ = refresh_log_tail(rec, 80);
            }
            if let Some(th) = self.telemetry_handles.remove(&id) {
                th.stop_flag.store(true, Ordering::Relaxed);
                let _ = th.finish_tx.send(TelemetryFinalize {
                    status_label: "Cancelled".to_string(),
                    wall_secs: rec.elapsed_secs,
                    pid: rec.pid,
                });
            }
            self.stream_revision = self.stream_revision.wrapping_add(1);
        }
        Ok(())
    }
}

const MAX_TAIL_LINES: usize = 80;
const MAX_LIVE_LINES: usize = 2_500;

fn append_job_line(rec: &mut JobRecord, line: String) {
    rec.live_lines.push_back(line.clone());
    while rec.live_lines.len() > MAX_LIVE_LINES {
        rec.live_lines.pop_front();
    }
    rec.log_tail.push(line);
    if rec.log_tail.len() > MAX_TAIL_LINES {
        rec.log_tail.remove(0);
    }
}

fn parse_openqc_rpc_line(line: &str) -> Option<RpcStreamEvent> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let val: Value = serde_json::from_str(trimmed).ok()?;
    if let Some(method) = val.get("method").and_then(Value::as_str) {
        let params = val.get("params")?;
        return match method {
            "event.job_started" => {
                let backend = params
                    .get("backend")
                    .and_then(Value::as_str)
                    .unwrap_or("CpuReference");
                let nbasis = params.get("nbasis").and_then(Value::as_u64).unwrap_or(0);
                Some(RpcStreamEvent::InfoLine(format!(
                    "OpenQC-RS started: backend={backend}, NBasis={nbasis}"
                )))
            }
            "event.scf_cycle" => Some(RpcStreamEvent::ScfCycle {
                step: params.get("step").and_then(Value::as_u64).unwrap_or(0),
                energy_ha: params
                    .get("energy_ha")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
                delta_e: params.get("delta_e").and_then(Value::as_f64).unwrap_or(0.0),
                rms_dp: params.get("rms_dp").and_then(Value::as_f64).unwrap_or(0.0),
            }),
            "event.opt_step" => Some(RpcStreamEvent::OptStep {
                step: params.get("step").and_then(Value::as_u64).unwrap_or(0),
                energy_ha: params
                    .get("energy_ha")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
                max_force: params
                    .get("max_force")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
                rms_force: params
                    .get("rms_force")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
                converged: params
                    .get("converged")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            }),
            "event.job_finished" => {
                let st_str = params
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("failed");
                let status = match st_str {
                    "completed" => JobStatus::Completed,
                    "cancelled" => JobStatus::Cancelled,
                    _ => JobStatus::Failed(-1),
                };
                let fchk_path = params
                    .get("fchk_path")
                    .and_then(Value::as_str)
                    .map(PathBuf::from);
                let checkpoint_path = params
                    .get("ochk_path")
                    .and_then(Value::as_str)
                    .map(PathBuf::from);
                Some(RpcStreamEvent::Finished {
                    status,
                    fchk_path,
                    checkpoint_path,
                })
            }
            _ => None,
        };
    }

    if val.get("error").is_some() {
        let msg = val["error"]["message"]
            .as_str()
            .unwrap_or("unknown OpenQC-RS RPC error");
        return Some(RpcStreamEvent::InfoLine(format!("RPC error: {msg}")));
    }
    None
}

fn kill_process_tree(pid: u32, child: &mut Child) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("taskkill");
        cmd.args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000);
        if let Ok(mut tk) = cmd.spawn() {
            for _ in 0..40 {
                if let Ok(Some(_)) = tk.try_wait() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            let _ = tk.kill();
            let _ = tk.wait();
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = Command::new("pkill")
            .args(["-TERM", "-P", &pid.to_string()])
            .status();
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn build_process_command(cmd: &PreparedCommand) -> Result<Command, std::io::Error> {
    if let Some(parent) = cmd.stdout_log_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let mut proc_cmd = Command::new(&cmd.executable);
    proc_cmd.args(&cmd.args).current_dir(&cmd.work_dir);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        proc_cmd.creation_flags(0x0800_0000);
    }

    if let Some(ref stdin_path) = cmd.stdin_input_path {
        let in_file = File::open(stdin_path)?;
        proc_cmd.stdin(Stdio::from(in_file));
    } else {
        proc_cmd.stdin(Stdio::null());
    }

    if cmd.capture_stdout_to_log {
        let out_file = File::create(&cmd.stdout_log_path)?;
        let err_file = out_file.try_clone()?;
        proc_cmd
            .stdout(Stdio::from(out_file))
            .stderr(Stdio::from(err_file));
    } else {
        // Engine writes directly to `stdout_log_path`; isolate stderr to a companion file to prevent Windows sharing-lock errors.
        let stderr_path = cmd.stdout_log_path.with_extension("stderr.log");
        if let Ok(err_file) = File::create(&stderr_path) {
            proc_cmd.stdout(Stdio::null()).stderr(Stdio::from(err_file));
        } else {
            proc_cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
    }

    for (k, v) in &cmd.env {
        if k == "GAUSS_SCRDIR" && !v.trim().is_empty() {
            let _ = fs::create_dir_all(v.trim());
        }
        proc_cmd.env(k, v);
    }

    // Group and prepend library/executable directories cleanly onto existing env path lists.
    let mut grouped: HashMap<&str, Vec<PathBuf>> = HashMap::new();
    for (var, dir) in &cmd.env_prepend_paths {
        grouped.entry(var.as_str()).or_default().push(dir.clone());
    }
    for (var, mut dirs) in grouped {
        if let Some(existing) = std::env::var_os(var) {
            dirs.extend(std::env::split_paths(&existing));
        }
        if let Ok(joined) = std::env::join_paths(dirs) {
            proc_cmd.env(var, joined);
        }
    }

    Ok(proc_cmd)
}

fn run_single_batch_task(task: &BatchTaskInput, stop_flag: &AtomicBool) -> Result<(), i32> {
    let mut cmd = build_process_command(&task.cmd).map_err(|_| -1)?;

    let mut child = cmd.spawn().map_err(|_| -1)?;
    let pid = child.id();
    loop {
        if stop_flag.load(Ordering::Relaxed) {
            kill_process_tree(pid, &mut child);
            return Err(-1);
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                return if status.success() {
                    Ok(())
                } else {
                    Err(status.code().unwrap_or(-1))
                };
            }
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(_) => return Err(-1),
        }
    }
}

fn parse_scf_energy_line(line: &str) -> Option<f64> {
    if let Some(idx) = line.find("SCF Done:") {
        if let Some((_, rhs)) = line[idx..].split_once('=') {
            return rhs
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<f64>().ok());
        }
    } else if let Some(rhs) = line.trim().strip_prefix("FINAL SINGLE POINT ENERGY") {
        return rhs
            .split_whitespace()
            .next()
            .and_then(|s| s.parse::<f64>().ok());
    }
    None
}

pub(crate) fn extract_scf_energies_from_lines(lines: &[String]) -> Vec<f64> {
    lines
        .iter()
        .filter_map(|l| parse_scf_energy_line(l))
        .collect()
}

fn refresh_log_tail(rec: &mut JobRecord, _max_lines: usize) -> bool {
    let Ok(mut file) = File::open(&rec.output_path) else {
        return false;
    };
    let Ok(meta_len) = file.metadata().map(|m| m.len()) else {
        return false;
    };
    if meta_len < rec.log_read_offset {
        rec.log_read_offset = 0;
        rec.log_tail.clear();
        rec.live_lines.clear();
        rec.scf_energies_ha.clear();
    }
    if meta_len == rec.log_read_offset {
        return false;
    }
    if file.seek(SeekFrom::Start(rec.log_read_offset)).is_err() {
        return false;
    }
    let mut buf = Vec::new();
    if file.read_to_end(&mut buf).is_err() || buf.is_empty() {
        return false;
    }
    let is_running = matches!(rec.status, JobStatus::Running | JobStatus::Queued);
    let consume_len = if is_running {
        match buf.iter().rposition(|&b| b == b'\n') {
            Some(pos) => pos + 1,
            None => return false,
        }
    } else {
        buf.len()
    };
    rec.log_read_offset += consume_len as u64;

    let text = String::from_utf8_lossy(&buf[..consume_len]);
    let mut appended = false;
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r').to_string();
        if let Some(val) = parse_scf_energy_line(&line) {
            rec.scf_energies_ha.push(val);
        }
        append_job_line(rec, line);
        appended = true;
    }
    appended
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("oqbs_job_test_{tag}_{nanos}"))
    }

    #[test]
    fn submits_polls_and_tails_scf_output() {
        let dir = unique_temp_dir("complete");
        let in_path = dir.join("job.inp");
        let log_path = dir.join("job.log");

        #[cfg(target_os = "windows")]
        let cmd = PreparedCommand {
            executable: PathBuf::from("cmd"),
            args: vec![
                "/C".into(),
                "echo SCF Done:  E(RB3LYP) =  -76.4089535432     A.U. & echo Normal termination"
                    .into(),
            ],
            work_dir: dir.clone(),
            stdout_log_path: log_path.clone(),
            ..Default::default()
        };
        #[cfg(not(target_os = "windows"))]
        let cmd = PreparedCommand {
            executable: PathBuf::from("sh"),
            args: vec![
                "-c".into(),
                "echo 'SCF Done:  E(RB3LYP) =  -76.4089535432     A.U.'; echo 'Normal termination'"
                    .into(),
            ],
            work_dir: dir.clone(),
            stdout_log_path: log_path.clone(),
            ..Default::default()
        };

        let mut mgr = JobManager::new();
        let id = mgr
            .submit_prepared("test_job", "mock", in_path, "dummy input", None, cmd)
            .unwrap();

        for _ in 0..40 {
            mgr.poll_updates();
            if mgr.jobs[0].status != JobStatus::Running {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }

        let rec = mgr.jobs.iter().find(|j| j.id == id).unwrap();
        assert_eq!(rec.status, JobStatus::Completed);
        assert_eq!(rec.scf_energies_ha.len(), 1);
        assert!((rec.scf_energies_ha[0] + 76.4089535432).abs() < 1e-8);
        assert!(
            rec.log_tail
                .iter()
                .any(|l| l.contains("Normal termination"))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancels_running_process_tree() {
        let dir = unique_temp_dir("cancel");
        let in_path = dir.join("long.inp");
        let log_path = dir.join("long.log");

        #[cfg(target_os = "windows")]
        let cmd = PreparedCommand {
            executable: PathBuf::from("cmd"),
            args: vec!["/C".into(), "ping -n 15 127.0.0.1 >nul".into()],
            work_dir: dir.clone(),
            stdout_log_path: log_path,
            ..Default::default()
        };
        #[cfg(not(target_os = "windows"))]
        let cmd = PreparedCommand {
            executable: PathBuf::from("sleep"),
            args: vec!["15".into()],
            work_dir: dir.clone(),
            stdout_log_path: log_path,
            ..Default::default()
        };

        let mut mgr = JobManager::new();
        let id = mgr
            .submit_prepared("long_job", "mock", in_path, "sleep", None, cmd)
            .unwrap();
        mgr.cancel_job(id).unwrap();
        assert_eq!(mgr.jobs[0].status, JobStatus::Cancelled);
        assert!(!mgr.has_running_jobs());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_openqc_rpc_stream_and_handles_missing_binary_gracefully() {
        let ev1 = parse_openqc_rpc_line(
            r#"{"jsonrpc":"2.0","method":"event.scf_cycle","params":{"job_id":"j1","step":2,"energy_ha":-74.96123,"delta_e":-1e-4,"rms_dp":2e-3}}"#,
        )
        .unwrap();
        assert!(matches!(
            ev1,
            RpcStreamEvent::ScfCycle {
                step: 2,
                energy_ha,
                ..
            } if (energy_ha + 74.96123).abs() < 1e-9
        ));

        let ev2 = parse_openqc_rpc_line(
            r#"{"jsonrpc":"2.0","method":"event.job_finished","params":{"job_id":"j1","status":"completed","fchk_path":"j1.fchk","ochk_path":"j1.ochk"}}"#,
        )
        .unwrap();
        assert!(matches!(
            ev2,
            RpcStreamEvent::Finished {
                status: JobStatus::Completed,
                ..
            }
        ));

        let mut mgr = JobManager::new();
        let dir = unique_temp_dir("missing_openqc");
        let res = mgr.submit_openqc_rpc(
            "missing",
            Path::new("nonexistent_openqc_binary_12345.exe"),
            dir.clone(),
            dir.join("a.gjf"),
            "# RHF/STO-3G",
            "auto",
        );
        assert!(res.is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn builds_kubernetes_single_and_indexed_manifests() {
        assert_eq!(sanitize_k8s_name("Calc_Job_01!"), "calc-job-01");
        let single = K8sClusterSpec {
            job_stem: "water_opt".into(),
            engine_id: "openqc".into(),
            input_extension: "gjf".into(),
            output_extension: "log".into(),
            namespace: "chem-ns".into(),
            container_image: "ghcr.io/example/openqc:latest".into(),
            pvc_claim: "scratch-pvc".into(),
            cpu_cores: 4,
            memory_gi: 8,
            gpu_count: 1,
            parallelism: 2,
            task_count: 1,
        };
        let yaml_single = build_kubernetes_job_yaml(&single);
        assert!(yaml_single.contains("name: water-opt"));
        assert!(yaml_single.contains("nvidia.com/gpu: 1"));
        assert!(!yaml_single.contains("completionMode: Indexed"));

        let indexed = K8sClusterSpec {
            task_count: 4,
            ..single
        };
        let yaml_idx = build_kubernetes_job_yaml(&indexed);
        assert!(yaml_idx.contains("completionMode: Indexed"));
        assert!(yaml_idx.contains("completions: 4"));
        assert!(yaml_idx.contains("parallelism: 2"));
        assert!(yaml_idx.contains("JOB_COMPLETION_INDEX"));
    }

    #[test]
    fn builds_slurm_single_and_array_scripts() {
        let single = SlurmClusterSpec {
            job_stem: "benzene_scan".into(),
            engine_id: "gaussian".into(),
            input_extension: "gjf".into(),
            output_extension: "log".into(),
            partition: "gpu".into(),
            nodes: 1,
            tasks_per_node: 4,
            cpus_per_task: 8,
            memory_gi: 32,
            walltime: "02:00:00".into(),
            gpu_count: 2,
            parallelism: 2,
            task_count: 1,
        };
        let sbatch_single = build_slurm_sbatch_script(&single);
        assert!(sbatch_single.contains("#SBATCH --gres=gpu:2"));
        assert!(sbatch_single.contains("g16 < benzene_scan.gjf > benzene_scan.log"));
        assert!(!sbatch_single.contains("--array="));

        let array_spec = SlurmClusterSpec {
            task_count: 5,
            ..single
        };
        let sbatch_arr = build_slurm_sbatch_script(&array_spec);
        assert!(sbatch_arr.contains("#SBATCH --array=0-4%2"));
        assert!(sbatch_arr.contains("SLURM_ARRAY_TASK_ID"));
    }

    fn write_mock_script(
        dir: &Path,
        stem: &str,
        body_win: &str,
        body_unix: &str,
    ) -> crate::cluster::CliCommandSpec {
        #[cfg(target_os = "windows")]
        {
            let _ = body_unix;
            let p = dir.join(format!("{stem}.cmd"));
            fs::write(&p, format!("@echo off\r\n{body_win}\r\n")).unwrap();
            crate::cluster::CliCommandSpec::with_prefix_args(
                "cmd",
                vec!["/C".into(), p.to_string_lossy().into_owned()],
            )
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = body_win;
            let p = dir.join(format!("{stem}.sh"));
            fs::write(&p, format!("#!/bin/sh\n{body_unix}\n")).unwrap();
            crate::cluster::CliCommandSpec::with_prefix_args(
                "sh",
                vec![p.to_string_lossy().into_owned()],
            )
        }
    }

    #[test]
    fn submits_polls_and_cancels_mock_kubernetes_and_slurm_jobs() {
        let dir = unique_temp_dir("cluster_mocks");
        fs::create_dir_all(&dir).unwrap();

        // Missing binary returns graceful ClusterCommand error.
        let mut mgr = JobManager::new();
        let bad_cli = ClusterCliConfig {
            kubectl: crate::cluster::CliCommandSpec::new("nonexistent_kubectl_xyz_999"),
            sbatch: crate::cluster::CliCommandSpec::new("nonexistent_sbatch_xyz_999"),
            ..ClusterCliConfig::default()
        };
        let k_spec = K8sClusterSpec {
            job_stem: "water_k8s".into(),
            engine_id: "openqc".into(),
            input_extension: "gjf".into(),
            output_extension: "log".into(),
            namespace: "chem".into(),
            container_image: "openqc:test".into(),
            pvc_claim: "pvc".into(),
            cpu_cores: 2,
            memory_gi: 4,
            gpu_count: 0,
            parallelism: 2,
            task_count: 2,
        };
        assert!(matches!(
            mgr.submit_kubernetes_job(
                &k_spec,
                dir.join("bad_k8s"),
                &[("a.gjf".into(), "x".into())],
                bad_cli.clone()
            ),
            Err(JobError::ClusterCommand { .. })
        ));

        // Mock kubectl that succeeds apply, returns Complete JSON + SCF logs, and supports get pods + cp.
        let mock_kubectl = write_mock_script(
            &dir,
            "mock_kubectl",
            "if \"%1\"==\"apply\" goto do_apply\r\nif \"%1\"==\"get\" goto do_get\r\nif \"%1\"==\"logs\" goto do_logs\r\nif \"%1\"==\"cp\" goto do_cp\r\nif \"%1\"==\"delete\" goto do_delete\r\nexit /b 1\r\n:do_apply\r\necho job.batch/water-k8s\r\nexit /b 0\r\n:do_get\r\nif \"%2\"==\"pods\" (\r\n  echo {\"items\":[{\"metadata\":{\"name\":\"water-k8s-pod-0\"}}]}\r\n  exit /b 0\r\n)\r\necho {\"status\":{\"succeeded\":2,\"active\":0,\"conditions\":[{\"type\":\"Complete\",\"status\":\"True\"}]}}\r\nexit /b 0\r\n:do_logs\r\necho SCF Done:  E(RHF) =  -76.123456789 A.U.\r\nexit /b 0\r\n:do_cp\r\nif \"%3\"==\"water_k8s.fchk\" (\r\n  echo Water mock FCHK > \"%3\"\r\n  exit /b 0\r\n)\r\nexit /b 1\r\n:do_delete\r\necho deleted > \"deleted_marker.txt\"\r\nexit /b 0",
            "case \"$1\" in\n  apply) echo 'job.batch/water-k8s';;\n  get)\n    if [ \"$2\" = \"pods\" ]; then\n      echo '{\"items\":[{\"metadata\":{\"name\":\"water-k8s-pod-0\"}}]}'\n    else\n      echo '{\"status\":{\"succeeded\":2,\"active\":0,\"conditions\":[{\"type\":\"Complete\",\"status\":\"True\"}]}}'\n    fi\n    ;;\n  logs) echo 'SCF Done:  E(RHF) =  -76.123456789 A.U.';;\n  cp)\n    if [ \"$3\" = \"water_k8s.fchk\" ]; then\n      echo 'Water mock FCHK' > \"$3\"\n    else\n      exit 1\n    fi\n    ;;\n  delete) echo deleted > deleted_marker.txt;;\nesac",
        );

        let cli = ClusterCliConfig {
            kubectl: mock_kubectl,
            poll_interval: Duration::from_millis(30),
            ..ClusterCliConfig::default()
        };
        let tasks = vec![
            ("water_k8s_task_0.gjf".into(), "# RHF/STO-3G".into()),
            ("water_k8s_task_1.gjf".into(), "# RHF/STO-3G".into()),
        ];
        let k8s_id = mgr
            .submit_kubernetes_job(&k_spec, dir.join("k8s_run"), &tasks, cli.clone())
            .unwrap();
        for _ in 0..50 {
            mgr.poll_updates();
            if mgr.jobs.iter().find(|j| j.id == k8s_id).unwrap().status == JobStatus::Completed {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let krec = mgr.jobs.iter().find(|j| j.id == k8s_id).unwrap();
        assert_eq!(krec.status, JobStatus::Completed);
        assert_eq!(krec.external_job_id.as_deref(), Some("water-k8s"));
        assert_eq!(krec.parallel_progress, Some((2, 2)));
        assert!(!krec.scf_energies_ha.is_empty());
        assert_eq!(mgr.take_completed_jobs(), vec![k8s_id]);

        mgr.pull_kubernetes_artifacts(k8s_id, cli).unwrap();
        let mut pulled = Vec::new();
        for _ in 0..50 {
            mgr.poll_updates();
            pulled.extend(mgr.take_pull_events());
            if !pulled.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(pulled.len(), 1);
        assert!(pulled[0].error.is_none());
        let krec = mgr.jobs.iter().find(|j| j.id == k8s_id).unwrap();
        assert!(krec.fchk_path.as_ref().is_some_and(|p| p.exists()));

        // Mock Slurm that submits (sbatch -> 424242), stays PENDING while squeue runs, and cancels via scancel.
        let scancel_marker = dir.join("scanceled.txt");
        let mock_sbatch = write_mock_script(
            &dir,
            "mock_sbatch",
            "echo 424242;mycluster",
            "echo '424242;mycluster'",
        );
        let mock_squeue = write_mock_script(&dir, "mock_squeue", "echo PENDING", "echo PENDING");
        let mock_scancel = write_mock_script(
            &dir,
            "mock_scancel",
            &format!("echo %1 > \"{}\"", scancel_marker.display()),
            &format!("echo \"$1\" > \"{}\"", scancel_marker.display()),
        );
        let slurm_cli = ClusterCliConfig {
            sbatch: mock_sbatch,
            squeue: mock_squeue,
            scancel: mock_scancel,
            poll_interval: Duration::from_millis(30),
            ..ClusterCliConfig::default()
        };
        let s_spec = SlurmClusterSpec {
            job_stem: "dimer_slurm".into(),
            engine_id: "openqc".into(),
            input_extension: "gjf".into(),
            output_extension: "log".into(),
            partition: "compute".into(),
            nodes: 1,
            tasks_per_node: 4,
            cpus_per_task: 4,
            memory_gi: 8,
            walltime: "01:00:00".into(),
            gpu_count: 0,
            parallelism: 2,
            task_count: 1,
        };
        let slurm_id = mgr
            .submit_slurm_job(
                &s_spec,
                dir.join("slurm_run"),
                &[("dimer_slurm.gjf".into(), "# RHF/STO-3G".into())],
                slurm_cli,
            )
            .unwrap();
        let srec = mgr.jobs.iter().find(|j| j.id == slurm_id).unwrap();
        assert_eq!(srec.external_job_id.as_deref(), Some("424242"));
        mgr.cancel_job(slurm_id).unwrap();
        assert_eq!(
            mgr.jobs.iter().find(|j| j.id == slurm_id).unwrap().status,
            JobStatus::Cancelled
        );
        assert!(scancel_marker.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn runs_local_parallel_batch_across_workers() {
        let dir = unique_temp_dir("local_par");
        fs::create_dir_all(&dir).unwrap();

        let mut tasks = Vec::new();
        for idx in 0..4 {
            let in_path = dir.join(format!("conf_{idx}.gjf"));
            let out_path = dir.join(format!("conf_{idx}.log"));
            #[cfg(target_os = "windows")]
            let cmd = PreparedCommand {
                executable: PathBuf::from("cmd"),
                args: vec!["/C".into(), format!("echo Done conf {idx}")],
                work_dir: dir.clone(),
                stdout_log_path: out_path,
                ..Default::default()
            };
            #[cfg(not(target_os = "windows"))]
            let cmd = PreparedCommand {
                executable: PathBuf::from("sh"),
                args: vec!["-c".into(), format!("echo Done conf {idx}")],
                work_dir: dir.clone(),
                stdout_log_path: out_path,
                ..Default::default()
            };
            tasks.push(BatchTaskInput {
                name: format!("conf_{idx}"),
                input_path: in_path,
                input_contents: "# RHF/STO-3G".into(),
                cmd,
            });
        }

        let mut mgr = JobManager::new();
        let id = mgr
            .submit_local_parallel_batch("ensemble", "mock", dir.clone(), tasks, 2)
            .unwrap();
        for _ in 0..60 {
            mgr.poll_updates();
            if mgr.jobs.iter().find(|j| j.id == id).unwrap().status != JobStatus::Running {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }

        let rec = mgr.jobs.iter().find(|j| j.id == id).unwrap();
        assert_eq!(rec.status, JobStatus::Completed);
        assert_eq!(rec.parallel_progress, Some((4, 4)));
        assert!(!mgr.has_running_jobs());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn incremental_log_tail_reads_appended_chunks_and_detects_truncation() {
        let dir = unique_temp_dir("inc_tail");
        fs::create_dir_all(&dir).unwrap();
        let log_path = dir.join("stream.log");
        fs::write(&log_path, "Line 1\nSCF Done: E(RHF) = -76.100 A.U.\n").unwrap();

        let mut rec = JobRecord {
            id: 1,
            name: "stream".into(),
            engine_id: "gaussian".into(),
            backend: "local".into(),
            external_job_id: None,
            parallel_progress: None,
            work_dir: dir.clone(),
            input_path: dir.join("stream.gjf"),
            output_path: log_path.clone(),
            checkpoint_path: None,
            fchk_path: None,
            pid: None,
            status: JobStatus::Running,
            started_at: Instant::now(),
            elapsed_secs: 0.0,
            scf_energies_ha: Vec::new(),
            opt_energies_ha: Vec::new(),
            log_tail: Vec::new(),
            live_lines: VecDeque::new(),
            telemetry_lines: Vec::new(),
            log_read_offset: 0,
        };

        assert!(refresh_log_tail(&mut rec, 80));
        assert_eq!(rec.live_lines.len(), 2);
        assert_eq!(rec.scf_energies_ha, vec![-76.1]);
        assert!(!refresh_log_tail(&mut rec, 80));

        // Append partial line without newline first -> should wait until newline while Running.
        fs::OpenOptions::new()
            .append(true)
            .open(&log_path)
            .unwrap()
            .write_all(b"SCF Done: E(RHF) = -76.200")
            .unwrap();
        assert!(!refresh_log_tail(&mut rec, 80));

        // Complete the line -> incremental seek picks up only line 3!
        fs::OpenOptions::new()
            .append(true)
            .open(&log_path)
            .unwrap()
            .write_all(b" A.U.\n")
            .unwrap();
        assert!(refresh_log_tail(&mut rec, 80));
        assert_eq!(rec.live_lines.len(), 3);
        assert_eq!(rec.scf_energies_ha, vec![-76.1, -76.2]);

        // Truncate/reset file -> offset resets cleanly and reloads new content.
        fs::write(&log_path, "Restarted line\n").unwrap();
        assert!(refresh_log_tail(&mut rec, 80));
        assert_eq!(rec.live_lines.len(), 1);
        assert_eq!(rec.live_lines[0], "Restarted line");

        let _ = fs::remove_dir_all(&dir);
    }
}
