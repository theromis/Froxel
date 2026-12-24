use std::path::Path;

use super::geom::*;
use super::vox::*;
use super::*;

fn chunk(id: &[u8; 4], content: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend_from_slice(&(content.len() as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(content);
    out
}

#[test]
fn loads_one_voxel() {
    let mut size = Vec::new();
    size.extend_from_slice(&1u32.to_le_bytes());
    size.extend_from_slice(&1u32.to_le_bytes());
    size.extend_from_slice(&1u32.to_le_bytes());
    let mut xyzi = Vec::new();
    xyzi.extend_from_slice(&1u32.to_le_bytes());
    xyzi.extend_from_slice(&[0, 0, 0, 36]);
    let children = {
        let mut c = chunk(b"SIZE", &size);
        c.extend(chunk(b"XYZI", &xyzi));
        c
    };
    let mut file = b"VOX ".to_vec();
    file.extend_from_slice(&150u32.to_le_bytes());
    file.extend(b"MAIN");
    file.extend_from_slice(&0u32.to_le_bytes());
    file.extend_from_slice(&(children.len() as u32).to_le_bytes());
    file.extend(children);

    let loaded = load_vox(&file).expect("vox");
    assert_eq!(loaded.objects.len(), 1);
    assert_eq!(loaded.objects[0].cells.get(&(0, 0, 0)), Some(&36));
}

#[test]
fn flood_select_stops_at_a_different_color() {
    let mut cells = HashMap::new();
    cells.insert((0, 0, 0), 4);
    cells.insert((1, 0, 0), 4);
    cells.insert((2, 0, 0), 9);
    let picked = flood_same(&cells, (0, 0, 0), 4);
    assert_eq!(picked.len(), 2);
    assert!(!picked.contains(&(2, 0, 0)));
}

#[test]
fn box_select_keeps_occupied_cells_inside_the_aabb() {
    let mut cells = HashMap::new();
    cells.insert((0, 0, 0), 1);
    cells.insert((1, 0, 0), 1);
    cells.insert((3, 0, 0), 1);
    let picked = cells_in_aabb(&cells, (0, 0, 0), (1, 0, 0));
    assert!(picked.contains(&(0, 0, 0)));
    assert!(picked.contains(&(1, 0, 0)));
    assert!(!picked.contains(&(3, 0, 0)));
}

#[test]
fn rotate_selection_leaves_the_rest_of_the_volume() {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 4);
    session.active_mut().cells.insert((1, 0, 0), 1);
    session.active_mut().cells.insert((2, 0, 0), 5);
    session.picked.insert((1, 0, 0));
    session.picked.insert((2, 0, 0));
    let before = session.voxel_count();
    session.rotate_selection(Axis::Z, true);
    assert_eq!(session.voxel_count(), before);
    assert_eq!(session.active().cells.get(&(0, 0, 0)), Some(&4));
    assert!(!session.picked.contains(&(0, 0, 0)));
    assert_eq!(session.active().cells.get(&(1, -1, 0)), Some(&5));
    assert!(session.picked.contains(&(1, -1, 0)));
}

#[test]
fn rotate_object_spins_around_its_center() {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 1);
    session.active_mut().cells.insert((2, 0, 0), 2);
    session.active_mut().translation = (5, 0, 0);
    session.picked.insert((0, 0, 0));
    session.rotate_object(Axis::Z, false);
    assert_eq!(session.active().translation, (5, 0, 0));
    assert_eq!(session.active().cells.get(&(1, -1, 0)), Some(&1));
    assert_eq!(session.active().cells.get(&(1, 1, 0)), Some(&2));
    assert!(session.picked.is_empty());
    session.undo();
    assert_eq!(session.active().cells.get(&(0, 0, 0)), Some(&1));
    assert_eq!(session.active().cells.get(&(2, 0, 0)), Some(&2));
    assert_eq!(session.active().translation, (5, 0, 0));
}

#[test]
fn flip_object_mirrors_across_the_span_center() {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 1);
    session.active_mut().cells.insert((1, 0, 0), 2);
    session.active_mut().translation = (4, 1, 0);
    session.flip_object(Axis::X);
    assert_eq!(session.active().translation, (4, 1, 0));
    assert_eq!(session.active().cells.get(&(2, 0, 0)), Some(&1));
    assert_eq!(session.active().cells.get(&(1, 0, 0)), Some(&2));
    session.undo();
    assert_eq!(session.active().cells.get(&(0, 0, 0)), Some(&1));
    assert_eq!(session.active().cells.get(&(1, 0, 0)), Some(&2));
}

#[test]
fn object_band_selects_the_hits_and_a_click_keeps_one() {
    let mut session = Session::new();
    session.objects.push(Volume {
        name: "B".into(),
        cells: HashMap::from([((0, 0, 0), 2)]).into(),
        translation: (4, 0, 0),
        box_min: (0, 0, 0),
        dims: (0, 0, 0),
        rot: ROT_IDENTITY,
        pivot: (0, 0, 0),
        model_dims: (0, 0, 0),
        hidden: false,
        file: None,
        bone: None,
        script: Default::default(),
        strands: Vec::new(),
        skin: None,
        modifiers: None,
        link: None,
        parent: None,
    });
    session.finish_object_band(
        &ObjectBand {
            click: false,
            hits: vec![0, 1],
        },
        false,
    );
    assert_eq!(session.object_selection, vec![0, 1]);
    assert_eq!(session.selected, 0);
    session.finish_object_band(
        &ObjectBand {
            click: true,
            hits: Vec::new(),
        },
        false,
    );
    assert_eq!(session.object_selection, vec![0]);
}

#[test]
fn object_drag_moves_every_chosen_object() {
    let mut session = Session::new();
    session.editor_mode = EditorMode::Object;
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 1);
    session.objects.push(Volume {
        name: "B".into(),
        cells: HashMap::from([((0, 0, 0), 2)]).into(),
        translation: (5, 0, 0),
        box_min: (0, 0, 0),
        dims: (0, 0, 0),
        rot: ROT_IDENTITY,
        pivot: (0, 0, 0),
        model_dims: (0, 0, 0),
        hidden: false,
        file: None,
        bone: None,
        script: Default::default(),
        strands: Vec::new(),
        skin: None,
        modifiers: None,
        link: None,
        parent: None,
    });
    session.object_selection = vec![0, 1];
    let down = (Vec3::new(0.5, 0.5, 5.0), Vec3::new(0.0, 0.0, -1.0));
    let over = (Vec3::new(2.5, 0.5, 5.0), Vec3::new(0.0, 0.0, -1.0));
    point(&mut session, true, true, false, down);
    point(&mut session, false, false, true, over);
    assert_eq!(session.objects[0].translation, (2, 0, 0));
    assert_eq!(session.objects[1].translation, (7, 0, 0));
    assert_eq!(session.object_selection, vec![0, 1]);
    session.undo();
    assert_eq!(session.objects[0].translation, (0, 0, 0));
    assert_eq!(session.objects[1].translation, (5, 0, 0));
}

#[test]
fn rotate_object_turns_the_whole_selection() {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 1);
    session.objects.push(Volume {
        name: "B".into(),
        cells: HashMap::from([((0, 0, 0), 2)]).into(),
        translation: (4, 0, 0),
        box_min: (0, 0, 0),
        dims: (0, 0, 0),
        rot: ROT_IDENTITY,
        pivot: (0, 0, 0),
        model_dims: (0, 0, 0),
        hidden: false,
        file: None,
        bone: None,
        script: Default::default(),
        strands: Vec::new(),
        skin: None,
        modifiers: None,
        link: None,
        parent: None,
    });
    session.object_selection = vec![0, 1];
    session.rotate_object(Axis::Z, false);
    assert_eq!(session.objects[0].translation, (0, 0, 0));
    assert_eq!(session.objects[0].cells.get(&(2, -2, 0)), Some(&1));
    assert_eq!(session.objects[1].translation, (4, 0, 0));
    assert_eq!(session.objects[1].cells.get(&(-2, 2, 0)), Some(&2));
}

#[test]
fn copy_paste_keeps_unselected_neighbors() {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 4);
    session.active_mut().cells.insert((1, 0, 0), 5);
    session.active_mut().cells.insert((2, 0, 0), 6);
    session.picked.insert((0, 0, 0));
    session.picked.insert((2, 0, 0));
    session.copy_picked();
    session.delete_picked();
    assert_eq!(session.active().cells.get(&(1, 0, 0)), Some(&5));
    assert!(!session.active().cells.contains_key(&(0, 0, 0)));
    session.paste_clipboard();
    assert_eq!(session.active().cells.get(&(0, 0, 0)), Some(&4));
    assert_eq!(session.active().cells.get(&(1, 0, 0)), Some(&5));
    assert_eq!(session.active().cells.get(&(2, 0, 0)), Some(&6));
    assert!(session.picked.contains(&(0, 0, 0)));
    assert!(session.picked.contains(&(2, 0, 0)));
    assert!(!session.picked.contains(&(1, 0, 0)));
}

#[test]
fn cut_is_one_undo_step() {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 4);
    session.picked.insert((0, 0, 0));
    session.cut_picked();
    assert!(session.active().cells.is_empty());
    session.undo();
    assert_eq!(session.active().cells.get(&(0, 0, 0)), Some(&4));
    session.paste_clipboard();
    assert_eq!(session.active().cells.get(&(0, 0, 0)), Some(&4));
}

#[test]
fn duplicate_places_the_copy_beside_the_original() {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 1);
    session.active_mut().cells.insert((2, 0, 0), 1);
    session.duplicate_object();
    assert_eq!(session.objects[0].translation, (0, 0, 0));
    assert_eq!(session.objects[1].translation, (4, 0, 0));
    assert_eq!(session.selected, 1);
    assert_eq!(session.objects[1].cells.len(), 2);
}

fn point(session: &mut Session, down: bool, pressed: bool, released: bool, ray: (Vec3, Vec3)) {
    session.pointer(
        crate::state::PointerInput {
            inside: true,
            primary_down: down,
            primary_pressed: pressed,
            primary_released: released,
            secondary_down: false,
            secondary_pressed: false,
            middle_down: false,
            middle_pressed: false,
            space: false,
            delta: glam::Vec2::ZERO,
            scroll: 0.0,
            ray: Some(ray),
        },
        &ToolDrag {
            rays: Vec::new(),
            face_steps: 1,
            marquee: None,
            shift: false,
            object_band: None,
        },
        false,
        false,
    );
}

#[test]
fn alt_click_copies_the_voxel_color_and_does_not_paint() {
    let ray = (Vec3::new(0.5, 0.5, 5.0), Vec3::new(0.0, 0.0, -1.0));
    let mut session = Session::new();
    session.tool = Tool::Brush;
    session.tool_mode = ToolMode::Add;
    session.brush_size = 1;
    session.active_slot = 36;
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 7);
    session.pointer(
        crate::state::PointerInput {
            inside: true,
            primary_down: true,
            primary_pressed: true,
            primary_released: false,
            secondary_down: false,
            secondary_pressed: false,
            middle_down: false,
            middle_pressed: false,
            space: false,
            delta: glam::Vec2::ZERO,
            scroll: 0.0,
            ray: Some(ray),
        },
        &ToolDrag {
            rays: Vec::new(),
            face_steps: 1,
            marquee: None,
            shift: false,
            object_band: None,
        },
        false,
        true,
    );
    assert_eq!(session.active_slot, 7);
    assert_eq!(session.active().cells.len(), 1);
    assert!(!session.sample_armed);

    session.active_slot = 36;
    session.sample_armed = true;
    session.pointer(
        crate::state::PointerInput {
            inside: true,
            primary_down: true,
            primary_pressed: true,
            primary_released: false,
            secondary_down: false,
            secondary_pressed: false,
            middle_down: false,
            middle_pressed: false,
            space: false,
            delta: glam::Vec2::ZERO,
            scroll: 0.0,
            ray: Some(ray),
        },
        &ToolDrag {
            rays: Vec::new(),
            face_steps: 1,
            marquee: None,
            shift: false,
            object_band: None,
        },
        false,
        false,
    );
    assert_eq!(session.active_slot, 7);
    assert!(!session.sample_armed);
    assert_eq!(session.active().cells.len(), 1);
}

#[test]
fn a_held_brush_click_changes_one_layer() {
    // A click lasts several frames. Each one must aim at the model as it was
    // when the stroke began, not at the voxels the stroke just wrote.
    let ray = (Vec3::new(0.5, 0.5, 5.0), Vec3::new(0.0, 0.0, -1.0));
    let mut session = Session::new();
    session.tool = Tool::Brush;
    session.tool_mode = ToolMode::Add;
    session.brush_size = 1;
    session.active_mut().translation = (0, 0, 0);
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 1);
    point(&mut session, true, true, false, ray);
    for _ in 0..5 {
        point(&mut session, true, false, false, ray);
    }
    point(&mut session, false, false, true, ray);
    assert_eq!(session.active().cells.len(), 2);
    assert!(session.active().cells.contains_key(&(0, 0, 1)));
    session.undo();
    assert_eq!(session.active().cells.len(), 1);

    session.tool_mode = ToolMode::Remove;
    for z in 1..3 {
        session.active_mut().cells.insert((0, 0, z), 1);
    }
    point(&mut session, true, true, false, ray);
    for _ in 0..5 {
        point(&mut session, true, false, false, ray);
    }
    point(&mut session, false, false, true, ray);
    assert_eq!(session.active().cells.len(), 2);
    assert!(!session.active().cells.contains_key(&(0, 0, 2)));
}

#[test]
fn a_ray_past_an_empty_object_lands_on_the_ground_in_add_mode_only() {
    let ray = (Vec3::new(2.5, 3.5, 5.0), Vec3::new(0.05, 0.0, -1.0));
    let click = |session: &mut Session| {
        point(session, true, true, false, ray);
        point(session, true, false, false, ray);
        point(session, false, false, true, ray);
    };
    let mut session = Session::new();
    session.tool = Tool::Brush;
    session.brush_size = 1;
    session.active_slot = 5;
    session.active_mut().translation = (0, 0, 0);
    session.active_mut().cells.clear();

    // Paint and Remove find nothing on the ground, and show no hover there.
    for mode in [ToolMode::Paint, ToolMode::Remove] {
        session.tool_mode = mode;
        click(&mut session);
        assert!(session.active().cells.is_empty());
        point(&mut session, false, false, false, ray);
        assert!(session.hover.is_none());
    }
    // Neither do tools that aim at existing cells.
    session.tool_mode = ToolMode::Add;
    session.tool = Tool::FloodSelect;
    point(&mut session, false, false, false, ray);
    assert!(session.hover.is_none());

    session.tool = Tool::Brush;
    point(&mut session, false, false, false, ray);
    assert_eq!(session.hover.map(|hit| hit.cell), Some((2, 3, -1)));
    // A paste does not snap to the ground under the pointer.
    session.clipboard = Some(VoxelClipboard {
        origin: (7, 7, 7),
        cells: Vec::new(),
    });
    assert_eq!(
        session.paste_origin(session.clipboard.as_ref().unwrap()),
        (7, 7, 7)
    );

    click(&mut session);
    assert_eq!(session.active().cells.len(), 1);
    assert_eq!(session.active().cells.get(&(2, 3, 0)), Some(&5));

    // The Box tool places on the ground too.
    session.active_mut().cells.clear();
    session.tool = Tool::Box;
    click(&mut session);
    assert!(session.active().cells.contains_key(&(2, 3, 0)));
}

