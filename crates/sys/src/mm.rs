//! Guest address-space primitives (`mmap`, `mprotect`, `madvise`,
//! `munmap`) and host-owned stacks.
//!
//! **Why these functions can be safe.** Every guest operation is confined to
//! the guest range claimed with [`claim_guest_range`], and the claim
//! succeeds only if no host mapping intersects the range. A separate mapping
//! ledger records only mappings this module actually owns (D92):
//!
//! - every guest mapping uses `MAP_FIXED_NOREPLACE`, so it never replaces
//!   anything;
//! - copies, protection and decommit hold read leases on owned mappings;
//! - unmap/replacement hold the write lease. Thus a later host allocation in
//!   an unmapped hole cannot be mistaken for guest storage. Ordinary host
//!   allocations are normally well above the guest range, but safety does
//!   not rely on that placement. [`HostStack::new`] checks it anyway.
//!
//! So no Rust object lives in an owned guest mapping, and changing or unmapping
//! it cannot invalidate one. The VA manager (`runtime`) does the
//! Windows bookkeeping; this module only performs the operations.
//!
//! [`SharedPage`] is the one exception to anonymous memory: a memfd page
//! mapped read-only into the guest (over the VA manager's own reservation)
//! and read-write at a host address, so the host can update
//! `KUSER_SHARED_DATA`'s clocks while the guest reads them (D53).

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock, RwLockReadGuard};

use rustix::fs::MemfdFlags;
use rustix::io::Errno;
use rustix::mm::{Advice, MapFlags, MprotectFlags, ProtFlags};

const PAGE: u64 = 0x1000;

const EINVAL: i32 = Errno::INVAL.raw_os_error();
const EPERM: i32 = Errno::PERM.raw_os_error();
/// The `errno` of a `MAP_FIXED_NOREPLACE` request that overlaps an existing
/// mapping.
pub const EEXIST: i32 = Errno::EXIST.raw_os_error();

/// Host page protection. Writable and executable at once is allowed (D98).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prot {
    pub read: bool,
    pub write: bool,
    pub exec: bool,
}

impl Prot {
    pub const NONE: Prot = Prot { read: false, write: false, exec: false };
    pub const R: Prot = Prot { read: true, write: false, exec: false };
    pub const RW: Prot = Prot { read: true, write: true, exec: false };
    pub const RX: Prot = Prot { read: true, write: false, exec: true };
    pub const X: Prot = Prot { read: false, write: false, exec: true };
    pub const RWX: Prot = Prot { read: true, write: true, exec: true };

    /// The protection as `mmap` takes it.
    fn map_flags(self) -> ProtFlags {
        let mut f = ProtFlags::empty();
        f.set(ProtFlags::READ, self.read);
        f.set(ProtFlags::WRITE, self.write);
        f.set(ProtFlags::EXEC, self.exec);
        f
    }

    /// The protection as `mprotect` takes it.
    fn protect_flags(self) -> MprotectFlags {
        let mut f = MprotectFlags::empty();
        f.set(MprotectFlags::READ, self.read);
        f.set(MprotectFlags::WRITE, self.write);
        f.set(MprotectFlags::EXEC, self.exec);
        f
    }
}

static GUEST_RANGE: OnceLock<(u64, u64)> = OnceLock::new();
/// Actual sys-owned mappings, distinct from Windows reservation bookkeeping.
/// No callbacks/VM lock acquisition occur under a copy's read lease.
static OWNED: Line<RwLock<BTreeMap<u64, u64>>> = Line(RwLock::new(BTreeMap::new()));

/// The parts of the owned mappings that are not private anonymous memory:
/// views of a section or a file, and minwine's shared pages. Other addresses,
/// or other processes, can reach the same bytes, and a file view can stop
/// being readable when the file is truncated (D1063). Changed only under
/// [`OWNED`]'s write lock, so a lease pins it too.
static SHARED: RwLock<BTreeMap<u64, u64>> = RwLock::new(BTreeMap::new());

/// Held shared by every protection change of guest pages, and exclusively by
/// a direct copy ([`crate::guest_copy::GuestAccess::copy_direct`]) from its
/// check of the source to its last byte (D1063). Taken after the ownership
/// lease, never the other way round.
static PROTECTION: Line<RwLock<()>> = Line(RwLock::new(()));

/// A static on cache lines of its own (128 bytes: adjacent-line prefetch).
/// Every leased copy writes the ownership lock's word and every copy reads
/// the version, so neither may share a line with the other or with
/// anything else a copy touches.
#[repr(align(128))]
struct Line<T>(T);

impl<T> std::ops::Deref for Line<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

fn covers(regions: &BTreeMap<u64, u64>, addr: u64, end: u64) -> bool {
    let mut at = addr;
    while at < end {
        let Some((_, &next)) = regions.range(..=at).next_back() else { return false };
        if next <= at {
            return false;
        }
        at = next;
    }
    true
}

/// Pin ownership through a copy or permission operation. Never used in signal
/// context. Unmapping cannot expose a host allocation until the lease drops.
/// Bumped whenever the ownership map may change (under its write lock),
/// so a run a copy found owned can be remembered until then.
static OWNED_VERSION: Line<std::sync::atomic::AtomicU64> = Line(std::sync::atomic::AtomicU64::new(0));

/// The ownership map for a change: every holder of a lease has left, and
/// later leases see the new version.
/// Every copy that entered [`InFlight`] without the lease has left, too.
fn owned_write() -> io::Result<std::sync::RwLockWriteGuard<'static, BTreeMap<u64, u64>>> {
    let g = OWNED.write().map_err(|_| io::Error::other("guest mapping ownership lock poisoned"))?;
    // A locked RMW: visible to every thread before the change itself.
    OWNED_VERSION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    wait_in_flight();
    Ok(g)
}

/// One thread's count of copies in flight without the lease, alone on its
/// cache lines: only its owner writes it, so the locked add that enters
/// is never contended.
#[repr(align(128))]
struct Slot {
    busy: std::sync::atomic::AtomicU32,
    taken: std::sync::atomic::AtomicBool,
}

/// Every slot ever made. A thread takes a free one at its first unleased
/// copy and frees it when it exits, so there are as many as the most
/// threads that copied at once.
static SLOTS: std::sync::Mutex<Vec<&'static Slot>> = std::sync::Mutex::new(Vec::new());

struct Taken(&'static Slot);

impl Drop for Taken {
    fn drop(&mut self) {
        self.0.taken.store(false, std::sync::atomic::Ordering::Release);
    }
}

thread_local! {
    static SLOT: Taken = Taken(take_slot());
}

fn take_slot() -> &'static Slot {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    let mut slots = SLOTS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(s) = slots.iter().find(|s| !s.taken.load(Ordering::Acquire)) {
        s.taken.store(true, Ordering::Relaxed);
        return s;
    }
    let s: &'static Slot = Box::leak(Box::new(Slot { busy: AtomicU32::new(0), taken: AtomicBool::new(true) }));
    slots.push(s);
    s
}

/// After the version moved, wait for every copy in flight to leave. Both
/// sides use a locked RMW then a load (`SeqCst`), so a copy either shows in
/// its slot here or reads the new version and takes the lease.
fn wait_in_flight() {
    use std::sync::atomic::Ordering;
    for s in SLOTS.lock().unwrap_or_else(|p| p.into_inner()).iter() {
        let mut spins = 0u32;
        while s.busy.load(Ordering::SeqCst) != 0 {
            spins += 1;
            if spins < 256 {
                std::hint::spin_loop();
            } else {
                std::thread::yield_now();
            }
        }
    }
}

/// A copy into guest memory without the ownership lease: while it lives,
/// the calling thread's slot shows it, and no ownership change completes
/// ([`owned_write`] waits for it). Nothing in it may block or lock.
pub(crate) struct InFlight(&'static Slot);

impl InFlight {
    /// Enter, with the ownership version: a run the thread found owned
    /// under that version stays owned until this drops. `None` when the
    /// thread is exiting (its slot is gone): the copy takes the lease.
    pub(crate) fn enter() -> Option<(InFlight, u64)> {
        use std::sync::atomic::Ordering;
        let slot = SLOT.try_with(|t| t.0).ok()?;
        slot.busy.fetch_add(1, Ordering::SeqCst);
        Some((InFlight(slot), OWNED_VERSION.load(Ordering::SeqCst)))
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        use std::sync::atomic::{Ordering, compiler_fence};
        compiler_fence(Ordering::SeqCst);
        // Only this thread writes the count (a nested entry, none is
        // expected, restores it first). Release: the copy's stores land
        // before an unmap can follow.
        self.0.busy.store(self.0.busy.load(Ordering::Relaxed) - 1, Ordering::Release);
    }
}

/// The version of the ownership map, read under a lease.
pub(crate) fn owned_version() -> u64 {
    OWNED_VERSION.load(std::sync::atomic::Ordering::Relaxed)
}

/// The version of the ownership map, read without a lease (D312).
pub(crate) fn owned_version_acquire() -> u64 {
    OWNED_VERSION.load(std::sync::atomic::Ordering::Acquire)
}

/// The ownership lease alone, for several ranges checked with
/// [`leased_covers`] under one lease (batched guarded copies).
pub(crate) fn lease() -> io::Result<RwLockReadGuard<'static, BTreeMap<u64, u64>>> {
    OWNED.read().map_err(|_| io::Error::other("guest mapping ownership lock poisoned"))
}

