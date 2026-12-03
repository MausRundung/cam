use camcam_core::{Frame, PipelineConfig, UpscaleMode};
use camcam_pipeline::{test_pattern, Processor};

fn sample(frame: &Frame, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * frame.width + x) * 3) as usize;
    [frame.rgb[i], frame.rgb[i + 1], frame.rgb[i + 2]]
}

#[test]
fn pipeline_preserves_brightness_and_size() {
    let raw = test_pattern(960, 540, 0.0, 0.0);
    let cfg = PipelineConfig::default();
    let mut processor = Processor::new();
    let _ = processor.process(&raw, &cfg);
    let out = processor.process(&raw, &cfg);

    assert_eq!((out.width, out.height), (1920, 1080));

    let center = sample(&out, 960, 540);
    assert!(
        center.iter().all(|&channel| channel > 200),
        "white ring center darkened: {center:?}"
    );

    let background = sample(&out, 200, 200);
    let raw_background = sample(&raw, 100, 100);
    for channel in 0..3 {
        let drift = (background[channel] as i32 - raw_background[channel] as i32).abs();
        assert!(drift <= 8, "background drift {drift} in {background:?}");
    }
}

#[test]
fn bypass_keeps_sensor_size() {
    let raw = test_pattern(960, 540, 0.0, 0.0);
    let cfg = PipelineConfig {
        temporal: false,
        spatial: false,
        sharpen: 0.0,
        upscale: UpscaleMode::Off,
        ..PipelineConfig::default()
    };
    let mut processor = Processor::new();
    let out = processor.process(&raw, &cfg);
    assert_eq!((out.width, out.height), (960, 540));
    assert_eq!(out.rgb, raw.rgb);
}
