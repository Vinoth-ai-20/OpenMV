//! `wgpu` rendering pipelines (sphere impostors, cylinder impostors, 3D lines) shared
//! between live `egui_wgpu` callbacks and offscreen high-DPI PNG export.

use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::camera::ArcballCamera;
use crate::scene::{
    CylinderInstance, LineVertex, RenderScene, SphereInstance, SurfaceDisplayMode, SurfaceVertex,
};

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct CameraUniform {
    view: [[f32; 4]; 4],
    proj: [[f32; 4]; 4],
    fog_color_density: [f32; 4],
    clip_params: [f32; 4],
}

struct SlotGpuBuffers {
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    uploaded_scene_id: u64,
    sphere_buf: wgpu::Buffer,
    sphere_count: u32,
    cyl_buf: wgpu::Buffer,
    cyl_count: u32,
    line_buf: wgpu::Buffer,
    line_count: u32,
    solid_vbuf: wgpu::Buffer,
    solid_ibuf: wgpu::Buffer,
    solid_index_count: u32,
    alpha_vbuf: wgpu::Buffer,
    alpha_ibuf: wgpu::Buffer,
    alpha_index_count: u32,
}

impl SlotGpuBuffers {
    fn new(device: &wgpu::Device, bgl: &wgpu::BindGroupLayout) -> Self {
        let camera_uniform = CameraUniform {
            view: Mat4::IDENTITY.to_cols_array_2d(),
            proj: Mat4::IDENTITY.to_cols_array_2d(),
            fog_color_density: [0.09, 0.11, 0.14, 0.0],
            clip_params: [0.0, -0.5, -80.0, 10.0],
        };
        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("camera_uniform_buffer"),
            contents: bytemuck::bytes_of(&camera_uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera_bg"),
            layout: bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });
        let empty_buf = |label: &'static str, usage: wgpu::BufferUsages| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Self {
            camera_buffer,
            camera_bind_group,
            uploaded_scene_id: 0,
            sphere_buf: empty_buf("sphere_instances", wgpu::BufferUsages::VERTEX),
            sphere_count: 0,
            cyl_buf: empty_buf("cyl_instances", wgpu::BufferUsages::VERTEX),
            cyl_count: 0,
            line_buf: empty_buf("line_vertices", wgpu::BufferUsages::VERTEX),
            line_count: 0,
            solid_vbuf: empty_buf("solid_surface_verts", wgpu::BufferUsages::VERTEX),
            solid_ibuf: empty_buf("solid_surface_indices", wgpu::BufferUsages::INDEX),
            solid_index_count: 0,
            alpha_vbuf: empty_buf("alpha_surface_verts", wgpu::BufferUsages::VERTEX),
            alpha_ibuf: empty_buf("alpha_surface_indices", wgpu::BufferUsages::INDEX),
            alpha_index_count: 0,
        }
    }
}

pub struct MoleculeRendererResources {
    bind_group_layout: wgpu::BindGroupLayout,
    sphere_pipeline: wgpu::RenderPipeline,
    cyl_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    surface_solid_pipeline: wgpu::RenderPipeline,
    surface_alpha_back_pipeline: wgpu::RenderPipeline,
    surface_alpha_front_pipeline: wgpu::RenderPipeline,
    slots: HashMap<u64, SlotGpuBuffers>,
    scratch_lines: Vec<LineVertex>,
    scratch_solid_verts: Vec<SurfaceVertex>,
    scratch_solid_indices: Vec<u32>,
    scratch_alpha_verts: Vec<SurfaceVertex>,
    scratch_alpha_indices: Vec<u32>,
}

