//! The window layout: no Inspector row wider than the panel, and docks that
//! tile the window without covering each other. A row too wide for the
//! Inspector once pushed its edge under the viewport, hiding its tabs and
//! its resize handle.

use super::*;

/// Sessions that show the Inspector's optional rows as well as its default
/// ones.
fn sessions() -> Vec<(&'static str, Session)> {
    let plain = Session::new();
    let mut baked = Session::new();
    baked.export.bake = Some(crate::export::bake::Bake::default());
    let mut object = Session::new();
    object.editor_mode = EditorMode::Object;
    // The Skin section with every row shown and bare slots listed.
    let mut skinned = Session::new();
    skinned.objects[0].cells = [((0, 0, 0), 1u8), ((1, 0, 0), 1)].into_iter().collect();
    skinned.objects[0].skin = Some(crate::tools::Skin {
        bare: vec![12, 140, 255],
        ..crate::tools::Skin::default()
    });
    // The Modifiers section with every kind of row and the hand-edit
    // notice.
    let mut stacked = Session::new();
    stacked.replace_empty();
    let fill = crate::ops::by_tool("fill_box").unwrap().method;
    let box_ = serde_json::json!({"min": [0, 0, 0], "max": [3, 3, 3], "palette": 2});
    crate::remote::apply(&mut stacked, fill, &box_).unwrap();
    // The widest values each row takes.
    let stack = serde_json::json!({"modifiers": [
        {"type": "noise", "amplitude": 32, "scale": 512, "seed": 4294967295u64},
        {"type": "smooth", "iterations": 8, "fillAt": 26, "removeAt": 25},
        {"type": "bevel", "size": 1},
        {"type": "recolor", "from": 255, "to": 200},
        {"type": "mirror", "axis": "x", "at": -1024},
        {"type": "array", "count": 2, "offset": [-1024, 0, 0]}
    ]});
    crate::remote::apply(&mut stacked, "modifiers.set", &stack).unwrap();
    stacked.objects[0].cells.insert((90, 90, 90), 3);
    assert!(stacked.modifiers_edited(0));
    // Exercise the template field, override controls and a named parent.
    let mut linked = Session::new();
    linked.objects[0].cells = [((0, 0, 0), 255u8)].into_iter().collect();
    linked.instance_object(0, &[(12, 0, 0)], false).unwrap();
    linked
        .set_instance(0, Some(vec![(255, 254)]), Some("Pine Grove"))
        .unwrap();
    linked.set_parent(0, Some(1)).unwrap();
    vec![
        ("linked and parented", linked),
        ("default", plain),
        ("bake light", baked),
        ("object mode", object),
        ("skin", skinned),
        ("modifier stack", stacked),
    ]
}

/// A context themed and with the fonts of the window.
fn themed() -> egui::Context {
    let ctx = egui::Context::default();
    crate::apply_theme(&ctx);
    ctx
}

fn input(width: f32, height: f32) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width, height),
        )),
        ..Default::default()
    }
}

/// Grids and wrapped rows settle over a few frames; the last one counts.
const FRAMES: usize = 4;

/// One frame with no renderer: its texture uploads are dropped.
fn frame(ctx: &egui::Context, width: f32, height: f32, run: impl FnMut(&mut egui::Ui)) {
    ctx.run_ui(input(width, height), run).textures_delta.clear();
}

/// How the Inspector's rows fit a panel `width` points wide.
fn inspector_fit(width: f32, session: &mut Session) -> InspectorFit {
    let ctx = themed();
    workspace::all_sections(&ctx);
    let mut fit = InspectorFit::default();
    for _ in 0..FRAMES {
        frame(&ctx, 1280.0, 800.0, |ui| {
            let style = ui.style().clone();
            fit = inspector_panel(&style)
                .exact_size(width)
                .show(ui, |ui| right(ui, session))
                .inner;
        });
    }
    fit
}

