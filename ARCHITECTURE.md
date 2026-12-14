# System Architecture & Platform Feasibility Assessment

This document covers **Sections M, N, O, and P** of the Phase 1 architectural specification.

---

## M. Proposed Rust Application Architecture

### 1. Design Principles

1. **Strict Separation of Concerns:**
   - **Domain & Chemistry Core (`molecule-core`, `molecule-model`, `molecular-geometry`)** has **zero** UI (`gpui`) or GPU (`wgpu`) dependencies and compiles cleanly in headless CLI/server tests.
   - **File Parsers (`structure-io`, `gaussian-io`, `gaussian-output-parser`, `volumetric-data`)** depend only on `molecule-model` and standard Rust data crates (`serde`, `nom`/`winnow` or `memchr`).
   - **Rendering (`molecular-renderer`, `molecular-visualization`)** consumes immutable render-snapshot views of molecular/volumetric state and produces `wgpu` draw calls or CPU-rasterized fallbacks.
   - **External Calculation Execution (`external-engine-adapter`, `job-manager`)** runs isolated async/background subprocesses and never embeds quantum chemistry solvers.
2. **Engine Independence:** The workbench remains fully functional for building, editing, and visualizing structures, cube files, spectra, and logs even when Gaussian or any external engine is absent.
3. **Independent Open Source:** Zero proprietary assets, icons, or decompiled logic are used; built as an independent implementation based on published literature and open-source reference programs.

### 2. Cargo Workspace Layout

```text
openqb/
├── Cargo.toml                  # Workspace manifest, shared dependency pins, lints
└── crates/
    ├── openqb/                 # Binary entrypoint, CLI args, tracing init, app bootstrap
    ├── app-shell/              # GPUI windows, menus, docking panels, keybindings, action dispatch
    ├── molecule-core/          # Periodic table data, atomic radii/masses, units (Bohr/Å, Hartree/eV)
    ├── molecule-model/         # Molecule, MoleculeGroup, Atom, Bond, PBC UnitCell, ONIOM, SelectionSet
    ├── molecule-builder/       # Fragment library, placement, grafting, valence H, rebond
    ├── molecular-geometry/     # Internal coords, SmartSlide transforms, Z-matrix, Clean minimizer, Symmetry
    ├── molecule-editor/        # Undo/Redo command engine, AtomList, RedundantCoords, Connection alignment
    ├── molecular-selection/    # Query parser, spatial/residue/SMARTS-lite selection evaluation
    ├── volumetric-data/        # Cube grid store, marching cubes/squares, trilinear mapping, cube math
    ├── molecular-orbitals/     # MO energy diagrams, spin/occupancy state, active-space selection
    ├── spectra-viewer/         # IR/Raman/NMR/UV-Vis/VCD/ORD broadening, Mixture Editor, Opt/IRC/Scan plots
    ├── vibration-viewer/       # Normal mode parsing, mode table, frequency scaling, isotopologue mass shift
    ├── molecular-animations/   # Keyframe/trajectory/harmonic interpolation timeline controller
    ├── molecular-visualization/# Display styles, color schemes, labels, visibility filters -> SceneGraph
    ├── molecular-renderer/     # wgpu device, impostor sphere/cylinder shaders, OIT isosurfaces, GPU picking, CPU fallback
    ├── structure-io/           # XYZ, PDB/mmCIF (via pdbtbx), MOL/SDF, MOL2, CIF parsers/writers
    ├── gaussian-io/            # .gjf/.com route AST, Link0/Method/Solvation/PBC builders & parser
    ├── gaussian-output-parser/ # Streaming .log/.fchk parser (SCF, Opt, IRC, Scan, Freq, NMR, TD-DFT, NBO)
    ├── external-engine-adapter/# EngineAdapter trait + Gaussian/formchk/cubegen/cubman adapters + future engines
    ├── job-manager/            # Background job queue, process supervision, live log tailing, cancellation
    ├── project-manager/        # Lossless .oqb workspace serialization & dirty-state tracking
    ├── image-export/           # Offscreen MSAA PNG/TIFF, SVG plot export, frame sequence / video pipe
    └── preferences/            # User settings, themes, color palettes, calculation schemes
```

