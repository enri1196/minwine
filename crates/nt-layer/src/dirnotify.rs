//! Directory change notifications (M9 Task 16, D297):
//! `NtNotifyChangeDirectoryFile(Ex)` over one inotify instance per watched
//! directory file object.
//!
//! The first call on a directory file object gives it a [`Watch`]: an
//! inotify instance, a watch on the directory and, for a subtree, one on
//! every subdirectory below it. Events are read without waiting and turned
//! into `FILE_NOTIFY_INFORMATION` records in the watch's buffer, whose size
//! is the first call's length. A request takes the records when they fit, an
//! overflow outcome (`STATUS_NOTIFY_ENUM_DIR`, no bytes) when they do not,
//! and otherwise waits: on the reactor for an asynchronous file object (a
//! readiness request, as D284's pipe reads), on the calling thread for a
//! synchronous one.

use std::collections::{HashMap, HashSet};
use std::mem::offset_of;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use guest_mem::to_bytes;
use nt_types::abi::{FileNotifyExtendedInformation, FileNotifyInformation};
use nt_types::file::{access as acc, notify as n, options as opt};
use nt_types::{Handle, NtStatus};
use sys::notify::{InotifyEvent, mask as m};

use crate::files::Prepared;
use crate::handles::{FileObject, Object};
use crate::{CallCtx, NtLayer, pending};

/// The largest buffer a watch keeps (D297): a longer first call's length is
/// cut to it.
pub const MAX_BUFFER: usize = 1 << 20;

/// How often a synchronous request waiting on another thread looks for its
/// handle's close (D297).
const CLOSE_RECHECK: Duration = Duration::from_millis(50);

/// How long a rename's second half may come after its first (`inotify(7)`: "a
/// timeout on the order of milliseconds").
const RENAME_HALF: Duration = Duration::from_millis(5);

/// Names reported by a new subdirectory's scan that inotify may report
/// again; past this many the oldest are forgotten.
const MAX_SCANNED: usize = 4096;

/// A directory file object's watch (D297).
pub struct Watch {
    inotify: OwnedFd,
    /// Signalled when the executor's background read (D298) leaves an
    /// outcome; a waiting request polls it then instead of `inotify`.
    wake: OwnedFd,
    /// The executor reads `inotify` in the background (D298).
    background: AtomicBool,
    /// That executor and its watch's key, to stop it at the last close.
    reader: Mutex<Option<(Arc<dyn pending::Executor>, u64)>>,
    /// A descriptor of the watched directory, so `/proc/self/fd/<n>` names
    /// it for as long as the watch lives, wherever it is moved.
    dir: OwnedFd,
    /// The first call's filter, `WatchTree` and class (D297, D300).
    filter: u32,
    subtree: bool,
    class: u32,
    capacity: usize,
    /// The process's file-id table, for extended records (D300).
    ids: Option<crate::files::SharedIds>,
    /// Its file object's last handle closed.
    closed: AtomicBool,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    /// Watch descriptor to the host path below the watched directory
    /// (empty for the directory itself), components joined by `/`.
    dirs: HashMap<i32, Vec<u8>>,
    root: i32,
    /// The records, each at a multiple of 4 bytes.
    buffer: Vec<u8>,
    /// Where the last record starts.
    last: Option<usize>,
    /// The next completion is the overflow outcome.
    overflow: bool,
    /// The watched directory is gone from the host.
    gone: bool,
    /// The watch on the watched directory's parent and the directory's name
    /// there: Linux reports a directory's own removal only after its last
    /// descriptor closes, so its removal is seen in its parent (D298).
    parent: Option<(i32, Vec<u8>)>,
    /// Paths a new subdirectory's scan reported as added.
    scanned: HashSet<Vec<u8>>,
    /// The last record's action and name, for coalescing (D297).
    last_key: Option<(u32, Vec<u8>)>,
    /// Extended records (D300, D301): each name seen, with its file's
    /// metadata then, so a name that is gone still has its file id and its
    /// last known state.
    inodes: HashMap<Vec<u8>, Snapshot>,
}

/// A name's file as last seen: its metadata and its sparse flag (D301,
/// D302).
type Snapshot = (std::fs::Metadata, bool);

/// The file at `path` now, not following a symlink (D300, D302).
fn snapshot(path: &std::path::Path) -> Option<Snapshot> {
    let m = std::fs::symlink_metadata(path).ok()?;
    let sparse = m.is_file() && sys::fs::is_sparse_at(path);
    Some((m, sparse))
}

/// The most names a watch's inode cache keeps (D300).
const MAX_INODES: usize = 1 << 20;

/// Where an extended record's file is (D300).
#[derive(Clone, Copy)]
enum From<'a> {
    /// At this path below the watched directory now.
    At(&'a [u8]),
    /// Gone: its id and its last known state from the cache (D301).
    Gone,
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watch")
            .field("filter", &self.filter)
            .field("subtree", &self.subtree)
            .field("capacity", &self.capacity)
            .finish_non_exhaustive()
    }
}

/// What a waiting request polls: the wake descriptor while the executor
/// reads in the background (D298), else the inotify instance.
impl AsFd for Watch {
    fn as_fd(&self) -> BorrowedFd<'_> {
        if self.background.load(Ordering::Acquire) { self.wake.as_fd() } else { self.inotify.as_fd() }
    }
}

