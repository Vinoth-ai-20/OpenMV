//! Offscreen high-DPI `wgpu` rendering and PNG / Animated GIF / MP4 export.

pub mod animation;
pub use animation::{
    encode_animated_gif, export_animation_gif_headless, export_animation_gif_with_device,
    export_mp4_with_ffmpeg, export_png_sequence_with_device,
};

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use molecular_renderer::{ArcballCamera, MoleculeRendererResources, RenderScene};
use molecular_visualization::DisplayOptions;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ImageExportError {
    #[error("no compatible wgpu adapter found (including software fallback)")]
    NoAdapter,
    #[error("wgpu device creation error: {0}")]
    Device(#[from] wgpu::RequestDeviceError),
    #[error("GPU readback error")]
    BufferReadback,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("PNG encoding error: {0}")]
    Png(#[from] png::EncodingError),
    #[error("invalid export dimensions {0}x{1}")]
    InvalidDimensions(u32, u32),
    #[error("external video encoder failed: {0}")]
    ExternalEncoder(String),
}

/// Renders one `RenderScene` offscreen using an existing `wgpu::Device` & `wgpu::Queue`.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_rgba_with_device(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    scene: &RenderScene,
    camera: &ArcballCamera,
    opts: &DisplayOptions,
    width: u32,
    height: u32,
    transparent_bg: bool,
) -> Result<Vec<u8>, ImageExportError> {
    let mut frames = render_scene_frames_rgba_with_device(
        device,
        queue,
        std::slice::from_ref(scene),
        camera,
        opts,
        width,
        height,
        transparent_bg,
    )?;
    Ok(frames.pop().unwrap_or_default())
}

/// Renders multiple `RenderScene` frames sequentially while reusing a single set of GPU
/// textures, staging buffer, and `MoleculeRendererResources` across the entire animation.
#[allow(clippy::too_many_arguments)]
pub fn render_scene_frames_rgba_with_device(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    scenes: &[RenderScene],
    camera: &ArcballCamera,
    opts: &DisplayOptions,
    width: u32,
    height: u32,
    transparent_bg: bool,
) -> Result<Vec<Vec<u8>>, ImageExportError> {
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return Err(ImageExportError::InvalidDimensions(width, height));
    }

    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let color_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen_export_color"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen_export_depth"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });

    let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let mut resources = MoleculeRendererResources::new(device, format);
    let bg = opts.background_rgb;
    let fog_density = if opts.depth_fog && !transparent_bg {
        opts.fog_density
    } else {
        0.0
    };
    let clip_params = [
        if opts.clip_enabled { 1.0 } else { 0.0 },
        -opts.clip_near,
        -opts.clip_far,
        camera.distance,
    ];
    let clear_color = if transparent_bg {
        wgpu::Color::TRANSPARENT
    } else {
        wgpu::Color {
            r: f64::from(bg[0]),
            g: f64::from(bg[1]),
            b: f64::from(bg[2]),
            a: 1.0,
        }
    };

    let bytes_per_pixel = 4u32;
    let unpadded_bytes_per_row = width * bytes_per_pixel;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;

    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("offscreen_export_staging"),
        size: u64::from(padded_bytes_per_row) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut out_frames = Vec::with_capacity(scenes.len());
    for scene in scenes {
        resources.upload_scene(
            device,
            queue,
            scene,
            camera,
            [width as f32, height as f32],
            [bg[0], bg[1], bg[2], fog_density],
            clip_params,
        );

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("offscreen_export_encoder"),
        });
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("offscreen_export_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear_color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            resources.draw(&mut rpass);
        }

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &color_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        queue.submit(Some(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        });
        rx.recv()
            .map_err(|_| ImageExportError::BufferReadback)?
            .map_err(|_| ImageExportError::BufferReadback)?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|_| ImageExportError::BufferReadback)?;
        let mut pixels = Vec::with_capacity((unpadded_bytes_per_row * height) as usize);
        for row in 0..height as usize {
            let start = row * padded_bytes_per_row as usize;
            let end = start + unpadded_bytes_per_row as usize;
            pixels.extend_from_slice(&mapped[start..end]);
        }
        drop(mapped);
        staging.unmap();
        out_frames.push(pixels);
    }

    Ok(out_frames)
}

pub fn save_rgba_png(
    path: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), ImageExportError> {
    let file = File::create(path)?;
    let w = BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    Ok(())
}

