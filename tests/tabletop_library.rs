// The tabletop's model library (`src/tabletop/library.rs`), saving without
// replacing, the brush size and mirror, USDZ export (`src/tabletop/usdz.rs`)
// and the version 3 C ABI that carries them. Included from
// `src/tabletop/library.rs`.

use std::collections::HashMap;
use std::ffi::CString;

use glam::{Mat4, Vec3};

use super::*;
use crate::tabletop::ffi::*;
use crate::tabletop::usdz::{crc32, ROOT_LAYER};
use crate::tabletop::{dock, placement, Outcome, Stage, Tabletop};

fn placed() -> Tabletop {
    let mut t = Tabletop::new();
    assert!(t.place_manually(Mat4::IDENTITY));
    assert!(t.confirm());
    t
}

/// Straight down onto the column of world cell `(x, y)`.
fn down(t: &Tabletop, x: i32, y: i32) -> (Vec3, Vec3) {
    let m = t.room_from_cells();
    (
        m.transform_point3(Vec3::new(x as f32 + 0.5, y as f32 + 0.5, 40.5)),
        m.transform_vector3(-Vec3::Z).normalize(),
    )
}

/// A tap straight down onto the column of world cell `(x, y)`.
fn tap(t: &mut Tabletop, (x, y): (i32, i32)) -> Outcome {
    let ray = down(t, x, y);
    assert_eq!(t.pinch_begin(7, 0.0, ray.0, ray.1, 0.0), Outcome::Armed);
    t.pinch_end(7, 0.03, ray.0, ray.1)
}

/// Every visible cell in world cells.
fn world(t: &Tabletop) -> HashMap<(i32, i32, i32), u8> {
    let mut out = HashMap::new();
    for o in t.session.objects.iter().filter(|o| !o.hidden) {
        let d = o.translation;
        for (c, s) in o.cells.iter() {
            out.insert((c.0 + d.0, c.1 + d.1, c.2 + d.2), *s);
        }
    }
    out
}

#[test]
fn every_bundled_model_builds_and_matches_the_editor_library() {
    for entry in ENTRIES.iter() {
        let bytes = entry
            .bytes()
            .unwrap_or_else(|e| panic!("{}: {e}", entry.name));
        let mut doc = crate::state::Session::new();
        doc.import_bytes(&bytes).unwrap();
        let cells: usize = doc.objects.iter().map(|o| o.cells.len()).sum();
        assert!(cells > 10, "{}: {cells} cells", entry.name);
        assert_eq!(entry.parametric(), entry.category == "Parametric");
    }
    assert!(ENTRIES.iter().any(|e| e.name == "Pine Grove"));
}

#[test]
fn a_library_model_opens_as_a_copy_on_the_base_and_takes_edits() {
    let mut t = placed();
    let epoch = t.placement_epoch();
    // Unsaved work is not thrown away by a stray pick.
    tap(&mut t, (0, 0));
    assert!(t.has_unsaved_changes());
    let before = world(&t);
    let err = t.open_library(0, false).unwrap_err();
    assert!(err.contains("unsaved"), "{err}");
    assert_eq!(world(&t), before);
    assert_eq!(t.history(), (1, 0));

    t.open_library(0, true).unwrap();
    assert_eq!(t.stage(), Stage::Placed, "the placement stays");
    assert!(t.session.path.is_none());
    assert!(!t.has_unsaved_changes(), "nobody has edited the copy");
    assert_eq!(t.history(), (0, 0), "a fresh document, no history");
    assert!(t.placement_epoch() != epoch);
    let cells = world(&t);
    assert!(cells.len() > 100);
    // Every cell is in the build box, and the model stands on its middle.
    let b = t.build_box();
    assert!(cells.keys().all(|c| b.contains(*c)));
    assert_eq!(t.placement().focus, b.focus());
    // Fitted to about 30 cm on the table.
    let side = {
        let xs = cells.keys().map(|c| c.0);
        let ys = cells.keys().map(|c| c.1);
        (xs.clone().max().unwrap() - xs.min().unwrap())
            .max(ys.clone().max().unwrap() - ys.min().unwrap())
            + 1
    };
    let metres = side as f32 * t.placement().cell;
    assert!((0.15..=0.31).contains(&metres), "{metres} m");

    // Edits continue on the copy: a tap beside it adds one cell, one step.
    let n = cells.len();
    let free = (b.min.0 + 1, b.min.1 + 1);
    assert_eq!(tap(&mut t, free), Outcome::Committed);
    assert_eq!(world(&t).len(), n + 1);
    assert_eq!(t.history(), (1, 0));
    assert!(t.has_unsaved_changes());
    assert!(
        t.open_library(1, false).is_err(),
        "now there is work to lose"
    );
    assert!(t.open_library(99, true).is_err());
}

