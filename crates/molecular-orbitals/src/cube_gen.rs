//! Pure-Rust Rayon-parallel Gaussian Type Orbital (GTO) 3D volumetric evaluator
//! for `.fchk` files: Molecular Orbitals, Total/Spin Electron Density, and
//! Analytical Electrostatic Potential (`V_ESP`), outputting standard `VolumetricGrid`s.

use gaussian_output_parser::FchkData;
use molecule_core::angstrom_to_bohr;
use rayon::prelude::*;
use thiserror::Error;
use volumetric_data::{CubeAtom, VolumetricGrid};

use crate::MoDiagram;

#[derive(Debug, Error)]
pub enum CubeGenError {
    #[error(".fchk does not contain basis shell metadata required for native cube generation")]
    MissingBasisData,
    #[error(".fchk basis/MO dimensions mismatch (expected {expected}, got {actual})")]
    DimensionMismatch { expected: usize, actual: usize },
    #[error("requested orbital index {0} (1-based) is out of range (max {1})")]
    InvalidOrbitalIndex(usize, usize),
    #[error(".fchk contains neither Total SCF Density nor occupied MO coefficients")]
    MissingDensityData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeCubeKind {
    MoAlpha(usize),
    MoBeta(usize),
    Homo,
    Lumo,
    Density,
    SpinDensity,
    ElectrostaticPotential,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeCubeQuality {
    Coarse,
    Medium,
    Fine,
}

impl NativeCubeQuality {
    #[must_use]
    pub fn spacing_bohr(self) -> f64 {
        match self {
            Self::Coarse => 0.38,
            Self::Medium => 0.24,
            Self::Fine => 0.14,
        }
    }
}

#[derive(Clone, Copy)]
enum ShellBasisKind {
    S,
    P,
    Sp,
    D5,
    D6,
    F7,
    F10,
}

impl ShellBasisKind {
    fn from_fchk(shell_type: i32) -> Option<Self> {
        match shell_type {
            0 => Some(Self::S),
            1 => Some(Self::P),
            -1 => Some(Self::Sp),
            2 => Some(Self::D6),
            -2 => Some(Self::D5),
            3 => Some(Self::F10),
            -3 => Some(Self::F7),
            _ => None,
        }
    }

    fn num_aos(self) -> usize {
        match self {
            Self::S => 1,
            Self::P => 3,
            Self::Sp => 4,
            Self::D5 => 5,
            Self::D6 => 6,
            Self::F7 => 7,
            Self::F10 => 10,
        }
    }
}

struct ContractedShell {
    kind: ShellBasisKind,
    center_bohr: [f64; 3],
    ao_offset: usize,
    r_cut2: f64,
    exponents: Vec<f64>,
    c1: Vec<f64>,
    c2: Vec<f64>,
    /// Pre-multiplied Gaussian normalization weights per primitive (`c * cart_norm(alpha, ...)`)
    nc1: Vec<f64>,
    nc2: Vec<f64>,
    nc3: Vec<f64>,
}

const SQRT_3: f64 = 1.732_050_807_568_877_2;
const SQRT_5: f64 = 2.236_067_977_499_79;
const FRAC_SQRT3_2: f64 = 0.866_025_403_784_438_6;
const FRAC_SQRT15_2: f64 = 1.936_491_673_103_708_5;
const SQRT_3_8: f64 = 0.612_372_435_695_794_5;
const SQRT_5_8: f64 = 0.790_569_415_042_094_9;

#[inline]
fn double_factorial_odd(n: usize) -> f64 {
    match n {
        0 => 1.0,
        1 => 1.0,
        2 => 3.0,
        3 => 15.0,
        _ => {
            let mut acc = 1.0_f64;
            let mut k = 1usize;
            for _ in 0..n {
                acc *= k as f64;
                k += 2;
            }
            acc
        }
    }
}

#[inline]
fn cart_norm(alpha: f64, lx: usize, ly: usize, lz: usize) -> f64 {
    let l_tot = lx + ly + lz;
    let pre = (2.0 * alpha / std::f64::consts::PI).powf(0.75);
    let ang = (4.0 * alpha).powf(0.5 * l_tot as f64)
        / (double_factorial_odd(lx) * double_factorial_odd(ly) * double_factorial_odd(lz)).sqrt();
    pre * ang
}

fn build_shells(fchk: &FchkData) -> Result<(Vec<ContractedShell>, usize), CubeGenError> {
    let n_shells = fchk.shell_types.len();
    if n_shells == 0
        || fchk.primitives_per_shell.len() != n_shells
        || fchk.shell_coords_bohr.len() != n_shells
    {
        return Err(CubeGenError::MissingBasisData);
    }

    let mut shells = Vec::with_capacity(n_shells);
    let mut prim_idx = 0usize;
    let mut ao_offset = 0usize;

    for i in 0..n_shells {
        let n_prim = fchk.primitives_per_shell[i];
        if prim_idx + n_prim > fchk.primitive_exponents.len()
            || prim_idx + n_prim > fchk.contraction_coeffs.len()
        {
            return Err(CubeGenError::MissingBasisData);
        }
        let kind =
            ShellBasisKind::from_fchk(fchk.shell_types[i]).ok_or(CubeGenError::MissingBasisData)?;

        let exps = fchk.primitive_exponents[prim_idx..prim_idx + n_prim].to_vec();
        let c1 = fchk.contraction_coeffs[prim_idx..prim_idx + n_prim].to_vec();
        let c2 = if matches!(kind, ShellBasisKind::Sp)
            && prim_idx + n_prim <= fchk.sp_contraction_coeffs.len()
        {
            fchk.sp_contraction_coeffs[prim_idx..prim_idx + n_prim].to_vec()
        } else {
            Vec::new()
        };

        let min_alpha = exps
            .iter()
            .copied()
            .filter(|&a| a > 0.0)
            .fold(f64::INFINITY, f64::min)
            .max(1e-4);
        // exp(-alpha * r^2) < 1e-8 => r^2 > 18.42 / alpha (conservative padding)
        let r_cut2 = 24.0 / min_alpha;
        let num_aos = kind.num_aos();

        let mut nc1 = Vec::with_capacity(n_prim);
        let mut nc2 = Vec::with_capacity(n_prim);
        let mut nc3 = Vec::with_capacity(n_prim);
        for k in 0..n_prim {
            let alpha = exps[k];
            let cv1 = c1[k];
            match kind {
                ShellBasisKind::S => nc1.push(cv1 * cart_norm(alpha, 0, 0, 0)),
                ShellBasisKind::P => nc1.push(cv1 * cart_norm(alpha, 1, 0, 0)),
                ShellBasisKind::Sp => {
                    nc1.push(cv1 * cart_norm(alpha, 0, 0, 0));
                    let cv2 = c2.get(k).copied().unwrap_or(0.0);
                    nc2.push(cv2 * cart_norm(alpha, 1, 0, 0));
                }
                ShellBasisKind::D5 => nc1.push(cv1 * cart_norm(alpha, 2, 0, 0)),
                ShellBasisKind::D6 => {
                    nc1.push(cv1 * cart_norm(alpha, 2, 0, 0));
                    nc2.push(cv1 * cart_norm(alpha, 1, 1, 0));
                }
                ShellBasisKind::F7 => nc1.push(cv1 * cart_norm(alpha, 3, 0, 0)),
                ShellBasisKind::F10 => {
                    nc1.push(cv1 * cart_norm(alpha, 3, 0, 0));
                    nc2.push(cv1 * cart_norm(alpha, 2, 1, 0));
                    nc3.push(cv1 * cart_norm(alpha, 1, 1, 1));
                }
            }
        }

        shells.push(ContractedShell {
            kind,
            center_bohr: fchk.shell_coords_bohr[i],
            ao_offset,
            r_cut2,
            exponents: exps,
            c1,
            c2,
            nc1,
            nc2,
            nc3,
        });
        prim_idx += n_prim;
        ao_offset += num_aos;
    }

    Ok((shells, ao_offset))
}

#[inline]
fn eval_active_shells_at_point(
    shells: &[ContractedShell],
    active_shell_indices: &[usize],
    x: f64,
    y: f64,
    z: f64,
    out_ao: &mut [f64],
) {
    out_ao.fill(0.0);
    for &sh_idx in active_shell_indices {
        let sh = &shells[sh_idx];
        let dx = x - sh.center_bohr[0];
        let dy = y - sh.center_bohr[1];
        let dz = z - sh.center_bohr[2];
        let r2 = dx * dx + dy * dy + dz * dz;
        if r2 > sh.r_cut2 {
            continue;
        }
        let off = sh.ao_offset;
        match sh.kind {
            ShellBasisKind::S => {
                let mut sum = 0.0;
                for (&alpha, &nc) in sh.exponents.iter().zip(sh.nc1.iter()) {
                    sum += nc * (-alpha * r2).exp();
                }
                out_ao[off] = sum;
            }
            ShellBasisKind::P => {
                let mut rad = 0.0;
                for (&alpha, &nc) in sh.exponents.iter().zip(sh.nc1.iter()) {
                    rad += nc * (-alpha * r2).exp();
                }
                out_ao[off] = rad * dx;
                out_ao[off + 1] = rad * dy;
                out_ao[off + 2] = rad * dz;
            }
            ShellBasisKind::Sp => {
                let mut s_rad = 0.0;
                let mut p_rad = 0.0;
                for k in 0..sh.exponents.len() {
                    let e = (-sh.exponents[k] * r2).exp();
                    s_rad += sh.nc1[k] * e;
                    p_rad += sh.nc2[k] * e;
                }
                out_ao[off] = s_rad;
                out_ao[off + 1] = p_rad * dx;
                out_ao[off + 2] = p_rad * dy;
                out_ao[off + 3] = p_rad * dz;
            }
            ShellBasisKind::D5 => {
                let mut rad = 0.0;
                for (&alpha, &nc) in sh.exponents.iter().zip(sh.nc1.iter()) {
                    rad += nc * (-alpha * r2).exp();
                }
                let xx = dx * dx;
                let yy = dy * dy;
                let zz = dz * dz;
                out_ao[off] = rad * (zz - 0.5 * (xx + yy));
                out_ao[off + 1] = rad * SQRT_3 * dx * dz;
                out_ao[off + 2] = rad * SQRT_3 * dy * dz;
                out_ao[off + 3] = rad * FRAC_SQRT3_2 * (xx - yy);
                out_ao[off + 4] = rad * SQRT_3 * dx * dy;
            }
            ShellBasisKind::D6 => {
                let mut r_diag = 0.0;
                let mut r_off = 0.0;
                for k in 0..sh.exponents.len() {
                    let e = (-sh.exponents[k] * r2).exp();
                    r_diag += sh.nc1[k] * e;
                    r_off += sh.nc2[k] * e;
                }
                out_ao[off] = r_diag * dx * dx;
                out_ao[off + 1] = r_diag * dy * dy;
                out_ao[off + 2] = r_diag * dz * dz;
                out_ao[off + 3] = r_off * dx * dy;
                out_ao[off + 4] = r_off * dx * dz;
                out_ao[off + 5] = r_off * dy * dz;
            }
            ShellBasisKind::F7 => {
                let mut rad = 0.0;
                for (&alpha, &nc) in sh.exponents.iter().zip(sh.nc1.iter()) {
                    rad += nc * (-alpha * r2).exp();
                }
                let xx = dx * dx;
                let yy = dy * dy;
                let zz = dz * dz;
                out_ao[off] = rad * 0.5 * dz * (2.0 * zz - 3.0 * xx - 3.0 * yy);
                out_ao[off + 1] = rad * SQRT_3_8 * dx * (4.0 * zz - xx - yy);
                out_ao[off + 2] = rad * SQRT_3_8 * dy * (4.0 * zz - xx - yy);
                out_ao[off + 3] = rad * FRAC_SQRT15_2 * dz * (xx - yy);
                out_ao[off + 4] = rad * (SQRT_5 * SQRT_3) * dx * dy * dz;
                out_ao[off + 5] = rad * SQRT_5_8 * dx * (xx - 3.0 * yy);
                out_ao[off + 6] = rad * SQRT_5_8 * dy * (3.0 * xx - yy);
            }
            ShellBasisKind::F10 => {
                let mut r300 = 0.0;
                let mut r210 = 0.0;
                let mut r111 = 0.0;
                for k in 0..sh.exponents.len() {
                    let e = (-sh.exponents[k] * r2).exp();
                    r300 += sh.nc1[k] * e;
                    r210 += sh.nc2[k] * e;
                    r111 += sh.nc3[k] * e;
                }
                let xx = dx * dx;
                let yy = dy * dy;
                let zz = dz * dz;
                out_ao[off] = r300 * xx * dx;
                out_ao[off + 1] = r300 * yy * dy;
                out_ao[off + 2] = r300 * zz * dz;
                out_ao[off + 3] = r210 * dx * yy;
                out_ao[off + 4] = r210 * xx * dy;
                out_ao[off + 5] = r210 * xx * dz;
                out_ao[off + 6] = r210 * dx * zz;
                out_ao[off + 7] = r210 * dy * zz;
                out_ao[off + 8] = r210 * yy * dz;
                out_ao[off + 9] = r111 * dx * dy * dz;
            }
        }
    }
}

fn eval_density_quadratic(ao: &[f64], lower_tri_p: &[f64], n_basis: usize) -> f64 {
    let mut rho = 0.0;
    for mu in 0..n_basis {
        let a_mu = ao[mu];
        if a_mu.abs() < 1e-10 {
            continue;
        }
        let row_start = mu * (mu + 1) / 2;
        let mut partial = 0.5 * lower_tri_p[row_start + mu] * a_mu;
        for nu in 0..mu {
            partial += lower_tri_p[row_start + nu] * ao[nu];
        }
        rho += 2.0 * a_mu * partial;
    }
    rho
}

fn lower_triangle_from_mos(
    mo_coeffs: &[f64],
    n_basis: usize,
    occ_count: usize,
    occ_weight: f64,
) -> Vec<f64> {
    let tri_len = n_basis * (n_basis + 1) / 2;
    let mut p = vec![0.0_f64; tri_len];
    let n_occ = occ_count.min(mo_coeffs.len() / n_basis.max(1));
    for mo in 0..n_occ {
        let c = &mo_coeffs[mo * n_basis..(mo + 1) * n_basis];
        for mu in 0..n_basis {
            let row = mu * (mu + 1) / 2;
            let cmu = c[mu] * occ_weight;
            for nu in 0..=mu {
                p[row + nu] += cmu * c[nu];
            }
        }
    }
    p
}

/// Evaluates `erf(x)` accurately cleanly in pure Rust (Abramowitz & Stegun 7.1.26, max err 1.5e-7).
#[inline]
fn erf_approx(x: f64) -> f64 {
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let ax = x.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * ax);
    let y = 1.0
        - (((((1.061_405_429 * t - 1.453_152_027) * t) + 1.421_413_741) * t - 0.284_496_736) * t
            + 0.254_829_592)
            * t
            * (-ax * ax).exp();
    sign * y
}

/// 1D Cartesian overlap moment along axis `c`: `int x^a (x-AB)^b exp(-alpha*x^2 - beta*(x-AB)^2) dx`
fn overlap_1d_axis(ax: f64, bx: f64, alpha: f64, beta: f64, la: usize, lb: usize) -> f64 {
    let zeta = alpha + beta;
    let px = (alpha * ax + beta * bx) / zeta;
    let pa = px - ax;
    let pb = px - bx;
    let ab = ax - bx;
    let pre = (std::f64::consts::PI / zeta).sqrt() * (-alpha * beta * ab * ab / zeta).exp();

    let mut sum = 0.0;
    for i in 0..=la {
        let bin_a = binom(la, i);
        let pa_pow = pa.powi((la - i) as i32);
        for j in 0..=lb {
            let k = i + j;
            if k % 2 != 0 {
                continue;
            }
            let bin_b = binom(lb, j);
            let pb_pow = pb.powi((lb - j) as i32);
            let dbl = double_factorial_odd(k / 2);
            let int_gauss = dbl / (2.0 * zeta).powf(0.5 * k as f64);
            sum += bin_a * bin_b * pa_pow * pb_pow * int_gauss;
        }
    }
    pre * sum
}

#[inline]
fn binom(n: usize, k: usize) -> f64 {
    if k > n {
        return 0.0;
    }
    let mut num = 1.0_f64;
    let mut den = 1.0_f64;
    for i in 0..k {
        num *= (n - i) as f64;
        den *= (i + 1) as f64;
    }
    num / den
}

struct EspGaussianSource {
    center_bohr: [f64; 3],
    zeta: f64,
    charge_weight: f64,
}

type CartAoCombos = Vec<Vec<([usize; 3], f64)>>;

fn expand_shell_cartesian_components(kind: ShellBasisKind) -> CartAoCombos {
    match kind {
        ShellBasisKind::S => vec![vec![([0, 0, 0], 1.0)]],
        ShellBasisKind::P => vec![
            vec![([1, 0, 0], 1.0)],
            vec![([0, 1, 0], 1.0)],
            vec![([0, 0, 1], 1.0)],
        ],
        ShellBasisKind::Sp => vec![
            vec![([0, 0, 0], 1.0)],
            vec![([1, 0, 0], 1.0)],
            vec![([0, 1, 0], 1.0)],
            vec![([0, 0, 1], 1.0)],
        ],
        ShellBasisKind::D6 => vec![
            vec![([2, 0, 0], 1.0)],
            vec![([0, 2, 0], 1.0)],
            vec![([0, 0, 2], 1.0)],
            vec![([1, 1, 0], 1.0)],
            vec![([1, 0, 1], 1.0)],
            vec![([0, 1, 1], 1.0)],
        ],
        ShellBasisKind::D5 => vec![
            vec![([0, 0, 2], 1.0), ([2, 0, 0], -0.5), ([0, 2, 0], -0.5)],
            vec![([1, 0, 1], SQRT_3)],
            vec![([0, 1, 1], SQRT_3)],
            vec![([2, 0, 0], FRAC_SQRT3_2), ([0, 2, 0], -FRAC_SQRT3_2)],
            vec![([1, 1, 0], SQRT_3)],
        ],
        ShellBasisKind::F10 => vec![
            vec![([3, 0, 0], 1.0)],
            vec![([0, 3, 0], 1.0)],
            vec![([0, 0, 3], 1.0)],
            vec![([1, 2, 0], 1.0)],
            vec![([2, 1, 0], 1.0)],
            vec![([2, 0, 1], 1.0)],
            vec![([1, 0, 2], 1.0)],
            vec![([0, 1, 2], 1.0)],
            vec![([0, 2, 1], 1.0)],
            vec![([1, 1, 1], 1.0)],
        ],
        ShellBasisKind::F7 => vec![
            vec![([0, 0, 3], 1.0), ([2, 0, 1], -1.5), ([0, 2, 1], -1.5)],
            vec![
                ([1, 0, 2], 4.0 * SQRT_3_8),
                ([3, 0, 0], -SQRT_3_8),
                ([1, 2, 0], -SQRT_3_8),
            ],
            vec![
                ([0, 1, 2], 4.0 * SQRT_3_8),
                ([2, 1, 0], -SQRT_3_8),
                ([0, 3, 0], -SQRT_3_8),
            ],
            vec![([2, 0, 1], FRAC_SQRT15_2), ([0, 2, 1], -FRAC_SQRT15_2)],
            vec![([1, 1, 1], SQRT_5 * SQRT_3)],
            vec![([3, 0, 0], SQRT_5_8), ([1, 2, 0], -3.0 * SQRT_5_8)],
            vec![([2, 1, 0], 3.0 * SQRT_5_8), ([0, 3, 0], -SQRT_5_8)],
        ],
    }
}

fn build_esp_sources(shells: &[ContractedShell], density_tri: &[f64]) -> Vec<EspGaussianSource> {
    let shell_ao_combos: Vec<CartAoCombos> = shells
        .iter()
        .map(|sh| expand_shell_cartesian_components(sh.kind))
        .collect();

    let mut sources = Vec::with_capacity(512);
    for i in 0..shells.len() {
        let sa = &shells[i];
        let comps_a = &shell_ao_combos[i];
        for j in 0..=i {
            let sb = &shells[j];
            let comps_b = &shell_ao_combos[j];
            let sym_factor = if i == j { 1.0 } else { 2.0 };
            let ab2 = (sa.center_bohr[0] - sb.center_bohr[0]).powi(2)
                + (sa.center_bohr[1] - sb.center_bohr[1]).powi(2)
                + (sa.center_bohr[2] - sb.center_bohr[2]).powi(2);

            for (pa, &alpha) in sa.exponents.iter().enumerate() {
                for (pb, &beta) in sb.exponents.iter().enumerate() {
                    let zeta = alpha + beta;
                    let mu_exp = alpha * beta / zeta;
                    if mu_exp * ab2 > 22.0 {
                        continue;
                    }
                    let px = (alpha * sa.center_bohr[0] + beta * sb.center_bohr[0]) / zeta;
                    let py = (alpha * sa.center_bohr[1] + beta * sb.center_bohr[1]) / zeta;
                    let pz = (alpha * sa.center_bohr[2] + beta * sb.center_bohr[2]) / zeta;

                    let mut q_total = 0.0;
                    for (la_idx, term_a) in comps_a.iter().enumerate() {
                        let ca = if matches!(sa.kind, ShellBasisKind::Sp) && la_idx > 0 {
                            sa.c2.get(pa).copied().unwrap_or(0.0)
                        } else {
                            sa.c1[pa]
                        };
                        if ca == 0.0 {
                            continue;
                        }
                        let ao_a = sa.ao_offset + la_idx;
                        let max_lb = if i == j { la_idx + 1 } else { comps_b.len() };
                        for (lb_idx, term_b) in comps_b[..max_lb].iter().enumerate() {
                            let cb = if matches!(sb.kind, ShellBasisKind::Sp) && lb_idx > 0 {
                                sb.c2.get(pb).copied().unwrap_or(0.0)
                            } else {
                                sb.c1[pb]
                            };
                            if cb == 0.0 {
                                continue;
                            }
                            let ao_b = sb.ao_offset + lb_idx;
                            let (hi, lo) = if ao_a >= ao_b {
                                (ao_a, ao_b)
                            } else {
                                (ao_b, ao_a)
                            };
                            let p_val = density_tri[hi * (hi + 1) / 2 + lo];
                            if p_val.abs() < 1e-10 {
                                continue;
                            }
                            let pair_mult = if i == j && la_idx != lb_idx {
                                2.0
                            } else {
                                sym_factor
                            };
                            let mut s_prim = 0.0;
                            for &(ang_a, w_a) in term_a {
                                let na = cart_norm(alpha, ang_a[0], ang_a[1], ang_a[2]);
                                for &(ang_b, w_b) in term_b {
                                    let nb = cart_norm(beta, ang_b[0], ang_b[1], ang_b[2]);
                                    let sx = overlap_1d_axis(
                                        sa.center_bohr[0],
                                        sb.center_bohr[0],
                                        alpha,
                                        beta,
                                        ang_a[0],
                                        ang_b[0],
                                    );
                                    let sy = overlap_1d_axis(
                                        sa.center_bohr[1],
                                        sb.center_bohr[1],
                                        alpha,
                                        beta,
                                        ang_a[1],
                                        ang_b[1],
                                    );
                                    let sz = overlap_1d_axis(
                                        sa.center_bohr[2],
                                        sb.center_bohr[2],
                                        alpha,
                                        beta,
                                        ang_a[2],
                                        ang_b[2],
                                    );
                                    s_prim += w_a * w_b * na * nb * sx * sy * sz;
                                }
                            }
                            q_total += pair_mult * p_val * ca * cb * s_prim;
                        }
                    }

                    if q_total.abs() > 1e-7 {
                        sources.push(EspGaussianSource {
                            center_bohr: [px, py, pz],
                            zeta,
                            charge_weight: q_total,
                        });
                    }
                }
            }
        }
    }
    sources
}

/// Evaluates a 3D `VolumetricGrid` (Orbital, Electron Density, Spin Density, or Analytical ESP)
/// natively in pure Rust across Rayon worker threads directly from parsed `.fchk` basis data.
pub fn generate_cube_from_fchk(
    fchk: &FchkData,
    kind: NativeCubeKind,
    quality: NativeCubeQuality,
) -> Result<VolumetricGrid, CubeGenError> {
    let (shells, total_aos) = build_shells(fchk)?;
    let n_basis = if fchk.num_basis_functions > 0 {
        fchk.num_basis_functions
    } else {
        total_aos
    };
    if total_aos != n_basis {
        return Err(CubeGenError::DimensionMismatch {
            expected: n_basis,
            actual: total_aos,
        });
    }

    let atom_coords_bohr: Vec<[f64; 3]> = fchk
        .coordinates_angstrom
        .iter()
        .map(|&p| {
            [
                angstrom_to_bohr(p[0]),
                angstrom_to_bohr(p[1]),
                angstrom_to_bohr(p[2]),
            ]
        })
        .collect();
    let cube_atoms: Vec<CubeAtom> = fchk
        .atomic_numbers
        .iter()
        .zip(atom_coords_bohr.iter())
        .enumerate()
        .map(|(i, (&z, &pos))| CubeAtom {
            atomic_number: z,
            charge: fchk.nuclear_charges.get(i).copied().unwrap_or(f64::from(z)),
            position_bohr: pos,
        })
        .collect();

    let mut min_bohr = [f64::INFINITY; 3];
    let mut max_bohr = [f64::NEG_INFINITY; 3];
    let pad_bohr = 6.2_f64;
    for p in &atom_coords_bohr {
        for k in 0..3 {
            min_bohr[k] = min_bohr[k].min(p[k] - pad_bohr);
            max_bohr[k] = max_bohr[k].max(p[k] + pad_bohr);
        }
    }
    if atom_coords_bohr.is_empty() {
        min_bohr = [-4.0; 3];
        max_bohr = [4.0; 3];
    }

    let step = quality.spacing_bohr();
    let nx = (((max_bohr[0] - min_bohr[0]) / step).ceil() as usize + 1).clamp(8, 160);
    let ny = (((max_bohr[1] - min_bohr[1]) / step).ceil() as usize + 1).clamp(8, 160);
    let nz = (((max_bohr[2] - min_bohr[2]) / step).ceil() as usize + 1).clamp(8, 160);

    let diagram = MoDiagram::from_fchk(fchk);
    enum EvalPlan<'a> {
        Mo {
            coeffs: &'a [f64],
            label: String,
        },
        Density {
            lower_tri: Vec<f64>,
            label: &'static str,
        },
        Esp {
            sources: Vec<EspGaussianSource>,
            nuclei: Vec<([f64; 3], f64)>,
        },
    }

