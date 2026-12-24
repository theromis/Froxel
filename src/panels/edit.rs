//! Inspector sections of the whole-object edits: Split object (MCP
//! `split_object`), Clear object (MCP `clear_object`), Recolor (MCP
//! `recolor`), Intersect (the fills' `mode: "intersect"`), Surface
//! stroke (MCP `surface_stroke`), Shell plates (MCP `shell_plates`),
//! Components (MCP `components`), De-terrace (MCP `deterrace`), Reduce
//! palette (MCP `reduce_palette`), Split parts (MCP `split_parts`), and Skin
//! (MCP `skin`).

use egui::{RichText, Ui};
use serde_json::json;

use super::{choice_label, grid_check, prop_check, prop_drag, prop_label, prop_slider};
use super::{row, section, DIM};
use crate::state::{EditorMode, Session, Tool, INTERSECT_SHAPES};

/// The Mirror row (MCP `mirror`): on, the axis, and the plane.
pub(super) fn mirror_row(ui: &mut Ui, tool: &str, id: &str, field: &mut crate::state::MirrorField) {
    prop_label(ui, tool, "mirror");
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut field.on, "");
        ui.add_enabled_ui(field.on, |ui| {
            egui::ComboBox::from_id_salt(id)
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
                    .desired_width(55.0),
            )
            .on_hover_text(tr!("The plane's coordinate along the axis in cells; empty is the middle of the object's bounds."));
        });
    });
    ui.end_row();
}

/// MCP `split_object`: cells of the active object into another object.
pub(super) fn split(ui: &mut Ui, session: &mut Session) {
    let enabled = session.editor_mode == EditorMode::Model;
    let names: Vec<String> = session
        .objects
        .iter()
        .map(|object| object.name.clone())
        .collect();
    let active = session.selected;
    ui.add_enabled_ui(enabled, |ui| {
        section(ui, tr!("Split object"));
        let panel = &mut session.edit.split;
        if panel.into.is_some_and(|target| target >= names.len() || target == active) {
            panel.into = None;
        }
        egui::Grid::new("split-panel")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                prop_label(ui, "split_object", "boxes");
                ui.vertical(|ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut panel.boxes)
                            .hint_text("0 0 20 15 12 31")
                            .desired_rows(2)
                            .desired_width(150.0),
                    );
                    ui.checkbox(&mut panel.world, tr!("World cells"))
                        .on_hover_text(tr!("MCP space world: the boxes are world cells, and the object's position is subtracted first."));
                });
                ui.end_row();
                prop_label(ui, "split_object", "slots");
                ui.add(
                    egui::TextEdit::singleline(&mut panel.slots)
                        .hint_text(tr!("all slots"))
                        .desired_width(90.0),
                );
                ui.end_row();
                prop_label(ui, "split_object", "invert");
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut panel.invert, tr!("Invert"));
                    ui.checkbox(&mut panel.copy, tr!("Copy"));
                });
                ui.end_row();
                prop_label(ui, "split_object", "into");
                let selected = match panel.into {
                    Some(target) => names[target].clone(),
                    None => tr!("New object").into(),
                };
                egui::ComboBox::from_id_salt("split-into")
                    .width(120.0)
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut panel.into, None, tr!("New object"));
                        for (index, name) in names.iter().enumerate() {
                            if index != active {
                                ui.selectable_value(&mut panel.into, Some(index), name);
                            }
                        }
                    });
                ui.end_row();
                if panel.into.is_none() {
                    prop_label(ui, "split_object", "name");
                    ui.add(egui::TextEdit::singleline(&mut panel.name).desired_width(120.0));
                    ui.end_row();
                }
            });
        if ui
            .button(tr!("Split"))
            .on_hover_text(tr!("MCP split_object: move (or copy) the selected cells into the other object, keeping their world positions. One undo step."))
            .clicked()
        {
            session.split_from_panel();
        }
    });
}

/// MCP `recolor`: palette slots swapped with no shape change.
pub(super) fn recolor(ui: &mut Ui, session: &mut Session) {
    let enabled = session.editor_mode == EditorMode::Model;
    ui.add_enabled_ui(enabled, |ui| {
        section(ui, tr!("Recolor"));
        egui::Grid::new("recolor-panel")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                prop_label(ui, "recolor", "map");
                ui.add(
                    egui::TextEdit::singleline(&mut session.edit.recolor.map)
                        .hint_text("3>5")
                        .desired_width(120.0),
                );
                ui.end_row();
                mirror_row(ui, "recolor", "recolor-mirror", &mut session.edit.recolor.mirror);
            });
        if ui
            .button(tr!("Recolor"))
            .on_hover_text(tr!("MCP recolor over the selection's box, or the whole object: the slots change, the shape does not. One undo step."))
            .clicked()
        {
            session.recolor_from_panel();
        }
    });
}

