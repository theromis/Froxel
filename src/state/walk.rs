//! The walk cycle generator (MCP `walk_cycle`, the Clips section's Walk
//! cycle): a looping clip that walks a two-legged rig in place. Each foot
//! follows a step path, sliding back along the ground for half the cycle and
//! swinging forward over an arc for the other half, the two feet half a
//! cycle apart; the hips drop so the leg reaches the ends of a stride and
//! bob, lowest when both feet are down. Every key is an IK solve
//! (`state/ik.rs`) with the feet kept flat, and the defaults are fractions of the leg's length, so
//! one call walks a small and a large character alike.

use glam::Vec3;

use super::Session;
use crate::rig::{BonePose, ClipKey, Interpolation, Pose};

/// What `walk_cycle` makes. Lengths are cells; `None` takes the default
/// from the leg length.
#[derive(Clone, Debug, PartialEq)]
pub struct WalkSpec {
    pub name: String,
    pub feet: [String; 2],
    /// The bone that drops and bobs; by default the nearest bone above both
    /// legs.
    pub hips: Option<String>,
    pub chain: usize,
    pub forward: Vec3,
    pub stride: Option<f32>,
    pub lift: Option<f32>,
    pub bob: Option<f32>,
    pub duration: f32,
    pub keys: usize,
}

impl WalkSpec {
    pub fn new(name: &str, left: &str, right: &str) -> Self {
        Self {
            name: name.into(),
            feet: [left.into(), right.into()],
            hips: None,
            chain: 2,
            forward: Vec3::NEG_Y,
            stride: None,
            lift: None,
            bob: None,
            duration: 1.0,
            keys: 8,
        }
    }
}

/// What the generator chose and how closely the feet hit their path.
#[derive(Clone, Debug, PartialEq)]
pub struct WalkReport {
    pub leg: f32,
    pub stride: f32,
    pub lift: f32,
    pub drop: f32,
    pub bob: f32,
    pub hips: Option<String>,
    pub bones: usize,
    /// The farthest a foot landed from its path at a key, in cells.
    pub error: f32,
}

/// Fractions of the leg length the defaults are.
const STRIDE: f32 = 0.6;
const LIFT: f32 = 0.15;
const BOB: f32 = 0.03;
/// How straight the leg gets at the ends of a stride.
const STRETCH: f32 = 0.97;

/// Where a foot is `phase` (0..1) into its step, along forward and up from
/// its bind place: sliding back on the ground for the first half, swinging
/// forward over an arc of height `lift` for the second.
pub fn step_path(phase: f32, stride: f32, lift: f32) -> (f32, f32) {
    let phase = phase.rem_euclid(1.0);
    if phase < 0.5 {
        (stride * (0.5 - 2.0 * phase), 0.0)
    } else {
        let swing = (phase - 0.5) * 2.0;
        (
            stride * (swing - 0.5),
            lift * (std::f32::consts::PI * swing).sin(),
        )
    }
}

/// How far below its bind place the hips are `phase` into the cycle:
/// `drop`, and `bob` more when both feet are down (0 and 0.5).
pub fn hip_drop(phase: f32, drop: f32, bob: f32) -> f32 {
    drop + bob * 0.5 * (1.0 + (4.0 * std::f32::consts::PI * phase).cos())
}

/// The Clips section's Walk cycle: the feet, the cycle's seconds, and its
/// keys; the rest takes the defaults. Not part of undo.
#[derive(Clone, Debug, PartialEq)]
pub struct WalkPanel {
    /// The section's Walk cycle toggle shows the rest.
    pub open: bool,
    pub left: String,
    pub right: String,
    pub duration: f32,
    pub keys: u8,
}

impl Default for WalkPanel {
    fn default() -> Self {
        Self {
            open: false,
            left: String::new(),
            right: String::new(),
            duration: 1.0,
            keys: 8,
        }
    }
}

