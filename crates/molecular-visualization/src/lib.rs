//! Molecular visualization policies: color schemes, labels, clipping, fog, and vector overlays.

use molecule_core::Element;
use molecule_model::{Atom, ChargeModel, Molecule, OniomLayer};
use preferences::DisplayStyle;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ColorScheme {
    #[default]
    ElementCpk,
    PartialCharge(ChargeModel),
    OniomLayer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AtomLabelMode {
    #[default]
    None,
    Symbol,
    Index,
    SymbolAndIndex,
    PartialCharge,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplayOptions {
    pub style: DisplayStyle,
    pub color_scheme: ColorScheme,
    pub label_mode: AtomLabelMode,
    pub show_hydrogens: bool,
    pub show_dummy_atoms: bool,
    pub show_bond_lengths: bool,
    pub show_unit_cell: bool,
    pub show_xy_plane: bool,
    pub show_dipole_vector: bool,
    pub show_displacement_vectors: bool,
    pub depth_fog: bool,
    pub fog_density: f32,
    pub clip_enabled: bool,
    pub clip_near: f32,
    pub clip_far: f32,
    pub charge_color_range: f64,
    pub background_rgb: [f32; 3],
}

impl Default for DisplayOptions {
    fn default() -> Self {
        Self {
            style: DisplayStyle::BallAndStick,
            color_scheme: ColorScheme::ElementCpk,
            label_mode: AtomLabelMode::None,
            show_hydrogens: true,
            show_dummy_atoms: true,
            show_bond_lengths: false,
            show_unit_cell: true,
            show_xy_plane: false,
            show_dipole_vector: true,
            show_displacement_vectors: true,
            depth_fog: true,
            fog_density: 0.45,
            clip_enabled: false,
            clip_near: 0.5,
            clip_far: 80.0,
            charge_color_range: 0.65,
            background_rgb: [0.09, 0.11, 0.14],
        }
    }
}

/// Maps partial charge `q` onto a gamma-calibrated diverging Cobalt Blue (-) -> Pearl (0) -> Crimson (+) ramp.
#[must_use]
pub fn diverging_charge_color(q: f64, max_abs: f64) -> [f32; 4] {
    let t = (q / max_abs.max(1e-6)).clamp(-1.0, 1.0) as f32;
    if t < 0.0 {
        // -1.0 -> deep cobalt blue (0.015, 0.14, 0.92), 0.0 -> pearl (0.68, 0.68, 0.72)
        let s = 1.0 + t;
        [0.015 + 0.665 * s, 0.14 + 0.54 * s, 0.92 - 0.20 * s, 1.0]
    } else {
        // 0.0 -> pearl (0.68, 0.68, 0.72), +1.0 -> crimson scarlet (0.92, 0.03, 0.03)
        let s = t;
        [0.68 + 0.24 * s, 0.68 - 0.65 * s, 0.72 - 0.69 * s, 1.0]
    }
}

/// Returns approximate Pauling electronegativity for common elements (used only for visual fallback).
#[must_use]
pub fn pauling_electronegativity(el: Element) -> f64 {
    match el.atomic_number() {
        1 => 2.20,
        3 => 0.98,
        4 => 1.57,
        5 => 2.04,
        6 => 2.55,
        7 => 3.04,
        8 => 3.44,
        9 => 3.98,
        11 => 0.93,
        12 => 1.31,
        13 => 1.61,
        14 => 1.90,
        15 => 2.19,
        16 => 2.58,
        17 => 3.16,
        19 => 0.82,
        20 => 1.00,
        26 => 1.83,
        29 => 1.90,
        30 => 1.65,
        35 => 2.96,
        53 => 2.66,
        _ => 2.10,
    }
}

/// Computes visual bond-dipole partial charge estimates when no quantum chemical charges exist.
#[must_use]
pub fn estimate_electronegativity_charges(mol: &Molecule) -> Vec<f64> {
    let mut q = vec![0.0_f64; mol.atoms.len()];
    for bond in &mol.bonds {
        if bond.a < mol.atoms.len() && bond.b < mol.atoms.len() {
            let chi_a = pauling_electronegativity(mol.atoms[bond.a].element());
            let chi_b = pauling_electronegativity(mol.atoms[bond.b].element());
            let order_weight = f64::from(bond.order.numeric()).clamp(0.5, 2.0);
            // Electronegative partner pulls negative charge: delta_q ~ 0.14 * (chi_b - chi_a)
            let dq = 0.14 * order_weight * (chi_b - chi_a);
            q[bond.a] += dq;
            q[bond.b] -= dq;
        }
    }
    if !q.is_empty() && mol.charge != 0 {
        let per_atom = f64::from(mol.charge) / q.len() as f64;
        for val in &mut q {
            *val += per_atom;
        }
    }
    q
}

#[derive(Debug, Clone)]
pub struct ChargeColorProfile {
    pub charges: Vec<f64>,
    pub scale_range: f64,
    pub is_estimated: bool,
}

/// Resolves per-atom charges (preferring explicit QC charges, falling back to Pauling estimates)
/// and auto-scales the display range when requested or needed.
#[must_use]
pub fn resolve_molecule_charge_profile(
    mol: &Molecule,
    model: ChargeModel,
    configured_range: f64,
) -> ChargeColorProfile {
    let explicit: Vec<Option<f64>> = mol
        .atoms
        .iter()
        .map(|a| {
            a.partial_charges
                .get(&model)
                .or_else(|| a.partial_charges.values().next())
                .copied()
        })
        .collect();
    let has_explicit = explicit.iter().any(Option::is_some);
    let (charges, is_estimated) = if has_explicit {
        (
            explicit.into_iter().map(|v| v.unwrap_or(0.0)).collect(),
            false,
        )
    } else {
        (estimate_electronegativity_charges(mol), true)
    };
    let max_abs = charges
        .iter()
        .fold(0.0_f64, |acc, &v| acc.max(v.abs()))
        .max(0.12);
    let scale_range = if configured_range <= 0.0 {
        max_abs
    } else {
        configured_range.min((max_abs * 1.15).max(0.12)).max(0.10)
    };
    ChargeColorProfile {
        charges,
        scale_range,
        is_estimated,
    }
}

/// WCAG-AAA label color palette derived from an atom's linear display color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LabelContrastColors {
    pub bg_rgb: [u8; 3],
    pub fg_rgb: [u8; 3],
    pub rim_rgb: [u8; 3],
}

/// Computes high-contrast bold label colors using relative luminance & complementary chromatic rim.
#[must_use]
pub fn contrast_label_palette(atom_rgba_linear: [f32; 4]) -> LabelContrastColors {
    let to_srgb = |c: f32| -> f32 { c.clamp(0.0, 1.0).powf(1.0 / 2.2) };
    let r = to_srgb(atom_rgba_linear[0]);
    let g = to_srgb(atom_rgba_linear[1]);
    let b = to_srgb(atom_rgba_linear[2]);
    let luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;

    // Brighten atom hue for chromatic capsule rim; shift bright neutral white Hydrogens to cool sky cyan.
    let rim_rgb = if luminance > 0.80 && (r - b).abs() < 0.12 && (g - b).abs() < 0.12 {
        [100, 182, 246]
    } else {
        [
            ((0.35 + 0.65 * r).clamp(0.0, 1.0) * 255.0) as u8,
            ((0.35 + 0.65 * g).clamp(0.0, 1.0) * 255.0) as u8,
            ((0.35 + 0.65 * b).clamp(0.0, 1.0) * 255.0) as u8,
        ]
    };

    // Dark obsidian frosted pill (#0D111A) + pure warm ivory (#F8FAFC) gives > 13:1 WCAG contrast on every sphere.
    LabelContrastColors {
        bg_rgb: [13, 17, 26],
        fg_rgb: [248, 250, 252],
        rim_rgb,
    }
}

/// Resolves atom display RGBA color according to the active `ColorScheme`.
#[must_use]
pub fn resolve_atom_color(atom: &Atom, scheme: ColorScheme, charge_range: f64) -> [f32; 4] {
    match scheme {
        ColorScheme::ElementCpk => atom.element().cpk_color_f32(),
        ColorScheme::PartialCharge(model) => {
            if let Some(&q) = atom
                .partial_charges
                .get(&model)
                .or_else(|| atom.partial_charges.values().next())
            {
                diverging_charge_color(q, charge_range)
            } else {
                [0.65, 0.65, 0.68, 1.0]
            }
        }
        ColorScheme::OniomLayer => match atom.oniom_layer {
            Some(OniomLayer::High) => atom.element().cpk_color_f32(),
            Some(OniomLayer::Medium) => [0.04, 0.56, 0.80, 1.0],
            Some(OniomLayer::Low) => [0.24, 0.27, 0.46, 1.0],
            None => [0.48, 0.42, 0.34, 1.0],
        },
    }
}

/// Formats an atom overlay label according to `AtomLabelMode`.
#[must_use]
pub fn format_atom_label(
    atom: &Atom,
    index_zero_based: usize,
    mode: AtomLabelMode,
) -> Option<String> {
    match mode {
        AtomLabelMode::None => None,
        AtomLabelMode::Symbol => Some(atom.kind.symbol().to_string()),
        AtomLabelMode::Index => Some(format!("{}", index_zero_based + 1)),
        AtomLabelMode::SymbolAndIndex => {
            Some(format!("{}{}", atom.kind.symbol(), index_zero_based + 1))
        }
        AtomLabelMode::PartialCharge => atom
            .partial_charges
            .values()
            .next()
            .map(|q| format!("{q:+.3}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use molecule_core::Element;

    #[test]
    fn charge_color_ramp_bounds() {
        let neg = diverging_charge_color(-1.0, 0.5);
        let zero = diverging_charge_color(0.0, 0.5);
        let pos = diverging_charge_color(1.0, 0.5);
        assert!(neg[2] > neg[0]);
        assert!((zero[0] - zero[2]).abs() < 0.05);
        assert!(pos[0] > pos[2]);
    }

    #[test]
    fn atom_label_formatting() {
        let atom = Atom::new(Element::C, [0.0; 3]);
        assert_eq!(
            format_atom_label(&atom, 0, AtomLabelMode::SymbolAndIndex).as_deref(),
            Some("C1")
        );
    }

    #[test]
    fn charge_fallback_and_contrast_badge_work_cleanly() {
        use molecule_model::BondOrder;
        let mut mol = Molecule::new(1, "Water");
        let o = mol.add_atom(Atom::new(Element::O, [0.0, 0.0, 0.0]));
        let h1 = mol.add_atom(Atom::new(Element::H, [0.96, 0.0, 0.0]));
        let h2 = mol.add_atom(Atom::new(Element::H, [-0.24, 0.93, 0.0]));
        mol.add_bond(o, h1, BondOrder::Single).unwrap();
        mol.add_bond(o, h2, BondOrder::Single).unwrap();

        let prof = resolve_molecule_charge_profile(&mol, ChargeModel::Mulliken, 0.65);
        assert!(prof.is_estimated);
        assert!(prof.charges[o] < 0.0);
        assert!(prof.charges[h1] > 0.0);
        assert!(prof.scale_range < 0.65);

        let badge_h = contrast_label_palette(Element::H.cpk_color_f32());
        assert_ne!(badge_h.bg_rgb, badge_h.fg_rgb);
        assert_eq!(badge_h.rim_rgb, [100, 182, 246]);
    }
}
