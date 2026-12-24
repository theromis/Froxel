use super::{changed, forget, keep, note, restore, take_changes};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Every test runs twice, on the system's files and on the browser's, so
/// the two cannot drift apart.
macro_rules! on_both {
    ($($(#[$doc:meta])* fn $name:ident($root:ident) $body:block)*) => {
        // The errors are those of Unix.
        #[cfg(unix)]
        mod system {
            use super::*;
            use std::fs::{self, File};
            use tempfile::{tempdir_in, NamedTempFile};
            $($(#[$doc])* #[test] fn $name() {
                let dir = tempfile::tempdir().unwrap();
                let $root = dir.path().canonicalize().unwrap();
                $body
            })*
        }
        mod browser {
            use super::*;
            use crate::fs::memory::{self as fs, tempdir_in, File, NamedTempFile};
            $($(#[$doc])* #[test] fn $name() {
                let $root = PathBuf::from(concat!("/", stringify!($name)));
                fs::create_dir_all(&$root).unwrap();
                $body
            })*
        }
    };
}

fn kind<T>(result: std::io::Result<T>) -> ErrorKind {
    match result {
        Ok(_) => panic!("expected an error"),
        Err(error) => error.kind(),
    }
}

on_both! {
    fn a_file_reads_back(root) {
        let path = root.join("frog.vox");
        assert_eq!(kind(fs::read(&path)), ErrorKind::NotFound);
        fs::write(&path, b"one").unwrap();
        fs::write(&path, b"two two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two two");
        assert_eq!(fs::read_to_string(&path).unwrap(), "two two");
        let stat = fs::metadata(&path).unwrap();
        assert!(stat.is_file() && !stat.is_dir() && !stat.is_symlink());
        assert_eq!(stat.len(), 7);
        assert!(!stat.permissions().readonly());
        assert_eq!(fs::copy(&path, root.join("copy.vox")).unwrap(), 7);
        assert_eq!(fs::read(root.join("copy.vox")).unwrap(), b"two two");
        fs::write(&path, [0xff, 0xfe]).unwrap();
        assert_eq!(kind(fs::read_to_string(&path)), ErrorKind::InvalidData);
        fs::remove_file(&path).unwrap();
        assert_eq!(kind(fs::remove_file(&path)), ErrorKind::NotFound);
        assert!(!fs::exists(&path).unwrap());
    }

    fn a_file_needs_its_folder(root) {
        let deep = root.join("a/b/c.vox");
        assert_eq!(kind(fs::write(&deep, b"x")), ErrorKind::NotFound);
        assert_eq!(kind(fs::create_dir(root.join("a/b"))), ErrorKind::NotFound);
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::create_dir_all(root.join("a/b")).unwrap();
        assert_eq!(kind(fs::create_dir(root.join("a"))), ErrorKind::AlreadyExists);
        fs::write(&deep, b"x").unwrap();
        assert_eq!(kind(fs::write(deep.join("d.vox"), b"x")), ErrorKind::NotADirectory);
        assert_eq!(kind(fs::write(root.join("a/b"), b"x")), ErrorKind::IsADirectory);
        assert_eq!(kind(fs::read_dir(&deep)), ErrorKind::NotADirectory);
        assert_eq!(kind(fs::read_dir(root.join("none"))), ErrorKind::NotFound);
        fs::remove_dir_all(root.join("a")).unwrap();
        assert!(fs::metadata(&deep).is_err() && fs::metadata(root.join("a")).is_err());
    }

    fn a_folder_lists_what_is_in_it(root) {
        fs::create_dir_all(root.join("sub/below")).unwrap();
        fs::write(root.join("b.vox"), b"12").unwrap();
        fs::write(root.join("sub/hidden.vox"), b"1").unwrap();
        let mut seen: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let kind = entry.file_type().unwrap();
                assert_ne!(kind.is_file(), kind.is_dir());
                assert!(!kind.is_symlink());
                (entry.path(), kind.is_dir())
            })
            .collect();
        seen.sort();
        assert_eq!(seen, [(root.join("b.vox"), false), (root.join("sub"), true)]);
    }

    fn a_rename_replaces_and_open_files_stay_readable(root) {
        let (from, to) = (root.join("new.vox"), root.join("old.vox"));
        fs::write(&to, b"old").unwrap();
        let mut open = File::open(&to).unwrap();
        assert_eq!(kind(fs::rename(&from, &to)), ErrorKind::NotFound);
        fs::write(&from, b"new").unwrap();
        fs::rename(&from, &to).unwrap();
        assert!(fs::metadata(&from).is_err());
        assert_eq!(fs::read(&to).unwrap(), b"new");
        fs::rename(&to, &to).unwrap();
        assert_eq!(fs::read(&to).unwrap(), b"new");
        let mut text = String::new();
        open.read_to_string(&mut text).unwrap();
        assert_eq!(text, "old");
        fs::create_dir(root.join("dir")).unwrap();
        assert_eq!(kind(fs::rename(&to, root.join("dir"))), ErrorKind::IsADirectory);
        assert_eq!(kind(fs::rename(&to, root.join("none/x"))), ErrorKind::NotFound);
    }

    fn an_open_file_reads_writes_and_seeks(root) {
        let path = root.join("log.txt");
        assert_eq!(kind(File::open(&path)), ErrorKind::NotFound);
        assert_eq!(
            kind(File::options().read(true).write(true).open(&path)),
            ErrorKind::NotFound
        );
        let mut file = File::create_new(&path).unwrap();
        assert_eq!(kind(File::create_new(&path)), ErrorKind::AlreadyExists);
        file.write_all(b"hello world").unwrap();
        file.sync_all().unwrap();
        file.seek(SeekFrom::Start(6)).unwrap();
        file.write_all(b"frogs!").unwrap();
        file.rewind().unwrap();
        let mut head = [0; 5];
        file.read_exact(&mut head).unwrap();
        assert_eq!(&head, b"hello");
        // A clone goes on where the file is.
        let mut rest = Vec::new();
        file.try_clone().unwrap().read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b" frogs!");
        assert_eq!(file.read(&mut head).unwrap(), 0);
        assert_eq!(file.seek(SeekFrom::End(-6)).unwrap(), 6);
        assert_eq!(kind(file.seek(SeekFrom::Current(-7))), ErrorKind::InvalidInput);
        assert_eq!(file.metadata().unwrap().len(), 12);
        assert!(File::open(&path).unwrap().write(b"x").is_err());
        File::create(&path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"");
        assert_eq!(
            kind(File::options().read(true).create(true).truncate(false).open(&path)),
            ErrorKind::InvalidInput
        );
    }

    fn a_lock_lasts_as_long_as_its_file(root) {
        let path = root.join("copy.vox");
        fs::write(&path, b"x").unwrap();
        let open = || File::options().read(true).write(true).open(&path).unwrap();
        let first = open();
        assert!(first.try_lock().is_ok());
        assert!(open().try_lock().is_err());
        assert!(open().try_lock().is_err(), "a failed lock released it");
        drop(first);
        assert!(open().try_lock().is_ok());
    }

    fn a_temporary_file_gets_its_name_or_goes(root) {
        let path = root.join("frog.vox");
        let mut temp = NamedTempFile::new_in(&root).unwrap();
        temp.write_all(b"one").unwrap();
        assert_eq!(temp.path().parent(), Some(root.as_path()));
        drop(temp);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        for (text, takes) in [(b"two", true), (b"six", false)] {
            let mut temp = NamedTempFile::new_in(&root).unwrap();
            temp.as_file_mut().write_all(text).unwrap();
            assert_eq!(temp.persist_noclobber(&path).is_ok(), takes);
            assert_eq!(fs::read(&path).unwrap(), b"two");
            assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        }
        let mut temp = NamedTempFile::new_in(&root).unwrap();
        temp.write_all(b"ten").unwrap();
        let mut file = temp.persist(&path).unwrap();
        file.write_all(b"+").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"ten+");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        // Without the folder it stays a temporary file.
        let temp = NamedTempFile::new_in(&root).unwrap();
        let failed = temp.persist(root.join("none/frog.vox")).err().unwrap();
        assert_eq!(failed.error.kind(), ErrorKind::NotFound);
        assert!(fs::metadata(failed.file.path()).is_ok());
        drop(failed);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    }

    fn a_temporary_folder_goes_unless_it_is_kept(root) {
        let temp = tempdir_in(&root).unwrap();
        fs::write(temp.path().join("a.png"), b"a").unwrap();
        let path = temp.path().to_path_buf();
        assert_eq!(path.parent(), Some(root.as_path()));
        drop(temp);
        assert!(fs::metadata(&path).is_err());
        let path = tempdir_in(&root).unwrap().keep();
        assert!(fs::metadata(&path).unwrap().is_dir());
        assert_eq!(kind(tempdir_in(root.join("none"))), ErrorKind::NotFound);
    }
}

