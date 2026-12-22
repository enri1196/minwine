//! The store of a prefix: `registry/shared` (the change sequences and the
//! locks), creation, the user's identity, and its three hives (D304).

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::mem::{offset_of, size_of};
use std::os::fd::AsFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use sys::shm::{RangeKind, SharedMap};

use crate::format::{self, Checkpoint, LOG_HEADER, LogHeader};
use crate::hive::{Hive, Txn, sync_dir, write_new};
use crate::testing::{self, CrashPoint};
use crate::tree::{BootId, Tree};
use crate::{Error, HiveKind, seed};

const SHARED_MAGIC: u64 = u64::from_le_bytes(*b"MWREGSHM");
/// [`SharedHead`]'s layout; a different offset needs a new version (D688
/// rule 11).
const SHARED_VERSION: u32 = 1;
const SHARED_LEN: usize = size_of::<SharedHead>();

nt_types::abi_struct! {
    #[layout(size = 64, no_padding)]
    /// Hive `i`'s slot in `registry/shared` (D304, D311).
    #[repr(C)]
    struct Slot {
        /// The highest sequence any process published for the hive.
        seq: AtomicU64 = 0,
        /// The hive's change counter, a futex word (D304).
        counter: AtomicU32 = 8,
        /// The files generation (D311).
        generation: AtomicU32 = 12,
        _r: [u8; 48] = 16,
    }
}

nt_types::abi_struct! {
    #[layout(size = 4096, no_padding)]
    /// `registry/shared` (D304, D306, D311): one page every minwine process
    /// of the prefix maps shared. Never a Rust value or reference: each
    /// field is one of `SharedMap`'s atomic words at its `offset_of!`, with
    /// the orderings below. Before: `S_MAGIC` 0, `S_VERSION` 8, `S_BOOT`
    /// 16, `S_STORE` 48, `S_SLOTS` 64, `SLOT_SIZE` 64 (the counter at 8,
    /// `SLOT_GENERATION` 12), `SHARED_LEN` 4096.
    #[repr(C)]
    struct SharedHead {
        /// [`SHARED_MAGIC`], stored last (release) when the page is set up,
        /// loaded first (acquire).
        magic: AtomicU64 = 0,
        /// [`SHARED_VERSION`].
        version: AtomicU32 = 8,
        _r0: u32 = 12,
        /// The boot id the page was last reset in, as two words.
        boot: [AtomicU64; 2] = 16,
        _r1: [u8; 16] = 32,
        /// The store's change counter: raised by every commit of any hive
        /// (D306).
        store: AtomicU32 = 48,
        _r2: [u8; 12] = 52,
        /// One per [`HiveKind`].
        slots: [Slot; 3] = 64,
        _r3: [u8; 3840] = 256,
    }
}

const _: () = assert!(HiveKind::ALL.len() == 3, "one slot per hive");

/// Hive `kind`'s slot field at `field` (an `offset_of!` in [`Slot`]).
const fn slot(kind: HiveKind, field: usize) -> usize {
    offset_of!(SharedHead, slots) + kind as usize * size_of::<Slot>() + field
}
/// The store's lock byte (creation); hive `i` locks byte `1 + i`.
const STORE_BYTE: u64 = 0;

/// The host's boot id, `/proc/sys/kernel/random/boot_id` (D304 volatile keys).
pub fn boot_id() -> Result<BootId, Error> {
    let s = std::fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    parse_uuid(s.trim()).ok_or(Error::Io(ErrorKind::InvalidData))
}

fn parse_uuid(s: &str) -> Option<BootId> {
    let hex: Vec<u8> = s.bytes().filter(|&b| b != b'-').collect();
    if hex.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, pair) in hex.as_chunks::<2>().0.iter().enumerate() {
        out[i] = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(out)
}

pub(crate) fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut b = [0u8; N];
    File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(b)
}

