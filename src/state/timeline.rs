//! The clip timeline (`docs/animation.md`): a playhead over the selected
//! clip that poses the preview as the clip has it at that time, Play and
//! Loop, and MCP `pose_at_clip`.
//!
//! Moving the playhead or playing changes the preview pose without an undo
//! step, as orbiting does: only Key pose and the other clip edits are
//! undoable. `pose_at_clip` is one undo step, as `set_pose` is. Looping
//! wraps the time into `0..length`, so the frame after the last key is the
//! clip's start again, not a hold.

use super::*;

/// Play and Loop of the timeline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playback {
    pub playing: bool,
    /// Wrap at the clip's end instead of stopping there.
    pub looping: bool,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            playing: false,
            looping: true,
        }
    }
}

/// The time a playhead at `time` shows in a clip `length` seconds long:
/// wrapped into `0..length` when looping, else held between 0 and the end.
pub fn wrapped_time(time: f32, length: f32, looping: bool) -> f32 {
    if !time.is_finite() || length <= 0.0 {
        return 0.0;
    }
    if looping {
        time.rem_euclid(length)
    } else {
        time.clamp(0.0, length)
    }
}

impl Session {
    /// The selected clip, if any.
    pub fn timeline_clip(&self) -> Option<&Clip> {
        self.selected_clip.and_then(|index| self.clips.get(index))
    }

    /// The selected clip's length in seconds, 0 without one.
    pub fn timeline_length(&self) -> f32 {
        self.timeline_clip()
            .map(crate::sprites::clip_length)
            .unwrap_or(0.0)
    }

    /// The pose clip `clip` has at `time`, checked as a preview pose.
    fn clip_pose_at(&self, clip: &Clip, time: f32) -> Result<crate::rig::Pose, String> {
        self.checked_pose(crate::sprites::clip_pose(&self.skeleton, clip, time))
    }

    /// Move the playhead to `time` and pose the preview from the selected
    /// clip there, with no undo step. Without a clip only the time moves.
    pub fn show_clip_time(&mut self, time: f32) {
        let length = self.timeline_length();
        self.clip_time = if time.is_finite() { time.max(0.0) } else { 0.0 };
        let Some(clip) = self.timeline_clip().cloned() else {
            return;
        };
        let shown = wrapped_time(self.clip_time, length, false);
        match self.clip_pose_at(&clip, shown) {
            Ok(pose) if pose != self.pose => {
                self.pose = pose;
                self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
            }
            Ok(_) => {}
            Err(error) => self.status = error,
        }
    }

    /// Start or stop playing the selected clip. Playing from the end of a
    /// clip that does not loop starts it over.
    pub fn toggle_playback(&mut self) {
        if self.playback.playing {
            self.playback.playing = false;
            return;
        }
        if self.timeline_clip().is_none() {
            self.status = tr!("Select a clip to play.").into();
            return;
        }
        let length = self.timeline_length();
        if !self.playback.looping && self.clip_time >= length {
            self.show_clip_time(0.0);
        }
        self.playback.playing = true;
    }

    /// Advance a playing clip by `dt` seconds and pose the preview there.
    /// True while it still plays.
    pub fn advance_playback(&mut self, dt: f32) -> bool {
        if !self.playback.playing {
            return false;
        }
        if self.timeline_clip().is_none() {
            self.playback.playing = false;
            return false;
        }
        let length = self.timeline_length();
        let next = self.clip_time + dt.max(0.0);
        if !self.playback.looping && next >= length {
            self.show_clip_time(length);
            self.playback.playing = false;
            return false;
        }
        self.show_clip_time(wrapped_time(next, length, self.playback.looping));
        true
    }

    /// MCP `pose_at_clip`: select clip `name`, move the playhead to `time`
    /// (wrapped into the clip when `looping`, else held at its ends), and
    /// pose the preview from it as one undo step. Returns the time shown
    /// and the clip's length.
    pub fn pose_at_clip(
        &mut self,
        name: &str,
        time: f32,
        looping: bool,
    ) -> Result<(f32, f32), String> {
        if !time.is_finite() {
            return Err("time must be finite".into());
        }
        let index = self
            .clips
            .iter()
            .position(|clip| clip.name == name)
            .ok_or_else(|| format!("unknown clip `{name}`"))?;
        let clip = self.clips[index].clone();
        let length = crate::sprites::clip_length(&clip);
        let shown = wrapped_time(time, length, looping);
        let pose = self.clip_pose_at(&clip, shown)?;
        self.selected_clip = Some(index);
        self.playback.playing = false;
        self.clip_time = shown;
        self.set_pose(pose)?;
        Ok((shown, length))
    }
}

#[cfg(test)]
#[path = "../../tests/timeline.rs"]
mod tests;
