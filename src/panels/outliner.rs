//! The object and bone tree, their inspectors, the pose, and clips.
//!
//! As in Godot, the tree only selects; the selected item's fields sit in an
//! inspector grid above it, so editing never shifts the rows.

use egui::{RichText, Ui};

use super::*;
use crate::state::timeline::SAME_TIME;

/// Width of the property-name column in every inspector grid.
const LABEL_WIDTH: f32 = 60.0;
/// Width of one x, y, or z field, so the columns line up across rows.
const AXIS_WIDTH: f32 = 54.0;
/// Width of a single field that spans the three axis columns.
const WIDE_WIDTH: f32 = AXIS_WIDTH * 3.0 + 8.0;
/// Height of every inspector row. Taller than any field's natural height, so
/// labels, fields, buttons, and combo boxes share one center line.
const ROW_HEIGHT: f32 = 22.0;
fn inspector(ui: &mut Ui, id: &str, add_rows: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size = egui::vec2(AXIS_WIDTH, ROW_HEIGHT);
        egui::Grid::new(id)
            .num_columns(2)
            .min_col_width(LABEL_WIDTH)
            .min_row_height(ROW_HEIGHT)
            .spacing([8.0, 4.0])
            .show(ui, add_rows);
    });
}

fn prop_label(ui: &mut Ui, text: &str) {
    ui.allocate_ui_with_layout(
        egui::vec2(LABEL_WIDTH, ROW_HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| ui.label(RichText::new(text).small().color(DIM)),
    );
}

fn axis_row(ui: &mut Ui, add_fields: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        add_fields(ui);
    });
}

/// `interact_size.x` is the drag value's minimum width inside an inspector.
fn axis_field(ui: &mut Ui, drag: egui::DragValue<'_>) -> egui::Response {
    ui.add(drag)
}

fn axis_button(ui: &mut Ui, session: &mut Session, id: &str, label: &str, action: UiAction) {
    let resp = ui.add(egui::Button::new(label).min_size(egui::vec2(AXIS_WIDTH, ROW_HEIGHT)));
    run_action(session, id, label, resp, action);
}

/// Indent of one level in the Objects and Bones trees.
const TREE_INDENT: f32 = 12.0;

/// The object a row drag carries in the Objects tree.
struct ObjectDrag(usize);

#[derive(Clone, Copy, PartialEq)]
enum TreeTab {
    Objects,
    Bones,
}

#[derive(Clone, Copy)]
struct TreeState {
    tab: TreeTab,
    open: bool,
}

impl Default for TreeState {
    fn default() -> Self {
        Self {
            tab: TreeTab::Objects,
            open: true,
        }
    }
}

pub(super) fn set_tree(ctx: &egui::Context, bones: bool) {
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::unique("tree-state"),
            TreeState {
                tab: if bones {
                    TreeTab::Bones
                } else {
                    TreeTab::Objects
                },
                open: true,
            },
        )
    });
}

/// The scene tree docked under the inspector: objects or bones, one at a
/// time. Collapsed, it keeps only its tab strip. The gap above it is the
/// resize handle.
pub(super) fn tree_panel(ui: &mut Ui, session: &mut Session, full: bool) -> Option<bool> {
    let id = egui::Id::unique("tree-state");
    let mut state: TreeState = ui.data(|data| data.get_temp(id)).unwrap_or_default();
    let mut selected_tab = None;
    if full {
        state.open = true;
    }
    let panel = if full {
        egui::Panel::bottom("max-tree")
            .exact_size(ui.available_height())
            .resizable(false)
    } else if state.open {
        egui::Panel::bottom("tree-open")
            .resizable(true)
            .default_size(230.0)
            .size_range(100.0..=(ui.available_height() * 0.6).clamp(120., 900.))
    } else {
        egui::Panel::bottom("tree-closed").resizable(false)
    };
    let frame = egui::Frame::NONE.inner_margin(egui::Margin {
        top: DOCK_GAP,
        ..egui::Margin::ZERO
    });
    let tab = state.tab;
    let open = state.open;
    let mut toggle = false;
    panel
        .frame(frame)
        .show_separator_line(false)
        .show(ui, |ui| {
            let selected = match tab {
                TreeTab::Objects => 0,
                TreeTab::Bones => 1,
            };
            let trailing = |ui: &mut Ui| {
                let (icon, hint) = if open {
                    ("−", tr!("Hide the tree"))
                } else {
                    ("+", tr!("Show the tree"))
                };
                if full {
                    if ui.small_button("↙").clicked() {
                        workspace::expand(ui.ctx(), false);
                    }
                } else {
                    toggle = ui.small_button(icon).on_hover_text(hint).clicked();
                }
            };
            let picked = dock(
                ui,
                &[tr!("Objects"), tr!("Bones")],
                selected,
                open,
                trailing,
                |ui| match tab {
                    TreeTab::Objects => object_list(ui, session),
                    TreeTab::Bones => bone_list(ui, session),
                },
            );
            selected_tab = picked.map(|i| i == 1);
            match picked {
                Some(0) => state.tab = TreeTab::Objects,
                Some(_) => state.tab = TreeTab::Bones,
                None => {}
            }
            if picked.is_some() && !open {
                state.open = true;
            }
        });
    if toggle {
        state.open = !state.open;
    }
    ui.data_mut(|data| data.insert_temp(id, state));
    selected_tab
}

