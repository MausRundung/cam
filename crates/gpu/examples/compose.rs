//! Renders the camera-in-the-corner layout on CPU and GPU and compares them.
//! Writes %TEMP%\camcam-compose-cpu.png and camcam-compose-gpu.png.

use std::time::Instant;

use camcam_core::{ComposeConfig, ComposeCorner, OverlayFrame, PipelineConfig};
use camcam_gpu::GpuPipeline;
use camcam_pipeline::{Processor, test_pattern};

fn desktop(width: u32, height: u32) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let mut rgba = vec![0u8; w * h * 4];
    let mut put = |x: usize, y: usize, color: [u8; 4]| {
        let at = (y * w + x) * 4;
        rgba[at..at + 4].copy_from_slice(&color);
    };
    for y in 0..h {
        for x in 0..w {
            let shade = 18 + ((x + y) % 40) as u8;
            put(x, y, [shade, shade, shade + 4, 255]);
        }
    }
    for y in 0..64 {
        for x in 0..w {
            put(x, y, [32, 32, 36, 255]);
        }
    }
    for y in 64..h {
        for x in 0..280 {
            put(x, y, [24, 24, 28, 255]);
        }
    }
    let cards: [(usize, usize, usize, usize, [u8; 4]); 5] = [
        (320, 110, 420, 240, [58, 88, 255, 255]),
        (780, 110, 420, 240, [222, 0, 120, 255]),
        (1240, 110, 380, 240, [79, 170, 52, 255]),
        (320, 400, 640, 300, [46, 46, 54, 255]),
        (1000, 400, 620, 300, [46, 46, 54, 255]),
    ];
    for (x0, y0, cw, ch, color) in cards {
        for y in y0..(y0 + ch).min(h) {
            for x in x0..(x0 + cw).min(w) {
                put(x, y, color);
            }
        }
    }
    // Asymmetric marker for mirror checks.
    for y in 760..900 {
        for x in 1560..1700 {
            put(x, y, [245, 181, 66, 255]);
        }
    }
    rgba
}

fn save(frame: &camcam_core::Frame, name: &str) {
    let image =
        image::RgbImage::from_raw(frame.width, frame.height, frame.rgb.clone()).expect("rgb image");
    let path = std::env::temp_dir().join(name);
    image.save(&path).expect("save png");
    println!("wrote {}", path.display());
}

fn main() {
    let raw = test_pattern(1056, 594, 0.0, 0.0);
    let (base_w, base_h) = (1920, 1080);
    let base = desktop(base_w, base_h);
    let overlay = OverlayFrame {
        width: base_w,
        height: base_h,
        rgba: &base,
    };
    let compose = ComposeConfig {
        corner: ComposeCorner::BottomRight,
        inset: 0.26,
    };
    let cfg = PipelineConfig::default();

    let mut cpu = Processor::new();
    let cpu_out = cpu.process(&raw, &cfg, Some((&overlay, compose)));
    save(&cpu_out, "camcam-compose-cpu.png");

    let mut gpu = GpuPipeline::new().expect("GPU pipeline");
    println!("adapter: {}", gpu.adapter_name());
    gpu.process(&raw, &cfg, Some((&overlay, compose)))
        .expect("warm-up");
    let started = Instant::now();
    let mut gpu_out = camcam_core::Frame::new(1, 1);
    for _ in 0..10 {
        gpu_out = gpu
            .process(&raw, &cfg, Some((&overlay, compose)))
            .expect("gpu compose");
    }
    println!(
        "gpu compose {:.2} ms/frame",
        started.elapsed().as_secs_f64() * 100.0
    );
    save(&gpu_out, "camcam-compose-gpu.png");

    let mut total = 0u64;
    let mut max = 0u32;
    for (a, b) in cpu_out.rgb.iter().zip(&gpu_out.rgb) {
        let diff = a.abs_diff(*b) as u32;
        total += diff as u64;
        max = max.max(diff);
    }
    println!(
        "mean diff {:.3}, max {max}",
        total as f64 / cpu_out.rgb.len() as f64
    );

    let mut flipped = cfg.clone();
    flipped.flip_horizontal = true;
    let flipped_out = gpu
        .process(&raw, &flipped, Some((&overlay, compose)))
        .expect("flipped compose");
    save(&flipped_out, "camcam-compose-flipped.png");
}
