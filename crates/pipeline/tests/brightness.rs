use camcam_core::{
    ComposeConfig, ComposeCorner, Frame, OverlayFrame, PipelineConfig, UpscaleMode,
};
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
    let _ = processor.process(&raw, &cfg, None);
    let out = processor.process(&raw, &cfg, None);

    assert_eq!((out.width, out.height), (1280, 720));

    let center = sample(&out, 640, 360);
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
    let out = processor.process(&raw, &cfg, None);
    assert_eq!((out.width, out.height), (960, 540));
    assert_eq!(out.rgb, raw.rgb);
}

fn bypass() -> PipelineConfig {
    PipelineConfig {
        temporal: false,
        spatial: false,
        sharpen: 0.0,
        upscale: UpscaleMode::Off,
        ..PipelineConfig::default()
    }
}

#[test]
fn mirror_flips_both_axes() {
    let mut raw = Frame::new(2, 2);
    let colors = [
        [10, 20, 30],
        [40, 50, 60],
        [70, 80, 90],
        [100, 110, 120],
    ];
    for (pixel, color) in raw.rgb.chunks_exact_mut(3).zip(colors) {
        pixel.copy_from_slice(&color);
    }

    let mut processor = Processor::new();
    let mut cfg = bypass();
    cfg.flip_horizontal = true;
    let out = processor.process(&raw, &cfg, None);
    assert_eq!(sample(&out, 0, 0), colors[1]);
    assert_eq!(sample(&out, 1, 0), colors[0]);
    assert_eq!(sample(&out, 0, 1), colors[3]);

    cfg.flip_horizontal = false;
    cfg.flip_vertical = true;
    let out = processor.process(&raw, &cfg, None);
    assert_eq!(sample(&out, 0, 0), colors[2]);
    assert_eq!(sample(&out, 1, 1), colors[1]);
}

#[test]
fn camera_sits_in_the_requested_corner() {
    let mut camera = Frame::new(160, 90);
    for pixel in camera.rgb.chunks_exact_mut(3) {
        pixel.copy_from_slice(&[200, 40, 40]);
    }
    let base = vec![40u8, 90, 200, 255].repeat(320 * 180);
    let overlay = OverlayFrame {
        width: 320,
        height: 180,
        rgba: &base,
    };
    let config = ComposeConfig {
        corner: ComposeCorner::TopRight,
        inset: 0.24,
    };

    let mut processor = Processor::new();
    let out = processor.process(&camera, &bypass(), Some((&overlay, config)));

    assert_eq!((out.width, out.height), (160, 90));
    let corner = sample(&out, 150, 8);
    assert!(corner[0] > 150 && corner[1] < 90, "camera missing: {corner:?}");
    let background = sample(&out, 80, 80);
    assert!(
        background[2] > 140 && background[0] < 90,
        "screen base missing: {background:?}"
    );
}