/// MCP `clear_object`: the active object emptied, whatever its size.
pub(super) fn clear(ui: &mut Ui, session: &mut Session) {
    let enabled = session.editor_mode == EditorMode::Model
        && (!session.active().cells.is_empty() || session.active().has_free_boxes());
    ui.add_enabled_ui(enabled, |ui| {
        section(ui, tr!("Clear object"));
        if ui
            .button(tr!("Clear"))
            .on_hover_text(tr!("MCP clear_object: remove every cell, strand, and the skin of the active object, with no box limit. Its name, position, bone, script, and markers stay. One undo step."))
            .clicked()
        {
            session.clear_from_panel();
        }
    });
}

/// Most strands the Strands section lists one by one.
const LISTED_STRANDS: usize = 12;

/// MCP `list_strands`, `remove_strand`, and `bake_strands` on the active
/// object; a strand's name selects it in the Strand tool.
pub(super) fn strands(ui: &mut Ui, session: &mut Session) {
    let count = session.active().strands.len();
    let enabled = session.editor_mode == EditorMode::Model && count > 0;
    ui.add_enabled_ui(enabled, |ui| {
        section(ui, tr!("Strands"));
        let boxes: usize = session.active().strands.iter().map(|s| s.boxes().len()).sum();
        ui.label(
            RichText::new(trf!("Strands: {0}, boxes: {1}", count, boxes))
                .small()
                .color(DIM),
        );
        let mut select = None;
        let mut remove = None;
        for index in 0..count.min(LISTED_STRANDS) {
            row(ui, |ui| {
                let on = session.tool == Tool::Strand && session.strand_tool.selected == Some(index);
                if ui
                    .selectable_label(on, trf!("Strand {0}", index + 1))
                    .on_hover_text(tr!("Edit it with the Strand tool"))
                    .clicked()
                {
                    select = Some(index);
                }
                if ui.small_button("✕").on_hover_text(tr!("MCP remove_strand")).clicked() {
                    remove = Some(index);
                }
            });
        }
        if count > LISTED_STRANDS {
            ui.label(
                RichText::new(trf!("and {0} more", count - LISTED_STRANDS))
                    .small()
                    .color(DIM),
            );
        }
        let mut bake = false;
        let mut clear = false;
        row(ui, |ui| {
            bake = ui
                .button(tr!("Bake"))
                .on_hover_text(tr!("MCP bake_strands: write the cells inside the strands' boxes and remove the strands, for MagicaVoxel or grid tools. One undo step."))
                .clicked();
            clear = ui
                .button(tr!("Remove all"))
                .on_hover_text(tr!("MCP remove_strand with all. One undo step."))
                .clicked();
        });
        let object = session.selected;
        let result = if let Some(index) = select {
            session.tool = Tool::Strand;
            session.select_strand(Some(index));
            Ok(())
        } else if let Some(index) = remove {
            session.select_strand(None);
            crate::remote::apply(session, "strand.remove", &json!({"object": object, "index": index})).map(|_| ())
        } else if bake {
            session.select_strand(None);
            crate::remote::apply(session, "strand.bake", &json!({"object": object})).map(|_| ())
        } else if clear {
            session.select_strand(None);
            crate::remote::apply(session, "strand.remove", &json!({"object": object, "all": true})).map(|_| ())
        } else {
            Ok(())
        };
        if let Err(err) = result {
            session.status = err;
        }
    });
}

