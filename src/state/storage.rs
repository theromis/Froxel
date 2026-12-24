//! Complete a write beside the destination before changing its directory entry.
use crate::fs;
use crate::fs::NamedTempFile;
use std::io::{self, Write};
use std::path::Path;

pub(crate) fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_with(path, |file| file.write_all(bytes))
}

fn write_with(path: &Path, write: impl FnOnce(&mut fs::File) -> io::Result<()>) -> io::Result<()> {
    let resolved;
    let path = if fs::is_symlink(path) {
        resolved = fs::canonicalize(path)?;
        &resolved
    } else {
        path
    };
    let mut temp = NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    match fs::metadata(path) {
        Ok(meta) => {
            if !meta.is_file() || meta.permissions().readonly() {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "not a writable file",
                ));
            }
            temp.as_file().set_permissions(meta.permissions())?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    write(temp.as_file_mut())?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

pub(crate) fn snapshot(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut temp = NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    match temp.persist_noclobber(path) {
        Ok(_) => Ok(()),
        Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => Err(e.error),
        Err(e) => claim(e.file, path),
    }
}

/// Publish `temp` as a new file where the file system has neither a rename
/// that refuses to replace nor hard links (Android's shared storage, FAT):
/// create `path` empty, which fails if it is taken, and rename over it.
fn claim(temp: NamedTempFile, path: &Path) -> io::Result<()> {
    fs::File::create_new(path)?;
    if let Err(e) = temp.persist(path) {
        let _ = fs::remove_file(path);
        return Err(e.error);
    }
    Ok(())
}

#[test]
fn a_claimed_name_is_never_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file.vox");
    let staged = |bytes: &[u8]| {
        let mut temp = NamedTempFile::new_in(dir.path()).unwrap();
        temp.write_all(bytes).unwrap();
        temp
    };
    claim(staged(b"first"), &path).unwrap();
    let taken = claim(staged(b"second"), &path).unwrap_err();
    assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&path).unwrap(), b"first");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn partial_write_preserves_original() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file.vox");
    fs::write(&path, b"old").unwrap();
    assert!(write_with(&path, |file| {
        file.write_all(b"partial")?;
        Err(io::Error::other("disk full"))
    })
    .is_err());
    assert_eq!(fs::read(&path).unwrap(), b"old");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    #[cfg(unix)]
    {
        let link = dir.path().join("link.vox");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        replace(&link, b"new").unwrap();
        assert!(link.is_symlink());
        assert_eq!(fs::read(path).unwrap(), b"new");
    }
}
