// The visionOS tabletop core (`src/tabletop`): pinch editing through the
// editor Session, placement, meshes, files, recovery, and the C ABI as the
// header declares it. Included from `src/tabletop/mod.rs`.

use std::collections::HashMap;
use std::ffi::CString;

use glam::{Mat4, Vec3};

use super::ffi::*;
use super::meshes::Vertex;
use super::placement::*;
use super::*;
use crate::state::Session;

const HEADER: &str =
    include_str!("../visionos/FroxelTabletop/Sources/CFroxelTabletop/include/froxel_tabletop.h");

/// A tabletop placed in front of a head at the room origin looking down
/// −Z, confirmed and tracked.
fn placed() -> Tabletop {
    let mut t = Tabletop::new();
    assert!(t.place_manually(Mat4::IDENTITY));
    assert!(t.confirm());
    assert_eq!(t.stage(), Stage::Placed);
    t
}

/// A room ray that, in cell space, starts at `from` and runs along `dir`.
fn room_ray(t: &Tabletop, from: Vec3, dir: Vec3) -> (Vec3, Vec3) {
    let m = t.room_from_cells();
    (
        m.transform_point3(from),
        m.transform_vector3(dir).normalize(),
    )
}

/// Straight down onto the column of cell `(x, y)`, from high above.
fn down(t: &Tabletop, x: i32, y: i32) -> (Vec3, Vec3) {
    room_ray(
        t,
        Vec3::new(x as f32 + 0.5, y as f32 + 0.5, 20.5),
        Vec3::new(0.0, 0.0, -1.0),
    )
}

fn tap(t: &mut Tabletop, ray: (Vec3, Vec3)) -> Outcome {
    assert_eq!(t.pinch_begin(1, 0.0, ray.0, ray.1, 0.0), Outcome::Armed);
    t.pinch_end(1, 0.03, ray.0, ray.1)
}

fn cells(t: &Tabletop) -> HashMap<(i32, i32, i32), u8> {
    world(&t.session)
}

/// The first object's cells in world cells: a reopened file may rebase its
/// local cells to the model's corner and move its translation to match.
fn world(s: &Session) -> HashMap<(i32, i32, i32), u8> {
    let o = &s.objects[0];
    let t = o.translation;
    o.cells
        .iter()
        .map(|(c, v)| ((c.0 + t.0, c.1 + t.1, c.2 + t.2), *v))
        .collect()
}

#[test]
fn a_new_tabletop_is_one_empty_object_and_unplaced() {
    let t = Tabletop::new();
    assert_eq!(t.session.objects.len(), 1);
    assert_eq!(t.cell_count(), 0);
    assert_eq!(t.history(), (0, 0));
    assert_eq!(t.stage(), Stage::Unplaced);
    assert_eq!(t.placement().cell, 0.02);
}

#[test]
fn nothing_edits_before_the_placement_is_confirmed() {
    let mut t = Tabletop::new();
    let ray = (Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, -1.0, 0.0));
    assert_eq!(t.pinch_begin(1, 0.0, ray.0, ray.1, 0.0), Outcome::Blocked);
    assert_eq!(t.pinch_end(1, 0.1, ray.0, ray.1), Outcome::Ignored);
    assert!(t.place_manually(Mat4::IDENTITY));
    assert_eq!(t.pinch_begin(1, 0.2, ray.0, ray.1, 0.0), Outcome::Blocked);
    assert_eq!(t.cell_count(), 0);
}

#[test]
fn a_tap_on_the_table_adds_one_cell_on_the_floor_as_one_undo_step() {
    let mut t = placed();
    let ray = down(&t, 2, -3);
    let preview = t.preview(ray.0, ray.1).expect("target");
    assert!(preview.ground && preview.inside);
    assert_eq!(preview.write, (2, -3, 0));
    assert_eq!(tap(&mut t, ray), Outcome::Committed);
    assert_eq!(
        cells(&t),
        HashMap::from([((2, -3, 0), t.session.active_slot)])
    );
    assert_eq!(t.history(), (1, 0));
    // The next tap on the same column stacks on the face it hits.
    assert_eq!(tap(&mut t, ray), Outcome::Committed);
    assert!(cells(&t).contains_key(&(2, -3, 1)));
    assert!(t.undo());
    assert_eq!(t.cell_count(), 1);
    assert!(t.undo());
    assert_eq!(t.cell_count(), 0);
    assert!(!t.undo());
    assert!(t.redo());
    assert_eq!(t.cell_count(), 1);
}

