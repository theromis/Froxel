use super::shade::{ggx_sample_vndf, nishita_sky, sky};
use super::world::{build_world, march};
use super::*;
use crate::state::{Material, MaterialType, Session};

fn voxel(session: &mut Session, cell: (i32, i32, i32), slot: u8) {
    session.objects[0].cells.insert(cell, slot);
}

#[test]
fn view_size_keeps_a_portrait_panel() {
    let size = view_size([1170, 1900], 1280);
    assert_eq!(size[1], 1280);
    let aspect = size[0] as f32 / size[1] as f32;
    assert!((aspect - 1170.0 / 1900.0).abs() < 0.01);
    assert_eq!(view_size([400, 300], 1280), [400, 300]);
}

#[test]
fn a_ray_hits_the_voxel_in_front_of_it() {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    voxel(&mut session, (0, 0, 0), 1);
    session.target = Vec3::new(0.5, 0.5, 0.5);
    session.distance = 6.0;
    session.yaw = 0.0;
    session.pitch = 0.0;
    let image = Image::new(1, 1);
    let world = build_world(&session);
    let eye = Vec3::new(0.5, -4.0, 0.5);
    let hit = march(&world, eye, Vec3::Y).expect("hit");
    assert_eq!(hit.slot, 1);
    assert!(image.samples == 0);
}

#[test]
fn an_emissive_voxel_lights_the_pixel() {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    session.stochastic_gi = false;
    session.sun_intensity = 0.0;
    session.sky_intensity = 0.0;
    session.aces = false;
    session.denoise = false;
    session.ema_floor = 0.0;
    voxel(&mut session, (0, 0, 0), 4);
    session.materials[4] = Material {
        ty: MaterialType::Emissive,
        emission: 1.0,
        emission_power: 2,
        ..Material::default()
    };
    session.palette[4] = [255, 0, 0, 255];
    session.target = Vec3::new(0.5, 0.5, 0.5);
    session.yaw = -std::f32::consts::FRAC_PI_2;
    session.pitch = 0.0;
    session.distance = 1.2;
    let mut image = Image::new(1, 1);
    trace_rows(&mut image, &session, 1);
    let px = pixels(&image, &session);
    assert!(px[0] > px[1] && px[0] > 20, "rgba {px:?}");
}

#[test]
fn an_emissive_neighbor_lights_a_diffuse_face() {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    session.sun_intensity = 0.0;
    session.sky_intensity = 0.0;
    session.aces = false;
    session.denoise = false;
    session.ema_floor = 0.0;
    session.stochastic_gi = true;
    voxel(&mut session, (0, 0, 0), 4);
    voxel(&mut session, (2, 2, 0), 1);
    session.materials[4] = Material {
        ty: MaterialType::Emissive,
        emission: 1.0,
        emission_power: 2,
        ..Material::default()
    };
    session.palette[4] = [255, 0, 0, 255];
    session.palette[1] = [255, 255, 255, 255];
    session.target = Vec3::new(2.5, 2.5, 0.5);
    session.yaw = -std::f32::consts::FRAC_PI_2;
    session.pitch = 0.0;
    session.distance = 1.2;
    let mut image = Image::new(1, 1);
    trace_rows(&mut image, &session, 1);
    let px = pixels(&image, &session);
    assert!(px[0] > px[1] && px[0] > 20, "rgba {px:?}");
}

#[test]
fn noon_nishita_is_blue_and_a_downward_ray_is_dark() {
    let white = [1.0, 1.0, 1.0];
    let noon = nishita_sky(Vec3::Z, Vec3::Z, white);
    let down = nishita_sky(-Vec3::Z, Vec3::Z, white);
    let sunset = nishita_sky(Vec3::Z, Vec3::X, white);
    assert!(noon.iter().all(|c| c.is_finite() && *c > 0.0), "{noon:?}");
    assert!(noon[2] > noon[0], "noon {noon:?}");
    assert!(noon[2] > down[2] * 4.0 + 1.0e-4, "down {down:?}");
    assert!(noon[2] > sunset[2], "sunset {sunset:?}");
}

#[test]
fn a_smooth_ggx_facet_is_the_mirror_and_rough_samples_stay_above() {
    let normal = Vec3::Z;
    let dir = Vec3::new(0.2, -0.1, -1.0).normalize();
    let mut rng = super::Sampler::new(0, 0, 0, 1);
    let facet = ggx_sample_vndf(normal, -dir, 0.0, &mut rng);
    assert!(facet.dot(normal) > 0.999, "{facet:?}");
    let mirror = dir - normal * (2.0 * dir.dot(normal));
    let wi = dir - facet * (2.0 * dir.dot(facet));
    assert!(wi.normalize().dot(mirror.normalize()) > 0.999);
    // Visible normals face the viewer; a rough reflection may still dip
    // under the surface (the tracer ends that path), but seldom.
    let mut above = 0;
    for sample in 0..256 {
        let mut rng = super::Sampler::new(3, 5, sample, 1);
        let facet = ggx_sample_vndf(normal, -dir, 0.4, &mut rng);
        assert!(
            facet.dot(normal) > 0.0 && facet.dot(-dir) > 0.0,
            "{facet:?}"
        );
        let wi = (dir - facet * (2.0 * dir.dot(facet))).normalize();
        above += usize::from(wi.dot(normal) > 0.0);
    }
    assert!(above > 240, "{above} of 256 above");
}

#[test]
fn a_metal_with_zero_metallic_matches_diffuse() {
    let diffuse = neighbor_scene();
    let mut metal = neighbor_scene();
    metal.materials[1].ty = MaterialType::Metal;
    metal.materials[1].metallic = 0.0;
    let mut left = Image::new(1, 1);
    let mut right = Image::new(1, 1);
    trace_rows(&mut left, &diffuse, 1);
    trace_rows(&mut right, &metal, 1);
    assert_eq!(pixels(&left, &diffuse), pixels(&right, &metal));
}

fn neighbor_scene() -> Session {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    session.sun_intensity = 0.0;
    session.sky_intensity = 0.0;
    session.aces = false;
    session.denoise = false;
    session.ema_floor = 0.0;
    session.stochastic_gi = true;
    voxel(&mut session, (0, 0, 0), 4);
    voxel(&mut session, (2, 2, 0), 1);
    session.materials[4] = Material {
        ty: MaterialType::Emissive,
        emission: 1.0,
        emission_power: 2,
        ..Material::default()
    };
    session.palette[4] = [255, 0, 0, 255];
    session.palette[1] = [255, 255, 255, 255];
    session.target = Vec3::new(2.5, 2.5, 0.5);
    session.yaw = -std::f32::consts::FRAC_PI_2;
    session.pitch = 0.0;
    session.distance = 1.2;
    session
}

#[test]
fn a_pending_render_is_written_only_at_the_sample_cap() {
    let mut session = Session::new();
    session.max_samples = 4;
    session.render_save_path = Some(std::path::PathBuf::from("later.png"));
    assert!(session.take_finished_render(3).is_none());
    assert!(session.render_save_path.is_some());
    let path = session.take_finished_render(4).unwrap();
    assert_eq!(path, std::path::PathBuf::from("later.png"));
    assert!(session.render_save_path.is_none());
}

#[test]
fn save_render_writes_a_png() {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    voxel(&mut session, (0, 0, 0), 1);
    session.ema_floor = 0.0;
    let mut image = Image::new(2, 2);
    trace_rows(&mut image, &session, 2);
    let path = std::env::temp_dir().join("froxel-render.png");
    write_png(&path, &image, &session).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    let _ = std::fs::remove_file(path);
}

fn atmospheric_session() -> Session {
    let mut session = Session::new();
    session.atmospheric_sky = true;
    session.sky_intensity = 1.0;
    session.sun_intensity = 0.0;
    session
}

fn mean(color: [f32; 3]) -> f32 {
    (color[0] + color[1] + color[2]) / 3.0
}

#[test]
fn the_atmospheric_sky_is_lit_with_the_sun_off_and_ignores_the_disc() {
    let session = atmospheric_session();
    assert_eq!(session.sun_intensity, 0.0);
    let shade = Shade::from_session(&session);
    let zenith = sky(&shade, Vec3::Z, false);
    let horizon = sky(&shade, Vec3::new(-1.0, 0.0, 0.01), false);
    assert!(
        zenith[2] > 0.08 && zenith[2] > zenith[0],
        "zenith {zenith:?}"
    );
    assert!(
        mean(horizon) > 0.3 && mean(horizon) < 2.0,
        "horizon {horizon:?}"
    );
    let mut small = atmospheric_session();
    small.sun_disc = 1.0;
    let small = sky(&Shade::from_session(&small), Vec3::Z, false);
    assert_eq!(zenith, small);
}

#[test]
fn the_sky_slider_scales_the_atmospheric_sky() {
    let mut session = atmospheric_session();
    let one = sky(&Shade::from_session(&session), Vec3::Z, false);
    session.sky_intensity = 2.0;
    let two = sky(&Shade::from_session(&session), Vec3::Z, false);
    for (a, b) in one.iter().zip(two) {
        assert!((a * 2.0 - b).abs() < 1.0e-5, "{one:?} {two:?}");
    }
}

#[test]
fn below_the_horizon_the_atmospheric_sky_is_ground_not_black() {
    let session = atmospheric_session();
    let shade = Shade::from_session(&session);
    let horizon = sky(&shade, Vec3::new(1.0, 0.0, 0.0), false);
    let just_below = sky(&shade, Vec3::new(1.0, 0.0, -0.001), false);
    let nadir = sky(&shade, -Vec3::Z, false);
    for (a, b) in horizon.iter().zip(just_below) {
        assert!((a - b).abs() < 0.02, "{horizon:?} {just_below:?}");
    }
    assert!(nadir.iter().all(|c| *c > 0.01), "nadir {nadir:?}");
    assert!(nadir[0] > nadir[2], "ground is warm {nadir:?}");
    assert!(mean(nadir) < mean(horizon), "{nadir:?} {horizon:?}");
}

#[test]
fn the_atmospheric_sky_shows_the_sun_disc() {
    let mut session = atmospheric_session();
    session.sun_intensity = 5.0;
    let shade = Shade::from_session(&session);
    let toward = sky(&shade, session.sun_dir(), true);
    let without = sky(&shade, session.sun_dir(), false);
    assert!(mean(toward) > mean(without) + 4.0, "{toward:?} {without:?}");
}

#[test]
fn a_pending_render_is_cancelled_when_the_frame_starts_over() {
    let mut session = Session::new();
    session.max_samples = 8;
    session.render_save_path = Some(std::path::PathBuf::from("later.png"));
    assert!(session.take_finished_render(5).is_none());
    assert!(session.take_finished_render(2).is_none());
    assert!(session.render_save_path.is_none());
    assert!(session.status.contains("cancelled"), "{}", session.status);
    assert!(session.take_finished_render(8).is_none());
}

