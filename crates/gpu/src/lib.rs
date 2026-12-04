//! GPU realization of the CamCam processing chain.
//!
//! The passes mirror `camcam-pipeline` exactly: edge-aware spatial denoise,
//! motion-adaptive temporal blend, unsharp mask and separable Lanczos3.
//! Intermediate textures hold channel values in 0..255 as f16, so the
//! integer arithmetic of the CPU path maps over without renormalising.

use std::borrow::Cow;

use bytemuck::{Pod, Zeroable};
use camcam_core::{
    ComposeConfig, ComposeCorner, Frame, OverlayFrame, PipelineConfig, UpscaleMode,
};
use wgpu::util::DeviceExt;

const SPATIAL: &str = include_str!("shaders/spatial.wgsl");
const TEMPORAL: &str = include_str!("shaders/temporal.wgsl");
const SHARPEN: &str = include_str!("shaders/sharpen.wgsl");
const LANCZOS_H: &str = include_str!("shaders/lanczos_h.wgsl");
const LANCZOS_V: &str = include_str!("shaders/lanczos_v.wgsl");
const COPY: &str = include_str!("shaders/copy.wgsl");
const PACK: &str = include_str!("shaders/pack.wgsl");
const COMPOSE: &str = include_str!("shaders/compose.wgsl");

