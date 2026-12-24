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
    temp.persist_noclobber(path)?;
    Ok(())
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
