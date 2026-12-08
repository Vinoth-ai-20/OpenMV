# OpenMV: Open-Source Molecular Workbench

An independent, **MIT-licensed**, cross-platform molecular modelling, scientific visualization, and external computational chemistry frontend inspired by **GaussView 6** workflows, written in **Rust** (`egui` + `egui_dock` + `wgpu`).

> **Strict Scope Boundary:** OpenMV is a molecular workbench and graphical frontend for user-installed external engines (`openqc`, `g16`, `g09`, `formchk`, `cubegen`, `orca`). It intentionally **never** implements quantum chemistry computational kernels (HF, DFT, MP2, CCSD, SCF, integrals).

---

## Features Implemented (v0.2.1)

- **3D Molecular Renderer (`molecular-renderer`, `image-export`):** GPU-instanced raycasted sphere and cylinder impostors (`Ball & Stick`, `CPK Space-Fill`, `Tube`, `Wireframe`, `ONIOM Mixed`), multi-order bonds (double/triple/aromatic), PBC unit-cell box, dipole & normal-mode arrows, smooth Connolly/VDW/SAS PCM solvation cavities, slab clipping, depth fog, WCAG high-contrast element labels, calibrated diverging partial charge shading (with Pauling electronegativity fallback), vivid ONIOM layer shading & legend, synchronized multi-view cameras, ray picking, offscreen `2560x1440` / `4K` PNG export, and animated GIF89a/TIFF/MP4 video export.
- **Zed-Styled Multi-Window UI, 8 Themes & Responsive Builder (`app-shell`, `preferences`):** 8 built-in themes (`One Dark`, `One Light`, `Nord`, `Dracula`, `Gruvbox Dark`, `Solarized Dark`, `Solarized Light`, `Catppuccin Mocha`) plus custom Zed `.json` theme import; redesigned Preferences and Surfaces & Volumetric Contours panels; responsive 18-column Periodic Table & Molecule Builder with rotatable 3D preview and aligned Structure Actions (`480 px` compact stack up to full-screen sidebar); one-click `G1..Gn` Molecule Group viewport tabs (`G{group}:M{frame}:V{view}`); and Wayland unified single-window dock fallback.
- **Molecular Builder & Geometry Editors (`molecule-builder`, `molecule-editor`, `molecular-geometry`):** Clean-room Elements/Rings/R-Groups/Amino Acids/Planar Nucleobases (`DA`, `DG`, `DC`, `DT`, `RU`) fragment grafting, Atom Groups (`Fragment=N`), ONIOM batch assignment (`Auto Core H/L`, `Sel -> High/Med/Low`), valence hydrogen completion, centroid dummy atoms, inversion, Newman projections, spatial-grid $O(N)$ `rebond`, UFF-style `Clean`, Bond/Angle/Dihedral `SmartSlide`, Z-Matrix, Redundant Coordinates, QST2/QST3 `Connection` alignment, Selection Filters, Point-Group Symmetry perception, PBC Editor, and `Undo/Redo`.
- **Volumetric Surfaces & Pure-Rust Orbitals (`volumetric-data`, `molecular-orbitals`):** Gaussian `.cub`/`.cube` reader & writer (with adversarial size/NaN guards), pure-Rust `.fchk` Cartesian/spherical GTO evaluator (`MOs`, `Total Density`, `ESP`, `Spin Density`) with Rayon + adaptive resolution, Marching Cubes isosurfaces (`Solid`, two-pass `Transparent`, `Wireframe`), dual-lobe `+`/`-` MOs, trilinear mapped ESP surfaces, `A - B` difference density, and Marching Squares 2D slice contours.
- **Multi-Engine Parsers & Scientific Spectra (`gaussian-output-parser`, `vibration-viewer`, `spectra-viewer`):** Streaming `.fchk`, Gaussian `.log`/`.out`/`.log.gz`, Gaussian `.esp` (`ESP FILE - ATOMIC UNITS`), and native ORCA `.out` parsers; interactive MO energy ladder (`Guess=Permute`, `CAS(n,m)` active space, SVG export), harmonic/anharmonic IR/Raman/VCD, TD-DFT UV-Vis, ECD, ORD (`[α]_D`), GIAO NMR, Boltzmann-weighted Mixture Editor, and mass-weighted Hessian isotopologue frequency recalculation via Jacobi diagonalization.
- **External Engines, Clusters & Telemetry Supervision (`gaussian-io`, `external-engine-adapter`, `job-manager`):** Automatic executable discovery (`openqc`, `g16`, `g09`, `orca`, `formchk`, `cubegen`), typed multi-tab Calculation Setup & Live Input Deck Preview, Calculation Schemes, `F5` Quick Launch, 33 ms live `.log`/RPC SCF convergence streaming & tab-safe Log Viewer (`AutoFollowJob`, `Input Deck`, `Opened File`), process-tree cancellation, local parallel batches, Kubernetes (`kubectl apply` + `kubectl cp` Pod artifact pull + auto-load) & Slurm (`sbatch`/`squeue`/`scancel`/`sacct`) execution, and non-blocking `OPENMV EXECUTION TELEMETRY & BENCHMARK REPORT` appended to job `.log` files (UTC timestamps, wall time, CPU/GPU clocks, RAM/VRAM, and sensor-backed Watt/Joule totals).

