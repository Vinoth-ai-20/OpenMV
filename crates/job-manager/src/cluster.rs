//! Cluster & HPC execution adapters for Kubernetes (`kubectl`) and Slurm (`sbatch`/`squeue`/`scancel`),
//! including single-job and parallel array/indexed manifest generation, live non-blocking status/log
//! polling, and remote cancellation.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use serde_json::Value;

use crate::{JobError, JobStatus, extract_scf_energies_from_lines};

/// Configurable CLI command specification (`program` plus optional fixed prefix arguments).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliCommandSpec {
    pub program: PathBuf,
    pub prefix_args: Vec<String>,
}

impl CliCommandSpec {
    #[must_use]
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            prefix_args: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_prefix_args(program: impl Into<PathBuf>, prefix_args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            prefix_args,
        }
    }

    #[must_use]
    pub fn command(&self) -> Command {
        let mut cmd = Command::new(&self.program);
        cmd.args(&self.prefix_args);
        cmd
    }
}

/// CLI tool paths for Kubernetes and Slurm backends. Overridable for custom environments and unit tests.
#[derive(Debug, Clone)]
pub struct ClusterCliConfig {
    pub kubectl: CliCommandSpec,
    pub sbatch: CliCommandSpec,
    pub squeue: CliCommandSpec,
    pub scancel: CliCommandSpec,
    pub sacct: CliCommandSpec,
    pub poll_interval: Duration,
}

impl Default for ClusterCliConfig {
    fn default() -> Self {
        Self {
            kubectl: CliCommandSpec::new("kubectl"),
            sbatch: CliCommandSpec::new("sbatch"),
            squeue: CliCommandSpec::new("squeue"),
            scancel: CliCommandSpec::new("scancel"),
            sacct: CliCommandSpec::new("sacct"),
            poll_interval: Duration::from_secs(2),
        }
    }
}

/// Specification for generating and submitting a Kubernetes `batch/v1` Job.
#[derive(Debug, Clone)]
pub struct K8sClusterSpec {
    pub job_stem: String,
    pub engine_id: String,
    pub input_extension: String,
    pub output_extension: String,
    pub namespace: String,
    pub container_image: String,
    pub pvc_claim: String,
    pub cpu_cores: u32,
    pub memory_gi: u32,
    pub gpu_count: u32,
    pub parallelism: u32,
    /// Number of independent tasks (`> 1` emits `completionMode: Indexed` with `JOB_COMPLETION_INDEX`).
    pub task_count: usize,
}

/// Specification for generating and submitting a Slurm `.sbatch` script.
#[derive(Debug, Clone)]
pub struct SlurmClusterSpec {
    pub job_stem: String,
    pub engine_id: String,
    pub input_extension: String,
    pub output_extension: String,
    pub partition: String,
    pub nodes: u32,
    pub tasks_per_node: u32,
    pub cpus_per_task: u32,
    pub memory_gi: u32,
    pub walltime: String,
    pub gpu_count: u32,
    pub parallelism: u32,
    /// Number of independent tasks (`> 1` emits `#SBATCH --array=0..N-1%P` using `SLURM_ARRAY_TASK_ID`).
    pub task_count: usize,
}

/// Incremental status & log update streamed from a background cluster poller thread.
#[derive(Debug, Clone)]
pub(crate) struct ClusterPollUpdate {
    pub status: JobStatus,
    pub parallel_progress: Option<(usize, usize)>,
    pub log_lines: Option<Vec<String>>,
    pub append_info: Option<String>,
    pub scf_energies: Option<Vec<f64>>,
    pub is_terminal: bool,
}

/// Sanitizes an arbitrary job stem into a valid Kubernetes RFC 1123 DNS label (`a-z0-9-`, max 63 chars).
#[must_use]
pub fn sanitize_k8s_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(63));
    let mut prev_dash = false;
    for ch in raw.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= 63 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "openqb-qc-job".to_string()
    } else {
        trimmed
    }
}