#[test]
fn every_inspector_row_fits_every_panel_width() {
    let start = *INSPECTOR_WIDTH.start();
    let end = *INSPECTOR_WIDTH.end();
    crate::with_each_font(|faces| {
        for (name, mut session) in sessions() {
            for width in [start, 300.0, end] {
                let fit = inspector_fit(width, &mut session);
                assert!(
                    fit.overflow < 0.5,
                    "{name}, {faces}: Inspector section {} is {:.1} points wider than a \
                     {width}-point panel; wrap its rows (horizontal_wrapped) or narrow them",
                    fit.section,
                    fit.overflow
                );
            }
        }
    });
}

/// A section with nothing to show, such as Bone in a model without bones,
/// leaves no second separator line.
#[test]
fn an_empty_inspector_section_draws_no_line() {
    let mut session = Session::new();
    assert!(session.skeleton.bones.is_empty());
    let ctx = themed();
    workspace::all_sections(&ctx);
    let mut lines = Vec::new();
    for _ in 0..FRAMES {
        let mut out = ctx.run_ui(input(320.0, 12000.0), |ui| {
            right(ui, &mut session);
        });
        out.textures_delta.clear();
        lines = out
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::LineSegment { points, .. }
                    if points[0].y == points[1].y && points[1].x - points[0].x > 200.0 =>
                {
                    Some(points[0].y)
                }
                _ => None,
            })
            .collect();
    }
    lines.sort_by(f32::total_cmp);
    assert!(lines.len() > 10, "{lines:?}");
    for pair in lines.windows(2) {
        assert!(pair[1] - pair[0] > 24.0, "two lines in a row: {pair:?}");
    }
}

/// Lay the window out at `width` by `height` and check that the docks tile
/// it: the Inspector against the right edge at an allowed width, the tool
/// options, viewport, and palette between the strip and the Inspector and
/// stacked without overlap, and no Inspector section wider than its panel.
fn check_docks(at: &str, width: f32, height: f32, session: &mut Session) {
    let ctx = themed();
    let mut docks = None;
    for _ in 0..FRAMES {
        frame(&ctx, width, height, |ui| {
            docks = Some(desktop(ui, session, |ui, _| {
                ui.allocate_space(ui.available_size());
            }));
        });
    }
    let docks = docks.unwrap();
    assert!(
        (docks.inspector.right() - width).abs() < 0.5,
        "{at}: the Inspector ends at {} instead of the window's edge",
        docks.inspector.right()
    );
    assert!(
        INSPECTOR_WIDTH.contains(&docks.inspector.width().round()),
        "{at}: the Inspector is {} points wide",
        docks.inspector.width()
    );
    for (dock, rect) in [
        ("viewport", docks.viewport),
        ("tool options", docks.tool_options),
        ("palette", docks.palette),
    ] {
        assert!(
            rect.left() >= docks.strip.right() - 0.5,
            "{at}: the {dock} starts at {} under the tool strip (ends {})",
            rect.left(),
            docks.strip.right()
        );
        assert!(
            rect.right() <= docks.inspector.left() + 0.5,
            "{at}: the {dock} reaches {} over the Inspector (starts {})",
            rect.right(),
            docks.inspector.left()
        );
    }
    assert!(
        docks.tool_options.bottom() <= docks.viewport.top() + 0.5
            && docks.viewport.bottom() <= docks.palette.top() + 0.5,
        "{at}: the tool options, viewport, and palette overlap"
    );
    assert!(
        docks.inspector_fit.overflow < 0.5,
        "{at}: Inspector section {} is {:.1} points wider than the panel",
        docks.inspector_fit.section,
        docks.inspector_fit.overflow
    );
}

/// The smallest window the layout is checked at.
const SMALL: (f32, f32) = (1024.0, 700.0);

#[test]
fn docks_tile_the_window() {
    crate::with_each_font(|faces| {
        for (width, height) in [SMALL, (1280.0, 800.0), (1920.0, 1080.0)] {
            for (name, mut session) in sessions() {
                check_docks(
                    &format!("{name} at {width}x{height}, {faces}"),
                    width,
                    height,
                    &mut session,
                );
            }
        }
    });
}

