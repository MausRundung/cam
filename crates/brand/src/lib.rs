//! CamCam brand mark, rasterized from the supplied logo artwork so the
//! window, tray, installer and shortcuts all show the same icon.

use std::io::Cursor;
use std::sync::OnceLock;

const LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");

struct Source {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

fn source() -> &'static Source {
    static SOURCE: OnceLock<Source> = OnceLock::new();
    SOURCE.get_or_init(|| {
        let decoder = png::Decoder::new(Cursor::new(LOGO_PNG));
        let mut reader = decoder.read_info().expect("embedded logo header");
        let mut rgba = vec![0; reader.output_buffer_size()];
        let info = reader
            .next_frame(&mut rgba)
            .expect("embedded logo pixels");
        assert_eq!(info.color_type, png::ColorType::Rgba, "logo must be RGBA");
        rgba.truncate(info.buffer_size());
        Source {
            width: info.width as usize,
            height: info.height as usize,
            rgba,
        }
    })
}

/// Renders the mark at `size` pixels square as straight-alpha RGBA. Every
/// output pixel averages the source area it covers, so small sizes stay
/// antialiased without a resampling dependency.
pub fn logo_rgba(size: usize) -> (Vec<u8>, u32, u32) {
    let size = size.max(1);
    let src = source();
    let mut out = vec![0u8; size * size * 4];
    for oy in 0..size {
        let y0 = oy as f64 * src.height as f64 / size as f64;
        let y1 = (oy + 1) as f64 * src.height as f64 / size as f64;
        for ox in 0..size {
            let x0 = ox as f64 * src.width as f64 / size as f64;
            let x1 = (ox + 1) as f64 * src.width as f64 / size as f64;
            let mut weight_sum = 0.0;
            let mut alpha_sum = 0.0;
            let mut color = [0.0f64; 3];
            for sy in y0.floor() as usize..(y1.ceil() as usize).min(src.height) {
                let wy = (y1.min(sy as f64 + 1.0) - y0.max(sy as f64)).max(0.0);
                if wy <= 0.0 {
                    continue;
                }
                for sx in x0.floor() as usize..(x1.ceil() as usize).min(src.width) {
                    let wx = (x1.min(sx as f64 + 1.0) - x0.max(sx as f64)).max(0.0);
                    if wx <= 0.0 {
                        continue;
                    }
                    let weight = wx * wy;
                    let i = (sy * src.width + sx) * 4;
                    let alpha = f64::from(src.rgba[i + 3]);
                    weight_sum += weight;
                    alpha_sum += alpha * weight;
                    for channel in 0..3 {
                        color[channel] += f64::from(src.rgba[i + channel]) * alpha * weight;
                    }
                }
            }
            let o = (oy * size + ox) * 4;
            if alpha_sum > 0.0 {
                for channel in 0..3 {
                    out[o + channel] = (color[channel] / alpha_sum).round() as u8;
                }
            }
            if weight_sum > 0.0 {
                out[o + 3] = (alpha_sum / weight_sum).round() as u8;
            }
        }
    }
    (out, size as u32, size as u32)
}

/// Encodes the icon as a multi-size `.ico`. Entries below 256 px are stored as
/// 32-bit DIBs (what the shell expects for small sizes); 256 px uses PNG.
pub fn ico_bytes(sizes: &[usize]) -> Vec<u8> {
    let images: Vec<(usize, Vec<u8>)> = sizes
        .iter()
        .map(|&size| {
            let data = if size >= 256 {
                let (rgba, width, height) = logo_rgba(size);
                let mut png = Vec::new();
                {
                    let mut encoder = png::Encoder::new(&mut png, width, height);
                    encoder.set_color(png::ColorType::Rgba);
                    encoder.set_depth(png::BitDepth::Eight);
                    let mut writer = encoder.write_header().expect("png header");
                    writer.write_image_data(&rgba).expect("png data");
                }
                png
            } else {
                dib(size)
            };
            (size, data)
        })
        .collect();

    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len();
    for (size, data) in &images {
        let dim = if *size >= 256 { 0 } else { *size as u8 };
        out.push(dim);
        out.push(dim);
        out.push(0);
        out.push(0);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += data.len();
    }
    for (_, data) in &images {
        out.extend_from_slice(data);
    }
    out
}

fn dib(size: usize) -> Vec<u8> {
    let (rgba, _, _) = logo_rgba(size);
    let mask_row = (size.div_ceil(32)) * 4;
    let mask_len = mask_row * size;
    let mut out = Vec::with_capacity(40 + size * size * 4 + mask_len);
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&((size * size * 4) as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);

    for y in (0..size).rev() {
        for x in 0..size {
            let i = (y * size + x) * 4;
            out.push(rgba[i + 2]);
            out.push(rgba[i + 1]);
            out.push(rgba[i]);
            out.push(rgba[i + 3]);
        }
    }
    out.extend(std::iter::repeat_n(0u8, mask_len));
    out
}