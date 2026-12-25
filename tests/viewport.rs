use super::*;

#[test]
fn marquee_contains_the_cell_under_its_projection() {
    let session = Session::new();
    let rect = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(800.0, 600.0));
    let cell = session.active().cells.keys().copied().next().unwrap();
    let aspect = rect.width() / rect.height();
    let vp = projection(&session, aspect) * view_matrix(&session);
    let center = Vec3::new(
        cell.0 as f32 + 0.5,
        cell.1 as f32 + 0.5,
        cell.2 as f32 + 0.5,
    );
    let ndc = to_ndc(vp, center).unwrap();
    let sx = rect.min.x + (ndc.x * 0.5 + 0.5) * rect.width();
    let sy = rect.min.y + (1.0 - (ndc.y * 0.5 + 0.5)) * rect.height();
    let hit = marquee_cells(
        &session,
        rect,
        egui::pos2(sx - 4.0, sy - 4.0),
        egui::pos2(sx + 4.0, sy + 4.0),
    );
    assert!(hit.contains(&cell));
    let click = marquee_cells(&session, rect, egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    assert!(click.is_empty());
}

#[test]
fn render_rays_match_the_edit_view() {
    let mut session = Session::new();
    session.yaw = -0.8;
    session.pitch = 0.45;
    session.distance = 28.0;
    let rect = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(390.0, 620.0));
    let (w, h) = (390.0, 620.0);
    let eye = session.eye();
    let forward = (session.target - eye).normalize();
    let world_up = if forward.dot(Vec3::Z).abs() > 0.95 {
        Vec3::Y
    } else {
        Vec3::Z
    };
    let right = forward.cross(world_up).normalize();
    let up = right.cross(forward).normalize();
    let aspect = w / h;
    let tan = (50_f32.to_radians() * 0.5).tan();
    for (x, y) in [
        (0.0, 0.0),
        (389.0, 0.0),
        (195.0, 0.0),
        (389.0, 310.0),
        (10.0, 619.0),
    ] {
        let u = ((x + 0.5) / w) * 2.0 - 1.0;
        let v = 1.0 - ((y + 0.5) / h) * 2.0;
        let traced = (forward + right * (u * aspect * tan) + up * (v * tan)).normalize();
        let pos = egui::pos2((x + 0.5) / w * rect.width(), (y + 0.5) / h * rect.height());
        let (_, dir) = ray_through(&session, rect, pos);
        let edited = dir.normalize();
        let dot = traced.dot(edited).clamp(-1.0, 1.0);
        assert!(
            dot > 0.999,
            "pixel {x},{y} diverges by {} deg",
            dot.acos().to_degrees()
        );
    }
}

#[test]
fn orthographic_edit_rays_are_parallel_and_frame_the_render_height() {
    let mut session = Session::new();
    session.orthographic = true;
    session.yaw = -0.8;
    session.pitch = 0.45;
    session.distance = 28.0;
    let rect = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(400.0, 300.0));
    let forward = (session.target - session.eye()).normalize();
    let (top, top_dir) = ray_through(&session, rect, egui::pos2(200.0, 0.0));
    let (bottom, bottom_dir) = ray_through(&session, rect, egui::pos2(200.0, 300.0));
    assert!(top_dir.normalize().dot(forward) > 0.9999);
    assert!(bottom_dir.normalize().dot(forward) > 0.9999);
    let height = (top - bottom).length();
    let expected = 2.0 * 28.0 * (25_f32.to_radians()).tan();
    assert!((height - expected).abs() < 1e-2, "{height} vs {expected}");
}

#[test]
fn an_unbounded_or_empty_rect_has_no_pixel_size() {
    let at = |w: f32, h: f32| egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
    assert_eq!(pixel_size(at(400.0, 300.0), 2.0), Some([800, 600]));
    assert_eq!(pixel_size(at(0.2, 0.2), 1.0), Some([1, 1]));
    assert_eq!(pixel_size(egui::Rect::EVERYTHING, 2.0), None);
    assert_eq!(pixel_size(egui::Rect::NOTHING, 2.0), None);
    assert_eq!(pixel_size(at(0.0, 300.0), 2.0), None);
    assert_eq!(pixel_size(at(f32::NAN, 300.0), 2.0), None);
}