### 3. Data Flow & Threading Model

```text
┌─────────────────────────────────────────────────────────────────────────┐
│ GPUI Main Thread (UI Layout, Input Events, Canvas/Plots, Viewport Host) │
└───────┬──────────────────────────┬──────────────────────────┬───────────┘
        │ Commands (Undoable)      │ RenderSnapshot (Arc)     │ Job Requests
        ▼                          ▼                          ▼
┌───────────────────┐    ┌─────────────────────┐    ┌─────────────────────┐
│ Editor/Model Store│    │ wgpu Render Thread/ │    │ Background Worker   │
│ (Rayon for Clean, │    │ Pass (Impostors,    │    │ Pool (Tokio/Rayon:  │
│  Rebond, Cube,    │    │  Isosurfaces, Pick  │    │  File I/O, Parsing, │
│  Marching Cubes)  │    │  Buffer, Offscreen) │    │  External Engines)  │
└───────────────────┘    └─────────────────────┘    └─────────────────────┘
```

- **UI responsiveness:** Heavy operations (`Clean`, `Rebond`, Marching Cubes extraction, `.log`/`.fchk`/`.cub` parsing, external job execution) NEVER block the GPUI main thread. They run on a `rayon` CPU pool or `tokio` async supervisor and emit typed progress/completion events to the UI store.

### 4. Candidate Crate Evaluation Policy