/// Every tool's options at the smallest window.
fn check_tool_options(at: &str) {
    let (width, height) = SMALL;
    for tool in Tool::ALL {
        let mut session = Session::new();
        session.tool = tool;
        check_docks(
            &format!("{} tool at {width}x{height}, {at}", tool.name()),
            width,
            height,
            &mut session,
        );
    }
}

#[test]
fn every_tool_option_row_fits_a_small_window() {
    crate::with_each_font(check_tool_options);
}

/// A translated label is often longer than the English one.
#[test]
fn every_language_fits_the_inspector() {
    in_every_language(|problems| {
        let start = *INSPECTOR_WIDTH.start();
        for (name, mut session) in sessions() {
            let fit = inspector_fit(start, &mut session);
            for (section, past) in &fit.wide {
                problems.push(format!(
                    "{name}: Inspector section {section} is {past:.1} points wider than a \
                     {start}-point panel; shorten the translation or wrap the row"
                ));
            }
            if fit.wide.is_empty() && fit.overflow >= 0.5 {
                problems.push(format!(
                    "{name}: the Inspector is {:.1} points wider than a {start}-point panel",
                    fit.overflow
                ));
            }
        }
    });
}

#[test]
fn every_language_fits_a_small_window() {
    in_every_language(|_| check_tool_options(crate::i18n::current().code));
}

#[test]
fn every_tool_has_its_own_key() {
    // The mode keys (T R G) and the Object mode turns (X Y Z).
    let reserved = [
        egui::Key::T,
        egui::Key::R,
        egui::Key::G,
        egui::Key::X,
        egui::Key::Y,
        egui::Key::Z,
    ];
    let mut seen = Vec::new();
    for tool in Tool::ALL {
        let key = tool.key();
        assert!(!reserved.contains(&key), "{} takes {key:?}", tool.name());
        assert!(!seen.contains(&key), "{} repeats {key:?}", tool.name());
        seen.push(key);
    }
}

/// One frame of the whole window with the given pointer events.
fn pointer_frame(ctx: &egui::Context, session: &mut Session, events: Vec<egui::Event>) {
    window_frame(ctx, session, 800.0, events);
}

/// One frame of the window `height` points tall; returns its AccessKit
/// nodes when the context has AccessKit on.
fn window_frame(
    ctx: &egui::Context,
    session: &mut Session,
    height: f32,
    events: Vec<egui::Event>,
) -> Vec<(egui::accesskit::NodeId, egui::accesskit::Node)> {
    session.clear_ui();
    let mut raw = input(1280.0, height);
    raw.events = events;
    let mut output = ctx.run_ui(raw, |ui| {
        desktop(ui, session, |ui, _| {
            ui.allocate_space(ui.available_size());
        });
    });
    output.textures_delta.clear();
    output
        .platform_output
        .accesskit_update
        .map(|update| update.nodes)
        .unwrap_or_default()
}

/// The middle of the name in object `index`'s row of the Objects tree.
fn row_point(session: &Session, index: usize) -> egui::Pos2 {
    let id = format!("object.visible.{index}");
    let check = session
        .ui_regions
        .iter()
        .find(|region| region.id == id)
        .unwrap_or_else(|| panic!("no row for object {index}"));
    egui::pos2(check.x + check.w + 30.0, check.y + check.h / 2.0)
}

/// A page in a browser reads only what was picked, so there is nothing to
/// type, and a button takes the file out again.
#[test]
fn a_picked_file_is_shown_and_can_be_taken_out() {
    use egui::accesskit::Role;
    let ctx = themed();
    ctx.enable_accesskit();
    let mut path = String::from("/Picked/3/eye.png");
    let mut draw = |events| {
        let mut raw = input(400.0, 100.0);
        raw.events = events;
        let mut output = ctx.run_ui(raw, |ui| {
            ui.horizontal_wrapped(|ui| {
                props::picked_file(ui, &mut path, "eye.png", 150.0, "", "Choose the PNG.");
            });
        });
        output.textures_delta.clear();
        let nodes = output.platform_output.accesskit_update.unwrap().nodes;
        let find = |role: Role, label: Option<&str>| {
            let mut nodes = nodes.iter().map(|(_, node)| node);
            nodes
                .find(|node| node.role() == role && (label.is_none() || node.label() == label))
                .cloned()
        };
        let field = find(Role::TextInput, None).expect("the field");
        assert!(field.is_disabled());
        (find(Role::Button, Some("Clear")), path.clone())
    };
    let (clear, _) = draw(vec![]);
    let bounds = clear
        .expect("a button that takes the file out")
        .bounds()
        .unwrap();
    let pos = egui::pos2(
        ((bounds.x0 + bounds.x1) / 2.0) as f32,
        ((bounds.y0 + bounds.y1) / 2.0) as f32,
    );
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    draw(vec![egui::Event::PointerMoved(pos)]);
    draw(vec![button(true)]);
    let (_, path) = draw(vec![button(false)]);
    assert_eq!(path, "");
    assert!(draw(vec![]).0.is_none(), "nothing to take out");
}

