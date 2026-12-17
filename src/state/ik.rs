//! Inverse kinematics: turn the bones above a joint so the joint reaches a
//! world point (MCP `solve_ik`, the Pose section's Reach). A chain of two
//! (hip and knee) is solved exactly by the law of cosines; a longer one by
//! cyclic coordinate descent over the preview pose. Then an optional turn of
//! the chain about the line from its first joint to the end, which keeps the
//! end in place and bends the chain toward a pole point (a knee forward, an
//! elbow back). The walk cycle generator (`state/walk.rs`) places feet with
//! it.

use glam::{Quat, Vec3};

use super::Session;
use crate::rig::{BonePose, Pose, Skeleton};

/// How close, in cells, counts as reached.
pub const REACHED: f32 = 1.0e-3;
/// The most chain bones `solve_ik` turns.
pub const MAX_CHAIN: usize = 8;
const ITERATIONS: usize = 64;

/// A solve: the pose, where the end joint landed, and how far from the
/// target it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Reach {
    pub pose: Pose,
    pub end: Vec3,
    pub distance: f32,
}

/// The `chain` bones above `bone`, nearest first.
pub fn chain_of(skeleton: &Skeleton, bone: &str, chain: usize) -> Result<Vec<usize>, String> {
    let end = skeleton
        .index_of(bone)
        .ok_or_else(|| format!("unknown bone `{bone}`"))?;
    if !(1..=MAX_CHAIN).contains(&chain) {
        return Err(format!("chain must be between 1 and {MAX_CHAIN}"));
    }
    let mut bones = Vec::with_capacity(chain);
    let mut at = end;
    for _ in 0..chain {
        at = skeleton.parent_index(at).ok_or_else(|| {
            format!(
                "bone `{bone}` has {} parent(s), fewer than the chain of {chain}",
                bones.len()
            )
        })?;
        bones.push(at);
    }
    Ok(bones)
}

/// The shortest turn from unit `from` to unit `to`. glam's
/// `Quat::from_rotation_arc` returns identity once they are within about a
/// milliradian, which leaves a long chain short of its target.
fn arc(from: Vec3, to: Vec3) -> Quat {
    let w = 1.0 + from.dot(to);
    if w < 1.0e-6 {
        return Quat::from_rotation_arc(from, to);
    }
    let axis = from.cross(to);
    Quat::from_xyzw(axis.x, axis.y, axis.z, w).normalize()
}

/// Turn joint `index` by the world rotation `turn` about its own point:
/// the pose's local extra `E` becomes `E * (R⁻¹ turn R)`, `R` the joint's
/// posed world rotation, so its children follow.
fn turn_joint(skeleton: &Skeleton, pose: &mut Pose, index: usize, world: Quat, turn: Quat) {
    let name = &skeleton.bones[index].name;
    let extra = pose.get(name).copied().unwrap_or(BonePose::IDENTITY);
    let local = world.inverse() * turn * world;
    let rotation = (Quat::from_array(extra.rotation) * local).normalize();
    pose.insert(
        name.clone(),
        BonePose {
            rotation: rotation.to_array(),
            ..extra
        },
    );
}

