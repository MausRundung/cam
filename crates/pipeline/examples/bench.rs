use std::time::Instant;

use camcam_core::{PipelineConfig, UpscaleMode};
use camcam_pipeline::{Processor, test_pattern};

fn run(name: &str, cfg: PipelineConfig) {
    let raw = test_pattern(960, 540, 0.0, 0.1);
    let mut processor = Processor::new();
    for _ in 0..5 {
        processor.process(&raw, &cfg, None);
    }
    let started = Instant::now();
    let frames = 60;
    for _ in 0..frames {
        processor.process(&raw, &cfg, None);
    }
    let ms = started.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    println!("{name:34} {ms:7.2} ms/frame");
}

fn main() {
    println!("rayon threads: {}", rayon::current_num_threads());
    let base = PipelineConfig {
        temporal: false,
        spatial: false,
        sharpen: 0.0,
        upscale: UpscaleMode::Off,
        ..PipelineConfig::default()
    };
    run("clone only", base.clone());
    run(
        "spatial only",
        PipelineConfig {
            spatial: true,
            ..base.clone()
        },
    );
    run(
        "temporal only",
        PipelineConfig {
            temporal: true,
            ..base.clone()
        },
    );
    run(
        "sharpen only",
        PipelineConfig {
            sharpen: 0.25,
            ..base.clone()
        },
    );
    run(
        "lanczos3 only",
        PipelineConfig {
            upscale: UpscaleMode::Lanczos3,
            ..base.clone()
        },
    );
    run("default full 1080p", PipelineConfig::default());
    run(
        "full 720p",
        PipelineConfig {
            output_width: 1280,
            ..PipelineConfig::default()
        },
    );
    run(
        "full 720p no spatial",
        PipelineConfig {
            output_width: 1280,
            spatial: false,
            ..PipelineConfig::default()
        },
    );
    run(
        "full 1080p no spatial",
        PipelineConfig {
            spatial: false,
            ..PipelineConfig::default()
        },
    );
}