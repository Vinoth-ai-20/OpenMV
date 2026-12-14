//! Pure-Rust multi-frame offscreen GPU rendering & animation export:
//! - Zero-dependency Animated GIF89a encoder (6x6x6 RGB cube + grayscale palette + LZW)
//! - Numbered PNG frame sequence export
//! - Optional external `ffmpeg` H.264 `.mp4` pipe export when `ffmpeg` is installed.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use molecular_renderer::{ArcballCamera, RenderScene};
use molecular_visualization::DisplayOptions;

use crate::{
    ImageExportError, create_headless_device, render_scene_frames_rgba_with_device, save_rgba_png,
};

/// Generates a 256-entry GIF89a global color table (216-color 6x6x6 RGB cube + 40 grayscale shades).
#[must_use]
fn build_web_palette() -> [u8; 256 * 3] {
    let mut pal = [0u8; 256 * 3];
    let mut idx = 0usize;
    for r in 0..6u8 {
        for g in 0..6u8 {
            for b in 0..6u8 {
                pal[idx * 3] = r * 51;
                pal[idx * 3 + 1] = g * 51;
                pal[idx * 3 + 2] = b * 51;
                idx += 1;
            }
        }
    }
    for gray in 0..40u8 {
        let v = ((u16::from(gray) * 255) / 39) as u8;
        pal[idx * 3] = v;
        pal[idx * 3 + 1] = v;
        pal[idx * 3 + 2] = v;
        idx += 1;
    }
    pal
}

/// Quantizes an RGBA buffer in $O(1)$ per pixel onto the 256-entry web-cube + grayscale palette.
fn quantize_rgba_frame(rgba: &[u8], out_indices: &mut Vec<u8>) {
    out_indices.clear();
    out_indices.reserve(rgba.len() / 4);
    for px in rgba.as_chunks::<4>().0 {
        let (r, g, b) = (px[0], px[1], px[2]);
        // Fast neutral-gray snap when channels are within +-4 levels so dark/light themes stay clean.
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        if max_c - min_c <= 4 {
            let luma = (u16::from(r) * 77 + u16::from(g) * 150 + u16::from(b) * 29) >> 8;
            let gray_idx = 216 + ((luma * 39 + 127) / 255) as u8;
            out_indices.push(gray_idx);
        } else {
            let ri = ((u16::from(r) * 5 + 127) / 255) as u8;
            let gi = ((u16::from(g) * 5 + 127) / 255) as u8;
            let bi = ((u16::from(b) * 5 + 127) / 255) as u8;
            out_indices.push(ri * 36 + gi * 6 + bi);
        }
    }
}

