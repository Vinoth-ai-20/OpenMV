#![forbid(unsafe_code)]
//! Subprocess lifecycle supervisor (`JobManager`) for external computational engines,
//! featuring live `.log` tailing, JSON-RPC 2.0 live SCF/Opt event streaming (`OpenQC-RS`),
//! SCF energy extraction, and cross-platform process-tree cancellation.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use external_engine_adapter::PreparedCommand;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use tracing::info;

#[derive(Debug, Error)]
pub enum JobError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("job {0} not found")]
    NotFound(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JobStatus {
    Queued,
    Running,
    Completed,
    Failed(i32),
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct JobRecord {
    pub id: u64,
    pub name: String,
    pub engine_id: String,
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
    pub log_tail: Vec<String>,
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
    },
}

#[derive(Default)]
pub struct JobManager {
    next_id: u64,
    pub jobs: Vec<JobRecord>,
    active: HashMap<u64, ActiveKind>,
}

impl JobManager {
    #[must_use]
    pub fn new() -> Self {
        Self {
            next_id: 1,
            jobs: Vec::new(),
            active: HashMap::new(),
        }
    }

    pub fn has_running_jobs(&self) -> bool {
        !self.active.is_empty()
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

        let out_file = File::create(&cmd.stdout_log_path)?;
        let err_file = out_file.try_clone()?;

        let mut proc_cmd = Command::new(&cmd.executable);
        proc_cmd
            .args(&cmd.args)
            .current_dir(&cmd.work_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::from(out_file))
            .stderr(Stdio::from(err_file));
        for (k, v) in &cmd.env {
            proc_cmd.env(k, v);
        }

        let child = proc_cmd.spawn()?;
        let pid = child.id();
        let id = self.next_id;
        self.next_id += 1;

        let name = name.into();
        let engine_id = engine_id.into();
        info!(job_id = id, pid, engine = %engine_id, "Launched external calculation");

        self.jobs.push(JobRecord {
            id,
            name,
            engine_id,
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
            log_tail: Vec::new(),
        });
        self.active.insert(id, ActiveKind::Subprocess { child });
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

        let mut child = proc_cmd.spawn()?;
        let pid = child.id();
        let mut stdin = child.stdin.take();
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| std::io::Error::other("missing stdout pipe for openqc --rpc"))?;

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
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if let Some(ev) = parse_openqc_rpc_line(&line)
                    && tx.send(ev).is_err()
                {
                    break;
                }
            }
        });

        let name = name.into();
        info!(job_id = id, pid, engine = "openqc", "Launched OpenQC-RS JSON-RPC session");

        self.jobs.push(JobRecord {
            id,
            name,
            engine_id: "openqc".into(),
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
            log_tail: vec!["Submitted via OpenQC-RS JSON-RPC 2.0...".into()],
        });
        self.active.insert(
            id,
            ActiveKind::OpenQcRpc {
                rpc_job_id,
                child,
                stdin,
                rx,
                finalized_by_rpc: None,
            },
        );
        Ok(id)
    }

    /// Polls running processes without blocking and refreshes log tails + SCF energies.
    pub fn poll_updates(&mut self) {
        let mut finished: Vec<(u64, JobStatus)> = Vec::new();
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
                    ..
                } => {
                    while let Ok(ev) = rx.try_recv() {
                        if let Some(rec) = self.jobs.iter_mut().find(|j| j.id == id) {
                            match ev {
                                RpcStreamEvent::ScfCycle {
                                    step,
                                    energy_ha,
                                    delta_e,
                                    rms_dp,
                                } => {
                                    rec.scf_energies_ha.push(energy_ha);
                                    push_tail(
                                        &mut rec.log_tail,
                                        format!(
                                            "SCF Cycle {step:>3}: E = {energy_ha:18.12} Eh  dE={delta_e:10.3e}  RMS(dP)={rms_dp:9.2e}"
                                        ),
                                        80,
                                    );
                                }
                                RpcStreamEvent::OptStep {
                                    step,
                                    energy_ha,
                                    max_force,
                                    rms_force,
                                    converged,
                                } => {
                                    push_tail(
                                        &mut rec.log_tail,
                                        format!(
                                            "Opt Step {step:>3}: E = {energy_ha:16.10} Eh  MaxF={max_force:.6}  RMSF={rms_force:.6}  Conv={converged}"
                                        ),
                                        80,
                                    );
                                }
                                RpcStreamEvent::InfoLine(line) => {
                                    push_tail(&mut rec.log_tail, line, 80);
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
                    } else if let Ok(Some(status)) = child.try_wait() {
                        let st = if status.success() {
                            JobStatus::Completed
                        } else {
                            JobStatus::Failed(status.code().unwrap_or(-1))
                        };
                        finished.push((id, st));
                    }
                }
            }
        }

        for (id, st) in finished {
            if let Some(ActiveKind::OpenQcRpc { mut child, mut stdin, .. }) = self.active.remove(&id)
            {
                let _ = stdin.take();
                let _ = child.wait();
            } else {
                self.active.remove(&id);
            }
            if let Some(rec) = self.jobs.iter_mut().find(|j| j.id == id) {
                rec.status = st;
                rec.elapsed_secs = rec.started_at.elapsed().as_secs_f64();
            }
        }

        for rec in &mut self.jobs {
            if rec.status == JobStatus::Running {
                rec.elapsed_secs = rec.started_at.elapsed().as_secs_f64();
            }
            if rec.engine_id != "openqc" && (rec.status == JobStatus::Running || rec.log_tail.is_empty()) {
                refresh_log_tail(rec, 80);
            }
        }
    }

    /// Terminates a running job and its full child process tree so computational links are never orphaned.
    pub fn cancel_job(&mut self, id: u64) -> Result<(), JobError> {
        let Some(handle) = self.active.remove(&id) else {
            if self.jobs.iter().any(|j| j.id == id) {
                return Ok(());
            }
            return Err(JobError::NotFound(id));
        };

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
            }
        }

        if let Some(rec) = self.jobs.iter_mut().find(|j| j.id == id) {
            rec.status = JobStatus::Cancelled;
            rec.elapsed_secs = rec.started_at.elapsed().as_secs_f64();
            if rec.engine_id != "openqc" {
                refresh_log_tail(rec, 80);
            } else {
                push_tail(&mut rec.log_tail, "Cancelled via OpenQC-RS RPC.".into(), 80);
            }
        }
        Ok(())
    }
}