/// Frames of the viewport alone, with `over` drawn after it.
fn view_frame(
    ctx: &egui::Context,
    session: &mut Session,
    cache: &mut ViewCache,
    events: Vec<egui::Event>,
    over: impl Fn(&egui::Context),
) {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(800.0, 600.0),
        )),
        events,
        ..Default::default()
    };
    ctx.run_ui(input, |ui| {
        let ctx = &ui.ctx().clone();
        show(ctx, ui, None, session, cache, true, &[]);
        over(ctx);
    })
    .textures_delta
    .clear();
}

/// The pointer meets the cell it is over from far away too, and in an
/// orthographic view, whose rays start far behind the eye.
#[test]
fn the_pointer_finds_the_cell_under_it_from_any_distance() {
    let middle = egui::Event::PointerMoved(egui::pos2(400.0, 300.0));
    for (orthographic, distance) in [(false, 28.0), (true, 28.0), (false, 1500.0), (true, 1500.0)] {
        let mut session = Session::new();
        session.objects[0].cells = [((3, -2, 5), 1), ((-40, 60, 9), 1)].into_iter().collect();
        session.target = Vec3::new(3.5, -1.5, 5.5);
        (session.orthographic, session.distance) = (orthographic, distance);
        let (ctx, mut cache) = (egui::Context::default(), ViewCache::new());
        for events in [vec![], vec![middle.clone()], vec![]] {
            view_frame(&ctx, &mut session, &mut cache, events, |_| {});
        }
        let cell = session.hover.map(|hit| hit.cell);
        assert_eq!(cell, Some((3, -2, 5)), "{orthographic}, {distance}");
    }
}

/// `set_view` takes the camera to 100 times the framing distance, and the view
/// can be panned from the middle of the scene to its ends. An orthographic view
/// shows what is behind the eye too, and there the pointer's rays start.
#[test]
fn a_wide_scene_is_between_the_clip_planes_from_any_distance() {
    let ends = [(-1024, -1024, 0), (1023, 1023, 0)];
    let [near, far] = [-1024.0, 1024.0].map(|at| Vec3::new(at, at, 0.0));
    for orthographic in [false, true] {
        for distance in [0.2, 1.0, 3.0, 100.0] {
            let mut session = Session::new();
            session.objects[0].cells = ends.map(|cell| (cell, 1)).into_iter().collect();
            let view = serde_json::json!({
                "yaw": -135, "pitch": 20, "distance": distance, "orthographic": orthographic,
            });
            crate::remote::apply(&mut session, "view.set", &view).unwrap();
            for target in [session.target, near, far] {
                session.target = target;
                let clip = projection(&session, 1.5) * view_matrix(&session);
                let [near, far] = [near, far].map(|end| clip * end.extend(1.0));
                assert!(far.z < far.w, "{distance}, {orthographic}: {far}");
                assert!(near.z > 0.0 || !orthographic, "{distance}: {near}");
            }
        }
    }
}

/// Save Render writes a finished frame of the processor at once. After a change
/// that frame shows the picture from before, and the file waits for the new one.
#[test]
fn save_render_right_after_a_change_writes_the_new_picture() {
    let mut session = Session::new();
    session.max_samples = 1;
    let (ctx, mut cache) = (egui::Context::default(), ViewCache::new());
    let mut paint = |session: &mut Session| view_frame(&ctx, session, &mut cache, vec![], |_| {});
    paint(&mut session);
    session.render_mode = RenderMode::Render;
    let dir = tempfile::tempdir().unwrap();
    let [first, again, blue] = ["first", "again", "blue"].map(|name| dir.path().join(name));
    session.save_render_to(first.clone());
    let mut save = |session: &mut Session, path: &std::path::Path| {
        // 192 by 144 pixels, six rows a paint.
        for _ in 0..30 {
            paint(session);
        }
        assert!(session.render_save_path.is_none(), "{}", session.status);
        std::fs::read(path).unwrap()
    };
    let before = save(&mut session, &first);
    session.save_render_to(again.clone());
    assert!(again.exists(), "{}", session.status);
    session.sun_color = [0.0, 0.0, 1.0];
    session.save_render_to(blue.clone());
    assert!(!blue.exists());
    assert!(save(&mut session, &blue) != before);
}