/// The inotify instance, for the executor's background read (D298).
struct Instance(Arc<Watch>);

impl AsFd for Instance {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.inotify.as_fd()
    }
}

impl pending::Readable for Watch {
    /// The background read (D298): records now, so a new subdirectory's
    /// watch exists before its contents change, and the buffer's size
    /// applies between calls as on Windows; a waiting request is woken
    /// when there is an outcome.
    fn readable(&self) -> bool {
        let mut st = self.lock();
        self.drain(&mut st);
        if st.overflow || !st.buffer.is_empty() || st.gone {
            let _ = sys::notify::signal(&self.wake);
        }
        !self.is_closed()
    }
}

/// What a watched change is, for the filter.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    /// A name came, went or was renamed: `FILE_NAME` or `DIR_NAME`.
    Name,
    /// `IN_MODIFY`: `SIZE` or `LAST_WRITE`.
    Data,
    /// `IN_ATTRIB`: attributes, times or security.
    Attributes,
}

const DATA_BITS: u32 = n::CHANGE_SIZE | n::CHANGE_LAST_WRITE;
const ATTRIBUTE_BITS: u32 = n::CHANGE_ATTRIBUTES
    | n::CHANGE_LAST_WRITE
    | n::CHANGE_LAST_ACCESS
    | n::CHANGE_CREATION
    | n::CHANGE_SECURITY
    | n::CHANGE_EA;

fn host_status(e: &std::io::Error) -> NtStatus {
    match e.raw_os_error() {
        Some(2 | 20) => NtStatus::DELETE_PENDING,
        Some(13 | 1) => NtStatus::ACCESS_DENIED,
        _ => NtStatus::INSUFFICIENT_RESOURCES,
    }
}

impl Watch {
    /// Watch the directory `dir` (D297): its own inotify instance, a watch
    /// on the directory and, for a subtree, on each subdirectory.
    pub fn new(dir: &std::fs::File, filter: u32, subtree: bool, length: usize) -> Result<Watch, NtStatus> {
        Self::with_class(dir, filter, subtree, length, n::CLASS_INFORMATION, None)
    }

    /// [`Watch::new`] for records of `class`; extended records (D300) need
    /// the file-id table.
    pub fn with_class(
        dir: &std::fs::File,
        filter: u32,
        subtree: bool,
        length: usize,
        class: u32,
        ids: Option<crate::files::SharedIds>,
    ) -> Result<Watch, NtStatus> {
        let inotify = sys::notify::inotify_nonblocking().map_err(|e| host_status(&e))?;
        let dir = OwnedFd::from(dir.try_clone().map_err(|e| host_status(&e))?);
        let w = Watch {
            inotify,
            wake: sys::notify::wake_eventfd().map_err(|e| host_status(&e))?,
            background: AtomicBool::new(false),
            reader: Mutex::new(None),
            dir,
            filter,
            subtree,
            class,
            capacity: length.min(MAX_BUFFER),
            ids: if class == n::CLASS_EXTENDED_INFORMATION { ids } else { None },
            closed: AtomicBool::new(false),
            state: Mutex::new(State::default()),
        };
        // The root through its descriptor's magic link, which must be
        // followed; the subdirectories with IN_DONT_FOLLOW.
        let root =
            sys::notify::watch(&w.inotify, &w.root_path(), w.mask() & !m::DONT_FOLLOW).map_err(|e| host_status(&e))?;
        let mut st = w.lock();
        st.root = root;
        st.dirs.insert(root, Vec::new());
        st.parent = w.watch_parent();
        if subtree {
            w.add_tree(&mut st, Vec::new(), false, false);
        } else if w.extended() {
            // The names already there, for their ids once gone (D300).
            w.cache_entries(&mut st, &[]);
        }
        drop(st);
        Ok(w)
    }

    /// Watch the parent for the directory's own removal (D298); `None` if
    /// it cannot be watched (the removal is then seen at the next look).
    fn watch_parent(&self) -> Option<(i32, Vec<u8>)> {
        use std::os::unix::ffi::OsStrExt;
        let target = std::fs::read_link(self.root_path()).ok()?;
        let name = target.file_name()?.as_bytes().to_vec();
        let mask = m::DELETE | m::MOVED_FROM | m::ONLYDIR | m::EXCL_UNLINK;
        let wd = sys::notify::watch(&self.inotify, &self.root_path().join(".."), mask).ok()?;
        Some((wd, name))
    }