/// The owned run `start..end` (adjacent mappings joined) that covers
/// `addr..addr + len`, if one does: the caller may skip the lookup for later
/// ranges inside it while it holds the same lease.
pub(crate) fn leased_run(regions: &BTreeMap<u64, u64>, addr: u64, len: u64) -> Option<(u64, u64)> {
    let end = addr.checked_add(len)?;
    let (&start, &first_end) = regions.range(..=addr).next_back()?;
    let mut at = first_end;
    if at <= addr {
        return None;
    }
    while at < end {
        match regions.get(&at) {
            Some(&next) if next > at => at = next,
            _ => return covers(regions, at, end).then_some((start, end)),
        }
    }
    Some((start, at))
}

pub(crate) fn owned(addr: u64, len: u64) -> io::Result<RwLockReadGuard<'static, BTreeMap<u64, u64>>> {
    let end = addr.checked_add(len).ok_or(err(EINVAL))?;
    let regions = OWNED.read().map_err(|_| io::Error::other("guest mapping ownership lock poisoned"))?;
    if !covers(&regions, addr, end) {
        return Err(err(EINVAL));
    }
    Ok(regions)
}

fn forget(regions: &mut BTreeMap<u64, u64>, addr: u64, end: u64) {
    let overlaps: Vec<_> = regions.range(..end).filter(|&(_, &e)| e > addr).map(|(&s, &e)| (s, e)).collect();
    for (s, e) in overlaps {
        regions.remove(&s);
        if s < addr {
            regions.insert(s, addr);
        }
        if e > end {
            regions.insert(end, e);
        }
    }
}

fn shared_map() -> std::sync::RwLockWriteGuard<'static, BTreeMap<u64, u64>> {
    SHARED.write().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `addr..end` is a view now (the caller holds the ownership write lock).
fn mark_shared(addr: u64, end: u64) {
    let mut shared = shared_map();
    forget(&mut shared, addr, end);
    shared.insert(addr, end);
}

/// Is all of `addr..end`, owned under the caller's lease, private anonymous
/// memory: reached through no other address?
pub(crate) fn private_memory(addr: u64, end: u64) -> bool {
    let shared = SHARED.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    // The ranges never overlap: the last one that starts before `end` ends last.
    shared.range(..end).next_back().is_none_or(|(_, &e)| e <= addr)
}

/// Keep every guest page's protection as it is until the guard drops. The
/// caller holds an ownership lease.
pub(crate) fn hold_protection() -> io::Result<std::sync::RwLockWriteGuard<'static, ()>> {
    PROTECTION.write().map_err(|_| io::Error::other("guest protection lock poisoned"))
}

/// Why [`claim_guest_range`] failed.
#[derive(Debug)]
pub enum ClaimError {
    /// `start..end` is empty or not page aligned.
    BadRange { start: u64, end: u64 },
    /// `/proc/self/maps` could not be asked.
    Maps(io::Error),
    /// A host mapping already lies in the range.
    Occupied { start: u64, end: u64, what: String },
    /// A different range was claimed earlier.
    AlreadyClaimed { start: u64, end: u64 },
}

impl fmt::Display for ClaimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClaimError::BadRange { start, end } => write!(f, "bad guest range {start:#x}..{end:#x}"),
            ClaimError::Maps(e) => write!(f, "cannot ask /proc/self/maps: {e}"),
            ClaimError::Occupied { start, end, what } => write!(
                f,
                "the guest address range is not free: host mapping {start:#x}..{end:#x} {what} lies inside it"
            ),
            ClaimError::AlreadyClaimed { start, end } => {
                write!(f, "a different guest range {start:#x}..{end:#x} is already claimed")
            }
        }
    }
}

impl std::error::Error for ClaimError {}

/// The first mapping in `maps` (the text of `/proc/<pid>/maps`) that
/// intersects `start..end`: its range and the rest of its line.
pub fn find_conflict(maps: &str, start: u64, end: u64) -> Option<(u64, u64, String)> {
    maps.lines().find_map(|line| {
        let (range, rest) = line.split_once(' ').unwrap_or((line, ""));
        let (a, b) = range.split_once('-')?;
        let (a, b) = (u64::from_str_radix(a, 16).ok()?, u64::from_str_radix(b, 16).ok()?);
        (a < end && b > start).then(|| (a, b, rest.trim().to_string()))
    })
}

/// Fails when any mapping of the process intersects `start..end`, or the
/// kernel does not say. The text of `/proc/self/maps` is read only to
/// describe the mapping found.
fn check_free(start: u64, end: u64) -> Result<(), ClaimError> {
    let Some((a, b)) = crate::procmap::first_conflict(start, end).map_err(ClaimError::Maps)? else {
        return Ok(());
    };
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    let what = find_conflict(&maps, a, b).map_or_else(String::new, |(_, _, what)| what);
    Err(ClaimError::Occupied { start: a, end: b, what })
}

/// Claim `start..end` for the guest. Fails if any host mapping intersects
/// it. Claiming the same range again succeeds; a different one fails.
/// The interval must be a subset of the fixed low guest range (D26, D92),
/// never an arbitrary empty part of the host allocator's address space.
pub fn claim_guest_range(start: u64, end: u64) -> Result<(), ClaimError> {
    if start >= end
        || !start.is_multiple_of(PAGE)
        || !end.is_multiple_of(PAGE)
        || start < nt_types::layout::GUEST_START
        || end > nt_types::layout::GUEST_END
    {
        return Err(ClaimError::BadRange { start, end });
    }
    if let Some(&(s, e)) = GUEST_RANGE.get() {
        return if (s, e) == (start, end) { Ok(()) } else { Err(ClaimError::AlreadyClaimed { start: s, end: e }) };
    }
    check_free(start, end)?;
    let claimed = *GUEST_RANGE.get_or_init(|| (start, end));
    if claimed != (start, end) {
        return Err(ClaimError::AlreadyClaimed { start: claimed.0, end: claimed.1 });
    }
    Ok(())
}

/// The claimed guest range, if any.
pub fn guest_range() -> Option<(u64, u64)> {
    GUEST_RANGE.get().copied()
}

fn err(errno: i32) -> io::Error {
    io::Error::from_raw_os_error(errno)
}

/// Check that `addr..addr+len` is non-empty, page aligned and inside the
/// claimed guest range.
fn check_guest(addr: u64, len: u64) -> io::Result<()> {
    let (start, end) = guest_range().ok_or(err(EPERM))?;
    let last = addr.checked_add(len).ok_or(err(EINVAL))?;
    if len == 0 || !addr.is_multiple_of(PAGE) || !len.is_multiple_of(PAGE) || addr < start || last > end {
        return Err(err(EINVAL));
    }
    Ok(())
}

/// [`check_guest`], then the ownership lease over the range: for an
/// operation on owned guest pages outside this module (write watches).
pub(crate) fn owned_guest(addr: u64, len: u64) -> io::Result<RwLockReadGuard<'static, BTreeMap<u64, u64>>> {
    check_guest(addr, len)?;
    owned(addr, len)
}

/// Map anonymous private memory at exactly `addr` with `MAP_FIXED_NOREPLACE`.
/// Fails with `EEXIST` if anything is mapped there already.
pub fn map_fixed_noreplace(addr: u64, len: u64, prot: Prot) -> io::Result<()> {
    check_guest(addr, len)?;
    let prot = prot.map_flags();
    let mut regions = owned_write()?;
    let flags = MapFlags::PRIVATE | MapFlags::FIXED_NOREPLACE;
    // SAFETY: MAP_FIXED_NOREPLACE never replaces an existing mapping, and the
    // range is inside the claimed guest range, where no Rust object lives.
    let p = unsafe { rustix::mm::mmap_anonymous(addr as *mut _, len as usize, prot, flags) }?;
    if p as u64 != addr {
        // A kernel that ignores the flag treats `addr` as a hint. Undo the
        // mapping we did not ask for.
        // SAFETY: `p` is the mapping just created by this call; nothing else
        // refers to it.
        let _ = unsafe { rustix::mm::munmap(p, len as usize) };
        return Err(err(EEXIST));
    }
    regions.insert(addr, addr + len);
    Ok(())
}

/// Change the protection of guest pages.
pub fn protect(addr: u64, len: u64, prot: Prot) -> io::Result<()> {
    check_guest(addr, len)?;
    let _owned = owned(addr, len)?;
    protect_owned(addr, len, prot.protect_flags())
}

