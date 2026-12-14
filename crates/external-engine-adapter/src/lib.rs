#![forbid(unsafe_code)]
//! Engine-agnostic external computational chemistry adapter (`ComputationalEngine`),
//! reference Gaussian 16 + `formchk`/`cubegen` utilities, and ORCA reference adapter.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use gaussian_io::{
    DispersionModel, ExcitedStateKind, GaussianJobSpec, JobTypeSpec, MethodFamily, OptTarget,
    SolvationModel,
};
use molecule_model::MoleculeGroup;
use preferences::ExternalEnginePreferences;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AdapterError {
    #[error("engine executable '{0}' is not configured in Preferences -> External Engines")]
    NotConfigured(&'static str),
    #[error("configured executable does not exist on disk: {0}")]
    MissingExecutable(PathBuf),
    #[error("active molecule group has no active geometry frame")]
    EmptyGeometry,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("external utility '{tool}' exited with code {code:?}: {stderr}")]
    UtilityFailed {
        tool: &'static str,
        code: Option<i32>,
        stderr: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EngineStatus {
    Available { executable: PathBuf },
    NotConfigured,
    MissingExecutable(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneratedInput {
    pub filename: String,
    pub contents: String,
    pub output_extension: String,
    pub checkpoint_filename: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreparedCommand {
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub work_dir: PathBuf,
    pub env: Vec<(String, String)>,
    #[serde(default)]
    pub env_prepend_paths: Vec<(String, PathBuf)>,
    #[serde(default)]
    pub stdin_input_path: Option<PathBuf>,
    pub stdout_log_path: PathBuf,
    #[serde(default = "default_true")]
    pub capture_stdout_to_log: bool,
}

fn default_true() -> bool {
    true
}

impl Default for PreparedCommand {
    fn default() -> Self {
        Self {
            executable: PathBuf::new(),
            args: Vec::new(),
            work_dir: PathBuf::new(),
            env: Vec::new(),
            env_prepend_paths: Vec::new(),
            stdin_input_path: None,
            stdout_log_path: PathBuf::new(),
            capture_stdout_to_log: true,
        }
    }
}

fn hidden_command(program: &Path) -> Command {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new(program);
        cmd.creation_flags(0x0800_0000);
        cmd
    }
    #[cfg(not(target_os = "windows"))]
    {
        Command::new(program)
    }
}

fn file_stem_lower(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

/// Resolves an OpenQC CLI/RPC executable (`openqc` / `openqc.exe`), automatically upgrading GUI
/// selections (`openqc-gui` / `openqc-gui.exe`) to sibling CLI binaries or discovered `openqc`.
#[must_use]
pub fn resolve_openqc_cli_executable(raw: Option<&str>) -> Option<PathBuf> {
    let s = raw.map(str::trim).filter(|s| !s.is_empty())?;
    let p = PathBuf::from(s);
    if !p.exists() {
        return None;
    }
    let stem = file_stem_lower(&p);
    if stem == "openqc-gui" || stem.starts_with("openqc-gui") {
        let cli_name = if cfg!(windows) {
            "openqc.exe"
        } else {
            "openqc"
        };
        if let Some(sibling) = p.parent().map(|d| d.join(cli_name))
            && sibling.is_file()
        {
            return Some(sibling);
        }
        return discover_openqc_executable();
    }
    Some(p)
}

/// Resolves a Gaussian CLI executable, upgrading Windows GUI wrappers (`g09w.exe` / `g16w.exe`)
/// to their headless companion CLI binary (`g09.exe` / `g16.exe`) in the same folder when present.
#[must_use]
pub fn resolve_gaussian_cli_executable(raw: Option<&str>) -> Option<PathBuf> {
    let s = raw.map(str::trim).filter(|s| !s.is_empty())?;
    let p = PathBuf::from(s);
    if !p.exists() {
        return None;
    }
    let stem = file_stem_lower(&p);
    let sibling_cli = match stem.as_str() {
        "g09w" => Some(if cfg!(windows) { "g09.exe" } else { "g09" }),
        "g16w" => Some(if cfg!(windows) { "g16.exe" } else { "g16" }),
        _ => None,
    };
    if let Some(cli_name) = sibling_cli
        && let Some(sib) = p.parent().map(|d| d.join(cli_name))
        && sib.is_file()
    {
        return Some(sib);
    }
    Some(p)
}

fn rel_or_full(work_dir: &Path, path: &Path) -> String {
    if let Ok(rel) = path.strip_prefix(work_dir)
        && !rel.as_os_str().is_empty()
    {
        return rel.to_string_lossy().into_owned();
    }
    path.to_string_lossy().into_owned()
}

fn push_runtime_lib_paths(prepend: &mut Vec<(String, PathBuf)>, dir: &Path) {
    prepend.push(("PATH".into(), dir.to_path_buf()));
    #[cfg(target_os = "linux")]
    prepend.push(("LD_LIBRARY_PATH".into(), dir.to_path_buf()));
    #[cfg(target_os = "macos")]
    prepend.push(("DYLD_LIBRARY_PATH".into(), dir.to_path_buf()));
}

pub trait ComputationalEngine: Send + Sync {
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn probe_installation(&self, cfg: &ExternalEnginePreferences) -> EngineStatus;
    fn generate_input(
        &self,
        spec: &GaussianJobSpec,
        group: &MoleculeGroup,
        stem: &str,
    ) -> Result<GeneratedInput, AdapterError>;
    fn prepare_command(
        &self,
        cfg: &ExternalEnginePreferences,
        work_dir: &Path,
        input_path: &Path,
        output_log: &Path,
    ) -> Result<PreparedCommand, AdapterError>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct GaussianEngine;

impl ComputationalEngine for GaussianEngine {
    fn id(&self) -> &'static str {
        "gaussian16"
    }

    fn display_name(&self) -> &'static str {
        "Gaussian (g16 / g09)"
    }

    fn probe_installation(&self, cfg: &ExternalEnginePreferences) -> EngineStatus {
        probe_opt_resolved(
            cfg.gaussian_executable.as_deref(),
            resolve_gaussian_cli_executable,
        )
    }

    fn generate_input(
        &self,
        spec: &GaussianJobSpec,
        group: &MoleculeGroup,
        stem: &str,
    ) -> Result<GeneratedInput, AdapterError> {
        if group.active().is_none() {
            return Err(AdapterError::EmptyGeometry);
        }
        let mut s = spec.clone();
        let chk_name = s
            .link0
            .chk
            .clone()
            .filter(|c| !c.trim().is_empty())
            .unwrap_or_else(|| format!("{stem}.chk"));
        s.link0.chk = Some(chk_name.clone());
        Ok(GeneratedInput {
            filename: format!("{stem}.gjf"),
            contents: s.render_gjf(group),
            output_extension: "log".into(),
            checkpoint_filename: Some(chk_name),
        })
    }

    fn prepare_command(
        &self,
        cfg: &ExternalEnginePreferences,
        work_dir: &Path,
        input_path: &Path,
        output_log: &Path,
    ) -> Result<PreparedCommand, AdapterError> {
        let exe = resolve_gaussian_cli_executable(cfg.gaussian_executable.as_deref()).ok_or_else(
            || match cfg
                .gaussian_executable
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(raw) => AdapterError::MissingExecutable(PathBuf::from(raw)),
                None => AdapterError::NotConfigured("Gaussian (g16 / g09)"),
            },
        )?;
        let mut env = Vec::new();
        let mut env_prepend_paths = Vec::new();

        let exedir = cfg
            .gauss_exedir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                exe.parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(Path::to_path_buf)
            });
        if let Some(dir) = exedir {
            env.push(("GAUSS_EXEDIR".into(), dir.to_string_lossy().into_owned()));
            push_runtime_lib_paths(&mut env_prepend_paths, &dir);
        }

        let scratch_dir = cfg
            .scratch_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                std::env::var("GAUSS_SCRDIR")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_else(|| work_dir.to_string_lossy().into_owned());
        env.push(("GAUSS_SCRDIR".into(), scratch_dir));

        Ok(PreparedCommand {
            executable: exe,
            args: vec![
                rel_or_full(work_dir, input_path),
                rel_or_full(work_dir, output_log),
            ],
            work_dir: work_dir.to_path_buf(),
            env,
            env_prepend_paths,
            stdin_input_path: None,
            stdout_log_path: output_log.to_path_buf(),
            // Gaussian writes directly to `args[1]`; capturing stdout onto the same file fails on Windows sharing locks.
            capture_stdout_to_log: false,
        })
    }
}

/// Second reference adapter validating engine-agnostic calculation setup & job supervision.
#[derive(Debug, Default, Clone, Copy)]
pub struct OrcaEngine;

/// Open-source pure-Rust Gaussian-compatible quantum chemistry engine (`openqc` / OpenQC-RS).
#[derive(Debug, Default, Clone, Copy)]
pub struct OpenQcEngine;

impl ComputationalEngine for OpenQcEngine {
    fn id(&self) -> &'static str {
        "openqc"
    }

    fn display_name(&self) -> &'static str {
        "OpenQC-RS (openqc)"
    }

    fn probe_installation(&self, cfg: &ExternalEnginePreferences) -> EngineStatus {
        probe_opt_resolved(
            cfg.openqc_executable.as_deref(),
            resolve_openqc_cli_executable,
        )
    }

    fn generate_input(
        &self,
        spec: &GaussianJobSpec,
        group: &MoleculeGroup,
        stem: &str,
    ) -> Result<GeneratedInput, AdapterError> {
        if group.active().is_none() {
            return Err(AdapterError::EmptyGeometry);
        }
        let mut s = spec.clone();
        // OpenQC-RS natively writes `<stem>.fchk` and `<stem>.ochk` via CLI/RPC flags
        // and rejects unsupported Link 0 directives such as `%nproclinda` / `%kjob`.
        s.link0.nproclinda = None;
        s.link0.kjob = None;
        s.link0.chk = None;
        Ok(GeneratedInput {
            filename: format!("{stem}.gjf"),
            contents: s.render_gjf(group),
            output_extension: "log".into(),
            checkpoint_filename: Some(format!("{stem}.ochk")),
        })
    }

    fn prepare_command(
        &self,
        cfg: &ExternalEnginePreferences,
        work_dir: &Path,
        input_path: &Path,
        output_log: &Path,
    ) -> Result<PreparedCommand, AdapterError> {
        let exe = resolve_openqc_cli_executable(cfg.openqc_executable.as_deref()).ok_or_else(
            || match cfg
                .openqc_executable
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(raw) => AdapterError::MissingExecutable(PathBuf::from(raw)),
                None => AdapterError::NotConfigured("OpenQC-RS (openqc)"),
            },
        )?;
        let stem = input_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("openqc_job");
        let fchk_path = work_dir.join(format!("{stem}.fchk"));
        let ochk_path = work_dir.join(format!("{stem}.ochk"));
        let backend = cfg
            .openqc_backend
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("auto");

        let mut env_prepend_paths = Vec::new();
        if let Some(parent) = exe.parent().filter(|p| !p.as_os_str().is_empty()) {
            push_runtime_lib_paths(&mut env_prepend_paths, parent);
        }

        Ok(PreparedCommand {
            executable: exe,
            args: vec![
                "run".into(),
                input_path.to_string_lossy().into_owned(),
                "--backend".into(),
                backend.to_string(),
                "--log".into(),
                output_log.to_string_lossy().into_owned(),
                "--fchk".into(),
                fchk_path.to_string_lossy().into_owned(),
                "--ochk".into(),
                ochk_path.to_string_lossy().into_owned(),
            ],
            work_dir: work_dir.to_path_buf(),
            env: Vec::new(),
            env_prepend_paths,
            stdin_input_path: None,
            stdout_log_path: output_log.to_path_buf(),
            capture_stdout_to_log: true,
        })
    }
}

