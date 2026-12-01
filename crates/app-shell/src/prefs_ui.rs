//! GaussView-style categorized Preferences panel (`Display Format`, `Building & Clean`,
//! `External Engines`, `Calculation Schemes`), persisted to TOML.

use egui::Ui;
use preferences::{AppPreferences, DisplayStyle};

use crate::WorkbenchState;
use crate::calc_setup_ui::draw_calc_setup;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefsCategory {
    DisplayFormat,
    BuildingAndClean,
    ExternalEngines,
    JobDefaults,
}

pub struct PrefsUiState {
    pub category: PrefsCategory,
}

impl Default for PrefsUiState {
    fn default() -> Self {
        Self {
            category: PrefsCategory::DisplayFormat,
        }
    }
}

pub fn draw_preferences_panel(ui: &mut Ui, state: &mut WorkbenchState) {
    ui.heading("GaussView-OSS Preferences");
    ui.columns(2, |cols| {
        cols[0].strong("Categories");
        for (cat, lbl) in [
            (PrefsCategory::DisplayFormat, "Display Format"),
            (PrefsCategory::BuildingAndClean, "Building & Clean"),
            (PrefsCategory::ExternalEngines, "External Engines & Dirs"),
            (PrefsCategory::JobDefaults, "Gaussian Setup & Schemes"),
        ] {
            cols[0].selectable_value(&mut state.prefs_ui.category, cat, lbl);
        }
        cols[0].separator();
        if cols[0].button("Apply Display Prefs to Views").clicked() {
            for vp in state.viewports.values_mut() {
                vp.options.style = state.prefs.display.default_style;
                vp.options.show_hydrogens = state.prefs.display.show_hydrogens;
                vp.options.show_dummy_atoms = state.prefs.display.show_dummy_atoms;
                vp.options.background_rgb = state.prefs.display.background_rgb;
                vp.options.depth_fog = state.prefs.display.depth_cue_fog;
                vp.camera.perspective = state.prefs.display.perspective;
            }
            state.status_message = "Applied display preferences to open views".into();
        }
        if cols[0].button("Save Preferences TOML").clicked() {
            let p = AppPreferences::default_config_path();
            match state.prefs.save_to_file(&p) {
                Ok(()) => state.status_message = format!("Saved preferences to {}", p.display()),
                Err(e) => state.status_message = format!("Preferences save error: {e}"),
            }
        }
        if cols[0].button("Restore Defaults").clicked() {
            state.prefs = AppPreferences::default();
            state.status_message = "Restored default preferences".into();
        }

        match state.prefs_ui.category {
            PrefsCategory::DisplayFormat => {
                let d = &mut state.prefs.display;
                cols[1].strong("Display Format Defaults");
                cols[1].horizontal_wrapped(|ui| {
                    ui.label("Background:");
                    for (lbl, rgb) in [
                        ("Slate Dark", [0.09_f32, 0.11, 0.14]),
                        ("GaussView Periwinkle", [0.47, 0.47, 0.78]),
                        ("Neutral Gray", [0.55, 0.55, 0.55]),
                        ("Publication White", [0.98, 0.98, 0.99]),
                        ("Black", [0.02, 0.02, 0.03]),
                    ] {
                        if ui.small_button(lbl).clicked() {
                            d.background_rgb = rgb;
                            for vp in state.viewports.values_mut() {
                                vp.options.background_rgb = rgb;
                            }
                        }
                    }
                });
                let mut bg = d.background_rgb;
                if cols[1].color_edit_button_rgb(&mut bg).changed() {
                    d.background_rgb = bg;
                    for vp in state.viewports.values_mut() {
                        vp.options.background_rgb = bg;
                    }
                }
                cols[1].checkbox(&mut d.show_hydrogens, "Show Hydrogens");
                cols[1].checkbox(&mut d.show_dummy_atoms, "Show Dummy / Tv Atoms");
                cols[1].checkbox(&mut d.depth_cue_fog, "Use Fog to Improve Depth Perception");
                cols[1].checkbox(&mut d.perspective, "Perspective Projection");
                cols[1].horizontal(|ui| {
                    ui.label("Default Style:");
                    for (st, lbl) in [
                        (DisplayStyle::BallAndStick, "Ball & Stick"),
                        (DisplayStyle::SpaceFill, "CPK"),
                        (DisplayStyle::Tube, "Tube"),
                        (DisplayStyle::Wireframe, "Wireframe"),
                    ] {
                        ui.selectable_value(&mut d.default_style, st, lbl);
                    }
                });
            }
            PrefsCategory::BuildingAndClean => {
                cols[1].strong("Rebond & Clean Controls");
                cols[1].add(
                    egui::Slider::new(&mut state.prefs.rebond_tolerance_angstrom, 0.15..=0.90)
                        .text("Rebond Covalent Tolerance (Å)"),
                );
                cols[1].label("Clean performs fast geometric UFF-style relaxation (non-quantum).");
            }
            PrefsCategory::ExternalEngines => {
                cols[1].strong("External Executables & Directories");
                let cfg = &mut state.prefs.external_engines;
                for (lbl, field, is_dir) in [
                    ("Gaussian (g16/g09):", &mut cfg.gaussian_executable, false),
                    ("formchk:", &mut cfg.formchk_executable, false),
                    ("cubegen:", &mut cfg.cubegen_executable, false),
                    ("ORCA:", &mut cfg.orca_executable, false),
                    ("GAUSS_EXEDIR:", &mut cfg.gauss_exedir, true),
                    ("GAUSS_SCRDIR:", &mut cfg.scratch_dir, true),
                ] {
                    let mut val = field.clone().unwrap_or_default();
                    cols[1].horizontal(|ui| {
                        ui.label(lbl);
                        if ui.add(egui::TextEdit::singleline(&mut val).desired_width(180.0)).changed() {
                            *field = (!val.trim().is_empty()).then_some(val);
                        }
                        if ui.small_button("Browse...").clicked() {
                            let picked = if is_dir {
                                rfd::FileDialog::new().pick_folder()
                            } else {
                                rfd::FileDialog::new().pick_file()
                            };
                            if let Some(p) = picked {
                                *field = Some(p.to_string_lossy().into_owned());
                            }
                        }
                    });
                }
            }
            PrefsCategory::JobDefaults => {
                draw_calc_setup(&mut cols[1], state);
            }
        }
    });
}
