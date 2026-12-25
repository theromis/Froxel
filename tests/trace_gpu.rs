use super::*;

fn block_on<F: std::future::Future>(future: F) -> F::Output {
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

#[test]
fn the_trace_shader_builds_on_a_gpu() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let Ok(adapter) = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
    else {
        return;
    };
    let (device, _queue) =
        block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("device");
    let _tracer = Tracer::new(&device);
}

/// Direct3D 12 compiles the shaders with FXC, which refuses `v[axis] = x` on
/// a vector in a loop (X3500, X3511): only an array is written by its index.
#[test]
fn the_shaders_write_no_vector_by_index() {
    for shader in [TRACE, BLIT] {
        for line in shader.lines() {
            let (left, _) = line.split_once('=').unwrap_or_default();
            let left = left.trim_end_matches(['+', '-', '*', '/', ' ']);
            let Some((name, _)) = left
                .trim_start()
                .strip_suffix(']')
                .and_then(|left| left.rsplit_once('['))
            else {
                continue;
            };
            assert!(
                name.contains(' ') || shader.contains(&format!("var {name}: array<")),
                "a select over the whole vector instead: {line}"
            );
        }
    }
}

/// wgpu does not stop a loop of the path tracer that goes on for ever
/// (`trace_shader`): one written here has to end for any scene and setting.
#[test]
fn the_trace_shader_has_no_other_open_loops() {
    let mut open = Vec::new();
    for line in TRACE.lines().map(str::trim) {
        if line.starts_with("while") || line.starts_with("loop") {
            open.push(line);
        } else if line.starts_with("for") {
            assert!(
                line.contains(" < ") || line.contains(" <= "),
                "counts up to a limit: {line}"
            );
            assert!(line.ends_with("++) {"), "counts by one: {line}");
        }
    }
    assert_eq!(
        open,
        ["while (index != 0u) {", "loop {", "while (lo < hi) {"]
    );
}

/// What a Windows PC without a Vulkan driver does: wgpu draws with Direct3D 12
/// there and, without `dxcompiler.dll`, compiles the shaders with FXC, the
/// older compiler that Windows has. naga's defaults and the flags are those of
/// wgpu-hal's `create_pipeline_layout` and `compile_fxc`.
#[cfg(windows)]
#[test]
fn fxc_compiles_the_shaders() {
    use wgpu::naga::{back::hlsl, front::wgsl, valid, ShaderStage};
    use windows::core::{s, PCSTR};
    use windows::Win32::Graphics::Direct3D::Fxc::{D3DCompile, D3DCOMPILE_ENABLE_STRICTNESS};

    for (shader, checks) in [
        (TRACE, trace_checks()),
        (BLIT, wgpu::ShaderRuntimeChecks::checked()),
    ] {
        let options = hlsl::Options {
            force_loop_bounding: checks.force_loop_bounding,
            ..Default::default()
        };
        let module = wgsl::parse_str(shader).expect("WGSL");
        let info = valid::Validator::new(Default::default(), valid::Capabilities::all())
            .validate(&module)
            .expect("a valid module");
        for entry in &module.entry_points {
            let pipeline = hlsl::PipelineOptions {
                entry_point: Some((entry.stage, entry.name.clone())),
            };
            let mut source = String::new();
            hlsl::Writer::new(&mut source, &options, &pipeline)
                .write(&module, &info, None)
                .expect("HLSL");
            let name = std::ffi::CString::new(entry.name.as_str()).unwrap();
            let target = match entry.stage {
                ShaderStage::Vertex => s!("vs_5_1"),
                ShaderStage::Fragment => s!("ps_5_1"),
                _ => s!("cs_5_1"),
            };
            let (mut code, mut said) = (None, None);
            let start = Instant::now();
            let compiled = unsafe {
                D3DCompile(
                    source.as_ptr().cast(),
                    source.len(),
                    None,
                    None,
                    None,
                    PCSTR(name.as_ptr().cast()),
                    target,
                    D3DCOMPILE_ENABLE_STRICTNESS,
                    0,
                    &mut code,
                    Some(&mut said),
                )
            };
            println!("{}: {:.1?}", entry.name, start.elapsed());
            if let Err(err) = compiled {
                let said = said.map_or_else(String::new, |blob| unsafe {
                    let bytes = blob.GetBufferPointer().cast::<u8>();
                    let bytes = std::slice::from_raw_parts(bytes, blob.GetBufferSize());
                    String::from_utf8_lossy(bytes).into_owned()
                });
                panic!("FXC refuses {}: {err}\n{said}", entry.name);
            }
        }
    }
}