fn engine_shell_invocation(engine_id: &str, input_rel: &str, output_rel: &str) -> String {
    match engine_id {
        "gaussian" => format!("g16 < {input_rel} > {output_rel}"),
        "orca" => format!("orca {input_rel} > {output_rel}"),
        _ => format!("openqc run {input_rel} --log {output_rel}"),
    }
}

/// Generates a Kubernetes `batch/v1` Job YAML manifest.
/// When `spec.task_count > 1`, configures an `Indexed` Job fanning out across
/// `/work/<stem>_task_${JOB_COMPLETION_INDEX}.<ext>`.
#[must_use]
pub fn build_kubernetes_job_yaml(spec: &K8sClusterSpec) -> String {
    let k8s_name = sanitize_k8s_name(&spec.job_stem);
    let stem = if spec.job_stem.trim().is_empty() {
        "openqb-qc-job"
    } else {
        spec.job_stem.trim()
    };
    let ns = if spec.namespace.trim().is_empty() {
        "default"
    } else {
        spec.namespace.trim()
    };
    let image = spec.container_image.trim();
    let pvc = if spec.pvc_claim.trim().is_empty() {
        "openqb-scratch-pvc"
    } else {
        spec.pvc_claim.trim()
    };
    let task_count = spec.task_count.max(1);
    let parallelism = spec.parallelism.max(1).min(task_count as u32);
    let gpu_line = if spec.gpu_count > 0 {
        format!("\n            nvidia.com/gpu: {}", spec.gpu_count)
    } else {
        String::new()
    };

    let (completion_mode_line, command_block) = if task_count > 1 {
        let in_tpl = format!(
            "/work/{stem}_task_${{JOB_COMPLETION_INDEX}}.{}",
            spec.input_extension
        );
        let out_tpl = format!(
            "/work/{stem}_task_${{JOB_COMPLETION_INDEX}}.{}",
            spec.output_extension
        );
        let exec_cmd = engine_shell_invocation(&spec.engine_id, &in_tpl, &out_tpl);
        (
            "  completionMode: Indexed\n",
            format!(
                "        command: [\"/bin/sh\", \"-c\"]\n\
                 \x20       args:\n\
                 \x20         - \"{exec_cmd}\"\n"
            ),
        )
    } else {
        let in_file = format!("/work/{stem}.{}", spec.input_extension);
        let out_file = format!("/work/{stem}.{}", spec.output_extension);
        let exec_cmd = engine_shell_invocation(&spec.engine_id, &in_file, &out_file);
        (
            "",
            format!(
                "        command: [\"/bin/sh\", \"-c\"]\n\
                 \x20       args:\n\
                 \x20         - \"{exec_cmd}\"\n"
            ),
        )
    };

    format!(
        "apiVersion: batch/v1\n\
         kind: Job\n\
         metadata:\n\
         \x20 name: {k8s_name}\n\
         \x20 namespace: {ns}\n\
         spec:\n\
         \x20 parallelism: {parallelism}\n\
         \x20 completions: {task_count}\n\
         {completion_mode_line}\
         \x20 backoffLimit: 1\n\
         \x20 template:\n\
         \x20   spec:\n\
         \x20     restartPolicy: Never\n\
         \x20     containers:\n\
         \x20     - name: qc-worker\n\
         \x20       image: {image}\n\
         {command_block}\
         \x20       resources:\n\
         \x20         requests:\n\
         \x20           cpu: \"{}\"\n\
         \x20           memory: \"{}Gi\"\n\
         \x20         limits:\n\
         \x20           cpu: \"{}\"\n\
         \x20           memory: \"{}Gi\"{gpu_line}\n\
         \x20       volumeMounts:\n\
         \x20       - name: scratch\n\
         \x20         mountPath: /work\n\
         \x20     volumes:\n\
         \x20     - name: scratch\n\
         \x20       persistentVolumeClaim:\n\
         \x20         claimName: {pvc}\n",
        spec.cpu_cores.max(1),
        spec.memory_gi.max(1),
        spec.cpu_cores.max(1),
        spec.memory_gi.max(1),
    )
}

