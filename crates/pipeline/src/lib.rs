use std::f32::consts::PI;

use camcam_core::{
    ComposeConfig, ComposeCorner, Frame, OverlayFrame, PipelineConfig, UpscaleMode,
};
use rayon::prelude::*;

const LANCZOS_Q: i32 = 14;
const LANCZOS_ONE: i32 = 1 << LANCZOS_Q;
const LANCZOS_HALF: i32 = LANCZOS_ONE / 2;

struct LanczosTables {
    sw: usize,
    sh: usize,
    ow: usize,
    oh: usize,
    x: Vec<(isize, [i16; 6])>,
    y: Vec<(isize, [i16; 6])>,
}

pub struct Processor {
    previous: Option<Frame>,
    lanczos_tmp: Vec<u8>,
    lanczos_tables: Option<LanczosTables>,
    spatial_lut: Option<(u32, Vec<u16>)>,
}

impl Processor {
    pub fn new() -> Self {
        Self {
            previous: None,
            lanczos_tmp: Vec::new(),
            lanczos_tables: None,
            spatial_lut: None,
        }
    }

    pub fn process(
        &mut self,
        input: &Frame,
        cfg: &PipelineConfig,
        compose: Option<(&OverlayFrame<'_>, ComposeConfig)>,
    ) -> Frame {
        let mut current = if cfg.spatial && cfg.spatial_strength > 0.001 {
            spatial_denoise(input, cfg.spatial_strength, &mut self.spatial_lut)
        } else {
            input.clone()
        };

        if cfg.temporal {
            if let Some(previous) = &self.previous {
                if previous.width == current.width && previous.height == current.height {
                    current = temporal_blend(previous, &current, cfg.temporal_strength);
                }
            }
            self.previous = Some(current.clone());
        } else {
            self.previous = None;
        }

        if cfg.sharpen > 0.001 {
            current = sharpen(&current, cfg.sharpen);
        }

        let out = match cfg.upscale {
            UpscaleMode::Off => current,
            UpscaleMode::Lanczos3 => {
                let width = cfg.output_width.max(64);
                let height = ((width as f32 * current.height as f32 / current.width as f32)
                    .round() as u32)
                    .max(36);
                if width == current.width && height == current.height {
                    current
                } else {
                    lanczos3(
                        &current,
                        width,
                        height,
                        &mut self.lanczos_tmp,
                        &mut self.lanczos_tables,
                    )
                }
            }
        };
        let out = if cfg.flip_horizontal || cfg.flip_vertical {
            flip(&out, cfg.flip_horizontal, cfg.flip_vertical)
        } else {
            out
        };
        match compose {
            Some((base, settings)) => composite(&out, base, &settings),
            None => out,
        }
    }
}

fn flip(frame: &Frame, horizontal: bool, vertical: bool) -> Frame {
    let w = frame.width as usize;
    let h = frame.height as usize;
    let row_len = w * 3;
    let mut out = vec![0u8; frame.rgb.len()];
    out.par_chunks_mut(row_len).enumerate().for_each(|(y, row)| {
        let source_y = if vertical { h - 1 - y } else { y };
        let source = &frame.rgb[source_y * row_len..source_y * row_len + row_len];
        if horizontal {
            for x in 0..w {
                let source_x = (w - 1 - x) * 3;
                row[x * 3..x * 3 + 3].copy_from_slice(&source[source_x..source_x + 3]);
            }
        } else {
            row.copy_from_slice(source);
        }
    });
    Frame {
        width: frame.width,
        height: frame.height,
        rgb: out,
    }
}

fn composite(camera: &Frame, base: &OverlayFrame<'_>, cfg: &ComposeConfig) -> Frame {
    let w = camera.width as usize;
    let h = camera.height as usize;
    let bw = base.width as usize;
    let bh = base.height as usize;

    let scale = (w as f32 / bw.max(1) as f32).min(h as f32 / bh.max(1) as f32);
    let draw_w = (bw as f32 * scale).max(1.0);
    let draw_h = (bh as f32 * scale).max(1.0);
    let base_x = (w as f32 - draw_w) * 0.5;
    let base_y = (h as f32 - draw_h) * 0.5;

    let inset = cfg.inset.clamp(0.12, 0.5);
    let inset_w = (w as f32 * inset).round().max(64.0);
    let inset_h = (inset_w * h as f32 / w as f32).round().max(36.0);
    let margin = (w as f32 * 0.022).round().max(6.0);
    let (inset_x, inset_y) = match cfg.corner {
        ComposeCorner::TopLeft => (margin, margin),
        ComposeCorner::TopRight => (w as f32 - inset_w - margin, margin),
        ComposeCorner::BottomLeft => (margin, h as f32 - inset_h - margin),
        ComposeCorner::BottomRight => (
            w as f32 - inset_w - margin,
            h as f32 - inset_h - margin,
        ),
    };
    let radius = (w as f32 / 95.0).max(8.0);
    let border = (w as f32 / 600.0).max(1.5);
    let center_x = inset_x + inset_w * 0.5;
    let center_y = inset_y + inset_h * 0.5;

    let background = [0x0Eu8, 0x0E, 0x10];
    let border_rgb = [0x36u8, 0x36, 0x3D];

    let mut out = Frame::new(camera.width, camera.height);
    out.rgb
        .par_chunks_mut(w * 3)
        .enumerate()
        .for_each(|(y, row)| {
            for x in 0..w {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let mut color = background;

                let in_base = px >= base_x
                    && py >= base_y
                    && px < base_x + draw_w
                    && py < base_y + draw_h;
                if in_base {
                    let u = (px - base_x) / draw_w;
                    let v = (py - base_y) / draw_h;
                    color = sample_rgba(base.rgba, bw, bh, u, v);
                }

                let qx = (px - center_x).abs() - (inset_w * 0.5 - radius);
                let qy = (py - center_y).abs() - (inset_h * 0.5 - radius);
                let distance = qx.max(0.0).hypot(qy.max(0.0)) - radius;
                if distance <= 0.0 {
                    let u = (px - inset_x) / inset_w;
                    let v = (py - inset_y) / inset_h;
                    color = sample_rgb(&camera.rgb, w, h, u, v);
                } else if distance <= border {
                    color = border_rgb;
                }

                let at = x * 3;
                row[at] = color[0];
                row[at + 1] = color[1];
                row[at + 2] = color[2];
            }
        });
    out
}

fn sample_rgb(rgb: &[u8], w: usize, h: usize, u: f32, v: f32) -> [u8; 3] {
    if w == 0 || h == 0 {
        return [0, 0, 0];
    }
    let fx = (u.clamp(0.0, 1.0) * (w - 1) as f32).clamp(0.0, (w - 1) as f32);
    let fy = (v.clamp(0.0, 1.0) * (h - 1) as f32).clamp(0.0, (h - 1) as f32);
    let x0 = fx.floor() as usize;
    let y0 = fy.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let at = |x: usize, y: usize, c: usize| rgb[(y * w + x) * 3 + c] as f32;
    let mut out = [0u8; 3];
    for c in 0..3 {
        let top = at(x0, y0, c) * (1.0 - tx) + at(x1, y0, c) * tx;
        let bottom = at(x0, y1, c) * (1.0 - tx) + at(x1, y1, c) * tx;
        out[c] = (top * (1.0 - ty) + bottom * ty).round().clamp(0.0, 255.0) as u8;
    }
    out
}

fn sample_rgba(rgba: &[u8], w: usize, h: usize, u: f32, v: f32) -> [u8; 3] {
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return [0, 0, 0];
    }
    let fx = (u.clamp(0.0, 1.0) * (w - 1) as f32).clamp(0.0, (w - 1) as f32);
    let fy = (v.clamp(0.0, 1.0) * (h - 1) as f32).clamp(0.0, (h - 1) as f32);
    let x0 = fx.floor() as usize;
    let y0 = fy.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let at = |x: usize, y: usize, c: usize| rgba[(y * w + x) * 4 + c] as f32;
    let mut out = [0u8; 3];
    for c in 0..3 {
        let top = at(x0, y0, c) * (1.0 - tx) + at(x1, y0, c) * tx;
        let bottom = at(x0, y1, c) * (1.0 - tx) + at(x1, y1, c) * tx;
        out[c] = (top * (1.0 - ty) + bottom * ty).round().clamp(0.0, 255.0) as u8;
    }
    out
}