    let plan = match kind {
        NativeCubeKind::Homo => {
            let idx = diagram
                .homo_alpha
                .ok_or(CubeGenError::InvalidOrbitalIndex(1, n_basis))?;
            let max_mos = fchk.alpha_mo_coefficients.len() / n_basis;
            if idx == 0 || idx > max_mos {
                return Err(CubeGenError::InvalidOrbitalIndex(idx, max_mos));
            }
            EvalPlan::Mo {
                coeffs: &fchk.alpha_mo_coefficients[(idx - 1) * n_basis..idx * n_basis],
                label: format!("HOMO (MO #{idx} Alpha)"),
            }
        }
        NativeCubeKind::Lumo => {
            let idx = diagram
                .lumo_alpha
                .ok_or(CubeGenError::InvalidOrbitalIndex(1, n_basis))?;
            let max_mos = fchk.alpha_mo_coefficients.len() / n_basis;
            if idx == 0 || idx > max_mos {
                return Err(CubeGenError::InvalidOrbitalIndex(idx, max_mos));
            }
            EvalPlan::Mo {
                coeffs: &fchk.alpha_mo_coefficients[(idx - 1) * n_basis..idx * n_basis],
                label: format!("LUMO (MO #{idx} Alpha)"),
            }
        }
        NativeCubeKind::MoAlpha(idx) => {
            let max_mos = fchk.alpha_mo_coefficients.len() / n_basis;
            if idx == 0 || idx > max_mos {
                return Err(CubeGenError::InvalidOrbitalIndex(idx, max_mos));
            }
            EvalPlan::Mo {
                coeffs: &fchk.alpha_mo_coefficients[(idx - 1) * n_basis..idx * n_basis],
                label: format!("MO #{idx} (Alpha)"),
            }
        }
        NativeCubeKind::MoBeta(idx) => {
            let coeffs_all = if fchk.beta_mo_coefficients.is_empty() {
                &fchk.alpha_mo_coefficients
            } else {
                &fchk.beta_mo_coefficients
            };
            let max_mos = coeffs_all.len() / n_basis;
            if idx == 0 || idx > max_mos {
                return Err(CubeGenError::InvalidOrbitalIndex(idx, max_mos));
            }
            EvalPlan::Mo {
                coeffs: &coeffs_all[(idx - 1) * n_basis..idx * n_basis],
                label: format!("MO #{idx} (Beta)"),
            }
        }
        NativeCubeKind::Density => {
            let expected_tri = n_basis * (n_basis + 1) / 2;
            let lower_tri = if fchk.total_scf_density.len() == expected_tri {
                fchk.total_scf_density.clone()
            } else if fchk.alpha_mo_coefficients.len() >= n_basis {
                if fchk.beta_mo_coefficients.is_empty() {
                    lower_triangle_from_mos(
                        &fchk.alpha_mo_coefficients,
                        n_basis,
                        fchk.num_alpha,
                        2.0,
                    )
                } else {
                    let mut p = lower_triangle_from_mos(
                        &fchk.alpha_mo_coefficients,
                        n_basis,
                        fchk.num_alpha,
                        1.0,
                    );
                    let pb = lower_triangle_from_mos(
                        &fchk.beta_mo_coefficients,
                        n_basis,
                        fchk.num_beta,
                        1.0,
                    );
                    for (a, b) in p.iter_mut().zip(pb.iter()) {
                        *a += *b;
                    }
                    p
                }
            } else {
                return Err(CubeGenError::MissingDensityData);
            };
            EvalPlan::Density {
                lower_tri,
                label: "Total Electron Density (SCF)",
            }
        }
        NativeCubeKind::SpinDensity => {
            let expected_tri = n_basis * (n_basis + 1) / 2;
            let lower_tri = if fchk.spin_scf_density.len() == expected_tri {
                fchk.spin_scf_density.clone()
            } else if !fchk.beta_mo_coefficients.is_empty() {
                let mut p = lower_triangle_from_mos(
                    &fchk.alpha_mo_coefficients,
                    n_basis,
                    fchk.num_alpha,
                    1.0,
                );
                let pb = lower_triangle_from_mos(
                    &fchk.beta_mo_coefficients,
                    n_basis,
                    fchk.num_beta,
                    1.0,
                );
                for (a, b) in p.iter_mut().zip(pb.iter()) {
                    *a -= *b;
                }
                p
            } else {
                vec![0.0; expected_tri]
            };
            EvalPlan::Density {
                lower_tri,
                label: "Spin Density (alpha - beta)",
            }
        }
        NativeCubeKind::ElectrostaticPotential => {
            let expected_tri = n_basis * (n_basis + 1) / 2;
            let lower_tri = if fchk.total_scf_density.len() == expected_tri {
                fchk.total_scf_density.clone()
            } else if !fchk.alpha_mo_coefficients.is_empty() {
                lower_triangle_from_mos(
                    &fchk.alpha_mo_coefficients,
                    n_basis,
                    fchk.num_alpha,
                    if fchk.beta_mo_coefficients.is_empty() {
                        2.0
                    } else {
                        1.0
                    },
                )
            } else {
                return Err(CubeGenError::MissingDensityData);
            };
            let sources = build_esp_sources(&shells, &lower_tri);
            let nuclei: Vec<([f64; 3], f64)> = cube_atoms
                .iter()
                .map(|a| (a.position_bohr, a.charge))
                .collect();
            EvalPlan::Esp { sources, nuclei }
        }
    };

