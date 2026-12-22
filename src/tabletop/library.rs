//! Open the shared editor catalog as copies on the table.
use super::Tabletop;
pub(super) use crate::state::library::BUNDLED as ENTRIES;

/// The longest side a model opened from the library is fitted to on the
/// table, metres.
pub const FIT_METRES: f32 = 0.3;

impl Tabletop {
    /// Open library model `index` as a copy in place of the document.
    /// Refused (the document untouched) while it has unsaved changes unless
    /// `discard`, so nothing is lost by a stray pinch. The copy has no file
    /// and counts as unsaved from its first edit on: going through the
    /// library asks nothing. The
    /// model stands on the middle of the base, its cells sized so its
    /// longest side is about [`FIT_METRES`] (one of the snapped sizes before
    /// placing, any size within the scale range once placed).
    pub fn open_library(&mut self, index: usize, discard: bool) -> Result<(), String> {
        let entry = ENTRIES
            .get(index)
            .ok_or_else(|| format!("No library model {index}"))?;
        self.cancel_all();
        if !discard && self.has_unsaved_changes() {
            return Err(
                "The table has unsaved changes. Save them, or open the model anyway.".into(),
            );
        }
        let bytes = entry.bytes()?;
        self.session.open_library_copy(&entry.name, &bytes)?;
        self.session.tabletop_accept();
        self.after_load();
        // Stand the copy on the anchor, whatever the old focus was.
        self.placement.focus = self.build.focus();
        let side = super::world_bounds(&self.session)
            .map(|(lo, hi)| (hi.0 - lo.0).max(hi.1 - lo.1).max(hi.2 - lo.2) + 1)
            .unwrap_or(1)
            .max(1) as f32;
        let fitted = FIT_METRES / side;
        self.placement.cell = match self.stage {
            super::Stage::Placed | super::Stage::Lost => super::placement::clamp_cell(fitted),
            _ => super::placement::snap_cell(fitted),
        };
        self.placement_epoch = self.placement_epoch.wrapping_add(1);
        self.status = trf!("Opened a copy of {0}.", entry.name);
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/tabletop_library.rs"]
mod tests;