const LANCZOS_Q: i32 = 14;
const LANCZOS_ONE: i32 = 1 << LANCZOS_Q;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    size: [u32; 2],
    _pad0: [u32; 2],
    values: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LanczosParams {
    dst: [u32; 2],
    src: [u32; 2],
    values: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ComposeParams {
    out: [u32; 2],
    base: [u32; 2],
    _pad: [u32; 4],
    view: [f32; 4],
    rect: [f32; 4],
    misc: [f32; 4],
    flip: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<ComposeParams>() == 96);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Tap {
    base: i32,
    weights: [i32; 6],
    pad: i32,
}

struct GpuTexture {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl GpuTexture {
    fn new(
        device: &wgpu::Device,
        label: &str,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        usage: wgpu::TextureUsages,
    ) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self { texture, view }
    }
}

pub struct GpuPipeline {
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter_name: String,

    spatial_pipe: wgpu::ComputePipeline,
    temporal_pipe: wgpu::ComputePipeline,
    sharpen_pipe: wgpu::ComputePipeline,
    lanczos_h_pipe: wgpu::ComputePipeline,
    lanczos_v_pipe: wgpu::ComputePipeline,
    copy_pipe: wgpu::ComputePipeline,
    pack_pipe: wgpu::ComputePipeline,
    compose_pipe: wgpu::ComputePipeline,

    u_spatial: wgpu::Buffer,
    u_temporal: wgpu::Buffer,
    u_sharpen: wgpu::Buffer,
    u_lanczos_h: wgpu::Buffer,
    u_lanczos_v: wgpu::Buffer,
    u_copy: wgpu::Buffer,
    u_pack: wgpu::Buffer,
    u_compose: wgpu::Buffer,

    src_w: u32,
    src_h: u32,
    out_w: u32,
    out_h: u32,
    padded_row: u32,

    input: Option<GpuTexture>,
    slot_a: Option<GpuTexture>,
    history: Option<[GpuTexture; 2]>,
    temp: Option<GpuTexture>,
    scaled: Option<GpuTexture>,
    packed: Option<GpuTexture>,
    base: Option<GpuTexture>,
    base_w: u32,
    base_h: u32,
    readback: Option<wgpu::Buffer>,
    taps_x: Option<wgpu::Buffer>,
    taps_y: Option<wgpu::Buffer>,

    parity: usize,
    have_history: bool,
}

impl GpuPipeline {
    pub fn new() -> Result<Self, String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12 | wgpu::Backends::VULKAN,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: None,
        }))
        .map_err(|error| format!("no GPU adapter: {error}"))?;
        let info = adapter.get_info();
        if info.device_type == wgpu::DeviceType::Cpu {
            return Err("no hardware GPU adapter".to_owned());
        }
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("camcam-gpu"),
            ..Default::default()
        }))
        .map_err(|error| format!("GPU device: {error}"))?;

        let make_pipe = |source: &str, label: &str| {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(source)),
            });
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: None,
                module: &module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            })
        };

        let uniform = |label: &str| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: std::mem::size_of::<Params>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };

        Ok(Self {
            spatial_pipe: make_pipe(SPATIAL, "spatial"),
            temporal_pipe: make_pipe(TEMPORAL, "temporal"),
            sharpen_pipe: make_pipe(SHARPEN, "sharpen"),
            lanczos_h_pipe: make_pipe(LANCZOS_H, "lanczos-h"),
            lanczos_v_pipe: make_pipe(LANCZOS_V, "lanczos-v"),
            copy_pipe: make_pipe(COPY, "copy"),
            pack_pipe: make_pipe(PACK, "pack"),
            compose_pipe: make_pipe(COMPOSE, "compose"),
            u_spatial: uniform("u-spatial"),
            u_temporal: uniform("u-temporal"),
            u_sharpen: uniform("u-sharpen"),
            u_lanczos_h: uniform("u-lanczos-h"),
            u_lanczos_v: uniform("u-lanczos-v"),
            u_copy: uniform("u-copy"),
            u_pack: uniform("u-pack"),
            u_compose: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("u-compose"),
                size: std::mem::size_of::<ComposeParams>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            adapter_name: info.name,
            device,
            queue,
            src_w: 0,
            src_h: 0,
            out_w: 0,
            out_h: 0,
            padded_row: 0,
            input: None,
            slot_a: None,
            history: None,
            temp: None,
            scaled: None,
            packed: None,
            base: None,
            base_w: 0,
            base_h: 0,
            readback: None,
            taps_x: None,
            taps_y: None,
            parity: 0,
            have_history: false,
        })
    }

    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    pub fn process(
        &mut self,
        input: &Frame,
        cfg: &PipelineConfig,
        compose: Option<(&OverlayFrame<'_>, ComposeConfig)>,
    ) -> Result<Frame, String> {
        let debug = std::env::var_os("CAMCAM_GPU_DEBUG").is_some();
        let started = std::time::Instant::now();
        let (out_w, out_h) = target_dims(input, cfg);
        if input.width != self.src_w
            || input.height != self.src_h
            || out_w != self.out_w
            || out_h != self.out_h
        {
            self.configure(input.width, input.height, out_w, out_h)?;
        }
        if let Some((base, _)) = compose {
            let width = base.width.max(1);
            let height = base.height.max(1);
            if self.base.is_none() || self.base_w != width || self.base_h != height {
                self.base = Some(GpuTexture::new(
                    &self.device,
                    "screen-base",
                    width,
                    height,
                    wgpu::TextureFormat::Rgba8Unorm,
                    wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                ));
                self.base_w = width;
                self.base_h = height;
            }
            if base.rgba.len() >= width as usize * height as usize * 4 {
                let texture = self.base.as_ref().unwrap();
                self.queue.write_texture(
                    texture.texture.as_image_copy(),
                    base.rgba,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(width * 4),
                        rows_per_image: Some(height),
                    },
                    wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }

        let rgba = rgb_to_rgba(input);
        self.queue.write_texture(
            self.input.as_ref().unwrap().texture.as_image_copy(),
            &rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(input.width * 4),
                rows_per_image: Some(input.height),
            },
            wgpu::Extent3d {
                width: input.width,
                height: input.height,
                depth_or_array_layers: 1,
            },
        );

        let spatial_on = cfg.spatial && cfg.spatial_strength > 0.001;
        let temporal_on = cfg.temporal;
        let sharpen_on = cfg.sharpen > 0.001;
        let upscale_on = cfg.upscale == UpscaleMode::Lanczos3;

        let mut encoder =
            self.device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("camcam-frame"),
                });

        let input = self.input.as_ref().unwrap();
        let slot_a = self.slot_a.as_ref().unwrap();
        let history = self.history.as_ref().unwrap();
        let temp = self.temp.as_ref().unwrap();
        let scaled = self.scaled.as_ref().unwrap();

        let mut current = input.view.clone();
        let mut current_scale = 255.0f32;

        if spatial_on {
            let params = Params {
                size: [self.src_w, self.src_h],
                _pad0: [0; 2],
                values: [cfg.spatial_strength, 0.0, 0.0, 0.0],
            };
            self.queue.write_buffer(&self.u_spatial, 0, bytemuck::bytes_of(&params));
            let bind = self.bind_3(
                "spatial",
                &self.spatial_pipe,
                &input.view,
                &slot_a.view,
                &self.u_spatial,
            );
            dispatch(&mut encoder, &self.spatial_pipe, &bind, self.src_w, self.src_h);
            current = slot_a.view.clone();
            current_scale = 1.0;
        }

        if temporal_on {
            let strength = if self.have_history {
                (cfg.temporal_strength.clamp(0.0, 0.95) * 256.0).round()
            } else {
                0.0
            };
            let next = self.parity;
            let previous = 1 - self.parity;
            let params = Params {
                size: [self.src_w, self.src_h],
                _pad0: [0; 2],
                values: [strength, current_scale, 0.0, 0.0],
            };
            self.queue
                .write_buffer(&self.u_temporal, 0, bytemuck::bytes_of(&params));
            let hist_view = if self.have_history {
                history[previous].view.clone()
            } else {
                current.clone()
            };
            let bind = self.bind_4(
                "temporal",
                &self.temporal_pipe,
                &current,
                &hist_view,
                &history[next].view,
                &self.u_temporal,
            );
            dispatch(&mut encoder, &self.temporal_pipe, &bind, self.src_w, self.src_h);
            current = history[next].view.clone();
            current_scale = 1.0;
        }

        if sharpen_on {
            let target = if temporal_on {
                slot_a
            } else if spatial_on {
                &history[self.parity]
            } else {
                slot_a
            };
            let amount = (cfg.sharpen.clamp(0.0, 1.0) * 1.6 * 256.0).round();
            let params = Params {
                size: [self.src_w, self.src_h],
                _pad0: [0; 2],
                values: [amount, current_scale, 0.0, 0.0],
            };
            self.queue
                .write_buffer(&self.u_sharpen, 0, bytemuck::bytes_of(&params));
            let bind = self.bind_3(
                "sharpen",
                &self.sharpen_pipe,
                &current,
                &target.view,
                &self.u_sharpen,
            );
            dispatch(&mut encoder, &self.sharpen_pipe, &bind, self.src_w, self.src_h);
            current = target.view.clone();
            current_scale = 1.0;
        }

        if upscale_on {
            let params = LanczosParams {
                dst: [self.out_w, self.src_h],
                src: [self.src_w, self.src_h],
                values: [current_scale, 0.0, 0.0, 0.0],
            };
            self.queue
                .write_buffer(&self.u_lanczos_h, 0, bytemuck::bytes_of(&params));
            let bind = self.bind_lanczos(
                "lanczos-h",
                &self.lanczos_h_pipe,
                &current,
                &temp.view,
                &self.u_lanczos_h,
                self.taps_x.as_ref().unwrap(),
            );
            dispatch(
                &mut encoder,
                &self.lanczos_h_pipe,
                &bind,
                self.out_w,
                self.src_h,
            );

            let params = LanczosParams {
                dst: [self.out_w, self.out_h],
                src: [self.out_w, self.src_h],
                values: [1.0, 0.0, 0.0, 0.0],
            };
            self.queue
                .write_buffer(&self.u_lanczos_v, 0, bytemuck::bytes_of(&params));
            let bind = self.bind_lanczos(
                "lanczos-v",
                &self.lanczos_v_pipe,
                &temp.view,
                &scaled.view,
                &self.u_lanczos_v,
                self.taps_y.as_ref().unwrap(),
            );
            dispatch(
                &mut encoder,
                &self.lanczos_v_pipe,
                &bind,
                self.out_w,
                self.out_h,
            );
        } else {
            let params = Params {
                size: [self.src_w, self.src_h],
                _pad0: [0; 2],
                values: [current_scale, 0.0, 0.0, 0.0],
            };
            self.queue
                .write_buffer(&self.u_copy, 0, bytemuck::bytes_of(&params));
            let bind = self.bind_3(
                "copy",
                &self.copy_pipe,
                &current,
                &scaled.view,
                &self.u_copy,
            );
            dispatch(&mut encoder, &self.copy_pipe, &bind, self.src_w, self.src_h);
        }

        let packed = self.packed.as_ref().unwrap();
        if let Some((_, settings)) = compose {
            let (view, rect, misc) =
                compose_layout(self.out_w, self.out_h, self.base_w, self.base_h, &settings);
            let params = ComposeParams {
                out: [self.out_w, self.out_h],
                base: [self.base_w, self.base_h],
                _pad: [0; 4],
                view,
                rect,
                misc,
                flip: [
                    cfg.flip_horizontal as u8 as f32,
                    cfg.flip_vertical as u8 as f32,
                    0.0,
                    0.0,
                ],
            };
            self.queue
                .write_buffer(&self.u_compose, 0, bytemuck::bytes_of(&params));
            let base = self.base.as_ref().unwrap();
            let bind = self.bind_4(
                "compose",
                &self.compose_pipe,
                &base.view,
                &scaled.view,
                &packed.view,
                &self.u_compose,
            );
            dispatch(
                &mut encoder,
                &self.compose_pipe,
                &bind,
                self.out_w,
                self.out_h,
            );
        } else {
            let pack_params = Params {
                size: [self.out_w, self.out_h],
                _pad0: [0; 2],
                values: [
                    1.0,
                    cfg.flip_horizontal as u8 as f32,
                    cfg.flip_vertical as u8 as f32,
                    0.0,
                ],
            };
            self.queue
                .write_buffer(&self.u_pack, 0, bytemuck::bytes_of(&pack_params));
            let bind = self.bind_3(
                "pack",
                &self.pack_pipe,
                &scaled.view,
                &packed.view,
                &self.u_pack,
            );
            dispatch(
                &mut encoder,
                &self.pack_pipe,
                &bind,
                self.out_w,
                self.out_h,
            );
        }

        let readback = self.readback.as_ref().unwrap();
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &packed.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_row),
                    rows_per_image: Some(self.out_h),
                },
            },
            wgpu::Extent3d {
                width: self.out_w,
                height: self.out_h,
                depth_or_array_layers: 1,
            },
        );

        let encoded = started.elapsed();
        self.queue.submit(Some(encoder.finish()));
        self.have_history = temporal_on;
        if temporal_on {
            self.parity = 1 - self.parity;
        }

        self.device
            .poll(wgpu::PollType::Wait)
            .map_err(|error| format!("GPU wait: {error}"))?;

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.device
            .poll(wgpu::PollType::Wait)
            .map_err(|error| format!("GPU map: {error}"))?;
        match rx.recv() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => return Err(format!("GPU readback: {error}")),
            Err(error) => return Err(format!("GPU readback channel: {error}")),
        }
        let mapped = started.elapsed();

        let data = slice.get_mapped_range();
        let rgb = rgba_rows_to_rgb(&data, self.padded_row as usize, self.out_w, self.out_h);
        drop(data);
        readback.unmap();
        if debug {
            eprintln!(
                "[gpu] encode {:.2} ms, mapped {:.2} ms, convert {:.2} ms",
                encoded.as_secs_f64() * 1000.0,
                mapped.as_secs_f64() * 1000.0,
                (started.elapsed() - mapped).as_secs_f64() * 1000.0
            );
        }

        Ok(Frame {
            width: self.out_w,
            height: self.out_h,
            rgb,
        })
    }

    fn configure(
        &mut self,
        src_w: u32,
        src_h: u32,
        out_w: u32,
        out_h: u32,
    ) -> Result<(), String> {
        self.src_w = src_w;
        self.src_h = src_h;
        self.out_w = out_w;
        self.out_h = out_h;
        self.parity = 0;
        self.have_history = false;

        let sampled_storage =
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING;
        self.input = Some(GpuTexture::new(
            &self.device,
            "input",
            src_w,
            src_h,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        ));
        self.slot_a = Some(GpuTexture::new(
            &self.device,
            "slot-a",
            src_w,
            src_h,
            wgpu::TextureFormat::Rgba16Float,
            sampled_storage | wgpu::TextureUsages::COPY_SRC,
        ));
        self.history = Some([
            GpuTexture::new(
                &self.device,
                "history-0",
                src_w,
                src_h,
                wgpu::TextureFormat::Rgba16Float,
                sampled_storage | wgpu::TextureUsages::COPY_SRC,
            ),
            GpuTexture::new(
                &self.device,
                "history-1",
                src_w,
                src_h,
                wgpu::TextureFormat::Rgba16Float,
                sampled_storage | wgpu::TextureUsages::COPY_SRC,
            ),
        ]);
        self.temp = Some(GpuTexture::new(
            &self.device,
            "lanczos-temp",
            out_w,
            src_h,
            wgpu::TextureFormat::Rgba16Float,
            sampled_storage | wgpu::TextureUsages::COPY_SRC,
        ));
        self.scaled = Some(GpuTexture::new(
            &self.device,
            "scaled",
            out_w,
            out_h,
            wgpu::TextureFormat::Rgba16Float,
            sampled_storage | wgpu::TextureUsages::COPY_SRC,
        ));
        self.packed = Some(GpuTexture::new(
            &self.device,
            "packed",
            out_w,
            out_h,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
        ));

        self.padded_row = (out_w * 4).div_ceil(256) * 256;
        self.readback = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: self.padded_row as u64 * out_h as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));

        self.taps_x = Some(self.device.create_buffer_init(
            &wgpu::util::BufferInitDescriptor {
                label: Some("taps-x"),
                contents: bytemuck::cast_slice(&axis_table(src_w as usize, out_w as usize)),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            },
        ));
        self.taps_y = Some(self.device.create_buffer_init(
            &wgpu::util::BufferInitDescriptor {
                label: Some("taps-y"),
                contents: bytemuck::cast_slice(&axis_table(src_h as usize, out_h as usize)),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            },
        ));
        Ok(())
    }

    fn bind_3(
        &self,
        label: &str,
        pipe: &wgpu::ComputePipeline,
        source: &wgpu::TextureView,
        target: &wgpu::TextureView,
        uniform: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &pipe.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(target),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
            ],
        })
    }

    fn bind_4(
        &self,
        label: &str,
        pipe: &wgpu::ComputePipeline,
        source: &wgpu::TextureView,
        history: &wgpu::TextureView,
        target: &wgpu::TextureView,
        uniform: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &pipe.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(history),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(target),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: uniform.as_entire_binding(),
                },
            ],
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn bind_lanczos(
        &self,
        label: &str,
        pipe: &wgpu::ComputePipeline,
        source: &wgpu::TextureView,
        target: &wgpu::TextureView,
        uniform: &wgpu::Buffer,
        taps: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &pipe.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(target),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: taps.as_entire_binding(),
                },
            ],
        })
    }
}

