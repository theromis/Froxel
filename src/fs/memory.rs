//! The browser version's files. A web page has none, so they live in memory
//! under the names, types, and errors of `std::fs`, and `crate::fs` is this
//! module there. Paths are Unix paths from `/`.
//!
//! A change below a kept folder ([`keep`]) is noted for `crate::web`, which
//! writes it to the browser's own storage ([`take_changes`]). The rest is
//! gone when the page closes. Tests build this module on every platform.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::TryLockError;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::clock::SystemTime;

/// A file's content, shared by its name and every open handle: a handle
/// outlives the name, as on Unix.
type Node = Arc<Mutex<Content>>;

struct Content {
    /// Where the file is; `None` once it is removed or replaced.
    path: Option<PathBuf>,
    bytes: Vec<u8>,
    modified: SystemTime,
    /// An open handle holds the lock ([`File::try_lock`]).
    locked: bool,
}

#[derive(Default)]
struct Disk {
    files: BTreeMap<PathBuf, Node>,
    folders: BTreeSet<PathBuf>,
    kept: Vec<PathBuf>,
    changed: BTreeSet<PathBuf>,
}

static DISK: Mutex<Option<Disk>> = Mutex::new(None);

/// Everything that changes a name or a content runs in here, and takes a
/// content's lock only inside, so the two locks have one order.
fn with<T>(body: impl FnOnce(&mut Disk) -> T) -> T {
    let mut disk = DISK.lock().unwrap_or_else(PoisonError::into_inner);
    body(disk.get_or_insert_with(Disk::default))
}

fn content(node: &Node) -> MutexGuard<'_, Content> {
    node.lock().unwrap_or_else(PoisonError::into_inner)
}

fn error<T>(kind: ErrorKind, text: &str) -> io::Result<T> {
    Err(io::Error::new(kind, text))
}

fn missing<T>() -> io::Result<T> {
    error(ErrorKind::NotFound, "no such file or folder")
}

/// `path` from `/`, without `.` and `..`. A page has no working folder, so
/// a relative path starts at `/` too.
fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    for part in path.components() {
        match part {
            Component::Normal(name) => out.push(name),
            Component::ParentDir => {
                out.pop();
            }
            _ => {}
        }
    }
    out
}

impl Disk {
    fn is_folder(&self, path: &Path) -> bool {
        path == Path::new("/") || self.folders.contains(path)
    }

    /// A file may be put at `path`: its folder exists and no folder has the name.
    fn check_place(&self, path: &Path) -> io::Result<()> {
        if self.is_folder(path) {
            return error(ErrorKind::IsADirectory, "is a folder");
        }
        match path.parent() {
            Some(parent) if self.is_folder(parent) => Ok(()),
            Some(parent) if self.files.contains_key(parent) => {
                error(ErrorKind::NotADirectory, "not a folder")
            }
            _ => missing(),
        }
    }

    fn note(&mut self, path: &Path) {
        let temporary = path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with(TEMPORARY));
        if !temporary && self.kept.iter().any(|folder| path.starts_with(folder)) {
            self.changed.insert(path.to_path_buf());
        }
    }

    fn node(&self, path: &Path) -> io::Result<Node> {
        match self.files.get(path) {
            Some(node) => Ok(Arc::clone(node)),
            None if self.is_folder(path) => error(ErrorKind::IsADirectory, "is a folder"),
            None => missing(),
        }
    }

    /// A new, empty file at `path`, whose place was checked.
    fn create(&mut self, path: &Path) -> Node {
        let node = Arc::new(Mutex::new(Content {
            path: Some(path.to_path_buf()),
            bytes: Vec::new(),
            modified: SystemTime::now(),
            locked: false,
        }));
        self.files.insert(path.to_path_buf(), Arc::clone(&node));
        self.note(path);
        node
    }

    fn unlink(&mut self, path: &Path) -> io::Result<Node> {
        let node = self.node(path)?;
        self.files.remove(path);
        content(&node).path = None;
        self.note(path);
        Ok(node)
    }

    fn place(&mut self, node: Node, path: &Path) {
        if let Some(old) = self.files.remove(path) {
            content(&old).path = None;
        }
        content(&node).path = Some(path.to_path_buf());
        self.files.insert(path.to_path_buf(), node);
        self.note(path);
    }

    fn stat(&self, path: &Path) -> io::Result<Metadata> {
        if self.is_folder(path) {
            return Ok(Metadata {
                len: 0,
                folder: true,
            });
        }
        Ok(Metadata::of(&content(&self.node(path)?)))
    }
}

