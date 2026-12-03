#[derive(Clone, Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

impl Frame {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            rgb: vec![0; width as usize * height as usize * 3],
        }
    }

    pub fn len(&self) -> usize {
        self.rgb.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rgb.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum UpscaleMode {
    Off,
    Lanczos3,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PipelineConfig {
    pub temporal: bool,
    pub temporal_strength: f32,
    pub spatial: bool,
    pub spatial_strength: f32,
    pub sharpen: f32,
    pub upscale: UpscaleMode,
    pub output_width: u32,
    pub test_noise: f32,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self {
            temporal: true,
            temporal_strength: 0.55,
            spatial: true,
            spatial_strength: 0.45,
            sharpen: 0.18,
            upscale: UpscaleMode::Lanczos3,
            output_width: 1280,
            test_noise: 0.10,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Metrics {
    pub fps: f32,
    pub process_ms: f32,
    pub input: (u32, u32),
    pub output: (u32, u32),
}
