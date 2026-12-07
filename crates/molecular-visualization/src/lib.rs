//! Molecular visualization policies: color schemes, labels, clipping, fog, and vector overlays.

use molecule_model::{Atom, ChargeModel, OniomLayer};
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

/// Maps partial charge `q` onto a diverging Blue (-) -> White (0) -> Red (+) color ramp.
#[must_use]
pub fn diverging_charge_color(q: f64, max_abs: f64) -> [f32; 4] {
    let t = (q / max_abs.max(1e-6)).clamp(-1.0, 1.0) as f32;
    if t < 0.0 {
        // -1.0 -> blue (0.15, 0.35, 0.95), 0.0 -> off-white (0.94, 0.94, 0.96)
        let s = 1.0 + t;
        [0.15 + 0.79 * s, 0.35 + 0.59 * s, 0.95 + 0.01 * s, 1.0]
    } else {
        // 0.0 -> off-white, +1.0 -> red (0.92, 0.18, 0.18)
        let s = t;
        [0.94 - 0.02 * s, 0.94 - 0.76 * s, 0.96 - 0.78 * s, 1.0]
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
            Some(OniomLayer::Medium) => [0.35, 0.75, 0.85, 1.0],
            Some(OniomLayer::Low) | None => [0.55, 0.57, 0.62, 1.0],
        },
    }
}

/// Formats an atom overlay label according to `AtomLabelMode`.
#[must_use]
pub fn format_atom_label(atom: &Atom, index_zero_based: usize, mode: AtomLabelMode) -> Option<String> {
    match mode {
        AtomLabelMode::None => None,
        AtomLabelMode::Symbol => Some(atom.kind.symbol().to_string()),
        AtomLabelMode::Index => Some(format!("{}", index_zero_based + 1)),
        AtomLabelMode::SymbolAndIndex => Some(format!("{}{}", atom.kind.symbol(), index_zero_based + 1)),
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
}