/// MCP `skin` on the active object: on or off, every setting drawn from
/// the schema, applied live (a drag is one undo step), and a bake.
pub(super) fn skin(ui: &mut Ui, session: &mut Session) {
    use crate::tools::{Skin, SkinAxis};
    let enabled = session.editor_mode == EditorMode::Model && !session.active().cells.is_empty();
    ui.add_enabled_ui(enabled, |ui| {
        section(ui, tr!("Skin"));
        let current = session.active().skin.clone();
        let mut on = current.is_some();
        let mut next = current.clone().unwrap_or_default();
        let mut started = false;
        let mut bake = false;
        row(ui, |ui| {
            ui.checkbox(&mut on, tr!("Bricks"))
                .on_hover_text(tr!("MCP skin: cover the active object's surface with irregular bricks in staggered rows along its body. Off (MCP skin off) removes them; the cells stay."));
            if current.is_some() {
                ui.label(
                    RichText::new(trf!("Bricks: {0}", session.skin_boxes(session.selected).len()))
                        .small()
                        .color(DIM),
                );
            }
        });
        if current.is_some() {
            egui::Grid::new("skin-panel")
                .num_columns(2)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    prop_label(ui, "skin", "axis");
                    ui.horizontal_wrapped(|ui| {
                        for axis in [SkinAxis::Auto, SkinAxis::X, SkinAxis::Y, SkinAxis::Z] {
                            if ui.selectable_label(next.axis == axis, crate::i18n::tr(axis.name())).clicked() {
                                next.axis = axis;
                            }
                        }
                    });
                    ui.end_row();
                    prop_label(ui, "skin", "length");
                    ui.horizontal_wrapped(|ui| {
                        for end in 0..2 {
                            let resp = ui.add(
                                egui::DragValue::new(&mut next.length[end])
                                    .range(0.25..=16.0)
                                    .speed(0.05)
                                    .max_decimals(2),
                            );
                            started |= resp.drag_started();
                        }
                    });
                    if next.length[0] > next.length[1] {
                        next.length.swap(0, 1);
                    }
                    ui.end_row();
type SkinField = (&'static str, fn(&mut Skin) -> &mut f32);
                    let fields: [SkinField; 10] = [
                        ("width", |s| &mut s.width),
                        ("height", |s| &mut s.height),
                        ("depth", |s| &mut s.depth),
                        ("relief", |s| &mut s.relief),
                        ("stagger", |s| &mut s.stagger),
                        ("tilt", |s| &mut s.tilt),
                        ("follow", |s| &mut s.follow),
                        ("gap", |s| &mut s.gap),
                        ("smooth", |s| &mut s.smooth),
                        ("thin", |s| &mut s.thin),
                    ];
                    for (key, field) in fields {
                        prop_label(ui, "skin", key);
                        started |= prop_slider(ui, "skin", key, field(&mut next)).drag_started();
                        ui.end_row();
                    }
                    prop_label(ui, "skin", "seed");
                    started |= prop_drag(ui, "skin", "seed", &mut next.seed).drag_started();
                    ui.end_row();
                    prop_label(ui, "skin", "bare");
                    ui.horizontal_wrapped(|ui| {
                        let mut drop = None;
                        for (n, slot) in next.bare.iter().enumerate() {
                            if ui
                                .small_button(format!("{slot} ✕"))
                                .on_hover_text(tr!("Cover this slot again"))
                                .clicked()
                            {
                                drop = Some(n);
                            }
                        }
                        if let Some(n) = drop {
                            next.bare.remove(n);
                        }
                        let slot = session.active_slot;
                        if slot != 0
                            && !next.bare.contains(&slot)
                            && ui
                                .small_button(format!("+ {slot}"))
                                .on_hover_text(tr!("Keep the active slot bare: eyes, teeth, markings"))
                                .clicked()
                        {
                            next.bare.push(slot);
                        }
                    });
                    ui.end_row();
                });
            bake = ui
                .button(tr!("Bake"))
                .on_hover_text(tr!("MCP bake_strands with skin: write the bricks into cells and remove the skin, for MagicaVoxel. One undo step."))
                .clicked();
        }
        let object = session.selected;
        let wanted = if on { Some(next) } else { None };
        let result = if bake {
            crate::remote::apply(session, "strand.bake", &json!({"object": object, "skin": true})).map(|_| ())
        } else if wanted != current {
            if started {
                session.begin_gesture();
            }
            let mut args = match &wanted {
                Some(skin) => crate::remote::skin_json(skin),
                None => json!({"off": true}),
            };
            args["object"] = json!(object);
            crate::remote::apply(session, "skin.set", &args).map(|_| ())
        } else {
            Ok(())
        };
        if let Err(err) = result {
            session.status = err;
        }
    });
}