/// App Review picked one model after another and got a question about
/// unsaved changes it had not made.
#[test]
fn going_through_the_library_asks_nothing_until_an_edit() {
    let dir = tempfile::tempdir().unwrap();
    let mut t = placed();
    t.start_recovery(dir.path().into());
    for index in 0..3 {
        t.open_library(index, false).unwrap();
        t.tick().unwrap();
        assert!(!t.has_unsaved_changes(), "{}", ENTRIES[index].name);
    }
    let shown = world(&t);
    let b = t.build_box();
    tap(&mut t, (b.min.0 + 1, b.min.1 + 1));
    assert!(t.open_library(0, false).is_err());
    // Undone, the copy is as it was opened: free to replace again.
    assert!(t.undo());
    assert_eq!(world(&t), shown);
    assert!(!t.has_unsaved_changes());
    t.open_library(0, false).unwrap();
}

#[test]
fn a_library_model_before_placing_takes_a_snapped_cell() {
    let mut t = Tabletop::new();
    t.open_library(1, false).unwrap();
    assert_eq!(t.stage(), Stage::Unplaced);
    assert!(placement::CELL_SIZES.contains(&t.placement().cell));
}

#[test]
fn save_in_never_replaces_another_file_and_reopens_the_same_cells() {
    let dir = tempfile::tempdir().unwrap();
    // A file the person already has.
    std::fs::write(dir.path().join("Tabletop.vox"), b"mine").unwrap();
    std::fs::write(dir.path().join("frog copy.vox"), b"also mine").unwrap();

    let mut t = placed();
    tap(&mut t, (1, 1));
    let first = t.save_in(dir.path()).unwrap();
    assert_eq!(first.file_name().unwrap(), "Tabletop 2.vox");
    assert_eq!(
        std::fs::read(dir.path().join("Tabletop.vox")).unwrap(),
        b"mine"
    );
    assert!(!t.has_unsaved_changes());
    // Saving again writes the document's own file.
    tap(&mut t, (2, 1));
    assert_eq!(t.save_in(dir.path()).unwrap(), first);

    t.open_library(0, false).unwrap();
    let frog = world(&t);
    let copy = t.save_in(dir.path()).unwrap();
    // "Frog copy" exists in another case: a new number, not a replacement.
    assert_eq!(copy.file_name().unwrap(), "Frog copy 2.vox");
    assert_eq!(
        std::fs::read(dir.path().join("frog copy.vox")).unwrap(),
        b"also mine"
    );

    // Reopened, the copy has the same cells, and the next edit saves back.
    let mut again = placed();
    again.open(&copy).unwrap();
    assert_eq!(world(&again), frog);
    assert!(!again.has_unsaved_changes());
    assert_eq!(again.save_path_in(dir.path()).unwrap(), copy);
}

#[test]
fn a_wide_brush_stays_in_the_box_and_is_one_undo_step() {
    let mut t = placed();
    assert!(t.set_brush_size(3));
    assert!(!t.set_brush_size(3));
    let p = t.preview(down(&t, 0, 0).0, down(&t, 0, 0).1).unwrap();
    assert_eq!((p.brush_min, p.brush_max), ((-1, -1, 0), (1, 1, 1)));
    assert_eq!(tap(&mut t, (0, 0)), Outcome::Committed);
    let cells = world(&t);
    // A 3-cell cube on the table: the layer that would go into it is clipped.
    assert_eq!(cells.len(), 18);
    assert!(cells.keys().all(|c| c.2 >= 0));
    assert_eq!(t.history(), (1, 0));
    assert!(t.undo());
    assert_eq!(t.cell_count(), 0);
    // A stroke along the box's edge never leaves it.
    let b = t.build_box();
    let edge = b.max.0 - 1;
    assert_eq!(
        t.pinch_begin(8, 0.0, down(&t, edge, 0).0, down(&t, edge, 0).1, 0.0),
        Outcome::Armed
    );
    for (i, y) in (0..6).enumerate() {
        let r = down(&t, edge, y);
        t.pinch_move(8, 0.1 + i as f64 * 0.02, r.0, r.1);
    }
    let r = down(&t, edge, 5);
    assert_eq!(t.pinch_end(8, 0.3, r.0, r.1), Outcome::Committed);
    assert!(world(&t).keys().all(|c| b.contains(*c)));
    assert_eq!(t.history(), (1, 0));
    assert!(t.set_brush_size(99));
    assert_eq!(t.brush_size(), dock::MAX_BRUSH);
    t.set_brush_size(-4);
    assert_eq!(t.brush_size(), 1);
}