/// Note the changes below `folder` from now on.
pub(crate) fn keep(folder: impl AsRef<Path>) {
    let folder = normal(folder.as_ref());
    with(|disk| disk.kept.push(folder));
}

/// Put a file at `path`, with its folders, without noting it: what the
/// browser's storage already holds, and what the user picked.
pub(crate) fn restore(path: impl AsRef<Path>, bytes: Vec<u8>, modified: SystemTime) {
    let path = normal(path.as_ref());
    with(|disk| {
        for folder in path.ancestors().skip(1) {
            disk.folders.insert(folder.to_path_buf());
        }
        let noted = disk.changed.contains(&path);
        let node = disk.create(&path);
        let mut file = content(&node);
        file.bytes = bytes;
        file.modified = modified;
        drop(file);
        if !noted {
            disk.changed.remove(&path);
        }
    });
}

/// Take a file away without noting it: another page removed it.
pub(crate) fn forget(path: impl AsRef<Path>) {
    let path = normal(path.as_ref());
    with(|disk| {
        if let Some(node) = disk.files.remove(&path) {
            content(&node).path = None;
        }
    });
}

/// A kept file was changed since the last [`take_changes`].
pub(crate) fn changed() -> bool {
    with(|disk| !disk.changed.is_empty())
}

/// Hand these files out again.
pub(crate) fn note(paths: impl IntoIterator<Item = PathBuf>) {
    with(|disk| disk.changed.extend(paths));
}

/// Hand every kept file changed since the last call to `write`: its bytes
/// and time, or `None` for one that is gone.
pub(crate) fn take_changes(mut write: impl FnMut(&Path, Option<(&[u8], SystemTime)>)) {
    with(|disk| {
        for path in std::mem::take(&mut disk.changed) {
            match disk.files.get(&path) {
                Some(node) => {
                    let file = content(node);
                    write(&path, Some((&file.bytes, file.modified)));
                }
                None => write(&path, None),
            }
        }
    });
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Metadata {
    len: u64,
    folder: bool,
}

impl Metadata {
    fn of(file: &Content) -> Self {
        Self {
            len: file.bytes.len() as u64,
            folder: false,
        }
    }
    pub(crate) fn len(&self) -> u64 {
        self.len
    }
    pub(crate) fn is_file(&self) -> bool {
        !self.folder
    }
    pub(crate) fn is_dir(&self) -> bool {
        self.folder
    }
    pub(crate) fn is_symlink(&self) -> bool {
        false
    }
    pub(crate) fn permissions(&self) -> Permissions {
        Permissions
    }
}

/// Every file here may be read and written.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Permissions;

impl Permissions {
    pub(crate) fn readonly(&self) -> bool {
        false
    }
}

#[derive(Debug)]
pub(crate) struct DirEntry {
    path: PathBuf,
    stat: Metadata,
}

impl DirEntry {
    pub(crate) fn path(&self) -> PathBuf {
        self.path.clone()
    }
    /// `std` has a type of its own for this; a file's metadata answers the
    /// same questions.
    pub(crate) fn file_type(&self) -> io::Result<Metadata> {
        Ok(self.stat)
    }
}

pub(crate) type ReadDir = std::vec::IntoIter<io::Result<DirEntry>>;

pub(crate) fn read_dir(path: impl AsRef<Path>) -> io::Result<ReadDir> {
    let path = normal(path.as_ref());
    with(|disk| {
        if !disk.is_folder(&path) {
            disk.node(&path)?;
            return error(ErrorKind::NotADirectory, "not a folder");
        }
        let mut list = Vec::new();
        for name in disk.folders.iter().chain(disk.files.keys()) {
            if name.parent() == Some(&path) {
                list.push(Ok(DirEntry {
                    path: name.clone(),
                    stat: disk.stat(name)?,
                }));
            }
        }
        Ok(list.into_iter())
    })
}

pub(crate) fn metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    let path = normal(path.as_ref());
    with(|disk| disk.stat(&path))
}