/// The fills' `mode: "intersect"`: the active object cut to a shape.
pub(super) fn intersect(ui: &mut Ui, session: &mut Session) {
    let enabled = session.editor_mode == EditorMode::Model;
    ui.add_enabled_ui(enabled, |ui| {
        section(ui, tr!("Intersect"));
        let panel = &mut session.edit.intersect;
        egui::Grid::new("intersect-panel")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                choice_label(ui, "fill_box", "intersectShape");
                egui::ComboBox::from_id_salt("intersect-shape")
                    .width(110.0)
                    .selected_text(crate::i18n::tr(
                        INTERSECT_SHAPES[panel.shape.min(INTERSECT_SHAPES.len() - 1)].0,
                    ))
                    .show_ui(ui, |ui| {
                        for (index, (name, _)) in INTERSECT_SHAPES.iter().enumerate() {
                            ui.selectable_value(&mut panel.shape, index, crate::i18n::tr(name));
                        }
                    });
                ui.end_row();
                if panel.shape == 2 {
                    prop_label(ui, "fill_rounded_box", "radius");
                    ui.add(egui::DragValue::new(&mut panel.radius).range(0.0..=64.0).speed(0.1));
                    ui.end_row();
                }
            });
        if ui
            .button(tr!("Keep inside"))
            .on_hover_text(tr!("MCP fill_box, fill_ellipsoid, or fill_rounded_box with mode intersect over the selection's box: a boxy hull cut to a dome. One undo step."))
            .clicked()
        {
            session.intersect_from_panel();
        }
    });
}

/// MCP `surface_stroke`: a stroke that snaps to the surface.
pub(super) fn stroke(ui: &mut Ui, session: &mut Session) {
    let enabled = session.editor_mode == EditorMode::Model;
    ui.add_enabled_ui(enabled, |ui| {
        section(ui, tr!("Surface stroke"));
        let mut point = false;
        let panel = &mut session.edit.stroke;
        egui::Grid::new("stroke-panel")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                prop_label(ui, "surface_stroke", "points");
                ui.vertical(|ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut panel.points)
                            .hint_text("4 0 8\n10 6 9")
                            .desired_rows(3)
                            .desired_width(150.0),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr!("Point at selection")).on_hover_text(tr!("Add the selection's centre as the next point.")).clicked() {
                            point = true;
                        }
                        ui.checkbox(&mut panel.world, tr!("World"));
                    });
                });
                ui.end_row();
                prop_label(ui, "surface_stroke", "curve");
                grid_check(ui, &mut panel.smooth, tr!("Smooth"));
                ui.end_row();
                prop_label(ui, "surface_stroke", "width");
                ui.add(egui::DragValue::new(&mut panel.width).range(0.5..=crate::tools::MAX_STROKE_WIDTH as f32).speed(0.1));
                ui.end_row();
                prop_label(ui, "surface_stroke", "depth");
                ui.add(egui::DragValue::new(&mut panel.depth).range(1..=crate::tools::MAX_STROKE_DEPTH as i32));
                ui.end_row();
                prop_label(ui, "surface_stroke", "reach");
                ui.add(egui::DragValue::new(&mut panel.reach).range(0.0..=crate::tools::MAX_STROKE_REACH as f32).speed(0.1));
                ui.end_row();
                prop_label(ui, "surface_stroke", "only");
                ui.add(
                    egui::TextEdit::singleline(&mut panel.only)
                        .hint_text(tr!("all slots"))
                        .desired_width(90.0),
                );
                ui.end_row();
                prop_label(ui, "surface_stroke", "palette");
                grid_check(ui, &mut panel.groove, tr!("Groove"));
                ui.end_row();
                mirror_row(ui, "surface_stroke", "stroke-mirror", &mut panel.mirror);
            });
        if ui
            .button(tr!("Stroke"))
            .on_hover_text(tr!("MCP surface_stroke: paint the active slot (or cut a groove) along the points, on the nearest surface cells. One undo step."))
            .clicked()
        {
            session.stroke_from_panel();
        }
        if point {
            session.stroke_point_at_selection();
        }
    });
}

