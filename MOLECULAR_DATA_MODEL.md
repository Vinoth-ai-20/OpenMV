# Molecular Data Model Specification

This document defines the GUI-independent core domain structures in `molecule-core`, `molecule-model`, `volumetric-data`, `molecular-orbitals`, and `spectra-viewer`.

---

## 1. Design Constraints

1. **Zero UI/GPU Coupling:** Core crates depend only on `std`, `glam`/`nalgebra`, `serde`, and `thiserror`.
2. **Scientific Integrity:** Store exact imported values (e.g., coordinates in Ångströms with `f64` precision, raw energies in Hartrees, volumetric grids in Bohr/$a_0$) and track unit provenance explicitly—never silently truncate or discard fields on import/export.
3. **Stable Generational Handles:** Use `AtomId(u32)` / `BondId(u32)` slot-map or dense-index handles with stable external 1-based serial numbers (`serial: usize`) for `.gjf`/`.pdb` correspondence.
4. **Structural Sharing for Undo/Large Systems:** `Molecule` fields can be cloned cheaply or updated via reversible `EditCommand` deltas so 100k-atom PDBs do not stall on edit operations.

---

## 2. Core Hierarchy (`molecule-model`)

```text
WorkspaceProject (.gvos)
 ├── MoleculeGroup (id, name, active_frame)
 │    ├── frames: Vec<Molecule>
 │    ├── connection_map: Option<AtomCorrespondence>  // QST2/QST3 atom alignment
 │    └── views: Vec<ViewportConfig>
 └── JobRecords / LinkedSurfaces / SpectraMixtures
```

### `Molecule`
- `id: MoleculeId`, `title: String`, `charge: i32`, `multiplicity: u16`
- `atoms: Vec<Atom>` (with `f64` Cartesian coords in **Ångströms** internally; `.cub`/`.fchk` Bohr values converted via exact CODATA factor `0.529177210903` Å/Bohr while preserving original file unit metadata for lossless round-trip)
- `bonds: Vec<Bond>`
- `unit_cell: Option<UnitCell>` (PBC 1D/2D/3D)
- `redundant_coords: Vec<RedundantCoord>`
- `z_matrix: Option<ZMatrix>`
- `atom_groups: Vec<AtomGroup>` (Fragment guesses / Counterpoise BSSE)
- `selection_sets: HashMap<String, SelectionSet>`
- `metadata: MoleculeMetadata` (preserved raw header comments, PDB remarks, source file path & format)

### `Atom`
- `atomic_number: u8` (`0` = dummy/ghost/translation vector; distinguished by `AtomKind`)
- `kind: AtomKind` (`Element(u8)`, `Dummy` (`X`), `Ghost` (`Bq`), `TranslationVector` (`Tv`))
- `position: [f64; 3]` (Ångströms)
- `isotope_mass: Option<f64>` (amu; `None` = standard atomic weight / most abundant isotope as configured)
- `formal_charge: i8`
- `partial_charges: HashMap<ChargeModel, f64>` (Mulliken, NBO, APT, ESP, User)
- `oniom_layer: Option<OniomLayer>` (`High`, `Medium`, `Low`, plus `link_atom_host: Option<AtomIndex>`)
- `frozen: FreezeState` (`Free`, `Frozen` (`-1` in Gaussian input), `CartesianFrozen`)
- `pdb_info: Option<PdbAtomInfo>` (`chain_id`, `residue_name`, `residue_seq`, `insertion_code`, `atom_name`, `alt_loc`, `occupancy`, `b_factor`, `is_hetatm`)
- `fragment_group: Option<u16>` (Gaussian `Fragment=N` index)

### `Bond`
- `a: AtomIndex`, `b: AtomIndex`
- `order: BondOrder` (`Single`, `Double`, `Triple`, `Quadruple`, `Aromatic`, `Half`, `Dative`, `Custom(f32)`)
- `stereo: BondStereo` (`None`, `Up`, `Down`, `Either`)