/// There are no links here, so this is [`metadata`].
pub(crate) fn symlink_metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    metadata(path)
}

pub(crate) fn canonicalize(path: impl AsRef<Path>) -> io::Result<PathBuf> {
    let path = normal(path.as_ref());
    with(|disk| disk.stat(&path).map(|_| path))
}

pub(crate) fn exists(path: impl AsRef<Path>) -> io::Result<bool> {
    Ok(metadata(path).is_ok())
}

pub(crate) fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let path = normal(path.as_ref());
    with(|disk| Ok(content(&disk.node(&path)?).bytes.clone()))
}

pub(crate) fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    String::from_utf8(read(path)?).or_else(|_| error(ErrorKind::InvalidData, "not UTF-8 text"))
}

pub(crate) fn write(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    File::create(path)?.write_all(bytes.as_ref())
}

pub(crate) fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<u64> {
    let bytes = read(from)?;
    write(to, &bytes)?;
    Ok(bytes.len() as u64)
}

pub(crate) fn create_dir(path: impl AsRef<Path>) -> io::Result<()> {
    let path = normal(path.as_ref());
    with(|disk| {
        if disk.is_folder(&path) || disk.files.contains_key(&path) {
            return error(ErrorKind::AlreadyExists, "the name is taken");
        }
        disk.check_place(&path)?;
        disk.folders.insert(path);
        Ok(())
    })
}

pub(crate) fn create_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
    let path = normal(path.as_ref());
    with(|disk| {
        if path.ancestors().any(|part| disk.files.contains_key(part)) {
            return error(ErrorKind::AlreadyExists, "a file has the folder's name");
        }
        for folder in path.ancestors() {
            disk.folders.insert(folder.to_path_buf());
        }
        Ok(())
    })
}

pub(crate) fn remove_file(path: impl AsRef<Path>) -> io::Result<()> {
    let path = normal(path.as_ref());
    with(|disk| disk.unlink(&path).map(|_| ()))
}

pub(crate) fn remove_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
    read_dir(&path)?;
    let path = normal(path.as_ref());
    with(|disk| {
        let files: Vec<PathBuf> = disk
            .files
            .keys()
            .filter(|file| file.starts_with(&path))
            .cloned()
            .collect();
        for file in files {
            disk.unlink(&file)?;
        }
        disk.folders.retain(|folder| !folder.starts_with(&path));
        Ok(())
    })
}

pub(crate) fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    let (from, to) = (normal(from.as_ref()), normal(to.as_ref()));
    with(|disk| {
        if disk.is_folder(&from) {
            return error(ErrorKind::Unsupported, "a folder cannot be renamed here");
        }
        disk.node(&from)?;
        disk.check_place(&to)?;
        if from != to {
            let node = disk.unlink(&from)?;
            disk.place(node, &to);
        }
        Ok(())
    })
}

#[derive(Clone, Debug, Default)]
pub(crate) struct OpenOptions {
    read: bool,
    write: bool,
    truncate: bool,
    create: bool,
    create_new: bool,
}

impl OpenOptions {
    pub(crate) fn new() -> Self {
        Self::default()
    }
    pub(crate) fn read(&mut self, on: bool) -> &mut Self {
        self.read = on;
        self
    }
    pub(crate) fn write(&mut self, on: bool) -> &mut Self {
        self.write = on;
        self
    }
    pub(crate) fn truncate(&mut self, on: bool) -> &mut Self {
        self.truncate = on;
        self
    }
    pub(crate) fn create(&mut self, on: bool) -> &mut Self {
        self.create = on;
        self
    }
    pub(crate) fn create_new(&mut self, on: bool) -> &mut Self {
        self.create_new = on;
        self
    }

