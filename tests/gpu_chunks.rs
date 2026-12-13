use super::*;

fn session() -> Session {
    let mut session = Session::new();
    session.replace_empty();
    // Cells in three chunks, so a move must rebuild every one of them, not
    // only the chunk an edit touches.
    let step = mesh::CHUNK;
    for x in [0, step, 2 * step] {
        session.objects[0].cells.insert((x, 0, 0), 1);
    }
    session
}

#[test]
fn moving_an_object_rebuilds_every_chunk_of_it() {
    let mut session = session();
    let (_, before) = chunk_hashes(&session, 0);
    assert_eq!(before.len(), 3);
    session.set_object(0, None, Some([5, 0, 0]), None).unwrap();
    let (_, after) = chunk_hashes(&session, 0);
    let dirty = mesh::dirty_chunks(&before, &after);
    for key in before.keys() {
        assert!(dirty.contains(key), "chunk {key:?} kept its old position");
    }
}

#[test]
fn an_unchanged_object_rebuilds_nothing() {
    let session = session();
    let (_, before) = chunk_hashes(&session, 0);
    let (_, after) = chunk_hashes(&session, 0);
    assert!(mesh::dirty_chunks(&before, &after).is_empty());
}
