//! GPU path tracer for Render mode.
//!
//! The viewport already has a wgpu device, so this compute shader runs on
//! Metal, Vulkan, or DX12. One dispatch
//! accumulates a few samples into a buffer. A small pass then tonemaps into
//! the texture egui shows. The CPU tracer remains the fallback for a scene
//! that does not fit in one grid and for a software GPU, and it is what the
//! tests exercise.
//!
//! In the window the trace pass covers a band of rows at a time ([`Bands`]),
//! sized from how long the last band took, so that one submission never runs
//! long enough for a slow mobile GPU's driver to reset the device.

type GuideBuffers = (Vec<[f32; 3]>, Vec<[f32; 3]>);
use crate::clock::Instant;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::wgpu;

use crate::state::{GlassMode, MaterialType, Session};
use crate::trace::{self, GpuLight};

const SAMPLES_PER_FRAME: u32 = 4;
const PIXEL_STRIDE: u64 = 96;
/// Adaptive sampling per pixel: the half buffer and the count it stopped at.
const ADAPT_STRIDE: u64 = 32;
/// The adaptive buffer's counters ahead of its pixels.
const ADAPT_STATS: u64 = 16;
/// A band's GPU time above which the next band is halved, and below which it
/// is doubled. The first lies between two frames of the usual displays: two and
/// three at 60 Hz, five and six at 120 Hz. A browser says that a band is done
/// only between two frames of the page, so there no band takes less than a
/// frame.
const BAND_SLOW: Duration = Duration::from_millis(45);
const BAND_FAST: Duration =
    Duration::from_millis(if cfg!(target_arch = "wasm32") { 20 } else { 12 });
/// A busy moment of the computer makes a single band late. The mean time of
/// about so many bands has to be over [`BAND_SLOW`] too.
const BAND_MEAN: u32 = 8;
/// The window sees that a band is done only when it draws again, so on a
/// display of 75 Hz or less even the smallest band seems to take longer than
/// [`BAND_FAST`]. There a whole sweep doubles the next band, unless one of the
/// last so many was halved.
const BAND_RETRY: u32 = 32;
/// The least that [`Bands::share`] can be: a view of the sky alone.
const BAND_SHARE: f32 = 1.0 / 64.0;
/// The first band and the smallest: one row of workgroups and four. A band is
/// always whole rows of them: the shader does not stop at the band's end, and
/// would trace the rest of a row of workgroups for the next band as well.
const BAND_MIN_ROWS: u32 = 8;
const BAND_FIRST_ROWS: u32 = 32;
/// [`Bands::done`] while a submitted band has not finished.
const BAND_PENDING: u64 = u64::MAX;
/// How often a sweep in bands shows the rows it has traced so far.
const BAND_SHOW: Duration = Duration::from_millis(250);

/// The trace pass in bands of rows: a sweep of bands adds one batch of
/// samples to every pixel. Each band is one submission; the next one waits
/// until the last has finished, and its size follows the time of the last
/// ones. While a sweep takes more than one band, it traces one sample a pixel
/// and the rows traced so far are shown every [`BAND_SHOW`], so a slow GPU
/// fills the frame from the top down.
///
/// A row of the model can cost a hundred times as much as a row of the sky, or
/// as one whose pixels Adaptive sampling has stopped. A band sized by those
/// would run for seconds on the model of a slow phone, so the bands shrink when
/// the model takes up much more of the view and when the stopped pixels start
/// over.
struct Bands {
    /// The rows of a band. Once it holds the whole frame, the rows times the
    /// samples.
    size: u32,
    /// The first row of the next band; 0 starts a sweep.
    next_row: u32,
    /// The samples of the sweep under way, fixed at its first band.
    batch: u32,
    /// Whether the last band ended a sweep that had all the samples of `size`.
    swept: bool,
    /// The mean time of the last bands of this size, about [`BAND_MEAN`] of
    /// them; zero before the first, which decides alone.
    mean: Duration,
    /// How many bands are left of [`BAND_RETRY`].
    retry: u32,
    /// How much of the view the model took up in the last whole sweep, which
    /// is what the size fits.
    share: f32,
    /// The size from before the first pixels stopped, while the sweeps skip
    /// the stopped ones.
    unskipped: Option<u32>,
    /// When a band last ran the display pass.
    shown: Instant,
    /// Nanoseconds the last band took from submission, or [`BAND_PENDING`].
    done: Arc<AtomicU64>,
}

