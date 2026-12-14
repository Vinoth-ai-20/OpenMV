//! 3D surface & spectral waterfall mesh builders for scientific results visualization
//! (2D Potential Energy Scans -> 3D heightfields, Multi-spectrum 3D Waterfalls).

use crate::SpectrumSeries;

#[derive(Debug, Clone, PartialEq)]
pub struct Surface3DMesh {
    pub vertices: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub grid_lines: Vec<([f32; 3], [f32; 3], [f32; 4])>,
    pub x_label: String,
    pub y_label: String,
    pub z_label: String,
    pub val_min: f64,
    pub val_max: f64,
}

const HARTREE_TO_KCAL_MOL: f64 = 627.509_474_063_1;

/// Maps scalar normalized `t in [0, 1]` to scientific diverging colormap (Blue -> Cyan -> Green -> Yellow -> Red).
#[must_use]
pub fn colormap_viridis_like(t: f32) -> [f32; 4] {
    let t = t.clamp(0.0, 1.0);
    let (r, g, b) = if t < 0.25 {
        let u = t / 0.25;
        (0.12, 0.28 + 0.62 * u, 0.92)
    } else if t < 0.5 {
        let u = (t - 0.25) / 0.25;
        (0.12 + 0.15 * u, 0.90, 0.92 - 0.68 * u)
    } else if t < 0.75 {
        let u = (t - 0.5) / 0.25;
        (0.27 + 0.68 * u, 0.90 - 0.12 * u, 0.24 - 0.14 * u)
    } else {
        let u = (t - 0.75) / 0.25;
        (0.95, 0.78 - 0.62 * u, 0.10)
    };
    [r, g, b, 1.0]
}

/// Generates a synthetic 2D PES energy landscape (`nx x ny`) for immediate 3D graph exploration.
#[must_use]
pub fn sample_demo_pes_2d(nx: usize, ny: usize) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let nx = nx.max(4);
    let ny = ny.max(4);
    let xs: Vec<f64> = (0..nx)
        .map(|i| -180.0 + 360.0 * (i as f64 / (nx - 1) as f64))
        .collect();
    let ys: Vec<f64> = (0..ny)
        .map(|j| -180.0 + 360.0 * (j as f64 / (ny - 1) as f64))
        .collect();
    let mut energies = Vec::with_capacity(nx * ny);
    for &y in &ys {
        for &x in &xs {
            let xr = x.to_radians();
            let yr = y.to_radians();
            // Smooth conformational double-rotor energy landscape (~kcal/mol converted to Ha)
            let kcal = 4.2 * (1.0 - (3.0 * xr).cos())
                + 3.1 * (1.0 - (2.0 * yr).cos())
                + 2.4 * ((xr - yr).cos() + 1.0)
                + 1.8 * (-((xr - 0.9).powi(2) + (yr + 0.7).powi(2))).exp();
            energies.push(-154.0 + kcal / HARTREE_TO_KCAL_MOL);
        }
    }
    (xs, ys, energies)
}