#[test]
fn a_frame_fits_when_its_pixel_buffer_and_textures_do() {
    let limits = wgpu::Limits::default();
    assert!(frame_fits([1024, 500], &limits).is_ok());
    // 64 bytes a pixel: the App Store header is about 386 MiB.
    let err = frame_fits([3840, 1646], &limits).unwrap_err();
    assert!(err.contains("3840x1646"), "{err}");
    let roomy = wgpu::Limits {
        max_buffer_size: 4 << 30,
        max_storage_buffer_binding_size: 4 << 30,
        ..wgpu::Limits::default()
    };
    assert!(frame_fits([3840, 1646], &roomy).is_ok());
    assert!(frame_fits([5244, 2950], &roomy).is_ok());
    // The smaller of the two buffer limits wins.
    let bound = wgpu::Limits {
        max_storage_buffer_binding_size: 128 << 20,
        ..roomy.clone()
    };
    assert!(frame_fits([3840, 1646], &bound).is_err());
    let wide = frame_fits([9000, 100], &roomy).unwrap_err();
    assert!(wide.contains("texture"), "{wide}");
}

/// A white block on a flat background, framed for a 48 x 64 still, with the
/// given adaptive sampling.
fn adaptive_session(adaptive: bool, min_samples: i32) -> Session {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    for x in 0..3 {
        for y in 0..3 {
            for z in 0..4 {
                session.objects[0].cells.insert((x, y, z), 1);
            }
        }
    }
    session.mesh_epoch = session.mesh_epoch.wrapping_add(1);
    session.render_background = Some(crate::trace::Background::flat([40, 60, 90]));
    session.max_samples = 32;
    session.max_bounces = 3;
    session.denoise = false;
    session.ema_floor = 0.0;
    session.adaptive_sampling = adaptive;
    session.noise_threshold = 0.01;
    session.adaptive_min_samples = min_samples;
    session.target = glam::Vec3::new(1.5, 1.5, 2.0);
    session.distance = 14.0;
    session
}

#[test]
fn gpu_adaptive_sampling_stops_the_backdrop_and_off_is_unchanged() {
    let Ok(mut gpu) = Headless::new([48, 64]) else {
        return;
    };
    let fixed = gpu
        .render(&adaptive_session(false, 8), [48, 64], 1, false)
        .expect("fixed");
    assert_eq!(fixed.mean_samples, 32.0);
    // On, with no check before the cap: the same sampler, the same frame.
    let late = gpu
        .render(&adaptive_session(true, 32), [48, 64], 1, false)
        .expect("late");
    assert_eq!(late.mean_samples, 32.0);
    assert!(
        late.rgba == fixed.rgba,
        "adaptive with no check changed the frame"
    );
    let adaptive = gpu
        .render(&adaptive_session(true, 8), [48, 64], 1, false)
        .expect("adaptive");
    assert!(
        adaptive.mean_samples > 8.0 && adaptive.mean_samples < 28.0,
        "mean samples {}",
        adaptive.mean_samples
    );
    // The backdrop corner shows the background exactly either way.
    assert_eq!(&adaptive.rgba[..4], &fixed.rgba[..4]);
}

#[test]
fn the_window_does_not_trace_on_a_software_gpu() {
    let limits = wgpu::Limits::default();
    let traces = |kind| {
        let adapter = wgpu::AdapterInfo::new(kind, wgpu::Backend::Dx12);
        supported(&adapter, &limits)
    };
    assert!(!traces(wgpu::DeviceType::Cpu));
    for kind in [
        wgpu::DeviceType::DiscreteGpu,
        wgpu::DeviceType::IntegratedGpu,
        wgpu::DeviceType::VirtualGpu,
        // OpenGL and a browser do not say which.
        wgpu::DeviceType::Other,
    ] {
        assert!(traces(kind), "{kind:?}");
    }
}