fn protect_owned(addr: u64, len: u64, flags: MprotectFlags) -> io::Result<()> {
    let _changing = PROTECTION.read().map_err(|_| io::Error::other("guest protection lock poisoned"))?;
    // SAFETY: the caller holds an ownership lease over these mapped guest
    // bytes. Unmap/host reuse cannot invalidate it; no Rust object lives here.
    Ok(unsafe { rustix::mm::mprotect(addr as *mut _, len as usize, flags) }?)
}

/// Decommit guest pages: make them inaccessible and drop their contents, so
/// they read as zero when committed again. The range stays mapped.
pub fn decommit(addr: u64, len: u64) -> io::Result<()> {
    check_guest(addr, len)?;
    let _owned = owned(addr, len)?;
    protect_owned(addr, len, MprotectFlags::empty())?;
    // SAFETY: the ownership lease prevents unmap/host reuse until this returns;
    // dropping these guest pages' anonymous contents cannot affect Rust objects.
    Ok(unsafe { rustix::mm::madvise(addr as *mut _, len as usize, Advice::LinuxDontNeed) }?)
}

/// Unmap guest pages.
pub fn unmap(addr: u64, len: u64) -> io::Result<()> {
    check_guest(addr, len)?;
    let mut regions = owned_write()?;
    if !covers(&regions, addr, addr + len) {
        return Err(err(EINVAL));
    }
    // SAFETY: these mappings are registered as guest-owned, and the write
    // lease excludes copies while they are unmapped and ownership removed.
    let r = unsafe { rustix::mm::munmap(addr as *mut _, len as usize) };
    // Fail conservatively too: never leave ownership of an uncertain mapping
    // available to safe copies. Other threads cannot copy until we unlock.
    forget(&mut regions, addr, addr + len);
    forget(&mut shared_map(), addr, addr + len);
    Ok(r?)
}

/// One page of shared memory (a memfd): read-write at a host address,
/// mappable read-only into the guest. The host mapping is unmapped on drop;
/// guest mappings belong to the VA manager.
#[derive(Debug)]
pub struct SharedPage {
    fd: OwnedFd,
    host: u64,
}

impl SharedPage {
    pub const SIZE: usize = PAGE as usize;

    /// A zero-filled page.
    pub fn new() -> io::Result<SharedPage> {
        let fd = rustix::fs::memfd_create(c"minwine-shared", MemfdFlags::CLOEXEC)?;
        rustix::fs::ftruncate(&fd, PAGE)?;
        let rw = ProtFlags::READ | ProtFlags::WRITE;
        // SAFETY: a NULL address lets the kernel choose a free range, so no
        // existing mapping is affected; the fd is a page-sized memfd.
        let p = unsafe { rustix::mm::mmap(core::ptr::null_mut(), PAGE as usize, rw, MapFlags::SHARED, &fd, 0) }?;
        let page = SharedPage { fd, host: p as u64 };
        if let Some((start, end)) = guest_range()
            && page.host < end
            && page.host + PAGE > start
        {
            return Err(io::Error::other("the kernel placed a shared page inside the guest range"));
        }
        Ok(page)
    }

    fn check(&self, off: usize, len: usize, align: usize) -> io::Result<u64> {
        if off.checked_add(len).is_none_or(|e| e > Self::SIZE) || !off.is_multiple_of(align) {
            return Err(err(EINVAL));
        }
        Ok(self.host + off as u64)
    }

    /// Copy `data` in at `off` (setup, before the guest maps it).
    pub fn write(&self, off: usize, data: &[u8]) -> io::Result<()> {
        let at = self.check(off, data.len(), 1)?;
        // SAFETY: `at..at+len` lies in our own host mapping of the page
        // (checked), which no Rust object aliases.
        unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), at as *mut u8, data.len()) };
        Ok(())
    }

    /// An atomic release store of a naturally aligned `u32` at `off`.
    pub fn store_u32(&self, off: usize, v: u32) -> io::Result<()> {
        let at = self.check(off, 4, 4)?;
        // SAFETY: `at` is 4-byte aligned inside our own mapping, which lives
        // as long as `self`; all host accesses to it are atomic.
        let a = unsafe { AtomicU32::from_ptr(at as *mut u32) };
        a.store(v, Ordering::Release);
        Ok(())
    }

    /// An atomic release store of a naturally aligned `u64` at `off`.
    pub fn store_u64(&self, off: usize, v: u64) -> io::Result<()> {
        let at = self.check(off, 8, 8)?;
        // SAFETY: as for `store_u32`, 8-byte aligned.
        let a = unsafe { AtomicU64::from_ptr(at as *mut u64) };
        a.store(v, Ordering::Release);
        Ok(())
    }

    /// An atomic load of a naturally aligned `u32` at `off`.
    pub fn load_u32(&self, off: usize) -> io::Result<u32> {
        let at = self.check(off, 4, 4)?;
        // SAFETY: as for `store_u32`.
        let a = unsafe { AtomicU32::from_ptr(at as *mut u32) };
        Ok(a.load(Ordering::Acquire))
    }

    /// An atomic load of a naturally aligned `u64` at `off`.
    pub fn load_u64(&self, off: usize) -> io::Result<u64> {
        let at = self.check(off, 8, 8)?;
        // SAFETY: as for `store_u64`.
        let a = unsafe { AtomicU64::from_ptr(at as *mut u64) };
        Ok(a.load(Ordering::Acquire))
    }

    /// Map the page read-only at the guest address `addr`, replacing the
    /// guest page there (`MAP_FIXED`). The caller owns `addr` in its VA
    /// manager: this is only for a page it reserved itself.
    pub fn map_into_guest(&self, addr: u64) -> io::Result<()> {
        check_guest(addr, PAGE)?;
        let mut regions = owned_write()?;
        if !covers(&regions, addr, addr + PAGE) {
            return Err(err(EINVAL));
        }
        let flags = MapFlags::SHARED | MapFlags::FIXED;
        // SAFETY: the page lies inside the claimed guest range, where no
        // Rust object lives, and the caller reserved it; replacing it with
        // a read-only view of the memfd affects only guest memory.
        let p = unsafe { rustix::mm::mmap(addr as *mut _, PAGE as usize, ProtFlags::READ, flags, &self.fd, 0) };
        if let Err(e) = p {
            forget(&mut regions, addr, addr + PAGE);
            return Err(e.into());
        }
        mark_shared(addr, addr + PAGE);
        Ok(())
    }
}

impl Drop for SharedPage {
    fn drop(&mut self) {
        // SAFETY: the host mapping was created by `SharedPage::new` and is
        // owned by this value; only atomics through `self` touched it.
        let _ = unsafe { rustix::mm::munmap(self.host as *mut _, PAGE as usize) };
    }
}

/// A zero-filled memfd of whole pages mapped read-write at a host address,
/// which the guest may also map read-write (D421): the fast-sync arena,
/// whose words guest code and the host change with atomics. The host only
/// ever touches its own mapping, so whatever the guest does to its view
/// (unmap it, protect it, write garbage) cannot fault the host. Every host
/// access is atomic.
#[derive(Debug)]
pub struct SharedRegion {
    fd: OwnedFd,
    host: u64,
    len: u64,
}

