# UI & Scientific Workflow Specification

This specification covers **Section 4A** (Main Application Interface) and **Sections D, E, F (Interaction), H, I, and J** of the Phase 1 functional specification.

> **Independent Design Principle:** Workflows are inspired by GaussView 6's proven scientific efficiency, while visual identity, iconography, docking layout, and styling are designed independently for cross-platform ergonomics (including Linux Wayland). No GaussView icons, screenshots, or UI artwork are copied.

---

## 1. Main Application Interface (Section 4A)

### Layout Architecture (Unified Dockable Workbench)
- **Top Menu Bar:** `File`, `Edit`, `View`, `Build`, `Tools`, `Calculate`, `Results`, `Windows`, `Help` + Quick Command Palette (`Ctrl/Cmd+K`).
- **Modular Dock Panels (Reorderable, Collapsible, Pop-out Optional):**
  - **Left Dock:** Molecule Hierarchy / Molecule Group Tree + Active Fragment Preview & Builder Toolstrip.
  - **Center Workspace:** Tabbed or Tiled 3D Molecular Viewports (`View 1..N`), synchronized or independent cameras, plus dockable Plot/MO/Table tabs.
  - **Right Dock:** Context-sensitive Inspector (Atom/Bond Properties, Display Format, Selection Filters, Surface/Contour Manager).
  - **Bottom Dock:** Job Monitor (`Current Jobs`), Log Tail Viewer, Measurement Readout Bar (`Inquire`).
