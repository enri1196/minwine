//! The registry's NT side (M9 Task 19, D305 to D308): key objects, the
//! `\REGISTRY` namespace over the prefix store (D304) and hive files, the
//! key calls and change notification. The storage is `crates/registry`;
//! this module adds names, handles, access, links, WOW64 views and the
//! information classes, as native runs r3 to r6 measured them.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Weak};

use nt_types::NtStatus;
use registry::{HiveKind, KeyId, Store, Tree};

pub(crate) mod calls;
pub(crate) mod hivefile;
pub(crate) mod info;
pub(crate) mod notify;
pub(crate) mod path;
pub mod security;
pub(crate) mod wow64;

/// Which hive a key is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HiveRef {
    /// One of the prefix store's three hives (D304).
    Store(HiveKind),
    /// A hive file loaded by `NtLoadKey(Ex)` (D308), by mount index.
    Mount(u32),
}

/// What a key handle refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Node {
    /// `\REGISTRY`.
    Registry,
    /// `\REGISTRY\USER`.
    Users,
    /// `\REGISTRY\A`.
    Apps,
    /// A key of a hive.
    Key(HiveRef, KeyId),
}

/// A key object: what one open (and its duplicates) refers to.
#[derive(Debug)]
pub struct KeyObject {
    pub(crate) node: Node,
    /// Opened in the 32-bit view (`KEY_WOW64_32KEY`, D305): relative opens
    /// through it are in that view too.
    pub(crate) view32: bool,
    /// For a key opened in the 32-bit view: its 64-bit (logical) path
    /// within its hive, which relative opens extend.
    pub(crate) logical: Option<Vec<Vec<u16>>>,
    /// `KeySetHandleTagsInformation` (D305): the Win32 layer's marks.
    pub(crate) tags: AtomicU32,
    /// The notify block (D306).
    pub(crate) notify: Mutex<notify::Block>,
}

impl KeyObject {
    pub(crate) fn new(node: Node, view32: bool, logical: Option<Vec<Vec<u16>>>) -> Arc<KeyObject> {
        Arc::new(KeyObject {
            node,
            view32,
            logical,
            tags: AtomicU32::new(0),
            notify: Mutex::new(notify::Block::default()),
        })
    }

    pub(crate) fn tags(&self) -> u32 {
        self.tags.load(Ordering::Relaxed)
    }
}

/// A hive file loaded below `\REGISTRY\MACHINE`, `\REGISTRY\USER` or
/// `\REGISTRY\A` (D308).
#[derive(Debug)]
pub(crate) struct Mount {
    /// Where: `MACHINE`, `USER` or `A`.
    pub parent: MountParent,
    pub name: Vec<u16>,
    /// The root key's own name in the file.
    pub root_name: Vec<u16>,
    /// The base block's file name.
    pub file_name: Vec<u16>,
    pub tree: Tree,
    /// The hive file, held open while loaded (as Windows does), and its
    /// identity (device, inode), so a second load of it shares the hive.
    pub file: std::fs::File,
    pub id: (u64, u64),
    /// The regf minor version it was read in (written back the same).
    pub minor: u32,
    pub dirty: bool,
    /// An application hive loaded process-private (`REG_PROCESS_APPKEY`).
    pub exclusive: bool,
    /// Unload when the last handle in it closes (an application hive, or
    /// `NtUnloadKeyEx` with an event), then set `unload_event`.
    pub unload_when_idle: bool,
    pub unload_event: Option<crate::sync::SyncObject>,
    /// `NtReplaceKey`'s new file and old name, swapped at unload (D308).
    pub replace: Option<(std::fs::File, crate::NtPath)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MountParent {
    Machine,
    User,
    Apps,
}

/// The registry state of one process.
#[derive(Debug, Default)]
pub struct Registry {
    prefix: Option<PathBuf>,
    store: Option<Arc<Store>>,
    pub(crate) mounts: Vec<Option<Mount>>,
    /// Notify requests a change completed, to publish (D306).
    pub(crate) ready: Vec<(crate::pending::RequestId, NtStatus)>,
    /// Key objects with a notify block in use.
    pub(crate) watched: Vec<Weak<KeyObject>>,
    /// The last sequence of each store hive the notifier looked at.
    pub(crate) seen: [u64; 3],
    /// Set the first time a request is armed: the runtime starts the
    /// watcher thread (D306).
    pub(crate) watcher_wanted: bool,
}

/// The user name a store is created with when `minwine run` did not make
/// it (D304: the prefix's own set-up normally has).
const DEFAULT_USER: &str = "minwine";

/// A storage error as the status a key call returns (D305).
pub(crate) fn status(e: registry::Error) -> NtStatus {
    use registry::Error as E;
    match e {
        E::Corrupt(_) => NtStatus::REGISTRY_CORRUPT,
        E::Io(_) => NtStatus::REGISTRY_IO_FAILED,
        E::KeyDeleted => NtStatus::KEY_DELETED,
        E::NotFound => NtStatus::OBJECT_NAME_NOT_FOUND,
        E::Exists => NtStatus::OBJECT_NAME_COLLISION,
        E::HasSubkeys => NtStatus::CANNOT_DELETE,
        E::CannotDelete => NtStatus::ACCESS_DENIED,
        E::ChildMustBeVolatile => NtStatus::CHILD_MUST_BE_VOLATILE,
        E::NameInvalid | E::TooDeep => NtStatus::INVALID_PARAMETER,
        E::TooLarge => NtStatus::INSUFFICIENT_RESOURCES,
    }
}

impl Registry {
    pub(crate) fn new(prefix: Option<PathBuf>) -> Registry {
        Registry { prefix, ..Registry::default() }
    }

