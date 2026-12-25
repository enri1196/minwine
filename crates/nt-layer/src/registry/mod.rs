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
    /// A device key kept in memory (D825, D845), by index in
    /// [`Registry`]'s device keys.
    Device(u32),
}

/// A key below `\REGISTRY\MACHINE\SYSTEM\CurrentControlSet` that the NT
/// layer serves from memory, read-only: a Plug and Play device's `Device
/// Parameters` key (D825; a monitor's holds its `EDID`, which can carry the
/// monitor's serial number) or a display adapter's class key (D845). It is
/// never written to the prefix, and `Debug` does not print the values'
/// data.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceKey {
    /// The key's path below `CurrentControlSet`:
    /// `Enum\DISPLAY\ABC1234\4&...&0&UID4352\Device Parameters`.
    pub path: String,
    /// Each value: name, type, data.
    pub values: Vec<(String, u32, Vec<u8>)>,
}

/// The last component of a monitor's key.
const DEVICE_PARAMETERS: &str = "Device Parameters";
/// The last component of NVIDIA's NGXCore service key.
const NGX_CORE: &str = "NGXCore";

/// What computes the device keys, until an open needs them (D1062).
struct DeviceSource(Box<ComputeDevices>);

type ComputeDevices = dyn FnOnce(&mut Registry) -> Vec<DeviceKey> + Send;

impl std::fmt::Debug for DeviceSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DeviceSource")
    }
}

impl std::fmt::Debug for DeviceKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let values: Vec<(&str, u32, usize)> = self.values.iter().map(|(n, t, d)| (n.as_str(), *t, d.len())).collect();
        f.debug_struct("DeviceKey").field("path", &self.path).field("values", &values).finish()
    }
}

impl DeviceKey {
    /// The key's full NT name.
    pub fn nt_name(&self) -> String {
        format!(r"\REGISTRY\MACHINE\SYSTEM\CurrentControlSet\{}", self.path)
    }

    /// Can `path`, below `CurrentControlSet`, name a device key: a monitor's
    /// `Device Parameters`, a display adapter's class key, or NVIDIA's
    /// `Services\nvlddmkm\NGXCore`? Any case.
    pub fn may_name(path: &str) -> bool {
        const DISPLAY_CLASS: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";
        let comps: Vec<&str> = path.split('\\').collect();
        let is = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
        match comps[..] {
            [e, d, _, _, leaf] => is(e, "Enum") && is(d, "DISPLAY") && is(leaf, DEVICE_PARAMETERS),
            [c, k, class, n] => {
                is(c, "Control") && is(k, "Class") && is(class, DISPLAY_CLASS) && Self::is_instance_number(n)
            }
            [s, d, leaf] => is(s, "Services") && is(d, "nvlddmkm") && is(leaf, NGX_CORE),
            _ => false,
        }
    }

    /// Can `leaf` be the last component of a name [`DeviceKey::may_name`]
    /// accepts?
    fn may_be_leaf(leaf: &str) -> bool {
        Self::is_instance_number(leaf)
            || leaf.eq_ignore_ascii_case(DEVICE_PARAMETERS)
            || leaf.eq_ignore_ascii_case(NGX_CORE)
    }