/// Windows' software GPU spends minutes on a black picture. Any other GPU is
/// used as asked.
#[test]
fn a_still_on_the_software_gpu_of_windows_is_an_error() {
    let still = |kind, backend| traces_stills(&wgpu::AdapterInfo::new(kind, backend));
    let refused = still(wgpu::DeviceType::Cpu, wgpu::Backend::Dx12).unwrap_err();
    assert!(refused.contains("omit --gpu"), "{refused}");
    still(wgpu::DeviceType::Cpu, wgpu::Backend::Vulkan).unwrap();
    still(wgpu::DeviceType::DiscreteGpu, wgpu::Backend::Dx12).unwrap();
}

#[test]
fn a_gpu_without_compute_shaders_or_with_small_buffers_does_not_trace() {
    let gpu = wgpu::AdapterInfo::new(wgpu::DeviceType::Other, wgpu::Backend::Gl);
    let limits = wgpu::Limits::default();
    assert!(supported(&gpu, &limits));
    // OpenGL ES 3.0 and WebGL 2.
    assert!(!supported(&gpu, &wgpu::Limits::downlevel_webgl2_defaults()));
    let few = wgpu::Limits {
        max_storage_buffers_per_shader_stage: 4,
        ..limits.clone()
    };
    assert!(!supported(&gpu, &few));

    let scene = trace::GpuScene {
        origin: [0; 4],
        dims: [0; 4],
        cells: vec![0; 1024],
        lights: Vec::new(),
        strands: vec![[0.0; 4]; 512],
        nodes: 0,
        box_base: 0,
    };
    assert!(scene_fits(&scene, &limits));
    let small = |bytes| wgpu::Limits {
        max_storage_buffer_binding_size: bytes,
        ..limits.clone()
    };
    assert!(scene_fits(&scene, &small(8192)));
    assert!(!scene_fits(&scene, &small(8191)));
}

#[test]
fn save_render_writes_the_frame_on_screen_with_its_bones() {
    let size = [40, 24];
    let Ok(mut gpu) = Headless::new(size) else {
        return;
    };
    let mut session = adaptive_session(false, 8);
    session.max_samples = 4;
    let frame = gpu.render(&session, size, 1, false).expect("frame").rgba;
    let dir = tempfile::tempdir().unwrap();
    let mut save = |session: &Session, name: &str| {
        let path = dir.path().join("folder").join(name);
        let woken = Arc::new(AtomicU64::new(0));
        let (tracer, wakes) = (&mut gpu.tracer, Arc::clone(&woken));
        assert!(tracer.saved(&gpu.device).is_none() && !tracer.is_saving());
        tracer.save_png(&gpu.device, &gpu.queue, path.clone(), session, move || {
            wakes.fetch_add(1, Ordering::Relaxed);
        });
        assert!(tracer.is_saving());
        let (saved, written) = tracer.saved(&gpu.device).expect("the frame is read");
        assert_eq!((saved, written), (path.clone(), Ok(())));
        assert_eq!(woken.load(Ordering::Relaxed), 1);
        assert!(!tracer.is_saving());
        let image = crate::sheet::read_png(&path).unwrap();
        assert_eq!([image.width, image.height], size);
        image.rgba
    };
    // 40 pixels are 160 bytes, so the rows come out of the GPU padded.
    assert!(save(&session, "plain.png") == frame);

    session.show_bones = true;
    session
        .add_bone("root", None, [1.5, 1.5, 2.0], None)
        .unwrap();
    let mut expected = frame.clone();
    trace::draw_bone_overlay(&mut expected, size[0], size[1], &session);
    assert!(expected != frame, "the joint is in the picture");
    assert!(save(&session, "bones.png") == expected);
}