#[test]
fn the_mirror_writes_both_sides_of_a_fixed_plane() {
    let mut t = placed();
    assert!(t.set_mirror(Some(0)));
    let (axis, at) = t.mirror().unwrap();
    assert_eq!((axis, at), (0, t.build_box().focus().x));
    tap(&mut t, (3, 2));
    let twice = (at * 2.0) as i32;
    let cells = world(&t);
    assert!(cells.contains_key(&(3, 2, 0)));
    assert!(cells.contains_key(&(twice - 1 - 3, 2, 0)), "{cells:?}");
    assert_eq!(t.history(), (1, 0));
    // Front and back.
    assert!(t.set_mirror(Some(1)));
    tap(&mut t, (5, 4));
    let twice = (t.mirror().unwrap().1 * 2.0) as i32;
    assert!(world(&t).contains_key(&(5, twice - 1 - 4, 0)));
    // Off: one cell per tap.
    assert!(t.set_mirror(None));
    let n = t.cell_count();
    tap(&mut t, (-6, -6));
    assert_eq!(t.cell_count(), n + 1);
    assert!(!t.set_mirror(Some(5)), "only X and Y");
}

/// The zip's first local file: its name, data offset and data.
fn first_file(zip: &[u8]) -> (String, usize, &[u8], u32) {
    assert_eq!(&zip[0..4], &[0x50, 0x4b, 0x03, 0x04]);
    let u16at = |i: usize| u16::from_le_bytes([zip[i], zip[i + 1]]) as usize;
    let u32at = |i: usize| u32::from_le_bytes([zip[i], zip[i + 1], zip[i + 2], zip[i + 3]]);
    assert_eq!(u16at(8), 0, "stored, not compressed");
    let crc = u32at(14);
    let size = u32at(18) as usize;
    assert_eq!(size, u32at(22) as usize);
    let name_len = u16at(26);
    let extra = u16at(28);
    let name = String::from_utf8(zip[30..30 + name_len].to_vec()).unwrap();
    let start = 30 + name_len + extra;
    (name, start, &zip[start..start + size], crc)
}

#[test]
fn usdz_extents_follow_the_edited_voxels_after_a_grab() {
    let mut t = placed();
    t.open_library(0, true).unwrap();
    t.placement.cell *= 1.25;
    let size = |t: &Tabletop| {
        let (lo, hi) = crate::tabletop::world_bounds(&t.session).unwrap();
        // Z-up cells become Y-up metres. Include the full last voxel.
        Vec3::new(
            (hi.0 - lo.0 + 1) as f32,
            (hi.2 - lo.2 + 1) as f32,
            (hi.1 - lo.1 + 1) as f32,
        ) * t.placement().cell
    };
    assert!((size(&t).max_element() - 0.375).abs() < 1e-5);
    let b = t.build_box();
    t.set_brush_size(2);
    t.set_mirror(Some(0));
    assert_eq!(tap(&mut t, (b.min.0 + 1, b.min.1 + 1)), Outcome::Committed);
    let expected = size(&t);
    assert!(
        (expected - Vec3::new(0.58125, 0.35625, 0.4125))
            .abs()
            .max_element()
            < 1e-5,
        "{expected:?}"
    );
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for line in t
        .usda()
        .unwrap()
        .lines()
        .filter(|s| s.contains("point3f[] points"))
    {
        let nums: Vec<f32> = line
            .split_once('=')
            .unwrap()
            .1
            .split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | 'e')))
            .filter_map(|s| s.parse().ok())
            .collect();
        for v in nums.as_chunks::<3>().0 {
            let point = Vec3::from_array(*v);
            lo = lo.min(point);
            hi = hi.max(point);
        }
    }
    assert!(
        (hi - lo - expected).abs().max_element() < 1e-5,
        "{lo:?} {hi:?} {expected:?}"
    );
}

