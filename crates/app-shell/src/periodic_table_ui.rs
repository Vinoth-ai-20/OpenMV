//! Compact interactive 18-column Periodic Table (`H..Lr` + `X` Dummy + `Bq` Ghost)
//! with dynamic GaussView-style coordination & hybridization geometry selector.

use egui::{Color32, RichText, Ui};
use molecule_builder::{FragmentCategory, FragmentTemplate};
use molecule_core::Element;
use molecule_model::BondOrder;

use crate::help_system::{HelpTopic, HelpUiState, with_tip};
use crate::theme::ZedTokens;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeriodicSelection {
    DummyX,
    GhostBq,
    Element(u8),
}

impl Default for PeriodicSelection {
    fn default() -> Self {
        Self::Element(6)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordinationKind {
    BareAtom,
    Monovalent,
    LinearSp,
    Cumulene,
    TrigonalSp2,
    Aromatic,
    TetrahedralSp3,
    TrigonalBipyramidal,
    Octahedral,
}

impl CoordinationKind {
    #[must_use]
    pub fn short_label(self, sym: &str) -> String {
        match self {
            Self::BareAtom => format!("{sym}\nAtom"),
            Self::Monovalent => format!("-{sym}"),
            Self::LinearSp => {
                if sym == "C" {
                    "-C===\n(sp)".to_string()
                } else {
                    "Linear\n(sp)".to_string()
                }
            }
            Self::Cumulene => "=C=".to_string(),
            Self::TrigonalSp2 => {
                if sym == "C" {
                    "=C<".to_string()
                } else {
                    "Trigonal\n(sp2)".to_string()
                }
            }
            Self::Aromatic => "-C::".to_string(),
            Self::TetrahedralSp3 => {
                if sym == "C" {
                    "Tetrahedral\n(-C<)".to_string()
                } else {
                    "Tetrahedral\n(sp3)".to_string()
                }
            }
            Self::TrigonalBipyramidal => "Trig. Bipyr.\n(sp3d)".to_string(),
            Self::Octahedral => "Octahedral\n(sp3d2)".to_string(),
        }
    }

    #[must_use]
    pub fn description(self, name: &str) -> String {
        match self {
            Self::BareAtom => format!("{name} Bare Atom"),
            Self::Monovalent => format!("{name} Monovalent"),
            Self::LinearSp => format!("{name} Linear (sp)"),
            Self::Cumulene => format!("{name} Cumulene (=C=)"),
            Self::TrigonalSp2 => format!("{name} Trigonal Planar (sp2)"),
            Self::Aromatic => format!("{name} Aromatic (-C::)"),
            Self::TetrahedralSp3 => format!("{name} Tetrahedral (sp3)"),
            Self::TrigonalBipyramidal => format!("{name} Trigonal Bipyramidal"),
            Self::Octahedral => format!("{name} Octahedral"),
        }
    }
}

#[must_use]
pub fn available_coordinations(sel: PeriodicSelection) -> Vec<CoordinationKind> {
    match sel {
        PeriodicSelection::DummyX | PeriodicSelection::GhostBq => vec![CoordinationKind::BareAtom],
        PeriodicSelection::Element(6) => vec![
            CoordinationKind::BareAtom,
            CoordinationKind::LinearSp,
            CoordinationKind::Cumulene,
            CoordinationKind::TrigonalSp2,
            CoordinationKind::Aromatic,
            CoordinationKind::TetrahedralSp3,
        ],
        PeriodicSelection::Element(1 | 9 | 17 | 35 | 53 | 85) => {
            vec![CoordinationKind::BareAtom, CoordinationKind::Monovalent]
        }
        PeriodicSelection::Element(2 | 10 | 18 | 36 | 54 | 86) => {
            vec![CoordinationKind::BareAtom]
        }
        PeriodicSelection::Element(_) => vec![
            CoordinationKind::BareAtom,
            CoordinationKind::LinearSp,
            CoordinationKind::TrigonalSp2,
            CoordinationKind::TetrahedralSp3,
            CoordinationKind::TrigonalBipyramidal,
            CoordinationKind::Octahedral,
        ],
    }
}

#[must_use]
pub fn default_coord_for(sel: PeriodicSelection) -> CoordinationKind {
    match sel {
        PeriodicSelection::Element(6) => CoordinationKind::TetrahedralSp3,
        PeriodicSelection::Element(7 | 15 | 8 | 16) => CoordinationKind::TetrahedralSp3,
        PeriodicSelection::Element(1 | 9 | 17 | 35 | 53 | 85) => CoordinationKind::BareAtom,
        PeriodicSelection::Element(21..=30 | 39..=48 | 71..=80) => CoordinationKind::Octahedral,
        _ => CoordinationKind::BareAtom,
    }
}

#[must_use]
pub fn build_element_geometry_template(
    sel: PeriodicSelection,
    coord: CoordinationKind,
) -> FragmentTemplate {
    match sel {
        PeriodicSelection::DummyX => FragmentTemplate {
            id: "el_dummy",
            name: "Dummy Atom (X)".to_string(),
            category: FragmentCategory::ElementHybrid,
            atoms: vec![(Element::DUMMY, [0.0, 0.0, 0.0])],
            bonds: vec![],
            attach_atom: 0,
            attach_direction: [1.0, 0.0, 0.0],
        },
        PeriodicSelection::GhostBq => FragmentTemplate {
            id: "el_ghost",
            name: "Ghost Atom (Bq)".to_string(),
            category: FragmentCategory::ElementHybrid,
            atoms: vec![(Element::DUMMY, [0.0, 0.0, 0.0])],
            bonds: vec![],
            attach_atom: 0,
            attach_direction: [1.0, 0.0, 0.0],
        },
        PeriodicSelection::Element(z) => {
            let el = Element::from_atomic_number(z).unwrap_or(Element::C);
            let r = (el.covalent_radius() + Element::H.covalent_radius()).clamp(0.95, 2.25);
            let name = coord.description(el.name());
            let mut atoms = vec![(el, [0.0, 0.0, 0.0])];
            let mut bonds = Vec::new();

            let dirs: &[(f64, f64, f64, BondOrder)] = match coord {
                CoordinationKind::BareAtom => &[],
                CoordinationKind::Monovalent => &[(1.0, 0.0, 0.0, BondOrder::Single)],
                CoordinationKind::LinearSp => &[
                    (1.0, 0.0, 0.0, BondOrder::Triple),
                    (-1.0, 0.0, 0.0, BondOrder::Single),
                ],
                CoordinationKind::Cumulene => &[
                    (1.0, 0.0, 0.0, BondOrder::Double),
                    (-1.0, 0.0, 0.0, BondOrder::Double),
                ],
                CoordinationKind::TrigonalSp2 => &[
                    (1.0, 0.0, 0.0, BondOrder::Double),
                    (-0.5, 0.866025, 0.0, BondOrder::Single),
                    (-0.5, -0.866025, 0.0, BondOrder::Single),
                ],
                CoordinationKind::Aromatic => &[
                    (1.0, 0.0, 0.0, BondOrder::Aromatic),
                    (-0.5, 0.866025, 0.0, BondOrder::Aromatic),
                    (-0.5, -0.866025, 0.0, BondOrder::Single),
                ],
                CoordinationKind::TetrahedralSp3 => &[
                    (0.0, 0.0, 1.0, BondOrder::Single),
                    (0.942809, 0.0, -0.333333, BondOrder::Single),
                    (-0.471405, 0.816497, -0.333333, BondOrder::Single),
                    (-0.471405, -0.816497, -0.333333, BondOrder::Single),
                ],
                CoordinationKind::TrigonalBipyramidal => &[
                    (0.0, 0.0, 1.0, BondOrder::Single),
                    (0.0, 0.0, -1.0, BondOrder::Single),
                    (1.0, 0.0, 0.0, BondOrder::Single),
                    (-0.5, 0.866025, 0.0, BondOrder::Single),
                    (-0.5, -0.866025, 0.0, BondOrder::Single),
                ],
                CoordinationKind::Octahedral => &[
                    (1.0, 0.0, 0.0, BondOrder::Single),
                    (-1.0, 0.0, 0.0, BondOrder::Single),
                    (0.0, 1.0, 0.0, BondOrder::Single),
                    (0.0, -1.0, 0.0, BondOrder::Single),
                    (0.0, 0.0, 1.0, BondOrder::Single),
                    (0.0, 0.0, -1.0, BondOrder::Single),
                ],
            };

            let ligand_el = if matches!(
                coord,
                CoordinationKind::Cumulene | CoordinationKind::LinearSp
            ) && z == 6
            {
                Element::C
            } else {
                Element::H
            };

            for &(dx, dy, dz, order) in dirs {
                let idx = atoms.len();
                let arm = if order == BondOrder::Single && ligand_el == Element::H {
                    r
                } else {
                    (el.covalent_radius() * 2.0).clamp(1.18, 2.2)
                };
                atoms.push((ligand_el, [dx * arm, dy * arm, dz * arm]));
                bonds.push((0, idx, order));
            }

            FragmentTemplate {
                id: "el_periodic_custom",
                name,
                category: FragmentCategory::ElementHybrid,
                atoms,
                bonds,
                attach_atom: 0,
                attach_direction: [1.0, 0.0, 0.0],
            }
        }
    }
}

/// Renders the responsive 18-column Periodic Table (`H..Lr`, `X`, `Bq`) scaled to `ui.available_width()`.
/// Returns `Some(FragmentTemplate)` when the user clicks an element tile.
pub fn draw_periodic_table_grid(
    ui: &mut Ui,
    selection: &mut PeriodicSelection,
    coord: &mut CoordinationKind,
    help: &mut HelpUiState,
    tokens: &ZedTokens,
) -> Option<FragmentTemplate> {
    let mut picked: Option<FragmentTemplate> = None;

    const MAIN_ROWS: [[Option<PeriodicSelection>; 18]; 7] = [
        // Row 1: H, X, Bq, He
        [
            Some(PeriodicSelection::Element(1)),
            None,
            None,
            None,
            None,
            None,
            Some(PeriodicSelection::DummyX),
            Some(PeriodicSelection::GhostBq),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(PeriodicSelection::Element(2)),
        ],
        // Row 2: Li..Ne
        [
            Some(PeriodicSelection::Element(3)),
            Some(PeriodicSelection::Element(4)),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(PeriodicSelection::Element(5)),
            Some(PeriodicSelection::Element(6)),
            Some(PeriodicSelection::Element(7)),
            Some(PeriodicSelection::Element(8)),
            Some(PeriodicSelection::Element(9)),
            Some(PeriodicSelection::Element(10)),
        ],
        // Row 3: Na..Ar
        [
            Some(PeriodicSelection::Element(11)),
            Some(PeriodicSelection::Element(12)),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(PeriodicSelection::Element(13)),
            Some(PeriodicSelection::Element(14)),
            Some(PeriodicSelection::Element(15)),
            Some(PeriodicSelection::Element(16)),
            Some(PeriodicSelection::Element(17)),
            Some(PeriodicSelection::Element(18)),
        ],
        // Row 4: K..Kr
        [
            Some(PeriodicSelection::Element(19)),
            Some(PeriodicSelection::Element(20)),
            Some(PeriodicSelection::Element(21)),
            Some(PeriodicSelection::Element(22)),
            Some(PeriodicSelection::Element(23)),
            Some(PeriodicSelection::Element(24)),
            Some(PeriodicSelection::Element(25)),
            Some(PeriodicSelection::Element(26)),
            Some(PeriodicSelection::Element(27)),
            Some(PeriodicSelection::Element(28)),
            Some(PeriodicSelection::Element(29)),
            Some(PeriodicSelection::Element(30)),
            Some(PeriodicSelection::Element(31)),
            Some(PeriodicSelection::Element(32)),
            Some(PeriodicSelection::Element(33)),
            Some(PeriodicSelection::Element(34)),
            Some(PeriodicSelection::Element(35)),
            Some(PeriodicSelection::Element(36)),
        ],
        // Row 5: Rb..Xe
        [
            Some(PeriodicSelection::Element(37)),
            Some(PeriodicSelection::Element(38)),
            Some(PeriodicSelection::Element(39)),
            Some(PeriodicSelection::Element(40)),
            Some(PeriodicSelection::Element(41)),
            Some(PeriodicSelection::Element(42)),
            Some(PeriodicSelection::Element(43)),
            Some(PeriodicSelection::Element(44)),
            Some(PeriodicSelection::Element(45)),
            Some(PeriodicSelection::Element(46)),
            Some(PeriodicSelection::Element(47)),
            Some(PeriodicSelection::Element(48)),
            Some(PeriodicSelection::Element(49)),
            Some(PeriodicSelection::Element(50)),
            Some(PeriodicSelection::Element(51)),
            Some(PeriodicSelection::Element(52)),
            Some(PeriodicSelection::Element(53)),
            Some(PeriodicSelection::Element(54)),
        ],
        // Row 6: Cs, Ba, La, Hf..Rn
        [
            Some(PeriodicSelection::Element(55)),
            Some(PeriodicSelection::Element(56)),
            Some(PeriodicSelection::Element(57)),
            Some(PeriodicSelection::Element(72)),
            Some(PeriodicSelection::Element(73)),
            Some(PeriodicSelection::Element(74)),
            Some(PeriodicSelection::Element(75)),
            Some(PeriodicSelection::Element(76)),
            Some(PeriodicSelection::Element(77)),
            Some(PeriodicSelection::Element(78)),
            Some(PeriodicSelection::Element(79)),
            Some(PeriodicSelection::Element(80)),
            Some(PeriodicSelection::Element(81)),
            Some(PeriodicSelection::Element(82)),
            Some(PeriodicSelection::Element(83)),
            Some(PeriodicSelection::Element(84)),
            Some(PeriodicSelection::Element(85)),
            Some(PeriodicSelection::Element(86)),
        ],
        // Row 7: Fr, Ra, Ac, Rf..Rg
        [
            Some(PeriodicSelection::Element(87)),
            Some(PeriodicSelection::Element(88)),
            Some(PeriodicSelection::Element(89)),
            Some(PeriodicSelection::Element(104)),
            Some(PeriodicSelection::Element(105)),
            Some(PeriodicSelection::Element(106)),
            Some(PeriodicSelection::Element(107)),
            Some(PeriodicSelection::Element(108)),
            Some(PeriodicSelection::Element(109)),
            Some(PeriodicSelection::Element(110)),
            Some(PeriodicSelection::Element(111)),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ],
    ];

    let spacing = 2.0_f32;
    let avail = ui.available_width().max(380.0);
    let cell_w = ((avail - 17.0 * spacing) / 18.0).clamp(20.0, 50.0);
    let cell_h = (cell_w * 0.64).clamp(19.0, 31.0);
    let cell_size = egui::vec2(cell_w, cell_h);

    ui.spacing_mut().item_spacing = egui::vec2(spacing, spacing);
    egui::Grid::new("periodic_table_main_grid")
        .spacing([spacing, spacing])
        .min_col_width(cell_w)
        .show(ui, |ui| {
            for row in MAIN_ROWS {
                for cell in row {
                    draw_cell(
                        ui,
                        cell,
                        cell_size,
                        selection,
                        coord,
                        &mut picked,
                        help,
                        tokens,
                    );
                }
                ui.end_row();
            }
        });
    ui.add_space(5.0);
    egui::Grid::new("periodic_table_fblock_grid")
        .spacing([spacing, spacing])
        .min_col_width(cell_w)
        .show(ui, |ui| {
            // Lanthanides (Ce=58..=Lu=71) & Actinides (Th=90..=Lr=103)
            for start_z in [58_u8, 90_u8] {
                for col in 0..18_u8 {
                    let cell = if (2..=15).contains(&col) {
                        Some(PeriodicSelection::Element(start_z + (col - 2)))
                    } else {
                        None
                    };
                    draw_cell(
                        ui,
                        cell,
                        cell_size,
                        selection,
                        coord,
                        &mut picked,
                        help,
                        tokens,
                    );
                }
                ui.end_row();
            }
        });

    picked
}

/// Renders the geometry/hybridization fragment cards strip (`Select <Element> Fragment:`).
pub fn draw_periodic_coord_cards(
    ui: &mut Ui,
    selection: &mut PeriodicSelection,
    coord: &mut CoordinationKind,
    help: &mut HelpUiState,
    tokens: &ZedTokens,
) -> Option<FragmentTemplate> {
    let mut picked: Option<FragmentTemplate> = None;
    let (sym, full_name) = match *selection {
        PeriodicSelection::DummyX => ("X", "Dummy Atom"),
        PeriodicSelection::GhostBq => ("Bq", "Ghost Atom"),
        PeriodicSelection::Element(z) => {
            let el = Element::from_atomic_number(z).unwrap_or(Element::C);
            (el.symbol(), el.name())
        }
    };
    ui.label(
        RichText::new(format!("Select {full_name} Fragment:"))
            .strong()
            .small()
            .color(tokens.text),
    );
    let coords = available_coordinations(*selection);
    if !coords.contains(coord) {
        *coord = coords[0];
    }
    let min_card_w = if ui.available_width() < 320.0 {
        58.0
    } else {
        68.0
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
        for c in coords {
            let active = *coord == c;
            let fill = if active {
                tokens.border_selected
            } else {
                tokens.element_bg
            };
            let stroke = if active {
                egui::Stroke::new(1.5, tokens.border_focused)
            } else {
                egui::Stroke::new(1.0, tokens.border_variant)
            };
            let fg = if active {
                tokens.text
            } else {
                tokens.text_muted
            };
            let btn =
                egui::Button::new(RichText::new(c.short_label(sym)).small().strong().color(fg))
                    .fill(fill)
                    .stroke(stroke)
                    .corner_radius(egui::CornerRadius::same(4))
                    .min_size(egui::vec2(min_card_w, 40.0));
            let r = ui.add(btn);
            with_tip(&r, ui, HelpTopic::BuilderFragments, help);
            if r.clicked() {
                *coord = c;
                picked = Some(build_element_geometry_template(*selection, *coord));
            }
        }
    });
    picked
}

/// Convenience combined Periodic Table + coordination cards selector.
pub fn draw_periodic_table_selector(
    ui: &mut Ui,
    selection: &mut PeriodicSelection,
    coord: &mut CoordinationKind,
    help: &mut HelpUiState,
    tokens: &ZedTokens,
) -> Option<FragmentTemplate> {
    let p1 = draw_periodic_table_grid(ui, selection, coord, help, tokens);
    ui.add_space(4.0);
    let p2 = draw_periodic_coord_cards(ui, selection, coord, help, tokens);
    p2.or(p1)
}

#[allow(clippy::too_many_arguments)]
fn draw_cell(
    ui: &mut Ui,
    cell: Option<PeriodicSelection>,
    cell_size: egui::Vec2,
    selection: &mut PeriodicSelection,
    coord: &mut CoordinationKind,
    picked: &mut Option<FragmentTemplate>,
    help: &mut HelpUiState,
    tokens: &ZedTokens,
) {
    let Some(item) = cell else {
        ui.allocate_exact_size(cell_size, egui::Sense::hover());
        return;
    };
    let (sym, full_name, rgb) = match item {
        PeriodicSelection::DummyX => ("X", "Dummy Atom (X)", [180_u8, 120, 200]),
        PeriodicSelection::GhostBq => ("Bq", "Ghost Atom (Bq)", [120_u8, 180, 205]),
        PeriodicSelection::Element(z) => {
            let el = Element::from_atomic_number(z).unwrap_or(Element::C);
            (el.symbol(), el.name(), el.data().cpk_rgb)
        }
    };
    let active = *selection == item;
    let fill = if active {
        tokens.border_selected
    } else {
        Color32::from_rgb(
            (u16::from(rgb[0]) / 4 + 38) as u8,
            (u16::from(rgb[1]) / 4 + 40) as u8,
            (u16::from(rgb[2]) / 4 + 46) as u8,
        )
    };
    let stroke = if active {
        egui::Stroke::new(1.5, tokens.border_focused)
    } else {
        egui::Stroke::new(1.0, Color32::from_rgb(70, 76, 88))
    };
    let font_sz = if cell_size.x >= 40.0 {
        11.5
    } else if cell_size.x >= 30.0 {
        10.5
    } else {
        9.0
    };
    let btn = egui::Button::new(
        RichText::new(sym)
            .size(font_sz)
            .strong()
            .color(Color32::WHITE),
    )
    .fill(fill)
    .stroke(stroke)
    .corner_radius(egui::CornerRadius::same(3))
    .min_size(cell_size);
    let r = ui.add(btn);
    let _ = help;
    let r = r.on_hover_ui(|ui| match item {
        PeriodicSelection::DummyX => {
            ui.strong("Dummy Atom (X)");
            ui.label(RichText::new("Virtual non-nuclear geometry/angle anchor").small());
        }
        PeriodicSelection::GhostBq => {
            ui.strong("Ghost Atom (Bq)");
            ui.label(RichText::new("Basis-function-only center (BSSE / NICS)").small());
        }
        PeriodicSelection::Element(z) => {
            let data = Element::from_atomic_number(z).unwrap_or(Element::C).data();
            ui.strong(format!(
                "{} - {} ({})",
                data.atomic_number, data.name, data.symbol
            ));
            ui.label(
                RichText::new(format!(
                    "Mass: {:.4} u  |  Valence: {}",
                    data.standard_mass, data.typical_valence
                ))
                .small(),
            );
            ui.label(
                RichText::new(format!(
                    "Covalent r: {:.2} Å  |  vdW r: {:.2} Å",
                    data.covalent_radius_angstrom, data.vdw_radius_angstrom
                ))
                .small(),
            );
            ui.label(
                RichText::new(format!("Click to select {} fragments", data.name))
                    .small()
                    .color(Color32::from_rgb(145, 190, 240)),
            );
        }
    });
    if r.clicked() {
        *selection = item;
        *coord = default_coord_for(item);
        *picked = Some(build_element_geometry_template(*selection, *coord));
    }
    let _ = full_name;
}
