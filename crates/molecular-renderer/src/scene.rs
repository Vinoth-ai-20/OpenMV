//! Converts Molecule state + DisplayOptions into GPU impostor & line buffers, plus ray picking.

use std::sync::atomic::{AtomicU64, Ordering};

use bytemuck::{Pod, Zeroable};
use glam::{Vec3, Vec4};
use molecular_visualization::{
    ColorScheme, DisplayOptions, diverging_charge_color, resolve_atom_color,
    resolve_molecule_charge_profile,
};
use molecule_core::Element;
use molecule_model::{AtomId, BondOrder, Molecule, OniomLayer};
use preferences::DisplayStyle;
use volumetric_data::{ContourSegment, IsosurfaceMesh};

use crate::camera::ArcballCamera;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct SphereInstance {
    pub center_radius: [f32; 4],
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct CylinderInstance {
    pub start_radius: [f32; 4],
    pub end_pad: [f32; 4],
    pub color_a: [f32; 4],
    pub color_b: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct LineVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct SurfaceVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SurfaceDisplayMode {
    Solid,
    Transparent(f32),
    Wireframe,
}

#[derive(Debug, Clone)]
pub struct SurfaceRenderMesh {
    pub vertices: Vec<SurfaceVertex>,
    pub indices: Vec<u32>,
    pub mode: SurfaceDisplayMode,
}

impl SurfaceRenderMesh {
    #[must_use]
    pub fn from_isosurface(mesh: &IsosurfaceMesh, mode: SurfaceDisplayMode) -> Self {
        let opacity = match mode {
            SurfaceDisplayMode::Transparent(a) => a.clamp(0.05, 0.98),
            SurfaceDisplayMode::Solid | SurfaceDisplayMode::Wireframe => 1.0,
        };
        let vertices = mesh
            .vertices
            .iter()
            .zip(&mesh.normals)
            .zip(&mesh.colors)
            .map(|((&p, &n), &c)| SurfaceVertex {
                position: p,
                normal: n,
                color: [c[0], c[1], c[2], opacity],
            })
            .collect();
        Self {
            vertices,
            indices: mesh.indices.clone(),
            mode,
        }
    }
}

static NEXT_SCENE_ID: AtomicU64 = AtomicU64::new(1);

#[must_use]
pub fn next_scene_id() -> u64 {
    NEXT_SCENE_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug, Clone, Default)]
pub struct RenderScene {
    pub scene_id: u64,
    pub spheres: Vec<SphereInstance>,
    pub cylinders: Vec<CylinderInstance>,
    pub lines: Vec<LineVertex>,
    pub surfaces: Vec<SurfaceRenderMesh>,
    pub center: Vec3,
    pub radius: f32,
}

impl RenderScene {
    #[must_use]
    pub fn from_molecule(
        mol: &Molecule,
        style: DisplayStyle,
        show_hydrogens: bool,
        show_dummy: bool,
        displacements: Option<(&[[f64; 3]], f32)>,
    ) -> Self {
        let opts = DisplayOptions {
            style,
            show_hydrogens,
            show_dummy_atoms: show_dummy,
            ..Default::default()
        };
        Self::from_options(mol, &opts, None, displacements, None)
    }

    #[must_use]
    pub fn from_options(
        mol: &Molecule,
        opts: &DisplayOptions,
        dipole_debye: Option<[f64; 3]>,
        displacements: Option<(&[[f64; 3]], f32)>,
        vib_vectors: Option<&[[f64; 3]]>,
    ) -> Self {
        let mut spheres = Vec::with_capacity(mol.atoms.len());
        let mut cylinders = Vec::with_capacity(mol.bonds.len() * 2);
        let mut lines = Vec::new();

        let mut min_p = Vec3::splat(f32::INFINITY);
        let mut max_p = Vec3::splat(f32::NEG_INFINITY);

        let atom_pos = |idx: usize| -> Vec3 {
            let base = mol.atoms[idx].position;
            let disp = displacements
                .and_then(|(vecs, amp)| {
                    vecs.get(idx).map(|d| {
                        [
                            d[0] * f64::from(amp),
                            d[1] * f64::from(amp),
                            d[2] * f64::from(amp),
                        ]
                    })
                })
                .unwrap_or([0.0; 3]);
            Vec3::new(
                (base[0] + disp[0]) as f32,
                (base[1] + disp[1]) as f32,
                (base[2] + disp[2]) as f32,
            )
        };

        let atom_visible = |idx: usize| -> bool {
            let atom = &mol.atoms[idx];
            if !opts.show_dummy_atoms && atom.kind.is_virtual() {
                return false;
            }
            if !opts.show_hydrogens && atom.element() == Element::H {
                return false;
            }
            true
        };

        let effective_atom_style = |idx: usize| -> DisplayStyle {
            if opts.style == DisplayStyle::OniomMixed {
                match mol.atoms[idx].oniom_layer {
                    Some(OniomLayer::High) => DisplayStyle::BallAndStick,
                    Some(OniomLayer::Medium) => DisplayStyle::Tube,
                    Some(OniomLayer::Low) | None => DisplayStyle::Wireframe,
                }
            } else {
                opts.style
            }
        };

        let mut atom_colors = Vec::with_capacity(mol.atoms.len());
        let mut atom_positions = Vec::with_capacity(mol.atoms.len());
        let mut atom_visible_flags = Vec::with_capacity(mol.atoms.len());
        let mut atom_styles = Vec::with_capacity(mol.atoms.len());

        let charge_profile = if let ColorScheme::PartialCharge(model) = opts.color_scheme {
            Some(resolve_molecule_charge_profile(
                mol,
                model,
                opts.charge_color_range,
            ))
        } else {
            None
        };

        for (i, atom) in mol.atoms.iter().enumerate() {
            let mut color = if let Some(ref prof) = charge_profile {
                diverging_charge_color(prof.charges[i], prof.scale_range)
            } else {
                resolve_atom_color(atom, opts.color_scheme, opts.charge_color_range)
            };
            if mol.selection.contains(i) {
                color = [
                    (color[0] * 0.45 + 0.55).min(1.0),
                    (color[1] * 0.45 + 0.50).min(1.0),
                    0.15,
                    1.0,
                ];
            }
            atom_colors.push(color);
            let pos = atom_pos(i);
            atom_positions.push(pos);
            let vis = atom_visible(i);
            atom_visible_flags.push(vis);
            let eff_style = effective_atom_style(i);
            atom_styles.push(eff_style);

            if !vis {
                continue;
            }
            min_p = min_p.min(pos);
            max_p = max_p.max(pos);

            if atom.kind.is_virtual() {
                push_octahedron(&mut lines, pos, 0.28, [0.90, 0.45, 0.95, 1.0]);
                continue;
            }

            let radius = match eff_style {
                DisplayStyle::BallAndStick => (atom.element().vdw_radius() as f32 * 0.24).max(0.20),
                DisplayStyle::SpaceFill => atom.element().vdw_radius() as f32,
                DisplayStyle::Tube => 0.16,
                DisplayStyle::Wireframe => 0.05,
                DisplayStyle::OniomMixed => 0.20,
            };

            spheres.push(SphereInstance {
                center_radius: [pos.x, pos.y, pos.z, radius],
                color,
            });
        }

        for bond in &mol.bonds {
            if !atom_visible_flags[bond.a] || !atom_visible_flags[bond.b] {
                continue;
            }
            let style_a = atom_styles[bond.a];
            let style_b = atom_styles[bond.b];
            if style_a == DisplayStyle::SpaceFill && style_b == DisplayStyle::SpaceFill {
                continue;
            }
            let bond_r = match (style_a, style_b) {
                (DisplayStyle::Wireframe, _) | (_, DisplayStyle::Wireframe) => 0.035,
                (DisplayStyle::Tube, DisplayStyle::Tube) => 0.16,
                _ => 0.095,
            };

            let pa = atom_positions[bond.a];
            let pb = atom_positions[bond.b];
            let ca = atom_colors[bond.a];
            let cb = atom_colors[bond.b];

            let dir = (pb - pa).normalize_or_zero();
            let ref_up = if dir.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
            let ortho = dir.cross(ref_up).normalize_or_zero();

            match bond.order {
                BondOrder::Double => {
                    let off = ortho * (bond_r * 0.95);
                    let r2 = bond_r * 0.65;
                    push_cyl(&mut cylinders, pa + off, pb + off, r2, ca, cb);
                    push_cyl(&mut cylinders, pa - off, pb - off, r2, ca, cb);
                }
                BondOrder::Triple => {
                    let off = ortho * (bond_r * 1.15);
                    let r3 = bond_r * 0.55;
                    push_cyl(&mut cylinders, pa, pb, r3, ca, cb);
                    push_cyl(&mut cylinders, pa + off, pb + off, r3, ca, cb);
                    push_cyl(&mut cylinders, pa - off, pb - off, r3, ca, cb);
                }
                BondOrder::Aromatic => {
                    let off = ortho * (bond_r * 0.95);
                    let r_main = bond_r * 0.72;
                    let r_dash = bond_r * 0.42;
                    push_cyl(
                        &mut cylinders,
                        pa - off * 0.35,
                        pb - off * 0.35,
                        r_main,
                        ca,
                        cb,
                    );
                    // 3 dashed segments on aromatic side
                    for seg in 0..3 {
                        let t0 = seg as f32 * 0.36 + 0.04;
                        let t1 = t0 + 0.22;
                        let s0 = pa.lerp(pb, t0) + off * 0.85;
                        let s1 = pa.lerp(pb, t1) + off * 0.85;
                        push_cyl(&mut cylinders, s0, s1, r_dash, ca, cb);
                    }
                }
                _ => {
                    push_cyl(&mut cylinders, pa, pb, bond_r, ca, cb);
                }
            }
        }

        // PBC Unit Cell wireframe box
        if opts.show_unit_cell
            && let Some(cell) = &mol.unit_cell
        {
            let va = Vec3::new(
                cell.vectors[0][0] as f32,
                cell.vectors[0][1] as f32,
                cell.vectors[0][2] as f32,
            );
            let vb = Vec3::new(
                cell.vectors[1][0] as f32,
                cell.vectors[1][1] as f32,
                cell.vectors[1][2] as f32,
            );
            let vc = Vec3::new(
                cell.vectors[2][0] as f32,
                cell.vectors[2][1] as f32,
                cell.vectors[2][2] as f32,
            );
            let o = Vec3::ZERO;
            let edges = [
                (o, va, [0.95, 0.30, 0.30, 1.0]),
                (o, vb, [0.30, 0.95, 0.35, 1.0]),
                (o, vc, [0.35, 0.55, 1.00, 1.0]),
                (va, va + vb, [0.65, 0.70, 0.78, 1.0]),
                (va, va + vc, [0.65, 0.70, 0.78, 1.0]),
                (vb, vb + va, [0.65, 0.70, 0.78, 1.0]),
                (vb, vb + vc, [0.65, 0.70, 0.78, 1.0]),
                (vc, vc + va, [0.65, 0.70, 0.78, 1.0]),
                (vc, vc + vb, [0.65, 0.70, 0.78, 1.0]),
                (va + vb, va + vb + vc, [0.65, 0.70, 0.78, 1.0]),
                (va + vc, va + vb + vc, [0.65, 0.70, 0.78, 1.0]),
                (vb + vc, va + vb + vc, [0.65, 0.70, 0.78, 1.0]),
            ];
            for (p0, p1, col) in edges {
                lines.push(LineVertex {
                    position: p0.to_array(),
                    color: col,
                });
                lines.push(LineVertex {
                    position: p1.to_array(),
                    color: col,
                });
                min_p = min_p.min(p0).min(p1);
                max_p = max_p.max(p0).max(p1);
            }
        }

        let (center, radius) = if min_p.x.is_finite() {
            let c = (min_p + max_p) * 0.5;
            let r = ((max_p - min_p).length() * 0.5).max(1.5);
            (c, r)
        } else {
            (Vec3::ZERO, 3.0)
        };

        // Optional XY Reference Plane grid (z = 0, centered on XY origin in 1 A increments)
        if opts.show_xy_plane {
            let extent = radius.ceil().clamp(6.0, 24.0) as i32;
            let z = 0.0_f32;
            let f_ext = extent as f32;
            for i in -extent..=extent {
                let f = i as f32;
                let (x_col, y_col) = if i == 0 {
                    ([0.88, 0.34, 0.34, 0.85], [0.34, 0.84, 0.42, 0.85])
                } else {
                    let major = i % 5 == 0;
                    let c = if major {
                        [0.42, 0.48, 0.58, 0.50]
                    } else {
                        [0.30, 0.35, 0.44, 0.30]
                    };
                    (c, c)
                };
                // Line parallel to X at y = f
                lines.push(LineVertex {
                    position: [-f_ext, f, z],
                    color: x_col,
                });
                lines.push(LineVertex {
                    position: [f_ext, f, z],
                    color: x_col,
                });
                // Line parallel to Y at x = f
                lines.push(LineVertex {
                    position: [f, -f_ext, z],
                    color: y_col,
                });
                lines.push(LineVertex {
                    position: [f, f_ext, z],
                    color: y_col,
                });
            }
        }

        // Dipole moment arrow
        if opts.show_dipole_vector
            && let Some(dip) = dipole_debye
        {
            let dvec = Vec3::new(dip[0] as f32, dip[1] as f32, dip[2] as f32);
            if dvec.length_squared() > 1e-4 {
                let scaled = dvec.normalize() * (dvec.length().clamp(0.8, 3.5));
                push_arrow(&mut lines, center, center + scaled, [1.0, 0.82, 0.18, 1.0]);
            }
        }

        // Vibrational displacement vectors
        if opts.show_displacement_vectors
            && let Some(vecs) = vib_vectors
        {
            for (i, v) in vecs.iter().enumerate() {
                if i >= mol.atoms.len() || !atom_visible_flags[i] {
                    continue;
                }
                let dv = Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32) * 1.8;
                if dv.length_squared() > 0.002 {
                    let p = atom_positions[i];
                    push_arrow(&mut lines, p, p + dv, [0.15, 0.90, 0.95, 1.0]);
                }
            }
        }

        Self {
            scene_id: next_scene_id(),
            spheres,
            cylinders,
            lines,
            surfaces: Vec::new(),
            center,
            radius,
        }
    }

    pub fn add_contour_segments(&mut self, segments: &[ContourSegment]) {
        for seg in segments {
            self.lines.push(LineVertex {
                position: seg.start,
                color: seg.color,
            });
            self.lines.push(LineVertex {
                position: seg.end,
                color: seg.color,
            });
        }
        self.scene_id = next_scene_id();
    }

    pub fn add_surface(&mut self, surf: SurfaceRenderMesh) {
        if surf.mode == SurfaceDisplayMode::Wireframe {
            for tri in surf.indices.as_chunks::<3>().0 {
                let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                if let (Some(v0), Some(v1), Some(v2)) = (
                    surf.vertices.get(i0),
                    surf.vertices.get(i1),
                    surf.vertices.get(i2),
                ) {
                    for (a, b) in [(v0, v1), (v1, v2), (v2, v0)] {
                        self.lines.push(LineVertex {
                            position: a.position,
                            color: a.color,
                        });
                        self.lines.push(LineVertex {
                            position: b.position,
                            color: b.color,
                        });
                    }
                }
            }
        } else if !surf.indices.is_empty() {
            self.surfaces.push(surf);
        }
        self.scene_id = next_scene_id();
    }
}

