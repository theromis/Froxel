//! Tool buttons and the generator form.

use egui::{RichText, Ui};

use super::*;

/// Edge of a strip button, and the space between buttons.
pub(super) const STRIP_ICON: f32 = 32.0;
const STRIP_GAP: f32 = 4.0;

/// The strip's tools and their names; the key is [`Tool::key`].
pub(super) const TOOLS: [(Tool, &str); 14] = [
    (Tool::Brush, tr_mark!("Brush")),
    (Tool::Line, tr_mark!("Line")),
    (Tool::Circle, tr_mark!("Circle")),
    (Tool::Square, tr_mark!("Square")),
    (Tool::Box, tr_mark!("Box")),
    (Tool::Face, tr_mark!("Face")),
    (Tool::Generator, tr_mark!("Generator")),
    (Tool::Tube, tr_mark!("Tube")),
    (Tool::Strand, tr_mark!("Strand")),
    (Tool::Sculpt, tr_mark!("Sculpt")),
    (Tool::Mutator, tr_mark!("Mutator")),
    (Tool::Marquee, tr_mark!("Marquee")),
    (Tool::BoxSelect, tr_mark!("Box Select")),
    (Tool::FloodSelect, tr_mark!("Flood")),
];

/// The tool strip: one column of tool icons, then the Add, Remove, and
/// Paint modes. Their settings are in [`options`].
pub(super) fn strip(ui: &mut Ui, session: &mut Session) {
    let size = STRIP_ICON;
    ui.spacing_mut().item_spacing = egui::vec2(STRIP_GAP, STRIP_GAP);
    for (tool, label) in TOOLS {
        let shown = crate::i18n::tr(label);
        let tip = format!("{shown} ({})", tool.key().name());
        let on = session.tool == tool;
        let resp = ui
            .add_sized(
                [size, size],
                egui::Button::new("")
                    .min_size(egui::vec2(size, size))
                    .selected(on),
            )
            .on_hover_text(tip);
        crate::icons::paint_tool(ui, &resp, tool, on);
        let rect = resp.rect;
        let clicked = resp.clicked();
        let id = format!("tool.{}", label.to_ascii_lowercase().replace(' ', "-"));
        session.note_ui(&id, shown, rect, UiAction::Tool(tool));
        if clicked {
            session.tool = tool;
        }
    }

    ui.separator();
    for (name, key, mode) in [
        (tr_mark!("Add"), "T", ToolMode::Add),
        (tr_mark!("Remove"), "R", ToolMode::Remove),
        (tr_mark!("Paint"), "G", ToolMode::Paint),
    ] {
        let shown = crate::i18n::tr(name);
        let on = session.tool_mode == mode;
        let resp = ui
            .add_sized(
                [size, size],
                egui::Button::new("")
                    .min_size(egui::vec2(size, size))
                    .selected(on),
            )
            .on_hover_text(format!("{shown} ({key})"));
        crate::icons::paint(ui, &resp, crate::icons::mode(mode), on);
        let rect = resp.rect;
        let clicked = resp.clicked();
        session.note_ui(
            &format!("mode.{}", name.to_ascii_lowercase()),
            shown,
            rect,
            UiAction::Mode(mode),
        );
        if clicked {
            session.tool_mode = mode;
        }
    }
}

