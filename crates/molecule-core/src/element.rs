//! Periodic table data, covalent/vdW radii, CPK colors, and element lookups.

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ElementError {
    #[error("unknown element symbol: '{0}'")]
    UnknownSymbol(String),
    #[error("unsupported atomic number: {0}")]
    UnsupportedAtomicNumber(u8),
}

/// Static chemical element properties.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ElementData {
    pub atomic_number: u8,
    pub symbol: &'static str,
    pub name: &'static str,
    pub standard_mass: f64,
    pub covalent_radius_angstrom: f64,
    pub vdw_radius_angstrom: f64,
    pub cpk_rgb: [u8; 3],
    pub typical_valence: u8,
}

/// Canonical chemical element identifier (0 = dummy/ghost/translation, 1..=118 = periodic table).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Element(pub u8);

impl Element {
    pub const DUMMY: Self = Self(0);
    pub const H: Self = Self(1);
    pub const C: Self = Self(6);
    pub const N: Self = Self(7);
    pub const O: Self = Self(8);
    pub const F: Self = Self(9);
    pub const P: Self = Self(15);
    pub const S: Self = Self(16);
    pub const CL: Self = Self(17);

    /// Returns static metadata for this element.
    #[must_use]
    pub fn data(self) -> &'static ElementData {
        ELEMENTS.get(self.0 as usize).unwrap_or(&ELEMENTS[0])
    }

    #[must_use]
    pub fn atomic_number(self) -> u8 {
        self.0
    }

    #[must_use]
    pub fn symbol(self) -> &'static str {
        self.data().symbol
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        self.data().name
    }

    #[must_use]
    pub fn standard_mass(self) -> f64 {
        self.data().standard_mass
    }

    #[must_use]
    pub fn covalent_radius(self) -> f64 {
        self.data().covalent_radius_angstrom
    }

    #[must_use]
    pub fn vdw_radius(self) -> f64 {
        self.data().vdw_radius_angstrom
    }

    #[must_use]
    pub fn cpk_color_f32(self) -> [f32; 4] {
        let [r, g, b] = self.data().cpk_rgb;
        [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
    }

    pub fn from_atomic_number(z: u8) -> Result<Self, ElementError> {
        if (z as usize) < ELEMENTS.len() {
            Ok(Self(z))
        } else {
            Err(ElementError::UnsupportedAtomicNumber(z))
        }
    }

    /// Parses an element symbol (case-insensitive). Supports `X`/`Dummy`, `Bq`, `Tv`, `D`, `T`, and `1..=118`.
    pub fn from_symbol(raw: &str) -> Result<Self, ElementError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ElementError::UnknownSymbol(raw.to_string()));
        }
        // Handle numeric strings like "6" or "1" used in some Gaussian/PDB contexts.
        if let Ok(z) = trimmed.parse::<u8>() {
            return Self::from_atomic_number(z);
        }
        // Strip trailing Gaussian isotope/ONIOM/fragment modifiers like "C-CA" or "H(Iso=2)".
        let base = trimmed
            .split(['-', '(', '_'])
            .next()
            .unwrap_or(trimmed)
            .trim();

        match base.to_ascii_lowercase().as_str() {
            "x" | "xx" | "dummy" | "bq" | "tv" => return Ok(Self(0)),
            "d" | "t" => return Ok(Self(1)),
            _ => {}
        }

        for entry in &ELEMENTS[1..] {
            if entry.symbol.eq_ignore_ascii_case(base) {
                return Ok(Self(entry.atomic_number));
            }
        }
        Err(ElementError::UnknownSymbol(raw.to_string()))
    }
}

#[allow(clippy::too_many_arguments)]
const fn el(
    atomic_number: u8,
    symbol: &'static str,
    name: &'static str,
    standard_mass: f64,
    covalent_radius_angstrom: f64,
    vdw_radius_angstrom: f64,
    cpk_rgb: [u8; 3],
    typical_valence: u8,
) -> ElementData {
    ElementData {
        atomic_number,
        symbol,
        name,
        standard_mass,
        covalent_radius_angstrom,
        vdw_radius_angstrom,
        cpk_rgb,
        typical_valence,
    }
}