    let slices: Vec<Vec<f32>> = (0..nx)
        .into_par_iter()
        .map(|ix| {
            let x = min_bohr[0] + ix as f64 * step;
            let mut slice = vec![0.0_f32; ny * nz];
            let mut ao_buf = vec![0.0_f64; n_basis];
            let mut x_shells: Vec<usize> = Vec::with_capacity(shells.len());
            for (si, sh) in shells.iter().enumerate() {
                let dx = x - sh.center_bohr[0];
                if dx * dx <= sh.r_cut2 {
                    x_shells.push(si);
                }
            }
            let mut xy_shells: Vec<usize> = Vec::with_capacity(x_shells.len());

            for iy in 0..ny {
                let y = min_bohr[1] + iy as f64 * step;
                let base = iy * nz;
                if !matches!(plan, EvalPlan::Esp { .. }) {
                    xy_shells.clear();
                    for &si in &x_shells {
                        let sh = &shells[si];
                        let dx = x - sh.center_bohr[0];
                        let dy = y - sh.center_bohr[1];
                        if dx * dx + dy * dy <= sh.r_cut2 {
                            xy_shells.push(si);
                        }
                    }
                    if xy_shells.is_empty() {
                        continue;
                    }
                }
                for iz in 0..nz {
                    let z = min_bohr[2] + iz as f64 * step;
                    let val = match &plan {
                        EvalPlan::Mo { coeffs, .. } => {
                            eval_active_shells_at_point(&shells, &xy_shells, x, y, z, &mut ao_buf);
                            ao_buf
                                .iter()
                                .zip(coeffs.iter())
                                .map(|(a, c)| a * c)
                                .sum::<f64>()
                        }
                        EvalPlan::Density { lower_tri, .. } => {
                            eval_active_shells_at_point(&shells, &xy_shells, x, y, z, &mut ao_buf);
                            eval_density_quadratic(&ao_buf, lower_tri, n_basis)
                        }
                        EvalPlan::Esp { sources, nuclei } => {
                            let mut v_nuc = 0.0_f64;
                            for &(pos, z_chg) in nuclei {
                                let dx = x - pos[0];
                                let dy = y - pos[1];
                                let dz = z - pos[2];
                                let r = (dx * dx + dy * dy + dz * dz).sqrt().max(0.08);
                                v_nuc += z_chg / r;
                            }
                            let mut v_el = 0.0_f64;
                            for src in sources {
                                let dx = x - src.center_bohr[0];
                                let dy = y - src.center_bohr[1];
                                let dz = z - src.center_bohr[2];
                                let r2 = dx * dx + dy * dy + dz * dz;
                                let u2 = src.zeta * r2;
                                // For sqrt(u2) > 5.29, erf(u) == 1.0 to 7e-14 -> skip exp() completely.
                                let pot = if u2 > 28.0 {
                                    1.0 / r2.sqrt()
                                } else if u2 < 1e-8 {
                                    2.0 * (src.zeta / std::f64::consts::PI).sqrt()
                                        * (1.0 - u2 / 3.0)
                                } else {
                                    erf_approx(u2.sqrt()) / r2.sqrt()
                                };
                                v_el += src.charge_weight * pot;
                            }
                            v_nuc - v_el
                        }
                    };
                    slice[base + iz] = val as f32;
                }
            }
            slice
        })
        .collect();

