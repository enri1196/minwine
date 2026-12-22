//! The prefix share catalog (M9 Task 15 step 4; D292, D293, D294, D295).
//!
//! Every process of a prefix records each open of a file or directory of the
//! drives in `<prefix>/share-catalog`, a file all of them map shared: an
//! entry per file (device, inode), a record per open file object (its needs,
//! its share, its delete-on-close and POSIX-delete flags, its process). The
//! share check of an open (D292 rules 1 to 4), the delete-pending state
//! (rules 5 to 9) and the replace check of a rename (rule 12) read and change
//! it under its one robust mutex, so they hold across processes and
//! independent roots exactly as within a process.
//!
//! A member holds an open-file-description lock on its slot's liveness byte
//! through a private description of the file; the kernel drops it when the
//! member dies, and whoever meets the member's records then sweeps them as
//! closes would (D293, D295). The catalog lock is taken under the NT-layer
//! lock (D294 point 2); nothing waits under it.

use std::ffi::OsStr;
use std::fs::File;
use std::mem::{offset_of, size_of};
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{FileExt, MetadataExt};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use nt_types::NtStatus;
use nt_types::abi::Plain;
use nt_types::file::{access as acc, share as sh};
use sys::shm::SharedMap;

use crate::handles::HostName;

/// Capacities per prefix (D294 point 1).
pub const PROCS: u32 = 1024;
pub const FILES: u32 = 16_384;
pub const RECORDS: u32 = 65_536;
pub const NAMES: u32 = 1024;
pub const NAME_SIZE: usize = 1024;

const MAGIC: u64 = u64::from_le_bytes(*b"MWSHARE1");
const VERSION: u32 = 1;

nt_types::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// The catalog's identity, the first 32 bytes of its header: what a
    /// joining process reads from the file before it maps it (D294 point
    /// 4).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct ShareIdentity {
        magic: u64 = 0,
        version: u32 = 8,
        procs: u32 = 12,
        files: u32 = 16,
        records: u32 = 20,
        names: u32 = 24,
        name_size: u32 = 28,
    }
}