    /// The prefix store, opened on first use (D304).
    pub(crate) fn store(&mut self) -> Result<Arc<Store>, NtStatus> {
        if let Some(s) = &self.store {
            return Ok(s.clone());
        }
        let prefix = self.prefix.clone().ok_or(NtStatus::REGISTRY_IO_FAILED)?;
        let s = Arc::new(Store::open(&prefix, DEFAULT_USER).map_err(status)?);
        self.seen = HiveKind::ALL.map(|k| s.hive(k).sequence().unwrap_or(0));
        self.store = Some(s.clone());
        Ok(s)
    }

    pub(crate) fn opened_store(&self) -> Option<&Arc<Store>> {
        self.store.as_ref()
    }

    /// The prefix user's SID.
    pub(crate) fn sid(&mut self) -> Result<String, NtStatus> {
        Ok(self.store()?.sid().to_string())
    }

    /// The prefix machine's system UUID (D797), RFC 4122 order.
    pub(crate) fn system_uuid(&mut self) -> Result<[u8; 16], NtStatus> {
        Ok(self.store()?.system_uuid())
    }

    pub(crate) fn mount(&self, i: u32) -> Result<&Mount, NtStatus> {
        self.mounts.get(i as usize).and_then(Option::as_ref).ok_or(NtStatus::KEY_DELETED)
    }

    pub(crate) fn mount_mut(&mut self, i: u32) -> Result<&mut Mount, NtStatus> {
        self.mounts.get_mut(i as usize).and_then(Option::as_mut).ok_or(NtStatus::KEY_DELETED)
    }

    /// Run `f` on a hive's current tree.
    pub(crate) fn read<R>(&mut self, hive: HiveRef, f: impl FnOnce(&Tree) -> R) -> Result<R, NtStatus> {
        match hive {
            HiveRef::Store(k) => self.store()?.hive(k).read(f).map_err(status),
            HiveRef::Mount(i) => Ok(f(&self.mount(i)?.tree)),
        }
    }

    /// Commit `f`'s changes to a hive; the changes made are handed to
    /// notification (D306).
    pub(crate) fn write<R>(
        &mut self,
        hive: HiveRef,
        f: impl FnOnce(&mut registry::Txn<'_>) -> Result<R, registry::Error>,
    ) -> Result<R, NtStatus> {
        match hive {
            HiveRef::Store(k) => {
                let store = self.store()?;
                let r = store.hive(k).write(f).map_err(status)?;
                Ok(r)
            }
            HiveRef::Mount(i) => {
                let m = self.mount_mut(i)?;
                let mut scratch = m.tree.clone();
                let mut txn = registry::Txn::new(&mut scratch, registry::filetime_now(), [0; 16]);
                let r = f(&mut txn);
                let changes = txn.changes().to_vec();
                let r = r.map_err(status)?;
                if !changes.is_empty() {
                    m.tree = scratch;
                    m.dirty = true;
                }
                self.mount_changes(i, &changes);
                Ok(r)
            }
        }
    }

    /// The NT name of a hive's root.
    pub(crate) fn hive_prefix(&mut self, hive: HiveRef) -> Result<String, NtStatus> {
        Ok(match hive {
            HiveRef::Store(k) => k.identity(&self.sid()?),
            HiveRef::Mount(i) => {
                let m = self.mount(i)?;
                let parent = match m.parent {
                    MountParent::Machine => r"\REGISTRY\MACHINE",
                    MountParent::User => r"\REGISTRY\USER",
                    MountParent::Apps => r"\REGISTRY\A",
                };
                format!(r"{parent}\{}", String::from_utf16_lossy(&m.name))
            }
        })
    }

    /// Components from `\REGISTRY` down to a hive's root, inclusive.
    pub(crate) fn hive_depth(&self, hive: HiveRef) -> u32 {
        match hive {
            HiveRef::Store(HiveKind::Machine) => 2,
            HiveRef::Store(_) => 3,
            HiveRef::Mount(i) => match self.mount(i).map(|m| m.parent) {
                Ok(MountParent::Machine) => 3,
                _ => 3,
            },
        }
    }

    /// A key object's full NT name, as `KeyNameInformation` and
    /// `ObjectNameInformation` report it (D305).
    pub(crate) fn key_name(&mut self, k: &KeyObject) -> Result<String, NtStatus> {
        match k.node {
            Node::Registry => Ok(r"\REGISTRY".into()),
            Node::Users => Ok(r"\REGISTRY\USER".into()),
            Node::Apps => Ok(r"\REGISTRY\A".into()),
            Node::Key(h, id) => {
                let mut name = self.hive_prefix(h)?;
                let path = self.read(h, |t| {
                    t.path(id).map(|p| p.iter().map(|c| String::from_utf16_lossy(c)).collect::<Vec<_>>())
                })?;
                for c in path.ok_or(NtStatus::KEY_DELETED)? {
                    name.push('\\');
                    name.push_str(&c);
                }
                Ok(name)
            }
        }
    }

    /// Flush a hive (`NtFlushKey`).
    pub(crate) fn flush(&mut self, hive: HiveRef) -> Result<(), NtStatus> {
        match hive {
            HiveRef::Store(k) => self.store()?.hive(k).flush().map_err(status),
            HiveRef::Mount(i) => crate::registry::calls::write_back(self, i),
        }
    }
}