/// Simulated 16:9 live view with noise, motion, a fine ring and a grayscale ramp.
pub fn test_pattern(width: u32, height: u32, phase: f32, noise: f32) -> Frame {
    let w = width as usize;
    let h = height as usize;
    let fw = width as f32;
    let fh = height as f32;
    let mut frame = Frame::new(width, height);

    let ring_cx = fw * 0.5;
    let ring_cy = fh * 0.5;
    let ring_r = fw.min(fh) * 0.19 + (phase * 1.7).sin() * 5.0;

    let blobs = [
        (
            fw * (0.24 + 0.10 * (phase * 0.9).sin()),
            fh * (0.42 + 0.08 * (phase * 1.3).cos()),
            fw.min(fh) * 0.17,
            (0xDEu8, 0x00u8, 0x78u8),
        ),
        (
            fw * (0.76 + 0.08 * (phase * 1.1).cos()),
            fh * (0.36 + 0.10 * (phase * 0.7).sin()),
            fw.min(fh) * 0.14,
            (0x37u8, 0x58u8, 0xFFu8),
        ),
        (
            fw * (0.58 + 0.12 * (phase * 0.8).sin()),
            fh * (0.72 + 0.06 * (phase * 1.9).cos()),
            fw.min(fh) * 0.12,
            (0x4Fu8, 0xAAu8, 0x34u8),
        ),
    ];
    let bars = [
        (222u8, 0u8, 120u8),
        (55, 88, 255),
        (255, 196, 37),
        (79, 170, 52),
        (0, 200, 220),
        (245, 245, 245),
    ];
    let frame_index = (phase * 30.0) as u32;
    let ramp_start = h.saturating_sub(22);

    frame
        .rgb
        .par_chunks_mut(w * 3)
        .enumerate()
        .for_each(|(y, row)| {
            let fy = y as f32;
            let t = fy / fh;
            for x in 0..w {
                let fx = x as f32;
                let mut r = 9.0 + 9.0 * t;
                let mut g = 11.0 + 7.0 * t;
                let mut b = 18.0 + 20.0 * t;

                if x % 56 < 1 || y % 56 < 1 {
                    r += 5.0;
                    g += 5.0;
                    b += 7.0;
                }

                for &(cx, cy, rad, (br, bg, bb)) in &blobs {
                    let dx = fx - cx;
                    let dy = fy - cy;
                    let d2 = dx * dx + dy * dy;
                    let rr = rad * rad;
                    if d2 < rr {
                        let f = 1.0 - d2 / rr;
                        let a = f * f;
                        r += br as f32 * a;
                        g += bg as f32 * a;
                        b += bb as f32 * a;
                    }
                }

                let dx = fx - ring_cx;
                let dy = fy - ring_cy;
                let d = (dx * dx + dy * dy).sqrt();
                let ring = (1.0 - ((d - ring_r).abs() / 2.2)).max(0.0);
                r += 235.0 * ring;
                g += 235.0 * ring;
                b += 240.0 * ring;
                if d < 2.5 {
                    r = 250.0;
                    g = 250.0;
                    b = 255.0;
                }
                if (dx.abs() < 1.0 && dy.abs() < 40.0) || (dy.abs() < 1.0 && dx.abs() < 60.0) {
                    r += 60.0;
                    g += 60.0;
                    b += 60.0;
                }

                if x >= 16 && x < 16 + 6 * 24 && y >= 16 && y < 32 {
                    let bar = ((x - 16) / 24).min(5);
                    let (br, bg, bb) = bars[bar];
                    r = br as f32;
                    g = bg as f32;
                    b = bb as f32;
                }

                if y >= ramp_start {
                    let v = (fx / (fw - 1.0) * 255.0).clamp(0.0, 255.0);
                    r = v;
                    g = v;
                    b = v;
                }

                if noise > 0.0 {
                    let n = (hash3(
                        x as u32 ^ 0x9E37_79B9,
                        y as u32 ^ 0x85EB_CA6B,
                        frame_index,
                    ) as f32
                        / u32::MAX as f32
                        - 0.5)
                        * noise
                        * 110.0;
                    r += n;
                    g += n;
                    b += n;
                }

                let i = x * 3;
                row[i] = r.round().clamp(0.0, 255.0) as u8;
                row[i + 1] = g.round().clamp(0.0, 255.0) as u8;
                row[i + 2] = b.round().clamp(0.0, 255.0) as u8;
            }
        });

    frame
}