/// MCP `components`: connected parts of the active object.
pub(super) fn components(ui: &mut Ui, session: &mut Session) {
    let enabled = session.editor_mode == EditorMode::Model && !session.active().cells.is_empty();
    ui.add_enabled_ui(enabled, |ui| {
        section(ui, tr!("Components"));
        let mut run: Option<&str> = None;
        let mut pick: Option<bool> = None;
        let panel = &mut session.edit.components;
        egui::Grid::new("components-panel")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                prop_label(ui, "components", "connectivity");
                egui::ComboBox::from_id_salt("components-connectivity")
                    .width(110.0)
                    .selected_text(match panel.connectivity {
                        6 => tr!("Faces (6)"),
                        18 => tr!("Edges (18)"),
                        _ => tr!("Corners (26)"),
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut panel.connectivity, 6, tr!("Faces (6)"));
                        ui.selectable_value(&mut panel.connectivity, 18, tr!("Edges (18)"));
                        ui.selectable_value(&mut panel.connectivity, 26, tr!("Corners (26)"));
                    });
                ui.end_row();
                prop_label(ui, "components", "keep");
                prop_drag(ui, "components", "keep", &mut panel.keep);
                ui.end_row();
                prop_label(ui, "components", "minCells");
                prop_drag(ui, "components", "minCells", &mut panel.min_cells);
                ui.end_row();
                prop_label(ui, "components", "seed");
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut panel.seed).hint_text("x y z").desired_width(90.0));
                    if ui.button(tr!("At selection")).on_hover_text(tr!("The selection's centre.")).clicked() {
                        pick = Some(false);
                    }
                });
                ui.end_row();
                prop_label(ui, "components", "anchor");
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut panel.anchor).hint_text(tr!("none")).desired_width(90.0));
                    if ui.button(tr!("At selection")).on_hover_text(tr!("The selection's centre.")).clicked() {
                        pick = Some(true);
                    }
                });
                ui.end_row();
                prop_label(ui, "components", "offset");
                ui.horizontal_wrapped(|ui| {
                    for value in panel.offset.iter_mut() {
                        ui.add(egui::DragValue::new(value).range(-256..=256));
                    }
                });
                ui.end_row();
                prop_label(ui, "components", "name");
                ui.add(egui::TextEdit::singleline(&mut panel.name).desired_width(120.0));
                ui.end_row();
            });
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr!("List")).on_hover_text(tr!("MCP components op list: count the parts and their sizes, with no change.")).clicked() {
                run = Some("list");
            }
            if ui.button(tr!("Keep largest")).on_hover_text(tr!("MCP components op keep_largest: erase every part but the largest Keep. One undo step.")).clicked() {
                run = Some("keep_largest");
            }
            if ui.button(tr!("Remove small")).on_hover_text(tr!("MCP components op remove_small: erase the parts with fewer than Min cells. One undo step.")).clicked() {
                run = Some("remove_small");
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr!("Delete")).on_hover_text(tr!("MCP components op delete: erase the seed's part (cut at the neck from the anchor, if set). One undo step.")).clicked() {
                run = Some("delete");
            }
            if ui.button(tr!("Move")).on_hover_text(tr!("MCP components op move: shift the seed's part by Offset. One undo step.")).clicked() {
                run = Some("move");
            }
            if ui.button(tr!("Split")).on_hover_text(tr!("MCP components op split: move the seed's part into a new object, keeping its world position. One undo step.")).clicked() {
                run = Some("split");
            }
        });
        if let Some(anchor) = pick {
            session.components_cell_at_selection(anchor);
        }
        if let Some(op) = run {
            session.components_from_panel(op);
        }
    });
}