/// Orthographic starts the frame over. Nothing of the last one stays, not the
/// pixels that adaptive sampling stopped either.
#[test]
fn switching_the_projection_starts_the_frame_over() {
    let size = [48, 64];
    let Ok(mut gpu) = Headless::new(size) else {
        return;
    };
    let mut session = adaptive_session(true, 8);
    let mut frame = |gpu: &mut Headless, orthographic: bool| {
        session.orthographic = orthographic;
        gpu.render(&session, size, 1, false).expect("frame").rgba
    };
    let perspective = frame(&mut gpu, false);
    let parallel = frame(&mut gpu, true);
    assert!(parallel != perspective, "the frame did not start over");
    let mut fresh = Headless::new(size).expect("another device");
    assert!(parallel == frame(&mut fresh, true));
    assert!(perspective == frame(&mut gpu, false));
}

/// The tone map is in the GPU's frame, so another one starts it over.
#[test]
fn switching_the_tone_map_starts_the_frame_over() {
    let size = [40, 24];
    let Ok(mut gpu) = Headless::new(size) else {
        return;
    };
    let mut session = adaptive_session(false, 8);
    session.max_samples = 4;
    let mut frame = |gpu: &mut Headless, aces: bool| {
        session.aces = aces;
        gpu.render(&session, size, 1, false).expect("frame").rgba
    };
    let mapped = frame(&mut gpu, true);
    let plain = frame(&mut gpu, false);
    assert!(plain != mapped, "the frame did not start over");
    let mut fresh = Headless::new(size).expect("another device");
    assert!(plain == frame(&mut fresh, false));
}

/// The window traces in bands of rows, so there the switch can fall between
/// two of them: the frame has no rows of both projections.
#[test]
fn switching_the_projection_between_two_bands_starts_the_frame_over() {
    let size = [48, 64];
    let Ok(mut gpu) = Headless::new(size) else {
        return;
    };
    let mut session = adaptive_session(false, 8);
    session.orthographic = true;
    let parallel = gpu.render(&session, size, 1, false).expect("frame").rgba;
    gpu.tracer.final_only = false;
    gpu.tracer.bands = Some(Bands::new());
    session.orthographic = false;
    let (tracer, device, queue) = (&mut gpu.tracer, &gpu.device, &gpu.queue);
    let begun = tracer.advance(device, queue, &session, size);
    assert_eq!(begun.samples, 0);
    assert_eq!(tracer.bands.as_ref().unwrap().next_row, BAND_FIRST_ROWS);
    session.orthographic = true;
    let switched = gpu.render(&session, size, 1, false).expect("frame").rgba;
    assert!(switched == parallel);
}

/// Every pixel's sums, with the count of samples it took.
fn sums(gpu: &Headless) -> Vec<u8> {
    gpu.tracer
        .copy_pixels(&gpu.device, &gpu.queue, || {})
        .wait(&gpu.device, <[u8]>::to_vec)
        .expect("the sums")
}

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// What [`trace_in_bands`] did.
#[derive(Default)]
struct Sweeps {
    /// The sample count after each sweep.
    counts: Vec<u32>,
    /// How long the GPU took for each band.
    bands: Vec<Duration>,
    /// The frames that the window drew meanwhile.
    frames: u32,
}

/// The window's first frame, in bands, by a pretended clock. The window draws
/// every `tick` and sees only then that a band is done. Its GPU needs `row`,
/// of the samples so far and the row, to add a sample to a row's pixels.
fn trace_in_bands(
    gpu: &mut Headless,
    session: &Session,
    size: [u32; 2],
    tick: Duration,
    row: impl Fn(u32, u32) -> Duration,
) -> Sweeps {
    let (tracer, device, queue) = (&mut gpu.tracer, &gpu.device, &gpu.queue);
    tracer.final_only = false;
    tracer.bands = Some(Bands::new());
    tracer.frame_key = 0;
    let mut sweeps = Sweeps::default();
    let mut count = 0;
    while count < session.render_sample_cap() {
        let from = tracer.bands.as_ref().unwrap().next_row;
        let frame = tracer.advance(device, queue, session, size);
        let waited = device.poll(wgpu::PollType::wait_indefinitely());
        waited.expect("the band");
        let bands = tracer.bands.as_ref().unwrap();
        let last = bands.next_row == 0;
        let to = if last { size[1] } else { bands.next_row };
        let took = (from..to).map(|y| row(count, y)).sum::<Duration>() * bands.batch;
        let frames = took.as_nanos().div_ceil(tick.as_nanos()).max(1) as u32;
        let seen = (tick * frames).as_nanos() as u64;
        bands.done.store(seen, Ordering::Release);
        sweeps.bands.push(took);
        sweeps.frames += frames;
        if last {
            count = frame.samples;
            sweeps.counts.push(count);
        }
    }
    sweeps
}