fn hash3(mut x: u32, mut y: u32, mut z: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    y ^= y >> 16;
    y = y.wrapping_mul(0x846C_A68B);
    y ^= y >> 16;
    z ^= z >> 15;
    z = z.wrapping_mul(0x2C1B_3C6D);
    z ^= z >> 12;
    let mut h = x ^ y ^ z;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    h
}

const fn motion_table() -> [u16; 256] {
    let mut table = [0u16; 256];
    let mut i = 0;
    while i < 256 {
        let excess = if i > 6 { i - 6 } else { 0 };
        let motion = excess * 256 / 30;
        table[i] = if motion > 256 { 256 } else { motion as u16 };
        i += 1;
    }
    table
}

static MOTION: [u16; 256] = motion_table();

fn temporal_blend(previous: &Frame, current: &Frame, strength: f32) -> Frame {
    let s = (strength.clamp(0.0, 0.95) * 256.0).round() as u32;
    let rgb: Vec<u8> = current
        .rgb
        .par_iter()
        .zip(previous.rgb.par_iter())
        .map(|(&c, &p)| {
            let motion = MOTION[p.abs_diff(c) as usize] as u32;
            let w = (s * (256 - motion)) >> 8;
            ((p as u32 * w + c as u32 * (256 - w) + 128) >> 8) as u8
        })
        .collect();
    Frame {
        width: current.width,
        height: current.height,
        rgb,
    }
}