#[test]
fn the_camera_up_vector_is_continuous_through_both_poles() {
    let basis = |yaw: f32, pitch: f32| {
        let toward_eye = Vec3::new(
            yaw.cos() * pitch.cos(),
            yaw.sin() * pitch.cos(),
            pitch.sin(),
        );
        let forward = -toward_eye;
        let right = forward.cross(camera_up(forward)).normalize();
        (right, right.cross(forward))
    };
    let close = |a: Vec3, b: Vec3| (a - b).length() < 1e-3;
    // Top and bottom views (yaw -90°) as `set_view` sets them: looking down,
    // +X is right and +Y up, as before; looking up, +X stays right and the
    // view keeps the roll an orbit from the front arrives with.
    let top = basis((-90f32).to_radians(), 90f32.to_radians());
    assert!(close(top.0, Vec3::X) && close(top.1, Vec3::Y), "{top:?}");
    let bottom = basis((-90f32).to_radians(), (-90f32).to_radians());
    assert!(
        close(bottom.0, Vec3::X) && close(bottom.1, -Vec3::Y),
        "{bottom:?}"
    );
    // An orbit from pole to pole never rolls the screen by a jump.
    for yaw in [-2.0f32, -1.0, 0.0, 0.7, 2.5] {
        let limit = std::f32::consts::FRAC_PI_2 - 0.0001;
        let mut last = basis(yaw, -limit);
        for step in 1..=2000 {
            let pitch = -limit + 2.0 * limit * step as f32 / 2000.0;
            let (right, up) = basis(yaw, pitch);
            assert!(right.is_finite() && up.is_finite());
            assert!((up.length() - 1.0).abs() < 1e-4);
            assert!(
                right.dot(last.0) > 0.99 && up.dot(last.1) > 0.99,
                "yaw {yaw} pitch {pitch}"
            );
            last = (right, up);
        }
    }
}

#[test]
fn object_drag_slides_the_translation_and_undoes() {
    let mut session = Session::new();
    session.editor_mode = EditorMode::Object;
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 1);
    session.active_mut().translation = (0, 0, 0);
    let down = (Vec3::new(0.5, 0.5, 5.0), Vec3::new(0.0, 0.0, -1.0));
    let over = (Vec3::new(2.5, 0.5, 5.0), Vec3::new(0.0, 0.0, -1.0));
    point(&mut session, true, true, false, down);
    point(&mut session, false, false, true, over);
    assert_eq!(session.active().translation, (2, 0, 0));
    assert_eq!(session.active().cells.get(&(0, 0, 0)), Some(&1));
    session.undo();
    assert_eq!(session.active().translation, (0, 0, 0));
}

#[test]
fn resize_clips_voxels_past_the_new_size() {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 1);
    session.active_mut().cells.insert((2, 0, 0), 2);
    assert_eq!(session.size_xyz(), Some((3, 1, 1)));
    session.resize_active(0, 2);
    assert_eq!(session.active().cells.get(&(0, 0, 0)), Some(&1));
    assert!(session.active().cells.get(&(2, 0, 0)).is_none());
    assert_eq!(session.size_xyz(), Some((2, 1, 1)));
    session.resize_active(0, 8);
    assert_eq!(session.size_xyz(), Some((8, 1, 1)));
    assert_eq!(session.active().cells.get(&(0, 0, 0)), Some(&1));
    session.undo();
    assert_eq!(session.size_xyz(), Some((2, 1, 1)));
    session.undo();
    assert_eq!(session.active().cells.get(&(2, 0, 0)), Some(&2));
    assert_eq!(session.size_xyz(), Some((3, 1, 1)));
}

#[test]
fn grown_size_survives_a_scene_save() {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 4);
    session.resize_active(0, 5);
    let bytes = save_scene(
        &session.objects,
        &session.palette,
        &session.materials,
        &Skeleton::default(),
        &[],
    )
    .unwrap();
    let loaded = load_vox(&bytes).expect("scene");
    assert_eq!(loaded.objects[0].dims, (5, 1, 1));
    assert_eq!(loaded.objects[0].cells.get(&(0, 0, 0)), Some(&4));
    let world = (
        loaded.objects[0].cells.keys().next().copied().unwrap().0 + loaded.objects[0].translation.0,
        0,
        0,
    );
    assert_eq!(world.0, 0);
}

#[test]
fn resize_keeps_a_loaded_rotation() {
    let mut size = Vec::new();
    for dim in [2u32, 2, 2] {
        size.extend_from_slice(&dim.to_le_bytes());
    }
    let mut xyzi = Vec::new();
    xyzi.extend_from_slice(&2u32.to_le_bytes());
    xyzi.extend_from_slice(&[0, 0, 0, 3]);
    xyzi.extend_from_slice(&[0, 0, 1, 7]);
    let mut rot = Vec::new();
    push_i32(&mut rot, 0);
    push_dict(&mut rot, &[]);
    push_i32(&mut rot, 1);
    push_i32(&mut rot, -1);
    push_i32(&mut rot, -1);
    push_i32(&mut rot, 1);
    push_dict(&mut rot, &[("_r", "8")]);
    let mut shape = Vec::new();
    push_i32(&mut shape, 1);
    push_dict(&mut shape, &[]);
    push_i32(&mut shape, 1);
    push_i32(&mut shape, 0);
    push_dict(&mut shape, &[]);
    let mut children = chunk(b"SIZE", &size);
    children.extend(chunk(b"XYZI", &xyzi));
    children.extend(chunk(b"nTRN", &rot));
    children.extend(chunk(b"nSHP", &shape));
    let loaded = load_vox(&wrap_vox(children)).expect("rotated");
    let src = &loaded.objects[0];
    let mut session = Session::new();
    session.objects[0] = Volume {
        name: src.name.clone(),
        cells: src.cells.clone().into(),
        translation: src.translation,
        box_min: src.box_min,
        dims: src.dims,
        rot: src.rot,
        pivot: src.pivot,
        model_dims: src.model_dims,
        hidden: src.hidden,
        file: src.file.clone(),
        bone: src.bone.clone(),
        script: src.script.clone(),
        strands: Vec::new(),
        skin: None,
        modifiers: None,
        link: None,
        parent: None,
    };
    let stay = src
        .cells
        .iter()
        .find(|(_, slot)| **slot == 3)
        .map(|(cell, _)| {
            (
                cell.0 + src.translation.0,
                cell.1 + src.translation.1,
                cell.2 + src.translation.2,
            )
        })
        .unwrap();
    assert_eq!(session.size_xyz(), Some((2, 2, 2)));
    session.resize_active(0, 4);
    assert_eq!(session.size_xyz(), Some((4, 2, 2)));
    assert_eq!(rot_to_byte(session.active().rot), 8);
    let moved = session
        .active()
        .cells
        .iter()
        .find(|(_, slot)| **slot == 3)
        .map(|(cell, _)| {
            (
                cell.0 + session.active().translation.0,
                cell.1 + session.active().translation.1,
                cell.2 + session.active().translation.2,
            )
        })
        .unwrap();
    assert_eq!(moved, stay);
    let bytes = save_scene(
        &session.objects,
        &session.palette,
        &session.materials,
        &Skeleton::default(),
        &[],
    )
    .unwrap();
    let again = load_vox(&bytes).expect("saved");
    assert_eq!(again.objects[0].model_dims, (4, 2, 2));
    assert_eq!(rot_to_byte(again.objects[0].rot), 8);
    session.undo();
    assert_eq!(session.size_xyz(), Some((2, 2, 2)));
    session.resize_active(2, 1);
    assert!(session.active().cells.values().all(|slot| *slot != 7));
    assert_eq!(rot_to_byte(session.active().rot), 8);
    let bytes = save_scene(
        &session.objects,
        &session.palette,
        &session.materials,
        &Skeleton::default(),
        &[],
    )
    .unwrap();
    let shrunk = load_vox(&bytes).expect("shrunk");
    assert_eq!(rot_to_byte(shrunk.objects[0].rot), 8);
    assert_eq!(shrunk.objects[0].model_dims.2, 1);
}

#[test]
fn pick_object_chooses_the_volume_under_the_ray() {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 1);
    session.duplicate_object();
    let origin = Vec3::new(0.5, 0.5, 5.0);
    let dir = Vec3::new(0.0, 0.0, -1.0);
    assert_eq!(session.pick_object(origin, dir).unwrap().0, 0);
    let origin = Vec3::new(2.5, 0.5, 5.0);
    assert_eq!(session.pick_object(origin, dir).unwrap().0, 1);
}

#[test]
fn palette_range_selects_the_rectangle() {
    let mut session = Session::new();
    session.select_palette_range(0, 31, 1, 30, false);
    assert!(session.palette_slots.contains(&1));
    assert!(session.palette_slots.contains(&2));
    assert!(session.palette_slots.contains(&9));
    assert!(session.palette_slots.contains(&10));
    assert_eq!(session.palette_slots.len(), 4);
    assert_eq!(session.active_slot, 10);
}

#[test]
fn paste_color_and_gradient_undo() {
    let mut session = Session::new();
    session.palette[1] = [0, 0, 0, 255];
    session.palette[2] = [0, 0, 0, 255];
    session.palette[3] = [255, 0, 0, 255];
    session.palette_slots.clear();
    session.palette_slots.insert(1);
    session.palette_slots.insert(2);
    session.palette_slots.insert(3);
    session.copy_palette_color(3);
    session.paste_palette_color(1);
    assert_eq!(session.palette[1][0], 255);
    assert_eq!(session.palette[2][0], 255);
    session.undo();
    assert_eq!(session.palette[1][0], 0);
    assert_eq!(session.palette[2][0], 0);
    session.make_palette_gradient(1);
    assert_eq!(session.palette[2][0], 128);
    assert_eq!(session.palette[1][0], 0);
    assert_eq!(session.palette[3][0], 255);
}

#[test]
fn select_voxels_by_color_matches_the_chosen_slots() {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 1);
    session.active_mut().cells.insert((1, 0, 0), 2);
    session.active_mut().cells.insert((2, 0, 0), 1);
    session.palette_slots.clear();
    session.palette_slots.insert(1);
    session.select_voxels_by_color(1);
    assert!(session.picked.contains(&(0, 0, 0)));
    assert!(session.picked.contains(&(2, 0, 0)));
    assert!(!session.picked.contains(&(1, 0, 0)));
    session.palette_slots.clear();
    session.palette_slots.insert(9);
    session.paint_picked_with_color(9);
    assert_eq!(session.active().cells.get(&(0, 0, 0)), Some(&9));
    assert_eq!(session.active().cells.get(&(2, 0, 0)), Some(&9));
    session.undo();
    assert_eq!(session.active().cells.get(&(0, 0, 0)), Some(&1));
    session.picked.insert((0, 0, 0));
    session.picked.insert((2, 0, 0));
    session.palette_slots.clear();
    session.palette_slots.insert(1);
    session.palette_slots.insert(2);
    session.paint_picked_with_random_colors(1);
    let a = session.active().cells[&(0, 0, 0)];
    let b = session.active().cells[&(2, 0, 0)];
    assert!(a == 1 || a == 2);
    assert!(b == 1 || b == 2);
}

#[test]
fn paste_lands_on_the_hovered_face() {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 4);
    session.active_mut().cells.insert((1, 0, 0), 5);
    session.picked.insert((0, 0, 0));
    session.picked.insert((1, 0, 0));
    session.copy_picked();
    session.hover = Some(Hit {
        cell: (5, 0, 0),
        normal: (0, 0, 1),
    });
    session.paste_clipboard();
    assert_eq!(session.active().cells.get(&(5, 0, 1)), Some(&4));
    assert_eq!(session.active().cells.get(&(6, 0, 1)), Some(&5));
    assert_eq!(session.active().cells.get(&(0, 0, 0)), Some(&4));
    assert!(session.picked.contains(&(5, 0, 1)));
    assert!(!session.picked.contains(&(0, 0, 0)));
}

#[test]
fn paste_without_a_hover_uses_the_original_origin() {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((2, 3, 4), 7);
    session.picked.insert((2, 3, 4));
    session.copy_picked();
    session.active_mut().cells.insert((2, 3, 4), 1);
    session.hover = None;
    session.paste_clipboard();
    assert_eq!(session.active().cells.get(&(2, 3, 4)), Some(&7));
}

#[test]
fn move_slides_on_the_clicked_plane_and_undoes() {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 4);
    session.active_mut().cells.insert((3, 0, 0), 9);
    session.picked.insert((0, 0, 0));
    let down = (Vec3::new(0.5, 0.5, 5.0), Vec3::new(0.0, 0.0, -1.0));
    let empty = ToolDrag {
        rays: Vec::new(),
        face_steps: 1,
        marquee: None,
        shift: false,
        object_band: None,
    };
    session.pointer(
        crate::state::PointerInput {
            inside: true,
            primary_down: true,
            primary_pressed: true,
            primary_released: false,
            secondary_down: false,
            secondary_pressed: false,
            middle_down: false,
            middle_pressed: false,
            space: false,
            delta: glam::Vec2::ZERO,
            scroll: 0.0,
            ray: Some(down),
        },
        &empty,
        true,
        false,
    );
    let shifted = (Vec3::new(2.6, 0.4, 5.0), Vec3::new(0.0, 0.0, -1.0));
    session.pointer(
        crate::state::PointerInput {
            inside: true,
            primary_down: true,
            primary_pressed: false,
            primary_released: false,
            secondary_down: false,
            secondary_pressed: false,
            middle_down: false,
            middle_pressed: false,
            space: false,
            delta: glam::Vec2::ZERO,
            scroll: 0.0,
            ray: Some(shifted),
        },
        &empty,
        true,
        false,
    );
    assert_eq!(session.active().cells.get(&(2, 0, 0)), Some(&4));
    assert!(!session.active().cells.contains_key(&(0, 0, 0)));
    assert_eq!(session.active().cells.get(&(3, 0, 0)), Some(&9));
    session.pointer(
        crate::state::PointerInput {
            inside: true,
            primary_down: false,
            primary_pressed: false,
            primary_released: true,
            secondary_down: false,
            secondary_pressed: false,
            middle_down: false,
            middle_pressed: false,
            space: false,
            delta: glam::Vec2::ZERO,
            scroll: 0.0,
            ray: Some(shifted),
        },
        &empty,
        true,
        false,
    );
    session.undo();
    assert_eq!(session.active().cells.get(&(0, 0, 0)), Some(&4));
    assert!(!session.active().cells.contains_key(&(2, 0, 0)));
}

#[test]
fn plane_delta_locks_the_clicked_axis() {
    let delta = plane_delta(2, Vec3::new(0.5, 0.5, 1.0), Vec3::new(2.4, -0.6, 1.0));
    assert_eq!(delta, (2, -1, 0));
}

#[test]
fn paste_overwrites_the_cell_underneath() {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 4);
    session.picked.insert((0, 0, 0));
    session.copy_picked();
    session.active_mut().cells.insert((0, 0, 0), 9);
    session.paste_clipboard();
    assert_eq!(session.active().cells.get(&(0, 0, 0)), Some(&4));
    session.undo();
    assert_eq!(session.active().cells.get(&(0, 0, 0)), Some(&9));
}