/// A sweep in several bands adds one sample a pixel, a sweep in one band up to
/// four. A frame that has both, the window's first one or any on a GPU at the
/// limit, still stops at every count where the noise is checked, so the same
/// pixels stop at the same counts as in a frame without bands.
#[test]
fn adaptive_sampling_stops_the_same_pixels_in_bands() {
    let size = [48, 64];
    let Ok(mut gpu) = Headless::new(size) else {
        return;
    };
    let session = adaptive_session(true, 8);
    let whole = gpu.render(&session, size, 1, false).expect("frame");
    assert!(whole.mean_samples < 28.0, "{}", whole.mean_samples);
    let expected = sums(&gpu);
    // At 12 ms a sweep of four samples is too long for one band, at 50 ms
    // every sweep is.
    for (tick, sample) in [(1, 1), (1, 12), (1, 50), (17, 1), (17, 12)] {
        let row = ms(sample) / size[1];
        let sweeps = trace_in_bands(&mut gpu, &session, size, ms(tick), |_, _| row);
        let counts = sweeps.counts;
        assert!(sums(&gpu) == expected, "{sample} ms a sample: {counts:?}");
        assert!((4..=32).step_by(4).all(|check| counts.contains(&check)));
    }
}

/// A band is whole rows of workgroups, eight pixels high. Halved from a height
/// that is no power of two, it must not reach into the rows of the next band,
/// which would take the same sample twice.
#[test]
fn a_halved_band_traces_no_row_twice() {
    let size = [48, 72];
    let Ok(mut gpu) = Headless::new(size) else {
        return;
    };
    let session = adaptive_session(false, 8);
    gpu.render(&session, size, 1, false).expect("frame");
    let expected = sums(&gpu);
    // The whole frame fits one band until the GPU slows down.
    let slows_down = |count, _| ms(if count < 9 { 1 } else { 100 }) / size[1];
    let sweeps = trace_in_bands(&mut gpu, &session, size, ms(1), slows_down);
    assert!(sums(&gpu) == expected, "{:?}", sweeps.counts);
}

/// The window sees that a band is done only when it draws again, so on a slow
/// display the smallest band seems to take long. The bands grow all the same.
#[test]
fn the_bands_grow_on_a_display_of_any_rate() {
    let size = [48, 256];
    let Ok(mut gpu) = Headless::new(size) else {
        return;
    };
    let mut session = adaptive_session(false, 8);
    session.max_samples = 64;
    for tick in [8, 14, 17, 33] {
        let row = ms(1) / size[1];
        let sweeps = trace_in_bands(&mut gpu, &session, size, ms(tick), |_, _| row);
        // Fifteen of four samples each, and sixteen to find out that they fit.
        assert!(sweeps.frames <= 31, "{tick} ms: {} frames", sweeps.frames);
    }
}

/// Where four samples take longer than a band may, two or one fit: the sweeps
/// settle there and do not go back and forth over the limit.
#[test]
fn the_bands_settle_under_the_limit() {
    let size = [48, 64];
    let Ok(mut gpu) = Headless::new(size) else {
        return;
    };
    let mut session = adaptive_session(false, 8);
    session.max_samples = 256;
    for sample in [8, 12, 18, 30, 60] {
        let row = ms(sample) / size[1];
        let sweeps = trace_in_bands(&mut gpu, &session, size, ms(1), |_, _| row);
        let slow = sweeps.bands.iter().filter(|band| **band > BAND_SLOW);
        let (slow, bands) = (slow.count(), sweeps.bands.len());
        // Twice the work is tried once in 32 bands.
        assert!(slow <= 1 + bands / 32, "{sample} ms: {slow} of {bands}");
    }
}