/// Elements 0..=118 (Cordero 2008 covalent radii, Bondi/Mantina vdW radii, standard CPK colors).
pub static ELEMENTS: [ElementData; 119] = [
    el(0, "X", "Dummy", 0.0, 0.0, 0.50, [220, 120, 220], 0),
    el(1, "H", "Hydrogen", 1.008, 0.31, 1.20, [242, 242, 242], 1),
    el(2, "He", "Helium", 4.0026, 0.28, 1.40, [217, 255, 255], 0),
    el(3, "Li", "Lithium", 6.94, 1.28, 1.82, [204, 128, 255], 1),
    el(4, "Be", "Beryllium", 9.0122, 0.96, 1.53, [194, 255, 0], 2),
    el(5, "B", "Boron", 10.81, 0.84, 1.92, [255, 181, 181], 3),
    el(6, "C", "Carbon", 12.011, 0.76, 1.70, [96, 96, 102], 4),
    el(7, "N", "Nitrogen", 14.007, 0.71, 1.55, [48, 80, 248], 3),
    el(8, "O", "Oxygen", 15.999, 0.66, 1.52, [255, 13, 13], 2),
    el(9, "F", "Fluorine", 18.998, 0.57, 1.47, [144, 224, 80], 1),
    el(10, "Ne", "Neon", 20.180, 0.58, 1.54, [179, 227, 245], 0),
    el(11, "Na", "Sodium", 22.990, 1.66, 2.27, [171, 92, 242], 1),
    el(12, "Mg", "Magnesium", 24.305, 1.41, 1.73, [138, 255, 0], 2),
    el(13, "Al", "Aluminum", 26.982, 1.21, 1.84, [191, 166, 166], 3),
    el(14, "Si", "Silicon", 28.085, 1.11, 2.10, [240, 200, 160], 4),
    el(15, "P", "Phosphorus", 30.974, 1.07, 1.80, [255, 128, 0], 3),
    el(16, "S", "Sulfur", 32.06, 1.05, 1.80, [255, 255, 48], 2),
    el(17, "Cl", "Chlorine", 35.45, 1.02, 1.75, [31, 240, 31], 1),
    el(18, "Ar", "Argon", 39.948, 1.06, 1.88, [128, 209, 227], 0),
    el(19, "K", "Potassium", 39.098, 2.03, 2.75, [143, 64, 212], 1),
    el(20, "Ca", "Calcium", 40.078, 1.76, 2.31, [61, 255, 0], 2),
    el(21, "Sc", "Scandium", 44.956, 1.70, 2.11, [230, 230, 230], 3),
    el(22, "Ti", "Titanium", 47.867, 1.60, 2.00, [191, 194, 199], 4),
    el(23, "V", "Vanadium", 50.942, 1.53, 2.00, [166, 166, 171], 5),
    el(24, "Cr", "Chromium", 51.996, 1.39, 2.00, [138, 153, 199], 6),
    el(
        25,
        "Mn",
        "Manganese",
        54.938,
        1.39,
        2.00,
        [156, 122, 199],
        2,
    ),
    el(26, "Fe", "Iron", 55.845, 1.32, 2.00, [224, 102, 51], 3),
    el(27, "Co", "Cobalt", 58.933, 1.26, 2.00, [240, 144, 160], 3),
    el(28, "Ni", "Nickel", 58.693, 1.24, 1.63, [80, 208, 80], 2),
    el(29, "Cu", "Copper", 63.546, 1.32, 1.40, [200, 128, 51], 2),
    el(30, "Zn", "Zinc", 65.38, 1.22, 1.39, [125, 128, 176], 2),
    el(31, "Ga", "Gallium", 69.723, 1.22, 1.87, [194, 143, 143], 3),
    el(
        32,
        "Ge",
        "Germanium",
        72.630,
        1.20,
        2.11,
        [102, 143, 143],
        4,
    ),
    el(33, "As", "Arsenic", 74.922, 1.19, 1.85, [189, 128, 227], 3),
    el(34, "Se", "Selenium", 78.971, 1.20, 1.90, [255, 161, 0], 2),
    el(35, "Br", "Bromine", 79.904, 1.20, 1.85, [166, 41, 41], 1),
    el(36, "Kr", "Krypton", 83.798, 1.16, 2.02, [92, 184, 209], 0),
    el(37, "Rb", "Rubidium", 85.468, 2.20, 3.03, [112, 46, 176], 1),
    el(38, "Sr", "Strontium", 87.62, 1.95, 2.49, [0, 255, 0], 2),
    el(39, "Y", "Yttrium", 88.906, 1.90, 2.19, [148, 255, 255], 3),
    el(
        40,
        "Zr",
        "Zirconium",
        91.224,
        1.75,
        2.16,
        [148, 224, 224],
        4,
    ),
    el(41, "Nb", "Niobium", 92.906, 1.64, 2.10, [115, 194, 201], 5),
    el(42, "Mo", "Molybdenum", 95.95, 1.54, 2.10, [84, 181, 181], 6),
    el(43, "Tc", "Technetium", 98.0, 1.47, 2.05, [59, 158, 158], 6),
    el(44, "Ru", "Ruthenium", 101.07, 1.46, 2.05, [36, 143, 143], 3),
    el(45, "Rh", "Rhodium", 102.91, 1.42, 2.00, [10, 125, 140], 3),
    el(46, "Pd", "Palladium", 106.42, 1.39, 1.63, [0, 105, 133], 2),
    el(47, "Ag", "Silver", 107.87, 1.45, 1.72, [192, 192, 192], 1),
    el(48, "Cd", "Cadmium", 112.41, 1.44, 1.58, [255, 217, 143], 2),
    el(49, "In", "Indium", 114.82, 1.42, 1.93, [166, 117, 115], 3),
    el(50, "Sn", "Tin", 118.71, 1.39, 2.17, [102, 128, 128], 4),
    el(51, "Sb", "Antimony", 121.76, 1.39, 2.06, [158, 99, 181], 3),
    el(52, "Te", "Tellurium", 127.60, 1.38, 2.06, [212, 122, 0], 2),
    el(53, "I", "Iodine", 126.90, 1.39, 1.98, [148, 0, 148], 1),
    el(54, "Xe", "Xenon", 131.29, 1.40, 2.16, [66, 158, 176], 0),
    el(55, "Cs", "Cesium", 132.91, 2.44, 3.43, [87, 23, 143], 1),
    el(56, "Ba", "Barium", 137.33, 2.15, 2.68, [0, 201, 0], 2),
    el(
        57,
        "La",
        "Lanthanum",
        138.91,
        2.07,
        2.40,
        [112, 212, 255],
        3,
    ),
    el(58, "Ce", "Cerium", 140.12, 2.04, 2.35, [255, 255, 199], 3),
    el(
        59,
        "Pr",
        "Praseodymium",
        140.91,
        2.03,
        2.39,
        [217, 255, 199],
        3,
    ),
    el(
        60,
        "Nd",
        "Neodymium",
        144.24,
        2.01,
        2.29,
        [199, 255, 199],
        3,
    ),
    el(
        61,
        "Pm",
        "Promethium",
        145.0,
        1.99,
        2.36,
        [163, 255, 199],
        3,
    ),
    el(62, "Sm", "Samarium", 150.36, 1.98, 2.29, [143, 255, 199], 3),
    el(63, "Eu", "Europium", 151.96, 1.98, 2.33, [97, 255, 199], 3),
    el(
        64,
        "Gd",
        "Gadolinium",
        157.25,
        1.96,
        2.37,
        [69, 255, 199],
        3,
    ),
    el(65, "Tb", "Terbium", 158.93, 1.94, 2.21, [48, 255, 199], 3),
    el(
        66,
        "Dy",
        "Dysprosium",
        162.50,
        1.92,
        2.29,
        [31, 255, 199],
        3,
    ),
    el(67, "Ho", "Holmium", 164.93, 1.92, 2.16, [0, 255, 156], 3),
    el(68, "Er", "Erbium", 167.26, 1.89, 2.35, [0, 230, 117], 3),
    el(69, "Tm", "Thulium", 168.93, 1.90, 2.27, [0, 212, 82], 3),
    el(70, "Yb", "Ytterbium", 173.05, 1.87, 2.42, [0, 191, 56], 3),
    el(71, "Lu", "Lutetium", 174.97, 1.87, 2.21, [0, 171, 36], 3),
    el(72, "Hf", "Hafnium", 178.49, 1.75, 2.12, [77, 194, 255], 4),
    el(73, "Ta", "Tantalum", 180.95, 1.70, 2.17, [77, 166, 255], 5),
    el(74, "W", "Tungsten", 183.84, 1.62, 2.10, [33, 148, 214], 6),
    el(75, "Re", "Rhenium", 186.21, 1.51, 2.05, [38, 125, 171], 7),
    el(76, "Os", "Osmium", 190.23, 1.44, 2.00, [38, 102, 150], 4),
    el(77, "Ir", "Iridium", 192.22, 1.41, 2.00, [23, 84, 135], 3),
    el(78, "Pt", "Platinum", 195.08, 1.36, 1.75, [208, 208, 224], 2),
    el(79, "Au", "Gold", 196.97, 1.36, 1.66, [255, 209, 35], 1),
    el(80, "Hg", "Mercury", 200.59, 1.32, 1.55, [184, 184, 208], 2),
    el(81, "Tl", "Thallium", 204.38, 1.45, 1.96, [166, 84, 77], 1),
    el(82, "Pb", "Lead", 207.2, 1.46, 2.02, [87, 89, 97], 2),
    el(83, "Bi", "Bismuth", 208.98, 1.48, 2.07, [158, 79, 181], 3),
    el(84, "Po", "Polonium", 209.0, 1.40, 1.97, [171, 92, 0], 2),
    el(85, "At", "Astatine", 210.0, 1.50, 2.02, [117, 79, 69], 1),
    el(86, "Rn", "Radon", 222.0, 1.50, 2.20, [66, 130, 150], 0),
    el(87, "Fr", "Francium", 223.0, 2.60, 3.48, [66, 0, 102], 1),
    el(88, "Ra", "Radium", 226.0, 2.21, 2.83, [0, 125, 0], 2),
    el(89, "Ac", "Actinium", 227.0, 2.15, 2.60, [112, 171, 250], 3),
    el(90, "Th", "Thorium", 232.04, 2.06, 2.40, [0, 186, 255], 4),
    el(
        91,
        "Pa",
        "Protactinium",
        231.04,
        2.00,
        2.40,
        [0, 161, 255],
        5,
    ),
    el(92, "U", "Uranium", 238.03, 1.96, 1.86, [0, 143, 255], 6),
    el(93, "Np", "Neptunium", 237.0, 1.90, 2.40, [0, 128, 255], 5),
    el(94, "Pu", "Plutonium", 244.0, 1.87, 2.40, [0, 107, 255], 4),
    el(95, "Am", "Americium", 243.0, 1.80, 2.40, [84, 92, 242], 3),
    el(96, "Cm", "Curium", 247.0, 1.69, 2.40, [120, 92, 227], 3),
    el(97, "Bk", "Berkelium", 247.0, 1.68, 2.40, [138, 79, 227], 3),
    el(
        98,
        "Cf",
        "Californium",
        251.0,
        1.68,
        2.40,
        [161, 54, 212],
        3,
    ),
    el(
        99,
        "Es",
        "Einsteinium",
        252.0,
        1.65,
        2.40,
        [179, 31, 212],
        3,
    ),
    el(100, "Fm", "Fermium", 257.0, 1.67, 2.40, [179, 31, 186], 3),
    el(
        101,
        "Md",
        "Mendelevium",
        258.0,
        1.73,
        2.40,
        [179, 13, 166],
        3,
    ),
    el(102, "No", "Nobelium", 259.0, 1.76, 2.40, [189, 13, 135], 2),
    el(103, "Lr", "Lawrencium", 266.0, 1.61, 2.40, [199, 0, 102], 3),
    el(
        104,
        "Rf",
        "Rutherfordium",
        267.0,
        1.57,
        2.40,
        [204, 0, 89],
        4,
    ),
    el(105, "Db", "Dubnium", 268.0, 1.49, 2.40, [209, 0, 79], 5),
    el(106, "Sg", "Seaborgium", 269.0, 1.43, 2.40, [217, 0, 69], 6),
    el(107, "Bh", "Bohrium", 270.0, 1.41, 2.40, [224, 0, 56], 7),
    el(108, "Hs", "Hassium", 277.0, 1.34, 2.40, [230, 0, 46], 8),
    el(109, "Mt", "Meitnerium", 278.0, 1.29, 2.40, [235, 0, 38], 1),
    el(
        110,
        "Ds",
        "Darmstadtium",
        281.0,
        1.28,
        2.40,
        [235, 0, 38],
        1,
    ),
    el(111, "Rg", "Roentgenium", 282.0, 1.21, 2.40, [235, 0, 38], 1),
    el(112, "Cn", "Copernicium", 285.0, 1.22, 2.40, [235, 0, 38], 2),
    el(113, "Nh", "Nihonium", 286.0, 1.36, 2.40, [235, 0, 38], 1),
    el(114, "Fl", "Flerovium", 289.0, 1.43, 2.40, [235, 0, 38], 2),
    el(115, "Mc", "Moscovium", 290.0, 1.62, 2.40, [235, 0, 38], 1),
    el(116, "Lv", "Livermorium", 293.0, 1.75, 2.40, [235, 0, 38], 2),
    el(117, "Ts", "Tennessine", 294.0, 1.65, 2.40, [235, 0, 38], 1),
    el(118, "Og", "Oganesson", 294.0, 1.57, 2.40, [235, 0, 38], 0),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_elements_and_aliases() {
        assert_eq!(Element::from_symbol("c").unwrap(), Element::C);
        assert_eq!(Element::from_symbol("6").unwrap(), Element::C);
        assert_eq!(Element::from_symbol("Bq").unwrap(), Element::DUMMY);
        assert_eq!(Element::from_symbol("D").unwrap(), Element::H);
        assert_eq!(Element::from_atomic_number(118).unwrap().symbol(), "Og");
        assert!(Element::from_atomic_number(119).is_err());
    }
}