#[test]
fn delete_picked_removes_only_the_selection() {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 0), 4);
    session.active_mut().cells.insert((1, 0, 0), 5);
    session.picked.insert((1, 0, 0));
    session.delete_picked();
    assert_eq!(session.active().cells.get(&(0, 0, 0)), Some(&4));
    assert!(!session.active().cells.contains_key(&(1, 0, 0)));
    assert!(session.picked.is_empty());
    session.undo();
    assert_eq!(session.active().cells.get(&(1, 0, 0)), Some(&5));
}

#[test]
fn line_drag_adds_voxels_and_undoes() {
    let mut session = Session::new();
    let before = session.voxel_count();
    session.tool = Tool::Line;
    session.tool_mode = ToolMode::Add;
    session.checkpoint();
    let dir = Vec3::new(0.0, 1.0, -0.35);
    session.preview_tool(Vec3::new(0.5, -30.0, 10.0), dir, &[], 1);
    session.preview_tool(Vec3::new(5.5, -30.0, 10.0), dir, &[], 1);
    assert!(session.voxel_count() > before);
    session.stroke = None;
    session.commit();
    session.undo();
    assert_eq!(session.voxel_count(), before);
}

#[test]
fn brush_undo_restores_the_previous_volume() {
    let mut session = Session::new();
    let before = session.voxel_count();
    session.checkpoint();
    session.stamp(Hit {
        cell: (0, 0, 0),
        normal: (0, 0, 1),
    });
    assert!(session.voxel_count() >= before);
    session.commit();
    session.undo();
    assert_eq!(session.voxel_count(), before);
}

fn at_origin(cells: &HashMap<Cell, u8>) -> HashMap<Cell, u8> {
    if cells.is_empty() {
        return HashMap::new();
    }
    let mut min = *cells.keys().next().unwrap();
    for cell in cells.keys() {
        min.0 = min.0.min(cell.0);
        min.1 = min.1.min(cell.1);
        min.2 = min.2.min(cell.2);
    }
    cells
        .iter()
        .map(|(cell, index)| ((cell.0 - min.0, cell.1 - min.1, cell.2 - min.2), *index))
        .collect()
}

fn sample() -> (HashMap<Cell, u8>, [[u8; 4]; 256], [Material; 256]) {
    let mut cells = HashMap::new();
    cells.insert((5, -2, 3), 36);
    cells.insert((7, -2, 4), 10);
    cells.insert((5, 0, 3), 20);
    let mut palette = default_palette();
    palette[36] = [11, 22, 33, 255];
    palette[10] = [200, 10, 10, 255];
    palette[20] = [0, 180, 40, 255];
    let mut materials = [Material::default(); 256];
    materials[36] = Material {
        ty: MaterialType::Metal,
        roughness: 0.25,
        metallic: 0.5,
        ..Material::default()
    };
    materials[10] = Material {
        ty: MaterialType::Glass,
        roughness: 0.5,
        transparency: 0.25,
        ior: 2.0,
        ..Material::default()
    };
    materials[20] = Material {
        ty: MaterialType::Emissive,
        emission: 0.5,
        emission_power: 3,
        ..Material::default()
    };
    (cells, palette, materials)
}

#[test]
fn save_round_trips_voxels_palette_and_materials() {
    let (cells, palette, materials) = sample();
    let bytes = save_vox(&cells, &palette, &materials).expect("save");
    let again = save_vox(&cells, &palette, &materials).expect("save");
    assert_eq!(bytes, again);
    assert!(bytes.windows(4).any(|w| w == b"MATL"));

    let loaded = load_vox(&bytes).expect("load");
    assert_eq!(at_origin(&loaded.objects[0].cells), at_origin(&cells));
    assert_eq!(loaded.palette.unwrap()[36], [11, 22, 33, 255]);
    assert_eq!(loaded.palette.unwrap()[10], [200, 10, 10, 255]);
    assert_eq!(loaded.materials[36], materials[36]);
    assert_eq!(loaded.materials[10], materials[10]);
    assert_eq!(loaded.materials[20], materials[20]);
    assert_eq!(loaded.materials[1], Material::default());

    let defaults = save_vox(&cells, &default_palette(), &[Material::default(); 256]).unwrap();
    assert!(!defaults.windows(4).any(|w| w == b"MATL"));

    if let Ok(path) = std::env::var("FROXEL_SAMPLE_VOX") {
        std::fs::write(path, &bytes).unwrap();
    }
}

#[test]
fn save_refuses_empty_and_oversized_volumes() {
    let palette = default_palette();
    let materials = [Material::default(); 256];
    let err = save_vox(&HashMap::new(), &palette, &materials).unwrap_err();
    assert!(err.contains("empty"));

    let mut wide = HashMap::new();
    wide.insert((0, 0, 0), 1);
    wide.insert((256, 0, 0), 1);
    let err = save_vox(&wide, &palette, &materials).unwrap_err();
    assert!(err.contains("256"));
}

#[test]
fn undo_survives_a_save() {
    let mut session = Session::new();
    let before = session.voxel_count();
    session.checkpoint();
    session.stamp(Hit {
        cell: (0, 0, 0),
        normal: (0, 0, 1),
    });
    session.commit();
    let path = std::env::temp_dir().join("froxel-undo.vox");
    session.write_vox(&path).unwrap();
    assert!(session.status.starts_with("Saved "));
    session.undo();
    assert_eq!(session.voxel_count(), before);
    let _ = std::fs::remove_file(path);
}

#[test]
fn unsaved_changes_follow_the_last_save() {
    let mut session = Session::new();
    assert!(!session.has_unsaved_changes());
    let hit = Hit {
        cell: (0, 0, 0),
        normal: (0, 0, 1),
    };
    session.checkpoint();
    session.stamp(hit);
    assert!(session.has_unsaved_changes());
    session.undo();
    assert!(!session.has_unsaved_changes());

    session.checkpoint();
    session.stamp(hit);
    let path = std::env::temp_dir().join("froxel-unsaved.vox");
    session.write_vox(&path).unwrap();
    assert!(!session.has_unsaved_changes());
    session.undo();
    assert!(session.has_unsaved_changes());
    session.redo();
    assert!(!session.has_unsaved_changes());

    session
        .pose
        .insert("Preview".into(), crate::rig::BonePose::IDENTITY);
    assert!(!session.has_unsaved_changes());

    session.new_document();
    assert!(!session.has_unsaved_changes());
    session.open_vox(&path).unwrap();
    assert!(!session.has_unsaved_changes());
    let _ = std::fs::remove_file(path);
}

/// A model that an export or a contact sheet only reads was not opened.
#[test]
fn open_recent_has_the_opened_files_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mine.vox");
    let mut session = Session::new();
    session.write_vox(&path).unwrap();
    session.recent.clear();
    session.read_vox(&path, false).unwrap();
    assert!(session.recent.is_empty());
    session.open_vox(&path).unwrap();
    assert_eq!(session.recent, [path]);
}

#[test]
fn the_status_line_shows_the_last_of_many_load_warnings() {
    let mut session = Session::new();
    session.load_warnings = (0..50).map(|n| format!("Warning {n}.")).collect();
    let shown = session.shown_warnings();
    assert!(shown.starts_with("Warning 30. Warning 31. "), "{shown}");
    assert!(shown.ends_with(" Warning 49. 30 more warnings."), "{shown}");
    session.load_warnings.truncate(2);
    assert_eq!(session.shown_warnings(), "Warning 0. Warning 1.");
}

#[test]
fn name_hint_titles_an_unsaved_example_until_it_has_a_path() {
    let path = std::env::temp_dir().join(format!("froxel-hint-{}.vox", std::process::id()));
    let mut session = Session::new();
    session.write_vox(&path).unwrap();

    session.open_vox(&path).unwrap();
    session.path = None;
    session.name_hint = Some("frog".into());
    assert_eq!(session.document_label(), "frog");
    assert_eq!(session.document_name(), "frog");

    session.open_vox(&path).unwrap();
    assert_eq!(session.name_hint, None);
    assert_eq!(
        session.document_name(),
        path.file_name().unwrap().to_string_lossy()
    );
    assert_eq!(session.document_label(), path.display().to_string());

    session.new_document();
    assert_eq!(session.document_label(), "Untitled");
    let _ = std::fs::remove_file(path);
}

fn world_of(object: &LoadedObject, color: u8) -> Cell {
    let (cell, _) = object
        .cells
        .iter()
        .find(|(_, slot)| **slot == color)
        .expect("color");
    (
        cell.0 + object.translation.0,
        cell.1 + object.translation.1,
        cell.2 + object.translation.2,
    )
}

#[test]
fn scene_save_keeps_each_object_in_place() {
    let mut first = HashMap::new();
    first.insert((0, 0, 0), 1);
    let mut second = HashMap::new();
    second.insert((0, 0, 0), 2);
    let objects = vec![
        Volume {
            name: "A".into(),
            cells: first.into(),
            translation: (0, 0, 0),
            box_min: (0, 0, 0),
            dims: (0, 0, 0),
            rot: ROT_IDENTITY,
            pivot: (0, 0, 0),
            model_dims: (0, 0, 0),
            hidden: false,
            file: None,
            bone: None,
            script: Default::default(),
            strands: Vec::new(),
            skin: None,
            modifiers: None,
            link: None,
            parent: None,
        },
        Volume {
            name: "B".into(),
            cells: second.into(),
            translation: (5, 0, 0),
            box_min: (0, 0, 0),
            dims: (0, 0, 0),
            rot: ROT_IDENTITY,
            pivot: (0, 0, 0),
            model_dims: (0, 0, 0),
            hidden: false,
            file: None,
            bone: None,
            script: Default::default(),
            strands: Vec::new(),
            skin: None,
            modifiers: None,
            link: None,
            parent: None,
        },
    ];
    let bytes = save_scene(
        &objects,
        &default_palette(),
        &[Material::default(); 256],
        &Skeleton::default(),
        &[],
    )
    .unwrap();
    let loaded = load_vox(&bytes).expect("scene");
    assert_eq!(loaded.objects.len(), 2);
    assert_eq!(loaded.objects[0].name, "A");
    assert_eq!(loaded.objects[1].name, "B");
    assert_eq!(world_of(&loaded.objects[0], 1), (0, 0, 0));
    assert_eq!(world_of(&loaded.objects[1], 2), (5, 0, 0));
}

fn volume_from(object: &LoadedObject) -> Volume {
    let mut file = object.file.clone();
    if let Some(link) = file.as_mut() {
        link.name = object.name.clone();
    }
    Volume {
        name: object.name.clone(),
        cells: object.cells.clone().into(),
        translation: object.translation,
        box_min: object.box_min,
        dims: object.dims,
        rot: object.rot,
        pivot: object.pivot,
        model_dims: object.model_dims,
        hidden: object.hidden,
        file,
        bone: object.bone.clone(),
        script: object.script.clone(),
        strands: Vec::new(),
        skin: None,
        modifiers: None,
        link: None,
        parent: None,
    }
}

#[test]
fn scene_graph_keeps_hidden_layers_frames_and_groups() {
    let mut size = Vec::new();
    for _ in 0..3 {
        size.extend_from_slice(&1u32.to_le_bytes());
    }
    let mut xyzi_a = Vec::new();
    xyzi_a.extend_from_slice(&1u32.to_le_bytes());
    xyzi_a.extend_from_slice(&[0, 0, 0, 1]);
    let mut xyzi_b = Vec::new();
    xyzi_b.extend_from_slice(&1u32.to_le_bytes());
    xyzi_b.extend_from_slice(&[0, 0, 0, 2]);

    let mut root = Vec::new();
    push_i32(&mut root, 0);
    push_dict(&mut root, &[]);
    push_i32(&mut root, 1);
    push_i32(&mut root, -1);
    push_i32(&mut root, -1);
    push_i32(&mut root, 1);
    push_dict(&mut root, &[]);

    let mut group = Vec::new();
    push_i32(&mut group, 1);
    push_dict(&mut group, &[("_name", "Group")]);
    push_i32(&mut group, 2);
    push_i32(&mut group, 2);
    push_i32(&mut group, 4);

    let mut hidden = Vec::new();
    push_i32(&mut hidden, 2);
    push_dict(&mut hidden, &[("_name", "Hidden"), ("_hidden", "1")]);
    push_i32(&mut hidden, 3);
    push_i32(&mut hidden, -1);
    push_i32(&mut hidden, -1);
    push_i32(&mut hidden, 2);
    push_dict(&mut hidden, &[]);
    push_dict(&mut hidden, &[("_t", "3 0 0"), ("_f", "1")]);

    let mut shown = Vec::new();
    push_i32(&mut shown, 4);
    push_dict(&mut shown, &[("_name", "Shown")]);
    push_i32(&mut shown, 5);
    push_i32(&mut shown, -1);
    push_i32(&mut shown, -1);
    push_i32(&mut shown, 1);
    push_dict(&mut shown, &[("_t", "6 0 0")]);

    let mut shape_a = Vec::new();
    push_i32(&mut shape_a, 3);
    push_dict(&mut shape_a, &[]);
    push_i32(&mut shape_a, 1);
    push_i32(&mut shape_a, 0);
    push_dict(&mut shape_a, &[]);

    let mut shape_b = Vec::new();
    push_i32(&mut shape_b, 5);
    push_dict(&mut shape_b, &[]);
    push_i32(&mut shape_b, 1);
    push_i32(&mut shape_b, 1);
    push_dict(&mut shape_b, &[]);

    let mut layer = Vec::new();
    push_i32(&mut layer, 0);
    push_dict(&mut layer, &[("_name", "Layer")]);
    push_i32(&mut layer, -1);

    let mut children = chunk(b"SIZE", &size);
    children.extend(chunk(b"XYZI", &xyzi_a));
    children.extend(chunk(b"SIZE", &size));
    children.extend(chunk(b"XYZI", &xyzi_b));
    children.extend(chunk(b"nTRN", &root));
    children.extend(chunk(b"nGRP", &group));
    children.extend(chunk(b"nTRN", &hidden));
    children.extend(chunk(b"nSHP", &shape_a));
    children.extend(chunk(b"nTRN", &shown));
    children.extend(chunk(b"nSHP", &shape_b));
    children.extend(chunk(b"LAYR", &layer));

    let loaded = load_vox(&wrap_vox(children)).expect("graph");
    assert_eq!(loaded.objects.len(), 2);
    assert!(loaded.objects[0].hidden);
    assert!(!loaded.objects[1].hidden);
    assert_eq!(loaded.objects[0].name, "Hidden");
    assert_eq!(loaded.objects[1].name, "Shown");

    let volumes: Vec<Volume> = loaded.objects.iter().map(volume_from).collect();
    let bytes = save_document(
        &volumes,
        &default_palette(),
        &[Material::default(); 256],
        loaded.graph.as_ref(),
        (&Skeleton::default(), &[]),
        None,
        None,
    )
    .unwrap();
    assert!(bytes.windows(4).any(|window| window == b"LAYR"));
    let again = load_vox(&bytes).expect("resave");
    assert!(again.objects[0].hidden);
    assert!(!again.objects[1].hidden);
    assert_eq!(
        world_of(&again.objects[1], 2).0 - world_of(&again.objects[0], 1).0,
        6
    );
    let graph = again.graph.expect("graph");
    let hidden_node = graph.nodes.iter().find(|node| node.id == 2).unwrap();
    assert_eq!(hidden_node.frames.len(), 2);
    assert_eq!(pair(&hidden_node.frames[1], "_t"), Some("3 0 0"));
    assert_eq!(pair(&hidden_node.frames[1], "_f"), Some("1"));
    assert!(attr_hidden(&hidden_node.attrs));
    let group = graph
        .nodes
        .iter()
        .find(|node| node.kind == VoxKind::Group)
        .unwrap();
    assert_eq!(group.children, vec![2, 4]);
    assert_eq!(pair(&graph.layers[0].attrs, "_name"), Some("Layer"));

    let mut moved = volumes;
    moved[1].translation.0 += 2;
    let bytes = save_document(
        &moved,
        &default_palette(),
        &[Material::default(); 256],
        loaded.graph.as_ref(),
        (&Skeleton::default(), &[]),
        None,
        None,
    )
    .unwrap();
    let shifted = load_vox(&bytes).expect("moved");
    let shown = shifted
        .graph
        .unwrap()
        .nodes
        .into_iter()
        .find(|node| node.id == 4)
        .unwrap();
    assert_eq!(pair(&shown.frames[0], "_t"), Some("8 0 0"));
    assert_eq!(
        world_of(&shifted.objects[1], 2).0 - world_of(&shifted.objects[0], 1).0,
        8
    );
}