impl Bands {
    fn new() -> Self {
        Self {
            size: BAND_FIRST_ROWS,
            next_row: 0,
            batch: 0,
            swept: false,
            mean: Duration::ZERO,
            retry: 0,
            share: 1.0,
            unskipped: None,
            shown: Instant::now(),
            done: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Whether the last band is still on the GPU.
    fn pending(&self) -> bool {
        self.done.load(Ordering::Acquire) == BAND_PENDING
    }

    /// The next band: its first row and how many rows it has. The first band
    /// of a sweep sets the samples that the sweep adds, `most` or fewer.
    /// `share` is how much of the view the model takes up, and `skips` whether
    /// the sweep skips the pixels that Adaptive sampling has stopped.
    fn next(&mut self, height: u32, share: f32, most: u32, skips: bool) -> [u32; 2] {
        let whole = height.next_multiple_of(BAND_MIN_ROWS);
        let before = self.size;
        self.fit(whole * SAMPLES_PER_FRAME);
        if skips {
            self.unskipped.get_or_insert(self.size);
        } else if let Some(size) = self.unskipped.take() {
            self.size = self.size.min(size);
        }
        let share = share.max(BAND_SHARE);
        if share > 2.0 * self.share {
            let size = (self.size as f32 * self.share / share) as u32;
            let size = size.next_multiple_of(BAND_MIN_ROWS).max(BAND_FIRST_ROWS);
            self.size = self.size.min(size);
            self.share = share;
        }
        let samples = (self.size / whole).clamp(1, SAMPLES_PER_FRAME);
        self.size = self.size.min(whole * samples);
        if self.size != before {
            self.mean = Duration::ZERO;
        }
        if self.next_row == 0 {
            self.batch = samples.min(most);
        }
        let rows = self.size.min(height - self.next_row);
        self.swept = self.next_row + rows == height && self.batch == samples;
        if self.swept {
            self.share = share;
        }
        [self.next_row, rows]
    }

    /// Fits the size to the time of the last bands, up to `most`.
    fn fit(&mut self, most: u32) {
        let took = Duration::from_nanos(self.done.load(Ordering::Acquire));
        let fast = took < BAND_FAST && !took.is_zero();
        self.mean = if self.mean.is_zero() {
            took
        } else {
            (self.mean * (BAND_MEAN - 1) + took) / BAND_MEAN
        };
        self.retry = self.retry.saturating_sub(1);
        if took > BAND_SLOW {
            if self.mean > BAND_SLOW {
                self.size = (self.size / 2).next_multiple_of(BAND_MIN_ROWS);
                self.retry = BAND_RETRY;
            }
        } else if self.size < most && (fast || (self.swept && self.retry == 0)) {
            self.size *= 2;
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    eye: [f32; 4],
    target: [f32; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    origin: [i32; 4],
    dims: [u32; 4],
    /// width, height, first sample, max bounces
    misc0: [u32; 4],
    /// flags, nee candidates, light count, samples in this dispatch
    misc1: [u32; 4],
    /// aperture, focus, sky intensity, horizon softness
    cam: [f32; 4],
    /// sun disc cosine, unused, ema floor, unused
    tone: [f32; 4],
    /// The background's top and bottom rows, 0..1 sRGB (flag 64).
    back_top: [f32; 4],
    back_bottom: [f32; 4],
    /// Adaptive sampling (flag 128): noise threshold, unused x3.
    adapt: [f32; 4],
    /// Firefly clamp: direct, indirect, unused, unused.
    clamp: [f32; 4],
    /// The trace pass's first row (its band), the seed, unused x2.
    band: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuMat {
    ty: u32,
    emission_power: u32,
    roughness: f32,
    metallic: f32,
    emission: f32,
    transparency: f32,
    ior: f32,
    pad: f32,
}

pub struct Tracer {
    trace_pipeline: wgpu::ComputePipeline,
    display_pipeline: wgpu::ComputePipeline,
    adapt_pipeline: wgpu::ComputePipeline,
    blit_pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    blit_layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    materials: wgpu::Buffer,
    palette: wgpu::Buffer,
    voxels: wgpu::Buffer,
    lights: wgpu::Buffer,
    /// Strand BVH nodes and boxes (`trace::GpuScene::strands`).
    strands: wgpu::Buffer,
    pixels: wgpu::Buffer,
    /// Adaptive sampling's counters and per-pixel state (`Adapt` in
    /// `trace.wgsl`). Sized for the frame only while adaptive sampling is
    /// on; otherwise one pixel.
    adapt: wgpu::Buffer,
    /// Pixels `adapt` has room for.
    adapt_pixels: u64,
    /// The adaptive settings of the frame being traced.
    adaptive: Option<trace::Adaptive>,
    linear: wgpu::Texture,
    linear_view: wgpu::TextureView,
    color: wgpu::Texture,
    color_view: wgpu::TextureView,
    bind: wgpu::BindGroup,
    blit_bind: wgpu::BindGroup,
    size: [u32; 2],
    pub(crate) samples: u32,
    origin: [i32; 4],
    dims: [u32; 4],
    /// The first and the last cell of the box round the model.
    bounds: [[i32; 3]; 2],
    light_count: u32,
    scene_key: Option<u64>,
    frame_key: u64,
    packed: bool,
    epoch: u64,
    /// Mixed into the sampler. The viewport leaves this at zero.
    seed: u32,
    oidn_done: bool,
    /// The finished sums on their way to [`Self::finish_post`].
    post: Option<Readback>,
    saving: Option<Saving>,
    /// Headless: only the batch that reaches the cap runs the display and
    /// blit passes, since nobody looks at the frames in between. The sums
    /// are the same either way, so the finished frame is too.
    final_only: bool,
    /// The window traces in bands; headless traces whole frames.
    bands: Option<Bands>,
}

pub struct Frame {
    pub gpu: bool,
    pub samples: u32,
    pub size: [u32; 2],
    pub epoch: u64,
    pub repaint: bool,
}

/// What wgpu adds to `trace.wgsl` to keep it safe: all but the counters that
/// stop a loop without an end. Without them Direct3D 12 compiles the shader in
/// 22 s, not 30 s, and Metal traces 13 to 20% faster.
fn trace_checks() -> wgpu::ShaderRuntimeChecks {
    wgpu::ShaderRuntimeChecks {
        force_loop_bounding: false,
        ..wgpu::ShaderRuntimeChecks::checked()
    }
}

fn trace_shader(device: &wgpu::Device) -> wgpu::ShaderModule {
    let shader = wgpu::ShaderModuleDescriptor {
        label: Some("path-trace"),
        source: wgpu::ShaderSource::Wgsl(TRACE.into()),
    };
    // SAFETY: every loop of `trace.wgsl` ends. A `for` counts by one up to a
    // constant, a limit from `uniforms_for`, or the number of boxes in a leaf.
    // One `while` shifts a number to zero, the other halves a range of lights.
    // The `loop` walks a tree, where a node's children come after it. A test
    // names those three.
    unsafe { device.create_shader_module_trusted(shader, trace_checks()) }
}

impl Tracer {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = trace_shader(device);
        let blit_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("path-trace-blit"),
            source: wgpu::ShaderSource::Wgsl(BLIT.into()),
        });
        let layout = bind_layout(device);
        let trace_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("path-trace"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("path-trace"),
                    bind_group_layouts: &[Some(&layout)],
                    immediate_size: 0,
                }),
            ),
            module: &shader,
            entry_point: Some("trace_main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let display_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("path-trace-display"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("path-trace-display"),
                    bind_group_layouts: &[Some(&layout)],
                    immediate_size: 0,
                }),
            ),
            module: &shader,
            entry_point: Some("display_main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let adapt_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("path-trace-adapt"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("path-trace-adapt"),
                    bind_group_layouts: &[Some(&layout)],
                    immediate_size: 0,
                }),
            ),
            module: &shader,
            entry_point: Some("adapt_main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let blit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("path-trace-blit"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let blit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("path-trace-blit"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("path-trace-blit"),
                    bind_group_layouts: &[Some(&blit_layout)],
                    immediate_size: 0,
                }),
            ),
            vertex: wgpu::VertexState {
                module: &blit_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &blit_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("path-trace-uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let materials = zeros(
            device,
            "path-trace-materials",
            256 * std::mem::size_of::<GpuMat>(),
        );
        let palette = zeros(device, "path-trace-palette", 256 * 16);
        let voxels = zeros(device, "path-trace-voxels", 4);
        let lights = zeros(device, "path-trace-lights", std::mem::size_of::<GpuLight>());
        let strands = zeros(device, "path-trace-strands", 16);
        let pixels = pixel_buffer(device, PIXEL_STRIDE as usize);
        let adapt = adapt_buffer(device, 1);
        let (linear, linear_view) = linear_target(device, 1, 1);
        let (color, color_view) = color_target(device, 1, 1);
        let bind = bind_group(
            device,
            &layout,
            [
                &uniforms, &materials, &palette, &voxels, &lights, &strands, &pixels, &adapt,
            ],
            &linear_view,
        );
        let blit_bind = blit_group(device, &blit_layout, &linear_view);
        Self {
            trace_pipeline,
            display_pipeline,
            adapt_pipeline,
            blit_pipeline,
            layout,
            blit_layout,
            uniforms,
            materials,
            palette,
            voxels,
            lights,
            strands,
            pixels,
            adapt,
            adapt_pixels: 1,
            adaptive: None,
            linear,
            linear_view,
            color,
            color_view,
            bind,
            blit_bind,
            size: [1, 1],
            samples: 0,
            origin: [0; 4],
            dims: [1, 1, 1, 0],
            bounds: [[0; 3]; 2],
            light_count: 0,
            scene_key: None,
            frame_key: 0,
            packed: false,
            epoch: 1,
            seed: 0,
            oidn_done: false,
            post: None,
            saving: None,
            final_only: false,
            bands: Some(Bands::new()),
        }
    }

    /// Build the tracer on a page's device, which says later what went
    /// wrong: `None` when anything did.
    #[cfg(target_arch = "wasm32")]
    pub async fn checked(device: wgpu::Device) -> Option<Self> {
        use wgpu::ErrorFilter::{Internal, OutOfMemory, Validation};
        let [first, second, third] =
            [Internal, OutOfMemory, Validation].map(|filter| device.push_error_scope(filter));
        let tracer = Self::new(&device);
        // Last in, first out.
        for error in [third.pop(), second.pop(), first.pop()] {
            if let Some(error) = error.await {
                log::error!("Render mode uses the CPU: {error}");
                return None;
            }
        }
        Some(tracer)
    }

    pub fn color_texture(&self) -> &wgpu::Texture {
        &self.color
    }

    /// Trace the next batch. `Frame.gpu` is false when the scene does not fit
    /// a single grid, or the frame does not fit the device's limits, and the
    /// caller should use the CPU tracer.
    pub fn advance(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        session: &Session,
        size: [u32; 2],
    ) -> Frame {
        let scene_key = trace::scene_key(session);
        if self.scene_key != Some(scene_key) {
            let limits = device.limits();
            let fits = |scene: &trace::GpuScene| scene_fits(scene, &limits);
            let Some(scene) = trace::gpu_scene(session).filter(fits) else {
                self.scene_key = Some(scene_key);
                self.packed = false;
                return self.frame(false);
            };
            self.upload_scene(device, queue, session, &scene);
            self.scene_key = Some(scene_key);
            self.packed = true;
            self.frame_key = 0;
        }
        #[cfg(target_arch = "wasm32")]
        if crate::web::take_gpu_error() {
            // Most likely the memory: the CPU traces this scene.
            self.packed = false;
        }
        if !self.packed || frame_fits(size, &device.limits()).is_err() {
            return self.frame(false);
        }
        // The tone map is in the GPU's frame. The CPU's gets it as it is shown.
        let key = trace::frame_key(session, size) ^ session.aces as u64;
        let size_changed = self.size != size;
        if size_changed {
            self.resize(device, size);
        }
        if size_changed || self.frame_key != key {
            self.samples = 0;
            if let Some(bands) = &mut self.bands {
                bands.next_row = 0;
            }
            self.frame_key = key;
            self.adaptive = trace::Adaptive::from_session(session);
            let wanted = if self.adaptive.is_some() {
                (size[0] as u64) * (size[1] as u64)
            } else {
                1
            };
            if self.adapt_pixels != wanted {
                self.adapt.destroy();
                self.adapt = adapt_buffer(device, wanted);
                self.adapt_pixels = wanted;
                self.rebind(device);
            }
        }
        let cap = session.max_samples.clamp(1, 8192) as u32;
        let mut batch = cap.saturating_sub(self.samples).min(SAMPLES_PER_FRAME);
        if self.adaptive.is_some() {
            // A sweep in several bands adds one sample, so the count can stand
            // between two checks: the next sweep ends at the check.
            batch = batch.min(trace::Adaptive::until_check(self.samples));
        }
        if self.bands.is_some() {
            // Runs the callback of a band that has finished.
            let _ = device.poll(wgpu::PollType::Poll);
        }
        if self.bands.as_ref().is_some_and(Bands::pending) {
            // After the frame's last band too: seen only when the user moves
            // something, it would seem to have taken the whole pause.
            let mut frame = self.frame(true);
            frame.repaint = true;
            return frame;
        }
        if batch > 0 {
            // Bloom and the denoiser are due again after these samples.
            self.oidn_done = false;
            self.post = None;
            let height = size[1];
            let rows = match &mut self.bands {
                Some(bands) => {
                    let share = trace::share_of_view(session, size, self.bounds);
                    let adaptive = self.adaptive.as_ref();
                    let skips = adaptive.is_some_and(|it| self.samples >= it.min_samples);
                    let rows = bands.next(height, share, batch, skips);
                    batch = bands.batch;
                    rows
                }
                None => [0, height],
            };
            let last = rows[0] + rows[1] >= height;
            let display = match &mut self.bands {
                Some(bands) => {
                    let show = last || bands.shown.elapsed() >= BAND_SHOW;
                    if show {
                        bands.shown = Instant::now();
                    }
                    show
                }
                None => last && (!self.final_only || self.samples + batch >= cap),
            };
            self.dispatch(device, queue, session, batch, rows, last, display);
            if let Some(bands) = &mut self.bands {
                bands.next_row = if last { 0 } else { rows[0] + rows[1] };
            }
            if last {
                self.samples += batch;
            }
        }
        let mut frame = self.frame(true);
        frame.repaint = self.samples < cap || self.bands.as_ref().is_some_and(Bands::pending);
        frame
    }

    /// Save the finished frame as a PNG at `path`; [`Self::saved`] says how
    /// that went. `wake` runs once the frame has left the GPU.
    pub fn save_png(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        path: PathBuf,
        session: &Session,
        wake: impl FnOnce() + Send + 'static,
    ) {
        let [width, height] = self.size;
        let bones = session.show_bones.then(|| {
            let mut rgba = vec![0; width as usize * height as usize * 4];
            trace::draw_bone_overlay(&mut rgba, width, height, session);
            rgba
        });
        self.saving = Some(Saving {
            path,
            size: self.size,
            bones,
            frame: self.copy_color(device, queue, wake),
        });
    }

    /// The file the last [`Self::save_png`] wrote, or why it did not. `None`
    /// without one, and while a browser still waits for the frame.
    pub fn saved(&mut self, device: &wgpu::Device) -> Option<(PathBuf, Result<(), String>)> {
        let saving = self.saving.take()?;
        let [width, height] = saving.size;
        let Some(frame) = saving.frame.take(device, |bytes| rows(bytes, saving.size)) else {
            self.saving = Some(saving);
            return None;
        };
        let written = frame.and_then(|mut rgba| {
            if let Some(bones) = &saving.bones {
                let pixels = rgba.chunks_exact_mut(4).zip(bones.chunks_exact(4));
                for (pixel, bone) in pixels.filter(|(_, bone)| bone[3] != 0) {
                    pixel.copy_from_slice(bone);
                }
            }
            trace::write_rgba_png(&saving.path, width, height, &rgba)
        });
        Some((saving.path, written))
    }

    /// A save still waits for its frame.
    pub fn is_saving(&self) -> bool {
        self.saving.is_some()
    }

    /// Copy the display texture out, its rows padded ([`rows`]).
    fn copy_color(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wake: impl FnOnce() + Send + 'static,
    ) -> Readback {
        let [width, height] = self.size;
        let row = padded_row(width);
        let bytes = u64::from(row) * u64::from(height);
        let copy = |encoder: &mut wgpu::CommandEncoder, buffer: &wgpu::Buffer| {
            encoder.copy_texture_to_buffer(
                self.color.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row),
                        rows_per_image: Some(height),
                    },
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        };
        Readback::new(device, queue, bytes, copy, wake)
    }

    /// Copy the sums of every pixel out ([`GpuPixel`]).
    fn copy_pixels(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wake: impl FnOnce() + Send + 'static,
    ) -> Readback {
        let bytes = u64::from(self.size[0]) * u64::from(self.size[1]) * PIXEL_STRIDE;
        let copy = |encoder: &mut wgpu::CommandEncoder, buffer: &wgpu::Buffer| {
            encoder.copy_buffer_to_buffer(&self.pixels, 0, buffer, 0, bytes);
        };
        Readback::new(device, queue, bytes, copy, wake)
    }

    pub fn set_seed(&mut self, seed: u32) {
        if self.seed != seed {
            // Another seed is another frame, even at the same camera.
            self.frame_key = 0;
        }
        self.seed = seed;
    }

    /// Finish the accumulation into the display texture on the CPU, when
    /// the frame needs more than the display shader does: Open Image
    /// Denoise, or bloom. Otherwise this leaves the shader's frame (and its
    /// edge filter) in place. False while a browser still waits for the
    /// GPU's sums: `wake` asks for the frame that calls this again.
    pub fn finish_post(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        session: &Session,
        wake: impl FnOnce() + Send + 'static,
    ) -> Result<bool, String> {
        let oidn = crate::denoise::uses_oidn(session);
        let bloom = trace::Bloom::of(session);
        let due = oidn || bloom.is_some();
        if !due || self.oidn_done || self.samples < session.render_sample_cap() {
            self.post = None;
            return Ok(true);
        }
        let sums = match self.post.take() {
            Some(sums) => sums,
            None => self.copy_pixels(device, queue, wake),
        };
        let backdrop = session.render_background;
        let read = |bytes: &[u8]| Means::of(bytes, oidn, backdrop.is_some());
        let Some(means) = sums.take(device, read) else {
            self.post = Some(sums);
            return Ok(false);
        };
        // Also when it fails: the shader's frame stays, and the next paint
        // does not fail again.
        self.oidn_done = true;
        let Means {
            mut color,
            first_albedo,
            albedo,
            normal,
            coverage,
        } = means?;
        if oidn {
            crate::denoise::denoise_buffers(
                &mut color,
                &albedo,
                &normal,
                self.size[0],
                self.size[1],
                crate::denoise::noisy_guides(session),
                session.denoise_quality,
            )?;
        } else if session.denoise {
            // The display shader's edge filter, as the CPU tracer runs it.
            color = trace::edge_filtered(
                &color,
                &first_albedo,
                backdrop.map(|_| coverage.as_slice()),
                self.size[0],
                self.size[1],
            );
        }
        let rgba = trace::finish_rgba(
            color,
            backdrop.map(|_| coverage.as_slice()),
            session,
            bloom,
            self.size[0],
            self.size[1],
        );
        let width = self.size[0];
        let height = self.size[1];
        let row = padded_row(width);
        let mut packed = vec![0u8; (row * height) as usize];
        for y in 0..height as usize {
            let src = y * (width as usize) * 4;
            let dst = y * row as usize;
            packed[dst..dst + (width as usize) * 4]
                .copy_from_slice(&rgba[src..src + (width as usize) * 4]);
        }
        queue.write_texture(
            self.color.as_image_copy(),
            &packed,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        Ok(true)
    }

    pub fn read_guides(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<GuideBuffers, String> {
        self.copy_pixels(device, queue, || {})
            .wait(device, |bytes| {
                pixels(bytes)
                    .map(|pixel| {
                        let [albedo, normal] = [pixel.albedo, pixel.normal];
                        (
                            [albedo[0], albedo[1], albedo[2]],
                            [normal[0], normal[1], normal[2]],
                        )
                    })
                    .unzip()
            })
    }

    /// Samples traced per pixel, on average: the cap unless adaptive
    /// sampling stopped pixels early, read from the adaptive counters.
    pub fn mean_samples(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<f64, String> {
        if self.adaptive.is_none() || self.samples == 0 {
            return Ok(f64::from(self.samples));
        }
        let copy = |encoder: &mut wgpu::CommandEncoder, buffer: &wgpu::Buffer| {
            encoder.copy_buffer_to_buffer(&self.adapt, 0, buffer, 0, ADAPT_STATS);
        };
        let words: [u32; 4] = Readback::new(device, queue, ADAPT_STATS, copy, || {})
            .wait(device, bytemuck::pod_read_unaligned)?;
        let pixels = (self.size[0] as u64) * (self.size[1] as u64);
        let stopped = u64::from(words[0]).min(pixels);
        let stopped_sum = u64::from(words[1]) + (u64::from(words[2]) << 32);
        let total = stopped_sum + (pixels - stopped) * u64::from(self.samples);
        Ok(total as f64 / pixels.max(1) as f64)
    }

    fn frame(&self, gpu: bool) -> Frame {
        Frame {
            gpu,
            samples: self.samples,
            size: self.size,
            epoch: self.epoch,
            repaint: false,
        }
    }

    fn upload_scene(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        session: &Session,
        scene: &trace::GpuScene,
    ) {
        let mats: Vec<GpuMat> = session
            .materials
            .iter()
            .map(|material| GpuMat {
                ty: match material.ty {
                    MaterialType::Diffuse => 0,
                    MaterialType::Metal => 1,
                    MaterialType::Emissive => 2,
                    MaterialType::Glass => 3,
                },
                emission_power: material.emission_power.max(1) as u32,
                roughness: material.roughness,
                metallic: material.metallic,
                emission: material.emission,
                transparency: material.transparency,
                ior: material.ior,
                pad: 0.0,
            })
            .collect();
        let palette: Vec<[f32; 4]> = session
            .palette
            .iter()
            .map(|rgba| {
                let rgb = trace::linear_rgb(*rgba);
                [rgb[0], rgb[1], rgb[2], 1.0]
            })
            .collect();
        queue.write_buffer(&self.materials, 0, bytemuck::cast_slice(&mats));
        queue.write_buffer(&self.palette, 0, bytemuck::cast_slice(&palette));
        for old in [&self.voxels, &self.lights, &self.strands] {
            old.destroy();
        }
        self.voxels = storage(device, queue, "path-trace-voxels", &scene.cells);
        self.lights = storage(device, queue, "path-trace-lights", &scene.lights);
        self.strands = storage(device, queue, "path-trace-strands", &scene.strands);
        self.bounds = scene.bounds();
        self.origin = scene.origin;
        self.dims = scene.dims;
        // The free fourth lanes carry the strand layout: where the boxes
        // start, and how many BVH nodes there are (0 for none).
        self.origin[3] = scene.box_base as i32;
        self.dims[3] = scene.nodes;
        self.light_count = scene.lights.len() as u32;
        self.rebind(device);
    }

    fn resize(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        let pixels = (size[0] as u64) * (size[1] as u64) * PIXEL_STRIDE;
        // About 100 MB, and a window being resized comes here every frame. A
        // browser frees what is only dropped when it collects its garbage.
        self.pixels.destroy();
        self.linear.destroy();
        self.color.destroy();
        self.pixels = pixel_buffer(device, pixels.max(PIXEL_STRIDE) as usize);
        let (linear, linear_view) = linear_target(device, size[0], size[1]);
        let (color, color_view) = color_target(device, size[0], size[1]);
        self.linear = linear;
        self.linear_view = linear_view;
        self.color = color;
        self.color_view = color_view;
        self.size = size;
        self.epoch = self.epoch.wrapping_add(1);
        self.rebind(device);
    }

    fn rebind(&mut self, device: &wgpu::Device) {
        self.bind = bind_group(
            device,
            &self.layout,
            [
                &self.uniforms,
                &self.materials,
                &self.palette,
                &self.voxels,
                &self.lights,
                &self.strands,
                &self.pixels,
                &self.adapt,
            ],
            &self.linear_view,
        );
        self.blit_bind = blit_group(device, &self.blit_layout, &self.linear_view);
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        session: &Session,
        batch: u32,
        rows: [u32; 2],
        last: bool,
        display: bool,
    ) {
        let mut uniforms = uniforms_for(session, self, batch);
        uniforms.band[0] = rows[0];
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("path-trace"),
        });
        if self.samples == 0 && rows[0] == 0 && rows[1] < self.size[1] {
            // Rows a band has not reached yet show black, not the last frame.
            encoder.clear_buffer(&self.pixels, 0, None);
        }
        if self.adaptive.is_some() && self.samples == 0 && rows[0] == 0 {
            encoder.clear_buffer(&self.adapt, 0, Some(ADAPT_STATS));
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("path-trace"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.trace_pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.dispatch_workgroups(self.size[0].div_ceil(8), rows[1].div_ceil(8), 1);
        }
        let cap = session.render_sample_cap();
        if last
            && self
                .adaptive
                .is_some_and(|adaptive| adaptive.checks_at(self.samples + batch, cap))
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("path-trace-adapt"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.adapt_pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.dispatch_workgroups(self.size[0].div_ceil(8), self.size[1].div_ceil(8), 1);
        }
        if display {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("path-trace-display"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.display_pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.dispatch_workgroups(self.size[0].div_ceil(8), self.size[1].div_ceil(8), 1);
        }
        if display {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("path-trace-blit"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.blit_pipeline);
            pass.set_bind_group(0, &self.blit_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit(Some(encoder.finish()));
        if let Some(bands) = &self.bands {
            let done = Arc::clone(&bands.done);
            done.store(BAND_PENDING, Ordering::Release);
            let start = Instant::now();
            queue.on_submitted_work_done(move || {
                let nanos = start
                    .elapsed()
                    .as_nanos()
                    .clamp(1, u128::from(BAND_PENDING - 1));
                done.store(nanos as u64, Ordering::Release);
            });
        }
    }
}

fn uniforms_for(session: &Session, tracer: &Tracer, batch: u32) -> Uniforms {
    let eye = session.eye();
    let mut flags = 0u32;
    if session.stochastic_gi {
        flags |= 1;
    }
    if session.aces {
        flags |= 2;
    }
    if session.denoise && !crate::denoise::uses_oidn(session) {
        flags |= 4;
    }
    if session.atmospheric_sky {
        flags |= 8;
    }
    if session.power_weighted_nee {
        flags |= 16;
    }
    if session.glass_mode == GlassMode::Absorption {
        flags |= 32;
    }
    if session.render_background.is_some() {
        flags |= 64;
    }
    if tracer.adaptive.is_some() {
        flags |= 128;
    }
    if session.orthographic {
        flags |= 256;
    }
    let [back_top, back_bottom] = session
        .render_background
        .map_or([[0.0; 4]; 2], |background| background.uniforms());
    let sun = sun_direction(session);
    Uniforms {
        eye: [eye.x, eye.y, eye.z, 0.0],
        target: [session.target.x, session.target.y, session.target.z, 0.0],
        sun_dir: sun,
        sun_color: [
            session.sun_color[0],
            session.sun_color[1],
            session.sun_color[2],
            session.sun_intensity.max(0.0),
        ],
        origin: tracer.origin,
        dims: tracer.dims,
        misc0: [
            tracer.size[0],
            tracer.size[1],
            tracer.samples,
            session.max_bounces.clamp(1, 8) as u32,
        ],
        misc1: [
            flags,
            session.nee_ris.clamp(1, 32) as u32,
            tracer.light_count,
            batch,
        ],
        cam: [
            session.aperture.max(0.0),
            session.focus_distance,
            session.sky_intensity.max(0.0),
            session.horizon_softness.max(0.0),
        ],
        tone: [
            (session.sun_disc.max(0.1).to_radians() * 0.5).cos(),
            0.0,
            session.ema_floor.clamp(0.0, 1.0),
            0.0,
        ],
        back_top,
        back_bottom,
        adapt: [
            tracer.adaptive.map_or(0.0, |adaptive| adaptive.threshold),
            0.0,
            0.0,
            0.0,
        ],
        clamp: [
            session.direct_clamp.max(0.0),
            session.indirect_clamp.max(0.0),
            0.0,
            0.0,
        ],
        band: [0, tracer.seed, 0, 0],
    }
}

fn sun_direction(session: &Session) -> [f32; 4] {
    let e = session.sun_elevation.to_radians();
    let a = session.sun_azimuth.to_radians();
    let dir = glam::Vec3::new(a.cos() * e.cos(), a.sin() * e.cos(), e.sin());
    let dir = if dir.length_squared() < 1.0e-6 {
        glam::Vec3::new(0.3, 0.2, 0.9).normalize()
    } else {
        dir.normalize()
    };
    [dir.x, dir.y, dir.z, 0.0]
}

/// A storage buffer of `data`, or of one zero when there is none: a binding
/// is never empty.
fn storage<T: bytemuck::Pod>(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    data: &[T],
) -> wgpu::Buffer {
    let buffer = zeros(
        device,
        label,
        std::mem::size_of_val(data).max(size_of::<T>()),
    );
    if !data.is_empty() {
        queue.write_buffer(&buffer, 0, bytemuck::cast_slice(data));
    }
    buffer
}

fn zeros(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size.max(4) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn pixel_buffer(device: &wgpu::Device, size: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("path-trace-pixels"),
        size: size.max(4) as u64,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

/// The adaptive sampling buffer: its counters, then `pixels` pixels.
fn adapt_buffer(device: &wgpu::Device, pixels: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("path-trace-adapt"),
        size: ADAPT_STATS + pixels.max(1) * ADAPT_STRIDE,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

/// Whether a `size` frame fits `limits`: the pixel buffer is bound whole as
/// one storage buffer, and the two targets are 2D textures of that size.
pub(crate) fn frame_fits(size: [u32; 2], limits: &wgpu::Limits) -> Result<(), String> {
    let side = size[0].max(size[1]);
    if side > limits.max_texture_dimension_2d {
        return Err(format!(
            "a {}x{} frame is wider than this GPU's {} pixel texture limit",
            size[0], size[1], limits.max_texture_dimension_2d
        ));
    }
    let bytes = (size[0] as u64) * (size[1] as u64) * PIXEL_STRIDE;
    let cap = limits
        .max_buffer_size
        .min(limits.max_storage_buffer_binding_size);
    if bytes > cap {
        return Err(format!(
            "a {}x{} frame needs {} MiB of GPU memory in one buffer; this GPU allows {} MiB",
            size[0],
            size[1],
            bytes.div_ceil(1 << 20),
            cap >> 20
        ));
    }
    Ok(())
}

/// Whether the window traces on this GPU. The shaders need seven storage
/// buffers, a storage texture, and groups of 8 by 8; OpenGL ES 3.0 and WebGL 2
/// have no compute shaders at all. A software GPU (WARP, lavapipe) is the
/// processor again, where the CPU tracer draws the same frame at once.
pub(crate) fn supported(adapter: &wgpu::AdapterInfo, limits: &wgpu::Limits) -> bool {
    adapter.device_type != wgpu::DeviceType::Cpu
        && limits.max_storage_buffers_per_shader_stage >= 7
        && limits.max_storage_textures_per_shader_stage >= 1
        && limits.max_compute_invocations_per_workgroup >= 64
        && limits.max_compute_workgroup_size_x >= 8
        && limits.max_compute_workgroup_size_y >= 8
}

/// An error where no still can be traced on this GPU. Windows' software one
/// (WARP) runs the trace shader for minutes and leaves the picture black.
fn traces_stills(adapter: &wgpu::AdapterInfo) -> Result<(), String> {
    if adapter.device_type == wgpu::DeviceType::Cpu && adapter.backend == wgpu::Backend::Dx12 {
        return Err(format!(
            "{} is software, not a GPU; omit --gpu to use the CPU tracer",
            adapter.name
        ));
    }
    Ok(())
}

/// Whether the scene's buffers fit `limits`, each bound whole.
fn scene_fits(scene: &trace::GpuScene, limits: &wgpu::Limits) -> bool {
    let cap = limits
        .max_buffer_size
        .min(limits.max_storage_buffer_binding_size);
    [
        size_of_val(&scene.cells[..]),
        size_of_val(&scene.lights[..]),
        size_of_val(&scene.strands[..]),
    ]
    .iter()
    .all(|bytes| *bytes as u64 <= cap)
}

fn padded_row(width: u32) -> u32 {
    width.saturating_mul(4).div_ceil(256) * 256
}

/// The RGBA rows of a copied texture, without their padding.
fn rows(bytes: &[u8], size: [u32; 2]) -> Vec<u8> {
    let width = size[0] as usize * 4;
    let mut rgba = Vec::with_capacity(width * size[1] as usize);
    for row in bytes.chunks_exact(padded_row(size[0]) as usize) {
        rgba.extend_from_slice(&row[..width]);
    }
    rgba
}

/// GPU memory on its way to the CPU.
struct Readback {
    buffer: wgpu::Buffer,
    /// How the mapping went, once the GPU has done the copy.
    mapped: Arc<Mutex<Option<Result<(), wgpu::BufferAsyncError>>>>,
}

impl Readback {
    /// `copy` records the copy of `bytes` bytes into the buffer it gets;
    /// `wake` runs once they can be read.
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bytes: u64,
        copy: impl FnOnce(&mut wgpu::CommandEncoder, &wgpu::Buffer),
        wake: impl FnOnce() + Send + 'static,
    ) -> Self {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("path-trace-readback"),
            size: bytes.max(4),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("path-trace-readback"),
        });
        copy(&mut encoder, &buffer);
        queue.submit(Some(encoder.finish()));
        let mapped = Arc::new(Mutex::new(None));
        let answer = Arc::clone(&mapped);
        buffer.map_async(wgpu::MapMode::Read, .., move |result| {
            *answer.lock().expect("render readback") = Some(result);
            wake();
        });
        Self { buffer, mapped }
    }

    /// What `read` makes of the bytes. A browser's page may not wait for the
    /// GPU and gets `None` until it has answered.
    fn take<T>(
        &self,
        device: &wgpu::Device,
        read: impl FnOnce(&[u8]) -> T,
    ) -> Option<Result<T, String>> {
        let failed = |err: &dyn std::fmt::Display| format!("Could not read the render: {err}");
        if !cfg!(target_arch = "wasm32") {
            if let Err(err) = device.poll(wgpu::PollType::wait_indefinitely()) {
                return Some(Err(failed(&err)));
            }
        }
        if let Err(err) = self.mapped.lock().expect("render readback").take()? {
            return Some(Err(failed(&err)));
        }
        let value = match self.buffer.get_mapped_range(..) {
            Ok(bytes) => Ok(read(&bytes)),
            Err(err) => Err(failed(&err)),
        };
        self.buffer.unmap();
        Some(value)
    }

    /// The same for a caller with no frames to wait in, so not in a browser.
    fn wait<T>(&self, device: &wgpu::Device, read: impl FnOnce(&[u8]) -> T) -> Result<T, String> {
        self.take(device, read)
            .unwrap_or_else(|| Err("Render readback was dropped.".into()))
    }
}

/// The sums of a large frame are 100 MB, also when a new frame makes them
/// useless before they arrive.
impl Drop for Readback {
    fn drop(&mut self) {
        self.buffer.destroy();
    }
}

/// A finished frame on its way into a PNG.
struct Saving {
    path: PathBuf,
    size: [u32; 2],
    /// The skeleton to lay over it, drawn when the save began: the view may
    /// have turned since.
    bones: Option<Vec<u8>>,
    frame: Readback,
}

/// The copied sums ([`Tracer::copy_pixels`]), pixel by pixel.
fn pixels(bytes: &[u8]) -> impl Iterator<Item = GpuPixel> + '_ {
    bytes
        .chunks_exact(size_of::<GpuPixel>())
        .map(bytemuck::pod_read_unaligned)
}

/// Every pixel's sums as the averages [`Tracer::finish_post`] works on.
struct Means {
    color: Vec<[f32; 3]>,
    first_albedo: Vec<[f32; 3]>,
    albedo: Vec<[f32; 3]>,
    normal: Vec<[f32; 3]>,
    coverage: Vec<f32>,
}

impl Means {
    fn of(bytes: &[u8], oidn: bool, backdrop: bool) -> Self {
        let count = bytes.len() / size_of::<GpuPixel>();
        let mut means = Self {
            color: Vec::with_capacity(count),
            first_albedo: Vec::with_capacity(count),
            albedo: Vec::with_capacity(count),
            normal: Vec::with_capacity(count),
            coverage: Vec::with_capacity(count),
        };
        for pixel in pixels(bytes) {
            // albedo.w is the samples this pixel took: fewer than the cap
            // where adaptive sampling stopped it.
            let n = pixel.albedo[3].max(1.0);
            // With a background, sum.w counts the samples that hit a cell
            // and the rim's colour is the mean of those.
            let hits = if backdrop { pixel.sum[3] } else { n };
            if oidn {
                let mean = if hits > 0.0 { hits } else { 1.0 };
                means.color.push([
                    pixel.sum[0] / mean,
                    pixel.sum[1] / mean,
                    pixel.sum[2] / mean,
                ]);
            } else if backdrop && pixel.shown[3] < 1.0 {
                // `covered` in trace.wgsl: the hit mean on the rim.
                let mean = hits.max(1.0);
                means.color.push([
                    pixel.sum[0] / mean,
                    pixel.sum[1] / mean,
                    pixel.sum[2] / mean,
                ]);
            } else {
                let shown = pixel.shown;
                means.color.push([shown[0], shown[1], shown[2]]);
            }
            // The guides average the samples that hit, like the colour.
            let guide = if pixel.sum[3] > 0.0 {
                1.0 / pixel.sum[3]
            } else {
                0.0
            };
            let mean_of = |sum: [f32; 4]| [sum[0] * guide, sum[1] * guide, sum[2] * guide];
            means.albedo.push(mean_of(pixel.aux_albedo));
            means.normal.push(mean_of(pixel.aux_normal));
            let first = pixel.albedo;
            means.first_albedo.push([first[0], first[1], first[2]]);
            means.coverage.push(hits / n);
        }
        means
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuPixel {
    sum: [f32; 4],
    shown: [f32; 4],
    albedo: [f32; 4],
    normal: [f32; 4],
    /// Sums over every sample; see `Pixel` in trace.wgsl.
    aux_albedo: [f32; 4],
    aux_normal: [f32; 4],
}

pub struct GpuFrame {
    pub width: u32,
    pub height: u32,
    /// Samples traced per pixel, on average.
    pub mean_samples: f64,
    pub rgba: Vec<u8>,
    pub albedo: Vec<[f32; 3]>,
    pub normal: Vec<[f32; 3]>,
}

/// A headless wgpu device, its queue, and a tracer, opened once and reused
/// by every frame of a render sequence. The tracer keeps the uploaded scene
/// while `trace::scene_key` holds and restarts the accumulation when the
/// camera or a setting changes, so a frame is the same as on a fresh device.
pub struct Headless {
    device: wgpu::Device,
    queue: wgpu::Queue,
    tracer: Tracer,
}

impl Headless {
    /// Open the device, checking that a `size` frame fits its limits. Not in
    /// a browser: this waits for the GPU.
    pub fn new(size: [u32; 2]) -> Result<Self, String> {
        if cfg!(target_arch = "wasm32") {
            return Err("no GPU without a window; omit --gpu to use the CPU tracer".into());
        }
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .map_err(|err| format!("no GPU adapter: {err}"))?;
        traces_stills(&adapter.get_info())?;
        let limits = adapter.limits();
        frame_fits(size, &limits)
            .map_err(|err| format!("{err}; omit --gpu to use the CPU tracer"))?;
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("froxel run render"),
            required_limits: limits,
            ..Default::default()
        }))
        .map_err(|err| format!("could not open a GPU device: {err}"))?;
        let mut tracer = Tracer::new(&device);
        tracer.final_only = true;
        tracer.bands = None;
        Ok(Self {
            device,
            queue,
            tracer,
        })
    }

    /// Upload the scene again on the next frame, for a model that changed
    /// without its `trace::scene_key` changing (another session).
    pub fn forget_scene(&mut self) {
        self.tracer.scene_key = None;
    }

    /// One finished frame of `session` at `size`; `session.max_samples` is the cap.
    /// The albedo and normal guides are read back only with `guides` (they
    /// are 64 bytes a pixel); without it they are empty.
    pub fn render(
        &mut self,
        session: &Session,
        size: [u32; 2],
        seed: u32,
        guides: bool,
    ) -> Result<GpuFrame, String> {
        let (device, queue, tracer) = (&self.device, &self.queue, &mut self.tracer);
        frame_fits(size, &device.limits())
            .map_err(|err| format!("{err}; omit --gpu to use the CPU tracer"))?;
        tracer.set_seed(seed);
        let cap = session.render_sample_cap();
        loop {
            let frame = tracer.advance(device, queue, session, size);
            if !frame.gpu {
                return Err("this scene does not fit one grid; omit --gpu".into());
            }
            if frame.samples >= cap {
                break;
            }
        }
        if let Err(err) = tracer.finish_post(device, queue, session, || {}) {
            // The frame is not finished: another call traces it again.
            tracer.frame_key = 0;
            return Err(err);
        }
        let rgba = tracer
            .copy_color(device, queue, || {})
            .wait(device, |bytes| rows(bytes, size))?;
        let mean_samples = tracer.mean_samples(device, queue)?;
        let (albedo, normal) = if guides {
            tracer.read_guides(device, queue)?
        } else {
            (Vec::new(), Vec::new())
        };
        Ok(GpuFrame {
            width: size[0],
            height: size[1],
            mean_samples,
            rgba,
            albedo,
            normal,
        })
    }
}

pub(crate) fn block_on<F: std::future::Future>(future: F) -> F::Output {
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
    fn raw() -> RawWaker {
        fn clone(_: *const ()) -> RawWaker {
            raw()
        }
        fn noop(_: *const ()) {}
        static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    let waker = unsafe { Waker::from_raw(raw()) };
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::sleep(std::time::Duration::from_millis(1)),
        }
    }
}

fn linear_target(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("path-trace-linear"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    (texture, view)
}

fn color_target(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("path-trace-color"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            // finish_post writes the denoised frame in.
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[wgpu::TextureFormat::Rgba8Unorm],
    });
    let view = texture.create_view(&Default::default());
    (texture, view)
}

fn bind_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let storage = |binding, read_only| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("path-trace"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            storage(1, true),
            storage(2, true),
            storage(3, true),
            storage(4, true),
            storage(5, false),
            storage(7, true),
            storage(8, false),
            wgpu::BindGroupLayoutEntry {
                binding: 6,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::Rgba16Float,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            },
        ],
    })
}

fn bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    [uniforms, materials, palette, voxels, lights, strands, pixels, adapt]: [&wgpu::Buffer; 8],
    linear: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("path-trace"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: materials.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: palette.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: voxels.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: lights.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: pixels.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: strands.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 8,
                resource: adapt.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: wgpu::BindingResource::TextureView(linear),
            },
        ],
    })
}

fn blit_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    linear: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("path-trace-blit"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(linear),
        }],
    })
}

const TRACE: &str = include_str!("trace.wgsl");

const BLIT: &str = include_str!("blit.wgsl");

#[cfg(test)]
#[path = "../tests/trace_gpu.rs"]
mod tests;