| Crate | Purpose | Maturity / Risk Assessment | License |
|---|---|---|---|
| `gpui` (Zed) / `gpui-ce` | Desktop UI shell | High visual quality & speed, **high API churn / crates.io fragmentation risk** (see Section N). Prototype required first. | Apache-2.0 / GPL-3.0 check required per component! *(Note: Zed's `gpui` is Apache-2.0 while Zed editor crates are GPL-3.0 — verify exact crate license before pinning.)* |
| `wgpu` | Cross-platform 3D GPU & compute | Industry standard in Rust; Vulkan/DX12/Metal/GLES backends; mature, active maintenance. | MIT OR Apache-2.0 |
| `glam` | 3D rendering math (`Vec3`, `Mat4`, `Quat`) | SIMD-accelerated, de-facto standard with `wgpu`. | MIT OR Apache-2.0 |
| `nalgebra` | Dynamic matrices, SVD, eigensolvers (Inertia tensor, Kabsch alignment, Clean minimizer) | Mature, pure Rust, supports arbitrary `DMatrix`. | Apache-2.0 |
| `pdbtbx` | PDB & mmCIF structural parsing/writing | Mature, actively maintained Rust bio-structure crate with `rstar` spatial index integration. | MIT OR Apache-2.0 |
| `rstar` | R-tree spatial indexing (picking, rebond, neighbor search) | Mature, zero-unsafe-heavy pure Rust R-tree. | MIT OR Apache-2.0 |
| `rayon` | Data-parallel CPU compute (Marching Cubes, rebond, broadening) | Standard Rust data-parallelism crate. | MIT OR Apache-2.0 |
| `serde`, `serde_json`, `toml` | Serialization for `.oqb` projects & preferences | Standard Rust serialization stack. | MIT OR Apache-2.0 |
| `tracing`, `tracing-subscriber` | Structured diagnostics & performance spans | Standard Rust observability stack. | MIT |
| `thiserror`, `anyhow` | Library typed errors vs app-boundary errors | Standard Rust error handling. | MIT OR Apache-2.0 |
| `memmap2` / `nom` or `winnow` | Large `.cub` / `.fchk` / `.log` streaming parsing | Careful bounds/safety audit required for `memmap2` on mutable files (prefer buffered `BufReader` + `memchr` by default). | MIT OR Apache-2.0 |

---

## N. GPUI and `wgpu` Feasibility Assessment

### 1. Current Technical Reality (Verified via Public Sources)

1. **GPUI Distribution & Stability:**
   - Upstream `gpui` is developed inside `zed-industries/zed` primarily for Zed. Official semantic releases on `crates.io` have historically lagged, leading to community packaging (`gpui-unofficial`, `gpui-ce`, `gpui-component`).
   - **Backend Evolution:** Upstream GPUI originally used platform-native Metal (macOS), DirectX (Windows), and `blade-graphics` (Linux), and in 2026 migrated its Linux backend from `blade` to `wgpu` + `winit` (Zed PR #46758) for Wayland/NVIDIA stability. Community forks (`gpui-wgpu`) expose a unified `wgpu` renderer across platforms.
2. **The 3D Viewport Interop Problem:**
   - GaussView's centerpiece is an interactive, high-FPS, MSAA/OIT 3D molecular viewport with GPU picking, multi-view windows, and immediate mouse responsiveness.
   - Embedding a custom `wgpu` 3D pipeline inside GPUI has **two viable technical patterns**, both with real engineering complexity:
     - **Option A (Unified `wgpu` Backend / Shared Device):** Use `gpui-wgpu` (or upstream GPUI where `wgpu` is exposed) so the 3D molecular renderer renders to an offscreen `wgpu::Texture` on the **exact same `wgpu::Device`/`Queue`**, then registers that texture with GPUI's `Paint` / custom element quad. Zero CPU readback, zero cross-API texture sharing!
     - **Option B (Native Platform Interop / Child Surface):** When GPUI uses Metal on macOS or DX12 on Windows while our renderer uses `wgpu`, share textures via `IOSurface` (macOS), `IDXGIResource` shared handle (Windows), or `DMA-BUF` (Linux) — or host an OS child window (`raw-window-handle`) inside a reserved viewport rect. Option B introduces severe OS-specific synchronization, DPI scaling, popup z-ordering (menus/tooltips overlapping the 3D viewport!), and focus bugs.
3. **Other Scientific UI Gaps in GPUI:**
   - GPUI excels at text, lists, command palettes, and Flexbox/Taffy panels, but lacks built-in scientific data-grid editors (`Atom List`, `Redundant Coordinates`), scientific 2D plots (`IR/UV-Vis/NMR`), and multi-window MDI/docking ergonomics out of the box (though `gpui-component` helps with tables/tabs/sliders).

### 2. Feasibility Verdict & Prototype Gate

- **Feasibility Rating:** **Medium-High with Prototype Gate.**
- **Mandatory Phase 2 Gate (Before Committing Full UI):** Build a minimal standalone cross-platform prototype (Windows DX12, Linux Vulkan/Wayland+X11, macOS Metal) verifying:
  1. Custom `wgpu` 3D triangle/sphere-impostor viewport embedded inside a GPUI split-pane layout with **zero CPU readback**.
  2. Context menus, dropdowns, and tooltips rendering **above** the 3D viewport without z-order clipping.
  3. High-DPI resize, multi-window opening, and 60+ FPS orbit interaction.
  4. Licensing audit of the exact `gpui` crate version pinned (ensuring Apache-2.0/MIT compatibility).
- **Pre-approved Fallback Plan (If GPUI Prototype Fails Any Gate):** `egui` (`eframe` + `egui_dock` + native `egui_wgpu` custom `Callback` render pass) or `iced` (`iced_wgpu` `Shader` widget), both of which share a native `wgpu::Device` first-class across Windows/Linux/macOS with zero cross-API interop.

### 3. Phase 2.1 Prototype Gate Outcome (Verified)

- **Result:** **Fallback Executed -> `eframe` (`0.37.0`) + `egui-wgpu` (`0.37.0`) + `egui_dock` (`0.22.0`) + `egui_extras` (`0.37.0`) + `egui_plot` (`0.38.0`).**
- **Observed Evidence:**
  - `gpui v0.2.2` on crates.io uses `blade-graphics` / native backends without a cross-platform `wgpu` surface embedding API.
  - `gpui-ce v0.3.0` (`src/elements/surface.rs`) explicitly guards `SurfaceSource::Texture` to Linux, FreeBSD, macOS (`custom-gpu`), and WASM — **Windows is excluded** (only `WindowsScreenCaptureFrame` is compiled on `target_os = "windows"`), failing the cross-platform zero-copy `wgpu` viewport requirement.
  - `eframe` + `egui-wgpu` + `egui_dock` are MIT / Apache-2.0 licensed, share a single native `wgpu 30.0.2` device across Windows, Linux, and macOS via `egui_wgpu::CallbackTrait`, and provide native docking, virtualized tables, and interactive 2D scientific plotting.

---

## O. Windows, Linux, and macOS Compatibility Assessment

| Dimension | Windows (`x86_64`, `aarch64`) | Linux (`x86_64`, `aarch64`) | macOS (`aarch64` Apple Silicon, `x86_64`) |
|---|---|---|---|
| **Primary `wgpu` Backend** | DirectX 12 (fallback: Vulkan) | Vulkan (fallback: GLES3/OpenGL on older drivers) | Metal |
| **Windowing / Display Server** | Win32 + DirectWrite | Wayland & X11 (`xkbcommon`, `fontconfig`) | Cocoa / AppKit + CoreText |
| **Multi-Window & Floating Palettes** | Native Win32 top-level windows | Wayland subsurfaces/xdg-toplevel (Wayland restricts global window positioning — **must use single-window docking as primary mode**, floating windows optional!) | Native `NSWindow` |
| **External Gaussian Binaries** | `g16.exe` / `g16w.exe`, `formchk.exe`, `cubegen.exe` (CRLF paths, spaces in `C:\G16W\`) | `g16`, `formchk`, `cubegen` (POSIX signals `SIGTERM`/`SIGKILL`, `GAUSS_SCRDIR`, `LD_LIBRARY_PATH` / `g16.profile`) | `g16`, `formchk`, `cubegen` (POSIX signals, Apple Silicon Rosetta/native binary detection) |
| **HiDPI Scaling** | Per-monitor DPI (`WM_DPICHANGED`, fractional 125%/150%) | Fractional Wayland scaling (`wp_fractional_scale_v1`) | Retina 2x backing scale factor |
| **CPU Fallback Rendering** | WARP software DX12 / `wgpu` software adapter | Mesa `llvmpipe` Vulkan software rasterizer | Software/CPU raycast or `softbuffer` fallback if Metal headless unavailable |
| **CI Build & Verification** | `windows-latest` (`x86_64-pc-windows-msvc`); ARM64 cross-compile + test when runner available | `ubuntu-latest` (`x86_64-unknown-linux-gnu`); `aarch64` cross-build (`cross`) | `macos-latest` (`aarch64-apple-darwin`) |

> [!WARNING]
> **Wayland Window Placement Constraint:** GaussView 6 on Windows/X11 opens dozens of independent floating windows (Control Panel, Builder, View 1..N, Gaussian Setup, Summary, Spectra). On **Linux Wayland**, clients cannot programmatically position or tile top-level windows! Therefore, our architecture **must default to a unified dockable workspace** (like modern scientific/CAD IDEs) with *optional* popped-out secondary OS windows, guaranteeing identical workflow ergonomics on Wayland, Windows, and macOS.

---

## P. Memory & Rendering Performance Strategy (Summary)

Full GPU pipeline details are in [RENDERING_ARCHITECTURE.md](RENDERING_ARCHITECTURE.md). Key architectural targets:

1. **Zero-Tessellation Molecular Primitives:** Render atoms and bonds as **GPU-instanced billboard/box raycasted sphere and cylinder impostors** (2 triangles per atom, 12 triangles/bounding prism per bond) rather than high-poly triangle meshes. A 100,000-atom biomolecule requires only ~3.2 MB of GPU instance data (`32 B/atom`) and renders at 60+ FPS with pixel-exact silhouette curvature and analytic normals.
2. **Spatial Acceleration:** Use `rstar` R-trees for fast covalent rebonding ($O(N \log N)$ instead of $O(N^2)$), neighborhood queries, and CPU fallback picking.
3. **Volumetric Streaming & Sparse Chunking:** Store volumetric `.cub` scalar fields in contiguous `Vec<f32>` (4 bytes/voxel instead of 8 bytes `f64` after parsing, saving 50% RAM; e.g., a $256^3$ cube is 67 MB instead of 134 MB) and run block-parallel **Rayon Marching Cubes** on active non-empty $16^3$ chunks (min/max block bounds allow skipping 85–95% of empty grid space).
4. **Copy-on-Write Undo Snapshots:** Large PDB edits use structural sharing (`Arc<[Atom]>`) or delta commands so undo stacks don't duplicate 100k-atom arrays on every selection or single-atom move.
