# OpenQB: Open-Source Molecular Workbench

OpenQB is a molecular builder, viewer and job manager for OpenQC and other engines. It is an independent, **MIT-licensed**, cross-platform desktop application written in **Rust** (`egui` + `egui_dock` + `wgpu`).

> **Strict Scope Boundary:** OpenQB is a molecular workbench and graphical frontend for user-installed external engines (`openqc`, `g16`, `g09`, `orca`, etc. - external programs you already have; not included). It intentionally **never** implements quantum chemistry computational kernels (HF, DFT, MP2, CCSD, SCF, integrals).
>
> **Trademark & Independence Notice:** Gaussian and GaussView are trademarks of Gaussian, Inc. ORCA and other product names are trademarks of their owners. This project is independent and is not affiliated with, endorsed by or sponsored by any of them. It contains no proprietary software and does not require it.

---

## System Requirements

- **CPU:** 64-bit x86_64 or ARM64 processor.
- **GPU (Optional for compute; display adapter or Vulkan software renderer for 3D UI):** `wgpu` supports hardware Vulkan/DX12/Metal GPUs as well as Linux `llvmpipe` software rendering.
- **OS:** Windows 10/11 (x86_64), Linux (x86_64 / aarch64; X11 or Wayland), or macOS (Apple Silicon / Intel).

---

## Install & Run

### From Release Archives
Download the pre-release archive (`.zip`, `.tar.gz`, `.deb`, or `.dmg`) for your platform, verify `SHA256SUMS.txt`, and run `openqb`:

```bash
# Check binary version
./openqb --version

# Launch OpenQB or open a structure / output file directly
./openqb
./openqb examples/water_freq.log
```

### Build from Source

```bash
# Run full workspace tests
cargo test --workspace --locked

# Build and launch OpenQB in release mode
cargo build --release --locked --bin openqb
./target/release/openqb
```

---

## Features Implemented (v0.1.0)

- **3D Molecular Renderer (`molecular-renderer`, `image-export`):** GPU-instanced raycasted sphere and cylinder impostors (`Ball & Stick`, `CPK Space-Fill`, `Tube`, `Wireframe`, `ONIOM Mixed`), multi-order bonds (double/triple/aromatic), PBC unit-cell box, dipole & normal-mode arrows, smooth Connolly/VDW/SAS PCM solvation cavities, slab clipping, depth fog, WCAG high-contrast element labels, calibrated diverging partial charge shading, ONIOM layer shading, synchronized multi-view cameras, ray picking, offscreen high-DPI PNG export, and animated GIF89a/TIFF/MP4 export.
- **Zed-Styled Multi-Window UI, 8 Themes & Responsive Builder (`app-shell`, `preferences`):** 8 built-in themes plus custom Zed `.json` theme import; Periodic Table & Molecule Builder; `G1..Gn` Molecule Group viewport tabs; OS clipboard copy/cut/paste; `egui_plot` `(X, Y, units)` hover tooltips; and Wayland unified single-window dock fallback.
- **Molecular Builder & Geometry Editors (`molecule-builder`, `molecule-editor`, `molecular-geometry`):** Fragments, grafting, Atom Groups (`Fragment=N`), ONIOM assignment, valence hydrogen completion, `rebond`, UFF-style `Clean`, `SmartSlide`, Z-Matrix, Redundant Coordinates, QST2/QST3 alignment, Selection Filters, Point-Group Symmetry, PBC Editor, bond-order preservation on `.gjf` save/reopen, and `Undo/Redo`.
- **Volumetric Surfaces & Pure-Rust Orbitals (`volumetric-data`, `molecular-orbitals`):** `.cub`/`.cube` reader & writer, pure-Rust `.fchk` Cartesian/spherical GTO evaluator (`MOs`, `Total Density`, `ESP`, `Spin Density`), Marching Cubes isosurfaces, PCM cavities, mapped ESP surfaces, `A - B` difference density, and 2D slice contours.
- **Multi-Engine Parsers & Scientific Spectra (`gaussian-output-parser`, `vibration-viewer`, `spectra-viewer`):** Streaming `.fchk`, Gaussian-style `.log`/`.out`/`.log.gz`, `.esp`, and ORCA `.out` parsers (accepting both `"Standard orientation:"` and `"Final orientation (input frame; not reoriented):"`), MO energy ladder, IR/Raman/VCD, TD-DFT UV-Vis, ECD, ORD, NMR, Boltzmann mixtures, and isotopologue Hessian recalculation.
- **External Engines, Clusters & Telemetry Supervision (`gaussian-io`, `external-engine-adapter`, `job-manager`):** Executable discovery (`openqc`, `g16`, `g09`, `orca`, `formchk`, `cubegen`), Calculation Setup & Live Deck Preview, file-backed virtualized Log Viewer (`FileLogIndex`), non-blocking cancellation, Kubernetes & Slurm execution, and `OPENQB EXECUTION TELEMETRY & BENCHMARK REPORT`.

---

## Feature & Validation Status

| Capability | Tested Scope | Status |
|---|---|---|
| 3D Renderer, Volumetric `.cub`/`.fchk`, Spectra & Geometry Editors | Generated `examples/` fixtures (`cargo test --workspace`) | Implemented & tested |
| External `.log`/`.fchk`/`.esp` Parsing (`gaussian-output-parser`) | Generated `examples/water_*` + synthetic ORCA/NMR/ECD fixtures | Implemented & tested (accepts `"Standard orientation:"` and `"Final orientation (input frame; not reoriented):"`) |
| OpenQC Setup: `NMR` for DFT | Calculation Setup UI | Disabled with tooltip when DFT is selected (HF NMR only; common gauge origin, not GIAO) |
| OpenQC Setup: `D3(BJ)` Dispersion | Calculation Setup UI & default schemes | Disabled with tooltip when OpenQC is selected (`D3(BJ) is not available in OpenQC in this release`) |
| OpenQC Experimental Methods | Calculation Setup UI badge | Shows `EXPERIMENTAL` badge for `CCSD(T)`, `CASSCF`, `SMD`, `Anharmonic`, `Raman`, `IRC`, `QST2/QST3`, `ECP/GenECP`, `CIS`/`TD-DFT`, HF `NMR`, and `NBO`-style |

---

## Known Limitations & License

- See [KNOWN_LIMITATIONS.md](KNOWN_LIMITATIONS.md) for scope boundaries, platform notes, and containment details.
- Licensed under [LICENSE](LICENSE). See [NOTICE](NOTICE) and [THIRD_PARTY_LICENSES](THIRD_PARTY_LICENSES).
