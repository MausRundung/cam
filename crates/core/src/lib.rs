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
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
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
            flip_horizontal: false,
            flip_vertical: false,
        }
    }
}

/// Where the camera sits when it is overlaid on a screen or window feed.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize,
)]
pub enum ComposeCorner {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Camera-in-the-corner overlay settings. `inset` is the camera width as a
/// fraction of the output width.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ComposeConfig {
    pub corner: ComposeCorner,
    pub inset: f32,
}

impl Default for ComposeConfig {
    fn default() -> Self {
        Self {
            corner: ComposeCorner::TopRight,
            inset: 0.24,
        }
    }
}

/// An RGBA frame supplied by the screen capture path.
pub struct OverlayFrame<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
}

#[derive(Clone, Debug, Default)]
pub struct Metrics {
    pub fps: f32,
    pub process_ms: f32,
    pub input: (u32, u32),
    pub output: (u32, u32),
}