/// Settings of the current tool, laid out in a row that wraps.
pub(super) fn options(ui: &mut Ui, session: &mut Session) {
    ui.label(RichText::new(crate::i18n::tr(session.tool.name())).strong());
    ui.separator();

    if !matches!(
        session.tool,
        Tool::Face | Tool::Generator | Tool::Tube | Tool::Sculpt | Tool::Strand
    ) {
        op_slider(ui, session, SliderTarget::BrushSize);
        segment(
            ui,
            &mut session.brush_shape,
            &[
                (tr!("Square"), BrushShape::Square),
                (tr!("Circle"), BrushShape::Circle),
            ],
        );
        let mut dim = session.brush_3d;
        row(ui, |ui| {
            if ui.selectable_label(!dim, "2D").clicked() {
                dim = false;
            }
            if ui.selectable_label(dim, "3D").clicked() {
                dim = true;
            }
        });
        session.brush_3d = dim;
        let n = session.brush_cell_count();
        let edge = session.brush_size;
        let summary = if session.brush_3d {
            trf!("{0} × {0} × {0}  ({1} cells)", edge, n)
        } else {
            trf!("{0} × {0}  ({1} cells, on face plane)", edge, n)
        };
        ui.add(
            egui::Label::new(RichText::new(summary).small().monospace().color(DIM))
                .wrap_mode(egui::TextWrapMode::Extend),
        );
    }
    if matches!(
        session.tool,
        Tool::Line | Tool::Circle | Tool::Square | Tool::Box | Tool::Mutator
    ) {
        ui.separator();
    }

    match session.tool {
        Tool::Line => {
            segment(
                ui,
                &mut session.line_mode,
                &[
                    (tr!("Straight"), LineMode::Straight),
                    (tr!("Project"), LineMode::Project),
                ],
            );
        }
        Tool::Circle => {
            row(ui, |ui| {
                ui.toggle_value(&mut session.circle_fill, tr!("Fill"));
                ui.toggle_value(&mut session.circle_even, tr!("Even"));
            });
        }
        Tool::Square => {
            row(ui, |ui| {
                ui.toggle_value(&mut session.square_fill, tr!("Fill"));
                ui.toggle_value(&mut session.square_even, tr!("Even"));
            });
        }
        Tool::Box => {
            ui.toggle_value(&mut session.box_fill, tr!("Fill"));
        }
        Tool::Face => {
            ui.label(RichText::new(tr!("Extrude")).small().color(DIM));
            segment(
                ui,
                &mut session.face_extrude,
                &[
                    (tr!("Color"), FaceExtrude::Color),
                    (tr!("Geometry"), FaceExtrude::Geometry),
                ],
            );
            ui.label(RichText::new(tr!("With")).small().color(DIM));
            segment(
                ui,
                &mut session.face_with,
                &[
                    (tr!("Geometry"), FaceWith::Geometry),
                    (tr!("Palette"), FaceWith::Palette),
                ],
            );
            ui.label(RichText::new(tr!("Connectivity")).small().color(DIM));
            let mut eight = session.face_eight;
            row(ui, |ui| {
                if ui.selectable_label(!eight, tr!("4-side")).clicked() {
                    eight = false;
                }
                if ui.selectable_label(eight, tr!("8-side")).clicked() {
                    eight = true;
                }
            });
            session.face_eight = eight;
        }
        Tool::Generator => {
            op_combo(ui, session, "generate", "kind", |kind| {
                crate::i18n::tr(GeneratorKind::from_key(kind).map_or(kind, GeneratorKind::name))
            });
            generator(ui, session);
        }
        Tool::Tube => tube(ui, session),
        Tool::Strand => strand(ui, session),
        Tool::Sculpt => sculpt(ui, session),
        Tool::Mutator => {
            row(ui, |ui| {
                ui.add_enabled_ui(false, |ui| {
                    let mut foliage = 0;
                    egui::ComboBox::from_id_salt("mutator")
                        .selected_text(tr!("Foliage"))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut foliage, 0, tr!("Foliage"));
                        });
                });
            });
            ui.label(RichText::new(tr!("Seed color")).small().color(DIM));
            op_slider(ui, session, SliderTarget::FoliageSeed);
            if ui.button(tr!("Use active palette slot")).clicked() {
                session.foliage_seed = session.active_slot as i32;
            }
            op_slider(ui, session, SliderTarget::FoliageDensity);
        }
        _ => {}
    }
    ui.separator();
    viewport_mirror(ui, &mut session.edit.viewport_mirror);
}