fn object_list(ui: &mut Ui, session: &mut Session) {
    ui.horizontal_wrapped(|ui| {
        action_button(ui, session, "object.new", tr!("New"), UiAction::NewObject);
        action_button(
            ui,
            session,
            "object.duplicate",
            tr!("Duplicate"),
            UiAction::Duplicate,
        );
        row(ui, |ui| {
            ui.add_enabled_ui(session.objects.len() > 1, |ui| {
                action_button(
                    ui,
                    session,
                    "object.delete",
                    tr!("Delete"),
                    UiAction::DeleteObject,
                );
            });
        });
    });
    let mut select = None;
    let mut frame = false;
    let mut reparent: Option<(usize, Option<usize>)> = None;
    let parents = session.parent_indices();
    egui::ScrollArea::vertical()
        .id_salt("object-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (i, depth) in session.object_tree() {
                let chosen = session.object_selection.contains(&i);
                let name = session.objects[i].name.clone();
                let label = if i == session.selected {
                    RichText::new(name).strong()
                } else {
                    RichText::new(name)
                };
                let resp = ui
                    .horizontal(|ui| {
                        ui.add_space(depth as f32 * TREE_INDENT);
                        let hidden = session.objects[i].hidden;
                        action_checkbox(
                            ui,
                            session,
                            &format!("object.visible.{i}"),
                            "",
                            !hidden,
                            UiAction::ObjectHidden(i),
                        );
                        ui.selectable_label(chosen, label)
                    })
                    .inner
                    .interact(egui::Sense::drag())
                    .on_hover_text(tr!(
                        "Drag onto another object to make it the parent; drop below \
                         the list to unparent"
                    ));
                resp.dnd_set_drag_payload(ObjectDrag(i));
                let hovered = resp.dnd_hover_payload::<ObjectDrag>();
                if hovered.is_some_and(|dragged| dragged.0 != i) {
                    ui.painter().rect_stroke(
                        resp.rect,
                        2.0,
                        ui.visuals().selection.stroke,
                        egui::StrokeKind::Inside,
                    );
                }
                if let Some(dragged) = resp.dnd_release_payload::<ObjectDrag>() {
                    if dragged.0 != i {
                        reparent = Some((dragged.0, Some(i)));
                    }
                }
                if resp.clicked() {
                    select = Some(i);
                }
                if resp.double_clicked() {
                    select = Some(i);
                    frame = true;
                }
                resp.context_menu(|ui| {
                    if ui.button(tr!("Make active")).clicked() {
                        select = Some(i);
                        ui.close();
                    }
                    if parents[i].is_some() && ui.button(tr!("Unparent")).clicked() {
                        reparent = Some((i, None));
                        ui.close();
                    }
                });
            }
            // The space under the rows takes a dropped object out of its parent.
            let rest = ui.available_rect_before_wrap();
            let below = ui.allocate_rect(rest, egui::Sense::hover());
            if let Some(dragged) = below.dnd_release_payload::<ObjectDrag>() {
                if parents.get(dragged.0).copied().flatten().is_some() {
                    reparent = Some((dragged.0, None));
                }
            }
        });
    if let Some((child, parent)) = reparent {
        match session.set_parent(child, parent) {
            Ok(()) => select = Some(child),
            Err(err) => session.status = err,
        }
    }
    if let Some(i) = select {
        if frame {
            // A double click aims at that object, keeping the angle.
            session.frame_object(i);
        } else {
            session.select_object(i);
        }
    }
}

pub(super) fn object(ui: &mut Ui, session: &mut Session) {
    section(ui, tr!("Object"));
    let mut rename = None;
    let at = session.active().translation;
    let mut position = [at.0, at.1, at.2];
    let mut moved = false;
    inspector(ui, "object-inspector", |ui| {
        prop_label(ui, tr!("Name"));
        let mut text = session.active().name.clone();
        if ui
            .add(egui::TextEdit::singleline(&mut text).desired_width(WIDE_WIDTH))
            .changed()
        {
            rename = Some(text);
        }
        ui.end_row();

        prop_label(ui, tr!("Size"));
        axis_row(ui, |ui| {
            if let Some((x, y, z)) = session.size_xyz() {
                for (axis, value) in [(0usize, x), (1, y), (2, z)] {
                    let mut next = value;
                    axis_field(
                        ui,
                        egui::DragValue::new(&mut next).range(1..=256).speed(0.2),
                    );
                    if next != value {
                        session.resize_active(axis, next);
                    }
                }
            } else {
                ui.monospace("—");
            }
        });
        ui.end_row();

        prop_label(ui, tr!("Position"));
        axis_row(ui, |ui| {
            for value in &mut position {
                let response = axis_field(
                    ui,
                    egui::DragValue::new(value).range(-1024..=1023).speed(0.2),
                );
                if response.drag_started() {
                    session.begin_gesture();
                }
                moved |= response.changed();
            }
        });
        ui.end_row();

        prop_label(ui, tr!("Mirror"));
        axis_row(ui, |ui| {
            for (axis, name) in ["X", "Y", "Z"].into_iter().enumerate() {
                axis_button(
                    ui,
                    session,
                    &format!("object.mirror.{}", name.to_ascii_lowercase()),
                    name,
                    UiAction::Mirror(axis),
                );
            }
        });
        ui.end_row();

        ui.label("");
        let bones = session.mirror_bones;
        // Wrapped, so that a long translation takes a second line.
        ui.horizontal_wrapped(|ui| {
            action_checkbox(
                ui,
                session,
                "object.mirror-bones",
                tr!("Mirror bones too"),
                bones,
                UiAction::MirrorBones,
            );
        });
        ui.end_row();

        prop_label(ui, tr!("Bone"));
        bind_object(ui, session);
        ui.end_row();
    });
    if let Some(name) = rename {
        session.rename_selected(name);
    }
    if moved {
        let index = session.selected;
        if let Err(err) = session.set_object(index, None, Some(position), None) {
            session.status = err;
        }
    }
}