#[test]
fn a_stroke_that_jumps_between_events_fills_the_cells_between() {
    // An indirect pinch drag moves its point several cells per event (the
    // simulator's showed about 3.4 cells at 4 cm).
    let mut t = placed();
    let start = down(&t, 0, 0);
    assert_eq!(t.pinch_begin(1, 0.0, start.0, start.1, 0.0), Outcome::Armed);
    let mid = down(&t, 4, 0);
    assert_eq!(t.pinch_move(1, 0.1, mid.0, mid.1), Outcome::Edited);
    let far = down(&t, 9, 3);
    assert_eq!(t.pinch_move(1, 0.2, far.0, far.1), Outcome::Edited);
    assert_eq!(t.pinch_end(1, 0.3, far.0, far.1), Outcome::Committed);
    let got = cells(&t);
    for x in 0..=4 {
        assert!(got.contains_key(&(x, 0, 0)), "gap at ({x}, 0): {got:?}");
    }
    assert!(got.contains_key(&(9, 3, 0)), "{got:?}");
    // From (4, 0) to (9, 3): five steps, one cell each, all on the floor.
    assert_eq!(got.len(), 5 + 5, "{got:?}");
    assert!(
        got.keys().all(|c| c.2 == 0),
        "a stroke never climbs onto itself: {got:?}"
    );
    assert_eq!(t.history(), (1, 0));
}

#[test]
fn a_held_pinch_strokes_a_row_as_one_undo_step() {
    let mut t = placed();
    let start = down(&t, 0, 0);
    assert_eq!(t.pinch_begin(1, 0.0, start.0, start.1, 0.0), Outcome::Armed);
    // Held past the arm delay: the stroke starts where the pinch began.
    assert_eq!(t.pinch_move(1, 0.1, start.0, start.1), Outcome::Edited);
    assert!(t.stroking());
    for x in 1..5 {
        let ray = down(&t, x, 0);
        assert_eq!(
            t.pinch_move(1, 0.1 + x as f64 * 0.02, ray.0, ray.1),
            Outcome::Edited
        );
    }
    let end = down(&t, 5, 0);
    assert_eq!(t.pinch_end(1, 0.3, end.0, end.1), Outcome::Committed);
    let got = cells(&t);
    for x in 0..=5 {
        assert!(got.contains_key(&(x, 0, 0)), "missing {x}");
    }
    assert_eq!(got.len(), 6, "a drag paints one layer: {got:?}");
    assert_eq!(t.history(), (1, 0));
    assert!(t.undo());
    assert_eq!(t.cell_count(), 0);
}

#[test]
fn paint_recolours_and_erase_removes_through_the_same_session() {
    let mut t = placed();
    let ray = down(&t, 1, 1);
    tap(&mut t, ray);
    t.set_mode(Mode::Paint);
    assert!(t.set_slot(7));
    assert_eq!(tap(&mut t, ray), Outcome::Committed);
    assert_eq!(cells(&t)[&(1, 1, 0)], 7);
    t.set_mode(Mode::Erase);
    assert_eq!(tap(&mut t, ray), Outcome::Committed);
    assert_eq!(t.cell_count(), 0);
    assert_eq!(t.history(), (3, 0));
    // Paint and Erase have nothing to aim at on the bare table.
    assert_eq!(t.pinch_begin(1, 1.0, ray.0, ray.1, 0.0), Outcome::Outside);
}

#[test]
fn losing_tracking_mid_stroke_puts_the_cells_back_and_ignores_the_rest() {
    let mut t = placed();
    let base = down(&t, 3, 3);
    tap(&mut t, base);
    let before = cells(&t);
    let a = down(&t, 4, 3);
    assert_eq!(t.pinch_begin(2, 0.0, a.0, a.1, 0.0), Outcome::Armed);
    let b = down(&t, 6, 3);
    assert_eq!(t.pinch_move(2, 0.2, b.0, b.1), Outcome::Edited);
    assert_ne!(cells(&t), before);
    t.set_tracking(false);
    assert_eq!(t.stage(), Stage::Lost);
    assert_eq!(cells(&t), before, "the stroke's cells are restored");
    // The rest of the old pinch writes nothing.
    assert_eq!(t.pinch_move(2, 0.3, b.0, b.1), Outcome::Ignored);
    assert_eq!(t.pinch_end(2, 0.4, b.0, b.1), Outcome::Ignored);
    assert_eq!(t.pinch_begin(2, 0.5, b.0, b.1, 0.0), Outcome::Blocked);
    assert_eq!(cells(&t), before);
    assert_eq!(t.history(), (1, 0));
    t.set_tracking(true);
    assert_eq!(t.stage(), Stage::Placed);
    assert_eq!(tap(&mut t, b), Outcome::Committed);
}

#[test]
fn an_anchor_update_without_tracking_also_freezes_edits() {
    let mut t = placed();
    let pose = t.placement().pose.matrix();
    t.update_anchor(Some(pose), false);
    assert_eq!(t.stage(), Stage::Lost);
    t.update_anchor(None, true);
    assert_eq!(t.stage(), Stage::Placed);
}