    pub(crate) fn open(&self, path: impl AsRef<Path>) -> io::Result<File> {
        let path = normal(path.as_ref());
        if !self.write && (self.truncate || self.create || self.create_new || !self.read) {
            return error(ErrorKind::InvalidInput, "these open options do not fit");
        }
        with(|disk| {
            let node = match disk.node(&path) {
                Ok(_) if self.create_new => {
                    return error(ErrorKind::AlreadyExists, "the file exists");
                }
                Ok(node) => node,
                Err(e) if e.kind() == ErrorKind::NotFound && (self.create || self.create_new) => {
                    disk.check_place(&path)?;
                    disk.create(&path)
                }
                Err(e) => return Err(e),
            };
            if self.truncate {
                let mut file = content(&node);
                file.bytes.clear();
                file.modified = SystemTime::now();
                drop(file);
                disk.note(&path);
            }
            Ok(File {
                node,
                at: Arc::new(AtomicU64::new(0)),
                read: self.read,
                write: self.write,
                holds: AtomicBool::new(false),
            })
        })
    }
}

/// An open file. Clones ([`File::try_clone`]) share the position, as
/// duplicated handles do.
pub(crate) struct File {
    node: Node,
    at: Arc<AtomicU64>,
    read: bool,
    write: bool,
    holds: AtomicBool,
}

impl File {
    pub(crate) fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::options().read(true).open(path)
    }
    pub(crate) fn create(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::options()
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
    }
    pub(crate) fn create_new(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)
    }
    pub(crate) fn options() -> OpenOptions {
        OpenOptions::new()
    }
    pub(crate) fn metadata(&self) -> io::Result<Metadata> {
        Ok(Metadata::of(&content(&self.node)))
    }
    pub(crate) fn set_permissions(&self, _: Permissions) -> io::Result<()> {
        Ok(())
    }
    /// Nothing is buffered. The browser's storage gets the change at the end
    /// of the frame.
    pub(crate) fn sync_all(&self) -> io::Result<()> {
        Ok(())
    }
    pub(crate) fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            node: Arc::clone(&self.node),
            at: Arc::clone(&self.at),
            read: self.read,
            write: self.write,
            holds: AtomicBool::new(false),
        })
    }
    /// Take the file's lock, or fail when another handle of this page has it.
    pub(crate) fn try_lock(&self) -> Result<(), TryLockError> {
        let mut file = content(&self.node);
        if file.locked && !self.holds.load(Ordering::Relaxed) {
            return Err(TryLockError::WouldBlock);
        }
        file.locked = true;
        self.holds.store(true, Ordering::Relaxed);
        Ok(())
    }
}

impl Drop for File {
    fn drop(&mut self) {
        if self.holds.load(Ordering::Relaxed) {
            content(&self.node).locked = false;
        }
    }
}

impl Read for &File {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if !self.read {
            return error(ErrorKind::PermissionDenied, "not open for reading");
        }
        let file = content(&self.node);
        let at = (self.at.load(Ordering::Relaxed)).min(file.bytes.len() as u64) as usize;
        let n = out.len().min(file.bytes.len() - at);
        out[..n].copy_from_slice(&file.bytes[at..at + n]);
        self.at.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

impl Write for &File {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if !self.write {
            return error(ErrorKind::PermissionDenied, "not open for writing");
        }
        with(|disk| {
            let mut file = content(&self.node);
            let at = self.at.load(Ordering::Relaxed) as usize;
            let end = at + bytes.len();
            if file.bytes.len() < end {
                file.bytes.resize(end, 0);
            }
            file.bytes[at..end].copy_from_slice(bytes);
            file.modified = SystemTime::now();
            self.at.store(end as u64, Ordering::Relaxed);
            if let Some(path) = file.path.clone() {
                drop(file);
                disk.note(&path);
            }
            Ok(bytes.len())
        })
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for &File {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let (base, by) = match to {
            SeekFrom::Start(at) => (at, 0),
            SeekFrom::End(by) => (content(&self.node).bytes.len() as u64, by),
            SeekFrom::Current(by) => (self.at.load(Ordering::Relaxed), by),
        };
        match base.checked_add_signed(by) {
            Some(at) => {
                self.at.store(at, Ordering::Relaxed);
                Ok(at)
            }
            None => error(ErrorKind::InvalidInput, "a position before the start"),
        }
    }
}

impl Read for File {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        (&*self).read(out)
    }
}