/// `registry/shared`, mapped, with this store's own open file description
/// (its OFD locks are this store's).
#[derive(Debug)]
pub(crate) struct Shared {
    file: File,
    map: SharedMap,
}

/// An OFD lock held on a byte of `registry/shared`.
#[derive(Debug)]
pub(crate) struct Locked<'a> {
    shared: &'a Shared,
    byte: u64,
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        let _ = sys::shm::ofd_set(self.shared.file.as_fd(), RangeKind::Unlock, self.byte, self.byte + 1);
    }
}

impl Shared {
    fn lock_byte(&self, byte: u64, exclusive: bool) -> Result<Locked<'_>, Error> {
        let kind = if exclusive { RangeKind::Write } else { RangeKind::Read };
        sys::shm::ofd_wait(self.file.as_fd(), kind, byte, byte + 1)?;
        Ok(Locked { shared: self, byte })
    }

    /// The hive's lock: exclusive to commit, check out or repair; shared to
    /// catch up.
    pub(crate) fn lock(&self, kind: HiveKind, exclusive: bool) -> Result<Locked<'_>, Error> {
        self.lock_byte(1 + kind as u64, exclusive)
    }

    fn seq_word(&self, kind: HiveKind) -> &AtomicU64 {
        self.map.u64_at(slot(kind, offset_of!(Slot, seq)))
    }

    fn counter_word(&self, kind: Option<HiveKind>) -> &AtomicU32 {
        match kind {
            Some(kind) => self.map.u32_at(slot(kind, offset_of!(Slot, counter))),
            None => self.map.u32_at(offset_of!(SharedHead, store)),
        }
    }

    fn generation_word(&self, kind: HiveKind) -> &AtomicU32 {
        self.map.u32_at(slot(kind, offset_of!(Slot, generation)))
    }

    /// The hive's files generation: raised whenever a process replaces the
    /// hive's checkpoint or journal, under the hive's exclusive lock.
    pub(crate) fn generation(&self, kind: HiveKind) -> u32 {
        self.generation_word(kind).load(Ordering::Acquire)
    }

    /// Raise the files generation (the hive's exclusive lock held); the new value.
    pub(crate) fn replaced(&self, kind: HiveKind) -> u32 {
        self.generation_word(kind).fetch_add(1, Ordering::AcqRel).wrapping_add(1)
    }

    /// The highest sequence any process published for the hive.
    pub(crate) fn seq(&self, kind: HiveKind) -> u64 {
        self.seq_word(kind).load(Ordering::Acquire)
    }

    pub(crate) fn publish(&self, kind: HiveKind, seq: u64) {
        self.seq_word(kind).fetch_max(seq, Ordering::AcqRel);
    }

    /// A commit of `kind`: its counter and the store's are raised and woken.
    pub(crate) fn notify(&self, kind: HiveKind) {
        for w in [self.counter_word(Some(kind)), self.counter_word(None)] {
            w.fetch_add(1, Ordering::AcqRel);
            sys::shm::futex_wake(w, i32::MAX as u32);
        }
    }

    /// A hive's change counter, or the store's (`None`).
    pub(crate) fn counter(&self, kind: Option<HiveKind>) -> u32 {
        self.counter_word(kind).load(Ordering::Acquire)
    }

    pub(crate) fn wait(&self, kind: Option<HiveKind>, seen: u32, timeout: Duration) -> bool {
        let w = self.counter_word(kind);
        let deadline = std::time::Instant::now() + timeout;
        loop {
            if w.load(Ordering::Acquire) != seen {
                return true;
            }
            let now = std::time::Instant::now();
            if now >= deadline {
                return false;
            }
            sys::shm::futex_wait(w, seen, deadline - now);
        }
    }

    /// Open `registry/shared` and take the store lock; set the page up if
    /// it is new, reset it on a new boot. The lock is held on return.
    fn open(dir: &Path, boot: &BootId) -> Result<Shared, Error> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(dir.join("shared"))?;
        sys::shm::ofd_wait(file.as_fd(), RangeKind::Write, STORE_BYTE, STORE_BYTE + 1)?;
        let made = (|| -> Result<SharedMap, Error> {
            if file.metadata()?.len() < SHARED_LEN as u64 {
                file.set_len(SHARED_LEN as u64)?;
            }
            let map = SharedMap::map(file.as_fd(), SHARED_LEN)?;
            let magic = map.u64_at(offset_of!(SharedHead, magic)).load(Ordering::Acquire);
            if magic == SHARED_MAGIC {
                if map.u32_at(offset_of!(SharedHead, version)).load(Ordering::Relaxed) != SHARED_VERSION {
                    return Err(Error::Corrupt("registry/shared has another layout".into()));
                }
            } else if magic != 0 {
                return Err(Error::Corrupt("registry/shared has another layout".into()));
            }
            let halves = [
                u64::from_le_bytes(boot[..8].try_into().expect("8")), // byte-offset: the boot id as two words
                u64::from_le_bytes(boot[8..].try_into().expect("8")), // byte-offset: the boot id as two words
            ];
            let boot_word = |i: usize| map.u64_at(offset_of!(SharedHead, boot) + i * size_of::<AtomicU64>());
            let stored = [boot_word(0).load(Ordering::Relaxed), boot_word(1).load(Ordering::Relaxed)];
            if magic == 0 || stored != halves {
                // A new page, or the first process since the host booted:
                // the published sequences are unknown (zero) until caught up.
                for k in HiveKind::ALL {
                    map.u64_at(slot(k, offset_of!(Slot, seq))).store(0, Ordering::Relaxed);
                }
                boot_word(0).store(halves[0], Ordering::Relaxed);
                boot_word(1).store(halves[1], Ordering::Relaxed);
                map.u32_at(offset_of!(SharedHead, version)).store(SHARED_VERSION, Ordering::Relaxed);
                map.u64_at(offset_of!(SharedHead, magic)).store(SHARED_MAGIC, Ordering::Release);
            }
            Ok(map)
        })();
        match made {
            Ok(map) => Ok(Shared { file, map }),
            Err(e) => {
                let _ = sys::shm::ofd_set(file.as_fd(), RangeKind::Unlock, STORE_BYTE, STORE_BYTE + 1);
                Err(e)
            }
        }
    }

    fn unlock_store(&self) {
        let _ = sys::shm::ofd_set(self.file.as_fd(), RangeKind::Unlock, STORE_BYTE, STORE_BYTE + 1);
    }
}

