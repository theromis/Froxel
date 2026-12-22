//! The texts the visionOS shell (`TabletopUI`) shows, kept here so they go
//! into every `locales/*.tsv` catalog with the core's own. Swift writes each
//! as `L("...")` (`L("...", arg)` for one with `{0}`) and gets it through
//! `froxel_tt_text`, which refuses a text not in [`TEXTS`];
//! `tests/tabletop_shell.rs` checks the Swift sources and this list agree.

/// Every text the shell shows, in English, the catalog key.
pub const TEXTS: &[&str] = &[
    // The control window.
    tr_mark!("Froxel core"),
    tr_mark!("Recover unsaved work?"),
    tr_mark!("Recover"),
    tr_mark!("Later"),
    tr_mark!("Replace the unsaved model?"),
    tr_mark!("Save first"),
    tr_mark!("Discard changes"),
    tr_mark!("Cancel"),
    tr_mark!("The table has changes that are not saved."),
    tr_mark!("Space"),
    tr_mark!("Leave the table"),
    tr_mark!("Build on a table"),
    tr_mark!("Placement"),
    tr_mark!("Place the base in front of you, or pinch a highlighted table."),
    tr_mark!("Pinch a table to place the base, then confirm."),
    tr_mark!("Place in front of me"),
    tr_mark!("Turn left"),
    tr_mark!("Turn right"),
    tr_mark!("Cell"),
    tr_mark!("{0} cm"),
    tr_mark!("Confirm placement"),
    tr_mark!("Place again"),
    tr_mark!("Hold still, finding your table."),
    tr_mark!("Edit"),
    tr_mark!("Mode"),
    tr_mark!("Add"),
    tr_mark!("Paint"),
    tr_mark!("Erase"),
    tr_mark!("Undo"),
    tr_mark!("Redo"),
    tr_mark!("Lock"),
    tr_mark!("Cells: {0}"),
    tr_mark!("Build with my hands"),
    tr_mark!("Colour {0}"),
    tr_mark!("Brush"),
    tr_mark!("Brush size: {0}"),
    tr_mark!("Mirror"),
    tr_mark!("Off"),
    tr_mark!("Left–right"),
    tr_mark!("Front–back"),
    tr_mark!("With hands on, turn your other palm toward you for colours, size and mirror."),
    tr_mark!("Library"),
    tr_mark!("Place {0} on the table"),
    tr_mark!("Opens a copy on the base. Pinch with both hands to move, turn or scale it."),
    tr_mark!("File"),
    tr_mark!("Save to Documents"),
    tr_mark!("Open…"),
    tr_mark!("New"),
    tr_mark!("Export USDZ"),
    tr_mark!("Share {0}"),
    // Status lines.
    tr_mark!("The Froxel core did not start: {0}"),
    tr_mark!("The table did not open. Try again."),
    tr_mark!("The move was cancelled."),
    tr_mark!("Exported {0}."),
    tr_mark!("Building {0}…"),
    tr_mark!("Opened a copy of {0}. Pinch with both hands to move, turn or scale it."),
    tr_mark!("Recovered unsaved work."),
];

/// `english` in the language shown, `{0}` filled with `arg`; `None` for a
/// text not in [`TEXTS`].
pub fn text(english: &str, arg: &str) -> Option<String> {
    let known = TEXTS.iter().find(|text| **text == english)?;
    Some(crate::i18n::fill(crate::i18n::tr(known), &[&arg]))
}

#[cfg(test)]
#[path = "../../tests/tabletop_shell.rs"]
mod tests;
