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