/// A guess at a rig's feet: the two lowest bones with no children and at
/// least two parents, the left the one further +X (a model facing -Y has its
/// left on +X).
pub fn guess_feet(skeleton: &crate::rig::Skeleton) -> Option<(String, String)> {
    let joints = crate::rig::posed_joints(skeleton, &Pose::new()).ok()?;
    let depth = |mut at: usize| {
        let mut depth = 0;
        while let Some(parent) = skeleton.parent_index(at) {
            depth += 1;
            at = parent;
        }
        depth
    };
    let mut leaves: Vec<usize> = (0..skeleton.bones.len())
        .filter(|&index| {
            depth(index) >= 2
                && !(0..skeleton.bones.len())
                    .any(|other| skeleton.parent_index(other) == Some(index))
        })
        .collect();
    leaves.sort_by(|a, b| joints[*a].0.z.total_cmp(&joints[*b].0.z));
    let (&a, &b) = (leaves.first()?, leaves.get(1)?);
    let (left, right) = if joints[a].0.x >= joints[b].0.x {
        (a, b)
    } else {
        (b, a)
    };
    Some((
        skeleton.bones[left].name.clone(),
        skeleton.bones[right].name.clone(),
    ))
}

impl Session {
    /// MCP `walk_cycle`: write clip `spec.name` (made if missing, its tracks
    /// for the legs and hips replaced) as a looping walk in place. One undo
    /// step.
    pub fn walk_cycle(&mut self, spec: &WalkSpec) -> Result<WalkReport, String> {
        if spec.feet[0] == spec.feet[1] {
            return Err("the two feet must be different bones".into());
        }
        if !(2..=64).contains(&spec.keys) || !spec.keys.is_multiple_of(2) {
            return Err("keys must be an even number from 2 to 64".into());
        }
        if !spec.duration.is_finite() || spec.duration <= 0.0 {
            return Err("duration must be more than 0".into());
        }
        let up = Vec3::Z;
        let forward = (spec.forward - up * spec.forward.dot(up)).normalize_or_zero();
        if forward == Vec3::ZERO {
            return Err("forward must not point straight up or down".into());
        }
        let skeleton = &self.skeleton;
        let chains = [
            super::ik::chain_of(skeleton, &spec.feet[0], spec.chain)?,
            super::ik::chain_of(skeleton, &spec.feet[1], spec.chain)?,
        ];
        let bind = crate::rig::posed_joints(skeleton, &Pose::new())?;
        let feet = [
            skeleton.index_of(&spec.feet[0]).expect("checked"),
            skeleton.index_of(&spec.feet[1]).expect("checked"),
        ];
        // Leg length: the bind lengths of the chain, and the hip's height
        // over the foot.
        let length = |foot: usize, chain: &[usize]| {
            let mut total = 0.0;
            let mut below = foot;
            for &joint in chain {
                total += (bind[below].0 - bind[joint].0).length();
                below = joint;
            }
            total
        };
        let leg = length(feet[0], &chains[0]).min(length(feet[1], &chains[1]));
        if leg < 1.0e-3 {
            return Err("the legs have no length".into());
        }
        let height = |side: usize| {
            let root = *chains[side].last().expect("chain");
            (bind[root].0 - bind[feet[side]].0).dot(up)
        };
        let reach = height(0).max(height(1));
        if reach <= 0.0 {
            return Err("the feet must be below the hips".into());
        }
        let stride = spec.stride.unwrap_or(STRIDE * leg);
        let lift = spec.lift.unwrap_or(LIFT * leg);
        let bob = spec.bob.unwrap_or(BOB * leg);
        for (value, what) in [(stride, "stride"), (lift, "lift"), (bob, "bob")] {
            if !value.is_finite() || value < 0.0 {
                return Err(format!("{what} must be 0 or more"));
            }
        }
        let longest = STRETCH * leg;
        if stride * 0.5 >= longest {
            return Err(format!(
                "stride {stride:.2} is longer than the legs reach ({:.2} cells)",
                2.0 * longest
            ));
        }
        // Drop the hips until a straightened leg reaches both ends of a stride.
        let drop = (reach - (longest * longest - stride * stride * 0.25).sqrt()).max(0.0);
        let hips = match &spec.hips {
            Some(name) => Some(
                skeleton
                    .index_of(name)
                    .ok_or_else(|| format!("unknown bone `{name}`"))?,
            ),
            None => common_parent(skeleton, &chains[0], &chains[1]),
        };
        if let Some(hips) = hips {
            if chains.iter().flatten().any(|&joint| joint == hips) {
                return Err("hips must be above the legs, not one of their bones".into());
            }
        }
        let places = crate::rig::bind_offsets(skeleton)?;
        let mut tracks: Vec<(usize, Vec<ClipKey>)> = Vec::new();
        let mut error: f32 = 0.0;
        for step in 0..=spec.keys {
            let phase = step as f32 / spec.keys as f32;
            let time = phase * spec.duration;
            let mut pose = Pose::new();
            let lowered = hip_drop(phase, drop, bob);
            if let Some(hips) = hips {
                // The hips' offset is in their parent's frame; a root's is
                // world axes. Down is the world's.
                let frame = crate::rig::posed_joints(skeleton, &Pose::new())?;
                let parent_turn = skeleton
                    .parent_index(hips)
                    .map(|parent| frame[parent].1)
                    .unwrap_or(glam::Quat::IDENTITY);
                pose.insert(
                    skeleton.bones[hips].name.clone(),
                    BonePose {
                        offset: (parent_turn.inverse() * (-up * lowered)).to_array(),
                        ..BonePose::IDENTITY
                    },
                );
            }
            for side in 0..2 {
                let (along, rise) = step_path(phase + side as f32 * 0.5, stride, lift);
                let target = bind[feet[side]].0 + forward * along + up * rise;
                let knee = bind[chains[side][0]].0;
                let pole = knee + forward * leg;
                let reach = super::ik::solve(
                    skeleton,
                    &pose,
                    &spec.feet[side],
                    spec.chain,
                    target,
                    Some(pole),
                )?;
                error = error.max(reach.distance);
                pose = reach.pose;
                // The foot stays flat, not tipped with the shin.
                super::ik::level(skeleton, &mut pose, feet[side])?;
            }
            let mut keyed: Vec<usize> = chains.iter().flatten().copied().collect();
            keyed.extend(feet);
            keyed.extend(hips);
            for joint in keyed {
                let bone = &skeleton.bones[joint];
                let extra = pose.get(&bone.name).copied().unwrap_or(BonePose::IDENTITY);
                let turn = glam::Quat::from_array(bone.rotation)
                    * glam::Quat::from_array(bone.rest)
                    * glam::Quat::from_array(extra.rotation);
                let moved = Some(joint) == hips;
                let key = ClipKey {
                    time,
                    rotation: (!moved).then(|| turn.normalize().to_array()),
                    translation: moved
                        .then(|| (places[joint] + Vec3::from_array(extra.offset)).to_array()),
                    scale: [1.0, 1.0, 1.0],
                };
                match tracks.iter_mut().find(|(at, _)| *at == joint) {
                    Some((_, keys)) => keys.push(key),
                    None => tracks.push((joint, vec![key])),
                }
            }
        }
        let names: Vec<(String, Vec<ClipKey>)> = tracks
            .into_iter()
            .map(|(joint, keys)| (skeleton.bones[joint].name.clone(), keys))
            .collect();
        let bones = names.len();
        let hips_name = hips.map(|hips| skeleton.bones[hips].name.clone());
        self.transaction(|doc| {
            if !doc.clips.iter().any(|clip| clip.name == spec.name) {
                doc.add_clip(&spec.name)?;
            }
            for (bone, keys) in names {
                doc.set_clip_keys(&spec.name, &bone, keys)?;
                let clip = doc
                    .clips
                    .iter_mut()
                    .find(|clip| clip.name == spec.name)
                    .expect("made above");
                if let Some(track) = clip.tracks.iter_mut().find(|track| track.bone == bone) {
                    track.interpolation = Interpolation::Smooth;
                }
            }
            Ok(())
        })?;
        self.selected_clip = self.clips.iter().position(|clip| clip.name == spec.name);
        self.reshow_clip_time();
        Ok(WalkReport {
            leg,
            stride,
            lift,
            drop,
            bob,
            hips: hips_name,
            bones,
            error,
        })
    }
}

/// The nearest bone above both chains' roots.
fn common_parent(
    skeleton: &crate::rig::Skeleton,
    left: &[usize],
    right: &[usize],
) -> Option<usize> {
    let above = |chain: &[usize]| {
        let mut out = Vec::new();
        let mut at = *chain.last()?;
        while let Some(parent) = skeleton.parent_index(at) {
            out.push(parent);
            at = parent;
        }
        Some(out)
    };
    let (left, right) = (above(left)?, above(right)?);
    left.into_iter().find(|bone| right.contains(bone))
}

#[cfg(test)]
#[path = "../../tests/walk.rs"]
pub(crate) mod tests;
