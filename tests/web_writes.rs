use super::{Answer, Writes, RETRY};
use crate::clock::Instant;
use std::path::{Path, PathBuf};
use std::time::Duration;

const FULL: Option<&str> = Some("no room");
const TAKEN: Answer = Answer::Taken { again: false };
const REFUSED: Answer = Answer::Refused { again: false };

fn document(name: &str) -> PathBuf {
    Path::new("/Documents").join(name)
}

/// The copy of document `id` written at `time`.
fn copy(time: u32, id: u32) -> PathBuf {
    PathBuf::from(format!(
        "/Support/recovery/recovery-{time:020}-{id:016x}-a.vox"
    ))
}

/// What the browser may delete now.
fn settled(writes: &mut Writes) -> Vec<PathBuf> {
    writes.settled(Path::new("/Documents"))
}

/// Send a file and have it answered.
fn write(writes: &mut Writes, path: PathBuf, error: Option<&str>) -> Answer {
    let number = writes.send(path, true, false);
    writes.answered(number, error, Instant::now())
}

#[test]
fn only_the_last_change_of_a_file_counts() {
    let now = Instant::now();
    let file = || document("a.vox");
    let waits = |writes: &Writes| writes.wait_for(|path| path == file());
    let mut writes = Writes::new();
    let old = writes.send(file(), true, false);
    let new = writes.send(file(), true, false);
    assert_eq!(writes.answered(old, FULL, now), Answer::Past);
    assert!(waits(&writes));
    assert_eq!(writes.answered(new, None, now), TAKEN);
    assert!(!waits(&writes));
    assert_eq!(writes.refusal(), None);
    // A write that does not even start is answered before those on their way.
    let old = writes.send(file(), true, false);
    let new = writes.send(file(), true, false);
    assert_eq!(writes.answered(new, FULL, now), REFUSED);
    assert_eq!(writes.answered(old, None, now), Answer::Past);
    assert!(waits(&writes));
    assert_eq!(writes.refusal(), FULL);
    // A file that is deleted here has nothing left to lose.
    let deletion = writes.send(file(), false, false);
    assert!(!waits(&writes));
    assert_eq!(writes.refusal(), None);
    assert_eq!(writes.answered(deletion, None, now), TAKEN);
    assert_eq!(writes.answered(deletion, None, now), Answer::Past);
}

#[test]
fn a_refused_file_is_sent_again_after_a_while() {
    let mut writes = Writes::new();
    let start = Instant::now();
    assert!(writes.retry(start + RETRY).is_empty());
    let (a, b) = (document("a.vox"), document("b.vox"));
    assert_eq!(write(&mut writes, a.clone(), FULL), REFUSED);
    assert_eq!(write(&mut writes, b, None), TAKEN);
    assert!(writes
        .retry(start + RETRY - Duration::from_secs(1))
        .is_empty());
    let later = Instant::now() + RETRY;
    assert_eq!(writes.retry(later), std::slice::from_ref(&a));
    assert!(writes.retry(later + RETRY).is_empty(), "sent twice");
    let number = writes.send(a.clone(), true, true);
    assert_eq!(writes.refusal(), FULL, "still not there");
    let answer = writes.answered(number, Some("still no room"), later);
    assert_eq!(answer, Answer::Refused { again: true });
    assert_eq!(writes.refusal(), FULL, "what the person has read");
    assert_eq!(writes.retry(later + RETRY), std::slice::from_ref(&a));
    let number = writes.send(a, true, true);
    let answer = writes.answered(number, None, later);
    assert_eq!(answer, Answer::Taken { again: true });
    assert_eq!(writes.refusal(), None);
}

/// A tab must not put its older version over another tab's, nor delete it.
#[test]
fn a_file_another_tab_has_written_since_is_not_sent_again() {
    let mut writes = Writes::new();
    for there in [true, false] {
        let number = writes.send(document("a.vox"), there, false);
        writes.answered(number, FULL, Instant::now());
        writes.overtaken(&document("a.vox"));
        assert!(writes.retry(Instant::now() + RETRY).is_empty());
        assert_eq!(writes.refusal(), None);
    }
}

#[test]
fn a_replaced_copy_goes_once_the_next_one_is_stored() {
    let mut writes = Writes::new();
    assert_eq!(write(&mut writes, copy(1, 7), None), TAKEN);
    writes.delete_copy(copy(1, 7));
    let second = writes.send(copy(2, 7), true, false);
    assert!(
        settled(&mut writes).is_empty(),
        "the next one is on its way"
    );
    writes.answered(second, FULL, Instant::now());
    assert!(settled(&mut writes).is_empty(), "the next one was refused");
    // The third comes before there is another try.
    writes.delete_copy(copy(2, 7));
    let third = writes.send(copy(3, 7), true, false);
    assert!(settled(&mut writes).is_empty());
    writes.answered(third, None, Instant::now());
    assert_eq!(settled(&mut writes), [copy(1, 7), copy(2, 7)]);
    assert!(settled(&mut writes).is_empty());
    assert!(writes.retry(Instant::now() + RETRY).is_empty());
}

/// The copies would fill a storage that has no room for the document.
#[test]
fn a_refused_document_holds_only_the_copies_that_stand_for_it() {
    let mut writes = Writes::new();
    write(&mut writes, copy(1, 7), None);
    write(&mut writes, copy(1, 8), None);
    let number = writes.send(document("a.vox"), true, false);
    writes.delete_copy(copy(1, 7));
    writes.delete_copy(copy(1, 8));
    assert!(
        settled(&mut writes).is_empty(),
        "the document is on its way"
    );
    writes.answered(number, FULL, Instant::now());
    assert!(settled(&mut writes).is_empty());
    write(&mut writes, copy(2, 7), None);
    assert_eq!(settled(&mut writes), [copy(1, 7)]);
    // The document fits at last.
    let [path] = writes.retry(Instant::now() + RETRY).try_into().unwrap();
    let number = writes.send(path, true, true);
    writes.delete_copy(copy(2, 7));
    writes.answered(number, None, Instant::now());
    assert_eq!(settled(&mut writes), [copy(1, 8), copy(2, 7)]);
}

#[test]
fn a_copy_deleted_on_its_way_is_not_missed() {
    let mut writes = Writes::new();
    let number = writes.send(copy(1, 7), true, false);
    writes.delete_copy(copy(1, 7));
    let answer = writes.answered(number, FULL, Instant::now());
    assert_eq!(answer, Answer::Past);
    assert_eq!(writes.refusal(), None);
    assert!(writes.retry(Instant::now() + RETRY).is_empty());
    assert_eq!(settled(&mut writes), [copy(1, 7)]);
}
