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

#[test]
fn every_inspector_row_fits_every_panel_width() {
    let start = *INSPECTOR_WIDTH.start();
    let end = *INSPECTOR_WIDTH.end();
    for (name, mut session) in sessions() {
        for width in [start, 300.0, end] {
            let ctx = themed();
            let mut fit = InspectorFit::default();
            for _ in 0..FRAMES {
                frame(&ctx, 1280.0, 800.0, |ui| {
                    let style = ui.style().clone();
                    fit = inspector_panel(&style)
                        .exact_size(width)
                        .show(ui, |ui| right(ui, &mut session))
                        .inner;
                });
            }
            assert!(
                fit.overflow < 0.5,
                "{name}: Inspector section {} is {:.1} points wider than a {width}-point panel; \
                 wrap its rows (horizontal_wrapped) or narrow them",
                fit.section,
                fit.overflow
            );
        }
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
    for (width, height) in [SMALL, (1280.0, 800.0), (1920.0, 1080.0)] {
        for (name, mut session) in sessions() {
            check_docks(
                &format!("{name} at {width}x{height}"),
                width,
                height,
                &mut session,
            );
        }
    }
}

#[test]
fn every_tool_option_row_fits_a_small_window() {
    for tool in Tool::ALL {
        let mut session = Session::new();
        session.tool = tool;
        let (width, height) = SMALL;
        check_docks(
            &format!("{} tool at {width}x{height}", tool.name()),
            width,
            height,
            &mut session,
        );
    }
}

/// The layout checks in every interface language: a translated label is
/// often longer than the English one. Each language runs on this thread
/// only (`i18n::set_for_this_thread`).
#[test]
fn every_language_fits_the_inspector_and_a_small_window() {
    let mut problems = Vec::new();
    for language in &crate::i18n::LANGUAGES[1..] {
        crate::i18n::set_for_this_thread(language.code);
        let start = *INSPECTOR_WIDTH.start();
        for (name, mut session) in sessions() {
            let ctx = themed();
            let mut fit = InspectorFit::default();
            for _ in 0..FRAMES {
                frame(&ctx, 1280.0, 800.0, |ui| {
                    let style = ui.style().clone();
                    fit = inspector_panel(&style)
                        .exact_size(start)
                        .show(ui, |ui| right(ui, &mut session))
                        .inner;
                });
            }
            if fit.overflow >= 0.5 {
                problems.push(format!(
                    "{}: {name}: Inspector section {} is {:.1} points wider than a {start}-point \
                     panel; shorten the translation or wrap the row",
                    language.code, fit.section, fit.overflow
                ));
            }
        }
        if !problems.is_empty() {
            continue;
        }
        for tool in Tool::ALL {
            let mut session = Session::new();
            session.tool = tool;
            let (width, height) = SMALL;
            check_docks(
                &format!(
                    "{}: {} tool at {width}x{height}",
                    language.code,
                    tool.name()
                ),
                width,
                height,
                &mut session,
            );
        }
    }
    crate::i18n::set_for_this_thread("en");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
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
