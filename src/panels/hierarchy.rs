//! The active object's place in the scene tree (`state/hierarchy.rs`):
//! Parent (MCP `set_parent`), Group selection (MCP `group_objects`),
//! Ungroup (MCP `ungroup`), and the grid and connector snaps (MCP
//! `snap_object`).

use egui::{DragValue, RichText, Ui};

use super::*;
use crate::state::MarkerKind;

enum Change {
    Parent(Option<usize>),
    Group,
    Ungroup,
    Grid(i32),
    Meet(String, String),
}

pub(super) fn hierarchy(ui: &mut Ui, session: &mut Session) {
    section(ui, tr!("Hierarchy"));
    let index = session.selected;
    let Some(object) = session.objects.get(index) else {
        return;
    };
    ui.label(
        RichText::new(tr!("Objects below this one move, turn, and snap with it."))
            .small()
            .color(DIM),
    );
    let mut change = None;
    let below = session.descendants(index);
    let current = session.parent_index(index);
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!("Parent"));
        let shown = current
            .map(|p| session.objects[p].name.clone())
            .or_else(|| object.parent.clone())
            .unwrap_or_else(|| tr!("None").to_string());
        egui::ComboBox::from_id_salt("hierarchy-parent")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(current.is_none(), tr!("None"))
                    .clicked()
                {
                    change = Some(Change::Parent(None));
                }
                for (other, candidate) in session.objects.iter().enumerate() {
                    if other == index || below.contains(&other) {
                        continue;
                    }
                    if ui
                        .selectable_label(current == Some(other), &candidate.name)
                        .clicked()
                    {
                        change = Some(Change::Parent(Some(other)));
                    }
                }
            })
            .response
            .on_hover_text("(MCP set_parent)");
        let children = session
            .parent_indices()
            .iter()
            .filter(|p| **p == Some(index))
            .count();
        ui.label(trf!("Children: {0}", children));
    });
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(tr!("Group selection"))
            .on_hover_text(format!(
                "{} (MCP group_objects)",
                tr!("Group the selected objects under a new empty object")
            ))
            .clicked()
        {
            change = Some(Change::Group);
        }
        if ui
            .add_enabled(
                !below.is_empty() || object.cells.is_empty(),
                egui::Button::new(tr!("Ungroup")),
            )
            .on_hover_text(format!(
                "{} (MCP ungroup)",
                tr!("Give the children to this object's parent and remove it when empty")
            ))
            .clicked()
        {
            change = Some(Change::Ungroup);
        }
    });
    let grid_id = egui::Id::unique("hierarchy-grid");
    let mut grid: i32 = ui.data_mut(|d| *d.get_temp_mut_or(grid_id, 4));
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!("Grid"));
        if ui
            .add(DragValue::new(&mut grid).range(1..=crate::state::hierarchy::MAX_GRID))
            .changed()
        {
            ui.data_mut(|d| d.insert_temp(grid_id, grid));
        }
        if ui
            .button(tr!("Snap to grid"))
            .on_hover_text(format!(
                "{} (MCP snap_object grid)",
                tr!("Move this object and everything below it so its lowest corner lands on the grid")
            ))
            .clicked()
        {
            change = Some(Change::Grid(grid));
        }
    });
    let connectors = |owner: Option<&str>, own: bool| -> Vec<String> {
        session
            .markers
            .iter()
            .filter(|m| matches!(m.kind, MarkerKind::Connector { .. }))
            .filter(|m| (Some(m.object.as_str()) == owner) == own)
            .map(|m| m.name.clone())
            .collect()
    };
    let own = connectors(Some(object.name.as_str()), true);
    let others = connectors(Some(object.name.as_str()), false);
    if !own.is_empty() && !others.is_empty() {
        let pick_id = egui::Id::unique("hierarchy-meet");
        let (mut from, mut to): (String, String) =
            ui.data_mut(|d| d.get_temp::<(String, String)>(pick_id).unwrap_or_default());
        if !own.contains(&from) {
            from = own[0].clone();
        }
        if !others.contains(&to) {
            to = others[0].clone();
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("Connector"));
            egui::ComboBox::from_id_salt("hierarchy-connector")
                .selected_text(from.clone())
                .show_ui(ui, |ui| {
                    for name in &own {
                        ui.selectable_value(&mut from, name.clone(), name);
                    }
                });
            egui::ComboBox::from_id_salt("hierarchy-to")
                .selected_text(to.clone())
                .show_ui(ui, |ui| {
                    for name in &others {
                        ui.selectable_value(&mut to, name.clone(), name);
                    }
                });
            if ui
                .button(tr!("Meet"))
                .on_hover_text(format!(
                    "{} (MCP snap_object connector)",
                    tr!("Move this object so its connector meets the connector of another object")
                ))
                .clicked()
            {
                change = Some(Change::Meet(from.clone(), to.clone()));
            }
        });
        ui.data_mut(|d| d.insert_temp(pick_id, (from, to)));
    }
    let result = match change {
        None => return,
        Some(Change::Parent(parent)) => session.set_parent(index, parent),
        Some(Change::Group) => {
            let members = if session.object_selection.is_empty() {
                vec![index]
            } else {
                session.object_selection.clone()
            };
            session.group_objects(&members, None).map(|_| ())
        }
        Some(Change::Ungroup) => session.ungroup(index).map(|_| ()),
        Some(Change::Grid(grid)) => session.snap_to_grid(index, grid).map(|_| ()),
        Some(Change::Meet(from, to)) => session.snap_connector(&from, &to).map(|_| ()),
    };
    if let Err(error) = result {
        session.status = error;
    }
}
