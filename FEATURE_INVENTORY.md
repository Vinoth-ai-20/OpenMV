# GaussView 6 Feature Inventory & Parity Matrix

This inventory catalogs standard computational chemistry workbench workflows and maps each capability to its independent implementation based on published literature and open-source reference programs in the OpenQB Rust workbench.

> **Status Vocabulary:** `Not investigated` | `Investigating` | `Specified` | `Implementing` | `Implemented` | `Tested` | `Validated` | `Deferred` | `Unsupported`

---

## Master Feature Matrix

### A. Main Application Interface

| Feature | Reference Evidence | Planned Implementation | Status | Tests |
|---|---|---|---|---|
| Main Control Panel & Menu Bar (`File`, `Edit`, `View`, `Calculate`, `Results`, `Windows`, `Help`) | Documented (`gv6.pdf`, `gaussian.com`) | `app-shell`: dockable `egui_dock` workbench, `File/Edit/View/Tools` menus | Implementing | Compiled (`app-shell`) |
| Molecule Groups & Multi-Document Management | Documented (`File => New => Create Molecule Group`) | `molecule-model` + `app-shell`: `MoleculeGroup` container holding ordered `Molecule` frames | Implemented | `project_json_roundtrip` |
| Multiple Simultaneous Views & Synchronized Cameras | Documented (`View` windows, `Windows` menu) | `molecular-renderer` + `app-shell`: independent or camera-linked `Viewport3D(id)` dock tabs | Implemented | `cargo build --bin openqb` |
| Inquire Mode (Distance, Angle, Dihedral Readout) | Documented (`Inquire` builder button) | `molecular-renderer` + `molecular-geometry`: atom ray-pick & 2/3/4-atom distance/angle/dihedral HUD readout | Implemented | `water_zmatrix_and_geometry` |
| Application Preferences (`Colors`, `Display Format`, `File/Directory`, `Job Setup`, `Vibrations`, `Clean`, `Movie`, `Image`) | Documented (`File => Preferences`) | `preferences`: versioned TOML config with display & calculation schemes | Implemented | `preferences_toml_roundtrip` |
| Undo / Redo Stack | Documented (`Edit => Undo/Redo`) | `molecule-editor`: `UndoHistory` command-pattern stack per `MoleculeGroup` | Tested | `undo_redo_roundtrip` |
| Context Menus & Keyboard Shortcuts | Documented (`gv6.pdf`) | `app-shell` + `preferences`: viewport hit-test context menus + customizable TOML `KeymapPrefs` | Tested | `parses_custom_keymap_specs` |

### B. Molecular Builder