#[test]
fn a_second_hand_cancels_the_stroke_and_holds_the_model() {
    let mut t = placed();
    let a = down(&t, 0, 0);
    t.pinch_begin(1, 0.0, a.0, a.1, 0.0);
    t.pinch_move(1, 0.2, a.0, a.1);
    assert_eq!(t.cell_count(), 1);
    // Placed: a second pinch is a grab, and the stroke goes back.
    assert_eq!(t.pinch_begin(2, 0.25, a.0, a.1, 0.0), Outcome::Grabbed);
    assert_eq!(t.cell_count(), 0);
    assert_eq!(t.pinch_move(1, 0.3, a.0, a.1), Outcome::Grabbed);
    assert_eq!(t.pinch_end(1, 0.3, a.0, a.1), Outcome::Moved);
    assert_eq!(t.pinch_move(2, 0.35, a.0, a.1), Outcome::Ignored);
    assert_eq!(t.pinch_end(2, 0.4, a.0, a.1), Outcome::Ignored);
    assert_eq!(t.cell_count(), 0);
    assert_eq!(t.history(), (0, 0));

    // Tracking lost: no grab, and the second hand still ignores both.
    let mut t = placed();
    t.set_tracking(false);
    t.pinch_begin(1, 0.0, a.0, a.1, 0.0);
    assert_eq!(t.pinch_begin(2, 0.1, a.0, a.1, 0.0), Outcome::Blocked);
    assert!(t.grab().is_none());
}

#[test]
fn a_system_cancel_restores_the_cells() {
    let mut t = placed();
    let a = down(&t, 0, 0);
    t.pinch_begin(1, 0.0, a.0, a.1, 0.0);
    t.pinch_move(1, 0.2, a.0, a.1);
    assert_eq!(t.pinch_cancel(1), Outcome::Cancelled);
    assert_eq!(t.cell_count(), 0);
    assert_eq!(t.history(), (0, 0));
}

#[test]
fn edits_outside_the_build_box_and_fast_or_locked_pinches_are_refused() {
    let mut t = placed();
    let b = t.build_box();
    let outside = down(&t, b.max.0 + 2, 0);
    assert_eq!(
        t.pinch_begin(1, 0.0, outside.0, outside.1, 0.0),
        Outcome::Outside
    );
    // The shell ends every pinch; a refused one ends as ignored. (Two
    // pinches down at once would hold the model instead.)
    assert_eq!(t.pinch_end(1, 0.0, outside.0, outside.1), Outcome::Ignored);
    let inside = down(&t, 0, 0);
    assert_eq!(
        t.pinch_begin(3, 0.0, inside.0, inside.1, 2.0),
        Outcome::TooFast
    );
    t.pinch_end(3, 0.0, inside.0, inside.1);
    t.locked = true;
    assert_eq!(
        t.pinch_begin(4, 0.0, inside.0, inside.1, 0.0),
        Outcome::Blocked
    );
    t.pinch_end(4, 0.0, inside.0, inside.1);
    assert_eq!(t.cell_count(), 0);
    // A stroke that wanders out of the box writes nothing out there.
    t.locked = false;
    t.pinch_begin(1, 1.0, inside.0, inside.1, 0.0);
    t.pinch_move(1, 1.2, outside.0, outside.1);
    t.pinch_end(1, 1.3, outside.0, outside.1);
    assert!(cells(&t).keys().all(|c| b.contains(*c)));
    // Nothing goes below the table: a ray from under it may see a bottom
    // face, but the cell Add would write there is outside the box.
    let up = room_ray(&t, Vec3::new(0.5, 0.5, -5.0), Vec3::Z);
    assert!(t
        .preview(up.0, up.1)
        .is_none_or(|p| !p.inside && p.write.2 < 0));
    assert_eq!(t.pinch_begin(5, 2.0, up.0, up.1, 0.0), Outcome::Outside);
}

#[test]
fn a_quick_tap_that_moves_to_another_cell_starts_a_stroke() {
    let mut t = placed();
    let a = down(&t, 0, 0);
    let b = down(&t, 1, 0);
    assert_eq!(t.pinch_begin(1, 0.0, a.0, a.1, 0.0), Outcome::Armed);
    // Too soon and the same cell: still armed, nothing written.
    assert_eq!(t.pinch_move(1, 0.01, a.0, a.1), Outcome::Armed);
    assert_eq!(t.cell_count(), 0);
    assert_eq!(t.pinch_move(1, 0.02, b.0, b.1), Outcome::Edited);
    t.pinch_end(1, 0.03, b.0, b.1);
    assert_eq!(t.cell_count(), 2);
    assert_eq!(t.history(), (1, 0));
}

#[test]
fn the_cell_grid_is_two_centimetres_and_faces_the_person() {
    let t = placed();
    let m = t.room_from_cells();
    let o = m.transform_point3(Vec3::ZERO);
    let x = m.transform_point3(Vec3::X);
    let z = m.transform_point3(Vec3::Z);
    assert!(((x - o).length() - 0.02).abs() < 1e-6);
    // Cell +Z is the room's up.
    assert!(((z - o) - Vec3::new(0.0, 0.02, 0.0)).length() < 1e-6);
    // The base sits 0.45 m below the eyes and 0.5 m ahead.
    let p = t.placement();
    assert!((p.pose.at - Vec3::new(0.0, -0.45, -0.5)).length() < 1e-5);
    // The model's front (cell −Y) faces the head at the origin.
    let front = m.transform_vector3(-Vec3::Y).normalize();
    assert!(front.dot((Vec3::ZERO - p.pose.at).with_y(0.0).normalize()) > 0.99);
    // The focus (the box's floor centre) sits on the anchor.
    assert!((m.transform_point3(p.focus) - p.pose.at).length() < 1e-5);
}

