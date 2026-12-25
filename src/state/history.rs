//! A small stroke stores the old values for its touched cells. Other
//! operations keep the usual complete snapshot. A patch is only valid when
//! its source map is exactly the map held by the corresponding checkpoint.
//!
//! The undo checkpoint does not hold a large object's map: holding it made
//! the first write after every checkpoint copy the whole map (1.8 ms for 2M
//! cells on an M4, 135 ms on a moto g6). The checkpoint keeps an empty
//! stand-in, the live cells keep a journal pointing at it, and the old map
//! is rebuilt (the live map, its journal undone) only when a patch will not
//! do: a change too large to log, a write through the map itself, another
//! holder of the map, the live cells dropped, or the checkpoint restored.
//! The rebuilt map goes into the journal's [`Slot`], where the checkpoint
//! finds it ([`Deferred`]).
use super::{Cell, Cells, Session, Snapshot};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, Weak};

type Map = HashMap<Cell, u8>;
type Changes = HashMap<Cell, Option<u8>>;

/// Where a deferred checkpoint's old map lands once it has to be rebuilt.
pub(super) type Slot = Arc<Mutex<Option<Arc<Map>>>>;

/// Objects smaller than this are copied into the checkpoint as before.
const DEFER_FROM: usize = 1024;

pub(super) struct Journal {
    base: Weak<Map>,
    old: Changes,
    /// Set when the checkpoint holds a stand-in, not the old map.
    slot: Option<Slot>,
    /// The live map's storage at the checkpoint, and whether it is still
    /// untouched: a write in place clears it, a copy on write leaves it. An
    /// untouched one is the old map itself, so the checkpoint gets the very
    /// same storage back (modifier stacks tell a hand edit by storage).
    original: Weak<Map>,
    pristine: bool,
}

/// A checkpoint object whose cells are a stand-in: index in the snapshot,
/// the stand-in, and the slot its old map is rebuilt into.
pub(super) struct Deferred {
    index: usize,
    stand_in: Weak<Map>,
    slot: Slot,
}

impl Drop for Cells {
    fn drop(&mut self) {
        self.settle();
    }
}

impl Clone for Cells {
    fn clone(&self) -> Self {
        let trace = Trace {
            digest: self.2.digest,
            reach: self.2.reach.clone(),
            ..Trace::default()
        };
        Self(self.0.clone(), None, trace)
    }
}

/// A content digest: the wrapping sum of a 128-bit hash of every cell and
/// its slot, so a write adds and takes away one term. Equal digests and
/// lengths are taken as equal maps (a false match is about 2^-128).
pub(super) type Digest = (u64, u64);

fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn term(cell: Cell, slot: u8) -> Digest {
    let a = (cell.0 as u32 as u64) | (cell.1 as u32 as u64) << 32;
    let b = (cell.2 as u32 as u64) | (slot as u64) << 32;
    (
        mix(mix(a ^ 0x9e37_79b9_7f4a_7c15) ^ b),
        mix(mix(b ^ 0xd1b5_4a32_d192_ed03) ^ a.rotate_left(17)),
    )
}

fn add(digest: &mut Digest, cell: Cell, slot: u8) {
    let t = term(cell, slot);
    digest.0 = digest.0.wrapping_add(t.0);
    digest.1 = digest.1.wrapping_add(t.1);
}

fn take(digest: &mut Digest, cell: Cell, slot: u8) {
    let t = term(cell, slot);
    digest.0 = digest.0.wrapping_sub(t.0);
    digest.1 = digest.1.wrapping_sub(t.1);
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
    /// The storage this log began from, when it began at a map not changed
    /// since it was made or cloned (id 0): a reader that saw that storage at
    /// id 0 reads on from the log instead of rebuilding everything. That is
    /// the first edit after opening a file, cloning, or an undo.
    pub(super) from: Option<Weak<Map>>,
    /// The map's content digest, kept up by every logged write; `None`
    /// until asked for, and after a write through the map itself.
    pub(super) digest: Option<Digest>,
    /// [`Cells::reach`], kept up by every logged write; unset as `digest` is.
    pub(super) reach: OnceLock<Option<(Cell, Cell)>>,
}

