# Development Roadmap, MVP Recommendation & Risk Review

This document covers **Sections R, S, and T** of the Phase 1 specification, concluding with an explicit **Phase 1 Technical Review**.

---

## R. Implementation Roadmap (Phases 2–7)

### Phase 2: Application Foundation & UI Prototype Gate
- **2.1 GPUI + `wgpu` Prototype Gate:** Validate embedding an offscreen/shared `wgpu` 3D viewport inside GPUI across Windows, Linux (Wayland/X11), and macOS with zero CPU readback, DPI scaling, and overlay popup z-ordering. Execute fallback to `egui`/`iced` if GPUI fails stability or license checks.
- **2.2 Cargo Workspace Bootstrap:** Create core crates (`molecule-core`, `molecule-model`, `molecule-editor`, `preferences`, `project-manager`, `structure-io`).
- **2.3 Core IO & Persistence:** Implement `.xyz`, `.pdb` (via `pdbtbx`), `.gjf`/`.com` basic I/O, and `.gvos` workspace save/load + `UndoCommand` engine + structured `tracing` logs.

### Phase 3: Molecular Builder & Structure Editors
- Element, Ring, R-Group, and Biological fragment libraries (clean-room open data).
- Bond editing, `Add Valence`, `Rebond` (`rstar`), `Clean` (UFF-style minimizer).
- Bond/Angle/Dihedral `SmartSlide`, `Inquire` mode, `Newman` projection, `Centroid`/`Invert`.
- `Atom List` virtualized table, `Z-Matrix` editor, `Redundant Coordinate` editor, `Selection` filters, `Connection Editor` (QST2/QST3), and `PBC/Crystal` editor.

### Phase 4: 3D Molecular Visualization
- `wgpu` raycasted sphere & cylinder impostor shaders (`Ball & Stick`, `CPK`, `Tube`, `Wireframe`, `ONIOM` layers).
- Arcball camera, orthographic/perspective, fog, slab clipping, MSDF labels, `R32Uint` GPU picking, selection halos.
- Multi-view synchronized viewports & high-DPI offscreen MSAA PNG/TIFF export.

### Phase 5: Scientific & Volumetric Visualization
- Streaming `.cub` parser/writer + Rayon Marching Cubes + WBOIT transparent/solid/wireframe isosurfaces.
- Mapped surfaces (trilinear ESP on Density), 2D contour planes, cube arithmetic (`A - B`).
- `.fchk` parser + Interactive **MO Editor** (alpha/beta diagram, active space, `Guess=Permute`).
- `.log` parser + **Results Summary**, **Charge Distribution** & dipole, **Opt/IRC/Scan/Trajectory** plots.
- **Vibrations** normal-mode 3D animation + **IR/Raman/VCD/ROA/NMR/UV-Vis/Anharmonic/Vibronic** spectra + **Mixture Editor** + **Isotopologues** + SVG/GIF/MP4 export.

### Phase 6: External Computational Engine Integration
- Complete **Gaussian Calculation Setup** dialog (`Job Type`, `Method`, `Title`, `Link 0`, `General`, `Guess`, `NBO`, `Pop`, `PBC`, `Solvation`, `Additional Input`, live `.gjf` preview).
- Calculation Schemes, **Quick Launch**, **Current Jobs** supervisor with live log tailing & process-tree cancellation.
- External `formchk` and `cubegen` bridges.
- Add second reference adapter (e.g., ORCA or xTB/Psi4) to validate the `ComputationalEngine` trait isn't Gaussian-locked.

### Phase 7: Production Readiness
- Cross-platform verification (`Windows x86_64/ARM64`, `Linux x86_64/ARM64`, `macOS Apple Silicon/Intel`).
- Fuzzing, 100k-atom & $256^3$-cube profiling, `cargo-deny` license/security audit, native installers (MSI/NSIS, AppImage/Flatpak/DEB, signed `.dmg`).

---

## S. MVP Recommendation

To deliver an immediately valuable, end-to-end usable scientific tool early (end of Phase 4 + core Phase 5):

**MVP Scope ("Build -> Inspect -> Visualize -> Export Input"):**
1. **Unified Dockable Workbench** with multi-view 3D `wgpu` impostor viewport (`Ball & Stick`, `CPK`, `Tube`, `Wireframe`), arcball camera, `Inquire`, and PNG export.
2. **Molecular Builder:** Element/Ring/R-Group templates, bond editing, `Add Valence`, `Rebond`, `Clean`, Bond/Angle/Dihedral `SmartSlide`, `Atom List`, `Undo/Redo`.
3. **Essential File I/O:** `.xyz`, `.pdb`, `.mol`/`.sdf`, `.gjf`/`.com` (read/write), `.cub` (load + Marching Cubes isosurface + WBOIT transparency + dual-lobe MOs), and basic `.log` reader (final geometry, opt steps, SCF energy, harmonic vibrations + IR plot + mode animation).
4. **Basic Gaussian Input Generator:** Charge/Multiplicity, Job Type (`Opt`, `Freq`, `Opt+Freq`, `SP`), Method/Basis/Solvent/Link 0 + live `.gjf` preview & save.

