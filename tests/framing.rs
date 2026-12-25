//! Frame Selected and Frame All (`state/framing.rs`): what each aims at,
//! that they keep the angle, that hidden objects stay out, and the keys.

use glam::Vec3;
use serde_json::json;

use crate::state::{EditorMode, Session};

/// Two one-cell objects far apart: "Near" at the origin, "Far" at x = 100.
fn two_apart() -> Session {
    let mut doc = Session::new();
    doc.objects[0].name = "Near".into();
    doc.objects[0].cells = [((0, 0, 0), 1u8)].into_iter().collect();
    let far = doc
        .add_object(Some("Far"), [100, 0, 0], None, false)
        .unwrap();
    doc.objects[far].cells = [((0, 0, 0), 2u8)].into_iter().collect();
    doc.select_object(0);
    doc
}

#[test]
fn frame_all_covers_every_shown_object_and_keeps_the_angle() {
    let mut doc = two_apart();
    doc.yaw = 1.0;
    doc.pitch = 0.2;
    assert!(doc.frame_all());
    assert_eq!(doc.target, Vec3::new(50.5, 0.5, 0.5));
    assert!((doc.distance - 101.0 * 2.4).abs() < 1e-3);
    assert_eq!((doc.yaw, doc.pitch), (1.0, 0.2));
    // A hidden object is left out, as it is not drawn.
    doc.objects[1].hidden = true;
    assert!(doc.frame_all());
    assert_eq!(doc.target, Vec3::new(0.5, 0.5, 0.5));
    // With everything hidden, everything counts.
    doc.objects[0].hidden = true;
    assert!(doc.frame_all());
    assert_eq!(doc.target, Vec3::new(50.5, 0.5, 0.5));
}

/// The camera goes back far enough for a scene much wider than a model.
#[test]
fn frame_all_shows_the_whole_of_a_wide_scene() {
    let mut doc = two_apart();
    doc.objects[1].translation = (1000, 0, 0);
    doc.yaw = -std::f32::consts::FRAC_PI_2;
    doc.pitch = 0.0;
    assert!(doc.frame_all());
    // Both ends lie across a view that is 50 degrees high and wide.
    let half = doc.distance * 25_f32.to_radians().tan();
    assert!(half > 500.5, "{half} cells to each side");
}

#[test]
fn frame_all_on_an_empty_scene_says_so_and_leaves_the_camera() {
    let mut doc = Session::new();
    doc.replace_empty();
    let target = doc.target;
    assert!(!doc.frame_all());
    assert_eq!(doc.target, target);
    assert!(doc.status.contains("empty"), "{}", doc.status);
}

#[test]
fn frame_selected_aims_at_picked_voxels_chosen_objects_or_the_active_one() {
    let mut doc = two_apart();
    // The active object when nothing else is chosen.
    doc.select_object(1);
    assert!(doc.frame_selection());
    assert_eq!(doc.target, Vec3::new(100.5, 0.5, 0.5));
    assert_eq!(
        doc.distance, 6.0,
        "a small box stands at the least distance"
    );
    // Both chosen in Object mode.
    doc.editor_mode = EditorMode::Object;
    doc.object_selection = vec![0, 1];
    assert!(doc.frame_selection());
    assert_eq!(doc.target, Vec3::new(50.5, 0.5, 0.5));
    // Picked voxels in Model mode, in world cells.
    doc.editor_mode = EditorMode::Model;
    doc.select_object(1);
    doc.objects[1].cells.insert((0, 0, 9), 2);
    doc.set_picked([(0, 0, 9)].into_iter().collect());
    assert!(doc.frame_selection());
    assert_eq!(doc.target, Vec3::new(100.5, 0.5, 9.5));
}

#[test]
fn frame_object_makes_it_active_and_aims_at_it_alone() {
    let mut doc = two_apart();
    doc.yaw = 0.3;
    doc.frame_object(1);
    assert_eq!(doc.selected, 1);
    assert_eq!(doc.target, Vec3::new(100.5, 0.5, 0.5));
    assert_eq!(doc.yaw, 0.3);
}

#[test]
fn set_view_frames_the_selection_on_request() {
    let mut doc = two_apart();
    doc.select_object(1);
    crate::remote::apply(&mut doc, "view.set", &json!({"frameSelection": true})).unwrap();
    assert_eq!(doc.target, Vec3::new(100.5, 0.5, 0.5));
    crate::remote::apply(
        &mut doc,
        "view.set",
        &json!({"frameSelection": true, "distance": 2}),
    )
    .unwrap();
    assert_eq!(doc.distance, 12.0);
    let err = crate::remote::apply(
        &mut doc,
        "view.set",
        &json!({"frameSelection": true, "frame": false}),
    )
    .unwrap_err();
    assert!(err.contains("needs frame"), "{err}");
    // frame alone covers every shown object.
    doc.objects[1].hidden = true;
    crate::remote::apply(&mut doc, "view.set", &json!({})).unwrap();
    assert_eq!(doc.target, Vec3::new(0.5, 0.5, 0.5));
}

