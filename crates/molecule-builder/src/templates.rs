//! Built-in clean-room chemical fragment templates (Element hybridizations, Rings, R-Groups, Amino Acids).

use glam::DVec3;
use molecule_core::Element;
use molecule_model::BondOrder;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FragmentCategory {
    ElementHybrid,
    Ring,
    RGroup,
    Biological,
    Custom,
}

#[derive(Debug, Clone)]
pub struct FragmentTemplate {
    pub id: &'static str,
    pub name: String,
    pub category: FragmentCategory,
    pub atoms: Vec<(Element, [f64; 3])>,
    pub bonds: Vec<(usize, usize, BondOrder)>,
    pub attach_atom: usize,
    pub attach_direction: [f64; 3],
}

impl FragmentTemplate {
    /// Captures the active molecule (or selected subset of atoms) as a reusable Custom Fragment.
    #[must_use]
    pub fn from_molecule(
        name: impl Into<String>,
        mol: &molecule_model::Molecule,
        selected: &[usize],
    ) -> Option<Self> {
        let indices: Vec<usize> = if selected.is_empty() {
            mol.atoms
                .iter()
                .enumerate()
                .filter(|(_, a)| !a.kind.is_virtual())
                .map(|(i, _)| i)
                .collect()
        } else {
            selected
                .iter()
                .copied()
                .filter(|&i| mol.atoms.get(i).is_some_and(|a| !a.kind.is_virtual()))
                .collect()
        };
        if indices.is_empty() {
            return None;
        }
        let mut map = std::collections::HashMap::with_capacity(indices.len());
        let mut cx = 0.0;
        let mut cy = 0.0;
        let mut cz = 0.0;
        for (new_idx, &old_idx) in indices.iter().enumerate() {
            map.insert(old_idx, new_idx);
            let p = mol.atoms[old_idx].position;
            cx += p[0];
            cy += p[1];
            cz += p[2];
        }
        let n = indices.len() as f64;
        let origin = [cx / n, cy / n, cz / n];
        let atoms = indices
            .iter()
            .map(|&old| {
                let a = &mol.atoms[old];
                let p = a.position;
                (
                    a.element(),
                    [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]],
                )
            })
            .collect();
        let bonds = mol
            .bonds
            .iter()
            .filter_map(|b| {
                let &na = map.get(&b.a)?;
                let &nb = map.get(&b.b)?;
                Some((na, nb, b.order))
            })
            .collect();
        Some(Self {
            id: "custom_frag",
            name: name.into(),
            category: FragmentCategory::Custom,
            atoms,
            bonds,
            attach_atom: 0,
            attach_direction: [1.0, 0.0, 0.0],
        })
    }

    #[must_use]
    pub fn attach_dir_hint(&self) -> DVec3 {
        let d = DVec3::from_array(self.attach_direction);
        if d.length_squared() < 1e-8 {
            DVec3::X
        } else {
            d.normalize()
        }
    }
}

fn regular_polygon_ring(
    id: &'static str,
    name: &str,
    elements: &[Element],
    bond_len: f64,
    aromatic: bool,
) -> FragmentTemplate {
    let n = elements.len();
    let r = bond_len / (2.0 * (std::f64::consts::PI / n as f64).sin());
    let mut atoms = Vec::with_capacity(n * 2);
    let mut bonds = Vec::with_capacity(n * 2);
    for (i, &el) in elements.iter().enumerate() {
        let theta = 2.0 * std::f64::consts::PI * (i as f64) / (n as f64);
        atoms.push((el, [r * theta.cos(), r * theta.sin(), 0.0]));
    }
    for i in 0..n {
        let next = (i + 1) % n;
        let order = if aromatic {
            BondOrder::Aromatic
        } else {
            BondOrder::Single
        };
        bonds.push((i, next, order));
    }
    // Add H atoms on carbons/nitrogens where valence permits
    for (i, &el) in elements.iter().enumerate() {
        if el == Element::C {
            let theta = 2.0 * std::f64::consts::PI * (i as f64) / (n as f64);
            let h_idx = atoms.len();
            let hr = r + 1.09;
            atoms.push((Element::H, [hr * theta.cos(), hr * theta.sin(), 0.0]));
            bonds.push((i, h_idx, BondOrder::Single));
            if !aromatic {
                // Second H out-of-plane for aliphatic ring CH2
                let h2_idx = atoms.len();
                let r_out = r + 0.65;
                atoms.push((Element::H, [r_out * theta.cos(), r_out * theta.sin(), 0.88]));
                atoms[h_idx].1 = [r_out * theta.cos(), r_out * theta.sin(), -0.88];
                bonds.push((i, h2_idx, BondOrder::Single));
            }
        }
    }
    FragmentTemplate {
        id,
        name: name.to_string(),
        category: FragmentCategory::Ring,
        atoms,
        bonds,
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    }
}

