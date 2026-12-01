#![forbid(unsafe_code)]
//! Workbench project persistence (`.gvos` open JSON workspace schema).

use std::fs;
use std::path::Path;

use molecule_model::MoleculeGroup;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const PROJECT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Error)]
pub enum ProjectError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported project schema version {0}")]
    UnsupportedSchema(u32),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkbenchProject {
    pub schema_version: u32,
    pub name: String,
    pub groups: Vec<MoleculeGroup>,
    pub active_group_index: usize,
    pub linked_cube_files: Vec<String>,
}

impl Default for WorkbenchProject {
    fn default() -> Self {
        Self {
            schema_version: PROJECT_SCHEMA_VERSION,
            name: "Untitled Project".to_string(),
            groups: Vec::new(),
            active_group_index: 0,
            linked_cube_files: Vec::new(),
        }
    }
}

impl WorkbenchProject {
    pub fn save_to_file(&self, path: &Path) -> Result<(), ProjectError> {
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)?;
        Ok(())
    }

    pub fn load_from_file(path: &Path) -> Result<Self, ProjectError> {
        let text = fs::read_to_string(path)?;
        let project: Self = serde_json::from_str(&text)?;
        if project.schema_version != PROJECT_SCHEMA_VERSION {
            return Err(ProjectError::UnsupportedSchema(project.schema_version));
        }
        Ok(project)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use molecule_core::Element;
    use molecule_model::{Atom, Molecule};

    #[test]
    fn project_json_roundtrip() {
        let mut mol = Molecule::new(1, "Water");
        mol.add_atom(Atom::new(Element::O, [0.0, 0.0, 0.0]));
        let proj = WorkbenchProject {
            name: "Demo".into(),
            groups: vec![MoleculeGroup::new(1, "Water Group", mol)],
            ..Default::default()
        };
        let encoded = serde_json::to_string(&proj).unwrap();
        let decoded: WorkbenchProject = serde_json::from_str(&encoded).unwrap();
        assert_eq!(proj, decoded);
    }
}