/// Press at `from`, move to `to` over several frames, and release there, as
/// a mouse drag does.
fn drag_in_window(ctx: &egui::Context, session: &mut Session, from: egui::Pos2, to: egui::Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    pointer_frame(ctx, session, vec![egui::Event::PointerMoved(from)]);
    pointer_frame(ctx, session, vec![button(from, true)]);
    for step in 1..=8 {
        let at = from + (to - from) * (step as f32 / 8.0);
        pointer_frame(ctx, session, vec![egui::Event::PointerMoved(at)]);
    }
    pointer_frame(ctx, session, vec![button(to, false)]);
    for _ in 0..FRAMES {
        pointer_frame(ctx, session, vec![]);
    }
}

#[test]
fn dragging_a_row_of_the_objects_tree_reparents_and_dropping_below_unparents() {
    let mut session = Session::new();
    session.objects[0].name = "House".into();
    session.objects[0].cells = [((0, 0, 0), 1u8)].into_iter().collect();
    for name in ["Door", "Lamp"] {
        session
            .add_object(Some(name), [4, 0, 0], None, false)
            .unwrap();
    }
    session.editor_mode = EditorMode::Object;
    let ctx = themed();
    for _ in 0..FRAMES {
        pointer_frame(&ctx, &mut session, vec![]);
    }
    let steps = session.undo_mark();
    // Lamp onto House: House becomes its parent, in one undo step.
    let (lamp, house) = (row_point(&session, 2), row_point(&session, 0));
    drag_in_window(&ctx, &mut session, lamp, house);
    assert_eq!(session.parent_indices(), vec![None, None, Some(0)]);
    assert_eq!(session.undo_mark(), steps + 1);
    // The tree now lists Lamp under House; dropping it below the rows
    // takes it out again.
    let lamp = row_point(&session, 2);
    let below = egui::pos2(lamp.x, row_point(&session, 1).y.max(lamp.y) + 60.0);
    drag_in_window(&ctx, &mut session, lamp, below);
    assert_eq!(session.parent_indices(), vec![None, None, None]);
    // A drag onto its own row changes nothing.
    let door = row_point(&session, 1);
    drag_in_window(&ctx, &mut session, door, door + egui::vec2(10.0, 2.0));
    assert_eq!(session.parent_indices(), vec![None, None, None]);
    assert_eq!(session.undo_mark(), steps + 2);
}

/// A window tall enough that the whole Inspector shows without scrolling.
const TALL: f32 = 6000.0;

/// Click the enabled button labelled `label` in the Inspector as a mouse
/// does, then let the window settle. Fails when no such button is drawn.
fn click_button(ctx: &egui::Context, session: &mut Session, label: &str) {
    use egui::accesskit::Role;
    ctx.enable_accesskit();
    let nodes = window_frame(ctx, session, TALL, vec![]);
    let bounds = nodes
        .iter()
        .find(|(_, node)| {
            matches!(node.role(), Role::Button | Role::CheckBox | Role::Switch)
                && node.label() == Some(label)
                && !node.is_disabled()
        })
        .and_then(|(_, node)| node.bounds())
        .unwrap_or_else(|| panic!("no enabled button {label:?}"));
    let at = egui::pos2(
        ((bounds.x0 + bounds.x1) / 2.0) as f32,
        ((bounds.y0 + bounds.y1) / 2.0) as f32,
    );
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    window_frame(ctx, session, TALL, vec![egui::Event::PointerMoved(at)]);
    window_frame(ctx, session, TALL, vec![button(true)]);
    window_frame(ctx, session, TALL, vec![button(false)]);
    for _ in 0..FRAMES {
        window_frame(ctx, session, TALL, vec![]);
    }
}

