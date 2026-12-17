// System pinches by spatial event id and the shell's texts
// (`src/tabletop/spatial.rs`, `froxel_tt_spatial_pinch` and the text
// functions). Included from `src/tabletop/spatial.rs`.

use std::ffi::{c_char, CStr, CString};

use glam::{Mat4, Vec3};

use super::*;
use crate::tabletop::ffi::*;
use crate::tabletop::hands::Status;
use crate::tabletop::{Outcome, Stage, Tabletop};

fn placed() -> Tabletop {
    let mut t = Tabletop::new();
    assert!(t.place_manually(Mat4::IDENTITY));
    assert!(t.confirm());
    t
}

/// Straight down onto the column of cell `(x, y)`, in room metres.
fn down(t: &Tabletop, x: i32, y: i32) -> (Vec3, Vec3) {
    let m = t.room_from_cells();
    (
        m.transform_point3(Vec3::new(x as f32 + 0.5, y as f32 + 0.5, 20.5)),
        m.transform_vector3(Vec3::new(0.0, 0.0, -1.0)).normalize(),
    )
}

#[test]
fn a_tap_seen_only_at_its_end_adds_one_cell_and_forgets_the_id() {
    let mut t = placed();
    let (o, d) = down(&t, 0, 0);
    let steps = t.history().0;
    assert_eq!(
        t.spatial_pinch(7, Phase::End, 1.0, o, d),
        Outcome::Committed
    );
    assert_eq!(t.cell_count(), 1);
    assert_eq!(t.history().0, steps + 1);
    assert_eq!(t.spatial_pinches(), 0);
}

#[test]
fn an_id_strokes_from_its_first_event_and_a_second_id_grabs() {
    let mut t = placed();
    let (o, d) = down(&t, 0, 0);
    // The first event of an id begins, whatever phase it says.
    assert_eq!(t.spatial_pinch(1, Phase::Move, 0.0, o, d), Outcome::Armed);
    assert_eq!(t.spatial_pinches(), 1);
    let (o2, d2) = down(&t, 3, 0);
    assert_eq!(
        t.spatial_pinch(1, Phase::Move, 0.2, o2, d2),
        Outcome::Edited
    );
    assert!(t.cell_count() > 0);
    // Another id while the first pinches holds the model: the stroke's
    // cells are put back.
    assert_eq!(
        t.spatial_pinch(2, Phase::Begin, 0.25, o, d),
        Outcome::Grabbed
    );
    assert_eq!(t.cell_count(), 0);
    assert_eq!(t.spatial_pinches(), 2);
    assert_eq!(
        t.spatial_pinch(1, Phase::Cancel, 0.3, o, d),
        Outcome::Cancelled
    );
    t.spatial_pinch(2, Phase::Cancel, 0.3, o, d);
    assert_eq!(t.spatial_pinches(), 0);
    // A cancel for an id never seen is nothing.
    assert_eq!(
        t.spatial_pinch(9, Phase::Cancel, 0.4, o, d),
        Outcome::Ignored
    );
    assert_eq!(t.spatial_pinches(), 0);
}

#[test]
fn spatial_hand_numbers_never_reach_the_skeletons_ids() {
    let mut t = placed();
    let (o, d) = down(&t, 0, 0);
    t.spatial.next = hands::LEFT_ID - 1;
    assert_eq!(
        t.spatial_pinch(5, Phase::End, 1.0, o, d),
        Outcome::Committed
    );
    assert_eq!(t.spatial.next, 1);
    // The next id edits as a system pinch, not as a hand skeleton.
    let (o, d) = down(&t, 2, 0);
    assert_eq!(
        t.spatial_pinch(6, Phase::End, 2.0, o, d),
        Outcome::Committed
    );
    assert_eq!(t.cell_count(), 2);
}

#[test]
fn before_placement_a_pinch_aims_and_edits_nothing() {
    let mut t = Tabletop::new();
    assert!(t.place_manually(Mat4::IDENTITY));
    assert_eq!(t.stage(), Stage::Candidate);
    let (o, d) = (Vec3::new(0.0, 1.5, 0.0), Vec3::new(0.0, -1.0, -1.0));
    assert_eq!(
        t.spatial_pinch(1, Phase::Begin, 0.0, o, d),
        Outcome::Ignored
    );
    assert_eq!(t.spatial_pinch(1, Phase::End, 0.1, o, d), Outcome::Ignored);
    assert_eq!(t.cell_count(), 0);
    assert_eq!(t.spatial_pinches(), 0);
}