#[test]
fn usdz_is_an_aligned_stored_zip_of_one_mesh_per_slot_at_table_size() {
    let mut t = placed();
    assert!(t.usdz_bytes().is_err(), "nothing to export");
    t.set_slot(3);
    tap(&mut t, (0, 0));
    tap(&mut t, (0, 0));
    t.set_slot(9);
    tap(&mut t, (1, 0));
    let zip = t.usdz_bytes().unwrap();
    let (name, start, data, crc) = first_file(&zip);
    assert_eq!(name, ROOT_LAYER);
    assert_eq!(start % 64, 0, "USDZ data starts on a 64-byte boundary");
    assert_eq!(crc32(data), crc);
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    // The end record names one entry and the central directory.
    let end = zip.len() - 22;
    assert_eq!(&zip[end..end + 4], &[0x50, 0x4b, 0x05, 0x06]);
    assert_eq!(u16::from_le_bytes([zip[end + 10], zip[end + 11]]), 1);

    let usda = std::str::from_utf8(data).unwrap();
    assert!(usda.starts_with("#usda 1.0"));
    assert!(usda.contains("upAxis = \"Y\"") && usda.contains("metersPerUnit = 1"));
    assert_eq!(usda.matches("def Mesh").count(), 2);
    assert_eq!(usda.matches("UsdPreviewSurface").count(), 2);
    assert!(usda.contains("def Mesh \"slot_3\"") && usda.contains("def Mesh \"slot_9\""));
    // Two stacked cells of slot 3, one side against the slot 9 cell: 9
    // outer faces, 18 triangles.
    let mesh3 = &usda[usda.find("def Mesh \"slot_3\"").unwrap()..];
    let counts = mesh3
        .lines()
        .find(|l| l.contains("faceVertexCounts"))
        .unwrap();
    assert_eq!(counts.matches('3').count(), 18, "{counts}");
    // Its size on the table: 2 cm cells, two cells tall, standing on y = 0.
    let points = mesh3
        .lines()
        .find(|l| l.contains("point3f[] points"))
        .unwrap();
    let nums: Vec<f32> = points[points.find('=').unwrap()..]
        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e'))
        .filter_map(|s| s.parse().ok())
        .collect();
    let ys: Vec<f32> = nums.iter().skip(1).step_by(3).copied().collect();
    let top = ys.iter().cloned().fold(f32::MIN, f32::max);
    let bottom = ys.iter().cloned().fold(f32::MAX, f32::min);
    assert!(
        bottom.abs() < 1e-6 && (top - 2.0 * t.placement().cell).abs() < 1e-5,
        "{bottom} {top}"
    );

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.usdz");
    t.export_usdz(&path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), zip);
    // Into a folder: a free name, never a replacement.
    std::fs::write(dir.path().join("Tabletop.usdz"), b"mine").unwrap();
    let free = t.export_usdz_in(dir.path()).unwrap();
    assert_eq!(free.file_name().unwrap(), "Tabletop 2.usdz");
    assert_eq!(
        std::fs::read(dir.path().join("Tabletop.usdz")).unwrap(),
        b"mine"
    );
}

/// Opening a model again lists its cells in another order. The file may not
/// show it.
#[test]
fn a_model_exports_the_same_usdz_every_time() {
    let zip = || {
        let mut t = placed();
        t.open_library(0, true).unwrap();
        t.usdz_bytes().unwrap()
    };
    assert!(zip() == zip());
}

