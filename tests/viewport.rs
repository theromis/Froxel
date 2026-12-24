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