impl Trace {
    /// Start a new log: readers of the old one rebuild everything once.
    pub(super) fn restart(&mut self) {
        self.id = NEXT_TRACE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.cells.clear();
        self.from = None;
    }

    /// Before a write to `storage`: a map at id 0 starts a log that names it.
    fn begin(&mut self, storage: &Arc<Map>) {
        if self.id == 0 {
            self.restart();
            self.from = Some(Arc::downgrade(storage));
        }
    }

    fn note(&mut self, cell: Cell) {
        if let Some(reach) = self.reach.get_mut() {
            let (min, max) = reach.get_or_insert((cell, cell));
            *min = (min.0.min(cell.0), min.1.min(cell.1), min.2.min(cell.2));
            *max = (max.0.max(cell.0), max.1.max(cell.1), max.2.max(cell.2));
        }
        if self.id == 0 || self.cells.len() >= TRACE_CAP {
            self.restart();
        } else {
            self.cells.push(cell);
        }
    }
}

impl Cells {
    /// End a deferred journal whose checkpoint is still waiting: rebuild the
    /// old map (this map with the journal's first values put back) into its
    /// slot. A journal of a checkpoint already gone is dropped for nothing.
    pub(super) fn settle(&mut self) {
        let Some(log) = self.1.take() else {
            return;
        };
        let Some(slot) = log.slot else {
            return;
        };
        if log.base.strong_count() == 0 {
            return;
        }
        let untouched = if log.old.is_empty() {
            // Nothing changed yet: the old map is this one, shared.
            Some(self.0.clone())
        } else if log.pristine {
            log.original
                .upgrade()
                .filter(|original| !Arc::ptr_eq(original, &self.0))
        } else {
            None
        };
        if let Some(old) = untouched {
            if let Ok(mut held) = slot.lock() {
                held.get_or_insert(old);
            };
            return;
        }
        let mut old = (*self.0).clone();
        for (cell, value) in log.old {
            match value {
                Some(slot) => old.insert(cell, slot),
                None => old.remove(&cell),
            };
        }
        if let Ok(mut held) = slot.lock() {
            held.get_or_insert(Arc::new(old));
        };
    }

    /// The content digest, computed once when unknown and kept up after.
    pub(super) fn digest(&mut self) -> Digest {
        if let Some(digest) = self.2.digest {
            return digest;
        }
        let mut digest = (0, 0);
        for (&cell, &slot) in self.0.iter() {
            add(&mut digest, cell, slot);
        }
        self.2.digest = Some(digest);
        digest
    }

    /// A box around every cell, for the pointer's rays: looked for once, and
    /// larger than the cells after the outer ones are taken away.
    pub(super) fn reach(&self) -> Option<(Cell, Cell)> {
        let reach = &self.2.reach;
        *reach.get_or_init(|| super::occupied_bounds(&self.0))
    }

    /// True while a deferred checkpoint's journal is on and has logged no
    /// write: the cells are the checkpoint's, though it holds a stand-in.
    pub(super) fn unwritten_since_checkpoint(&self) -> bool {
        self.1
            .as_ref()
            .is_some_and(|log| log.slot.is_some() && log.old.is_empty())
    }