/// Bones in tree order with their depth, so children sit under parents.
fn bone_tree(skeleton: &crate::rig::Skeleton) -> Vec<(usize, usize)> {
    fn visit(
        skeleton: &crate::rig::Skeleton,
        parent: Option<&str>,
        depth: usize,
        out: &mut Vec<(usize, usize)>,
    ) {
        for (index, bone) in skeleton.bones.iter().enumerate() {
            if bone.parent.as_deref() == parent && !out.iter().any(|(seen, _)| *seen == index) {
                out.push((index, depth));
                visit(skeleton, Some(&bone.name), depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    visit(skeleton, None, 0, &mut out);
    // A bone whose parent is missing still gets a row.
    for index in 0..skeleton.bones.len() {
        if !out.iter().any(|(seen, _)| *seen == index) {
            out.push((index, 0));
        }
    }
    out
}

/// The snap of Place joints and Pivot at joint.
fn joint_snap(ui: &mut Ui, session: &mut Session) {
    let labels: [&str; 4] = [
        tr!("No snap"),
        tr!("Corners"),
        tr!("Centres"),
        tr!("Half cells"),
    ];
    let current = session.edit.joint_snap.min(3);
    egui::ComboBox::from_id_salt("joint-snap")
        .selected_text(labels[current])
        .show_ui(ui, |ui| {
            for (index, label) in labels.iter().enumerate() {
                if ui.selectable_label(current == index, *label).clicked() {
                    session.edit.joint_snap = index;
                }
            }
        })
        .response
        .on_hover_text(tr!(
            "Round joint pivots to cell corners, cell centres, or half cells"
        ));
}

pub(super) fn bone_list(ui: &mut Ui, session: &mut Session) {
    if ui.button(tr!("Add bone")).clicked() {
        let name = session.fresh_bone_name();
        let parent = session
            .selected_bone
            .and_then(|index| session.skeleton.bones.get(index))
            .map(|bone| bone.name.clone());
        let pivot = session.active_bone_pivot();
        if let Err(err) = session.add_bone(&name, parent.as_deref(), pivot, None) {
            session.status = err;
        }
    }
    ui.horizontal(|ui| {
        if ui
            .button(tr!("Place joints"))
            .on_hover_text(tr!(
                "Put every bone's pivot where its bound part meets its parent's part \
                 (MCP place_joints): the overlap, the contact faces, or the nearest band"
            ))
            .clicked()
        {
            session.place_joints_from_panel();
        }
        joint_snap(ui, session);
    });
    let mut pick = None;
    egui::ScrollArea::vertical()
        .id_salt("bone-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (index, depth) in bone_tree(&session.skeleton) {
                ui.horizontal(|ui| {
                    ui.add_space(depth as f32 * TREE_INDENT);
                    let name = &session.skeleton.bones[index].name;
                    if ui
                        .selectable_label(session.selected_bone == Some(index), name)
                        .clicked()
                    {
                        pick = Some(index);
                    }
                });
            }
        });
    if let Some(index) = pick {
        session.selected_bone = Some(index);
    }
}

/// Inspector of the bone picked in the tree.
pub(super) fn bone(ui: &mut Ui, session: &mut Session) {
    if session.skeleton.bones.is_empty() {
        session.selected_bone = None;
        return;
    }
    section(ui, tr!("Bone"));
    match session
        .selected_bone
        .filter(|index| *index < session.skeleton.bones.len())
    {
        Some(index) => bone_fields(ui, session, index),
        None => {
            session.selected_bone = None;
            ui.label(
                RichText::new(tr!("Pick a bone in the Bones tree."))
                    .small()
                    .color(DIM),
            );
        }
    }
}

fn bone_fields(ui: &mut Ui, session: &mut Session, index: usize) {
    let bone_name = session.skeleton.bones[index].name.clone();
    let parent = session.skeleton.bones[index].parent.clone();
    let pivot = session.skeleton.bones[index].pivot;
    let rotation = session.skeleton.bones[index].rotation;
    let rest = session.skeleton.bones[index].rest;
    let names: Vec<String> = session
        .skeleton
        .bones
        .iter()
        .map(|bone| bone.name.clone())
        .collect();
    let mut rename = None;
    let mut next_parent = parent.clone();
    let mut parent_changed = false;
    let mut turned = None;
    let mut rested = None;
    let mut at_joint = false;
    inspector(ui, "bone-inspector", |ui| {
        prop_label(ui, tr!("Name"));
        let mut text = bone_name.clone();
        if ui
            .add(egui::TextEdit::singleline(&mut text).desired_width(WIDE_WIDTH))
            .changed()
            && text != bone_name
        {
            rename = Some(text);
        }
        ui.end_row();

        prop_label(ui, tr!("Parent"));
        egui::ComboBox::from_id_salt("bone-parent")
            .width(WIDE_WIDTH)
            .selected_text(parent.as_deref().unwrap_or(tr!("Root")))
            .show_ui(ui, |ui| {
                if ui.selectable_label(parent.is_none(), tr!("Root")).clicked() {
                    next_parent = None;
                    parent_changed = true;
                }
                for name in &names {
                    if !session.skeleton.accepts_parent(&bone_name, name) {
                        continue;
                    }
                    if ui
                        .selectable_label(parent.as_deref() == Some(name.as_str()), name)
                        .clicked()
                    {
                        next_parent = Some(name.clone());
                        parent_changed = true;
                    }
                }
            });
        ui.end_row();

        prop_label(ui, tr!("Pivot"));
        axis_row(ui, |ui| {
            for (axis, start) in pivot.into_iter().enumerate() {
                let mut value = start;
                let response = axis_field(ui, egui::DragValue::new(&mut value).speed(0.05));
                if response.changed() {
                    session.preview_bone_pivot(index, axis, value);
                }
                if response.drag_stopped() || (response.changed() && !response.dragged()) {
                    session.finish_bone_edit();
                }
            }
        });
        ui.end_row();

        prop_label(ui, "");
        if ui
            .button(tr!("Pivot at joint"))
            .on_hover_text(tr!(
                "Move this pivot to where the bone's part meets its parent's part \
                 (MCP set_bone joint), with the Bones list's snap"
            ))
            .clicked()
        {
            at_joint = true;
        }
        ui.end_row();

        prop_label(ui, tr!("Rotation"));
        let (next, started) = angle_fields(ui, rotation);
        if started {
            session.begin_gesture();
        }
        turned = next;
        ui.end_row();

        prop_label(ui, tr!("Rest"));
        let (next, started) = angle_fields(ui, rest);
        if started {
            session.begin_gesture();
        }
        rested = next;
        ui.end_row();
    });
    if at_joint {
        session.joint_pivot_from_panel(&bone_name);
        return;
    }
    if let Some(text) = rename {
        if let Err(err) = session.set_bone(&bone_name, None, None, None, Some(text.trim())) {
            session.status = err;
        }
        return;
    }
    if parent_changed && next_parent != parent {
        if let Err(err) = session.set_bone(&bone_name, Some(next_parent), None, None, None) {
            session.status = err;
        }
    }
    if let Some(rotation) = turned {
        if let Err(err) = session.set_bone(&bone_name, None, None, Some(rotation), None) {
            session.status = err;
        }
    }
    ui.label(
        RichText::new(tr!(
            "Rest is the saved angle the parts sit at: drawn, edited, and exported \
             turned, cells flat on their own grid."
        ))
        .small()
        .color(DIM),
    );
    if let Some(rest) = rested {
        if let Err(err) = session.set_bone_rest(&bone_name, rest) {
            session.status = err;
        }
    }
    if ui.button(tr!("Delete bone")).clicked() {
        if let Err(err) = session.remove_bone(&bone_name) {
            session.status = err;
        }
    }
}

pub(super) fn bind_object(ui: &mut Ui, session: &mut Session) {
    let names: Vec<String> = session
        .skeleton
        .bones
        .iter()
        .map(|bone| bone.name.clone())
        .collect();
    let current = session
        .objects
        .get(session.selected)
        .and_then(|object| object.bone.clone());
    let mut next = current.clone();
    let mut changed = false;
    egui::ComboBox::from_id_salt("object-bone")
        .width(WIDE_WIDTH)
        .selected_text(current.as_deref().unwrap_or(tr!("None")))
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(current.is_none(), tr!("None"))
                .clicked()
            {
                next = None;
                changed = true;
            }
            for name in &names {
                if ui
                    .selectable_label(current.as_deref() == Some(name.as_str()), name)
                    .clicked()
                {
                    next = Some(name.clone());
                    changed = true;
                }
            }
        });
    if changed && next != current {
        let index = session.selected;
        if let Err(err) = session.bind_object(index, next.as_deref()) {
            session.status = err;
        }
    }
}