/// Minimal LZW compressor for GIF89a (`min_code_size = 8`, clear code `256`, EOI `257`).
fn lzw_encode_gif(indices: &[u8], out: &mut Vec<u8>) {
    const MIN_CODE_SIZE: u8 = 8;
    const CLEAR_CODE: u16 = 256;
    const EOI_CODE: u16 = 257;

    struct BitPacker {
        buf: Vec<u8>,
        acc: u32,
        bits: u8,
    }
    impl BitPacker {
        fn new() -> Self {
            Self {
                buf: Vec::with_capacity(4096),
                acc: 0,
                bits: 0,
            }
        }
        fn push(&mut self, code: u16, width: u8) {
            self.acc |= u32::from(code) << self.bits;
            self.bits += width;
            while self.bits >= 8 {
                self.buf.push((self.acc & 0xFF) as u8);
                self.acc >>= 8;
                self.bits -= 8;
            }
        }
        fn finish(mut self) -> Vec<u8> {
            if self.bits > 0 {
                self.buf.push((self.acc & 0xFF) as u8);
            }
            self.buf
        }
    }

    out.push(MIN_CODE_SIZE);
    let mut packer = BitPacker::new();
    // Flat open-addressed hash table for fast prefix+byte -> code lookups (8192 slots * 8B = 64 KiB)
    let mut keys = vec![u32::MAX; 8192];
    let mut vals = vec![0u16; 8192];
    let mut next_code = EOI_CODE + 1;
    let mut code_size = MIN_CODE_SIZE + 1;

    packer.push(CLEAR_CODE, code_size);

    if let Some((&first, rest)) = indices.split_first() {
        let mut prefix = u16::from(first);
        for &k in rest {
            let pair_key = (u32::from(prefix) << 8) | u32::from(k);
            let mut slot = ((pair_key.wrapping_mul(2_654_435_761)) >> 19) as usize & 8191;
            let mut found = None;
            loop {
                let entry = keys[slot];
                if entry == u32::MAX {
                    break;
                }
                if entry == pair_key {
                    found = Some(vals[slot]);
                    break;
                }
                slot = (slot + 1) & 8191;
            }

            if let Some(code) = found {
                prefix = code;
            } else {
                packer.push(prefix, code_size);
                if next_code < 4096 {
                    keys[slot] = pair_key;
                    vals[slot] = next_code;
                    if next_code == (1u16 << code_size) && code_size < 12 {
                        code_size += 1;
                    }
                    next_code += 1;
                } else {
                    packer.push(CLEAR_CODE, code_size);
                    keys.fill(u32::MAX);
                    next_code = EOI_CODE + 1;
                    code_size = MIN_CODE_SIZE + 1;
                }
                prefix = u16::from(k);
            }
        }
        packer.push(prefix, code_size);
    }

    packer.push(EOI_CODE, code_size);
    let bytes = packer.finish();
    for chunk in bytes.chunks(255) {
        out.push(chunk.len() as u8);
        out.extend_from_slice(chunk);
    }
    out.push(0); // Block terminator
}

/// Encodes `frames_rgba` (`width x height` RGBA8 buffers) into a standard infinite-loop GIF89a file.
pub fn encode_animated_gif<W: Write>(
    width: u16,
    height: u16,
    delay_cs: u16,
    frames_rgba: &[Vec<u8>],
    mut writer: W,
) -> Result<(), ImageExportError> {
    if width == 0 || height == 0 {
        return Err(ImageExportError::InvalidDimensions(
            u32::from(width),
            u32::from(height),
        ));
    }
    let palette = build_web_palette();
    // GIF89a Header + Logical Screen Descriptor (Global Color Table 256 colors)
    writer.write_all(b"GIF89a")?;
    writer.write_all(&width.to_le_bytes())?;
    writer.write_all(&height.to_le_bytes())?;
    writer.write_all(&[0xF7, 0x00, 0x00])?; // GCT flag=1, color res=7, sorted=0, size=7 (2^(7+1)=256)
    writer.write_all(&palette)?;

    // NETSCAPE 2.0 Application Extension (infinite loop = 0 repeats)
    writer.write_all(&[
        0x21, 0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0', 0x03,
        0x01, 0x00, 0x00, 0x00,
    ])?;

    let expected_len = usize::from(width) * usize::from(height) * 4;
    let mut indices = Vec::with_capacity(usize::from(width) * usize::from(height));
    let mut lzw_buf = Vec::with_capacity(16_384);

    for frame in frames_rgba {
        if frame.len() != expected_len {
            continue;
        }
        quantize_rgba_frame(frame, &mut indices);
        lzw_buf.clear();
        lzw_encode_gif(&indices, &mut lzw_buf);

        // Graphic Control Extension (delay in 1/100s)
        let d = delay_cs.max(2).to_le_bytes();
        writer.write_all(&[0x21, 0xF9, 0x04, 0x04, d[0], d[1], 0x00, 0x00])?;

        // Image Descriptor (full screen, no local color table)
        writer.write_all(&[0x2C, 0x00, 0x00, 0x00, 0x00])?;
        writer.write_all(&width.to_le_bytes())?;
        writer.write_all(&height.to_le_bytes())?;
        writer.write_all(&[0x00])?;

        writer.write_all(&lzw_buf)?;
    }

    writer.write_all(&[0x3B])?; // GIF Trailer
    writer.flush()?;
    Ok(())
}

