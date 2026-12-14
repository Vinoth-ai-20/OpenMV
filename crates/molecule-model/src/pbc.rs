//! Periodic Boundary Conditions (1D/2D/3D unit cell) representation.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PbcDimension {
    OneD = 1,
    TwoD = 2,
    ThreeD = 3,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnitCell {
    pub dimension: PbcDimension,
    /// Lattice vectors in Angstroms: rows are a, b, c.
    pub vectors: [[f64; 3]; 3],
    pub space_group: Option<String>,
    pub display_supercell: [u8; 3],
}

impl UnitCell {
    /// Builds a 3D unit cell from crystallographic lengths (Å) and angles (degrees).
    #[must_use]
    pub fn from_parameters(
        a: f64,
        b: f64,
        c: f64,
        alpha_deg: f64,
        beta_deg: f64,
        gamma_deg: f64,
    ) -> Self {
        let alpha = alpha_deg.to_radians();
        let beta = beta_deg.to_radians();
        let gamma = gamma_deg.to_radians();

        let ax = a;
        let bx = b * gamma.cos();
        let by = b * gamma.sin();
        let cx = c * beta.cos();
        let cy = c * (alpha.cos() - beta.cos() * gamma.cos()) / gamma.sin().max(1e-12);
        let cz_sq = (c * c - cx * cx - cy * cy).max(0.0);
        let cz = cz_sq.sqrt();

        Self {
            dimension: PbcDimension::ThreeD,
            vectors: [[ax, 0.0, 0.0], [bx, by, 0.0], [cx, cy, cz]],
            space_group: None,
            display_supercell: [1, 1, 1],
        }
    }

    /// Converts fractional coordinates `[u, v, w]` into Cartesian Angstroms.
    #[must_use]
    pub fn fractional_to_cartesian(&self, frac: [f64; 3]) -> [f64; 3] {
        let [va, vb, vc] = self.vectors;
        [
            frac[0] * va[0] + frac[1] * vb[0] + frac[2] * vc[0],
            frac[0] * va[1] + frac[1] * vb[1] + frac[2] * vc[1],
            frac[0] * va[2] + frac[1] * vb[2] + frac[2] * vc[2],
        ]
    }
}
