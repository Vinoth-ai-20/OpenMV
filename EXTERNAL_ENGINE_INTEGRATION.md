# External Computational Engine Integration Specification

This specification covers **Section 4I** and **Section K** (`gaussian-io`, `external-engine-adapter`, `job-manager`).

> **Scope Boundary:** This application **never** implements Hartree-Fock, DFT, MP2, CCSD, SCF, or quantum integral kernels. It prepares valid input decks, invokes user-installed, properly licensed external executables (`g16`, `g09`, `formchk`, `cubegen`, `cubman`, `freqchk`, or future open engines like ORCA/Psi4/xTB), monitors execution, and parses standard output files.

---

## K. Calculation Setup & External Job-Management Analysis

### 1. Gaussian Calculation Setup Dialog (`gaussian-io` + UI)

Models all documented panels of GaussView 6's `Gaussian Calculation Setup` via a strongly typed `GaussianJobSpec` AST that maintains **live bidirectional sync** with the editable `.gjf` preview:

| Setup Tab | Supported Configuration & Route Keywords | Data Model Fields |
|---|---|---|
| **Job Type** | `Energy`, `Optimization` (Minimum, TS `Berny`, `QST2`, `QST3`, `Tight`/`VeryTight`, `CalcFC`/`CalcAll`), `Frequency` (`Harmonic`, `Anharmonic`, `Raman`, `VCD`, `ROA`, `Opt+Freq`), `IRC` (Forward/Reverse/Both, MaxPoints, StepSize), `Scan` (Rigid / Relaxed via `ModRedundant`), `Stability`, `NMR` (`GIAO`/`CSGT`), `BOMD` / `ADMP`, `Force` | `JobTypeConfig` enum with per-variant typed options |
| **Method** | Ground State / Excited State (`TD-DFT`, `CIS`, `EOM-CCSD`), Method Family (`Mechanics` UFF/Dreiding, `Semi-Empirical` PM6/PM7, `HF`, `DFT`, `MP2`, `CCSD(T)`), Functional (`B3LYP`, `wB97XD`, `M062X`, `PBEPBE`, `APFD`, etc.), Empirical Dispersion (`GD3`, `GD3BJ`), Spin (`Default`/`Restricted`/`Unrestricted`/`RO`), Basis Set (`STO-3G`..`cc-pVTZ`, `aug-cc-pVTZ`, `Def2TZVP`, `6-311+G(2d,p)`, `Gen`/`GenECP`), **Charge** & **Multiplicity** | `MethodSpec`, validated spin-parity check (`(sum(Z) - charge) % 2 == (mult - 1) % 2`) |
| **Title** | Job description line (auto-sanitized against blank lines / invalid chars) | `title: String` |
| **Link 0** | `%chk=`, `%oldchk=`, `%mem=` (MB/GB), `%nprocshared=`, `%nproclinda=`, `%kjob=` | `Link0Spec` |
| **General** | `Write Connectivity` (`Geom=Connectivity`), `Counterpoise=N`, `IOp(...)`, `Symmetry` (`NoSymm`), `Use Molecule Specifications` | `GeneralOptions` |
| **Guess** | `Default`, `Read` (`Guess=Read`), `Harris`, `Huckel`, `Only`, `Mix`, `Fragment=N` (from `AtomGroups`), `Permute` (from MO Editor) | `GuessOptions` |
| **NBO** | `Pop=NBO`, `Pop=NBO7`, `Pop=NPA`, `SaveNBOs` / `SaveNLMOs` to checkpoint | `NboOptions` |
| **Population** | `None`, `Minimal`, `Regular`, `Full`, `ESP` / `CHelpG` / `MK` (`Pop=MK`), `Hirshfeld`, `CM5`, `Dipole` | `PopulationOptions` |
| **PBC** | Auto-enabled when `Molecule.unit_cell.is_some()`; K-point mesh, `PBC=(NKPoint=...)`, cell translation vectors `Tv` | `PbcJobOptions` |
| **Solvation** | Model (`IEFPCM`, `CPCM`, `SMD`, `Onsager`), Solvent library (`Water`, `Acetonitrile`, `DMSO`, `Methanol`, `Chloroform`, `THF`, `Toluene`, custom $\varepsilon$) | `SolvationOptions` |
| **Additional Input** | Free-form text appended after geometry/connectivity (e.g., `Gen`/`GenECP` basis blocks, `ModRedundant` edits, `$NBO ... $END`) | `additional_input: String` |
| **Preview** | Live read-only (or advanced unlocked) full `.gjf` text preview with syntax highlighting & section validation warnings | `render_gjf(&GaussianJobSpec, &MoleculeGroup)` |

