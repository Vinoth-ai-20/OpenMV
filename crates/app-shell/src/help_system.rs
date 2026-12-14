//! Rich interactive hover tooltip system (`with_tip`) with brief summary + mouse/shortcut hint
//! + clickable `"Details & Tutorial ->"` link opening the Help & Interactive Tutorial panel.

use egui::{Color32, CornerRadius, Frame, Order, Pos2, Rect, Response, RichText, Stroke, Ui};

use crate::theme::ZedTokens;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HelpTopic {
    MouseNavigation,
    ToolSelectClick,
    ToolSelectRubberband,
    ToolSelectBrush,
    ToolInquire,
    ToolBuildFragment,
    DisplayStyle,
    ColorScheme,
    AtomLabels,
    Stereochemistry,
    ViewOptions,
    NewAndMultiView,
    BuilderFragments,
    CustomFragment,
    PlaceAtCentroid,
    AddValence,
    DeleteAndInvertAtom,
    SmartSlideModify,
    NewmanProjection,
    RebondAndWeakBonds,
    CleanStructure,
    ReorientAndSymmetrize,
    ClipboardAndGroups,
    AtomListEditor,
    RedundantCoordsEditor,
    ZMatrixEditor,
    SelectionFilters,
    ConnectionQstEditor,
    CrystalPbcEditor,
    SurfacesAndContours,
    CubeArithmetic,
    MoEditor,
    IrRamanAnharmonic,
    UvVisAndNmr,
    MixtureEditor,
    IsotopologueHessian,
    Graph3DResults,
    GaussianSetup,
    QuickLaunch,
    CurrentJobsAndPrefs,
    FormchkAndCubegen,
    ImageExport,
    MoleculeGroupTable,
}