/// Three angle fields, in degrees, for a quaternion `[x, y, z, w]`. Returns
/// the new rotation when a field changed, and whether a drag began.
fn angle_fields(ui: &mut Ui, rotation: [f32; 4]) -> (Option<[f32; 4]>, bool) {
    let (x, y, z) = glam::Quat::from_array(rotation)
        .normalize()
        .to_euler(glam::EulerRot::XYZ);
    // `+ 0.0` turns -0 into 0, so a still bone does not read "-0°".
    let mut angles = [x, y, z].map(|angle| angle.to_degrees() + 0.0);
    let mut changed = false;
    let mut started = false;
    axis_row(ui, |ui| {
        for angle in angles.iter_mut() {
            let response = axis_field(
                ui,
                egui::DragValue::new(angle)
                    .range(-180.0..=180.0)
                    .speed(0.5)
                    .max_decimals(1)
                    .suffix("°"),
            );
            started |= response.drag_started();
            changed |= response.changed();
        }
    });
    let next = changed.then(|| {
        let [x, y, z] = angles.map(f32::to_radians);
        glam::Quat::from_euler(glam::EulerRot::XYZ, x, y, z)
            .normalize()
            .to_array()
    });
    (next, started)
}

/// Preview pose of the selected bone: a turn and a scale on top of the bind
/// pose, the same as `set_pose`.
pub(super) fn pose(ui: &mut Ui, session: &mut Session) {
    section(ui, tr!("Pose"));
    let selected = session
        .selected_bone
        .filter(|index| *index < session.skeleton.bones.len());
    if let Some(index) = selected {
        let name = session.skeleton.bones[index].name.clone();
        let extra = session
            .pose
            .get(&name)
            .copied()
            .unwrap_or(crate::rig::BonePose::IDENTITY);
        let mut turned = None;
        let mut started = false;
        let mut scale = extra.scale;
        let mut scaled = false;
        let mut offset = extra.offset;
        inspector(ui, "pose-inspector", |ui| {
            prop_label(ui, tr!("Turn"));
            let (next, began) = angle_fields(ui, extra.rotation);
            turned = next;
            started |= began;
            ui.end_row();

            prop_label(ui, tr!("Scale"));
            axis_row(ui, |ui| {
                for value in scale.iter_mut() {
                    let response = axis_field(
                        ui,
                        egui::DragValue::new(value)
                            .range(0.0..=16.0)
                            .speed(0.01)
                            .max_decimals(2),
                    );
                    started |= response.drag_started();
                    scaled |= response.changed();
                }
            });
            ui.end_row();

            prop_label(ui, tr!("Offset"));
            axis_row(ui, |ui| {
                for value in offset.iter_mut() {
                    let response = axis_field(
                        ui,
                        egui::DragValue::new(value)
                            .range(-64.0..=64.0)
                            .speed(0.05)
                            .max_decimals(2),
                    );
                    started |= response.drag_started();
                    scaled |= response.changed();
                }
            });
            ui.end_row();
        });
        ui.label(
            RichText::new(tr!(
                "Tools edit a posed part where it is drawn; its cells stay on its own grid."
            ))
            .small()
            .color(DIM),
        );
        let turned_now = extra.rotation != crate::rig::IDENTITY_ROTATION;
        let keep = ui
            .add_enabled(turned_now, egui::Button::new(tr!("Keep as rest")))
            .on_hover_text(tr!(
                "Save this turn as the bone's Rest, so the part keeps the angle in the \
                 file and the glTF export (MCP set_bone restFromPose)"
            ));
        if keep.clicked() {
            if let Err(err) = session.pose_to_rest(&name) {
                session.status = err;
            }
            return;
        }
        if started {
            session.begin_gesture();
        }
        if turned.is_some() || scaled {
            let next = crate::rig::BonePose {
                rotation: turned.unwrap_or(extra.rotation),
                scale,
                offset,
            };
            if let Err(err) = session.set_bone_pose(index, next) {
                session.status = err;
            }
        }
        if ui.button(tr!("Reset bone")).clicked() {
            if let Err(err) = session.set_bone_pose(index, crate::rig::BonePose::IDENTITY) {
                session.status = err;
            }
        }
        reach(ui, session, index);
    } else {
        ui.label(
            RichText::new(tr!("Select a bone to pose it."))
                .small()
                .color(DIM),
        );
    }
    ui.add_enabled_ui(!session.pose.is_empty(), |ui| {
        action_button(
            ui,
            session,
            "pose.clear",
            tr!("Clear pose"),
            UiAction::ClearPose,
        );
    });
}