### 2. Calculation Schemes, Quick Launch & Current Jobs

- **Calculation Schemes (`preferences`):** Named presets (e.g., `"B3LYP-D3BJ/6-31G(d) Opt+Freq"`, `"wB97XD/Def2TZVP Single Point"`) serialized in TOML.
- **Quick Launch:** Single-click toolbar action generating a temporary/project-scoped `.gjf`, saving to a configured scratch or working directory, and immediately submitting via the active `ComputationalEngine` adapter.
- **Current Jobs Monitor (`job-manager`):**
  - Displays job queue (`Queued`, `Running`, `Completed`, `Failed`, `Cancelled`), elapsed wall time, PID, working directory, and live-tailed `.log` stdout/SCF cycle energy ticker.
  - **Cancellation:** Sends graceful termination (`SIGTERM` on Unix; `GenerateConsoleCtrlEvent` / Windows Job Object termination on Windows) and escalates to process-tree kill (`kill_process_tree`) so child link processes (`l502`, `l9999`, etc.) are never orphaned!
  - **Result Auto-Open:** Prompt or one-click open of completed `.log` / `.fchk` into a new Molecule Group or existing view.

---

## Engine-Agnostic Adapter Architecture (`external-engine-adapter`)

To ensure clean isolation and extensibility beyond Gaussian:

```rust
#[async_trait]
pub trait ComputationalEngine: Send + Sync {
    fn id(&self) -> &'static str;            // e.g., "gaussian16", "orca", "psi4"
    fn display_name(&self) -> &'static str;
    async fn probe_installation(&self, cfg: &EngineConfig) -> EngineStatus;
    fn generate_input(&self, spec: &GenericJobSpec, mol: &MoleculeGroup) -> Result<GeneratedInput, AdapterError>;
    async fn submit_job(&self, req: SubmitRequest) -> Result<JobHandle, AdapterError>;
    async fn cancel_job(&self, handle: &JobHandle) -> Result<(), AdapterError>;
}
```

### Gaussian Utilities Orchestration (`GaussianUtilities`)
1. **`formchk` Bridge:** Invokes `<gauss_dir>/formchk [-3] <input.chk> <output.fchk>` on demand when user opens a `.chk` file or requests orbitals/cubes from a `.chk`.
2. **`cubegen` Bridge:** Invokes `<gauss_dir>/cubegen <nproc> <kind> <input.fchk> <output.cub> <npts> h` (where `kind` is `MO=HOMO`, `MO=LUMO`, `MO=n`, `Density=SCF`, `Potential=SCF`, `Spin=SCF`, etc.; `npts` = Coarse `-2`, Medium `-3`, Fine `-4`, or explicit grid spec) and loads the resulting `.cub` into `volumetric-data`.
3. **`cubman` / Internal Cube Math:** Pure-Rust cube arithmetic handles `Add`/`Subtract`/`Scale` natively without needing `cubman`, while optionally supporting `cubman` invocation for compatibility verification.
4. **Environment Isolation:** Configurable binary paths, `GAUSS_EXEDIR`, `GAUSS_SCRDIR`, and profile sourcing (Linux/macOS `g16.profile`) stored strictly in user preferences—never hardcoded.