fn spatial_lut(strength: f32, cache: &mut Option<(u32, Vec<u16>)>) -> &[u16] {
    let key = strength.clamp(0.0, 1.0).to_bits();
    let rebuild = cache.as_ref().is_none_or(|(cached, _)| *cached != key);
    if rebuild {
        let s = f32::from_bits(key);
        let sigma = 3.0 + 30.0 * s;
        let k = 1.0 / (2.0 * sigma * sigma);
        let mut table = vec![0u16; 65536];
        for (distance, slot) in table.iter_mut().enumerate() {
            *slot = (256.0 / (1.0 + distance as f32 * k))
                .round()
                .clamp(0.0, 256.0) as u16;
        }
        *cache = Some((key, table));
    }
    &cache.as_ref().expect("table was built above").1
}

fn spatial_denoise(frame: &Frame, strength: f32, cache: &mut Option<(u32, Vec<u16>)>) -> Frame {
    let w = frame.width as usize;
    let h = frame.height as usize;
    let row_len = w * 3;
    let src = &frame.rgb;
    let lut = spatial_lut(strength, cache);
    let mut out = vec![0u8; src.len()];

    out.par_chunks_mut(row_len)
        .enumerate()
        .for_each(|(y, row)| {
            let y_prev = y.saturating_sub(1);
            let y_next = (y + 1).min(h - 1);
            let rows = [
                &src[y_prev * row_len..y_prev * row_len + row_len],
                &src[y * row_len..y * row_len + row_len],
                &src[y_next * row_len..y_next * row_len + row_len],
            ];

            for x in 0..w {
                let center_x = x * 3;
                let cr = rows[1][center_x] as i32;
                let cg = rows[1][center_x + 1] as i32;
                let cb = rows[1][center_x + 2] as i32;
                let mut sr = 0u32;
                let mut sg = 0u32;
                let mut sb = 0u32;
                let mut sw = 0u32;

                for dy in 0..3usize {
                    for dx in 0..3usize {
                        let xx = (x as isize + dx as isize - 1).clamp(0, w as isize - 1) as usize;
                        let source = &rows[dy][xx * 3..xx * 3 + 3];
                        let pr = source[0] as i32;
                        let pg = source[1] as i32;
                        let pb = source[2] as i32;
                        let dr = pr - cr;
                        let dg = pg - cg;
                        let db = pb - cb;
                        let distance = (dr * dr + dg * dg + db * db).min(65535) as usize;
                        let spatial = match (dx, dy) {
                            (1, 1) => 3u32,
                            (0, 1) | (2, 1) | (1, 0) | (1, 2) => 2,
                            _ => 1,
                        };
                        let weight = spatial * lut[distance] as u32;
                        sr += pr as u32 * weight;
                        sg += pg as u32 * weight;
                        sb += pb as u32 * weight;
                        sw += weight;
                    }
                }

                let reciprocal = (65536 + sw / 2) / sw;
                row[center_x] = ((sr * reciprocal) >> 16).min(255) as u8;
                row[center_x + 1] = ((sg * reciprocal) >> 16).min(255) as u8;
                row[center_x + 2] = ((sb * reciprocal) >> 16).min(255) as u8;
            }
        });

    Frame {
        width: frame.width,
        height: frame.height,
        rgb: out,
    }
}