/// The sky over a model costs next to nothing, and at 60 Hz the window cannot
/// tell how little. The bands do not grow by it: the ones after it would run
/// for a second on the model.
#[test]
fn the_sky_over_a_model_does_not_grow_the_bands() {
    let size = [48, 512];
    let Ok(mut gpu) = Headless::new(size) else {
        return;
    };
    let mut session = adaptive_session(false, 8);
    session.max_samples = 8;
    let (sky, model) = (ms(1) / 100, ms(5));
    let row = |_, y| if y < 256 { sky } else { model };
    let sweeps = trace_in_bands(&mut gpu, &session, size, ms(17), row);
    let longest = sweeps.bands.iter().max().unwrap();
    assert!(*longest <= model * BAND_FIRST_ROWS, "{longest:?}");
}

/// A view of the model after one of the sky alone starts with a small band
/// too. When the view only turns about the model, a band goes on holding the
/// whole frame, so that the window shows whole pictures.
#[test]
fn a_band_sized_by_the_sky_does_not_meet_the_model() {
    let size = [48, 256];
    let Ok(mut gpu) = Headless::new(size) else {
        return;
    };
    let mut session = adaptive_session(false, 8);
    let model = session.target;
    let sky = model + 99.0 * glam::Vec3::Z;
    let mut first_band = |from, to| {
        session.target = from;
        trace_in_bands(&mut gpu, &session, size, ms(1), |_, _| Duration::ZERO);
        session.target = to;
        session.yaw += 1.0;
        let (tracer, device, queue) = (&mut gpu.tracer, &gpu.device, &gpu.queue);
        tracer.advance(device, queue, &session, size);
        tracer.bands.as_ref().unwrap().size
    };
    let whole = size[1] * SAMPLES_PER_FRAME;
    assert_eq!(first_band(model, model), whole);
    assert_eq!(first_band(model, sky), whole);
    let small = first_band(sky, model);
    assert!(small <= 2 * BAND_FIRST_ROWS, "{small} rows");
}

/// The last sweeps of a frame with Adaptive sampling skip most pixels, and four
/// samples of the whole frame take next to no time. A new frame has every pixel
/// again and starts with the bands that fit them.
#[test]
fn a_new_frame_does_not_start_with_the_bands_of_stopped_pixels() {
    let size = [48, 256];
    let Ok(mut gpu) = Headless::new(size) else {
        return;
    };
    let mut session = adaptive_session(true, 8);
    let row = |count, _| ms(if count < 8 { 1 } else { 0 });
    trace_in_bands(&mut gpu, &session, size, ms(1), row);
    let (tracer, device, queue) = (&mut gpu.tracer, &gpu.device, &gpu.queue);
    let band = |tracer: &Tracer| tracer.bands.as_ref().unwrap().size;
    assert_eq!(band(tracer), size[1] * SAMPLES_PER_FRAME);
    session.yaw += 1.0;
    tracer.advance(device, queue, &session, size);
    let first = band(tracer);
    assert!(first <= 2 * BAND_FIRST_ROWS, "{first} rows");
}

/// Hands `bands` the next band, which takes `took` of its rows and samples by
/// the window's clock.
fn next_band(bands: &mut Bands, height: u32, share: f32, took: impl Fn(u32) -> Duration) {
    let [from, rows] = bands.next(height, share, SAMPLES_PER_FRAME, false);
    let took = took(rows * bands.batch).as_nanos() as u64;
    bands.done.store(took, Ordering::Release);
    bands.next_row = (from + rows) % height;
}

