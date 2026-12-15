//! A small stroke stores the old values for its touched cells. Other
//! operations keep the usual complete snapshot. A patch is only valid when
//! its source map is exactly the map held by the corresponding checkpoint.
use super::{Cell, Cells, Session, Snapshot};
use std::collections::HashMap;
use std::sync::{Arc, Weak};

type Map = HashMap<Cell, u8>;
type Changes = HashMap<Cell, Option<u8>>;

pub(super) struct Journal {
    base: Weak<Map>,
    old: Changes,
}

impl Clone for Cells {
    fn clone(&self) -> Self {
        Self(self.0.clone(), None, Trace::default())
    }
}

static NEXT_TRACE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Cells logged before a log starts over with a new id.
const TRACE_CAP: usize = 1 << 16;

/// The cells changed since a log began, for the viewport's chunk index
/// (`Cells::trace`): it rebuilds only the chunks they touch.
#[derive(Default)]
pub(crate) struct Trace {
    pub(super) id: u64,
    pub(super) cells: Vec<Cell>,
}

impl Trace {
    /// Start a new log: readers of the old one rebuild everything once.
    pub(super) fn restart(&mut self) {
        self.id = NEXT_TRACE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.cells.clear();
    }

    fn note(&mut self, cell: Cell) {
        if self.id == 0 || self.cells.len() >= TRACE_CAP {
            self.restart();
        } else {
            self.cells.push(cell);
        }
    }
}

impl Cells {
    pub(super) fn equals_base(&self, other: &Self) -> Option<bool> {
        let journal = self.1.as_ref()?;
        let parent = journal.base.upgrade()?;
        Arc::ptr_eq(&parent, &other.0).then(|| {
            journal
                .old
                .iter()
                .all(|(cell, value)| self.get(cell).copied() == *value)
        })
    }

    fn record(&mut self, cell: Cell) {
        if Arc::strong_count(&self.0) > 1 {
            self.1 = (self.len() >= 1024).then(|| {
                Box::new(Journal {
                    base: Arc::downgrade(&self.0),
                    old: HashMap::new(),
                })
            });
        }
        if let Some(log) = &mut self.1 {
            if log.old.len() >= 4096 || log.old.len() >= self.0.len() / 8 {
                self.1 = None;
            } else {
                log.old
                    .entry(cell)
                    .or_insert_with(|| self.0.get(&cell).copied());
            }
        }
    }

    pub fn insert(&mut self, cell: Cell, slot: u8) -> Option<u8> {
        if self.get(&cell) == Some(&slot) {
            return Some(slot);
        }
        self.record(cell);
        self.2.note(cell);
        Arc::make_mut(&mut self.0).insert(cell, slot)
    }

    pub fn remove(&mut self, cell: &Cell) -> Option<u8> {
        self.get(cell)?;
        self.record(*cell);
        self.2.note(*cell);
        Arc::make_mut(&mut self.0).remove(cell)
    }
}

pub(super) struct Step {
    pub(super) snapshot: Snapshot,
    patches: Vec<(usize, Changes)>,
}

impl Step {
    pub(super) fn capture(mut snapshot: Snapshot, session: &mut Session) -> Self {
        let mut patches = Vec::new();
        for (i, (old, current)) in snapshot
            .objects
            .iter_mut()
            .zip(&mut session.objects)
            .enumerate()
        {
            let Some(log) = current.cells.1.take() else {
                continue;
            };
            if log
                .base
                .upgrade()
                .is_some_and(|base| Arc::ptr_eq(&base, &old.cells.0))
            {
                old.cells = Cells::default();
                patches.push((i, log.old));
            }
        }
        Self { snapshot, patches }
    }

    /// Swap the saved values with the live cells to produce the inverse step.
    pub(super) fn apply(mut self, session: &mut Session) -> Self {
        for (i, changes) in &mut self.patches {
            let mut cells = std::mem::take(&mut session.objects[*i].cells);
            cells.1 = None;
            let map = Arc::make_mut(&mut cells.0);
            for (&cell, value) in changes.iter_mut() {
                *value = match *value {
                    Some(slot) => map.insert(cell, slot),
                    None => map.remove(&cell),
                };
            }
            for &cell in changes.keys() {
                cells.2.note(cell);
            }
            self.snapshot.objects[*i].cells = cells;
        }
        self.snapshot = session.restore(self.snapshot);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn large() -> Session {
        let mut session = Session::new();
        session.objects[0].cells = (0..4096).map(|i| ((i % 64, i / 64, 0), 1)).collect();
        session.mark_clean();
        session
    }

    #[test]
    fn reversible_patches_keep_first_value_and_survive_full_steps() {
        let mut s = large();
        let before = s.snapshot();
        s.checkpoint();
        let cells = &mut s.objects[0].cells;
        cells.insert((0, 0, 0), 2);
        cells.insert((0, 0, 0), 3);
        cells.remove(&(1, 0, 0));
        cells.insert((2, 0, 1), 4);
        s.commit();
        assert_eq!(s.undo[0].patches[0].1.len(), 3);
        let middle = s.snapshot();
        s.checkpoint();
        s.objects[0].cells.insert((0, 0, 0), 9);
        s.objects[0].cells.retain(|cell, _| cell.0 < 4);
        s.commit();
        assert!(s.undo[1].patches.is_empty());
        let after = s.snapshot();
        for _ in 0..3 {
            s.undo();
            assert!(s.snapshot() == middle);
            s.undo();
            assert!(s.snapshot() == before);
            s.redo();
            assert!(s.snapshot() == middle);
            s.redo();
            assert!(s.snapshot() == after);
        }
    }

    #[test]
    fn reverted_stroke_creates_no_history_and_panic_restores_a_patch() {
        let mut s = large();
        let original = s.snapshot();
        s.checkpoint();
        s.objects[0].cells.remove(&(0, 0, 0));
        s.objects[0].cells.insert((0, 0, 0), 1);
        s.commit();
        assert!(!s.can_undo());
        let mark = s.undo_mark();
        s.write_cells(&[(0, 0, 0, 3)]).unwrap();
        assert!(!s.undo[0].patches.is_empty());
        s.recover_from_panic(mark);
        assert!(s.snapshot() == original);
    }

    #[test]
    fn journal_with_an_intermediate_clone_falls_back_to_snapshot() {
        let mut s = large();
        let original = s.snapshot();
        s.checkpoint();
        s.objects[0].cells.insert((0, 0, 0), 2);
        let interim = s.snapshot();
        s.objects[0].cells.insert((1, 0, 0), 3);
        s.commit();
        assert!(s.undo[0].patches.is_empty());
        s.undo();
        assert!(s.snapshot() == original);
        assert_eq!(interim.objects[0].cells[&(0, 0, 0)], 2);
    }
}