fn sharpen(frame: &Frame, amount: f32) -> Frame {
    let a = (amount.clamp(0.0, 1.0) * 1.6 * 256.0).round() as i32;
    if a == 0 {
        return frame.clone();
    }
    let w = frame.width as usize;
    let h = frame.height as usize;
    let row_len = w * 3;
    let src = &frame.rgb;
    let mut out = vec![0u8; src.len()];

    out.par_chunks_mut(row_len)
        .enumerate()
        .for_each(|(y, row)| {
            let up = y.saturating_sub(1) * row_len;
            let down = (y + 1).min(h - 1) * row_len;
            let here = y * row_len;
            for x in 0..w {
                let left = x.saturating_sub(1) * 3;
                let right = (x + 1).min(w - 1) * 3;
                let center = x * 3;
                for c in 0..3 {
                    let cur = src[here + center + c] as i32;
                    let blur = (cur * 4
                        + src[up + center + c] as i32
                        + src[down + center + c] as i32
                        + src[here + left + c] as i32
                        + src[here + right + c] as i32
                        + 4)
                        >> 3;
                    let value = cur + (((cur - blur) * a) >> 8);
                    row[center + c] = value.clamp(0, 255) as u8;
                }
            }
        });

    Frame {
        width: frame.width,
        height: frame.height,
        rgb: out,
    }
}

fn lanczos(x: f32) -> f32 {
    let ax = x.abs();
    if ax < 1e-5 {
        1.0
    } else if ax >= 3.0 {
        0.0
    } else {
        let px = PI * x;
        (3.0 * px.sin() * (px / 3.0).sin()) / (px * px)
    }
}

