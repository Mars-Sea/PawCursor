//! Draws figures on the GPU, in windows or in an image.

use crate::figure::{Figure, Scene, pack_scene};
use glam::{Vec2, vec2};
use std::{
    collections::HashMap,
    fmt,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Debug)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the GPU cannot draw the cat: {}", self.0)
    }
}

impl std::error::Error for Error {}

fn error(e: impl fmt::Display) -> Error {
    Error(e.to_string())
}

/// Divides the colors of premultiplied RGBA by how opaque they are.
pub fn unmultiply(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]).max(1);
        for channel in &mut pixel[..3] {
            *channel = (u32::from(*channel) * 255 / alpha).min(255) as u8;
        }
    }
}

/// What became of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawn {
    Yes,
    /// Nothing can show now, as while the display is off.
    NotNow,
}

pub struct Renderer {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    shaders: Shaders,
    layout: wgpu::BindGroupLayout,
    pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    uploads: Vec<MappedScene>,
}

enum Shaders {
    Combined(wgpu::ShaderModule),
    #[cfg(all(target_os = "windows", has_precompiled_dxbc))]
    Split {
        vs: wgpu::ShaderModule,
        fs: wgpu::ShaderModule,
    },
}

impl Shaders {
    fn modules(&self) -> (&wgpu::ShaderModule, &wgpu::ShaderModule) {
        match self {
            Self::Combined(module) => (module, module),
            #[cfg(all(target_os = "windows", has_precompiled_dxbc))]
            Self::Split { vs, fs } => (vs, fs),
        }
    }
}

/// Callback receiving a square `size x size` premultiplied BGRA frame.
pub type FramePresenter = Box<dyn FnMut(u32, &[u8])>;

/// A window's surface (or offscreen BGRA presenter), with the values its shader reads.
pub struct Canvas {
    kind: CanvasKind,
    scene: SceneBuffer,
}

enum CanvasKind {
    Surface { surface: wgpu::Surface<'static>, config: wgpu::SurfaceConfiguration },
    Offscreen(OffscreenTarget),
}

struct OffscreenTarget {
    size: u32,
    format: wgpu::TextureFormat,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    buffer: wgpu::Buffer,
    row_bytes: u32,
    bgra: Vec<u8>,
    present: FramePresenter,
}

struct SceneBuffer {
    buffer: wgpu::Buffer,
    group: wgpu::BindGroup,
}

/// Direct uniform writes on unified memory avoid a staging copy each frame
/// and its measured Metal memory cost. A slot cannot be reused until
/// wgpu finishes the previous draw and maps the entire buffer for writing.
struct MappedScene {
    scene: SceneBuffer,
    ready: Arc<AtomicBool>,
}

impl MappedScene {
    fn upload(&self, encoder: &mut wgpu::CommandEncoder, bytes: &[u8]) -> Option<&wgpu::BindGroup> {
        if !self.ready.swap(false, Ordering::AcqRel) {
            return None;
        }
        let buffer = &self.scene.buffer;
        buffer.get_mapped_range_mut(..).ok()?.copy_from_slice(bytes);
        buffer.unmap();
        let ready = Arc::clone(&self.ready);
        encoder.map_buffer_on_submit(buffer, wgpu::MapMode::Write, .., move |result| {
            ready.store(result.is_ok(), Ordering::Release);
        });
        Some(&self.scene.group)
    }
}

impl Renderer {
    /// `target` is a window the renderer will draw in, if there is one.
    pub fn new(target: Option<wgpu::SurfaceTarget<'static>>) -> Result<(Self, Option<wgpu::Surface<'static>>), Error> {
        Self::new_with_display(None, target)
    }

