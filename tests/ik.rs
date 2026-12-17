use super::*;
use crate::remote::apply;
use crate::state::Session;
use serde_json::json;

/// A leg standing on Z: hip at `height`, knee halfway, foot at 0, a little
/// forward (+X) bend at the knee so the bend direction is defined.
pub(crate) fn leg(prefix: &str, height: f32, side: f32) -> Session {
    let mut doc = Session::new();
    add_leg(&mut doc, prefix, height, side);
    doc
}

pub(crate) fn add_leg(doc: &mut Session, prefix: &str, height: f32, side: f32) {
    let bone = |name: &str, parent: Option<String>, pivot: [f32; 3]| {
        let mut args = json!({"name": name, "pivot": pivot});
        if let Some(parent) = parent {
            args["parent"] = json!(parent);
        }
        args
    };
    let (hip, knee, foot) = (
        format!("{prefix}hip"),
        format!("{prefix}knee"),
        format!("{prefix}foot"),
    );
    apply(doc, "rig.add", &bone(&hip, None, [0.0, side, height])).unwrap();
    apply(
        doc,
        "rig.add",
        &bone(
            &knee,
            Some(hip.clone()),
            [0.05 * height, side, height * 0.5],
        ),
    )
    .unwrap();
    apply(doc, "rig.add", &bone(&foot, Some(knee), [0.0, side, 0.0])).unwrap();
}

fn joint(doc: &Session, name: &str) -> Vec3 {
    let index = doc.skeleton.index_of(name).unwrap();
    crate::rig::posed_joints(&doc.skeleton, &doc.pose).unwrap()[index].0
}

#[test]
fn a_two_bone_leg_puts_its_foot_on_the_target_at_two_sizes() {
    for height in [8.0_f32, 30.0] {
        let mut doc = leg("", height, 0.0);
        // A step forward and up, well inside the leg's reach.
        let target = Vec3::new(height * 0.3, 0.0, height * 0.15);
        let reach = doc
            .solve_ik(
                "foot",
                2,
                target,
                Some(Vec3::new(height, 0.0, height * 0.5)),
            )
            .unwrap();
        assert!(reach.distance < REACHED, "{height}: {}", reach.distance);
        assert!((joint(&doc, "foot") - target).length() < REACHED);
        // The hip stays put and the bones keep their lengths.
        assert!((joint(&doc, "hip") - Vec3::new(0.0, 0.0, height)).length() < 1e-4);
        let thigh = (joint(&doc, "knee") - joint(&doc, "hip")).length();
        let bind_thigh = Vec3::new(0.05 * height, 0.0, -0.5 * height).length();
        assert!((thigh - bind_thigh).abs() < 1e-3 * height);
        // The knee bends toward the pole (+X).
        assert!(joint(&doc, "knee").x > 0.0, "{}", joint(&doc, "knee"));
    }
}

#[test]
fn the_pole_chooses_which_way_the_knee_bends() {
    let mut doc = leg("", 10.0, 0.0);
    let target = Vec3::new(0.0, 0.0, 3.0);
    doc.solve_ik("foot", 2, target, Some(Vec3::new(-10.0, 0.0, 5.0)))
        .unwrap();
    assert!(joint(&doc, "knee").x < -1.0, "{}", joint(&doc, "knee"));
    assert!((joint(&doc, "foot") - target).length() < REACHED);
    doc.solve_ik("foot", 2, target, Some(Vec3::new(0.0, 10.0, 5.0)))
        .unwrap();
    assert!(joint(&doc, "knee").y > 1.0, "{}", joint(&doc, "knee"));
    assert!((joint(&doc, "foot") - target).length() < REACHED);
}

#[test]
fn an_unreachable_target_stretches_the_chain_toward_it() {
    let mut doc = leg("", 10.0, 0.0);
    let reach = doc
        .solve_ik("foot", 2, Vec3::new(0.0, 0.0, -50.0), None)
        .unwrap();
    assert!(reach.distance > 39.0, "{}", reach.distance);
    // Straight down, as far as the leg goes.
    let foot = joint(&doc, "foot");
    assert!(foot.x.abs() < 1e-2 && foot.y.abs() < 1e-2, "{foot}");
}

#[test]
fn solve_ik_is_one_undo_step_and_refuses_a_short_chain() {
    let mut doc = leg("", 10.0, 0.0);
    let steps = doc.undo_mark();
    let reply = apply(
        &mut doc,
        "pose.ik",
        &json!({"bone": "foot", "target": [3, 0, 2], "pole": [10, 0, 5]}),
    )
    .unwrap();
    assert_eq!(reply["reached"], true);
    assert_eq!(reply["chain"], json!(["knee", "hip"]));
    assert_eq!(doc.undo_mark(), steps + 1);
    let end: Vec<f64> = serde_json::from_value(reply["end"].clone()).unwrap();
    assert!((end[0] - 3.0).abs() < 1e-2 && (end[2] - 2.0).abs() < 1e-2);
    doc.undo();
    assert!(doc.pose.is_empty());
    let err = apply(
        &mut doc,
        "pose.ik",
        &json!({"bone": "foot", "target": [3, 0, 2], "chain": 3}),
    )
    .unwrap_err();
    assert!(err.contains("chain of 3"), "{err}");
    let err = apply(
        &mut doc,
        "pose.ik",
        &json!({"bone": "toe", "target": [0, 0, 0]}),
    )
    .unwrap_err();
    assert!(err.contains("toe"), "{err}");
}

#[test]
fn a_longer_chain_reaches_by_coordinate_descent() {
    // A tail of four bones along +X, one cell apart.
    let mut doc = Session::new();
    let mut parent: Option<String> = None;
    for (i, name) in ["t0", "t1", "t2", "t3"].iter().enumerate() {
        let mut args = json!({"name": name, "pivot": [i as f32 * 4.0, 0.0, 10.0]});
        if let Some(parent) = &parent {
            args["parent"] = json!(parent);
        }
        apply(&mut doc, "rig.add", &args).unwrap();
        parent = Some(name.to_string());
    }
    let target = Vec3::new(5.0, 6.0, 12.0);
    let reach = doc.solve_ik("t3", 3, target, None).unwrap();
    assert!(reach.distance < REACHED, "{}", reach.distance);
    assert!((joint(&doc, "t0") - Vec3::new(0.0, 0.0, 10.0)).length() < 1e-4);
    // One bone turns its joint about its parent: a point on the circle.
    let mut doc = leg("", 10.0, 0.0);
    let knee = joint(&doc, "knee");
    let radius = (knee - joint(&doc, "hip")).length();
    let on_circle = Vec3::new(radius, 0.0, 10.0);
    let reach = doc.solve_ik("knee", 1, on_circle, None).unwrap();
    assert!(reach.distance < REACHED, "{}", reach.distance);
}