/// A prefix's registry, opened by one process (or one NT layer).
#[derive(Debug)]
pub struct Store {
    dir: PathBuf,
    shared: Arc<Shared>,
    sid: String,
    system_uuid: [u8; 16],
    machine: Hive,
    user: Hive,
    classes: Hive,
}

fn files(dir: &Path, kind: HiveKind) -> [PathBuf; 4] {
    ["hive", "log", "hive.tmp", "log.tmp"].map(|ext| dir.join(format!("{}.{ext}", kind.stem())))
}

/// Write one new hive: its journal, then its checkpoint (D304 "Creation").
fn create_hive(dir: &Path, kind: HiveKind, ctx: &seed::Context<'_>, boot: &BootId) -> Result<(), Error> {
    let time = crate::filetime_now();
    let mut tree = Tree::new(time);
    let mut txn = Txn::new(&mut tree, time, *boot);
    seed::apply(&mut txn, kind, ctx)?;
    drop(txn.into_ops());
    let hive_id: [u8; 16] = random()?;
    let [hive, log, hive_tmp, log_tmp] = files(dir, kind);
    let hdr = LogHeader { kind, hive_id, base_seq: 0, durable_len: LOG_HEADER };
    write_new(&log_tmp, &hdr.encode())?;
    std::fs::rename(&log_tmp, &log)?;
    let ck = Checkpoint { kind, hive_id, seq: 0, boot: *boot, identity: crate::utf16(&kind.identity(ctx.sid)) };
    write_new(&hive_tmp, &format::encode_checkpoint(&ck, &tree))?;
    std::fs::rename(&hive_tmp, &hive)?;
    Ok(())
}