    /// Creates a renderer bound to an explicit platform display handle when available.
    /// Passing the window's display handle lets Linux EGL/GLES backends bind to X11
    /// instead of falling back to Mesa's non-presentable surfaceless platform.
    pub fn new_with_display(
        display: Option<Box<dyn wgpu::wgt::WgpuHasDisplayHandle>>,
        target: Option<wgpu::SurfaceTarget<'static>>,
    ) -> Result<(Self, Option<wgpu::Surface<'static>>), Error> {
        let mut options = match display {
            Some(display) => wgpu::InstanceDescriptor::new_with_display_handle(display),
            None => wgpu::InstanceDescriptor::new_without_display_handle(),
        }
        .with_env();
        // Of the ways to present on Windows, only this one keeps transparency.
        options.backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
        let instance = wgpu::Instance::new(options);
        let surface = target.map(|t| instance.create_surface(t)).transpose().map_err(error)?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: surface.as_ref(),
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .or_else(|_| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: surface.as_ref(),
                force_fallback_adapter: true,
                ..Default::default()
            }))
        })
        .map_err(error)?;
        let direct = cfg!(all(target_os = "macos", target_arch = "aarch64"))
            && adapter.features().contains(wgpu::Features::MAPPABLE_PRIMARY_BUFFERS);
        #[cfg(all(target_os = "windows", has_precompiled_dxbc))]
        let use_precompiled = adapter.features().contains(wgpu::Features::PASSTHROUGH_SHADERS);
        let required_features = {
            #[cfg(all(target_os = "windows", has_precompiled_dxbc))]
            {
                let base = if direct { wgpu::Features::MAPPABLE_PRIMARY_BUFFERS } else { wgpu::Features::empty() };
                if use_precompiled { base | wgpu::Features::PASSTHROUGH_SHADERS } else { base }
            }
            #[cfg(not(all(target_os = "windows", has_precompiled_dxbc)))]
            {
                if direct { wgpu::Features::MAPPABLE_PRIMARY_BUFFERS } else { wgpu::Features::empty() }
            }
        };
        let required_limits = device_limits(&adapter.limits());
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features,
            required_limits,
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .map_err(error)?;

        #[cfg(all(target_os = "windows", has_precompiled_dxbc))]
        let shaders = if use_precompiled {
            use std::borrow::Cow;
            const VS_DXBC: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/figure_vs.dxbc"));
            const FS_DXBC: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/figure_fs.dxbc"));
            // SAFETY: Both DXBC blobs were compiled in `build.rs` from `src/figure.wgsl`
            // using Naga's HLSL SM 5.1 output matching our single `(0, 0) -> b0/space0` layout.
            let vs = unsafe {
                device.create_shader_module_passthrough(wgpu::ShaderModuleDescriptorPassthrough {
                    label: Some("figure.wgsl (vs dxbc)"),
                    entry_points: Cow::Borrowed(&[wgpu::PassthroughShaderEntryPoint {
                        name: Cow::Borrowed("vs"),
                        workgroup_size: (0, 0, 0),
                    }]),
                    dxil: Some(Cow::Borrowed(VS_DXBC)),
                    ..Default::default()
                })
            };
            let fs = unsafe {
                device.create_shader_module_passthrough(wgpu::ShaderModuleDescriptorPassthrough {
                    label: Some("figure.wgsl (fs dxbc)"),
                    entry_points: Cow::Borrowed(&[wgpu::PassthroughShaderEntryPoint {
                        name: Cow::Borrowed("fs"),
                        workgroup_size: (0, 0, 0),
                    }]),
                    dxil: Some(Cow::Borrowed(FS_DXBC)),
                    ..Default::default()
                })
            };
            Shaders::Split { vs, fs }
        } else {
            // SAFETY: Built-in trusted shader with all counts/indices clamped by `pack_scene`.
            let module = unsafe {
                device.create_shader_module_trusted(
                    wgpu::include_wgsl!("figure.wgsl"),
                    wgpu::ShaderRuntimeChecks::unchecked(),
                )
            };
            Shaders::Combined(module)
        };
        #[cfg(not(all(target_os = "windows", has_precompiled_dxbc)))]
        let shaders = {
            // SAFETY: `figure.wgsl` is our built-in static shader and `pack_scene` clamps
            // every loop count (`prim_count <= MAX_PRIMS`, `marks <= stroke_count <= MAX_STROKES`,
            // `pads <= 4`) and every shader array index (`pid < 12`, `color_group < 16`).
            let module = unsafe {
                device.create_shader_module_trusted(
                    wgpu::include_wgsl!("figure.wgsl"),
                    wgpu::ShaderRuntimeChecks::unchecked(),
                )
            };
            Shaders::Combined(module)
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipelines = HashMap::new();
        let mut renderer =
            Renderer { instance, adapter, device, queue, shaders, layout, pipelines, uploads: Vec::new() };
        if direct {
            // Shared across windows. Never wait for a slot or grow the pool.
            for _ in 0..4 {
                let scene = renderer.scene(true);
                renderer.uploads.push(MappedScene { scene, ready: Arc::new(AtomicBool::new(true)) });
            }
        }
        Ok((renderer, surface))
    }

    pub fn backend(&self) -> wgpu::Backend {
        self.adapter.get_info().backend
    }

    pub fn surface(&self, target: wgpu::SurfaceTarget<'static>) -> Result<wgpu::Surface<'static>, Error> {
        self.instance.create_surface(target).map_err(error)
    }

    /// Creates a canvas backed by an offscreen RGBA8 GPU texture that hands
    /// premultiplied BGRA pixels to `present` each frame. Used on Linux X11
    /// when EGL/GLES window surfaces fail visual matching or when no X11
    /// compositor is active.
    pub fn offscreen_canvas(&mut self, size: u32, present: FramePresenter) -> Canvas {
        let format = wgpu::TextureFormat::Rgba8Unorm;
        self.prepare(format);
        let target = self.make_offscreen(size.max(1), format, Vec::new(), present);
        Canvas { kind: CanvasKind::Offscreen(target), scene: self.scene(false) }
    }

    fn make_offscreen(
        &self,
        size: u32,
        format: wgpu::TextureFormat,
        mut bgra: Vec<u8>,
        present: FramePresenter,
    ) -> OffscreenTarget {
        let extent = wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&Default::default());
        let row_bytes = (size * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row_bytes * size),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        bgra.resize((size * size * 4) as usize, 0);
        OffscreenTarget { size, format, texture, view, buffer, row_bytes, bgra, present }
    }

    pub fn canvas(&mut self, surface: wgpu::Surface<'static>, size: u32) -> Result<Canvas, Error> {
        let caps = surface.get_capabilities(&self.adapter);
        let format = *caps
            .formats
            .iter()
            .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
            .ok_or_else(|| error("no plain 8-bit format"))?;
        use wgpu::CompositeAlphaMode::{Inherit, PostMultiplied, PreMultiplied};
        let preferred: &[wgpu::CompositeAlphaMode] = if cfg!(target_os = "linux") {
            &[PreMultiplied, PostMultiplied, Inherit]
        } else {
            &[PreMultiplied, PostMultiplied]
        };
        let alpha_mode = preferred
            .iter()
            .copied()
            .find(|m| caps.alpha_modes.contains(m))
            .or_else(|| cfg!(target_os = "linux").then(|| caps.alpha_modes.first().copied()).flatten())
            .ok_or_else(|| error("no transparent windows"))?;
        let mut config = surface
            .get_default_config(&self.adapter, size, size)
            .ok_or_else(|| error("the window cannot be drawn in"))?;
        config.format = format;
        config.alpha_mode = alpha_mode;
        config.present_mode = wgpu::PresentMode::Fifo;
        config.desired_maximum_frame_latency = 2;
        surface.configure(&self.device, &config);
        self.prepare(format);
        Ok(Canvas { kind: CanvasKind::Surface { surface, config }, scene: self.scene(false) })
    }

    fn scene(&self, mapped: bool) -> SceneBuffer {
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: size_of::<Scene>() as u64,
            usage: wgpu::BufferUsages::UNIFORM
                | if mapped { wgpu::BufferUsages::MAP_WRITE } else { wgpu::BufferUsages::COPY_DST },
            mapped_at_creation: mapped,
        });
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
        });
        SceneBuffer { buffer, group }
    }

    fn prepare(&mut self, format: wgpu::TextureFormat) {
        let (device, (vs_module, fs_module)) = (&self.device, self.shaders.modules());
        let layouts = [Some(&self.layout)];
        self.pipelines.entry(format).or_insert_with(|| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &layouts,
                ..Default::default()
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: vs_module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: fs_module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        });
    }

    #[expect(clippy::too_many_arguments, reason = "internal GPU pass encoder")]
    fn encode(
        &self,
        view: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        to: &SceneBuffer,
        figure: &Figure,
        origin: Vec2,
        unit: f32,
        size: u32,
    ) -> wgpu::CommandEncoder {
        let scene = pack_scene(figure, origin, unit, size as f32, size as f32);
        let bytes = bytemuck::bytes_of(&scene);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        // Fall back to the canvas's original buffer on other devices, when
        // all slots are in flight, or when a mapping fails.
        let group = self.uploads.iter().find_map(|slot| slot.upload(&mut encoder, bytes)).unwrap_or_else(|| {
            self.queue.write_buffer(&to.buffer, 0, bytes);
            &to.group
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipelines[&format]);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..6, 0..1);
        drop(pass);
        encoder
    }

    /// Draws `figure` with its origin at `origin`, in pixels, at `unit` pixels
    /// a unit. `before_present` runs once the frame is ready to show.
    pub fn draw(
        &self,
        canvas: &mut Canvas,
        figure: &Figure,
        origin: Vec2,
        unit: f32,
        before_present: impl FnOnce(),
    ) -> Drawn {
        match &mut canvas.kind {
            CanvasKind::Surface { surface, config } => {
                use wgpu::CurrentSurfaceTexture as Current;
                let frame = match surface.get_current_texture() {
                    Current::Success(frame) => frame,
                    Current::Suboptimal(_) | Current::Outdated | Current::Lost => {
                        surface.configure(&self.device, config);
                        match surface.get_current_texture() {
                            Current::Success(frame) | Current::Suboptimal(frame) => frame,
                            _ => return Drawn::NotNow,
                        }
                    }
                    Current::Timeout | Current::Occluded | Current::Validation => return Drawn::NotNow,
                };
                let view = frame.texture.create_view(&Default::default());
                let encoder = self.encode(&view, config.format, &canvas.scene, figure, origin, unit, config.width);
                self.queue.submit([encoder.finish()]);
                before_present();
                self.queue.present(frame);
                Drawn::Yes
            }
            CanvasKind::Offscreen(target) => {
                let size = target.size;
                let extent = wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 };
                let mut encoder =
                    self.encode(&target.view, target.format, &canvas.scene, figure, origin, unit, size);
                encoder.copy_texture_to_buffer(
                    target.texture.as_image_copy(),
                    wgpu::TexelCopyBufferInfo {
                        buffer: &target.buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(target.row_bytes),
                            rows_per_image: None,
                        },
                    },
                    extent,
                );
                self.queue.submit([encoder.finish()]);
                target.buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
                if self.device.poll(wgpu::PollType::wait_indefinitely()).is_err() {
                    return Drawn::NotNow;
                }
                {
                    let Ok(mapped) = target.buffer.slice(..).get_mapped_range() else {
                        target.buffer.unmap();
                        return Drawn::NotNow;
                    };
                    let row_stride = target.row_bytes as usize;
                    let width_bytes = size as usize * 4;
                    let swap_rb = target.format == wgpu::TextureFormat::Rgba8Unorm;
                    for (row_idx, dst_row) in target.bgra.chunks_exact_mut(width_bytes).enumerate() {
                        let src_row = &mapped[row_idx * row_stride..row_idx * row_stride + width_bytes];
                        if swap_rb {
                            for (dst, src) in dst_row.as_chunks_mut::<4>().0.iter_mut().zip(src_row.as_chunks::<4>().0) {
                                dst[0] = src[2];
                                dst[1] = src[1];
                                dst[2] = src[0];
                                dst[3] = src[3];
                            }
                        } else {
                            dst_row.copy_from_slice(src_row);
                        }
                    }
                }
                target.buffer.unmap();
                before_present();
                (target.present)(size, &target.bgra);
                Drawn::Yes
            }
        }
    }

    pub fn resize(&self, canvas: &mut Canvas, size: u32) {
        let size = size.max(1);
        match &mut canvas.kind {
            CanvasKind::Surface { surface, config } => {
                if config.width != size {
                    (config.width, config.height) = (size, size);
                    surface.configure(&self.device, config);
                }
            }
            CanvasKind::Offscreen(target) => {
                if target.size != size {
                    let format = target.format;
                    let bgra = std::mem::take(&mut target.bgra);
                    let present = std::mem::replace(&mut target.present, Box::new(|_, _| {}));
                    *target = self.make_offscreen(size, format, bgra, present);
                }
            }
        }
    }

    /// Draws a figure in the middle of a square image, as large as makes the
    /// longer of its sides `fill` pixels.
    pub fn fitted(&mut self, figure: &Figure, fill: f32, size: u32) -> Result<Vec<u8>, Error> {
        // 128x128 is accurate to <0.25 px at 64x64 tray resolution while cutting
        // startup GPU readback pixel work by 16x compared to 512x512.
        const SIDE: u32 = 128;
        const UNIT: f32 = 0.75;
        let from = vec2(0.5, 0.7) * SIDE as f32;
        let large = self.image(figure, from, UNIT, SIDE)?;
        let (mut least, mut most) = (Vec2::MAX, Vec2::MIN);
        for (i, _) in large.as_chunks::<4>().0.iter().enumerate().filter(|(_, pixel)| pixel[3] > 24) {
            let at = vec2((i as u32 % SIDE) as f32, (i as u32 / SIDE) as f32);
            (least, most) = (least.min(at), most.max(at + 1.0));
        }
        if least.x >= most.x {
            return self.image(figure, from, UNIT, size);
        }
        let unit = fill * UNIT / (most - least).max_element();
        let middle = ((least + most) / 2.0 - from) / UNIT;
        self.image(figure, Vec2::splat(size as f32 / 2.0) - middle * unit, unit, size)
    }

    /// Draws a figure in a square image, as premultiplied RGBA.
    pub fn image(&mut self, figure: &Figure, origin: Vec2, unit: f32, size: u32) -> Result<Vec<u8>, Error> {
        // Reuse an already-compiled plain 8-bit pipeline format (e.g. `Bgra8Unorm` on
        // Windows DX12 / macOS Metal) to avoid a second full shader compile at startup.
        let format = if self.pipelines.contains_key(&wgpu::TextureFormat::Rgba8Unorm) {
            wgpu::TextureFormat::Rgba8Unorm
        } else if self.pipelines.contains_key(&wgpu::TextureFormat::Bgra8Unorm) {
            wgpu::TextureFormat::Bgra8Unorm
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        self.prepare(format);
        let extent = wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let row = (size * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * size),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let view = texture.create_view(&Default::default());
        let mut encoder = self.encode(&view, format, &self.scene(false), figure, origin, unit, size);
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
            },
            extent,
        );
        self.queue.submit([encoder.finish()]);
        let (mapped_tx, mapped_rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            let _ = mapped_tx.send(result);
        });
        // Keep polling until the map callback has run: a completed submission
        // does not guarantee the callback has been delivered on every backend.
        let mapped = loop {
            self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(error)?;
            match mapped_rx.try_recv() {
                Ok(Ok(())) => break buffer.slice(..).get_mapped_range().map_err(error)?,
                Ok(Err(e)) => return Err(error(e)),
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    return Err(error("the buffer map callback went away"));
                }
            }
        };
        let mut pixels: Vec<u8> = mapped.chunks(row as usize).flat_map(|r| &r[..size as usize * 4]).copied().collect();
        if format == wgpu::TextureFormat::Bgra8Unorm {
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        }
        Ok(pixels)
    }
}