    /// Has the watched directory been removed (no link left)?
    fn unlinked(&self) -> bool {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(self.root_path()).map_or(true, |m| m.nlink() == 0)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn root_path(&self) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}", self.dir.as_raw_fd()))
    }

    fn host_path(&self, rel: &[u8]) -> PathBuf {
        use std::os::unix::ffi::OsStrExt;
        let mut p = self.root_path();
        if !rel.is_empty() {
            p.push(std::ffi::OsStr::from_bytes(rel));
        }
        p
    }

    /// The inotify events the filter needs (D297), for every watch.
    fn mask(&self) -> u32 {
        let mut mask = m::CREATE
            | m::DELETE
            | m::MOVED_FROM
            | m::MOVED_TO
            | m::DELETE_SELF
            | m::ONLYDIR
            | m::DONT_FOLLOW
            | m::EXCL_UNLINK;
        if self.filter & DATA_BITS != 0 {
            mask |= m::MODIFY;
        }
        if self.filter & ATTRIBUTE_BITS != 0 {
            mask |= m::ATTRIB;
        }
        mask
    }

    /// The first call's filter and `WatchTree`.
    pub fn settings(&self) -> (u32, bool, usize) {
        (self.filter, self.subtree, self.capacity)
    }

    /// The first call's class (D300).
    pub fn class(&self) -> u32 {
        self.class
    }

    fn extended(&self) -> bool {
        self.ids.is_some()
    }

    /// Remember `rel`'s file as it is now: its device and inode (D300) and
    /// its metadata, the last known state a removal reports (D301).
    fn remember(&self, st: &mut State, rel: &[u8], s: &Snapshot) {
        if st.inodes.len() < MAX_INODES || st.inodes.contains_key(rel) {
            st.inodes.insert(rel.to_vec(), s.clone());
        }
    }

    /// Cache the entries of the directory at `rel` (D300's first walk).
    fn cache_entries(&self, st: &mut State, rel: &[u8]) {
        let Ok(entries) = std::fs::read_dir(self.host_path(rel)) else { return };
        for entry in entries.flatten() {
            use std::os::unix::ffi::OsStrExt;
            if let Ok(m) = entry.metadata() {
                let sparse = m.is_file() && sys::fs::is_sparse_at(&entry.path());
                self.remember(st, &join(rel, entry.file_name().as_bytes()), &(m, sparse));
            }
        }
    }

    /// The id of a host file in the shared table (D300); the table's lock
    /// is the last taken and is released here.
    fn file_id(&self, key: (u64, u64)) -> u64 {
        match &self.ids {
            Some(ids) => ids.lock().unwrap_or_else(|e| e.into_inner()).id_of(key),
            None => 0,
        }
    }

    /// Its file object's last handle closed: a waiting request ends with
    /// `STATUS_NOTIFY_CLEANUP`, and the background read stops.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let reader = self.reader.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((executor, key)) = reader {
            executor.unwatch(key);
        }
        let _ = sys::notify::signal(&self.wake);
    }

    /// Ask `executor` to read the instance in the background (D298); if it
    /// cannot, records are made only when requests look.
    fn read_in_background(self: &Arc<Self>, executor: &Arc<dyn pending::Executor>) {
        let instance: sys::uring::Holder = Arc::new(Instance(self.clone()));
        if let Ok(key) = executor.watch(instance, self.clone()) {
            self.background.store(true, Ordering::Release);
            *self.reader.lock().unwrap_or_else(|e| e.into_inner()) = Some((executor.clone(), key));
        }
    }

    /// Does the executor read it in the background (tests)?
    pub fn in_background(&self) -> bool {
        self.background.load(Ordering::Acquire)
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// How many directories are watched (tests).
    pub fn watched(&self) -> usize {
        self.lock().dirs.len()
    }

    /// Watch the directory at `rel` (unless it is the root) and, below it,
    /// every subdirectory; with `report`, each entry found is an added name
    /// (a new subdirectory's contents, D297's subtree-creation race).
    fn add_tree(&self, st: &mut State, rel: Vec<u8>, watch_self: bool, report: bool) {
        if watch_self {
            match sys::notify::watch(&self.inotify, &self.host_path(&rel), self.mask()) {
                Ok(wd) => {
                    st.dirs.insert(wd, rel.clone());
                }
                // Gone already, or replaced by a file: its own events say so.
                Err(e) if matches!(e.raw_os_error(), Some(2 | 20)) => return,
                // ENOSPC (max_user_watches), EACCES: coverage is lost, which
                // the next completion reports (D297).
                Err(_) => {
                    st.overflow = true;
                    return;
                }
            }
        }
        let Ok(entries) = std::fs::read_dir(self.host_path(&rel)) else { return };
        for entry in entries.flatten() {
            use std::os::unix::ffi::OsStrExt;
            let name = entry.file_name().as_bytes().to_vec();
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            let path = join(&rel, &name);
            if !report
                && self.extended()
                && let Ok(m) = entry.metadata()
            {
                let sparse = m.is_file() && sys::fs::is_sparse_at(&entry.path());
                self.remember(st, &path, &(m, sparse));
            }
            if report {
                self.emit(st, n::ACTION_ADDED, &path, is_dir, Change::Name, From::At(&path));
                if st.scanned.len() >= MAX_SCANNED {
                    st.scanned.clear();
                }
                st.scanned.insert(path.clone());
            }
            if is_dir {
                self.add_tree(st, path, true, report);
            }
        }
    }

    /// Stop watching `rel` and everything below it (moved out of the tree).
    fn remove_tree(&self, st: &mut State, rel: &[u8]) {
        let gone: Vec<i32> = st.dirs.iter().filter(|(_, p)| below(p, rel)).map(|(&wd, _)| wd).collect();
        for wd in gone {
            st.dirs.remove(&wd);
            let _ = sys::notify::unwatch(&self.inotify, wd);
        }
        st.inodes.retain(|p, _| !below(p, rel));
    }

    /// A directory moved within the tree: its watches keep their paths
    /// below the new name.
    fn move_tree(st: &mut State, from: &[u8], to: &[u8]) {
        let moved = |p: &[u8]| {
            let mut q = to.to_vec();
            q.extend_from_slice(&p[from.len()..]);
            q
        };
        for p in st.dirs.values_mut() {
            if below(p, from) {
                *p = moved(p);
            }
        }
        // The cache's names below it (D300); the directory's own name is
        // moved by its records.
        let below_from: Vec<Vec<u8>> =
            st.inodes.keys().filter(|p| below(p, from) && p.len() > from.len()).cloned().collect();
        for p in below_from {
            if let Some(v) = st.inodes.remove(&p) {
                st.inodes.insert(moved(&p), v);
            }
        }
    }

    /// Add the record of `action` on `rel` if the filter wants it (D297);
    /// an extended record (D300) describes the file `from` names.
    fn emit(&self, st: &mut State, action: u32, rel: &[u8], is_dir: bool, change: Change, from: From<'_>) {
        // Extended records: the file's state now, and the inode cache kept
        // whether or not a record is made (D300).
        let (meta, key) = if self.extended() {
            use std::os::unix::fs::MetadataExt;
            let now = match from {
                From::At(p) => snapshot(&self.host_path(p)),
                From::Gone => None,
            };
            match action {
                n::ACTION_REMOVED | n::ACTION_RENAMED_OLD_NAME => {}
                _ => {
                    if let Some(m) = &now {
                        self.remember(st, rel, m);
                    }
                }
            }
            // A file that is gone is described as it was last seen (D301).
            let meta = now.or_else(|| st.inodes.get(rel).cloned());
            if matches!(action, n::ACTION_REMOVED | n::ACTION_RENAMED_OLD_NAME) {
                st.inodes.remove(rel);
            }
            let key = meta.as_ref().map(|(m, _)| (m.dev(), m.ino()));
            (meta, key)
        } else {
            (None, None)
        };
        let wanted = match change {
            Change::Name => self.filter & if is_dir { n::CHANGE_DIR_NAME } else { n::CHANGE_FILE_NAME } != 0,
            Change::Data => self.filter & DATA_BITS != 0,
            Change::Attributes => self.filter & ATTRIBUTE_BITS != 0,
        };
        if !wanted || st.overflow {
            return;
        }
        // Names that cannot be Windows names are not listed (D298).
        let Some(name) = windows_path(rel) else { return };
        if action == n::ACTION_MODIFIED && st.last_key.as_ref().is_some_and(|(a, nm)| *a == action && *nm == name) {
            // The same modification again: one record (D297).
            return;
        }
        let record = if self.extended() {
            self.extended_record(action, rel, &name, meta.as_ref(), key)
        } else {
            let mut r =
                to_bytes(&FileNotifyInformation { next_entry_offset: 0, action, file_name_length: name.len() as u32 });
            r.extend_from_slice(&name);
            r
        };
        // Records start at a multiple of 4 (D297), extended ones of 8 (D300).
        let start = st.buffer.len().next_multiple_of(if self.extended() { 8 } else { 4 });
        if start + record.len() > self.capacity {
            st.overflow = true;
            st.buffer.clear();
            st.last = None;
            st.last_key = None;
            return;
        }
        st.buffer.resize(start, 0);
        if let Some(last) = st.last {
            // `NextEntryOffset`, where both record classes start.
            const NEXT: usize = offset_of!(FileNotifyInformation, next_entry_offset);
            const _: () = assert!(offset_of!(FileNotifyExtendedInformation, next_entry_offset) == NEXT);
            let at = last + NEXT;
            st.buffer[at..at + 4].copy_from_slice(&((start - last) as u32).to_le_bytes());
        }
        st.buffer.extend_from_slice(&record);
        st.last = Some(start);
        st.last_key = Some((action, name));
    }

    /// A `FILE_NOTIFY_EXTENDED_INFORMATION` record (D300): the times, sizes
    /// and attributes of `meta` (a gone file's last known state, D301; 0 if
    /// it was never seen), `FileId` from
    /// `key`, `ParentFileId` from a stat of the parent directory.
    fn extended_record(
        &self,
        action: u32,
        rel: &[u8],
        name: &[u8],
        meta: Option<&Snapshot>,
        key: Option<(u64, u64)>,
    ) -> Vec<u8> {
        use std::os::unix::fs::MetadataExt;
        let mut x = FileNotifyExtendedInformation { action, ..Default::default() };
        if let Some((m, sparse)) = meta {
            let m = &sys::fs::Stat::from(m);
            let [created, access, write, change] = crate::files::times(m);
            let (size, allocated) = crate::files::sizes(m, *sparse);
            x.creation_time = created as i64;
            x.last_modification_time = write as i64;
            x.last_change_time = change as i64;
            x.last_access_time = access as i64;
            x.allocated_length = allocated as i64;
            x.file_size = size as i64;
            x.file_attributes = crate::files::attributes(m, *sparse);
        }
        if let Some(k) = key {
            x.file_id = self.file_id(k) as i64;
        }
        let parent = rel.iter().rposition(|&c| c == b'/').map_or(&rel[..0], |i| &rel[..i]);
        if let Ok(p) = std::fs::metadata(self.host_path(parent)) {
            x.parent_file_id = self.file_id((p.dev(), p.ino())) as i64;
        }
        x.file_name_length = name.len() as u32;
        let mut r = to_bytes(&x);
        r.extend_from_slice(name);
        r
    }

    /// Read what inotify has queued, without waiting, into records.
    fn drain(&self, st: &mut State) {
        let mut events = Vec::new();
        loop {
            match sys::notify::read_events(&self.inotify, &mut events) {
                Ok(true) => continue,
                Ok(false) => break,
                Err(_) => {
                    st.overflow = true;
                    break;
                }
            }
        }
        // A rename's second half may not be queued yet: the host queues the
        // two one after the other, and a read can fall between them. Nothing
        // follows a move out of the tree, so the wait has an end.
        let until = Instant::now() + RENAME_HALF;
        while events.last().is_some_and(|e| e.mask & m::MOVED_FROM != 0) {
            let left = until.saturating_duration_since(Instant::now());
            if !sys::notify::wait_readable(&self.inotify, Some(left)).unwrap_or(false)
                || !sys::notify::read_events(&self.inotify, &mut events).unwrap_or(false)
            {
                break;
            }
        }
        let mut i = 0;
        while i < events.len() {
            let paired = self.event(st, &events[i], events.get(i + 1));
            i += if paired { 2 } else { 1 };
        }
    }

    /// One event; `true` if it was a rename that took `next` too.
    fn event(&self, st: &mut State, e: &InotifyEvent, next: Option<&InotifyEvent>) -> bool {
        if e.mask & m::Q_OVERFLOW != 0 {
            st.overflow = true;
            st.buffer.clear();
            st.last = None;
            st.last_key = None;
            return false;
        }
        if e.mask & m::IGNORED != 0 {
            if e.wd == st.root {
                st.gone = true;
            }
            st.dirs.remove(&e.wd);
            return false;
        }
        if e.wd == st.root && e.mask & (m::DELETE_SELF | m::UNMOUNT) != 0 {
            st.gone = true;
            return false;
        }
        if let Some((parent, name)) = &st.parent
            && e.wd == *parent
        {
            if e.mask & (m::DELETE | m::MOVED_FROM) != 0 && e.name == *name && self.unlinked() {
                st.gone = true;
            }
            return false;
        }
        // Changes to a watched directory itself are reported by its parent's
        // watch, with its name (D297).
        if e.name.is_empty() {
            return false;
        }
        let Some(dir) = st.dirs.get(&e.wd) else { return false };
        let rel = join(dir, &e.name);
        let is_dir = e.mask & m::ISDIR != 0;
        if e.mask & m::CREATE != 0 {
            if st.scanned.remove(&rel) {
                // A new subdirectory's scan reported it already.
                return false;
            }
            self.emit(st, n::ACTION_ADDED, &rel, is_dir, Change::Name, From::At(&rel));
            if is_dir && self.subtree {
                self.add_tree(st, rel, true, true);
            }
        } else if e.mask & m::DELETE != 0 {
            self.emit(st, n::ACTION_REMOVED, &rel, is_dir, Change::Name, From::Gone);
        } else if e.mask & m::MOVED_FROM != 0 {
            if let Some(to) = next.filter(|t| t.mask & m::MOVED_TO != 0 && t.cookie == e.cookie)
                && let Some(to_dir) = st.dirs.get(&to.wd)
            {
                let to_rel = join(to_dir, &to.name);
                if to.wd == e.wd {
                    // A rename within one directory: a pair (D297).
                    self.emit(st, n::ACTION_RENAMED_OLD_NAME, &rel, is_dir, Change::Name, From::At(&to_rel));
                    self.emit(st, n::ACTION_RENAMED_NEW_NAME, &to_rel, is_dir, Change::Name, From::At(&to_rel));
                } else {
                    // A move between two directories of the watched tree:
                    // removed, then added, as Windows reports it (D299).
                    self.emit(st, n::ACTION_REMOVED, &rel, is_dir, Change::Name, From::At(&to_rel));
                    self.emit(st, n::ACTION_ADDED, &to_rel, is_dir, Change::Name, From::At(&to_rel));
                }
                if is_dir && self.subtree {
                    Self::move_tree(st, &rel, &to_rel);
                }
                return true;
            }
            // Moved out of the watched tree.
            self.emit(st, n::ACTION_REMOVED, &rel, is_dir, Change::Name, From::Gone);
            if is_dir && self.subtree {
                self.remove_tree(st, &rel);
            }
        } else if e.mask & m::MOVED_TO != 0 {
            // Moved in from outside the watched tree: only its own name.
            self.emit(st, n::ACTION_ADDED, &rel, is_dir, Change::Name, From::At(&rel));
            if is_dir && self.subtree {
                self.add_tree(st, rel, true, false);
            }
        } else if e.mask & m::MODIFY != 0 {
            self.emit(st, n::ACTION_MODIFIED, &rel, is_dir, Change::Data, From::At(&rel));
        } else if e.mask & m::ATTRIB != 0 {
            self.emit(st, n::ACTION_MODIFIED, &rel, is_dir, Change::Attributes, From::At(&rel));
        }
        false
    }

    /// Read what is queued and take the outcome a request of `length` bytes
    /// gets now, if any (D297): the records if they fit, the overflow
    /// outcome, or `STATUS_DELETE_PENDING` once the directory is gone.
    /// Never waits.
    pub fn take(&self, length: usize) -> Option<(pending::IoResult, Vec<u8>)> {
        let mut st = self.lock();
        self.drain(&mut st);
        // What is here is taken now: no poller should wake for it again.
        let _ = sys::notify::drain(&self.wake);
        if st.overflow {
            st.overflow = false;
            st.buffer.clear();
            st.last = None;
            st.last_key = None;
            return Some((Ok((NtStatus::NOTIFY_ENUM_DIR, 0)), Vec::new()));
        }
        if !st.buffer.is_empty() {
            let data = std::mem::take(&mut st.buffer);
            st.last = None;
            st.last_key = None;
            if data.len() > length {
                return Some((Ok((NtStatus::NOTIFY_ENUM_DIR, 0)), Vec::new()));
            }
            return Some((Ok((NtStatus::SUCCESS, data.len() as u64)), data));
        }
        if st.gone || self.unlinked() {
            st.gone = true;
            return Some((Err(NtStatus::DELETE_PENDING), Vec::new()));
        }
        None
    }

    /// A synchronous request (D297): wait on the calling thread, without the
    /// NT-layer lock, until there is an outcome or the handle closes.
    pub fn blocking(&self, length: usize) -> (pending::IoResult, Vec<u8>) {
        loop {
            if let Some(outcome) = self.take(length) {
                return outcome;
            }
            if self.is_closed() {
                return (Ok((NtStatus::NOTIFY_CLEANUP, 0)), Vec::new());
            }
            let _ = sys::notify::wait_readable(self.as_fd(), Some(CLOSE_RECHECK));
        }
    }
}

