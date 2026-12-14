# 3D Rendering & Volumetric Visualization Architecture

This specification covers **Sections F, G, and P** of the Phase 1 architectural specification (`molecular-visualization`, `volumetric-data`, `molecular-renderer`, and `image-export`).

---

## F. Molecular Display & 3D Interaction Analysis

### 1. Molecular Representation Pipeline (`wgpu`)

| Display Style | Geometry Primitive | Shader Strategy | Performance Target |
|---|---|---|---|
| **Ball & Stick** | Sphere impostors (`r = 0.25 * r_vdw` or scaled covalent) + Cylinder impostors | Ray-sphere & ray-cylinder intersection in fragment shader on screen-aligned/bounding quads & prisms; analytic normal & depth (`@builtin(frag_depth)`) | 100k+ atoms @ 60 FPS |
| **Space-Fill (CPK)** | Sphere impostors (`r = r_vdw`) | Same ray-sphere impostor shader with vdW radii; optional screen-space ambient occlusion (SSAO) | 100k+ atoms @ 60 FPS |
| **Tube / Licorice** | Cylinder impostors + hemispherical joint caps (`r_atom = r_bond`) | Ray-cylinder + cap sphere impostors | 100k+ bonds @ 60 FPS |
| **Wireframe** | Thin antialiased lines (`r = 1–2 px`) | Instanced line segments split at bond midpoint for dual-atom color | 500k+ bonds @ 60 FPS |
| **ONIOM Layers** | Mixed style per layer (`High` = Ball&Stick, `Med` = Tube, `Low` = Wireframe) | Layer mask in `AtomInstance` GPU struct drives per-instance draw list | Documented (`gv6.pdf`) |
| **Dummy / `Tv` Atoms** | Distinct wireframe octahedron / dashed vector arrows | Separate gizmo pipeline so non-chemical markers never visually blend with real nuclei | Documented (`gv6.pdf`) |

### 2. Visual Features & Interactive Camera
- **Lighting & Materials:** Configurable multi-light rig (key + fill + rim directional lights), specular highlights (`Blinn-Phong` or simplified metallic-roughness PBR), background gradient/solid color, and **Depth Cueing (Linear/Exponential Fog)** essential for perceiving depth in large biomolecules.
- **Orthographic / Perspective Projection:** Instant toggle; Orthographic is required for **Newman Projections** and crystallographic axis alignment.
- **Slab Clipping Planes:** Front/back Z-clipping planes (`near_clip`, `far_clip`) adjustable via UI sliders to slice into crowded active sites.
- **Labels & Vectors:**
  - **Screen-Space Text Labels:** MSDF/glyph-atlas instanced quads showing atom index, element, partial charge, NMR shift, bond length, or chirality (`R`/`S`) with optional depth-based fade.
  - **Vector Overlays:** Dipole moment arrow, vibrational displacement vectors, and PBC unit-cell wireframe box (`a`, `b`, `c` colored R/G/B).
- **GPU Selection & Picking:**
  - Dedicated offscreen `R32Uint` picking attachment encoding `(EntityKind << 28) | EntityIndex` (`Atom`, `Bond`, `GizmoHandle`).
  - Clicking or hover-probing (`Inquire` mode) reads a $1\times 1$ (or $5\times 5$ neighborhood) pixel asynchronously/on-click without maintaining duplicate CPU triangle meshes.
  - Selection highlighting via tinted rim-glow + crisp halo ring in the shading pass.

---

## G. Scientific Surfaces & Volumetric Visualization Analysis

### 1. Isosurface Extraction (`volumetric-data`)
- **Algorithm:** Parallelized **Marching Cubes** (Paul Bourke lookup tables, `rayon` across $16^3$ grid chunks) supporting arbitrary non-orthogonal lattice vectors ($\vec{v}_x, \vec{v}_y, \vec{v}_z$ from `.cub` headers).
- **Empty-Space Skipping:** Precomputed `(min, max)` per $16^3$ brick skips all bricks where `isovalue` $\notin [\min, \max]$, typically cutting extraction time by >85% on molecular orbitals and densities.
- **Gradient Normals:** Central finite-difference gradient $\nabla f(x,y,z)$ interpolated along cube edges yields smooth, artifact-free specular shading on curved orbital lobes without flat-faceted triangle seams.
- **Signed Dual-Lobe Mode (MOs & Spin Density):** Extracts $+\text{isovalue}$ (positive phase, e.g., blue/teal) and $-\text{isovalue}$ (negative phase, e.g., red/orange) concurrently into distinct colorable sub-meshes.