/// MCP `shell_plates`: a plate pattern over a dome.
pub(super) fn plates(ui: &mut Ui, session: &mut Session) {
    let enabled = session.editor_mode == EditorMode::Model;
    ui.add_enabled_ui(enabled, |ui| {
        section(ui, tr!("Shell plates"));
        let panel = &mut session.edit.plates;
        let slots = |ui: &mut Ui, text: &mut String, hint: &str| {
            ui.add(
                egui::TextEdit::singleline(text)
                    .hint_text(hint)
                    .desired_width(90.0),
            );
        };
        egui::Grid::new("plates-panel")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                prop_label(ui, "shell_plates", "layout");
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut panel.layout, 0, tr!("Rings"));
                    ui.selectable_value(&mut panel.layout, 1, tr!("Voronoi"));
                });
                ui.end_row();
                prop_label(ui, "shell_plates", "rings");
                slots(ui, &mut panel.rings, "6");
                ui.end_row();
                prop_label(ui, "shell_plates", "central");
                prop_drag(ui, "shell_plates", "central", &mut panel.central);
                ui.end_row();
                prop_label(ui, "shell_plates", "band");
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::DragValue::new(&mut panel.band).range(0.0..=0.6).speed(0.005));
                    ui.add(egui::DragValue::new(&mut panel.band_count).range(0..=crate::tools::MAX_PLATES_PER_RING as i32))
                        .on_hover_text(tr!("Plates in the band."));
                });
                ui.end_row();
                prop_label(ui, "shell_plates", "rim");
                prop_drag(ui, "shell_plates", "rim", &mut panel.rim);
                ui.end_row();
                prop_label(ui, "shell_plates", "palettes");
                ui.vertical(|ui| {
                    slots(ui, &mut panel.ring_slots, tr!("ring: active"));
                    slots(ui, &mut panel.central_slots, tr!("central"));
                    slots(ui, &mut panel.band_slots, tr!("band"));
                    slots(ui, &mut panel.rim_slots, tr!("rim"));
                });
                ui.end_row();
                choice_label(ui, "shell_plates", "seams");
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled(!panel.groove, egui::DragValue::new(&mut panel.seam).range(1..=255));
                    ui.checkbox(&mut panel.groove, tr!("Groove"));
                });
                ui.end_row();
                prop_label(ui, "shell_plates", "seamWidth");
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::DragValue::new(&mut panel.seam_width).range(0.5..=crate::tools::MAX_SEAM_WIDTH as f32).speed(0.05));
                    ui.add(egui::DragValue::new(&mut panel.seam_depth).range(1..=crate::tools::MAX_PLATE_DEPTH as i32));
                });
                ui.end_row();
                prop_label(ui, "shell_plates", "depth");
                ui.add(egui::DragValue::new(&mut panel.depth).range(1..=crate::tools::MAX_PLATE_DEPTH as i32));
                ui.end_row();
                prop_label(ui, "shell_plates", "facing");
                ui.add(egui::DragValue::new(&mut panel.facing).range(0.0..=180.0).speed(0.5).suffix("°"));
                ui.end_row();
                prop_label(ui, "shell_plates", "only");
                slots(ui, &mut panel.only, tr!("all slots"));
                ui.end_row();
                prop_label(ui, "shell_plates", "jitter");
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::DragValue::new(&mut panel.jitter).range(0.0..=1.0).speed(0.01));
                    ui.checkbox(&mut panel.symmetric, tr!("Symmetric"));
                    ui.add(egui::DragValue::new(&mut panel.seed).range(0..=999_999).prefix(tr!("seed ")));
                });
                ui.end_row();
            });
        if ui
            .button(tr!("Paint plates"))
            .on_hover_text(tr!("MCP shell_plates over the selection's box, or the whole object: plates, seams, band, and rim that follow the surface. One undo step."))
            .clicked()
        {
            session.plates_from_panel();
        }
    });
}

/// MCP `deterrace`: terraces re-quantized into blocks, or staggered.
pub(super) fn deterrace(ui: &mut Ui, session: &mut Session) {
    let enabled = session.editor_mode == EditorMode::Model && !session.active().cells.is_empty();
    ui.add_enabled_ui(enabled, |ui| {
        section(ui, tr!("De-terrace"));
        let panel = &mut session.edit.terrace;
        egui::Grid::new("terrace-panel")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                prop_label(ui, "deterrace", "mode");
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut panel.mode, 0, tr!("Blocks"));
                    ui.selectable_value(&mut panel.mode, 1, tr!("Stagger"));
                });
                ui.end_row();
                if panel.mode == 0 {
                    prop_label(ui, "deterrace", "size");
                    prop_drag(ui, "deterrace", "size", &mut panel.size);
                    ui.end_row();
                    prop_label(ui, "deterrace", "fill");
                    prop_drag(ui, "deterrace", "fill", &mut panel.fill);
                    ui.end_row();
                    prop_label(ui, "deterrace", "tolerance");
                    prop_drag(ui, "deterrace", "tolerance", &mut panel.tolerance);
                    ui.end_row();
                } else {
                    prop_label(ui, "deterrace", "run");
                    prop_drag(ui, "deterrace", "run", &mut panel.run);
                    ui.end_row();
                    prop_label(ui, "deterrace", "jitter");
                    prop_drag(ui, "deterrace", "jitter", &mut panel.jitter);
                    ui.end_row();
                    prop_label(ui, "deterrace", "seed");
                    prop_drag(ui, "deterrace", "seed", &mut panel.seed);
                    ui.end_row();
                }
            });
        if ui
            .button(tr!("De-terrace"))
            .on_hover_text(tr!(
                "MCP deterrace over the selection's box, or the whole object. One undo step."
            ))
            .clicked()
        {
            session.deterrace_from_panel();
        }
    });
}