impl Write for File {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        (&*self).write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for File {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        (&*self).seek(to)
    }
}

/// `tempfile::NamedTempFile`: a file under a name of its own, removed when
/// dropped unless it is given its real name.
pub(crate) struct NamedTempFile {
    path: PathBuf,
    /// `None` once it has its real name.
    file: Option<File>,
}

impl NamedTempFile {
    pub(crate) fn new_in(folder: impl AsRef<Path>) -> io::Result<Self> {
        let path = temporary_name(folder.as_ref());
        let file = Some(File::create_new(&path)?);
        Ok(Self { path, file })
    }
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
    pub(crate) fn as_file(&self) -> &File {
        self.file.as_ref().expect("a temporary file is open")
    }
    pub(crate) fn as_file_mut(&mut self) -> &mut File {
        self.file.as_mut().expect("a temporary file is open")
    }
    /// Give the file its name, in place of what has it.
    pub(crate) fn persist(mut self, to: impl AsRef<Path>) -> Result<File, PersistError> {
        match rename(&self.path, to) {
            Ok(()) => Ok(self.file.take().expect("a temporary file is open")),
            Err(error) => Err(PersistError { error, file: self }),
        }
    }
    /// Give the file its name unless the name is taken.
    pub(crate) fn persist_noclobber(self, to: impl AsRef<Path>) -> Result<File, PersistError> {
        if metadata(&to).is_ok() {
            let error = io::Error::new(ErrorKind::AlreadyExists, "the file exists");
            return Err(PersistError { error, file: self });
        }
        self.persist(to)
    }
    /// Close the file and keep its name, removed when the name is dropped.
    pub(crate) fn into_temp_path(mut self) -> TempPath {
        self.file = None;
        TempPath {
            path: self.path.clone(),
            keep: false,
        }
    }
}

/// `tempfile::PersistError`: why a file did not get its name, and the file,
/// which still has its temporary one.
pub(crate) struct PersistError {
    pub(crate) error: io::Error,
    pub(crate) file: NamedTempFile,
}

impl std::fmt::Debug for PersistError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PersistError({:?})", self.error)
    }
}

impl From<PersistError> for io::Error {
    fn from(failure: PersistError) -> Self {
        failure.error
    }
}

/// `tempfile::TempPath`: the name of a closed temporary file, removed when
/// dropped unless told otherwise.
pub(crate) struct TempPath {
    path: PathBuf,
    keep: bool,
}

impl TempPath {
    pub(crate) fn disable_cleanup(&mut self, keep: bool) {
        self.keep = keep;
    }
}

impl std::ops::Deref for TempPath {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempPath {
    fn drop(&mut self) {
        if !self.keep {
            let _ = remove_file(&self.path);
        }
    }
}

impl Write for NamedTempFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.as_file_mut().write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for NamedTempFile {
    fn drop(&mut self) {
        if self.file.is_some() {
            let _ = remove_file(&self.path);
        }
    }
}

/// `tempfile::TempDir`: a folder under a name of its own, removed with what
/// is in it when dropped.
pub(crate) struct TempDir(PathBuf);

impl TempDir {
    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
    /// Leave the folder where it is.
    pub(crate) fn keep(mut self) -> PathBuf {
        std::mem::take(&mut self.0)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        // Nothing is left of a folder that is kept.
        if self.0.has_root() {
            let _ = remove_dir_all(&self.0);
        }
    }
}

pub(crate) fn tempdir_in(folder: impl AsRef<Path>) -> io::Result<TempDir> {
    let path = temporary_name(folder.as_ref());
    create_dir(&path)?;
    Ok(TempDir(path))
}

/// How a temporary file's name starts. Changes to one are not noted: what
/// it holds is lost with the page until it has its real name.
const TEMPORARY: &str = ".tmp";

/// A name in `folder` that nothing has had since the page opened.
fn temporary_name(folder: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    normal(folder).join(format!("{TEMPORARY}{next:06}"))
}

#[cfg(test)]
#[path = "../../tests/memory_fs.rs"]
mod tests;
