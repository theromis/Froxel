//! System pinches as SwiftUI reports them, and the texts the shell shows.
//!
//! A `SpatialEventGesture` names each touch by an id and has no begin
//! phase: the first event of an id begins its pinch, and an id first seen
//! at its end is a whole tap (a begin, then the end). The shell passes every
//! event with its id hashed to a number; this module gives each id a hand
//! number for [`Tabletop::pinch_begin`] and the rest, and forgets it at its
//! end. While the base is not placed, a pinch aims the candidate instead of
//! editing. Two ids down on the placed model are a grab ([`super::grab`]),
//! as any two system pinches are.
//!
//! The status lines and the hand-tracking note are window text: they go
//! through the catalogs (`tr!`), in the language the shell set with
//! `froxel_tt_set_language`.

use std::collections::HashMap;

use glam::Vec3;

use super::hands::{self, Status};
use super::{Outcome, Stage, Tabletop};

/// A spatial event's phase, as `froxel_tt_pinch` numbers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Begin,
    Move,
    End,
    Cancel,
}

impl Phase {
    pub fn from_code(code: u32) -> Option<Phase> {
        Some(match code {
            super::ffi::PINCH_BEGIN => Phase::Begin,
            super::ffi::PINCH_MOVE => Phase::Move,
            super::ffi::PINCH_END => Phase::End,
            super::ffi::PINCH_CANCEL => Phase::Cancel,
            _ => return None,
        })
    }
}

/// The hand number of each event id that is pinching.
#[derive(Debug)]
pub struct Spatial {
    hands: HashMap<u64, u32>,
    next: u32,
}

impl Default for Spatial {
    fn default() -> Self {
        Spatial {
            hands: HashMap::new(),
            next: 1,
        }
    }
}

impl Tabletop {
    /// One spatial event: `id` names the touch, the ray is in room metres.
    /// Returns what the pinch did; a pinch that only aims the candidate, or
    /// an id cancelled before it began, is [`Outcome::Ignored`].
    pub fn spatial_pinch(
        &mut self,
        id: u64,
        phase: Phase,
        time: f64,
        origin: Vec3,
        dir: Vec3,
    ) -> Outcome {
        let (hand, phase) = match self.spatial.hands.get(&id) {
            Some(&hand) => (hand, phase),
            None => {
                if phase == Phase::Cancel {
                    return Outcome::Ignored;
                }
                let hand = self.spatial.next;
                // Never the hand skeletons' own ids (`hands::LEFT_ID`, `RIGHT_ID`).
                self.spatial.next = match hand.wrapping_add(1) {
                    next if next >= hands::LEFT_ID.min(hands::RIGHT_ID) => 1,
                    next => next,
                };
                self.spatial.hands.insert(id, hand);
                if phase == Phase::End {
                    // A tap seen only at its end: its begin first.
                    self.spatial_step(hand, Phase::Begin, time, origin, dir);
                    (hand, Phase::End)
                } else {
                    (hand, Phase::Begin)
                }
            }
        };
        if matches!(phase, Phase::End | Phase::Cancel) {
            self.spatial.hands.remove(&id);
        }
        self.spatial_step(hand, phase, time, origin, dir)
    }

    fn spatial_step(
        &mut self,
        hand: u32,
        phase: Phase,
        time: f64,
        origin: Vec3,
        dir: Vec3,
    ) -> Outcome {
        if matches!(self.stage(), Stage::Unplaced | Stage::Candidate) {
            // Placing: a pinch on a table or on the base moves the candidate.
            if matches!(phase, Phase::Begin | Phase::Move) {
                self.aim_candidate(origin, dir);
            }
            return Outcome::Ignored;
        }
        match phase {
            Phase::Begin => self.pinch_begin(hand, time, origin, dir, 0.0),
            Phase::Move => self.pinch_move(hand, time, origin, dir),
            Phase::End => self.pinch_end(hand, time, origin, dir),
            Phase::Cancel => self.pinch_cancel(hand),
        }
    }

    /// Ids still pinching (for tests and the trace).
    pub fn spatial_pinches(&self) -> usize {
        self.spatial.hands.len()
    }

    /// The status line a pinch's outcome shows, from a system pinch or a
    /// hand, if any.
    pub fn outcome_text(&self, outcome: Outcome) -> Option<&'static str> {
        match outcome {
            Outcome::Grabbed => Some(tr!("Move, turn or scale with both hands.")),
            Outcome::Outside => Some(tr!("Outside the build area.")),
            Outcome::Blocked if self.stage() == Stage::Lost => {
                Some(tr!("Hold still, finding your table."))
            }
            Outcome::SecondHand => Some(tr!("Two hands: the stroke was cancelled.")),
            _ => None,
        }
    }
}

/// What the hands toggle says under it.
pub fn hands_note(status: Status) -> &'static str {
    match status {
        Status::Off => tr!(
            "Pinch with your eyes and fingers, or turn on hands to touch the cells you build."
        ),
        Status::Requesting => tr!("Waiting for permission to follow your hands."),
        Status::Running => tr!(
            "Point with an index fingertip; pinch thumb and index to build. Pinches you look at are not used."
        ),
        Status::Denied => tr!(
            "Hand tracking is off for Froxel (Settings, Privacy & Security). Pinch with your eyes and fingers instead."
        ),
        Status::Unsupported => {
            tr!("Hand tracking is not available here. Pinch with your eyes and fingers instead.")
        }
        Status::Stopped => tr!("Hand tracking paused. It resumes in the table space."),
    }
}

/// The status line after a save (`opened` false) or an open of `name`.
pub fn file_text(opened: bool, name: &str) -> String {
    if opened {
        trf!("Opened {0}.", name)
    } else {
        trf!("Saved {0}.", name)
    }
}

#[cfg(test)]
#[path = "../../tests/tabletop_spatial.rs"]
mod tests;