/// A new user SID, `S-1-5-21-a-b-c-1001`, with random sub-authorities.
fn new_sid() -> Result<String, Error> {
    let r: [u8; 12] = random()?;
    let w = |i: usize| u32::from_le_bytes(r[i * 4..i * 4 + 4].try_into().expect("4"));
    Ok(format!("S-1-5-21-{}-{}-{}-1001", w(0), w(1), w(2)))
}

/// The file of the prefix's system UUID (D797), 16 bytes in RFC 4122
/// order, beside the hives.
const SYSTEM_UUID: &str = "system.uuid";

/// A new RFC 4122 random (version 4, variant 1) UUID, in RFC order (D797):
/// random bytes, never the host's.
fn new_system_uuid() -> Result<[u8; 16], Error> {
    let mut u: [u8; 16] = random()?;
    u[6] = (u[6] & 0x0F) | 0x40;
    u[8] = (u[8] & 0x3F) | 0x80;
    Ok(u)
}

/// The prefix's system UUID (D797), created the first time a store of the
/// prefix is opened without one (the store lock held): it is the
/// machine's, as the user SID is the user's.
fn system_uuid(dir: &Path) -> Result<[u8; 16], Error> {
    let path = dir.join(SYSTEM_UUID);
    match std::fs::read(&path) {
        Ok(b) => {
            return <[u8; 16]>::try_from(b.as_slice())
                .map_err(|_| Error::Corrupt(format!("{} is not 16 bytes", path.display())));
        }
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
        Err(_) => {}
    }
    let u = new_system_uuid()?;
    let tmp = dir.join(format!("{SYSTEM_UUID}.tmp"));
    write_new(&tmp, &u)?;
    std::fs::rename(&tmp, &path)?;
    sync_dir(dir)?;
    Ok(u)
}