#[test]
fn rays_round_trip_between_room_and_cells() {
    let mut t = Tabletop::new();
    t.place_manually(Mat4::from_rotation_y(0.7) * Mat4::from_translation(Vec3::new(0.3, 1.6, 0.2)));
    t.turn(3);
    t.set_cell_size(0.04);
    let p = t.placement();
    assert_eq!(p.cell, 0.04);
    let (o, d) = (
        Vec3::new(1.0, 2.0, 3.0),
        Vec3::new(0.3, -0.8, 0.1).normalize(),
    );
    let (co, cd) = p.ray_to_cells(o, d).unwrap();
    let m = p.room_from_cells();
    assert!((m.transform_point3(co) - o).length() < 1e-4);
    assert!((m.transform_vector3(cd).normalize() - d).length() < 1e-5);
    assert!((cd.length() - 1.0).abs() < 1e-5);
}

#[test]
fn placement_snaps_turns_and_sizes_and_locks_once_confirmed() {
    let mut t = Tabletop::new();
    assert!(!t.turn(1), "nothing to turn before a candidate");
    t.place_manually(Mat4::IDENTITY);
    let yaw = t.placement().pose.yaw;
    assert!(t.turn(1));
    assert!((t.placement().pose.yaw - snap_yaw(yaw + 15f32.to_radians())).abs() < 1e-5);
    assert!(t.set_cell_size(0.013));
    assert_eq!(t.placement().cell, 0.01);
    t.set_cell_size(0.02);
    assert!(t.confirm());
    assert!(!t.turn(1));
    assert!(!t.set_cell_size(0.04));
    assert!(!t.place_manually(Mat4::IDENTITY));
    t.unplace();
    assert_eq!(t.stage(), Stage::Candidate);
}

#[test]
fn only_level_tables_of_a_working_size_and_height_are_offered() {
    let head = Mat4::from_translation(Vec3::new(0.0, 1.6, 0.0));
    let table = |y: f32, w: f32, surface: Surface, tilt: f32| Plane {
        id: 1,
        room_from_plane: Mat4::from_translation(Vec3::new(0.0, y, -0.6))
            * Mat4::from_rotation_x(tilt),
        extent: [w, w],
        surface,
    };
    let at = Some(head.w_axis.truncate());
    assert_eq!(
        judge_plane(&table(0.75, 0.8, Surface::Table, 0.0), at),
        PlaneVerdict::Table
    );
    assert_eq!(
        judge_plane(&table(0.75, 0.2, Surface::Table, 0.0), at),
        PlaneVerdict::TooSmall
    );
    assert_eq!(
        judge_plane(&table(0.0, 2.0, Surface::Floor, 0.0), at),
        PlaneVerdict::NotTable
    );
    assert_eq!(
        judge_plane(&table(1.5, 0.8, Surface::Table, 0.0), at),
        PlaneVerdict::WrongHeight
    );
    assert_eq!(
        judge_plane(&table(0.75, 0.8, Surface::Table, 0.5), at),
        PlaneVerdict::NotHorizontal
    );
    assert_eq!(
        judge_plane(&table(1.5, 0.8, Surface::Table, 0.0), None),
        PlaneVerdict::Table
    );

    // A pinch ray onto an offered table puts the candidate there.
    let mut t = Tabletop::new();
    t.set_head(head);
    assert_eq!(
        t.update_plane(table(0.75, 0.8, Surface::Table, 0.0)),
        PlaneVerdict::Table
    );
    assert_eq!(t.table_count(), 1);
    let eye = Vec3::new(0.0, 1.6, 0.0);
    let aim = (Vec3::new(0.1, 0.75, -0.6) - eye).normalize();
    assert!(t.aim_candidate(eye, aim));
    assert_eq!(t.stage(), Stage::Candidate);
    assert!((t.placement().pose.at - Vec3::new(0.1, 0.75, -0.6)).length() < 1e-4);
    // Off the table there is nothing to land on but the candidate's height.
    assert!(t.aim_candidate(eye, (Vec3::new(2.0, 0.75, -3.0) - eye).normalize()));
    assert!((t.placement().pose.at.y - 0.75).abs() < 1e-4);
    t.remove_plane(1);
    assert_eq!(t.table_count(), 0);
}

#[test]
fn an_arkit_extent_frame_with_its_normal_on_y_or_z_is_one_table() {
    let at = Mat4::from_translation(Vec3::new(0.2, 0.75, -0.6));
    // Normal on +Y, and the same table with its normal on +Z (the plane in
    // the frame's XY), and one upside down.
    for frame in [
        at,
        at * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2),
        at * Mat4::from_rotation_z(std::f32::consts::PI),
    ] {
        let plane = Plane::from_extent_frame(7, frame, 0.8, 0.5, Surface::Table);
        let up = plane.room_from_plane.transform_vector3(Vec3::Y);
        assert!((up - Vec3::Y).length() < 1e-5, "{up}");
        assert!((plane.room_from_plane.determinant() - 1.0).abs() < 1e-5);
        assert_eq!(
            judge_plane(&plane, Some(Vec3::new(0.0, 1.6, 0.0))),
            PlaneVerdict::Table
        );
        let hit = hit_plane(&plane, Vec3::new(0.2, 1.6, -0.6), -Vec3::Y).unwrap();
        assert!((hit - Vec3::new(0.2, 0.75, -0.6)).length() < 1e-5);
    }
}

