# Changelog

All notable changes to **OpenMV** are documented in this file.

## [v0.2.1] - 2026-12-08

### Added & Improved
- **Theme System & Preferences Redesign (`preferences`, `app-shell`)**:
  - Added 6 new built-in themes (`Nord`, `Dracula`, `Gruvbox Dark`, `Solarized Dark`, `Solarized Light`, `Catppuccin Mocha`) alongside `One Dark`, `One Light`, and custom Zed `.json` theme import.
  - Rebuilt the Preferences window (`prefs_ui.rs`) with a framed category sidebar, visual theme swatch cards, and `egui::Grid`-aligned Keymap, OS window toggles, Display Format, Building & Clean, and External Engine readiness rows.
- **Surfaces, Builder & Periodic Table UI Polish (`app-shell`)**:
  - Redesigned `Surfaces & Volumetric Contours` (`surfaces_ui.rs`), `Job Manager & Cluster Backends` (`jobs_ui.rs`), and `Calculation Setup` (`calc_setup_ui.rs`) into structured bordered Zed-style cards and tabs.
  - Made the 18-column Periodic Table (`periodic_table_ui.rs`), rotatable `3D Preview`, and aligned `Structure Actions` grid fully responsive across minimized/compact (`480 px+`), standard windowed, and full-screen layouts without clipping.
- **3D Labels, Partial Charge & ONIOM Shading (`molecular-visualization`, `molecular-renderer`, `app-shell`)**:
  - Added WCAG contrast-backed obsidian capsule pills (`14.5 px` bold) for readable element/atom labels on light and dark backgrounds.
  - Calibrated diverging Partial Charge shading, added Pauling electronegativity fallback charges when QM charges are absent, and improved Mulliken charge loading from `.fchk`.
  - Updated ONIOM layer colors (`High`/`Medium`/`Low`), added a viewport `ONIOM Layers` legend card, and added batch `Auto Core H/L`, `Sel -> High`, `Sel -> Med`, `Sel -> Low`, and `Clear ONIOM` actions in Atom List Editor.
- **Fast Live Log Streaming, Multi-Group Tabs & Hardware Telemetry (`job-manager`, `app-shell`)**:
  - Replaced full-file log reloads with 33 ms incremental byte-offset streaming, fixed Log Viewer tab locking (`AutoFollowJob`, `Input Deck`, `Opened File`), fixed `Open Log` / `Open .fchk` / `Cube...` job actions, and added non-blocking `OPENMV EXECUTION TELEMETRY & BENCHMARK REPORT` blocks appended to completed/cancelled job `.log` files.
  - Made clicking any `G1..Gn` entry in **Windows -> Show Molecule Groups** open that molecule group immediately in a new `G{group}:M{frame}:V{view}` 3D viewport tab next to the active tab.
- **Parsers, Cluster Artifact Pull, Nucleobases & Native Installers**:
  - Added native ORCA `.out` parser, Gaussian `.esp` grid/charge parser, automatic Kubernetes Pod artifact pull (`kubectl cp`) + auto-load, planar Purine/Pyrimidine nucleobase templates (`DA`, `DG`, `DC`, `DT`, `RU`), and Linux `.deb` + macOS `.dmg` release packaging.
- **Typography Cleanup**:
  - Removed all em dashes (`U+2014`) across Rust source files (`crates/**/*.rs`).

## [v0.2.0] - 2026-12-07

- Added pure-Rust Rayon `.fchk` GTO evaluator (`MOs`, `Total Density`, `ESP`, `Spin Density`), PCM solvation cavity surfaces, ECD/ORD/VCD spectra, animated GIF89a/TIFF/PNG-sequence/MP4 export, Wayland unified dock fallback, engine auto-detection, and live Kubernetes/Slurm execution.
