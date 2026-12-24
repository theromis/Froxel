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
fn a_gpu_without_compute_shaders_or_with_small_buffers_does_not_trace() {
    let limits = wgpu::Limits::default();
    assert!(supported(&limits));
    // OpenGL ES 3.0 and WebGL 2.
    assert!(!supported(&wgpu::Limits::downlevel_webgl2_defaults()));
    let few = wgpu::Limits {
        max_storage_buffers_per_shader_stage: 4,
        ..limits.clone()
    };
    assert!(!supported(&few));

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