| Feature | Reference Evidence | Planned Implementation | Status | Tests |
|---|---|---|---|---|
| Element Palette & Hybridization Fragments | Documented (`Builder => Element Fragment`) | `molecule-builder`: periodic coordination templates (`c_tet`, `c_trig`, `c_lin`, `n_pyr`, `o_bent`, `m_oct`) | Tested | `graft_phenyl_and_saturate_hydrogens` |
| Ring Fragment Library | Documented (`Builder => Ring Fragment`) | `molecule-builder`: Cyclopropane, Cyclobutane, Cyclopentane, Cyclohexane chair, Benzene, Pyridine, Furan, Thiophene | Tested | `biological_nucleobase_templates_have_accurate_stoichiometry` |
| R-Group & Functional Group Library | Documented (`Builder => R-Group Fragment`) | `molecule-builder`: Methyl, Hydroxyl, Carboxyl, Amine, Nitro, Cyano, Phenyl + valence-aware grafting | Tested | `graft_phenyl_and_saturate_hydrogens` |
| Biological Fragments (Amino Acids & Nucleosides) | Documented (`Builder => Biological Fragment`) | `molecule-builder`: Glycine, Alanine & planar Purine/Pyrimidine Nucleobases (`DA`, `DG`, `DC`, `DT`, `RU`) | Tested | `biological_nucleobase_templates_have_accurate_stoichiometry` |
| Bond Creation, Deletion & Bond Order Editing | Documented (`Modify Bond`) | `molecule-editor` (`SetBondCommand`) + `SmartSlide` toolbar | Tested | `undo_redo_roundtrip` |
| Bond / Angle / Dihedral SmartSlides | Documented (`Modify Bond/Angle/Dihedral`) | `molecular-geometry` + `app-shell`: real-time rigid-subtree rotation/translation sliders with `Move Group` toggle | Implemented | `water_zmatrix_and_geometry` |
| Hydrogen Addition / Deletion | Documented (`Add Valence`) | `molecule-builder`: valence-aware explicit hydrogen saturation | Tested | `add_valence_fills_carbon` |
| Structure Clean (Geometry Regularization) | Documented (`Clean` broom tool) | `molecular-geometry::clean`: damped UFF-inspired structural minimizer respecting frozen atoms | Tested | `clean_relaxes_stretched_bond` |
| Automatic Rebond | Documented (`Rebond`) | `molecular-geometry::rebond`: covalent-radii spatial bonding | Tested | `xyz_multi_frame_roundtrip` |
| Point Group Symmetry Detection & Symmetrization | Documented (`Tools => Point Group`) | `molecular-geometry::symmetry`: inertia-tensor symmetry perception (`Tight`/`Medium`/`Loose`) | Tested (detection) | `water_zmatrix_and_geometry` (`C2v`) |
| Centroid Placement, Inversion & Positioning Tools | Documented (`gv6.pdf`) | `molecule-builder`: `place_centroid_dummy`, `invert_atoms` | Implemented | — |
| Newman Projections | Documented (`gv6.pdf` dihedral inspection) | `app-shell`: orthographic camera alignment along 2-atom bond axis | Implemented | — |

### C. Molecular Structure Editors

| Feature | Reference Evidence | Planned Implementation | Status | Tests |
|---|---|---|---|---|
| Atom List Editor | Documented (`Atom List`) | `app-shell/editors`: tabular edit of coordinates, freeze flag, ONIOM layer, selection | Implemented | — |
| Redundant Coordinate Editor | Documented (`Tools => Redundant Coordinates`) | `app-shell/editors` + `gaussian-io`: Freeze/Kill/Scan Bond/Angle/Dihedral/Cartesian + `.gjf` `ModRedundant` export | Implemented | — |
| Connection Editor (QST2/QST3 Atom Ordering) | Documented (`Tools => Connection Editor`) | `molecule-editor::connection` + `app-shell/editors`: frame correspondence check, index swap, auto-align | Implemented | — |
| Z-Matrix Editor | Documented (`gv6.pdf`) | `molecular-geometry::zmatrix` + `app-shell/editors`: bidirectional Cartesian <-> Z-matrix converter | Tested | `water_zmatrix_and_geometry` |
| Atom / Bond / Fragment / PDB Residue Selection & Filters | Documented (`Atom Selection`) | `molecular-selection` + `app-shell/editors`: element, PDB chain/residue, ONIOM, connected component, distance sphere | Tested | `selection_by_element_and_connected_component` |
| Crystal & Periodic Boundary Conditions (PBC / Crystal Editor) | Documented (`Tools => PBC`) | `molecule-model::UnitCell` + `structure-io` (`.cif`) + `gaussian-io` (`Tv` export) + `app-shell/editors` | Tested | `parse_sample_cif_and_mol2` |
| ONIOM Layer Editor | Documented (`Tools => Select Layer`) | `molecule-model::OniomLayer` + `Atom List` + `gaussian-io` (`H`/`M`/`L` export) | Implemented | — |
| Atom Groups (Fragments for Guess / Counterpoise) | Documented (`Tools => Atom Groups`) | `molecule-model` + `gaussian-io` + `app-shell/editors`: connected-component partitioning & `(Fragment=N)` round-trip | Tested | `roundtrips_fragment_group_assignments_in_gjf` |