/// Walk cycle: a looping walk in place for the chosen feet (MCP
/// `walk_cycle`), written into the selected clip or a new `walk`.
fn walk_cycle(ui: &mut Ui, session: &mut Session) {
    if session.skeleton.bones.len() < 3 {
        return;
    }
    let known = |name: &str| session.skeleton.index_of(name).is_some();
    if !known(&session.walk.left) || !known(&session.walk.right) {
        if let Some((left, right)) = crate::state::walk::guess_feet(&session.skeleton) {
            session.walk.left = left;
            session.walk.right = right;
        }
    }
    let names: Vec<String> = session
        .skeleton
        .bones
        .iter()
        .map(|bone| bone.name.clone())
        .collect();
    ui.toggle_value(&mut session.walk.open, tr!("Walk cycle"))
        .on_hover_text(tr!("Generate a looping walk for a two-legged rig"));
    if session.walk.open {
        let mut panel = session.walk.clone();
        inspector(ui, "walk-inspector", |ui| {
            for (label, foot, salt) in [
                (tr!("Left foot"), &mut panel.left, "walk-left"),
                (tr!("Right foot"), &mut panel.right, "walk-right"),
            ] {
                prop_label(ui, label);
                egui::ComboBox::from_id_salt(salt)
                    .selected_text(foot.as_str())
                    .show_ui(ui, |ui| {
                        for name in &names {
                            ui.selectable_value(foot, name.clone(), name);
                        }
                    });
                ui.end_row();
            }
            prop_label(ui, tr!("Duration"));
            ui.add(
                egui::DragValue::new(&mut panel.duration)
                    .range(0.05..=60.0)
                    .speed(0.05)
                    .max_decimals(2)
                    .suffix(" s"),
            );
            ui.end_row();
            prop_label(ui, tr!("Keys"));
            ui.add(egui::DragValue::new(&mut panel.keys).range(2..=64));
            ui.end_row();
        });
        panel.keys += panel.keys % 2;
        session.walk = panel.clone();
        let generate = ui.button(tr!("Generate walk")).on_hover_text(format!(
            "{} (MCP walk_cycle)",
            tr!(
                "Key a walk in place into the selected clip, or a new clip named walk: \
                     feet on the ground, knees forward, hips bobbing"
            )
        ));
        if generate.clicked() {
            let name = session
                .selected_clip
                .and_then(|index| session.clips.get(index))
                .map_or_else(|| "walk".to_string(), |clip| clip.name.clone());
            let mut spec = crate::state::walk::WalkSpec::new(&name, &panel.left, &panel.right);
            spec.duration = panel.duration;
            spec.keys = panel.keys as usize;
            if let Err(err) = session.walk_cycle(&spec) {
                session.status = err;
            }
        }
    }
}