/// Settle the window before the first click.
fn settle_tall(ctx: &egui::Context, session: &mut Session) {
    workspace::all_sections(ctx);
    for _ in 0..FRAMES {
        window_frame(ctx, session, TALL, vec![]);
    }
}

/// The press on Regenerate leaves the script's field, which starts a check.
#[test]
fn regenerate_right_after_typing_runs_the_script() {
    let mut session = Session::new();
    session.replace_empty();
    let ctx = themed();
    ctx.enable_accesskit();
    settle_tall(&ctx, &mut session);
    let nodes = window_frame(&ctx, &mut session, TALL, vec![]);
    // The nearest field above the button.
    let button = nodes
        .iter()
        .find(|(_, node)| node.label() == Some("Regenerate"))
        .and_then(|(_, node)| node.bounds())
        .unwrap();
    let field = nodes
        .iter()
        .filter(|(_, node)| node.role() == egui::accesskit::Role::MultilineTextInput)
        .filter_map(|(_, node)| node.bounds())
        .filter(|bounds| bounds.y1 <= button.y0)
        .max_by(|a, b| a.y1.total_cmp(&b.y1))
        .unwrap();
    let at = egui::pos2(field.x0 as f32 + 20.0, field.y0 as f32 + 20.0);
    for pressed in [None, Some(true), Some(false)] {
        let event = pressed.map_or(egui::Event::PointerMoved(at), |pressed| {
            egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }
        });
        window_frame(&ctx, &mut session, TALL, vec![event]);
    }
    let text = "fill_box(0, 0, 0, 1, 1, 1, 4);".to_owned();
    window_frame(&ctx, &mut session, TALL, vec![egui::Event::Text(text)]);
    assert!(!session.active().script.source.is_empty());
    click_button(&ctx, &mut session, "Regenerate");
    let started = std::time::Instant::now();
    while session.script_running().is_some() && started.elapsed().as_secs() < 20 {
        session.poll_script();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(session.script_error, "");
    assert_eq!(session.active().cells.len(), 8);
}

#[test]
fn the_terrain_section_builds_the_ground_in_one_undo_step() {
    let mut session = Session::new();
    session.replace_empty();
    let ctx = themed();
    settle_tall(&ctx, &mut session);
    let steps = session.undo_mark();
    click_button(&ctx, &mut session, "Build terrain");
    assert!(!session.active().cells.is_empty(), "{}", session.status);
    assert_eq!(session.undo_mark(), steps + 1);
    session.undo();
    assert!(session.active().cells.is_empty());
}

#[test]
fn the_linked_instance_section_places_selects_and_frees_copies() {
    let mut session = Session::new();
    session.objects[0].cells = [((0, 0, 0), 3u8), ((0, 0, 1), 4)].into_iter().collect();
    session.editor_mode = EditorMode::Object;
    let ctx = themed();
    settle_tall(&ctx, &mut session);
    click_button(&ctx, &mut session, "Place linked copy");
    assert_eq!(session.objects.len(), 2, "{}", session.status);
    assert!(session.objects.iter().all(|o| o.link.is_some()));
    click_button(&ctx, &mut session, "Select instances");
    let mut chosen = session.object_selection.clone();
    chosen.sort();
    assert_eq!(chosen, vec![0, 1]);
    let active = session.selected;
    click_button(&ctx, &mut session, "Make independent");
    assert!(session.objects[active].link.is_none(), "{}", session.status);
    assert_eq!(session.objects[active].cells.len(), 2, "keeps its voxels");
}

