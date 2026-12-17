//! The active object's link to a template (`state/links.rs`): Place linked
//! copy (MCP `instance_object`), the template's name and instance count,
//! Select instances, the recolor override (MCP `set_instance`), and Make
//! independent (MCP `make_independent`).

use egui::{DragValue, RichText, Ui};

use super::*;

enum Change {
    Place,
    Select,
    Independent,
    Recolor(Vec<(u8, u8)>),
}

pub(super) fn instances(ui: &mut Ui, session: &mut Session) {
    section(ui, tr!("Linked instance"));
    let index = session.selected;
    let Some(object) = session.objects.get(index) else {
        return;
    };
    let mut change = None;
    let can_place =
        object.modifiers.is_none() && (object.link.is_some() || !object.cells.is_empty());
    match object.link.clone() {
        None => {
            ui.label(
                RichText::new(tr!(
                    "Copies that share these voxels: editing one changes them all."
                ))
                .small()
                .color(DIM),
            );
        }
        Some(link) => {
            let count = session.instances_of(&link.template.id).len();
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!("Template"));
                let id = ui.make_persistent_id(("template-name", &link.template.id));
                let mut name = ui
                    .data_mut(|d| d.get_temp::<String>(id))
                    .unwrap_or_else(|| link.template.name.clone());
                let response = ui
                    .add(
                        egui::TextEdit::singleline(&mut name)
                            .id(id)
                            .desired_width(120.0),
                    )
                    .on_hover_text("(MCP set_instance templateName)");
                if response.changed() {
                    ui.data_mut(|d| d.insert_temp(id, name.clone()));
                }
                if response.lost_focus() {
                    ui.data_mut(|d| d.remove::<String>(id));
                    let name = name.trim();
                    if !name.is_empty()
                        && name != link.template.name
                        && !ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        if let Err(err) = session.set_instance(index, None, Some(name)) {
                            session.status = err;
                        }
                    }
                }
                ui.label(trf!("Instances: {0}", count));
            });
            ui.label(tr!("Recolor")).on_hover_text(tr!(
                "Show a template slot as another slot in this instance only"
            ));
            let mut pairs = link.recolor.clone();
            let mut edited = false;
            let mut remove = None;
            for (at, (from, to)) in pairs.iter_mut().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr!("from"));
                    edited |= ui.add(DragValue::new(from).range(1..=255)).changed();
                    ui.label(tr!("to"));
                    edited |= ui.add(DragValue::new(to).range(1..=255)).changed();
                    if ui.button("✕").on_hover_text(tr!("Remove")).clicked() {
                        remove = Some(at);
                    }
                });
            }
            if let Some(at) = remove {
                pairs.remove(at);
                edited = true;
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(tr!("Add"))
                    .on_hover_text("(MCP set_instance recolor)")
                    .clicked()
                {
                    // The first template slot not yet overridden, shown as
                    // the active slot.
                    let mut slots: Vec<u8> = link.template.cells.values().copied().collect();
                    slots.sort_unstable();
                    slots.dedup();
                    let Some(from) = slots
                        .into_iter()
                        .find(|slot| !pairs.iter().any(|(f, _)| f == slot))
                    else {
                        return;
                    };
                    let to = if session.active_slot == from {
                        from % 255 + 1
                    } else {
                        session.active_slot.max(1)
                    };
                    pairs.push((from, to));
                    edited = true;
                }
            });
            if edited {
                change = Some(Change::Recolor(pairs));
            }
        }
    }
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(can_place, egui::Button::new(tr!("Place linked copy")))
            .on_hover_text(format!(
                "{} (MCP instance_object)",
                tr!("Add a linked copy beside this object; the first one makes it a template")
            ))
            .clicked()
        {
            change = Some(Change::Place);
        }
        let linked = session.active().link.is_some();
        if linked
            && ui
                .button(tr!("Select instances"))
                .on_hover_text(tr!("Select every instance of this template"))
                .clicked()
        {
            change = Some(Change::Select);
        }
        if linked
            && ui
                .button(tr!("Make independent"))
                .on_hover_text(format!(
                    "{} (MCP make_independent)",
                    tr!("Keep these voxels and stop following the template")
                ))
                .clicked()
        {
            change = Some(Change::Independent);
        }
    });
    let result = match change {
        None => return,
        Some(Change::Place) => session.place_linked_copy().map(|_| ()),
        Some(Change::Select) => {
            session.select_instances();
            Ok(())
        }
        Some(Change::Independent) => session.make_independent(index).map(|_| ()),
        Some(Change::Recolor(pairs)) => session.set_instance(index, Some(pairs), None),
    };
    if let Err(error) = result {
        session.status = error;
    }
}