/// Generates a Slurm `.sbatch` script.
/// When `spec.task_count > 1`, emits `#SBATCH --array=0-(N-1)%P` and indexes each task
/// via `${SLURM_ARRAY_TASK_ID}`.
#[must_use]
pub fn build_slurm_sbatch_script(spec: &SlurmClusterSpec) -> String {
    let stem = if spec.job_stem.trim().is_empty() {
        "openqb_hpc"
    } else {
        spec.job_stem.trim()
    };
    let partition = if spec.partition.trim().is_empty() {
        "compute"
    } else {
        spec.partition.trim()
    };
    let walltime = if spec.walltime.trim().is_empty() {
        "04:00:00"
    } else {
        spec.walltime.trim()
    };
    let gpu_directive = if spec.gpu_count > 0 {
        format!("#SBATCH --gres=gpu:{}\n", spec.gpu_count)
    } else {
        String::new()
    };

    let task_count = spec.task_count.max(1);
    let max_concurrent = spec.parallelism.max(1).min(task_count as u32);
    let (array_directive, output_directive, run_line) = if task_count > 1 {
        let in_tpl = format!(
            "{stem}_task_${{SLURM_ARRAY_TASK_ID}}.{}",
            spec.input_extension
        );
        let out_tpl = format!(
            "{stem}_task_${{SLURM_ARRAY_TASK_ID}}.{}",
            spec.output_extension
        );
        let cmd = match spec.engine_id.as_str() {
            "gaussian" => format!("g16 < {in_tpl} > {out_tpl}"),
            "orca" => format!("orca {in_tpl} > {out_tpl}"),
            _ => format!("srun openqc run {in_tpl} --log {out_tpl}"),
        };
        (
            format!("#SBATCH --array=0-{}%{max_concurrent}\n", task_count - 1),
            format!("#SBATCH --output={stem}_%A_%a.slurm.out\n"),
            cmd,
        )
    } else {
        let in_file = format!("{stem}.{}", spec.input_extension);
        let out_file = format!("{stem}.{}", spec.output_extension);
        let cmd = match spec.engine_id.as_str() {
            "gaussian" => format!("g16 < {in_file} > {out_file}"),
            "orca" => format!("orca {in_file} > {out_file}"),
            _ => format!("srun openqc run {in_file} --log {out_file}"),
        };
        (
            String::new(),
            format!("#SBATCH --output={stem}_%j.slurm.out\n"),
            cmd,
        )
    };

    format!(
        "#!/bin/bash\n\
         #SBATCH --job-name={stem}\n\
         #SBATCH --partition={partition}\n\
         #SBATCH --nodes={}\n\
         #SBATCH --ntasks-per-node={}\n\
         #SBATCH --cpus-per-task={}\n\
         #SBATCH --mem={}G\n\
         #SBATCH --time={walltime}\n\
         {array_directive}\
         {output_directive}\
         {gpu_directive}\n\
         export OMP_NUM_THREADS=$SLURM_CPUS_PER_TASK\n\
         {run_line}\n",
        spec.nodes.max(1),
        spec.tasks_per_node.max(1),
        spec.cpus_per_task.max(1),
        spec.memory_gi.max(1),
    )
}

