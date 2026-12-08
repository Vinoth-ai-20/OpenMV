#![forbid(unsafe_code)]
//! Application preferences, color settings, display defaults, and external tool paths.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PreferencesError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("TOML serialization error: {0}")]
    TomlSer(#[from] toml::ser::Error),
    #[error("TOML deserialization error: {0}")]
    TomlDe(#[from] toml::de::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    OneDark,
    OneLight,
    Nord,
    Dracula,
    GruvboxDark,
    SolarizedDark,
    SolarizedLight,
    CatppuccinMocha,
    CustomJson,
}

impl ThemeMode {
    pub const BUILTIN: [Self; 8] = [
        Self::OneDark,
        Self::OneLight,
        Self::Nord,
        Self::Dracula,
        Self::GruvboxDark,
        Self::SolarizedDark,
        Self::SolarizedLight,
        Self::CatppuccinMocha,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::OneDark => "One Dark",
            Self::OneLight => "One Light",
            Self::Nord => "Nord",
            Self::Dracula => "Dracula",
            Self::GruvboxDark => "Gruvbox Dark",
            Self::SolarizedDark => "Solarized Dark",
            Self::SolarizedLight => "Solarized Light",
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::CustomJson => "Custom Zed JSON",
        }
    }

    #[must_use]
    pub const fn next_builtin(self) -> Self {
        match self {
            Self::OneDark => Self::OneLight,
            Self::OneLight => Self::Nord,
            Self::Nord => Self::Dracula,
            Self::Dracula => Self::GruvboxDark,
            Self::GruvboxDark => Self::SolarizedDark,
            Self::SolarizedDark => Self::SolarizedLight,
            Self::SolarizedLight => Self::CatppuccinMocha,
            Self::CatppuccinMocha | Self::CustomJson => Self::OneDark,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UiDensity {
    #[default]
    Compact,
    Comfortable,
}

/// Detects whether the current desktop session runs under Linux Wayland where multi-window
/// programmatic OS placement is restricted by the compositor.
#[must_use]
pub fn detect_wayland_session() -> bool {
    std::env::var("XDG_SESSION_TYPE")
        .map(|v| v.eq_ignore_ascii_case("wayland"))
        .unwrap_or(false)
        || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceLayoutPrefs {
    pub theme_mode: ThemeMode,
    pub custom_theme_path: Option<String>,
    pub density: UiDensity,
    pub show_left_dock: bool,
    pub show_right_dock: bool,
    pub show_bottom_dock: bool,
    pub show_floating_hud: bool,
    pub sync_viewport_bg_with_theme: bool,
    pub unified_single_window: bool,
}

impl Default for WorkspaceLayoutPrefs {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::OneDark,
            custom_theme_path: None,
            density: UiDensity::Compact,
            show_left_dock: false,
            show_right_dock: false,
            show_bottom_dock: false,
            show_floating_hud: true,
            sync_viewport_bg_with_theme: true,
            unified_single_window: detect_wayland_session(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DisplayStyle {
    #[default]
    BallAndStick,
    Tube,
    Wireframe,
    SpaceFill,
    OniomMixed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplayPreferences {
    pub default_style: DisplayStyle,
    pub show_hydrogens: bool,
    pub show_dummy_atoms: bool,
    pub show_labels: bool,
    pub show_xy_plane: bool,
    pub background_rgb: [f32; 3],
    pub depth_cue_fog: bool,
    pub perspective: bool,
}

impl Default for DisplayPreferences {
    fn default() -> Self {
        Self {
            default_style: DisplayStyle::BallAndStick,
            show_hydrogens: true,
            show_dummy_atoms: true,
            show_labels: false,
            show_xy_plane: false,
            background_rgb: [0.125, 0.141, 0.169],
            depth_cue_fog: true,
            perspective: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ExternalEnginePreferences {
    pub gaussian_executable: Option<String>,
    pub formchk_executable: Option<String>,
    pub cubegen_executable: Option<String>,
    pub orca_executable: Option<String>,
    #[serde(default)]
    pub openqc_executable: Option<String>,
    #[serde(default)]
    pub openqc_backend: Option<String>,
    pub gauss_exedir: Option<String>,
    pub scratch_dir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalculationScheme {
    pub name: String,
    pub route: String,
    pub mem_spec: String,
    pub nproc: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeymapPrefs {
    pub run_calc: String,
    pub calc_setup: String,
    pub builder: String,
    pub job_manager: String,
    pub log_viewer: String,
    pub preferences: String,
    pub atom_list: String,
    pub spectra: String,
}

impl Default for KeymapPrefs {
    fn default() -> Self {
        Self {
            run_calc: "F5".into(),
            calc_setup: "Ctrl+G".into(),
            builder: "Ctrl+B".into(),
            job_manager: "Ctrl+J".into(),
            log_viewer: "Ctrl+L".into(),
            preferences: "Ctrl+D".into(),
            atom_list: "Ctrl+Shift+A".into(),
            spectra: "Ctrl+Shift+J".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppPreferences {
    pub schema_version: u32,
    pub display: DisplayPreferences,
    pub external_engines: ExternalEnginePreferences,
    pub schemes: Vec<CalculationScheme>,
    pub rebond_tolerance_angstrom: f64,
    pub recent_files: Vec<String>,
    pub workspace_layout: WorkspaceLayoutPrefs,
    pub keymap: KeymapPrefs,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            schema_version: 1,
            display: DisplayPreferences::default(),
            external_engines: ExternalEnginePreferences::default(),
            schemes: vec![
                CalculationScheme {
                    name: "B3LYP-D3BJ/6-31G(d) Opt+Freq".into(),
                    route: "#P B3LYP/6-31G(d) EmpiricalDispersion=GD3BJ Opt Freq".into(),
                    mem_spec: "2GB".into(),
                    nproc: 4,
                },
                CalculationScheme {
                    name: "wB97XD/Def2TZVP Single Point".into(),
                    route: "#P wB97XD/Def2TZVP".into(),
                    mem_spec: "4GB".into(),
                    nproc: 4,
                },
            ],
            rebond_tolerance_angstrom: 0.45,
            recent_files: Vec::new(),
            workspace_layout: WorkspaceLayoutPrefs::default(),
            keymap: KeymapPrefs::default(),
        }
    }
}

impl AppPreferences {
    pub fn load_from_file(path: &Path) -> Result<Self, PreferencesError> {
        let text = fs::read_to_string(path)?;
        Ok(toml::from_str(&text)?)
    }

    pub fn save_to_file(&self, path: &Path) -> Result<(), PreferencesError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self)?;
        fs::write(path, text)?;
        Ok(())
    }

    /// Returns a user-writable default TOML path (`~/.config/openmv/preferences.toml` or OS equivalent).
    #[must_use]
    pub fn default_config_path() -> std::path::PathBuf {
        let base = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::env::var_os("HOME")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| std::path::PathBuf::from("."))
                    .join(".config")
            });
        base.join("openmv").join("preferences.toml")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_toml_roundtrip() {
        let prefs = AppPreferences::default();
        let text = toml::to_string_pretty(&prefs).unwrap();
        let decoded: AppPreferences = toml::from_str(&text).unwrap();
        assert_eq!(prefs, decoded);
    }

    #[test]
    fn legacy_toml_without_workspace_layout_loads_defaults() {
        let legacy = r#"
schema_version = 1
rebond_tolerance_angstrom = 0.45
recent_files = []

[display]
default_style = "BallAndStick"
show_hydrogens = true
show_dummy_atoms = true
show_labels = false
background_rgb = [0.09, 0.11, 0.14]
depth_cue_fog = true
perspective = true

[external_engines]
schemes = []
"#;
        let decoded: AppPreferences = toml::from_str(legacy).unwrap();
        assert_eq!(decoded.workspace_layout, WorkspaceLayoutPrefs::default());
    }
}