/// Reach: inverse kinematics for the selected bone (MCP `solve_ik`). The
/// target starts at the bone's joint; Reach turns its parents so the joint
/// gets there, bent toward the pole when one is on.
fn reach(ui: &mut Ui, session: &mut Session, index: usize) {
    if session.skeleton.parent_index(index).is_none() {
        return;
    }
    if session.reach.bone != Some(index) {
        let joint = crate::rig::posed_joints(&session.skeleton, &session.pose)
            .ok()
            .and_then(|joints| joints.get(index).map(|(point, _)| point.to_array()))
            .unwrap_or(session.skeleton.bones[index].pivot);
        session.reach.bone = Some(index);
        session.reach.target = joint;
        session.reach.pole = joint;
    }
    let mut panel = session.reach;
    let point_fields = |ui: &mut Ui, point: &mut [f32; 3]| {
        axis_row(ui, |ui| {
            for value in point.iter_mut() {
                axis_field(ui, egui::DragValue::new(value).speed(0.1).max_decimals(2));
            }
        });
    };
    inspector(ui, "reach-inspector", |ui| {
        prop_label(ui, tr!("Target"));
        point_fields(ui, &mut panel.target);
        ui.end_row();
        prop_label(ui, tr!("Chain"));
        ui.add(egui::DragValue::new(&mut panel.chain).range(1..=crate::state::ik::MAX_CHAIN as u8))
            .on_hover_text(tr!("How many parents turn: 2 for a hip and knee"));
        ui.end_row();
        ui.checkbox(&mut panel.use_pole, tr!("Pole"))
            .on_hover_text(tr!("The point the chain's middle joint bends toward"));
        if panel.use_pole {
            point_fields(ui, &mut panel.pole);
        }
        ui.end_row();
    });
    session.reach = panel;
    let response = ui.button(tr!("Reach")).on_hover_text(format!(
        "{} (MCP solve_ik)",
        tr!("Turn the parents of this bone so its joint reaches the target")
    ));
    if response.clicked() {
        let name = session.skeleton.bones[index].name.clone();
        let pole = panel.use_pole.then(|| glam::Vec3::from_array(panel.pole));
        match session.solve_ik(
            &name,
            panel.chain as usize,
            glam::Vec3::from_array(panel.target),
            pole,
        ) {
            Ok(reach) if reach.distance >= crate::state::ik::REACHED => {
                session.status = tr_fmt!(
                    "Out of reach by {0} cells",
                    format!("{:.2}", reach.distance)
                );
            }
            Ok(_) => {}
            Err(err) => session.status = err,
        }
    }
}