### `UnitCell` (Periodic Boundary Conditions)
- `dimension: PbcDimension` (`OneD`, `TwoD`, `ThreeD`)
- `vectors: [[f64; 3]; 3]` (in Ångströms; active rows = 1, 2, or 3)
- `space_group: Option<String>`
- `display_supercell: [u8; 3]` (e.g., `[2, 2, 2]` visual replication without duplicating editable unit-cell atoms)

---

## 3. Volumetric & MO Data Models

### `VolumetricGrid` (`volumetric-data`)
- `title: String`, `subtitle: String`
- `origin_bohr: [f64; 3]`
- `axes_bohr: [[f64; 3]; 3]` (supports both orthogonal and non-orthogonal / monoclinic / triclinic voxel grids!)
- `dimensions: [usize; 3]` (`[nx, ny, nz]`)
- `atoms_snapshot: Vec<(u8, f64, [f64; 3])>` (embedded cube geometry in Bohr)
- `values: Vec<f32>` (row-major `z` slowest, `y` middle, `x` fastest — matches `.cub` specification)
- `field_kind: VolumetricKind` (`ElectronDensity`, `MolecularOrbital { index, spin }`, `ElectrostaticPotential`, `SpinDensity`, `NmrShielding`, `Difference`, `Custom`)
- `chunk_min_max: Vec<(f32, f32)>` (16x16x16 brick acceleration metadata for fast isovalue culling)

### `SurfaceMesh`
- `source_grid: GridId`, `isovalue: f32`, `signed_dual_lobes: bool` (`+isovalue` & `-isovalue` for MOs)
- `vertices: Vec<[f32; 3]>`, `normals: Vec<[f32; 3]>`, `indices: Vec<u32>`
- `mapped_scalars: Option<Vec<f32>>` (trilinearly sampled from secondary `VolumetricGrid`, e.g., ESP mapped onto Density)
- `render_style: SurfaceStyle` (`Solid`, `Transparent(f32)`, `Wireframe`, `Contour2D`)

### `MolecularOrbitals` (`molecular-orbitals`)
- `restricted: bool`
- `alpha_energies_ha: Vec<f64>`, `beta_energies_ha: Option<Vec<f64>>`
- `alpha_occupancies: Vec<f32>`, `beta_occupancies: Option<Vec<f32>>`
- `symmetry_labels: Option<Vec<String>>`
- `mo_coefficients: Option<MoCoeffMatrix>` (parsed from `.fchk` `Alpha/Beta MO coefficients`)
- `active_space: Option<ActiveSpaceSelection>` (`num_electrons`, `orbital_indices`)
- `permutation: Option<Vec<usize>>`

---

## 4. Spectra, Vibrations & Results Data Models

### `CalculationResultSet`
- `summary: CalculationSummary` (`formula`, `point_group`, `scf_energy_ha`, `zpe_ha`, `enthalpy_ha`, `free_energy_ha`, `dipole_debye: [f64; 3]`, `normal_termination: bool`, `convergence_table`)
- `frames: Vec<TrajectoryStep>` (used for Optimization, IRC, Scan, BOMD/ADMP trajectories)
- `vibrations: Option<VibrationalDataset>` (harmonic modes, optional anharmonic fundamentals/overtones/combinations, normal mode eigenvectors, IR/Raman/VCD/ROA intensities)
- `excitations: Option<Vec<ElectronicTransition>>` (energy eV, wavelength nm, oscillator strength $f$, rotatory strength)
- `nmr: Option<Vec<NmrAtomShielding>>` (atom index, isotropic ppm, anisotropy ppm, full $3\times 3$ shielding tensor)
- `ord: Option<Vec<OrdPoint>>` (wavelength nm, specific rotation $[\alpha]$)

### `UndoCommand` (`molecule-editor`)
Every state mutation implements:
```rust
pub trait EditCommand: Send + Sync {
    fn label(&self) -> &str;
    fn apply(&mut self, group: &mut MoleculeGroup) -> Result<(), EditError>;
    fn revert(&mut self, group: &mut MoleculeGroup) -> Result<(), EditError>;
}
```
Compound commands (`CompoundCommand`) group multi-step operations (e.g., `Clean`, `Add Ring`, `Symmetrize`) into a single Undo/Redo entry.