impl SharedRegion {
    /// A zero-filled region of `len` bytes (a non-zero multiple of the page
    /// size).
    pub fn new(len: u64) -> io::Result<SharedRegion> {
        if len == 0 || !len.is_multiple_of(PAGE) || len > isize::MAX as u64 {
            return Err(err(EINVAL));
        }
        let fd = rustix::fs::memfd_create(c"minwine-fastsync", MemfdFlags::CLOEXEC)?;
        rustix::fs::ftruncate(&fd, len)?;
        let rw = ProtFlags::READ | ProtFlags::WRITE;
        // SAFETY: a NULL address lets the kernel choose a free range, so no
        // existing mapping is affected; the fd is a `len`-byte memfd.
        let p = unsafe { rustix::mm::mmap(core::ptr::null_mut(), len as usize, rw, MapFlags::SHARED, &fd, 0) }?;
        let region = SharedRegion { fd, host: p as u64, len };
        if let Some((start, end)) = guest_range()
            && region.host < end
            && region.host + len > start
        {
            return Err(io::Error::other("the kernel placed a shared region inside the guest range"));
        }
        Ok(region)
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn at(&self, off: u64, size: u64) -> io::Result<u64> {
        if off.checked_add(size).is_none_or(|e| e > self.len) || !off.is_multiple_of(size) {
            return Err(err(EINVAL));
        }
        Ok(self.host + off)
    }

    /// The naturally aligned `u64` at `off`, as an atomic.
    pub fn u64_at(&self, off: u64) -> io::Result<&AtomicU64> {
        let at = self.at(off, 8)?;
        // SAFETY: `at` is 8-byte aligned inside our own mapping (checked),
        // which lives as long as `self` and which no Rust object aliases;
        // every access to it through `self` is atomic.
        Ok(unsafe { AtomicU64::from_ptr(at as *mut u64) })
    }

    /// The naturally aligned `u32` at `off`, as an atomic.
    pub fn u32_at(&self, off: u64) -> io::Result<&AtomicU32> {
        let at = self.at(off, 4)?;
        // SAFETY: as for `u64_at`, 4-byte aligned.
        Ok(unsafe { AtomicU32::from_ptr(at as *mut u32) })
    }

    /// Map the whole region read-write at the guest address `addr`,
    /// replacing the guest pages there (`MAP_FIXED`). The caller owns
    /// `addr..addr+len` in its VA manager: this is only for pages it
    /// reserved itself.
    pub fn map_into_guest(&self, addr: u64) -> io::Result<()> {
        check_guest(addr, self.len)?;
        let mut regions = owned_write()?;
        if !covers(&regions, addr, addr + self.len) {
            return Err(err(EINVAL));
        }
        let (rw, flags) = (ProtFlags::READ | ProtFlags::WRITE, MapFlags::SHARED | MapFlags::FIXED);
        // SAFETY: the range lies inside the claimed guest range, where no
        // Rust object lives, and the caller reserved it; replacing it with
        // a view of the memfd affects only guest memory.
        let p = unsafe { rustix::mm::mmap(addr as *mut _, self.len as usize, rw, flags, &self.fd, 0) };
        if let Err(e) = p {
            forget(&mut regions, addr, addr + self.len);
            return Err(e.into());
        }
        mark_shared(addr, addr + self.len);
        Ok(())
    }
}

impl Drop for SharedRegion {
    fn drop(&mut self) {
        // SAFETY: the host mapping was created by `SharedRegion::new` and is
        // owned by this value; the references `u64_at`/`u32_at` handed out
        // borrow `self`, so none outlives it.
        let _ = unsafe { rustix::mm::munmap(self.host as *mut _, self.len as usize) };
    }
}

/// A part of a file laid over guest pages by [`Backing::map_over`]: `len`
/// bytes from `offset` at `addr`, all page multiples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FilePiece {
    pub addr: u64,
    pub len: u64,
    pub offset: u64,
    pub prot: Prot,
}

/// The host object behind a file section and its views (D170): a private
/// `F_DUPFD_CLOEXEC` duplicate of a file's descriptor, or a memfd for a
/// pagefile section. The descriptor never leaves this type and never
/// becomes a handle value; it closes when the last owner drops it. Views
/// map it directly, so every view, `pread` and `pwrite` of the file share
/// one page cache: no byte is ever copied to stand in for a mapping.
pub struct Backing {
    file: std::fs::File,
    anonymous: bool,
    /// Dropped with the backing: what must live exactly as long as the
    /// section or a view does (an image section's share-catalog record,
    /// D445).
    keep: Option<Box<dyn Send + Sync>>,
}

impl fmt::Debug for Backing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Backing")
            .field("file", &self.file)
            .field("anonymous", &self.anonymous)
            .field("keep", &self.keep.is_some())
            .finish()
    }
}

impl Backing {
    /// A backing over `file`'s inode. The duplicate shares the open file
    /// description, whose offset nothing here reads or moves.
    pub fn of_file(file: &std::fs::File) -> io::Result<Backing> {
        Ok(Backing { file: file.try_clone()?, anonymous: false, keep: None })
    }

    /// A zero-filled memfd of `size` bytes (a pagefile section).
    pub fn anonymous(size: u64) -> io::Result<Backing> {
        if i64::try_from(size).is_err() {
            return Err(err(EINVAL));
        }
        let fd = rustix::fs::memfd_create(c"minwine-section", MemfdFlags::CLOEXEC)?;
        rustix::fs::ftruncate(&fd, size)?;
        Ok(Backing { file: std::fs::File::from(fd), anonymous: true, keep: None })
    }

    /// Write `data` at `offset` of a memfd backing: an image section's
    /// laid-out image (D445). A file's backing is never written here.
    pub fn write_at(&self, offset: u64, data: &[u8]) -> io::Result<()> {
        use std::os::unix::fs::FileExt;
        if !self.anonymous {
            return Err(err(EINVAL));
        }
        self.file.write_all_at(data, offset)
    }

    /// Keep `k` alive exactly as long as the backing (D445).
    pub fn with_keepalive(mut self, k: Box<dyn Send + Sync>) -> Backing {
        self.keep = Some(k);
        self
    }

    /// A backing over a descriptor received from a parent (D271): a file's
    /// duplicate, or a pagefile section's memfd (`anonymous`).
    pub fn from_fd(fd: OwnedFd, anonymous: bool) -> Backing {
        Backing { file: std::fs::File::from(fd), anonymous, keep: None }
    }

    /// The backing's descriptor, to hand to a child (D271).
    pub fn descriptor(&self) -> std::os::fd::BorrowedFd<'_> {
        use std::os::fd::AsFd;
        self.file.as_fd()
    }

    /// A pagefile section's memfd rather than a file.
    pub fn is_anonymous(&self) -> bool {
        self.anonymous
    }

    /// Map `len` bytes of the backing from `offset` at exactly the guest
    /// address `addr`: `MAP_SHARED`, or `MAP_PRIVATE` (copy-on-write) when
    /// `shared` is false, always with `MAP_FIXED_NOREPLACE`, so nothing is
    /// ever replaced. The range enters the ownership ledger in the same
    /// write lease, so guarded copies and the mapping never disagree.
    /// Fails with `EEXIST` if anything is mapped there.
    pub fn map_into_guest(&self, addr: u64, len: u64, prot: Prot, offset: u64, shared: bool) -> io::Result<()> {
        check_guest(addr, len)?;
        if i64::try_from(offset).is_err() || !offset.is_multiple_of(PAGE) {
            return Err(err(EINVAL));
        }
        let prot = prot.map_flags();
        let mut regions = owned_write()?;
        let flags = (if shared { MapFlags::SHARED } else { MapFlags::PRIVATE }) | MapFlags::FIXED_NOREPLACE;
        // SAFETY: MAP_FIXED_NOREPLACE never replaces an existing mapping, and
        // the range is inside the claimed guest range, where no Rust object
        // lives; the descriptor is our own.
        let p = unsafe { rustix::mm::mmap(addr as *mut _, len as usize, prot, flags, &self.file, offset) }?;
        if p as u64 != addr {
            // SAFETY: `p` is the mapping just created by this call; nothing
            // else refers to it.
            let _ = unsafe { rustix::mm::munmap(p, len as usize) };
            return Err(err(EEXIST));
        }
        regions.insert(addr, addr + len);
        mark_shared(addr, addr + len);
        Ok(())
    }

    /// Read `buf.len()` bytes at `offset`; a file that ends first is an
    /// error (`UnexpectedEof`). A `pread`, so a truncated file never faults
    /// the host.
    pub fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        use std::os::unix::fs::FileExt;
        self.file.read_exact_at(buf, offset)
    }

    /// Lay parts of the backing over guest pages the caller's VA manager
    /// reserved itself (`MAP_FIXED | MAP_PRIVATE`: copy-on-write, the file is
    /// never written): a DLL's sections, each at its place in the image
    /// (D1064). Every piece must lie in owned guest memory; its pages lose
    /// their contents. The pieces enter the ledger of non-private memory in
    /// the same write lease (D1063).
    ///
    /// `EPERM` and `EACCES` (an executable piece of a `noexec` mount) leave
    /// the piece and the ones after it as they were: the kernel checks them
    /// before it replaces anything.
    pub fn map_over(&self, pieces: &[FilePiece]) -> io::Result<()> {
        for p in pieces {
            check_guest(p.addr, p.len)?;
            if i64::try_from(p.offset).is_err() || !p.offset.is_multiple_of(PAGE) {
                return Err(err(EINVAL));
            }
        }
        let mut regions = owned_write()?;
        if !pieces.iter().all(|p| covers(&regions, p.addr, p.addr + p.len)) {
            return Err(err(EINVAL));
        }
        let flags = MapFlags::PRIVATE | MapFlags::FIXED;
        for p in pieces {
            let prot = p.prot.map_flags();
            // SAFETY: the piece lies inside the claimed guest range, where no
            // Rust object lives, on pages this module owns (checked under the
            // write lease, which excludes copies); replacing them affects only
            // guest memory. The descriptor is our own.
            let r = unsafe { rustix::mm::mmap(p.addr as *mut _, p.len as usize, prot, flags, &self.file, p.offset) };
            if let Err(e) = r {
                if !matches!(e, Errno::PERM | Errno::ACCESS) {
                    forget(&mut regions, p.addr, p.addr + p.len);
                }
                return Err(e.into());
            }
            mark_shared(p.addr, p.addr + p.len);
        }
        Ok(())
    }

    /// Write the dirty pages of `offset..offset + len` to the file and wait
    /// for that (`FlushViewOfFile`: data only, no metadata). A memfd has
    /// nothing to write.
    pub fn sync_range(&self, offset: u64, len: u64) -> io::Result<()> {
        if self.anonymous || len == 0 {
            return Ok(());
        }
        let off = i64::try_from(offset).map_err(|_| err(EINVAL))?;
        let n = i64::try_from(len).map_err(|_| err(EINVAL))?;
        let flags = libc::SYNC_FILE_RANGE_WAIT_BEFORE | libc::SYNC_FILE_RANGE_WRITE | libc::SYNC_FILE_RANGE_WAIT_AFTER;
        // `rustix` 1.1.6 has no `sync_file_range`, so this one stays on `libc`
        // (D724).
        // SAFETY: plain syscall on our own descriptor; it touches no memory.
        let r = unsafe { libc::sync_file_range(self.file.as_raw_fd(), off, n, flags) };
        if r != 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    /// Make the backing `size` bytes long, more than it is (D1301). `ENOSPC`
    /// when its file system has no room for what is new: a file of Windows
    /// takes its space when it grows, a sparse one of the host would not.
    pub fn grow(&self, size: u64) -> io::Result<()> {
        let more = size.saturating_sub(self.file.metadata()?.len());
        let fs = rustix::fs::fstatvfs(&self.file)?;
        // A tmpfs without a limit has no size at all.
        if fs.f_blocks != 0 && more > fs.f_bavail.saturating_mul(fs.f_frsize) {
            return Err(io::Error::from_raw_os_error(libc::ENOSPC));
        }
        // Its last byte is allocated rather than its length set, which would
        // cut off what another writer appends meanwhile.
        match rustix::fs::fallocate(&self.file, rustix::fs::FallocateFlags::empty(), size.saturating_sub(1), 1) {
            Err(Errno::OPNOTSUPP | Errno::NOSYS) => self.file.set_len(size),
            r => Ok(r?),
        }
    }

    /// The backing's current size, its device and its inode.
    pub fn stat(&self) -> io::Result<(u64, u64, u64)> {
        use std::os::unix::fs::MetadataExt;
        let m = self.file.metadata()?;
        Ok((m.len(), m.dev(), m.ino()))
    }
}

