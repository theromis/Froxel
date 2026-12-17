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

/// Two key times this close are the same key.
pub const SAME_TIME: f32 = 1.0e-4;

impl Session {
    /// The tracks of clip `name` that `bone` names (every track when
    /// `None`), by index, and the clip's index.
    fn key_tracks(&self, name: &str, bone: Option<&str>) -> Result<(usize, Vec<usize>), String> {
        let clip = self
            .clips
            .iter()
            .position(|clip| clip.name == name)
            .ok_or_else(|| format!("unknown clip `{name}`"))?;
        if let Some(bone) = bone {
            if self.skeleton.index_of(bone).is_none() {
                return Err(format!("unknown bone `{bone}`"));
            }
        }
        let tracks = self.clips[clip]
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| bone.is_none_or(|bone| track.bone == bone))
            .map(|(index, _)| index)
            .collect();
        Ok((clip, tracks))
    }

    /// MCP `move_clip_key`: move the keys of clip `name` at `time` (of one
    /// bone, or of every bone) to `to`, as one undo step. Refused where
    /// another key of the same bone already sits at `to`. Returns how many
    /// keys moved.
    pub fn move_clip_key(
        &mut self,
        name: &str,
        time: f32,
        to: f32,
        bone: Option<&str>,
    ) -> Result<usize, String> {
        if !to.is_finite() || to < 0.0 {
            return Err("to must be finite and at least 0".into());
        }
        let (clip, tracks) = self.key_tracks(name, bone)?;
        let mut moved = 0;
        for &track in &tracks {
            let keys = &self.clips[clip].tracks[track].keys;
            if !keys.iter().any(|key| (key.time - time).abs() < SAME_TIME) {
                continue;
            }
            if (to - time).abs() >= SAME_TIME
                && keys.iter().any(|key| (key.time - to).abs() < SAME_TIME)
            {
                return Err(format!(
                    "bone `{}` already has a key at {to} s",
                    self.clips[clip].tracks[track].bone
                ));
            }
            moved += 1;
        }
        if moved == 0 {
            return Err(format!("clip `{name}` has no key at {time} s"));
        }
        if (to - time).abs() < SAME_TIME {
            return Ok(moved);
        }
        self.checkpoint();
        for track in tracks {
            let keys = &mut self.clips[clip].tracks[track].keys;
            for key in keys.iter_mut() {
                if (key.time - time).abs() < SAME_TIME {
                    key.time = to;
                }
            }
            keys.sort_by(|a, b| a.time.total_cmp(&b.time));
        }
        self.commit();
        self.reshow_clip_time();
        Ok(moved)
    }

    /// MCP `remove_clip_key`: remove the keys of clip `name` at `time` (of
    /// one bone, or of every bone) as one undo step. A bone left with no key
    /// leaves the clip. Returns how many keys went.
    pub fn remove_clip_key(
        &mut self,
        name: &str,
        time: f32,
        bone: Option<&str>,
    ) -> Result<usize, String> {
        let (clip, tracks) = self.key_tracks(name, bone)?;
        let count: usize = tracks
            .iter()
            .map(|&track| {
                self.clips[clip].tracks[track]
                    .keys
                    .iter()
                    .filter(|key| (key.time - time).abs() < SAME_TIME)
                    .count()
            })
            .sum();
        if count == 0 {
            return Err(format!("clip `{name}` has no key at {time} s"));
        }
        self.checkpoint();
        for &track in &tracks {
            self.clips[clip].tracks[track]
                .keys
                .retain(|key| (key.time - time).abs() >= SAME_TIME);
        }
        self.clips[clip]
            .tracks
            .retain(|track| !track.keys.is_empty());
        self.commit();
        if self
            .selected_key
            .is_some_and(|key| (key - time).abs() < SAME_TIME)
        {
            self.selected_key = None;
        }
        self.reshow_clip_time();
        Ok(count)
    }

    /// MCP `set_clip_interpolation`: how the tracks of clip `name` (every
    /// bone's, or `bone`'s) move between keys, as one undo step. Returns how
    /// many tracks changed.
    pub fn set_clip_interpolation(
        &mut self,
        name: &str,
        interpolation: crate::rig::Interpolation,
        bone: Option<&str>,
    ) -> Result<usize, String> {
        let (clip, tracks) = self.key_tracks(name, bone)?;
        if tracks.is_empty() {
            return Err(match bone {
                Some(bone) => format!("clip `{name}` has no keys for bone `{bone}`"),
                None => format!("clip `{name}` has no keys"),
            });
        }
        let changed: Vec<usize> = tracks
            .into_iter()
            .filter(|&track| self.clips[clip].tracks[track].interpolation != interpolation)
            .collect();
        if changed.is_empty() {
            return Ok(0);
        }
        self.checkpoint();
        for &track in &changed {
            self.clips[clip].tracks[track].interpolation = interpolation;
        }
        self.commit();
        self.reshow_clip_time();
        Ok(changed.len())
    }

    /// Pose the preview again at the playhead after the selected clip's
    /// keys changed, when the playhead is on it.
    fn reshow_clip_time(&mut self) {
        if self.timeline_clip().is_some() {
            self.show_clip_time(self.clip_time);
        }
    }

    /// The timeline's Delete key: remove the selected key time from every
    /// bone of the selected clip.
    pub fn remove_selected_key(&mut self) -> Result<usize, String> {
        let name = self
            .timeline_clip()
            .map(|clip| clip.name.clone())
            .ok_or("no clip selected")?;
        let time = self.selected_key.ok_or("select a key on the timeline")?;
        self.remove_clip_key(&name, time, None)
    }
}

#[cfg(test)]
#[path = "../../tests/timeline.rs"]
mod tests;