- **Active Fragment Indicator:** Persistent widget showing the currently armed element/ring/R-group/biological fragment and its hot-atom attachment point (equivalent to GaussView's Current Fragment area).

### Multi-View & Molecule Group Workflows
- **Molecule Group:** A `MoleculeGroup` acts as a workspace container for one or more related structures (e.g., reactants/TS/products for QST2/QST3, optimization frames, conformers, or IRC points).
- **Single-View vs. Multi-View:** Users can scrub frames inside one viewport OR split/open multiple viewports displaying different frames or different rendering styles of the same frame, with an optional **Synchronize Camera** toggle (`Link Views`).
- **Context Menus & Mouse Map:**
  - **Left Click / Drag (Viewport):** Context-dependent on active tool (`Select`, `Build/Place`, `Inquire`, `Modify Bond/Angle/Dihedral`), or Orbit/Trackball when in `View` mode.
  - **Left Drag (Empty Space):** Trackball 3D rotation.
  - **Shift + Left Drag / Middle Drag:** Screen-plane XY translation (Pan).
  - **Right Drag / Scroll Wheel:** Dolly / Zoom (or Z-axis rotation on `Alt + Drag`).
  - **Right Click (on Atom/Bond/Background):** Context menu (`Select`, `Hide/Show`, `Center View`, `Modify Geometry`, `Display Format`, `Calculate`).

---

## D. Molecular Builder Workflow Analysis

### End-to-End Empty Workspace Construction Workflow
1. **Empty State -> First Fragment:** User opens a new Molecule Group (`Ctrl+N`), clicks the **Element Fragment** tool (default `Carbon (Tetrahedral)`), and clicks anywhere in the 3D viewport. The camera places the fragment at the focal plane ($z=0$ in view space), generating a methane-like tetrahedral template (`C` + 4 `H` valences).
2. **Iterative Grafting (Valence Replacement):** Selecting a functional group (e.g., `Phenyl` ring or `Carboxylic Acid` R-group) and clicking an existing terminal hydrogen replaces that `H` and aligns the new fragment's open valence vector along the cleaved bond axis with canonical bond distance.
3. **Ring Fusing & Spiro Attachment:** Clicking a bond (rather than a terminal atom) with a Ring fragment fuses the ring along the shared bond (e.g., benzene -> naphthalene); clicking an atom with double-valence or spiro mode creates spiro junctions.
4. **Bond & Valence Modification:** Switching to **Modify Bond** allows clicking two atoms to connect/disconnect them or cycle bond orders (`1`, `2`, `3`, `1.5 aromatic`).
5. **Geometry Adjustment (SmartSlide):** Clicking 2 atoms (**Modify Bond**), 3 atoms (**Modify Angle**), or 4 atoms (**Modify Dihedral**) opens a compact floating HUD slider (`SmartSlide`) with numeric entry and **Group Action Modes** (`Translate Atom` / `Translate Group` / `Rotate Group` / `Fixed`). Dragging the slider updates coordinates in real time at 60 FPS without mutating topology until slider release (single atomic Undo command).
6. **Structure Rationalization (`Clean` & `Rebond`):** Pressing **Clean** runs a background force-field/geometric regularization pass (`UFF`/`MMFF`-style constraints) to resolve steric clashes and distorted ring closures, while **Rebond** recalculates connectivity from covalent radii.

### Per-Feature Breakdown (Builder)

| Feature | What It Does | User Interaction | Data Requirements | UI Requirements | Implementation Requirements | Docs / Observations | Expected Tests | Complexity / Confidence |
|---|---|---|---|---|---|---|---|---|
| **Element, Ring, R-Group & Biological Palettes** | Inserts atoms with coordination geometry, rings, functional groups, amino acids, nucleosides | Palette popover / dock; click empty canvas or existing atom/bond | `FragmentTemplate` catalog (atoms, bonds, attachment vectors, hybridization, backbone N/C ports) | Visual 2D template grid + 3D preview thumbnail; termination selector (`Central`, `N-term`, `C-term`) for amino acids | Vector alignment via quaternion rotation + bond-length table lookup | Documented (`gv6.pdf`, `gaussian.com`); no proprietary library copied (build open-source fragment DB) | Unit test grafting orientation & peptide dihedral joins | Medium / High |
| **SmartSlide (Bond / Angle / Dihedral)** | Real-time interactive internal coordinate adjustment | Select 2, 3, or 4 atoms; drag slider or type exact value | Subtree partition (BFS from moving atom across broken bond) | Floating translucent HUD with slider, spinbox, `Fix` / `Rotate Group` / `Translate` toggles | Rodrigues axis-angle rotation for dihedral/angle; vector translation for bond; ring-closure warning | Documented (`gv6.pdf`) | Test bond length, angle ($0^\circ..180^\circ$), dihedral ($-180^\circ..180^\circ$) invariance of rigid subtrees | Medium / High |
| **Newman Projection Mode** | Aligns camera down a selected C–C (or A–B) bond axis for conformational inspection | Select 2 bonded atoms -> `View => Newman Projection` (or hotkey) | Bond axis vector $\vec{u} = \text{normalize}(r_B - r_A)$ | Orthographic lock + optional dihedral angle overlay arc | Snap camera forward vector to $\pm\vec{u}$; lock roll or sync with Dihedral SmartSlide | Documented (`gv6.pdf`) | Test camera view-matrix alignment & front/back atom projection | Low / High |
| **Clean & Rebond** | Regularizes distorted geometry (`Clean`) and recomputes bonds (`Rebond`) | Toolbar buttons (`Clean`, `Rebond`) | Covalent radii table, UFF-like bond/angle/torsion/vdW force terms, frozen-atom mask | Progress indicator for >500 atoms; cancelable background task | `rstar` spatial hash ($O(N \log N)$) for `Rebond`; L-BFGS / steepest-descent with Rayon force eval for `Clean` | Documented (`gv6.pdf`); exact proprietary Clean force field weights are *Unverified* (use standard UFF parameters) | Test distorted cyclohexane chair convergence & multi-fragment rebonding | High / Medium |
| **Point Group Symmetry** | Detects point group ($C_1, C_s, C_{2v}, D_{6h}, T_d, O_h$, etc.) and symmetrizes structure | `Tools => Point Group` dialog: tolerance dropdown, `Symmetrize`, `Constrain Symmetry` | Center of mass, inertia tensor eigenvalues/axes, symmetry operation generators | Live point-group badge (`D6h`), tolerance selector (`Tight`..`Very Loose`), constrain checkbox | Tolerance-based symmetry axis search + projection onto symmetry-adapted subspace | Documented (`gv6.pdf`) | Test $C_1 \to D_{6h}$ benzene, $T_d$ methane, $C_{2v}$ water across tolerances | High / Medium |
| **Centroid, Inversion & Positioning** | Places dummy/atom at centroid of selection; inverts chirality/coords; centers/aligns | Select atoms -> `Builder` actions or `Edit => Invert` | Selected atom indices, geometric centroid $\frac{1}{k}\sum r_i$ | Toolbar actions + coordinate translation/rotation dialog | Reflection across plane/point for inversion; PCA/Kabsch alignment | Documented (`gv6.pdf`) | Test chiral R/S inversion & centroid coordinate accuracy | Low / High |

---

## E. Geometry & Structure Editors Analysis

| Feature | What It Does | User Interaction | Data Requirements | UI Requirements | Implementation Requirements | Docs / Observations | Expected Tests | Complexity / Confidence |
|---|---|---|---|---|---|---|---|---|
| **Atom List Editor** | Spreadsheet view & bulk editing of all atoms | `Tools => Atom List`; edit cells directly, filter/sort, multi-row assign | `Vec<Atom>` + `MoleculeMetadata` (ONIOM layer, PDB residue, freeze flag, atom group, isotope) | Virtualized high-speed table (handles 100k+ rows), bidirectional highlight with 3D viewport | Column-filtered virtual scroll + batched Undo command on edit commit | Documented (`gv6.pdf`) | Test sorting, bulk layer assignment, and 10k-atom scroll responsiveness | Medium / High |
| **Redundant Coordinate Editor** | Defines internal coordinates (`Bond`, `Angle`, `Dihedral`, `Cartesian`) with actions (`Freeze`, `Kill`, `Scan`, `Add`) | `Tools => Redundant Coordinates`; pick atoms in 3D to auto-populate indices | `Vec<RedundantCoord>` (`kind`, `atom_indices`, `action`, `scan_steps`, `step_size`) | Table + 3D pick-to-fill button + Gaussian `ModRedundant` text preview | Validates non-degenerate atom indices and exports Gaussian `Opt=ModRedundant` block | Documented (`gv6.pdf`, `gaussian.com`) | Test `F`, `S`, `A`, `K` formatting and `.gjf` round-trip | Medium / High |
| **Connection Editor** | Aligns atom numbering across frames in a Molecule Group (critical for QST2/QST3 TS searches) | `Tools => Connection Editor`; view Reactant/Product side-by-side; click/swap atom indices or auto-match | `Vec<Molecule>` inside `MoleculeGroup` + atom permutation mapping $\pi$ | Split/multi-frame view with index labels & mismatch highlights (different element or connectivity) | Hungarian / graph-isomorphism heuristic auto-match + manual swap permutation preserving bonds | Documented (`gv6.pdf`) | Test atom permutation invariance & QST2 connectivity check | High / Medium |
| **Z-Matrix Editor** | Edits internal-coordinate Z-matrix representation (`R`, `A`, `D` variables & constants) | `Tools => Z-Matrix` or toggle in Atom List | `Vec<ZMatrixRow>` (`atom`, `ref1`, `dist`, `ref2`, `angle`, `ref3`, `dihedral`, `var_name`) | Interactive table with variable table (`Variables:` / `Constants:`) | Spanning-tree Z-matrix builder avoiding collinear singularities (auto-picks non-collinear refs) | Documented (`gv6.pdf`) | Test Cartesian <-> Z-Matrix round-trip within $10^{-6}$ Å | Medium / High |
| **Selection & PDB Residue Tools** | Selects/hides/displays subsets by atom, bond, fragment, element, PDB chain/residue, or distance | `Edit => Atom Selection` / `PDB Residue Selection` / viewport lasso | `SelectionSet` (RoaringBitmap / BitVec), `ResidueIndex`, spatial R-tree | Filter builder modal + quick-select chips (`Hide Hydrogens`, `Select Backbone`, `Within 5 Å`) | Boolean set operations (`Union`, `Intersect`, `Invert`) over `AtomId` sets | Documented (`gv6.pdf`) | Test residue query, distance sphere, and hide-state persistence | Medium / High |
| **PBC / Crystal Editor** | Builds/edits 1D/2D/3D periodic unit cells, space-group symmetry, and supercells | `Tools => PBC`; set lattice vectors $(a,b,c,\alpha,\beta,\gamma)$ or $3\times 3$ matrix, replicate supercell | `UnitCell` (dimensionality 1/2/3, lattice matrix, fractional coords, space group) | Lattice parameter panel + `Tv` vector display + supercell `(na, nb, nc)` sliders | Fractional <-> Cartesian matrix transform; bond wrapping across periodic boundaries; `Tv` export to `.gjf` | Documented (`gv6.pdf`) | Test triclinic/cubic fractional conversion & `.cif` -> `.gjf` `Tv` export | High / Medium |

---

## H. Molecular Orbital (MO) Editor Analysis

- **What It Does:** Displays Kohn-Sham / Hartree-Fock orbital energy levels ($\alpha$ and $\beta$ spin manifolds), occupancy, and HOMO/LUMO gap; allows inspecting orbital isosurfaces, permuting orbital order (`Guess=Permute`), and selecting active spaces (`CAS(n,m)`) for multi-reference setups.
- **User Interaction:** Open from `.fchk`/`.log` via `Tools => MOs`. Scroll/zoom energy axis, hover orbital bars for energy (eV / Hartree) & symmetry label, click to select/highlight orbitals, drag/swap to reorder for `Guess=Permute`, toggle `Active` bracket for CASSCF, click **Visualize** to compute/render `+/-` orbital lobes.
- **Data Requirements:** `MolecularOrbitals` (`alpha_energies: Vec<f64>`, `beta_energies: Option<Vec<f64>>`, `alpha_occ`, `beta_occ`, `mo_coefficients` from `.fchk`, optional symmetry labels, `active_space: Option<Range<usize>>`, `permutation`).
- **UI Requirements:** 2-column (unrestricted) or 1-column (restricted) energy level canvas with degenerate-level horizontal spreading, spin up/down electron arrows, HOMO/LUMO callout badges, and linked 3D surface preview.
- **Implementation Requirements:** Pure-Rust MO diagram layout engine (`molecular-orbitals`) grouping near-degenerate levels within configurable $\Delta E$ threshold; cube surface generation delegates to external `cubegen` (via `external-engine-adapter`) when binary/formatted checkpoint is present, OR evaluates Gaussian Type Orbitals (GTOs) on an optional future grid if basis metadata is parsed (clearly marked *Deferred*; external `cubegen` is primary in Phase 5/6).
- **Expected Tests:** Restricted vs unrestricted spin occupancy counts; degeneracy horizontal offset layout; `Guess=Permute` index serialization; SVG export validation.
- **Complexity / Confidence:** Medium / High (documented in `gv6.pdf`; exact orbital-permutation card formatting verified against Gaussian manual).

---

## I. Spectra & Vibrational Visualization Analysis

- **What It Does:** Visualizes harmonic and anharmonic vibrational frequencies, normal mode 3D motion, and calculated spectra (IR, Raman, VCD, ROA, NMR, UV-Vis/ECD, Vibronic, ORD), plus Isotopologue comparison and Spectra Mixture combinations.
- **User Interaction:**
  - `Results => Vibrations`: Select a mode row in the frequency table -> 3D viewport animates atomic oscillation + optional displacement/dipole-derivative arrows (`Scale`, `Speed`, `Frames/Cycle` sliders). Click `Spectrum` to open the linked 2D plot; click peaks in the plot to jump to the corresponding mode.
  - `Results => NMR / UV-VIS`: Interactive 2D plot with stick spectra + broadened curve (Lorentzian/Gaussian FWHM slider), unit switcher (`cm^-1`, `nm`, `eV`, `ppm`), NMR reference standard subtraction (e.g., TMS B3LYP/6-311+G(2d,p)).
  - `Plots => Mixture Editor`: Add multiple loaded spectra/isotopologues/conformers, enter manual weights or relative free energies ($\Delta G$) for automatic Boltzmann weighting at temperature $T$.
- **Data Requirements:** `VibrationalAnalysis` (`modes: Vec<NormalMode>` with freq, IR intensity, Raman activity, VCD/ROA, reduced mass, displacement vectors `Vec<Vec3>`, anharmonic overtones/combinations), `ElectronicExcitations` (wavelength, oscillator/rotatory strength), `NmrShieldings` (atom index, isotropic tensor, anisotropy), `SpectrumDataset`.
- **UI Requirements:** Interactive GPUI 2D plotting canvas (zoom/pan axes, invert X-axis toggle for IR `4000 -> 400 cm^-1` and NMR `ppm`, hover crosshairs, peak annotations, legend, SVG/PNG export).
- **Implementation Requirements:**
  - Broadening computed dynamically in `spectra-viewer` using Rayon: Lorentzian $L(\nu) = \sum_i I_i \frac{\gamma^2}{(\nu - \nu_i)^2 + \gamma^2}$ and Gaussian $G(\nu) = \sum_i I_i \exp(-\dots)$.
  - Isotopologue re-weighting (when mass-weighted Hessian is available in `.fchk`/`.log`): diagonalize mass-weighted Hessian $H_{ij}/\sqrt{m_i m_j}$ via `nalgebra` symmetric eigensolver to obtain exact shifted frequencies for custom atomic isotopes! *(Note: pure linear algebra on parsed Hessian data, NOT a quantum chemistry calculation.)*
- **Expected Tests:** Lorentzian/Gaussian integral conservation; IR X-axis inversion; Boltzmann weights summing to 1.0; Hessian isotope shift verification (`H2O` -> `D2O` ~1/$\sqrt{2}$ O-H stretch ratio).
- **Complexity / Confidence:** High / High (documented in `gv6.pdf`, mathematical formulas standard).

---

## J. Scientific Results Viewer Analysis

- **What It Does:** Summarizes parsed Gaussian `.log` / `.fchk` outputs:
  - **Summary (`Results => Summary`):** Formula, point group, electronic energy, dipole magnitude, ZPE, thermal enthalpy/free energy, convergence criteria (`Max/RMS Force`, `Max/RMS Displacement`).
  - **Charge Distribution (`Results => Charge Distribution`):** Toggle between Mulliken, NBO/NPA, APT, ESP/CHelpG charges; color 3D atoms on a diverging Blue-White-Red scale; display dipole moment arrow.
  - **Optimization / IRC / Scan / Trajectory Plots:** Linked multi-frame scrubbers plotting Energy / Gradient vs. Step / Reaction Coordinate / Scanned Coordinate (1D line & 2D contour/surface).
- **User Interaction:** Open `.log`/`.fchk` -> open Summary/Plot -> click any point on the Opt/IRC/Scan curve to snap the 3D viewport to that exact geometry frame, or press Play to animate the reaction path / trajectory.
- **Data Requirements:** `CalculationSummary`, `ChargeSet` (`HashMap<ChargeMethod, Vec<f64>>`), `TrajectoryFrame` series (`energy`, `forces`, `geometry`, `scan_coords`).
- **Expected Tests:** Multi-step opt convergence table parsing; incomplete/failed job partial-frame recovery; IRC forward+reverse ordering; 2D scan grid reshaping.
- **Complexity / Confidence:** Medium / High.