impl HelpTopic {
    pub const ALL: &'static [Self] = &[
        Self::MouseNavigation,
        Self::ToolSelectClick,
        Self::ToolSelectRubberband,
        Self::ToolSelectBrush,
        Self::ToolInquire,
        Self::ToolBuildFragment,
        Self::DisplayStyle,
        Self::ColorScheme,
        Self::AtomLabels,
        Self::Stereochemistry,
        Self::ViewOptions,
        Self::NewAndMultiView,
        Self::BuilderFragments,
        Self::CustomFragment,
        Self::PlaceAtCentroid,
        Self::AddValence,
        Self::DeleteAndInvertAtom,
        Self::SmartSlideModify,
        Self::NewmanProjection,
        Self::RebondAndWeakBonds,
        Self::CleanStructure,
        Self::ReorientAndSymmetrize,
        Self::ClipboardAndGroups,
        Self::AtomListEditor,
        Self::RedundantCoordsEditor,
        Self::ZMatrixEditor,
        Self::SelectionFilters,
        Self::ConnectionQstEditor,
        Self::CrystalPbcEditor,
        Self::SurfacesAndContours,
        Self::CubeArithmetic,
        Self::MoEditor,
        Self::IrRamanAnharmonic,
        Self::UvVisAndNmr,
        Self::MixtureEditor,
        Self::IsotopologueHessian,
        Self::Graph3DResults,
        Self::GaussianSetup,
        Self::QuickLaunch,
        Self::CurrentJobsAndPrefs,
        Self::FormchkAndCubegen,
        Self::ImageExport,
        Self::MoleculeGroupTable,
    ];

    #[must_use]
    pub fn info(self) -> TopicMeta {
        match self {
            Self::MouseNavigation => TopicMeta {
                category: "Viewport & Mouse",
                title: "OpenQB 3D Mouse Navigation & Shortcuts",
                shortcut: "LMB: Rotate | RMB Drag: Zoom / Z-Roll | MMB / Shift+LMB: Pan | Ctrl+Shift+P: Command Palette",
                brief: "Rotate, zoom, Z-roll, or pan around the selected atom centroid, plus instant Zed-style keyboard shortcuts.",
                details: "Supports GaussView 6 mouse controls (Left-drag orbits, Right-drag zooms/Z-rolls, Middle/Shift+Left pans, Alt+Drag moves selection, Right-click opens context menu) combined with OpenQB's Zed-style Command Palette (Ctrl+Shift+P), Quick Switcher (Ctrl+P), Dock Toggles (Ctrl+B / Ctrl+Alt+B / Ctrl+Shift+J), and Theme Switcher (Alt+T).",
                steps: &[
                    "Drag with Left Mouse Button (LMB) to orbit around the selected atom(s) centroid.",
                    "Drag with Right Mouse Button (RMB) up/down to Zoom, or left/right to spin in the screen plane (Z-rotation).",
                    "Drag with Middle Mouse Button (MMB) or Shift+LMB to pan the view.",
                    "Press Ctrl+Shift+P for the fuzzy Command Palette, Ctrl+P for Quick Switcher, or Alt+T to switch One Dark / One Light.",
                    "Single Right-Click without dragging opens the atom-aware Viewport Context Menu.",
                ],
            },
            Self::ToolSelectClick => TopicMeta {
                category: "Selection Tools",
                title: "Select Atoms by Clicking",
                shortcut: "LMB Click: Toggle Atom | Double-Click: Connected Fragment",
                brief: "Click individual atoms to select/deselect, or double-click to select an entire connected fragment.",
                details: "Toggles atom membership in the active SelectionSet. Selected atoms drive SmartSlide, Clean, Delete, Copy, Centroid dummy placement, and Layer/Freeze editors.",
                steps: &[
                    "Activate Click-Select mode from the toolbar or Builder menu.",
                    "Left-click an atom to toggle its highlight.",
                    "Double-click any atom to select its entire bonded molecular component or molecule.",
                ],
            },
            Self::ToolSelectRubberband => TopicMeta {
                category: "Selection Tools",
                title: "Select Atoms by Rubberband (Box Marquee)",
                shortcut: "LMB Drag: Box Marquee (+Shift: Add, +Ctrl: Subtract)",
                brief: "Drag a rectangular marquee box across the 3D viewport to batch-select projected atoms.",
                details: "Projects every visible atom into screen space and selects all atoms falling inside the dragged rectangle.",
                steps: &[
                    "Choose Rubberband Select in the viewport toolbar or Builder menu.",
                    "Press and drag LMB across the region of atoms you want to capture.",
                    "Hold Shift while dragging to add to the current selection, or Ctrl to subtract.",
                ],
            },
            Self::ToolSelectBrush => TopicMeta {
                category: "Selection Tools",
                title: "Select Atoms by Brush",
                shortcut: "LMB Drag: Paint Selection (+Ctrl: Erase)",
                brief: "Sweep a circular selection brush over atoms to select or erase atoms smoothly.",
                details: "Continuously selects visible atoms whose projected centers pass within the cursor brush radius while dragging.",
                steps: &[
                    "Select Brush mode from the viewport toolbar or Builder menu.",
                    "Paint across target surface residues, ligands, or atoms with LMB pressed.",
                    "Hold Ctrl while brushing to deselect painted atoms.",
                ],
            },
            Self::ToolInquire => TopicMeta {
                category: "Measurement",
                title: "Inquire Mode (Distances, Angles, Dihedrals)",
                shortcut: "Click 1..4 Atoms",
                brief: "Inspect live bond lengths (2 atoms), valence angles (3 atoms), and dihedrals (4 atoms) inside the viewport.",
                details: "As you pick 1 to 4 atoms in sequence, the viewport HUD and Inspector compute exact Euclidean geometry metrics in Angstroms and degrees.",
                steps: &[
                    "Switch to Inquire mode.",
                    "Pick 2 atoms for bond distance (Å), 3 atoms for valence angle (deg), or 4 atoms for dihedral angle (deg).",
                    "Use the SmartSlide HUD or Builder -> Modify Bond/Angle/Dihedral to adjust the measured coordinate.",
                ],
            },
            Self::ToolBuildFragment => TopicMeta {
                category: "Builder",
                title: "Build / Graft Active Fragment",
                shortcut: "LMB Click Space: Place | LMB Click Atom: Bond/Replace H",
                brief: "Click an atom to bond or replace terminal H with the active fragment, or click empty space to place a copy.",
                details: "Uses independent open-source fragment coordinates (Elements, Rings, R-Groups, Biological Amino Acids/Nucleobases, or Custom Fragments) and automatic valence alignment.",
                steps: &[
                    "Choose an Element, Ring, R-Group, Biological, or Custom fragment from Builder.",
                    "Check the live Builder Fragment mini-preview to verify orientation.",
                    "Click empty canvas to insert a standalone fragment, or click an existing hydrogen/atom to graft onto it cleanly.",
                ],
            },
            Self::DisplayStyle => TopicMeta {
                category: "Visualization",
                title: "Molecular Display Style",
                shortcut: "View -> Display Format (Ctrl+D)",
                brief: "Switch between Ball & Stick, CPK Space-Fill, Tube, Wireframe, and ONIOM Mixed representations.",
                details: "GPU-instanced raycasted sphere and cylinder impostors render smooth curved atoms and double/triple/aromatic bonds at interactive framerates.",
                steps: &[
                    "Pick a style in the viewport toolbar or View -> Display Format.",
                    "Use ONIOM Mixed to emphasize High-layer atoms (spheres/tubes) against Low-layer surroundings (wireframe).",
                ],
            },
            Self::ColorScheme => TopicMeta {
                category: "Visualization",
                title: "Atom Coloring (CPK / Partial Charge / ONIOM)",
                shortcut: "Toolbar Color Selector",
                brief: "Color atoms by standard CPK element colors, diverging partial charges (-red/+blue), or ONIOM layers.",
                details: "Displays a live numeric diverging color ramp legend whenever Partial Charge mode is active on Mulliken, NBO, ESP, or Hirshfeld charges.",
                steps: &[
                    "Open a `.log` or `.fchk` file containing atomic partial charges.",
                    "Change Coloring to Partial Charge to inspect charge distribution across the molecule.",
                ],
            },
            Self::AtomLabels => TopicMeta {
                category: "Visualization",
                title: "Atom Labels, Symbols & Bond Lengths",
                shortcut: "View -> Labels / Symbols",
                brief: "Toggle atom indices, element symbols, partial charges, or bond distance annotations on the 3D scene.",
                details: "Screen-space projected crisp labels stay readable without overlapping depth-occluded geometry needlessly.",
                steps: &[
                    "Select Symbol, Index, El+Idx, or Charge in the Labels dropdown.",
                    "Toggle Show Bond Lengths in Display options to inspect interatomic distances simultaneously.",
                ],
            },
            Self::Stereochemistry => TopicMeta {
                category: "Visualization",
                title: "Stereochemistry Markers (R/S)",
                shortcut: "View -> Stereochemistry",
                brief: "Detect tetrahedral stereocenters via CIP atomic-number priority rules and label (R)/(S) configurations.",
                details: "Evaluates 4-coordinate tetrahedral centers with 4 topologically distinct substituents and overlays (R)/(S) tags directly on each stereocenter.",
                steps: &[
                    "Build or open a chiral molecule.",
                    "Enable View -> Stereochemistry (or Display -> Stereochemistry) to display R/S center annotations.",
                ],
            },
            Self::ViewOptions => TopicMeta {
                category: "Visualization",
                title: "Display Toggles (Fog, Slab Clip, PBC, Vectors)",
                shortcut: "Display Menu / Ctrl+D",
                brief: "Configure depth cueing fog, Z-slab clipping planes, hydrogens, dummy atoms, PBC unit cell, dipole, and mode vectors.",
                details: "Matches GaussView's View menu & Display Format Preferences tab without leaving the live 3D viewport.",
                steps: &[
                    "Open the Display popup in the viewport toolbar or Preferences -> Display Format.",
                    "Enable Depth Cueing or Slab Clipping to isolate crowded internal pockets of large biomolecules.",
                ],
            },
            Self::NewAndMultiView => TopicMeta {
                category: "Workspace & Views",
                title: "Multi-View & Synchronized Cameras",
                shortcut: "View -> Add View / Synchronize",
                brief: "Open multiple independent or camera-linked 3D viewports for side-by-side stereo or conformational inspection.",
                details: "Each view maintains its own DisplayStyle and options; toggling Synchronize links arcball rotation and zoom across open views.",
                steps: &[
                    "Click View -> Add View to spawn another 3D View tab (G1:M1:V2).",
                    "Toggle Synchronize so rotating one view orbits all linked views together.",
                ],
            },
            Self::BuilderFragments => TopicMeta {
                category: "Builder",
                title: "Element, Ring, R-Group & Biological Palettes",
                shortcut: "Builder Menu",
                brief: "Select hybridization templates, aromatic/aliphatic rings, functional R-groups, amino acids, peptide caps, or nucleobases.",
                details: "Includes sp/sp2/sp3 elements, benzene/naphthalene/pyridine/cyclohexane, functional groups, 20 standard L-amino acids, ACE/NME caps, and DNA/RNA base rings.",
                steps: &[
                    "Choose a category tab in Builder & Groups (or pick from Builder menu).",
                    "Preview the active fragment in the Builder Fragment 3D window, then click an atom in your molecule to attach it.",
                ],
            },
            Self::CustomFragment => TopicMeta {
                category: "Builder",
                title: "Capture Custom Fragment from Selection",
                shortcut: "Builder -> Custom Fragment...",
                brief: "Save the currently selected atoms (or active molecule) into your Custom Fragment palette for repeated grafting.",
                details: "Translates the captured atoms to their centroid and preserves bond orders for placement/grafting.",
                steps: &[
                    "Select the atoms defining your custom substituent or ligand (or leave unselected for the whole molecule).",
                    "Click Save Selection as Custom Fragment in Builder.",
                    "Switch to the Custom category and click target atoms to attach your reusable fragment.",
                ],
            },
            Self::PlaceAtCentroid => TopicMeta {
                category: "Builder",
                title: "Place Centroid Dummy / Fragment at Centroid",
                shortcut: "Builder -> Place Fragment at Centroid",
                brief: "Insert a dummy center atom (`X`) or the active fragment at the geometric centroid of selected atoms.",
                details: "Useful for defining ring-centroid coordination vectors, pi-complexes, or dummy-atom distance constraints in Z-matrices.",
                steps: &[
                    "Select 3 or more atoms (e.g., all 6 carbons of a benzene ring).",
                    "Choose Place Fragment at Centroid (or Centroid X) to insert at their mean position.",
                ],
            },
            Self::AddValence => TopicMeta {
                category: "Builder",
                title: "Add Valence Hydrogens",
                shortcut: "Tools / Builder -> Add Valence",
                brief: "Automatically saturate unsatisfied atomic valences with geometrically placed Hydrogen atoms.",
                details: "Computes typical coordination numbers and bond orders to add tetrahedral, trigonal, or linear C-H/N-H/O-H bonds.",
                steps: &[
                    "Build or import a heavy-atom skeleton (e.g., from a crystal or PDB without hydrogens).",
                    "Click +H / Add Valence to complete open valences automatically.",
                ],
            },
            Self::DeleteAndInvertAtom => TopicMeta {
                category: "Builder",
                title: "Delete Selected & Invert Atom",
                shortcut: "Del / Invert",
                brief: "Delete selected atoms and incident bonds, or mirror-invert coordinates through a selected chiral center.",
                details: "Fully undoable via Ctrl+Z (`UndoHistory`).",
                steps: &[
                    "Select one or more atoms.",
                    "Press Delete to remove selected atoms, or click Invert to invert stereocenter geometry.",
                ],
            },
            Self::SmartSlideModify => TopicMeta {
                category: "Geometry",
                title: "Bond, Angle & Dihedral SmartSlide",
                shortcut: "Select 2 / 3 / 4 Atoms",
                brief: "Interactively slide bond lengths (2 atoms), valence angles (3 atoms), or dihedrals (4 atoms) with whole-group rotation.",
                details: "Preserves rigid connected fragments by rotating/translating the downstream topological subtree unless Move Group is unchecked.",
                steps: &[
                    "Select 2 atoms for Bond SmartSlide, 3 for Angle, or 4 in chain order for Dihedral.",
                    "Drag the SmartSlide slider directly above the 3D viewport.",
                    "Release to push a single clean command onto the Undo stack (Ctrl+Z).",
                ],
            },
            Self::NewmanProjection => TopicMeta {
                category: "View & Geometry",
                title: "Newman Projection Alignment",
                shortcut: "Select 2 Atoms -> Newman",
                brief: "Align the viewport camera strictly along the selected A -> B bond vector in orthographic projection.",
                details: "Ideal for inspecting eclipsed vs. staggered dihedral conformers immediately after adjusting Dihedral SmartSlide.",
                steps: &[
                    "Select 2 bonded atoms (front atom first, rear atom second).",
                    "Click Newman in View or Builder to snap into orthographic end-on view.",
                ],
            },
            Self::RebondAndWeakBonds => TopicMeta {
                category: "Edit",
                title: "Rebond & Remove Weak Bonds",
                shortcut: "Edit -> Rebond / Remove Weak Bonds",
                brief: "Recompute connectivity in O(N) via spatial covalent-radii hashing, or prune stretched transition-state weak bonds.",
                details: "Rebond uses an O(N) 3D hash grid tested up to 10k+ atoms; Remove Weak Bonds trims bonds exceeding 1.25x covalent radii sums.",
                steps: &[
                    "Use Edit -> Rebond after manual coordinate edits or crystal imports.",
                    "Use Edit -> Remove Weak Bonds if stretched partial bonds clutter display.",
                ],
            },
            Self::CleanStructure => TopicMeta {
                category: "Edit",
                title: "Clean Geometry (Structural UFF-Style Minimizer)",
                shortcut: "Edit -> Clean",
                brief: "Relax bond lengths, valence angles, and steric clashes into a chemically reasonable 3D conformation.",
                details: "This is a fast purely geometric structural clean-up tool (NOT a quantum chemistry SCF/DFT calculation).",
                steps: &[
                    "Finish grafting fragments or rough bonds.",
                    "Click Clean to optimize bond distances and non-bonded spacing interactively.",
                ],
            },
            Self::ReorientAndSymmetrize => TopicMeta {
                category: "Edit",
                title: "Reorient Principal Axes & Symmetrize",
                shortcut: "Edit -> Reorient / Symmetrize",
                brief: "Center center-of-mass on the origin along principal inertia axes, or snap near-symmetric coordinates cleanly.",
                details: "Reorient preserves chirality (det R = +1); Symmetrize averages near-mirror/inversion pairs within tolerance and reports the resulting point group.",
                steps: &[
                    "Click Edit -> Reorient to align molecular principal axes to Cartesian X/Y/Z.",
                    "Click Edit -> Symmetrize to snap slightly distorted geometries onto exact mirror planes before SCF.",
                ],
            },
            Self::ClipboardAndGroups => TopicMeta {
                category: "Edit & File",
                title: "Molecular Clipboard & Molecule Groups",
                shortcut: "Ctrl+C / Ctrl+V / Ctrl+Shift+V / Ctrl+N",
                brief: "Cut/Copy selected atoms and Paste as a new Molecule Group, Replacement, or Appended fragment in the active frame.",
                details: "Replicates GaussView's internal molecular clipboard and Group/Frame workspace hierarchy (G1:M1:V1).",
                steps: &[
                    "Select atoms (or leave empty to copy the entire active molecule) and press Ctrl+C / Edit -> Copy.",
                    "Use Edit -> Paste -> Add to Molecule Group (Ctrl+V) to create a new group, or Append Molecule (Ctrl+Shift+V) to insert alongside current atoms.",
                ],
            },
            Self::AtomListEditor => TopicMeta {
                category: "Structure Editors",
                title: "Atom List Spreadsheet Editor",
                shortcut: "Tools -> Atom List...",
                brief: "Edit elements, X/Y/Z Cartesian coordinates, Freeze state (-1), and ONIOM H/M/L layers in a tabular grid.",
                details: "Supports multi-atom layer assignment and freeze flags emitted directly to Gaussian `.gjf` decks.",
                steps: &[
                    "Open Structure Editors -> Atom List (or Tools -> Atom List...).",
                    "Edit atomic numbers, coordinates, Freeze checkboxes, or ONIOM layers inline.",
                ],
            },
            Self::RedundantCoordsEditor => TopicMeta {
                category: "Structure Editors",
                title: "Redundant Coordinates Editor (Freeze / Add / Scan)",
                shortcut: "Tools -> Redundant Coordinates...",
                brief: "Define `B`, `A`, `D` ModRedundant constraints (Freeze, Kill, Add, or PES Scan steps) from selected atoms.",
                details: "Automatically populates `Opt=ModRedundant` and trailing coordinate cards in Gaussian Calculation Setup.",
                steps: &[
                    "Select 2, 3, or 4 atoms in the 3D view.",
                    "Open Redundant Coordinates and click Freeze, Add, or Scan (with Steps & Step Size).",
                ],
            },
            Self::ZMatrixEditor => TopicMeta {
                category: "Structure Editors",
                title: "Internal Z-Matrix Editor",
                shortcut: "Edit -> Standardize Z-Matrix",
                brief: "Convert Cartesian coordinates into standardized internal bond/angle/dihedral connectivity rows.",
                details: "Round-trips internal Z-matrix definitions to Cartesian via NERF placement.",
                steps: &[
                    "Open Structure Editors -> Z-Matrix or click Refresh Z-Matrix.",
                    "Inspect distance, angle, and dihedral reference indices across the molecule.",
                ],
            },
            Self::SelectionFilters => TopicMeta {
                category: "Structure Editors",
                title: "Expression & Radius Atom Selection Filters",
                shortcut: "Tools -> Atom Selection...",
                brief: "Select atoms by element symbol, PDB chain, residue name, atom range, or spherical radius around current selection.",
                details: "Essential for carving active-site QM regions in ONIOM protein setups.",
                steps: &[
                    "Open Atom Selection under Structure Editors or Tools.",
                    "Filter by element (e.g. `O,N`), PDB residue, or radius (e.g. `5.0 Å`) around an active ligand.",
                ],
            },
            Self::ConnectionQstEditor => TopicMeta {
                category: "Structure Editors",
                title: "Connection Editor (QST2 / QST3 Alignment)",
                shortcut: "Tools -> Connection...",
                brief: "Verify and auto-align 1-to-1 atom index correspondence across Reactant, Product, and TS frames.",
                details: "Prevents scrambled atom numbering before submitting `Opt=(QST2)` or `Opt=(QST3)` calculations.",
                steps: &[
                    "Load or add Reactant and Product frames into the same Molecule Group.",
                    "Open Connection Editor and click Auto-Align Frame B by Element + Proximity.",
                    "Verify zero mismatched atom indices before opening Calculation Setup.",
                ],
            },
            Self::CrystalPbcEditor => TopicMeta {
                category: "Structure Editors",
                title: "Periodic Boundary Conditions (PBC) & Crystal Editor",
                shortcut: "Tools -> PBC...",
                brief: "Inspect/edit 1D/2D/3D lattice translation vectors (`Tv`), cell parameters (`a,b,c,alpha,beta,gamma`), and supercell display.",
                details: "Supports `.cif` import and automatically emits `Tv` translation vector rows in Gaussian `.gjf` inputs.",
                steps: &[
                    "Open a `.cif` crystal file or enable UnitCell in PBC Editor.",
                    "Toggle View -> Show PBC Unit Cell to overlay the crystallographic box in 3D.",
                ],
            },
            Self::SurfacesAndContours => TopicMeta {
                category: "Surfaces & Volumetric",
                title: "3D Isosurfaces & 2D Contour Plane Slicer",
                shortcut: "Results -> Surfaces/Contours...",
                brief: "Extract smooth Marching Cubes MOs (+/- dual-lobe), Electron Density, ESP-mapped surfaces, and 2D contour slices from `.cub`.",
                details: "Supports Solid, two-pass Transparent, and Wireframe GPU rendering, plus trilinear secondary grid color mapping.",
                steps: &[
                    "Open a `.cub`/`.cube` file (e.g., `examples/water_density.cube`) or generate one via an external cube tool.",
                    "Adjust Isovalue, toggle Dual-Lobe (+/-) for molecular orbitals, and select Transparent or Solid style.",
                    "Enable Mapped Grid to project ESP scalar colors onto a Density isosurface.",
                    "Enable 2D Contours and drag the X/Y/Z Slice Position slider to visualize contour isolines.",
                ],
            },
            Self::CubeArithmetic => TopicMeta {
                category: "Surfaces & Volumetric",
                title: "Cube Arithmetic (Difference Density A - B)",
                shortcut: "Surfaces -> Compute A - B",
                brief: "Subtract matching volumetric cube grids (`Cube A - Cube B`) in pure Rust to visualize electron density difference.",
                details: "Produces a new in-memory cube grid ready for dual-lobe positive/negative difference isosurfaces or `.cub` export.",
                steps: &[
                    "Load two matching `.cub` grids into Surfaces & Contours.",
                    "Select Grid A and Grid B under Cube Arithmetic and click Compute A - B.",
                ],
            },
            Self::MoEditor => TopicMeta {
                category: "Orbitals",
                title: "Molecular Orbital (MO) Energy Diagram & Permute",
                shortcut: "Tools -> MOs...",
                brief: "Inspect Alpha/Beta MO energies, HOMO-LUMO gap, permute orbital pairs (`Guess=Permute`), set CASSCF active space, or export SVG.",
                details: "Parses `.fchk` Alpha/Beta orbital energies and groups degenerate levels horizontally.",
                steps: &[
                    "Open a `.fchk` checkpoint (e.g., `examples/water_freq.fchk`).",
                    "Click orbitals on the energy ladder or table to inspect eV/Hartree values and HOMO-LUMO gap.",
                    "Click Swap (Guess=Permute) to queue orbital reordering and pull it straight into Calculation Setup.",
                    "Set CAS Range -> Set Active Space to inspect `CAS(n,m)` electron/orbital counts or export SVG.",
                ],
            },
            Self::IrRamanAnharmonic => TopicMeta {
                category: "Spectra & Vibrations",
                title: "Normal Modes, 3D Animation, IR/Raman & Anharmonic VPT2",
                shortcut: "Results -> Vibrations...",
                brief: "Browse harmonic/HPmodes frequencies, animate 3D vibrations, overlay Anharmonic VPT2 IR bands, and export SVG.",
                details: "Supports Lorentzian & Gaussian broadening, empirical frequency scaling, displacement arrow overlays, and normal-mode animation.",
                steps: &[
                    "Open a frequency `.log`/`.out` (e.g., `examples/water_freq.log`).",
                    "Select any mode in the table and enable Animate Mode in the Spectra tab.",
                    "Toggle Anharmonic Overlay or Raman, adjust FWHM/Scale, and click Export SVG...",
                ],
            },
            Self::UvVisAndNmr => TopicMeta {
                category: "Spectra & Vibrations",
                title: "TD-DFT UV-Vis & GIAO NMR Spectra",
                shortcut: "Results -> NMR / UV-Vis...",
                brief: "Plot Gaussian TD-DFT electronic transitions in nm/eV and GIAO isotropic NMR chemical shifts relative to TMS.",
                details: "UV-Vis applies physically meaningful energy-space Gaussian broadening (`HWHM eV`); NMR computes `delta = sigma_ref - sigma_calc`.",
                steps: &[
                    "Open a Gaussian `TD` or `NMR` `.log`/`.out` file.",
                    "Switch to UV-Vis or NMR under Results & Spectra and adjust HWHM or Reference ppm.",
                ],
            },
            Self::MixtureEditor => TopicMeta {
                category: "Spectra & Vibrations",
                title: "Boltzmann-Weighted Spectra Mixture Editor",
                shortcut: "Results -> Spectra -> Mixture Editor",
                brief: "Combine conformer IR or UV-Vis spectra using statistical Boltzmann populations at temperature T (K).",
                details: "Weights conformers via exp(-(E_i - E_min)/RT) including conformational degeneracy `g` and plots component vs. composite spectra.",
                steps: &[
                    "Open each conformer `.log` and click `+ Mixture` inside IR/Raman or UV-Vis.",
                    "Switch to the Mixture Editor subtab, enter relative energies & temperature T (K), and inspect weighted bands.",
                ],
            },
            Self::IsotopologueHessian => TopicMeta {
                category: "Spectra & Vibrations",
                title: "Isotopologue Vibrational Analysis (.fchk Hessian)",
                shortcut: "Results -> Isotopologues (Hessian)",
                brief: "Edit per-atom isotopic masses (e.g. H -> D) and diagonalize the `.fchk` Cartesian Force Constants with Eckart projection.",
                details: "Strictly algebraic normal-mode diagonalization on an imported Gaussian Hessian; no external quantum chemistry recomputation required!",
                steps: &[
                    "Open a `.fchk` file with `Cartesian Force Constants` (e.g., `examples/water_freq.fchk`).",
                    "Open Results -> Isotopologues, click `Perdeuterate (All H -> D)` or edit specific atom masses.",
                    "Click Compute Isotopologue Frequencies to inspect exact isotope frequency shifts.",
                ],
            },
            Self::Graph3DResults => TopicMeta {
                category: "3D Graphs",
                title: "3D Results Graph Visualizer (2D PES Scan & 3D Waterfall)",
                shortcut: "Results -> Scan / 3D Surface Plot...",
                brief: "Visualize 2D Potential Energy Scans (Rel. kcal/mol) and multi-spectrum conformal waterfalls as interactive 3D `wgpu` meshes.",
                details: "Orbits in true 3D with surface shading, iso-grid wireframe lines, RGB axes, and color-scale range indicators.",
                steps: &[
                    "Open a 2D Gaussian `Scan` log (or click Load Demo 2D PES in 3D Results Graph).",
                    "Switch between 2D PES Heightfield and 3D Spectra Waterfall mode.",
                    "Orbit with LMB, Zoom with RMB vertical drag/wheel, and toggle Wireframe overlay.",
                ],
            },
            Self::GaussianSetup => TopicMeta {
                category: "Calculate",
                title: "Calculation Setup (Gaussian .gjf & ORCA .inp)",
                shortcut: "Calculate -> Gaussian Calculation Setup (Ctrl+G)",
                brief: "Configure Job Type, Method/Basis, Link 0, Guess/Permute, NBO/Population, PBC, Solvation, and Schemes with live deck preview.",
                details: "Maintains bidirectional synchronization with the route string and automatically includes QST2/QST3 multi-frames, Connectivity, and ModRedundant cards.",
                steps: &[
                    "Build or verify your structure and spin/charge multiplicity.",
                    "Configure Method/Functional/Basis/Job Type tabs and Link 0 `%mem`/`%nprocshared`.",
                    "Inspect the Live Preview at bottom, Save `.gjf`/`.inp`, or click Quick Launch.",
                ],
            },
            Self::QuickLaunch => TopicMeta {
                category: "Calculate",
                title: "Quick Launch External Calculation",
                shortcut: "Toolbar / Calculate -> Quick Launch",
                brief: "Generate the input deck using the active Calculation Setup / Scheme and submit directly to configured external `g16` or `orca`.",
                details: "Never simulates quantum chemistry locally; requires an external licensed executable path in Preferences.",
                steps: &[
                    "Configure executable paths under File -> Preferences -> External Engines.",
                    "Verify the Job Stem & Work Dir in Calculation Setup and click Quick Launch.",
                    "Monitor live `.log` lines and SCF energies in Current Jobs.",
                ],
            },
            Self::CurrentJobsAndPrefs => TopicMeta {
                category: "Calculate",
                title: "Current Jobs Supervisor & Process-Tree Cancellation",
                shortcut: "Calculate -> Current Jobs (Ctrl+J)",
                brief: "Monitor running external subprocesses, inspect live `.log` tails & SCF plots, and cleanly terminate entire process trees.",
                details: "Uses non-blocking polling plus OS process-tree kill (`taskkill /T /F` on Windows, `pkill` + `SIGKILL` on Unix) so child links never orphan.",
                steps: &[
                    "Watch live SCF energy cycles in the Current Jobs table and plot.",
                    "Click Cancel Tree to terminate a stuck/long external job cleanly.",
                    "Click Open Log when completed to load geometries and spectra directly into the workbench.",
                ],
            },
            Self::FormchkAndCubegen => TopicMeta {
                category: "Utilities",
                title: "External Gaussian `formchk` & `cubegen` Bridges",
                shortcut: "Jobs & Utilities Panel / File -> Open .chk",
                brief: "Invoke external `formchk` (`.chk` -> `.fchk`) and `cubegen` (`.fchk` -> `.cub`) utilities cleanly without proprietary `.chk` parsing.",
                details: "Passes safe argv arrays directly to external binaries without invoking system shells.",
                steps: &[
                    "Set `formchk` and `cubegen` binary paths in Preferences -> External Engines.",
                    "Pick a `.chk` or `.fchk`, select target property (HOMO/LUMO/Density/ESP/Spin) and grid quality, then click Run & Load.",
                ],
            },
            Self::ImageExport => TopicMeta {
                category: "File & Export",
                title: "High-DPI & 4K Publication Image Export",
                shortcut: "File -> Save Image / Edit -> Image Capture (Ctrl+I)",
                brief: "Render the active 3D scene (including bonds, labels, vectors, and volumetric isosurfaces) offscreen up to 4K PNG.",
                details: "Supports optional transparent background (`RGBA`) for slide decks and journal figures.",
                steps: &[
                    "Frame your molecule, surfaces, and display style cleanly in the 3D viewport.",
                    "Choose File -> Save Image -> 2560x1440 or 4K (3840x2160) PNG (optionally with Transparent Background).",
                ],
            },
            Self::MoleculeGroupTable => TopicMeta {
                category: "Results",
                title: "Molecule Group Table & Multi-Frame Browser",
                shortcut: "Results -> Molecule Group Table...",
                brief: "Compare all conformers/frames in the active Molecule Group (energies, relative kcal/mol, dipole, atoms) and scrub between them.",
                details: "Clicking any row activates that frame immediately in all synchronized 3D views.",
                steps: &[
                    "Open a multi-frame `.xyz`, optimization `.log`, or QST2/QST3 group.",
                    "Open Results -> Molecule Group Table to compare frame energies and jump directly to any geometry.",
                ],
            },
        }
    }
}