/// What the browser's storage would hold after the noted changes.
fn stored(folder: &Path) -> Vec<(String, Option<Vec<u8>>)> {
    let mut list = Vec::new();
    take_changes(|path, file| {
        if let Ok(name) = path.strip_prefix(folder) {
            let name = name.to_string_lossy().into_owned();
            list.push((name, file.map(|(bytes, _)| bytes.to_vec())));
        }
    });
    list
}

/// One test, since the noted changes are taken for every folder at once.
#[test]
fn changes_below_a_kept_folder_reach_the_browsers_storage() {
    use super::{create_dir_all, read, remove_dir_all, rename, write, NamedTempFile};
    let root = Path::new("/kept");
    keep(root);
    restore(
        root.join("a/loaded.vox"),
        b"loaded".to_vec(),
        crate::clock::SystemTime::now(),
    );
    assert_eq!(read(root.join("a/loaded.vox")).unwrap(), b"loaded");
    create_dir_all("/other").unwrap();
    write("/other/x.vox", b"x").unwrap();
    assert_eq!(stored(root), [], "nothing was changed yet");

    let now = |name: &str, text: &[u8]| (name.to_owned(), Some(text.to_vec()));
    let gone = |name: &str| (name.to_owned(), None);
    write(root.join("a/loaded.vox"), b"edited").unwrap();
    let mut temp = NamedTempFile::new_in(root).unwrap();
    temp.write_all(b"new").unwrap();
    assert!(changed());
    assert_eq!(
        stored(root),
        [now("a/loaded.vox", b"edited")],
        "a temporary file is not stored"
    );
    temp.persist(root.join("b.vox")).unwrap();
    assert_eq!(stored(root), [now("b.vox", b"new")]);
    assert!(!changed());
    assert_eq!(stored(root), [], "a change is handed out once");
    note([root.join("b.vox"), root.join("gone.vox")]);
    assert_eq!(stored(root), [now("b.vox", b"new"), gone("gone.vox")]);

    rename(root.join("b.vox"), "/other/b.vox").unwrap();
    rename("/other/x.vox", root.join("x.vox")).unwrap();
    remove_dir_all(root.join("a")).unwrap();
    assert_eq!(
        stored(root),
        [gone("a/loaded.vox"), gone("b.vox"), now("x.vox", b"x")]
    );

    forget(root.join("x.vox"));
    assert!(read(root.join("x.vox")).is_err());
    assert_eq!(stored(root), [], "another page removed it");
}