nt_types::abi_struct! {
    #[layout(size = 4096, no_padding)]
    /// The catalog's header (D293, D704): its identity, where the next free
    /// record is looked for first, and its lock.
    #[repr(C)]
    struct ShareHeader {
        identity: ShareIdentity = 0,
        next_record: u32 = 32,
        _r0: [u8; 28] = 36,
        /// `sys::shm`'s process-shared robust mutex (a `pthread_mutex_t`).
        lock: [u8; 64] = 64,
        _r1: [u8; 3968] = 128,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// A process slot: state, generation, host pid.
    #[repr(C)]
    struct ShareProc {
        state: u32 = 0,
        generation: u32 = 4,
        pid: u32 = 8,
        _r0: u32 = 12,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// A file entry: flags (`E_*`), the head of its record list (index +
    /// 1), its identity, its name slot (index + 1).
    #[repr(C)]
    struct ShareFile {
        flags: u32 = 0,
        head: u32 = 4,
        dev: u64 = 8,
        ino: u64 = 16,
        name: u32 = 24,
        _r0: u32 = 28,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// A record: flags (`R_*`), its process slot, its file entry, the next
    /// record of the entry (index + 1).
    #[repr(C)]
    struct ShareRecord {
        flags: u32 = 0,
        proc: u32 = 4,
        file: u32 = 8,
        next: u32 = 12,
    }
}

nt_types::abi_struct! {
    #[layout(size = 2_641_920, no_padding)]
    /// The whole catalog file (D293, D704), as every process of the prefix
    /// maps it: the header, then [`PROCS`] process slots, [`FILES`] file
    /// entries, [`RECORDS`] records and [`NAMES`] name slots of
    /// [`NAME_SIZE`] bytes. Never a Rust value or reference: its offsets
    /// address `SharedMap`'s atomic words. A different offset or capacity
    /// needs a new [`VERSION`] (D688 rule 11).
    #[repr(C)]
    struct ShareCatalog {
        header: ShareHeader = 0,
        procs: [ShareProc; PROCS as usize] = 4096,
        files: [ShareFile; FILES as usize] = 20480,
        records: [ShareRecord; RECORDS as usize] = 544_768,
        names: [[u8; NAME_SIZE]; NAMES as usize] = 1_593_344,
    }
}

// The header.
const H_MAGIC: usize = offset_of!(ShareCatalog, header.identity.magic);
const H_VERSION: usize = offset_of!(ShareCatalog, header.identity.version);
const H_PROCS: usize = offset_of!(ShareCatalog, header.identity.procs);
const H_FILES: usize = offset_of!(ShareCatalog, header.identity.files);
const H_RECORDS: usize = offset_of!(ShareCatalog, header.identity.records);
const H_NAMES: usize = offset_of!(ShareCatalog, header.identity.names);
const H_NAME_SIZE: usize = offset_of!(ShareCatalog, header.identity.name_size);
/// Where the next free record is looked for first.
const H_NEXT_RECORD: usize = offset_of!(ShareCatalog, header.next_record);
const H_LOCK: usize = offset_of!(ShareCatalog, header.lock);

// Process slots: state, generation, host pid.
const P_BASE: usize = offset_of!(ShareCatalog, procs);
const P_SIZE: usize = size_of::<ShareProc>();
const P_STATE: usize = offset_of!(ShareProc, state);
const P_GEN: usize = offset_of!(ShareProc, generation);
const P_PID: usize = offset_of!(ShareProc, pid);

// File entries: flags, the head of the record list, the identity, the name.
const F_BASE: usize = offset_of!(ShareCatalog, files);
const F_SIZE: usize = size_of::<ShareFile>();
const F_FLAGS: usize = offset_of!(ShareFile, flags);
const F_HEAD: usize = offset_of!(ShareFile, head);
const F_DEV: usize = offset_of!(ShareFile, dev);
const F_INO: usize = offset_of!(ShareFile, ino);
const F_NAME: usize = offset_of!(ShareFile, name);

// Records: flags, process slot, file entry, next record of the entry.
const R_BASE: usize = offset_of!(ShareCatalog, records);
const R_SIZE: usize = size_of::<ShareRecord>();
const R_FLAGS: usize = offset_of!(ShareRecord, flags);
const R_PROC: usize = offset_of!(ShareRecord, proc);
const R_FILE: usize = offset_of!(ShareRecord, file);
const R_NEXT: usize = offset_of!(ShareRecord, next);

const N_BASE: usize = offset_of!(ShareCatalog, names);
/// The catalog file's length.
pub const LEN: usize = size_of::<ShareCatalog>();

/// Liveness bytes, far past the end of the file (OFD locks need no data).
const LIVENESS: u64 = 1 << 40;
/// The byte whose lock serializes the header's initialization.
const INIT_BYTE: u64 = 0;

// Entry flags.
const E_USED: u32 = 1;
/// The classic disposition is set (D292 rule 7).
const E_DISP: u32 = 2;
/// A delete-on-close file object closed (rule 6).
const E_DOC: u32 = 4;
/// A POSIX disposition is set and its setter is open (rule 8).
const E_POSIX: u32 = 8;
const E_PENDING: u32 = E_DISP | E_DOC | E_POSIX;

// Record flags: live, the needs (bits 1 to 3), the share (bits 4 to 6).
const R_LIVE: u32 = 1;
const R_DOC: u32 = 1 << 8;
const R_POSIX: u32 = 1 << 9;
/// An image section of the file, or a view of one, in the record's process
/// (D445). It needs nothing of the share, so share checks pass it by; it
/// refuses opens for write and deletes instead (`MmFlushImageSection`).
const R_IMAGE: u32 = 1 << 10;

/// What an open needs of the others' share (D292 rule 1): read or execute,
/// write or append, delete, as `FILE_SHARE_*` bits. 0 for an attribute-only
/// open, which takes no part (rule 2).
pub fn needs(access: u32) -> u32 {
    (u32::from(access & (acc::FILE_READ_DATA | acc::FILE_EXECUTE) != 0) * sh::READ)
        | (u32::from(access & (acc::FILE_WRITE_DATA | acc::FILE_APPEND_DATA) != 0) * sh::WRITE)
        | (u32::from(access & acc::DELETE != 0) * sh::DELETE)
}

/// Do two opens refuse each other (rule 1)?
fn conflicts(need: u32, share: u32, other_need: u32, other_share: u32) -> bool {
    need != 0 && other_need != 0 && (need & !other_share != 0 || other_need & !share != 0)
}

fn home((dev, ino): (u64, u64)) -> u32 {
    let h = (dev.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ ino).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    ((h >> 32) % FILES as u64) as u32
}

/// The absolute host path of a name a file object keeps (D295).
pub fn host_path(h: &HostName) -> Option<Vec<u8>> {
    let dir = std::fs::read_link(format!("/proc/self/fd/{}", h.parent.as_raw_fd())).ok()?;
    let mut p = dir.into_os_string().into_vec();
    if p.last() != Some(&b'/') {
        p.push(b'/');
    }
    p.extend_from_slice(&h.name);
    Some(p)
}

/// Why an open was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    Status(NtStatus),
    /// A pending delete left by a dead process was carried out: the name is
    /// gone, and the open is tried again (D295).
    Gone,
}

impl From<NtStatus> for Refused {
    fn from(s: NtStatus) -> Self {
        Refused::Status(s)
    }
}

/// This process's membership of its prefix's catalog.
#[derive(Debug)]
pub struct Catalog {
    map: SharedMap,
    /// The file's own description: it holds no lock, so it sees everyone's.
    file: File,
    /// This member's description: the write lock on its liveness byte.
    mine: OwnedFd,
    slot: u32,
    /// The member left (process exit): its records are gone.
    left: AtomicBool,
    /// This process's delete events (D872): bumped under the catalog lock
    /// when a delete disposition is set or cleared, a delete-on-close file
    /// object closes, or a pending delete unlinks a name. Process-local,
    /// not in the shared map.
    events: AtomicU64,
    /// This process's live records (D1067), changed under the catalog lock:
    /// never less than there are, so its leave stops at the last one.
    records: AtomicU32,
}

fn not_ready<E>(_: E) -> NtStatus {
    NtStatus::DEVICE_NOT_READY
}

/// Make the header if no process has (D293): under the lock of byte 0,
/// the magic last. Others wait for it, at most 1 s.
fn init(file: &File) -> Result<(), NtStatus> {
    let start = Instant::now();
    let mut guard: Option<OwnedFd> = None;
    loop {
        let len = file.metadata().map_err(not_ready)?.len();
        let mut head = [0u8; ShareIdentity::SIZE];
        if len >= ShareIdentity::SIZE as u64 {
            file.read_exact_at(&mut head, offset_of!(ShareHeader, identity) as u64).map_err(not_ready)?;
        }
        let id = ShareIdentity::read_from(&head).expect("the identity's bytes");
        if id.magic == MAGIC {
            let same = len == LEN as u64
                && id.version == VERSION
                && id.procs == PROCS
                && id.files == FILES
                && id.records == RECORDS
                && id.names == NAMES
                && id.name_size == NAME_SIZE as u32;
            return if same { Ok(()) } else { Err(NtStatus::DEVICE_NOT_READY) };
        }
        if id.magic != 0 {
            // A catalog of another layout (D294 point 4).
            return Err(NtStatus::DEVICE_NOT_READY);
        }
        let g = match &guard {
            Some(g) => g,
            None => guard.insert(sys::shm::reopen(file.as_fd()).map_err(not_ready)?),
        };
        match sys::shm::ofd_lock(g.as_fd(), INIT_BYTE, true) {
            Ok(true) => {
                // Someone may have finished between the read and the lock.
                let mut m = [0u8; 8];
                if file.metadata().map_err(not_ready)?.len() >= (H_MAGIC + m.len()) as u64 {
                    file.read_exact_at(&mut m, H_MAGIC as u64).map_err(not_ready)?;
                }
                if u64::from_le_bytes(m) == 0 {
                    let made = (|| -> std::io::Result<()> {
                        file.set_len(LEN as u64)?;
                        let map = SharedMap::map(file.as_fd(), LEN)?;
                        map.u32_at(H_VERSION).store(VERSION, Ordering::Relaxed);
                        map.u32_at(H_PROCS).store(PROCS, Ordering::Relaxed);
                        map.u32_at(H_FILES).store(FILES, Ordering::Relaxed);
                        map.u32_at(H_RECORDS).store(RECORDS, Ordering::Relaxed);
                        map.u32_at(H_NAMES).store(NAMES, Ordering::Relaxed);
                        map.u32_at(H_NAME_SIZE).store(NAME_SIZE as u32, Ordering::Relaxed);
                        map.u32_at(H_NEXT_RECORD).store(0, Ordering::Relaxed);
                        map.mutex_init(H_LOCK)?;
                        map.u64_at(H_MAGIC).store(MAGIC, Ordering::SeqCst);
                        Ok(())
                    })();
                    let _ = sys::shm::ofd_lock(g.as_fd(), INIT_BYTE, false);
                    made.map_err(not_ready)?;
                } else {
                    let _ = sys::shm::ofd_lock(g.as_fd(), INIT_BYTE, false);
                }
            }
            Ok(false) if start.elapsed() < Duration::from_secs(1) => std::thread::sleep(Duration::from_millis(1)),
            Ok(false) => return Err(NtStatus::DEVICE_NOT_READY),
            Err(e) => return Err(not_ready(e)),
        }
    }
}

impl Catalog {
    /// Join the catalog in `file` (`<prefix>/share-catalog`, D295): make it
    /// if needed, sweep the dead members, take a free slot.
    pub fn attach(file: File) -> Result<Arc<Catalog>, NtStatus> {
        init(&file)?;
        let map = SharedMap::map(file.as_fd(), LEN).map_err(not_ready)?;
        let mine = sys::shm::reopen(file.as_fd()).map_err(not_ready)?;
        let mut cat = Catalog {
            map,
            file,
            mine,
            slot: u32::MAX,
            left: AtomicBool::new(false),
            events: AtomicU64::new(0),
            records: AtomicU32::new(0),
        };
        let slot = {
            let g = cat.lock()?;
            g.sweep_all();
            let mut found = None;
            for s in 0..PROCS {
                let p = Locked::p(s);
                if g.get(p + P_STATE) != 0 {
                    continue;
                }
                if matches!(sys::shm::ofd_lock(cat.mine.as_fd(), LIVENESS + s as u64, true), Ok(true)) {
                    g.set(p + P_GEN, g.get(p + P_GEN).wrapping_add(1));
                    g.set(p + P_PID, sys::shm::host_pid());
                    g.set(p + P_STATE, 1);
                    found = Some(s);
                    break;
                }
            }
            found.ok_or(NtStatus::INSUFFICIENT_RESOURCES)?
        };
        cat.slot = slot;
        Ok(Arc::new(cat))
    }

    /// Its slot (tests).
    pub fn slot(&self) -> u32 {
        self.slot
    }

    fn lock(&self) -> Result<Locked<'_>, NtStatus> {
        match self.map.mutex_lock(H_LOCK) {
            Ok(false) => Ok(Locked(self)),
            Ok(true) => {
                // Its owner died holding it (D272, D295): rebuild, sweep.
                let g = Locked(self);
                g.repair();
                let _ = self.map.mutex_consistent(H_LOCK);
                Ok(g)
            }
            Err(e) => Err(not_ready(e)),
        }
    }

    /// Record an open of the file `id` (D292 rules 1 to 5): refused if a
    /// delete is pending or the share check fails. `doc`: the open is
    /// `FILE_DELETE_ON_CLOSE`, with the file's host path.
    pub fn open(self: &Arc<Self>, id: (u64, u64), access: u32, share: u32, doc: Option<&[u8]>) -> Result<Rec, Refused> {
        let g = self.lock()?;
        let need = needs(access);
        // A dead process's conflicting records are swept, then the check
        // runs again.
        while let Some(i) = g.find(id) {
            if g.get(Locked::e(i) + F_FLAGS) & E_PENDING != 0 {
                g.sweep_entry(id);
                return Err(if g.find(id).is_some() {
                    Refused::Status(NtStatus::DELETE_PENDING)
                } else {
                    Refused::Gone
                });
            }
            if need == 0 {
                break;
            }
            let conflict = g.list(i).into_iter().find(|&r| {
                let f = g.get(Locked::r(r) + R_FLAGS);
                conflicts(need, share, (f >> 1) & 7, (f >> 4) & 7)
            });
            let Some(r) = conflict else { break };
            let p = g.get(Locked::r(r) + R_PROC);
            if g.alive(p) {
                return Err(Refused::Status(NtStatus::SHARING_VIOLATION));
            }
            g.reap(p);
        }
        // A mapped image refuses an open for write (MmFlushForWrite, a
        // sharing violation) and a delete-on-close open (MmFlushForDelete,
        // STATUS_CANNOT_DELETE), as the FASTFAT sample's open does (D445).
        if (access & acc::FILE_WRITE_DATA != 0 || doc.is_some())
            && let Some(i) = g.find(id)
            && g.image_held(i)
        {
            return Err(Refused::Status(if doc.is_some() {
                NtStatus::CANNOT_DELETE
            } else {
                NtStatus::SHARING_VIOLATION
            }));
        }
        let flags = R_LIVE | need << 1 | (share & sh::VALID) << 4 | if doc.is_some() { R_DOC } else { 0 };
        g.add(id, flags, doc).map(|r| Rec::new(self.clone(), r, id)).map_err(Refused::Status)
    }

    /// Record an image section of the file `id` (D445): the record lives as
    /// long as the section or any view of it, and takes no part in share
    /// checks.
    pub fn image(self: &Arc<Self>, id: (u64, u64)) -> Result<Rec, NtStatus> {
        let g = self.lock()?;
        g.add(id, R_LIVE | R_IMAGE | sh::VALID << 4, None).map(|r| Rec::new(self.clone(), r, id))
    }

    /// Does a process of the prefix map the file `id` as an image (D445)?
    pub fn image_mapped(&self, id: (u64, u64)) -> Result<bool, NtStatus> {
        let g = self.lock()?;
        Ok(g.find(id).is_some_and(|i| g.image_held(i)))
    }

    /// The child's own record of an inherited file object (D293 "Import"):
    /// no check, the open was checked once.
    pub fn import(self: &Arc<Self>, id: (u64, u64), access: u32, share: u32) -> Result<Rec, NtStatus> {
        let g = self.lock()?;
        let flags = R_LIVE | needs(access) << 1 | (share & sh::VALID) << 4;
        g.add(id, flags, None).map(|r| Rec::new(self.clone(), r, id))
    }

    /// A lookup of the file `id` by name (a path query, a name collision):
    /// `Ok` unless its delete is pending. A delete a dead process left is
    /// carried out here ([`Refused::Gone`], D295).
    pub fn check_name(&self, id: (u64, u64)) -> Result<(), Refused> {
        self.lock()?.check_name(id)
    }

    /// How many delete events this process has had (D872): a path query
    /// records it before its host lookup.
    pub fn events(&self) -> u64 {
        self.events.load(Ordering::Acquire)
    }

    /// [`Catalog::check_name`] for a host lookup made when
    /// [`Catalog::events`] was `seen`: `None`, with nothing checked, when a
    /// delete event of this process came between (D872), and the lookup
    /// must be made again.
    pub fn check_name_since(&self, id: (u64, u64), seen: u64) -> Option<Result<(), Refused>> {
        let g = match self.lock() {
            Ok(g) => g,
            Err(s) => return Some(Err(Refused::Status(s))),
        };
        // Read under the catalog lock, which every bump holds.
        (self.events() == seen).then(|| g.check_name(id))
    }

    /// May a rename replace the file `id` (D292 rule 12)? Not while any
    /// process has it open, even attribute-only.
    pub fn replace_check(&self, id: (u64, u64)) -> Result<(), NtStatus> {
        let g = self.lock()?;
        while let Some(i) = g.find(id) {
            let Some(&r) = g.list(i).first() else { return Ok(()) };
            let p = g.get(Locked::r(r) + R_PROC);
            if g.alive(p) {
                return Err(NtStatus::ACCESS_DENIED);
            }
            g.reap(p);
        }
        Ok(())
    }

    /// The process ends (D295): its records go as its last closes would,
    /// then its slot.
    pub fn leave(&self) {
        if self.left.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Ok(g) = self.lock() {
            // From the newest record back, and no further than its last one
            // (D1067): a short-lived process's are all among the newest.
            let newest = g.get(H_NEXT_RECORD) % RECORDS;
            for k in 1..=RECORDS {
                if self.records.load(Ordering::Relaxed) == 0 {
                    break;
                }
                let r = (newest + RECORDS - k) % RECORDS;
                let o = Locked::r(r);
                if g.get(o + R_FLAGS) & R_LIVE != 0 && g.get(o + R_PROC) == self.slot {
                    g.release(r);
                }
            }
            g.set(Locked::p(self.slot) + P_STATE, 0);
        }
        let _ = sys::shm::ofd_lock(self.mine.as_fd(), LIVENESS + self.slot as u64, false);
    }

    /// How many live records this member and all members hold (tests).
    pub fn census(&self) -> (usize, usize) {
        let Ok(g) = self.lock() else { return (0, 0) };
        g.sweep_all();
        let (mut mine, mut all) = (0, 0);
        for r in 0..RECORDS {
            let o = Locked::r(r);
            if g.get(o + R_FLAGS) & R_LIVE != 0 {
                all += 1;
                if g.get(o + R_PROC) == self.slot {
                    mine += 1;
                }
            }
        }
        (mine, all)
    }
}

impl Drop for Catalog {
    fn drop(&mut self) {
        self.leave();
    }
}

/// The catalog, locked.
struct Locked<'a>(&'a Catalog);

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        self.0.map.mutex_unlock(H_LOCK);
    }
}