#[test]
fn scene_rotation_is_baked_into_the_cells() {
    let mut size = Vec::new();
    for dim in [2u32, 2, 2] {
        size.extend_from_slice(&dim.to_le_bytes());
    }
    let mut xyzi = Vec::new();
    xyzi.extend_from_slice(&2u32.to_le_bytes());
    xyzi.extend_from_slice(&[0, 0, 0, 3]);
    xyzi.extend_from_slice(&[0, 0, 1, 7]);
    let mut rot = Vec::new();
    push_i32(&mut rot, 0);
    push_dict(&mut rot, &[]);
    push_i32(&mut rot, 1);
    push_i32(&mut rot, -1);
    push_i32(&mut rot, -1);
    push_i32(&mut rot, 1);
    push_dict(&mut rot, &[("_r", "8")]);
    let mut shape = Vec::new();
    push_i32(&mut shape, 1);
    push_dict(&mut shape, &[]);
    push_i32(&mut shape, 1);
    push_i32(&mut shape, 0);
    push_dict(&mut shape, &[]);
    let mut children = chunk(b"SIZE", &size);
    children.extend(chunk(b"XYZI", &xyzi));
    children.extend(chunk(b"nTRN", &rot));
    children.extend(chunk(b"nSHP", &shape));
    let file = wrap_vox(children);
    let loaded = load_vox(&file).expect("rotated");
    let object = &loaded.objects[0];
    let low = object.cells.iter().find(|(_, slot)| **slot == 3).unwrap().0;
    let high = object.cells.iter().find(|(_, slot)| **slot == 7).unwrap().0;
    assert_eq!((high.0 - low.0, high.1 - low.1, high.2 - low.2), (0, 1, 0));
    assert_eq!(rot_to_byte(object.rot), 8);
    let bytes = save_scene(
        &[Volume {
            name: object.name.clone(),
            cells: object.cells.clone().into(),
            translation: object.translation,
            box_min: object.box_min,
            dims: object.dims,
            rot: object.rot,
            pivot: object.pivot,
            model_dims: object.model_dims,
            hidden: object.hidden,
            file: object.file.clone(),
            bone: object.bone.clone(),
            script: object.script.clone(),
            strands: Vec::new(),
            skin: None,
            modifiers: None,
            link: None,
            parent: None,
        }],
        &default_palette(),
        &[Material::default(); 256],
        &Skeleton::default(),
        &[],
    )
    .unwrap();
    let again = load_vox(&bytes).expect("resaved rotation");
    let saved = &again.objects[0];
    assert_eq!(rot_to_byte(saved.rot), 8);
    let low = saved.cells.iter().find(|(_, slot)| **slot == 3).unwrap().0;
    let high = saved.cells.iter().find(|(_, slot)| **slot == 7).unwrap().0;
    assert_eq!((high.0 - low.0, high.1 - low.1, high.2 - low.2), (0, 1, 0));
}

fn world_cells(object: &LoadedObject) -> Vec<(Cell, u8)> {
    let mut cells: Vec<_> = object
        .cells
        .iter()
        .map(|(cell, slot)| {
            (
                (
                    cell.0 + object.translation.0,
                    cell.1 + object.translation.1,
                    cell.2 + object.translation.2,
                ),
                *slot,
            )
        })
        .collect();
    cells.sort_unstable();
    cells
}

fn local_bounds(object: &LoadedObject) -> (Cell, Cell) {
    let mut keys = object.cells.keys().copied();
    let first = keys.next().expect("cells");
    let mut min = first;
    let mut max = first;
    for cell in keys {
        min.0 = min.0.min(cell.0);
        min.1 = min.1.min(cell.1);
        min.2 = min.2.min(cell.2);
        max.0 = max.0.max(cell.0);
        max.1 = max.1.max(cell.1);
        max.2 = max.2.max(cell.2);
    }
    (min, max)
}

#[test]
fn corner_position_round_trips_odd_and_even_sizes() {
    let mut anchor = HashMap::new();
    anchor.insert((0, 0, 0), 1);
    let mut even = HashMap::new();
    even.insert((0, 0, 0), 2);
    even.insert((1, 1, 0), 3);
    let mut odd = HashMap::new();
    odd.insert((0, 0, 0), 4);
    odd.insert((0, 1, 0), 5);
    odd.insert((0, 2, 0), 6);
    let objects = vec![
        bare_volume("anchor", anchor, (0, 0, 0)),
        bare_volume("even", even, (6, 2, 0)),
        bare_volume("odd", odd, (2, 0, 3)),
    ];
    let before: Vec<_> = objects
        .iter()
        .map(|object| {
            (
                object.name.clone(),
                object.translation,
                local_bounds_volume(object),
                world_cells_volume(object),
            )
        })
        .collect();
    let bytes = save_scene(
        &objects,
        &default_palette(),
        &[Material::default(); 256],
        &Skeleton::default(),
        &[],
    )
    .unwrap();
    let loaded = load_vox(&bytes).expect("scene");
    assert_eq!(loaded.objects.len(), 3);
    for (object, (name, translation, bounds, world)) in loaded.objects.iter().zip(before) {
        assert_eq!(object.name, name);
        assert_eq!(object.translation, translation);
        assert_eq!(local_bounds(object), bounds);
        assert_eq!(world_cells(object), world);
    }
}

#[test]
fn rotated_object_round_trips_world_cells() {
    let mut size = Vec::new();
    for dim in [2u32, 2, 2] {
        size.extend_from_slice(&dim.to_le_bytes());
    }
    let mut xyzi = Vec::new();
    xyzi.extend_from_slice(&2u32.to_le_bytes());
    xyzi.extend_from_slice(&[0, 0, 0, 3]);
    xyzi.extend_from_slice(&[0, 0, 1, 7]);
    let mut rot = Vec::new();
    push_i32(&mut rot, 0);
    push_dict(&mut rot, &[("_name", "spun")]);
    push_i32(&mut rot, 1);
    push_i32(&mut rot, -1);
    push_i32(&mut rot, -1);
    push_i32(&mut rot, 1);
    push_dict(&mut rot, &[("_t", "0 0 4"), ("_r", "8")]);
    let mut shape = Vec::new();
    push_i32(&mut shape, 1);
    push_dict(&mut shape, &[]);
    push_i32(&mut shape, 1);
    push_i32(&mut shape, 0);
    push_dict(&mut shape, &[]);
    let mut children = chunk(b"SIZE", &size);
    children.extend(chunk(b"XYZI", &xyzi));
    children.extend(chunk(b"nTRN", &rot));
    children.extend(chunk(b"nSHP", &shape));
    let loaded = load_vox(&wrap_vox(children)).expect("rotated");
    let object = &loaded.objects[0];
    assert_eq!(object.cells.get(&(0, 0, 0)), Some(&3));
    let world = world_cells(object);
    let bytes = save_scene(
        &[volume_from(object)],
        &default_palette(),
        &[Material::default(); 256],
        &Skeleton::default(),
        &[],
    )
    .unwrap();
    let again = load_vox(&bytes).expect("resaved");
    assert_eq!(world_cells(&again.objects[0]), world);
    assert_eq!(rot_to_byte(again.objects[0].rot), 8);
}

#[test]
fn magicavoxel_fixture_keeps_world_cells() {
    let bytes = include_bytes!("fixtures/magicavoxel.vox");
    let loaded = load_vox(bytes).expect("fixture");
    assert_eq!(loaded.objects.len(), 3);
    let mut by_name = HashMap::new();
    for object in &loaded.objects {
        by_name.insert(object.name.as_str(), object);
    }
    let even = by_name["even"];
    let odd = by_name["odd"];
    let spun = by_name["spun"];
    assert_eq!(world_cells(even), vec![((0, -1, 0), 1), ((1, 0, 1), 2)]);
    assert_eq!(
        world_cells(odd),
        vec![((7, 0, 1), 3), ((7, 1, 1), 4), ((7, 2, 1), 5)]
    );
    assert_eq!(world_cells(spun), vec![((-4, -1, 2), 8), ((-4, 0, 2), 9)]);
    assert_eq!(even.cells.get(&(0, 0, 0)), Some(&1));
    assert_eq!(odd.cells.get(&(0, 0, 0)), Some(&3));
    assert_eq!(odd.translation, (7, 0, 1));
    assert_eq!(local_bounds(odd).0 .1, 0);
    assert_eq!(local_bounds(odd).1 .1, 2);
    assert_eq!(spun.cells.get(&(0, 0, 0)), Some(&8));
}

fn bare_volume(name: &str, cells: HashMap<Cell, u8>, translation: Cell) -> Volume {
    Volume {
        name: name.into(),
        cells: cells.into(),
        translation,
        box_min: (0, 0, 0),
        dims: (0, 0, 0),
        rot: ROT_IDENTITY,
        pivot: (0, 0, 0),
        model_dims: (0, 0, 0),
        hidden: false,
        file: None,
        bone: None,
        script: Default::default(),
        strands: Vec::new(),
        skin: None,
        modifiers: None,
        link: None,
        parent: None,
    }
}

fn local_bounds_volume(object: &Volume) -> (Cell, Cell) {
    let mut keys = object.cells.keys().copied();
    let first = keys.next().expect("cells");
    let mut min = first;
    let mut max = first;
    for cell in keys {
        min.0 = min.0.min(cell.0);
        min.1 = min.1.min(cell.1);
        min.2 = min.2.min(cell.2);
        max.0 = max.0.max(cell.0);
        max.1 = max.1.max(cell.1);
        max.2 = max.2.max(cell.2);
    }
    (min, max)
}

fn world_cells_volume(object: &Volume) -> Vec<(Cell, u8)> {
    let mut cells: Vec<_> = object
        .cells
        .iter()
        .map(|(cell, slot)| {
            (
                (
                    cell.0 + object.translation.0,
                    cell.1 + object.translation.1,
                    cell.2 + object.translation.2,
                ),
                *slot,
            )
        })
        .collect();
    cells.sort_unstable();
    cells
}

/// After `Froxel voxrt --output` resaves a sample, the geometry,
/// palette, and materials must still match. Skipped unless
/// `FROXEL_RESAVE_VOX` points at that file.
#[test]
fn froxel_resave_keeps_the_sample() {
    let Ok(path) = std::env::var("FROXEL_RESAVE_VOX") else {
        return;
    };
    let (cells, palette, materials) = sample();
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let loaded = load_vox(&bytes).expect("resave");
    assert_eq!(at_origin(&loaded.objects[0].cells), at_origin(&cells));
    let loaded_palette = loaded.palette.expect("rgba");
    assert_eq!(loaded_palette[36], palette[36]);
    assert_eq!(loaded_palette[10], palette[10]);
    assert_eq!(loaded_palette[20], palette[20]);
    assert_eq!(loaded.materials[36], materials[36]);
    assert_eq!(loaded.materials[10], materials[10]);
    assert_eq!(loaded.materials[20], materials[20]);
}

#[test]
fn face_click_on_an_empty_wall_paints_empty_cells() {
    let mut session = Session::new();
    session.objects[0].cells.clear();
    for x in 0..4 {
        for y in 0..4 {
            session.objects[0].cells.insert((x, y, 0), 1);
        }
    }
    session.objects[0].cells.insert((0, 0, 4), 2);
    session.tool = Tool::Face;
    session.tool_mode = ToolMode::Add;
    session.active_slot = 9;
    session.editor_mode = EditorMode::Model;
    session.render_mode = RenderMode::Edit;
    let ray = (Vec3::new(1.5, -5.0, 2.5), Vec3::new(0.0, 1.0, 0.0));
    session.click_viewport(ray);
    assert_eq!(session.active().cells.get(&(1, 3, 2)), Some(&9));
    assert_eq!(session.active().cells.get(&(1, 0, 0)), Some(&1));
    assert_eq!(session.active().cells.get(&(0, 0, 4)), Some(&2));
}

#[test]
fn recent_paths_keep_the_newest_ten() {
    let mut list = Vec::new();
    for i in 0..12 {
        remember(&mut list, Path::new(&format!("/tmp/m{i}.vox")));
    }
    assert_eq!(list.len(), 10);
    assert_eq!(list[0], PathBuf::from("/tmp/m11.vox"));
    remember(&mut list, Path::new("/tmp/m5.vox"));
    assert_eq!(list[0], PathBuf::from("/tmp/m5.vox"));
    assert_eq!(
        list.iter().filter(|path| path.ends_with("m5.vox")).count(),
        1
    );
}

#[test]
fn ui_click_selects_the_registered_tool() {
    let mut session = Session::new();
    session.note_ui(
        "viewport",
        "Viewport",
        egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 100.0)),
        UiAction::Viewport,
    );
    session.note_ui(
        "tool.line",
        "Line",
        egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(20.0, 20.0)),
        UiAction::Tool(Tool::Line),
    );
    let hit = session.ui_target(5.0, 5.0).unwrap();
    assert_eq!(hit.id, "tool.line");
    session.activate_ui(&hit, None).unwrap();
    assert!(session.tool == Tool::Line);
    let described = session.describe_ui();
    assert_eq!(described["tool"], "Line");
    assert_eq!(described["regions"][1]["id"], "tool.line");
}

#[test]
fn palette_click_selects_the_slot_and_a_slider_uses_the_track() {
    let mut session = Session::new();
    session.note_ui(
        "palette.4",
        "4",
        egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(14.0, 14.0)),
        UiAction::Palette(4),
    );
    let hit = session.ui_target(2.0, 2.0).unwrap();
    session.activate_ui(&hit, None).unwrap();
    assert_eq!(session.active_slot, 4);
    session.note_ui(
        "slider.brush-size",
        "Size",
        egui::Rect::from_min_size(egui::pos2(0.0, 20.0), egui::vec2(100.0, 12.0)),
        UiAction::Slider(SliderSpec {
            target: SliderTarget::BrushSize,
            min: 1.0,
            max: 63.0,
        }),
    );
    let hit = session.ui_target(99.0, 22.0).unwrap();
    session.activate_ui(&hit, Some((99.0, 22.0))).unwrap();
    assert_eq!(session.brush_size, 62);
}