/// Scatter copies (MCP `scatter_instances`, `state/scatter.rs`): linked
/// copies of the active object at seeded places around it, with bounds for
/// spacing, scale, and turn, a preview in the viewport, and one undo step.
pub(super) fn scatter(ui: &mut Ui, session: &mut Session) {
    section(ui, tr!("Scatter copies"));
    let Some(object) = session.objects.get(session.selected) else {
        return;
    };
    let can_place =
        object.modifiers.is_none() && (object.link.is_some() || !object.cells.is_empty());
    ui.label(
        RichText::new(tr!(
            "Linked copies of this object at random places around it, from a seed."
        ))
        .small()
        .color(DIM),
    );
    let mut go = false;
    // Objects the copies may stand on: every other object.
    let selected = session.selected;
    let others: Vec<String> = session
        .objects
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != selected)
        .map(|(_, o)| o.name.clone())
        .collect();
    {
        let panel = &mut session.instance_scatter;
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("Count"));
            ui.add(DragValue::new(&mut panel.count).range(1..=4096))
                .on_hover_text("(MCP scatter_instances count)");
            ui.label(tr!("Reach"));
            ui.add(DragValue::new(&mut panel.reach).range(1..=512))
                .on_hover_text(tr!(
                    "Half the side of the square around this object's base the copies stand in"
                ));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("Spacing"));
            ui.add(
                DragValue::new(&mut panel.spacing)
                    .range(0.0..=256.0)
                    .speed(0.2)
                    .max_decimals(1),
            )
            .on_hover_text(tr!(
                "Least distance between two copies' bases, counting the copies already standing"
            ));
            ui.label(tr!("Seed"));
            ui.add(DragValue::new(&mut panel.seed).range(0..=u32::MAX as u64))
                .on_hover_text("(MCP scatter_instances seed)");
            if ui
                .small_button("🎲")
                .on_hover_text(tr!("Draw a new seed"))
                .clicked()
            {
                // The next seed of a fixed sequence, so the dice is reproducible.
                let next = panel.seed.wrapping_mul(6_364_136_223_846_793_005);
                panel.seed = (next.wrapping_add(1_442_695_040_888_963_407) >> 33) & 0xffff;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("Scale"));
            let (mut lo, mut hi) = panel.scale;
            ui.add(DragValue::new(&mut lo).range(1..=8))
                .on_hover_text(tr!("Whole-number scale bounds, min and max"));
            ui.add(DragValue::new(&mut hi).range(1..=8))
                .on_hover_text(tr!("Whole-number scale bounds, min and max"));
            panel.scale = (lo.min(hi), hi.max(lo));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("Rotation"));
            let hint = tr!("Turn bounds about Z in degrees; every multiple of 90 inside is drawn");
            let (mut lo, mut hi) = panel.rotation;
            ui.add(
                DragValue::new(&mut lo)
                    .range(-360..=360)
                    .speed(90.0 / 8.0)
                    .suffix("°"),
            )
            .on_hover_text(hint);
            ui.add(
                DragValue::new(&mut hi)
                    .range(-360..=360)
                    .speed(90.0 / 8.0)
                    .suffix("°"),
            )
            .on_hover_text(hint);
            panel.rotation = (lo.min(hi), hi.max(lo));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("On"));
            let none = tr!("Plane");
            let shown = if panel.surface.is_empty() {
                none.to_string()
            } else {
                panel.surface.clone()
            };
            egui::ComboBox::from_id_salt("scatter-surface")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut panel.surface, String::new(), none);
                    for name in &others {
                        ui.selectable_value(&mut panel.surface, name.clone(), name);
                    }
                })
                .response
                .on_hover_text(format!(
                    "{} (MCP scatter_instances surface)",
                    tr!("Stand the copies on top of another object, such as a terrain, instead of a plane at this object's base")
                ));
            if !panel.surface.is_empty() {
                ui.label(tr!("Avoid"));
                ui.add(egui::TextEdit::singleline(&mut panel.avoid).desired_width(60.0))
                    .on_hover_text(format!(
                        "{} (MCP scatter_instances avoidSlots)",
                        tr!("Palette indices of surface tops where no copy stands, such as water or a road, apart by spaces")
                    ));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut panel.brush, tr!("Brush"))
                .on_hover_text(tr!(
                "In Object mode, drag in the viewport to paint linked copies along the stroke, \
                 Spacing apart; they are placed as one undo step when the stroke ends"
            ));
            ui.toggle_value(&mut panel.preview, tr!("Preview"))
                .on_hover_text(tr!("Show the planned copies as boxes before placing them"));
            go = ui
                .add_enabled(can_place, egui::Button::new(tr!("Scatter")))
                .on_hover_text(format!(
                    "{} (MCP scatter_instances)",
                    tr!("Place the planned copies, as one undo step")
                ))
                .clicked();
        });
    }
    session.refresh_scatter_preview();
    // The count of the planned scatter, or of the stroke being painted.
    if session.instance_scatter.preview || session.brushing() {
        let planned = session.instance_scatter.preview_boxes().len();
        ui.label(
            RichText::new(trf!("Planned: {0}", planned))
                .small()
                .color(DIM),
        );
    }
    if go {
        session.scatter_copies_from_panel();
    }
}