### D. Molecular Visualization

| Feature | Reference Evidence | Planned Implementation | Status | Tests |
|---|---|---|---|---|
| Ball & Stick, Tube, Wireframe, Space-Fill (CPK), Multi-Order Bonds | Documented (`Display Format => Molecule`) | `molecular-renderer`: GPU-instanced sphere/cylinder impostors (`Single`/`Double`/`Triple`/`Aromatic`) + `ONIOM Mixed` in `wgpu` | Tested | `headless_wgpu_renders_nonempty_water_image` |
| Element / Charge / ONIOM Layer Coloring | Documented (`Preferences => Colors`, `Charge Distribution`) | `molecular-visualization`: CPK, calibrated diverging partial charge ramp + Pauling fallback, ONIOM layers & batch assignment | Tested | `charge_color_ramp_bounds`, `charge_fallback_and_contrast_badge_work_cleanly` |
| Atomic & Bond Length Labels | Documented (`View => Labels`, `Symbols`) | `molecular-renderer` + `app-shell`: projected screen-space labels (`Symbol`, `Index`, `El+Idx`, `Charge`, bond lengths) | Tested | `atom_label_formatting` |
| Hydrogens, Dummy Atoms, PBC Unit Cell & Vector Overlays | Documented (`View => Hydrogens`, `Dummy Atoms`) | `molecular-visualization` + `molecular-renderer`: display masks + 3D `LineList` pipeline for PBC `Tv` box, dipole & vib arrows, dummy octahedra | Implemented | `headless_wgpu_renders_nonempty_water_image` |
| Camera Controls (Orbit, Pan, Zoom, Center, Ortho/Perspective, Fog, Slab Clipping) | Documented (`Display Format => General`) | `molecular-renderer`: arcball camera, WGSL depth fog & view-space Z-slab clipping | Implemented | `headless_wgpu_renders_nonempty_water_image` |
| Selection Highlighting & Ray Picking | Documented (`gv6.pdf`) | `molecular-renderer`: ray-sphere click picking + selection tint highlight | Implemented | — |

### E. Scientific Surfaces & Volumetric Visualization

| Feature | Reference Evidence | Planned Implementation | Status | Tests |
|---|---|---|---|---|
| Isosurface Generation & Display (MO, Electron Density, Spin, ESP, NMR Shielding) | Documented (`Results => Surfaces/Contours`) | `volumetric-data` + `molecular-renderer`: Rayon-parallel Marching Cubes mesh extraction from `.cub` grids | Implemented | `parse_sample_cube_and_roundtrip` |
| Solid, Transparent & Wireframe Surfaces | Documented (`Display Format => Surface`) | `molecular-renderer`: two-sided Blinn-Phong `Solid`, back+front alpha `Transparent`, and `Wireframe` edge rendering (`wgpu`) | Implemented | `headless_wgpu_renders_nonempty_water_image` |
| Mapped Surfaces (e.g., ESP mapped onto Electron Density) | Documented (`New Mapped Surface`) | `volumetric-data`: trilinear interpolation (`sample_world_angstrom`) of scalar field B onto vertices of isosurface A + rainbow colormap | Implemented | `parse_sample_cube_and_roundtrip` |
| 2D Contour Planes & Volumetric Slices | Documented (`Surfaces/Contours`) | `volumetric-data` + `molecular-renderer`: axis-aligned Marching Squares (`extract_plane_contours`) rendered via `LineList` | Implemented | `parse_sample_cube_and_roundtrip` |
| Cube File I/O & Cube Arithmetic (Add, Subtract, Scale, Difference Density) | Documented (`Cube Actions`, `.cub`) | `volumetric-data`: ASCII `.cub` parser/writer (Bohr/Angstrom) + voxel subtraction (`subtract`) in Surfaces panel | Implemented | `parse_sample_cube_and_roundtrip` |
| External & Native Cube Generation (`cubegen` / Pure-Rust GTO) | Documented (`New Cube => cubegen`) | `external-engine-adapter` (`cubegen`) + `molecular-orbitals::cube_gen` (Rayon pure-Rust MO/Density/ESP `.fchk` evaluator) | Tested | `evaluates_methanol_density_mo_and_esp_quantitatively` |
| PCM Solvation Cavity Visualization | Documented (`gv6.pdf` PCM cavity) | `volumetric-data::pcm_cavity` + `gaussian-output-parser::log`: Rayon smooth cavity + charge map + PCM summary parser | Tested | `generates_smooth_pcm_cavity_and_extracts_closed_mesh` |

