//! Terrain (MCP `terrain`, `tools/terrain.rs`): the active object's ground
//! as hills or an island, water, shore, rock, and roads. The options are the
//! tool's MCP arguments (`Session::op_args`), so the panel sends exactly
//! what MCP would.

use egui::{DragValue, RichText, Ui};
use serde_json::{json, Value};

use super::props::op_choice;
use super::*;

const TOOL: &str = "terrain";

/// A whole-number argument as a drag value; `none` (0) leaves it out.
fn int_arg(ui: &mut Ui, session: &mut Session, key: &str, range: (i64, i64), none: bool) {
    let current = session.op_arg(TOOL, key).as_i64().unwrap_or(0);
    let mut value = current;
    let hint = crate::ops::prop_ui(TOOL, key).tooltip();
    ui.add(DragValue::new(&mut value).range(range.0..=range.1))
        .on_hover_text(hint);
    if value != current {
        let next = if none && value == 0 {
            None
        } else {
            Some(json!(value))
        };
        session.set_op_arg(TOOL, key, next);
    }
}

fn number_arg(ui: &mut Ui, session: &mut Session, key: &str, range: (f64, f64), speed: f64) {
    let current = session.op_arg(TOOL, key).as_f64().unwrap_or(0.0);
    let mut value = current;
    let hint = crate::ops::prop_ui(TOOL, key).tooltip();
    ui.add(
        DragValue::new(&mut value)
            .range(range.0..=range.1)
            .speed(speed)
            .max_decimals(2),
    )
    .on_hover_text(hint);
    if value != current {
        session.set_op_arg(TOOL, key, Some(json!(value)));
    }
}

fn pair_arg(ui: &mut Ui, session: &mut Session, key: &str, fallback: [i64; 2]) {
    let current = match session.op_arg(TOOL, key) {
        Value::Array(v) if v.len() == 2 => [
            v[0].as_i64().unwrap_or(fallback[0]),
            v[1].as_i64().unwrap_or(fallback[1]),
        ],
        _ => fallback,
    };
    let mut value = current;
    for v in &mut value {
        ui.add(DragValue::new(v).range(1..=256));
    }
    if value != current {
        session.set_op_arg(TOOL, key, Some(json!(value)));
    }
}

pub(super) fn terrain(ui: &mut Ui, session: &mut Session) {
    section(ui, tr!("Terrain"));
    ui.label(
        RichText::new(tr!(
            "Ground for a level in this object: hills or an island, water, shore, rock, and roads."
        ))
        .small()
        .color(DIM),
    );
    op_choice(ui, session, TOOL, "kind", None);
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!("Size"));
        pair_arg(ui, session, "size", [64, 64]);
        ui.label(tr!("Height"));
        int_arg(ui, session, "height", (1, 128), false);
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!("Feature"));
        number_arg(ui, session, "feature", (2.0, 512.0), 0.5);
        ui.label(tr!("Roughness"));
        number_arg(ui, session, "roughness", (0.0, 1.0), 0.01);
        ui.label(tr!("Seed"));
        int_arg(ui, session, "seed", (0, u32::MAX as i64), false);
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!("Water level"));
        int_arg(ui, session, "waterLevel", (0, 128), false);
    });
    ui.label(
        RichText::new(tr!("Palette slots; 0 leaves one out."))
            .small()
            .color(DIM),
    );
    ui.horizontal_wrapped(|ui| {
        for (key, label) in [
            ("palette", tr!("Ground")),
            ("sand", tr!("Sand")),
            ("rock", tr!("Rock")),
            ("water", tr!("Water")),
            ("road", tr!("Road")),
        ] {
            ui.label(label);
            int_arg(ui, session, key, (0, 255), key != "palette");
        }
    });
    ui.label(tr!("Roads"));
    ui.add(
        egui::TextEdit::multiline(&mut session.terrain_roads)
            .desired_rows(2)
            .desired_width(f32::INFINITY)
            .hint_text(tr!("One road per line: x y, x y, …")),
    )
    .on_hover_text(crate::ops::prop_ui(TOOL, "roads").tooltip());
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!("Road width"));
        number_arg(ui, session, "roadWidth", (1.0, 32.0), 0.1);
    });
    if ui
        .button(tr!("Build terrain"))
        .on_hover_text(format!(
            "{} (MCP terrain)",
            tr!("Replace the ground in this box, as one undo step")
        ))
        .clicked()
    {
        session.terrain_from_panel();
    }
}