/// Builds a 3D PES heightfield (`X = coord1`, `Y = relative energy (kcal/mol)`, `Z = coord2`)
/// centered inside `[-4, 4] x [-2.2, 2.2] x [-4, 4]` for crisp arcball inspection.
#[must_use]
pub fn build_pes_3d_surface(
    xs: &[f64],
    ys: &[f64],
    energies_ha: &[f64],
    x_label: &str,
    z_label: &str,
) -> Surface3DMesh {
    let nx = xs.len();
    let ny = ys.len();
    if nx < 2 || ny < 2 || energies_ha.len() < nx * ny {
        return Surface3DMesh {
            vertices: Vec::new(),
            normals: Vec::new(),
            colors: Vec::new(),
            indices: Vec::new(),
            grid_lines: Vec::new(),
            x_label: x_label.into(),
            y_label: "Rel. Energy (kcal/mol)".into(),
            z_label: z_label.into(),
            val_min: 0.0,
            val_max: 0.0,
        };
    }

    let min_ha = energies_ha[..nx * ny]
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min);
    let rel_kcal: Vec<f64> = energies_ha[..nx * ny]
        .iter()
        .map(|&e| (e - min_ha) * HARTREE_TO_KCAL_MOL)
        .collect();
    let max_kcal = rel_kcal.iter().copied().fold(1e-4_f64, f64::max);

    let x0 = xs.iter().copied().fold(f64::INFINITY, f64::min);
    let x1 = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let y0 = ys.iter().copied().fold(f64::INFINITY, f64::min);
    let y1 = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let dx_span = (x1 - x0).max(1e-6);
    let dy_span = (y1 - y0).max(1e-6);

    let span_xz = 4.0_f32;
    let span_h = 3.2_f32;
    let y_base = -1.4_f32;

    let mut pos_grid = vec![[0.0_f32; 3]; nx * ny];
    let mut colors = Vec::with_capacity(nx * ny);
    for (iy, &yv) in ys.iter().enumerate().take(ny) {
        for (ix, &xv) in xs.iter().enumerate().take(nx) {
            let idx = iy * nx + ix;
            let px = (((xv - x0) / dx_span) * 2.0 - 1.0) as f32 * span_xz;
            let pz = (((yv - y0) / dy_span) * 2.0 - 1.0) as f32 * span_xz;
            let t = (rel_kcal[idx] / max_kcal) as f32;
            let py = y_base + t * span_h;
            pos_grid[idx] = [px, py, pz];
            colors.push(colormap_viridis_like(t));
        }
    }

    let mut normals = vec![[0.0_f32, 1.0, 0.0]; nx * ny];
    for iy in 0..ny {
        for ix in 0..nx {
            let left = pos_grid[iy * nx + ix.saturating_sub(1)];
            let right = pos_grid[iy * nx + (ix + 1).min(nx - 1)];
            let down = pos_grid[iy.saturating_sub(1) * nx + ix];
            let up = pos_grid[(iy + 1).min(ny - 1) * nx + ix];
            let tx = [right[0] - left[0], right[1] - left[1], right[2] - left[2]];
            let tz = [up[0] - down[0], up[1] - down[1], up[2] - down[2]];
            // tz x tx gives +Y normal
            let n = [
                tz[1] * tx[2] - tz[2] * tx[1],
                tz[2] * tx[0] - tz[0] * tx[2],
                tz[0] * tx[1] - tz[1] * tx[0],
            ];
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
            normals[iy * nx + ix] = [n[0] / len, n[1] / len, n[2] / len];
        }
    }

    let mut indices = Vec::with_capacity((nx - 1) * (ny - 1) * 6);
    let mut grid_lines = Vec::new();
    for iy in 0..(ny - 1) {
        for ix in 0..(nx - 1) {
            let i00 = (iy * nx + ix) as u32;
            let i10 = (iy * nx + ix + 1) as u32;
            let i01 = ((iy + 1) * nx + ix) as u32;
            let i11 = ((iy + 1) * nx + ix + 1) as u32;
            indices.extend_from_slice(&[i00, i01, i10, i10, i01, i11]);
        }
    }

    // Subtle dark-gray surface wireframe isolines + bounding box axes
    let wire_col = [0.15_f32, 0.17, 0.20, 0.45];
    for iy in 0..ny {
        for ix in 0..(nx - 1) {
            let a = pos_grid[iy * nx + ix];
            let b = pos_grid[iy * nx + ix + 1];
            grid_lines.push((
                [a[0], a[1] + 0.015, a[2]],
                [b[0], b[1] + 0.015, b[2]],
                wire_col,
            ));
        }
    }
    for ix in 0..nx {
        for iy in 0..(ny - 1) {
            let a = pos_grid[iy * nx + ix];
            let b = pos_grid[(iy + 1) * nx + ix];
            grid_lines.push((
                [a[0], a[1] + 0.015, a[2]],
                [b[0], b[1] + 0.015, b[2]],
                wire_col,
            ));
        }
    }
    push_axis_box(&mut grid_lines, span_xz, y_base, span_h);

    Surface3DMesh {
        vertices: pos_grid,
        normals,
        colors,
        indices,
        grid_lines,
        x_label: x_label.into(),
        y_label: "Rel. Energy (kcal/mol)".into(),
        z_label: z_label.into(),
        val_min: 0.0,
        val_max: max_kcal,
    }
}