fn push_tail(tail: &mut Vec<String>, line: String, max_lines: usize) {
    tail.push(line);
    if tail.len() > max_lines {
        tail.remove(0);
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
                let backend = params.get("backend").and_then(Value::as_str).unwrap_or("CpuReference");
                let nbasis = params.get("nbasis").and_then(Value::as_u64).unwrap_or(0);
                Some(RpcStreamEvent::InfoLine(format!(
                    "OpenQC-RS started: backend={backend}, NBasis={nbasis}"
                )))
            }
            "event.scf_cycle" => Some(RpcStreamEvent::ScfCycle {
                step: params.get("step").and_then(Value::as_u64).unwrap_or(0),
                energy_ha: params.get("energy_ha").and_then(Value::as_f64).unwrap_or(0.0),
                delta_e: params.get("delta_e").and_then(Value::as_f64).unwrap_or(0.0),
                rms_dp: params.get("rms_dp").and_then(Value::as_f64).unwrap_or(0.0),
            }),
            "event.opt_step" => Some(RpcStreamEvent::OptStep {
                step: params.get("step").and_then(Value::as_u64).unwrap_or(0),
                energy_ha: params.get("energy_ha").and_then(Value::as_f64).unwrap_or(0.0),
                max_force: params.get("max_force").and_then(Value::as_f64).unwrap_or(0.0),
                rms_force: params.get("rms_force").and_then(Value::as_f64).unwrap_or(0.0),
                converged: params.get("converged").and_then(Value::as_bool).unwrap_or(false),
            }),
            "event.job_finished" => {
                let st_str = params.get("status").and_then(Value::as_str).unwrap_or("failed");
                let status = if st_str == "completed" {
                    JobStatus::Completed
                } else {
                    JobStatus::Failed(-1)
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
        if let Ok(mut tk) = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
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

fn refresh_log_tail(rec: &mut JobRecord, max_lines: usize) {
    let Ok(file) = File::open(&rec.output_path) else {
        return;
    };
    let reader = BufReader::new(file);
    let mut ring: Vec<String> = Vec::new();
    let mut energies: Vec<f64> = Vec::new();

    for line in reader.lines().map_while(Result::ok) {
        if let Some(idx) = line.find("SCF Done:") {
            if let Some((_, rhs)) = line[idx..].split_once('=')
                && let Some(val) = rhs.split_whitespace().next().and_then(|s| s.parse::<f64>().ok())
                {
                    energies.push(val);
                }
        } else if let Some(rhs) = line.trim().strip_prefix("FINAL SINGLE POINT ENERGY")
            && let Some(val) = rhs.split_whitespace().next().and_then(|s| s.parse::<f64>().ok()) {
                energies.push(val);
            }
        ring.push(line);
        if ring.len() > max_lines {
            ring.remove(0);
        }
    }
    rec.log_tail = ring;
    rec.scf_energies_ha = energies;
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
        std::env::temp_dir().join(format!("gvoss_job_test_{tag}_{nanos}"))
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
                "echo SCF Done:  E(RB3LYP) =  -76.4089535432     A.U. & echo Normal termination".into(),
            ],
            work_dir: dir.clone(),
            env: Vec::new(),
            stdout_log_path: log_path.clone(),
        };
        #[cfg(not(target_os = "windows"))]
        let cmd = PreparedCommand {
            executable: PathBuf::from("sh"),
            args: vec![
                "-c".into(),
                "echo 'SCF Done:  E(RB3LYP) =  -76.4089535432     A.U.'; echo 'Normal termination'".into(),
            ],
            work_dir: dir.clone(),
            env: Vec::new(),
            stdout_log_path: log_path.clone(),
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
        assert!(rec.log_tail.iter().any(|l| l.contains("Normal termination")));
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
            env: Vec::new(),
            stdout_log_path: log_path,
        };
        #[cfg(not(target_os = "windows"))]
        let cmd = PreparedCommand {
            executable: PathBuf::from("sleep"),
            args: vec!["15".into()],
            work_dir: dir.clone(),
            env: Vec::new(),
            stdout_log_path: log_path,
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
}