pub struct TopicMeta {
    pub category: &'static str,
    pub title: &'static str,
    pub shortcut: &'static str,
    pub brief: &'static str,
    pub details: &'static str,
    pub steps: &'static [&'static str],
}

pub struct HelpUiState {
    pub active_topic: HelpTopic,
    pub open_tutorial_requested: bool,
    pub search_query: String,
    pub hover_viewport_id: Option<egui::ViewportId>,
    pub hover_candidate: Option<(HelpTopic, Rect)>,
    pub hover_start_topic: Option<HelpTopic>,
    pub hover_start_time: f64,
    pub cooldown_until: f64,
    pub sticky_topic: Option<(HelpTopic, Rect)>,
    pub sticky_last_seen: f64,
    pub area_hovered: bool,
}

impl Default for HelpUiState {
    fn default() -> Self {
        Self {
            active_topic: HelpTopic::MouseNavigation,
            open_tutorial_requested: false,
            search_query: String::new(),
            hover_viewport_id: None,
            hover_candidate: None,
            hover_start_topic: None,
            hover_start_time: 0.0,
            cooldown_until: 0.0,
            sticky_topic: None,
            sticky_last_seen: -10.0,
            area_hovered: false,
        }
    }
}

/// Attaches a brief rich hover tooltip + `"More details & Tutorial (F1) ->"` trigger to any widget `Response`.
pub fn with_tip(resp: &Response, ui: &Ui, topic: HelpTopic, help: &mut HelpUiState) {
    let now = ui.input(|i| i.time);
    if resp.clicked() || resp.secondary_clicked() {
        help.sticky_topic = None;
        help.area_hovered = false;
        help.cooldown_until = now + 0.55;
    }
    if resp.hovered() {
        help.hover_viewport_id = Some(ui.ctx().viewport_id());
        help.hover_candidate = Some((topic, resp.rect));
        if ui.input(|i| i.key_pressed(egui::Key::F1)) {
            help.active_topic = topic;
            help.open_tutorial_requested = true;
        }
    }
}