    let mut values = vec![0.0_f32; nx * ny * nz];
    for (ix, sl) in slices.into_iter().enumerate() {
        let start = ix * ny * nz;
        values[start..start + ny * nz].copy_from_slice(&sl);
    }

    let (title, subtitle) = match &plan {
        EvalPlan::Mo { label, .. } => (
            format!("{}: {label}", fchk.title),
            "Native OpenQB GTO 3D Molecular Orbital".into(),
        ),
        EvalPlan::Density { label, .. } => (
            format!("{}: {label}", fchk.title),
            "Native OpenQB GTO 3D Electron Density".into(),
        ),
        EvalPlan::Esp { .. } => (
            format!("{}: Electrostatic Potential", fchk.title),
            "Native OpenQB Analytical Boys ESP".into(),
        ),
    };

    Ok(VolumetricGrid {
        title,
        subtitle,
        origin_bohr: min_bohr,
        axes_bohr: [[step, 0.0, 0.0], [0.0, step, 0.0], [0.0, 0.0, step]],
        dimensions: [nx, ny, nz],
        nval: 1,
        orbital_ids: Vec::new(),
        atoms: cube_atoms,
        values,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gaussian_output_parser::parse_fchk_file;
    use std::path::Path;

    #[test]
    fn evaluates_water_density_mo_and_esp_quantitatively() {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/water_freq.fchk");
        let fchk = parse_fchk_file(&sample).unwrap();

        let step = NativeCubeQuality::Coarse.spacing_bohr();
        let dv = step * step * step;

        let fine_step = NativeCubeQuality::Fine.spacing_bohr();
        let fine_dv = fine_step * fine_step * fine_step;
        let dens = generate_cube_from_fchk(&fchk, NativeCubeKind::Density, NativeCubeQuality::Fine)
            .unwrap();
        let integral_e: f64 = dens.values.iter().map(|&v| f64::from(v) * fine_dv).sum();
        assert!(
            (integral_e - fchk.num_electrons as f64).abs() < 0.25,
            "integrated electron density {integral_e} vs expected {}",
            fchk.num_electrons
        );

        let homo = generate_cube_from_fchk(&fchk, NativeCubeKind::Homo, NativeCubeQuality::Coarse)
            .unwrap();
        let norm_homo: f64 = homo
            .values
            .iter()
            .map(|&v| f64::from(v) * f64::from(v) * dv)
            .sum();
        assert!(
            (norm_homo - 1.0).abs() < 0.05,
            "HOMO orbital norm integral {norm_homo} vs 1.0"
        );

        let esp = generate_cube_from_fchk(
            &fchk,
            NativeCubeKind::ElectrostaticPotential,
            NativeCubeQuality::Coarse,
        )
        .unwrap();
        assert_eq!(esp.dimensions, homo.dimensions);
        assert!(esp.values.iter().any(|&v| v < -0.01));
        assert!(esp.values.iter().any(|&v| v > 0.05));
    }
}