### 2. Mapped Surfaces & Color Ramps
- **Workflow:** Given primary density surface $S(\rho = \rho_0)$ and secondary scalar grid $V$ (e.g., Electrostatic Potential `ESP`), each vertex $\vec{p}_i \in S$ is transformed into $V$'s inverse lattice basis and **trilinearly interpolated** to obtain scalar $V(\vec{p}_i)$.
- **Color Mapping:** Diverging scientific colormaps (Red-Yellow-Green-Cyan-Blue default for ESP, plus colorblind-safe Viridis / Coolwarm options) with user-configurable `[min, max]` clamping and symmetric zero-centered mode.

### 3. Surface Display Modes & Transparency
- **Solid:** Standard opaque PBR/Phong pass with front/back face lighting.
- **Mesh / Wireframe:** Barycentric wireframe shader (`fwidth` anti-aliased grid lines) or index-edge draw without needing separate triangle edges.
- **Transparent (Order-Independent):** **Weighted Blended Order-Independent Transparency (WBOIT)** (`Rgba16Float` accumulation + `R8Unorm` revealage targets) in `wgpu`. *Why WBOIT?* Nested translucent orbital lobes and density cages over ball-and-stick cores suffer severe sorting popping under naive back-to-front triangle sorting; WBOIT is single-pass, camera-angle invariant, and fast!
- **2D Contours & Clipping Planes:** Arbitrary slice plane $(\vec{n}, d)$ evaluated via marching squares for iso-contour lines + textured false-color heatmap quad, plus fragment-shader `discard` clipping of 3D isosurfaces against the slice plane.

### 4. Cube Arithmetic & Difference Density
- Supports element-wise grid operations (`A + B`, `A - B`, `a*A + b*B`, `|A|`) when grids share dimensions/origin, or automatic trilinear resampling of grid B onto grid A's frame when grids differ (with explicit warning banner when resampling occurs).

---

## P. Memory & Rendering Performance Strategy

| Workload | Memory Budget | Optimization Strategy |
|---|---|---|
| **100,000-atom Protein (PDB)** | ~12 MB CPU (`Atom` core) + ~3.2 MB GPU instance buffer | Raycasted sphere/cylinder impostors; skip hydrogen instance upload when hidden; `rstar` spatial index for picking/rebond |
| **$256^3$ Volumetric Cube** | 64 MiB (`Vec<f32>`) | Downcast ASCII floats directly into `f32` during streaming parse (never materialize `Vec<String>` tokens); $16^3$ min-max brick culling |
| **100-frame MD / IRC Trajectory** | ~1.2 MB per 1k atoms x 100 frames | Store shared topology (`bonds`, `elements`, `labels`) once per `MoleculeGroup`; per-frame delta stores only `Vec<[f32; 3]>` positions & scalar energies |
| **Software / Headless Fallback** | No dedicated GPU required | Support `wgpu` software adapters (Microsoft WARP / Mesa `llvmpipe`) + pure-CPU raycasted PNG renderer (`rayon`) for headless CI visual tests and restricted VMs |

### High-DPI Image & Movie Export (`image-export`)
- **Offscreen MSAA Rendering:** Render directly to an offscreen `wgpu` texture up to `4x` or `8x` viewport resolution (e.g., `3840x2160` or `7680x4320`) with transparent background support (`RGBA8`) for publication-ready figures, bypassing screen resolution limits.
- **Movie Export:** Render animation frames (`Vibrations`, `Opt`, `IRC`, `Trajectory`, `Turntable`) to lossless PNG sequences, animated GIF/APNG (pure Rust `gif`/`png` crates), or optional external `ffmpeg` pipe for H.264/MP4.