/// Create the store if `machine.hive` is missing (the store lock held).
fn create_if_needed(dir: &Path, user: &str, boot: &BootId) -> Result<(), Error> {
    if dir.join("machine.hive").exists() {
        for k in HiveKind::ALL {
            let [hive, log, ..] = files(dir, k);
            for p in [hive, log] {
                if !p.exists() {
                    return Err(Error::Corrupt(format!("{} is missing", p.display())));
                }
            }
        }
        return Ok(());
    }
    // A creation that never finished, or none yet: start over, the
    // machine's UUID too (a new store is a new machine, D797).
    let extra = [dir.join(SYSTEM_UUID)];
    for p in HiveKind::ALL.into_iter().flat_map(|k| files(dir, k)).chain(extra) {
        match std::fs::remove_file(&p) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    let sid = new_sid()?;
    let ctx = seed::Context { sid: &sid, user };
    create_hive(dir, HiveKind::Classes, &ctx, boot)?;
    create_hive(dir, HiveKind::User, &ctx, boot)?;
    testing::hit(CrashPoint::CreateHalfway);
    create_hive(dir, HiveKind::Machine, &ctx, boot)?;
    sync_dir(dir)?;
    Ok(())
}

impl Store {
    /// The store directory of the prefix whose `drive_c` is in `prefix`.
    pub fn dir(prefix: &Path) -> PathBuf {
        prefix.join("registry")
    }

    /// Create the store of `prefix` if it has none (`minwine run`'s prefix
    /// set-up); `user` is the prefix's user name.
    pub fn create_if_missing(prefix: &Path, user: &str) -> Result<(), Error> {
        let dir = Self::dir(prefix);
        if dir.join("machine.hive").exists() {
            return Ok(());
        }
        std::fs::create_dir_all(&dir)?;
        let boot = boot_id()?;
        let shared = Shared::open(&dir, &boot)?;
        let r = create_if_needed(&dir, user, &boot).and_then(|()| system_uuid(&dir).map(drop));
        shared.unlock_store();
        r
    }

    /// The random id the machine hive of `prefix` got when its store was
    /// created, without opening the store: another id, or `None` (no hive,
    /// or not one of ours), is another store (D1061).
    pub fn machine_hive_id(prefix: &Path) -> Option<[u8; 16]> {
        let mut head = [0u8; format::CHECKPOINT_ID_END];
        File::open(files(&Self::dir(prefix), HiveKind::Machine)[0].as_path()).ok()?.read_exact(&mut head).ok()?;
        format::checkpoint_hive_id(&head, HiveKind::Machine)
    }

    /// Open (creating if needed) the store of `prefix`.
    pub fn open(prefix: &Path, user: &str) -> Result<Store, Error> {
        Self::open_at_boot(prefix, user, boot_id()?)
    }

    /// [`open`](Self::open) as if the host's boot id were `boot` (tests).
    #[doc(hidden)]
    pub fn open_at_boot(prefix: &Path, user: &str, boot: BootId) -> Result<Store, Error> {
        let dir = Self::dir(prefix);
        std::fs::create_dir_all(&dir)?;
        let shared = Shared::open(&dir, &boot)?;
        let created = create_if_needed(&dir, user, &boot).and_then(|()| system_uuid(&dir));
        shared.unlock_store();
        let system_uuid = created?;
        let shared = Arc::new(shared);
        let user_hive = Hive::open(&dir, HiveKind::User, shared.clone(), boot)?;
        let identity = String::from_utf16_lossy(user_hive.identity());
        let sid = identity
            .strip_prefix(r"\REGISTRY\USER\")
            .filter(|s| s.starts_with("S-1-5-21-"))
            .ok_or_else(|| Error::Corrupt("the user hive is mounted nowhere".into()))?
            .to_string();
        let machine = Hive::open(&dir, HiveKind::Machine, shared.clone(), boot)?;
        let classes = Hive::open(&dir, HiveKind::Classes, shared.clone(), boot)?;
        for h in [&machine, &user_hive, &classes] {
            if String::from_utf16_lossy(h.identity()) != h.kind().identity(&sid) {
                return Err(Error::Corrupt(format!("the {} hive is mounted elsewhere", h.kind().stem())));
            }
        }
        let ctx = seed::Context { sid: &sid, user };
        for h in [&classes, &user_hive, &machine] {
            h.upgrade_seeds(&ctx)?;
        }
        Ok(Store { dir, shared, sid, system_uuid, machine, user: user_hive, classes })
    }

    /// The prefix user's SID.
    pub fn sid(&self) -> &str {
        &self.sid
    }

    /// The prefix machine's system UUID (D797), RFC 4122 random, in RFC
    /// order: the SMBIOS System Information's UUID.
    pub fn system_uuid(&self) -> [u8; 16] {
        self.system_uuid
    }

    /// Its directory, `<prefix>/registry`.
    pub fn path(&self) -> &Path {
        &self.dir
    }

    /// The store's change counter: it changes at every commit of any hive
    /// by any process of the prefix (D306).
    pub fn change_counter(&self) -> u32 {
        self.shared.counter(None)
    }

    /// Sleep until the store's change counter differs from `seen`, at most
    /// `timeout`. False if the timeout passed.
    pub fn wait_change(&self, seen: u32, timeout: Duration) -> bool {
        self.shared.wait(None, seen, timeout)
    }

    pub fn hive(&self, kind: HiveKind) -> &Hive {
        match kind {
            HiveKind::Machine => &self.machine,
            HiveKind::User => &self.user,
            HiveKind::Classes => &self.classes,
        }
    }
}