#[test]
fn the_texts_follow_the_catalog_language() {
    let t = placed();
    assert_eq!(
        t.outcome_text(Outcome::Outside),
        Some("Outside the build area.")
    );
    assert_eq!(t.outcome_text(Outcome::Blocked), None);
    assert_eq!(t.outcome_text(Outcome::Committed), None);
    assert_eq!(file_text(false, "Tabletop.vox"), "Saved Tabletop.vox.");
    crate::i18n::set_for_this_thread("ru");
    assert_eq!(
        t.outcome_text(Outcome::Outside),
        Some("Вне области построения.")
    );
    assert_eq!(
        t.outcome_text(Outcome::Grabbed),
        Some("Перемещайте, поворачивайте или масштабируйте модель двумя руками.")
    );
    assert_eq!(file_text(true, "a.vox"), "Открыт a.vox.");
    assert_eq!(
        hands_note(Status::Requesting),
        "Ожидание разрешения следить за руками."
    );
    crate::i18n::set_for_this_thread("en");
}

fn text(read: impl Fn(*mut c_char, usize) -> i32) -> String {
    let mut buffer = vec![0 as c_char; 512];
    let n = read(buffer.as_mut_ptr(), buffer.len());
    assert!(n >= 0, "{n}");
    // SAFETY: the function NUL-terminated the buffer.
    unsafe { CStr::from_ptr(buffer.as_ptr()) }
        .to_str()
        .unwrap()
        .to_owned()
}

#[test]
fn the_abi_numbers_spatial_ids_and_copies_the_texts() {
    unsafe {
        let h = froxel_tt_new(ABI_VERSION);
        let m = FxMat4 {
            m: Mat4::IDENTITY.to_cols_array(),
        };
        assert_eq!(froxel_tt_place_manually(h, &m), 1);
        assert_eq!(froxel_tt_confirm(h), 1);
        // The same placement as the handle's, for its rays.
        let (o, d) = down(&placed(), 0, 0);
        let cell_count = || {
            let mut s: FxState = std::mem::zeroed();
            assert_eq!(froxel_tt_state(h, &mut s), FX_OK);
            s.cell_count
        };
        let v = |p: Vec3| FxVec3 {
            x: p.x,
            y: p.y,
            z: p.z,
        };
        assert_eq!(
            froxel_tt_spatial_pinch(h, 42, PINCH_END, 1.0, v(o), v(d)),
            Outcome::Committed as i32
        );
        assert_eq!(cell_count(), 1);
        assert_eq!(
            froxel_tt_spatial_pinch(h, 42, 9, 1.0, v(o), v(d)),
            FX_ERR_RANGE
        );
        // Outside the box: the status line says so.
        let far = FxVec3 {
            x: 0.0,
            y: 50.0,
            z: 0.0,
        };
        let up = FxVec3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        };
        let outcome = froxel_tt_spatial_pinch(h, 43, PINCH_END, 2.0, far, up);
        let line = text(|b, c| froxel_tt_outcome_text(h, outcome, b, c));
        if outcome == Outcome::Outside as i32 {
            assert_eq!(line, "Outside the build area.");
        } else {
            assert_eq!(line, "");
        }
        assert_eq!(
            froxel_tt_outcome_text(h, 99, std::ptr::null_mut(), 0),
            FX_ERR_RANGE
        );
        assert_eq!(
            text(|b, c| froxel_tt_hands_note(Status::Requesting as u32, b, c)),
            "Waiting for permission to follow your hands."
        );
        assert_eq!(
            froxel_tt_hands_note(77, std::ptr::null_mut(), 0),
            FX_ERR_RANGE
        );
        let name = CString::new("Tabletop.vox").unwrap();
        assert_eq!(
            text(|b, c| froxel_tt_file_text(FX_FILE_SAVED, name.as_ptr(), b, c)),
            "Saved Tabletop.vox."
        );
        assert_eq!(
            froxel_tt_file_text(5, name.as_ptr(), std::ptr::null_mut(), 0),
            FX_ERR_RANGE
        );
        // A cut keeps whole characters and the NUL.
        let mut small = [1 as c_char; 6];
        let full = froxel_tt_file_text(FX_FILE_OPENED, name.as_ptr(), small.as_mut_ptr(), 6);
        assert_eq!(full as usize, "Opened Tabletop.vox.".len());
        assert_eq!(CStr::from_ptr(small.as_ptr()).to_str().unwrap(), "Opene");
        // An unknown locale is English; NULL is refused.
        assert_eq!(froxel_tt_set_language(c"zz-ZZ".as_ptr()), 0);
        assert_eq!(froxel_tt_set_language(std::ptr::null()), FX_ERR_NULL);
        froxel_tt_free(h);
    }
}