/// Is `p` the path `rel` or below it?
fn below(p: &[u8], rel: &[u8]) -> bool {
    p.starts_with(rel) && (p.len() == rel.len() || p.get(rel.len()) == Some(&b'/'))
}

fn join(dir: &[u8], name: &[u8]) -> Vec<u8> {
    let mut p = dir.to_vec();
    if !p.is_empty() {
        p.push(b'/');
    }
    p.extend_from_slice(name);
    p
}

/// The UTF-16LE bytes of a record's name: the host path's components, each
/// a Windows name, joined by `\`. `None` if one cannot be a Windows name.
fn windows_path(rel: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(rel.len() * 2);
    for (i, c) in rel.split(|&b| b == b'/').enumerate() {
        let s = crate::vfs::windows_name(c)?;
        if i > 0 {
            out.extend_from_slice(&u16::to_le_bytes(b'\\' as u16));
        }
        out.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
    }
    Some(out)
}

/// The watch of `f`, made by this first call (D297), or the one an earlier
/// call made, whose filter and subtree stay.
#[allow(clippy::too_many_arguments)]
fn watch_of(
    f: &FileObject,
    filter: u32,
    subtree: bool,
    length: usize,
    class: u32,
    ids: &crate::files::SharedIds,
    executor: Option<&Arc<dyn pending::Executor>>,
) -> Result<Arc<Watch>, NtStatus> {
    let mut slot = f.watch.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(w) = slot.as_ref() {
        // The first call's class stays; another class is refused (D300).
        if w.class() != class {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        return Ok(w.clone());
    }
    let w = Arc::new(Watch::with_class(&f.file, filter, subtree, length, class, Some(ids.clone()))?);
    if let Some(executor) = executor {
        w.read_in_background(executor);
    }
    *slot = Some(w.clone());
    Ok(w)
}

/// The watch's inotify descriptor, for the reactor's readiness poll.
pub fn holder(f: &FileObject) -> Option<sys::uring::Holder> {
    let w = f.watch.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    Some(w)
}

/// A readiness request's outcome once the descriptor is readable, or
/// `None` to wait again. Never blocks; called on the reactor thread
/// without the NT-layer lock.
pub fn poll_ready(f: &FileObject, length: usize) -> Option<(pending::IoResult, Vec<u8>)> {
    let w = f.watch.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    w.take(length)
}

/// The blocking executor's notify request (a synchronous file object).
pub(crate) fn blocking(f: &FileObject, length: usize) -> (pending::IoResult, Vec<u8>) {
    // Not under the slot's lock: the close takes it to end this wait.
    let watch = f.watch.lock().unwrap_or_else(|e| e.into_inner()).clone();
    match watch {
        Some(w) => w.blocking(length),
        None => (Err(NtStatus::INVALID_PARAMETER), Vec::new()),
    }
}

/// The last handle of `f` closed: its watch's waiting requests end with
/// `STATUS_NOTIFY_CLEANUP` (D297).
pub(crate) fn closing(f: &FileObject) {
    if let Some(w) = f.watch.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        w.close();
    }
}

