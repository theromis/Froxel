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
