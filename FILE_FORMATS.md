# File Formats & Compatibility Matrix

This specification covers **Section 4J** and **Section L** of the Phase 1 specification (`structure-io`, `gaussian-io`, `gaussian-output-parser`, `volumetric-data`, `project-manager`, and `image-export`).

> **Scientific Data Integrity Rule:** No parser may silently discard unrecognized scientific metadata, charges, PBC vectors, or unsupported Gaussian route keywords. Unmapped sections must be preserved in `MoleculeMetadata` / `RawRouteExtras` with explicit user warnings when exporting to lossy formats (e.g., `.gjf` -> `.xyz`).

---

## L. File Import & Export Compatibility Matrix

| Format & Extensions | Import | Export | Data Preserved | Data Lost / Limitations | Workflow Status | External Program Required? |
|---|---|---|---|---|---|---|
| **Gaussian Input** (`.gjf`, `.com`) | Yes | Yes | Link 0 (`%chk`, `%mem`, `%nprocshared`, `%oldchk`), route line (`#p ...`), title, charge/mult, Cartesian/Z-Matrix coords, `Tv` PBC vectors, ONIOM layers, `Fragment=N`, frozen flags (`-1`), `ModRedundant` block, additional input sections (basis/ECP/NBO) | Multi-step `--Link1--` chained jobs parsed as ordered `JobStep` list; exotic undocumented keywords preserved verbatim in `AdditionalInput` | Specified (Phase 2/3) | No (file I/O only); execution needs Gaussian |
| **Gaussian Output / Log** (`.log`, `.out`) | Yes | No (read-only) | Input orientation & standard orientation frames, SCF/ONIOM/MP2/CC energies, Opt/IRC/Scan/BOMD/ADMP trajectories, frequencies, normal modes, IR/Raman/VCD/ROA/Anharmonic/Vibronic, NMR shieldings, TD-DFT UV-Vis/ECD, Mulliken/APT/NBO/ESP charges, dipole/multipoles, termination status | Huge logs (`>100 MB`) parsed in streaming mode skipping raw 2-electron integral debug dumps; proprietary binary scratch not read | Specified (Phase 5/6) | No |
| **Gaussian Formatted Checkpoint** (`.fchk`, `.fch`) | Yes | No (or optional diagnostic export) | Nuclear charges, coordinates (Bohr), basis set exponents/contractions, Alpha/Beta orbital energies & MO coefficients, SCF/total density matrices, Mulliken/ESP charges, Cartesian gradient & Hessian, dipole, multipoles | Requires `D`/`E` Fortran exponent parsing; binary `.chk` must first be converted | Specified (Phase 5) | No |
| **Gaussian Binary Checkpoint** (`.chk`) | Via `formchk` | Via external job only | Full wavefunction & restart state (accessed indirectly through `.fchk`) | **Proprietary binary format — NOT parsed directly**; never reverse-engineered | Specified (Phase 6) | **Yes** (`formchk` utility from licensed Gaussian) |
| **Gaussian Cube** (`.cub`, `.cube`) | Yes | Yes | Title lines, atom count, origin (Bohr), 3 voxel axis vectors (supports orthogonal & skewed cells), atomic numbers/charges/Bohr coords, scalar 3D grid values, optional multi-MO (`NATOMS < 0`) header | Floating-point precision normalized to `f32` in GPU memory (`f64` option on export); ASCII write uses `12.6E` format | Specified (Phase 5) | **No** for load/save/math; **Yes** (`cubegen`) to generate from `.chk`/`.fchk` |
| **XYZ** (`.xyz`, multi-frame `.xyz`) | Yes | Yes | Element symbols, Cartesian coordinates (Å), comment line, multi-frame trajectories | **Loses:** bonds/bond orders, formal/partial charges, charge/multiplicity, PBC unit cell, ONIOM layers (warn user on export) | Specified (Phase 2) | No |
| **Protein Data Bank** (`.pdb`, `.ent`) | Yes | Yes | `ATOM`/`HETATM` records, serials, atom names, altLoc, residue names, chain ID, resSeq, iCode, coords (Å), occupancy, B-factor, element, formal charge, `CONECT`, `CRYST1` unit cell, `MODEL`/`ENDMDL` | Arbitrary free-text `REMARK` blocks preserved verbatim where possible; standard AMBER/CHARMM atom-name variants supported via `pdbtbx` | Specified (Phase 2) | No |
| **mmCIF / Crystallographic CIF** (`.cif`, `.mmcif`) | Yes | Yes (CIF/mmCIF) | Unit cell ($a,b,c,\alpha,\beta,\gamma$), space group, symmetry operations (expanded to P1 unit cell on import), fractional/Cartesian coords, occupancies, bio-macromolecule chains (`pdbtbx`) | Complex disordered occupancy groups flattened or flagged with alternate-location selector | Specified (Phase 3/4) | No |
| **MDL Molfile / SDfile** (`.mol`, `.sdf`) | Yes | Yes | V2000 & V3000 atom blocks, explicit bond connectivity & bond orders (`1,2,3,aromatic`), 2D/3D coords, formal charges, isotopes, stereo flags, SDF `<TAG>` key-value properties | 2D flat coordinates auto-flagged for optional 3D lift/`Clean` prompt | Specified (Phase 3) | No |
| **Sybyl MOL2** (`.mol2`, `.ml2`) | Yes | Yes | Atom coords, Tripos atom types, bond orders (`1,2,3,ar,am`), substructure/residue tags, partial charges, lone-pair handling option (`LP` pseudo-atoms) | Tripos-specific atom-type heuristics documented clearly | Specified (Phase 3) | No |
| **Workbench Project** (`.gvos`) | Yes | Yes | Complete workspace: all `MoleculeGroup`s, views, camera states, selections, linked `.cub` refs, MO active-space edits, spectra mixtures, job metadata | Independent native open JSON/ZIP schema (versioned `schema_version: 1`) | Specified (Phase 2) | No |
| **Raster / Vector Figures & Movies** (`.png`, `.tiff`, `.svg`, `.gif`, `.mp4`) | Export only | Yes | 3D offscreen MSAA high-DPI renders (PNG/TIFF), publication vector spectra/MO diagrams (SVG), vibrational/IRC animations (PNG seq/GIF/MP4) | `.mp4` video encoding requires external `ffmpeg` on `PATH` (GIF/PNG sequences work pure-Rust) | Specified (Phase 4/5) | Optional (`ffmpeg` for `.mp4`) |

---

## Format Parsing Safeguards

1. **Streaming & Bounded Allocation:** `.log` and `.cub` files can exceed hundreds of megabytes. Parsers operate over buffered byte streams (`BufReader` + line slices) with strict header dimension bounds (`nx * ny * nz <= max_voxels`) to prevent OOM crashes on malformed files.
2. **Fortran Number Quirks:** Gaussian `.fchk` and `.log` files frequently emit `1.23456D-05` (`D` exponent) and fixed-width columns without separating whitespace (`-123.456-789.012`). Dedicated fixed-width + `D`/`E` float parsers handle these cleanly without regex backtracking overhead.
3. **Explicit Export Warnings:** Exporting a system with charges, PBC vectors, or bond orders to `.xyz` surfaces a non-blocking summary dialog listing fields that `.xyz` cannot represent.