#[test]
fn the_hierarchy_section_groups_and_snaps_the_selection() {
    let mut session = Session::new();
    session.objects[0].name = "House".into();
    session.objects[0].cells = [((1, 2, 3), 1u8)].into_iter().collect();
    session.editor_mode = EditorMode::Object;
    let ctx = themed();
    settle_tall(&ctx, &mut session);
    let steps = session.undo_mark();
    click_button(&ctx, &mut session, "Group selection");
    assert_eq!(session.objects.len(), 2, "{}", session.status);
    let group = session.parent_indices()[0].expect("House is grouped");
    assert!(session.objects[group].cells.is_empty());
    assert_eq!(session.undo_mark(), steps + 1);
    // Snap the house to the default grid of 4: its lowest corner lands on
    // a multiple of 4.
    session.select_object(0);
    click_button(&ctx, &mut session, "Snap to grid");
    let lowest = session.world_bounds().expect("house has cells").0;
    assert!(
        [lowest.0, lowest.1, lowest.2]
            .iter()
            .all(|v| v.rem_euclid(4) == 0),
        "{lowest:?}: {}",
        session.status
    );
    // Ungroup on the group gives the house back and removes the empty group.
    let group = session.parent_indices()[0].expect("still grouped");
    session.select_object(group);
    click_button(&ctx, &mut session, "Ungroup");
    assert_eq!(session.objects.len(), 1, "{}", session.status);
    assert_eq!(session.parent_indices(), vec![None]);
}

#[test]
fn the_scatter_copies_section_previews_and_places_copies_in_one_undo_step() {
    let mut session = Session::new();
    session.objects[0].cells = [((0, 0, 0), 3u8), ((0, 0, 1), 4)].into_iter().collect();
    session.editor_mode = EditorMode::Object;
    let ctx = themed();
    settle_tall(&ctx, &mut session);
    click_button(&ctx, &mut session, "Preview");
    assert!(session.instance_scatter.preview);
    let planned = session.instance_scatter.preview_boxes().len();
    assert!(planned > 0, "{}", session.status);
    let steps = session.undo_mark();
    click_button(&ctx, &mut session, "Scatter");
    assert_eq!(session.objects.len(), 1 + planned, "{}", session.status);
    assert_eq!(session.undo_mark(), steps + 1);
    click_button(&ctx, &mut session, "Brush");
    assert!(session.instance_scatter.brush);
}

#[test]
fn the_clips_timeline_moves_the_playhead_and_play_starts_the_clip() {
    let mut session = Session::new();
    crate::remote::apply(
        &mut session,
        "rig.add",
        &serde_json::json!({"name": "arm", "pivot": [0, 0, 0]}),
    )
    .unwrap();
    session.add_clip("wave").unwrap();
    let key = |time: f32, z: f32| crate::rig::ClipKey {
        time,
        rotation: Some(glam::Quat::from_rotation_z(z).to_array()),
        translation: None,
        scale: [1.0, 1.0, 1.0],
    };
    session
        .set_clip_keys("wave", "arm", vec![key(0.0, 0.0), key(2.0, 1.0)])
        .unwrap();
    session.selected_clip = Some(0);
    let ctx = themed();
    settle_tall(&ctx, &mut session);
    let strip = session
        .ui_regions
        .iter()
        .find(|region| region.id == "clip.timeline")
        .expect("the timeline is drawn")
        .clone();
    // Press clear of the key marks and drag to the middle of the strip:
    // about 1 s of the 2 s clip, with the arm half turned.
    let y = strip.y + strip.h / 2.0;
    let from = egui::pos2(strip.x + 30.0, y);
    let to = egui::pos2(strip.x + strip.w / 2.0, y);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    window_frame(
        &ctx,
        &mut session,
        TALL,
        vec![egui::Event::PointerMoved(from)],
    );
    window_frame(&ctx, &mut session, TALL, vec![button(from, true)]);
    for step in 1..=6 {
        let at = from + (to - from) * (step as f32 / 6.0);
        window_frame(
            &ctx,
            &mut session,
            TALL,
            vec![egui::Event::PointerMoved(at)],
        );
    }
    window_frame(&ctx, &mut session, TALL, vec![button(to, false)]);
    assert!(
        (session.clip_time - 1.0).abs() < 0.1,
        "playhead at {}",
        session.clip_time
    );
    assert!(session.pose.contains_key("arm"));
    click_button(&ctx, &mut session, "Play");
    assert!(session.playback.playing);
    click_button(&ctx, &mut session, "Pause");
    assert!(!session.playback.playing);
}