### F. Molecular Orbital Editor

| Feature | Reference Evidence | Planned Implementation | Status | Tests |
|---|---|---|---|---|
| MO Energy Level Diagram (Alpha/Beta, Occupied/Virtual) | Documented (`Tools => MOs`) | `molecular-orbitals` + `app-shell`: interactive energy ladder, degeneracy grouping, HOMO/LUMO gap, Alpha/Beta channels | Implemented | `mo_diagram_from_methanol_fchk` |
| Orbital Surface Preview & Selection | Documented (`MOs => Visualize`) | `molecular-orbitals` + `surfaces_ui`: clickable MO selection + `.cub` orbital phase (`+/-`) surface viewer (`cubegen` launch in Phase 6) | Partial (UI + `.cub`) | `mo_diagram_from_methanol_fchk` |
| Orbital Reordering & Active Space Selection (CASSCF) | Documented (`MOs => Permute`, `Guess=Permute`) | `molecular-orbitals`: swap orbital indices (`Guess=Permute` card) and `CAS(n,m)` active-space selection | Implemented | `mo_diagram_from_methanol_fchk` |
| MO Data & Diagram Image Export | Documented (`gv6.pdf`) | `molecular-orbitals`: crisp SVG vector export (`to_svg`) of MO diagram | Implemented | `mo_diagram_from_methanol_fchk` |

### G. Scientific Results Visualization

| Feature | Reference Evidence | Planned Implementation | Status | Tests |
|---|---|---|---|---|
| Calculation Summary Panel | Documented (`Results => Summary`) | `gaussian-output-parser` + Inspector UI: termination status, SCF energy, dipole moment, stoichiometry, `.fchk` summary | Implemented | `parse_example_water_freq_log`, `parse_example_water_freq_fchk` |
| Atomic Charges & Dipole Vector | Documented (`Results => Charge Distribution`) | `molecular-visualization` + `molecular-renderer`: Mulliken charge coloring + legend + 3D dipole arrow overlay | Implemented | `parse_sample_methanol_fchk` |
| Optimization Progress Plot | Documented (`Results => Optimization`) | `gaussian-output-parser` + `spectra_ui`: SCF/Opt convergence plot + multi-frame scrubbing | Implemented | `parse_example_water_opt_log_gz` |
| IRC Reaction Path Plot | Documented (`Results => IRC/Path`) | `spectra_ui`: IRC/Opt SCF progression trace linked to group frames | Partial | — |
| 1D & 2D Potential Energy Scan Plots | Documented (`Results => Scan`) | `spectra-viewer` + `graph_3d_ui` + `spectra_ui`: 1D PES scan & 3D `wgpu` PES heightfield visualizer | Implemented | `parse_example_water_freq_log` |
| Dynamics Trajectory Playback (BOMD / ADMP) | Documented (`Results => Trajectory`) | `app-shell` + `spectra_ui`: interactive multi-frame Play/Pause/FPS scrubber & GIF/MP4 movie export | Implemented | `encodes_valid_multi_frame_gif89a_stream` |

### H. Spectra & Vibrational Analysis Visualization

