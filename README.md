# GaussView-OSS: Open-Source Molecular Workbench

An independent, **MIT-licensed**, cross-platform molecular modelling, scientific visualization, and external computational chemistry frontend inspired by **GaussView 6** workflows, written in **Rust** (`egui` + `egui_dock` + `wgpu`).

> **Strict Scope Boundary:** GaussView-OSS is a molecular workbench and graphical frontend for user-installed external engines (`g16`, `g09`, `formchk`, `cubegen`, `orca`). It intentionally **never** implements quantum chemistry computational kernels (HF, DFT, MP2, CCSD, SCF, integrals).

---

## Features Implemented (Phases 0–7)

- **3D Molecular Renderer (`molecular-renderer`, `image-export`):** GPU-instanced raycasted sphere and cylinder impostors (`Ball & Stick`, `CPK Space-Fill`, `Tube`, `Wireframe`, `ONIOM Mixed`), multi-order bonds (double/triple/aromatic), PBC unit-cell box, dipole & normal-mode arrows, slab clipping, depth fog, synchronized multi-view cameras, ray picking, and offscreen `2560x1440` / `4K` PNG export.
- **Molecular Builder & Geometry Editors (`molecule-builder`, `molecule-editor`, `molecular-geometry`):** Clean-room Elements/Rings/R-Groups/Amino Acids fragment grafting, valence hydrogen completion, centroid dummy atoms, inversion, Newman projections, spatial-grid $O(N)$ `rebond`, UFF-style `Clean`, Bond/Angle/Dihedral `SmartSlide`, Z-Matrix, Redundant Coordinates, QST2/QST3 `Connection` alignment, Selection Filters, Point-Group Symmetry perception, PBC Editor, and `Undo/Redo`.
- **Volumetric Surfaces & 2D Contours (`volumetric-data`):** Gaussian `.cub`/`.cube` reader & writer (with adversarial size/NaN guards), Rayon-parallel Marching Cubes isosurfaces (`Solid`, two-pass `Transparent`, `Wireframe`), dual-lobe `+`/`-` MOs, trilinear mapped ESP surfaces, `A - B` difference density, and Marching Squares 2D slice contours.
- **Molecular Orbitals & Scientific Spectra (`molecular-orbitals`, `vibration-viewer`, `spectra-viewer`):** `.fchk` & `.log`/`.log.gz` streaming parsers, interactive MO energy ladder (`Guess=Permute`, `CAS(n,m)` active space, SVG export), harmonic/anharmonic IR/Raman spectra, TD-DFT UV-Vis, GIAO NMR, Boltzmann-weighted Mixture Editor, and mass-weighted Hessian isotopologue frequency recalculation via Jacobi diagonalization.
- **External Engine Setup & Job Supervision (`gaussian-io`, `external-engine-adapter`, `job-manager`, `preferences`):** Typed multi-tab Calculation Setup (Gaussian `.gjf` + ORCA `.inp` reference adapters), Calculation Schemes, Quick Launch, live `.log` tailing & SCF convergence monitoring, process-tree cancellation, and external `formchk` / `cubegen` bridges.

---

## Quick Start

```bash
# Run full workspace tests offline/online
cargo test --workspace

# Build and launch the desktop workbench in release mode
cargo run --release --bin molecular-workbench
```

You can also pass an initial file path (`.gjf`, `.xyz`, `.pdb`, `.cif`, `.mol2`, `.sdf`, `.log`, `.log.gz`, `.fchk`, `.cub`, `.gvos`):

```bash
cargo run --release --bin molecular-workbench -- "Sample Files/anisoles0.out"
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
| `molecular-visualization` | Color ramps (CPK, diverging partial charges, ONIOM), atom labels |
| `molecular-orbitals` | MO diagrams, `Guess=Permute`, `CAS(n,m)` active space, SVG export |
| `volumetric-data` | Hardened `.cub` parser/writer, Marching Cubes, ESP mapping, 2D contours |
| `vibration-viewer` | Frequency scaling & pure-Rust Jacobi isotopologue Hessian solver |
| `spectra-viewer` | IR/Raman/Anharmonic/UV-Vis/NMR broadening, Boltzmann mixtures, SVG |
| `structure-io` | `.xyz`, `.pdb`, `.mol`/`.sdf`, `.cif`, `.mol2` parsers & writers |
| `gaussian-io` | `.gjf`/`.com` parser/writer & typed `GaussianJobSpec` Calculation Setup AST |
| `gaussian-output-parser` | Streaming `.fchk` and `.log`/`.out`/`.log.gz` parsers |
| `external-engine-adapter` | Engine-agnostic `ComputationalEngine` trait (`GaussianEngine`, `OrcaEngine`, `formchk`, `cubegen`) |
| `job-manager` | Non-blocking subprocess supervisor, live log tailing & process-tree kill |
| `preferences` | TOML preferences, Calculation Schemes, external executable paths |
| `project-manager` | `.gvos` JSON project serialization |
| `molecular-renderer` | `wgpu` raycasted sphere/cylinder impostors, 3D lines & volumetric surface passes |
| `image-export` | Offscreen `wgpu` high-DPI & 4K PNG renderer |
| `app-shell` & `molecular-workbench` | `eframe` + `egui_dock` desktop UI & executable entrypoint |

---

## Documentation Index

See [FEATURE_INVENTORY.md](file:///D:/Projects/GaussView-OSS/FEATURE_INVENTORY.md), [ARCHITECTURE.md](file:///D:/Projects/GaussView-OSS/ARCHITECTURE.md), [TESTING_STRATEGY.md](file:///D:/Projects/GaussView-OSS/TESTING_STRATEGY.md), [SECURITY.md](file:///D:/Projects/GaussView-OSS/SECURITY.md), and [KNOWN_LIMITATIONS.md](file:///D:/Projects/GaussView-OSS/KNOWN_LIMITATIONS.md).