fn push_cyl(
    out: &mut Vec<CylinderInstance>,
    pa: Vec3,
    pb: Vec3,
    radius: f32,
    ca: [f32; 4],
    cb: [f32; 4],
) {
    out.push(CylinderInstance {
        start_radius: [pa.x, pa.y, pa.z, radius],
        end_pad: [pb.x, pb.y, pb.z, 1.0],
        color_a: ca,
        color_b: cb,
    });
}

fn push_arrow(out: &mut Vec<LineVertex>, start: Vec3, end: Vec3, color: [f32; 4]) {
    out.push(LineVertex {
        position: start.to_array(),
        color,
    });
    out.push(LineVertex {
        position: end.to_array(),
        color,
    });
    let dir = (end - start).normalize_or_zero();
    let len = (end - start).length();
    if len > 0.05 {
        let up = if dir.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
        let side = dir.cross(up).normalize_or_zero() * (len * 0.16);
        let back = end - dir * (len * 0.24);
        out.push(LineVertex {
            position: end.to_array(),
            color,
        });
        out.push(LineVertex {
            position: (back + side).to_array(),
            color,
        });
        out.push(LineVertex {
            position: end.to_array(),
            color,
        });
        out.push(LineVertex {
            position: (back - side).to_array(),
            color,
        });
    }
}

