#![forbid(unsafe_code)]
//! Gaussian `.cub` / `.cube` volumetric scalar-field parser, writer, Marching Cubes, and contours.

pub mod contours;
pub mod marching_cubes;
pub mod pcm_cavity;

pub use contours::{ContourSegment, SliceAxis, extract_plane_contours};
pub use marching_cubes::{
    IsosurfaceMesh, extract_isosurface, mapped_rainbow_color, sample_world_angstrom,
};
pub use pcm_cavity::{PcmCavityGrids, PcmSolventPreset, generate_pcm_cavity_grids};

use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use molecular_geometry::rebond;
use molecule_core::{Element, angstrom_to_bohr, bohr_to_angstrom};
use molecule_model::{Atom, Molecule};
use thiserror::Error;

/// Safety cap: 512M voxels (~2 GiB as f32) and 1M atoms to reject malformed adversarial headers.
pub const MAX_CUBE_VOXELS: usize = 512 * 1024 * 1024;
pub const MAX_CUBE_ATOMS: usize = 1_000_000;

#[derive(Debug, Error)]
pub enum CubeError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("unexpected end of cube file at {0}")]
    UnexpectedEof(&'static str),
    #[error("invalid cube header line '{line}': {reason}")]
    InvalidHeader { line: String, reason: &'static str },
    #[error("cube voxel count {0} exceeds maximum supported limit {MAX_CUBE_VOXELS}")]
    GridTooLarge(usize),
    #[error("expected {expected} voxel values, found {found}")]
    ValueCountMismatch { expected: usize, found: usize },
    #[error("cube grid dimensions mismatch: {0:?} vs {1:?}")]
    DimensionMismatch([usize; 3], [usize; 3]),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CubeAtom {
    pub atomic_number: u8,
    pub charge: f64,
    /// Position in Bohr.
    pub position_bohr: [f64; 3],
}

use serde::{Deserialize, Serialize};

/// 3D scalar volumetric grid loaded from or saved to a Gaussian `.cube` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VolumetricGrid {
    pub title: String,
    pub subtitle: String,
    /// Grid origin in Bohr.
    pub origin_bohr: [f64; 3],
    /// Voxel step vectors in Bohr (rows: X, Y, Z).
    pub axes_bohr: [[f64; 3]; 3],
    pub dimensions: [usize; 3],
    pub nval: usize,
    pub orbital_ids: Vec<i32>,
    pub atoms: Vec<CubeAtom>,
    /// Row-major `z` slowest, `y` middle, `x` fastest (`nval` interleaved if > 1).
    pub values: Vec<f32>,
}

impl VolumetricGrid {
    /// Parses a Gaussian `.cube` file from a buffered reader using reusable line buffers.
    pub fn from_reader<R: BufRead>(mut reader: R) -> Result<Self, CubeError> {
        let mut buf = String::with_capacity(256);
        let mut read_next = |out: &mut String, label: &'static str| -> Result<(), CubeError> {
            out.clear();
            let n = reader.read_line(out)?;
            if n == 0 {
                return Err(CubeError::UnexpectedEof(label));
            }
            Ok(())
        };

        read_next(&mut buf, "title line 1")?;
        let title = buf.trim_end().to_string();

        read_next(&mut buf, "subtitle line 2")?;
        let subtitle = buf.trim_end().to_string();

        read_next(&mut buf, "atom count / origin line 3")?;
        let mut parts3 = buf.split_whitespace();
        let p0 = parts3.next().ok_or_else(|| CubeError::InvalidHeader {
            line: buf.clone(),
            reason: "expected at least 4 fields (NATOMS OX OY OZ)",
        })?;
        let p1 = parts3.next().ok_or_else(|| CubeError::InvalidHeader {
            line: buf.clone(),
            reason: "expected at least 4 fields (NATOMS OX OY OZ)",
        })?;
        let p2 = parts3.next().ok_or_else(|| CubeError::InvalidHeader {
            line: buf.clone(),
            reason: "expected at least 4 fields (NATOMS OX OY OZ)",
        })?;
        let p3 = parts3.next().ok_or_else(|| CubeError::InvalidHeader {
            line: buf.clone(),
            reason: "expected at least 4 fields (NATOMS OX OY OZ)",
        })?;
        let raw_natoms: i32 = p0.parse().map_err(|_| CubeError::InvalidHeader {
            line: buf.clone(),
            reason: "invalid NATOMS integer",
        })?;
        let has_mo_header = raw_natoms < 0;
        let natoms = raw_natoms.unsigned_abs() as usize;
        let origin_bohr = [
            parse_f64(p1, &buf)?,
            parse_f64(p2, &buf)?,
            parse_f64(p3, &buf)?,
        ];
        let nval: usize = if let Some(p4) = parts3.next() {
            p4.parse::<usize>()
                .map_err(|_| CubeError::InvalidHeader {
                    line: buf.clone(),
                    reason: "invalid NVAL integer",
                })?
                .max(1)
        } else {
            1
        };

        let mut dimensions = [0usize; 3];
        let mut axes_bohr = [[0.0f64; 3]; 3];
        for axis_idx in 0..3 {
            read_next(&mut buf, "voxel axis line")?;
            let mut parts = buf.split_whitespace();
            let (Some(a0), Some(a1), Some(a2), Some(a3)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                return Err(CubeError::InvalidHeader {
                    line: buf,
                    reason: "expected 4 fields (N VX VY VZ)",
                });
            };
            let raw_n: i32 = a0.parse().map_err(|_| CubeError::InvalidHeader {
                line: buf.clone(),
                reason: "invalid voxel count",
            })?;
            let scale = if raw_n < 0 {
                angstrom_to_bohr(1.0)
            } else {
                1.0
            };
            dimensions[axis_idx] = raw_n.unsigned_abs() as usize;
            axes_bohr[axis_idx] = [
                parse_f64(a1, &buf)? * scale,
                parse_f64(a2, &buf)? * scale,
                parse_f64(a3, &buf)? * scale,
            ];
        }

        if natoms > MAX_CUBE_ATOMS {
            return Err(CubeError::InvalidHeader {
                line: buf,
                reason: "NATOMS exceeds safety cap",
            });
        }
        let mut atoms = Vec::with_capacity(natoms.min(4096));
        for _ in 0..natoms {
            read_next(&mut buf, "atom record")?;
            let mut parts = buf.split_whitespace();
            let (Some(a0), Some(a1), Some(a2), Some(a3), Some(a4)) = (
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
            ) else {
                return Err(CubeError::InvalidHeader {
                    line: buf,
                    reason: "expected 5 fields (Z CHARGE X Y Z)",
                });
            };
            let z_i32: i32 = a0.parse().map_err(|_| CubeError::InvalidHeader {
                line: buf.clone(),
                reason: "invalid atomic number",
            })?;
            atoms.push(CubeAtom {
                atomic_number: u8::try_from(z_i32.max(0)).unwrap_or(0),
                charge: parse_f64(a1, &buf)?,
                position_bohr: [
                    parse_f64(a2, &buf)?,
                    parse_f64(a3, &buf)?,
                    parse_f64(a4, &buf)?,
                ],
            });
        }

        let total_voxels = dimensions[0]
            .checked_mul(dimensions[1])
            .and_then(|v| v.checked_mul(dimensions[2]))
            .and_then(|v| v.checked_mul(nval))
            .ok_or(CubeError::GridTooLarge(usize::MAX))?;
        if total_voxels > MAX_CUBE_VOXELS {
            return Err(CubeError::GridTooLarge(total_voxels));
        }

        let mut orbital_ids = Vec::new();
        let mut values = Vec::with_capacity(total_voxels);
        let mut pending_mo_tokens = has_mo_header;
        let mut expected_mo_count: Option<usize> = None;

        loop {
            buf.clear();
            if reader.read_line(&mut buf)? == 0 {
                break;
            }
            for tok in buf.split_whitespace() {
                if pending_mo_tokens {
                    if let Some(count) = expected_mo_count {
                        let orb_id: i32 = tok.parse().map_err(|_| CubeError::InvalidHeader {
                            line: buf.clone(),
                            reason: "invalid MO index in negative-NATOMS cube",
                        })?;
                        orbital_ids.push(orb_id);
                        if orbital_ids.len() >= count {
                            pending_mo_tokens = false;
                        }
                        continue;
                    } else {
                        let count: usize = tok.parse().map_err(|_| CubeError::InvalidHeader {
                            line: buf.clone(),
                            reason: "invalid MO count in negative-NATOMS cube",
                        })?;
                        expected_mo_count = Some(count);
                        if count == 0 {
                            pending_mo_tokens = false;
                        }
                        continue;
                    }
                }
                values.push(parse_f32_fast(tok, &buf)?);
            }
        }

        if values.len() != total_voxels {
            return Err(CubeError::ValueCountMismatch {
                expected: total_voxels,
                found: values.len(),
            });
        }
        if values.iter().any(|v| !v.is_finite()) {
            return Err(CubeError::InvalidHeader {
                line: String::new(),
                reason: "cube contains non-finite scalar voxel value (NaN/Inf)",
            });
        }

        Ok(Self {
            title,
            subtitle,
            origin_bohr,
            axes_bohr,
            dimensions,
            nval,
            orbital_ids,
            atoms,
            values,
        })
    }

    pub fn from_file(path: &Path) -> Result<Self, CubeError> {
        let file = File::open(path)?;
        Self::from_reader(BufReader::new(file))
    }

    /// Formats the grid back into standard Gaussian ASCII `.cube` format (Bohr units).
    #[must_use]
    pub fn to_cube_string(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "{}", self.title);
        let _ = writeln!(out, "{}", self.subtitle);
        let natoms_out = if self.orbital_ids.is_empty() {
            self.atoms.len() as i32
        } else {
            -(self.atoms.len() as i32)
        };
        let _ = writeln!(
            out,
            "{:5} {:11.6} {:11.6} {:11.6} {:4}",
            natoms_out, self.origin_bohr[0], self.origin_bohr[1], self.origin_bohr[2], self.nval
        );
        for i in 0..3 {
            let _ = writeln!(
                out,
                "{:5} {:11.6} {:11.6} {:11.6}",
                self.dimensions[i],
                self.axes_bohr[i][0],
                self.axes_bohr[i][1],
                self.axes_bohr[i][2]
            );
        }
        for atom in &self.atoms {
            let _ = writeln!(
                out,
                "{:5} {:11.6} {:11.6} {:11.6} {:11.6}",
                atom.atomic_number,
                atom.charge,
                atom.position_bohr[0],
                atom.position_bohr[1],
                atom.position_bohr[2]
            );
        }
        if !self.orbital_ids.is_empty() {
            let _ = write!(out, "{:5}", self.orbital_ids.len());
            for orb in &self.orbital_ids {
                let _ = write!(out, " {:5}", orb);
            }
            let _ = writeln!(out);
        }
        for (idx, val) in self.values.iter().enumerate() {
            let _ = write!(out, " {:12.5E}", val);
            if (idx + 1) % 6 == 0 {
                let _ = writeln!(out);
            }
        }
        if !self.values.len().is_multiple_of(6) {
            let _ = writeln!(out);
        }
        out
    }

    /// Extracts embedded molecular geometry converted from Bohr to Angstroms and rebonded.
    #[must_use]
    pub fn to_molecule(&self, id: u64) -> Molecule {
        let mut mol = Molecule::new(id, self.title.clone());
        for a in &self.atoms {
            let el = Element::from_atomic_number(a.atomic_number).unwrap_or(Element::DUMMY);
            mol.add_atom(Atom::new(
                el,
                [
                    bohr_to_angstrom(a.position_bohr[0]),
                    bohr_to_angstrom(a.position_bohr[1]),
                    bohr_to_angstrom(a.position_bohr[2]),
                ],
            ));
        }
        rebond(&mut mol, 0.45);
        mol
    }

    #[must_use]
    pub fn min_max(&self) -> (f32, f32) {
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        for &v in &self.values {
            if v < lo {
                lo = v;
            }
            if v > hi {
                hi = v;
            }
        }
        if self.values.is_empty() {
            (0.0, 0.0)
        } else {
            (lo, hi)
        }
    }

    /// Computes `self - other` (difference density / difference potential) on matching grids.
    pub fn subtract(&self, other: &Self) -> Result<Self, CubeError> {
        if self.dimensions != other.dimensions || self.nval != other.nval {
            return Err(CubeError::DimensionMismatch(
                self.dimensions,
                other.dimensions,
            ));
        }
        let values = self
            .values
            .iter()
            .zip(&other.values)
            .map(|(a, b)| a - b)
            .collect();
        Ok(Self {
            title: format!("Difference: {} - {}", self.title, other.title),
            subtitle: "Cube difference".to_string(),
            values,
            ..self.clone()
        })
    }
}