/// Renders a sequence of `RenderScene` frames on the GPU and writes an Animated GIF file.
#[allow(clippy::too_many_arguments)]
pub fn export_animation_gif_with_device(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    scenes: &[RenderScene],
    camera: &ArcballCamera,
    opts: &DisplayOptions,
    width: u32,
    height: u32,
    fps: u16,
    path: &Path,
) -> Result<(), ImageExportError> {
    let frames = render_scene_frames_rgba_with_device(
        device, queue, scenes, camera, opts, width, height, false,
    )?;
    let w16 =
        u16::try_from(width).map_err(|_| ImageExportError::InvalidDimensions(width, height))?;
    let h16 =
        u16::try_from(height).map_err(|_| ImageExportError::InvalidDimensions(width, height))?;
    let delay_cs = (100u16 / fps.max(1)).max(2);
    let file = File::create(path)?;
    encode_animated_gif(w16, h16, delay_cs, &frames, BufWriter::new(file))
}

/// Renders frames headless (creating a temporary `wgpu` device if outside the UI pass) and saves GIF.
pub fn export_animation_gif_headless(
    scenes: &[RenderScene],
    camera: &ArcballCamera,
    opts: &DisplayOptions,
    width: u32,
    height: u32,
    fps: u16,
    path: &Path,
) -> Result<(), ImageExportError> {
    let (device, queue) = create_headless_device()?;
    export_animation_gif_with_device(
        &device, &queue, scenes, camera, opts, width, height, fps, path,
    )
}

/// Exports frames as lossless RGBA PNG sequence (`<dir>/<stem>_0000.png`, ...).
#[allow(clippy::too_many_arguments)]
pub fn export_png_sequence_with_device(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    scenes: &[RenderScene],
    camera: &ArcballCamera,
    opts: &DisplayOptions,
    width: u32,
    height: u32,
    transparent_bg: bool,
    dir: &Path,
    stem: &str,
) -> Result<usize, ImageExportError> {
    fs::create_dir_all(dir)?;
    let frames = render_scene_frames_rgba_with_device(
        device,
        queue,
        scenes,
        camera,
        opts,
        width,
        height,
        transparent_bg,
    )?;
    for (idx, rgba) in frames.iter().enumerate() {
        let p = dir.join(format!("{stem}_{idx:04}.png"));
        save_rgba_png(&p, width, height, rgba)?;
    }
    Ok(frames.len())
}

/// Pipes raw RGBA GPU frames directly to external `ffmpeg` (if installed on `PATH`) to produce H.264 `.mp4`.
#[allow(clippy::too_many_arguments)]
pub fn export_mp4_with_ffmpeg(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    scenes: &[RenderScene],
    camera: &ArcballCamera,
    opts: &DisplayOptions,
    width: u32,
    height: u32,
    fps: u16,
    path: &Path,
) -> Result<(), ImageExportError> {
    // Ensure even dimensions required by yuv420p H.264
    let w = (width & !1).max(2);
    let h = (height & !1).max(2);
    let frames =
        render_scene_frames_rgba_with_device(device, queue, scenes, camera, opts, w, h, false)?;

    let mut child = Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "rawvideo",
            "-pixel_format",
            "rgba",
            "-video_size",
            &format!("{w}x{h}"),
            "-framerate",
            &fps.max(1).to_string(),
            "-i",
            "-",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;

    if let Some(mut stdin) = child.stdin.take() {
        for frame in &frames {
            stdin.write_all(frame)?;
        }
    }
    let output = child.wait_with_output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(ImageExportError::ExternalEncoder(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_valid_multi_frame_gif89a_stream() {
        let mut f1 = vec![0u8; 32 * 32 * 4];
        let mut f2 = vec![0u8; 32 * 32 * 4];
        for px in f1.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[30, 120, 220, 255]);
        }
        for px in f2.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[220, 60, 40, 255]);
        }
        let mut out = Vec::new();
        encode_animated_gif(32, 32, 5, &[f1, f2], &mut out).unwrap();
        assert!(out.starts_with(b"GIF89a"));
        assert_eq!(out.last().copied(), Some(0x3B));
        assert!(out.len() > 800);
    }
}
