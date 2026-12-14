# Known Limitations & Scope Boundaries

## 1. Deliberate Architectural Boundaries (Out of Scope)

This application is an **open-source (MIT) molecular workbench and external engine frontend**. By design, it **never** implements:
- Quantum chemistry computational engines (Hartree-Fock, DFT, MP2, CCSD, SCF cycles, 2-electron integral engines, or CUDA quantum chemistry kernels).
- Proprietary Gaussian binary checkpoint (`.chk`) reverse-engineered readers. Opening a `.chk` invokes a user-configured external `formchk` binary to produce `.fchk`; standalone `.fchk` and `.cub` files work directly without Gaussian installed.
- Proprietary GaussView icons, artwork, fragment libraries, or decompiled native code.

## 2. Reference Verification Gaps

- **Outer Installer Only:** The supplied reference artifact (`GaussView_6.0.16_win64.exe`) is an unextracted 32-bit NSIS v2.46 installer; internal GaussView DLLs and UI binaries were not extracted or decompiled.
- **Pure-Rust 3D Cube / Orbital / ESP Evaluator (`molecular-orbitals::cube_gen`):** Any `.fchk` with basis-shell data (`Shell types`, exponents, contractions, MO coefficients, `Total SCF Density`) natively generates 3D **Molecular Orbitals**, **Electron Density**, **Spin Density**, and **Analytical Electrostatic Potential (`ESP`)** `.cub` grids on Rayon worker threads without needing external `cubegen` or Gaussian.
- **OpenQC Containment & Output Labels:** When targeting OpenQC in Calculation Setup, `NMR` is disabled for DFT methods (RHF NMR only, using common gauge origin rather than GIAO) and `D3(BJ)` dispersion is disabled. Unvalidated OpenQC methods (`CCSD(T)`, `CASSCF`, `SMD`, `Anharmonic`, `Raman`, `IRC`, `QST2/QST3`, `ECP/GenECP`, `CIS`/`TD-DFT`, HF `NMR`, `NBO`-style) display an `EXPERIMENTAL` badge. `gaussian-output-parser` accepts both `"Standard orientation:"` and `"Final orientation (input frame; not reoriented):"`.
- **PCM Solvation Cavity & ORD/ECD (`volumetric-data::pcm_cavity`, `gaussian-output-parser::log`, `spectra-viewer`):** OpenQB parses Gaussian PCM cavity summaries (`Solvent`, cavity area & volume), TD-DFT Rotatory Strengths (ECD), and Optical Rotation Dispersion (`ORD` `[Alpha]`) tables, and generates smooth pure-Rust VDW + solvent-probe PCM cavity & charge-mapped surfaces in real time.

## 3. Platform & Export Notes

- **UI Framework Decision:** Following the Phase 2.1 UI prototype gate (`gpui` lacked built-in Windows/cross-platform `wgpu` surface embedding), the desktop shell is implemented on `eframe` + `egui` + `egui_dock` + `egui_wgpu` + `egui_plot` over `wgpu 30`.
- **Hardware Power & Clock Telemetry (`job-manager::telemetry`):** Execution telemetry reports appended to job `.log` files read real OS/GPU metrics (`nvidia-smi` for GPU clocks/VRAM/Watts/Joules, Linux RAPL `/sys/class/powercap` for CPU Joules/Watts when readable, OS CIM/`/proc`/`tasklist` for CPU core counts and RAM) and explicitly report `N/A (sensor unavailable)` for any counter not exposed without elevated privileges (such as Windows CPU package Watt counters without an MSR kernel driver).
- **Cross-Platform Verification:** Tested locally on Windows (`x86_64`) including headless `wgpu` rendering and OS process-tree job cancellation. Linux (`llvmpipe` / X11 / Wayland) and macOS (`x86_64` / `aarch64` Metal) builds and installers (`.zip`, `.tar.gz`, `.deb`, `.dmg`) are built automatically via [ci.yml](.github/workflows/ci.yml) and [release.yml](.github/workflows/release.yml).
- **Linux Wayland Multi-Window Positioning:** Wayland restricts programmatic OS window placement; `preferences::detect_wayland_session()` automatically switches Linux Wayland sessions to `unified_single_window` (`egui_dock` unified workspace), also toggleable anytime in **Preferences -> Theme & Zed UI**.
- **Raster, Animated GIF & Video Export (`image-export`):** High-DPI (`2560x1440` / `3840x2160`) offscreen `wgpu` PNG export, publication SVG export (MO diagrams & spectra), **pure-Rust multi-frame Animated GIF89a** (`export_animation_gif_with_device`), and numbered PNG sequence export work natively with zero external tools; optional `.mp4` encoding (`export_mp4_with_ffmpeg`) invokes external `ffmpeg` when present on `PATH`.