/// On a slow GPU a drag starts the frame over before its second band, so no
/// band says what the lower rows cost now. The bands shrink step by step, as
/// the model comes into the view.
#[test]
fn a_drag_to_the_model_shrinks_the_bands() {
    let height = 512;
    let mut bands = Bands::new();
    // Of the sky alone 256 rows take 26 ms, the whole frame would take 51.
    let took = |rows| (ms(1) * rows / 10).max(ms(17));
    for _ in 0..99 {
        next_band(&mut bands, height, 0.0, took);
    }
    assert!(bands.size >= 256, "{} rows", bands.size);
    for step in 1..=30 {
        bands.next_row = 0;
        next_band(&mut bands, height, step as f32 / 60.0, took);
    }
    assert_eq!(bands.size, BAND_FIRST_ROWS);
}

/// Another program may keep the window or the GPU for a moment, and one band
/// comes late. That says nothing of its size. While the view turns, no sweep of
/// smaller bands would end, and the picture would stay cut.
#[test]
fn a_late_band_does_not_shrink_the_bands() {
    let height = 256;
    let mut bands = Bands::new();
    for band in 0..400 {
        let turns = band >= 200;
        if turns {
            bands.next_row = 0;
        }
        let size = bands.size;
        // A frame of a 60 Hz display, two for the whole picture, or four more.
        let took = |rows| ms(if rows < height { 17 } else { 33 });
        let late = ms(if band % 20 == 19 { 67 } else { 0 });
        next_band(&mut bands, height, 1.0, |rows| took(rows) + late);
        assert!(bands.size >= size, "band {band}: {size} to {}", bands.size);
    }
    assert_eq!(bands.size, height * SAMPLES_PER_FRAME);
}

/// The window goes on drawing until the last band is done. It would see the end
/// only when the user moves something, and take the pause for a slow GPU.
#[test]
fn the_window_draws_until_the_last_band_is_done() {
    let size = [48, 64];
    let Ok(mut gpu) = Headless::new(size) else {
        return;
    };
    let mut session = adaptive_session(false, 8);
    trace_in_bands(&mut gpu, &session, size, ms(1), |_, _| Duration::ZERO);
    session.max_samples += 4;
    let (tracer, device, queue) = (&mut gpu.tracer, &gpu.device, &gpu.queue);
    // One more band: the frame that traces it, one that waits for it, one after.
    for (time, draws) in [(1, true), (BAND_PENDING, true), (1, false)] {
        let done = &tracer.bands.as_ref().unwrap().done;
        done.store(time, Ordering::Release);
        let frame = tracer.advance(device, queue, &session, size);
        assert_eq!((frame.samples, frame.repaint), (36, draws));
        let waited = device.poll(wgpu::PollType::wait_indefinitely());
        waited.expect("the band");
    }
}

/// Samples can go up on a finished frame, which then goes on from its count.
/// From one between two checks it ends as a frame that had them from the start.
#[test]
fn adaptive_sampling_goes_on_when_the_samples_go_up() {
    let size = [48, 64];
    let Ok(mut gpu) = Headless::new(size) else {
        return;
    };
    let mut session = adaptive_session(true, 8);
    session.max_samples = 30;
    gpu.render(&session, size, 1, false).expect("frame");
    session.max_samples = 64;
    gpu.render(&session, size, 1, false).expect("more samples");
    let more = sums(&gpu);
    gpu.tracer.frame_key = 0;
    gpu.render(&session, size, 1, false).expect("frame");
    assert!(more == sums(&gpu));
}

/// A finished frame that goes on when Samples goes up has its bloom at the new
/// end too, also in the window's bands.
#[test]
fn bloom_is_drawn_again_when_the_samples_go_up() {
    let size = [40, 24];
    let Ok(mut gpu) = Headless::new(size) else {
        return;
    };
    let mut session = adaptive_session(false, 8);
    (session.bloom, session.bloom_threshold) = (true, 0.1);
    let mut frame = |gpu: &mut Headless, samples: i32| {
        session.max_samples = samples;
        gpu.render(&session, size, 1, false).expect("frame").rgba
    };
    let whole = frame(&mut gpu, 8);
    for bands in [None, Some(Bands::new())] {
        gpu.tracer.bands = bands;
        gpu.tracer.frame_key = 0;
        frame(&mut gpu, 4);
        assert!(whole == frame(&mut gpu, 8));
    }
}