#[test]
fn a_saved_vox_reopens_in_the_desktop_core_with_the_same_cells() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Desk.vox");
    let mut t = placed();
    for (x, y) in [(0, 0), (1, 0), (1, 1), (-4, 2)] {
        let ray = down(&t, x, y);
        tap(&mut t, ray);
    }
    t.set_mode(Mode::Paint);
    t.set_slot(12);
    let ray = down(&t, 1, 1);
    tap(&mut t, ray);
    t.set_mode(Mode::Add);
    tap(&mut t, ray);
    assert!(t.has_unsaved_changes());
    t.save(&path).unwrap();
    assert!(!t.has_unsaved_changes());

    // The desktop editor's own open path.
    let mut desktop = Session::new();
    desktop.open_vox(&path).unwrap();
    assert_eq!(desktop.objects.len(), 1);
    assert_eq!(world(&desktop), cells(&t));
    assert_eq!(desktop.palette, t.session.palette);
    // No room data in the file, and the save is a fixpoint: the desktop's
    // save of what it opened reopens to the same document.
    let again = dir.path().join("Again.vox");
    desktop.write_vox(&again).unwrap();
    let mut third = Session::new();
    third.open_vox(&again).unwrap();
    assert_eq!(world(&third), cells(&t));
    assert!(
        third.round_trip_differences(&desktop).is_empty(),
        "{:?}",
        third.round_trip_differences(&desktop)
    );
    let bytes = std::fs::read(&path).unwrap();
    for tag in [b"MVTT", b"ROOM"] {
        assert!(!bytes.windows(4).any(|w| w == tag));
    }

    // And it opens back on the table, keeping its cells.
    let mut other = placed();
    other.open(&path).unwrap();
    assert_eq!(cells(&other), cells(&t));
    assert_eq!(other.history(), (0, 0));
}

#[test]
fn meshes_send_only_the_chunks_an_edit_changed() {
    let mut t = placed();
    assert!(t.sync_meshes().is_empty());
    let a = down(&t, 0, 0);
    tap(&mut t, a);
    let first = t.sync_meshes().to_vec();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].key, (0, 0, 0));
    assert_eq!(first[0].indices.len(), 6 * 6);
    assert_eq!(first[0].vertices.len(), 6 * 4);
    assert!(t.sync_meshes().is_empty(), "nothing changed");

    // A cell in another chunk resends only that chunk.
    let far = down(&t, -10, 0);
    tap(&mut t, far);
    let second = t.sync_meshes().to_vec();
    assert_eq!(
        second.iter().map(|c| c.key).collect::<Vec<_>>(),
        vec![(-1, 0, 0)]
    );

    // The chunk faces are the editor's mesh_cells faces, slot by slot.
    t.set_slot(9);
    let side = down(&t, 1, 0);
    tap(&mut t, side);
    t.reset_meshes();
    let all = t.sync_meshes().to_vec();
    let faces: usize = all.iter().map(|c| c.indices.len() / 6).sum();
    let s = &t.session;
    let whole = crate::mesh::mesh_cells(&s.objects[0].cells, |slot| s.color(slot), |_| [0.0, 0.0]);
    assert_eq!(faces, whole.indices.len() / 6);
    let chunk = all.iter().find(|c| c.key == (0, 0, 0)).unwrap();
    assert_eq!(chunk.parts.len(), 2, "one part per slot");
    for part in &chunk.parts {
        let range = part.first as usize..(part.first + part.count) as usize;
        for &i in &chunk.indices[range] {
            let v: Vertex = chunk.vertices[i as usize];
            assert_eq!(v.slot, part.slot);
            let rgb = s.color(part.slot as u8);
            assert!((v.color[0] - rgb[0] as f32 / 255.0).abs() < 1e-6);
        }
    }

    // Undo everything: the chunks go.
    while t.undo() {}
    let gone = t.sync_meshes().to_vec();
    assert!(!gone.is_empty() && gone.iter().all(|c| c.removed));
}

#[test]
fn recovery_offers_unsaved_edits_to_the_next_launch() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("recovery");
    let mut t = placed();
    assert_eq!(t.start_recovery(root.clone()), 0);
    let a = down(&t, 0, 0);
    tap(&mut t, a);
    let b = down(&t, 2, 0);
    tap(&mut t, b);
    t.flush().unwrap();
    let kept = cells(&t);
    // The process stops without saving: its copies stay on disk, and
    // closing them releases their locks for the next launch.
    drop(t);

    let mut next = placed();
    assert_eq!(next.start_recovery(root), 1);
    next.recover(0).unwrap();
    assert_eq!(cells(&next), kept);
    assert!(next.has_unsaved_changes());
}