/// Runs `kubectl apply -f <manifest_path> -n <namespace> -o name` and returns the K8s resource name.
pub(crate) fn kubectl_apply_job(
    cli: &ClusterCliConfig,
    manifest_path: &Path,
    namespace: &str,
    fallback_name: &str,
) -> Result<String, JobError> {
    let mut cmd = cli.kubectl.command();
    cmd.arg("apply")
        .arg("-f")
        .arg(manifest_path)
        .arg("-n")
        .arg(namespace)
        .arg("-o")
        .arg("name");

    let output = cmd.output().map_err(|e| JobError::ClusterCommand {
        command: format!("{} apply", cli.kubectl.program.display()),
        details: format!("{e} (verify kubectl is installed and kubeconfig context is reachable)"),
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let details = if stderr.is_empty() { stdout } else { stderr };
        return Err(JobError::ClusterCommand {
            command: format!("{} apply", cli.kubectl.program.display()),
            details,
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed = stdout
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|line| line.strip_prefix("job.batch/").unwrap_or(line).to_string())
        .unwrap_or_else(|| fallback_name.to_string());
    Ok(parsed)
}

/// Runs `sbatch --parsable <script_path>` inside `work_dir` and returns the Slurm job ID.
pub(crate) fn sbatch_submit_script(
    cli: &ClusterCliConfig,
    work_dir: &Path,
    script_path: &Path,
) -> Result<String, JobError> {
    let mut cmd = cli.sbatch.command();
    cmd.arg("--parsable").arg(script_path).current_dir(work_dir);

    let output = cmd.output().map_err(|e| JobError::ClusterCommand {
        command: format!("{} --parsable", cli.sbatch.program.display()),
        details: format!("{e} (verify Slurm CLI tools are installed on this host)"),
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let details = if stderr.is_empty() { stdout } else { stderr };
        return Err(JobError::ClusterCommand {
            command: format!("{} --parsable", cli.sbatch.program.display()),
            details,
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let raw = stdout
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .ok_or_else(|| JobError::ClusterCommand {
            command: "sbatch --parsable".into(),
            details: "sbatch returned empty job ID".into(),
        })?;
    let job_id = raw.split(';').next().unwrap_or(raw).trim().to_string();
    Ok(job_id)
}

pub(crate) fn kubectl_delete_job(cli: &ClusterCliConfig, job_name: &str, namespace: &str) {
    let mut cmd = cli.kubectl.command();
    cmd.arg("delete")
        .arg("job")
        .arg(job_name)
        .arg("-n")
        .arg(namespace)
        .arg("--ignore-not-found=true");
    let _ = cmd.output();
}

/// Discovers a Pod name belonging to a Kubernetes Job via `kubectl get pods -l job-name=... -o json`.
pub(crate) fn kubectl_find_job_pod(
    cli: &ClusterCliConfig,
    job_name: &str,
    namespace: &str,
) -> Result<String, JobError> {
    let mut cmd = cli.kubectl.command();
    cmd.arg("get")
        .arg("pods")
        .arg("-n")
        .arg(namespace)
        .arg("-l")
        .arg(format!("job-name={job_name}"))
        .arg("-o")
        .arg("json");
    let output = cmd.output().map_err(|e| JobError::ClusterCommand {
        command: format!("{} get pods", cli.kubectl.program.display()),
        details: e.to_string(),
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Err(JobError::ClusterCommand {
            command: format!("{} get pods", cli.kubectl.program.display()),
            details: if stderr.is_empty() { stdout } else { stderr },
        });
    }

    let val: Value =
        serde_json::from_slice(&output.stdout).map_err(|e| JobError::ClusterCommand {
            command: format!("{} get pods -o json", cli.kubectl.program.display()),
            details: format!("invalid JSON from kubectl: {e}"),
        })?;
    val.get("items")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|pod| pod.get("metadata"))
        .and_then(|meta| meta.get("name"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(ToString::to_string)
        .ok_or_else(|| JobError::ClusterCommand {
            command: format!("{} get pods", cli.kubectl.program.display()),
            details: format!("no pods found for job-name={job_name} in namespace {namespace}"),
        })
}

/// Copies a single remote file from a Kubernetes pod `/work/<filename>` into `work_dir/<filename>`
/// using a relative local filename from `current_dir(work_dir)` to avoid Windows `C:` drive-prefix parsing issues.
pub(crate) fn kubectl_copy_from_pod(
    cli: &ClusterCliConfig,
    namespace: &str,
    pod_name: &str,
    remote_path: &str,
    work_dir: &Path,
    local_filename: &str,
) -> Result<PathBuf, JobError> {
    fs::create_dir_all(work_dir)?;
    let mut cmd = cli.kubectl.command();
    cmd.arg("cp")
        .arg(format!("{namespace}/{pod_name}:{remote_path}"))
        .arg(local_filename)
        .current_dir(work_dir);

    let output = cmd.output().map_err(|e| JobError::ClusterCommand {
        command: format!("{} cp", cli.kubectl.program.display()),
        details: e.to_string(),
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Err(JobError::ClusterCommand {
            command: format!("{} cp", cli.kubectl.program.display()),
            details: if stderr.is_empty() { stdout } else { stderr },
        });
    }
    let dest = work_dir.join(local_filename);
    if !dest.exists() {
        return Err(JobError::ClusterCommand {
            command: format!("{} cp", cli.kubectl.program.display()),
            details: format!("copied file missing locally: {}", dest.display()),
        });
    }
    Ok(dest)
}

/// Pulls primary output/checkpoint/cube artifacts for a Kubernetes job pod into `work_dir`.
pub(crate) fn kubectl_pull_job_artifacts(
    cli: &ClusterCliConfig,
    k8s_job_name: &str,
    namespace: &str,
    work_dir: &Path,
    candidate_filenames: &[String],
) -> Result<Vec<PathBuf>, JobError> {
    let pod_name = kubectl_find_job_pod(cli, k8s_job_name, namespace)?;
    let mut copied = Vec::new();
    let mut last_err: Option<JobError> = None;
    for filename in candidate_filenames {
        let remote = format!("/work/{filename}");
        match kubectl_copy_from_pod(cli, namespace, &pod_name, &remote, work_dir, filename) {
            Ok(local) => copied.push(local),
            Err(e) => last_err = Some(e),
        }
    }
    if copied.is_empty() {
        return Err(last_err.unwrap_or_else(|| JobError::ClusterCommand {
            command: format!("{} cp", cli.kubectl.program.display()),
            details: "no cluster artifacts could be copied from pod /work directory".into(),
        }));
    }
    Ok(copied)
}

pub(crate) fn slurm_cancel_job(cli: &ClusterCliConfig, slurm_job_id: &str) {
    let mut cmd = cli.scancel.command();
    cmd.arg(slurm_job_id);
    let _ = cmd.output();
}

/// Parses `kubectl get job <name> -o json` output into `(JobStatus, succeeded_tasks)`.
#[must_use]
pub(crate) fn parse_k8s_job_json(json_str: &str, total_tasks: usize) -> Option<(JobStatus, usize)> {
    let v: Value = serde_json::from_str(json_str).ok()?;
    let st = v.get("status")?;
    let active = st.get("active").and_then(Value::as_u64).unwrap_or(0);
    let succeeded = st.get("succeeded").and_then(Value::as_u64).unwrap_or(0) as usize;
    let failed = st.get("failed").and_then(Value::as_u64).unwrap_or(0);

    let mut cond_complete = false;
    let mut cond_failed = false;
    if let Some(conds) = st.get("conditions").and_then(Value::as_array) {
        for c in conds {
            let kind = c.get("type").and_then(Value::as_str).unwrap_or("");
            let val = c.get("status").and_then(Value::as_str).unwrap_or("");
            if val.eq_ignore_ascii_case("True") {
                if kind == "Complete" {
                    cond_complete = true;
                } else if kind == "Failed" {
                    cond_failed = true;
                }
            }
        }
    }

    let total = total_tasks.max(1);
    let status = if cond_failed {
        JobStatus::Failed(1)
    } else if cond_complete || (succeeded >= total && active == 0) {
        JobStatus::Completed
    } else if active > 0 || succeeded > 0 {
        JobStatus::Running
    } else if failed > 0 && active == 0 {
        JobStatus::Failed(1)
    } else {
        JobStatus::Queued
    };
    Some((status, succeeded.min(total)))
}

/// Maps `squeue -h -o "%T"` / `sacct -X -n -o State` state string to `JobStatus`.
#[must_use]
pub(crate) fn parse_slurm_state(raw_state: &str) -> Option<JobStatus> {
    let token = raw_state
        .split_whitespace()
        .next()?
        .trim()
        .trim_end_matches('+');
    let upper = token.to_ascii_uppercase();
    if upper.is_empty() {
        return None;
    }
    match upper.as_str() {
        "PENDING" | "PD" | "CONFIGURING" | "CF" => Some(JobStatus::Queued),
        "RUNNING" | "R" | "COMPLETING" | "CG" => Some(JobStatus::Running),
        "COMPLETED" | "CD" => Some(JobStatus::Completed),
        "CANCELLED" | "CA" | "CANCELLED+" => Some(JobStatus::Cancelled),
        "FAILED" | "F" | "TIMEOUT" | "TO" | "NODE_FAIL" | "NF" | "OUT_OF_MEMORY" | "OOM" => {
            Some(JobStatus::Failed(1))
        }
        _ => None,
    }
}

/// Spawns a non-blocking background thread polling `kubectl get job` + `kubectl logs`.
pub(crate) fn spawn_k8s_poller(
    cli: ClusterCliConfig,
    k8s_job_name: String,
    namespace: String,
    output_path: PathBuf,
    total_tasks: usize,
    stop_flag: Arc<AtomicBool>,
    tx: Sender<ClusterPollUpdate>,
) {
    let _ = thread::Builder::new()
        .name(format!("openqb-k8s-poll-{k8s_job_name}"))
        .spawn(move || {
            let mut log_follower: Option<std::process::Child> = None;
            let mut log_reader_handle: Option<thread::JoinHandle<()>> = None;
            while !stop_flag.load(Ordering::Relaxed) {
                let mut get_cmd = cli.kubectl.command();
                get_cmd
                    .arg("get")
                    .arg("job")
                    .arg(&k8s_job_name)
                    .arg("-n")
                    .arg(&namespace)
                    .arg("-o")
                    .arg("json");

                let mut terminal = false;
                let mut next_status = JobStatus::Running;
                let mut completed = 0usize;

                if let Ok(out) = get_cmd.output()
                    && out.status.success()
                {
                    let json_text = String::from_utf8_lossy(&out.stdout);
                    if let Some((st, succ)) = parse_k8s_job_json(&json_text, total_tasks) {
                        next_status = st;
                        completed = succ;
                        terminal = matches!(
                            st,
                            JobStatus::Completed | JobStatus::Failed(_) | JobStatus::Cancelled
                        );
                    }
                }

                // Stream container logs with `kubectl logs -f` into `output_path` from the start.
                if log_follower.is_none()
                    && matches!(
                        next_status,
                        JobStatus::Running | JobStatus::Completed | JobStatus::Failed(_)
                    )
                {
                    let mut fcmd = cli.kubectl.command();
                    fcmd.arg("logs")
                        .arg("-f")
                        .arg(format!("job/{k8s_job_name}"))
                        .arg("-n")
                        .arg(&namespace)
                        .stdout(std::process::Stdio::piped())
                        .stderr(std::process::Stdio::null());
                    if let Ok(mut child) = fcmd.spawn() {
                        if let Some(stdout) = child.stdout.take() {
                            let dest = output_path.clone();
                            log_reader_handle = Some(thread::spawn(move || {
                                use std::io::{BufRead, BufReader, Write};
                                if let Some(parent) = dest.parent() {
                                    let _ = fs::create_dir_all(parent);
                                }
                                if let Ok(mut out_f) = fs::OpenOptions::new()
                                    .create(true)
                                    .write(true)
                                    .truncate(true)
                                    .open(&dest)
                                {
                                    let reader = BufReader::new(stdout);
                                    for line in reader.lines().map_while(Result::ok) {
                                        let _ = writeln!(out_f, "{line}");
                                        let _ = out_f.flush();
                                    }
                                }
                            }));
                        }
                        log_follower = Some(child);
                    }
                }

                if terminal {
                    if let Some(mut f) = log_follower.take() {
                        let deadline = std::time::Instant::now() + Duration::from_secs(2);
                        loop {
                            match f.try_wait() {
                                Ok(Some(_)) => break,
                                Ok(None) if std::time::Instant::now() < deadline => {
                                    thread::sleep(Duration::from_millis(10));
                                }
                                _ => {
                                    let _ = f.kill();
                                    let _ = f.wait();
                                    break;
                                }
                            }
                        }
                    }
                    if let Some(h) = log_reader_handle.take() {
                        let _ = h.join();
                    }
                }

                let mut tail_lines: Option<Vec<String>> = None;
                let mut scf: Option<Vec<f64>> = None;
                if let Ok(local_txt) = fs::read_to_string(&output_path) {
                    let lines: Vec<String> = local_txt.lines().map(ToString::to_string).collect();
                    if !lines.is_empty() {
                        scf = Some(extract_scf_energies_from_lines(&lines));
                        let start = lines.len().saturating_sub(80);
                        tail_lines = Some(lines[start..].to_vec());
                    }
                }
                if tail_lines.is_none() {
                    let mut log_cmd = cli.kubectl.command();
                    log_cmd
                        .arg("logs")
                        .arg(format!("job/{k8s_job_name}"))
                        .arg("-n")
                        .arg(&namespace)
                        .arg("--tail=80");
                    if let Ok(lout) = log_cmd.output()
                        && lout.status.success()
                    {
                        let txt = String::from_utf8_lossy(&lout.stdout);
                        let lines: Vec<String> = txt.lines().map(ToString::to_string).collect();
                        if !lines.is_empty() {
                            scf = Some(extract_scf_energies_from_lines(&lines));
                            let start = lines.len().saturating_sub(80);
                            tail_lines = Some(lines[start..].to_vec());
                        }
                    }
                }

                let progress = (total_tasks > 1).then_some((completed, total_tasks));
                if tx
                    .send(ClusterPollUpdate {
                        status: next_status,
                        parallel_progress: progress,
                        log_lines: tail_lines,
                        append_info: None,
                        scf_energies: scf,
                        is_terminal: terminal,
                    })
                    .is_err()
                    || terminal
                {
                    if let Some(mut f) = log_follower.take() {
                        let _ = f.kill();
                    }
                    break;
                }

                thread::sleep(cli.poll_interval);
            }
        });
}

/// Spawns a non-blocking background thread polling `squeue` (and `sacct` once finished) plus local shared log files.
pub(crate) fn spawn_slurm_poller(
    cli: ClusterCliConfig,
    slurm_job_id: String,
    task_outputs: Vec<PathBuf>,
    stop_flag: Arc<AtomicBool>,
    tx: Sender<ClusterPollUpdate>,
) {
    let total_tasks = task_outputs.len().max(1);
    let _ = thread::Builder::new()
        .name(format!("openqb-slurm-poll-{slurm_job_id}"))
        .spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                let mut sq_cmd = cli.squeue.command();
                sq_cmd
                    .arg("-j")
                    .arg(&slurm_job_id)
                    .arg("-h")
                    .arg("-o")
                    .arg("%T");

                let mut next_status: Option<JobStatus> = None;
                let mut active_in_queue = false;
                let mut squeue_ok = false;
                if let Ok(out) = sq_cmd.output()
                    && out.status.success()
                {
                    squeue_ok = true;
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let states: Vec<JobStatus> =
                        stdout.lines().filter_map(parse_slurm_state).collect();
                    if !states.is_empty() {
                        active_in_queue = true;
                        if states.contains(&JobStatus::Running) {
                            next_status = Some(JobStatus::Running);
                        } else if states.contains(&JobStatus::Queued) {
                            next_status = Some(JobStatus::Queued);
                        } else {
                            next_status = states.into_iter().next();
                        }
                    }
                }

                if squeue_ok && !active_in_queue {
                    // Query sacct when job leaves squeue; if sacct unavailable, inspect local output logs.
                    let mut sa_cmd = cli.sacct.command();
                    sa_cmd
                        .arg("-j")
                        .arg(&slurm_job_id)
                        .arg("-n")
                        .arg("-X")
                        .arg("-o")
                        .arg("State");
                    if let Ok(out) = sa_cmd.output()
                        && out.status.success()
                    {
                        let stdout = String::from_utf8_lossy(&out.stdout);
                        if let Some(st) = stdout.lines().find_map(parse_slurm_state) {
                            next_status = Some(st);
                        }
                    }
                }

                // Check first task output file (or completed count across array outputs) on shared storage.
                let mut finished_outputs = 0usize;
                let mut tail_lines: Option<Vec<String>> = None;
                let mut scf: Option<Vec<f64>> = None;
                for path in &task_outputs {
                    if let Ok(txt) = fs::read_to_string(path) {
                        if txt.contains("Normal termination")
                            || txt.contains("ORCA TERMINATED NORMALLY")
                            || txt.contains("OpenQC-RS Finished")
                        {
                            finished_outputs += 1;
                        }
                        if tail_lines.is_none() && !txt.is_empty() {
                            let lines: Vec<String> = txt.lines().map(ToString::to_string).collect();
                            scf = Some(extract_scf_energies_from_lines(&lines));
                            let start = lines.len().saturating_sub(80);
                            tail_lines = Some(lines[start..].to_vec());
                        }
                    }
                }

                let resolved = if let Some(st) = next_status {
                    st
                } else if finished_outputs >= total_tasks {
                    JobStatus::Completed
                } else if active_in_queue || !squeue_ok {
                    JobStatus::Running
                } else {
                    // Left squeue cleanly without sacct failure -> mark Completed.
                    JobStatus::Completed
                };
                let terminal = matches!(
                    resolved,
                    JobStatus::Completed | JobStatus::Failed(_) | JobStatus::Cancelled
                );
                let progress =
                    (total_tasks > 1).then_some((finished_outputs.min(total_tasks), total_tasks));

                if tx
                    .send(ClusterPollUpdate {
                        status: resolved,
                        parallel_progress: progress,
                        log_lines: tail_lines,
                        append_info: None,
                        scf_energies: scf,
                        is_terminal: terminal,
                    })
                    .is_err()
                    || terminal
                {
                    break;
                }

                thread::sleep(cli.poll_interval);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_openqc_cluster_commands_match_cli_syntax() {
        let k8s_spec = K8sClusterSpec {
            job_stem: "glycine_irc".into(),
            engine_id: "openqc".into(),
            input_extension: "gjf".into(),
            output_extension: "log".into(),
            namespace: "default".into(),
            container_image: "".into(),
            pvc_claim: "openqc-pvc".into(),
            cpu_cores: 6,
            memory_gi: 16,
            gpu_count: 0,
            parallelism: 1,
            task_count: 1,
        };
        let yaml = build_kubernetes_job_yaml(&k8s_spec);
        assert!(yaml.contains("openqc run /work/glycine_irc.gjf --log /work/glycine_irc.log"));
        assert!(!yaml.contains("--input"));

        let slurm_spec = SlurmClusterSpec {
            job_stem: "glycine_irc".into(),
            engine_id: "openqc".into(),
            input_extension: "gjf".into(),
            output_extension: "log".into(),
            partition: "compute".into(),
            nodes: 1,
            tasks_per_node: 1,
            cpus_per_task: 6,
            memory_gi: 16,
            walltime: "01:00:00".into(),
            gpu_count: 0,
            parallelism: 1,
            task_count: 1,
        };
        let sbatch = build_slurm_sbatch_script(&slurm_spec);
        assert!(sbatch.contains("srun openqc run glycine_irc.gjf --log glycine_irc.log"));
        assert!(!sbatch.contains("--input"));
    }
}