/// Builds a 3D Spectral Waterfall mesh comparing multiple `SpectrumSeries` along the Z depth axis.
#[must_use]
pub fn build_waterfall_3d_surface(series: &[&SpectrumSeries], z_label: &str) -> Surface3DMesh {
    if series.is_empty() || series[0].curve.is_empty() {
        return build_pes_3d_surface(&[], &[], &[], "Axis X", z_label);
    }
    let first_curve = &series[0].curve;
    let x_vals: Vec<f64> = first_curve.iter().map(|p| p[0]).collect();
    let nx = x_vals.len();
    let nz = series.len().max(2);

    let y_max = series
        .iter()
        .flat_map(|s| s.curve.iter().map(|p| p[1]))
        .fold(1e-6_f64, f64::max);
    let x0 = x_vals[0];
    let x1 = x_vals[nx - 1];
    let dx = (x1 - x0).abs().max(1e-6);

    let span_x = 4.2_f32;
    let span_z = 3.2_f32;
    let span_y = 3.0_f32;
    let y_base = -1.3_f32;

    let mut vertices = Vec::new();
    let mut normals = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    let mut grid_lines = Vec::new();

    for (s_idx, s) in series.iter().enumerate() {
        let tz = if series.len() > 1 {
            (s_idx as f32 / (series.len() - 1) as f32) * 2.0 - 1.0
        } else {
            0.0
        };
        let pz = tz * span_z;
        let ribbon_half_z = (span_z / nz as f32) * 0.35;
        let base_v = vertices.len() as u32;

        // Downsample very dense curves cleanly for snappy 3D waterfall rendering
        let stride = (s.curve.len() / 220).max(1);
        let pts: Vec<[f64; 2]> = s.curve.iter().step_by(stride).copied().collect();
        for (pi, &[x, y]) in pts.iter().enumerate() {
            let tx = ((x - x0) / (x1 - x0).max(1e-6)) as f32;
            let px = (if s.invert_x { 1.0 - tx } else { tx } * 2.0 - 1.0) * span_x;
            let ty = (y / y_max).clamp(0.0, 1.0) as f32;
            let py = y_base + ty * span_y;
            let col = colormap_viridis_like(ty);
            // Extrude thin shaded ribbon along Z for each spectrum slice
            vertices.push([px, y_base, pz]);
            normals.push([0.0, 0.0, 1.0]);
            colors.push([0.16, 0.22, 0.35, 1.0]);

            vertices.push([px, py, pz + ribbon_half_z]);
            normals.push([0.0, 0.7, 0.7]);
            colors.push(col);

            if pi + 1 < pts.len() {
                let v0 = base_v + (pi as u32) * 2;
                let v1 = v0 + 1;
                let v2 = v0 + 2;
                let v3 = v0 + 3;
                indices.extend_from_slice(&[v0, v1, v2, v2, v1, v3]);

                let [nx_raw, ny_raw] = pts[pi + 1];
                let ntx = ((nx_raw - x0) / dx) as f32;
                let npx = (if s.invert_x { 1.0 - ntx } else { ntx } * 2.0 - 1.0) * span_x;
                let nty = (ny_raw / y_max).clamp(0.0, 1.0) as f32;
                let npy = y_base + nty * span_y;
                grid_lines.push((
                    [px, py + 0.01, pz + ribbon_half_z],
                    [npx, npy + 0.01, pz + ribbon_half_z],
                    [1.0, 1.0, 1.0, 0.9],
                ));
            }
        }
    }
    push_axis_box(&mut grid_lines, span_x, y_base, span_y);

    Surface3DMesh {
        vertices,
        normals,
        colors,
        indices,
        grid_lines,
        x_label: series[0].x_label.clone(),
        y_label: series[0].y_label.clone(),
        z_label: z_label.into(),
        val_min: 0.0,
        val_max: y_max,
    }
}

fn push_axis_box(out: &mut Vec<([f32; 3], [f32; 3], [f32; 4])>, span_xz: f32, y0: f32, h: f32) {
    let x_col = [0.95_f32, 0.35, 0.35, 1.0];
    let y_col = [0.35_f32, 0.95, 0.45, 1.0];
    let z_col = [0.35_f32, 0.65, 0.98, 1.0];
    let o = [-span_xz, y0, -span_xz];
    out.push((o, [span_xz, y0, -span_xz], x_col));
    out.push((o, [-span_xz, y0 + h, -span_xz], y_col));
    out.push((o, [-span_xz, y0, span_xz], z_col));
    let frame_col = [0.55_f32, 0.60, 0.68, 0.55];
    out.push(([span_xz, y0, -span_xz], [span_xz, y0, span_xz], frame_col));
    out.push(([-span_xz, y0, span_xz], [span_xz, y0, span_xz], frame_col));
}