/// A host-owned stack outside the guest range: read-write, with an
/// inaccessible guard region below it. Unmapped on drop. Used for the
/// per-thread host gate stack (plan §4.2, D761) and the signal stack.
///
/// The usable pages are committed by the kernel as they are first
/// touched, so a large stack costs address space, not memory.
#[derive(Debug)]
pub struct HostStack {
    /// Start of the mapping (the guard region).
    base: u64,
    /// Whole mapping, guard region included.
    len: u64,
    /// The guard region's length.
    guard: u64,
}

impl HostStack {
    /// Map a stack of `size` usable bytes (rounded up to pages) with a
    /// one-page guard.
    pub fn new(size: u64) -> io::Result<HostStack> {
        HostStack::with_guard(size, PAGE)
    }

    /// Map a stack of `size` usable bytes above an inaccessible guard
    /// region of `guard` bytes (both rounded up to pages). A frame larger
    /// than the guard can step over it, so the guard is sized for the
    /// largest frame expected of the code that runs there.
    pub fn with_guard(size: u64, guard: u64) -> io::Result<HostStack> {
        let usable = size.checked_next_multiple_of(PAGE).filter(|&s| s > 0).ok_or(err(EINVAL))?;
        let guard = guard.checked_next_multiple_of(PAGE).filter(|&g| g > 0).ok_or(err(EINVAL))?;
        let len = usable.checked_add(guard).ok_or(err(EINVAL))?;
        let (rw, flags) = (ProtFlags::READ | ProtFlags::WRITE, MapFlags::PRIVATE | MapFlags::STACK);
        // SAFETY: a NULL address lets the kernel choose a free range, so no
        // existing mapping is affected.
        let p = unsafe { rustix::mm::mmap_anonymous(core::ptr::null_mut(), len as usize, rw, flags) }?;
        // Owned from here on, so every error path below unmaps it.
        let stack = HostStack { base: p as u64, len, guard };
        if let Some((start, end)) = guest_range()
            && stack.base < end
            && stack.base + len > start
        {
            return Err(io::Error::other("the kernel placed a host stack inside the guest range"));
        }
        // SAFETY: the guard region is the first `guard` bytes of the
        // mapping created above, which nothing else refers to.
        unsafe { rustix::mm::mprotect(p, guard as usize, MprotectFlags::empty()) }?;
        Ok(stack)
    }

    /// The lowest usable address (just above the guard region).
    pub fn limit(&self) -> u64 {
        self.base + self.guard
    }

    /// The top of the stack (exclusive), 16-byte aligned.
    pub fn top(&self) -> u64 {
        self.base + self.len
    }
}