/// Mirror of the brush and shape tools: every cell a stroke writes is
/// written again across a plane, as MCP `set_voxels` and the fills do with
/// `mirror`.
fn viewport_mirror(ui: &mut Ui, field: &mut crate::state::MirrorField) {
    row(ui, |ui| {
        ui.toggle_value(&mut field.on, tr!("Mirror"))
            .on_hover_text(tr!("Write every cell of a stroke again across a plane, so one stroke edits both sides (MCP mirror on set_voxels and the fills). The plane is the active object's centre unless At gives it."));
        ui.add_enabled_ui(field.on, |ui| {
            egui::ComboBox::from_id_salt("viewport-mirror")
                .width(40.0)
                .selected_text(["X", "Y", "Z"][field.axis.min(2)])
                .show_ui(ui, |ui| {
                    for (index, name) in ["X", "Y", "Z"].iter().enumerate() {
                        ui.selectable_value(&mut field.axis, index, *name);
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut field.at)
                    .hint_text(tr!("centre"))
                    .desired_width(50.0),
            )
            .on_hover_text(tr!("The plane's coordinate along the axis in local cells, a multiple of 0.5; empty is the middle of the object's bounds."));
        });
    });
}

/// The Tube tool: MCP `fill_tube` by drag. A drag runs a tube from the
/// start radius to the end radius. With Chain each drag adds a point to one
/// tube, smoothed through all of them, until Finish. Remove carves it.
fn tube(ui: &mut Ui, session: &mut Session) {
    // Labels, ranges, and tooltips are fill_tube's schema (ops::prop_ui).
    let tool = "fill_tube";
    op_slider_as(ui, session, tr!("Start"), SliderTarget::TubeStart);
    op_slider_as(ui, session, tr!("End"), SliderTarget::TubeEnd);
    op_slider(ui, session, SliderTarget::TubeAspect);
    op_slider(ui, session, SliderTarget::TubeRoll);
    row(ui, |ui| {
        op_toggle(ui, session, tool, "profile");
        op_toggle(ui, session, tool, "caps");
    });
    row(ui, |ui| {
        op_toggle(ui, session, tool, "curve");
        let chain = session.tube_chain;
        ui.toggle_value(&mut session.tube_chain, tr!("Chain"))
            .on_hover_text(tr!("Each drag adds a point to one tube"));
        if chain && !session.tube_chain {
            session.finish_tube();
        }
    });
    if session.tube_chain {
        let points = session.tube_points.len();
        ui.add_enabled_ui(points > 0, |ui| {
            if ui.button(trf!("Finish ({0} points)", points)).clicked() {
                session.finish_tube();
            }
        });
    }
    ui.separator();
    op_choice(ui, session, tool, "pattern", Some(tr!("Solid")));
    let pattern = session.op_arg(tool, "pattern");
    if !pattern.is_null() {
        slider_i32(
            ui,
            session,
            tr!("Second slot"),
            SliderTarget::TubeSecond,
            1..=255,
        );
    }
    match pattern.as_str() {
        Some("rings") => op_slider(ui, session, SliderTarget::TubePeriod),
        Some("stripes") => op_slider(ui, session, SliderTarget::TubeSectors),
        _ => {}
    }
}

/// The Strand tool: MCP `add_strand` by clicks, and `edit_strand` on the
/// selected strand. The section and colours apply to the selected strand
/// as they change, and to the next one placed.
fn strand(ui: &mut Ui, session: &mut Session) {
    // Labels, ranges, and tooltips are add_strand's schema (ops::prop_ui).
    let tool = "add_strand";
    op_slider(ui, session, SliderTarget::StrandWidth);
    op_slider(ui, session, SliderTarget::StrandThickness);
    op_slider(ui, session, SliderTarget::StrandStep);
    row(ui, |ui| op_toggle(ui, session, tool, "curve"));
    op_choice(ui, session, tool, "pattern", Some(tr!("Solid")));
    let pattern = session.op_arg(tool, "pattern");
    if !pattern.is_null() {
        row(ui, |ui| {
            ui.label(tr!("Slots"));
            ui.add(
                egui::TextEdit::singleline(&mut session.strand_tool.slots)
                    .desired_width(96.0)
                    .hint_text("2 3 4"),
            )
            .on_hover_text(tr!("Palette indices of the pattern, base to tip"));
        });
        match pattern.as_str() {
            Some("rings") => op_slider(ui, session, SliderTarget::StrandPeriod),
            Some("random") => {
                let mut seed = session.op_arg(tool, "seed").as_i64().unwrap_or(0);
                row(ui, |ui| {
                    ui.label(tr!("Seed"));
                    if ui
                        .add(egui::DragValue::new(&mut seed).range(0..=u32::MAX as i64))
                        .on_hover_text(tr!("Seed of the random pattern"))
                        .changed()
                    {
                        session.set_op_arg(tool, "seed", Some(seed.into()));
                    }
                });
            }
            _ => {}
        }
    }
    ui.separator();
    let placing = session.strand_tool.placing.len();
    if placing > 0 {
        ui.label(
            RichText::new(trf!("{0} points placed", placing))
                .small()
                .color(DIM),
        );
        row(ui, |ui| {
            if ui
                .add_enabled(placing >= 2, egui::Button::new(tr!("Finish")))
                .on_hover_text(tr!("Add the strand (Enter)"))
                .clicked()
            {
                session.finish_strand();
            }
            if ui
                .button(tr!("Cancel"))
                .on_hover_text(tr!("Drop the points (Esc)"))
                .clicked()
            {
                session.cancel_strand();
            }
        });
    } else if let Some(index) = session.strand_tool.selected {
        ui.label(
            RichText::new(trf!(
                "Strand {0} of {1}",
                index + 1,
                session.active().strands.len()
            ))
            .small()
            .color(DIM),
        );
        row(ui, |ui| {
            if ui
                .button(tr!("Use color"))
                .on_hover_text(tr!("Give the strand the active palette slot"))
                .clicked()
            {
                session.color_strand();
            }
            if ui
                .button(tr!("Delete"))
                .on_hover_text(tr!("Delete the selected point, or the strand (Delete)"))
                .clicked()
            {
                session.delete_strand_part();
            }
        });
    } else {
        ui.label(
            RichText::new(tr!("Click points on a surface; click a strand to edit it."))
                .small()
                .color(DIM),
        );
    }
    let down = ui.input(|input| input.pointer.any_down());
    session.sync_strand_panel(down);
}

/// The Sculpt tool: MCP `brush` by drag. A drag lays dabs on the surface
/// under the pointer, half a radius apart; Grab pulls the pressed point
/// along the drag in the view plane. The stroke is one undo step.
fn sculpt(ui: &mut Ui, session: &mut Session) {
    row(ui, |ui| {
        for (name, op, tip) in SCULPT_OPS {
            ui.selectable_value(&mut session.sculpt.op, op, crate::i18n::tr(name))
                .on_hover_text(crate::i18n::tr(tip));
        }
    });
    let brush = &mut session.sculpt;
    row(ui, |ui| {
        prop_label(ui, "brush", "radius");
        prop_slider(ui, "brush", "radius", &mut brush.radius);
    });
    row(ui, |ui| {
        prop_label(ui, "brush", "strength");
        prop_slider(ui, "brush", "strength", &mut brush.strength);
    });
    row(ui, |ui| {
        ui.label(RichText::new(tr!("Falloff")).small().color(DIM))
            .on_hover_text(tr!("How a dab fades from its centre to its radius"));
        for (index, name) in [tr!("Smooth"), tr!("Linear"), tr!("Constant")]
            .into_iter()
            .enumerate()
        {
            ui.selectable_value(&mut brush.falloff, index, name);
        }
    });
    row(ui, |ui| {
        ui.label(RichText::new(tr!("Only")).small().color(DIM))
            .on_hover_text(tr!(
                "Palette slots the brush may change, such as 3, 4; empty changes every slot"
            ));
        ui.add(
            egui::TextEdit::singleline(&mut brush.only)
                .hint_text(tr!("all slots"))
                .desired_width(80.0),
        );
    });
}

/// The Generator tool's options for its kind: MCP `generate` arguments in
/// `op_args`, drawn from the schema.
pub(super) fn generator(ui: &mut Ui, session: &mut Session) {
    let kind = session.op_arg("generate", "kind");
    let kind = kind
        .as_str()
        .and_then(GeneratorKind::from_key)
        .unwrap_or(GeneratorKind::Ellipsoid);
    let axis = |ui: &mut Ui, session: &mut Session| {
        prop_label(ui, "generate", "axis");
        op_choice(ui, session, "generate", "axis", None);
    };
    match kind {
        GeneratorKind::Ellipsoid => {
            ui.label(
                RichText::new(tr!("(shape derives from bounds)"))
                    .small()
                    .color(DIM),
            );
        }
        GeneratorKind::RoundedBox => op_slider(ui, session, SliderTarget::RoundRadius),
        GeneratorKind::Cylinder => axis(ui, session),
        GeneratorKind::Cone | GeneratorKind::Pyramid => {
            axis(ui, session);
            prop_label(ui, "generate", "apex");
            op_choice(ui, session, "generate", "apex", None);
        }
        GeneratorKind::Wedge => {
            axis(ui, session);
            prop_label(ui, "generate", "apex");
            op_choice(ui, session, "generate", "apex", None);
            prop_label(ui, "generate", "slope");
            op_choice(ui, session, "generate", "slope", Some(tr!("Auto")));
        }
        GeneratorKind::Prism => {
            axis(ui, session);
            op_slider(ui, session, SliderTarget::PrismSides);
        }
        GeneratorKind::Torus => {
            axis(ui, session);
            op_slider(ui, session, SliderTarget::TorusTube);
        }
        GeneratorKind::Perlin => {
            for target in [
                SliderTarget::NoiseScale,
                SliderTarget::NoiseThreshold,
                SliderTarget::NoiseOctaves,
                SliderTarget::NoiseSeed,
                SliderTarget::PerlinLo,
                SliderTarget::PerlinHi,
            ] {
                op_slider(ui, session, target);
            }
        }
        GeneratorKind::Tree => {
            axis(ui, session);
            for target in [
                SliderTarget::TreeDepth,
                SliderTarget::TreeWildness,
                SliderTarget::TreeTrunk,
                SliderTarget::TreeLeaf,
                SliderTarget::TreeSeed,
            ] {
                op_slider(ui, session, target);
            }
        }
        GeneratorKind::Helix => {
            axis(ui, session);
            for target in [
                SliderTarget::HelixTurns,
                SliderTarget::HelixRadius,
                SliderTarget::HelixTube,
            ] {
                op_slider(ui, session, target);
            }
            op_toggle(ui, session, "generate", "clockwise");
        }
        GeneratorKind::Conifer => {
            axis(ui, session);
            for target in [
                SliderTarget::ConiferTiers,
                SliderTarget::ConiferRagged,
                SliderTarget::ConiferClump,
                SliderTarget::ConiferTrunk,
                SliderTarget::ConiferCrown,
                SliderTarget::ConiferNeedle,
                SliderTarget::ConiferSeed,
            ] {
                op_slider(ui, session, target);
            }
        }
    }
    // A closed kind can be a shell, open at the ends of its axis.
    if kind.is_closed() {
        op_slider(ui, session, SliderTarget::GenWall);
        if session.op_arg("generate", "wall").as_f64().unwrap_or(0.0) > 0.0 {
            if matches!(kind, GeneratorKind::Ellipsoid | GeneratorKind::RoundedBox) {
                axis(ui, session);
            }
            prop_label(ui, "generate", "open");
            op_choice(ui, session, "generate", "open", None);
        }
    }
}