---

## Quick Start

```bash
# Run full workspace tests offline/online
cargo test --workspace

# Build and launch the desktop workbench in release mode
cargo run --release --bin openmv
```

You can also pass an initial file path (`.gjf`, `.xyz`, `.pdb`, `.cif`, `.mol2`, `.sdf`, `.log`, `.out`, `.log.gz`, `.esp`, `.fchk`, `.cub`, `.gvos`):

```bash
cargo run --release --bin openmv -- "Sample Files/anisoles0.out"
```

---

## Workspace Crates

| Crate | Purpose |
|---|---|
| `molecule-core` | Periodic table data, physical constants, Bohr/Å & Hartree conversions |
| `molecule-model` | Atoms, bonds, ONIOM layers, PBC `UnitCell`, `MoleculeGroup` frames |
| `molecule-builder` | Clean-room chemical fragments, grafting, valence saturation, centroids |
| `molecule-editor` | Reversible `UndoCommand` stack & QST2/QST3 atom-correspondence alignment |
| `molecular-geometry` | $O(N)$ spatial `rebond`, SmartSlide transforms, Z-matrix, symmetry, UFF `Clean` |
| `molecular-selection` | Expression-based atom/residue/fragment/radius selection filters |
| `molecular-visualization` | Color ramps (CPK, calibrated diverging charges + Pauling fallback, ONIOM), WCAG contrast atom labels |
| `molecular-orbitals` | Pure-Rust Rayon `.fchk` GTO cube/ESP evaluator, MO diagrams, `Guess=Permute`, `CAS(n,m)`, SVG export |
| `volumetric-data` | Hardened `.cub` parser/writer, Marching Cubes, PCM solvation cavities, ESP mapping, 2D contours |
| `vibration-viewer` | Frequency scaling & pure-Rust Jacobi isotopologue Hessian solver |
| `spectra-viewer` | IR/Raman/VCD/Anharmonic/UV-Vis/ECD/ORD/NMR broadening, Boltzmann mixtures, SVG |
| `structure-io` | `.xyz`, `.pdb`, `.mol`/`.sdf`, `.cif`, `.mol2` parsers & writers |
| `gaussian-io` | `.gjf`/`.com` parser/writer (ONIOM + `Fragment=N`) & typed `GaussianJobSpec` AST |
| `gaussian-output-parser` | Streaming `.fchk`, Gaussian `.log`/`.out`/`.log.gz`, `.esp`, and native ORCA `.out` parsers |
| `external-engine-adapter` | Engine-agnostic `ComputationalEngine` trait & auto-discovery (`g16`, `orca`, `openqc`, `formchk`, `cubegen`) |
| `job-manager` | Non-blocking local/RPC/Kubernetes/Slurm supervisor, live byte-offset tailing & hardware telemetry |
| `preferences` | TOML preferences, 8 built-in themes + Zed JSON import, Keymap profiles, Calculation Schemes |
| `project-manager` | `.gvos` JSON project serialization |
| `molecular-renderer` | `wgpu` raycasted sphere/cylinder impostors, 3D lines & volumetric surface passes |
| `image-export` | Offscreen `wgpu` high-DPI PNG, TIFF, Animated GIF89a, PNG sequence & `ffmpeg` MP4 exporter |
| `app-shell` & `openmv` | `eframe` + `egui_dock` desktop UI, multi-OS-window shell & executable entrypoint |

---

## Documentation Index

See [CHANGELOG.md](CHANGELOG.md), [FEATURE_INVENTORY.md](FEATURE_INVENTORY.md), [ARCHITECTURE.md](ARCHITECTURE.md), [TESTING_STRATEGY.md](TESTING_STRATEGY.md), [SECURITY.md](SECURITY.md), and [KNOWN_LIMITATIONS.md](KNOWN_LIMITATIONS.md).