/// Animation clips: add, delete, and key the current pose at a time.
pub(super) fn clips(ui: &mut Ui, session: &mut Session) {
    section(ui, tr!("Clips"));
    let mut pick = None;
    for (index, clip) in session.clips.iter().enumerate() {
        let keys: usize = clip.tracks.iter().map(|track| track.keys.len()).sum();
        let bones = clip.tracks.len();
        let label = format!(
            "{}  ·  {bones} {}, {keys} {}",
            clip.name,
            if bones == 1 {
                tr!("bone")
            } else {
                tr!("bones")
            },
            if keys == 1 { tr!("key") } else { tr!("keys") },
        );
        if ui
            .selectable_label(session.selected_clip == Some(index), label)
            .clicked()
        {
            pick = Some(index);
        }
    }
    if let Some(index) = pick {
        if session.selected_clip != Some(index) {
            session.selected_key = None;
        }
        session.selected_clip = Some(index);
    }
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut session.clip_draft)
                .desired_width(120.0)
                .hint_text(tr!("New clip")),
        );
        action_button(ui, session, "clip.add", tr!("Add"), UiAction::AddClip);
    });
    if !session.skeleton.bones.is_empty()
        && ui
            .button(tr!("Import clips…"))
            .on_hover_text(format!(
                "{} (MCP retarget_clip)",
                tr!(
                    "Bring the clips of another .vox onto this rig, by bone name, \
                     moves grown to this rig's size"
                )
            ))
            .clicked()
    {
        session.import_clips_dialog();
    }
    walk_cycle(ui, session);
    let Some(index) = session
        .selected_clip
        .filter(|index| *index < session.clips.len())
    else {
        session.selected_clip = None;
        return;
    };
    let mut curve = None;
    for track in &session.clips[index].tracks {
        let times: Vec<String> = track
            .keys
            .iter()
            .map(|key| format!("{:.2}", key.time))
            .collect();
        ui.horizontal_wrapped(|ui| {
            let mut chosen = track.interpolation;
            egui::ComboBox::from_id_salt(("clip-curve", &track.bone))
                .selected_text(crate::i18n::tr(chosen.label()))
                .width(70.0)
                .show_ui(ui, |ui| {
                    for kind in crate::rig::Interpolation::ALL {
                        ui.selectable_value(&mut chosen, kind, crate::i18n::tr(kind.label()));
                    }
                })
                .response
                .on_hover_text(format!(
                    "{} (MCP set_clip_interpolation)",
                    tr!("How this bone moves between its keys")
                ));
            if chosen != track.interpolation {
                curve = Some((track.bone.clone(), chosen));
            }
            ui.label(
                RichText::new(format!("{}: {}", track.bone, times.join(" ")))
                    .small()
                    .monospace()
                    .color(DIM),
            );
        });
    }
    if let Some((bone, kind)) = curve {
        let name = session.clips[index].name.clone();
        if let Err(error) = session.set_clip_interpolation(&name, kind, Some(&bone)) {
            session.status = error;
        }
    }
    timeline(ui, session, index);
    ui.horizontal_wrapped(|ui| {
        let playing = session.playback.playing;
        let play = if playing { tr!("Pause") } else { tr!("Play") };
        if ui
            .button(play)
            .on_hover_text(tr!("Play the clip in the viewport from the playhead"))
            .clicked()
        {
            session.toggle_playback();
        }
        ui.toggle_value(&mut session.playback.looping, tr!("Loop"))
            .on_hover_text(tr!("Start the clip over at its end instead of stopping"));
        ui.label(tr!("Time"));
        let mut time = session.clip_time;
        if ui
            .add(
                egui::DragValue::new(&mut time)
                    .range(0.0..=600.0)
                    .speed(0.05)
                    .max_decimals(2)
                    .suffix(" s"),
            )
            .on_hover_text(tr!(
                "The playhead; the viewport shows the clip's pose there"
            ))
            .changed()
        {
            session.playback.playing = false;
            session.show_clip_time(time);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut session.onion.on, tr!("Onion skin"))
            .on_hover_text(format!(
                "{} (MCP set_view onionSkin)",
                tr!("Outline the parts and skeleton at the keys around the playhead: red before it, green after")
            ));
        if session.onion.on {
            ui.label(tr!("Before"));
            ui.add(
                egui::DragValue::new(&mut session.onion.before)
                    .range(0..=crate::state::timeline::MAX_ONION),
            );
            ui.label(tr!("After"));
            ui.add(
                egui::DragValue::new(&mut session.onion.after)
                    .range(0..=crate::state::timeline::MAX_ONION),
            );
        }
    });
    ui.horizontal_wrapped(|ui| {
        action_button(ui, session, "clip.key", tr!("Key pose"), UiAction::KeyPose);
        if ui
            .add_enabled(
                session.selected_key.is_some(),
                egui::Button::new(tr!("Delete key")),
            )
            .on_hover_text(format!(
                "{} (MCP remove_clip_key)",
                tr!("Remove the key picked on the timeline from every bone")
            ))
            .clicked()
        {
            if let Err(error) = session.remove_selected_key() {
                session.status = error;
            }
        }
        action_button(
            ui,
            session,
            "clip.delete",
            tr!("Delete"),
            UiAction::RemoveClip,
        );
    });
}