/// A cancelled notify request of a file object whose last handle closed
/// ends with `STATUS_NOTIFY_CLEANUP`, not `STATUS_CANCELLED` (D297).
pub(crate) fn completion_result(f: &FileObject, result: pending::IoResult) -> pending::IoResult {
    let closed = f.watch.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|w| w.is_closed());
    match result {
        Err(NtStatus::CANCELLED) if closed => Ok((NtStatus::NOTIFY_CLEANUP, 0)),
        r => r,
    }
}

/// `NtNotifyChangeDirectoryFile(Ex)` (D297): the checks, the watch, then the
/// outcome now, a request on the reactor, or one on the calling thread.
#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare(
    b: &mut NtLayer,
    ctx: &CallCtx,
    file: Handle,
    notify: nt_abi::IoNotify,
    io_status: guest_mem::GuestPtr<nt_abi::IoStatusBlock>,
    buffer: u64,
    length: u32,
    filter: u32,
    watch_tree: bool,
    class: u32,
) -> Result<Prepared, NtStatus> {
    // DirectoryNotifyInformation and, since D300, the extended class.
    if !matches!(class, n::CLASS_INFORMATION | n::CLASS_EXTENDED_INFORMATION) {
        return Err(NtStatus::INVALID_INFO_CLASS);
    }
    if file.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let (access, object) = b.handles.get(file).map(|e| (e.access, e.object.clone()))?;
    let f = match &object {
        Object::File(f) => f.clone(),
        Object::StdStream(_)
        | Object::NullDevice(_)
        | Object::NamedPipeRoot(_)
        | Object::CngDevice(_)
        | Object::Console(_) => {
            return Err(NtStatus::INVALID_DEVICE_REQUEST);
        }
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    };
    if !f.is_dir || f.pipe.is_some() {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if access.0 & acc::FILE_LIST_DIRECTORY == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    if filter == 0 || filter & !n::VALID_MASK != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let event = match notify.event {
        Handle::NULL => None,
        h => {
            Some(crate::waits::sync_of(b, h, nt_abi::SyncKind::Event, nt_types::sync::event::MODIFY_STATE)?.obj.clone())
        }
    };
    let mode = if f.mode & (opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT) == 0 {
        pending::Mode::Asynchronous
    } else {
        pending::Mode::Synchronous
    };
    let apc = (notify.apc_routine != 0)
        .then_some(pending::ApcDescriptor { routine: notify.apc_routine, context: notify.apc_context });
    if apc.is_some() && f.completion.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let port = if apc.is_none() && notify.apc_context != 0 {
        f.completion.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|a| pending::PortAssociation {
            port: a.port.clone(),
            key: a.key,
            context: notify.apc_context,
            skip_on_success: mode == pending::Mode::Asynchronous
                && f.completion_modes.load(Ordering::Relaxed)
                    & nt_types::file::completion_modes::SKIP_COMPLETION_PORT_ON_SUCCESS
                    != 0,
        })
    } else {
        None
    };
    let length = (length as usize).min(MAX_BUFFER);
    let executor = b.executor.clone();
    let watch = watch_of(&f, filter, watch_tree, length, class, &b.ids, executor.as_ref())?;
    let prepare = |cancellable| pending::Prepare {
        initiator: *ctx,
        file: object.clone(),
        access,
        mode,
        operation: pending::Operation::Notify { length },
        io_status: io_status.addr(),
        buffer,
        event: event.clone(),
        apc,
        port: port.clone(),
        cancellable,
    };
    // Recorded changes (or an overflow) complete the call before it
    // returns, on any file object (D297).
    if let Some((result, staging)) = watch.take(length) {
        let id = b.pending.prepare(prepare(false))?;
        let _job = b.submit_request(id);
        let c = pending::Completion { id, result, staging };
        return Ok(Prepared::Block(crate::files::done_op(b, object.clone(), access, c)));
    }
    if mode == pending::Mode::Synchronous {
        // It waits on the executor, where a cancel reaches it (D361); the
        // last close ends it STATUS_NOTIFY_CLEANUP as before (D297).
        if let Some(executor) = crate::files::wait_executor(b) {
            let waited = pending::Waited { close_cancels: true, file_event: true };
            return Ok(Prepared::Block(crate::files::waited_op(b, prepare(true), waited, f.clone(), executor)?));
        }
        let id = b.pending.prepare(prepare(false))?;
        let job = b.submit_request(id);
        return Ok(Prepared::Block(crate::files::job_op(b, object.clone(), access, job)));
    }
    // As every asynchronous request: no executor, no request (D257).
    let executor = executor.ok_or(NtStatus::NOT_SUPPORTED)?;
    executor.ready()?;
    let id = b.pending.prepare(prepare(true))?;
    let job = b.submit_request(id);
    match executor.submit(pending::AsyncJob { job, file: f.clone() }) {
        Ok(()) => {
            b.pending.pend(id).expect("a submitted request of an asynchronous file object");
            Ok(Prepared::Pending)
        }
        Err((_, status)) => {
            let c = pending::Completion { id, result: Err(status), staging: Vec::new() };
            let _ = b.complete_request(c, &mut pending::Recorder::default());
            Err(status)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nt_types::abi::Plain;

    /// A private directory, removed at the end.
    struct Scratch(PathBuf);
    impl Scratch {
        fn new(name: &str) -> Scratch {
            let p = std::env::temp_dir().join(format!("minwine-dirnotify-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Scratch(p)
        }
        fn watch(&self, filter: u32, subtree: bool, length: usize) -> Watch {
            Watch::new(&std::fs::File::open(&self.0).unwrap(), filter, subtree, length).unwrap()
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn names(data: &[u8]) -> Vec<(u32, String)> {
        let mut out = Vec::new();
        let mut off = 0;
        while off < data.len() {
            let r = FileNotifyInformation::read_from(&data[off..]).unwrap();
            let (next, action, len) = (r.next_entry_offset as usize, r.action, r.file_name_length as usize);
            let name = off + FileNotifyInformation::SIZE;
            let units: Vec<u16> =
                data[name..name + len].as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
            out.push((action, String::from_utf16(&units).unwrap()));
            if next == 0 {
                break;
            }
            off += next;
        }
        out
    }

    fn ev(wd: i32, mask: u32, cookie: u32, name: &str) -> InotifyEvent {
        InotifyEvent { wd, mask, cookie, name: name.as_bytes().to_vec() }
    }

    #[test]
    fn a_scanned_name_is_not_reported_again_by_its_own_create_event() {
        let s = Scratch::new("dedupe");
        let w = s.watch(n::CHANGE_FILE_NAME | n::CHANGE_DIR_NAME, true, 4096);
        std::fs::create_dir(s.0.join("d")).unwrap();
        std::fs::write(s.0.join("d/k"), b"").unwrap();
        let mut st = w.lock();
        let root = st.root;
        // The directory's create: its watch and its scan, which finds k.
        w.event(&mut st, &ev(root, m::CREATE | m::ISDIR, 0, "d"), None);
        let dwd = *st.dirs.iter().find(|(_, p)| p.as_slice() == b"d").unwrap().0;
        // inotify's own create of k, had the watch come first: not again.
        w.event(&mut st, &ev(dwd, m::CREATE, 0, "k"), None);
        let data = std::mem::take(&mut st.buffer);
        assert_eq!(names(&data), [(n::ACTION_ADDED, "d".into()), (n::ACTION_ADDED, r"d\k".into())]);
        assert!(st.scanned.is_empty());
    }

    #[test]
    fn a_queue_overflow_discards_the_records_and_invents_no_name() {
        let s = Scratch::new("qover");
        let w = s.watch(n::CHANGE_FILE_NAME, false, 4096);
        let mut st = w.lock();
        let root = st.root;
        w.event(&mut st, &ev(root, m::CREATE, 0, "a"), None);
        assert!(!st.buffer.is_empty());
        w.event(&mut st, &ev(-1, m::Q_OVERFLOW, 0, ""), None);
        assert!(st.overflow && st.buffer.is_empty());
        // Records after it are not kept until the overflow is taken.
        w.event(&mut st, &ev(root, m::CREATE, 0, "b"), None);
        assert!(st.buffer.is_empty());
        drop(st);
        assert_eq!(w.take(4096), Some((Ok((NtStatus::NOTIFY_ENUM_DIR, 0)), Vec::new())));
        assert_eq!(w.take(4096), None);
    }

    #[test]
    fn modifications_in_a_row_are_one_record_and_only_same_directory_renames_pair() {
        let s = Scratch::new("coalesce");
        let w = s.watch(n::CHANGE_FILE_NAME | n::CHANGE_LAST_WRITE, false, 4096);
        let mut st = w.lock();
        let root = st.root;
        for _ in 0..3 {
            w.event(&mut st, &ev(root, m::MODIFY, 0, "f"), None);
        }
        w.event(&mut st, &ev(root, m::MODIFY, 0, "g"), None);
        w.event(&mut st, &ev(root, m::MODIFY, 0, "f"), None);
        // A pair with another cookie next is not a pair: removed, added.
        let to = ev(root, m::MOVED_TO, 8, "y");
        assert!(!w.event(&mut st, &ev(root, m::MOVED_FROM, 7, "x"), Some(&to)));
        assert!(!w.event(&mut st, &to, None));
        let to = ev(root, m::MOVED_TO, 9, "q");
        assert!(w.event(&mut st, &ev(root, m::MOVED_FROM, 9, "p"), Some(&to)));
        // Between two directories of the tree: removed, then added (D299).
        st.dirs.insert(root + 100, b"sub".to_vec());
        let to = ev(root + 100, m::MOVED_TO, 10, "r");
        assert!(w.event(&mut st, &ev(root, m::MOVED_FROM, 10, "q"), Some(&to)));
        let data = std::mem::take(&mut st.buffer);
        assert_eq!(
            names(&data),
            [
                (n::ACTION_MODIFIED, "f".into()),
                (n::ACTION_MODIFIED, "g".into()),
                (n::ACTION_MODIFIED, "f".into()),
                (n::ACTION_REMOVED, "x".into()),
                (n::ACTION_ADDED, "y".into()),
                (n::ACTION_RENAMED_OLD_NAME, "p".into()),
                (n::ACTION_RENAMED_NEW_NAME, "q".into()),
                (n::ACTION_REMOVED, "q".into()),
                (n::ACTION_ADDED, r"sub\r".into()),
            ]
        );
    }

    #[test]
    fn names_that_cannot_be_windows_names_are_not_reported() {
        use std::os::unix::ffi::OsStrExt;
        let s = Scratch::new("names");
        let w = s.watch(n::CHANGE_FILE_NAME, false, 4096);
        std::fs::write(s.0.join(std::ffi::OsStr::from_bytes(b"bad\xff")), b"").unwrap();
        std::fs::write(s.0.join("a:b"), b"").unwrap();
        std::fs::write(s.0.join("ok"), b"").unwrap();
        let (r, data) = w.take(4096).unwrap();
        assert_eq!(r, Ok((NtStatus::SUCCESS, data.len() as u64)));
        assert_eq!(names(&data), [(n::ACTION_ADDED, "ok".into())]);
        assert_eq!(windows_path(b"a/b"), Some("a\\b".encode_utf16().flat_map(u16::to_le_bytes).collect()));
        assert!(below(b"a/b", b"a") && below(b"a", b"a") && !below(b"ab", b"a"));
        assert_eq!(join(b"", b"x"), b"x");
    }
}