/// The voxels a click in the middle of the view adds, with `over` over it.
fn added_by_a_click(ctx: &egui::Context, over: impl Fn(&egui::Context)) -> usize {
    let mut session = Session::new();
    let mut cache = ViewCache::new();
    let before = session.voxel_count();
    let at = egui::pos2(400.0, 300.0);
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    for events in [
        vec![],
        vec![egui::Event::PointerMoved(at)],
        vec![button(true)],
        vec![button(false)],
        vec![],
    ] {
        view_frame(ctx, &mut session, &mut cache, events, &over);
    }
    session.voxel_count() - before
}

#[test]
fn a_press_on_a_menu_over_the_view_does_not_edit_the_model() {
    let menu = |at: egui::Pos2| {
        move |ctx: &egui::Context| {
            egui::Area::new(egui::Id::unique("menu"))
                .order(egui::Order::Foreground)
                .fixed_pos(at)
                .show(ctx, |ui| ui.allocate_space(egui::vec2(100.0, 100.0)));
        }
    };
    let ctx = egui::Context::default();
    assert!(added_by_a_click(&ctx, |_| {}) > 0, "the click adds voxels");
    let ctx = egui::Context::default();
    assert!(added_by_a_click(&ctx, menu(egui::pos2(10.0, 200.0))) > 0);
    let ctx = egui::Context::default();
    assert_eq!(added_by_a_click(&ctx, menu(egui::pos2(350.0, 250.0))), 0);
    // An open menu elsewhere is closed by the press.
    let ctx = egui::Context::default();
    let open = |ctx: &egui::Context| {
        egui::Popup::open_id(ctx, egui::Id::unique("list"));
    };
    assert_eq!(added_by_a_click(&ctx, open), 0);
}

/// The viewport as the window draws it: egui's renderer on a GPU.
struct OnDevice {
    rs: crate::egui_wgpu::RenderState,
    ctx: egui::Context,
    errors: Arc<Mutex<Vec<String>>>,
}