impl ComputationalEngine for OrcaEngine {
    fn id(&self) -> &'static str {
        "orca"
    }

    fn display_name(&self) -> &'static str {
        "ORCA (5 / 6)"
    }

    fn probe_installation(&self, cfg: &ExternalEnginePreferences) -> EngineStatus {
        probe_opt_path(cfg.orca_executable.as_deref())
    }

    fn generate_input(
        &self,
        spec: &GaussianJobSpec,
        group: &MoleculeGroup,
        stem: &str,
    ) -> Result<GeneratedInput, AdapterError> {
        let mol = group.active().ok_or(AdapterError::EmptyGeometry)?;
        let mut keywords: Vec<String> = Vec::new();

        let method = match spec.method.family {
            MethodFamily::Hf => "HF".into(),
            MethodFamily::Mp2 => "MP2".into(),
            MethodFamily::CcsdT => "CCSD(T)".into(),
            MethodFamily::SemiEmpirical => "XTB2".into(),
            MethodFamily::Mechanics => "UFF".into(),
            MethodFamily::Dft => {
                if spec.method.functional.is_empty() {
                    "B3LYP".into()
                } else {
                    spec.method.functional.clone()
                }
            }
        };
        keywords.push(method);

        if !matches!(
            spec.method.family,
            MethodFamily::SemiEmpirical | MethodFamily::Mechanics
        ) && !spec.method.basis_set.trim().is_empty()
        {
            // Map Gaussian-style `6-31G(d)` / `Def2TZVP` into ORCA-compatible naming.
            let basis = match spec.method.basis_set.as_str() {
                "Def2TZVP" => "def2-TZVP",
                "Def2SVP" => "def2-SVP",
                other => other,
            };
            keywords.push(basis.into());
        }

        match spec.method.dispersion {
            DispersionModel::None => {}
            DispersionModel::Gd3 => keywords.push("D3".into()),
            DispersionModel::Gd3Bj => keywords.push("D3BJ".into()),
        }

        match &spec.job_type {
            JobTypeSpec::Energy => {}
            JobTypeSpec::Optimization { target, tight, .. } => {
                match target {
                    OptTarget::Minimum => keywords.push("Opt".into()),
                    OptTarget::TsBerny | OptTarget::Qst2 | OptTarget::Qst3 => {
                        keywords.push("OptTS".into())
                    }
                }
                if *tight {
                    keywords.push("TightOpt".into());
                }
            }
            JobTypeSpec::Frequency { opt_first, .. } => {
                if *opt_first {
                    keywords.push("Opt".into());
                }
                keywords.push("Freq".into());
            }
            JobTypeSpec::Nmr { .. } => keywords.push("NMR".into()),
            JobTypeSpec::Force => keywords.push("EnGrad".into()),
            JobTypeSpec::Irc { .. } => keywords.push("IRC".into()),
            JobTypeSpec::Scan { .. }
            | JobTypeSpec::Stability { .. }
            | JobTypeSpec::Bomd
            | JobTypeSpec::Admp => {}
        }

        if spec.solvation.model != SolvationModel::None {
            let solv = if spec.solvation.solvent.trim().is_empty() {
                "Water"
            } else {
                spec.solvation.solvent.trim()
            };
            let mdl = match spec.solvation.model {
                SolvationModel::Smd => "SMD",
                _ => "CPCM",
            };
            keywords.push(format!("{mdl}({solv})"));
        }

        let mut out = String::new();
        let _ = writeln!(out, "# ORCA input generated by OpenQB");
        let _ = writeln!(out, "! {}", keywords.join(" "));
        let nproc = spec.link0.nprocshared.unwrap_or(1).max(1);
        if nproc > 1 {
            let _ = writeln!(out, "%pal nprocs {nproc} end");
        }
        if let Some(mem_mb) = spec.link0.mem.as_deref().and_then(parse_mem_to_mb) {
            let per_core = (mem_mb / u64::from(nproc)).max(256);
            let _ = writeln!(out, "%maxcore {per_core}");
        }
        if let ExcitedStateKind::TdDft { nstates } | ExcitedStateKind::Cis { nstates } =
            spec.method.excited_state
        {
            let _ = writeln!(out, "%tddft\n  nroots {nstates}\nend");
        }
        let _ = writeln!(out, "* xyz {} {}", mol.charge, mol.multiplicity);
        for atom in &mol.atoms {
            if !atom.kind.is_virtual() {
                let _ = writeln!(
                    out,
                    "  {:<4} {:14.8} {:14.8} {:14.8}",
                    atom.kind.symbol(),
                    atom.position[0],
                    atom.position[1],
                    atom.position[2]
                );
            }
        }
        let _ = writeln!(out, "*");

        Ok(GeneratedInput {
            filename: format!("{stem}.inp"),
            contents: out,
            output_extension: "out".into(),
            checkpoint_filename: Some(format!("{stem}.gbw")),
        })
    }

    fn prepare_command(
        &self,
        cfg: &ExternalEnginePreferences,
        work_dir: &Path,
        input_path: &Path,
        output_log: &Path,
    ) -> Result<PreparedCommand, AdapterError> {
        let exe = resolve_configured_exe(cfg.orca_executable.as_deref(), "ORCA")?;
        let mut env_prepend_paths = Vec::new();
        if let Some(parent) = exe.parent().filter(|p| !p.as_os_str().is_empty()) {
            // Ensure sibling ORCA sub-binaries (`orca_scf`, `orca_gtoint`) & MPI libraries resolve cleanly.
            push_runtime_lib_paths(&mut env_prepend_paths, parent);
        }
        Ok(PreparedCommand {
            executable: exe,
            args: vec![rel_or_full(work_dir, input_path)],
            work_dir: work_dir.to_path_buf(),
            env: Vec::new(),
            env_prepend_paths,
            stdin_input_path: None,
            stdout_log_path: output_log.to_path_buf(),
            capture_stdout_to_log: true,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CubegenKind {
    MoIndex(usize),
    MoHomo,
    MoLumo,
    DensityScf,
    PotentialScf,
    SpinScf,
}

impl CubegenKind {
    #[must_use]
    pub fn cli_arg(&self) -> String {
        match self {
            Self::MoIndex(n) => format!("MO={n}"),
            Self::MoHomo => "MO=HOMO".into(),
            Self::MoLumo => "MO=LUMO".into(),
            Self::DensityScf => "Density=SCF".into(),
            Self::PotentialScf => "Potential=SCF".into(),
            Self::SpinScf => "Spin=SCF".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CubegenQuality {
    Coarse,
    Medium,
    Fine,
}

impl CubegenQuality {
    #[must_use]
    pub fn cli_npts(self) -> &'static str {
        match self {
            Self::Coarse => "-2",
            Self::Medium => "-3",
            Self::Fine => "-4",
        }
    }
}

#[must_use]
pub fn build_formchk_args(chk_path: &Path, fchk_path: &Path) -> Vec<String> {
    vec![
        "-3".into(),
        chk_path.to_string_lossy().into_owned(),
        fchk_path.to_string_lossy().into_owned(),
    ]
}

#[must_use]
pub fn build_cubegen_args(
    nproc: u32,
    kind: &CubegenKind,
    fchk_path: &Path,
    cube_path: &Path,
    quality: CubegenQuality,
) -> Vec<String> {
    vec![
        nproc.max(1).to_string(),
        kind.cli_arg(),
        fchk_path.to_string_lossy().into_owned(),
        cube_path.to_string_lossy().into_owned(),
        quality.cli_npts().into(),
        "h".into(),
    ]
}

/// Runs external Gaussian `formchk` to convert `.chk` -> `.fchk` cleanly without parsing proprietary binary `.chk`.
pub fn run_formchk(
    cfg: &ExternalEnginePreferences,
    chk_path: &Path,
    fchk_path: &Path,
) -> Result<(), AdapterError> {
    let exe = resolve_configured_exe(cfg.formchk_executable.as_deref(), "Gaussian formchk")?;
    let output = hidden_command(&exe)
        .args(build_formchk_args(chk_path, fchk_path))
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(AdapterError::UtilityFailed {
            tool: "formchk",
            code: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

/// Runs external Gaussian `cubegen` on `.fchk` to generate an MO, Density, Potential, or Spin `.cub` file.
pub fn run_cubegen(
    cfg: &ExternalEnginePreferences,
    nproc: u32,
    kind: &CubegenKind,
    fchk_path: &Path,
    cube_path: &Path,
    quality: CubegenQuality,
) -> Result<(), AdapterError> {
    let exe = resolve_configured_exe(cfg.cubegen_executable.as_deref(), "Gaussian cubegen")?;
    let output = hidden_command(&exe)
        .args(build_cubegen_args(
            nproc, kind, fchk_path, cube_path, quality,
        ))
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(AdapterError::UtilityFailed {
            tool: "cubegen",
            code: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

/// Summary of automatically discovered quantum chemistry executables and directories.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EngineDiscoveryReport {
    pub gaussian: Option<PathBuf>,
    pub formchk: Option<PathBuf>,
    pub cubegen: Option<PathBuf>,
    pub orca: Option<PathBuf>,
    pub openqc: Option<PathBuf>,
    pub gauss_exedir: Option<PathBuf>,
}

impl EngineDiscoveryReport {
    #[must_use]
    pub fn discovered_count(&self) -> usize {
        [
            self.gaussian.is_some(),
            self.orca.is_some(),
            self.openqc.is_some(),
        ]
        .into_iter()
        .filter(|&v| v)
        .count()
    }
}

fn parse_mem_to_mb(raw: &str) -> Option<u64> {
    let s = raw.trim().to_ascii_uppercase();
    if s.is_empty() {
        return None;
    }
    let split = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let num: u64 = s[..split].parse().ok()?;
    let unit = s[split..].trim();
    match unit {
        "" | "MW" => Some(num * 8), // Gaussian default words (~8 bytes/word -> 8 MB per MW)
        "MB" | "M" => Some(num),
        "GB" | "G" => Some(num * 1024),
        "GW" => Some(num * 8192),
        "KB" | "K" => Some((num / 1024).max(1)),
        _ => None,
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

fn path_env_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default()
}

fn push_if_exists_dir(out: &mut Vec<PathBuf>, candidate: PathBuf) {
    if candidate.is_dir() && !out.contains(&candidate) {
        out.push(candidate);
    }
}

fn collect_prefixed_subdirs(parent: &Path, prefixes_lower: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir()
            && let Some(name) = p.file_name().and_then(|s| s.to_str())
        {
            let lower = name.to_ascii_lowercase();
            if prefixes_lower.iter().any(|pfx| lower.starts_with(pfx)) && !out.contains(&p) {
                out.push(p);
            }
        }
    }
}

fn find_first_in_dirs(dirs: &[PathBuf], names: &[&str]) -> Option<PathBuf> {
    for dir in dirs {
        for name in names {
            let cand = dir.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn gaussian_candidate_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(p) = std::env::var_os("GAUSS_EXEDIR") {
        for entry in std::env::split_paths(&p) {
            push_if_exists_dir(&mut dirs, entry);
        }
    }
    for (root_env, sub) in [
        ("g16root", "g16"),
        ("g09root", "g09"),
        ("GAUSS_ROOT", "g16"),
    ] {
        if let Some(root) = std::env::var_os(root_env) {
            let r = PathBuf::from(root);
            push_if_exists_dir(&mut dirs, r.join(sub));
            push_if_exists_dir(&mut dirs, r);
        }
    }
    dirs.extend(path_env_dirs());
    dirs
}

/// Discovers an external Gaussian executable (`g16`, `g09`, or Windows `g16w`/`g09w`)
/// you already have via `GAUSS_EXEDIR`, `g16root`/`g09root`, `GAUSS_ROOT`, and `PATH` (not included).
#[must_use]
pub fn discover_gaussian_executable() -> Option<PathBuf> {
    let dirs = gaussian_candidate_dirs();
    #[cfg(target_os = "windows")]
    let names = ["g16.exe", "g09.exe", "g16w.exe", "g09w.exe"];
    #[cfg(not(target_os = "windows"))]
    let names = ["g16", "g09"];
    find_first_in_dirs(&dirs, &names)
}

/// Discovers Gaussian `formchk` across `GAUSS_EXEDIR`, `PATH`, and standard Gaussian folders.
#[must_use]
pub fn discover_formchk_executable() -> Option<PathBuf> {
    let dirs = gaussian_candidate_dirs();
    let bin = if cfg!(windows) {
        "formchk.exe"
    } else {
        "formchk"
    };
    find_first_in_dirs(&dirs, &[bin])
}

/// Discovers Gaussian `cubegen` across `GAUSS_EXEDIR`, `PATH`, and standard Gaussian folders.
#[must_use]
pub fn discover_cubegen_executable() -> Option<PathBuf> {
    let dirs = gaussian_candidate_dirs();
    let bin = if cfg!(windows) {
        "cubegen.exe"
    } else {
        "cubegen"
    };
    find_first_in_dirs(&dirs, &[bin])
}

fn is_valid_orca_qm_executable(candidate: &Path) -> bool {
    if !candidate.is_file() {
        return false;
    }
    // Guard against GNOME desktop screen-reader `/usr/bin/orca` on Linux/Unix by verifying
    // sibling quantum chemistry helpers (`orca_scf` / `orca_gtoint`) exist alongside `orca`.
    let Some(dir) = candidate.parent() else {
        return false;
    };
    let scf = if cfg!(windows) {
        "orca_scf.exe"
    } else {
        "orca_scf"
    };
    let gto = if cfg!(windows) {
        "orca_gtoint.exe"
    } else {
        "orca_gtoint"
    };
    if dir.join(scf).is_file() || dir.join(gto).is_file() {
        return true;
    }
    // On Windows there is no GNOME screen-reader conflict, allow standalone/mock wrappers in ORCA folders.
    #[cfg(target_os = "windows")]
    {
        true
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Discovers installed ORCA quantum chemistry binaries (`orca` / `orca.exe`) across
/// `ORCA_BIN`, `ORCA_DIR`, `ORCA_HOME`, `ORCA_ROOT`, standard install folders, and `PATH`.
#[must_use]
pub fn discover_orca_executable() -> Option<PathBuf> {
    if let Some(env_p) = std::env::var_os("ORCA_BIN") {
        let p = PathBuf::from(env_p);
        if p.is_file() {
            return Some(p);
        }
    }
    let bin = if cfg!(windows) { "orca.exe" } else { "orca" };
    let mut dirs = Vec::new();
    for env_key in ["ORCA_DIR", "ORCA_HOME", "ORCA_ROOT"] {
        if let Some(v) = std::env::var_os(env_key) {
            push_if_exists_dir(&mut dirs, PathBuf::from(v));
        }
    }
    #[cfg(target_os = "windows")]
    {
        for root in [
            PathBuf::from(r"C:\"),
            PathBuf::from(r"D:\"),
            PathBuf::from(r"C:\Program Files"),
        ] {
            collect_prefixed_subdirs(&root, &["orca"], &mut dirs);
        }
        if let Some(home) = home_dir() {
            collect_prefixed_subdirs(&home, &["orca"], &mut dirs);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        for root in ["/opt", "/usr/local", "/Applications"] {
            collect_prefixed_subdirs(Path::new(root), &["orca"], &mut dirs);
        }
        if let Some(home) = home_dir() {
            collect_prefixed_subdirs(&home, &["orca"], &mut dirs);
            collect_prefixed_subdirs(&home.join("Programs"), &["orca"], &mut dirs);
        }
    }
    dirs.extend(path_env_dirs());

    for dir in dirs {
        let cand = dir.join(bin);
        if is_valid_orca_qm_executable(&cand) {
            return Some(cand);
        }
    }
    None
}

/// Search `OPENQC_BIN`, sibling executable/cargo directories, and `PATH` for `openqc` (`openqc.exe` on Windows).
#[must_use]
pub fn discover_openqc_executable() -> Option<PathBuf> {
    let bin_name = if cfg!(windows) {
        "openqc.exe"
    } else {
        "openqc"
    };
    if let Some(env_p) = std::env::var_os("OPENQC_BIN") {
        let p = PathBuf::from(env_p);
        if p.is_file() {
            return Some(p);
        }
    }
    let mut dirs = Vec::new();
    if let Ok(cur_exe) = std::env::current_exe()
        && let Some(dir) = cur_exe.parent()
    {
        push_if_exists_dir(&mut dirs, dir.to_path_buf());
    }
    if let Some(home) = home_dir() {
        push_if_exists_dir(&mut dirs, home.join(".cargo").join("bin"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        push_if_exists_dir(&mut dirs, cwd.join("../OpenQC/target/release"));
    }
    dirs.extend(path_env_dirs());
    find_first_in_dirs(&dirs, &[bin_name])
}

fn fill_if_missing(slot: &mut Option<String>, discovered: Option<PathBuf>) -> Option<PathBuf> {
    let currently_valid = slot
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_some_and(|s| Path::new(s).exists());
    if currently_valid {
        return slot.as_deref().map(PathBuf::from);
    }
    if let Some(p) = discovered {
        *slot = Some(p.to_string_lossy().into_owned());
        return Some(p);
    }
    None
}

/// Auto-detects installed Gaussian, ORCA, OpenQC-RS, `formchk`, and `cubegen` executables into
/// `cfg` for any unconfigured or stale slots, upgrading GUI wrappers (`openqc-gui`, `g09w`, `g16w`)
/// to their companion headless CLI executables when available.
pub fn auto_detect_engines(cfg: &mut ExternalEnginePreferences) -> EngineDiscoveryReport {
    if let Some(upgraded) = resolve_gaussian_cli_executable(cfg.gaussian_executable.as_deref()) {
        cfg.gaussian_executable = Some(upgraded.to_string_lossy().into_owned());
    }
    if let Some(upgraded) = resolve_openqc_cli_executable(cfg.openqc_executable.as_deref()) {
        cfg.openqc_executable = Some(upgraded.to_string_lossy().into_owned());
    } else if cfg
        .openqc_executable
        .as_deref()
        .is_some_and(|s| s.to_ascii_lowercase().contains("openqc-gui"))
    {
        cfg.openqc_executable = None;
    }

    let gaussian = fill_if_missing(&mut cfg.gaussian_executable, discover_gaussian_executable());
    let orca = fill_if_missing(&mut cfg.orca_executable, discover_orca_executable());
    let openqc = fill_if_missing(&mut cfg.openqc_executable, discover_openqc_executable());

    let inferred_gauss_dir = gaussian
        .as_ref()
        .and_then(|p| p.parent())
        .map(Path::to_path_buf)
        .or_else(|| {
            std::env::var_os("GAUSS_EXEDIR")
                .and_then(|v| std::env::split_paths(&v).find(|d| d.is_dir()))
        });
    let gauss_exedir = fill_if_missing(&mut cfg.gauss_exedir, inferred_gauss_dir);

    let bin_fc = if cfg!(windows) {
        "formchk.exe"
    } else {
        "formchk"
    };
    let bin_cg = if cfg!(windows) {
        "cubegen.exe"
    } else {
        "cubegen"
    };
    let fc_cand = gauss_exedir
        .as_ref()
        .map(|d| d.join(bin_fc))
        .filter(|p| p.is_file())
        .or_else(discover_formchk_executable);
    let cg_cand = gauss_exedir
        .as_ref()
        .map(|d| d.join(bin_cg))
        .filter(|p| p.is_file())
        .or_else(discover_cubegen_executable);

    let formchk = fill_if_missing(&mut cfg.formchk_executable, fc_cand);
    let cubegen = fill_if_missing(&mut cfg.cubegen_executable, cg_cand);

    EngineDiscoveryReport {
        gaussian,
        formchk,
        cubegen,
        orca,
        openqc,
        gauss_exedir,
    }
}

/// Probe `openqc capabilities --json` hardware backend summaries (CPU / CUDA / Vulkan) cleanly.
pub fn run_openqc_capabilities(
    cfg: &ExternalEnginePreferences,
) -> Result<Vec<String>, AdapterError> {
    let exe =
        resolve_openqc_cli_executable(cfg.openqc_executable.as_deref()).ok_or_else(|| match cfg
            .openqc_executable
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => AdapterError::MissingExecutable(PathBuf::from(raw)),
            None => AdapterError::NotConfigured("OpenQC-RS (openqc)"),
        })?;
    let output = hidden_command(&exe)
        .args(["capabilities", "--json"])
        .output()?;
    if output.status.success() {
        if let Ok(json) = serde_json::from_slice::<serde_json::Value>(&output.stdout)
            && let Some(arr) = json.get("available_backends").and_then(|v| v.as_array())
        {
            let mut lines = Vec::with_capacity(arr.len());
            for entry in arr {
                let kind = entry
                    .get("backend")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown");
                let dev = entry
                    .get("device_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown");
                let fp64 = entry
                    .get("supports_fp64")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                lines.push(format!("{kind}: {dev} (FP64={fp64})"));
            }
            return Ok(lines);
        }
        let lines = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect();
        Ok(lines)
    } else {
        Err(AdapterError::UtilityFailed {
            tool: "openqc capabilities",
            code: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

/// Build CLI arguments for `openqc cube --ochk ... --kind ... --out ... --grid ...`.
pub fn build_openqc_cube_args(
    kind: &CubegenKind,
    ochk_path: &Path,
    cube_path: &Path,
    quality: CubegenQuality,
) -> Result<Vec<String>, AdapterError> {
    let kind_arg = match kind {
        CubegenKind::MoIndex(n) => format!("mo={n}"),
        CubegenKind::MoHomo => "homo".into(),
        CubegenKind::MoLumo => "lumo".into(),
        CubegenKind::DensityScf => "density".into(),
        CubegenKind::SpinScf => "spin".into(),
        CubegenKind::PotentialScf => {
            return Err(AdapterError::UtilityFailed {
                tool: "openqc cube",
                code: None,
                stderr: "electrostatic potential (.cub) is not yet supported by OpenQC-RS; use density, spin, homo, lumo, or mo=N".into(),
            });
        }
    };
    let grid_arg = match quality {
        CubegenQuality::Coarse => "coarse",
        CubegenQuality::Medium => "medium",
        CubegenQuality::Fine => "fine",
    };
    Ok(vec![
        "cube".into(),
        "--ochk".into(),
        ochk_path.to_string_lossy().into_owned(),
        "--kind".into(),
        kind_arg,
        "--out".into(),
        cube_path.to_string_lossy().into_owned(),
        "--grid".into(),
        grid_arg.into(),
    ])
}

/// Invoke `openqc cube` on a native `.ochk` checkpoint to generate an MO, Density, or Spin `.cub` file.
pub fn run_openqc_cube(
    cfg: &ExternalEnginePreferences,
    kind: &CubegenKind,
    ochk_path: &Path,
    cube_path: &Path,
    quality: CubegenQuality,
) -> Result<(), AdapterError> {
    let exe =
        resolve_openqc_cli_executable(cfg.openqc_executable.as_deref()).ok_or_else(|| match cfg
            .openqc_executable
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => AdapterError::MissingExecutable(PathBuf::from(raw)),
            None => AdapterError::NotConfigured("OpenQC-RS (openqc)"),
        })?;
    let args = build_openqc_cube_args(kind, ochk_path, cube_path, quality)?;
    let output = hidden_command(&exe).args(args).output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(AdapterError::UtilityFailed {
            tool: "openqc cube",
            code: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

#[must_use]
pub fn available_engines() -> Vec<Box<dyn ComputationalEngine>> {
    vec![
        Box::new(GaussianEngine),
        Box::new(OrcaEngine),
        Box::new(OpenQcEngine),
    ]
}

fn probe_opt_resolved(
    raw: Option<&str>,
    resolver: fn(Option<&str>) -> Option<PathBuf>,
) -> EngineStatus {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return EngineStatus::NotConfigured;
    };
    if let Some(cli) = resolver(Some(s)) {
        EngineStatus::Available { executable: cli }
    } else {
        EngineStatus::MissingExecutable(PathBuf::from(s))
    }
}

fn probe_opt_path(raw: Option<&str>) -> EngineStatus {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return EngineStatus::NotConfigured;
    };
    let p = PathBuf::from(s);
    if p.exists() {
        EngineStatus::Available { executable: p }
    } else {
        EngineStatus::MissingExecutable(p)
    }
}

fn resolve_configured_exe(raw: Option<&str>, label: &'static str) -> Result<PathBuf, AdapterError> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(AdapterError::NotConfigured(label));
    };
    let p = PathBuf::from(s);
    if p.exists() {
        Ok(p)
    } else {
        Err(AdapterError::MissingExecutable(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use molecule_core::Element;
    use molecule_model::{Atom, Molecule};

    fn water_group() -> MoleculeGroup {
        let mut mol = Molecule::new(1, "Water");
        mol.add_atom(Atom::new(Element::O, [0.0, 0.0, 0.0]));
        mol.add_atom(Atom::new(Element::H, [0.96, 0.0, 0.0]));
        mol.add_atom(Atom::new(Element::H, [-0.24, 0.93, 0.0]));
        MoleculeGroup::new(1, "Water", mol)
    }

    #[test]
    fn generates_gaussian_and_orca_inputs_from_shared_spec() {
        let group = water_group();
        let mut spec = GaussianJobSpec::default();
        spec.link0.nprocshared = Some(4);
        spec.method.basis_set = "Def2TZVP".into();
        spec.solvation.model = SolvationModel::Cpcm;
        spec.solvation.solvent = "Water".into();

        let g = GaussianEngine
            .generate_input(&spec, &group, "water_job")
            .unwrap();
        assert_eq!(g.filename, "water_job.gjf");
        assert!(g.contents.contains("%chk=water_job.chk"));
        assert!(g.contents.contains("B3LYP/Def2TZVP"));

        let o = OrcaEngine
            .generate_input(&spec, &group, "water_job")
            .unwrap();
        assert_eq!(o.filename, "water_job.inp");
        assert!(o.contents.contains("! B3LYP def2-TZVP Opt CPCM(Water)"));
        assert!(o.contents.contains("%pal nprocs 4 end"));
        assert!(o.contents.contains("* xyz 0 1"));

        let empty_cfg = ExternalEnginePreferences::default();
        assert_eq!(
            GaussianEngine.probe_installation(&empty_cfg),
            EngineStatus::NotConfigured
        );
        assert!(matches!(
            GaussianEngine.prepare_command(
                &empty_cfg,
                Path::new("."),
                Path::new("a.gjf"),
                Path::new("a.log")
            ),
            Err(AdapterError::NotConfigured(_))
        ));
    }

    #[test]
    fn builds_formchk_cubegen_and_openqc_arguments_with_graceful_fallback() {
        let f_args = build_formchk_args(Path::new("mol.chk"), Path::new("mol.fchk"));
        assert_eq!(f_args, vec!["-3", "mol.chk", "mol.fchk"]);

        let c_args = build_cubegen_args(
            4,
            &CubegenKind::MoHomo,
            Path::new("mol.fchk"),
            Path::new("homo.cub"),
            CubegenQuality::Medium,
        );
        assert_eq!(
            c_args,
            vec!["4", "MO=HOMO", "mol.fchk", "homo.cub", "-3", "h"]
        );

        let oqc_args = build_openqc_cube_args(
            &CubegenKind::DensityScf,
            Path::new("water.ochk"),
            Path::new("water_dens.cub"),
            CubegenQuality::Fine,
        )
        .unwrap();
        assert_eq!(
            oqc_args,
            vec![
                "cube",
                "--ochk",
                "water.ochk",
                "--kind",
                "density",
                "--out",
                "water_dens.cub",
                "--grid",
                "fine"
            ]
        );

        let group = water_group();
        let spec = GaussianJobSpec::default();
        let oqc_in = OpenQcEngine.generate_input(&spec, &group, "water").unwrap();
        assert_eq!(oqc_in.filename, "water.gjf");
        assert_eq!(oqc_in.checkpoint_filename.as_deref(), Some("water.ochk"));
        assert!(!oqc_in.contents.contains("%chk="));

        let missing_cfg = ExternalEnginePreferences {
            openqc_executable: Some("nonexistent_openqc_binary_12345.exe".into()),
            ..Default::default()
        };
        assert!(matches!(
            OpenQcEngine.probe_installation(&missing_cfg),
            EngineStatus::MissingExecutable(_)
        ));
        assert!(matches!(
            OpenQcEngine.prepare_command(
                &missing_cfg,
                Path::new("."),
                Path::new("a.gjf"),
                Path::new("a.log")
            ),
            Err(AdapterError::MissingExecutable(_))
        ));
        assert!(matches!(
            run_openqc_capabilities(&ExternalEnginePreferences::default()),
            Err(AdapterError::NotConfigured(_))
        ));
    }

    #[test]
    fn prepares_gaussian_and_orca_runtime_env_and_auto_detects_utilities() {
        let dir = std::env::temp_dir().join(format!(
            "oqbs_adapter_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let gdir = dir.join("g16");
        let odir = dir.join("orca");
        let work_dir = dir.join("work");
        std::fs::create_dir_all(&gdir).unwrap();
        std::fs::create_dir_all(&odir).unwrap();
        std::fs::create_dir_all(&work_dir).unwrap();

        let g16_bin = gdir.join(if cfg!(windows) { "g16.exe" } else { "g16" });
        let fc_bin = gdir.join(if cfg!(windows) {
            "formchk.exe"
        } else {
            "formchk"
        });
        let cg_bin = gdir.join(if cfg!(windows) {
            "cubegen.exe"
        } else {
            "cubegen"
        });
        let orca_bin = odir.join(if cfg!(windows) { "orca.exe" } else { "orca" });
        std::fs::write(&g16_bin, b"mock").unwrap();
        std::fs::write(&fc_bin, b"mock").unwrap();
        std::fs::write(&cg_bin, b"mock").unwrap();
        std::fs::write(&orca_bin, b"mock").unwrap();

        let mut cfg = ExternalEnginePreferences {
            gaussian_executable: Some(g16_bin.to_string_lossy().into_owned()),
            orca_executable: Some(orca_bin.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let report = auto_detect_engines(&mut cfg);
        assert_eq!(report.gaussian.as_deref(), Some(g16_bin.as_path()));
        assert_eq!(report.gauss_exedir.as_deref(), Some(gdir.as_path()));
        assert_eq!(report.formchk.as_deref(), Some(fc_bin.as_path()));
        assert_eq!(report.cubegen.as_deref(), Some(cg_bin.as_path()));

        let g_cmd = GaussianEngine
            .prepare_command(
                &cfg,
                &work_dir,
                &work_dir.join("water.gjf"),
                &work_dir.join("water.log"),
            )
            .unwrap();
        assert_eq!(g_cmd.args, vec!["water.gjf", "water.log"]);
        assert!(!g_cmd.capture_stdout_to_log);
        assert!(g_cmd.env.iter().any(|(k, _)| k == "GAUSS_EXEDIR"));
        assert!(g_cmd.env.iter().any(|(k, _)| k == "GAUSS_SCRDIR"));
        assert!(
            g_cmd
                .env_prepend_paths
                .iter()
                .any(|(k, p)| k == "PATH" && p == &gdir)
        );

        let o_cmd = OrcaEngine
            .prepare_command(
                &cfg,
                &work_dir,
                &work_dir.join("water.inp"),
                &work_dir.join("water.out"),
            )
            .unwrap();
        assert_eq!(o_cmd.args, vec!["water.inp"]);
        assert!(o_cmd.capture_stdout_to_log);
        assert!(
            o_cmd
                .env_prepend_paths
                .iter()
                .any(|(k, p)| k == "PATH" && p == &odir)
        );

        let mut spec = GaussianJobSpec::default();
        spec.link0.mem = Some("4GB".into());
        spec.link0.nprocshared = Some(4);
        let o_in = OrcaEngine
            .generate_input(&spec, &water_group(), "water")
            .unwrap();
        assert!(o_in.contents.contains("%maxcore 1024"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upgrades_gui_wrappers_to_cli_siblings() {
        let dir = std::env::temp_dir().join(format!(
            "oqbs_gui_upgrade_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let cli_oqc = dir.join(if cfg!(windows) {
            "openqc.exe"
        } else {
            "openqc"
        });
        let gui_oqc = dir.join(if cfg!(windows) {
            "openqc-gui.exe"
        } else {
            "openqc-gui"
        });
        let cli_g09 = dir.join(if cfg!(windows) { "g09.exe" } else { "g09" });
        let gui_g09 = dir.join(if cfg!(windows) { "g09w.exe" } else { "g09w" });
        std::fs::write(&cli_oqc, b"cli").unwrap();
        std::fs::write(&gui_oqc, b"gui").unwrap();
        std::fs::write(&cli_g09, b"cli").unwrap();
        std::fs::write(&gui_g09, b"gui").unwrap();

        let mut cfg = ExternalEnginePreferences {
            openqc_executable: Some(gui_oqc.to_string_lossy().into_owned()),
            gaussian_executable: Some(gui_g09.to_string_lossy().into_owned()),
            ..Default::default()
        };
        auto_detect_engines(&mut cfg);
        assert_eq!(cfg.openqc_executable.as_deref(), cli_oqc.to_str());
        assert_eq!(cfg.gaussian_executable.as_deref(), cli_g09.to_str());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
