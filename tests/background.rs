use super::*;
use std::sync::mpsc;

/// Poll until the build is over, waiting for its wake rather than a clock.
fn finish(value: &mut Background<u32>, woken: &mpsc::Receiver<()>) {
    woken.recv().expect("the build wakes the window");
    value.poll(|| unreachable!("built twice"), || {});
    assert!(!value.is_building());
}

#[test]
fn a_build_leaves_the_caller_free_and_hands_over_one_value() {
    let (go, gate) = mpsc::channel::<()>();
    let (wake, woken) = mpsc::channel();
    let mut value = Background::Idle;
    value.poll(
        move || {
            gate.recv().unwrap();
            7
        },
        move || wake.send(()).unwrap(),
    );
    for _ in 0..3 {
        value.poll(|| unreachable!("built twice"), || {});
        assert!(value.is_building());
        assert!(value.ready().is_none());
    }
    go.send(()).unwrap();
    finish(&mut value, &woken);
    assert_eq!(value.ready(), Some(&mut 7));
    value.poll(|| unreachable!("built twice"), || {});
    assert_eq!(value.ready(), Some(&mut 7));
}

#[test]
fn a_panicked_build_wakes_the_window_and_is_not_retried() {
    let (wake, woken) = mpsc::channel();
    let mut value: Background<u32> = Background::Idle;
    value.poll(
        || panic!("expected by this test"),
        move || wake.send(()).unwrap(),
    );
    finish(&mut value, &woken);
    assert!(value.ready().is_none());
    assert!(matches!(value, Background::Failed));
}
