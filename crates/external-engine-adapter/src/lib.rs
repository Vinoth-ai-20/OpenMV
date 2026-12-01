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
    pub stdout_log_path: PathBuf,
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
        probe_opt_path(cfg.gaussian_executable.as_deref())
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
        let exe = resolve_configured_exe(cfg.gaussian_executable.as_deref(), "Gaussian (g16)")?;
        let mut env = Vec::new();
        if let Some(exedir) = &cfg.gauss_exedir
            && !exedir.trim().is_empty() {
                env.push(("GAUSS_EXEDIR".into(), exedir.trim().into()));
            }
        if let Some(scr) = &cfg.scratch_dir
            && !scr.trim().is_empty() {
                env.push(("GAUSS_SCRDIR".into(), scr.trim().into()));
            }
        Ok(PreparedCommand {
            executable: exe,
            args: vec![
                input_path.to_string_lossy().into_owned(),
                output_log.to_string_lossy().into_owned(),
            ],
            work_dir: work_dir.to_path_buf(),
            env,
            stdout_log_path: output_log.to_path_buf(),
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
        probe_opt_path(cfg.openqc_executable.as_deref())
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
        let exe = resolve_configured_exe(cfg.openqc_executable.as_deref(), "OpenQC-RS (openqc)")?;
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
            stdout_log_path: output_log.to_path_buf(),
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
            JobTypeSpec::Scan { .. } | JobTypeSpec::Stability { .. } | JobTypeSpec::Bomd | JobTypeSpec::Admp => {}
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
        let _ = writeln!(out, "# ORCA input generated by GaussView-OSS");
        let _ = writeln!(out, "! {}", keywords.join(" "));
        if let Some(nproc) = spec.link0.nprocshared
            && nproc > 1 {
                let _ = writeln!(out, "%pal nprocs {nproc} end");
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
        Ok(PreparedCommand {
            executable: exe,
            args: vec![input_path.to_string_lossy().into_owned()],
            work_dir: work_dir.to_path_buf(),
            env: Vec::new(),
            stdout_log_path: output_log.to_path_buf(),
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
    let output = Command::new(exe)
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
    let output = Command::new(exe)
        .args(build_cubegen_args(nproc, kind, fchk_path, cube_path, quality))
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

/// Search `OPENQC_BIN`, sibling executable directory, and `PATH` for `openqc` (`openqc.exe` on Windows).
#[must_use]
pub fn discover_openqc_executable() -> Option<PathBuf> {
    let bin_name = if cfg!(windows) { "openqc.exe" } else { "openqc" };
    if let Some(env_p) = std::env::var_os("OPENQC_BIN") {
        let p = PathBuf::from(env_p);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(cur_exe) = std::env::current_exe()
        && let Some(dir) = cur_exe.parent()
    {
        let cand = dir.join(bin_name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for entry in std::env::split_paths(&path_var) {
            let cand = entry.join(bin_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// Probe `openqc capabilities --json` hardware backend summaries (CPU / CUDA / Vulkan) cleanly.
pub fn run_openqc_capabilities(
    cfg: &ExternalEnginePreferences,
) -> Result<Vec<String>, AdapterError> {
    let exe = resolve_configured_exe(cfg.openqc_executable.as_deref(), "OpenQC-RS (openqc)")?;
    let output = Command::new(exe).args(["capabilities", "--json"]).output()?;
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
    let exe = resolve_configured_exe(cfg.openqc_executable.as_deref(), "OpenQC-RS (openqc)")?;
    let args = build_openqc_cube_args(kind, ochk_path, cube_path, quality)?;
    let output = Command::new(exe).args(args).output()?;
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

fn resolve_configured_exe(
    raw: Option<&str>,
    label: &'static str,
) -> Result<PathBuf, AdapterError> {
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

        let g = GaussianEngine.generate_input(&spec, &group, "water_job").unwrap();
        assert_eq!(g.filename, "water_job.gjf");
        assert!(g.contents.contains("%chk=water_job.chk"));
        assert!(g.contents.contains("B3LYP/Def2TZVP"));

        let o = OrcaEngine.generate_input(&spec, &group, "water_job").unwrap();
        assert_eq!(o.filename, "water_job.inp");
        assert!(o.contents.contains("! B3LYP def2-TZVP D3BJ Opt CPCM(Water)"));
        assert!(o.contents.contains("%pal nprocs 4 end"));
        assert!(o.contents.contains("* xyz 0 1"));

        let empty_cfg = ExternalEnginePreferences::default();
        assert_eq!(GaussianEngine.probe_installation(&empty_cfg), EngineStatus::NotConfigured);
        assert!(matches!(
            GaussianEngine.prepare_command(&empty_cfg, Path::new("."), Path::new("a.gjf"), Path::new("a.log")),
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
        assert_eq!(c_args, vec!["4", "MO=HOMO", "mol.fchk", "homo.cub", "-3", "h"]);

        let oqc_args = build_openqc_cube_args(
            &CubegenKind::DensityScf,
            Path::new("water.ochk"),
            Path::new("water_dens.cub"),
            CubegenQuality::Fine,
        )
        .unwrap();
        assert_eq!(
            oqc_args,
            vec!["cube", "--ochk", "water.ochk", "--kind", "density", "--out", "water_dens.cub", "--grid", "fine"]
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
            OpenQcEngine.prepare_command(&missing_cfg, Path::new("."), Path::new("a.gjf"), Path::new("a.log")),
            Err(AdapterError::MissingExecutable(_))
        ));
        assert!(matches!(
            run_openqc_capabilities(&ExternalEnginePreferences::default()),
            Err(AdapterError::NotConfigured(_))
        ));
    }
}