#[test]
fn ui_click_flips_a_schema_toggle_and_picks_a_choice() {
    let mut session = Session::new();
    let rect = |y: f32| egui::Rect::from_min_size(egui::pos2(0.0, y), egui::vec2(40.0, 14.0));
    session.note_ui(
        "op.fill_tube.caps",
        "Flat ends",
        rect(0.0),
        UiAction::OpToggle("fill_tube", "caps"),
    );
    session.note_ui(
        "op.fill_tube.pattern.stripes",
        "Stripes",
        rect(20.0),
        UiAction::OpChoice("fill_tube", "pattern", Some("stripes")),
    );
    session.note_ui(
        "op.fill_tube.pattern.none",
        "Solid",
        rect(40.0),
        UiAction::OpChoice("fill_tube", "pattern", None),
    );
    let click = |session: &mut Session, y: f32| {
        let hit = session.ui_target(2.0, y).unwrap();
        session.activate_ui(&hit, None).unwrap();
    };
    click(&mut session, 2.0);
    assert_eq!(
        session.op_arg("fill_tube", "caps"),
        serde_json::json!("flat")
    );
    click(&mut session, 2.0);
    assert!(
        session.op_arg("fill_tube", "caps").is_null(),
        "off leaves it out"
    );
    // curve starts smooth in the Tube panel; a click turns it off.
    session.flip_op_arg("fill_tube", "curve");
    assert!(session.op_arg("fill_tube", "curve").is_null());
    click(&mut session, 22.0);
    assert_eq!(
        session.op_arg("fill_tube", "pattern"),
        serde_json::json!("stripes")
    );
    click(&mut session, 42.0);
    assert!(session.op_arg("fill_tube", "pattern").is_null());
}

#[test]
fn motion_round_trips_in_matl_and_a_still_file_is_unchanged() {
    let (cells, palette, mut materials) = sample();
    let still = save_vox(&cells, &palette, &materials).expect("save");
    assert!(
        !still.windows(7).any(|window| window == b"_motion"),
        "a still material writes no motion keys"
    );
    let loaded = load_vox(&still).expect("load");
    let again = save_vox(&cells, &palette, &loaded.materials).expect("save");
    assert_eq!(still, again);

    materials[36].motion = Motion::Sway;
    materials[36].motion_amount = 1.5;
    materials[10].motion = Motion::Bob;
    materials[10].motion_amount = 2.0;
    let bytes = save_vox(&cells, &palette, &materials).expect("save");
    let loaded = load_vox(&bytes).expect("load");
    assert_eq!(loaded.materials[36].motion, Motion::Sway);
    assert_eq!(loaded.materials[36].motion_amount, 1.5);
    assert_eq!(loaded.materials[10].motion, Motion::Bob);
    assert_eq!(loaded.materials[10].motion_amount, 2.0);
    assert_eq!(loaded.materials[20].motion, Motion::None);
    assert_eq!(loaded.materials[1].motion, Motion::None);
    let saved = save_vox(&cells, &loaded.palette.unwrap(), &loaded.materials).expect("save");
    assert_eq!(bytes, saved);
}

#[test]
fn a_motion_edit_undoes_and_redoes() {
    let mut session = Session::new();
    session.begin_edit();
    session.material_mut().motion = Motion::Sway;
    session.material_mut().motion_amount = 2.0;
    session.end_edit();
    session.undo();
    assert_eq!(session.materials[36].motion, Motion::None);
    assert_eq!(session.materials[36].motion_amount, 1.0);
    session.redo();
    assert_eq!(session.materials[36].motion, Motion::Sway);
    assert_eq!(session.materials[36].motion_amount, 2.0);
}

#[test]
fn color_and_material_edits_are_one_undo_step() {
    let mut session = Session::new();
    session.picked.insert((0, 0, 0));
    let before = session.palette[36];
    session.begin_edit();
    session.set_rgba(36, [9, 8, 7, 255]);
    session.end_edit();
    session.begin_edit();
    session.material_mut().roughness = 0.25;
    session.end_edit();
    session.undo();
    assert_eq!(session.materials[36].roughness, 1.0);
    assert_eq!(session.palette[36], [9, 8, 7, 255]);
    assert!(session.picked.contains(&(0, 0, 0)));
    session.undo();
    assert_eq!(session.palette[36], before);
    assert!(session.picked.contains(&(0, 0, 0)));
}

#[test]
fn rotation_bytes_round_trip() {
    assert!(rotation_codec_errors().is_empty());
}

#[test]
fn every_fixture_survives_voxrt() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut files = 0;
    for entry in std::fs::read_dir(&dir).expect("fixtures") {
        let path = entry.expect("entry").path();
        if path.extension().is_some_and(|ext| ext == "vox") {
            files += 1;
            crate::cli::check_round_trip(&path).unwrap_or_else(|err| panic!("{err}"));
        }
    }
    assert!(files > 0, "tests/fixtures has no .vox files");
}

#[test]
fn bones_scripts_motion_and_hidden_survive_a_save() {
    let mut session = Session::new();
    session.active_mut().name = "Leaf".into();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((1, 2, 3), 4);
    session.active_mut().hidden = true;
    session.active_mut().script.source = "voxel(1, 2, 3, 4);\n".into();
    session.active_mut().script.auto = true;
    session
        .active_mut()
        .script
        .params
        .push(crate::script::ScriptParam {
            name: "n".into(),
            value: crate::script::ParamValue::Int {
                value: 2,
                min: 0,
                max: 4,
            },
        });
    session.materials[4].motion = Motion::Sway;
    session.materials[4].motion_amount = 1.5;
    session
        .add_bone("root", None, [0.0, 0.0, 0.0], None)
        .expect("bone");
    session.bind_object(0, Some("root")).expect("bind");
    let bytes = session.export_bytes().expect("save");
    let mut loaded = Session::new();
    loaded.import_bytes(&bytes).expect("load");
    assert_eq!(loaded.objects[0].name, "Leaf");
    assert!(loaded.objects[0].hidden);
    assert_eq!(
        loaded.objects[0]
            .cells
            .values()
            .copied()
            .collect::<Vec<_>>(),
        vec![4]
    );
    assert_eq!(loaded.objects[0].bone.as_deref(), Some("root"));
    assert_eq!(loaded.objects[0].script.source, "voxel(1, 2, 3, 4);\n");
    assert!(loaded.objects[0].script.auto);
    assert_eq!(loaded.objects[0].script.params.len(), 1);
    assert_eq!(loaded.materials[4].motion, Motion::Sway);
    assert_eq!(loaded.materials[4].motion_amount, 1.5);
    assert_eq!(loaded.skeleton.bones.len(), 1);
    let again = loaded.export_bytes().expect("save again");
    assert_eq!(again, bytes);
    let mut third = Session::new();
    third.import_bytes(&again).expect("reload");
    let diff = loaded.round_trip_differences(&third);
    assert!(diff.is_empty(), "{diff:?}");
}

#[test]
fn bone_pivots_follow_the_objects_when_a_file_is_recentred() {
    // The only object is off the ground, so loading moves the scene down by 5.
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 5), 1);
    session
        .add_bone("joint", None, [0.5, 0.5, 5.5], None)
        .expect("bone");
    session.bind_object(0, Some("joint")).expect("bind");
    let bytes = session.export_bytes().expect("save");
    let mut loaded = Session::new();
    loaded.import_bytes(&bytes).expect("load");
    let object = &loaded.objects[0];
    let cell = *object.cells.keys().next().expect("cell");
    let centre = [
        (cell.0 + object.translation.0) as f32 + 0.5,
        (cell.1 + object.translation.1) as f32 + 0.5,
        (cell.2 + object.translation.2) as f32 + 0.5,
    ];
    assert_eq!(loaded.skeleton.bones[0].pivot, centre);
    let again = loaded.export_bytes().expect("save again");
    let mut third = Session::new();
    third.import_bytes(&again).expect("reload");
    assert_eq!(third.skeleton.bones[0].pivot, centre);
}

#[test]
fn a_reopened_scene_stands_on_its_lowest_voxel() {
    // The first object floats above a second one on the ground; nothing moves on reopen.
    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().cells.insert((0, 0, 20), 1);
    session
        .add_object(Some("foot"), [0, 0, 0], None, true)
        .expect("object");
    session.active_mut().cells.insert((0, 0, 0), 2);
    let bytes = session.export_bytes().expect("save");
    let mut loaded = Session::new();
    loaded.import_bytes(&bytes).expect("load");
    let world = |object: &Volume| {
        let cell = *object.cells.keys().next().expect("cell");
        (
            cell.0 + object.translation.0,
            cell.1 + object.translation.1,
            cell.2 + object.translation.2,
        )
    };
    assert_eq!(world(&loaded.objects[0]), (0, 0, 20));
    assert_eq!(world(&loaded.objects[1]), (0, 0, 0));
}

#[test]
#[ignore = "prints edit timings for a 256³ object; not a pass/fail check"]
fn edit_speed_of_a_256_object() {
    use std::time::Instant;

    let mut cache = crate::gpu::tests::ChunkBenchmark::default();

    let mut session = Session::new();
    session.active_mut().cells.clear();
    session.active_mut().dims = (256, 256, 256);
    session.brush_size = 17;
    session.brush_shape = BrushShape::Square;
    session.brush_3d = true;
    session.tool_mode = ToolMode::Add;
    session.active_slot = 1;

    let started = Instant::now();
    for step in 0..200 {
        session.stamp(Hit {
            cell: (step, 128, 128),
            normal: (0, 0, 1),
        });
    }
    let brush_ms = started.elapsed().as_millis();
    let (brush_mesh_ms, brush_quads) = cache.rebuild(&session);

    let started = Instant::now();
    for cell in crate::tools::cube((0, 0, 0), (127, 127, 127), true) {
        session.write_cell(cell, 1);
    }
    let box_ms = started.elapsed().as_millis();
    let (box_mesh_ms, box_quads) = cache.rebuild(&session);

    let seeds: Vec<Cell> = (0..128)
        .flat_map(|y| (0..128).map(move |x| (x, y, 127)))
        .collect();
    let started = Instant::now();
    for cell in crate::tools::extrude(&seeds, 2, 1, 1, true) {
        session.write_cell(cell, 1);
    }
    let extrude_ms = started.elapsed().as_millis();
    let (extrude_mesh_ms, extrude_quads) = cache.rebuild(&session);

    println!(
        "edit 256³: brush 200×r8 {brush_ms} ms, mesh {brush_mesh_ms} ms ({brush_quads} quads); \
         box 128³ {box_ms} ms, mesh {box_mesh_ms} ms ({box_quads} quads); \
         extrude 128×128 {extrude_ms} ms, mesh {extrude_mesh_ms} ms ({extrude_quads} quads)"
    );
}

#[test]
fn panel_actions_hide_mirror_and_set_export_options() {
    let mut session = Session::new();
    session.replace_empty();
    session.active_mut().cells.insert((1, 0, 0), 5);
    let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(10.0, 10.0));
    let press = |session: &mut Session, action: UiAction| {
        session.ui_regions.clear();
        session.note_ui("test", "Test", rect, action);
        let hit = session.ui_target(1.0, 1.0).unwrap();
        session.activate_ui(&hit, None)
    };
    press(&mut session, UiAction::ObjectHidden(0)).unwrap();
    assert!(session.objects[0].hidden);
    session.undo();
    assert!(!session.objects[0].hidden);

    session.active_mut().name = "arm_l".into();
    press(&mut session, UiAction::Mirror(0)).unwrap();
    assert_eq!(session.objects.len(), 2);
    assert_eq!(session.selected, 1);
    assert_eq!(session.objects[1].name, "arm_r");
    let world: Vec<i32> = session.objects[1]
        .cells
        .keys()
        .map(|cell| cell.0 + session.objects[1].translation.0)
        .collect();
    assert_eq!(world, vec![-2]);
    session.undo();
    assert_eq!(session.objects.len(), 1);

    press(&mut session, UiAction::Export(ExportFlag::Split)).unwrap();
    press(&mut session, UiAction::Export(ExportFlag::Merge)).unwrap();
    assert!(session.export.split_objects);
    assert!(!session.export.merge);
    press(&mut session, UiAction::ShowBones).unwrap();
    assert!(session.show_bones);
    assert!(press(&mut session, UiAction::KeyPose).is_err());
}

#[test]
fn a_panel_drag_is_one_undo_step() {
    let mut session = Session::new();
    session.replace_empty();
    session.active_mut().cells.insert((0, 0, 0), 5);
    let start = session.objects[0].translation;
    session.begin_gesture();
    for x in 1..=3 {
        session.set_object(0, None, Some([x, 0, 0]), None).unwrap();
    }
    session.end_gesture();
    assert_eq!(session.objects[0].translation.0, 3);
    session.undo();
    assert_eq!(session.objects[0].translation, start);
    assert!(!session.can_undo());
}

#[test]
fn key_pose_keys_the_bind_rotation_times_the_pose() {
    let mut session = Session::new();
    session.replace_empty();
    let half = std::f32::consts::FRAC_1_SQRT_2;
    session
        .add_bone("root", None, [0.0, 0.0, 0.0], Some([0.0, 0.0, half, half]))
        .unwrap();
    session
        .add_bone("tip", Some("root"), [0.0, 0.0, 4.0], None)
        .unwrap();
    let turn = crate::rig::BonePose {
        rotation: [half, 0.0, 0.0, half],
        scale: [1.0, 2.0, 1.0],
        offset: [0.0; 3],
    };
    session.set_bone_pose(0, turn).unwrap();
    session.selected_bone = Some(1);
    session.add_drafted_clip().unwrap();
    assert_eq!(session.clips[0].name, "Clip 1");
    session.clip_time = 0.5;
    assert_eq!(session.key_pose().unwrap(), 2);
    let clip = &session.clips[0];
    let root = clip
        .tracks
        .iter()
        .find(|track| track.bone == "root")
        .unwrap();
    let want = (glam::Quat::from_array([0.0, 0.0, half, half])
        * glam::Quat::from_array(turn.rotation))
    .normalize();
    let got = glam::Quat::from_array(root.keys[0].rotation.unwrap());
    assert!(got.dot(want).abs() > 0.9999);
    assert_eq!(root.keys[0].scale, [1.0, 2.0, 1.0]);
    let tip = clip
        .tracks
        .iter()
        .find(|track| track.bone == "tip")
        .unwrap();
    assert_eq!(tip.keys[0].rotation, None);

    // A second key at the same time replaces the first; another time adds one.
    session.key_pose().unwrap();
    session.clip_time = 1.0;
    session.key_pose().unwrap();
    assert_eq!(session.clips[0].tracks[0].keys.len(), 2);
    // Both bones keyed in one press are one undo step.
    session.undo();
    assert!(session.clips[0]
        .tracks
        .iter()
        .all(|track| track.keys.len() == 1));
}

#[test]
fn rounded_box_generator_matches_fill_rounded_box() {
    let gen = crate::tools::Gen {
        kind: GeneratorKind::RoundedBox,
        round_radius: 2.5,
        palette: 3,
        ..Default::default()
    };
    let mut drawn: Vec<Cell> = crate::tools::generate((0, 0, 0), (5, 6, 7), &gen)
        .into_iter()
        .map(|(cell, _)| cell)
        .collect();
    drawn.sort();
    let mut session = Session::new();
    session.replace_empty();
    session.active_mut().cells.clear();
    crate::remote::apply(
        &mut session,
        "voxel.rounded",
        &serde_json::json!({"x0": 0, "y0": 0, "z0": 0, "x1": 5, "y1": 6, "z1": 7, "palette": 3, "radius": 2.5}),
    )
    .unwrap();
    let mut filled: Vec<Cell> = session.active().cells.keys().copied().collect();
    filled.sort();
    assert!(!drawn.is_empty());
    assert!(drawn.len() < 6 * 7 * 8);
    assert_eq!(drawn, filled);
}