impl Locked<'_> {
    fn p(i: u32) -> usize {
        P_BASE + i as usize * P_SIZE
    }
    fn e(i: u32) -> usize {
        F_BASE + i as usize * F_SIZE
    }
    fn r(i: u32) -> usize {
        R_BASE + i as usize * R_SIZE
    }
    fn n(i: u32) -> usize {
        N_BASE + i as usize * NAME_SIZE
    }

    // The lock orders every access; the words are atomics because other
    // processes map them.
    fn get(&self, off: usize) -> u32 {
        self.0.map.u32_at(off).load(Ordering::Relaxed)
    }
    fn set(&self, off: usize, v: u32) {
        self.0.map.u32_at(off).store(v, Ordering::Relaxed)
    }
    fn get64(&self, off: usize) -> u64 {
        self.0.map.u64_at(off).load(Ordering::Relaxed)
    }
    fn set64(&self, off: usize, v: u64) {
        self.0.map.u64_at(off).store(v, Ordering::Relaxed)
    }

    /// A delete event of this process (D872), under the lock.
    fn bump(&self) {
        self.0.events.fetch_add(1, Ordering::AcqRel);
    }

    /// [`Catalog::check_name`], locked.
    fn check_name(&self, id: (u64, u64)) -> Result<(), Refused> {
        let Some(i) = self.find(id) else { return Ok(()) };
        if self.get(Self::e(i) + F_FLAGS) & E_PENDING == 0 {
            return Ok(());
        }
        self.sweep_entry(id);
        Err(if self.find(id).is_some() { Refused::Status(NtStatus::DELETE_PENDING) } else { Refused::Gone })
    }

    fn ident(&self, i: u32) -> (u64, u64) {
        (self.get64(Self::e(i) + F_DEV), self.get64(Self::e(i) + F_INO))
    }

    fn used(&self, i: u32) -> bool {
        self.get(Self::e(i) + F_FLAGS) & E_USED != 0
    }

    fn find(&self, id: (u64, u64)) -> Option<u32> {
        let mut i = home(id);
        for _ in 0..FILES {
            if !self.used(i) {
                return None;
            }
            if self.ident(i) == id {
                return Some(i);
            }
            i = (i + 1) % FILES;
        }
        None
    }

    /// The entry of `id`, made if missing.
    fn make(&self, id: (u64, u64)) -> Result<u32, NtStatus> {
        if let Some(i) = self.find(id) {
            return Ok(i);
        }
        let mut i = home(id);
        for _ in 0..FILES {
            if !self.used(i) {
                self.place(i, id, 0, 0, E_USED);
                return Ok(i);
            }
            i = (i + 1) % FILES;
        }
        Err(NtStatus::INSUFFICIENT_RESOURCES)
    }

    fn place(&self, i: u32, id: (u64, u64), head: u32, name: u32, flags: u32) {
        let e = Self::e(i);
        self.set64(e + F_DEV, id.0);
        self.set64(e + F_INO, id.1);
        self.set(e + F_HEAD, head);
        self.set(e + F_NAME, name);
        self.set(e + F_FLAGS, flags);
    }

    fn clear_entry(&self, i: u32) {
        let e = Self::e(i);
        self.set(e + F_FLAGS, 0);
        self.set(e + F_HEAD, 0);
        self.set(e + F_NAME, 0);
        self.set64(e + F_DEV, 0);
        self.set64(e + F_INO, 0);
    }

    /// The records of entry `i`.
    fn list(&self, i: u32) -> Vec<u32> {
        let mut out = Vec::new();
        let mut r = self.get(Self::e(i) + F_HEAD);
        while r != 0 && out.len() < RECORDS as usize {
            out.push(r - 1);
            r = self.get(Self::r(r - 1) + R_NEXT);
        }
        out
    }

    /// Free entry `i` and its name; later entries of its cluster move back
    /// (linear probing's removal), their records follow.
    fn free_entry(&self, i: u32) {
        let name = self.get(Self::e(i) + F_NAME);
        if name != 0 {
            self.set(Self::n(name - 1), 0);
        }
        self.clear_entry(i);
        let mut hole = i;
        let mut j = i;
        loop {
            j = (j + 1) % FILES;
            if !self.used(j) {
                return;
            }
            let k = home(self.ident(j));
            let stays = if hole <= j { hole < k && k <= j } else { hole < k || k <= j };
            if stays {
                continue;
            }
            let e = Self::e(j);
            let (head, name, flags) = (self.get(e + F_HEAD), self.get(e + F_NAME), self.get(e + F_FLAGS));
            self.place(hole, self.ident(j), head, name, flags);
            for r in self.list(hole) {
                self.set(Self::r(r) + R_FILE, hole);
            }
            self.clear_entry(j);
            hole = j;
        }
    }

    /// A new record of `id`'s entry with `flags`; a delete-on-close open
    /// takes the entry's name slot first.
    fn add(&self, id: (u64, u64), flags: u32, doc: Option<&[u8]>) -> Result<u32, NtStatus> {
        let i = self.make(id)?;
        let r = (|| {
            if let Some(path) = doc {
                self.name(i, path)?;
            }
            let start = self.get(H_NEXT_RECORD) % RECORDS;
            let r = (0..RECORDS)
                .map(|k| (start + k) % RECORDS)
                .find(|&r| self.get(Self::r(r) + R_FLAGS) & R_LIVE == 0)
                .ok_or(NtStatus::INSUFFICIENT_RESOURCES)?;
            let o = Self::r(r);
            self.set(o + R_PROC, self.0.slot);
            self.set(o + R_FILE, i);
            self.set(o + R_NEXT, self.get(Self::e(i) + F_HEAD));
            self.set(o + R_FLAGS, flags);
            self.set(Self::e(i) + F_HEAD, r + 1);
            self.set(H_NEXT_RECORD, (r + 1) % RECORDS);
            self.0.records.fetch_add(1, Ordering::Relaxed);
            Ok(r)
        })();
        if r.is_err() && self.get(Self::e(i) + F_HEAD) == 0 {
            self.free_entry(i);
        }
        r
    }

    /// Give entry `i` a name slot holding `path`, or rewrite its slot.
    fn name(&self, i: u32, path: &[u8]) -> Result<(), NtStatus> {
        if path.len() >= NAME_SIZE || path.first() != Some(&b'/') {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        let slot = match self.get(Self::e(i) + F_NAME) {
            0 => {
                let s = (0..NAMES).find(|&s| self.get(Self::n(s)) == 0).ok_or(NtStatus::INSUFFICIENT_RESOURCES)?;
                self.set(Self::e(i) + F_NAME, s + 1);
                s
            }
            n => n - 1,
        };
        let mut bytes = path.to_vec();
        bytes.push(0);
        bytes.resize(bytes.len().next_multiple_of(4), 0);
        // The first word last: a slot is used once it is nonzero.
        for (k, &w) in bytes.as_chunks::<4>().0.iter().enumerate().rev() {
            self.set(Self::n(slot) + 4 * k, u32::from_le_bytes(w));
        }
        Ok(())
    }

    fn read_name(&self, slot: u32) -> Vec<u8> {
        let mut out = Vec::new();
        for k in 0..NAME_SIZE / 4 {
            for b in self.get(Self::n(slot) + 4 * k).to_le_bytes() {
                if b == 0 {
                    return out;
                }
                out.push(b);
            }
        }
        out
    }

    /// Unlink the entry's recorded name if it still names this file.
    fn unlink_name(&self, i: u32) {
        let n = self.get(Self::e(i) + F_NAME);
        if n == 0 {
            return;
        }
        let path = self.read_name(n - 1);
        let p = std::path::Path::new(OsStr::from_bytes(&path));
        // A symlink reparse point's entry is the link's own (D833).
        if let Ok(l) = std::fs::symlink_metadata(p)
            && l.file_type().is_symlink()
            && (l.dev(), l.ino()) == self.ident(i)
        {
            let _ = std::fs::remove_file(p);
            return;
        }
        if let Ok(m) = std::fs::metadata(p)
            && (m.dev(), m.ino()) == self.ident(i)
        {
            let _ = if m.is_dir() { std::fs::remove_dir(p) } else { std::fs::remove_file(p) };
        }
    }

    /// Remove record `r` as its file object's close does (D293 "Close").
    fn release(&self, r: u32) {
        let o = Self::r(r);
        let flags = self.get(o + R_FLAGS);
        if flags & R_LIVE == 0 {
            return;
        }
        if self.get(o + R_PROC) == self.0.slot {
            self.0.records.fetch_sub(1, Ordering::Relaxed);
        }
        let i = self.get(o + R_FILE);
        if i >= FILES || !self.used(i) {
            self.set(o + R_FLAGS, 0);
            return;
        }
        let e = Self::e(i);
        if flags & R_DOC != 0 {
            self.set(e + F_FLAGS, self.get(e + F_FLAGS) | E_DOC);
            self.bump();
        }
        if flags & R_POSIX != 0 {
            // The name goes with the setter's close; the file stays open
            // for the others (rule 8).
            self.unlink_name(i);
            self.set(e + F_FLAGS, self.get(e + F_FLAGS) & !E_POSIX);
            self.bump();
        }
        // Unlinked first, then cleared (D295).
        let mut prev: Option<u32> = None;
        let mut cur = self.get(e + F_HEAD);
        while cur != 0 {
            let next = self.get(Self::r(cur - 1) + R_NEXT);
            if cur - 1 == r {
                match prev {
                    None => self.set(e + F_HEAD, next),
                    Some(p) => self.set(Self::r(p) + R_NEXT, next),
                }
                break;
            }
            prev = Some(cur - 1);
            cur = next;
        }
        self.set(o + R_FLAGS, 0);
        if self.get(e + F_HEAD) == 0 {
            if self.get(e + F_FLAGS) & (E_DISP | E_DOC) != 0 {
                self.unlink_name(i);
                self.bump();
            }
            self.free_entry(i);
        }
    }

    /// Does a live member hold an image record of entry `i` (D445)? Dead
    /// members' records are swept first.
    fn image_held(&self, i: u32) -> bool {
        let id = self.ident(i);
        self.sweep_entry(id);
        let Some(i) = self.find(id) else { return false };
        self.list(i).into_iter().any(|r| self.get(Self::r(r) + R_FLAGS) & R_IMAGE != 0)
    }

    fn alive(&self, slot: u32) -> bool {
        if slot == self.0.slot {
            return true;
        }
        if slot >= PROCS || self.get(Self::p(slot) + P_STATE) == 0 {
            return false;
        }
        // An error answers "alive": a member is never reaped on doubt.
        sys::shm::ofd_locked_elsewhere(self.0.file.as_fd(), LIVENESS + slot as u64).unwrap_or(true)
    }

    /// Sweep the dead member `slot`: its records go as closes would, then
    /// its slot (D293).
    fn reap(&self, slot: u32) {
        if slot == self.0.slot {
            return;
        }
        for r in 0..RECORDS {
            let o = Self::r(r);
            if self.get(o + R_FLAGS) & R_LIVE != 0 && self.get(o + R_PROC) == slot {
                self.release(r);
            }
        }
        if slot < PROCS {
            self.set(Self::p(slot) + P_STATE, 0);
        }
    }

    fn sweep_all(&self) {
        for s in 0..PROCS {
            if s != self.0.slot && self.get(Self::p(s) + P_STATE) != 0 && !self.alive(s) {
                self.reap(s);
            }
        }
    }

    /// Sweep the dead members among the records of `id`'s entry.
    fn sweep_entry(&self, id: (u64, u64)) {
        'again: loop {
            let Some(i) = self.find(id) else { return };
            for r in self.list(i) {
                let p = self.get(Self::r(r) + R_PROC);
                if !self.alive(p) {
                    self.reap(p);
                    continue 'again;
                }
            }
            return;
        }
    }

    /// After a member died holding the lock (D295): the file table and the
    /// record lists rebuilt from the live records, unheld names freed, the
    /// dead swept.
    fn repair(&self) {
        let mut entries: Vec<(u32, (u64, u64), u32, u32)> = Vec::new();
        for i in 0..FILES {
            if self.used(i) {
                let e = Self::e(i);
                entries.push((i, self.ident(i), self.get(e + F_FLAGS), self.get(e + F_NAME)));
            }
            self.clear_entry(i);
        }
        let mut moved = std::collections::HashMap::new();
        let mut by_id: std::collections::HashMap<(u64, u64), u32> = std::collections::HashMap::new();
        for (old, id, flags, name) in entries {
            let new = match by_id.get(&id) {
                Some(&n) => {
                    let e = Self::e(n);
                    self.set(e + F_FLAGS, self.get(e + F_FLAGS) | flags);
                    if self.get(e + F_NAME) == 0 {
                        self.set(e + F_NAME, name);
                    }
                    n
                }
                None => {
                    let mut i = home(id);
                    while self.used(i) {
                        i = (i + 1) % FILES;
                    }
                    self.place(i, id, 0, name, flags | E_USED);
                    by_id.insert(id, i);
                    i
                }
            };
            moved.insert(old, new);
        }
        for r in 0..RECORDS {
            let o = Self::r(r);
            if self.get(o + R_FLAGS) & R_LIVE == 0 {
                continue;
            }
            match moved.get(&self.get(o + R_FILE)) {
                Some(&i) => {
                    self.set(o + R_FILE, i);
                    self.set(o + R_NEXT, self.get(Self::e(i) + F_HEAD));
                    self.set(Self::e(i) + F_HEAD, r + 1);
                }
                None => self.set(o + R_FLAGS, 0),
            }
        }
        let held: std::collections::HashSet<u32> =
            (0..FILES).filter(|&i| self.used(i)).map(|i| self.get(Self::e(i) + F_NAME)).collect();
        for s in 0..NAMES {
            if self.get(Self::n(s)) != 0 && !held.contains(&(s + 1)) {
                self.set(Self::n(s), 0);
            }
        }
        let empty: Vec<(u64, u64)> =
            (0..FILES).filter(|&i| self.used(i) && self.get(Self::e(i) + F_HEAD) == 0).map(|i| self.ident(i)).collect();
        for id in empty {
            if let Some(i) = self.find(id) {
                if self.get(Self::e(i) + F_FLAGS) & (E_DISP | E_DOC) != 0 {
                    self.unlink_name(i);
                    self.bump();
                }
                self.free_entry(i);
            }
        }
        self.sweep_all();
    }
}

