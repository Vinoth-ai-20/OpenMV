# Automated Testing & Validation Strategy

This specification covers **Section Q** of the Phase 1 functional specification.

---

## 1. Testing Pyramid & Crate Responsibilities

| Layer | Scope & Tools | Target Crates | CI Gate |
|---|---|---|---|
| **Unit Tests** | Exact geometry math, SmartSlide subtree invariance, Z-matrix <-> Cartesian conversion, point-group inertia perception, Bohr/Å & Hartree/eV conversions, Lorentzian/Gaussian broadening integrals, Boltzmann mixture normalization | `molecule-core`, `molecular-geometry`, `molecule-builder`, `volumetric-data`, `spectra-viewer`, `molecular-orbitals` | Mandatory on every PR (`cargo test --workspace`) |
| **Property-Based Tests** | `proptest` invariants: Undo/Redo sequence returns bit-identical `Molecule` state; rotation matrices remain orthonormal ($R^T R = I, \det R = 1$); marching cubes produces closed manifold meshes on smooth analytic scalar fields | `molecule-editor`, `molecular-geometry`, `volumetric-data` | Mandatory on every PR |
| **Parser & Golden Fixture Round-Trips** | Curated public/synthetic test fixtures (`.gjf`, `.log`, `.fchk`, `.cub`, `.pdb`, `.cif`, `.mol2`, `.sdf`, `.xyz`) covering normal/abnormal Gaussian termination, unrestricted alpha/beta MOs, anharmonic/vibronic frequencies, PBC `Tv` vectors, and skewed `.cub` grids | `structure-io`, `gaussian-io`, `gaussian-output-parser` | Mandatory on every PR |
| **Fuzz & Malformed Input Tests** | `cargo-fuzz` / boundary unit tests against truncated `.cub`, OOM voxel dimensions (`nx=10^6`), NaN coordinates, malformed Fortran `D` exponents, invalid atom indices | All parsers (`structure-io`, `gaussian-io`, `gaussian-output-parser`, `volumetric-data`) | Nightly + regression tests in PR suite |
| **Headless `wgpu` Visual Regression** | Render deterministic test scenes (water ball-and-stick, benzene CPK, $d_{z^2}$ MO transparent OIT surface, ESP mapped density) via software/GPU `wgpu` adapter (WARP on Windows, `llvmpipe` on Linux, Metal on macOS) and assert pixel-SSIM against golden PNGs | `molecular-renderer`, `image-export` | PR CI (Linux `llvmpipe` + Windows WARP) |
| **Mock External Engine Tests** | Fake CLI scripts mimicking `g16`, `formchk`, and `cubegen` behavior (normal exit, non-zero failure, infinite hang killed via `cancel_job` process-tree cleanup) | `external-engine-adapter`, `job-manager` | Mandatory on every PR |
| **Scale & Performance Benchmarks** | `criterion` benchmarks for: 100k-atom PDB load + `Rebond` (`<150 ms`), $256^3$ `.cub` parse (`<500 ms`) + Marching Cubes extraction (`<150 ms`), 100k-atom frame draw submission (`<2 ms` CPU) | `molecular-geometry`, `volumetric-data`, `molecular-renderer` | Weekly / release regression |

---

## 2. Standard Benchmark & Validation Test Molecules

1. **Small Organic (`benzene`, `ethanol`, `aspirin`)**: Ring fusion, dihedral SmartSlide, Z-matrix round-trip, IR/NMR spectra.
2. **Transition Metal / Coordination (`ferrocene`, `[Fe(CN)6]3-`)**: High-coordination templates, open-shell unrestricted alpha/beta MO diagrams, spin density.
3. **Transition State Group (`SN2 Cl- + CH3Cl`)**: 3-frame Molecule Group, Connection Editor atom alignment, QST2/QST3 `.gjf` export, IRC forward/reverse path plot.
4. **Periodic Crystal (`alpha-quartz` / `graphene` slab)**: `.cif` import, space-group P1 expansion, `Tv` translation vectors, supercell display.
5. **Large Biomolecule (`1CRN` crambin ~327 atoms; `1HTQ` / `100k-atom capsid` synthetic PDB)**: ONIOM 3-layer display, PDB residue selection, GPU impostor FPS & Atom List table virtualization.
6. **Volumetric Suite (`H2O HOMO/LUMO .cub`, `CH3OH ESP + Density .cub`, non-orthogonal `triclinic .cub`)**: Dual-lobe `+`/`-` isosurfaces, mapped ESP interpolation, difference density (`A - B`), contour slice.

---

## 3. Cross-Platform CI Matrix

- `ubuntu-latest` (`x86_64`): Full workspace tests + `llvmpipe` headless `wgpu` render checks + `clippy -D warnings` + `cargo-deny` license/advisory audit.
- `windows-latest` (`x86_64`): Full workspace tests + process-tree cancellation tests + WARP headless `wgpu` checks.
- `macos-latest` (`aarch64` Apple Silicon): Full workspace tests + Metal headless `wgpu` checks.
- Cross-compile check: `aarch64-unknown-linux-gnu` and `aarch64-pc-windows-msvc` (reported as compile-verified until tested on native ARM64 hardware).