*Why this MVP?* Computational chemists without a local Gaussian GUI on macOS/Linux/student laptops can immediately build molecules, inspect `.log` vibrations/geometries, render publication-grade `.cub` orbital surfaces, and generate clean `.gjf` files for HPC clusters.

---

## T. Unresolved Questions & Technical Risks

| Risk / Question | Severity | Impact | Mitigation / Resolution Path |
|---|---|---|---|
| **GPUI API Churn & `wgpu` Interop** | **High** | Upstream `gpui` lacks stable `crates.io` semver guarantees and mixes native Metal/DX12/wgpu backends | Mandatory Phase 2.1 prototype gate; fallback to `egui`/`eframe` + `egui_wgpu` or `iced` if blocked |
| **GPUI / Zed Licensing Hygiene** | **High** | Zed repository mixes Apache-2.0 (`gpui`) and GPL-3.0 (editor crates) | Audit `Cargo.lock` with `cargo-deny` before writing UI code; ensure permissive-compatible dependency tree |
| **Proprietary Clean Force Field & Fragment Library Differences** | **Medium** | GaussView's internal `Clean` behavior and exact fragment coordinates are unverified without native inspection | Implement standard open UFF parameters (`Clean`) and RDKit/PubChem-derived open fragment geometries |
| **Gaussian `.log` Dialect Variations** | **High** | Gaussian 03/09/16 revisions vary formatting slightly across `Freq=Anharmonic`, `Vibro`, `ONIOM`, `PBC`, and `TD-DFT` | Build modular section-based state-machine parser; collect broad public `.log` test fixtures from community/educational repos |
| **Unverified Edge Features (`ORD`, `PCM Cavity` mesh, `.gfrq`)** | **Medium** | Exact Gaussian `.log` formatting for ORD tables and PCM tesserae was not verified against live output samples | Keep marked `Unverified` in `FEATURE_INVENTORY.md`; request user-supplied sample `.log` outputs before implementing parsers |
| **Binary `.chk` Dependency** | **Low (By Design)** | Cannot read `.chk` without Gaussian's external `formchk` | Explicitly invoke external `formchk` when configured; prompt user clearly when absent |

---

## Phase 1 Technical Review

1. **Architecture Strengths:** Strict separation of `molecule-model` / `molecular-geometry` from UI and GPU layers ensures testability, CLI/headless automation, and immunity to UI framework changes. GPU-instanced raycasted impostors + WBOIT solve both 100k-atom biomolecule performance and nested transparent orbital rendering cleanly.
2. **Identified Architecture Weaknesses:**
   - **GPUI Dependency Risk:** Choosing GPUI over `egui`/`iced` trades ecosystem stability for modern aesthetics and speed. The Phase 2.1 prototype gate MUST be enforced strictly so the project doesn't sink months into custom OS texture-sharing shims.
   - **Gaussian-Centric vs. Multi-Engine Model:** While the spec targets GaussView 6 workflows, coupling `CalculationResultSet` too tightly to Gaussian terminology (e.g., `Link0`) could hinder future ORCA/Psi4 support. **Fix before Phase 2:** keep `gaussian-io` strictly isolated behind `external-engine-adapter` and keep `CalculationResultSet` engine-neutral.
3. **Missing / Deferred Specifications:**
   - Exact **Gaussian `.log` sample fixtures** for Anharmonic, Vibronic, ORD, and PCM cavity tesserae are not yet in the workspace.
   - **Direct Printing (`File => Print`)** is intentionally deferred in favor of high-DPI PNG/TIFF/SVG figure export.
4. **Open Decisions Required Before Phase 2 Approval:**
   1. Confirm preferred license for the open-source workbench (e.g., `Apache-2.0` or `MIT` or `GPL-3.0`).
   2. Confirm whether to proceed with the **GPUI + `wgpu` Phase 2.1 prototype gate** (with `egui` + `wgpu` as pre-approved fallback if GPUI interop stalls).
   3. Confirm whether any user-supplied public sample `.log`/`.fchk`/`.cub` files are available for parser fixture validation.