/// Call once per frame after panels render to draw the sticky interactive hover tooltip with a clickable tutorial link.
pub fn render_sticky_tooltip(ctx: &egui::Context, help: &mut HelpUiState, tokens: &ZedTokens) {
    if help.hover_viewport_id != Some(ctx.viewport_id()) {
        return;
    }
    const HOVER_DWELL_SECS: f64 = 0.55;
    let now = ctx.input(|i| i.time);
    let candidate = help.hover_candidate.take();

    // Suppress tooltips while any dropdown/ComboBox/context menu is open, or right after a click.
    let popup_open = egui::Popup::is_any_open(ctx);
    let pointer_pressed = ctx.input(|i| i.pointer.any_pressed());
    if popup_open || pointer_pressed {
        help.sticky_topic = None;
        help.area_hovered = false;
        help.hover_start_topic = None;
        help.cooldown_until = now + 0.45;
        return;
    }

    if let Some((topic, anchor)) = candidate {
        if help.hover_start_topic != Some(topic) {
            help.hover_start_topic = Some(topic);
            help.hover_start_time = now;
        }
        let same_sticky = help.sticky_topic.map(|(t, _)| t == topic).unwrap_or(false);
        let dwell_elapsed = (now - help.hover_start_time) >= HOVER_DWELL_SECS;
        if (same_sticky || dwell_elapsed) && now >= help.cooldown_until {
            help.sticky_topic = Some((topic, anchor));
            help.sticky_last_seen = now;
        } else {
            // Wake UI right when dwell completes even if pointer stays stationary.
            let wait = (HOVER_DWELL_SECS - (now - help.hover_start_time))
                .max(help.cooldown_until - now)
                .clamp(0.02, 0.2);
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
    } else if !help.area_hovered && (now - help.sticky_last_seen) >= 0.25 {
        help.hover_start_topic = None;
        help.sticky_topic = None;
        help.area_hovered = false;
        help.hover_viewport_id = None;
        return;
    }

    let Some((topic, anchor)) = help.sticky_topic else {
        help.area_hovered = false;
        return;
    };

    let meta = topic.info();
    let screen = ctx.content_rect();
    let est_w = 310.0_f32;
    let gap = 10.0_f32;
    let can_right = anchor.right() + gap + est_w <= screen.right() - 6.0;
    let can_left = anchor.left() - gap - est_w >= screen.left() + 6.0;
    let prefer_right = anchor.center().x < screen.center().x;

    let raw_x = if prefer_right {
        if can_right || !can_left {
            anchor.right() + gap
        } else {
            anchor.left() - gap - est_w
        }
    } else if can_left || !can_right {
        anchor.left() - gap - est_w
    } else {
        anchor.right() + gap
    };

    let x = raw_x.clamp(
        screen.left() + 6.0,
        (screen.right() - est_w - 8.0).max(screen.left() + 6.0),
    );
    let mut y = anchor.top().max(screen.top() + 6.0);
    if y + 125.0 > screen.bottom() {
        y = (screen.bottom() - 125.0).max(screen.top() + 6.0);
    }

    let area_resp = egui::Area::new(egui::Id::unique("openqb_sticky_rich_tooltip"))
        .order(Order::Tooltip)
        .fixed_pos(Pos2::new(x, y))
        .show(ctx, |ui| {
            Frame::popup(ui.style())
                .fill(tokens.elevated_surface_bg)
                .stroke(Stroke::new(1.0, tokens.border_focused))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.set_max_width(est_w);
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(RichText::new(meta.title).color(tokens.text).small());
                        ui.label(
                            RichText::new(format!("[{}]", meta.category))
                                .color(tokens.text_accent)
                                .small(),
                        );
                    });
                    ui.label(RichText::new(meta.brief).color(tokens.text_muted).small());
                    if !meta.shortcut.is_empty() {
                        ui.label(
                            RichText::new(meta.shortcut)
                                .color(tokens.status_warning)
                                .monospace()
                                .small(),
                        );
                    }
                    ui.horizontal(|ui| {
                        let link = ui.link(
                            RichText::new("More details & Tutorial (F1) ->")
                                .color(tokens.text_accent)
                                .small(),
                        );
                        if link.clicked() {
                            help.active_topic = topic;
                            help.open_tutorial_requested = true;
                            help.sticky_topic = None;
                            help.area_hovered = false;
                        }
                    });
                });
        });

    help.area_hovered = area_resp.response.hovered();
    if help.area_hovered {
        help.sticky_last_seen = now;
    }
}