| Feature | Reference Evidence | Planned Implementation | Status | Tests |
|---|---|---|---|---|
| Vibrational Frequencies & Normal Mode Table | Documented (`Results => Vibrations`) | `gaussian-output-parser` + `vibration-viewer`: HPmodes & standard mode table with frequency scale factor | Implemented | `parse_example_water_freq_log` |
| Normal Mode 3D Animation & Displacement Vectors | Documented (`Vibrations => Start Animation`) | `molecular-renderer` + `app-shell`: sinusoidal normal mode animation + 3D displacement vectors | Implemented | `isotopologue_hessian_matches_fchk_and_shifts_deuterium` |
| IR, Raman, VCD Spectra | Documented (`Vibrations => Spectrum`) | `spectra-viewer` + `gaussian-output-parser`: Lorentzian/Gaussian stick + broadened IR, Raman & signed VCD (`Rot. str.`) curves + SVG export | Implemented (IR/Raman/VCD) | `harmonic_and_anharmonic_ir_spectra_from_anisole` |
| Anharmonic & Vibronic Spectra | Documented (`gv6.pdf` Anharmonic / Vibronic) | `spectra-viewer`: VPT2 `Fundamental Bands` anharmonic vs harmonic IR overlay | Implemented (Anharmonic) | `harmonic_and_anharmonic_ir_spectra_from_anisole` |
| NMR Chemical Shifts & Shielding Plot | Documented (`Results => NMR`) | `gaussian-output-parser` + `spectra-viewer`: GIAO shielding parser + TMS/custom reference shift spectrum | Implemented | `parse_synthetic_nmr_and_tddft_blocks`, `boltzmann_mixture_and_nmr_uv_vis` |
| UV-Visible / ECD Electronic Spectra | Documented (`Results => UV-VIS`) | `gaussian-output-parser` + `spectra-viewer`: TD-DFT `Excited State` + `Rotatory Strengths (R)` ECD parser & Gaussian broadening | Implemented (UV-Vis & ECD) | `parse_synthetic_ecd_ord_and_pcm_blocks` |
| Optical Rotation Dispersion (ORD) | Documented (`gv6.pdf` Optical Rotation) | `gaussian-output-parser` + `spectra_ui`: `[Alpha]` optical rotation parser & readout | Tested | `parse_synthetic_ecd_ord_and_pcm_blocks` |
| Isotopologue Comparison & Spectra Mixture Editor | Documented (`Plots => Mixture Editor`, Isotopologues) | `vibration-viewer` + `spectra-viewer`: `.fchk` mass-weighted Hessian Jacobi diagonalizer + Boltzmann-weighted mixture blending | Implemented | `isotopologue_hessian_matches_fchk_and_shifts_deuterium`, `boltzmann_mixture_and_nmr_uv_vis` |

### I. External Calculation Setup & Job Management

| Feature | Reference Evidence | Planned Implementation | Status | Tests |
|---|---|---|---|---|
| Gaussian Calculation Setup (Job Type, Method, Title, Link 0, General, Guess, NBO, Pop, PBC, Solvation, Additional Input) | Documented (`Calculate => Gaussian Calculation Setup`) | `gaussian-io` (`GaussianJobSpec`) + `calc_setup_ui`: typed route/keyword AST, QST2/QST3 multi-structure rendering, `Geom=Connectivity`, live preview, bidirectional sync | Implemented | `generates_route_connectivity_solvation_and_qst2` |
| Calculation Schemes & Defaults | Documented (`Calculate => Schemes`) | `preferences` + `calc_setup_ui`: reusable named method/basis/resource presets serialized in TOML | Implemented | `preferences_toml_roundtrip` |
| Quick Launch & Job Submission | Documented (`Quick Launch`) | `job-manager` + `calc_setup_ui`: one-click submit to configured external engine (`Gaussian` or `ORCA`) | Implemented | `submits_polls_and_tails_scf_output` |
| Current Jobs Monitor, Live Log Tail & Cancellation | Documented (`Calculate => Current Jobs`) | `job-manager` + `jobs_ui`: non-blocking subprocess monitor, live `.log` tail, SCF convergence plot, OS process-tree kill | Implemented | `submits_polls_and_tails_scf_output`, `cancels_running_process_tree` |
| External Utility Integration (`formchk`, `cubegen`, `cubman`, `freqchk`) | Documented (`gv6.pdf`) | `external-engine-adapter`: `ComputationalEngine` trait + `GaussianEngine` (`g16`/`formchk`/`cubegen`) + `OrcaEngine` | Implemented (`g16`/`formchk`/`cubegen`/`orca`) | `generates_gaussian_and_orca_inputs_from_shared_spec`, `builds_formchk_and_cubegen_arguments` |