impl Drop for HostStack {
    fn drop(&mut self) {
        // SAFETY: the mapping was created by `HostStack::with_guard` and is owned by
        // this value; only addresses of it were ever handed out.
        let _ = unsafe { rustix::mm::munmap(self.base as *mut _, self.len as usize) };
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::Once;

    /// The range the tests claim: the same as the real guest range, so
    /// tests in this binary agree with each other.
    pub(crate) const TEST_START: u64 = 0x1_0000;
    pub(crate) const TEST_END: u64 = 0x4000_0000_0000;

    /// Claim the range once for the whole test binary. The claim asks
    /// `/proc/self/maps`, and tests run in parallel: without this `Once`, a
    /// second caller could ask after another test had claimed the
    /// range and mapped a guest page, and fail with `Occupied` even though
    /// the range was free when it started.
    pub(crate) fn claim() {
        static CLAIM: Once = Once::new();
        CLAIM.call_once(|| {
            claim_guest_range(TEST_START, TEST_END).expect("guest range free in the test process");
        });
    }

    #[test]
    fn ownership_ledger_covers_adjacent_mappings_and_splits_releases() {
        let mut regions = BTreeMap::from([(0x1000, 0x3000), (0x3000, 0x4000), (0x5000, 0x6000)]);
        assert!(covers(&regions, 0x1800, 0x3800));
        assert!(covers(&regions, 0x1000, 0x4000));
        assert!(!covers(&regions, 0x800, 0x1800));
        assert!(!covers(&regions, 0x3800, 0x5800));
        forget(&mut regions, 0x2000, 0x3800);
        assert_eq!(regions, BTreeMap::from([(0x1000, 0x2000), (0x3800, 0x4000), (0x5000, 0x6000)]));
        assert!(!covers(&regions, 0x1800, 0x3801));
        assert!(covers(&regions, 0x3800, 0x4000));
        forget(&mut regions, 0, 0x5800);
        assert_eq!(regions, BTreeMap::from([(0x5800, 0x6000)]));
    }

    /// Private anonymous memory is told from views, and an address mapped
    /// again is what it is now (D1063).
    #[test]
    fn views_are_not_private_memory() {
        claim();
        let a = 0x2000_00A0_0000;
        map_fixed_noreplace(a, 3 * PAGE, Prot::RW).unwrap();
        map_fixed_noreplace(a + 4 * PAGE, PAGE, Prot::RW).unwrap();
        assert!(private_memory(a, a + 3 * PAGE));
        // A page of it replaced by a shared one.
        let page = SharedPage::new().unwrap();
        page.map_into_guest(a + PAGE).unwrap();
        assert!(!private_memory(a, a + 3 * PAGE));
        assert!(!private_memory(a + 2 * PAGE - 1, a + 2 * PAGE));
        assert!(private_memory(a, a + PAGE) && private_memory(a + 2 * PAGE, a + 3 * PAGE));
        // A view of a section, between two private mappings.
        let section = Backing::anonymous(PAGE).unwrap();
        section.map_into_guest(a + 3 * PAGE, PAGE, Prot::RW, 0, true).unwrap();
        assert!(!private_memory(a + 2 * PAGE, a + 5 * PAGE));
        assert!(private_memory(a + 4 * PAGE, a + 5 * PAGE));
        // A failed mapping marks nothing; an unmap forgets.
        assert!(section.map_into_guest(a + 4 * PAGE, PAGE, Prot::RW, 0, true).is_err());
        assert!(private_memory(a + 4 * PAGE, a + 5 * PAGE));
        unmap(a, 5 * PAGE).unwrap();
        map_fixed_noreplace(a, 5 * PAGE, Prot::RW).unwrap();
        assert!(private_memory(a, a + 5 * PAGE));
        unmap(a, 5 * PAGE).unwrap();
    }

    #[test]
    fn find_conflict_reports_intersections_only() {
        let maps = "\
00010000-00020000 r--p 00000000 00:00 0
555555554000-555555556000 r--p 00000000 08:01 42   /usr/bin/minwine
7ffff7fc1000-7ffff7fc5000 r--p 00000000 00:00 0    [vvar]
";
        assert_eq!(find_conflict(maps, 0x2_0000, 0x4000_0000_0000), None);
        let (a, b, what) = find_conflict(maps, 0x1_0000, 0x4000_0000_0000).unwrap();
        assert_eq!((a, b), (0x1_0000, 0x2_0000));
        assert!(what.starts_with("r--p"));
        let (_, _, what) = find_conflict(maps, 0x5555_0000_0000, 0x5556_0000_0000).unwrap();
        assert!(what.ends_with("/usr/bin/minwine"));
        assert_eq!(find_conflict("garbage\n\n", 0, u64::MAX), None);
    }

    #[test]
    fn an_occupied_range_is_refused_with_its_mapping_named() {
        claim();
        // Addresses no other test uses.
        let a = 0x3200_0000_0000;
        check_free(a, a + 0x10_0000).unwrap();
        map_fixed_noreplace(a + 0x1_0000, PAGE, Prot::R).unwrap();
        let e = check_free(a, a + 0x10_0000).unwrap_err();
        assert!(
            matches!(&e, ClaimError::Occupied { start, end, what }
                if (*start, *end) == (a + 0x1_0000, a + 0x1_1000) && what.starts_with("r--p")),
            "{e}"
        );
        check_free(a, a + 0x1_0000).unwrap();
        check_free(a + 0x1_1000, a + 0x10_0000).unwrap();
        unmap(a + 0x1_0000, PAGE).unwrap();
        // A file's mapping is named by its path: this program's own code.
        let code = check_free as fn(u64, u64) -> Result<(), ClaimError> as usize as u64 & !(PAGE - 1);
        let e = check_free(code, code + PAGE).unwrap_err().to_string();
        assert!(e.contains(std::env::current_exe().unwrap().to_str().unwrap()), "{e}");
    }

    #[test]
    fn claim_is_idempotent_and_exclusive() {
        claim();
        claim();
        assert!(matches!(claim_guest_range(0x2_0000, 0x3_0000), Err(ClaimError::AlreadyClaimed { .. })));
        assert!(matches!(claim_guest_range(0x3_0000, 0x2_0000), Err(ClaimError::BadRange { .. })));
        assert!(matches!(claim_guest_range(0, TEST_END), Err(ClaimError::BadRange { .. })));
        assert!(matches!(claim_guest_range(TEST_START, 0x8000_0000_0000), Err(ClaimError::BadRange { .. })));
    }

    #[test]
    fn reads_without_a_lease_never_outlive_an_ownership_change() {
        claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let mem = crate::guest_copy::GuestAccess::new().unwrap();
        let a = 0x2000_0060_0000;
        let mut b = [0u8; 4];
        for round in 0..3u8 {
            map_fixed_noreplace(a, 0x1000, Prot::RW).unwrap();
            mem.write(a, &[round; 4]).unwrap();
            // The first read finds the run under the lease, the next ones
            // reuse it without one.
            for _ in 0..3 {
                mem.read(a, &mut b).unwrap();
                assert_eq!(b, [round; 4]);
            }
            unmap(a, 0x1000).unwrap();
            // The remembered run is stale now: the hole is not guest storage.
            assert!(mem.read(a, &mut b).is_err(), "round {round}: a read after the unmap");
            assert!(mem.read_parts(&mut [(a, &mut b[..])]).is_err());
        }
    }

    #[test]
    fn writes_without_a_lease_never_outlive_an_ownership_change() {
        claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let mem = crate::guest_copy::GuestAccess::new().unwrap();
        let a = 0x2000_0070_0000;
        let mut b = [0u8; 4];
        for round in 0..3u8 {
            map_fixed_noreplace(a, 0x1000, Prot::RW).unwrap();
            // The first write finds the run under the lease, the next ones
            // reuse it without one, alone and in batches.
            for i in 0..3u8 {
                mem.write(a, &[round + i; 4]).unwrap();
                mem.read(a, &mut b).unwrap();
                assert_eq!(b, [round + i; 4]);
            }
            mem.write_parts(&[(a, &[9; 2]), (a + 2, &[8; 2])]).unwrap();
            mem.read(a, &mut b).unwrap();
            assert_eq!(b, [9, 9, 8, 8]);
            unmap(a, 0x1000).unwrap();
            // The remembered run is stale now: the hole is not guest storage.
            assert!(mem.write(a, &[1; 4]).is_err(), "round {round}: a write after the unmap");
            assert!(mem.write_parts(&[(a, &[1; 4])]).is_err());
        }
    }

    #[test]
    fn an_ownership_change_waits_for_unleased_copies_in_flight() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::mpsc;
        claim();
        let a = 0x2000_0090_0000;
        map_fixed_noreplace(a, 0x1000, Prot::RW).unwrap();
        let (entered, go) = (mpsc::channel(), mpsc::channel::<()>());
        let copier = std::thread::spawn(move || {
            let (in_flight, _) = InFlight::enter().expect("the thread has a slot");
            entered.0.send(()).unwrap();
            go.1.recv().unwrap();
            drop(in_flight);
        });
        entered.1.recv().unwrap();
        let done = std::sync::Arc::new(AtomicBool::new(false));
        let unmapper = {
            let done = done.clone();
            std::thread::spawn(move || {
                unmap(a, 0x1000).unwrap();
                done.store(true, Ordering::Release);
            })
        };
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!done.load(Ordering::Acquire), "the unmap finished while a copy was in flight");
        go.0.send(()).unwrap();
        copier.join().unwrap();
        unmapper.join().unwrap();
        assert!(done.load(Ordering::Acquire));
    }

    #[test]
    fn a_racing_unleased_write_never_lands_in_a_host_mapping() {
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
        claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let a = 0x2000_0080_0000;
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let landed = std::sync::Arc::new(AtomicU64::new(0));
        let writers: Vec<_> = (0..4)
            .map(|_| {
                let (stop, landed) = (stop.clone(), landed.clone());
                std::thread::spawn(move || {
                    let _alt = crate::signals::install_fault_handlers().unwrap();
                    let mem = crate::guest_copy::GuestAccess::new().unwrap();
                    while !stop.load(Ordering::Relaxed) {
                        if mem.write(a + 0x10, &[0xAB; 8]).is_ok() {
                            landed.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                })
            })
            .collect();
        for _ in 0..1000 {
            map_fixed_noreplace(a, 0x1000, Prot::RW).unwrap();
            let before = landed.load(Ordering::Relaxed);
            while landed.load(Ordering::Relaxed) < before + 8 {
                std::hint::spin_loop();
            }
            unmap(a, 0x1000).unwrap();
            // Host memory where the guest page was: no copy may reach it.
            let (rw, flags) = (ProtFlags::READ | ProtFlags::WRITE, MapFlags::PRIVATE | MapFlags::FIXED_NOREPLACE);
            // SAFETY: a test mapping in the claimed range's hole just left
            // by `unmap`; only this test maps there, and it unmaps it below.
            let p = unsafe { rustix::mm::mmap_anonymous(a as *mut _, PAGE as usize, rw, flags) }.unwrap();
            std::thread::sleep(std::time::Duration::from_micros(200));
            let mut host = [0u8; 8];
            let at = (p as *const u8).wrapping_add(0x10);
            // SAFETY: `at` is inside `p`, this test's live, readable host page.
            unsafe { core::ptr::copy_nonoverlapping(at, host.as_mut_ptr(), 8) };
            // SAFETY: the page mapped above, no longer used.
            unsafe { rustix::mm::munmap(p, PAGE as usize) }.unwrap();
            assert_eq!(host, [0; 8], "a guest write landed in host memory");
        }
        stop.store(true, Ordering::Relaxed);
        writers.into_iter().for_each(|w| w.join().unwrap());
    }

    #[test]
    fn batched_copies_run_in_order_and_stop_at_the_first_fault() {
        claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let mem = crate::guest_copy::GuestAccess::new().unwrap();
        // Two adjacent owned mappings (one run), a hole, then a third.
        let a = 0x2000_0050_0000;
        map_fixed_noreplace(a, 0x1000, Prot::RW).unwrap();
        map_fixed_noreplace(a + 0x1000, 0x1000, Prot::RW).unwrap();
        map_fixed_noreplace(a + 0x3000, 0x1000, Prot::RW).unwrap();
        // Across the two adjacent mappings, then into the third.
        mem.write_parts(&[(a + 0xFFC, &[1u8; 8]), (a + 0x3000, &[2u8; 4])]).unwrap();
        let (mut x, mut y) = ([0u8; 8], [0u8; 4]);
        mem.read_parts(&mut [(a + 0xFFC, &mut x[..]), (a + 0x3000, &mut y[..])]).unwrap();
        assert_eq!((x, y), ([1; 8], [2; 4]));
        // The hole is not owned: the batch stops there, after the first part.
        let r = mem.write_parts(&[(a, &[7u8; 4]), (a + 0x2000, &[8u8; 4]), (a + 0x3000, &[9u8; 4])]);
        assert!(r.is_err());
        let mut z = [0u8; 4];
        mem.read(a, &mut z).unwrap();
        assert_eq!(z, [7; 4], "the part before the fault is written");
        mem.read(a + 0x3000, &mut z).unwrap();
        assert_eq!(z, [2; 4], "the part after it is not");
        // A read-only page faults inside the copy: the batch stops there.
        protect(a + 0x3000, 0x1000, Prot::R).unwrap();
        assert!(mem.write_parts(&[(a + 4, &[5u8; 4]), (a + 0x3000, &[6u8; 4])]).is_err());
        mem.read(a + 4, &mut z).unwrap();
        assert_eq!(z, [5; 4]);
        assert!(mem.read_parts(&mut [(a, &mut x[..]), (a + 0x2000, &mut y[..])]).is_err());
        unmap(a, 0x2000).unwrap();
        unmap(a + 0x3000, 0x1000).unwrap();
    }

    #[test]
    fn map_protect_decommit_unmap() {
        claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let mem = crate::guest_copy::GuestAccess::new().unwrap();
        let a = 0x2000_0000_0000;
        map_fixed_noreplace(a, 0x2000, Prot::NONE).unwrap();
        assert_eq!(map_fixed_noreplace(a, 0x1000, Prot::NONE).unwrap_err().raw_os_error(), Some(EEXIST));
        assert!(mem.write(a, &[1]).is_err(), "PROT_NONE is not writable");
        protect(a, 0x2000, Prot::RW).unwrap();
        mem.write(a, &[1, 2, 3]).unwrap();
        protect(a, 0x1000, Prot::R).unwrap();
        assert!(mem.write(a, &[9]).is_err(), "read-only is not writable");
        let mut b = [0u8; 3];
        mem.read(a, &mut b).unwrap();
        assert_eq!(b, [1, 2, 3]);
        decommit(a, 0x1000).unwrap();
        protect(a, 0x1000, Prot::RW).unwrap();
        mem.read(a, &mut b).unwrap();
        assert_eq!(b, [0, 0, 0], "decommitted pages come back zeroed");
        unmap(a, 0x2000).unwrap();
        assert!(mem.read(a, &mut b).is_err());
    }

    #[test]
    fn maps_write_execute_and_refuses_out_of_range() {
        claim();
        let a = 0x2000_0001_0000;
        let perms = |at: u64| {
            let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
            let line = maps.lines().find(|l| l.starts_with(&format!("{at:x}-"))).map(str::to_owned);
            line.and_then(|l| l.split_whitespace().nth(1).map(str::to_owned)).unwrap_or_default()
        };
        map_fixed_noreplace(a, 0x1000, Prot::RWX).unwrap();
        assert_eq!(perms(a), "rwxp");
        protect(a, 0x1000, Prot::RX).unwrap();
        assert_eq!(perms(a), "r-xp");
        protect(a, 0x1000, Prot::RWX).unwrap();
        assert_eq!(perms(a), "rwxp");
        unmap(a, 0x1000).unwrap();
        map_fixed_noreplace(a, 0x1000, Prot::RW).unwrap();
        for (addr, len) in
            [(a + 1, 0x1000), (a, 0x800), (a, 0), (0x0, 0x1000), (TEST_END, 0x1000), (u64::MAX - 0xFFF, 0x1000)]
        {
            assert_eq!(protect(addr, len, Prot::R).unwrap_err().raw_os_error(), Some(EINVAL), "{addr:#x}+{len:#x}");
        }
        unmap(a, 0x1000).unwrap();
    }

    #[test]
    fn file_pieces_lie_copy_on_write_over_owned_pages() {
        claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let mem = crate::guest_copy::GuestAccess::new().unwrap();
        let backing = Backing::anonymous(0x3000).unwrap();
        for page in 0..3u8 {
            backing.write_at(page as u64 * PAGE, &[page + 1; PAGE as usize]).unwrap();
        }
        let a = 0x2000_1050_0000;
        map_fixed_noreplace(a, 0x4000, Prot::NONE).unwrap();
        let piece = |at, len, offset, prot| FilePiece { addr: a + at, len, offset, prot };
        backing.map_over(&[piece(0x1000, 0x1000, 0x2000, Prot::RW), piece(0x3000, 0x1000, 0, Prot::R)]).unwrap();
        let mut b = [0u8; 1];
        mem.read(a + 0x1FFF, &mut b).unwrap();
        assert_eq!(b, [3]);
        mem.read(a + 0x3000, &mut b).unwrap();
        assert_eq!(b, [1]);
        assert!(mem.read(a, &mut b).is_err() && mem.read(a + 0x2000, &mut b).is_err(), "the gaps stay as they were");
        assert!(mem.write(a + 0x3000, &[9]).is_err(), "read-only");
        // A write stays out of the file.
        mem.write(a + 0x1000, &[9]).unwrap();
        backing.read_at(0x2000, &mut b).unwrap();
        assert_eq!(b, [3]);
        // Pages that are not owned, or a bad offset: nothing is mapped.
        for bad in [piece(0x4000, 0x1000, 0, Prot::R), piece(0x3000, 0x2000, 0, Prot::R), piece(0, 0x1000, 1, Prot::R)]
        {
            let e = backing.map_over(&[piece(0, 0x1000, 0, Prot::R), bad]).unwrap_err();
            assert_eq!(e.raw_os_error(), Some(EINVAL), "{bad:?}");
            assert!(mem.read(a, &mut b).is_err());
        }
        // A file cut short: a copy fails, it does not end the process.
        backing.file.set_len(0).unwrap();
        assert!(mem.read(a + 0x3000, &mut b).is_err());
        assert_eq!(backing.read_at(0, &mut b).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
        unmap(a, 0x4000).unwrap();
    }

    #[test]
    fn shared_page_is_read_only_in_the_guest_and_live() {
        claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let mem = crate::guest_copy::GuestAccess::new().unwrap();
        let a = 0x2000_0002_0000;
        let page = SharedPage::new().unwrap();
        page.write(0x30, b"abc").unwrap();
        map_fixed_noreplace(a, PAGE, Prot::R).unwrap();
        page.map_into_guest(a).unwrap();
        let mut b = [0u8; 3];
        mem.read(a + 0x30, &mut b).unwrap();
        assert_eq!(&b, b"abc");
        page.store_u32(0x8, 0x1234_5678).unwrap();
        page.store_u64(0x10, 0xAABB_CCDD_EEFF_0011).unwrap();
        let mut w = [0u8; 16];
        mem.read(a + 0x8, &mut w).unwrap();
        assert_eq!(u32::from_le_bytes(w[0..4].try_into().unwrap()), 0x1234_5678, "host stores are visible");
        assert_eq!(u64::from_le_bytes(w[8..16].try_into().unwrap()), 0xAABB_CCDD_EEFF_0011);
        assert_eq!(page.load_u32(0x8).unwrap(), 0x1234_5678);
        assert!(mem.write(a, &[1]).is_err(), "read-only in the guest");
        for bad in [(0x1001usize, 4usize), (0xFFE, 4), (0x2, 4), (usize::MAX - 1, 4)] {
            assert!(page.store_u32(bad.0, 0).is_err(), "{bad:?}");
        }
        assert!(page.write(0xFFF, &[1, 2]).is_err());
        assert_eq!(page.map_into_guest(0x1000).unwrap_err().raw_os_error(), Some(EINVAL));
        unmap(a, PAGE).unwrap();
    }

    #[test]
    fn shared_region_is_read_write_in_the_guest_and_shared_with_the_host() {
        claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let mem = crate::guest_copy::GuestAccess::new().unwrap();
        let a = 0x2000_0004_0000;
        let len = 4 * PAGE;
        let r = SharedRegion::new(len).unwrap();
        assert_eq!(r.len(), len);
        map_fixed_noreplace(a, len, Prot::RW).unwrap();
        r.map_into_guest(a).unwrap();
        r.u64_at(3 * PAGE + 8).unwrap().store(0x0102_0304_0506_0708, Ordering::SeqCst);
        let mut b = [0u8; 8];
        mem.read(a + 3 * PAGE + 8, &mut b).unwrap();
        assert_eq!(u64::from_le_bytes(b), 0x0102_0304_0506_0708, "host stores are visible to the guest");
        mem.write(a + 16, &7u32.to_le_bytes()).unwrap();
        assert_eq!(r.u32_at(16).unwrap().load(Ordering::SeqCst), 7, "guest stores are visible to the host");
        assert!(r.u64_at(4).is_err(), "misaligned");
        assert!(r.u64_at(len).is_err(), "past the end");
        assert!(r.u32_at(u64::MAX - 1).is_err());
        assert!(SharedRegion::new(0).is_err());
        assert!(SharedRegion::new(PAGE + 1).is_err());
        unmap(a, len).unwrap();
        // The host's own mapping outlives the guest's view.
        assert_eq!(r.u32_at(16).unwrap().load(Ordering::SeqCst), 7);
    }

    /// D170: views of one backing are host file mappings, not byte copies.
    /// Two views, `pread` and `pwrite` all see one page cache; a private
    /// view's writes stay private while its untouched pages follow the
    /// file; the ledger covers exactly the views; the host offset never
    /// moves.
    #[test]
    fn file_views_share_one_page_cache() {
        use std::io::{Seek, SeekFrom};
        use std::os::unix::fs::FileExt;
        claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let mem = crate::guest_copy::GuestAccess::new().unwrap();
        let path = std::env::temp_dir().join(format!("minwine-mm-views-{}", std::process::id()));
        std::fs::write(&path, vec![b'.'; 0x3000]).unwrap();
        let mut f = std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
        f.seek(SeekFrom::Start(123)).unwrap();
        let b = Backing::of_file(&f).unwrap();
        assert!(!b.is_anonymous());
        assert_eq!(b.stat().unwrap().0, 0x3000);
        let (a1, a2, a3, ro) = (0x2000_0010_0000, 0x2000_0011_0000, 0x2000_0012_0000, 0x2000_0013_0000);
        b.map_into_guest(a1, 0x2000, Prot::RW, 0, true).unwrap();
        b.map_into_guest(a2, 0x1000, Prot::RW, 0x1000, true).unwrap();
        assert_eq!(b.map_into_guest(a1 + 0x1000, 0x1000, Prot::R, 0, true).unwrap_err().raw_os_error(), Some(EEXIST));
        assert_eq!(map_fixed_noreplace(a1, 0x1000, Prot::NONE).unwrap_err().raw_os_error(), Some(EEXIST));
        assert_eq!(
            b.map_into_guest(a1 + 0x5000, 0x1000, Prot::R, 0x800, true).unwrap_err().raw_os_error(),
            Some(EINVAL)
        );
        // The ledger covers exactly the views.
        assert!(owned(a1, 0x2000).is_ok());
        assert!(owned(a1, 0x2001).is_err());
        assert!(owned(a2, 0x1000).is_ok());
        assert!(owned(a2 - 0x1000, 0x1000).is_err());

        // Writes through one view appear in the other and in the file.
        mem.write(a1 + 0x1005, b"xyz").unwrap();
        let mut got = [0u8; 3];
        mem.read(a2 + 5, &mut got).unwrap();
        assert_eq!(&got, b"xyz", "the second view sees the first's write");
        f.read_exact_at(&mut got, 0x1005).unwrap();
        assert_eq!(&got, b"xyz", "pread sees a view write");
        f.write_all_at(b"PW", 0x10).unwrap();
        let mut two = [0u8; 2];
        mem.read(a1 + 0x10, &mut two).unwrap();
        assert_eq!(&two, b"PW", "a view sees pwrite");

        // Copy-on-write: private writes, untouched pages follow the file.
        b.map_into_guest(a3, 0x2000, Prot::RW, 0, false).unwrap();
        mem.write(a3, b"private").unwrap();
        let mut seven = [0u8; 7];
        f.read_exact_at(&mut seven, 0).unwrap();
        assert_eq!(&seven[..2], b"..", "the file does not see a private write");
        mem.read(a1, &mut seven).unwrap();
        assert_eq!(&seven[..2], b"..", "nor does a shared view");
        f.write_all_at(b"late", 0x1800).unwrap();
        let mut four = [0u8; 4];
        mem.read(a3 + 0x1800, &mut four).unwrap();
        assert_eq!(&four, b"late", "an unwritten private page follows the file");

        // Read-only views refuse guarded writes.
        b.map_into_guest(ro, 0x1000, Prot::R, 0, true).unwrap();
        assert!(mem.write(ro, &[1]).is_err());
        mem.read(ro + 0x10, &mut two).unwrap();
        assert_eq!(&two, b"PW");

        b.sync_range(0, 0x2000).unwrap();
        assert_eq!(f.stream_position().unwrap(), 123, "mapping and flush leave the offset alone");
        for (a, len) in [(a1, 0x2000), (a2, 0x1000), (a3, 0x2000), (ro, 0x1000)] {
            unmap(a, len).unwrap();
            assert!(mem.read(a, &mut two).is_err(), "unmapped");
            assert!(owned(a, len).is_err(), "the ledger forgot it");
        }
        drop(b);
        // The views reached the file without any copy by us.
        let data = std::fs::read(&path).unwrap();
        assert_eq!(&data[0x1005..0x1008], b"xyz");
        assert_eq!(&data[0x10..0x12], b"PW");
        assert_eq!(&data[..7], b".......", "the private write never reached the file");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn memfd_views_share_and_start_zeroed() {
        claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let mem = crate::guest_copy::GuestAccess::new().unwrap();
        let b = Backing::anonymous(0x1800).unwrap();
        assert!(b.is_anonymous());
        assert_eq!(b.stat().unwrap().0, 0x1800);
        let (a1, a2) = (0x2000_0014_0000, 0x2000_0015_0000);
        b.map_into_guest(a1, 0x2000, Prot::RW, 0, true).unwrap();
        b.map_into_guest(a2, 0x2000, Prot::R, 0, true).unwrap();
        let mut got = [9u8; 4];
        mem.read(a2 + 0x1ffc, &mut got).unwrap();
        assert_eq!(got, [0; 4], "zero-filled, the partial last page too");
        mem.write(a1 + 0x100, b"shared").unwrap();
        let mut six = [0u8; 6];
        mem.read(a2 + 0x100, &mut six).unwrap();
        assert_eq!(&six, b"shared");
        b.sync_range(0, 0x2000).unwrap();
        assert!(Backing::anonymous(u64::MAX).is_err());
        unmap(a1, 0x2000).unwrap();
        // The other view stays valid after one goes and the backing is dropped.
        drop(b);
        mem.read(a2 + 0x100, &mut six).unwrap();
        assert_eq!(&six, b"shared");
        unmap(a2, 0x2000).unwrap();
    }

    #[test]
    fn an_image_memfd_is_written_privately_and_keeps_its_payload() {
        claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let mem = crate::guest_copy::GuestAccess::new().unwrap();
        struct Flag(std::sync::Arc<std::sync::atomic::AtomicBool>);
        impl Drop for Flag {
            fn drop(&mut self) {
                self.0.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        }
        let dropped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let b = Backing::anonymous(0x2000).unwrap();
        b.write_at(0x1000, b"image").unwrap();
        let b = b.with_keepalive(Box::new(Flag(dropped.clone())));
        let a = 0x2000_0016_0000;
        b.map_into_guest(a, 0x2000, Prot::RW, 0, false).unwrap();
        mem.write(a + 0x1000, b"IM").unwrap();
        let mut got = [0u8; 5];
        mem.read(a + 0x1000, &mut got).unwrap();
        assert_eq!(&got, b"IMage", "copy-on-write over the laid-out bytes");
        assert!(!dropped.load(std::sync::atomic::Ordering::SeqCst));
        drop(b);
        assert!(dropped.load(std::sync::atomic::Ordering::SeqCst), "the payload goes with the backing");
        unmap(a, 0x2000).unwrap();
        // A file's backing is never written.
        let path = std::env::temp_dir().join(format!("minwine-mm-image-{}", std::process::id()));
        std::fs::write(&path, b"x").unwrap();
        let f = Backing::of_file(&std::fs::File::open(&path).unwrap()).unwrap();
        assert!(f.write_at(0, b"y").is_err());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn host_stack_has_a_guard_page_and_lies_outside_the_guest_range() {
        claim();
        let s = HostStack::new(256 * 1024).unwrap();
        assert_eq!(s.top() - s.limit(), 256 * 1024);
        assert!(s.limit() >= TEST_END);
        assert_eq!(s.top() % 16, 0);
        for addr in [s.top() - 8, s.limit()] {
            // SAFETY: these bytes are within the stack mapping owned by `s`,
            // not used as a stack by this test, with no aliases or Rust objects.
            unsafe { (addr as *mut u64).write_volatile(0x0101_0101_0101_0101) };
        }
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
        let (_, _, what) = find_conflict(&maps, s.limit() - 8, s.limit()).unwrap();
        assert!(what.starts_with("---p"), "guard page: {what}");
    }

    #[test]
    fn host_stack_guard_region_is_whole() {
        claim();
        let guard = 1 << 20;
        let s = HostStack::with_guard(8 << 20, guard).unwrap();
        assert_eq!(s.top() - s.limit(), 8 << 20);
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
        for addr in [s.limit() - guard, s.limit() - PAGE] {
            let (_, _, what) = find_conflict(&maps, addr, addr + 8).unwrap();
            assert!(what.starts_with("---p"), "guard region at {addr:#x}: {what}");
        }
        assert!(HostStack::with_guard(4096, 0).is_err(), "a guard is required");
    }
}
