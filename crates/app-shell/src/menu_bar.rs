//! OpenQB Zed-styled Header Bar (`File`..`Help` menus, live breadcrumb, Command Palette trigger, and Theme pill).

use std::path::PathBuf;

use egui::{CornerRadius, Frame, Margin, RichText, Stroke};
use gaussian_io::{Link0Directives, write_gjf};
use molecular_geometry::{
    SymmetryTolerance, remove_weak_bonds, reorient_principal_axes, symmetrize_molecule,
};
use molecular_visualization::AtomLabelMode;
use molecule_builder::{FragmentCategory, invert_atoms, place_centroid_dummy};
use preferences::DisplayStyle;
use structure_io::{load_structure_file, write_xyz};

use crate::calc_setup_ui::{quick_launch_active_setup, submit_calc_setup};
use crate::command_palette::PaletteMode;
use crate::editors::EditorSubTab;
use crate::help_system::{HelpTopic, with_tip};
use crate::icons::{Icon, icon_button, paint_icon, zed_icon_pill};
use crate::spectra_ui::SpectraSubTab;
use crate::zed_widgets::zed_breadcrumb;
use crate::{AnimationExportFormat, DockTab, ToolMode, WorkbenchFrameCtx};

pub fn draw_menu_bar(ui: &mut egui::Ui, frame: &eframe::Frame, app: &mut WorkbenchFrameCtx<'_>) {
    let ctx = ui.ctx().clone();
    let tokens = app.state.theme_tokens.clone();
    let tint = tokens.text;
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
                        ui.horizontal(|ui| {
                            let (r, _) = ui
                                .allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                            paint_icon(ui.painter(), r, Icon::PeriodicTable, tokens.text_accent);
                            ui.label(
                                RichText::new("OpenQB")
                                    .small()
                                    .strong()
                                    .color(tokens.text_accent),
                            );
                        });
                    });
                ui.add_space(2.0);
                // 1. FILE
                ui.menu_button("File", |ui| {
                    if icon_button(ui, Icon::FileNew, "New Molecule Group\tCtrl+N", tint).clicked()
                    {
                        ui.close();
                        app.state.new_molecule_group();
                    }
                    if icon_button(ui, Icon::AddH, "Add Frame to Active Group\tCtrl+A", tint)
                        .clicked()
                    {
                        ui.close();
                        app.state.add_frame_to_active_group();
                    }
                    if icon_button(ui, Icon::FileOpen, "Open...\tCtrl+O", tint).clicked() {
                        ui.close();
                        app.state.open_file_dialog();
                    }
                    ui.menu_button("Recent Files", |ui| {
                        let recents = app.state.prefs.recent_files.clone();
                        if recents.is_empty() {
                            ui.label("No recent files");
                        } else {
                            for p in recents {
                                if icon_button(ui, Icon::LogFile, &p, tint).clicked() {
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
                                if icon_button(ui, Icon::LogFile, lbl, tint).clicked() {
                                    ui.close();
                                    app.state.open_path(&p);
                                }
                            }
                        }
                    });
                    let refresh_ok = app.state.last_opened_path.is_some();
                    if ui
                        .add_enabled_ui(refresh_ok, |ui| {
                            icon_button(ui, Icon::Rebond, "Refresh", tint)
                        })
                        .inner
                        .clicked()
                    {
                        ui.close();
                        if let Some(p) = app.state.last_opened_path.clone() {
                            app.state.open_path(&p);
                        }
                    }
                    ui.separator();
                    if icon_button(
                        ui,
                        Icon::FileSave,
                        "Save Gaussian Input (.gjf)...\tCtrl+S",
                        tint,
                    )
                    .clicked()
                    {
                        ui.close();
                        app.state.save_gjf_dialog();
                    }
                    if icon_button(ui, Icon::FileSave, "Save XYZ (.xyz)...", tint).clicked() {
                        ui.close();
                        if let Some(mol) = app.state.active_molecule()
                            && let Some(path) = rfd::FileDialog::new()
                                .set_file_name("structure.xyz")
                                .save_file()
                        {
                            match std::fs::write(&path, write_xyz(mol)) {
                                Ok(()) => {
                                    app.state.status_message = format!("Saved {}", path.display())
                                }
                                Err(e) => app.state.status_message = format!("Save failed: {e}"),
                            }
                        }
                    }
                    if icon_button(ui, Icon::FileSave, "Save Project (.oqb)...", tint).clicked() {
                        ui.close();
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name("workspace.oqb")
                            .save_file()
                        {
                            match app.state.project.save_to_file(&path) {
                                Ok(()) => {
                                    app.state.status_message =
                                        format!("Saved project {}", path.display())
                                }
                                Err(e) => {
                                    app.state.status_message = format!("Project save failed: {e}")
                                }
                            }
                        }
                    }
                    if icon_button(
                        ui,
                        Icon::FileOpen,
                        "Convert Files (.xyz / .gjf / .pdb)...",
                        tint,
                    )
                    .clicked()
                    {
                        ui.close();
                        if let Some(src) = rfd::FileDialog::new().pick_file()
                            && let Ok(grp) = load_structure_file(&src)
                            && let Some(mol) = grp.active()
                            && let Some(dst) = rfd::FileDialog::new()
                                .set_file_name("converted.gjf")
                                .save_file()
                        {
                            let out = if dst.extension().and_then(|s| s.to_str()) == Some("xyz") {
                                write_xyz(mol)
                            } else {
                                write_gjf(
                                    &Link0Directives::default(),
                                    &app.state.route_draft,
                                    mol,
                                    "",
                                )
                            };
                            if std::fs::write(&dst, out).is_ok() {
                                app.state.status_message =
                                    format!("Converted {} -> {}", src.display(), dst.display());
                            }
                        }
                    }
                    ui.separator();
                    ui.checkbox(
                        &mut app.state.export_transparent,
                        "Transparent PNG Background",
                    );
                    let r_img = icon_button(
                        ui,
                        Icon::ImageExport,
                        "Save Image (2560x1440 PNG)...\tCtrl+I",
                        tint,
                    );
                    with_tip(&r_img, ui, HelpTopic::ImageExport, &mut app.state.help_ui);
                    if r_img.clicked() {
                        ui.close();
                        app.state.export_width = 2560;
                        app.state.export_height = 1440;
                        app.export_png_with_frame(frame);
                    }
                    if icon_button(
                        ui,
                        Icon::ImageExport,
                        "Save Image (2560x1440 TIFF)...",
                        tint,
                    )
                    .clicked()
                    {
                        ui.close();
                        app.state.export_width = 2560;
                        app.state.export_height = 1440;
                        app.export_tiff_with_frame(frame);
                    }
                    if icon_button(ui, Icon::ImageExport, "Export Animation (GIF)...", tint)
                        .clicked()
                    {
                        ui.close();
                        app.export_animation_with_frame(frame, AnimationExportFormat::AnimatedGif);
                    }
                    if icon_button(ui, Icon::ImageExport, "Export PNG Frame Sequence...", tint)
                        .clicked()
                    {
                        ui.close();
                        app.export_animation_with_frame(frame, AnimationExportFormat::PngSequence);
                    }
                    if icon_button(
                        ui,
                        Icon::ImageExport,
                        "Export Video MP4 (via ffmpeg)...",
                        tint,
                    )
                    .clicked()
                    {
                        ui.close();
                        app.export_animation_with_frame(frame, AnimationExportFormat::Mp4Ffmpeg);
                    }
                    if icon_button(ui, Icon::ImageExport, "Save 4K PNG (3840x2160)...", tint)
                        .clicked()
                    {
                        ui.close();
                        app.state.export_width = 3840;
                        app.state.export_height = 2160;
                        app.export_png_with_frame(frame);
                    }
                    ui.separator();
                    if icon_button(ui, Icon::Preferences, "Preferences...\tCtrl+D", tint).clicked()
                    {
                        ui.close();
                        app.focus_or_open_tab(DockTab::Preferences);
                    }
                    if icon_button(ui, Icon::Delete, "Exit", tint).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });

                // 2. EDIT
                ui.menu_button("Edit", |ui| {
                    let can_undo = app.state.history.can_undo();
                    let undo_text = format!(
                        "Undo {}\tCtrl+Z",
                        app.state.history.undo_label().unwrap_or("")
                    );
                    if ui
                        .add_enabled_ui(can_undo, |ui| {
                            icon_button(ui, Icon::Undo, &undo_text, tint)
                        })
                        .inner
                        .clicked()
                    {
                        ui.close();
                        app.state.undo_active();
                    }
                    let can_redo = app.state.history.can_redo();
                    let redo_text = format!(
                        "Redo {}\tCtrl+Y",
                        app.state.history.redo_label().unwrap_or("")
                    );
                    if ui
                        .add_enabled_ui(can_redo, |ui| {
                            icon_button(ui, Icon::Redo, &redo_text, tint)
                        })
                        .inner
                        .clicked()
                    {
                        ui.close();
                        app.state.redo_active();
                    }
                    ui.separator();
                    let r_cut = icon_button(ui, Icon::Cut, "Cut\tCtrl+X", tint);
                    with_tip(
                        &r_cut,
                        ui,
                        HelpTopic::ClipboardAndGroups,
                        &mut app.state.help_ui,
                    );
                    if r_cut.clicked() {
                        ui.close();
                        app.state.copy_selection_to_clipboard(true);
                    }
                    let r_copy = icon_button(ui, Icon::Copy, "Copy\tCtrl+C", tint);
                    with_tip(
                        &r_copy,
                        ui,
                        HelpTopic::ClipboardAndGroups,
                        &mut app.state.help_ui,
                    );
                    if r_copy.clicked() {
                        ui.close();
                        app.state.copy_selection_to_clipboard(false);
                    }
                    ui.menu_button("Paste", |ui| {
                        let has_clip = app.state.clipboard.is_some();
                        if ui
                            .add_enabled_ui(has_clip, |ui| {
                                icon_button(ui, Icon::Paste, "Add to Molecule Group\tCtrl+V", tint)
                            })
                            .inner
                            .clicked()
                        {
                            ui.close();
                            app.state.paste_as_new_group();
                        }
                        if ui
                            .add_enabled_ui(has_clip, |ui| {
                                icon_button(ui, Icon::Paste, "Replace Molecule", tint)
                            })
                            .inner
                            .clicked()
                        {
                            ui.close();
                            app.state.paste_replace_active();
                        }
                        if ui
                            .add_enabled_ui(has_clip, |ui| {
                                icon_button(ui, Icon::Paste, "Append Molecule\tCtrl+Shift+V", tint)
                            })
                            .inner
                            .clicked()
                        {
                            ui.close();
                            app.state.paste_append_to_active();
                        }
                    });
                    if icon_button(ui, Icon::Delete, "Delete Selected\tDel", tint).clicked() {
                        ui.close();
                        app.state.delete_selected_atoms();
                    }
                    ui.separator();
                    if icon_button(
                        ui,
                        Icon::AtomList,
                        "Atom List Editor...\tCtrl+Shift+A",
                        tint,
                    )
                    .clicked()
                    {
                        ui.close();
                        app.focus_or_open_tab(DockTab::AtomListEditor);
                    }
                    if icon_button(ui, Icon::BuildAtom, "Standardize Z-Matrix", tint).clicked() {
                        ui.close();
                        app.state.editor_ui.active_subtab = EditorSubTab::ZMatrix;
                        app.focus_or_open_tab(DockTab::StructureEditors);
                    }
                    let r_sym = icon_button(ui, Icon::Symmetrize, "Symmetrize", tint);
                    with_tip(
                        &r_sym,
                        ui,
                        HelpTopic::ReorientAndSymmetrize,
                        &mut app.state.help_ui,
                    );
                    if r_sym.clicked() {
                        ui.close();
                        if let Some(mut next) = app.state.active_molecule().cloned() {
                            let pg = symmetrize_molecule(&mut next, SymmetryTolerance::Loose);
                            app.state
                                .apply_molecule_edit(&format!("Symmetrize ({})", pg.symbol), next);
                        }
                    }
                    let r_reo = icon_button(ui, Icon::Orbit, "Reorient Principal Axes", tint);
                    with_tip(
                        &r_reo,
                        ui,
                        HelpTopic::ReorientAndSymmetrize,
                        &mut app.state.help_ui,
                    );
                    if r_reo.clicked() {
                        ui.close();
                        if let Some(mut next) = app.state.active_molecule().cloned() {
                            reorient_principal_axes(&mut next);
                            app.state
                                .apply_molecule_edit("Reorient Principal Axes", next);
                        }
                    }
                    let r_reb = icon_button(ui, Icon::Rebond, "Rebond", tint);
                    with_tip(
                        &r_reb,
                        ui,
                        HelpTopic::RebondAndWeakBonds,
                        &mut app.state.help_ui,
                    );
                    if r_reb.clicked() {
                        ui.close();
                        app.state.rebond_active();
                    }
                    if icon_button(ui, Icon::Delete, "Remove Weak Bonds", tint).clicked() {
                        ui.close();
                        if let Some(mut next) = app.state.active_molecule().cloned() {
                            let removed = remove_weak_bonds(&mut next, 1.25);
                            app.state.apply_molecule_edit(
                                &format!("Remove Weak Bonds ({removed})"),
                                next,
                            );
                        }
                    }
                    let r_cln = icon_button(ui, Icon::Clean, "Clean Geometry", tint);
                    with_tip(
                        &r_cln,
                        ui,
                        HelpTopic::CleanStructure,
                        &mut app.state.help_ui,
                    );
                    if r_cln.clicked() {
                        ui.close();
                        app.state.clean_active();
                    }
                    if icon_button(ui, Icon::Delete, "Mirror Invert", tint).clicked() {
                        ui.close();
                        if let Some(mut next) = app.state.active_molecule().cloned() {
                            for a in &mut next.atoms {
                                a.position = [-a.position[0], -a.position[1], -a.position[2]];
                            }
                            app.state
                                .apply_molecule_edit("Mirror Invert Molecule", next);
                        }
                    }
                });

                // 3. TOOLS
                ui.menu_button("Tools", |ui| {
                    let r_bld = icon_button(
                        ui,
                        Icon::PeriodicTable,
                        "Molecule Builder & Periodic Table...\tCtrl+B",
                        tint,
                    );
                    with_tip(
                        &r_bld,
                        ui,
                        HelpTopic::BuilderFragments,
                        &mut app.state.help_ui,
                    );
                    if r_bld.clicked() {
                        ui.close();
                        app.focus_or_open_tab(DockTab::BuilderPalette);
                    }
                    let r_al = icon_button(
                        ui,
                        Icon::AtomList,
                        "Atom List Editor (Separate Window)...\tCtrl+Shift+A",
                        tint,
                    );
                    with_tip(&r_al, ui, HelpTopic::AtomListEditor, &mut app.state.help_ui);
                    if r_al.clicked() {
                        ui.close();
                        app.focus_or_open_tab(DockTab::AtomListEditor);
                    }
                    ui.separator();
                    for (icon, lbl, sub, topic) in [
                        (
                            Icon::AtomList,
                            "Atom List (Docked)...",
                            EditorSubTab::AtomList,
                            HelpTopic::AtomListEditor,
                        ),
                        (
                            Icon::BuildAtom,
                            "Redundant Coordinates...",
                            EditorSubTab::RedundantCoords,
                            HelpTopic::RedundantCoordsEditor,
                        ),
                        (
                            Icon::Rebond,
                            "Connection (QST2/QST3)...",
                            EditorSubTab::Connection,
                            HelpTopic::ConnectionQstEditor,
                        ),
                        (
                            Icon::SelectClick,
                            "Atom Selection & Residues...",
                            EditorSubTab::Selection,
                            HelpTopic::SelectionFilters,
                        ),
                        (
                            Icon::Symmetrize,
                            "Point Group...",
                            EditorSubTab::Symmetry,
                            HelpTopic::ReorientAndSymmetrize,
                        ),
                        (
                            Icon::WindowLayout,
                            "PBC / Crystal...",
                            EditorSubTab::CrystalPbc,
                            HelpTopic::CrystalPbcEditor,
                        ),
                    ] {
                        let r = icon_button(ui, icon, lbl, tint);
                        with_tip(&r, ui, topic, &mut app.state.help_ui);
                        if r.clicked() {
                            ui.close();
                            app.state.editor_ui.active_subtab = sub;
                            app.focus_or_open_tab(DockTab::StructureEditors);
                        }
                    }
                    ui.separator();
                    let r_mo = icon_button(ui, Icon::Orbitals, "MOs (Orbital Editor)...", tint);
                    with_tip(&r_mo, ui, HelpTopic::MoEditor, &mut app.state.help_ui);
                    if r_mo.clicked() {
                        ui.close();
                        app.focus_or_open_tab(DockTab::MoEditor);
                    }
                    let r_jm = icon_button(
                        ui,
                        Icon::JobCluster,
                        "Job Manager & Clusters...\tCtrl+J",
                        tint,
                    );
                    with_tip(
                        &r_jm,
                        ui,
                        HelpTopic::CurrentJobsAndPrefs,
                        &mut app.state.help_ui,
                    );
                    if r_jm.clicked() {
                        ui.close();
                        app.focus_or_open_tab(DockTab::CurrentJobs);
                    }
                });

                // 4. BUILDER
                ui.menu_button("Builder", |ui| {
                    for (icon, lbl, cat) in [
                        (
                            Icon::PeriodicTable,
                            "Element Fragment...",
                            FragmentCategory::ElementHybrid,
                        ),
                        (Icon::Clean, "Ring Fragment...", FragmentCategory::Ring),
                        (
                            Icon::Rebond,
                            "R-Group Fragment...",
                            FragmentCategory::RGroup,
                        ),
                        (
                            Icon::Symmetrize,
                            "Biological Fragment...",
                            FragmentCategory::Biological,
                        ),
                        (
                            Icon::BuildAtom,
                            "Custom Fragment...",
                            FragmentCategory::Custom,
                        ),
                    ] {
                        let r = icon_button(ui, icon, lbl, tint);
                        with_tip(&r, ui, HelpTopic::BuilderFragments, &mut app.state.help_ui);
                        if r.clicked() {
                            ui.close();
                            app.state.active_category = cat;
                            app.state.tool_mode = ToolMode::BuildFragment;
                            app.focus_or_open_tab(DockTab::BuilderPalette);
                        }
                    }
                    if icon_button(
                        ui,
                        Icon::BuildAtom,
                        "Capture Selection as Custom Fragment",
                        tint,
                    )
                    .clicked()
                    {
                        ui.close();
                        app.state.capture_custom_fragment();
                    }
                    if icon_button(
                        ui,
                        Icon::SelectClick,
                        "Place Fragment at Centroid of Selected Atoms",
                        tint,
                    )
                    .clicked()
                    {
                        ui.close();
                        if let Some(mut next) = app.state.active_molecule().cloned() {
                            let sel: Vec<usize> = next.selection.atoms.iter().copied().collect();
                            place_centroid_dummy(&mut next, &sel);
                            app.state.apply_molecule_edit("Place Centroid Dummy", next);
                        }
                    }
                    ui.separator();
                    if icon_button(ui, Icon::Inquire, "Inquire...", tint).clicked() {
                        ui.close();
                        app.state.tool_mode = ToolMode::Inquire;
                    }
                    if icon_button(ui, Icon::AddH, "Add Valence", tint).clicked() {
                        ui.close();
                        app.state.add_valence_active();
                    }
                    if icon_button(ui, Icon::Delete, "Delete Atom(s)", tint).clicked() {
                        ui.close();
                        app.state.delete_selected_atoms();
                    }
                    if icon_button(ui, Icon::Delete, "Invert Atom", tint).clicked() {
                        ui.close();
                        if let Some(mut next) = app.state.active_molecule().cloned() {
                            let sel: Vec<usize> = next.selection.atoms.iter().copied().collect();
                            invert_atoms(&mut next, &sel);
                            app.state.apply_molecule_edit("Invert Atom", next);
                        }
                    }
                    ui.separator();
                    if icon_button(ui, Icon::SelectClick, "Select Atoms by Clicking", tint)
                        .clicked()
                    {
                        ui.close();
                        app.state.tool_mode = ToolMode::SelectClick;
                    }
                    if icon_button(ui, Icon::BoxSelect, "Select Atoms by Rubberband", tint)
                        .clicked()
                    {
                        ui.close();
                        app.state.tool_mode = ToolMode::SelectRubberband;
                    }
                    if icon_button(ui, Icon::BrushSelect, "Select Atoms by Brush", tint).clicked() {
                        ui.close();
                        app.state.tool_mode = ToolMode::SelectBrush;
                    }
                    if icon_button(ui, Icon::SelectClick, "Deselect All Atoms", tint).clicked() {
                        ui.close();
                        if let Some(mol) = app.state.active_molecule_mut() {
                            mol.selection.clear();
                        }
                    }
                    if icon_button(ui, Icon::BoxSelect, "Select All Atoms", tint).clicked() {
                        ui.close();
                        if let Some(mol) = app.state.active_molecule_mut() {
                            mol.selection = (0..mol.atoms.len()).collect();
                        }
                    }
                });

                // 5. VIEW
                ui.menu_button("View", |ui| {
                    if icon_button(ui, Icon::WindowLayout, "Add View", tint).clicked() {
                        ui.close();
                        app.spawn_new_viewport();
                    }
                    if icon_button(ui, Icon::Orbit, "Isometric View (Ortho)", tint).clicked() {
                        ui.close();
                        let pid = app.state.primary_viewport_id;
                        if let Some(vp) = app.state.viewports.get_mut(&pid) {
                            vp.camera.set_isometric();
                        }
                        app.state.fit_all_cameras();
                    }
                    if icon_button(ui, Icon::Orbit, "Snap XY Plane", tint).clicked() {
                        ui.close();
                        let pid = app.state.primary_viewport_id;
                        if let Some(vp) = app.state.viewports.get_mut(&pid) {
                            vp.camera.snap_xy();
                        }
                    }
                    if icon_button(ui, Icon::Orbit, "Center / Fit All Views", tint).clicked() {
                        ui.close();
                        app.state.fit_all_cameras();
                    }
                    if icon_button(
                        ui,
                        Icon::Orbit,
                        "Newman Projection (2 Selected Atoms)",
                        tint,
                    )
                    .clicked()
                    {
                        ui.close();
                        app.state.align_newman_projection();
                    }
                    ui.separator();
                    ui.checkbox(
                        &mut app.state.show_builder_preview,
                        "Builder Fragment Mini-Preview",
                    );
                    let pid = app.state.primary_viewport_id;
                    if let Some(vp) = app.state.viewports.get_mut(&pid) {
                        ui.checkbox(&mut vp.options.show_xy_plane, "Show XY Plane Grid");
                        let mut ortho = !vp.camera.perspective;
                        if ui
                            .checkbox(&mut ortho, "Isometric / Orthographic Projection")
                            .changed()
                        {
                            vp.camera.perspective = !ortho;
                        }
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
                    if icon_button(
                        ui,
                        Icon::Preferences,
                        "Display Format / Preferences...\tCtrl+D",
                        tint,
                    )
                    .clicked()
                    {
                        ui.close();
                        app.focus_or_open_tab(DockTab::Preferences);
                    }
                });

                // 6. CALCULATE
                ui.menu_button("Calculate", |ui| {
                    let r_ql = icon_button(
                        ui,
                        Icon::RunCalc,
                        "Run Calculation Now\tF5",
                        tokens.status_success,
                    );
                    with_tip(&r_ql, ui, HelpTopic::QuickLaunch, &mut app.state.help_ui);
                    if r_ql.clicked() {
                        ui.close();
                        quick_launch_active_setup(app.state);
                    }
                    let frame_count = app
                        .state
                        .active_group()
                        .map(|g| g.frames.len())
                        .unwrap_or(1);
                    if frame_count > 1
                        && icon_button(
                            ui,
                            Icon::RunCalc,
                            &format!("Run Parallel Frame Batch ({frame_count} frames)"),
                            tint,
                        )
                        .clicked()
                    {
                        ui.close();
                        let target = app.state.jobs_ui.compute_target;
                        submit_calc_setup(app.state, target, true);
                    }
                    let r_cs = icon_button(
                        ui,
                        Icon::CalcSetup,
                        "Calculation Setup (Gaussian / ORCA / OpenQC)...\tCtrl+G",
                        tint,
                    );
                    with_tip(&r_cs, ui, HelpTopic::GaussianSetup, &mut app.state.help_ui);
                    if r_cs.clicked() {
                        ui.close();
                        app.focus_or_open_tab(DockTab::CalcSetup);
                    }
                    if icon_button(
                        ui,
                        Icon::QuickGo,
                        "Auto-Detect Gaussian / ORCA / OpenQC",
                        tint,
                    )
                    .clicked()
                    {
                        ui.close();
                        app.state.run_engine_auto_detect();
                    }
                    ui.menu_button("Calculation Schemes", |ui| {
                        let schemes = app.state.prefs.schemes.clone();
                        for sc in schemes {
                            if icon_button(ui, Icon::CalcSetup, &sc.name, tint).clicked() {
                                ui.close();
                                let mut parsed =
                                    gaussian_io::GaussianJobSpec::from_route_hint(&sc.route);
                                parsed.link0.mem = Some(sc.mem_spec);
                                parsed.link0.nprocshared = Some(sc.nproc);
                                app.state.calc_setup_ui.spec = parsed;
                                app.state.status_message = format!("Selected scheme: {}", sc.name);
                            }
                        }
                    });
                    ui.separator();
                    let r_cj = icon_button(
                        ui,
                        Icon::JobCluster,
                        "Job Manager & Cluster Backends...\tCtrl+J",
                        tint,
                    );
                    with_tip(
                        &r_cj,
                        ui,
                        HelpTopic::CurrentJobsAndPrefs,
                        &mut app.state.help_ui,
                    );
                    if r_cj.clicked() {
                        ui.close();
                        app.focus_or_open_tab(DockTab::CurrentJobs);
                    }
                });

                // 7. RESULTS
                ui.menu_button("Results", |ui| {
                    if icon_button(ui, Icon::LogFile, "Summary & Inspector...", tint).clicked() {
                        ui.close();
                        app.focus_or_open_tab(DockTab::InspectorAndGjf);
                    }
                    if icon_button(ui, Icon::SelectClick, "Charge Distribution...", tint).clicked()
                    {
                        ui.close();
                        let pid = app.state.primary_viewport_id;
                        if let Some(vp) = app.state.viewports.get_mut(&pid) {
                            vp.options.color_scheme =
                                molecular_visualization::ColorScheme::PartialCharge(
                                    molecule_model::ChargeModel::Mulliken,
                                );
                        }
                    }
                    if icon_button(ui, Icon::Surfaces, "Surfaces / Contours...", tint).clicked() {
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
                        if icon_button(ui, Icon::Spectra, lbl, tint).clicked() {
                            ui.close();
                            app.state.spectra_ui.subtab = sub;
                            app.focus_or_open_tab(DockTab::ResultsAndSpectra);
                        }
                    }
                    ui.separator();
                    if icon_button(ui, Icon::WindowLayout, "Molecule Group Table...", tint)
                        .clicked()
                    {
                        ui.close();
                        app.focus_or_open_tab(DockTab::MoleculeGroupTable);
                    }
                    if icon_button(
                        ui,
                        Icon::Graph3D,
                        "3D Results Visualizer (Standalone)...",
                        tint,
                    )
                    .clicked()
                    {
                        ui.close();
                        app.focus_or_open_tab(DockTab::Graph3D);
                    }
                    if icon_button(ui, Icon::LogFile, "Log & Output Viewer...", tint).clicked() {
                        ui.close();
                        app.focus_or_open_tab(DockTab::ViewFile);
                    }
                });

                // 8. WINDOWS
                ui.menu_button("Windows", |ui| {
                    if icon_button(ui, Icon::LogFile, "Log & Output Viewer\tCtrl+L", tint).clicked()
                    {
                        ui.close();
                        app.state.win_log_viewer_open = true;
                    }
                    if icon_button(
                        ui,
                        Icon::PeriodicTable,
                        "Molecule Builder & Periodic Table\tCtrl+B",
                        tint,
                    )
                    .clicked()
                    {
                        ui.close();
                        app.state.win_builder_open = true;
                    }
                    if icon_button(ui, Icon::CalcSetup, "Calculation Setup\tCtrl+G", tint).clicked()
                    {
                        ui.close();
                        app.state.win_calc_setup_open = true;
                    }
                    if icon_button(ui, Icon::AtomList, "Atom List Editor\tCtrl+Shift+A", tint)
                        .clicked()
                    {
                        ui.close();
                        app.state.win_atom_list_open = true;
                    }
                    if icon_button(ui, Icon::JobCluster, "Job Manager & Clusters\tCtrl+J", tint)
                        .clicked()
                    {
                        ui.close();
                        app.state.win_job_manager_open = true;
                    }
                    if icon_button(ui, Icon::Spectra, "Results & Spectra\tCtrl+Shift+J", tint)
                        .clicked()
                    {
                        ui.close();
                        app.state.win_spectra_open = true;
                    }
                    if icon_button(ui, Icon::Preferences, "OpenQB Preferences\tCtrl+D", tint)
                        .clicked()
                    {
                        ui.close();
                        app.state.win_preferences_open = true;
                    }
                    if icon_button(ui, Icon::Help, "OpenQB Help & Tutorials\tF1", tint).clicked() {
                        ui.close();
                        app.state.win_help_open = true;
                    }
                    ui.separator();
                    ui.menu_button("Show Molecule Groups", |ui| {
                        ui.label(
                            RichText::new(
                                "G# = Molecule Group | M# = Frame (Click to open new tab)",
                            )
                            .small()
                            .color(tokens.text_muted),
                        );
                        if icon_button(ui, Icon::PeriodicTable, "All Groups (Open Builder)", tint)
                            .clicked()
                        {
                            ui.close();
                            app.focus_or_open_tab(DockTab::BuilderPalette);
                        }
                        if icon_button(ui, Icon::WindowLayout, "Group Table...", tint).clicked() {
                            ui.close();
                            app.focus_or_open_tab(DockTab::MoleculeGroupTable);
                        }
                        ui.separator();
                        let groups_info: Vec<(usize, String, usize)> = app
                            .state
                            .project
                            .groups
                            .iter()
                            .enumerate()
                            .map(|(i, g)| (i, g.name.clone(), g.frames.len()))
                            .collect();
                        for (i, name, frames_len) in groups_info {
                            let active = i == app.state.project.active_group_index;
                            let lbl = if frames_len > 1 {
                                format!("G{}: {name} ({frames_len}M)", i + 1)
                            } else {
                                format!("G{}: {name}", i + 1)
                            };
                            if ui.selectable_label(active, lbl).clicked() {
                                ui.close();
                                app.open_group_in_new_tab(i);
                            }
                        }
                    });
                    ui.separator();
                    if icon_button(ui, Icon::Clean, "Restore Default Workspace Style", tint)
                        .clicked()
                    {
                        ui.close();
                        for vp in app.state.viewports.values_mut() {
                            vp.options.style = DisplayStyle::BallAndStick;
                        }
                    }
                    if icon_button(ui, Icon::Delete, "Close Active View\tCtrl+F4", tint).clicked() {
                        ui.close();
                        app.close_active_viewport();
                    }
                    if icon_button(ui, Icon::Delete, "Close Extra Views", tint).clicked() {
                        ui.close();
                        app.close_extra_viewports();
                    }
                    ui.separator();
                    if icon_button(ui, Icon::Orbit, "Previous\tPgUp", tint).clicked() {
                        ui.close();
                        app.cycle_viewport(false);
                    }
                    if icon_button(ui, Icon::Orbit, "Next\tPgDown", tint).clicked() {
                        ui.close();
                        app.cycle_viewport(true);
                    }
                    if icon_button(ui, Icon::WindowLayout, "Add New 3D View", tint).clicked() {
                        ui.close();
                        app.spawn_new_viewport();
                    }
                    if icon_button(ui, Icon::WindowLayout, "Tile Viewports\tCtrl+T", tint).clicked()
                    {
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
                    if icon_button(ui, Icon::Help, "OpenQB Help...\tF1", tint).clicked() {
                        ui.close();
                        app.state.help_ui.active_topic = HelpTopic::MouseNavigation;
                        app.focus_or_open_tab(DockTab::HelpTutorial);
                    }
                    if icon_button(ui, Icon::Palette, "Menus and Icons", tint).clicked() {
                        ui.close();
                        app.state.help_ui.active_topic = HelpTopic::BuilderFragments;
                        app.focus_or_open_tab(DockTab::HelpTutorial);
                    }
                    if icon_button(ui, Icon::Help, "How Do I...?", tint).clicked() {
                        ui.close();
                        app.state.help_ui.active_topic = HelpTopic::MouseNavigation;
                        app.focus_or_open_tab(DockTab::HelpTutorial);
                    }
                    if icon_button(ui, Icon::Help, "Tutorials", tint).clicked() {
                        ui.close();
                        app.state.help_ui.active_topic = HelpTopic::GaussianSetup;
                        app.focus_or_open_tab(DockTab::HelpTutorial);
                    }
                    ui.separator();
                    if icon_button(
                        ui,
                        Icon::CalcSetup,
                        "External Engine Help (OpenQC / Gaussian / ORCA)...",
                        tint,
                    )
                    .clicked()
                    {
                        ui.close();
                        app.state.help_ui.active_topic = HelpTopic::GaussianSetup;
                        app.focus_or_open_tab(DockTab::HelpTutorial);
                    }
                    ui.separator();
                    if icon_button(ui, Icon::Help, "OpenQB Tips...", tint).clicked() {
                        ui.close();
                        app.state.help_ui.active_topic = HelpTopic::MouseNavigation;
                        app.focus_or_open_tab(DockTab::HelpTutorial);
                    }
                    if icon_button(ui, Icon::PeriodicTable, "About OpenQB...", tint).clicked() {
                        ui.close();
                        app.state.win_about_open = true;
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
                    let theme_lbl = tokens.name.as_str();
                    let r_theme = zed_icon_pill(ui, &tokens, false, Icon::ThemeToggle, theme_lbl)
                        .on_hover_text("Click to cycle built-in themes (more in Preferences)");
                    with_tip(&r_theme, ui, HelpTopic::ViewOptions, &mut app.state.help_ui);
                    if r_theme.clicked() {
                        app.state.toggle_theme();
                    }

                    let r_pal =
                        zed_icon_pill(ui, &tokens, false, Icon::Palette, "Palette  Ctrl+Shift+P");
                    if r_pal.clicked() {
                        app.state.palette_ui.open_mode(PaletteMode::Commands);
                    }

                    let r_go = zed_icon_pill(ui, &tokens, false, Icon::QuickGo, "Go  Ctrl+P");
                    if r_go.clicked() {
                        app.state.palette_ui.open_mode(PaletteMode::QuickSwitch);
                    }

                    let r_run = zed_icon_pill(ui, &tokens, true, Icon::RunCalc, "Run Calc  F5");
                    with_tip(&r_run, ui, HelpTopic::QuickLaunch, &mut app.state.help_ui);
                    if r_run.clicked() {
                        quick_launch_active_setup(app.state);
                    }
                });
            });
        });
}