/// Turn the `chain` bones above `bone`, starting from `pose`, so `bone`'s
/// joint reaches `target`. With a `pole`, the chain then turns about the line
/// from its first joint to the end so its middle joint points at the pole.
/// An unreachable target is reached as nearly as the chain allows; the
/// distance says how near.
pub fn solve(
    skeleton: &Skeleton,
    pose: &Pose,
    bone: &str,
    chain: usize,
    target: Vec3,
    pole: Option<Vec3>,
) -> Result<Reach, String> {
    let bones = chain_of(skeleton, bone, chain)?;
    let end = skeleton.index_of(bone).expect("checked by chain_of");
    if !target.is_finite() || pole.is_some_and(|pole| !pole.is_finite()) {
        return Err("target and pole must be finite".into());
    }
    let mut pose = pose.clone();
    let joints = |pose: &Pose| crate::rig::posed_joints(skeleton, pose);
    if let [middle, root] = bones[..] {
        // Bend the middle joint until the end is as far from the root as the
        // target, then turn the root to aim the end at it.
        let now = joints(&pose)?;
        let (r, m, e) = (now[root].0, now[middle].0, now[end].0);
        let (a, b) = ((m - r).length(), (e - m).length());
        if a > 1.0e-5 && b > 1.0e-5 {
            let reach = (target - r)
                .length()
                .clamp((a - b).abs() + 1.0e-4, a + b - 1.0e-4);
            let want = ((a * a + b * b - reach * reach) / (2.0 * a * b))
                .clamp(-1.0, 1.0)
                .acos();
            let (u, v) = ((r - m) / a, (e - m) / b);
            let have = u.dot(v).clamp(-1.0, 1.0).acos();
            let mut normal = u.cross(v);
            if normal.length() < 1.0e-5 {
                // Straight: bend toward the pole, or any way.
                normal = pole
                    .map(|pole| u.cross(pole - m))
                    .filter(|n| n.length() > 1.0e-5)
                    .unwrap_or_else(|| u.any_orthonormal_vector());
            }
            let turn = Quat::from_axis_angle(normal.normalize(), want - have);
            turn_joint(skeleton, &mut pose, middle, now[middle].1, turn);
            let now = joints(&pose)?;
            let (to_end, to_target) = (now[end].0 - r, target - r);
            if to_end.length() > 1.0e-5 && to_target.length() > 1.0e-5 {
                let aim = arc(to_end.normalize(), to_target.normalize());
                turn_joint(skeleton, &mut pose, root, now[root].1, aim);
            }
        }
    }
    for _ in 0..if bones.len() == 2 { 0 } else { ITERATIONS } {
        for &joint in &bones {
            let now = joints(&pose)?;
            let at = now[joint].0;
            let (to_end, to_target) = (now[end].0 - at, target - at);
            if to_end.length() < 1.0e-5 || to_target.length() < 1.0e-5 {
                continue;
            }
            let turn = arc(to_end.normalize(), to_target.normalize());
            turn_joint(skeleton, &mut pose, joint, now[joint].1, turn);
        }
        if (joints(&pose)?[end].0 - target).length() < REACHED {
            break;
        }
    }
    if let (Some(pole), true) = (pole, bones.len() >= 2) {
        let now = joints(&pose)?;
        let root = *bones.last().expect("chain of two");
        let middle = bones[bones.len() - 2];
        let (start, finish) = (now[root].0, now[end].0);
        let axis = finish - start;
        if axis.length() > 1.0e-5 {
            let axis = axis.normalize();
            let flat = |point: Vec3| {
                let offset = point - start;
                offset - axis * offset.dot(axis)
            };
            let (knee, aim) = (flat(now[middle].0), flat(pole));
            if knee.length() > 1.0e-5 && aim.length() > 1.0e-5 {
                let (knee, aim) = (knee.normalize(), aim.normalize());
                let angle = knee.cross(aim).dot(axis).atan2(knee.dot(aim));
                turn_joint(
                    skeleton,
                    &mut pose,
                    root,
                    now[root].1,
                    Quat::from_axis_angle(axis, angle),
                );
            }
        }
    }
    let landed = joints(&pose)?[end].0;
    Ok(Reach {
        pose,
        end: landed,
        distance: (landed - target).length(),
    })
}

/// The Pose section's Reach: the target and pole the selected bone's joint
/// is solved toward. Not part of undo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReachPanel {
    /// The bone the target was last filled in for; a newly selected bone
    /// starts with its target at its joint.
    pub bone: Option<usize>,
    pub target: [f32; 3],
    pub chain: u8,
    pub use_pole: bool,
    pub pole: [f32; 3],
}

impl Default for ReachPanel {
    fn default() -> Self {
        Self {
            bone: None,
            target: [0.0; 3],
            chain: 2,
            use_pole: false,
            pole: [0.0; 3],
        }
    }
}

/// Turn `bone` in `pose` so it sits at its bind world rotation again, as a
/// foot stays flat on the ground whatever the leg above it does.
pub fn level(skeleton: &Skeleton, pose: &mut Pose, bone: usize) -> Result<(), String> {
    let now = crate::rig::posed_joints(skeleton, pose)?;
    let bind = crate::rig::posed_joints(skeleton, &Pose::new())?;
    let turn = bind[bone].1 * now[bone].1.inverse();
    turn_joint(skeleton, pose, bone, now[bone].1, turn.normalize());
    Ok(())
}

impl Session {
    /// MCP `solve_ik`: turn the `chain` bones above `bone` in the preview
    /// pose so its joint reaches `target`, bent toward `pole`. One undo
    /// step, as `set_pose`. Key the result with `key_pose`.
    pub fn solve_ik(
        &mut self,
        bone: &str,
        chain: usize,
        target: Vec3,
        pole: Option<Vec3>,
    ) -> Result<Reach, String> {
        let reach = solve(&self.skeleton, &self.pose, bone, chain, target, pole)?;
        self.set_pose(reach.pose.clone())?;
        Ok(reach)
    }
}

#[cfg(test)]
#[path = "../../tests/ik.rs"]
pub(crate) mod tests;