/// Clamps default device limits to what the adapter actually supports so older
/// Linux GLES/EGL drivers (e.g. `max_color_attachments = 2`) still succeed.
fn device_limits(adapter_limits: &wgpu::Limits) -> wgpu::Limits {
    wgpu::Limits::default().or_worse_values_from(adapter_limits)
}

#[cfg(test)]
#[test]
fn device_limits_clamp_for_restricted_gles_adapters() {
    let restricted = wgpu::Limits {
        max_color_attachments: 2,
        max_uniform_buffer_binding_size: 16384,
        max_compute_workgroups_per_dimension: 0,
        ..wgpu::Limits::downlevel_webgl2_defaults()
    };
    let requested = device_limits(&restricted);
    assert!(requested.check_limits(&restricted));
    assert_eq!(requested.max_color_attachments, 2);
    assert!(requested.max_uniform_buffer_binding_size >= size_of::<Scene>() as u64);
}

#[cfg(all(test, target_os = "windows", has_precompiled_dxbc))]
#[test]
fn precompiled_dxbc_renders_figure_without_runtime_fxc() {
    let (mut gpu, _) = Renderer::new(None).expect("DX12/WARP renderer");
    let pixels = gpu.image(&Figure::dot(), vec2(16.0, 16.0), 2.0, 32).expect("rendered dot");
    assert!(pixels.iter().any(|&b| b != 0), "precompiled DXBC shader must draw visible pixels");
}