/// MCP `reduce_palette`: the object's colours clustered or snapped, and
/// its surface despeckled.
pub(super) fn reduce(ui: &mut Ui, session: &mut Session) {
    let enabled = session.editor_mode == EditorMode::Model && !session.active().cells.is_empty();
    ui.add_enabled_ui(enabled, |ui| {
        section(ui, tr!("Reduce palette"));
        let panel = &mut session.edit.reduce;
        egui::Grid::new("reduce-panel")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                choice_label(ui, "reduce_palette", "colours");
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut panel.mode, 0, tr!("Cluster"));
                    ui.selectable_value(&mut panel.mode, 1, tr!("Snap"));
                    ui.selectable_value(&mut panel.mode, 2, tr!("Despeckle"));
                });
                ui.end_row();
                if panel.mode == 0 {
                    prop_label(ui, "reduce_palette", "colors");
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::DragValue::new(&mut panel.colors).range(1..=64));
                        prop_check(ui, "reduce_palette", "accents", &mut panel.accents);
                    });
                    ui.end_row();
                } else if panel.mode == 1 {
                    prop_label(ui, "reduce_palette", "palette");
                    ui.add(
                        egui::TextEdit::singleline(&mut panel.palette)
                            .hint_text("3 4 #e8822a")
                            .desired_width(120.0),
                    );
                    ui.end_row();
                }
                prop_label(ui, "reduce_palette", "despeckle");
                prop_drag(ui, "reduce_palette", "despeckle", &mut panel.despeckle);
                ui.end_row();
                prop_label(ui, "reduce_palette", "minSame");
                prop_drag(ui, "reduce_palette", "minSame", &mut panel.min_same);
                ui.end_row();
                prop_label(ui, "reduce_palette", "protect");
                ui.add(
                    egui::TextEdit::singleline(&mut panel.protect)
                        .hint_text(tr!("none"))
                        .desired_width(90.0),
                );
                ui.end_row();
            });
        if ui
            .button(tr!("Reduce palette"))
            .on_hover_text(tr!(
                "MCP reduce_palette over the selection's box, or the whole object. One undo step."
            ))
            .clicked()
        {
            session.reduce_from_panel();
        }
    });
}

/// MCP `split_parts`: the active object cut into one object per rig part.
pub(super) fn parts(ui: &mut Ui, session: &mut Session) {
    let enabled = !session.active().cells.is_empty();
    let mut seed = false;
    ui.add_enabled_ui(enabled, |ui| {
        section(ui, tr!("Split parts"));
        let panel = &mut session.edit.parts;
        egui::Grid::new("parts-panel")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                prop_label(ui, "split_parts", "parts");
                ui.vertical(|ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut panel.parts)
                            .hint_text(tr!("head 12 30 14\nbody bone=body\ntail 12 2 6 | 0 -1 0 12 6 6"))
                            .desired_rows(4)
                            .desired_width(170.0),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr!("Seed at selection")).on_hover_text(tr!("Add the selection's centre as a new part line, named part.")).clicked() {
                            seed = true;
                        }
                        ui.checkbox(&mut panel.world, tr!("World"))
                            .on_hover_text(tr!("MCP space world: the seeds and planes are world cells."));
                    });
                });
                ui.end_row();
                prop_label(ui, "split_parts", "metric");
                grid_check(ui, &mut panel.geodesic, tr!("Through the solid"));
                ui.end_row();
                prop_label(ui, "split_parts", "removeSource");
                grid_check(ui, &mut panel.remove_source, tr!("Remove"));
                ui.end_row();
                prop_label(ui, "split_parts", "bind");
                grid_check(ui, &mut panel.bind, tr!("To bones"));
                ui.end_row();
            });
        if ui
            .button(tr!("Split parts"))
            .on_hover_text(tr!("MCP split_parts: each part becomes its own object at world [0, 0, 0], with its cells in world cells, ready for bind_object. One undo step."))
            .clicked()
        {
            session.split_parts_from_panel();
        }
    });
    if seed {
        session.parts_seed_at_selection();
    }
}