### J. File Handling & Export

| Feature | Reference Evidence | Planned Implementation | Status | Tests |
|---|---|---|---|---|
| Molecular Formats (`.gjf`, `.com`, `.log`, `.out`, `.log.gz`, `.esp`, `.fchk`, `.cub`, `.pdb`, `.mol`, `.sdf`, `.xyz`) | Documented (`File => Open/Save`) | `structure-io` + `gaussian-io` + `gaussian-output-parser` + `volumetric-data` | Implemented (`.gjf`, `.log`/`.out`/`.gz`, `.esp`, `.fchk`, `.cub`, `.xyz`, `.pdb`, `.sdf`, `.cif`, `.mol2`) | `parse_example_water_sp_gjf`, `parse_example_water_freq_fchk`, `parse_example_water_freq_log`, `parses_example_water_esp_file`, `parse_example_water_opt_log_gz`, `parse_example_cube_and_roundtrip`, `xyz_multi_frame_roundtrip`, `parse_sample_cif_and_mol2` |
| Binary Checkpoint (`.chk`) Workflow | Documented (`formchk` bridge) | `external-engine-adapter` + `app-shell`: invoke user-configured `formchk` on `.chk` open (never parses binary `.chk` directly) | Implemented | `builds_formchk_and_cubegen_arguments` |
| Project Persistence (`.oqb` / workspace bundle) | Independent design | `project-manager`: lossless JSON workspace serialization | Tested | `project_json_roundtrip` |
| High-DPI Image & Movie Export (PNG, SVG, TIFF, MP4/GIF) | Documented (`File => Save Image / Save Movie`) | `image-export` + `spectra-viewer` + `molecular-orbitals`: offscreen `wgpu` PNG/TIFF + Animated GIF89a + PNG sequence + `ffmpeg` MP4 + SVG | Tested | `headless_wgpu_renders_nonempty_water_image`, `encodes_valid_multi_frame_gif89a_stream` |
| Printing | Documented (`File => Print`) | `image-export`: export high-resolution raster/PDF figure for OS print spooler | Deferred | — |

---

## Detailed Feature Specifications (Per-Feature Deep Dive)

To keep specifications readable while satisfying every required dimension per major feature (purpose, user interaction, data, UI, implementation, public docs, authorized observations, expected tests, complexity, confidence), detailed specifications are organized across:
- **Main UI, Builder (D), Structure Editors (E), MO Editor (H), Spectra/Vibrations (I), Results Viewer (J):** [UI_SPECIFICATION.md](UI_SPECIFICATION.md) & [MOLECULAR_DATA_MODEL.md](MOLECULAR_DATA_MODEL.md)
- **3D Display (F), Surfaces & Volumetric Data (G), Rendering Performance (P):** [RENDERING_ARCHITECTURE.md](RENDERING_ARCHITECTURE.md)
- **Calculation Setup & Job Management (K):** [EXTERNAL_ENGINE_INTEGRATION.md](EXTERNAL_ENGINE_INTEGRATION.md)
- **File Import/Export Matrix (L):** [FILE_FORMATS.md](FILE_FORMATS.md)