#[test]
fn the_export_dialog_names_its_options() {
    let mut session = Session::new();
    assert_eq!(
        session.export_summary(),
        "Export Mesh — glTF binary (.glb): merged faces, palette texture"
    );
    session.export.split_objects = true;
    session.export.vertex_colors = true;
    assert!(session
        .export_summary()
        .ends_with("vertex colors, one mesh per object"));
}

fn tube_floor() -> Session {
    let mut session = Session::new();
    session.replace_empty();
    for x in 0..=20 {
        for y in -3..=3 {
            session.objects[0].cells.insert((x, y, 0), 4);
        }
    }
    session.tool = Tool::Tube;
    session.tool_mode = ToolMode::Add;
    session.active_slot = 7;
    session
}

fn tube_drag(session: &mut Session, from: f32, to: f32) {
    let down = Vec3::new(0.0, 0.0, -1.0);
    let start = (Vec3::new(from + 0.5, 0.5, 20.0), down);
    let end = (Vec3::new(to + 0.5, 0.5, 20.0), down);
    point(session, true, true, false, start);
    point(session, true, false, false, end);
    point(session, false, false, true, end);
}

#[test]
fn tube_drag_fills_a_tapered_tube_as_one_undo_step() {
    let mut session = tube_floor();
    let before = session.active().cells.clone();
    session.tube_start = 3.0;
    session.tube_end = 1.0;
    tube_drag(&mut session, 3.0, 16.0);
    let cells = &session.active().cells;
    assert_eq!(
        cells.get(&(3, 0, 4)),
        Some(&7),
        "start radius 3 above (3, 0, 1)"
    );
    assert_eq!(cells.get(&(16, 0, 1)), Some(&7));
    assert!(!cells.contains_key(&(16, 0, 3)), "end radius 1");
    // Add never overwrites: the floor keeps its colour.
    assert_eq!(cells.get(&(3, 0, 0)), Some(&4));
    session.undo();
    assert_eq!(session.active().cells, before);
}

#[test]
fn tube_chain_runs_one_tube_until_an_edit_breaks_it() {
    let mut session = tube_floor();
    session.tube_chain = true;
    session.tube_start = 1.0;
    session.tube_end = 1.0;
    tube_drag(&mut session, 2.0, 8.0);
    assert_eq!(session.tube_points.len(), 2);
    tube_drag(&mut session, 8.0, 14.0);
    assert_eq!(session.tube_points.len(), 3);
    session.undo();
    tube_drag(&mut session, 8.0, 14.0);
    assert_eq!(session.tube_points.len(), 2, "an undo starts a new tube");
    session.finish_tube();
    assert!(session.tube_points.is_empty());
}

#[test]
fn tube_remove_carves_and_stripes_use_the_second_slot() {
    let mut session = tube_floor();
    session.tool_mode = ToolMode::Remove;
    session.tube_start = 1.0;
    session.tube_end = 1.0;
    tube_drag(&mut session, 4.0, 12.0);
    assert!(!session.active().cells.contains_key(&(8, 0, 0)));
    assert!(session.active().cells.contains_key(&(8, 3, 0)));

    let mut session = tube_floor();
    session.set_op_arg("fill_tube", "pattern", Some(serde_json::json!("stripes")));
    session.tube_second = 9;
    session.write_slider(SliderTarget::TubeSectors, 4.0);
    session.tube_start = 3.0;
    session.tube_end = 3.0;
    tube_drag(&mut session, 4.0, 14.0);
    let used: HashSet<u8> = session.active().cells.values().copied().collect();
    assert!(used.contains(&7) && used.contains(&9), "{used:?}");
}

#[test]
fn tube_panel_options_are_fill_tube_arguments_checked_as_mcp_checks_them() {
    // Flat ends: the tube stops square at the end points, as fill_tube
    // caps flat does.
    let mut session = tube_floor();
    session.set_op_arg("fill_tube", "caps", Some(serde_json::json!("flat")));
    session.tube_start = 2.0;
    session.tube_end = 2.0;
    tube_drag(&mut session, 4.0, 12.0);
    let xs: Vec<i32> = session
        .active()
        .cells
        .iter()
        .filter(|(_, slot)| **slot == 7)
        .map(|((x, _, _), _)| *x)
        .collect();
    assert_eq!(xs.iter().min(), Some(&4), "no half ball before the start");
    assert_eq!(xs.iter().max(), Some(&12), "no half ball past the end");
    // A slider stays in the schema's soft range, whole for an integer.
    session.write_slider(SliderTarget::TubeSectors, 99.6);
    assert_eq!(
        session.op_arg("fill_tube", "sectors"),
        serde_json::json!(32)
    );
    session.write_slider(SliderTarget::TubeAspect, 0.0);
    assert_eq!(
        session.op_arg("fill_tube", "aspect"),
        serde_json::json!(0.05)
    );
    // A left-out option reads its schema default.
    assert_eq!(session.op_arg("fill_tube", "roll"), serde_json::json!(0.0));
    // The options go through the MCP argument check: a key fill_tube does
    // not take is refused, not ignored.
    session.set_op_arg("fill_tube", "colour", Some(serde_json::json!(3)));
    let point = crate::tools::TubePoint {
        at: [0.0, 0.0, 0.0],
        radius: 1.0,
    };
    let err = session.tube_cells(&[point, point]).unwrap_err();
    assert!(err.contains("fill_tube has no argument `colour`"), "{err}");
}

#[test]
fn smooth_panel_fills_a_pit_in_the_object() {
    let mut session = Session::new();
    session.replace_empty();
    for x in 0..8 {
        for y in 0..8 {
            for z in 0..3 {
                session.objects[0].cells.insert((x, y, z), 3);
            }
        }
    }
    session.objects[0].cells.remove(&(4, 4, 2));
    session.smooth_picked();
    assert_eq!(
        session.active().cells.get(&(4, 4, 2)),
        Some(&3),
        "{}",
        session.status
    );
    assert!(session.status.contains("1 filled"), "{}", session.status);
    session.undo();
    assert!(!session.active().cells.contains_key(&(4, 4, 2)));
}

#[test]
fn break_panel_breaks_the_object_and_names_a_bad_slot() {
    let mut session = tube_floor();
    session.break_panel.point = [10.0, 0.0, 0.0];
    session.break_panel.normal = [1.0, 0.0, 0.0];
    session.break_panel.sapwood = "5, x".into();
    let before = session.active().cells.clone();
    session.break_from_panel();
    assert!(session.status.contains("Sapwood"), "{}", session.status);
    assert_eq!(session.active().cells, before);
    session.break_panel.sapwood = "5 6".into();
    session.break_from_panel();
    assert!(
        !session.active().cells.contains_key(&(20, 0, 0)),
        "{}",
        session.status
    );
    assert!(session.active().cells.contains_key(&(2, 0, 0)));
    session.undo();
    assert_eq!(session.active().cells, before);
}

#[test]
fn scatter_panel_drops_pieces_onto_the_object() {
    let mut session = tube_floor();
    session.scatter_panel.palettes = "8".into();
    session.scatter_panel.count = 12;
    let before = session.active().cells.len();
    session.scatter_from_panel();
    assert!(session.active().cells.len() > before, "{}", session.status);
    assert!(session.active().cells.values().any(|slot| *slot == 8));
    session.undo();
    assert_eq!(session.active().cells.len(), before);
}

fn sculpt_floor() -> Session {
    let mut session = Session::new();
    session.replace_empty();
    for x in -4..=24 {
        for y in -6..=6 {
            for z in -3..=0 {
                session.objects[0].cells.insert((x, y, z), 4);
            }
        }
    }
    session.tool = Tool::Sculpt;
    session
}

#[test]
fn a_sculpt_drag_inflates_along_the_path_as_one_undo_step() {
    let mut session = sculpt_floor();
    let before = session.active().cells.clone();
    session.sculpt.radius = 3.0;
    session.sculpt.strength = 1.0;
    let down = Vec3::new(0.0, 0.0, -1.0);
    let at = |x: f32| (Vec3::new(x + 0.5, 0.5, 20.0), down);
    point(&mut session, true, true, false, at(2.0));
    for x in [4.0, 6.0, 8.0, 10.0, 12.0] {
        point(&mut session, true, false, false, at(x));
    }
    point(&mut session, false, false, true, at(12.0));
    let cells = &session.active().cells;
    assert_eq!(cells.get(&(2, 0, 1)), Some(&4), "a ridge rose at the press");
    assert_eq!(cells.get(&(12, 0, 1)), Some(&4), "and along the drag");
    assert!(
        !cells.contains_key(&(20, 0, 1)),
        "past the drag nothing grew"
    );
    session.undo();
    assert_eq!(session.active().cells, before);
}

#[test]
fn a_sculpt_grab_pulls_the_pressed_point_along_the_drag() {
    let mut session = sculpt_floor();
    session.sculpt.op = crate::tools::BrushOp::Grab;
    session.sculpt.radius = 4.0;
    session.sculpt.strength = 1.0;
    // Look along -Y so the view plane is XZ, and drag the floor's front edge up.
    let look = Vec3::new(0.0, 1.0, 0.0);
    point(
        &mut session,
        true,
        true,
        false,
        (Vec3::new(10.5, -20.0, 0.5), look),
    );
    point(
        &mut session,
        true,
        false,
        false,
        (Vec3::new(10.5, -20.0, 3.5), look),
    );
    point(
        &mut session,
        false,
        false,
        true,
        (Vec3::new(10.5, -20.0, 3.5), look),
    );
    let cells = &session.active().cells;
    assert!(cells.contains_key(&(10, -6, 2)), "the edge rose");
    assert!(!cells.contains_key(&(22, -6, 2)), "far cells stay");
}

#[test]
fn the_deform_and_loft_panels_run_the_mcp_tools() {
    let mut session = Session::new();
    session.replace_empty();
    session.organic.loft.points = "0 0 0 4 3\n20 0 2 2 2".into();
    session.organic.loft.smooth = false;
    session.organic.loft.noise = 0.0;
    session.active_slot = 5;
    session.loft_from_panel();
    assert!(session.status.starts_with("Lofted"), "{}", session.status);
    let lofted = session.active().cells.clone();
    assert_eq!(lofted.get(&(0, 4, 0)), Some(&5));
    session.organic.deform.op = 0;
    session.organic.deform.axis = 0;
    session.organic.deform.angle = 45.0;
    session.organic.deform.direction = 4;
    session.deform_from_panel();
    assert!(session.status.starts_with("Deformed"), "{}", session.status);
    let high = |cells: &HashMap<Cell, u8>| cells.keys().map(|c| c.2).max().unwrap();
    assert!(high(&session.active().cells) > high(&lofted) + 4);
    session.undo();
    assert_eq!(session.active().cells, lofted);
    session.organic.loft.points = "0 0".into();
    session.loft_from_panel();
    assert!(session.status.contains("Points"), "{}", session.status);
}

/// A log of slot 3 along x, radius 5, lying on z 0.
fn log_session() -> Session {
    let mut session = Session::new();
    session.replace_empty();
    for x in 0..32 {
        for y in -5i32..=5 {
            for z in -5i32..=5 {
                if y * y + z * z <= 25 {
                    session.objects[0].cells.insert((x, y, z + 5), 3);
                }
            }
        }
    }
    session.active_slot = 3;
    session
}

#[test]
fn bark_panel_cuts_a_flat_plate_and_shows_the_warning() {
    let mut session = Session::new();
    session.replace_empty();
    for x in 0..60 {
        for y in 0..40 {
            session.objects[0].cells.insert((x, y, 0), 3);
        }
    }
    session.active_slot = 3;
    session.stone.bark.palettes = "4 5".into();
    session.bark_from_panel();
    assert!(
        session.status.contains("one cell thick"),
        "{}",
        session.status
    );
    assert_eq!(session.active().cells.len(), 60 * 40, "no hole");
    for x in 0..60 {
        for y in 0..40 {
            session.objects[0].cells.insert((x, y, 1), 3);
        }
    }
    session.bark_from_panel();
    assert!(!session.status.contains("thick"), "{}", session.status);
    assert!(session.active().cells.len() < 60 * 80);
    assert!(session.active().cells.len() >= 60 * 40);
}

#[test]
fn bark_cavity_and_cushion_panels_run_their_mcp_tools() {
    let mut session = log_session();
    let before = session.active().cells.clone();
    session.stone.bark.palettes = "3 4, x".into();
    session.bark_from_panel();
    assert!(session.status.contains("Palettes"), "{}", session.status);
    assert_eq!(session.active().cells, before);
    session.stone.bark.palettes = "3 4 5".into();
    session.stone.bark.dirt = 6;
    session.bark_from_panel();
    assert!(session.status.starts_with("Bark:"), "{}", session.status);
    assert!(session.active().cells.values().any(|slot| *slot == 6));
    assert!(session.active().cells.len() < before.len());

    // Shades without pairs: new slots darker than the bark, one undo step.
    let barked = session.active().cells.clone();
    let palette = session.palette;
    session.cavity_from_panel();
    assert!(session.status.contains("new shades"), "{}", session.status);
    let shaded: Vec<u8> = session
        .active()
        .cells
        .values()
        .copied()
        .filter(|slot| !barked.values().any(|s| s == slot))
        .collect();
    assert!(!shaded.is_empty(), "{}", session.status);
    let made = shaded[0] as usize;
    let sum = |slot: usize| {
        session.palette[slot][..3]
            .iter()
            .map(|c| u32::from(*c))
            .sum::<u32>()
    };
    assert!(
        (3..=6).any(|from| sum(made) < sum(from)),
        "a shade is darker than a slot it came from"
    );
    session.undo();
    assert_eq!(session.active().cells, barked);
    assert_eq!(session.palette, palette, "undo puts the palette back");

    // Pairs name the darker slot.
    session.stone.cavity.pairs = "3 9; 4 9; 5 9".into();
    session.cavity_from_panel();
    assert!(
        session.active().cells.values().any(|slot| *slot == 9),
        "{}",
        session.status
    );

    session.stone.growth.set_cushions(true);
    session.stone.growth.palettes = "7".into();
    session.growth_from_panel();
    assert!(session.status.contains("cushions"), "{}", session.status);
    assert!(session.active().cells.values().any(|slot| *slot == 7));
}

#[test]
fn saved_scene_origin_keeps_an_imported_frame_and_later_moves() {
    // A foreign scene still opens centred and floored, as before. Once edited
    // and saved by Froxel, that chosen editor frame must not be centred again.
    let objects = vec![bare_volume(
        "foreign",
        HashMap::from([((0, 0, 0), 1), ((3, 5, 6), 2)]),
        (40, -25, 12),
    )];
    let foreign = save_scene(
        &objects,
        &default_palette(),
        &[Material::default(); 256],
        &Skeleton::default(),
        &[],
    )
    .unwrap();
    let mut session = Session::new();
    session.import_bytes(&foreign).unwrap();
    assert_ne!(
        world_cells_volume(&session.objects[0]),
        world_cells_volume(&objects[0])
    );
    session.objects[0].translation.0 += 17;
    session.objects[0].translation.2 -= 9;
    let before = world_cells_volume(&session.objects[0]);
    let first = session.export_bytes().unwrap();
    session.import_bytes(&first).unwrap();
    assert_eq!(world_cells_volume(&session.objects[0]), before);
    let second = session.export_bytes().unwrap();
    session.import_bytes(&second).unwrap();
    assert_eq!(world_cells_volume(&session.objects[0]), before);
    assert_eq!(session.export_bytes().unwrap(), second, "save fixpoint");
}