impl MoleculeRendererResources {
    pub fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("molecular_impostor_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("molecule_pipeline_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let depth_stencil = Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        });

        let sphere_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sphere_impostor_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_sphere"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<SphereInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &[
                        wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 0,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 16,
                            shader_location: 1,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                    ],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_sphere"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: depth_stencil.clone(),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let cyl_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cylinder_impostor_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_cylinder"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<CylinderInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &[
                        wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 0,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 16,
                            shader_location: 1,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 32,
                            shader_location: 2,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 48,
                            shader_location: 3,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                    ],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_cylinder"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: depth_stencil.clone(),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let line_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("line_gizmo_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_line"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<LineVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 0,
                            format: wgpu::VertexFormat::Float32x3,
                        },
                        wgpu::VertexAttribute {
                            offset: 12,
                            shader_location: 1,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                    ],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_line"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                ..Default::default()
            },
            depth_stencil: depth_stencil.clone(),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let surface_attrs = [
            wgpu::VertexAttribute {
                offset: 0,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: 12,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: 24,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x4,
            },
        ];
        let build_surface_pipeline =
            |label: &'static str,
             blend: wgpu::BlendState,
             depth_write: bool,
             cull_mode: Option<wgpu::Face>| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_surface"),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: std::mem::size_of::<SurfaceVertex>() as u64,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &surface_attrs,
                        })],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some("fs_surface"),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: target_format,
                            blend: Some(blend),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        cull_mode,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: wgpu::TextureFormat::Depth32Float,
                        depth_write_enabled: Some(depth_write),
                        depth_compare: Some(wgpu::CompareFunction::LessEqual),
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState::default(),
                    }),
                    multisample: wgpu::MultisampleState::default(),
                    multiview_mask: None,
                    cache: None,
                })
            };

        let surface_solid_pipeline = build_surface_pipeline(
            "surface_solid_pipeline",
            wgpu::BlendState::REPLACE,
            true,
            None,
        );
        let surface_alpha_back_pipeline = build_surface_pipeline(
            "surface_alpha_back_pipeline",
            wgpu::BlendState::ALPHA_BLENDING,
            false,
            Some(wgpu::Face::Front),
        );
        let surface_alpha_front_pipeline = build_surface_pipeline(
            "surface_alpha_front_pipeline",
            wgpu::BlendState::ALPHA_BLENDING,
            false,
            Some(wgpu::Face::Back),
        );

        Self {
            bind_group_layout,
            sphere_pipeline,
            cyl_pipeline,
            line_pipeline,
            surface_solid_pipeline,
            surface_alpha_back_pipeline,
            surface_alpha_front_pipeline,
            slots: HashMap::new(),
            scratch_lines: Vec::new(),
            scratch_solid_verts: Vec::new(),
            scratch_solid_indices: Vec::new(),
            scratch_alpha_verts: Vec::new(),
            scratch_alpha_indices: Vec::new(),
        }
    }

    pub fn remove_slot(&mut self, slot_id: u64) {
        self.slots.remove(&slot_id);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upload_scene(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &RenderScene,
        camera: &ArcballCamera,
        viewport_size: [f32; 2],
        fog_color_density: [f32; 4],
        clip_params: [f32; 4],
    ) {
        self.upload_scene_slot(
            0,
            device,
            queue,
            scene,
            camera,
            viewport_size,
            fog_color_density,
            clip_params,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upload_scene_slot(
        &mut self,
        slot_id: u64,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &RenderScene,
        camera: &ArcballCamera,
        viewport_size: [f32; 2],
        fog_color_density: [f32; 4],
        clip_params: [f32; 4],
    ) {
        let Self {
            bind_group_layout,
            slots,
            scratch_lines,
            scratch_solid_verts,
            scratch_solid_indices,
            scratch_alpha_verts,
            scratch_alpha_indices,
            ..
        } = self;
        let slot = slots
            .entry(slot_id)
            .or_insert_with(|| SlotGpuBuffers::new(device, bind_group_layout));

        let aspect = (viewport_size[0] / viewport_size[1].max(1.0)).max(0.01);
        let cam_uni = CameraUniform {
            view: camera.view_matrix().to_cols_array_2d(),
            proj: camera.proj_matrix(aspect).to_cols_array_2d(),
            fog_color_density,
            clip_params,
        };
        queue.write_buffer(&slot.camera_buffer, 0, bytemuck::bytes_of(&cam_uni));

        if scene.scene_id != 0 && slot.uploaded_scene_id == scene.scene_id {
            return;
        }

        slot.sphere_count = scene.spheres.len() as u32;
        upload_or_grow(
            device,
            queue,
            &mut slot.sphere_buf,
            bytemuck::cast_slice(&scene.spheres),
            "sphere_instances",
            wgpu::BufferUsages::VERTEX,
        );

        slot.cyl_count = scene.cylinders.len() as u32;
        upload_or_grow(
            device,
            queue,
            &mut slot.cyl_buf,
            bytemuck::cast_slice(&scene.cylinders),
            "cyl_instances",
            wgpu::BufferUsages::VERTEX,
        );

        scratch_lines.clear();
        scratch_lines.extend_from_slice(&scene.lines);
        scratch_solid_verts.clear();
        scratch_solid_indices.clear();
        scratch_alpha_verts.clear();
        scratch_alpha_indices.clear();

        for surf in &scene.surfaces {
            match surf.mode {
                SurfaceDisplayMode::Solid => {
                    append_indexed_mesh(scratch_solid_verts, scratch_solid_indices, surf);
                }
                SurfaceDisplayMode::Transparent(_) => {
                    append_indexed_mesh(scratch_alpha_verts, scratch_alpha_indices, surf);
                }
                SurfaceDisplayMode::Wireframe => {
                    for tri in surf.indices.as_chunks::<3>().0 {
                        let [i0, i1, i2] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
                        let Some(v0) = surf.vertices.get(i0) else {
                            continue;
                        };
                        let Some(v1) = surf.vertices.get(i1) else {
                            continue;
                        };
                        let Some(v2) = surf.vertices.get(i2) else {
                            continue;
                        };
                        for (a, b) in [(v0, v1), (v1, v2), (v2, v0)] {
                            scratch_lines.push(LineVertex {
                                position: a.position,
                                color: [a.color[0], a.color[1], a.color[2], 0.9],
                            });
                            scratch_lines.push(LineVertex {
                                position: b.position,
                                color: [b.color[0], b.color[1], b.color[2], 0.9],
                            });
                        }
                    }
                }
            }
        }

        slot.line_count = scratch_lines.len() as u32;
        upload_or_grow(
            device,
            queue,
            &mut slot.line_buf,
            bytemuck::cast_slice(scratch_lines),
            "line_vertices",
            wgpu::BufferUsages::VERTEX,
        );

        slot.solid_index_count = scratch_solid_indices.len() as u32;
        upload_or_grow(
            device,
            queue,
            &mut slot.solid_vbuf,
            bytemuck::cast_slice(scratch_solid_verts),
            "solid_surface_verts",
            wgpu::BufferUsages::VERTEX,
        );
        upload_or_grow(
            device,
            queue,
            &mut slot.solid_ibuf,
            bytemuck::cast_slice(scratch_solid_indices),
            "solid_surface_indices",
            wgpu::BufferUsages::INDEX,
        );

        slot.alpha_index_count = scratch_alpha_indices.len() as u32;
        upload_or_grow(
            device,
            queue,
            &mut slot.alpha_vbuf,
            bytemuck::cast_slice(scratch_alpha_verts),
            "alpha_surface_verts",
            wgpu::BufferUsages::VERTEX,
        );
        upload_or_grow(
            device,
            queue,
            &mut slot.alpha_ibuf,
            bytemuck::cast_slice(scratch_alpha_indices),
            "alpha_surface_indices",
            wgpu::BufferUsages::INDEX,
        );
        slot.uploaded_scene_id = scene.scene_id;
    }

    pub fn draw(&self, render_pass: &mut wgpu::RenderPass<'_>) {
        self.draw_slot(0, render_pass);
    }

    pub fn draw_slot(&self, slot_id: u64, render_pass: &mut wgpu::RenderPass<'_>) {
        let Some(slot) = self.slots.get(&slot_id) else {
            return;
        };
        if slot.cyl_count > 0 {
            render_pass.set_pipeline(&self.cyl_pipeline);
            render_pass.set_bind_group(0, &slot.camera_bind_group, &[]);
            render_pass.set_vertex_buffer(0, slot.cyl_buf.slice(..));
            render_pass.draw(0..36, 0..slot.cyl_count);
        }
        if slot.sphere_count > 0 {
            render_pass.set_pipeline(&self.sphere_pipeline);
            render_pass.set_bind_group(0, &slot.camera_bind_group, &[]);
            render_pass.set_vertex_buffer(0, slot.sphere_buf.slice(..));
            render_pass.draw(0..6, 0..slot.sphere_count);
        }
        if slot.solid_index_count > 0 {
            render_pass.set_pipeline(&self.surface_solid_pipeline);
            render_pass.set_bind_group(0, &slot.camera_bind_group, &[]);
            render_pass.set_vertex_buffer(0, slot.solid_vbuf.slice(..));
            render_pass.set_index_buffer(slot.solid_ibuf.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.draw_indexed(0..slot.solid_index_count, 0, 0..1);
        }
        if slot.line_count > 0 {
            render_pass.set_pipeline(&self.line_pipeline);
            render_pass.set_bind_group(0, &slot.camera_bind_group, &[]);
            render_pass.set_vertex_buffer(0, slot.line_buf.slice(..));
            render_pass.draw(0..slot.line_count, 0..1);
        }
        if slot.alpha_index_count > 0 {
            for pipeline in [
                &self.surface_alpha_back_pipeline,
                &self.surface_alpha_front_pipeline,
            ] {
                render_pass.set_pipeline(pipeline);
                render_pass.set_bind_group(0, &slot.camera_bind_group, &[]);
                render_pass.set_vertex_buffer(0, slot.alpha_vbuf.slice(..));
                render_pass.set_index_buffer(slot.alpha_ibuf.slice(..), wgpu::IndexFormat::Uint32);
                render_pass.draw_indexed(0..slot.alpha_index_count, 0, 0..1);
            }
        }
    }
}

fn upload_or_grow(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buf: &mut wgpu::Buffer,
    bytes: &[u8],
    label: &'static str,
    usage: wgpu::BufferUsages,
) {
    if bytes.is_empty() {
        return;
    }
    let req = bytes.len() as u64;
    if buf.size() < req {
        // Round capacity up geometrically (4-byte aligned) to avoid per-atom GPU reallocation.
        let cap = ((req + req / 2).max(256) + 3) & !3;
        *buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: cap,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
    }
    queue.write_buffer(buf, 0, bytes);
}

fn append_indexed_mesh(
    out_verts: &mut Vec<SurfaceVertex>,
    out_indices: &mut Vec<u32>,
    surf: &crate::scene::SurfaceRenderMesh,
) {
    let base = out_verts.len() as u32;
    out_verts.extend_from_slice(&surf.vertices);
    out_indices.extend(surf.indices.iter().map(|&idx| base + idx));
}

pub struct MoleculeRenderCallback {
    pub slot_id: u64,
    pub scene: Arc<RenderScene>,
    pub camera: ArcballCamera,
    pub viewport_size: [f32; 2],
    pub fog_color_density: [f32; 4],
    pub clip_params: [f32; 4],
}

impl egui_wgpu::CallbackTrait for MoleculeRenderCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let res = callback_resources
            .get_mut::<MoleculeRendererResources>()
            .expect("MoleculeRendererResources must be registered in CallbackResources");
        res.upload_scene_slot(
            self.slot_id,
            device,
            queue,
            &self.scene,
            &self.camera,
            self.viewport_size,
            self.fog_color_density,
            self.clip_params,
        );
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &egui_wgpu::CallbackResources,
    ) {
        if let Some(res) = callback_resources.get::<MoleculeRendererResources>() {
            res.draw_slot(self.slot_id, render_pass);
        }
    }
}