/// One frame of the window's key handling with `key` pressed.
fn press(doc: &mut Session, ctx: &egui::Context, key: egui::Key) {
    let raw = egui::RawInput {
        events: vec![egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        ..Default::default()
    };
    ctx.run_ui(raw, |ui| doc.take_keys(ui.ctx()))
        .textures_delta
        .clear();
}

#[test]
fn the_period_and_home_keys_frame_the_selection_and_the_scene() {
    let mut doc = two_apart();
    doc.select_object(1);
    let ctx = egui::Context::default();
    press(&mut doc, &ctx, egui::Key::Period);
    assert_eq!(doc.target, Vec3::new(100.5, 0.5, 0.5));
    press(&mut doc, &ctx, egui::Key::Home);
    assert_eq!(doc.target, Vec3::new(50.5, 0.5, 0.5));
    assert!(
        doc.tool == crate::state::Tool::Brush,
        "no tool took the key"
    );
}

/// One frame of the window with `event`: the keys, then a button.
fn window(doc: &mut Session, ctx: &egui::Context, event: egui::Event) -> Vec<egui::OutputCommand> {
    let mut raw = egui::RawInput {
        events: vec![event],
        ..Default::default()
    };
    doc.take_tab(&mut raw.events);
    let mut output = ctx.run_ui(raw, |ui| {
        doc.take_keys(ui.ctx());
        let _ = ui.button("Open");
    });
    output.textures_delta.clear();
    output.platform_output.commands
}

fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn tab_switches_the_mode_and_leaves_the_keys_to_the_window() {
    let mut doc = two_apart();
    let ctx = egui::Context::default();
    assert!(doc.editor_mode == EditorMode::Model);
    window(&mut doc, &ctx, key(egui::Key::Tab, egui::Modifiers::NONE));
    assert!(doc.editor_mode == EditorMode::Object);
    assert_eq!(ctx.memory(|memory| memory.focused()), None);
    // With the focus on a button this one would go to the button.
    window(&mut doc, &ctx, key(egui::Key::N, egui::Modifiers::NONE));
    assert!(doc.tool == crate::state::Tool::Generator);
    window(&mut doc, &ctx, key(egui::Key::Tab, egui::Modifiers::NONE));
    assert!(doc.editor_mode == EditorMode::Model);
}

/// egui turns Ctrl+C, X, and V into these events, with no key.
#[test]
fn the_window_copies_and_pastes_voxels_by_the_clipboard_events() {
    use crate::menu::Action;
    // With no voxels picked the first two are for the text marked in a label.
    for (event, picked, action) in [
        (egui::Event::Copy, true, Some(Action::Copy)),
        (egui::Event::Cut, true, Some(Action::Cut)),
        (egui::Event::Paste("text".into()), true, Some(Action::Paste)),
        (egui::Event::Copy, false, None),
        (egui::Event::Cut, false, None),
        (
            egui::Event::Paste("text".into()),
            false,
            Some(Action::Paste),
        ),
    ] {
        let mut input = egui::InputState::default();
        input.events = vec![event];
        assert_eq!(crate::menu::consume_shortcut(&mut input, picked), action);
        assert_eq!(input.events.is_empty(), action.is_some());
    }
    if crate::menu::native() {
        // The macOS menu has these keys, and `take_keys` leaves them to it.
        return;
    }
    let mut doc = two_apart();
    let ctx = egui::Context::default();
    // Nothing picked: the system's clipboard keeps what it has.
    assert!(window(&mut doc, &ctx, egui::Event::Copy).is_empty());
    doc.picked.insert((0, 0, 0));
    let commands = window(&mut doc, &ctx, egui::Event::Cut);
    assert_eq!(doc.objects[0].cells.len(), 0);
    // The window gets a Paste event only while the clipboard holds text.
    assert!(
        matches!(&commands[..], [egui::OutputCommand::CopyText(text)] if !text.is_empty()),
        "{commands:?}"
    );
    window(&mut doc, &ctx, egui::Event::Paste("text".into()));
    assert_eq!(doc.objects[0].cells.len(), 1);
}