fn dispatch(
    encoder: &mut wgpu::CommandEncoder,
    pipe: &wgpu::ComputePipeline,
    bind: &wgpu::BindGroup,
    width: u32,
    height: u32,
) {
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
        label: None,
        timestamp_writes: None,
    });
    pass.set_pipeline(pipe);
    pass.set_bind_group(0, bind, &[]);
    pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
}

fn target_dims(input: &Frame, cfg: &PipelineConfig) -> (u32, u32) {
    match cfg.upscale {
        UpscaleMode::Off => (input.width, input.height),
        UpscaleMode::Lanczos3 => {
            let width = cfg.output_width.max(64);
            let height =
                ((width as f32 * input.height as f32 / input.width as f32).round() as u32).max(36);
            (width, height)
        }
    }
}

fn compose_layout(
    out_w: u32,
    out_h: u32,
    base_w: u32,
    base_h: u32,
    cfg: &ComposeConfig,
) -> ([f32; 4], [f32; 4], [f32; 4]) {
    let ow = out_w.max(1) as f32;
    let oh = out_h.max(1) as f32;
    let bw = base_w.max(1) as f32;
    let bh = base_h.max(1) as f32;
    let scale = (ow / bw).min(oh / bh);
    let view_w = bw * scale;
    let view_h = bh * scale;
    let view = [
        (ow - view_w) * 0.5,
        (oh - view_h) * 0.5,
        view_w,
        view_h,
    ];

    let inset = cfg.inset.clamp(0.12, 0.5);
    let inset_w = (ow * inset).round().max(64.0);
    let inset_h = (inset_w * oh / ow).round().max(36.0);
    let margin = (ow * 0.022).round().max(6.0);
    let (x, y) = match cfg.corner {
        ComposeCorner::TopLeft => (margin, margin),
        ComposeCorner::TopRight => (ow - inset_w - margin, margin),
        ComposeCorner::BottomLeft => (margin, oh - inset_h - margin),
        ComposeCorner::BottomRight => (ow - inset_w - margin, oh - inset_h - margin),
    };
    let rect = [x, y, inset_w, inset_h];
    let misc = [(ow / 95.0).max(8.0), (ow / 600.0).max(1.5), 0.0, 0.0];
    (view, rect, misc)
}