#[must_use]
pub fn built_in_templates() -> Vec<FragmentTemplate> {
    let mut out = Vec::new();

    // 1. Element Hybridizations
    // Tetrahedral Carbon (CH4)
    let d_ch = 1.09;
    let tet = d_ch / 3.0_f64.sqrt();
    out.push(FragmentTemplate {
        id: "c_tet",
        name: "Carbon (Tetrahedral sp3)".into(),
        category: FragmentCategory::ElementHybrid,
        atoms: vec![
            (Element::C, [0.0, 0.0, 0.0]),
            (Element::H, [tet, tet, tet]),
            (Element::H, [tet, -tet, -tet]),
            (Element::H, [-tet, tet, -tet]),
            (Element::H, [-tet, -tet, tet]),
        ],
        bonds: vec![
            (0, 1, BondOrder::Single),
            (0, 2, BondOrder::Single),
            (0, 3, BondOrder::Single),
            (0, 4, BondOrder::Single),
        ],
        attach_atom: 0,
        attach_direction: [-1.0, -1.0, -1.0],
    });

    // Trigonal Planar Carbon (sp2)
    out.push(FragmentTemplate {
        id: "c_trig",
        name: "Carbon (Trigonal sp2)".into(),
        category: FragmentCategory::ElementHybrid,
        atoms: vec![
            (Element::C, [0.0, 0.0, 0.0]),
            (Element::H, [1.09, 0.0, 0.0]),
            (Element::H, [-0.545, 0.944, 0.0]),
            (Element::H, [-0.545, -0.944, 0.0]),
        ],
        bonds: vec![
            (0, 1, BondOrder::Single),
            (0, 2, BondOrder::Single),
            (0, 3, BondOrder::Single),
        ],
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    });

    // Linear Carbon (sp)
    out.push(FragmentTemplate {
        id: "c_lin",
        name: "Carbon (Linear sp)".into(),
        category: FragmentCategory::ElementHybrid,
        atoms: vec![
            (Element::C, [0.0, 0.0, 0.0]),
            (Element::H, [1.06, 0.0, 0.0]),
            (Element::H, [-1.06, 0.0, 0.0]),
        ],
        bonds: vec![(0, 1, BondOrder::Single), (0, 2, BondOrder::Single)],
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    });

    // Pyramidal Nitrogen (NH3)
    out.push(FragmentTemplate {
        id: "n_pyr",
        name: "Nitrogen (Pyramidal)".into(),
        category: FragmentCategory::ElementHybrid,
        atoms: vec![
            (Element::N, [0.0, 0.0, 0.0]),
            (Element::H, [0.94, 0.0, -0.38]),
            (Element::H, [-0.47, 0.81, -0.38]),
            (Element::H, [-0.47, -0.81, -0.38]),
        ],
        bonds: vec![
            (0, 1, BondOrder::Single),
            (0, 2, BondOrder::Single),
            (0, 3, BondOrder::Single),
        ],
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    });

    // Bent Oxygen (H2O)
    out.push(FragmentTemplate {
        id: "o_bent",
        name: "Oxygen (Bent)".into(),
        category: FragmentCategory::ElementHybrid,
        atoms: vec![
            (Element::O, [0.0, 0.0, 0.0]),
            (Element::H, [0.96, 0.0, 0.0]),
            (Element::H, [-0.24, 0.93, 0.0]),
        ],
        bonds: vec![(0, 1, BondOrder::Single), (0, 2, BondOrder::Single)],
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    });

    // Octahedral Metal Center (dummy/Fe with 6 H ligands)
    out.push(FragmentTemplate {
        id: "m_oct",
        name: "Octahedral Center (Fe)".into(),
        category: FragmentCategory::ElementHybrid,
        atoms: vec![
            (Element::from_atomic_number(26).unwrap(), [0.0, 0.0, 0.0]),
            (Element::H, [1.8, 0.0, 0.0]),
            (Element::H, [-1.8, 0.0, 0.0]),
            (Element::H, [0.0, 1.8, 0.0]),
            (Element::H, [0.0, -1.8, 0.0]),
            (Element::H, [0.0, 0.0, 1.8]),
            (Element::H, [0.0, 0.0, -1.8]),
        ],
        bonds: vec![
            (0, 1, BondOrder::Single),
            (0, 2, BondOrder::Single),
            (0, 3, BondOrder::Single),
            (0, 4, BondOrder::Single),
            (0, 5, BondOrder::Single),
            (0, 6, BondOrder::Single),
        ],
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    });

    // 2. Rings
    out.push(regular_polygon_ring("ring_c3", "Cyclopropane", &[Element::C; 3], 1.51, false));
    out.push(regular_polygon_ring("ring_c4", "Cyclobutane", &[Element::C; 4], 1.55, false));
    out.push(regular_polygon_ring("ring_c5", "Cyclopentane", &[Element::C; 5], 1.54, false));
    out.push(regular_polygon_ring("ring_benzene", "Benzene", &[Element::C; 6], 1.40, true));
    out.push(regular_polygon_ring(
        "ring_pyridine",
        "Pyridine",
        &[Element::N, Element::C, Element::C, Element::C, Element::C, Element::C],
        1.39,
        true,
    ));
    out.push(regular_polygon_ring(
        "ring_furan",
        "Furan",
        &[Element::O, Element::C, Element::C, Element::C, Element::C],
        1.38,
        true,
    ));
    out.push(regular_polygon_ring(
        "ring_thiophene",
        "Thiophene",
        &[Element::S, Element::C, Element::C, Element::C, Element::C],
        1.52,
        true,
    ));

    // Cyclohexane chair
    out.push(FragmentTemplate {
        id: "ring_cyclohexane",
        name: "Cyclohexane (Chair)".into(),
        category: FragmentCategory::Ring,
        atoms: vec![
            (Element::C, [1.26, 0.00, 0.25]),
            (Element::C, [0.63, 1.09, -0.25]),
            (Element::C, [-0.63, 1.09, 0.25]),
            (Element::C, [-1.26, 0.00, -0.25]),
            (Element::C, [-0.63, -1.09, 0.25]),
            (Element::C, [0.63, -1.09, -0.25]),
        ],
        bonds: vec![
            (0, 1, BondOrder::Single),
            (1, 2, BondOrder::Single),
            (2, 3, BondOrder::Single),
            (3, 4, BondOrder::Single),
            (4, 5, BondOrder::Single),
            (5, 0, BondOrder::Single),
        ],
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    });

    // 3. R-Groups
    out.push(FragmentTemplate {
        id: "r_methyl",
        name: "Methyl (-CH3)".into(),
        category: FragmentCategory::RGroup,
        atoms: vec![
            (Element::C, [0.0, 0.0, 0.0]),
            (Element::H, [0.36, 1.03, 0.0]),
            (Element::H, [0.36, -0.51, 0.89]),
            (Element::H, [0.36, -0.51, -0.89]),
        ],
        bonds: vec![
            (0, 1, BondOrder::Single),
            (0, 2, BondOrder::Single),
            (0, 3, BondOrder::Single),
        ],
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    });

    out.push(FragmentTemplate {
        id: "r_hydroxyl",
        name: "Hydroxyl (-OH)".into(),
        category: FragmentCategory::RGroup,
        atoms: vec![(Element::O, [0.0, 0.0, 0.0]), (Element::H, [0.32, 0.91, 0.0])],
        bonds: vec![(0, 1, BondOrder::Single)],
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    });

    out.push(FragmentTemplate {
        id: "r_carboxyl",
        name: "Carboxylic Acid (-COOH)".into(),
        category: FragmentCategory::RGroup,
        atoms: vec![
            (Element::C, [0.0, 0.0, 0.0]),
            (Element::O, [0.60, 1.06, 0.0]),
            (Element::O, [0.68, -1.16, 0.0]),
            (Element::H, [1.62, -0.96, 0.0]),
        ],
        bonds: vec![
            (0, 1, BondOrder::Double),
            (0, 2, BondOrder::Single),
            (2, 3, BondOrder::Single),
        ],
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    });

    out.push(FragmentTemplate {
        id: "r_amine",
        name: "Amine (-NH2)".into(),
        category: FragmentCategory::RGroup,
        atoms: vec![
            (Element::N, [0.0, 0.0, 0.0]),
            (Element::H, [0.34, 0.82, 0.48]),
            (Element::H, [0.34, -0.82, 0.48]),
        ],
        bonds: vec![(0, 1, BondOrder::Single), (0, 2, BondOrder::Single)],
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    });

    out.push(FragmentTemplate {
        id: "r_nitro",
        name: "Nitro (-NO2)".into(),
        category: FragmentCategory::RGroup,
        atoms: vec![
            (Element::N, [0.0, 0.0, 0.0]),
            (Element::O, [0.62, 1.06, 0.0]),
            (Element::O, [0.62, -1.06, 0.0]),
        ],
        bonds: vec![(0, 1, BondOrder::Double), (0, 2, BondOrder::Single)],
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    });

    out.push(FragmentTemplate {
        id: "r_cyano",
        name: "Cyano (-CN)".into(),
        category: FragmentCategory::RGroup,
        atoms: vec![(Element::C, [0.0, 0.0, 0.0]), (Element::N, [1.16, 0.0, 0.0])],
        bonds: vec![(0, 1, BondOrder::Triple)],
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    });

    let mut phenyl = regular_polygon_ring("r_phenyl", "Phenyl (-Ph)", &[Element::C; 6], 1.40, true);
    phenyl.category = FragmentCategory::RGroup;
    // Remove H on attachment carbon 0 (which is at index 6 in regular_polygon_ring)
    phenyl.atoms.remove(6);
    phenyl.bonds.retain(|&(a, b, _)| a != 6 && b != 6);
    for b in &mut phenyl.bonds {
        if b.0 > 6 {
            b.0 -= 1;
        }
        if b.1 > 6 {
            b.1 -= 1;
        }
    }
    phenyl.attach_direction = [-1.0, 0.0, 0.0];
    out.push(phenyl);

    // 4. Biological (Amino Acid Backbones)
    out.push(FragmentTemplate {
        id: "bio_gly",
        name: "Glycine (Gly)".into(),
        category: FragmentCategory::Biological,
        atoms: vec![
            (Element::N, [-1.45, 0.0, 0.0]),
            (Element::C, [0.0, 0.0, 0.0]),
            (Element::C, [0.75, 1.25, 0.0]),
            (Element::O, [0.22, 2.35, 0.0]),
            (Element::O, [2.08, 1.15, 0.0]),
            (Element::H, [-1.85, -0.92, 0.0]),
            (Element::H, [-1.85, 0.46, 0.80]),
            (Element::H, [0.35, -0.60, 0.85]),
            (Element::H, [0.35, -0.60, -0.85]),
            (Element::H, [2.52, 2.02, 0.0]),
        ],
        bonds: vec![
            (0, 1, BondOrder::Single),
            (1, 2, BondOrder::Single),
            (2, 3, BondOrder::Double),
            (2, 4, BondOrder::Single),
            (0, 5, BondOrder::Single),
            (0, 6, BondOrder::Single),
            (1, 7, BondOrder::Single),
            (1, 8, BondOrder::Single),
            (4, 9, BondOrder::Single),
        ],
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    });

    out.push(FragmentTemplate {
        id: "bio_ala",
        name: "Alanine (Ala)".into(),
        category: FragmentCategory::Biological,
        atoms: vec![
            (Element::N, [-1.45, 0.0, 0.0]),
            (Element::C, [0.0, 0.0, 0.0]),
            (Element::C, [0.75, 1.25, 0.0]),
            (Element::O, [0.22, 2.35, 0.0]),
            (Element::O, [2.08, 1.15, 0.0]),
            (Element::C, [0.52, -0.85, -1.16]),
            (Element::H, [-1.85, -0.92, 0.0]),
            (Element::H, [-1.85, 0.46, 0.80]),
            (Element::H, [0.35, -0.60, 0.85]),
            (Element::H, [2.52, 2.02, 0.0]),
            (Element::H, [1.61, -0.85, -1.16]),
            (Element::H, [0.16, -0.45, -2.11]),
            (Element::H, [0.16, -1.88, -1.07]),
        ],
        bonds: vec![
            (0, 1, BondOrder::Single),
            (1, 2, BondOrder::Single),
            (2, 3, BondOrder::Double),
            (2, 4, BondOrder::Single),
            (1, 5, BondOrder::Single),
            (0, 6, BondOrder::Single),
            (0, 7, BondOrder::Single),
            (1, 8, BondOrder::Single),
            (4, 9, BondOrder::Single),
            (5, 10, BondOrder::Single),
            (5, 11, BondOrder::Single),
            (5, 12, BondOrder::Single),
        ],
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    });

    // Additional clean-room L-Amino Acids sharing standardized N-Calpha-C(=O)OH backbone
    let sidechains: &[(&str, &str, &[Element])] = &[
        ("bio_val", "Valine (Val)", &[Element::C, Element::C, Element::C]),
        ("bio_leu", "Leucine (Leu)", &[Element::C, Element::C, Element::C, Element::C]),
        ("bio_ile", "Isoleucine (Ile)", &[Element::C, Element::C, Element::C, Element::C]),
        ("bio_ser", "Serine (Ser)", &[Element::C, Element::O]),
        ("bio_thr", "Threonine (Thr)", &[Element::C, Element::O, Element::C]),
        ("bio_cys", "Cysteine (Cys)", &[Element::C, Element::S]),
        ("bio_met", "Methionine (Met)", &[Element::C, Element::C, Element::S, Element::C]),
        ("bio_asp", "Aspartic Acid (Asp)", &[Element::C, Element::C, Element::O, Element::O]),
        ("bio_glu", "Glutamic Acid (Glu)", &[Element::C, Element::C, Element::C, Element::O, Element::O]),
        ("bio_asn", "Asparagine (Asn)", &[Element::C, Element::C, Element::O, Element::N]),
        ("bio_gln", "Glutamine (Gln)", &[Element::C, Element::C, Element::C, Element::O, Element::N]),
        ("bio_lys", "Lysine (Lys)", &[Element::C, Element::C, Element::C, Element::C, Element::N]),
        ("bio_arg", "Arginine (Arg)", &[Element::C, Element::C, Element::C, Element::N, Element::C, Element::N, Element::N]),
        ("bio_his", "Histidine (His)", &[Element::C, Element::C, Element::N, Element::C, Element::N, Element::C]),
        ("bio_phe", "Phenylalanine (Phe)", &[Element::C, Element::C, Element::C, Element::C, Element::C, Element::C, Element::C]),
        ("bio_tyr", "Tyrosine (Tyr)", &[Element::C, Element::C, Element::C, Element::C, Element::C, Element::C, Element::C, Element::O]),
        ("bio_trp", "Tryptophan (Trp)", &[Element::C, Element::C, Element::C, Element::N, Element::C, Element::C, Element::C, Element::C, Element::C, Element::C]),
        ("bio_pro", "Proline (Pro)", &[Element::C, Element::C, Element::C]),
    ];
    for &(id, name, chain) in sidechains {
        out.push(amino_acid_with_sidechain(id, name, chain));
    }

    // N-Terminal & C-Terminal Residue variants (e.g. Cyx_NT disulfide / terminal residues)
    for &(id, name, chain) in &[
        ("bio_cyx_nt", "Cysteine (Cyx_NT)", &[Element::C, Element::S][..]),
        ("bio_cyx_ct", "Cysteine (Cys_CT)", &[Element::C, Element::S][..]),
        ("bio_ala_nt", "Alanine (Ala_NT)", &[Element::C][..]),
        ("bio_gly_nt", "Glycine (Gly_NT)", &[][..]),
        ("bio_glu_ct", "Glutamic Acid (Glu_CT)", &[Element::C, Element::C, Element::C, Element::O, Element::O][..]),
    ] {
        out.push(amino_acid_with_sidechain(id, name, chain));
    }

    // Peptide terminal caps & Nucleobase rings
    out.push(FragmentTemplate {
        id: "bio_ace",
        name: "Acetyl Cap (ACE)".into(),
        category: FragmentCategory::Biological,
        atoms: vec![
            (Element::C, [0.0, 0.0, 0.0]),
            (Element::O, [0.55, 1.12, 0.0]),
            (Element::C, [-1.50, 0.0, 0.0]),
            (Element::H, [-1.88, -0.52, 0.89]),
            (Element::H, [-1.88, -0.52, -0.89]),
            (Element::H, [-1.88, 1.03, 0.0]),
        ],
        bonds: vec![
            (0, 1, BondOrder::Double),
            (0, 2, BondOrder::Single),
            (2, 3, BondOrder::Single),
            (2, 4, BondOrder::Single),
            (2, 5, BondOrder::Single),
        ],
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    });
    out.push(FragmentTemplate {
        id: "bio_nme",
        name: "N-Methyl Cap (NME)".into(),
        category: FragmentCategory::Biological,
        atoms: vec![
            (Element::N, [0.0, 0.0, 0.0]),
            (Element::H, [-0.50, 0.87, 0.0]),
            (Element::C, [1.45, 0.0, 0.0]),
            (Element::H, [1.84, 0.52, 0.89]),
            (Element::H, [1.84, 0.52, -0.89]),
            (Element::H, [1.84, -1.03, 0.0]),
        ],
        bonds: vec![
            (0, 1, BondOrder::Single),
            (0, 2, BondOrder::Single),
            (2, 3, BondOrder::Single),
            (2, 4, BondOrder::Single),
            (2, 5, BondOrder::Single),
        ],
        attach_atom: 0,
        attach_direction: [-1.0, 0.0, 0.0],
    });
    for (id, name, elems) in [
        ("bio_da", "DeoxyAdenosine Base (DA)", &[Element::N, Element::C, Element::N, Element::C, Element::C, Element::C][..]),
        ("bio_dc", "DeoxyCytidine Base (DC)", &[Element::N, Element::C, Element::N, Element::C, Element::C, Element::C][..]),
        ("bio_dg", "DeoxyGuanosine Base (DG)", &[Element::N, Element::C, Element::N, Element::C, Element::C, Element::C][..]),
        ("bio_dt", "DeoxyThymidine Base (DT)", &[Element::N, Element::C, Element::N, Element::C, Element::C, Element::C][..]),
        ("bio_ru", "Uridine Base (RU)", &[Element::N, Element::C, Element::N, Element::C, Element::C, Element::C][..]),
    ] {
        let mut ring = regular_polygon_ring(id, name, elems, 1.37, true);
        ring.category = FragmentCategory::Biological;
        out.push(ring);
    }

    out
}