/// A file object's record in the catalog: removed at the last close of its
/// handles in the process, or when it is dropped.
#[derive(Debug)]
pub struct Rec {
    cat: Arc<Catalog>,
    /// The record's index plus one; 0 once removed.
    index: AtomicU32,
    id: (u64, u64),
}

impl Rec {
    fn new(cat: Arc<Catalog>, r: u32, id: (u64, u64)) -> Rec {
        Rec { cat, index: AtomicU32::new(r + 1), id }
    }

    /// The catalog it is in.
    pub fn catalog(&self) -> &Arc<Catalog> {
        &self.cat
    }

    /// The file's (device, inode).
    pub fn id(&self) -> (u64, u64) {
        self.id
    }

    /// Run `f` on the record, locked, if it is still this member's.
    fn with<T>(&self, f: impl FnOnce(&Locked<'_>, u32) -> Result<T, NtStatus>) -> Result<T, NtStatus> {
        let r = self.index.load(Ordering::Acquire);
        if r == 0 || self.cat.left.load(Ordering::Acquire) {
            return Err(NtStatus::ACCESS_DENIED);
        }
        let g = self.cat.lock()?;
        let o = Locked::r(r - 1);
        if g.get(o + R_FLAGS) & R_LIVE == 0 || g.get(o + R_PROC) != self.cat.slot {
            return Err(NtStatus::ACCESS_DENIED);
        }
        f(&g, r - 1)
    }

    /// The last close of its file object in the process (D293 "Close"):
    /// once.
    pub fn close(&self) {
        let r = self.index.swap(0, Ordering::AcqRel);
        if r == 0 || self.cat.left.load(Ordering::Acquire) {
            return;
        }
        let Ok(g) = self.cat.lock() else { return };
        let o = Locked::r(r - 1);
        if g.get(o + R_FLAGS) & R_LIVE == 0 || g.get(o + R_PROC) != self.cat.slot {
            return;
        }
        g.release(r - 1);
        // A delete still pending on the file waits for the others; any of
        // them that died is swept now (D295).
        if let Some(i) = g.find(self.id)
            && g.get(Locked::e(i) + F_FLAGS) & E_PENDING != 0
        {
            g.sweep_entry(self.id);
        }
    }

    /// Is a delete pending for its file (`FileStandardInformation`)?
    pub fn pending(&self) -> bool {
        self.with(|g, r| Ok(g.get(Locked::e(g.get(Locked::r(r) + R_FILE)) + F_FLAGS) & E_PENDING != 0)).unwrap_or(false)
    }

    /// A delete disposition through this file object (D292 rules 7 and 8):
    /// set (`delete`), POSIX or classic, with the file's host path, or
    /// reset. `image_check`: a mapped image refuses the delete with
    /// `STATUS_CANNOT_DELETE` (D445).
    pub fn dispose(&self, delete: bool, posix: bool, image_check: bool, path: Option<&[u8]>) -> Result<(), NtStatus> {
        self.with(|g, r| {
            let o = Locked::r(r);
            // Before the entry is read: the check may sweep and move it.
            if delete && image_check && g.image_held(g.get(o + R_FILE)) {
                return Err(NtStatus::CANNOT_DELETE);
            }
            let e = Locked::e(g.get(o + R_FILE));
            if !delete {
                let posix_set = g.get(o + R_FLAGS) & R_POSIX != 0;
                g.set(o + R_FLAGS, g.get(o + R_FLAGS) & !R_POSIX);
                let mut flags = g.get(e + F_FLAGS) & !E_DISP;
                if posix_set {
                    flags &= !E_POSIX;
                }
                g.set(e + F_FLAGS, flags);
                g.bump();
                return Ok(());
            }
            g.name(g.get(o + R_FILE), path.ok_or(NtStatus::ACCESS_DENIED)?)?;
            if posix {
                g.set(o + R_FLAGS, g.get(o + R_FLAGS) | R_POSIX);
                g.set(e + F_FLAGS, g.get(e + F_FLAGS) | E_POSIX);
            } else {
                g.set(e + F_FLAGS, g.get(e + F_FLAGS) | E_DISP);
            }
            g.bump();
            Ok(())
        })
    }

    /// Its file was renamed to `path`: a recorded name follows (D295).
    pub fn renamed(&self, path: Option<&[u8]>) {
        let _ = self.with(|g, r| {
            let i = g.get(Locked::r(r) + R_FILE);
            if let Some(p) = path
                && g.get(Locked::e(i) + F_NAME) != 0
            {
                let _ = g.name(i, p);
            }
            Ok(())
        });
    }
}

impl Drop for Rec {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_fits_and_is_page_aligned() {
        assert_eq!(LEN, 2_641_920);
        assert!(LEN.is_multiple_of(4096));
        const { assert!(H_LOCK + sys::shm::MUTEX_SIZE <= P_BASE) };
        assert!(F_BASE.is_multiple_of(8) && R_BASE.is_multiple_of(8) && N_BASE.is_multiple_of(8));
    }

