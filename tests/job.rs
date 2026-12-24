//! Work off the window's thread, and the browser's stand-in for it.

use super::waiting;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[test]
fn a_thread_job_hands_over_its_result() {
    let job = super::spawn("froxel-test", Some(1 << 20), || {
        std::thread::current().name().map(str::to_owned)
    })
    .unwrap();
    assert_eq!(job.join().unwrap().as_deref(), Some("froxel-test"));
    let job = super::spawn("froxel-test", None, || panic!("stopped")).unwrap();
    assert!(job.join().is_err());
}

/// The one test that counts frames, since the count is the page's.
#[test]
fn a_waiting_job_runs_after_a_drawn_frame() {
    let runs = Arc::new(AtomicUsize::new(0));
    let start = |value: usize| {
        let runs = Arc::clone(&runs);
        waiting::spawn("froxel-test", None, move || {
            runs.fetch_add(1, Ordering::Relaxed);
            value
        })
        .unwrap()
    };
    let job = start(7);
    assert!(!job.is_finished());
    waiting::next_frame();
    assert!(!job.is_finished());
    assert_eq!(runs.load(Ordering::Relaxed), 0);
    waiting::next_frame();
    assert!(job.is_finished());
    assert!(job.is_finished());
    assert_eq!(runs.load(Ordering::Relaxed), 1);
    assert_eq!(job.join().unwrap(), 7);
    assert_eq!(runs.load(Ordering::Relaxed), 1);

    // Asked for its result, it does not wait for a frame; dropped, it never runs.
    assert_eq!(start(8).join().unwrap(), 8);
    drop(start(9));
    waiting::next_frame();
    waiting::next_frame();
    assert_eq!(runs.load(Ordering::Relaxed), 2);
}