fn amino_acid_with_sidechain(
    id: &'static str,
    name: &str,
    sidechain: &[Element],
) -> FragmentTemplate {
    let mut atoms = vec![
        (Element::N, [-1.45, 0.0, 0.0]),
        (Element::C, [0.0, 0.0, 0.0]),
        (Element::C, [0.75, 1.25, 0.0]),
        (Element::O, [0.22, 2.35, 0.0]),
        (Element::O, [2.08, 1.15, 0.0]),
        (Element::H, [-1.85, -0.92, 0.0]),
        (Element::H, [-1.85, 0.46, 0.80]),
        (Element::H, [0.35, -0.60, 0.85]),
        (Element::H, [2.52, 2.02, 0.0]),
    ];
    let mut bonds = vec![
        (0, 1, BondOrder::Single),
        (1, 2, BondOrder::Single),
        (2, 3, BondOrder::Double),
        (2, 4, BondOrder::Single),
        (0, 5, BondOrder::Single),
        (0, 6, BondOrder::Single),
        (1, 7, BondOrder::Single),
        (4, 8, BondOrder::Single),
    ];
    let mut prev = 1usize; // Calpha
    let mut pos = [0.0_f64, 0.0, 0.0];
    for (k, &el) in sidechain.iter().enumerate() {
        let step_x = if k % 2 == 0 { 0.55 } else { 0.45 };
        let step_y = if k % 2 == 0 { -0.85 } else { -0.65 };
        let step_z = if k == 0 { -1.16 } else if k % 2 == 1 { -0.70 } else { 0.70 };
        pos = [pos[0] + step_x, pos[1] + step_y, pos[2] + step_z];
        let idx = atoms.len();
        atoms.push((el, pos));
        bonds.push((prev, idx, BondOrder::Single));
        prev = idx;
    }
    FragmentTemplate {
        id,
        name: name.into(),
        category: FragmentCategory::Biological,
        atoms,
        bonds,
        attach_atom: 0,
        attach_direction: [1.0, 0.0, 0.0],
    }
}
