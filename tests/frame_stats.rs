use super::*;

/// Off, nothing is timed or kept.
#[test]
fn off_times_nothing() {
    let mut stats = FrameStats::with(false);
    for _ in 0..REPORT * 2 {
        let started = stats.begin();
        assert!(started.is_none());
        stats.end(started);
    }
    assert!(stats.work.is_empty() && stats.gaps.is_empty());
}

/// A report comes every REPORT frames with p50, p95, and max, idle gaps
/// counted apart, and the counts start again after it.
#[test]
fn a_report_every_batch_of_frames() {
    let mut stats = FrameStats::with(true);
    stats.work = (1..=REPORT).map(|i| i as f64).collect();
    stats.gaps = (1..REPORT).map(|i| (REPORT - i) as f64).collect();
    stats.idle = 2;
    let line = stats.report().unwrap();
    assert!(
        line.contains("update ms p50 121.00 p95 228.00 max 240.00"),
        "{line}"
    );
    assert!(
        line.contains("interval ms p50 120.00 p95 227.00 max 239.00 (2 idle)"),
        "{line}"
    );
    assert!(line.contains("MiB"), "{line}");
    assert!(line.ends_with("asked by input"), "{line}");
    assert!(stats.work.is_empty() && stats.gaps.is_empty() && stats.idle == 0);
    stats.work.push(1.0);
    assert!(stats.report().is_none());
}

#[test]
fn a_frame_after_a_pause_is_idle_not_slow() {
    let mut stats = FrameStats::with(true);
    let started = stats.begin();
    stats.end(started);
    stats.last = Some(Instant::now() - std::time::Duration::from_secs(2));
    let started = stats.begin();
    stats.end(started);
    assert_eq!(stats.idle, 1);
    assert!(stats.gaps.is_empty());
    assert_eq!(stats.work.len(), 2);
}

#[test]
fn the_summary_of_nothing_is_zero() {
    assert_eq!(summary(&mut []), [0.0; 3]);
}

/// The report names the code that asked for the most frames.
#[test]
fn the_report_names_what_asked_for_the_frames() {
    let mut stats = FrameStats::with(true);
    let cause = |line| egui::RepaintCause {
        file: "src/viewport.rs",
        line,
        reason: "".into(),
    };
    for _ in 0..5 {
        stats.note(&[cause(10), cause(10)]);
    }
    stats.note(&[cause(20)]);
    stats.work = vec![1.0; REPORT];
    let line = stats.report().unwrap();
    assert!(
        line.ends_with("asked by viewport.rs:10 x5, viewport.rs:20 x1"),
        "{line}"
    );
    assert!(stats.causes.is_empty());
}