/// Renders the docked/floating Help & Interactive Tutorials browser tab.
pub fn draw_help_tutorial_panel(ui: &mut Ui, help: &mut HelpUiState) {
    ui.heading("Reference Guide & Interactive Tutorials");
    ui.horizontal(|ui| {
        ui.label("Search Topics:");
        ui.add(egui::TextEdit::singleline(&mut help.search_query).desired_width(220.0));
        if !help.search_query.is_empty() && ui.small_button("Clear").clicked() {
            help.search_query.clear();
        }
    });
    ui.separator();

    let query = help.search_query.trim().to_ascii_lowercase();
    ui.columns(2, |cols| {
        cols[0].strong("Functions & Workflows");
        egui::ScrollArea::vertical()
            .id_salt("help_topic_list")
            .max_height(360.0)
            .show(&mut cols[0], |ui| {
                for &t in HelpTopic::ALL {
                    let meta = t.info();
                    if !query.is_empty()
                        && !meta.title.to_ascii_lowercase().contains(&query)
                        && !meta.category.to_ascii_lowercase().contains(&query)
                        && !meta.brief.to_ascii_lowercase().contains(&query)
                    {
                        continue;
                    }
                    let selected = help.active_topic == t;
                    if ui
                        .selectable_label(selected, format!("[{}] {}", meta.category, meta.title))
                        .clicked()
                    {
                        help.active_topic = t;
                    }
                }
            });

        let meta = help.active_topic.info();
        cols[1].strong(RichText::new(meta.title).size(15.0));
        cols[1].label(
            RichText::new(format!("Category: {}", meta.category))
                .small()
                .color(Color32::LIGHT_BLUE),
        );
        if !meta.shortcut.is_empty() {
            cols[1].label(
                RichText::new(format!("Bindings: {}", meta.shortcut))
                    .monospace()
                    .color(Color32::from_rgb(250, 210, 120)),
            );
        }
        cols[1].separator();
        cols[1].label(meta.details);
        cols[1].add_space(6.0);
        cols[1].strong("Step-by-Step Tutorial");
        for (i, step) in meta.steps.iter().enumerate() {
            cols[1].label(format!("{}. {step}", i + 1));
        }
    });
}