    /// `NNNN`.
    fn is_instance_number(s: &str) -> bool {
        s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit())
    }

    /// The last component of its path.
    fn leaf(&self) -> &str {
        self.path.rsplit('\\').next().unwrap_or("")
    }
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
    /// The devices' in-memory keys (D825): empty while `device_source` is
    /// set.
    pub(crate) devices: Vec<DeviceKey>,
    /// Computes `devices` at the first open of a name that can be a device
    /// key (D1062). A [`Node::Device`] exists only after that.
    device_source: Option<DeviceSource>,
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

    /// The bytes the registry takes: the files of the prefix's store and
    /// the loaded hives' (`GetSystemRegistryQuota`, D1112).
    pub(crate) fn used_bytes(&self) -> u64 {
        let dir = self.prefix.as_ref().and_then(|p| std::fs::read_dir(p.join("registry")).ok());
        let store = dir.into_iter().flatten().flatten().filter_map(|e| e.metadata().ok());
        let loaded = self.mounts.iter().flatten().filter_map(|m| m.file.metadata().ok());
        store.chain(loaded).filter(|m| m.is_file()).map(|m| m.len()).sum()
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

    /// The values of the prefix key `HKLM\<path>` (name, type, data), in
    /// creation order; none when the key or the store is absent. For the
    /// runtime's prefix settings (D846).
    pub fn machine_values(&mut self, path: &[&str]) -> Vec<(String, u32, Vec<u8>)> {
        let comps: Vec<Vec<u16>> = path.iter().map(|c| c.encode_utf16().collect()).collect();
        let comps: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
        let read = self.read(HiveRef::Store(HiveKind::Machine), |t| {
            let key = t.key(t.lookup(registry::tree::ROOT, &comps)?)?;
            Some(key.values().iter().map(|v| (String::from_utf16_lossy(&v.name), v.ty, v.data.clone())).collect())
        });
        read.ok().flatten().unwrap_or_default()
    }

    /// Serve the device keys `keys` returns. It runs once, at the first open
    /// of a name that can be one ([`DeviceKey::may_name`], which every key it
    /// returns must satisfy), so a process that opens none pays nothing for
    /// them (D1062). It may read the prefix ([`Registry::machine_values`]).
    pub(crate) fn set_device_keys(&mut self, keys: impl FnOnce(&mut Registry) -> Vec<DeviceKey> + Send + 'static) {
        self.devices = Vec::new();
        self.device_source = Some(DeviceSource(Box::new(keys)));
    }

    /// The device key `name` names (relative to `root`, else absolute):
    /// `\REGISTRY\MACHINE\SYSTEM`, then `CurrentControlSet` or a
    /// `ControlSetNNN`, then the key's path, in any case (D825, D845).
    pub(crate) fn device_at(&mut self, root: Option<&KeyObject>, name: &[u16]) -> Option<u32> {
        let last = String::from_utf16(name.rsplit(|&c| c == b'\\' as u16).find(|c| !c.is_empty())?).ok()?;
        // Most opens name no device key: only those whose last component
        // is a device key's go on to the full name.
        let computed = self.device_source.is_none();
        let known = match computed {
            true => self.devices.iter().any(|d| d.leaf().eq_ignore_ascii_case(&last)),
            false => DeviceKey::may_be_leaf(&last),
        };
        if !known {
            return None;
        }
        let mut full = match root {
            Some(r) => self.key_name(r).ok()?,
            None => String::new(),
        };
        full.push('\\');
        full.push_str(&String::from_utf16(name).ok()?);
        let comps: Vec<String> = full.split('\\').filter(|c| !c.is_empty()).map(str::to_ascii_uppercase).collect();
        let [registry, machine, system, set, rest @ ..] = &comps[..] else { return None };
        if (registry, machine, system) != (&"REGISTRY".into(), &"MACHINE".into(), &"SYSTEM".into())
            || !(set == "CURRENTCONTROLSET"
                || set
                    .strip_prefix("CONTROLSET")
                    .is_some_and(|n| n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit())))
        {
            return None;
        }
        let rest = rest.join("\\");
        if !computed && !DeviceKey::may_name(&rest) {
            return None;
        }
        // Taken before it runs: nothing it does can start it again.
        if let Some(DeviceSource(keys)) = self.device_source.take() {
            self.devices = keys(self);
            debug_assert!(self.devices.iter().all(|d| DeviceKey::may_name(&d.path)), "{:?}", self.devices);
        }
        self.devices.iter().position(|d| d.path.to_ascii_uppercase() == rest).map(|i| i as u32)
    }

    /// A key object's full NT name, as `KeyNameInformation` and
    /// `ObjectNameInformation` report it (D305).
    pub(crate) fn key_name(&mut self, k: &KeyObject) -> Result<String, NtStatus> {
        match k.node {
            Node::Registry => Ok(r"\REGISTRY".into()),
            Node::Users => Ok(r"\REGISTRY\USER".into()),
            Node::Apps => Ok(r"\REGISTRY\A".into()),
            Node::Device(i) => self.devices.get(i as usize).map(DeviceKey::nt_name).ok_or(NtStatus::KEY_DELETED),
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
