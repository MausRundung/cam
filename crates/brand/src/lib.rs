//! CamCam app icon drawn in code, so the window, tray and installer all show
//! the same mark without shipping image assets.

/// Renders the icon at `size` pixels square as RGBA, with a rounded-square
/// alpha mask. Geometry is designed at 256 px and scaled with `size`.
pub fn logo_rgba(size: usize) -> (Vec<u8>, u32, u32) {
    let mut rgba = vec![0u8; size * size * 4];
    let scale = size as f32 / 256.0;
    let half = size as f32 / 2.0;
    let reach = half - 5.0 * scale;
    let corner = 54.0 * scale;
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5 - half;
            let py = y as f32 + 0.5 - half;
            let qx = px.abs() - (reach - corner);
            let qy = py.abs() - (reach - corner);
            let outside = qx.max(0.0).hypot(qy.max(0.0));
            let inside = qx.max(qy).min(0.0);
            let distance = outside + inside - corner;
            let coverage = (0.75 * scale - distance).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }

            let radial = (px * px + py * py).sqrt();
            let mut color = [0x14u8, 0x14, 0x16];
            let ring = (1.0 - (radial - 74.0 * scale).abs() / (8.0 * scale)).clamp(0.0, 1.0);
            if ring > 0.0 {
                color = blend(color, [0xDE, 0x00, 0x78], ring);
            }
            if radial < 27.0 * scale {
                color = [0x37, 0x58, 0xFF];
            } else if radial < 31.0 * scale {
                let edge = (31.0 * scale - radial) / (4.0 * scale);
                color = blend([0x14, 0x14, 0x16], [0x37, 0x58, 0xFF], edge);
            }
            let glint = if (px + 26.0 * scale).hypot(py + 26.0 * scale) < 7.0 * scale {
                0.85
            } else {
                0.0
            };
            if glint > 0.0 {
                color = blend(color, [0xF4, 0xF4, 0xF5], glint);
            }

            let i = (y * size + x) * 4;
            rgba[i] = color[0];
            rgba[i + 1] = color[1];
            rgba[i + 2] = color[2];
            rgba[i + 3] = (coverage * 255.0) as u8;
        }
    }
    (rgba, size as u32, size as u32)
}

fn blend(base: [u8; 3], tint: [u8; 3], amount: f32) -> [u8; 3] {
    let amount = amount.clamp(0.0, 1.0);
    let mix = |a: u8, b: u8| {
        (a as f32 * (1.0 - amount) + b as f32 * amount)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [
        mix(base[0], tint[0]),
        mix(base[1], tint[1]),
        mix(base[2], tint[2]),
    ]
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
