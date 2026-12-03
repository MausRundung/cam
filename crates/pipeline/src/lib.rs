use std::f32::consts::PI;

use camcam_core::{Frame, PipelineConfig, UpscaleMode};
use rayon::prelude::*;

pub struct Processor {
    previous: Option<Frame>,
}

impl Processor {
    pub fn new() -> Self {
        Self { previous: None }
    }

    pub fn process(&mut self, input: &Frame, cfg: &PipelineConfig) -> Frame {
        let mut current = input.clone();

        if cfg.spatial && cfg.spatial_strength > 0.001 {
            current = spatial_denoise(&current, cfg.spatial_strength);
        }

        if cfg.temporal {
            if let Some(previous) = &self.previous {
                if previous.width == current.width && previous.height == current.height {
                    current = temporal_blend(previous, &current, cfg.temporal_strength);
                }
            }
        }
        self.previous = Some(current.clone());

        if cfg.sharpen > 0.001 {
            current = sharpen(&current, cfg.sharpen);
        }

        match cfg.upscale {
            UpscaleMode::Off => current,
            UpscaleMode::Lanczos3 => {
                let width = cfg.output_width.max(64);
                let height = ((width as f32 * current.height as f32 / current.width as f32)
                    .round() as u32)
                    .max(36);
                if width == current.width && height == current.height {
                    current
                } else {
                    lanczos3(&current, width, height)
                }
            }
        }
    }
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

fn temporal_blend(previous: &Frame, current: &Frame, strength: f32) -> Frame {
    let s = strength.clamp(0.0, 0.95);
    let rgb: Vec<u8> = current
        .rgb
        .par_iter()
        .zip(previous.rgb.par_iter())
        .map(|(&c, &p)| {
            let cf = c as f32;
            let pf = p as f32;
            let motion = ((pf - cf).abs() - 6.0) / 30.0;
            let w = s * (1.0 - motion.clamp(0.0, 1.0));
            (pf * w + cf * (1.0 - w)).round().clamp(0.0, 255.0) as u8
        })
        .collect();
    Frame {
        width: current.width,
        height: current.height,
        rgb,
    }
}

fn spatial_denoise(frame: &Frame, strength: f32) -> Frame {
    let w = frame.width as isize;
    let h = frame.height as isize;
    let s = strength.clamp(0.0, 1.0);
    let sigma = 3.0 + 30.0 * s;
    let k = 1.0 / (2.0 * sigma * sigma);
    let row_len = frame.width as usize * 3;
    let mut out = frame.rgb.clone();

    out.par_chunks_mut(row_len).enumerate().for_each(|(y, row)| {
        let y = y as isize;
        for x in 0..w {
            let src = ((y * w + x) * 3) as usize;
            let cr = frame.rgb[src] as f32;
            let cg = frame.rgb[src + 1] as f32;
            let cb = frame.rgb[src + 2] as f32;
            let mut sr = 0.0f32;
            let mut sg = 0.0f32;
            let mut sb = 0.0f32;
            let mut sw = 0.0f32;

            for dy in -1..=1 {
                for dx in -1..=1 {
                    let xx = (x + dx).clamp(0, w - 1);
                    let yy = (y + dy).clamp(0, h - 1);
                    let j = ((yy * w + xx) * 3) as usize;
                    let pr = frame.rgb[j] as f32;
                    let pg = frame.rgb[j + 1] as f32;
                    let pb = frame.rgb[j + 2] as f32;
                    let dr = pr - cr;
                    let dg = pg - cg;
                    let db = pb - cb;
                    let spatial = if dx == 0 && dy == 0 {
                        3.0
                    } else if dx == 0 || dy == 0 {
                        2.0
                    } else {
                        1.0
                    };
                    let range = 1.0 / (1.0 + (dr * dr + dg * dg + db * db) * k);
                    let weight = spatial * range;
                    sr += pr * weight;
                    sg += pg * weight;
                    sb += pb * weight;
                    sw += weight;
                }
            }

            if sw > 0.0 {
                let dst = (x * 3) as usize;
                row[dst] = (sr / sw).round().clamp(0.0, 255.0) as u8;
                row[dst + 1] = (sg / sw).round().clamp(0.0, 255.0) as u8;
                row[dst + 2] = (sb / sw).round().clamp(0.0, 255.0) as u8;
            }
        }
    });

    Frame {
        width: frame.width,
        height: frame.height,
        rgb: out,
    }
}

fn sharpen(frame: &Frame, amount: f32) -> Frame {
    let a = amount.clamp(0.0, 1.0) * 1.6;
    if a <= 0.001 {
        return frame.clone();
    }
    let w = frame.width as isize;
    let h = frame.height as isize;
    let row_len = frame.width as usize * 3;
    let mut out = frame.rgb.clone();

    out.par_chunks_mut(row_len).enumerate().for_each(|(y, row)| {
        let y = y as isize;
        for x in 0..w {
            let src = ((y * w + x) * 3) as usize;
            let dst = (x * 3) as usize;
            let up = (((y - 1).clamp(0, h - 1) * w + x) * 3) as usize;
            let down = (((y + 1).clamp(0, h - 1) * w + x) * 3) as usize;
            let left = ((y * w + (x - 1).clamp(0, w - 1)) * 3) as usize;
            let right = ((y * w + (x + 1).clamp(0, w - 1)) * 3) as usize;

            for c in 0..3 {
                let cur = frame.rgb[src + c] as f32;
                let blur = (cur * 4.0
                    + frame.rgb[up + c] as f32
                    + frame.rgb[down + c] as f32
                    + frame.rgb[left + c] as f32
                    + frame.rgb[right + c] as f32)
                    / 8.0;
                row[dst + c] = (cur + (cur - blur) * a).round().clamp(0.0, 255.0) as u8;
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

fn lanczos3(src: &Frame, out_w: u32, out_h: u32) -> Frame {
    let sw = src.width as usize;
    let sh = src.height as usize;
    let ow = out_w as usize;
    let oh = out_h as usize;

    let x_table = axis_table(sw, ow);
    let y_table = axis_table(sh, oh);
    let mut tmp = vec![0.0f32; ow * sh * 3];

    tmp.par_chunks_mut(ow * 3).enumerate().for_each(|(y, row)| {
        let source_row = y * sw * 3;
        for (ox, (base, weights)) in x_table.iter().enumerate() {
            let mut sum = [0.0f32; 3];
            for (tap, weight) in weights.iter().enumerate() {
                if weight.abs() < 1e-6 {
                    continue;
                }
                let sx = (base + tap as isize - 2).clamp(0, sw as isize - 1) as usize;
                let i = source_row + sx * 3;
                sum[0] += src.rgb[i] as f32 * weight;
                sum[1] += src.rgb[i + 1] as f32 * weight;
                sum[2] += src.rgb[i + 2] as f32 * weight;
            }
            let o = ox * 3;
            row[o] = sum[0];
            row[o + 1] = sum[1];
            row[o + 2] = sum[2];
        }
    });

    let mut out = Frame::new(out_w, out_h);
    out.rgb.par_chunks_mut(ow * 3).enumerate().for_each(|(oy, row)| {
        let (base, weights) = &y_table[oy];
        for ox in 0..ow {
            let mut sum = [0.0f32; 3];
            for (tap, weight) in weights.iter().enumerate() {
                if weight.abs() < 1e-6 {
                    continue;
                }
                let sy = (base + tap as isize - 2).clamp(0, sh as isize - 1) as usize;
                let i = (sy * ow + ox) * 3;
                sum[0] += tmp[i] * weight;
                sum[1] += tmp[i + 1] * weight;
                sum[2] += tmp[i + 2] * weight;
            }
            let o = ox * 3;
            row[o] = sum[0].round().clamp(0.0, 255.0) as u8;
            row[o + 1] = sum[1].round().clamp(0.0, 255.0) as u8;
            row[o + 2] = sum[2].round().clamp(0.0, 255.0) as u8;
        }
    });

    out
}

fn axis_table(src: usize, dst: usize) -> Vec<(isize, [f32; 6])> {
    let scale = src as f32 / dst as f32;
    let mut table = Vec::with_capacity(dst);
    for o in 0..dst {
        let center = (o as f32 + 0.5) * scale - 0.5;
        let base = center.floor() as isize;
        let mut weights = [0.0f32; 6];
        let mut sum = 0.0f32;
        for tap in -2..=3 {
            let weight = lanczos(center - (base + tap) as f32);
            weights[(tap + 2) as usize] = weight;
            sum += weight;
        }
        if sum.abs() > 1e-6 {
            for weight in &mut weights {
                *weight /= sum;
            }
        }
        table.push((base, weights));
    }
    table
}
