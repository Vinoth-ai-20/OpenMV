# Known Limitations & Scope Boundaries

## 1. Deliberate Architectural Boundaries (Out of Scope)

This application is an **open-source (MIT) molecular workbench and external engine frontend**. By design, it **never** implements:
- Quantum chemistry computational engines (Hartree-Fock, DFT, MP2, CCSD, SCF cycles, 2-electron integral engines, or CUDA quantum chemistry kernels).
- Proprietary Gaussian binary checkpoint (`.chk`) reverse-engineered readers. Opening a `.chk` invokes a user-configured external `formchk` binary to produce `.fchk`; standalone `.fchk` and `.cub` files work directly without Gaussian installed.
- Proprietary GaussView icons, artwork, fragment libraries, or decompiled native code.

## 2. Reference Verification Gaps

- **Outer Installer Only:** The supplied reference artifact (`GaussView_6.0.16_win64.exe`) is an unextracted 32-bit NSIS v2.46 installer; internal GaussView DLLs and UI binaries were not extracted or decompiled.
- **Unverified Log Variants:** Features marked `Unverified` in [FEATURE_INVENTORY.md](file:///D:/Projects/GaussView-OSS/FEATURE_INVENTORY.md) (such as PCM solvation cavity mesh tesserae parsing and Optical Rotation Dispersion tables) require clean public sample output files to verify exact parser grammars before implementation.

## 3. Platform & Feature Notes

- **UI Framework Decision:** Following the Phase 2.1 UI prototype gate (`gpui` lacked built-in Windows/cross-platform `wgpu` surface embedding), the desktop shell is implemented on `eframe` + `egui` + `egui_dock` + `egui_wgpu` + `egui_plot` over `wgpu 30`.
- **Cross-Platform Verification:** Tested locally on Windows (`x86_64`) including headless `wgpu` rendering and OS process-tree job cancellation. Linux (`llvmpipe` / X11 / Wayland) and macOS (`aarch64` Metal) builds are defined in [ci.yml](file:///D:/Projects/GaussView-OSS/.github/workflows/ci.yml) and await runner verification when pushed to CI.
- **Linux Wayland Multi-Window Positioning:** Wayland restricts programmatic window placement; the workbench defaults to a unified dockable workspace.
- **Raster vs Video Export:** High-DPI (`2560x1440` / `3840x2160`) offscreen `wgpu` PNG export and publication SVG export (MO diagrams & spectra) work natively in pure Rust; `.mp4` movie encoding requires external tooling.
