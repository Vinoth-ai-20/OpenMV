//! Phase 6 End-to-End integration test bridging OpenQC-RS (`openqc`) and OpenQB:
//! - Graceful fallback when `openqc` is absent
//! - `GaussianJobSpec` -> `OpenQcEngine` input generation -> `JobManager::submit_openqc_rpc`
//! - Live SCF event streaming -> `.log` / `.fchk` / `.ochk` parsing
//! - `MoDiagram::from_fchk`, `recalculate_isotopologue_modes` (`Vib-E2` + `Cartesian Force Constants`),
//!   and `run_openqc_cube` -> `VolumetricGrid::from_file`.

use std::path::PathBuf;
use std::time::Duration;

use external_engine_adapter::{
    AdapterError, ComputationalEngine, CubegenKind, CubegenQuality, EngineStatus, OpenQcEngine,
    run_openqc_capabilities, run_openqc_cube,
};
use gaussian_io::{GaussianJobSpec, JobTypeSpec, MethodFamily};
use gaussian_output_parser::{parse_fchk_file, parse_log_file};
use job_manager::{JobManager, JobStatus};
use molecular_orbitals::MoDiagram;
use molecule_core::Element;
use molecule_model::{Atom, Molecule, MoleculeGroup};
use preferences::ExternalEnginePreferences;
use vibration_viewer::recalculate_isotopologue_modes;
use volumetric_data::VolumetricGrid;

fn water_group() -> MoleculeGroup {
    let mut mol = Molecule::new(1, "Water");
    mol.add_atom(Atom::new(Element::O, [0.0, 0.0, 0.1173]));
    mol.add_atom(Atom::new(Element::H, [0.0, 0.7572, -0.4692]));
    mol.add_atom(Atom::new(Element::H, [0.0, -0.7572, -0.4692]));
    MoleculeGroup::new(1, "Water", mol)
}