#[inline]
fn parse_f32_fast(tok: &str, line: &str) -> Result<f32, CubeError> {
    if !tok.as_bytes().iter().any(|&b| b == b'D' || b == b'd') {
        tok.parse::<f32>().map_err(|_| CubeError::InvalidHeader {
            line: line.to_string(),
            reason: "invalid scalar voxel float",
        })
    } else {
        tok.replace(['D', 'd'], "E")
            .parse::<f32>()
            .map_err(|_| CubeError::InvalidHeader {
                line: line.to_string(),
                reason: "invalid scalar voxel float",
            })
    }
}

#[inline]
fn parse_f64(tok: &str, line: &str) -> Result<f64, CubeError> {
    if !tok.as_bytes().iter().any(|&b| b == b'D' || b == b'd') {
        tok.parse::<f64>().map_err(|_| CubeError::InvalidHeader {
            line: line.to_string(),
            reason: "invalid floating point number",
        })
    } else {
        tok.replace(['D', 'd'], "E")
            .parse::<f64>()
            .map_err(|_| CubeError::InvalidHeader {
                line: line.to_string(),
                reason: "invalid floating point number",
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_example_cube_and_roundtrip() {
        let sample =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/water_density.cube");
        let grid = VolumetricGrid::from_file(&sample).unwrap();
        assert_eq!(grid.atoms.len(), 3);
        assert_eq!(grid.dimensions, [30, 38, 34]);
        assert_eq!(grid.values.len(), 30 * 38 * 34);
        let (lo, hi) = grid.min_max();
        assert!(lo >= 0.0 && hi > 1.0);

        let text = grid.to_cube_string();
        let reparsed = VolumetricGrid::from_reader(text.as_bytes()).unwrap();
        assert_eq!(reparsed.dimensions, grid.dimensions);
        assert_eq!(reparsed.atoms.len(), grid.atoms.len());
        assert_eq!(reparsed.values.len(), grid.values.len());

        let mesh = extract_isosurface(&grid, 0.02, [0.2, 0.6, 0.9, 1.0], false, None);
        assert!(
            !mesh.vertices.is_empty(),
            "expected non-empty isosurface on water_density.cube"
        );
        assert_eq!(mesh.indices.len() % 3, 0);

        let contours = extract_plane_contours(&grid, SliceAxis::Z, 0.5, &[0.005, 0.02, 0.08]);
        assert!(!contours.is_empty(), "expected non-empty Z-slice contours");
    }

    #[test]
    fn rejects_oversized_dimensions_nan_and_truncated_cubes() {
        let oversized_voxels = "\
title
sub
    1  0.0 0.0 0.0
100000 0.1 0.0 0.0
100000 0.0 0.1 0.0
100000 0.0 0.0 0.1
    1  1.0 0.0 0.0 0.0
";
        assert!(matches!(
            VolumetricGrid::from_reader(oversized_voxels.as_bytes()),
            Err(CubeError::GridTooLarge(_))
        ));

        let oversized_atoms = "\
title
sub
 99999999 0.0 0.0 0.0
   10 0.1 0.0 0.0
   10 0.0 0.1 0.0
   10 0.0 0.0 0.1
";
        assert!(matches!(
            VolumetricGrid::from_reader(oversized_atoms.as_bytes()),
            Err(CubeError::InvalidHeader { .. })
        ));

        let nan_voxel = "\
title
sub
    1  0.0 0.0 0.0
    2  0.1 0.0 0.0
    2  0.0 0.1 0.0
    2  0.0 0.0 0.1
    1  1.0 0.0 0.0 0.0
0.1 0.2 NaN 0.4 0.5 0.6 0.7 0.8
";
        assert!(matches!(
            VolumetricGrid::from_reader(nan_voxel.as_bytes()),
            Err(CubeError::InvalidHeader { .. })
        ));
    }

    #[test]
    fn mapped_isosurface_deduplicates_vertices_and_samples_colors() {
        let sample =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/water_density.cube");
        let grid = VolumetricGrid::from_file(&sample).unwrap();
        let mesh = extract_isosurface(
            &grid,
            0.02,
            [0.2, 0.6, 0.9, 0.8],
            false,
            Some((&grid, 0.0, 0.2)),
        );
        assert!(!mesh.vertices.is_empty());
        assert_eq!(mesh.indices.len() % 3, 0);
        // Edge deduplication must share vertices across adjacent cubes in each slice.
        assert!(mesh.vertices.len() < mesh.indices.len());
        assert!(mesh.colors.iter().all(|c| c[3] > 0.7));
    }
}