#[test]
fn scene_origin_chunk_rejects_malformed_duplicate_and_overflow() {
    let objects = vec![bare_volume(
        "manual",
        HashMap::from([((4, 3, 2), 1)]),
        (0, 0, 0),
    )];
    let base = save_scene(
        &objects,
        &default_palette(),
        &[Material::default(); 256],
        &Skeleton::default(),
        &[],
    )
    .unwrap();
    let body = |version: u32, shift: [i32; 3]| {
        let mut bytes = version.to_le_bytes().to_vec();
        for axis in shift {
            bytes.extend_from_slice(&axis.to_le_bytes());
        }
        bytes
    };
    let append = |file: &mut Vec<u8>, body: &[u8]| {
        let child = chunk(b"MVOR", body);
        let length = u32::from_le_bytes(file[16..20].try_into().unwrap()) + child.len() as u32;
        file[16..20].copy_from_slice(&length.to_le_bytes());
        file.extend(child);
    };
    for (chunk_body, expected) in [
        (vec![0; 3], "wrong length"),
        (body(2, [0; 3]), "unsupported MVOR version"),
        (body(1, [i32::MAX; 3]), "origin overflow"),
    ] {
        let mut bytes = base.clone();
        append(&mut bytes, &chunk_body);
        assert!(load_vox(&bytes).err().unwrap().contains(expected));
    }
    let mut bytes = base;
    append(&mut bytes, &body(1, [0; 3]));
    append(&mut bytes, &body(1, [0; 3]));
    assert!(load_vox(&bytes).err().unwrap().contains("duplicate MVOR"));
}

#[test]
fn the_sweep_panel_erases_what_it_would_fill() {
    let mut session = Session::new();
    session.replace_empty();
    session.stone.sweep.points = "0 0 0\n8 0 0".into();
    session.stone.sweep.smooth = false;
    session.sweep_from_panel();
    let filled = session.active().cells.len();
    assert!(filled > 0, "{}", session.status);
    session.stone.sweep.points = "2 0 0\n6 0 0".into();
    session.stone.sweep.erase = true;
    // The fields a fill reads do not apply, so a bad one does not stop it.
    session.stone.sweep.mode = 1;
    session.sweep_from_panel();
    assert!(session.status.starts_with("Erased"), "{}", session.status);
    assert!(session.active().cells.len() < filled);
    assert!(!session.active().cells.contains_key(&(4, 0, 0)));
    assert!(session.active().cells.contains_key(&(0, 0, 0)));
}

#[test]
fn the_trim_panel_cuts_and_skins_inside_the_selection() {
    let mut session = Session::new();
    session.replace_empty();
    let _ = crate::remote::apply(
        &mut session,
        "voxel.fill",
        &serde_json::json!({"x0": 0, "y0": 0, "z0": 0, "x1": 20, "y1": 10, "z1": 4, "palette": 1}),
    )
    .unwrap();
    let solid = session.active().cells.len();
    session.stone.trim.outline = "0 0; 20 0; 20 10; 0 10".into();
    session.stone.trim.inset = "2".into();
    session.stone.trim.skin = true;
    session.stone.trim.slot = 3;
    session.trim_from_panel();
    assert!(session.status.starts_with("Trimmed"), "{}", session.status);
    assert!(session.active().cells.len() < solid);
    assert!(!session.active().cells.contains_key(&(1, 5, 2)));
    assert_eq!(session.active().cells.get(&(2, 5, 2)), Some(&3));
    session.stone.trim.inset = "0 1 2".into();
    session.trim_from_panel();
    assert!(session.status.starts_with("Inset"), "{}", session.status);
    // The selection's centre goes in as an outline point.
    session.stone.trim.outline.clear();
    session.picked.insert((4, 6, 2));
    session.trim_point_at_selection();
    assert_eq!(session.stone.trim.outline, "4 6");
}

/// A one-cell-thick strip along +x, bound to a bone at its first cell and
/// posed a quarter turn about z, so it is drawn along +y.
fn posed_strip() -> Session {
    let mut session = Session::new();
    session.active_mut().cells.clear();
    for x in 0..8 {
        session.active_mut().cells.insert((x, 0, 0), 1);
    }
    session
        .add_bone("fin", None, [0.5, 0.5, 0.5], None)
        .expect("bone");
    session.bind_object(0, Some("fin")).expect("bind");
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let mut pose = crate::rig::Pose::new();
    pose.insert(
        "fin".into(),
        crate::rig::BonePose {
            rotation: [0.0, 0.0, half, half],
            scale: [1.0, 1.0, 1.0],
            offset: [0.0; 3],
        },
    );
    session.set_pose(pose).expect("pose");
    session.tool = Tool::Brush;
    session.tool_mode = ToolMode::Paint;
    session.brush_size = 1;
    session.brush_3d = false;
    session.active_slot = 9;
    session.editor_mode = EditorMode::Model;
    session.render_mode = RenderMode::Edit;
    session
}

#[test]
fn a_posed_part_is_painted_where_it_is_drawn() {
    let mut session = posed_strip();
    // Cell (5, 0, 0) is drawn at (0.5, 5.5, 0.5).
    session.click_viewport((Vec3::new(-5.0, 5.5, 0.5), Vec3::new(1.0, 0.0, 0.0)));
    assert_eq!(session.active().cells.get(&(5, 0, 0)), Some(&9));
    let painted = session
        .active()
        .cells
        .values()
        .filter(|slot| **slot == 9)
        .count();
    assert_eq!(painted, 1);
}

#[test]
fn a_posed_part_is_not_hit_at_its_bind_place() {
    let mut session = posed_strip();
    // Before the pose, cell (5, 0, 0) sat at (5.5, 0.5, 0.5).
    session.click_viewport((Vec3::new(5.5, -5.0, 0.5), Vec3::new(0.0, 1.0, 0.0)));
    assert!(session.active().cells.values().all(|slot| *slot == 1));
    let (index, hit) = session
        .pick_object(Vec3::new(-5.0, 5.5, 0.5), Vec3::new(1.0, 0.0, 0.0))
        .expect("hit");
    assert_eq!((index, hit.cell), (0, (5, 0, 0)));
}

#[test]
fn a_rest_turn_is_edited_where_it_is_drawn_and_survives_a_save() {
    let mut session = posed_strip();
    session.pose_to_rest("fin").expect("keep");
    assert!(session.pose.is_empty());
    assert!(session.skeleton.has_rest());
    // The strip still lies along +y with no pose.
    session.click_viewport((Vec3::new(-5.0, 5.5, 0.5), Vec3::new(1.0, 0.0, 0.0)));
    assert_eq!(session.active().cells.get(&(5, 0, 0)), Some(&9));

    let bytes = session.export_bytes().expect("save");
    let mut loaded = Session::new();
    loaded.import_bytes(&bytes).expect("load");
    let rest = loaded.skeleton.bones[0].rest;
    let half = std::f32::consts::FRAC_1_SQRT_2;
    for (got, want) in rest.iter().zip([0.0, 0.0, half, half]) {
        assert!((got - want).abs() < 1e-5, "{rest:?}");
    }
    let object = &loaded.objects[0];
    let (cell, _) = object
        .cells
        .iter()
        .find(|(_, slot)| **slot == 9)
        .expect("painted cell");
    let centre = loaded.object_to_world(0).transform_point3(Vec3::new(
        cell.0 as f32 + 0.5,
        cell.1 as f32 + 0.5,
        cell.2 as f32 + 0.5,
    ));
    let before = session
        .object_to_world(0)
        .transform_point3(Vec3::new(5.5, 0.5, 0.5));
    assert!((centre - before).length() < 1e-4, "{centre} vs {before}");
}

#[test]
fn keep_as_rest_is_one_undo_step() {
    let mut session = posed_strip();
    let before = session.object_to_world(0);
    session.pose_to_rest("fin").expect("keep");
    assert!(session.object_to_world(0).abs_diff_eq(before, 1e-5));
    session.undo();
    assert!(!session.skeleton.has_rest());
    assert!(session.pose.contains_key("fin"));
    assert!(session.object_to_world(0).abs_diff_eq(before, 1e-5));
}

#[test]
fn a_graph_that_shares_groups_is_refused_not_walked_exponentially() {
    // Each group lists the next one twice, so a naive walk visits 2^40
    // nodes. The file is about a kilobyte.
    let mut size = Vec::new();
    for _ in 0..3 {
        size.extend_from_slice(&1u32.to_le_bytes());
    }
    let mut xyzi = Vec::new();
    xyzi.extend_from_slice(&1u32.to_le_bytes());
    xyzi.extend_from_slice(&[0, 0, 0, 1]);
    let mut children = chunk(b"SIZE", &size);
    children.extend(chunk(b"XYZI", &xyzi));
    let depth = 40;
    for level in 0..depth {
        let mut group = Vec::new();
        push_i32(&mut group, level);
        push_dict(&mut group, &[]);
        push_i32(&mut group, 2);
        push_i32(&mut group, level + 1);
        push_i32(&mut group, level + 1);
        children.extend(chunk(b"nGRP", &group));
    }
    let mut shape = Vec::new();
    push_i32(&mut shape, depth);
    push_dict(&mut shape, &[]);
    push_i32(&mut shape, 1);
    push_i32(&mut shape, 0);
    push_dict(&mut shape, &[]);
    children.extend(chunk(b"nSHP", &shape));
    let err = load_vox(&wrap_vox(children)).err().expect("refused");
    assert!(err.contains("node visits"), "{err}");
}

#[test]
fn a_huge_dictionary_count_reserves_only_what_the_bytes_hold() {
    assert_eq!(capacity(u32::MAX as usize, &[0; 80], 8), 10);
    let mut body = Vec::new();
    push_i32(&mut body, 0);
    body.extend_from_slice(&u32::MAX.to_le_bytes());
    assert!(parse_trn(&body).is_none());
}

#[test]
fn a_chunk_from_a_newer_froxel_is_left_out_and_the_voxels_still_open() {
    let mut size = Vec::new();
    for _ in 0..3 {
        size.extend_from_slice(&1u32.to_le_bytes());
    }
    let mut xyzi = Vec::new();
    xyzi.extend_from_slice(&1u32.to_le_bytes());
    xyzi.extend_from_slice(&[0, 0, 0, 7]);
    let mut children = chunk(b"SIZE", &size);
    children.extend(chunk(b"XYZI", &xyzi));
    let mut rig = 99u32.to_le_bytes().to_vec();
    rig.extend_from_slice(b"fields a newer Froxel adds");
    children.extend(chunk(b"MVRG", &rig));
    let loaded = load_vox(&wrap_vox(children)).expect("opens");
    assert_eq!(loaded.objects.len(), 1);
    assert_eq!(loaded.objects[0].cells.len(), 1);
    assert_eq!(loaded.warnings.len(), 1);
    assert!(
        loaded.warnings[0].contains("MVRG version 99"),
        "{:?}",
        loaded.warnings
    );
}

#[test]
fn one_frame_traces_again_once_the_view_holds_still() {
    let mut session = Session::new();
    assert!(session.render_one_frame);
    // Entering Render asks for a frame; it keeps tracing while unchanged.
    assert!(session.render_traces(0.0, false));
    assert!(session.render_traces(1.0, false));
    // An orbit does not restart the frame while it goes on.
    session.yaw += 10.0;
    assert!(!session.render_traces(2.0, true));
    assert!(
        !session.render_traces(3.0, true),
        "a held button is not still"
    );
    session.yaw += 10.0;
    assert!(!session.render_traces(3.1, false));
    assert!(!session.render_traces(3.2, false), "not still long enough");
    assert!(session.render_traces(3.6, false), "held still: a new frame");
    assert!(session.render_traces(5.0, false));
    // Render frame starts one at once.
    session.yaw += 10.0;
    assert!(!session.render_traces(6.0, false));
    session.request_render_frame();
    assert!(session.render_traces(6.0, false));
    // Live render traces whatever the view.
    session.render_one_frame = false;
    session.yaw += 10.0;
    assert!(session.render_traces(7.0, true));
}