    fn deferred(&self) -> bool {
        self.1.as_ref().is_some_and(|log| log.slot.is_some())
    }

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
        // A deferred journal is relative to its checkpoint, not to this
        // storage, so another holder copying the map on write leaves it valid.
        if Arc::strong_count(&self.0) > 1 && !self.deferred() {
            self.1 = (self.len() >= DEFER_FROM).then(|| {
                Box::new(Journal {
                    base: Arc::downgrade(&self.0),
                    old: HashMap::new(),
                    slot: None,
                    original: Weak::new(),
                    pristine: false,
                })
            });
        }
        if let Some(log) = &mut self.1 {
            if log.pristine
                && Arc::strong_count(&self.0) == 1
                && log
                    .original
                    .upgrade()
                    .is_some_and(|o| Arc::ptr_eq(&o, &self.0))
            {
                log.pristine = false;
            }
        }
        if let Some(log) = &mut self.1 {
            if log.old.len() >= 4096 || log.old.len() >= self.0.len() / 8 {
                self.settle();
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
        self.2.begin(&self.0);
        self.2.note(cell);
        if let Some(digest) = &mut self.2.digest {
            if let Some(&old) = self.0.get(&cell) {
                take(digest, cell, old);
            }
            add(digest, cell, slot);
        }
        Arc::make_mut(&mut self.0).insert(cell, slot)
    }

    pub fn remove(&mut self, cell: &Cell) -> Option<u8> {
        self.get(cell)?;
        self.record(*cell);
        self.2.begin(&self.0);
        self.2.note(*cell);
        if let (Some(digest), Some(&old)) = (&mut self.2.digest, self.0.get(cell)) {
            take(digest, *cell, old);
        }
        Arc::make_mut(&mut self.0).remove(cell)
    }
}

/// The document as last opened or saved, to tell unsaved changes. It holds
/// no cells: sharing the live map made the first edit after opening or
/// saving copy it (135 ms for 2M cells on a moto g6). Each object's stamp
/// tells cells not written since, and otherwise their digest and count
/// stand for them, so nothing is compared cell by cell.
pub(super) struct Clean {
    pub(super) snapshot: Snapshot,
    stamps: Vec<Stamp>,
}

/// A map's storage and its change log's place: the same storage at the same
/// place has not been written since (a write in place moves the log on, and
/// a write to a shared map copies it). Log ids are never reused and a clone
/// starts at id 0, which a stamp never holds, so no other map matches it.
struct Stamp {
    storage: Weak<Map>,
    trace: (u64, usize),
    /// The saved cells' digest and count, compared when the stamp no
    /// longer matches: no cell-by-cell compare (535 ms for 2M cells on a
    /// moto g6, every 45 s for the recovery copy).
    digest: Digest,
    len: usize,
}

impl Clean {
    pub(super) fn new(mut snapshot: Snapshot, live: &mut [super::Volume]) -> Self {
        // The stamps stand for the cells: holding the map would make the
        // next edit copy it.
        for old in &mut snapshot.objects {
            old.cells = Cells::default();
        }
        let stamps = live
            .iter_mut()
            .map(|object| {
                // A log of its own, which readers at id 0 read on from.
                let cells = &mut object.cells;
                cells.2.begin(&cells.0);
                Stamp {
                    storage: Arc::downgrade(&cells.0),
                    trace: (cells.2.id, cells.2.cells.len()),
                    digest: cells.digest(),
                    len: cells.len(),
                }
            })
            .collect();
        Self { snapshot, stamps }
    }

    pub(super) fn objects_differ(&self, live: &mut [super::Volume]) -> bool {
        let old = &self.snapshot.objects;
        old.len() != live.len()
            || old
                .iter()
                .zip(live)
                .zip(&self.stamps)
                .any(|((old, live), stamp)| {
                    if !old.same_but_cells(live) {
                        return true;
                    }
                    let cells = &mut live.cells;
                    let unwritten = cells.is_storage(&stamp.storage)
                        && (cells.2.id, cells.2.cells.len()) == stamp.trace;
                    !unwritten && (cells.len() != stamp.len || cells.digest() != stamp.digest)
                })
    }
}

impl Session {
    /// Take the undo checkpoint without holding the large objects' maps:
    /// each gets a stand-in and a journal (the module comment says why).
    pub(super) fn defer_checkpoint(&mut self, snapshot: &mut Snapshot) -> Vec<Deferred> {
        let mut deferred = Vec::new();
        for (index, (old, live)) in snapshot
            .objects
            .iter_mut()
            .zip(&mut self.objects)
            .enumerate()
        {
            if live.cells.len() < DEFER_FROM || !Arc::ptr_eq(&old.cells.0, &live.cells.0) {
                continue;
            }
            let stand_in = Arc::new(Map::new());
            let slot: Slot = Arc::default();
            old.cells = Cells(stand_in.clone(), None, Default::default());
            live.cells.settle();
            live.cells.1 = Some(Box::new(Journal {
                base: Arc::downgrade(&stand_in),
                old: HashMap::new(),
                slot: Some(slot.clone()),
                original: Arc::downgrade(&live.cells.0),
                pristine: true,
            }));
            deferred.push(Deferred {
                index,
                stand_in: Arc::downgrade(&stand_in),
                slot,
            });
        }
        deferred
    }