#[test]
fn a_key_mark_on_the_timeline_is_picked_dragged_and_deleted() {
    let mut session = Session::new();
    crate::remote::apply(
        &mut session,
        "rig.add",
        &serde_json::json!({"name": "arm", "pivot": [0, 0, 0]}),
    )
    .unwrap();
    session.add_clip("wave").unwrap();
    let key = |time: f32| crate::rig::ClipKey {
        time,
        rotation: Some(glam::Quat::from_rotation_z(time).to_array()),
        translation: None,
        scale: [1.0, 1.0, 1.0],
    };
    session
        .set_clip_keys("wave", "arm", vec![key(0.0), key(1.0), key(2.0)])
        .unwrap();
    session.selected_clip = Some(0);
    let ctx = themed();
    settle_tall(&ctx, &mut session);
    let strip = session
        .ui_regions
        .iter()
        .find(|region| region.id == "clip.timeline")
        .unwrap()
        .clone();
    // The marks sit on the track line, 6 points in from either end of the
    // strip and 13 down from its top.
    let (left, width) = (strip.x + 6.0, strip.w - 12.0);
    let at = |time: f32| egui::pos2(left + width * time / 2.0, strip.y + 13.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    // A click on the middle mark picks it and moves the playhead there.
    window_frame(
        &ctx,
        &mut session,
        TALL,
        vec![egui::Event::PointerMoved(at(1.0))],
    );
    window_frame(&ctx, &mut session, TALL, vec![button(at(1.0), true)]);
    window_frame(&ctx, &mut session, TALL, vec![button(at(1.0), false)]);
    assert_eq!(session.selected_key, Some(1.0));
    assert_eq!(session.clip_time, 1.0);
    // Drag it to 1.5 s: one undo step on release.
    let steps = session.undo_mark();
    window_frame(&ctx, &mut session, TALL, vec![button(at(1.0), true)]);
    for step in 1..=6 {
        let pos = at(1.0 + 0.5 * step as f32 / 6.0);
        window_frame(
            &ctx,
            &mut session,
            TALL,
            vec![egui::Event::PointerMoved(pos)],
        );
    }
    window_frame(&ctx, &mut session, TALL, vec![button(at(1.5), false)]);
    for _ in 0..FRAMES {
        window_frame(&ctx, &mut session, TALL, vec![]);
    }
    let times: Vec<f32> = session.clips[0].tracks[0]
        .keys
        .iter()
        .map(|k| k.time)
        .collect();
    assert_eq!(times.len(), 3);
    assert!((times[1] - 1.5).abs() < 0.02, "{times:?}");
    assert_eq!(session.undo_mark(), steps + 1);
    // Delete key removes the picked one.
    click_button(&ctx, &mut session, "Delete key");
    assert_eq!(
        session.clips[0].tracks[0].keys.len(),
        2,
        "{}",
        session.status
    );
}

#[test]
fn the_reach_button_puts_the_selected_foot_on_its_target() {
    let mut session = crate::state::ik::tests::leg("", 10.0, 0.0);
    session.selected_bone = session.skeleton.index_of("foot");
    let ctx = themed();
    settle_tall(&ctx, &mut session);
    // A newly selected bone starts with its target at its own joint.
    assert_eq!(session.reach.bone, session.skeleton.index_of("foot"));
    assert_eq!(session.reach.target, [0.0, 0.0, 0.0]);
    session.reach.target = [3.0, 0.0, 2.0];
    session.reach.use_pole = true;
    session.reach.pole = [10.0, 0.0, 5.0];
    let steps = session.undo_mark();
    click_button(&ctx, &mut session, "Reach");
    let foot = session.skeleton.index_of("foot").unwrap();
    let joints = crate::rig::posed_joints(&session.skeleton, &session.pose).unwrap();
    assert!((joints[foot].0 - glam::Vec3::new(3.0, 0.0, 2.0)).length() < 1e-3);
    assert_eq!(session.undo_mark(), steps + 1);
}

#[test]
fn the_walk_cycle_button_keys_a_walk_for_the_guessed_feet() {
    let mut session = crate::state::walk::tests::biped(10.0, 4.0);
    let ctx = themed();
    settle_tall(&ctx, &mut session);
    assert_eq!(session.walk.left, "l_foot");
    assert_eq!(session.walk.right, "r_foot");
    click_button(&ctx, &mut session, "Walk cycle");
    let steps = session.undo_mark();
    click_button(&ctx, &mut session, "Generate walk");
    assert_eq!(session.undo_mark(), steps + 1);
    assert_eq!(session.clips.len(), 1);
    assert_eq!(session.clips[0].name, "walk");
    assert_eq!(session.clips[0].tracks.len(), 7);
    assert_eq!(session.selected_clip, Some(0));
}

#[test]
fn the_export_budget_box_turns_the_budget_on_and_off() {
    let mut session = Session::new();
    let ctx = themed();
    settle_tall(&ctx, &mut session);
    assert!(session.export_budget.is_none());
    click_button(&ctx, &mut session, "Budget");
    assert_eq!(
        session.export_budget,
        crate::export::profile::Profile::builtin("mobile")
            .unwrap()
            .budget
    );
    click_button(&ctx, &mut session, "Strict");
    assert!(session.export_budget.as_ref().unwrap().strict);
    click_button(&ctx, &mut session, "Budget");
    assert!(session.export_budget.is_none());
}

#[test]
fn the_project_section_builds_the_stale_outputs() {
    let dir = std::env::temp_dir().join(format!("froxel-project-panel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut source = Session::new();
    source.write_vox(&dir.join("demo.vox")).unwrap();
    std::fs::write(
        dir.join(crate::project::FILE_NAME),
        serde_json::json!({"version": 1, "outputs": [
            {"name": "demo", "tool": "export_mesh", "source": "demo.vox", "args": {"path": "demo.glb"}}
        ]})
        .to_string(),
    )
    .unwrap();
    let mut session = Session::new();
    session.open_project(&dir);
    let ctx = themed();
    settle_tall(&ctx, &mut session);
    click_button(&ctx, &mut session, "Build 1 stale");
    assert!(dir.join("demo.glb").is_file(), "{}", session.status);
    assert_eq!(session.project.as_ref().unwrap().status["stale"], 0);
    assert_eq!(session.status, "Built 1 outputs.");
    click_button(&ctx, &mut session, "Close");
    assert!(session.project.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Use the same navigation targets as a connected editor. A normal window
/// must allow reaching the controls without opening the continuous list.
#[test]
fn workspace_tabs_drive_the_real_inspector() {
    let ctx = themed();
    let mut s = Session::new();
    let click = |s: &mut Session, id: &str| {
        for _ in 0..FRAMES {
            pointer_frame(&ctx, s, vec![]);
        }
        let (_, (x, y)) = s
            .ui_click_target(&serde_json::json!({"id":id}))
            .unwrap()
            .unwrap();
        let pos = egui::pos2(x, y);
        pointer_frame(&ctx, s, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            pointer_frame(
                &ctx,
                s,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        for _ in 0..FRAMES {
            pointer_frame(&ctx, s, vec![]);
        }
    };
    click(&mut s, "workspace.scene");
    assert!(s.editor_mode == EditorMode::Object);
    click(&mut s, "workspace.model");
    click(&mut s, "inspector.generate");
    assert!(!s.ui_regions.iter().any(|r| r.id == "object.mirror.x"));
    click(&mut s, "section.terrain::terrain");
    click(&mut s, "workspace.render");
    assert!(s.render_mode == RenderMode::Render);
    click(&mut s, "workspace.animate");
    assert!(s.render_mode == RenderMode::Edit);
    click(&mut s, "workspace.sprites");
    assert!(s.sprites_open);
}