fn find_workspace_openqc_binary() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("OPENQC_BIN") {
        let cand = PathBuf::from(p);
        if cand.is_file() {
            return Some(cand);
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let bin_name = if cfg!(windows) {
        "openqc.exe"
    } else {
        "openqc"
    };
    let sibling = manifest_dir
        .join("../../../OpenQC/target/release")
        .join(bin_name);
    if sibling.is_file() {
        return Some(sibling);
    }
    None
}

#[test]
fn openqc_falls_back_gracefully_when_absent_and_roundtrips_live_workbench_pipeline() {
    // 1. Graceful fallback verification when openqc executable is absent / unconfigured
    let empty_cfg = ExternalEnginePreferences::default();
    assert_eq!(
        OpenQcEngine.probe_installation(&empty_cfg),
        EngineStatus::NotConfigured
    );
    assert!(matches!(
        run_openqc_capabilities(&empty_cfg),
        Err(AdapterError::NotConfigured(_))
    ));
    let missing_cfg = ExternalEnginePreferences {
        openqc_executable: Some("no_such_openqc_exe_phase6.exe".into()),
        ..Default::default()
    };
    assert!(matches!(
        OpenQcEngine.probe_installation(&missing_cfg),
        EngineStatus::MissingExecutable(_)
    ));

    // 2. Live cross-repo pipeline when compiled OpenQC-RS release binary is present
    let Some(exe) = find_workspace_openqc_binary() else {
        return;
    };
    let cfg = ExternalEnginePreferences {
        openqc_executable: Some(exe.to_string_lossy().into_owned()),
        openqc_backend: Some("auto".into()),
        ..Default::default()
    };
    assert!(matches!(
        OpenQcEngine.probe_installation(&cfg),
        EngineStatus::Available { .. }
    ));
    let caps = run_openqc_capabilities(&cfg).expect("capabilities probe");
    assert!(!caps.is_empty());

    let group = water_group();
    let spec = GaussianJobSpec {
        job_type: JobTypeSpec::Frequency {
            opt_first: true,
            anharmonic: false,
            raman: false,
            vcd: false,
        },
        method: gaussian_io::MethodSpec {
            family: MethodFamily::Hf,
            functional: "HF".into(),
            dispersion: gaussian_io::DispersionModel::None,
            basis_set: "STO-3G".into(),
            ..Default::default()
        },
        ..Default::default()
    };

    let gen_in = OpenQcEngine
        .generate_input(&spec, &group, "water_opt_freq")
        .unwrap();
    let tmp_dir = std::env::temp_dir().join("oqbs_phase6_openqc_e2e");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let input_path = tmp_dir.join(&gen_in.filename);

    let mut mgr = JobManager::new();
    let job_id = mgr
        .submit_openqc_rpc(
            "water_opt_freq",
            &exe,
            tmp_dir.clone(),
            input_path,
            &gen_in.contents,
            "auto",
        )
        .expect("submit live OpenQC RPC");

    for _ in 0..400 {
        mgr.poll_updates();
        if mgr.jobs[0].status != JobStatus::Running {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    let rec = mgr.jobs.iter().find(|j| j.id == job_id).unwrap();
    assert_eq!(rec.status, JobStatus::Completed);
    assert!(
        rec.scf_energies_ha.len() >= 3,
        "expected streamed live SCF cycles"
    );
    assert!(rec.output_path.exists(), "missing .log file");
    let fchk_path = rec.fchk_path.as_ref().expect("fchk_path");
    assert!(fchk_path.exists(), "missing .fchk file");
    let ochk_path = rec.checkpoint_path.as_ref().expect("ochk_path");
    assert!(ochk_path.exists(), "missing .ochk checkpoint");

    // Parse `.log` into OpenQB and check Opt + Freq + Dipole + Mulliken
    let log = parse_log_file(&rec.output_path).expect("parse OpenQC .log in OpenQB");
    assert!(
        log.normal_termination,
        "OpenQC log must signal Normal termination"
    );
    assert!(
        !log.optimization_steps.is_empty(),
        "expected parsed Opt steps from .log"
    );
    assert_eq!(
        log.normal_modes.len(),
        3,
        "H2O must have 3 vibrational modes in .log"
    );
    assert!(
        log.dipole_total_debye.is_some(),
        "expected parsed Dipole in .log"
    );
    assert!(!log.group.frames.is_empty());

    // Parse `.fchk` into OpenQB: MO diagram + isotopologue Hessian re-diagonalization!
    let fchk = parse_fchk_file(fchk_path).expect("parse OpenQC .fchk in OpenQB");
    let mo_diag = MoDiagram::from_fchk(&fchk);
    assert_eq!(mo_diag.alpha_orbitals.len(), 7);
    let mut d2o_masses = fchk.real_atomic_weights.clone();
    d2o_masses[1] = 2.014_101_778;
    d2o_masses[2] = 2.014_101_778;
    let d2o_modes = recalculate_isotopologue_modes(&fchk, &d2o_masses)
        .expect("isotopologue Hessian recalculation on OpenQC .fchk");
    assert_eq!(d2o_modes.len(), 3);
    // Deuteration must lower O-H stretch frequency (~3800+ -> ~2800 cm^-1)
    assert!(d2o_modes[2].frequency_cm1 < log.normal_modes[2].frequency_cm1 - 500.0);

    // Generate HOMO and Density `.cub` via OpenQC cube bridge and load via volumetric-data
    let dens_cube = tmp_dir.join("water_dens.cub");
    run_openqc_cube(
        &cfg,
        &CubegenKind::DensityScf,
        ochk_path,
        &dens_cube,
        CubegenQuality::Coarse,
    )
    .expect("generate density cube via OpenQC");
    let grid =
        VolumetricGrid::from_file(&dens_cube).expect("load OpenQC .cub into volumetric-data");
    assert_eq!(grid.atoms.len(), 3);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