    /// Put the rebuilt old maps into the checkpoint. With `whole`, rebuild
    /// those still logged on the live cells too, for a checkpoint about to be
    /// restored; without, those stay for [`Step::capture`] to keep as patches.
    pub(super) fn resolve_deferred(
        &mut self,
        snapshot: &mut Snapshot,
        deferred: Vec<Deferred>,
        whole: bool,
    ) {
        for entry in deferred {
            let Some(old) = snapshot.objects.get_mut(entry.index) else {
                continue;
            };
            let Some(stand_in) = entry.stand_in.upgrade() else {
                continue;
            };
            if !Arc::ptr_eq(&stand_in, &old.cells.0) {
                continue;
            }
            drop(stand_in);
            let logged_here = self.objects.get(entry.index).is_some_and(|live| {
                live.cells.deferred()
                    && live.cells.1.as_ref().is_some_and(|log| {
                        log.base
                            .upgrade()
                            .is_some_and(|b| Arc::ptr_eq(&b, &old.cells.0))
                    })
            });
            if !whole && logged_here {
                continue;
            }
            if entry.slot.lock().map(|held| held.is_none()).unwrap_or(true) {
                for live in &mut self.objects {
                    let mine = live.cells.1.as_ref().is_some_and(|log| {
                        log.base
                            .upgrade()
                            .is_some_and(|b| Arc::ptr_eq(&b, &old.cells.0))
                    });
                    if mine {
                        live.cells.settle();
                    }
                }
            }
            let map = entry.slot.lock().ok().and_then(|mut held| held.take());
            // Every journal of a live stand-in settles into its slot when it
            // ends; an empty slot here would be a lost map.
            let map = map.expect("a deferred checkpoint lost its old map");
            old.cells = Cells(map, None, Default::default());
        }
    }
}

pub(super) struct Step {
    pub(super) snapshot: Snapshot,
    patches: Vec<(usize, Changes)>,
}

/// Give the objects of a snapshot voxels that nothing else holds. Linked
/// copies that share theirs go on sharing.
pub(super) fn unshare(objects: &mut [super::Volume]) {
    // Every map is there until its last object is through, so an address
    // names one of them.
    let mut copies: HashMap<*const Map, Cells> = HashMap::new();
    for object in objects {
        let copy = copies
            .entry(Arc::as_ptr(&object.cells.0))
            .or_insert_with(|| (*object.cells).clone().into());
        object.cells = copy.clone();
    }
}

/// The memory that undo may take where addresses have 32 bits, as in a
/// browser: a step may hold a whole map of each object it changed.
pub(super) const UNDO_BYTES: usize = 1 << 30;

impl Session {
    /// Let go of the oldest undo steps while the maps that only undo holds
    /// take more than `bytes`. The last step stays.
    pub(super) fn trim_undo(&mut self, bytes: usize) {
        let maps = |objects: &[super::Volume]| -> Vec<_> {
            let map = |object: &super::Volume| {
                // For every place a cell with its slot and a byte of hash.
                let places = object.cells.0.capacity() / 7 * 8;
                let size = places * (std::mem::size_of::<(Cell, u8)>() + 1);
                (Arc::as_ptr(&object.cells.0), size)
            };
            objects.iter().map(map).collect()
        };
        let mut seen: HashSet<_> = maps(&self.objects)
            .into_iter()
            .map(|(map, _)| map)
            .collect();
        let mut used = 0_usize;
        let last = self.undo.len().saturating_sub(1);
        let too_much = |step: &Step| {
            for (map, size) in maps(&step.snapshot.objects) {
                if seen.insert(map) {
                    used = used.saturating_add(size);
                }
            }
            used > bytes
        };
        let oldest = self.undo.iter().rposition(too_much);
        self.undo.drain(..oldest.map_or(0, |at| (at + 1).min(last)));
    }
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
                if log.old.is_empty() {
                    // Untouched: the step keeps the same storage, no patch.
                    old.cells = current.cells.clone();
                } else {
                    old.cells = Cells::default();
                    patches.push((i, log.old));
                }
            }
        }
        Self { snapshot, patches }
    }

    /// Swap the saved values with the live cells to produce the inverse step.
    pub(super) fn apply(mut self, session: &mut Session) -> Self {
        for (i, changes) in &mut self.patches {
            let mut cells = std::mem::take(&mut session.objects[*i].cells);
            cells.settle();
            cells.2.begin(&cells.0);
            let map = Arc::make_mut(&mut cells.0);
            for (&cell, value) in changes.iter_mut() {
                let old = match *value {
                    Some(slot) => map.insert(cell, slot),
                    None => map.remove(&cell),
                };
                if let Some(digest) = &mut cells.2.digest {
                    if let Some(slot) = old {
                        take(digest, cell, slot);
                    }
                    if let Some(slot) = *value {
                        add(digest, cell, slot);
                    }
                }
                *value = old;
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
    fn a_small_memory_keeps_the_last_undo_steps() {
        let mut s = large();
        // These steps share the document's map.
        for slot in 1..4 {
            s.checkpoint();
            s.palette[slot] = [9; 4];
            s.commit();
        }
        s.trim_undo(0);
        assert_eq!(s.undo.len(), 3);
        // Each of these holds one of its own, and the first the others' too.
        let map = 8192 * 17;
        for slot in 2..6 {
            s.checkpoint();
            s.objects[0].cells.retain(|_, value| {
                *value = slot;
                true
            });
            s.commit();
        }
        s.trim_undo(4 * map);
        assert_eq!(s.undo.len(), 7);
        s.trim_undo(4 * map - 1);
        assert_eq!(s.undo.len(), 3);
        s.trim_undo(2 * map);
        assert_eq!(s.undo.len(), 2);
        s.undo();
        s.undo();
        assert_eq!(s.objects[0].cells[&(0, 0, 0)], 3);
        assert!(!s.can_undo());
        s.redo();
        s.trim_undo(0);
        assert_eq!(s.undo.len(), 1, "the last step stays");
    }

    #[test]
    fn a_copy_for_the_disk_shares_nothing_with_the_document() {
        let mut s = two_large();
        s.instance_object(0, &[(0, 0, 9), (0, 0, 19)], false)
            .unwrap();
        let mut copy = s.snapshot().objects;
        unshare(&mut copy);
        assert!(copy == s.objects);
        let at = |objects: &[super::super::Volume], i: usize| Arc::as_ptr(&objects[i].cells.0);
        for i in 0..4 {
            assert_ne!(at(&copy, i), at(&s.objects, i));
        }
        assert_eq!(at(&copy, 0), at(&copy, 3));
        assert_ne!(at(&copy, 0), at(&copy, 1));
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
    fn an_intermediate_clone_keeps_its_value_and_the_patch_stays_right() {
        let mut s = large();
        let original = s.snapshot();
        s.checkpoint();
        s.objects[0].cells.insert((0, 0, 0), 2);
        let interim = s.snapshot();
        s.objects[0].cells.insert((1, 0, 0), 3);
        s.commit();
        let after = s.snapshot();
        s.undo();
        assert!(s.snapshot() == original);
        s.redo();
        assert!(s.snapshot() == after);
        assert_eq!(interim.objects[0].cells[&(0, 0, 0)], 2);
        assert_eq!(interim.objects[0].cells[&(1, 0, 0)], 1);
    }

    fn two_large() -> Session {
        let mut s = large();
        s.objects.push(s.objects[0].clone());
        s.objects[1].cells = (0..4096).map(|i| ((i % 64, i / 64, 5), 2)).collect();
        s.mark_clean();
        s
    }

    #[test]
    fn a_checkpoint_does_not_make_the_next_write_copy_a_large_map() {
        let mut s = large();
        // The first edit after opening copies once: the clean copy shares it.
        s.checkpoint();
        s.objects[0].cells.insert((0, 0, 0), 2);
        s.commit();
        // A copy of the cells, not a snapshot: one would share the map.
        let before: Map = (*s.objects[0].cells).clone();
        // A copy moves every value; a write in place leaves them where they
        // are. (The Arc itself may move: make_mut detaches weak handles.)
        let at = |s: &Session| &s.objects[0].cells[&(5, 5, 0)] as *const u8;
        for slot in 3..8 {
            let table = at(&s);
            s.checkpoint();
            s.objects[0].cells.insert((0, 0, 0), slot);
            s.commit();
            assert_eq!(at(&s), table, "copied at {slot}");
        }
        for _ in 3..8 {
            s.undo();
        }
        assert!(s.objects[0].cells == before);
    }

    #[test]
    fn a_restored_checkpoint_is_the_document_before_it() {
        let mut s = two_large();
        let original = s.snapshot();
        // A failed edit puts everything back.
        let failed: Result<(), String> = s.transaction(|s| {
            s.objects[0].cells.insert((0, 0, 0), 9);
            s.objects[1].cells.remove(&(0, 0, 5));
            Err("no".into())
        });
        assert!(failed.is_err());
        assert!(s.snapshot() == original);
        // A panic cut short in the middle of a gesture.
        let mark = s.undo_mark();
        s.checkpoint();
        s.objects[1].cells.insert((1, 1, 5), 7);
        s.recover_from_panic(mark);
        assert!(s.snapshot() == original);
        assert!(!s.can_undo());
    }

    #[test]
    fn large_changes_replacements_and_removals_undo_to_the_checkpoint() {
        let mut s = two_large();
        let original = s.snapshot();
        // More changes than a journal keeps.
        s.checkpoint();
        for i in 0..1000 {
            s.objects[0].cells.insert((i % 64, i / 64, 3), 4);
        }
        s.commit();
        let big = s.snapshot();
        // The cells replaced outright, and an object removed, mid-step.
        s.checkpoint();
        s.objects[1].cells.insert((0, 0, 5), 8);
        s.objects[1].cells = (0..2000).map(|i| ((i % 50, i / 50, 9), 3)).collect();
        s.objects[0].cells.insert((0, 0, 0), 6);
        s.commit();
        let replaced = s.snapshot();
        // Removing an object is a step of its own.
        s.checkpoint();
        s.objects[1].cells.insert((1, 0, 9), 5);
        s.remove_object(0).unwrap();
        let last = s.snapshot();
        s.undo();
        assert!(s.snapshot() != last && s.objects.len() == 2);
        s.undo();
        assert!(s.snapshot() == replaced);
        s.undo();
        assert!(s.snapshot() == big);
        s.undo();
        assert!(s.snapshot() == original);
        for _ in 0..4 {
            s.redo();
        }
        assert!(s.snapshot() == last);
    }

    #[test]
    fn unsaved_changes_of_a_large_object_without_sharing_its_map() {
        let mut s = large();
        // Opening and saving leave the live map unshared: the first edit
        // writes in place.
        let at = |s: &Session| &s.objects[0].cells[&(5, 5, 0)] as *const u8;
        let table = at(&s);
        assert!(!s.has_unsaved_changes());
        s.checkpoint();
        s.objects[0].cells.insert((0, 0, 0), 2);
        s.commit();
        assert_eq!(at(&s), table);
        assert!(s.has_unsaved_changes());
        // Back to the saved value is no change, by undo or by hand.
        s.undo();
        assert!(!s.has_unsaved_changes());
        s.redo();
        s.checkpoint();
        s.objects[0].cells.insert((0, 0, 0), 1);
        s.commit();
        assert!(!s.has_unsaved_changes());
        // Equal cells from elsewhere, and a write through the map.
        let copy: Map = (*s.objects[0].cells).clone();
        s.objects[0].cells = copy.into();
        assert!(!s.has_unsaved_changes());
        s.objects[0].cells.retain(|cell, _| cell.0 != 3);
        assert!(s.has_unsaved_changes());
        // Saving marks the edited map clean without copying it for the next edit.
        s.mark_clean();
        assert!(!s.has_unsaved_changes());
        let table = at(&s);
        s.checkpoint();
        s.objects[0].cells.insert((0, 0, 0), 7);
        s.commit();
        assert_eq!(at(&s), table);
        assert!(s.has_unsaved_changes());
        // Something other than the cells still counts.
        s.undo();
        assert!(!s.has_unsaved_changes());
        s.objects[0].name.push('!');
        assert!(s.has_unsaved_changes());
    }

    #[test]
    fn the_reach_holds_every_cell_through_edits_and_undo() {
        let mut s = large();
        let held = |cells: &Cells| {
            let (min, max) = cells.reach().unwrap();
            let within = |at: i32, min: i32, max: i32| (min..=max).contains(&at);
            cells.keys().all(|cell| {
                within(cell.0, min.0, max.0)
                    && within(cell.1, min.1, max.1)
                    && within(cell.2, min.2, max.2)
            })
        };
        assert_eq!(s.objects[0].cells.reach(), Some(((0, 0, 0), (63, 63, 0))));
        let mut seed = 11u64;
        for step in 0..200 {
            seed = mix(seed);
            let at = |place: u64| (seed / place % 400) as i32 - 200;
            let cell = (at(1), at(400), at(160_000));
            s.checkpoint();
            s.objects[0].cells.insert(cell, 2);
            s.commit();
            if step % 10 == 9 {
                s.undo();
                s.undo();
                s.redo();
            }
            assert!(held(&s.objects[0].cells), "step {step}");
        }
        s.objects[0].cells.extend([((900, 0, 0), 1)]);
        assert!(held(&s.objects[0].cells), "a write through the map");
        s.objects[0].cells.clear();
        assert_eq!(s.objects[0].cells.reach(), None);
        s.objects[0].cells.insert((-7, 8, 9), 1);
        assert_eq!(s.objects[0].cells.reach(), Some(((-7, 8, 9), (-7, 8, 9))));
    }

    #[test]
    fn the_running_digest_matches_one_computed_afresh() {
        let mut s = large();
        let fresh = |cells: &Cells| {
            let mut digest = (0, 0);
            for (&cell, &slot) in cells.iter() {
                add(&mut digest, cell, slot);
            }
            digest
        };
        s.objects[0].cells.digest();
        let mut seed = 7u64;
        for step in 0..300 {
            seed = mix(seed);
            let cell = (
                (seed % 70) as i32,
                (seed / 70 % 70) as i32,
                (seed / 4900 % 2) as i32,
            );
            s.checkpoint();
            if seed.is_multiple_of(3) {
                s.objects[0].cells.remove(&cell);
            } else {
                s.objects[0].cells.insert(cell, 1 + (seed % 5) as u8);
            }
            s.commit();
            if step % 40 == 39 {
                s.undo();
                s.undo();
                s.redo();
            }
            let cells = &s.objects[0].cells;
            if let Some(digest) = cells.2.digest {
                assert_eq!(digest, fresh(cells), "step {step}");
            }
        }
        assert!(s.objects[0].cells.2.digest.is_some());
        // A write through the map forgets it until asked again.
        s.objects[0].cells.retain(|cell, _| cell.0 != 3);
        assert!(s.objects[0].cells.2.digest.is_none());
        let cells = &mut s.objects[0].cells;
        assert_eq!(cells.digest(), fresh(cells));
    }
}
