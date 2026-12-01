//! 2D contour plane slicing (Marching Squares) for volumetric cube grids.

use crate::VolumetricGrid;
use crate::marching_cubes::{grid_to_world_angstrom, mapped_rainbow_color};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliceAxis {
    X,
    Y,
    Z,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContourSegment {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub color: [f32; 4],
}

/// Extracts 2D Marching-Squares iso-contour line segments along `axis` at normalized `slice_fraction` in `[0, 1]`.
#[must_use]
pub fn extract_plane_contours(
    grid: &VolumetricGrid,
    axis: SliceAxis,
    slice_fraction: f32,
    iso_levels: &[f32],
) -> Vec<ContourSegment> {
    let [nx, ny, nz] = grid.dimensions;
    if nx < 2 || ny < 2 || nz < 2 || grid.values.is_empty() {
        return Vec::new();
    }
    let stride = grid.nval.max(1);
    let val = |x: usize, y: usize, z: usize| -> f32 {
        let idx = ((x * ny + y) * nz + z) * stride;
        grid.values.get(idx).copied().unwrap_or(0.0)
    };
    let f = slice_fraction.clamp(0.0, 1.0);
    let (u_max, v_max) = match axis {
        SliceAxis::X => (ny - 1, nz - 1),
        SliceAxis::Y => (nx - 1, nz - 1),
        SliceAxis::Z => (nx - 1, ny - 1),
    };
    let fixed = match axis {
        SliceAxis::X => ((nx - 1) as f32 * f).round() as usize,
        SliceAxis::Y => ((ny - 1) as f32 * f).round() as usize,
        SliceAxis::Z => ((nz - 1) as f32 * f).round() as usize,
    };

    let sample_uv = |u: usize, v: usize| -> (f32, glam::Vec3) {
        let (x, y, z) = match axis {
            SliceAxis::X => (fixed, u, v),
            SliceAxis::Y => (u, fixed, v),
            SliceAxis::Z => (u, v, fixed),
        };
        (
            val(x, y, z),
            grid_to_world_angstrom(grid, x as f64, y as f64, z as f64),
        )
    };

    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for &lvl in iso_levels {
        lo = lo.min(lvl);
        hi = hi.max(lvl);
    }

    let mut out = Vec::new();
    for &level in iso_levels {
        let color = mapped_rainbow_color(level, lo, hi, 1.0);
        for u in 0..u_max {
            for v in 0..v_max {
                let (v0, p0) = sample_uv(u, v);
                let (v1, p1) = sample_uv(u + 1, v);
                let (v2, p2) = sample_uv(u + 1, v + 1);
                let (v3, p3) = sample_uv(u, v + 1);

                let vals = [v0, v1, v2, v3];
                let pts = [p0, p1, p2, p3];
                let mut mask = 0usize;
                for (k, &val_k) in vals.iter().enumerate() {
                    if val_k >= level {
                        mask |= 1 << k;
                    }
                }
                if mask == 0 || mask == 15 {
                    continue;
                }

                let interp = |a: usize, b: usize| -> [f32; 3] {
                    let denom = vals[b] - vals[a];
                    let t = if denom.abs() > 1e-12 {
                        ((level - vals[a]) / denom).clamp(0.0, 1.0)
                    } else {
                        0.5
                    };
                    pts[a].lerp(pts[b], t).to_array()
                };

                let edges: &[(usize, usize)] = match mask {
                    1 | 14 => &[(0, 3), (0, 1)],
                    2 | 13 => &[(0, 1), (1, 2)],
                    3 | 12 => &[(0, 3), (1, 2)],
                    4 | 11 => &[(1, 2), (2, 3)],
                    5 => &[(0, 3), (2, 3), (0, 1), (1, 2)],
                    6 | 9 => &[(0, 1), (2, 3)],
                    7 | 8 => &[(0, 3), (2, 3)],
                    10 => &[(0, 1), (0, 3), (1, 2), (2, 3)],
                    _ => &[],
                };
                for pair in edges.as_chunks::<2>().0 {
                    let a = interp(pair[0].0, pair[0].1);
                    let b = interp(pair[1].0, pair[1].1);
                    out.push(ContourSegment {
                        start: a,
                        end: b,
                        color,
                    });
                }
            }
        }
    }
    out
}