fn rgb_to_rgba(frame: &Frame) -> Vec<u8> {
    let mut out = vec![0u32; frame.width as usize * frame.height as usize];
    for (target, pixel) in out.iter_mut().zip(frame.rgb.chunks_exact(3)) {
        *target = u32::from(pixel[0])
            | (u32::from(pixel[1]) << 8)
            | (u32::from(pixel[2]) << 16)
            | 0xFF00_0000;
    }
    bytemuck::cast_slice(&out).to_vec()
}

fn rgba_rows_to_rgb(data: &[u8], padded: usize, width: u32, height: u32) -> Vec<u8> {
    let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
    for y in 0..height as usize {
        let row = &data[y * padded..y * padded + width as usize * 4];
        for pixel in row.chunks_exact(4) {
            rgb.extend_from_slice(&pixel[..3]);
        }
    }
    rgb
}

fn axis_table(src: usize, dst: usize) -> Vec<Tap> {
    let scale = src as f32 / dst as f32;
    let mut table = Vec::with_capacity(dst);
    for output in 0..dst {
        let center = (output as f32 + 0.5) * scale - 0.5;
        let base = center.floor() as isize;
        let mut weights = [0i32; 6];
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
                *weight = fixed;
                total += *weight;
            }
            weights[5] += LANCZOS_ONE - total;
        }
        table.push(Tap {
            base: base as i32,
            weights,
            pad: 0,
        });
    }
    table
}

fn lanczos(x: f32) -> f32 {
    let ax = x.abs();
    if ax < 1e-5 {
        1.0
    } else if ax >= 3.0 {
        0.0
    } else {
        let px = std::f32::consts::PI * x;
        (3.0 * px.sin() * (px / 3.0).sin()) / (px * px)
    }
}