    #[test]
    fn needs_and_conflicts_follow_rule_1() {
        assert_eq!(needs(acc::FILE_READ_ATTRIBUTES | acc::SYNCHRONIZE), 0, "attribute-only");
        assert_eq!(needs(acc::FILE_EXECUTE), sh::READ);
        assert_eq!(needs(acc::FILE_APPEND_DATA), sh::WRITE);
        assert_eq!(needs(acc::DELETE | acc::FILE_READ_DATA), sh::DELETE | sh::READ);
        assert!(conflicts(sh::READ, sh::VALID, sh::WRITE, sh::WRITE), "the holder does not share read");
        assert!(conflicts(sh::READ, sh::READ, sh::WRITE, sh::VALID), "the new open does not share write");
        assert!(!conflicts(sh::READ, sh::READ, sh::READ, sh::READ));
        assert!(!conflicts(0, 0, sh::VALID, 0), "attribute-only takes no part");
        assert!(!conflicts(sh::VALID, 0, 0, 0));
    }

    #[test]
    fn an_image_record_refuses_writes_and_deletes_in_every_member() {
        let dir = std::env::temp_dir().join(format!("minwine-share-image-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("share-catalog");
        let open = || std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path);
        let (a, b) = (Catalog::attach(open().unwrap()).unwrap(), Catalog::attach(open().unwrap()).unwrap());
        assert_ne!(a.slot(), b.slot());
        let id = (1, 42);
        let reader = b.open(id, acc::FILE_READ_DATA, sh::READ | sh::DELETE, None).unwrap();
        let image = a.image(id).unwrap();
        assert!(b.image_mapped(id).unwrap());
        let refused = |r: Result<Rec, Refused>| r.err();
        assert_eq!(
            refused(b.open(id, acc::FILE_WRITE_DATA, sh::VALID, None)),
            Some(Refused::Status(NtStatus::SHARING_VIOLATION)),
            "MmFlushForWrite"
        );
        assert_eq!(
            refused(b.open(id, acc::DELETE, sh::VALID, Some(b"/nonexistent/x"))),
            Some(Refused::Status(NtStatus::CANNOT_DELETE)),
            "MmFlushForDelete"
        );
        // The image record takes no part in share checks: the reader's
        // share (no write) still decides.
        assert_eq!(
            refused(b.open(id, acc::FILE_APPEND_DATA, sh::VALID, None)),
            Some(Refused::Status(NtStatus::SHARING_VIOLATION)),
            "the reader does not share write"
        );
        drop(reader);
        let appender = b.open(id, acc::FILE_APPEND_DATA, sh::VALID, None).unwrap();
        let deleter = b.open(id, acc::DELETE, sh::VALID, None).unwrap();
        assert_eq!(deleter.dispose(true, false, true, Some(b"/nonexistent/x")), Err(NtStatus::CANNOT_DELETE));
        assert_eq!(b.replace_check(id), Err(NtStatus::ACCESS_DENIED), "a rename cannot replace it");
        drop(image);
        assert!(!b.image_mapped(id).unwrap());
        drop((appender, deleter));
        b.open(id, acc::FILE_WRITE_DATA, sh::VALID, None).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The leave stops at the member's last record (D1067), wherever its
    /// records are: before and after the table's end, among another's.
    #[test]
    fn a_leave_removes_every_record_of_the_member_and_no_other() {
        let dir = std::env::temp_dir().join(format!("minwine-share-leave-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("share-catalog");
        let open = || std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path);
        let (a, b) = (Catalog::attach(open().unwrap()).unwrap(), Catalog::attach(open().unwrap()).unwrap());
        // The next record is near the table's end, so the records wrap.
        a.lock().unwrap().set(H_NEXT_RECORD, RECORDS - 3);
        let read = |c: &Arc<Catalog>, ino| c.open((1, ino), acc::FILE_READ_DATA, sh::VALID, None).unwrap();
        let (mut mine, mut others) = (Vec::new(), Vec::new());
        for ino in 0..5 {
            mine.push(read(&a, ino));
            others.push(read(&b, ino));
        }
        drop(mine.remove(1));
        assert_eq!((a.census(), b.census()), ((4, 9), (5, 9)));
        assert_eq!(a.records.load(Ordering::Relaxed), 4);
        a.leave();
        assert_eq!(a.records.load(Ordering::Relaxed), 0);
        assert_eq!(b.census(), (5, 5));
        // Its file objects close after the leave: nothing more to remove.
        drop(mine);
        assert_eq!(b.census(), (5, 5));
        drop(others);
        assert_eq!(b.census(), (0, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn homes_stay_in_the_table() {
        for i in 0..10_000u64 {
            assert!(home((i * 7919, i.wrapping_mul(0x1234_5678_9abc))) < FILES);
        }
    }
}
