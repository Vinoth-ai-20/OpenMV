//! OpenMV Zed-styled Header Bar (`File`..`Help` menus, live breadcrumb, Command Palette trigger, and Theme pill).

use std::path::PathBuf;

use egui::{CornerRadius, Frame, Margin, RichText, Stroke};
use gaussian_io::{Link0Directives, write_gjf};
use molecular_geometry::{
    SymmetryTolerance, remove_weak_bonds, reorient_principal_axes, symmetrize_molecule,
};
use molecular_visualization::AtomLabelMode;
use molecule_builder::{
    FragmentCategory, invert_atoms, place_centroid_dummy,
};
use preferences::DisplayStyle;
use structure_io::{load_structure_file, write_xyz};

use crate::calc_setup_ui::quick_launch_active_setup;
use crate::command_palette::PaletteMode;
use crate::editors::EditorSubTab;
use crate::help_system::{HelpTopic, with_tip};
use crate::spectra_ui::SpectraSubTab;
use crate::zed_widgets::zed_breadcrumb;
use crate::{DockTab, ToolMode, WorkbenchApp};

pub fn draw_menu_bar(ui: &mut egui::Ui, frame: &eframe::Frame, app: &mut WorkbenchApp) {
    let ctx = ui.ctx().clone();
    let tokens = app.state.theme_tokens.clone();
    let header_frame = Frame::new()
        .fill(tokens.background)
        .stroke(Stroke::new(1.0, tokens.border))
        .inner_margin(Margin::symmetric(8, 3));

    egui::Panel::top("top_menu_bar")
        .frame(header_frame)
        .show(ui, |ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            Frame::new()
                .fill(tokens.border_selected)
                .stroke(Stroke::new(1.0, tokens.border_focused))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(6, 1))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("OpenMV")
                            .small()
                            .strong()
                            .color(tokens.text_accent),
                    );
                });
            ui.add_space(2.0);
            // 1. FILE
            ui.menu_button("File", |ui| {
                if ui.button("New Molecule Group\tCtrl+N").clicked() {
                    ui.close();
                    app.state.new_molecule_group();
                }
                if ui.button("Add Frame to Active Group\tCtrl+A").clicked() {
                    ui.close();
                    app.state.add_frame_to_active_group();
                }
                if ui.button("Open...\tCtrl+O").clicked() {
                    ui.close();
                    app.state.open_file_dialog();
                }
                ui.menu_button("Recent Files", |ui| {
                    let recents = app.state.prefs.recent_files.clone();
                    if recents.is_empty() {
                        ui.label("No recent files");
                    } else {
                        for p in recents {
                            if ui.button(&p).clicked() {
                                ui.close();
                                app.state.open_path(&PathBuf::from(p));
                            }
                        }
                    }
                });
                ui.menu_button("Related Files", |ui| {
                    let related = app.state.find_related_files();
                    if related.is_empty() {
                        ui.label("No matching stem files found in folder");
                    } else {
                        for p in related {
                            let lbl = p.file_name().and_then(|s| s.to_str()).unwrap_or("File");
                            if ui.button(lbl).clicked() {
                                ui.close();
                                app.state.open_path(&p);
                            }
                        }
                    }
                });
                if ui.add_enabled(app.state.last_opened_path.is_some(), egui::Button::new("Refresh")).clicked() {
                    ui.close();
                    if let Some(p) = app.state.last_opened_path.clone() {
                        app.state.open_path(&p);
                    }
                }
                ui.separator();
                if ui.button("Save Gaussian Input (.gjf)...\tCtrl+S").clicked() {
                    ui.close();
                    app.state.save_gjf_dialog();
                }
                if ui.button("Save XYZ (.xyz)...").clicked() {
                    ui.close();
                    if let Some(mol) = app.state.active_molecule()
                        && let Some(path) = rfd::FileDialog::new().set_file_name("structure.xyz").save_file()
                    {
                        match std::fs::write(&path, write_xyz(mol)) {
                            Ok(()) => app.state.status_message = format!("Saved {}", path.display()),
                            Err(e) => app.state.status_message = format!("Save failed: {e}"),
                        }
                    }
                }
                if ui.button("Save Project (.gvos)...").clicked() {
                    ui.close();
                    if let Some(path) = rfd::FileDialog::new().set_file_name("workspace.gvos").save_file() {
                        match app.state.project.save_to_file(&path) {
                            Ok(()) => app.state.status_message = format!("Saved project {}", path.display()),
                            Err(e) => app.state.status_message = format!("Project save failed: {e}"),
                        }
                    }
                }
                if ui.button("Convert Files (.xyz / .gjf / .pdb)...").clicked() {
                    ui.close();
                    if let Some(src) = rfd::FileDialog::new().pick_file()
                        && let Ok(grp) = load_structure_file(&src)
                        && let Some(mol) = grp.active()
                        && let Some(dst) = rfd::FileDialog::new().set_file_name("converted.gjf").save_file()
                    {
                        let out = if dst.extension().and_then(|s| s.to_str()) == Some("xyz") {
                            write_xyz(mol)
                        } else {
                            write_gjf(&Link0Directives::default(), &app.state.route_draft, mol, "")
                        };
                        if std::fs::write(&dst, out).is_ok() {
                            app.state.status_message = format!("Converted {} -> {}", src.display(), dst.display());
                        }
                    }
                }
                ui.separator();
                ui.checkbox(&mut app.state.export_transparent, "Transparent PNG Background");
                let r_img = ui.button("Save Image (2560x1440 PNG)...\tCtrl+I");
                with_tip(&r_img, ui, HelpTopic::ImageExport, &mut app.state.help_ui);
                if r_img.clicked() {
                    ui.close();
                    app.state.export_width = 2560;
                    app.state.export_height = 1440;
                    app.export_png_with_frame(frame);
                }
                if ui.button("Save 4K PNG (3840x2160)...").clicked() {
                    ui.close();
                    app.state.export_width = 3840;
                    app.state.export_height = 2160;
                    app.export_png_with_frame(frame);
                }
                ui.separator();
                if ui.button("Preferences...\tCtrl+D").clicked() {
                    ui.close();
                    app.focus_or_open_tab(DockTab::Preferences);
                }
                if ui.button("Exit").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });

            // 2. EDIT
            ui.menu_button("Edit", |ui| {
                let can_undo = app.state.history.can_undo();
                let undo_text = format!("Undo {}\tCtrl+Z", app.state.history.undo_label().unwrap_or(""));
                if ui.add_enabled(can_undo, egui::Button::new(undo_text)).clicked() {
                    ui.close();
                    app.state.undo_active();
                }
                let can_redo = app.state.history.can_redo();
                let redo_text = format!("Redo {}\tCtrl+Y", app.state.history.redo_label().unwrap_or(""));
                if ui.add_enabled(can_redo, egui::Button::new(redo_text)).clicked() {
                    ui.close();
                    app.state.redo_active();
                }
                ui.separator();
                let r_cut = ui.button("Cut\tCtrl+X");
                with_tip(&r_cut, ui, HelpTopic::ClipboardAndGroups, &mut app.state.help_ui);
                if r_cut.clicked() {
                    ui.close();
                    app.state.copy_selection_to_clipboard(true);
                }
                let r_copy = ui.button("Copy\tCtrl+C");
                with_tip(&r_copy, ui, HelpTopic::ClipboardAndGroups, &mut app.state.help_ui);
                if r_copy.clicked() {
                    ui.close();
                    app.state.copy_selection_to_clipboard(false);
                }
                ui.menu_button("Paste", |ui| {
                    let has_clip = app.state.clipboard.is_some();
                    if ui.add_enabled(has_clip, egui::Button::new("Add to Molecule Group\tCtrl+V")).clicked() {
                        ui.close();
                        app.state.paste_as_new_group();
                    }
                    if ui.add_enabled(has_clip, egui::Button::new("Replace Molecule")).clicked() {
                        ui.close();
                        app.state.paste_replace_active();
                    }
                    if ui.add_enabled(has_clip, egui::Button::new("Append Molecule\tCtrl+Shift+V")).clicked() {
                        ui.close();
                        app.state.paste_append_to_active();
                    }
                });
                if ui.button("Delete Selected\tDel").clicked() {
                    ui.close();
                    app.state.delete_selected_atoms();
                }
                ui.separator();
                if ui.button("Standardize Z-Matrix").clicked() {
                    ui.close();
                    app.state.editor_ui.active_subtab = EditorSubTab::ZMatrix;
                    app.focus_or_open_tab(DockTab::StructureEditors);
                }
                let r_sym = ui.button("Symmetrize");
                with_tip(&r_sym, ui, HelpTopic::ReorientAndSymmetrize, &mut app.state.help_ui);
                if r_sym.clicked() {
                    ui.close();
                    if let Some(mut next) = app.state.active_molecule().cloned() {
                        let pg = symmetrize_molecule(&mut next, SymmetryTolerance::Loose);
                        app.state.apply_molecule_edit(&format!("Symmetrize ({})", pg.symbol), next);
                    }
                }
                let r_reo = ui.button("Reorient Principal Axes");
                with_tip(&r_reo, ui, HelpTopic::ReorientAndSymmetrize, &mut app.state.help_ui);
                if r_reo.clicked() {
                    ui.close();
                    if let Some(mut next) = app.state.active_molecule().cloned() {
                        reorient_principal_axes(&mut next);
                        app.state.apply_molecule_edit("Reorient Principal Axes", next);
                    }
                }
                let r_reb = ui.button("Rebond");
                with_tip(&r_reb, ui, HelpTopic::RebondAndWeakBonds, &mut app.state.help_ui);
                if r_reb.clicked() {
                    ui.close();
                    app.state.rebond_active();
                }
                if ui.button("Remove Weak Bonds").clicked() {
                    ui.close();
                    if let Some(mut next) = app.state.active_molecule().cloned() {
                        let removed = remove_weak_bonds(&mut next, 1.25);
                        app.state.apply_molecule_edit(&format!("Remove Weak Bonds ({removed})"), next);
                    }
                }
                let r_cln = ui.button("Clean Geometry");
                with_tip(&r_cln, ui, HelpTopic::CleanStructure, &mut app.state.help_ui);
                if r_cln.clicked() {
                    ui.close();
                    app.state.clean_active();
                }
                if ui.button("Mirror Invert").clicked() {
                    ui.close();
                    if let Some(mut next) = app.state.active_molecule().cloned() {
                        for a in &mut next.atoms {
                            a.position = [-a.position[0], -a.position[1], -a.position[2]];
                        }
                        app.state.apply_molecule_edit("Mirror Invert Molecule", next);
                    }
                }
            });

            // 3. TOOLS
            ui.menu_button("Tools", |ui| {
                for (lbl, sub, topic) in [
                    ("Atom List...", EditorSubTab::AtomList, HelpTopic::AtomListEditor),
                    ("Redundant Coordinates...", EditorSubTab::RedundantCoords, HelpTopic::RedundantCoordsEditor),
                    ("Connection (QST2/QST3)...", EditorSubTab::Connection, HelpTopic::ConnectionQstEditor),
                    ("Atom Selection & Residues...", EditorSubTab::Selection, HelpTopic::SelectionFilters),
                    ("Point Group...", EditorSubTab::Symmetry, HelpTopic::ReorientAndSymmetrize),
                    ("PBC / Crystal...", EditorSubTab::CrystalPbc, HelpTopic::CrystalPbcEditor),
                ] {
                    let r = ui.button(lbl);
                    with_tip(&r, ui, topic, &mut app.state.help_ui);
                    if r.clicked() {
                        ui.close();
                        app.state.editor_ui.active_subtab = sub;
                        app.focus_or_open_tab(DockTab::StructureEditors);
                    }
                }
                ui.separator();
                let r_mo = ui.button("MOs (Orbital Editor)...");
                with_tip(&r_mo, ui, HelpTopic::MoEditor, &mut app.state.help_ui);
                if r_mo.clicked() {
                    ui.close();
                    app.focus_or_open_tab(DockTab::MoEditor);
                }
            });

            // 4. BUILDER
            ui.menu_button("Builder", |ui| {
                for (lbl, cat) in [
                    ("Element Fragment...", FragmentCategory::ElementHybrid),
                    ("Ring Fragment...", FragmentCategory::Ring),
                    ("R-Group Fragment...", FragmentCategory::RGroup),
                    ("Biological Fragment...", FragmentCategory::Biological),
                    ("Custom Fragment...", FragmentCategory::Custom),
                ] {
                    let r = ui.button(lbl);
                    with_tip(&r, ui, HelpTopic::BuilderFragments, &mut app.state.help_ui);
                    if r.clicked() {
                        ui.close();
                        app.state.active_category = cat;
                        app.state.tool_mode = ToolMode::BuildFragment;
                        app.focus_or_open_tab(DockTab::BuilderPalette);
                    }
                }
                if ui.button("Capture Selection as Custom Fragment").clicked() {
                    ui.close();
                    app.state.capture_custom_fragment();
                }
                if ui.button("Place Fragment at Centroid of Selected Atoms").clicked() {
                    ui.close();
                    if let Some(mut next) = app.state.active_molecule().cloned() {
                        let sel: Vec<usize> = next.selection.atoms.iter().copied().collect();
                        place_centroid_dummy(&mut next, &sel);
                        app.state.apply_molecule_edit("Place Centroid Dummy", next);
                    }
                }
                ui.separator();
                if ui.button("Inquire...").clicked() {
                    ui.close();
                    app.state.tool_mode = ToolMode::Inquire;
                }
                if ui.button("Add Valence").clicked() {
                    ui.close();
                    app.state.add_valence_active();
                }
                if ui.button("Delete Atom(s)").clicked() {
                    ui.close();
                    app.state.delete_selected_atoms();
                }
                if ui.button("Invert Atom").clicked() {
                    ui.close();
                    if let Some(mut next) = app.state.active_molecule().cloned() {
                        let sel: Vec<usize> = next.selection.atoms.iter().copied().collect();
                        invert_atoms(&mut next, &sel);
                        app.state.apply_molecule_edit("Invert Atom", next);
                    }
                }
                ui.separator();
                if ui.button("Select Atoms by Clicking").clicked() {
                    ui.close();
                    app.state.tool_mode = ToolMode::SelectClick;
                }
                if ui.button("Select Atoms by Rubberband").clicked() {
                    ui.close();
                    app.state.tool_mode = ToolMode::SelectRubberband;
                }
                if ui.button("Select Atoms by Brush").clicked() {
                    ui.close();
                    app.state.tool_mode = ToolMode::SelectBrush;
                }
                if ui.button("Deselect All Atoms").clicked() {
                    ui.close();
                    if let Some(mol) = app.state.active_molecule_mut() {
                        mol.selection.clear();
                    }
                }
                if ui.button("Select All Atoms").clicked() {
                    ui.close();
                    if let Some(mol) = app.state.active_molecule_mut() {
                        mol.selection = (0..mol.atoms.len()).collect();
                    }
                }
            });

            // 5. VIEW
            ui.menu_button("View", |ui| {
                if ui.button("Add View").clicked() {
                    ui.close();
                    app.spawn_new_viewport();
                }
                if ui.button("Center / Fit All Views").clicked() {
                    ui.close();
                    app.state.fit_all_cameras();
                }
                if ui.button("Newman Projection (2 Selected Atoms)").clicked() {
                    ui.close();
                    app.state.align_newman_projection();
                }
                ui.separator();
                ui.checkbox(&mut app.state.show_builder_preview, "Builder Fragment Mini-Preview");
                let pid = app.state.primary_viewport_id;
                if let Some(vp) = app.state.viewports.get_mut(&pid) {
                    ui.checkbox(&mut vp.options.show_hydrogens, "Hydrogens");
                    ui.checkbox(&mut vp.options.show_dummy_atoms, "Dummies / Tv");
                    ui.checkbox(&mut vp.options.show_bond_lengths, "Bond Lengths");
                    ui.checkbox(&mut vp.linked, "Synchronize Cameras");
                    let show_labels = vp.options.label_mode != AtomLabelMode::None;
                    let mut lbl_toggle = show_labels;
                    if ui.checkbox(&mut lbl_toggle, "Labels (Index)").changed() {
                        vp.options.label_mode = if lbl_toggle {
                            AtomLabelMode::Index
                        } else {
                            AtomLabelMode::None
                        };
                    }
                    let mut sym_toggle = vp.options.label_mode == AtomLabelMode::Symbol;
                    if ui.checkbox(&mut sym_toggle, "Symbols").changed() {
                        vp.options.label_mode = if sym_toggle {
                            AtomLabelMode::Symbol
                        } else {
                            AtomLabelMode::None
                        };
                    }
                }
                ui.checkbox(&mut app.state.show_stereochemistry, "Stereochemistry (R/S)");
                ui.separator();
                if ui.button("Display Format...\tCtrl+D").clicked() {
                    ui.close();
                    app.focus_or_open_tab(DockTab::Preferences);
                }
            });

            // 6. CALCULATE
            ui.menu_button("Calculate", |ui| {
                let r_cs = ui.button("Gaussian / ORCA Calculation Setup...\tCtrl+G");
                with_tip(&r_cs, ui, HelpTopic::GaussianSetup, &mut app.state.help_ui);
                if r_cs.clicked() {
                    ui.close();
                    app.focus_or_open_tab(DockTab::CalcSetup);
                }
                let r_ql = ui.button("Quick Launch Active Setup");
                with_tip(&r_ql, ui, HelpTopic::QuickLaunch, &mut app.state.help_ui);
                if r_ql.clicked() {
                    ui.close();
                    quick_launch_active_setup(&mut app.state);
                }
                ui.menu_button("Calculation Schemes", |ui| {
                    let schemes = app.state.prefs.schemes.clone();
                    for sc in schemes {
                        if ui.button(&sc.name).clicked() {
                            ui.close();
                            let mut parsed = gaussian_io::GaussianJobSpec::from_route_hint(&sc.route);
                            parsed.link0.mem = Some(sc.mem_spec);
                            parsed.link0.nprocshared = Some(sc.nproc);
                            app.state.calc_setup_ui.spec = parsed;
                            app.state.status_message = format!("Selected scheme: {}", sc.name);
                        }
                    }
                });
                ui.separator();
                let r_cj = ui.button("Current Jobs...\tCtrl+J");
                with_tip(&r_cj, ui, HelpTopic::CurrentJobsAndPrefs, &mut app.state.help_ui);
                if r_cj.clicked() {
                    ui.close();
                    app.focus_or_open_tab(DockTab::CurrentJobs);
                }
            });

            // 7. RESULTS
            ui.menu_button("Results", |ui| {
                if ui.button("Summary & Inspector...").clicked() {
                    ui.close();
                    app.focus_or_open_tab(DockTab::InspectorAndGjf);
                }
                if ui.button("Charge Distribution...").clicked() {
                    ui.close();
                    let pid = app.state.primary_viewport_id;
                    if let Some(vp) = app.state.viewports.get_mut(&pid) {
                        vp.options.color_scheme =
                            molecular_visualization::ColorScheme::PartialCharge(
                                molecule_model::ChargeModel::Mulliken,
                            );
                    }
                }
                if ui.button("Surfaces / Contours...").clicked() {
                    ui.close();
                    app.focus_or_open_tab(DockTab::SurfacesAndContours);
                }
                ui.separator();
                for (lbl, sub) in [
                    ("Vibrations / IR / Raman...", SpectraSubTab::IrRaman),
                    ("NMR...", SpectraSubTab::Nmr),
                    ("UV-Vis...", SpectraSubTab::UvVis),
                    ("Optimization / Energy Plot...", SpectraSubTab::ScfOpt),
                    ("Mixture Editor (Boltzmann)...", SpectraSubTab::Mixture),
                    ("Isotopologues (Hessian)...", SpectraSubTab::Isotopologues),
                    ("3D Scan / Waterfall Graph...", SpectraSubTab::Graph3D),
                ] {
                    if ui.button(lbl).clicked() {
                        ui.close();
                        app.state.spectra_ui.subtab = sub;
                        app.focus_or_open_tab(DockTab::ResultsAndSpectra);
                    }
                }
                ui.separator();
                if ui.button("Molecule Group Table...").clicked() {
                    ui.close();
                    app.focus_or_open_tab(DockTab::MoleculeGroupTable);
                }
                if ui.button("3D Results Visualizer (Standalone)...").clicked() {
                    ui.close();
                    app.focus_or_open_tab(DockTab::Graph3D);
                }
                if ui.button("View / Edit File...").clicked() {
                    ui.close();
                    app.focus_or_open_tab(DockTab::ViewFile);
                }
            });

            // 8. WINDOWS
            ui.menu_button("Windows", |ui| {
                ui.menu_button("Show Molecule Groups", |ui| {
                    if ui.button("All Groups (Focus Builder)").clicked() {
                        ui.close();
                        app.focus_or_open_tab(DockTab::BuilderPalette);
                    }
                    if ui.button("Group Table...").clicked() {
                        ui.close();
                        app.focus_or_open_tab(DockTab::MoleculeGroupTable);
                    }
                    ui.separator();
                    for i in 0..app.state.project.groups.len() {
                        let name = &app.state.project.groups[i].name;
                        let active = i == app.state.project.active_group_index;
                        if ui.selectable_label(active, format!("G{}: {name}", i + 1)).clicked() {
                            ui.close();
                            app.state.project.active_group_index = i;
                            app.state.fit_all_cameras();
                        }
                    }
                });
                ui.separator();
                if ui.button("Restore Default Workspace Style").clicked() {
                    ui.close();
                    for vp in app.state.viewports.values_mut() {
                        vp.options.style = DisplayStyle::BallAndStick;
                    }
                }
                if ui.button("Close Active View\tCtrl+F4").clicked() {
                    ui.close();
                    app.close_active_viewport();
                }
                if ui.button("Close Extra Views").clicked() {
                    ui.close();
                    app.close_extra_viewports();
                }
                ui.separator();
                if ui.button("Previous\tPgUp").clicked() {
                    ui.close();
                    app.cycle_viewport(false);
                }
                if ui.button("Next\tPgDown").clicked() {
                    ui.close();
                    app.cycle_viewport(true);
                }
                if ui.button("Add New 3D View").clicked() {
                    ui.close();
                    app.spawn_new_viewport();
                }
                if ui.button("Tile Viewports\tCtrl+T").clicked() {
                    ui.close();
                    app.tile_viewports();
                }
                ui.separator();
                let mut vp_ids: Vec<usize> = app.state.viewports.keys().copied().collect();
                vp_ids.sort_unstable();
                let g_idx = app.state.project.active_group_index + 1;
                let title = app
                    .state
                    .active_molecule()
                    .map(|m| m.title.clone())
                    .unwrap_or_else(|| "Molecule".to_string());
                for id in vp_ids {
                    let selected = id == app.state.primary_viewport_id;
                    if ui
                        .selectable_label(selected, format!("G{g_idx}:M1:V{id} - {title}"))
                        .clicked()
                    {
                        ui.close();
                        app.state.primary_viewport_id = id;
                        app.focus_or_open_tab(DockTab::Viewport3D(id));
                    }
                }
            });

            // 9. HELP
            ui.menu_button("Help", |ui| {
                if ui.button("OpenMV Help...\tF1").clicked() {
                    ui.close();
                    app.state.help_ui.active_topic = HelpTopic::MouseNavigation;
                    app.focus_or_open_tab(DockTab::HelpTutorial);
                }
                if ui.button("Menus and Icons").clicked() {
                    ui.close();
                    app.state.help_ui.active_topic = HelpTopic::BuilderFragments;
                    app.focus_or_open_tab(DockTab::HelpTutorial);
                }
                if ui.button("How Do I...?").clicked() {
                    ui.close();
                    app.state.help_ui.active_topic = HelpTopic::MouseNavigation;
                    app.focus_or_open_tab(DockTab::HelpTutorial);
                }
                if ui.button("Tutorials").clicked() {
                    ui.close();
                    app.state.help_ui.active_topic = HelpTopic::GaussianSetup;
                    app.focus_or_open_tab(DockTab::HelpTutorial);
                }
                ui.separator();
                if ui.button("External Engine Help (OpenQC / Gaussian / ORCA)...").clicked() {
                    ui.close();
                    app.state.help_ui.active_topic = HelpTopic::GaussianSetup;
                    app.focus_or_open_tab(DockTab::HelpTutorial);
                }
                ui.separator();
                if ui.button("OpenMV Tips...").clicked() {
                    ui.close();
                    app.state.help_ui.active_topic = HelpTopic::MouseNavigation;
                    app.focus_or_open_tab(DockTab::HelpTutorial);
                }
                if ui.button("About OpenMV...").clicked() {
                    ui.close();
                    app.state.status_message =
                        "OpenMV (MIT) — Open-Source Molecular Workbench & External QC Visualizer".into();
                }
            });

            ui.separator();

            // Live Zed Breadcrumb Trail: Group > Frame > Selection / File
            let g_idx = app.state.project.active_group_index + 1;
            let g_name = app
                .state
                .active_group()
                .map(|g| g.name.clone())
                .unwrap_or_else(|| "Group".into());
            let m_idx = app
                .state
                .active_group()
                .map(|g| g.active_frame + 1)
                .unwrap_or(1);
            let sel_seg = app
                .state
                .active_molecule()
                .map(|mol| match mol.selection.atoms.len() {
                    0 => format!("{} atoms", mol.atoms.len()),
                    1 => {
                        let a = *mol.selection.atoms.iter().next().unwrap();
                        format!("{}{}", mol.atoms[a].kind.symbol(), a + 1)
                    }
                    n => format!("{n} sel"),
                })
                .unwrap_or_default();
            let g_seg = format!("G{g_idx}: {g_name}");
            let m_seg = format!("M{m_idx}");
            let mut segs: Vec<(&str, bool)> = vec![(&g_seg, false), (&m_seg, false)];
            if !sel_seg.is_empty() {
                segs.push((&sel_seg, true));
            }
            zed_breadcrumb(ui, &tokens, &segs);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let theme_lbl = if tokens.dark_mode {
                    "One Dark"
                } else {
                    "One Light"
                };
                let r_theme = ui.add(
                    egui::Button::new(RichText::new(theme_lbl).small().color(tokens.text_accent))
                        .fill(tokens.element_bg)
                        .stroke(Stroke::new(1.0, tokens.border_variant))
                        .corner_radius(CornerRadius::same(4)),
                );
                with_tip(&r_theme, ui, HelpTopic::ViewOptions, &mut app.state.help_ui);
                if r_theme.clicked() {
                    app.state.toggle_theme();
                }

                let r_pal = ui.add(
                    egui::Button::new(
                        RichText::new("Palette  Ctrl+Shift+P")
                            .small()
                            .color(tokens.text),
                    )
                    .fill(tokens.element_bg)
                    .stroke(Stroke::new(1.0, tokens.border_variant))
                    .corner_radius(CornerRadius::same(4)),
                );
                if r_pal.clicked() {
                    app.state.palette_ui.open_mode(PaletteMode::Commands);
                }

                let r_go = ui.add(
                    egui::Button::new(
                        RichText::new("Go  Ctrl+P")
                            .small()
                            .color(tokens.text_muted),
                    )
                    .fill(tokens.element_bg)
                    .stroke(Stroke::new(1.0, tokens.border_variant))
                    .corner_radius(CornerRadius::same(4)),
                );
                if r_go.clicked() {
                    app.state.palette_ui.open_mode(PaletteMode::QuickSwitch);
                }
            });
        });
    });
}
