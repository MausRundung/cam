use std::time::Instant;

use camcam_core::{Frame, PipelineConfig};
use camcam_gpu::GpuPipeline;
use camcam_pipeline::Processor;

fn load(path: &str) -> Frame {
    let bytes = std::fs::read(path).expect("read jpeg");
    let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
        .expect("decode jpeg")
        .to_rgb8();
    let (width, height) = decoded.dimensions();
    let cropped = ((width as f32 * 9.0 / 16.0).round() as u32).max(2) & !1;
    if height > cropped {
        let top = ((height - cropped) / 2) & !1;
        let image = image::imageops::crop_imm(&decoded, 0, top, width, cropped).to_image();
        Frame {
            width,
            height: cropped,
            rgb: image.into_raw(),
        }
    } else {
        Frame {
            width,
            height,
            rgb: decoded.into_raw(),
        }
    }
}

fn main() {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| std::env::temp_dir().join("camcam-live.jpg").display().to_string());
    let frame = load(&path);
    println!("source {}x{}", frame.width, frame.height);
    let cfg = PipelineConfig::default();

    let mut cpu = Processor::new();
    cpu.process(&frame, &cfg, None);
    let started = Instant::now();
    let mut cpu_out = Frame::new(1, 1);
    for _ in 0..10 {
        cpu_out = cpu.process(&frame, &cfg, None);
    }
    let cpu_ms = started.elapsed().as_secs_f64() * 100.0;

    let mut gpu = GpuPipeline::new().expect("GPU pipeline");
    println!("adapter: {}", gpu.adapter_name());
    gpu.process(&frame, &cfg, None).expect("gpu warm-up");
    let started = Instant::now();
    let mut gpu_out = Frame::new(1, 1);
    for _ in 0..10 {
        gpu_out = gpu.process(&frame, &cfg, None).expect("gpu frame");
    }
    let gpu_ms = started.elapsed().as_secs_f64() * 100.0;

    println!(
        "cpu {cpu_ms:.2} ms/frame, gpu {gpu_ms:.2} ms/frame, dims {}x{} vs {}x{}",
        cpu_out.width, cpu_out.height, gpu_out.width, gpu_out.height
    );

    let count = cpu_out.rgb.len().min(gpu_out.rgb.len());
    let mut total = 0u64;
    let mut max = 0u32;
    let mut over_two = 0usize;
    for index in 0..count {
        let diff = cpu_out.rgb[index].abs_diff(gpu_out.rgb[index]) as u32;
        total += diff as u64;
        max = max.max(diff);
        if diff > 2 {
            over_two += 1;
        }
    }
    println!(
        "diff mean {:.3}, max {max}, samples over 2: {over_two}/{count}",
        total as f64 / count as f64
    );

    for (name, out) in [("camcam-gpu", &gpu_out), ("camcam-cpu", &cpu_out)] {
        if let Some(buffer) = image::RgbImage::from_raw(out.width, out.height, out.rgb.clone()) {
            let path = std::env::temp_dir().join(format!("{name}.png"));
            buffer.save(&path).expect("save png");
            println!("wrote {}", path.display());
        }
    }
}