// --- The C ABI ----------------------------------------------------------------

/// `#define NAME value` from the header.
fn define(name: &str) -> i64 {
    let line = HEADER
        .lines()
        .find(|line| line.split_whitespace().nth(1) == Some(name) && line.starts_with("#define"))
        .unwrap_or_else(|| panic!("{name} is not in the header"));
    let value = line.split_whitespace().nth(2).unwrap();
    value
        .trim_matches(|c| c == '(' || c == ')')
        .trim_end_matches('u')
        .parse()
        .unwrap_or_else(|_| panic!("{name}: {value}"))
}

/// `_Static_assert(sizeof(NAME) == N, ...)` from the header.
fn asserted_size(name: &str) -> usize {
    let key = format!("sizeof({name}) == ");
    let line = HEADER
        .lines()
        .find(|l| l.contains(&key))
        .unwrap_or_else(|| panic!("no size for {name}"));
    let rest = &line[line.find(&key).unwrap() + key.len()..];
    rest.split(',').next().unwrap().trim().parse().unwrap()
}

#[test]
fn the_header_agrees_with_the_rust_side() {
    assert_eq!(define("FROXEL_TT_ABI_VERSION"), i64::from(ABI_VERSION));
    for (name, value) in [
        ("FX_OK", FX_OK),
        ("FX_ERR_NULL", FX_ERR_NULL),
        ("FX_ERR_VERSION", FX_ERR_VERSION),
        ("FX_ERR_ARG", FX_ERR_ARG),
        ("FX_ERR_IO", FX_ERR_IO),
        ("FX_ERR_STATE", FX_ERR_STATE),
        ("FX_ERR_PANIC", FX_ERR_PANIC),
        ("FX_ERR_RANGE", FX_ERR_RANGE),
    ] {
        assert_eq!(define(name), i64::from(value), "{name}");
    }
    for stage in [
        Stage::Unplaced,
        Stage::Candidate,
        Stage::Placed,
        Stage::Lost,
    ] {
        let name = format!("FX_STAGE_{}", format!("{stage:?}").to_uppercase());
        assert_eq!(define(&name), stage as i64, "{name}");
    }
    for mode in [Mode::Add, Mode::Paint, Mode::Erase] {
        let name = format!("FX_MODE_{}", format!("{mode:?}").to_uppercase());
        assert_eq!(define(&name), mode as i64, "{name}");
    }
    for (name, value) in [
        ("FX_PINCH_BEGIN", PINCH_BEGIN),
        ("FX_PINCH_MOVE", PINCH_MOVE),
        ("FX_PINCH_END", PINCH_END),
        ("FX_PINCH_CANCEL", PINCH_CANCEL),
    ] {
        assert_eq!(define(name), i64::from(value), "{name}");
    }
    for (name, outcome) in [
        ("IGNORED", Outcome::Ignored),
        ("ARMED", Outcome::Armed),
        ("EDITED", Outcome::Edited),
        ("COMMITTED", Outcome::Committed),
        ("CANCELLED", Outcome::Cancelled),
        ("BLOCKED", Outcome::Blocked),
        ("OUTSIDE", Outcome::Outside),
        ("TOO_FAST", Outcome::TooFast),
        ("SECOND_HAND", Outcome::SecondHand),
        ("HANDS_ACTIVE", Outcome::HandsActive),
        ("GRABBED", Outcome::Grabbed),
        ("MOVED", Outcome::Moved),
        ("PICKED", Outcome::Picked),
    ] {
        assert_eq!(
            define(&format!("FX_OUTCOME_{name}")),
            outcome as i64,
            "{name}"
        );
    }
    for (name, surface) in [
        ("UNKNOWN", Surface::Unknown),
        ("TABLE", Surface::Table),
        ("FLOOR", Surface::Floor),
        ("OTHER", Surface::Other),
    ] {
        assert_eq!(define(&format!("FX_SURFACE_{name}")), surface as i64);
        assert_eq!(Surface::from_code(surface as u32), surface);
    }
    for (name, verdict) in [
        ("TABLE", PlaneVerdict::Table),
        ("NOT_HORIZONTAL", PlaneVerdict::NotHorizontal),
        ("NOT_TABLE", PlaneVerdict::NotTable),
        ("TOO_SMALL", PlaneVerdict::TooSmall),
        ("WRONG_HEIGHT", PlaneVerdict::WrongHeight),
    ] {
        assert_eq!(define(&format!("FX_PLANE_{name}")), verdict as i64);
    }
    for (name, key) in [
        ("FxTarget", "FX_SIZE_TARGET"),
        ("FxVertex", "FX_SIZE_VERTEX"),
        ("FxPart", "FX_SIZE_PART"),
        ("FxChunk", "FX_SIZE_CHUNK"),
        ("FxState", "FX_SIZE_STATE"),
        ("FxPlacement", "FX_SIZE_PLACEMENT"),
        ("FxMat4", "FX_SIZE_MAT4"),
        ("FxVec3", "FX_SIZE_VEC3"),
        ("FxHandSkeleton", "FX_SIZE_HAND_SKELETON"),
        ("FxHandReport", "FX_SIZE_HAND_REPORT"),
        ("FxHands", "FX_SIZE_HANDS"),
        ("FxDock", "FX_SIZE_DOCK"),
        ("FxDockItem", "FX_SIZE_DOCK_ITEM"),
    ] {
        assert_eq!(
            froxel_tt_struct_size(define(key) as u32),
            asserted_size(name),
            "{name}"
        );
    }
    for (name, status) in [
        ("OFF", hands::Status::Off),
        ("REQUESTING", hands::Status::Requesting),
        ("RUNNING", hands::Status::Running),
        ("DENIED", hands::Status::Denied),
        ("UNSUPPORTED", hands::Status::Unsupported),
        ("STOPPED", hands::Status::Stopped),
    ] {
        assert_eq!(define(&format!("FX_HANDS_{name}")), status as i64, "{name}");
        assert_eq!(hands::Status::from_code(status as u32), Some(status));
    }
    assert_eq!(hands::Status::from_code(6), None);
    assert_eq!(define("FX_HAND_LEFT"), hands::Chirality::Left as i64);
    assert_eq!(define("FX_HAND_RIGHT"), hands::Chirality::Right as i64);
    for (name, phase) in [
        ("OPEN", hands::PinchPhase::Open),
        ("CLOSING", hands::PinchPhase::Closing),
        ("HELD", hands::PinchPhase::Held),
        ("SPENT", hands::PinchPhase::Spent),
    ] {
        assert_eq!(
            define(&format!("FX_HAND_PHASE_{name}")),
            phase as i64,
            "{name}"
        );
    }
    assert_eq!(define("FX_JOINT_COUNT"), hands::JOINT_COUNT as i64);
    assert_eq!(define("FX_JOINT_THUMB_TIP"), hands::THUMB_TIP as i64);
    assert_eq!(define("FX_JOINT_INDEX_TIP"), hands::INDEX_TIP as i64);
    assert_eq!(define("FX_MIRROR_OFF"), 0);
    assert_eq!(define("FX_MIRROR_X"), 1);
    assert_eq!(define("FX_MIRROR_Y"), 2);
    assert_eq!(define("FX_MAX_BRUSH"), i64::from(dock::MAX_BRUSH));
    assert_eq!(define("FX_DOCK_ITEMS"), DOCK_ITEMS as i64);
    assert_eq!(DOCK_ITEMS, dock::SWATCHES + 4);
    for (name, action) in [
        ("SWATCH", dock::Action::Slot(1)),
        ("SIZE_DOWN", dock::Action::SizeDown),
        ("SIZE_UP", dock::Action::SizeUp),
        ("MIRROR_X", dock::Action::MirrorX),
        ("MIRROR_Y", dock::Action::MirrorY),
    ] {
        assert_eq!(
            define(&format!("FX_DOCK_{name}")),
            i64::from(action.kind()),
            "{name}"
        );
    }
    assert_eq!(define("FX_FILE_SAVED"), i64::from(FX_FILE_SAVED));
    assert_eq!(define("FX_FILE_OPENED"), i64::from(FX_FILE_OPENED));
    assert_eq!(froxel_tt_struct_size(99), 0);
    // Every function the header declares is defined here.
    let source = include_str!("../src/tabletop/ffi.rs");
    let mut declared = 0;
    for line in HEADER.lines() {
        if let Some(at) = line.find("froxel_tt_") {
            if line.contains('(') && !line.trim_start().starts_with('*') && !line.starts_with(" *")
            {
                let name: String = line[at..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                assert!(
                    source.contains(&format!("extern \"C\" fn {name}(")),
                    "{name} is declared but not defined"
                );
                declared += 1;
            }
        }
    }
    assert!(declared >= 36, "{declared}");
}

/// The end-to-end slice through the C functions alone, as the Swift shell
/// calls them.
#[test]
fn the_abi_places_edits_undoes_saves_and_reopens() {
    unsafe {
        assert!(froxel_tt_new(ABI_VERSION + 1).is_null());
        let h = froxel_tt_new(ABI_VERSION);
        assert!(!h.is_null());
        let mut state = std::mem::zeroed::<FxState>();
        assert_eq!(froxel_tt_state(h, &mut state), FX_OK);
        assert_eq!(state.stage, Stage::Unplaced as i32);

        let head = FxMat4 {
            m: Mat4::IDENTITY.to_cols_array(),
        };
        assert_eq!(froxel_tt_place_manually(h, &head), 1);
        assert_eq!(froxel_tt_set_cell_size(h, 0.02), 1);
        assert_eq!(froxel_tt_confirm(h), 1);
        assert_eq!(froxel_tt_state(h, &mut state), FX_OK);
        assert_eq!(state.stage, Stage::Placed as i32);

        let root = Mat4::from_cols_array(&state.root.m);
        let v = |p: Vec3| FxVec3 {
            x: p.x,
            y: p.y,
            z: p.z,
        };
        let origin = v(root.transform_point3(Vec3::new(0.5, 0.5, 10.0)));
        let dir = v(root.transform_vector3(-Vec3::Z).normalize());
        let mut target = FxTarget::default();
        assert_eq!(froxel_tt_preview(h, origin, dir, &mut target), 1);
        assert_eq!(target.write, [0, 0, 0]);
        assert_eq!(target.inside, 1);
        assert_eq!(
            froxel_tt_pinch(h, PINCH_BEGIN, 0, 0.0, origin, dir, 0.0),
            Outcome::Armed as i32
        );
        assert_eq!(
            froxel_tt_pinch(h, PINCH_END, 0, 0.05, origin, dir, 0.0),
            Outcome::Committed as i32
        );
        assert_eq!(froxel_tt_state(h, &mut state), FX_OK);
        assert_eq!(
            (state.cell_count, state.undo_count, state.unsaved),
            (1, 1, 1)
        );

        assert_eq!(froxel_tt_sync_meshes(h), 1);
        let mut chunk = std::mem::zeroed::<FxChunk>();
        assert_eq!(froxel_tt_chunk(h, 0, &mut chunk), FX_OK);
        assert_eq!(
            (chunk.index_count, chunk.vertex_count, chunk.part_count),
            (36, 24, 1)
        );
        let vertices = std::slice::from_raw_parts(chunk.vertices, chunk.vertex_count as usize);
        assert!(vertices
            .iter()
            .all(|vert| vert.position.iter().all(|c| (0.0..=1.0).contains(c))));
        assert_eq!(froxel_tt_chunk(h, 1, &mut chunk), FX_ERR_RANGE);

        assert_eq!(froxel_tt_undo(h), 1);
        assert_eq!(froxel_tt_redo(h), 1);

        let mut palette = [0u8; 1024];
        assert_eq!(
            froxel_tt_palette(h, palette.as_mut_ptr(), palette.len()),
            256
        );
        assert_eq!(froxel_tt_palette(h, palette.as_mut_ptr(), 10), FX_ERR_RANGE);

        let dir_path = tempfile::tempdir().unwrap();
        let file = dir_path.path().join("abi.vox");
        let c_path = CString::new(file.to_str().unwrap()).unwrap();
        assert_eq!(froxel_tt_save(h, c_path.as_ptr()), FX_OK);
        let missing = CString::new(dir_path.path().join("none.vox").to_str().unwrap()).unwrap();
        assert_eq!(froxel_tt_open(h, missing.as_ptr()), FX_ERR_IO);
        let mut message = [0 as std::ffi::c_char; 256];
        let len = froxel_tt_last_error(h, message.as_mut_ptr(), message.len());
        assert!(len > 0);
        assert!(std::ffi::CStr::from_ptr(message.as_ptr())
            .to_str()
            .unwrap()
            .contains("none.vox"));

        assert_eq!(froxel_tt_new_document(h), FX_OK);
        assert_eq!(froxel_tt_open(h, c_path.as_ptr()), FX_OK);
        assert_eq!(froxel_tt_state(h, &mut state), FX_OK);
        assert_eq!(
            (state.cell_count, state.undo_count, state.unsaved),
            (1, 0, 0)
        );

        // Bad arguments are refused with a code, not a crash.
        assert_eq!(froxel_tt_set_mode(h, 9), FX_ERR_RANGE);
        assert_eq!(froxel_tt_set_slot(h, 0), FX_ERR_RANGE);
        assert_eq!(froxel_tt_set_slot(h, 300), FX_ERR_RANGE);
        let nan = FxVec3 {
            x: f32::NAN,
            y: 0.0,
            z: 0.0,
        };
        assert_eq!(
            froxel_tt_pinch(h, PINCH_BEGIN, 0, 0.0, nan, dir, 0.0),
            FX_ERR_ARG
        );
        assert_eq!(
            froxel_tt_pinch(h, 7, 0, 0.0, origin, dir, 0.0),
            FX_ERR_RANGE
        );
        assert_eq!(froxel_tt_open(h, std::ptr::null()), FX_ERR_NULL);
        assert_eq!(froxel_tt_state(h, std::ptr::null_mut()), FX_ERR_NULL);
        assert_eq!(froxel_tt_set_tracking(h, 0), FX_OK);
        assert_eq!(froxel_tt_state(h, &mut state), FX_OK);
        assert_eq!(state.stage, Stage::Lost as i32);

        let mut record = std::mem::zeroed::<FxPlacement>();
        assert_eq!(froxel_tt_placement(h, &mut record), FX_OK);
        assert_eq!(record.cell_size, 0.02);
        froxel_tt_free(h);

        // A null handle is an error everywhere.
        let null = std::ptr::null_mut();
        assert_eq!(froxel_tt_confirm(null), FX_ERR_NULL);
        assert_eq!(froxel_tt_state(null, &mut state), FX_ERR_NULL);
        assert_eq!(
            froxel_tt_last_error(null, message.as_mut_ptr(), 4),
            FX_ERR_NULL
        );
        froxel_tt_free(null);
    }
}
