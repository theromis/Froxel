//! MCP `check_model` and `repair_model`: the Model Check section's findings
//! and repairs (`state/check.rs`) for agents and scripts. A repair is worked
//! out on a fresh check of one object, shown by `dryRun`, and applied as one
//! undo step.
use super::edit::object_arg;
use super::{opt_bool, opt_str};
use crate::state::check::{self, Finding, Kind, Options, Repair, AXES};
use crate::state::{Cell, Cells, Session};
use serde_json::{json, Value};
use std::collections::HashMap;

/// `(x, y, z, slot)` writes; slot 0 removes.
type Writes = Vec<(i32, i32, i32, i32)>;

/// `symmetry`: an axis name, or none.
pub(crate) fn options(params: &Value) -> Result<Options, String> {
    let symmetry = match opt_str(params, "symmetry")? {
        None => None,
        Some(axis) => Some(
            AXES.iter()
                .position(|name| name.eq_ignore_ascii_case(&axis))
                .ok_or_else(|| format!("symmetry must be X, Y, or Z, not `{axis}`"))?,
        ),
    };
    Ok(Options { symmetry })
}

/// `repair`: one of `Repair::ALL` by name.
pub(crate) fn repair_arg(params: &Value) -> Result<Repair, String> {
    let name = opt_str(params, "repair")?.ok_or("repair is required")?;
    Repair::ALL
        .into_iter()
        .find(|repair| repair.name() == name)
        .ok_or_else(|| {
            format!("repair must be remove_stray, keep_largest, or fill_pockets, not `{name}`")
        })
}

/// One finding as MCP and Rhai give it.
pub(crate) fn finding_json(finding: &Finding) -> Value {
    let mut out = json!({
        "object": finding.object,
        "name": finding.name,
        "text": finding.text(),
        "repairs": finding.repairs().iter().map(|r| r.name()).collect::<Vec<_>>(),
    });
    match &finding.kind {
        Kind::Empty => out["kind"] = json!("empty"),
        Kind::Hidden => out["kind"] = json!("hidden"),
        Kind::Disconnected {
            parts,
            details,
            stray,
        } => {
            out["kind"] = json!("disconnected");
            out["parts"] = json!(parts);
            out["details"] = json!(details);
            out["strayVoxels"] = json!(stray.len());
        }
        Kind::Cavities {
            pockets,
            hollow,
            hollow_cells,
        } => {
            out["kind"] = json!("cavities");
            out["pockets"] = json!(pockets.len());
            out["pocketCells"] = json!(pockets.iter().map(Vec::len).sum::<usize>());
            out["hollow"] = json!(hollow);
            out["hollowCells"] = json!(hollow_cells);
        }
        Kind::Asymmetric {
            axis,
            unmatched,
            recolored,
        } => {
            out["kind"] = json!("asymmetric");
            out["axis"] = json!(AXES[*axis]);
            out["unmatched"] = json!(unmatched.len());
            out["recolored"] = json!(recolored);
        }
        Kind::Failed(error) => {
            out["kind"] = json!("failed");
            out["error"] = json!(error);
        }
        Kind::Stopped => {
            out["kind"] = json!("failed");
            out["error"] = json!("the check stopped");
        }
    }
    out
}

/// The repair of `cells` as `(x, y, z, slot)` writes (slot 0 removes) and
/// the reply without `applied`. With no finding offering it there are no
/// writes, `finding` is null, and `text` says what the check found, so a
/// script can repair unconditionally.
pub(crate) fn plan(
    object: usize,
    name: &str,
    cells: &HashMap<Cell, u8>,
    repair: Repair,
) -> Result<(Writes, Value), String> {
    let findings = check::check(
        vec![(object, name.to_string(), false, Cells::from(cells.clone()))],
        Options::default(),
    );
    let Some(finding) = findings
        .iter()
        .find(|finding| finding.repairs().contains(&repair))
    else {
        let found: Vec<String> = findings.iter().map(Finding::text).collect();
        let text = if found.is_empty() {
            format!("Nothing to repair: the check finds nothing in {name}.")
        } else {
            format!(
                "Nothing to repair with {}. {}",
                repair.name(),
                found.join(" ")
            )
        };
        return Ok((
            Vec::new(),
            json!({
                "object": object,
                "name": name,
                "repair": repair.name(),
                "finding": null,
                "removed": 0,
                "filled": 0,
                "text": text,
            }),
        ));
    };
    let (remove, fill) = finding.plan(repair, cells)?;
    let mut writes: Writes = remove.iter().map(|c| (c.0, c.1, c.2, 0)).collect();
    writes.extend(fill.iter().map(|(c, slot)| (c.0, c.1, c.2, *slot as i32)));
    let preview = check::Preview {
        finding: 0,
        repair,
        remove,
        fill,
    };
    Ok((
        writes,
        json!({
            "object": object,
            "name": name,
            "repair": repair.name(),
            "finding": finding.text(),
            "removed": preview.remove.len(),
            "filled": preview.fill.len(),
            "text": preview.text(),
        }),
    ))
}

/// MCP `check_model`: the findings of every object, or of `object`.
pub(super) fn check_model(session: &Session, params: &Value) -> Result<Value, String> {
    let options = options(params)?;
    let only = object_arg(session, params, "object")?;
    let input = session
        .objects
        .iter()
        .enumerate()
        .filter(|(index, _)| only.is_none_or(|only| only == *index))
        .map(|(index, o)| (index, o.name.clone(), o.hidden, o.cells.clone()))
        .collect();
    let findings = check::check(input, options);
    Ok(json!({
        "count": findings.len(),
        "findings": findings.iter().map(finding_json).collect::<Vec<_>>(),
        "contact": check::CONTACT,
    }))
}

/// MCP `repair_model`: one repair of `object` (the active one by default),
/// one undo step; `dryRun` only reports it.
pub(super) fn repair_model(session: &mut Session, params: &Value) -> Result<Value, String> {
    let repair = repair_arg(params)?;
    let object = object_arg(session, params, "object")?.unwrap_or(session.selected);
    let target = &session.objects[object];
    let (writes, mut reply) = plan(object, &target.name, &target.cells, repair)?;
    let dry = opt_bool(params, "dryRun")?.unwrap_or(false) || writes.is_empty();
    if !dry {
        session.transaction(|doc| {
            let cells = &mut doc.objects[object].cells;
            for &(x, y, z, slot) in &writes {
                if slot == 0 {
                    cells.remove(&(x, y, z));
                } else {
                    cells.insert((x, y, z), slot as u8);
                }
            }
            Ok(())
        })?;
        session.mesh_epoch = session.mesh_epoch.wrapping_add(1);
    }
    reply["applied"] = json!(!dry);
    reply["voxels"] = json!(session.objects[object].cells.len());
    Ok(reply)
}