fn lanczos3(
    src: &Frame,
    out_w: u32,
    out_h: u32,
    tmp: &mut Vec<u8>,
    tables: &mut Option<LanczosTables>,
) -> Frame {
    let sw = src.width as usize;
    let sh = src.height as usize;
    let ow = out_w as usize;
    let oh = out_h as usize;

    let rebuild = match tables {
        Some(cache) => cache.sw != sw || cache.sh != sh || cache.ow != ow || cache.oh != oh,
        None => true,
    };
    if rebuild {
        *tables = Some(LanczosTables {
            sw,
            sh,
            ow,
            oh,
            x: axis_table(sw, ow),
            y: axis_table(sh, oh),
        });
    }
    let cache = tables.as_ref().expect("tables were built above");
    let x_table = &cache.x;
    let y_table = &cache.y;

    let needed = ow * sh * 3;
    if tmp.len() < needed {
        tmp.resize(needed, 0);
    }
    let tmp = &mut tmp[..needed];

    // Horizontal pass: contiguous reads and writes per source row.
    tmp.par_chunks_mut(ow * 3).enumerate().for_each(|(y, row)| {
        let source_row = y * sw * 3;
        for (ox, (base, weights)) in x_table.iter().enumerate() {
            let mut sum = [0i32; 3];
            for (tap, weight) in weights.iter().enumerate() {
                let weight = *weight as i32;
                if weight == 0 {
                    continue;
                }
                let sx = (base + tap as isize - 2).clamp(0, sw as isize - 1) as usize;
                let i = source_row + sx * 3;
                sum[0] += src.rgb[i] as i32 * weight;
                sum[1] += src.rgb[i + 1] as i32 * weight;
                sum[2] += src.rgb[i + 2] as i32 * weight;
            }
            let o = ox * 3;
            row[o] = ((sum[0] + LANCZOS_HALF) >> LANCZOS_Q).clamp(0, 255) as u8;
            row[o + 1] = ((sum[1] + LANCZOS_HALF) >> LANCZOS_Q).clamp(0, 255) as u8;
            row[o + 2] = ((sum[2] + LANCZOS_HALF) >> LANCZOS_Q).clamp(0, 255) as u8;
        }
    });

    // Vertical pass: accumulate whole source rows so the six taps stream
    // through cache instead of being gathered column by column.
    let stride = ow * 3;
    let mut out = Frame::new(out_w, out_h);
    out.rgb
        .par_chunks_mut(stride)
        .enumerate()
        .map_init(|| vec![0i32; stride], |acc, (oy, row)| {
            let (base, weights) = &y_table[oy];
            acc.fill(0);
            for (tap, weight) in weights.iter().enumerate() {
                let weight = *weight as i32;
                if weight == 0 {
                    continue;
                }
                let sy = (base + tap as isize - 2).clamp(0, sh as isize - 1) as usize;
                let source = &tmp[sy * stride..(sy + 1) * stride];
                for (a, s) in acc.iter_mut().zip(source) {
                    *a += *s as i32 * weight;
                }
            }
            for (dst, a) in row.iter_mut().zip(acc.iter()) {
                *dst = ((a + LANCZOS_HALF) >> LANCZOS_Q).clamp(0, 255) as u8;
            }
        })
        .for_each(|_| {});

    out
}

fn axis_table(src: usize, dst: usize) -> Vec<(isize, [i16; 6])> {
    let scale = src as f32 / dst as f32;
    let mut table = Vec::with_capacity(dst);
    for o in 0..dst {
        let center = (o as f32 + 0.5) * scale - 0.5;
        let base = center.floor() as isize;
        let mut weights = [0i16; 6];
        let mut raw = [0.0f32; 6];
        let mut sum = 0.0f32;
        for tap in -2..=3 {
            let weight = lanczos(center - (base + tap) as f32);
            raw[(tap + 2) as usize] = weight;
            sum += weight;
        }
        if sum.abs() > 1e-6 {
            let mut total = 0i32;
            for (index, weight) in weights.iter_mut().enumerate() {
                let fixed = (raw[index] / sum * LANCZOS_ONE as f32).round() as i32;
                *weight = fixed.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                total += *weight as i32;
            }
            weights[5] = (weights[5] as i32 + (LANCZOS_ONE - total))
                .clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        }
        table.push((base, weights));
    }
    table
}