#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
#[test]
#[ignore = "requires an available Apple Silicon Metal device"]
fn mapped_uniforms_reuse_slots_and_fall_back_when_busy() {
    let (mut gpu, _) = Renderer::new(None).unwrap();
    let slots = std::mem::take(&mut gpu.uploads);
    assert!(!slots.is_empty());
    let dot = Figure::dot();
    let at = Vec2::splat(16.);
    let expected = gpu.image(&dot, at, 2., 32).unwrap();
    assert!(expected.iter().any(|&v| v != 0));
    gpu.uploads = slots;
    // Hold every slot until a future submit. An intervening draw must
    // still complete using write_buffer, without waiting or reusing them.
    let mut pending = gpu.device.create_command_encoder(&Default::default());
    let scene = pack_scene(&dot, Vec2::ZERO, 1., 32., 32.);
    for slot in &gpu.uploads {
        assert!(slot.upload(&mut pending, bytemuck::bytes_of(&scene)).is_some());
        assert!(slot.upload(&mut pending, bytemuck::bytes_of(&scene)).is_none());
    }
    assert_eq!(gpu.image(&dot, at, 2., 32).unwrap(), expected);
    gpu.queue.submit([pending.finish()]);
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    for _ in 0..8 {
        assert!(gpu.uploads.iter().all(|slot| slot.ready.load(Ordering::Acquire)));
        assert_eq!(gpu.image(&dot, at, 2., 32).unwrap(), expected);
    }
}