#[test]
fn save_render_outside_render_mode_queues_nothing() {
    let mut session = Session::new();
    session.trace_on_gpu = true;
    session.save_render();
    assert!(session.render_save_path.is_none());
}

fn md5(message: &[u8]) -> String {
    fn f(x: u32, y: u32, z: u32) -> u32 {
        (x & y) | (!x & z)
    }
    fn g(x: u32, y: u32, z: u32) -> u32 {
        (x & z) | (y & !z)
    }
    fn h(x: u32, y: u32, z: u32) -> u32 {
        x ^ y ^ z
    }
    fn i(x: u32, y: u32, z: u32) -> u32 {
        y ^ (x | !z)
    }
    const SHIFT: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let mut table = [0u32; 64];
    for (index, entry) in table.iter_mut().enumerate() {
        *entry = (((index as f64 + 1.0).sin().abs()) * 4294967296.0) as u32;
    }
    let bit_len = (message.len() as u64).wrapping_mul(8);
    let mut padded = message.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_le_bytes());
    let mut a0 = 0x67452301u32;
    let mut b0 = 0xefcdab89u32;
    let mut c0 = 0x98badcfeu32;
    let mut d0 = 0x10325476u32;
    for chunk in padded.as_chunks::<64>().0 {
        let mut words = [0u32; 16];
        for (index, word) in words.iter_mut().enumerate() {
            *word = u32::from_le_bytes(chunk[index * 4..index * 4 + 4].try_into().unwrap());
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for step in 0..64 {
            let (value, word) = match step {
                0..=15 => (f(b, c, d), step),
                16..=31 => (g(b, c, d), (5 * step + 1) % 16),
                32..=47 => (h(b, c, d), (3 * step + 5) % 16),
                _ => (i(b, c, d), (7 * step) % 16),
            };
            let next = b.wrapping_add(
                a.wrapping_add(value)
                    .wrapping_add(table[step])
                    .wrapping_add(words[word])
                    .rotate_left(SHIFT[step]),
            );
            a = d;
            d = c;
            c = b;
            b = next;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = String::new();
    for word in [a0, b0, c0, d0] {
        for byte in word.to_le_bytes() {
            out.push_str(&format!("{byte:02x}"));
        }
    }
    out
}

#[test]
fn md5_matches_the_empty_string_and_a() {
    assert_eq!(md5(b""), "d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(md5(b"a"), "0cc175b9c0f1b6a831c399e269772661");
}

/// A new document's light tells the faces of a cube apart: the sunlit side is
/// far brighter than the shaded one. Under a sky alone they are nearly equal.
#[test]
fn a_new_documents_light_shows_the_shape() {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    voxel(&mut session, (0, 0, 0), 250);
    session.target = Vec3::splat(0.5);
    session.pitch = 0.0;
    session.distance = 1.2;
    // The face toward the camera at yaw 0 (+X, the sun's side) over the one
    // at half a turn.
    let contrast = |session: &mut Session| {
        let mut face = |yaw: f32| {
            session.yaw = yaw;
            mean(render_still(session, 1, 1, 256, 1).mean()[0])
        };
        face(0.0) / face(std::f32::consts::PI)
    };
    assert!(session.sun_dir().x > 0.0);
    let lit = contrast(&mut session);
    assert!(lit > 2.0, "{lit}");
    session.sun_intensity = 0.0;
    let flat = contrast(&mut session);
    assert!(flat < 1.2, "{flat}");
}

/// A fixed CPU still. The hash is the PNG, so a tracer change has to update it.
#[test]
fn a_fixed_cpu_still_has_a_stable_png() {
    let mut session = Session::new();
    session.sky_intensity = 1.0;
    session.sun_intensity = 0.0;
    session.objects[0].cells.clear();
    voxel(&mut session, (0, 0, 0), 36);
    voxel(&mut session, (1, 0, 0), 40);
    voxel(&mut session, (0, 0, 1), 50);
    let image = crate::still::render_cpu(
        &mut session,
        &crate::still::Still {
            width: 8,
            height: 8,
            samples: 2,
            bounces: 5,
            seed: 1,
            aces: true,
            denoise: false,
            denoiser: None,
            denoise_quality: None,
            atmospheric: None,
            sky_intensity: None,
            sun_intensity: None,
            aperture: None,
            focus: None,
            glass: None,
            stochastic_gi: None,
            yaw: 30.0,
            pitch: 25.0,
            distance: 1.0,
            orthographic: None,
            frame: None,
            margin: crate::still::MARGIN,
            pixels_per_voxel: None,
            light: Default::default(),
            background: None,
            adaptive: None,
        },
    );
    let png = encode_png(&image, &session).expect("png");
    assert_eq!(md5(&png), "17053bc5614480d1ef5cf6f217b4b1ba");
}

#[test]
fn yaw_zero_sits_the_camera_on_positive_x() {
    let mut session = Session::new();
    session.target = Vec3::ZERO;
    session.distance = 10.0;
    session.yaw = 0.0;
    session.pitch = 0.0;
    let eye = session.eye();
    assert!((eye.x - 10.0).abs() < 1e-4, "{eye}");
    assert!(eye.y.abs() < 1e-4 && eye.z.abs() < 1e-4, "{eye}");
    let look = (session.target - eye).normalize();
    assert!((look - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-4);
}

#[test]
fn orthographic_primary_rays_share_a_direction() {
    let eye = Vec3::new(10.0, 0.0, 0.0);
    let target = Vec3::ZERO;
    let mut left = super::Sampler::new(0, 0, 0, 1);
    let mut right = super::Sampler::new(0, 0, 0, 2);
    let (origin_a, dir_a) = super::ortho_primary(8, 8, 1, 1, eye, target, &mut left);
    let (origin_b, dir_b) = super::ortho_primary(8, 8, 6, 4, eye, target, &mut right);
    assert!((dir_a - dir_b).length() < 1e-5);
    assert!((dir_a - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-4);
    assert!((origin_a - origin_b).length() > 0.1);
}

#[test]
fn show_bones_paints_the_joint_into_the_png() {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    session.objects[0].cells.insert((0, 0, 0), 1);
    session
        .skeleton
        .add("root", None, [0.5, 0.5, 0.5], None)
        .unwrap();
    session.target = Vec3::new(0.5, 0.5, 0.5);
    session.distance = 8.0;
    session.yaw = 0.0;
    session.pitch = 0.0;
    let mut image = Image::new(16, 16);
    image.samples = 1;
    session.show_bones = false;
    let plain = encode_png(&image, &session).unwrap();
    session.show_bones = true;
    let marked = encode_png(&image, &session).unwrap();
    assert_ne!(plain, marked);
}

/// The parallel camera draws a joint before its eye plane as it draws the
/// cells there: at the same pixel wherever the plane stands.
#[test]
fn orthographic_joints_show_before_the_eye_plane_too() {
    let mut session = Session::new();
    session
        .skeleton
        .add("root", None, [0.5, 0.5, 0.5], None)
        .unwrap();
    session.orthographic = true;
    session.distance = 8.0;
    let middle = Vec3::splat(0.5);
    let toward = (session.target - session.eye()).normalize();
    let mut joints = |shift: f32| {
        session.target = middle + toward * shift;
        let mut rgba = vec![0; 16 * 16 * 4];
        super::draw_bone_overlay(&mut rgba, 16, 16, &session);
        rgba
    };
    let (behind, before) = (joints(0.0), joints(20.0));
    assert!(behind.iter().any(|byte| *byte != 0));
    assert!(before == behind);
}

fn posed_block(scale: [f32; 3]) -> Session {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    for x in 0..2 {
        for y in 0..2 {
            for z in 0..2 {
                voxel(&mut session, (x, y, z), 1);
            }
        }
    }
    session
        .add_bone("lid", None, [0.0, 0.0, 0.0], None)
        .unwrap();
    session.bind_object(0, Some("lid")).unwrap();
    let mut pose = crate::rig::Pose::new();
    pose.insert(
        "lid".into(),
        crate::rig::BonePose {
            rotation: crate::rig::IDENTITY_ROTATION,
            scale,
            offset: [0.0; 3],
        },
    );
    session.set_pose(pose).unwrap();
    session
}

#[test]
fn a_grown_part_is_resampled_without_holes() {
    let world = build_world(&posed_block([2.0, 2.0, 2.0]));
    assert_eq!(world.count, 64);
    assert_eq!((world.min, world.max), ([0, 0, 0], [3, 3, 3]));
}

#[test]
fn a_part_flattened_to_zero_is_left_out() {
    let world = build_world(&posed_block([1.0, 1.0, 0.0]));
    assert_eq!(world.count, 0);
    let world = build_world(&posed_block([1.0, 1.0, 0.5]));
    assert_eq!(world.count, 4);
}

#[test]
fn a_still_takes_the_render_panels_light_and_leaves_the_session_as_it_was() {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    voxel(&mut session, (0, 0, 0), 36);
    voxel(&mut session, (1, 0, 0), 40);
    voxel(&mut session, (0, 0, 1), 50);
    let still = |light: crate::still::Light| crate::still::Still {
        width: 8,
        height: 8,
        samples: 2,
        bounces: 2,
        seed: 1,
        aces: true,
        denoise: false,
        denoiser: None,
        denoise_quality: None,
        atmospheric: Some(false),
        sky_intensity: None,
        sun_intensity: Some(3.0),
        aperture: None,
        focus: None,
        glass: None,
        stochastic_gi: None,
        yaw: 30.0,
        pitch: 25.0,
        distance: 1.0,
        orthographic: None,
        frame: None,
        margin: 0.05,
        pixels_per_voxel: None,
        light,
        background: None,
        adaptive: None,
    };
    let before = (session.sun_elevation, session.sun_color, session.nee_ris);
    let plain = crate::still::render_cpu(&mut session, &still(Default::default()));
    let low_red_sun = crate::still::render_cpu(
        &mut session,
        &still(crate::still::Light {
            sun_elevation: Some(-30.0),
            sun_color: Some([1.0, 0.2, 0.2]),
            ris: Some(4),
            ..Default::default()
        }),
    );
    assert!(
        plain.mean() != low_red_sun.mean(),
        "the light changed nothing"
    );
    assert_eq!(
        (session.sun_elevation, session.sun_color, session.nee_ris),
        before
    );
}

/// The tracer meets strands exactly where the viewport and preview mesh
/// has its triangles: same geometry, nothing rasterized.
#[test]
fn the_tracer_hits_strands_where_the_mesh_has_them() {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    session.objects[0].translation = (3, -2, 1);
    let strands = serde_json::json!({
        "points": [[0, 0, 0, 0, 1.0], [2, 1, 6, 30, 0.8], [7, 1, 9, 70, 0.4]],
        "width": 1.5, "thickness": 0.4, "step": 0.75, "palettes": [2, 3]
    });
    crate::remote::apply(&mut session, "strand.add", &strands).unwrap();
    let world = build_world(&session);
    let mut mesh = crate::mesh::strand_mesh(&session.strand_boxes(0), 0, |_| [0; 3], |_| [0.0; 2]);
    crate::mesh::translate_mesh(&mut mesh, session.objects[0].translation);
    let tri_hit = |o: Vec3, d: Vec3| -> Option<f32> {
        let mut best: Option<f32> = None;
        for tri in mesh.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|k| Vec3::from_array(mesh.verts[tri[k] as usize].pos));
            let (e1, e2) = (b - a, c - a);
            let p = d.cross(e2);
            let det = e1.dot(p);
            if det.abs() < 1.0e-9 {
                continue;
            }
            let s = o - a;
            let u = s.dot(p) / det;
            let q = s.cross(e1);
            let v = d.dot(q) / det;
            let t = e2.dot(q) / det;
            if u < -1.0e-5 || v < -1.0e-5 || u + v > 1.0 + 1.0e-5 || t <= 1.0e-4 {
                continue;
            }
            best = Some(best.map_or(t, |b: f32| b.min(t)));
        }
        best
    };
    let centre = Vec3::new(7.0, 0.0, 6.0);
    let mut hits = 0;
    let mut bad = 0;
    let mut state = 12345u32;
    let mut rnd = || {
        state = state.wrapping_mul(747796405).wrapping_add(2891336453);
        (state >> 8) as f32 / 16777216.0
    };
    for _ in 0..1500 {
        let from =
            centre + Vec3::new(rnd() - 0.5, rnd() - 0.5, rnd() - 0.5).normalize_or_zero() * 30.0;
        let aim = centre + Vec3::new(rnd() * 10.0 - 5.0, rnd() * 4.0 - 2.0, rnd() * 12.0 - 6.0);
        let dir = (aim - from).normalize();
        let traced = march(&world, from, dir).map(|hit| (hit.point - from).length());
        let meshed = tri_hit(from, dir);
        match (traced, meshed) {
            (Some(a), Some(b)) => {
                hits += 1;
                assert!((a - b).abs() < 1.0e-2, "tracer {a} vs mesh {b}");
            }
            (None, None) => {}
            other => {
                bad += 1;
                eprintln!("disagree {other:?} from {from} dir {dir}");
            }
        }
    }
    assert_eq!(bad, 0);
    assert!(hits > 100, "{hits}");
}

/// A white 3 x 3 x 4 block, framed and traced at 24 x 32 with `background`
/// and `denoise`: the RGBA8 the PNG would get, and the albedo guide.
fn backdrop_frame(background: Option<Background>, denoise: bool) -> (Vec<u8>, Vec<[f32; 3]>) {
    backdrop_frame_by(background, denoise, crate::denoise::Denoiser::Filter, 8)
}

/// [`backdrop_frame`] with `denoiser` and `samples`.
fn backdrop_frame_by(
    background: Option<Background>,
    denoise: bool,
    denoiser: crate::denoise::Denoiser,
    samples: u32,
) -> (Vec<u8>, Vec<[f32; 3]>) {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    session.palette[1] = [250, 250, 250, 255];
    for x in 0..3 {
        for y in 0..3 {
            for z in 0..4 {
                voxel(&mut session, (x, y, z), 1);
            }
        }
    }
    let still = crate::still::Still {
        width: 24,
        height: 32,
        samples,
        bounces: 3,
        seed: 1,
        aces: true,
        denoise,
        denoiser: Some(denoiser),
        denoise_quality: None,
        atmospheric: None,
        sky_intensity: None,
        sun_intensity: None,
        aperture: None,
        focus: None,
        glass: None,
        stochastic_gi: None,
        yaw: 30.0,
        pitch: 25.0,
        distance: 1.0,
        orthographic: None,
        frame: None,
        margin: 0.2,
        pixels_per_voxel: None,
        light: Default::default(),
        background,
        adaptive: None,
    };
    let saved = crate::still::prepare(&mut session, &still);
    let image = render_still(
        &session,
        still.width,
        still.height,
        still.samples,
        still.seed,
    );
    let rgba = pixels(&image, &session);
    let albedo = image.albedo().to_vec();
    crate::still::finish(&mut session, saved);
    assert_eq!(
        session.render_background, None,
        "the still restores the session's"
    );
    (rgba, albedo)
}

fn rgb_at(rgba: &[u8], width: usize, x: usize, y: usize) -> [u8; 3] {
    let i = (y * width + x) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

#[test]
fn a_flat_background_comes_out_exact_in_the_corners() {
    let yellow = [0xff, 0xd8, 0x4a];
    for denoise in [false, true] {
        let (rgba, albedo) = backdrop_frame(Some(Background::flat(yellow)), denoise);
        for (x, y) in [(0, 0), (23, 0), (0, 31), (23, 31)] {
            assert_eq!(rgb_at(&rgba, 24, x, y), yellow, "corner {x},{y}");
            assert_eq!(albedo[y * 24 + x], [0.0; 3], "albedo stays black");
        }
        // Not tonemapped: every pixel that sees no cell is the colour itself.
        let missed = (0..24 * 32).filter(|i| albedo[*i] == [0.0; 3]).count();
        assert!(missed > 100);
    }
}

#[test]
fn a_gradient_background_runs_from_the_top_row_to_the_bottom_row() {
    let background = Background {
        top: [0xff, 0x6f, 0xb5],
        bottom: [0x50, 0xc8, 0xff],
    };
    let (rgba, _) = backdrop_frame(Some(background), true);
    assert_eq!(rgb_at(&rgba, 24, 0, 0), background.top);
    assert_eq!(rgb_at(&rgba, 24, 23, 0), background.top);
    assert_eq!(rgb_at(&rgba, 24, 0, 31), background.bottom);
    assert_eq!(rgb_at(&rgba, 24, 23, 31), background.bottom);
    for y in 0..32 {
        assert_eq!(rgb_at(&rgba, 24, 0, y), background.row(y as u32, 32));
    }
    assert_eq!(background.row(0, 1), background.top);
}

#[test]
fn the_denoiser_guides_average_every_sample_on_the_cpu() {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    session.palette[1] = [250, 250, 250, 255];
    for x in 0..3 {
        for y in 0..3 {
            for z in 0..4 {
                voxel(&mut session, (x, y, z), 1);
            }
        }
    }
    let still = crate::still::Still {
        width: 24,
        height: 32,
        samples: 16,
        bounces: 1,
        seed: 1,
        aces: true,
        denoise: false,
        denoiser: None,
        denoise_quality: None,
        atmospheric: None,
        sky_intensity: None,
        sun_intensity: None,
        aperture: None,
        focus: None,
        glass: None,
        stochastic_gi: None,
        yaw: 30.0,
        pitch: 25.0,
        distance: 1.0,
        orthographic: None,
        frame: None,
        margin: 0.2,
        pixels_per_voxel: None,
        light: Default::default(),
        background: None,
        adaptive: None,
    };
    let image = crate::still::render_cpu(&mut session, &still);
    let (albedo, normal) = image.aux();
    let full = linear_rgb(session.palette[1])[0];
    // Antialiased: some pixels on the silhouette are part model, part sky.
    let partial = albedo
        .iter()
        .filter(|a| a[0] > 0.05 * full && a[0] < 0.95 * full)
        .count();
    assert!(partial > 0, "no antialiased guide pixels");
    // Inside the model the mean is the palette colour and a unit normal.
    let inside = albedo
        .iter()
        .zip(&normal)
        .filter(|(a, n)| {
            (a[0] - full).abs() < 1e-5 && {
                let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                (len - 1.0).abs() < 1e-4
            }
        })
        .count();
    assert!(inside > 2, "{inside}");
    // The sample-0 guide of the edge filter stays a single sample.
    assert!(image
        .albedo()
        .iter()
        .all(|a| a[0] == 0.0 || (a[0] - full).abs() < 1e-5));
}

#[test]
fn open_image_denoise_keeps_the_background_colour_out_of_the_model() {
    if !crate::denoise::available() {
        eprintln!("Open Image Denoise not found; skipped");
        return;
    }
    use crate::denoise::Denoiser;
    let pink = Background::flat([0xff, 0x6f, 0xb5]);
    let cyan = Background::flat([0x50, 0xc8, 0xff]);
    let (on_pink, albedo) = backdrop_frame_by(Some(pink), true, Denoiser::Oidn, 8);
    let (on_cyan, _) = backdrop_frame_by(Some(cyan), true, Denoiser::Oidn, 8);
    let (raw, _) = backdrop_frame_by(Some(pink), false, Denoiser::Oidn, 8);
    // The colour behind never reaches the denoiser: model pixels come out
    // the same on either background.
    let model = (0..24 * 32)
        .filter(|&i| {
            albedo[i] != [0.0; 3] && on_pink[i * 4..i * 4 + 3] == on_cyan[i * 4..i * 4 + 3]
        })
        .count();
    assert!(
        model > 100,
        "{model} model pixels independent of the background"
    );
    for (x, y) in [(0, 0), (23, 0), (0, 31), (23, 31)] {
        assert_eq!(rgb_at(&on_pink, 24, x, y), pink.top);
    }
    assert_ne!(on_pink, raw, "denoised");
}

#[test]
fn a_background_leaves_the_model_pixels_alone_except_at_the_rim() {
    let pink = Background::flat([0xff, 0x6f, 0xb5]);
    let cyan = Background::flat([0x50, 0xc8, 0xff]);
    for denoise in [false, true] {
        let (sky, _) = backdrop_frame(None, denoise);
        let (on_pink, _) = backdrop_frame(Some(pink), denoise);
        let (on_cyan, _) = backdrop_frame(Some(cyan), denoise);
        // A pixel whose colour does not depend on the background is fully
        // covered by the model; the rest show the background or the rim.
        let covered: Vec<bool> = (0..24 * 32)
            .map(|i| on_pink[i * 4..i * 4 + 3] == on_cyan[i * 4..i * 4 + 3])
            .collect();
        // The edge-aware filter reads a 3 x 3 neighbourhood: a covered pixel
        // whose neighbours are all covered must not change.
        let reach = if denoise { 1 } else { 0 };
        let mut checked = 0;
        for y in 0..32i32 {
            for x in 0..24i32 {
                let inner = (-reach..=reach).all(|dy| {
                    (-reach..=reach).all(|dx| {
                        let (nx, ny) = (x + dx, y + dy);
                        (0..24).contains(&nx)
                            && (0..32).contains(&ny)
                            && covered[(ny * 24 + nx) as usize]
                    })
                });
                if inner {
                    let i = (y * 24 + x) as usize * 4;
                    assert_eq!(sky[i..i + 3], on_pink[i..i + 3], "pixel {x},{y}");
                    checked += 1;
                }
            }
        }
        assert!(checked > 40, "only {checked} inner pixels");
        // Some pixels are rim: neither covered nor the background itself.
        let rim =
            (0..24 * 32).filter(|i| !covered[*i] && on_pink[i * 4..i * 4 + 3] != pink.top[..]);
        assert!(rim.count() > 0);
    }
}

#[test]
fn render_background_reads_a_colour_or_a_gradient() {
    let read = |value: serde_json::Value| {
        crate::remote::render_background(&serde_json::json!({ "background": value }))
    };
    assert_eq!(
        read(serde_json::json!("#ffd84a")).unwrap(),
        Some(Background::flat([0xff, 0xd8, 0x4a]))
    );
    assert_eq!(
        read(serde_json::json!([1, 2, 3])).unwrap(),
        Some(Background::flat([1, 2, 3]))
    );
    assert_eq!(
        read(serde_json::json!({"top": "#000000", "bottom": [255, 255, 255]})).unwrap(),
        Some(Background {
            top: [0; 3],
            bottom: [255; 3]
        })
    );
    assert_eq!(read(serde_json::Value::Null).unwrap(), None);
    assert!(read(serde_json::json!("#ffd84a80")).is_err());
    assert!(read(serde_json::json!({"top": "#000000"})).is_err());
    assert!(read(serde_json::json!({"top": "#000000", "bottom": "#fff", "left": 1})).is_err());
    assert!(read(serde_json::json!(true)).is_err());
}

#[test]
fn a_still_is_the_mean_of_all_its_samples_whatever_the_temporal_smooth() {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    voxel(&mut session, (0, 0, 0), 36);
    voxel(&mut session, (1, 0, 0), 40);
    voxel(&mut session, (0, 0, 1), 50);
    session.ema_floor = 0.25;
    let still = crate::still::Still {
        width: 8,
        height: 8,
        samples: 24,
        bounces: 3,
        seed: 1,
        aces: true,
        denoise: false,
        denoiser: None,
        denoise_quality: None,
        atmospheric: None,
        sky_intensity: None,
        sun_intensity: None,
        aperture: None,
        focus: None,
        glass: None,
        stochastic_gi: None,
        yaw: 30.0,
        pitch: 25.0,
        distance: 1.0,
        orthographic: None,
        frame: None,
        margin: crate::still::MARGIN,
        pixels_per_voxel: None,
        light: Default::default(),
        background: None,
        adaptive: None,
    };
    let image = crate::still::render_cpu(&mut session, &still);
    assert_eq!(
        session.ema_floor, 0.25,
        "the window keeps its temporal smooth"
    );
    for (shown, mean) in image.shown.iter().zip(image.mean()) {
        for c in 0..3 {
            assert!((shown[c] - mean[c]).abs() <= 1.0e-5 * mean[c].abs().max(1.0));
        }
    }
}

#[test]
fn a_power_weighted_light_pick_follows_the_running_power() {
    let mut session = neighbor_scene();
    voxel(&mut session, (6, 0, 0), 5);
    session.materials[5] = Material {
        ty: MaterialType::Emissive,
        emission: 4.0,
        emission_power: 1,
        ..Material::default()
    };
    session.palette[5] = [0, 255, 255, 255];
    let world = build_world(&session);
    let mut running = 0.0;
    for light in &world.lights {
        running += light.power;
        assert!(
            (light.below - running).abs() <= 1.0e-4 * running,
            "{}",
            light.below
        );
    }
    // Each light is picked in proportion to its power, as the walk over
    // every light picked it.
    let total = running;
    let mut counts = vec![0u32; world.lights.len()];
    for sample in 0..20_000 {
        let mut rng = super::sampler::Sampler::new(3, 5, sample, 1);
        let (light, chance) = super::shade::pick_light(&world, true, &mut rng);
        assert!((chance - light.power / running).abs() <= 1.0e-5);
        let index = world
            .lights
            .iter()
            .position(|other| std::ptr::eq(other, light))
            .expect("a light of the world");
        counts[index] += 1;
    }
    for (light, count) in world.lights.iter().zip(&counts) {
        let share = *count as f32 / 20_000.0;
        let expected = light.power / total;
        assert!((share - expected).abs() < 0.02, "{share} vs {expected}");
    }
    let scene = super::world::gpu_scene(&session).expect("one grid");
    let mut running = 0.0;
    for light in &scene.lights {
        running += light.radiance[3];
        assert!((light.normal[3] - running).abs() <= 1.0e-4 * running);
    }
}

/// A dark room, a floor and a wall, lit by two rows of lamps of different
/// colours and powers. Every call makes its own map of cells, so two rooms
/// list the same cells in two orders, as two runs of the program do.
fn lamp_room() -> Session {
    let mut session = neighbor_scene();
    session.objects[0].cells.clear();
    for a in 0..10 {
        for b in 0..10 {
            voxel(&mut session, (a, b, 0), 1);
            voxel(&mut session, (0, a, b), 1);
        }
        voxel(&mut session, (4, a, 4), 4);
        voxel(&mut session, (7, a, 2), 5);
    }
    session.materials[5] = Material {
        ty: MaterialType::Emissive,
        emission: 4.0,
        emission_power: 1,
        ..Material::default()
    };
    session.palette[5] = [0, 255, 255, 255];
    session.target = Vec3::new(3.0, 5.0, 2.0);
    session.yaw = 0.0;
    session.pitch = 0.6;
    session.distance = 14.0;
    session
}

/// The lamps stand in an order of their own. The map's order differs from run
/// to run, and with it the lamp a random number would pick, so a seed would
/// not give the same frame twice.
#[test]
fn a_scene_with_lamps_gives_one_frame_whatever_order_its_cells_are_in() {
    let (a, b) = (lamp_room(), lamp_room());
    let listed = |session: &Session| session.objects[0].cells.keys().copied().collect::<Vec<_>>();
    assert_ne!(listed(&a), listed(&b), "both maps list the cells alike");
    let png = |session: &Session, seed: u32| {
        encode_png(&render_still(session, 48, 36, 4, seed), session).expect("png")
    };
    let frame = png(&a, 1);
    assert!(
        frame == png(&b, 1),
        "the order of the cells reached the frame"
    );
    assert!(frame != png(&a, 2), "the frame shows no noise to compare");
    // The wgpu tracer picks from the same list.
    let lamps = |session: &Session| {
        let scene = super::world::gpu_scene(session).expect("one grid");
        bytemuck::cast_slice::<_, u8>(&scene.lights).to_vec()
    };
    assert!(
        lamps(&a) == lamps(&b),
        "the order of the cells reached the GPU's lamps"
    );
}

/// The GPU's list is not cut short. In a fixed order a cut would leave one
/// side of a large lamp dark on every run.
#[test]
fn every_lamp_reaches_the_wgpu_tracer() {
    let mut session = lamp_room();
    for x in 0..60 {
        for y in 0..40 {
            voxel(&mut session, (x, y, 20), 4);
        }
    }
    let lights = build_world(&session).lights.len();
    assert!(lights > 4096, "{lights}");
    let scene = super::world::gpu_scene(&session).expect("one grid");
    assert_eq!(scene.lights.len(), lights);
}

/// The box round what the GPU traces holds the cells and the strands.
#[test]
fn the_traced_box_holds_the_strands() {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    voxel(&mut session, (0, 0, 0), 1);
    voxel(&mut session, (2, 3, 4), 1);
    let bounds = |session: &Session| super::world::gpu_scene(session).expect("a grid").bounds();
    assert_eq!(bounds(&session), [[0, 0, 0], [2, 3, 4]]);
    let strand = serde_json::json!({
        "points": [[1, 1, 2, 0, 1.0], [1, 1, 19.5, 0, 1.0]],
        "width": 1.0, "thickness": 1.0, "palettes": [2]
    });
    crate::remote::apply(&mut session, "strand.add", &strand).unwrap();
    let [min, max] = bounds(&session);
    assert_eq!((min, max[0], max[1]), ([0, 0, 0], 2, 3));
    assert!((19..=21).contains(&max[2]), "{max:?}");
}

/// Close up a box fills the view, and one beside the view takes up none of it.
#[test]
fn the_share_of_the_view_that_a_box_takes_up() {
    let mut session = Session::new();
    (session.yaw, session.pitch) = (0.0, 0.0);
    let cube = [[0; 3], [9; 3]];
    let middle = Vec3::splat(5.0);
    // The view is 20 cells high at this distance, and the cube 10.
    let distance = 10.0 / (FOV_Y * 0.5).tan();
    for orthographic in [false, true] {
        session.orthographic = orthographic;
        let mut share = |distance, target| {
            (session.distance, session.target) = (distance, target);
            share_of_view(&session, [1280, 720], cube)
        };
        assert_eq!(share(1.0, middle), 1.0);
        assert_eq!(share(distance, middle + 99.0 * Vec3::Z), 0.0);
        // Behind the eye, which only parallel rays see.
        let behind = share(1.0, middle - 30.0 * Vec3::X);
        assert_eq!(behind, if orthographic { 1.0 } else { 0.0 });
        // Half the height by as many pixels: 14 % of the view. In perspective
        // the near side is larger.
        let half = share(distance, middle);
        assert!((0.12..0.25).contains(&half), "{half}");
    }
}

/// Two cells of a turned part can land on one world cell. The same one stays
/// on every run.
#[test]
fn a_turned_part_fills_the_same_cells_whatever_order_its_own_are_in() {
    let posed = || {
        let mut session = Session::new();
        session.objects[0].cells.clear();
        for x in 0..15 {
            for y in 0..15 {
                voxel(&mut session, (x, y, 0), (1 + x * 15 + y) as u8);
            }
        }
        session.add_bone("lid", None, [0.0; 3], None).unwrap();
        session.bind_object(0, Some("lid")).unwrap();
        let turn = glam::Quat::from_rotation_z(0.6).to_array();
        let mut pose = crate::rig::Pose::new();
        pose.insert("lid".into(), crate::rig::BonePose::rotation(turn));
        session.set_pose(pose).unwrap();
        super::world::posed_voxels(&session, None)
    };
    let cells = posed();
    assert!(cells.len() < 15 * 15, "no two cells land on one");
    assert!(cells == posed());
}

/// The white block of [`backdrop_frame`] on a flat background, lit by the
/// sky alone (noisy on the block), traced at 24 x 32 with `sampling`.
fn adaptive_frame(sampling: Option<crate::still::Sampling>, samples: u32) -> (Image, Vec<u8>) {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    session.palette[1] = [250, 250, 250, 255];
    for x in 0..3 {
        for y in 0..3 {
            for z in 0..4 {
                voxel(&mut session, (x, y, z), 1);
            }
        }
    }
    let still = crate::still::Still {
        width: 24,
        height: 32,
        samples,
        bounces: 3,
        seed: 1,
        aces: true,
        denoise: false,
        denoiser: None,
        denoise_quality: None,
        atmospheric: None,
        sky_intensity: None,
        sun_intensity: None,
        aperture: None,
        focus: None,
        glass: None,
        stochastic_gi: None,
        yaw: 30.0,
        pitch: 25.0,
        distance: 1.0,
        orthographic: None,
        frame: None,
        margin: 0.2,
        pixels_per_voxel: None,
        light: Default::default(),
        background: Some(Background {
            top: [40, 60, 90],
            bottom: [40, 60, 90],
        }),
        adaptive: sampling,
    };
    let saved = crate::still::prepare(&mut session, &still);
    let image = render_still(&session, still.width, still.height, samples, still.seed);
    let png = encode_png(&image, &session).expect("png");
    crate::still::finish(&mut session, saved);
    (image, png)
}

fn adaptive_on(noise_threshold: f32, min_samples: i32) -> Option<crate::still::Sampling> {
    Some(crate::still::Sampling {
        adaptive: true,
        noise_threshold,
        min_samples,
    })
}

#[test]
fn adaptive_sampling_stops_the_flat_backdrop_at_min_samples() {
    let (image, _) = adaptive_frame(adaptive_on(0.01, 8), 64);
    let coverage = image.coverage();
    let (width, height) = (image.width as usize, image.height as usize);
    let mut open = 0;
    for y in 1..height - 1 {
        for x in 1..width - 1 {
            let window_empty = (y - 1..=y + 1)
                .all(|ny| (x - 1..=x + 1).all(|nx| coverage[ny * width + nx] == 0.0));
            if window_empty {
                open += 1;
                assert_eq!(image.samples_at(y * width + x), 8, "pixel {x}, {y}");
            }
        }
    }
    assert!(open > 100, "{open}");
    let mean = image.mean_samples();
    assert!(mean < 40.0, "mean samples {mean}");
    assert_eq!(image.samples, 64);
}

#[test]
fn adaptive_sampling_keeps_tracing_the_noisy_model() {
    let (image, _) = adaptive_frame(adaptive_on(0.01, 8), 64);
    let coverage = image.coverage();
    let covered: Vec<usize> = (0..coverage.len())
        .filter(|i| coverage[*i] == 1.0)
        .collect();
    assert!(covered.len() > 50, "{}", covered.len());
    let full = covered
        .iter()
        .filter(|i| image.samples_at(**i) == 64)
        .count();
    assert!(
        full * 10 >= covered.len() * 9,
        "{full} of {} model pixels took every sample",
        covered.len()
    );
    // A pixel's mean is over the samples it took, so a stopped pixel keeps
    // its brightness.
    let mean = image.mean();
    let stopped = (0..mean.len())
        .find(|i| image.samples_at(*i) == 8)
        .expect("a stopped pixel");
    assert_eq!(mean[stopped], [0.0; 3], "the backdrop carries no colour");
}

#[test]
fn a_frame_with_adaptive_sampling_off_is_unchanged_byte_for_byte() {
    let (fixed, png) = adaptive_frame(None, 16);
    let (off, off_png) = adaptive_frame(
        Some(crate::still::Sampling {
            adaptive: false,
            noise_threshold: 0.5,
            min_samples: 4,
        }),
        16,
    );
    assert_eq!(png, off_png);
    assert_eq!(fixed.mean_samples(), 16.0);
    assert_eq!(off.mean_samples(), 16.0);
    // On, with no check before the cap, every pixel takes every sample of
    // the same sampler: the same frame.
    let (late, late_png) = adaptive_frame(adaptive_on(0.01, 16), 16);
    assert_eq!(png, late_png);
    assert_eq!(late.mean_samples(), 16.0);
}

#[test]
fn a_pixel_stops_only_with_its_eight_neighbours() {
    let (width, height) = (5, 5);
    let mut stopped = vec![0u32; width * height];
    let count = adaptive::stop_converged(width, height, &mut stopped, 12, |i| i != 12);
    assert_eq!(count, 16);
    for y in 0..height {
        for x in 0..width {
            let near = x.abs_diff(2) <= 1 && y.abs_diff(2) <= 1;
            assert_eq!(
                stopped[y * width + x],
                if near { 0 } else { 12 },
                "{x}, {y}"
            );
        }
    }
    // The error is the gap between the two half means over the square root
    // of the brightness; a background adds the gap in coverage.
    assert_eq!(adaptive::error([4.0; 3], [2.0; 3], 0.0, 0.0, 4, false), 0.0);
    let gap = adaptive::error([4.0, 4.0, 4.0], [1.0, 2.0, 2.0], 0.0, 0.0, 4, false);
    assert!(
        (gap - 0.5 / (1.0e-4 + 3.0f32.sqrt())).abs() < 1.0e-6,
        "{gap}"
    );
    let rim = adaptive::error([0.0; 3], [0.0; 3], 4.0, 1.0, 4, true);
    assert!((rim - 0.5).abs() < 1.0e-6, "{rim}");
}

#[test]
fn clamping_caps_luminance_keeps_the_hue_and_zero_is_off() {
    let mut session = Session::new();
    session.direct_clamp = 2.0;
    session.indirect_clamp = 5.0;
    let shade = Shade::from_session(&session);
    let bright = [40.0, 20.0, 4.0];
    let direct = shade::clamp_light(&shade, bright, [1.0; 3], 0);
    assert!(
        (shade::luminance(direct) - 2.0).abs() < 1.0e-4,
        "{direct:?}"
    );
    assert!(
        (direct[0] / direct[1] - 2.0).abs() < 1.0e-4
            && (direct[1] / direct[2] - 5.0).abs() < 1.0e-4
    );
    // Indirect light is clamped as the pixel sees it: a half throughput
    // lets twice the radiance through.
    let indirect = shade::clamp_light(&shade, bright, [0.5; 3], 2);
    assert!(
        (shade::luminance(indirect) - 10.0).abs() < 1.0e-3,
        "{indirect:?}"
    );
    let dim = [0.5, 0.5, 0.5];
    assert_eq!(shade::clamp_light(&shade, dim, [1.0; 3], 0), dim);
    session.direct_clamp = 0.0;
    session.indirect_clamp = 0.0;
    let off = Shade::from_session(&session);
    assert_eq!(shade::clamp_light(&off, bright, [1.0; 3], 0), bright);
    assert_eq!(shade::clamp_light(&off, bright, [1.0; 3], 3), bright);
}

/// A lamp the camera sees: `clampDirect` caps its pixel at the limit and
/// keeps its colour, `clampIndirect` leaves it alone.
#[test]
fn clamp_direct_caps_a_visible_lamp_and_clamp_indirect_does_not() {
    let lamp = |direct: f32, indirect: f32| {
        let mut session = Session::new();
        session.objects[0].cells.clear();
        session.stochastic_gi = false;
        session.sun_intensity = 0.0;
        session.sky_intensity = 0.0;
        session.ema_floor = 0.0;
        session.direct_clamp = direct;
        session.indirect_clamp = indirect;
        voxel(&mut session, (0, 0, 0), 4);
        session.materials[4] = Material {
            ty: MaterialType::Emissive,
            emission: 4.0,
            emission_power: 2,
            ..Material::default()
        };
        session.palette[4] = [255, 128, 0, 255];
        session.target = Vec3::new(0.5, 0.5, 0.5);
        session.yaw = -std::f32::consts::FRAC_PI_2;
        session.pitch = 0.0;
        session.distance = 1.2;
        let image = render_still(&session, 1, 1, 4, 1);
        image.mean()[0]
    };
    let open = lamp(0.0, 0.0);
    assert!(shade::luminance(open) > 10.0, "{open:?}");
    assert_eq!(lamp(0.0, 1.0), open, "indirect clamp touched a direct hit");
    let capped = lamp(3.0, 0.0);
    assert!(
        (shade::luminance(capped) - 3.0).abs() < 1.0e-3,
        "{capped:?}"
    );
    assert!((capped[1] / capped[0] - open[1] / open[0]).abs() < 1.0e-4);
}

/// A floor beside a wall in a very bright sun: much of the light reaches
/// the camera through a bounce off the wall. The clamp only scales samples
/// down (the paths are the same), so no pixel gets brighter, and the
/// brightest one comes down.
#[test]
fn clamp_indirect_lowers_the_brightest_bounced_sample() {
    let room = |indirect: f32| {
        let mut session = Session::new();
        session.objects[0].cells.clear();
        session.stochastic_gi = true;
        session.sun_intensity = 40.0;
        session.sun_elevation = 35.0;
        session.sun_azimuth = 0.0;
        session.sky_intensity = 0.0;
        session.ema_floor = 0.0;
        session.max_bounces = 3;
        session.direct_clamp = 0.0;
        session.indirect_clamp = indirect;
        for x in -3..=4 {
            for y in -3..=3 {
                voxel(&mut session, (x, y, 0), 1);
            }
        }
        for y in -3..=3 {
            for z in 1..=4 {
                voxel(&mut session, (-3, y, z), 1);
            }
        }
        session.palette[1] = [220, 220, 220, 255];
        session.target = Vec3::new(-1.0, 0.5, 1.5);
        session.yaw = 0.0;
        session.pitch = 0.5;
        session.distance = 6.0;
        let image = render_still(&session, 12, 12, 8, 1);
        image
            .mean()
            .iter()
            .map(|c| shade::luminance(*c))
            .collect::<Vec<f32>>()
    };
    let open = room(0.0);
    let clamped = room(1.0);
    let peak = |pixels: &[f32]| pixels.iter().copied().fold(0.0f32, f32::max);
    assert!(peak(&open) > 1.0, "no bright sample: {}", peak(&open));
    for (c, o) in clamped.iter().zip(&open) {
        assert!(*c <= *o + 1.0e-5, "the clamp brightened a pixel: {c} > {o}");
    }
    let sum = |pixels: &[f32]| pixels.iter().sum::<f32>();
    assert!(
        sum(&clamped) < sum(&open),
        "clamped {} open {}",
        sum(&clamped),
        sum(&open)
    );
}

/// An emissive wall at x = 0 (white, or `wall`) seen from +X through a
/// smooth glass slab three cells thick, with no sun and no sky, so all the
/// light is the wall's. The glass is slot 2, the wall slot 1.
fn glass_slab_scene(wall: [u8; 4], glass: [u8; 4], transparency: f32) -> Session {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    for y in -8..=8 {
        for z in -8..=8 {
            voxel(&mut session, (0, y, z), 1);
        }
    }
    for x in 3..6 {
        for y in -2..=2 {
            for z in -2..=2 {
                voxel(&mut session, (x, y, z), 2);
            }
        }
    }
    session.mesh_epoch = session.mesh_epoch.wrapping_add(1);
    session.materials[1] = Material {
        ty: MaterialType::Emissive,
        emission: 0.05,
        emission_power: 1,
        ..Material::default()
    };
    session.palette[1] = wall;
    session.materials[2] = Material {
        ty: MaterialType::Glass,
        transparency,
        ior: 1.5,
        roughness: 0.0,
        ..Material::default()
    };
    session.palette[2] = glass;
    session.stochastic_gi = true;
    session.sun_intensity = 0.0;
    session.sky_intensity = 0.0;
    session.atmospheric_sky = false;
    session.aces = false;
    session.denoise = false;
    session.ema_floor = 0.0;
    session.max_bounces = 6;
    session.max_samples = 16;
    session.target = Vec3::new(3.0, 0.5, 0.5);
    session.yaw = 0.0;
    session.pitch = 0.0;
    session.distance = 20.0;
    session
}

/// The side of [`glass_slab_scene`]'s square frames; (16, 16) looks through
/// the glass and (16, 4) at the wall beside it.
const SLAB_FRAME: u32 = 33;

fn slab_rgba(session: &Session) -> Vec<u8> {
    let image = render_still(session, SLAB_FRAME, SLAB_FRAME, 16, 1);
    display_rgba(&image, session).expect("rgba")
}

fn slab_pixel(rgba: &[u8], x: u32, y: u32) -> [u8; 3] {
    let i = ((y * SLAB_FRAME + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

#[test]
fn a_ray_inside_glass_leaves_at_the_far_face_of_the_body() {
    let session = glass_slab_scene([255; 4], [255; 4], 1.0);
    let world = build_world(&session);
    // From outside: the near face of the slab, facing the ray.
    let hit = march(&world, Vec3::new(10.0, 0.5, 0.5), -Vec3::X).expect("hit");
    assert_eq!(hit.slot, 2);
    assert_eq!(hit.normal, Vec3::X);
    assert!((hit.at.x - 6.0).abs() < 1e-4, "{:?}", hit.at);
    // From inside: no faces between the glass cells, out at x = 3 with the
    // normal out of the glass, along the ray.
    let hit = march(&world, Vec3::new(5.99, 0.3, 0.7), -Vec3::X).expect("hit");
    assert_eq!(hit.slot, 2);
    assert_eq!(hit.normal, -Vec3::X);
    assert!(
        (hit.at - Vec3::new(3.0, 0.3, 0.7)).length() < 1e-4,
        "{:?}",
        hit.at
    );
    // From inside towards an opaque cell: that cell, facing back.
    let mut walled = glass_slab_scene([255; 4], [255; 4], 1.0);
    walled.objects[0].cells.insert((2, 0, 0), 1);
    let world = build_world(&walled);
    let hit = march(&world, Vec3::new(5.5, 0.5, 0.5), -Vec3::X).expect("hit");
    assert_eq!(hit.slot, 1);
    assert_eq!(hit.normal, Vec3::X);
}

#[test]
fn a_clear_glass_slab_shows_the_wall_behind_it() {
    let session = glass_slab_scene([255, 40, 40, 255], [255; 4], 1.0);
    let rgba = slab_rgba(&session);
    let wall = slab_pixel(&rgba, 16, 4);
    let through = slab_pixel(&rgba, 16, 16);
    assert!(wall[0] > 100, "wall {wall:?}");
    // Glass is not black: the wall shows through, red, losing only the
    // Fresnel reflections of its two faces.
    assert!(
        through[0] as f32 >= wall[0] as f32 * 0.85,
        "wall {wall:?}, through the glass {through:?}"
    );
    assert!(through[0] > through[1] + 40 && through[0] > through[2] + 40);
}

#[test]
fn coloured_glass_tints_what_shows_through_it() {
    let session = glass_slab_scene([255; 4], [70, 90, 255, 255], 1.0);
    let rgba = slab_rgba(&session);
    let wall = slab_pixel(&rgba, 16, 4);
    let through = slab_pixel(&rgba, 16, 16);
    assert!(
        wall[0] > 100 && wall[0].abs_diff(wall[2]) < 8,
        "wall {wall:?}"
    );
    assert!(
        through[2] > through[0] + 40 && through[2] as f32 >= wall[2] as f32 * 0.8,
        "wall {wall:?}, through the glass {through:?}"
    );
}

#[test]
fn glass_with_no_transparency_is_its_diffuse_surface() {
    // Lit by the wall only from behind, the front of an opaque slab is dark.
    let session = glass_slab_scene([255; 4], [255; 4], 0.0);
    let rgba = slab_rgba(&session);
    let through = slab_pixel(&rgba, 16, 16);
    let wall = slab_pixel(&rgba, 16, 4);
    assert!(
        (through[0] as f32) < wall[0] as f32 * 0.3,
        "wall {wall:?}, slab {through:?}"
    );
}

#[test]
fn a_shadow_ray_passes_glass_tinted_and_stops_at_an_opaque_cell() {
    let session = glass_slab_scene([255; 4], [255, 128, 0, 255], 0.5);
    let world = build_world(&session);
    let shade = Shade::from_session(&session);
    let through =
        super::world::transmittance(&world, &shade, Vec3::new(10.0, 0.5, 0.5), -Vec3::X, 8.0);
    let glass = linear_rgb([255, 128, 0, 255]);
    for channel in 0..3 {
        assert!(
            (through[channel] - glass[channel] * 0.5).abs() < 1e-4,
            "{through:?}"
        );
    }
    let blocked = super::world::transmittance(
        &world,
        &shade,
        Vec3::new(10.0, 0.5, 0.5),
        -Vec3::X,
        f32::MAX,
    );
    assert_eq!(blocked, [0.0; 3]);
}

#[test]
fn gpu_glass_shows_the_wall_behind_it_as_the_cpu_does() {
    for (wall, glass) in [
        ([255, 40, 40, 255], [255; 4]),
        ([255; 4], [70, 90, 255, 255]),
    ] {
        // A device per scene: these share a mesh epoch.
        let Ok(mut gpu) = crate::trace_gpu::Headless::new([SLAB_FRAME, SLAB_FRAME]) else {
            return;
        };
        let session = glass_slab_scene(wall, glass, 1.0);
        let cpu = slab_rgba(&session);
        let frame = gpu
            .render(&session, [SLAB_FRAME, SLAB_FRAME], 1, false)
            .expect("gpu frame");
        for (x, y) in [(16, 4), (16, 16), (14, 18)] {
            let a = slab_pixel(&cpu, x, y);
            let b = slab_pixel(&frame.rgba, x, y);
            for channel in 0..3 {
                assert!(
                    a[channel].abs_diff(b[channel]) <= 24,
                    "pixel ({x}, {y}): cpu {a:?}, gpu {b:?}"
                );
            }
        }
        let through = slab_pixel(&frame.rgba, 16, 16);
        assert!(
            through.iter().any(|c| *c > 100),
            "gpu glass is black: {through:?}"
        );
    }
}

/// A long stair in three colours, lit by the sun and the sky, for frames of
/// both tracers.
fn stair_scene() -> Session {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    for x in 0..18 {
        for y in 0..6 {
            for z in 0..=(17 - x) / 3 {
                voxel(&mut session, (x, y, z), 1 + ((x / 3 + y / 2) % 3) as u8);
            }
        }
    }
    session.palette[1] = [220, 60, 50, 255];
    session.palette[2] = [60, 170, 90, 255];
    session.palette[3] = [70, 90, 220, 255];
    session.denoise = false;
    session.ema_floor = 0.0;
    session.max_bounces = 3;
    session.max_samples = 16;
    session.target = Vec3::new(9.0, 3.0, 2.0);
    session.yaw = -0.7;
    session.pitch = 0.5;
    session.distance = 24.0;
    session
}

/// The first rays of both tracers are the same, parallel or not, and so are
/// their frames but for rounding: with the aperture open (other random
/// numbers would show in the blur), with the eye plane inside the model, and
/// on a background sampled adaptively. The denoiser's guides come from the
/// same rays.
#[test]
fn gpu_orthographic_frames_are_the_cpu_ones() {
    let size = [64, 40];
    let Ok(mut gpu) = crate::trace_gpu::Headless::new(size) else {
        return;
    };
    type Change = fn(&mut Session);
    let cases: [(&str, Change); 5] = [
        ("closed aperture", |_| {}),
        ("open aperture", |session| {
            session.aperture = 60.0;
            session.focus_distance = 8.0;
        }),
        ("eye plane inside the model", |session| {
            session.distance = 3.0;
        }),
        ("eye plane inside the model, open aperture", |session| {
            session.distance = 3.0;
            session.aperture = 60.0;
            session.focus_distance = 8.0;
        }),
        ("adaptive on a background", |session| {
            session.render_background = Some(Background::flat([40, 60, 90]));
            session.adaptive_sampling = true;
            session.adaptive_min_samples = 8;
        }),
    ];
    let count = (size[0] * size[1]) as usize;
    for (name, set) in cases {
        for orthographic in [false, true] {
            let mut session = stair_scene();
            session.orthographic = orthographic;
            set(&mut session);
            let image = render_still(&session, size[0], size[1], 16, 1);
            let cpu = display_rgba(&image, &session).expect("rgba");
            let frame = gpu.render(&session, size, 1, true).expect("gpu frame");
            let squares: f64 = cpu
                .iter()
                .zip(&frame.rgba)
                .map(|(a, b)| f64::from(a.abs_diff(*b)).powi(2))
                .sum();
            let rms = (squares / (count * 3) as f64).sqrt();
            assert!(
                rms < 1.0,
                "{name}, orthographic {orthographic}: rms {rms:.2} of 255"
            );
            for (guide, cpu, gpu) in [
                ("albedo", image.albedo(), &frame.albedo),
                ("normal", image.normal(), &frame.normal),
            ] {
                let off = cpu
                    .iter()
                    .zip(gpu)
                    .filter(|(a, b)| (0..3).any(|i| (a[i] - b[i]).abs() > 0.01))
                    .count();
                assert!(
                    off * 100 <= count,
                    "{name}, orthographic {orthographic}: {guide} differs in {off} of {count}"
                );
            }
        }
    }
}

/// Both tracers, the GPU's where there is one.
struct Tracers(Option<crate::trace_gpu::Headless>);

/// A tracer's name, its picture, and the albedo and normal guides.
type Traced = (&'static str, Vec<u8>, [Vec<[f32; 3]>; 2]);

impl Tracers {
    fn new(size: [u32; 2]) -> Self {
        Self(crate::trace_gpu::Headless::new(size).ok())
    }

    fn frames(&mut self, session: &Session, size: [u32; 2]) -> Vec<Traced> {
        let image = render_still(session, size[0], size[1], session.max_samples as u32, 1);
        let rgba = display_rgba(&image, session).expect("rgba");
        let guides = [image.albedo().to_vec(), image.normal().to_vec()];
        let mut frames = vec![("cpu", rgba, guides)];
        if let Some(gpu) = &mut self.0 {
            gpu.forget_scene();
            let frame = gpu.render(session, size, 1, true).expect("gpu frame");
            frames.push(("gpu", frame.rgba, [frame.albedo, frame.normal]));
        }
        frames
    }
}

/// The parallel camera has the whole model before it, wherever its eye plane
/// stands and with an open aperture too: every first hit is that of a ray from
/// far outside. A strand stands before the box of the cells, and a glass pane
/// on its side, where a ray has to enter the glass and not start in it.
#[test]
fn orthographic_rays_meet_the_whole_model_wherever_the_eye_plane_is() {
    let size = [64, 40];
    let mut tracers = Tracers::new(size);
    let mut session = stair_scene();
    for y in 0..6 {
        for z in 1..6 {
            voxel(&mut session, (17, y, z), 4);
        }
    }
    session.palette[4] = [120, 200, 255, 255];
    session.materials[4] = Material {
        ty: MaterialType::Glass,
        transparency: 1.0,
        ior: 1.5,
        roughness: 0.0,
        ..Material::default()
    };
    let strand = serde_json::json!({
        "points": [[22, -6, 0], [23, -5, 9]], "width": 3.0, "thickness": 3.0, "palette": 5
    });
    crate::remote::apply(&mut session, "strand.add", &strand).unwrap();
    session.palette[5] = [250, 220, 40, 255];
    session.orthographic = true;
    session.max_samples = 1;
    let (middle, toward) = (session.target, session.target - session.eye());
    let world = build_world(&session);
    // The eye plane before the model, inside it, and behind it.
    for (place, shift) in [("before", -1.0), ("inside", 1.0), ("behind", 3.0)] {
        session.target = middle + toward * shift;
        let shade = Shade::from_session(&session);
        let mut expected = [Vec::new(), Vec::new()];
        for y in 0..size[1] {
            for x in 0..size[0] {
                let mut rng = Sampler::new(x, y, 0, 1);
                let (eye, target) = (session.eye(), session.target);
                let (from, dir) = ortho_primary(size[0], size[1], x, y, eye, target, &mut rng);
                let first = march(&world, from - dir * 200.0, dir);
                let (albedo, normal) = guides_of(&world, &shade, dir, first.as_ref());
                expected[0].push(albedo);
                expected[1].push(normal);
            }
        }
        let strand = linear_rgb(session.palette[5]);
        let shown = expected[0].iter().filter(|albedo| **albedo == strand);
        let shown = shown.count();
        assert!(shown > 50, "the strand has only {shown} pixels");
        // A lens too small to blur anything.
        for aperture in [0.0, 1.0e-6] {
            session.aperture = aperture;
            for (tracer, _, guides) in tracers.frames(&session, size) {
                for (expected, guide) in expected.iter().zip(&guides) {
                    let off = expected
                        .iter()
                        .zip(guide)
                        .filter(|(a, b)| (0..3).any(|i| (a[i] - b[i]).abs() > 0.01))
                        .count();
                    assert!(
                        off <= 12,
                        "{tracer}, eye plane {place}, aperture {aperture}: {off} pixels differ"
                    );
                }
            }
        }
    }
}

/// An open lens blurs by the distance to the plane in focus, on both sides of
/// the eye plane: a wall one focus distance before the eye plane is as far out
/// of focus as one three behind it.
#[test]
fn cells_before_the_eye_plane_blur_as_those_behind_it() {
    let size = [48, 32];
    let mut tracers = Tracers::new(size);
    // The share of the wall in each column of the picture, whose right half is
    // the background.
    let mut columns = |depth: i32, aperture: f32| -> Vec<(&str, Vec<f32>)> {
        let mut session = Session::new();
        session.objects[0].cells.clear();
        for x in -20..0 {
            for z in -14..14 {
                voxel(&mut session, (x, depth, z), 1);
            }
        }
        session.palette[1] = [255; 4];
        session.materials[1] = Material {
            ty: MaterialType::Emissive,
            emission: 0.05,
            emission_power: 1,
            ..Material::default()
        };
        session.render_background = Some(Background::flat([0; 3]));
        session.aces = false;
        session.denoise = false;
        session.max_samples = 64;
        // From -Y, the eye plane at y = 0.
        session.orthographic = true;
        session.yaw = -std::f32::consts::FRAC_PI_2;
        session.pitch = 0.0;
        session.distance = 16.0;
        session.target = Vec3::new(0.0, 16.0, 0.0);
        session.aperture = aperture;
        session.focus_distance = 10.0;
        let share = |rgba: &[u8], x: u32| {
            let column = (0..size[1]).map(|y| rgba[((y * size[0] + x) * 4) as usize]);
            column.map(f32::from).sum::<f32>() / (255 * size[1]) as f32
        };
        let frames = tracers.frames(&session, size).into_iter();
        frames
            .map(|(name, rgba, _)| (name, (0..size[0]).map(|x| share(&rgba, x)).collect()))
            .collect()
    };
    let (sharp, before, behind) = (columns(-10, 0.0), columns(-10, 600.0), columns(30, 600.0));
    for (((name, sharp), (_, before)), (_, behind)) in sharp.iter().zip(&before).zip(&behind) {
        let gap = |a: &[f32], b: &[f32]| {
            let gaps = a.iter().zip(b).map(|(a, b)| (a - b).abs());
            gaps.fold(0.0, f32::max)
        };
        let (same, blur) = (gap(before, behind), gap(before, sharp));
        assert!(
            same < 0.05 && blur > 0.2,
            "{name}: {same} apart, blurred by {blur}"
        );
    }
}

/// No cube of a strand shades itself. This strand is straight and of one
/// colour, so each of its sides is lit evenly. A ray from thousands of cells
/// away ended up to 0.0005 inside a cube, and the pixel was dark.
#[test]
fn orthographic_strand_cubes_are_lit_evenly() {
    let size = [160, 120];
    let mut tracers = Tracers::new(size);
    let mut session = Session::new();
    session.objects[0].cells.clear();
    let strand = serde_json::json!({
        "points": [[0, 0, 0], [20, 6, 13]], "width": 2.0, "thickness": 1.0, "step": 1.0,
        "palettes": [2, 3], "pattern": "rings", "period": 1
    });
    crate::remote::apply(&mut session, "strand.add", &strand).unwrap();
    session.palette[2] = [200, 200, 200, 255];
    session.palette[3] = [200, 200, 200, 255];
    session.stochastic_gi = false;
    session.denoise = false;
    session.max_samples = 1;
    session.orthographic = true;
    session.target = Vec3::new(10.5, 3.5, 7.0);
    session.distance = 30.0;
    for (yaw, pitch, sun) in [
        (10.0f32, 60.0f32, (30.0, 45.0)),
        (-40.0, 35.0, (30.0, 45.0)),
        (30.0, 25.0, (12.0, 100.0)),
    ] {
        (session.yaw, session.pitch) = (yaw.to_radians(), pitch.to_radians());
        (session.sun_elevation, session.sun_azimuth) = sun;
        for (tracer, rgba, [_, normals]) in tracers.frames(&session, size) {
            let mut sides: Vec<([f32; 3], Vec<u8>)> = Vec::new();
            for (pixel, normal) in rgba.chunks_exact(4).zip(&normals) {
                if *normal == [0.0; 3] {
                    continue;
                }
                let same = |side: &[f32; 3]| (0..3).all(|i| (side[i] - normal[i]).abs() < 0.01);
                match sides.iter_mut().find(|(side, _)| same(side)) {
                    Some((_, shades)) => shades.push(pixel[0]),
                    None => sides.push((*normal, vec![pixel[0]])),
                }
            }
            assert_eq!(sides.len(), 3, "{tracer}, yaw {yaw}");
            for (side, mut shades) in sides {
                shades.sort_unstable();
                let usual = shades[shades.len() / 2];
                let off = shades.iter().filter(|shade| shade.abs_diff(usual) > 2);
                let (off, all) = (off.count(), shades.len());
                assert!(
                    off <= 3,
                    "{tracer}, yaw {yaw}: {off} of {all} pixels of side {side:?} differ"
                );
            }
        }
    }
}

/// Glass on the near side of the model is met from outside, also straight from
/// the front with the eye plane on its face. A ray that starts on that face is
/// inside the glass and shows the cell behind it.
#[test]
fn an_orthographic_ray_enters_the_glass_on_the_near_side() {
    let size = [3, 3];
    let mut tracers = Tracers::new(size);
    let mut session = Session::new();
    session.objects[0].cells.clear();
    voxel(&mut session, (5, 1, 5), 1);
    voxel(&mut session, (5, 0, 5), 2);
    session.palette[1] = [220, 40, 40, 255];
    session.palette[2] = [40, 80, 220, 255];
    // The guides stop at rough glass.
    session.materials[2] = Material {
        ty: MaterialType::Glass,
        roughness: 0.5,
        ..Material::default()
    };
    session.max_samples = 1;
    session.orthographic = true;
    (session.yaw, session.pitch) = (-std::f32::consts::FRAC_PI_2, 0.0);
    session.distance = 1.0;
    session.target = Vec3::new(5.5, 1.0, 5.5);
    let glass = linear_rgb(session.palette[2]);
    for aperture in [0.0, 1.0e-6] {
        session.aperture = aperture;
        for (tracer, _, [albedo, normal]) in tracers.frames(&session, size) {
            let seen = (0..3).all(|i| (albedo[4][i] - glass[i]).abs() < 0.01);
            assert!(
                seen && normal[4] == [0.0, -1.0, 0.0],
                "{tracer}, aperture {aperture}: {:?}, {:?}",
                albedo[4],
                normal[4]
            );
        }
    }
}

/// The near end of a scene is in the picture however long the scene is: these
/// two cells are 10,000 apart along the view.
#[test]
fn an_orthographic_view_along_a_very_long_scene_shows_its_near_end() {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    voxel(&mut session, (0, -5000, 0), 1);
    voxel(&mut session, (0, 5000, 0), 2);
    session.palette[1] = [250, 10, 20, 255];
    session.palette[2] = [30, 40, 250, 255];
    session.orthographic = true;
    session.yaw = -std::f32::consts::FRAC_PI_2;
    session.pitch = 0.0;
    session.distance = 1.0;
    session.target = Vec3::new(0.5, 0.0, 0.5);
    let flat = render_flat(&session, 3, 3, [0; 4]);
    assert_eq!(flat[16..20], [250, 10, 20, 255]);
    let image = render_still(&session, 3, 3, 1, 1);
    assert_eq!(image.albedo()[4], linear_rgb([250, 10, 20, 255]));
}

/// A ray goes on to the far side of a scene, however many empty cells it has
/// to cross on its way there.
#[test]
fn rays_reach_the_far_side_of_a_large_scene() {
    let size = [33, 33];
    let mut tracers = Tracers::new(size);
    let mut session = Session::new();
    session.objects[0].cells.clear();
    for x in -10..=10 {
        for z in -10..=10 {
            voxel(&mut session, (x, 600, z), 1);
        }
    }
    // Beside the middle of the picture: the rays enter the scene here.
    voxel(&mut session, (10, 0, 10), 2);
    session.palette[1] = [250, 10, 20, 255];
    let wall = linear_rgb(session.palette[1]);
    session.max_samples = 1;
    session.yaw = -std::f32::consts::FRAC_PI_2;
    session.pitch = 0.0;
    session.distance = 5.0;
    session.target = Vec3::new(0.5, 0.0, 0.5);
    for orthographic in [false, true] {
        session.orthographic = orthographic;
        for (tracer, _, [albedo, _]) in tracers.frames(&session, size) {
            let seen = albedo[16 * 33 + 16];
            assert!(
                (0..3).all(|i| (seen[i] - wall[i]).abs() < 0.01),
                "{tracer}, orthographic {orthographic}: {seen:?}"
            );
        }
    }
}

/// A ray that skips the empty blocks of a sparse grid meets the same cells as
/// in a packed one, on both sides of the origin.
#[test]
fn a_sparse_grid_is_crossed_as_a_packed_one() {
    let mut session = stair_scene();
    for cell in [(-17, 2, 3), (-16, -1, 0), (15, -33, 7), (31, 40, 16)] {
        voxel(&mut session, cell, 1);
    }
    let packed = build_world(&session);
    let mut sparse = build_world(&session);
    sparse.grid = super::world::sparse_grid(&posed_voxels(&session, None));
    let mut met = std::collections::HashSet::new();
    for (yaw, pitch) in [(-0.7, 0.5), (0.4, 0.1), (2.0, -0.6), (3.9, 1.2)] {
        (session.yaw, session.pitch) = (yaw, pitch);
        for pixel in 0..90 * 90 {
            let (x, y) = (pixel % 90, pixel / 90);
            let (eye, target) = (session.eye(), session.target);
            let (origin, dir) = center_ray(90, 90, x, y, eye, target, false);
            let hit = |world| march(world, origin, dir).map(|hit| (hit.slot, hit.at, hit.normal));
            assert_eq!(hit(&sparse), hit(&packed), "{yaw}, {pitch}, {x}, {y}");
            met.extend(hit(&packed).map(|(slot, ..)| slot));
        }
    }
    assert_eq!(met.len(), 3);
}

/// A neighbour one cell taller casts a half-cell shadow onto a single face.
#[test]
fn sun_shadow_cuts_across_one_voxel_face() {
    let size = [32, 32];
    let mut session = Session::new();
    session.objects[0].cells.clear();
    voxel(&mut session, (0, 0, 0), 1);
    voxel(&mut session, (1, 0, 1), 1);
    session.palette[1] = [180, 180, 180, 255];
    session.stochastic_gi = false;
    session.max_samples = 1;
    session.sun_elevation = 2.0_f32.atan().to_degrees();
    session.sun_azimuth = 0.0;
    session.orthographic = true;
    session.yaw = -std::f32::consts::FRAC_PI_2;
    session.pitch = std::f32::consts::FRAC_PI_2;
    session.distance = ortho_distance_for(32.0, size[1]);
    session.target = Vec3::new(0.5, 0.5, 1.0);
    for (tracer, rgba, _) in Tracers::new(size).frames(&session, size) {
        let red = |x: usize| rgba[(16 * 32 + x) * 4];
        assert!(
            red(8) > 160 && red(24) < 160,
            "{tracer}: {} vs {}",
            red(8),
            red(24)
        );
    }
}

/// Each step casts the same projected shadow. Jitter can change which
/// side of the edge a sample lands on only in the pixel crossing that edge.
#[test]
fn round_sun_angles_shade_equal_steps_alike() {
    // Steps four cells deep and one high, up toward the sun.
    let (steps, wide) = (24, 8);
    let mut session = Session::new();
    session.objects[0].cells.clear();
    for x in 0..steps * 4 {
        for y in 0..wide {
            for z in [x / 4 - 1, x / 4] {
                voxel(&mut session, (x, y, z), 1);
            }
        }
    }
    session.palette[1] = [180, 180, 180, 255];
    session.stochastic_gi = false;
    session.max_samples = 1;
    let scale = 8;
    let size = [steps as u32 * 4 * scale, wide as u32 * scale];
    session.orthographic = true;
    session.yaw = -std::f32::consts::FRAC_PI_2;
    session.pitch = std::f32::consts::FRAC_PI_2;
    session.distance = ortho_distance_for(scale as f32, size[1]);
    session.target = Vec3::new(steps as f32 * 2.0, wide as f32 * 0.5, 0.0);
    let mut tracers = Tracers::new(size);
    for sun in [(30.0, 30.0), (30.0, 45.0), (45.0, 45.0)] {
        (session.sun_elevation, session.sun_azimuth) = sun;
        let mut shadows = Vec::new();
        for (tracer, rgba, _) in tracers.frames(&session, size) {
            let lit: Vec<bool> = rgba.chunks(4).map(|pixel| pixel[0] > 160).collect();
            // Use the middle row so rays cannot escape past the stair sides.
            let row = &lit[(size[1] / 2 * size[0]) as usize..];
            let dir = session.sun_dir();
            let edge = (4.0 - dir.x / dir.z) * scale as f32;
            for i in 0..steps as usize - 1 {
                for x in 0..4 * scale {
                    if (x as f32 + 0.5 - edge).abs() > 0.51 {
                        assert_eq!(
                            row[i * 4 * scale as usize + x as usize],
                            (x as f32) < edge,
                            "{tracer}, sun {sun:?}, step {i}, pixel {x}"
                        );
                    }
                }
            }
            shadows.push(lit);
        }
        assert!(shadows.iter().all(|lit| *lit == shadows[0]), "sun {sun:?}");
    }
}

/// Both tracers pick the same lamps for their samples, by power and uniformly,
/// so a seed gives the same noise on both.
#[test]
fn both_tracers_pick_the_same_lamps() {
    let size = [48, 36];
    let mut tracers = Tracers::new(size);
    let mut session = lamp_room();
    session.max_samples = 4;
    for by_power in [true, false] {
        for candidates in [1, 8] {
            session.power_weighted_nee = by_power;
            session.nee_ris = candidates;
            let frames = tracers.frames(&session, size);
            let cpu = frames[0].1.chunks(4);
            for (tracer, rgba, _) in &frames[1..] {
                let off = cpu
                    .clone()
                    .zip(rgba.chunks(4))
                    .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 2))
                    .count();
                assert!(
                    off * 100 <= cpu.len(),
                    "{tracer}, by power {by_power}, {candidates} candidates: {off} pixels differ"
                );
            }
        }
    }
}

/// Next-event estimation from a diffuse face converges to the light the
/// emissive faces send it, `albedo / π ∫ L cos cos / d² dA`, integrated
/// here on a fine grid over every lit face: uniform picks, power-weighted
/// picks, and resampled picks alike. A scene of many lit faces is no darker
/// than its lamps.
#[test]
fn next_event_estimation_matches_the_light_the_faces_send() {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    voxel(&mut session, (1, 0, 0), 1);
    voxel(&mut session, (0, 0, 3), 4);
    voxel(&mut session, (4, 1, 2), 5);
    voxel(&mut session, (5, 1, 2), 5);
    for (slot, emission) in [(4, 1.0), (5, 0.25)] {
        session.materials[slot] = Material {
            ty: MaterialType::Emissive,
            emission,
            emission_power: 1,
            ..Material::default()
        };
    }
    session.palette[4] = [255, 200, 120, 255];
    session.palette[5] = [120, 255, 160, 255];
    let world = build_world(&session);
    assert!(world.lights.len() > 6);
    let hit = Hit {
        point: Vec3::new(1.5, 0.5, 1.0),
        // Off-centre so using the face centre for a light sample fails.
        at: Vec3::new(1.15, 0.75, 1.0),
        normal: Vec3::Z,
        slot: 1,
    };
    let albedo = [0.8, 0.6, 0.4];
    let steps = 96;
    let mut expected = [0.0f64; 3];
    for light in &world.lights {
        let (a, b) = super::shade::face_axes(light.normal);
        for i in 0..steps {
            for j in 0..steps {
                let u = (i as f32 + 0.5) / steps as f32 - 0.5;
                let v = (j as f32 + 0.5) / steps as f32 - 0.5;
                let point = light.point + a * u + b * v;
                let to = point - hit.at;
                let dist2 = to.length_squared();
                let wi = to / dist2.sqrt();
                let geometry = light.normal.dot(-wi).max(0.0) * hit.normal.dot(wi).max(0.0)
                    / dist2
                    / (steps * steps) as f32;
                for c in 0..3 {
                    expected[c] +=
                        (albedo[c] * light.radiance[c] * geometry) as f64 / std::f64::consts::PI;
                }
            }
        }
    }
    for (power_weighted, ris) in [(false, 1), (true, 1), (true, 4)] {
        let mut shade = Shade::from_session(&session);
        shade.power_weighted_nee = power_weighted;
        shade.nee_ris = ris;
        let samples = 40_000;
        let mut sum = [0.0f64; 3];
        for sample in 0..samples {
            let mut rng = super::sampler::Sampler::new(7, 11, sample, 3);
            let got = super::shade::nee(&world, &shade, &hit, albedo, &mut rng);
            for c in 0..3 {
                sum[c] += got[c] as f64;
            }
        }
        for c in 0..3 {
            let mean = sum[c] / samples as f64;
            assert!(
                (mean - expected[c]).abs() <= 0.03 * expected[c],
                "power {power_weighted} ris {ris} channel {c}: {mean} vs {}",
                expected[c]
            );
        }
    }
}

/// Bloom on a frame with a background: the lamp's glow spreads over the
/// background near it, the background far from it keeps its colour
/// exactly, and the dim model adds no glow. Off, the frame is unchanged.
#[test]
fn bloom_glows_over_the_background_and_leaves_it_elsewhere() {
    let (w, h) = (64u32, 64u32);
    let mut session = Session::new();
    session.render_background = Some(Background::flat([40, 60, 200]));
    let mut linear = vec![[0.0f32; 3]; (w * h) as usize];
    let mut coverage = vec![0.0f32; (w * h) as usize];
    for y in 28..36 {
        for x in 8..16 {
            let i = (y * w + x) as usize;
            linear[i] = [0.4, 0.4, 0.4];
            coverage[i] = 1.0;
        }
    }
    let lamp = (32 * w + 32) as usize;
    linear[lamp] = [40.0, 30.0, 10.0];
    coverage[lamp] = 1.0;
    let plain = finish_rgba(linear.clone(), Some(&coverage), &session, None, w, h);
    let bloom = Bloom::default();
    let glowing = finish_rgba(linear, Some(&coverage), &session, Some(bloom), w, h);
    let px = |rgba: &[u8], x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    assert_eq!(px(&plain, 36, 32), [40, 60, 200]);
    let near = px(&glowing, 36, 32);
    assert!(near[0] > 40 && near[1] > 60, "{near:?}");
    // Far from the lamp: the background as given.
    assert_eq!(px(&glowing, 63, 0), [40, 60, 200]);
    assert_eq!(px(&glowing, 0, 63), [40, 60, 200]);
    // The grey block is under the threshold and adds nothing round itself.
    assert_eq!(px(&glowing, 4, 32), px(&plain, 4, 32));
}

#[test]
fn exporting_png_replaces_only_the_requested_directory_entry() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("image.png");
    let backup = dir.path().join("backup.png");
    std::fs::write(&output, b"previous").unwrap();
    std::fs::hard_link(&output, &backup).unwrap();
    write_rgba_png(&output, 1, 1, &[255; 4]).unwrap();
    assert_eq!(std::fs::read(backup).unwrap(), b"previous");
    assert!(std::fs::read(output).unwrap().starts_with(b"\x89PNG"));
}