/// Every slider a panel draws with op_slider names its argument through
/// SliderTarget::schema_prop, with a registry range, and write_slider keeps
/// a value inside that range.
#[test]
fn schema_drawn_sliders_take_their_range_from_the_registry() {
    use SliderTarget::*;
    let targets = [
        StrandWidth,
        StrandThickness,
        StrandStep,
        StrandPeriod,
        TubeStart,
        TubeEnd,
        TubeAspect,
        TubeRoll,
        TubePeriod,
        TubeSectors,
        SmoothIterations,
        SmoothFillAt,
        SmoothRemoveAt,
        ExportAo,
        ExportBevel,
        ExportAoRadius,
        BakeOcclusion,
        BakeDistance,
        BakeRays,
        BakeSunEnergy,
        BakeAmbientEnergy,
        BakeSunSoftness,
        MaxSamples,
        AdaptiveThreshold,
        AdaptiveMinSamples,
        Aperture,
        FocusDistance,
        MaxBounces,
        SkyIntensity,
        SunIntensity,
        NeeRis,
        DirectClamp,
        IndirectClamp,
        BloomThreshold,
        BloomIntensity,
        BloomRadius,
        HorizonSoftness,
        SunElevation,
        SunAzimuth,
        SunDisc,
        EmaFloor,
        BrushSize,
        FoliageSeed,
        FoliageDensity,
        MaterialRoughness,
        MaterialMetallic,
        MaterialTransparency,
        MaterialIor,
        MaterialEmission,
        MaterialPower,
        MotionAmount,
        RoundRadius,
        TorusTube,
        NoiseScale,
        NoiseThreshold,
        NoiseOctaves,
        NoiseSeed,
        PerlinLo,
        PerlinHi,
        TreeDepth,
        TreeWildness,
        TreeTrunk,
        TreeLeaf,
        TreeSeed,
        HelixTurns,
        HelixRadius,
        HelixTube,
        ConiferTiers,
        ConiferRagged,
        ConiferClump,
        ConiferTrunk,
        ConiferCrown,
        ConiferNeedle,
        ConiferSeed,
        PrismSides,
        GenWall,
    ];
    let names = [
        "StrandWidth",
        "StrandThickness",
        "StrandStep",
        "StrandPeriod",
        "TubeStart",
        "TubeEnd",
        "TubeAspect",
        "TubeRoll",
        "TubePeriod",
        "TubeSectors",
        "SmoothIterations",
        "SmoothFillAt",
        "SmoothRemoveAt",
        "ExportAo",
        "ExportBevel",
        "ExportAoRadius",
        "BakeOcclusion",
        "BakeDistance",
        "BakeRays",
        "BakeSunEnergy",
        "BakeAmbientEnergy",
        "BakeSunSoftness",
        "MaxSamples",
        "AdaptiveThreshold",
        "AdaptiveMinSamples",
        "Aperture",
        "FocusDistance",
        "MaxBounces",
        "SkyIntensity",
        "SunIntensity",
        "NeeRis",
        "DirectClamp",
        "IndirectClamp",
        "BloomThreshold",
        "BloomIntensity",
        "BloomRadius",
        "HorizonSoftness",
        "SunElevation",
        "SunAzimuth",
        "SunDisc",
        "EmaFloor",
        "BrushSize",
        "FoliageSeed",
        "FoliageDensity",
        "MaterialRoughness",
        "MaterialMetallic",
        "MaterialTransparency",
        "MaterialIor",
        "MaterialEmission",
        "MaterialPower",
        "MotionAmount",
        "RoundRadius",
        "TorusTube",
        "NoiseScale",
        "NoiseThreshold",
        "NoiseOctaves",
        "NoiseSeed",
        "PerlinLo",
        "PerlinHi",
        "TreeDepth",
        "TreeWildness",
        "TreeTrunk",
        "TreeLeaf",
        "TreeSeed",
        "HelixTurns",
        "HelixRadius",
        "HelixTube",
        "ConiferTiers",
        "ConiferRagged",
        "ConiferClump",
        "ConiferTrunk",
        "ConiferCrown",
        "ConiferNeedle",
        "ConiferSeed",
        "PrismSides",
        "GenWall",
    ];
    for target in targets {
        let prop = target.prop().unwrap_or_else(|| panic!("{}", target.id()));
        assert!(prop.soft.is_some(), "{} has no range", target.id());
    }
    // Every op_slider target in the panels is one of them.
    for source in [
        include_str!("../src/panels/render.rs"),
        include_str!("../src/panels/tools.rs"),
    ] {
        for (_, rest) in source
            .match_indices("op_slider")
            .map(|(at, _)| ((), &source[at..]))
        {
            let call = &rest[..rest.find(')').unwrap_or(rest.len())];
            if let Some(at) = call.find("SliderTarget::") {
                let name: String = call[at + 14..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect();
                assert!(
                    names.contains(&name.as_str()),
                    "op_slider of {name} has no schema_prop"
                );
            }
        }
    }
    // And every slider the Generator panel lists for a kind.
    let tools = include_str!("../src/panels/tools.rs");
    let body = &tools[tools
        .find("pub(super) fn generator(")
        .expect("the generator panel")..];
    let body = &body[..body.find("\n}\n").unwrap_or(body.len())];
    for (at, _) in body.match_indices("SliderTarget::") {
        let name: String = body[at + 14..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        assert!(
            names.contains(&name.as_str()),
            "the Generator panel's {name} has no schema_prop"
        );
    }
    let mut session = Session::new();
    session.write_slider(MaxSamples, 99_999.0);
    assert_eq!(session.max_samples, 8192);
    session.write_slider(SmoothRemoveAt, -7.0);
    assert_eq!(session.smooth_remove_at, -1);
    session.write_slider(TubeStart, 0.1);
    assert_eq!(session.tube_start, 0.5);
}

#[test]
fn the_generator_panel_runs_the_generate_tool_with_its_old_defaults() {
    use serde_json::json;
    let session = Session::new();
    for kind in GeneratorKind::ALL {
        let mut extra = serde_json::Map::new();
        for (key, value) in ["x0", "y0", "z0", "x1", "y1", "z1"]
            .into_iter()
            .zip([0, 0, 0, 13, 17, 11])
        {
            extra.insert(key.into(), json!(value));
        }
        extra.insert("kind".into(), json!(kind.key()));
        let args = session.op_call("generate", extra).unwrap();
        let mut panel = crate::remote::generate_cells(&args).unwrap();
        let mut old = crate::tools::generate(
            (0, 0, 0),
            (13, 17, 11),
            &crate::tools::Gen {
                kind,
                ..Default::default()
            },
        );
        panel.sort();
        old.sort();
        assert!(!old.is_empty(), "{} fills nothing", kind.key());
        assert_eq!(panel, old, "{} differs from its old defaults", kind.key());
    }
    // A slider writes the tool argument, kept in its registry range.
    let mut session = Session::new();
    session.write_slider(SliderTarget::TreeDepth, 9.0);
    assert_eq!(session.op_arg("generate", "depth"), json!(5));
    session.write_slider(SliderTarget::ConiferSeed, 42.0);
    assert_eq!(session.op_arg("generate", "seed"), json!(42));
    // ui_click on an item of the open kind menu picks it, though the
    // viewport under the menu is noted after it.
    let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(40.0, 14.0));
    session.note_popup_ui(
        "op.generate.kind.torus",
        "Torus",
        rect,
        UiAction::OpChoice("generate", "kind", Some("torus")),
    );
    session.note_ui("viewport", "Viewport", rect, UiAction::Viewport);
    let hit = session.ui_target(2.0, 2.0).unwrap();
    session.activate_ui(&hit, None).unwrap();
    assert_eq!(session.op_arg("generate", "kind"), json!("torus"));
}

#[test]
fn ui_click_finds_a_control_by_its_id() {
    use serde_json::json;
    let mut session = Session::new();
    let rect =
        |x: f32, y: f32| egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(100.0, 20.0));
    session.note_ui(
        "tool.tube",
        "Tube",
        rect(0.0, 0.0),
        UiAction::Tool(Tool::Tube),
    );
    session.note_ui(
        "slider.tree-depth",
        "Depth",
        rect(0.0, 40.0),
        UiAction::Slider(SliderSpec {
            target: SliderTarget::TreeDepth,
            min: 1.0,
            max: 5.0,
        }),
    );
    // An id needs no point: the centre of the control.
    let (region, at) = session
        .ui_click_target(&json!({"id": "tool.tube"}))
        .unwrap()
        .unwrap();
    assert_eq!((region.id.as_str(), at), ("tool.tube", (50.0, 10.0)));
    session.activate_ui(&region, Some(at)).unwrap();
    assert!(session.tool == Tool::Tube);
    // A slider's value is a point that far along its track.
    let (region, at) = session
        .ui_click_target(&json!({"id": "slider.tree-depth", "value": 4}))
        .unwrap()
        .unwrap();
    assert_eq!(at, (75.0, 50.0));
    session.activate_ui(&region, Some(at)).unwrap();
    assert_eq!(session.op_arg("generate", "depth"), json!(4));
    // Mistakes are refused, naming what to do.
    for (params, says) in [
        (json!({"id": "tool.nothing"}), "ui_inspect"),
        (json!({"id": "tool.tube", "value": 3}), "not a slider"),
        (
            json!({"id": "slider.tree-depth", "value": 3, "x": 1, "y": 1}),
            "not both",
        ),
        (json!({"x": 1}), "both x and y"),
        (json!({}), "pass id"),
    ] {
        let Err(error) = session.ui_click_target(&params) else {
            panic!("{params} was taken");
        };
        assert!(error.contains(says), "{params}: {error}");
    }
    // A point still finds the topmost control, and nothing off them.
    assert!(session
        .ui_click_target(&json!({"x": 5, "y": 5}))
        .unwrap()
        .is_some());
    assert!(session
        .ui_click_target(&json!({"x": 500, "y": 500}))
        .unwrap()
        .is_none());
}

#[test]
fn the_fill_polygon_panel_fills_its_outline_and_reads_one_from_the_selection() {
    let mut session = Session::new();
    session.replace_empty();
    session.active_mut().cells.clear();
    session.active_slot = 6;
    session.polygon_from_panel();
    // The default gable: rows of 16 down to 2 cells, 12 deep.
    assert_eq!(session.active().cells.len(), 72 * 12, "{}", session.status);
    assert_eq!(session.active().cells.get(&(0, 5, 0)), Some(&6));
    // Corner cells of a triangle in the xy plane, two deep along z.
    session.organic.polygon.plane = 0;
    session.picked = [(0, 0, 3), (6, 0, 4), (0, 6, 3), (2, 2, 4)]
        .into_iter()
        .collect();
    session.polygon_outline_from_selection();
    let panel = &session.organic.polygon;
    assert_eq!(panel.points, "0 0\n6 0\n0 6");
    assert_eq!((panel.from, panel.to), (3, 4));
}

/// Run one size per process to measure peak RSS independently.
#[test]
#[ignore = "manual performance measurements"]
fn document_benchmark() {
    use std::time::Instant;
    let n: i32 = std::env::var("FROXEL_BENCH_CELLS")
        .unwrap_or_else(|_| "100000".into())
        .parse()
        .unwrap();
    assert!((1..=5_000_000).contains(&n));
    let side = (n as f64).cbrt().ceil() as i32;
    let mut s = Session::new();
    let cells: std::collections::HashMap<Cell, u8> = (0..n)
        .map(|i| ((i % side, i / side % side, i / side / side), 1))
        .collect();
    s.objects[0].cells = cells.into();
    s.mark_clean();
    let start = Instant::now();
    let bytes = s.vox_bytes().unwrap();
    let encode = start.elapsed();
    let start = Instant::now();
    let mut copy = Session::new();
    copy.import_bytes(&bytes).unwrap();
    let decode = start.elapsed();
    assert_eq!(copy.voxel_count(), n as usize);
    drop(copy);
    let start = Instant::now();
    let mesh = crate::mesh::mesh_cells(&s.objects[0].cells, |_| [200; 3], |_| [0.; 2]);
    let mesh_time = start.elapsed();
    std::hint::black_box(mesh);
    let steps = if n > 1_000_000 { 4 } else { 40 };
    let start = Instant::now();
    for i in 0..steps {
        s.checkpoint();
        s.objects[0].cells.insert((0, 0, 0), 2 + (i % 2) as u8);
        s.commit();
    }
    let edit = start.elapsed() / steps;
    let retained = s.undo.len();
    let start = Instant::now();
    for _ in 0..retained {
        s.undo();
    }
    let undo = start.elapsed() / retained as u32;
    let start = Instant::now();
    for _ in 0..retained {
        s.redo();
    }
    let redo = start.elapsed() / retained as u32;
    println!("cells={n} encode={encode:?} decode={decode:?} mesh={mesh_time:?} edit={edit:?} undo={undo:?} redo={redo:?} retained={retained}");
}

/// A removed object's voxels leave the file: its model is not written,
/// and so cannot come back when no other shape is left in the scene.
#[test]
fn a_removed_object_leaves_the_saved_file() {
    use crate::remote::apply;
    use serde_json::json;
    let fill = crate::ops::by_tool("fill_box").unwrap().method;
    let mut doc = Session::new();
    doc.replace_empty();
    apply(
        &mut doc,
        fill,
        &json!({"min": [0, 0, 0], "max": [3, 2, 2], "palette": 2}),
    )
    .unwrap();
    apply(
        &mut doc,
        "object.add",
        &json!({"position": [20, 0, 0], "name": "b"}),
    )
    .unwrap();
    apply(
        &mut doc,
        fill,
        &json!({"min": [0, 0, 0], "max": [1, 1, 1], "palette": 3}),
    )
    .unwrap();
    let mut loaded = Session::new();
    loaded.import_bytes(&doc.vox_bytes().unwrap()).unwrap();
    let models = |bytes: &[u8]| bytes.windows(4).filter(|w| w == b"XYZI").count();
    assert_eq!(models(&loaded.vox_bytes().unwrap()), 2);

    apply(&mut loaded, "object.remove", &json!({"index": 0})).unwrap();
    let bytes = loaded.vox_bytes().unwrap();
    assert_eq!(models(&bytes), 1);
    let mut back = Session::new();
    back.import_bytes(&bytes).unwrap();
    assert_eq!(back.objects.len(), 1);
    assert_eq!(back.objects[0].name, "b");
    assert_eq!(back.objects[0].cells.len(), 8);

    // Left with one new, empty object, the document is empty: the save is
    // refused, not filled with the removed object's voxels.
    apply(
        &mut loaded,
        "object.add",
        &json!({"position": [0, 0, 0], "name": "c"}),
    )
    .unwrap();
    apply(&mut loaded, "object.remove", &json!({"index": 0})).unwrap();
    assert!(loaded.vox_bytes().unwrap_err().contains("empty"));
}

/// Objects added or duplicated after a file was opened keep their place in
/// the document's order when it is saved and reopened.
#[test]
fn saving_keeps_the_order_of_objects_added_after_opening() {
    use crate::remote::apply;
    use serde_json::json;
    let fill = crate::ops::by_tool("fill_box").unwrap().method;
    let mut doc = Session::new();
    doc.replace_empty();
    doc.objects[0].name = "first".into();
    apply(
        &mut doc,
        fill,
        &json!({"min": [0, 0, 0], "max": [2, 2, 2], "palette": 2}),
    )
    .unwrap();
    for (i, name) in ["second", "third"].iter().enumerate() {
        let position = [(i as i32 + 1) * 10, 0, 0];
        apply(
            &mut doc,
            "object.add",
            &json!({"position": position, "name": name}),
        )
        .unwrap();
        apply(
            &mut doc,
            fill,
            &json!({"min": [0, 0, 0], "max": [2, 2, 2], "palette": 3}),
        )
        .unwrap();
    }
    let reopen = |doc: &Session| {
        let mut loaded = Session::new();
        loaded.import_bytes(&doc.vox_bytes().unwrap()).unwrap();
        loaded
    };
    let names = |doc: &Session| {
        doc.objects
            .iter()
            .map(|o| o.name.clone())
            .collect::<Vec<_>>()
    };
    let mut doc = reopen(&doc);
    // A copy of the first goes in after it; a new object at the end; a
    // copy of the copy after the copy.
    doc.selected = 0;
    doc.duplicate_object();
    doc.objects[1].name = "copy".into();
    apply(
        &mut doc,
        "object.add",
        &json!({"position": [50, 0, 0], "name": "last"}),
    )
    .unwrap();
    apply(
        &mut doc,
        fill,
        &json!({"min": [0, 0, 0], "max": [1, 1, 1], "palette": 4}),
    )
    .unwrap();
    doc.selected = 1;
    doc.duplicate_object();
    doc.objects[2].name = "copy 2".into();
    let want = names(&doc);
    assert_eq!(want, ["first", "copy", "copy 2", "second", "third", "last"]);
    let once = reopen(&doc);
    assert_eq!(names(&once), want);
    assert_eq!(names(&reopen(&once)), want);
}

/// `froxel voxrt` reads a model's voxels as a set and reopens the copy
/// under the file's name: a file from another writer, with its voxels in
/// another order and an unnamed object that takes the file's name, passes.
#[test]
fn voxrt_ignores_voxel_order_and_names_the_copy_like_the_file() {
    use crate::remote::apply;
    use serde_json::json;
    let mut doc = Session::new();
    doc.replace_empty();
    let fill = crate::ops::by_tool("fill_box").unwrap().method;
    apply(
        &mut doc,
        fill,
        &json!({"min": [0, 0, 0], "max": [2, 1, 3], "palette": 2}),
    )
    .unwrap();
    apply(
        &mut doc,
        fill,
        &json!({"min": [0, 0, 0], "max": [0, 0, 0], "palette": 5}),
    )
    .unwrap();
    doc.objects[0].name.clear();
    let mut bytes = doc.vox_bytes().unwrap();
    assert!(
        !bytes.windows(5).any(|w| w == b"_name"),
        "the object is unnamed"
    );
    // Reverse the XYZI list, as another writer might order it.
    let at = bytes.windows(4).position(|w| w == b"XYZI").unwrap() + 12;
    let count = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let mut voxels: Vec<[u8; 4]> = bytes[at + 4..at + 4 + 4 * count]
        .chunks(4)
        .map(|v| v.try_into().unwrap())
        .collect();
    voxels.reverse();
    bytes[at + 4..at + 4 + 4 * count].copy_from_slice(&voxels.concat());
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("house.vox");
    std::fs::write(&path, &bytes).unwrap();
    crate::cli::check_round_trip(&path).unwrap_or_else(|err| panic!("{err}"));
}
