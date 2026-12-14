//! Typed `GaussianJobSpec` AST modeling all panels of the Gaussian Calculation Setup
//! (`Job Type`, `Method`, `Title`, `Link 0`, `General`, `Guess`, `NBO`, `Population`,
//! `PBC`, `Solvation`, `Additional Input`) with bidirectional route synchronization and `.gjf` rendering.

use std::fmt::Write as _;

use molecule_model::{
    FreezeState, Molecule, MoleculeGroup, OniomLayer, RedundantAction, RedundantCoordKind,
};
use serde::{Deserialize, Serialize};

use crate::Link0Directives;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum OptTarget {
    #[default]
    Minimum,
    TsBerny,
    Qst2,
    Qst3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum IrcDirection {
    #[default]
    Both,
    Forward,
    Reverse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum JobTypeSpec {
    Energy,
    Optimization {
        target: OptTarget,
        tight: bool,
        calc_fc: bool,
        mod_redundant: bool,
    },
    Frequency {
        opt_first: bool,
        anharmonic: bool,
        raman: bool,
        vcd: bool,
    },
    Irc {
        direction: IrcDirection,
        max_points: u32,
        step_size: u32,
    },
    Scan {
        relaxed: bool,
    },
    Stability {
        reopt: bool,
    },
    Nmr {
        csgt: bool,
    },
    Bomd,
    Admp,
    Force,
}

impl Default for JobTypeSpec {
    fn default() -> Self {
        Self::Optimization {
            target: OptTarget::Minimum,
            tight: false,
            calc_fc: false,
            mod_redundant: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ExcitedStateKind {
    #[default]
    GroundState,
    TdDft {
        nstates: u32,
    },
    Cis {
        nstates: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MethodFamily {
    Mechanics,
    SemiEmpirical,
    Hf,
    #[default]
    Dft,
    Mp2,
    CcsdT,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DispersionModel {
    #[default]
    None,
    Gd3,
    Gd3Bj,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SpinTreatment {
    #[default]
    Default,
    Restricted,
    Unrestricted,
    RestrictedOpen,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MethodSpec {
    pub excited_state: ExcitedStateKind,
    pub family: MethodFamily,
    /// Functional or semi-empirical/mechanics name (e.g. `"B3LYP"`, `"wB97XD"`, `"PM6"`, `"UFF"`).
    pub functional: String,
    pub dispersion: DispersionModel,
    pub spin: SpinTreatment,
    pub basis_set: String,
}

impl Default for MethodSpec {
    fn default() -> Self {
        Self {
            excited_state: ExcitedStateKind::GroundState,
            family: MethodFamily::Dft,
            functional: "B3LYP".into(),
            dispersion: DispersionModel::None,
            spin: SpinTreatment::Default,
            basis_set: "6-31G(d)".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneralOptions {
    pub write_connectivity: bool,
    pub counterpoise_n: Option<u32>,
    pub no_symm: bool,
    pub iop: String,
}

impl Default for GeneralOptions {
    fn default() -> Self {
        Self {
            write_connectivity: true,
            counterpoise_n: None,
            no_symm: false,
            iop: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GuessMode {
    #[default]
    Default,
    Read,
    Harris,
    Huckel,
    Mix,
    Only,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GuessOptions {
    pub mode: GuessMode,
    pub permute: bool,
    pub fragment_groups: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NboMode {
    #[default]
    None,
    Nbo,
    Nbo7,
    Npa,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NboOptions {
    pub mode: NboMode,
    pub save_nbos: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PopLevel {
    #[default]
    Default,
    None,
    Minimal,
    Regular,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum EspChargeMethod {
    #[default]
    None,
    Mk,
    ChelpG,
    Hirshfeld,
    Cm5,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PopulationOptions {
    pub level: PopLevel,
    pub esp: EspChargeMethod,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PbcJobOptions {
    pub auto_from_unit_cell: bool,
    pub nkpoint: Option<[u32; 3]>,
}

impl Default for PbcJobOptions {
    fn default() -> Self {
        Self {
            auto_from_unit_cell: true,
            nkpoint: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SolvationModel {
    #[default]
    None,
    Iefpcm,
    Cpcm,
    Smd,
    Onsager,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SolvationOptions {
    pub model: SolvationModel,
    pub solvent: String,
}

impl Default for SolvationOptions {
    fn default() -> Self {
        Self {
            model: SolvationModel::None,
            solvent: "Water".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct GaussianJobSpec {
    pub link0: Link0Directives,
    pub title: String,
    pub job_type: JobTypeSpec,
    pub method: MethodSpec,
    pub general: GeneralOptions,
    pub guess: GuessOptions,
    pub nbo: NboOptions,
    pub population: PopulationOptions,
    pub pbc: PbcJobOptions,
    pub solvation: SolvationOptions,
    pub additional_keywords: String,
    pub additional_input: String,
    /// Optional `Guess=Permute` swap pairs emitted after geometry when `guess.permute` is true.
    pub permute_block: String,
}

impl GaussianJobSpec {
    #[must_use]
    pub fn to_route_string(&self, mol: &Molecule) -> String {
        let mut kw: Vec<String> = vec!["#P".into()];

        let spin_prefix = match self.method.spin {
            SpinTreatment::Default => "",
            SpinTreatment::Restricted => "R",
            SpinTreatment::Unrestricted => "U",
            SpinTreatment::RestrictedOpen => "RO",
        };
        let needs_basis = !matches!(
            self.method.family,
            MethodFamily::Mechanics | MethodFamily::SemiEmpirical
        );
        let method_tok = match self.method.family {
            MethodFamily::Mechanics => {
                if self.method.functional.is_empty() {
                    "UFF".to_string()
                } else {
                    self.method.functional.clone()
                }
            }
            MethodFamily::SemiEmpirical => {
                if self.method.functional.is_empty() {
                    "PM6".to_string()
                } else {
                    self.method.functional.clone()
                }
            }
            MethodFamily::Hf => format!("{spin_prefix}HF"),
            MethodFamily::Dft => {
                let f = if self.method.functional.is_empty() {
                    "B3LYP"
                } else {
                    self.method.functional.as_str()
                };
                format!("{spin_prefix}{f}")
            }
            MethodFamily::Mp2 => format!("{spin_prefix}MP2"),
            MethodFamily::CcsdT => format!("{spin_prefix}CCSD(T)"),
        };

        if needs_basis && !self.method.basis_set.trim().is_empty() {
            kw.push(format!("{method_tok}/{}", self.method.basis_set.trim()));
        } else {
            kw.push(method_tok);
        }

        match self.method.excited_state {
            ExcitedStateKind::GroundState => {}
            ExcitedStateKind::TdDft { nstates } => kw.push(format!("TD=(NStates={nstates})")),
            ExcitedStateKind::Cis { nstates } => kw.push(format!("CIS=(NStates={nstates})")),
        }

        match self.method.dispersion {
            DispersionModel::None => {}
            DispersionModel::Gd3 => kw.push("EmpiricalDispersion=GD3".into()),
            DispersionModel::Gd3Bj => kw.push("EmpiricalDispersion=GD3BJ".into()),
        }

        match &self.job_type {
            JobTypeSpec::Energy => kw.push("SP".into()),
            JobTypeSpec::Optimization {
                target,
                tight,
                calc_fc,
                mod_redundant,
            } => {
                let mut opts: Vec<&str> = Vec::new();
                match target {
                    OptTarget::Minimum => {}
                    OptTarget::TsBerny => opts.push("TS"),
                    OptTarget::Qst2 => opts.push("QST2"),
                    OptTarget::Qst3 => opts.push("QST3"),
                }
                if *tight {
                    opts.push("Tight");
                }
                if *calc_fc {
                    opts.push("CalcFC");
                }
                if *mod_redundant || !mol.redundant_coords.is_empty() {
                    opts.push("ModRedundant");
                }
                if matches!(
                    target,
                    OptTarget::TsBerny | OptTarget::Qst2 | OptTarget::Qst3
                ) && !*calc_fc
                {
                    opts.push("NoEigenTest");
                }
                if opts.is_empty() {
                    kw.push("Opt".into());
                } else {
                    kw.push(format!("Opt=({})", opts.join(",")));
                }
            }
            JobTypeSpec::Frequency {
                opt_first,
                anharmonic,
                raman,
                vcd,
            } => {
                if *opt_first {
                    kw.push("Opt".into());
                }
                let mut fopts: Vec<&str> = Vec::new();
                if *anharmonic {
                    fopts.push("Anharmonic");
                }
                if *raman {
                    fopts.push("Raman");
                }
                if *vcd {
                    fopts.push("VCD");
                }
                if fopts.is_empty() {
                    kw.push("Freq".into());
                } else {
                    kw.push(format!("Freq=({})", fopts.join(",")));
                }
            }
            JobTypeSpec::Irc {
                direction,
                max_points,
                step_size,
            } => {
                let mut opts = vec![
                    match direction {
                        IrcDirection::Both => "CalcFC".to_string(),
                        IrcDirection::Forward => "Forward,CalcFC".to_string(),
                        IrcDirection::Reverse => "Reverse,CalcFC".to_string(),
                    },
                    format!("MaxPoints={max_points}"),
                    format!("StepSize={step_size}"),
                ];
                let joined = std::mem::take(&mut opts).join(",");
                kw.push(format!("IRC=({joined})"));
            }
            JobTypeSpec::Scan { relaxed } => {
                if *relaxed || !mol.redundant_coords.is_empty() {
                    kw.push("Opt=ModRedundant".into());
                } else {
                    kw.push("Scan".into());
                }
            }
            JobTypeSpec::Stability { reopt } => {
                if *reopt {
                    kw.push("Stable=Opt".into());
                } else {
                    kw.push("Stable".into());
                }
            }
            JobTypeSpec::Nmr { csgt } => {
                if *csgt {
                    kw.push("NMR=CSGT".into());
                } else {
                    kw.push("NMR=GIAO".into());
                }
            }
            JobTypeSpec::Bomd => kw.push("BOMD".into()),
            JobTypeSpec::Admp => kw.push("ADMP".into()),
            JobTypeSpec::Force => kw.push("Force".into()),
        }

        if self.general.write_connectivity {
            kw.push("Geom=Connectivity".into());
        }
        if let Some(cp) = self.general.counterpoise_n {
            kw.push(format!("Counterpoise={}", cp.max(2)));
        }
        if self.general.no_symm {
            kw.push("NoSymm".into());
        }
        if !self.general.iop.trim().is_empty() {
            kw.push(format!("IOp({})", self.general.iop.trim()));
        }

        let mut guess_parts: Vec<String> = Vec::new();
        match self.guess.mode {
            GuessMode::Default => {}
            GuessMode::Read => guess_parts.push("Read".into()),
            GuessMode::Harris => guess_parts.push("Harris".into()),
            GuessMode::Huckel => guess_parts.push("Huckel".into()),
            GuessMode::Mix => guess_parts.push("Mix".into()),
            GuessMode::Only => guess_parts.push("Only".into()),
        }
        if self.guess.permute {
            guess_parts.push("Permute".into());
        }
        if self.guess.fragment_groups {
            guess_parts.push("Fragment=1".into());
        }
        if !guess_parts.is_empty() {
            kw.push(format!("Guess=({})", guess_parts.join(",")));
        }

        let mut pop_parts: Vec<&str> = Vec::new();
        match self.population.level {
            PopLevel::Default => {}
            PopLevel::None => pop_parts.push("None"),
            PopLevel::Minimal => pop_parts.push("Minimal"),
            PopLevel::Regular => pop_parts.push("Regular"),
            PopLevel::Full => pop_parts.push("Full"),
        }
        match self.population.esp {
            EspChargeMethod::None => {}
            EspChargeMethod::Mk => pop_parts.push("MK"),
            EspChargeMethod::ChelpG => pop_parts.push("CHelpG"),
            EspChargeMethod::Hirshfeld => pop_parts.push("Hirshfeld"),
            EspChargeMethod::Cm5 => pop_parts.push("CM5"),
        }
        match self.nbo.mode {
            NboMode::None => {}
            NboMode::Nbo => pop_parts.push(if self.nbo.save_nbos {
                "NBO,SaveNBOs"
            } else {
                "NBO"
            }),
            NboMode::Nbo7 => pop_parts.push(if self.nbo.save_nbos {
                "NBO7,SaveNBOs"
            } else {
                "NBO7"
            }),
            NboMode::Npa => pop_parts.push("NPA"),
        }
        if !pop_parts.is_empty() {
            kw.push(format!("Pop=({})", pop_parts.join(",")));
        }

        if self.solvation.model != SolvationModel::None {
            let mdl = match self.solvation.model {
                SolvationModel::None => "",
                SolvationModel::Iefpcm => "IEFPCM",
                SolvationModel::Cpcm => "CPCM",
                SolvationModel::Smd => "SMD",
                SolvationModel::Onsager => "Dipole",
            };
            let solv = if self.solvation.solvent.trim().is_empty() {
                "Water"
            } else {
                self.solvation.solvent.trim()
            };
            kw.push(format!("SCRF=({mdl},Solvent={solv})"));
        }

        if self.pbc.auto_from_unit_cell
            && mol.unit_cell.is_some()
            && let Some([kx, ky, kz]) = self.pbc.nkpoint
        {
            kw.push(format!("PBC=(NKPoint={kx} {ky} {kz})"));
        }

        if !self.additional_keywords.trim().is_empty() {
            kw.push(self.additional_keywords.trim().to_string());
        }

        kw.join(" ")
    }

    #[must_use]
    pub fn render_gjf(&self, group: &MoleculeGroup) -> String {
        let Some(mol) = group.active() else {
            return String::new();
        };
        let mut out = String::new();
        if let Some(chk) = &self.link0.chk
            && !chk.trim().is_empty()
        {
            let _ = writeln!(out, "%chk={}", chk.trim());
        }
        if let Some(oldchk) = &self.link0.oldchk
            && !oldchk.trim().is_empty()
        {
            let _ = writeln!(out, "%oldchk={}", oldchk.trim());
        }
        if let Some(mem) = &self.link0.mem
            && !mem.trim().is_empty()
        {
            let _ = writeln!(out, "%mem={}", mem.trim());
        }
        if let Some(nproc) = self.link0.nprocshared {
            let _ = writeln!(out, "%nprocshared={nproc}");
        }
        if let Some(linda) = self.link0.nproclinda {
            let _ = writeln!(out, "%nproclinda={linda}");
        }
        if let Some(kjob) = &self.link0.kjob
            && !kjob.trim().is_empty()
        {
            let _ = writeln!(out, "%kjob={}", kjob.trim());
        }
        for extra in &self.link0.raw_extras {
            let _ = writeln!(out, "{extra}");
        }

        let _ = writeln!(out, "{}", self.to_route_string(mol));
        let _ = writeln!(out);

        let is_qst = matches!(
            self.job_type,
            JobTypeSpec::Optimization {
                target: OptTarget::Qst2 | OptTarget::Qst3,
                ..
            }
        );

        let base_title = if !self.title.trim().is_empty() {
            self.title.trim()
        } else if !mol.title.trim().is_empty() {
            mol.title.trim()
        } else {
            "Generated by OpenQB"
        };

        if is_qst && group.frames.len() >= 2 {
            let count = match self.job_type {
                JobTypeSpec::Optimization {
                    target: OptTarget::Qst3,
                    ..
                } => group.frames.len().min(3),
                _ => group.frames.len().min(2),
            };
            for (idx, frame) in group.frames.iter().take(count).enumerate() {
                let _ = writeln!(out, "{base_title} (Structure {})", idx + 1);
                let _ = writeln!(out);
                write_geometry_block(&mut out, frame);
                let _ = writeln!(out);
            }
        } else {
            let _ = writeln!(out, "{base_title}");
            let _ = writeln!(out);
            write_geometry_block(&mut out, mol);
            let _ = writeln!(out);
        }

        if self.general.write_connectivity {
            write_connectivity_block(&mut out, mol);
            let _ = writeln!(out);
        }

        if !mol.redundant_coords.is_empty() {
            for rc in &mol.redundant_coords {
                let code = match rc.kind {
                    RedundantCoordKind::Bond => "B",
                    RedundantCoordKind::Angle => "A",
                    RedundantCoordKind::Dihedral => "D",
                    RedundantCoordKind::CartesianX
                    | RedundantCoordKind::CartesianY
                    | RedundantCoordKind::CartesianZ
                    | RedundantCoordKind::CartesianAll => "X",
                };
                let idxs: Vec<String> = rc.atoms.iter().map(|a| (a + 1).to_string()).collect();
                let act = match rc.action {
                    RedundantAction::Freeze => "F".to_string(),
                    RedundantAction::Kill => "K".to_string(),
                    RedundantAction::Add => "A".to_string(),
                    RedundantAction::Scan { steps, step_size } => {
                        format!("S {steps} {step_size:.6}")
                    }
                };
                let _ = writeln!(out, "{code} {} {act}", idxs.join(" "));
            }
            let _ = writeln!(out);
        }

        if self.guess.permute && !self.permute_block.trim().is_empty() {
            let _ = writeln!(out, "{}", self.permute_block.trim());
            let _ = writeln!(out);
        }

        if !self.additional_input.trim().is_empty() {
            let _ = writeln!(out, "{}", self.additional_input.trim());
            let _ = writeln!(out);
        }

        out
    }

    /// Parses common keywords from an edited route string back into `GaussianJobSpec` fields.
    #[must_use]
    pub fn from_route_hint(route: &str) -> Self {
        let mut spec = Self::default();
        let lower = route.to_ascii_lowercase();

        for func in [
            "wB97XD",
            "CAM-B3LYP",
            "M062X",
            "B3LYP",
            "PBEPBE",
            "APFD",
            "PBE1PBE",
            "HF",
            "MP2",
            "CCSD(T)",
            "PM6",
            "PM7",
            "UFF",
        ] {
            if lower.contains(&func.to_ascii_lowercase()) {
                spec.method.functional = func.into();
                spec.method.family = match func {
                    "HF" => MethodFamily::Hf,
                    "MP2" => MethodFamily::Mp2,
                    "CCSD(T)" => MethodFamily::CcsdT,
                    "PM6" | "PM7" => MethodFamily::SemiEmpirical,
                    "UFF" => MethodFamily::Mechanics,
                    _ => MethodFamily::Dft,
                };
                break;
            }
        }
        for basis in [
            "6-311+G(2d,p)",
            "6-311+G(d,p)",
            "6-31+G(d,p)",
            "6-31G(d,p)",
            "6-31G(d)",
            "Def2TZVP",
            "Def2SVP",
            "cc-pVTZ",
            "cc-pVDZ",
            "STO-3G",
        ] {
            if lower.contains(&basis.to_ascii_lowercase()) {
                spec.method.basis_set = basis.into();
                break;
            }
        }

        if lower.contains("gd3bj") {
            spec.method.dispersion = DispersionModel::Gd3Bj;
        } else if lower.contains("gd3") {
            spec.method.dispersion = DispersionModel::Gd3;
        } else {
            spec.method.dispersion = DispersionModel::None;
        }

        if lower.contains("freq") && !lower.contains("opt") {
            spec.job_type = JobTypeSpec::Frequency {
                opt_first: false,
                anharmonic: lower.contains("anharmonic"),
                raman: lower.contains("raman"),
                vcd: lower.contains("vcd"),
            };
        } else if lower.contains("opt") {
            let target = if lower.contains("qst3") {
                OptTarget::Qst3
            } else if lower.contains("qst2") {
                OptTarget::Qst2
            } else if lower.contains("ts") {
                OptTarget::TsBerny
            } else {
                OptTarget::Minimum
            };
            spec.job_type = JobTypeSpec::Optimization {
                target,
                tight: lower.contains("tight"),
                calc_fc: lower.contains("calcfc"),
                mod_redundant: lower.contains("modredundant"),
            };
        } else if lower.contains("nmr") {
            spec.job_type = JobTypeSpec::Nmr {
                csgt: lower.contains("csgt"),
            };
        } else if lower.contains("irc") {
            spec.job_type = JobTypeSpec::Irc {
                direction: IrcDirection::Both,
                max_points: 20,
                step_size: 10,
            };
        } else {
            spec.job_type = JobTypeSpec::Energy;
        }

        if lower.contains("td") {
            spec.method.excited_state = ExcitedStateKind::TdDft { nstates: 10 };
        }
        if lower.contains("smd") {
            spec.solvation.model = SolvationModel::Smd;
        } else if lower.contains("cpcm") {
            spec.solvation.model = SolvationModel::Cpcm;
        } else if lower.contains("iefpcm") || lower.contains("scrf") {
            spec.solvation.model = SolvationModel::Iefpcm;
        }
        spec.general.write_connectivity = !lower.contains("noconnectivity");
        spec.general.no_symm = lower.contains("nosymm");
        spec
    }
}

fn write_geometry_block(out: &mut String, mol: &Molecule) {
    let _ = writeln!(out, "{} {}", mol.charge, mol.multiplicity);
    for atom in &mol.atoms {
        let mut sym = atom.kind.symbol().to_string();
        if let Some(fg) = atom.fragment_group {
            sym = format!("{sym}(Fragment={fg})");
        }
        let layer_suffix = match atom.oniom_layer {
            Some(OniomLayer::High) => " H",
            Some(OniomLayer::Medium) => " M",
            Some(OniomLayer::Low) => " L",
            None => "",
        };
        if atom.frozen == FreezeState::Frozen {
            let _ = writeln!(
                out,
                " {:<16} {:2} {:14.8} {:14.8} {:14.8}{layer_suffix}",
                sym, -1, atom.position[0], atom.position[1], atom.position[2]
            );
        } else {
            let _ = writeln!(
                out,
                " {:<16} {:14.8} {:14.8} {:14.8}{layer_suffix}",
                sym, atom.position[0], atom.position[1], atom.position[2]
            );
        }
    }
    if let Some(cell) = &mol.unit_cell {
        let dims = cell.dimension as usize;
        for v in cell.vectors.iter().take(dims) {
            let _ = writeln!(
                out,
                " {:<16} {:14.8} {:14.8} {:14.8}",
                "Tv", v[0], v[1], v[2]
            );
        }
    }
}

fn write_connectivity_block(out: &mut String, mol: &Molecule) {
    let n = mol.atoms.len();
    let mut adj: Vec<Vec<(usize, f32)>> = vec![Vec::new(); n];
    for bond in &mol.bonds {
        let ord = bond.order.numeric();
        if bond.a < bond.b && bond.a < n && bond.b < n {
            adj[bond.a].push((bond.b + 1, ord));
        } else if bond.b < bond.a && bond.a < n && bond.b < n {
            adj[bond.b].push((bond.a + 1, ord));
        }
    }
    for (i, nbrs) in adj.iter().enumerate() {
        let _ = write!(out, " {}", i + 1);
        for &(other, ord) in nbrs {
            let _ = write!(out, " {other} {ord:.1}");
        }
        let _ = writeln!(out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use molecule_core::Element;
    use molecule_model::{Atom, Bond, BondOrder, BondStereo};

    #[test]
    fn generates_route_connectivity_solvation_and_qst2() {
        let mut m1 = Molecule::new(1, "Water R");
        let o = m1.add_atom(Atom::new(Element::O, [0.0, 0.0, 0.0]));
        let h1 = m1.add_atom(Atom::new(Element::H, [0.96, 0.0, 0.0]));
        let h2 = m1.add_atom(Atom::new(Element::H, [-0.24, 0.93, 0.0]));
        m1.bonds.push(Bond {
            a: o,
            b: h1,
            order: BondOrder::Single,
            stereo: BondStereo::None,
        });
        m1.bonds.push(Bond {
            a: o,
            b: h2,
            order: BondOrder::Single,
            stereo: BondStereo::None,
        });

        let mut m2 = m1.clone();
        m2.atoms[1].position[0] = 1.4;
        let mut group = MoleculeGroup::new(1, "WaterQST2", m1);
        group.frames.push(m2);

        let mut spec = GaussianJobSpec::default();
        spec.link0.chk = Some("water.chk".into());
        spec.link0.mem = Some("4GB".into());
        spec.link0.nprocshared = Some(8);
        spec.job_type = JobTypeSpec::Optimization {
            target: OptTarget::Qst2,
            tight: true,
            calc_fc: false,
            mod_redundant: false,
        };
        spec.solvation.model = SolvationModel::Smd;
        spec.solvation.solvent = "Water".into();
        spec.general.write_connectivity = true;

        let text = spec.render_gjf(&group);
        assert!(text.contains("%chk=water.chk"));
        assert!(text.contains("Opt=(QST2,Tight,NoEigenTest)"));
        assert!(text.contains("SCRF=(SMD,Solvent=Water)"));
        assert!(text.contains("Geom=Connectivity"));
        assert!(text.contains("Structure 1"));
        assert!(text.contains("Structure 2"));
        assert!(text.contains("1 2 1.0 3 1.0"));

        let round =
            GaussianJobSpec::from_route_hint(&spec.to_route_string(group.active().unwrap()));
        assert_eq!(round.method.functional, "B3LYP");
        assert_eq!(round.solvation.model, SolvationModel::Smd);
        assert!(round.general.write_connectivity);
    }

    #[test]
    fn connectivity_and_bond_orders_roundtrip_without_additional_input_duplication() {
        let mut mol = Molecule::new(1, "MixedBonds");
        mol.add_atom(Atom::new(Element::C, [0.0, 0.0, 0.0]));
        mol.add_atom(Atom::new(Element::C, [1.4, 0.0, 0.0]));
        mol.add_atom(Atom::new(Element::O, [2.6, 0.5, 0.0]));
        mol.add_atom(Atom::new(Element::N, [-1.2, 0.0, 0.0]));
        mol.add_atom(Atom::new(Element::C, [0.0, 1.4, 0.0]));
        let _ = mol.add_bond(0, 1, BondOrder::Aromatic);
        let _ = mol.add_bond(1, 2, BondOrder::Double);
        let _ = mol.add_bond(0, 3, BondOrder::Triple);
        let _ = mol.add_bond(0, 4, BondOrder::Single);

        let group = MoleculeGroup::new(1, "MixedBonds", mol);
        let spec = GaussianJobSpec::from_route_hint("#P B3LYP/6-31G(d) Opt");
        assert!(spec.general.write_connectivity);

        let gjf_text = spec.render_gjf(&group);
        assert!(gjf_text.contains("Geom=Connectivity"));

        let parsed = crate::parse_gjf(&gjf_text, "MixedBonds").expect("parse_gjf");
        assert!(parsed.additional_input.is_empty());
        let reopened = parsed.group.active().expect("active");
        assert_eq!(reopened.bonds.len(), 4);
        assert!(
            reopened
                .bonds
                .iter()
                .any(|b| b.a == 0 && b.b == 1 && b.order == BondOrder::Aromatic)
        );
        assert!(
            reopened
                .bonds
                .iter()
                .any(|b| b.a == 1 && b.b == 2 && b.order == BondOrder::Double)
        );
        assert!(
            reopened
                .bonds
                .iter()
                .any(|b| b.a == 0 && b.b == 3 && b.order == BondOrder::Triple)
        );
        assert!(
            reopened
                .bonds
                .iter()
                .any(|b| b.a == 0 && b.b == 4 && b.order == BondOrder::Single)
        );
    }
}
