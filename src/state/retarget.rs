//! Reusable motions and retargeting (MCP `retarget_clip`, the Clips
//! section's Import clips): a clip made on one rig, from this document or
//! another `.vox`, keyed onto this rig. Bones pair by name or by a map.
//! A turn carries over as the turn on top of each bone's bind rotation and
//! rest, so a knee bends the same on both. A translation key carries over
//! as the joint's move from its bind place, turned from the source parent's
//! frame into the target's and scaled by how much bigger the target rig is,
//! so a hip drop fits a taller or shorter character.

use std::collections::HashMap;
use std::path::Path;

use glam::{Quat, Vec3};

use super::Session;
use crate::paths::shown;
use crate::rig::{BoneTrack, Clip, ClipKey, Skeleton};

/// What a retarget did.
#[derive(Clone, Debug, PartialEq)]
pub struct Retargeted {
    pub clip: Clip,
    /// Source bones with keys and no bone to go to.
    pub skipped: Vec<String>,
    pub scale: f32,
}

/// Target bone for each source bone: the map's entry, else the same name.
fn target_of<'a>(map: &'a HashMap<String, String>, bone: &'a str) -> &'a str {
    map.get(bone).map_or(bone, String::as_str)
}

/// How big each rig is where the clip moves it: the height the paired
/// joints span (a character's hips over its feet), or for a rig the paired
/// joints span no height of, the summed lengths from each to its nearest
/// paired parent (a tail along the ground).
fn sizes(source: &Skeleton, target: &Skeleton, pairs: &[(usize, usize)]) -> (f32, f32) {
    let joints = |skeleton: &Skeleton| {
        crate::rig::posed_joints(skeleton, &crate::rig::Pose::new())
            .map(|joints| {
                joints
                    .into_iter()
                    .map(|(point, _)| point)
                    .collect::<Vec<Vec3>>()
            })
            .unwrap_or_default()
    };
    let (from, to) = (joints(source), joints(target));
    if from.is_empty() || to.is_empty() {
        return (0.0, 0.0);
    }
    let span = |points: &[Vec3], pick: &dyn Fn(&(usize, usize)) -> usize| {
        let heights: Vec<f32> = pairs.iter().map(|pair| points[pick(pair)].z).collect();
        let top = heights.iter().copied().fold(f32::MIN, f32::max);
        let bottom = heights.iter().copied().fold(f32::MAX, f32::min);
        top - bottom
    };
    let tall = (span(&from, &|pair| pair.0), span(&to, &|pair| pair.1));
    if tall.0 > 1.0e-3 && tall.1 > 1.0e-3 {
        return tall;
    }
    let mut sums = (0.0, 0.0);
    for &(s, t) in pairs {
        let mut up = source.parent_index(s);
        while let Some(parent) = up {
            if let Some(&(_, tp)) = pairs.iter().find(|(sp, _)| *sp == parent) {
                sums.0 += (from[s] - from[parent]).length();
                sums.1 += (to[t] - to[tp]).length();
                break;
            }
            up = source.parent_index(parent);
        }
    }
    sums
}

/// `clip` of `source` keyed onto `target`, renamed `name`. `scale` (by
/// default the size ratio of the paired bones) grows translation moves.
pub fn retarget(
    source: &Skeleton,
    clip: &Clip,
    target: &Skeleton,
    map: &HashMap<String, String>,
    name: &str,
    scale: Option<f32>,
) -> Result<Retargeted, String> {
    let mut pairs = Vec::new();
    let mut skipped = Vec::new();
    for track in &clip.tracks {
        let Some(s) = source.index_of(&track.bone) else {
            skipped.push(track.bone.clone());
            continue;
        };
        match target.index_of(target_of(map, &track.bone)) {
            Some(t) => pairs.push((s, t)),
            None => skipped.push(track.bone.clone()),
        }
    }
    if pairs.is_empty() {
        return Err(format!(
            "no bone of clip `{}` has a bone to go to on this rig; pair them with bones",
            clip.name
        ));
    }
    let scale = match scale {
        Some(scale) if scale.is_finite() && scale > 0.0 => scale,
        Some(_) => return Err("scale must be more than 0".into()),
        None => match sizes(source, target, &pairs) {
            (from, to) if from > 1.0e-4 && to > 1.0e-4 => to / from,
            _ => 1.0,
        },
    };
    let (from_places, to_places) = (
        crate::rig::bind_offsets(source)?,
        crate::rig::bind_offsets(target)?,
    );
    let (from_turns, to_turns) = (
        crate::rig::bind_rotations(source)?,
        crate::rig::bind_rotations(target)?,
    );
    let parent_turn = |skeleton: &Skeleton, turns: &[Quat], index: usize| {
        skeleton
            .parent_index(index)
            .map_or(Quat::IDENTITY, |parent| turns[parent])
    };
    let mut tracks = Vec::new();
    for track in &clip.tracks {
        let Some(&(s, t)) = source
            .index_of(&track.bone)
            .and_then(|s| pairs.iter().find(|(ps, _)| *ps == s))
        else {
            continue;
        };
        let (from, to) = (&source.bones[s], &target.bones[t]);
        let from_base = Quat::from_array(from.rotation) * Quat::from_array(from.rest);
        let to_base = Quat::from_array(to.rotation) * Quat::from_array(to.rest);
        let (from_parent, to_parent) = (
            parent_turn(source, &from_turns, s),
            parent_turn(target, &to_turns, t),
        );
        let keys = track
            .keys
            .iter()
            .map(|key| ClipKey {
                time: key.time,
                rotation: key.rotation.map(|rotation| {
                    let turn = from_base.inverse() * Quat::from_array(rotation);
                    (to_base * turn).normalize().to_array()
                }),
                translation: key.translation.map(|translation| {
                    let moved = from_parent * (Vec3::from_array(translation) - from_places[s]);
                    (to_places[t] + to_parent.inverse() * moved * scale).to_array()
                }),
                scale: key.scale,
            })
            .collect();
        tracks.push(BoneTrack {
            bone: to.name.clone(),
            keys,
            interpolation: track.interpolation,
        });
    }
    Ok(Retargeted {
        clip: Clip {
            name: name.to_string(),
            tracks,
        },
        skipped,
        scale,
    })
}