#[test]
fn the_abi_opens_library_models_saves_aside_and_exports() {
    unsafe {
        assert_eq!(froxel_tt_library_count() as usize, ENTRIES.len());
        let mut name = [0 as std::ffi::c_char; 64];
        let mut category = [0 as std::ffi::c_char; 64];
        assert_eq!(
            froxel_tt_library_entry(0, name.as_mut_ptr(), 64, category.as_mut_ptr(), 64),
            0
        );
        assert_eq!(
            std::ffi::CStr::from_ptr(name.as_ptr()).to_str().unwrap(),
            "Frog"
        );
        assert_eq!(
            froxel_tt_library_entry(3, std::ptr::null_mut(), 0, std::ptr::null_mut(), 0),
            1
        );
        assert_eq!(
            froxel_tt_library_entry(99, name.as_mut_ptr(), 64, category.as_mut_ptr(), 64),
            FX_ERR_RANGE
        );

        let h = froxel_tt_new(ABI_VERSION);
        let head = FxMat4 {
            m: Mat4::IDENTITY.to_cols_array(),
        };
        assert_eq!(froxel_tt_place_manually(h, &head), 1);
        assert_eq!(froxel_tt_confirm(h), 1);
        let mut state = std::mem::zeroed::<FxState>();
        assert_eq!(froxel_tt_set_brush_size(h, 2), 1);
        assert_eq!(froxel_tt_set_mirror(h, FX_MIRROR_X_VALUE), 1);
        assert_eq!(froxel_tt_set_mirror(h, 7), FX_ERR_RANGE);
        assert_eq!(froxel_tt_state(h, &mut state), FX_OK);
        assert_eq!((state.brush_size, state.mirror, state.grabbing), (2, 1, 0));

        // A tap makes the document unsaved: opening a model is refused.
        let root = Mat4::from_cols_array(&state.root.m);
        let v = |p: Vec3| FxVec3 {
            x: p.x,
            y: p.y,
            z: p.z,
        };
        let o = v(root.transform_point3(Vec3::new(4.5, 4.5, 10.0)));
        let d = v(root.transform_vector3(-Vec3::Z).normalize());
        let mut target = FxTarget::default();
        assert_eq!(froxel_tt_preview(h, o, d, &mut target), 1);
        assert_eq!(target.brush_max[0] - target.brush_min[0], 1);
        froxel_tt_pinch(h, PINCH_BEGIN, 1, 0.0, o, d, 0.0);
        froxel_tt_pinch(h, PINCH_END, 1, 0.03, o, d, 0.0);
        assert_eq!(froxel_tt_open_library(h, 0, 0), FX_ERR_STATE);
        assert_eq!(froxel_tt_open_library(h, 99, 1), FX_ERR_RANGE);
        assert_eq!(froxel_tt_open_library(h, 0, 1), FX_OK);
        assert_eq!(froxel_tt_state(h, &mut state), FX_OK);
        assert!(state.cell_count > 100 && state.unsaved == 0);
        assert_eq!(state.mirror, 1, "the mirror stays on for the new model");

        let dir = tempfile::tempdir().unwrap();
        let c_dir = CString::new(dir.path().to_str().unwrap()).unwrap();
        let mut out = [0 as std::ffi::c_char; 512];
        let len = froxel_tt_save_in(h, c_dir.as_ptr(), out.as_mut_ptr(), out.len());
        assert!(len > 0);
        let saved = std::ffi::CStr::from_ptr(out.as_ptr()).to_str().unwrap();
        assert!(saved.ends_with("Frog copy.vox"), "{saved}");
        assert_eq!(froxel_tt_state(h, &mut state), FX_OK);
        assert_eq!(state.unsaved, 0);

        let usdz = CString::new(dir.path().join("frog.usdz").to_str().unwrap()).unwrap();
        assert_eq!(froxel_tt_export_usdz(h, usdz.as_ptr()), FX_OK);
        assert!(
            std::fs::metadata(dir.path().join("frog.usdz"))
                .unwrap()
                .len()
                > 1000
        );

        let mut dock = FxDock::default();
        assert_eq!(froxel_tt_dock(h, &mut dock), FX_OK);
        assert_eq!(dock.shown, 0, "no hands, no dock");
        assert_eq!(froxel_tt_dock(h, std::ptr::null_mut()), FX_ERR_NULL);
        froxel_tt_free(h);
    }
}

/// `FX_MIRROR_X` from the header.
const FX_MIRROR_X_VALUE: u32 = 1;

#[test]
fn the_spatial_grove_preserves_its_links_when_reopened_on_desktop() {
    let mut t = placed();
    let at = ENTRIES
        .iter()
        .position(|entry| entry.name == "Pine Grove")
        .unwrap();
    t.open_library(at, true).unwrap();
    assert_eq!(t.session.objects.len(), 7);
    let dir = tempfile::tempdir().unwrap();
    let file = t.save_in(dir.path()).unwrap();
    let mut desktop = crate::state::Session::new();
    desktop.import_bytes(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(desktop.objects.len(), 7);
    let template = &desktop.objects[0].link.as_ref().unwrap().template;
    assert_eq!(desktop.instances_of(&template.id).len(), 7);
    assert!(
        desktop.load_warnings.is_empty(),
        "{:?}",
        desktop.load_warnings
    );
}