impl OnDevice {
    fn new() -> Self {
        use crate::trace_gpu::block_on;
        use crate::wgpu;
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) = block_on(adapter.request_device(&Default::default())).unwrap();
        let errors: Arc<Mutex<Vec<String>>> = Arc::default();
        let log = Arc::clone(&errors);
        device.on_uncaptured_error(Arc::new(move |error| {
            log.lock().unwrap().push(error.to_string());
        }));
        let target_format = wgpu::TextureFormat::Bgra8Unorm;
        let renderer = crate::egui_wgpu::Renderer::new(&device, target_format, Default::default());
        let rs = crate::egui_wgpu::RenderState {
            adapter,
            available_adapters: Vec::new(),
            instance,
            device,
            queue,
            target_format,
            renderer: Arc::new(egui::mutex::RwLock::new(renderer)),
        };
        Self {
            rs,
            ctx: egui::Context::default(),
            errors,
        }
    }

    /// Draw one frame of a window of `size`, and fail on what the GPU refuses.
    fn frame(
        &self,
        session: &mut Session,
        cache: &mut ViewCache,
        size: [u32; 2],
    ) -> crate::wgpu::Texture {
        use crate::wgpu;
        let (device, queue) = (&self.rs.device, &self.rs.queue);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(size[0] as f32, size[1] as f32),
            )),
            ..Default::default()
        };
        let mut output = self.ctx.run_ui(input, |ui| {
            let ctx = &ui.ctx().clone();
            show(ctx, ui, Some(&self.rs), session, cache, true, &[]);
        });
        let screen = crate::egui_wgpu::ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: output.pixels_per_point,
        };
        let jobs = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        let window = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("window"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.rs.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = window.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut renderer = self.rs.renderer.write();
        for (id, deltas) in &output.textures_delta.set {
            for delta in deltas {
                renderer.update_texture(device, queue, *id, delta);
            }
        }
        let mut commands = renderer.update_buffers(device, queue, &mut encoder, &jobs, &screen);
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: Default::default(),
            })],
            ..Default::default()
        });
        renderer.render(&mut pass.forget_lifetime(), &jobs, &screen);
        commands.push(encoder.finish());
        queue.submit(commands);
        for id in &output.textures_delta.free {
            renderer.free_texture(id);
        }
        output.textures_delta.clear();
        device.poll(wgpu::PollType::Poll).unwrap();
        let errors = self.errors.lock().unwrap();
        assert!(errors.is_empty(), "{size:?}: {errors:?}");
        window
    }

    /// The pixels of a drawn window, a multiple of 64 wide, without its lowest
    /// 40 rows: the counter is there.
    fn picture(&self, window: &crate::wgpu::Texture) -> Vec<u8> {
        use crate::wgpu;
        let row = window.width() * 4;
        let buffer = self.rs.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * window.height()),
            mapped_at_creation: false,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        });
        let mut encoder = self.rs.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            window.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            window.size(),
        );
        self.rs.queue.submit([encoder.finish()]);
        let shown = buffer.slice(..u64::from(row * (window.height() - 40)));
        shown.map_async(wgpu::MapMode::Read, |result| result.unwrap());
        let wait = wgpu::PollType::wait_indefinitely();
        self.rs.device.poll(wait).unwrap();
        shown.get_mapped_range().unwrap().to_vec()
    }
}

/// Metal and Vulkan are ready sooner: the CPU's frame would only flash by.
#[test]
fn the_cpu_traces_after_half_a_second_of_waiting() {
    let ctx = egui::Context::default();
    let mut cache = ViewCache::new();
    let traces = [10.0, 10.4, 10.5, 40.0].map(|now| cache.traces_meanwhile(&ctx, now));
    assert_eq!(traces, [false, false, true, true]);
}

/// Render mode of a new document whose GPU tracer is built when `Sender` says
/// so, or fails with `false`.
fn slow_tracer(window: &OnDevice) -> (Session, ViewCache, std::sync::mpsc::Sender<bool>) {
    let mut session = Session::new();
    session.render_mode = RenderMode::Render;
    session.render_one_frame = false;
    session.max_samples = 3;
    let mut cache = ViewCache::new();
    let (send, receive) = std::sync::mpsc::channel::<bool>();
    let device = window.rs.device.clone();
    let build = move || {
        assert!(receive.recv().unwrap(), "the build fails, as it should");
        crate::trace_gpu::Tracer::new(&device)
    };
    cache.trace.poll(build, || ());
    (session, cache, send)
}

fn saved_size(path: &std::path::Path) -> (u32, u32) {
    let file = std::fs::File::open(path).unwrap();
    let png = png::Decoder::new(std::io::BufReader::new(file));
    png.read_info().unwrap().info().size()
}