fn push_octahedron(out: &mut Vec<LineVertex>, c: Vec3, r: f32, color: [f32; 4]) {
    let pts = [
        c + Vec3::X * r,
        c - Vec3::X * r,
        c + Vec3::Y * r,
        c - Vec3::Y * r,
        c + Vec3::Z * r,
        c - Vec3::Z * r,
    ];
    let pairs = [
        (0, 2),
        (0, 3),
        (0, 4),
        (0, 5),
        (1, 2),
        (1, 3),
        (1, 4),
        (1, 5),
        (2, 4),
        (4, 3),
        (3, 5),
        (5, 2),
    ];
    for (a, b) in pairs {
        out.push(LineVertex {
            position: pts[a].to_array(),
            color,
        });
        out.push(LineVertex {
            position: pts[b].to_array(),
            color,
        });
    }
}

/// Ray-casts against atom spheres for viewport click picking & Inquire mode.
#[must_use]
pub fn pick_atom(
    mol: &Molecule,
    camera: &ArcballCamera,
    style: DisplayStyle,
    show_hydrogens: bool,
    show_dummy: bool,
    viewport_rect: egui::Rect,
    pointer_pos: egui::Pos2,
) -> Option<AtomId> {
    if !viewport_rect.contains(pointer_pos)
        || viewport_rect.width() <= 1.0
        || viewport_rect.height() <= 1.0
    {
        return None;
    }
    let ndc_x = ((pointer_pos.x - viewport_rect.left()) / viewport_rect.width()) * 2.0 - 1.0;
    let ndc_y = 1.0 - ((pointer_pos.y - viewport_rect.top()) / viewport_rect.height()) * 2.0;

    let aspect = viewport_rect.width() / viewport_rect.height();
    let inv_vp = (camera.proj_matrix(aspect) * camera.view_matrix()).inverse();

    let near_world = inv_vp * Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
    let far_world = inv_vp * Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
    let ray_origin = near_world.truncate() / near_world.w;
    let ray_end = far_world.truncate() / far_world.w;
    let ray_dir = (ray_end - ray_origin).normalize_or_zero();

    let mut best: Option<(f32, AtomId)> = None;
    for (i, atom) in mol.atoms.iter().enumerate() {
        if !show_dummy && atom.kind.is_virtual() {
            continue;
        }
        if !show_hydrogens && atom.element() == Element::H {
            continue;
        }
        let center = Vec3::new(
            atom.position[0] as f32,
            atom.position[1] as f32,
            atom.position[2] as f32,
        );
        let r = match style {
            DisplayStyle::SpaceFill => atom.element().vdw_radius() as f32,
            _ => (atom.element().vdw_radius() as f32 * 0.30).max(0.28),
        };
        let oc = ray_origin - center;
        let b = oc.dot(ray_dir);
        let c = oc.dot(oc) - r * r;
        let disc = b * b - c;
        if disc >= 0.0 {
            let t = -b - disc.sqrt();
            if t > 0.0 && best.is_none_or(|(bt, _)| t < bt) {
                best = Some((t, i));
            }
        }
    }
    best.map(|(_, id)| id)
}