/// A rig and its clips read from a `.vox`.
pub fn read_motions(path: &Path) -> Result<(Skeleton, Vec<Clip>), String> {
    let bytes =
        crate::fs::read(path).map_err(|e| tr_fmt!("Could not read {0}: {1}", shown(path), e))?;
    let loaded = super::vox::load_vox(&bytes).map_err(|e| format!("{}: {e}", shown(path)))?;
    Ok((loaded.skeleton, loaded.clips))
}

impl Session {
    /// MCP `retarget_clip`: clip `clip` of the rig in `path` (this document
    /// when `None`) keyed onto this rig as `name`. One undo step.
    pub fn retarget_clip(
        &mut self,
        clip: &str,
        path: Option<&Path>,
        name: Option<&str>,
        map: &HashMap<String, String>,
        scale: Option<f32>,
    ) -> Result<Retargeted, String> {
        let (source, clips) = match path {
            Some(path) => read_motions(path)?,
            None => (self.skeleton.clone(), self.clips.clone()),
        };
        let found = clips
            .iter()
            .find(|found| found.name == clip)
            .ok_or_else(|| {
                let names: Vec<&str> = clips.iter().map(|clip| clip.name.as_str()).collect();
                format!("no clip `{clip}`; the clips are: {}", names.join(", "))
            })?;
        let name = name.unwrap_or(clip).trim();
        if self.clips.iter().any(|existing| existing.name == name) {
            return Err(format!(
                "clip `{name}` already exists; give the copy another name"
            ));
        }
        let made = retarget(&source, found, &self.skeleton, map, name, scale)?;
        self.transaction(|doc| doc.add_clips(std::slice::from_ref(&made.clip)))?;
        Ok(made)
    }

    /// The Clips section's Import clips: every clip of the `.vox` at
    /// `path`, keyed onto this rig by bone name, a clash renamed with a
    /// number. One undo step. Returns the new clips' names.
    pub fn import_clips(&mut self, path: &Path) -> Result<Vec<String>, String> {
        let (source, clips) = read_motions(path)?;
        if clips.is_empty() {
            return Err(format!("{} has no clips", shown(path)));
        }
        let mut made = Vec::new();
        let none = HashMap::new();
        for clip in &clips {
            let mut name = clip.name.clone();
            let mut number = 2;
            while self.clips.iter().any(|existing| existing.name == name)
                || made.iter().any(|done: &Clip| done.name == name)
            {
                name = format!("{} {number}", clip.name);
                number += 1;
            }
            if let Ok(done) = retarget(&source, clip, &self.skeleton, &none, &name, None) {
                made.push(done.clip);
            }
        }
        if made.is_empty() {
            return Err(format!(
                "no clip of {} has a bone with a name this rig has",
                shown(path)
            ));
        }
        self.transaction(|doc| doc.add_clips(&made))?;
        Ok(made.iter().map(|clip| clip.name.clone()).collect())
    }

    /// Import clips… in the Clips section: pick a `.vox` and import its
    /// clips, saying in the status bar what came in.
    pub fn import_clips_dialog(&mut self) {
        super::dialog::pick_open(self, "MagicaVoxel", &["vox"], |session, path| {
            session.status = match session.import_clips(&path) {
                Ok(names) => tr_fmt!("Imported clips: {0}", names.join(", ")),
                Err(err) => err,
            };
        });
    }

    /// Add `clips` through `add_clip` and `set_clip_keys`, so names and keys
    /// are checked as MCP checks them, and select the last. Call it inside a
    /// transaction.
    fn add_clips(&mut self, clips: &[Clip]) -> Result<(), String> {
        for clip in clips {
            self.add_clip(&clip.name)?;
            for track in &clip.tracks {
                self.set_clip_keys(&clip.name, &track.bone, track.keys.clone())?;
            }
            let index = self.clips.len() - 1;
            for (track, from) in self.clips[index].tracks.iter_mut().zip(&clip.tracks) {
                track.interpolation = from.interpolation;
            }
            self.selected_clip = Some(index);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/retarget.rs"]
mod tests;