/// Saves RGBA8 pixel data as an uncompressed baseline 32-bit TIFF 6.0 file (publication-ready).
pub fn save_rgba_tiff(
    path: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), ImageExportError> {
    use std::io::Write as _;
    if width == 0 || height == 0 || rgba.len() != (width as usize) * (height as usize) * 4 {
        return Err(ImageExportError::InvalidDimensions(width, height));
    }
    let mut out = BufWriter::new(File::create(path)?);
    let num_entries: u16 = 10;
    let ifd_offset: u32 = 8;
    let bits_offset: u32 = ifd_offset + 2 + u32::from(num_entries) * 12 + 4; // 8 + 2 + 120 + 4 = 134
    let strip_offset: u32 = bits_offset + 8; // 4 u16s for BitsPerSample (8,8,8,8) = 142
    let byte_count = rgba.len() as u32;

    // Little-endian TIFF header ("II", 42, IFD offset)
    out.write_all(b"II")?;
    out.write_all(&42u16.to_le_bytes())?;
    out.write_all(&ifd_offset.to_le_bytes())?;
    out.write_all(&num_entries.to_le_bytes())?;

    let mut write_tag = |tag: u16, ty: u16, count: u32, val: u32| -> std::io::Result<()> {
        out.write_all(&tag.to_le_bytes())?;
        out.write_all(&ty.to_le_bytes())?;
        out.write_all(&count.to_le_bytes())?;
        out.write_all(&val.to_le_bytes())
    };
    write_tag(256, 4, 1, width)?; // ImageWidth (LONG)
    write_tag(257, 4, 1, height)?; // ImageLength (LONG)
    write_tag(258, 3, 4, bits_offset)?; // BitsPerSample -> offset to [8,8,8,8]
    write_tag(259, 3, 1, 1)?; // Compression = 1 (Uncompressed)
    write_tag(262, 3, 1, 2)?; // PhotometricInterpretation = 2 (RGB)
    write_tag(273, 4, 1, strip_offset)?; // StripOffsets
    write_tag(277, 3, 1, 4)?; // SamplesPerPixel = 4 (RGBA)
    write_tag(278, 4, 1, height)?; // RowsPerStrip
    write_tag(279, 4, 1, byte_count)?; // StripByteCounts
    write_tag(338, 3, 1, 2)?; // ExtraSamples = 2 (Unassociated Alpha)
    out.write_all(&0u32.to_le_bytes())?; // Next IFD = 0

    for _ in 0..4 {
        out.write_all(&8u16.to_le_bytes())?;
    }
    out.write_all(rgba)?;
    out.flush()?;
    Ok(())
}

/// Creates a standalone headless `wgpu::Device` & `wgpu::Queue` (for CLI or CI visual checks).
pub fn create_headless_device() -> Result<(wgpu::Device, wgpu::Queue), ImageExportError> {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
        ..Default::default()
    }))
    .or_else(|_| {
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: true,
            compatible_surface: None,
            ..Default::default()
        }))
    })
    .map_err(|_| ImageExportError::NoAdapter)?;

    Ok(pollster::block_on(
        adapter.request_device(&wgpu::DeviceDescriptor::default()),
    )?)
}

/// Renders `scene` using a newly created headless `wgpu` device (for CLI or CI visual checks).
pub fn render_scene_headless_rgba(
    scene: &RenderScene,
    camera: &ArcballCamera,
    opts: &DisplayOptions,
    width: u32,
    height: u32,
    transparent_bg: bool,
) -> Result<Vec<u8>, ImageExportError> {
    let (device, queue) = create_headless_device()?;
    render_scene_rgba_with_device(
        &device,
        &queue,
        scene,
        camera,
        opts,
        width,
        height,
        transparent_bg,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use molecular_geometry::rebond;
    use molecule_core::Element;
    use molecule_model::{Atom, Molecule};

    #[test]
    fn headless_wgpu_renders_nonempty_water_image() {
        let mut mol = Molecule::new(1, "Water");
        mol.add_atom(Atom::new(Element::O, [0.0, 0.0, 0.0]));
        mol.add_atom(Atom::new(Element::H, [0.757, 0.586, 0.0]));
        mol.add_atom(Atom::new(Element::H, [-0.757, 0.586, 0.0]));
        rebond(&mut mol, 0.45);

        let opts = DisplayOptions::default();
        let scene = RenderScene::from_options(&mol, &opts, None, None, None);
        let mut cam = ArcballCamera::default();
        cam.fit_bounds(scene.center, scene.radius);

        let rgba = render_scene_headless_rgba(&scene, &cam, &opts, 256, 256, true).unwrap();
        assert_eq!(rgba.len(), 256 * 256 * 4);
        let non_transparent = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 0)
            .count();
        assert!(
            non_transparent > 100,
            "expected rendered molecule pixels, got {non_transparent}"
        );

        let tiff_path = std::env::temp_dir().join("oqbs_water_test.tiff");
        save_rgba_tiff(&tiff_path, 256, 256, &rgba).unwrap();
        let bytes = std::fs::read(&tiff_path).unwrap();
        assert!(bytes.starts_with(b"II*\0"));
        assert_eq!(bytes.len(), 142 + rgba.len());
        let _ = std::fs::remove_file(&tiff_path);
    }
}