/// The shader compiler of Direct3D 12 can take half a minute. The CPU's frame
/// stands in meanwhile and stays until the GPU has one, and Save Render waits
/// for the GPU.
#[test]
#[ignore = "requires a GPU adapter"]
fn the_cpu_draws_until_the_gpu_is_ready_on_device() {
    let window = OnDevice::new();
    let (mut session, mut cache, build) = slow_tracer(&window);
    let size = [320, 240];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("view.png");
    session.render_save_path = Some(path.clone());
    let edit = window.picture(&window.frame(&mut session, &mut cache, size));
    let mut cpu = Vec::new();
    // egui counts 1/60 s for each of these frames.
    for index in 1..500 {
        cpu = window.picture(&window.frame(&mut session, &mut cache, size));
        let image = session.render_preview.as_ref();
        assert!(
            index > 20 || image.is_none(),
            "it waits for the GPU at first"
        );
        let samples = image.map_or(0, |image| image.samples);
        assert_eq!(
            cpu == edit,
            samples == 0,
            "the edit view, then whole samples"
        );
        if samples == session.render_sample_cap() {
            break;
        }
    }
    let samples = session.render_preview.as_ref().map(|image| image.samples);
    assert_eq!(samples, Some(session.render_sample_cap()));
    assert!(!path.exists(), "the save waits for the GPU");

    build.send(true).unwrap();
    let mut gpu = Vec::new();
    for _ in 0..5000 {
        let frame = window.frame(&mut session, &mut cache, size);
        gpu = window.picture(&frame);
        if session.render_preview.is_none() {
            break;
        }
        assert!(gpu == cpu, "nothing comes between the two");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(session.render_preview.is_none(), "the GPU takes over");
    let apart = |a: &[u8], b: &[u8]| -> f32 {
        let sum: u32 = a
            .iter()
            .zip(b)
            .map(|(a, b)| u32::from(a.abs_diff(*b)))
            .sum();
        sum as f32 / a.len() as f32
    };
    let (switch, black) = (apart(&gpu, &cpu), apart(&vec![0; cpu.len()], &cpu));
    assert!(switch < black / 4.0, "{switch} of {black}");
    for _ in 0..5000 {
        if path.exists() && session.render_save_path.is_none() {
            break;
        }
        window.frame(&mut session, &mut cache, size);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    // The CPU's frame is 192 pixels wide.
    assert_eq!(saved_size(&path), (320, 240));
}

/// The CPU's frame goes on where it is, and is the one to save.
#[test]
#[ignore = "requires a GPU adapter"]
fn the_cpu_goes_on_when_the_gpu_fails_on_device() {
    let window = OnDevice::new();
    let (mut session, mut cache, build) = slow_tracer(&window);
    let size = [320, 240];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("view.png");
    session.render_save_path = Some(path.clone());
    let samples = |session: &Session| session.render_preview.as_ref().map(|image| image.samples);
    for _ in 0..500 {
        window.frame(&mut session, &mut cache, size);
        if samples(&session) == Some(1) {
            break;
        }
    }
    assert_eq!(samples(&session), Some(1));
    build.send(false).unwrap();
    for _ in 0..500 {
        window.frame(&mut session, &mut cache, size);
        assert!(
            samples(&session) >= Some(1),
            "the frame does not start over"
        );
        if path.exists() {
            break;
        }
    }
    assert!(!session.trace_on_gpu);
    assert_eq!(saved_size(&path), (192, 144));
}

/// What a new size, scene, or setting replaces is destroyed at once: nothing
/// drawn later may still use it.
#[test]
#[ignore = "requires a GPU adapter"]
fn the_view_replaces_what_it_draws_with_on_device() {
    let window = OnDevice::new();
    let mut session = Session::new();
    let mut cache = ViewCache::new();
    let sizes = [[800, 600], [640, 480], [801, 599], [320, 700]];
    for size in sizes {
        window.frame(&mut session, &mut cache, size);
    }
    for x in 20..24 {
        session.objects[0].cells.insert((x, 0, 0), 1);
        session.mesh_epoch = session.mesh_epoch.wrapping_add(1);
        window.frame(&mut session, &mut cache, sizes[0]);
    }

    session.render_mode = RenderMode::Render;
    // Trace every change at once, not after the view has held still.
    session.render_one_frame = false;
    session.max_samples = 6;
    // Until the frame is finished, whatever it takes to build the tracer.
    let finish = |session: &mut Session, cache: &mut ViewCache, size: [u32; 2]| {
        for _ in 0..5000 {
            window.frame(session, cache, size);
            let done = cache.trace.ready().map(|tracer| tracer.samples);
            if cache.trace_shown && done == Some(session.render_sample_cap()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("no finished frame at {size:?}: {}", session.status);
    };
    finish(&mut session, &mut cache, sizes[0]);
    assert!(session.trace_on_gpu, "the GPU traces it");
    // A window being resized: every frame drops the one before it.
    for size in sizes.into_iter().cycle().take(12) {
        window.frame(&mut session, &mut cache, size);
    }
    for adaptive in [true, false, true] {
        session.adaptive_sampling = adaptive;
        for bloom in [false, true] {
            session.bloom = bloom;
            finish(&mut session, &mut cache, sizes[1]);
        }
    }
    for x in 24..28 {
        session.objects[0].cells.insert((x, 0, 0), 1);
        session.mesh_epoch = session.mesh_epoch.wrapping_add(1);
        window.frame(&mut session, &mut cache, sizes[1]);
    }

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("view.png");
    session.render_save_path = Some(path.clone());
    finish(&mut session, &mut cache, sizes[1]);
    let file = std::fs::File::open(&path).expect(&session.status);
    let png = png::Decoder::new(std::io::BufReader::new(file));
    assert_eq!(png.read_info().unwrap().info().size(), (640, 480));

    // The edit view again at another size, and back to a frame of that size.
    session.render_mode = RenderMode::Edit;
    window.frame(&mut session, &mut cache, sizes[2]);
    session.render_mode = RenderMode::Render;
    finish(&mut session, &mut cache, sizes[2]);
}

#[test]
fn a_render_preview_is_as_large_as_the_gpu_allows() {
    let roomy = crate::wgpu::Limits {
        max_buffer_size: 1 << 30,
        max_storage_buffer_binding_size: 1 << 30,
        ..Default::default()
    };
    assert_eq!(preview_pixels([2560, 1280], Some(&roomy)), [1280, 640]);
    // 128 MiB in one binding, WebGPU's least, are 2 million pixels.
    let least = crate::wgpu::Limits::default();
    assert_eq!(preview_pixels([2560, 1280], Some(&least)), [1280, 640]);
    let square = preview_pixels([2000, 2000], Some(&least));
    assert!(square[0] >= 1024 && square[0] == square[1], "{square:?}");
    let small = crate::wgpu::Limits {
        max_storage_buffer_binding_size: 16 << 20,
        ..least
    };
    let size = preview_pixels([2560, 1280], Some(&small));
    assert!((512..1280).contains(&size[0]), "{size:?}");
    assert!(crate::trace_gpu::frame_fits(size, &small).is_ok());
    // The CPU tracer's.
    assert_eq!(preview_pixels([2560, 1280], None), [192, 96]);
}

/// `tests/web_page.py` uses the editor in a browser, where it cannot ask for
/// a button by its name: it presses these places of a 1280x800 window.
#[test]
fn the_browser_test_presses_what_it_means_to() {
    let source = include_str!("web_page.py");
    let numbers = |name: &str| -> Vec<f32> {
        let start = format!("    {name} = (");
        let line = source.lines().find_map(|line| line.strip_prefix(&start));
        let line = line.unwrap().trim_end_matches(')').split(", ");
        line.map(|number| number.parse().unwrap()).collect()
    };
    let mut session = Session::new();
    let mut cache = ViewCache::new();
    let mut view = egui::Rect::NOTHING;
    let ctx = egui::Context::default();
    crate::apply_theme(&ctx);
    let mut frame = |session: &mut Session, events: Vec<egui::Event>| {
        session.clear_ui();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            crate::menu_bar::strip(ui, session);
            egui::Panel::bottom("status").show(ui, |ui| ui.button("Library"));
            crate::panels::desktop(ui, session, |ui, session| {
                let ctx = &ui.ctx().clone();
                view = show(ctx, ui, None, session, &mut cache, true, &[]);
            });
        });
        output.textures_delta.clear();
        view
    };
    for _ in 0..4 {
        frame(&mut session, vec![]);
    }
    let view = frame(&mut session, vec![]);
    let render = session.ui_regions.iter().find(|r| r.id == "render.render");
    let render = render.unwrap();
    let button = egui::Rect::from_min_size(
        egui::pos2(render.x, render.y),
        egui::vec2(render.w, render.h),
    );
    let at = numbers("RENDER");
    let place = egui::pos2(at[0], at[1]);
    assert!(button.shrink(4.0).contains(place), "RENDER: {button:?}");
    let at = numbers("VIEW");
    let place = egui::Rect::from_min_size(egui::pos2(at[0], at[1]), egui::vec2(at[2], at[3]));
    assert!(view.shrink(40.0).contains_rect(place), "VIEW: {view:?}");
    let at = numbers("MODEL");
    let at = egui::pos2(at[0], at[1]);
    assert_eq!(at, place.center());
    // How many voxels a press there adds.
    let count = |session: &Session| -> usize {
        let cells = session.objects.iter().map(|object| object.cells.len());
        cells.sum()
    };
    let mut press = |session: &mut Session| {
        let before = count(session);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [
            vec![egui::Event::PointerMoved(at)],
            vec![button(true)],
            vec![button(false)],
            vec![],
        ] {
            frame(session, events);
        }
        count(session) - before
    };
    assert_eq!(press(&mut session), 1, "the new document");
    let frog = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/frog.vox");
    session.open_vox(std::path::Path::new(frog)).unwrap();
    assert_eq!(press(&mut session), 0, "only another part is active");
    assert_ne!(session.selected, 0);
    assert_eq!(press(&mut session), 1, "{}", session.status);
}

/// Every language's switches over the view stay on it, and a press on one
/// draws nothing beneath.
#[test]
fn the_switches_over_the_view_fit_their_words() {
    crate::panels::in_every_language(|found| {
        let mut session = Session::new();
        let mut cache = ViewCache::new();
        let ctx = egui::Context::default();
        crate::apply_theme(&ctx);
        let mut frame = |session: &mut Session, events: Vec<egui::Event>| {
            session.clear_ui();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(560.0, 440.0),
                )),
                events,
                ..Default::default()
            };
            let mut view = egui::Rect::NOTHING;
            let mut output = ctx.run_ui(input, |ui| {
                let ctx = &ui.ctx().clone();
                view = show(ctx, ui, None, session, &mut cache, true, &[]);
            });
            output.textures_delta.clear();
            view
        };
        for _ in 0..3 {
            frame(&mut session, vec![]);
        }
        let view = frame(&mut session, vec![]);
        let place = |id: &str| {
            let region = session.ui_regions.iter().find(|r| r.id == id).unwrap();
            egui::Rect::from_min_size(
                egui::pos2(region.x, region.y),
                egui::vec2(region.w, region.h),
            )
        };
        let object = place("editor.object");
        let edit = place("render.edit");
        let render = place("render.render");
        if !view.shrink(8.0).contains_rect(render) {
            found.push(format!("Render at {render:?} leaves the view {view:?}"));
        }
        if object.right() + 8.0 > edit.left() {
            found.push(format!("Object at {object:?} meets Edit at {edit:?}"));
        }
        // Look at the far end of the model's switch with the model behind it.
        session.distance = 6.0;
        let at = egui::pos2(object.right() - 3.0, object.center().y);
        let before = session.active().cells.len();
        for pressed in [None, Some(true), Some(false)] {
            let event = pressed.map_or(egui::Event::PointerMoved(at), |pressed| {
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }
            });
            frame(&mut session, vec![event]);
        }
        if session.active().cells.len() != before {
            found.push(format!("a press on Object at {at:?} drew"));
        }
        // The press went to the switch.
        if session.editor_mode != EditorMode::Object {
            found.push(format!("a press at {at:?} did not switch"));
        }
    });
}