/// The selected clip's timeline: a mark for every key time, the playhead,
/// and seconds along the bottom. A click or drag moves the playhead and
/// stops playback.
fn timeline(ui: &mut Ui, session: &mut Session, index: usize) {
    let clip = &session.clips[index];
    let length = crate::sprites::clip_length(clip);
    // An empty or one-key clip still gets a second to scrub over.
    let span = length.max(1.0);
    let mut times: Vec<f32> = clip
        .tracks
        .iter()
        .flat_map(|track| track.keys.iter().map(|key| key.time))
        .collect();
    times.sort_by(f32::total_cmp);
    times.dedup_by(|a, b| (*a - *b).abs() < 1.0e-4);
    let width = ui.available_width().max(60.0);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, 34.0), egui::Sense::click_and_drag());
    let response = response.on_hover_text(tr!(
        "Click or drag to move the playhead; marks are the clip's keys: click one to pick it, drag it to move it"
    ));
    session.note_ui("clip.timeline", "Timeline", rect, UiAction::None);
    let inner = rect.shrink2(egui::vec2(6.0, 4.0));
    let x_of = |time: f32| inner.left() + inner.width() * (time / span).clamp(0.0, 1.0);
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let track_y = inner.top() + 9.0;
    painter.line_segment(
        [
            egui::pos2(inner.left(), track_y),
            egui::pos2(x_of(length), track_y),
        ],
        egui::Stroke::new(2.0, visuals.widgets.inactive.bg_stroke.color),
    );
    let drag_id = ui.scope_id().with("timeline-key-drag");
    // A key being dragged: its old time, drawn where the pointer is.
    let dragging: Option<f32> = ui.data(|d| d.get_temp(drag_id));
    let time_at = |x: f32| ((x - inner.left()) / inner.width()).clamp(0.0, 1.0) * span;
    for time in &times {
        let mut center = egui::pos2(x_of(*time), track_y);
        if dragging.is_some_and(|from| (from - time).abs() < SAME_TIME) {
            if let Some(pos) = response.interact_pointer_pos() {
                center.x = x_of(snap_time(time_at(pos.x)));
            }
        }
        let picked = session
            .selected_key
            .is_some_and(|key| (key - time).abs() < SAME_TIME);
        let r = if picked { 5.5 } else { 4.0 };
        painter.add(egui::Shape::convex_polygon(
            vec![
                center + egui::vec2(0.0, -r),
                center + egui::vec2(r, 0.0),
                center + egui::vec2(0.0, r),
                center + egui::vec2(-r, 0.0),
            ],
            if picked {
                visuals.selection.stroke.color
            } else {
                visuals.text_color()
            },
            egui::Stroke::NONE,
        ));
    }
    // Whole seconds along the bottom.
    let font = egui::FontId::proportional(9.0);
    for second in 0..=(span.floor() as i32).min(60) {
        let x = x_of(second as f32);
        painter.text(
            egui::pos2(x, inner.bottom()),
            egui::Align2::CENTER_BOTTOM,
            format!("{second}"),
            font.clone(),
            DIM,
        );
    }
    let head = session.clip_time.min(span);
    painter.line_segment(
        [
            egui::pos2(x_of(head), rect.top()),
            egui::pos2(x_of(head), rect.bottom()),
        ],
        egui::Stroke::new(2.0, visuals.selection.stroke.color),
    );
    // The key mark under a point, if any.
    let mark_at = |x: f32| {
        times
            .iter()
            .copied()
            .filter(|time| (x_of(*time) - x).abs() <= 6.0)
            .min_by(|a, b| (x_of(*a) - x).abs().total_cmp(&(x_of(*b) - x).abs()))
    };
    let pointer = response.interact_pointer_pos();
    if response.drag_started() {
        // egui starts a drag past its threshold: look where it was pressed.
        let origin = ui.input(|i| i.pointer.press_origin()).or(pointer);
        if let Some(time) = origin.and_then(|pos| mark_at(pos.x)) {
            ui.data_mut(|d| d.insert_temp(drag_id, time));
            session.selected_key = Some(time);
        }
    }
    if let Some(from) = dragging {
        if response.drag_stopped() {
            ui.data_mut(|d| d.remove::<f32>(drag_id));
            if let Some(pos) = pointer.or(ui.ctx().pointer_latest_pos()) {
                let to = snap_time(time_at(pos.x));
                let name = session.clips[index].name.clone();
                match session.move_clip_key(&name, from, to, None) {
                    Ok(_) => {
                        session.selected_key = Some(to);
                        session.show_clip_time(to);
                    }
                    Err(error) => session.status = error,
                }
            }
        }
    } else if let Some(pos) = pointer {
        if response.clicked() || response.dragged() {
            session.playback.playing = false;
            let hit = response.clicked().then(|| mark_at(pos.x)).flatten();
            session.selected_key = hit;
            session.show_clip_time(hit.unwrap_or_else(|| time_at(pos.x)));
        }
    }
}

/// A dragged key lands on a hundredth of a second.
fn snap_time(time: f32) -> f32 {
    (time * 100.0).round() / 100.0
}
