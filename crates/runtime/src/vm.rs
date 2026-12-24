//! The VA manager (plan §5 M2): Windows virtual-memory bookkeeping for the
//! guest range.
//!
//! Regions are reserved at 64 KiB allocation granularity. Within a
//! reservation each 4 KiB page is either reserved (host `PROT_NONE`) or
//! committed with a [`Protect`], and [`Vm::query`] answers in
//! `MEMORY_BASIC_INFORMATION` terms. Writable and executable pages are
//! ordinary protections, as on Windows (D98).
//!
//! The bookkeeping is pure. The host operations go through the [`Host`]
//! trait: [`crate::LinuxHost`] in production (via `sys`), a mock in tests.
//! Every reservation is a `MAP_FIXED_NOREPLACE` mapping, and later
//! operations only touch memory this manager reserved, so `MAP_FIXED` is
//! never used over memory it does not own.
//!
//! M9 (D445): a view of an image section is a [`MemType::Image`] region
//! with a view: the section's laid-out image (a memfd) mapped
//! copy-on-write, each page with the protection of its section.
//!
//! M9 Task 52 (D730): a private reservation made with `MEM_WRITE_WATCH`
//! is watched for its lifetime: the host registers and write-protects the
//! whole reservation when it is placed ([`Host::watch`]), write-protects a
//! decommitted range again ([`Host::rewatch`]), lists and resets the pages
//! written since ([`Host::written`]) and stops watching what is released
//! ([`Host::unwatch`]). Commit and protection changes leave the watch alone.
//!
//! M8b (D170): a view of a section is a [`MemType::Mapped`] region whose
//! host mapping is the backing itself (`MAP_SHARED`, or `MAP_PRIVATE` for
//! copy-on-write), placed with `MAP_FIXED_NOREPLACE` like a reservation. The
//! region is inserted only after the host mapping succeeded and removed
//! only after it is gone, so this manager and the guarded-copy ledger agree
//! after every success and failure. Removed views are returned to the
//! caller, which drops them (and possibly the last reference to the
//! backing) after releasing this manager's lock.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;

use nt_types::layout::{ALLOCATION_GRANULARITY, PAGE_SIZE};
use sys::pagemap::PageState;

/// Windows page protection (D98).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protect {
    NoAccess,
    ReadOnly,
    ReadWrite,
    /// Writable image pages, as Windows reports them. Host-mapped
    /// read-write; there is no sharing to copy from.
    WriteCopy,
    Execute,
    ExecuteRead,
    ExecuteReadWrite,
    /// Writable and executable image pages; host-mapped read-write-execute,
    /// as [`Protect::WriteCopy`] is read-write.
    ExecuteWriteCopy,
}

pub use nt_types::memory::{
    MEM_COMMIT, MEM_FREE, MEM_IMAGE, MEM_MAPPED, MEM_PRIVATE, MEM_RESERVE, PAGE_EXECUTE, PAGE_EXECUTE_READ,
    PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY,
};

impl Protect {
    /// From a Windows `PAGE_*` value. The modifiers (`PAGE_GUARD`,
    /// `PAGE_NOCACHE`, `PAGE_WRITECOMBINE`) are refused.
    pub fn from_win32(v: u32) -> Result<Protect, VmError> {
        match v {
            PAGE_NOACCESS => Ok(Protect::NoAccess),
            PAGE_READONLY => Ok(Protect::ReadOnly),
            PAGE_READWRITE => Ok(Protect::ReadWrite),
            PAGE_WRITECOPY => Ok(Protect::WriteCopy),
            PAGE_EXECUTE => Ok(Protect::Execute),
            PAGE_EXECUTE_READ => Ok(Protect::ExecuteRead),
            PAGE_EXECUTE_READWRITE => Ok(Protect::ExecuteReadWrite),
            PAGE_EXECUTE_WRITECOPY => Ok(Protect::ExecuteWriteCopy),
            other => Err(VmError::InvalidProtection(other)),
        }
    }

    pub fn to_win32(self) -> u32 {
        match self {
            Protect::NoAccess => PAGE_NOACCESS,
            Protect::ReadOnly => PAGE_READONLY,
            Protect::ReadWrite => PAGE_READWRITE,
            Protect::WriteCopy => PAGE_WRITECOPY,
            Protect::Execute => PAGE_EXECUTE,
            Protect::ExecuteRead => PAGE_EXECUTE_READ,
            Protect::ExecuteReadWrite => PAGE_EXECUTE_READWRITE,
            Protect::ExecuteWriteCopy => PAGE_EXECUTE_WRITECOPY,
        }
    }

    pub fn readable(self) -> bool {
        !matches!(self, Protect::NoAccess | Protect::Execute)
    }

    pub fn writable(self) -> bool {
        matches!(self, Protect::ReadWrite | Protect::WriteCopy | Protect::ExecuteReadWrite | Protect::ExecuteWriteCopy)
    }

    pub fn executable(self) -> bool {
        matches!(self, Protect::Execute | Protect::ExecuteRead | Protect::ExecuteReadWrite | Protect::ExecuteWriteCopy)
    }

    /// `PAGE_WRITECOPY` or `PAGE_EXECUTE_WRITECOPY`: only for mapped and
    /// image memory.
    pub fn write_copy(self) -> bool {
        matches!(self, Protect::WriteCopy | Protect::ExecuteWriteCopy)
    }
}

/// What a region holds (`MEMORY_BASIC_INFORMATION.Type`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemType {
    Private,
    Mapped,
    Image,
}

impl MemType {
    pub fn to_win32(self) -> u32 {
        match self {
            MemType::Private => MEM_PRIVATE,
            MemType::Mapped => MEM_MAPPED,
            MemType::Image => MEM_IMAGE,
        }
    }
}

/// A page's state (`MEMORY_BASIC_INFORMATION.State`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Free,
    Reserved,
    Committed(Protect),
}

/// The answer to [`Vm::query`], as `MEMORY_BASIC_INFORMATION` reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryInfo {
    /// The queried address rounded down to a page.
    pub base: u64,
    /// Zero for free memory.
    pub allocation_base: u64,
    /// `PAGE_*` given at reservation; zero for free memory.
    pub allocation_protect: u32,
    /// Bytes from `base` that share `state` (and protection).
    pub region_size: u64,
    pub state: State,
    pub kind: Option<MemType>,
}

/// The answer to [`Vm::region_info`]: one reservation, whole (D997).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionInfo {
    pub base: u64,
    pub size: u64,
    pub kind: MemType,
    /// `PAGE_*` given at reservation.
    pub allocation_protect: u32,
    /// The committed bytes.
    pub committed: u64,
    /// For a view: whether its section is pagefile-backed.
    pub pagefile_view: Option<bool>,
}

/// Why a VA operation failed. M3 maps these to NTSTATUS values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VmError {
    /// Zero size, or a size that overflows.
    InvalidParameter,
    /// Outside the guest range.
    OutOfRange { addr: u64 },
    /// Overlaps an existing reservation or a host mapping
    /// (`STATUS_CONFLICTING_ADDRESSES`).
    Conflict { addr: u64 },
    /// No free range large enough (`STATUS_NO_MEMORY`).
    NoMemory { size: u64 },
    /// The range is not inside one reservation.
    NotReserved { addr: u64 },
    /// A page in the range is not committed (`STATUS_NOT_COMMITTED`).
    NotCommitted { addr: u64 },
    /// A write to a page that is not writable, or a read from one that is
    /// not readable.
    AccessDenied { addr: u64 },
    /// Not the base of a reservation (`STATUS_FREE_VM_NOT_AT_BASE`).
    NotAtBase { addr: u64 },
    /// An unsupported `PAGE_*` value.
    InvalidProtection(u32),
    /// The host operation failed.
    Host(String),
}

impl fmt::Display for VmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VmError::InvalidParameter => f.write_str("invalid size"),
            VmError::OutOfRange { addr } => write!(f, "{addr:#x} is outside the guest address range"),
            VmError::Conflict { addr } => write!(f, "{addr:#x} overlaps existing memory"),
            VmError::NoMemory { size } => write!(f, "no free guest range of {size:#x} bytes"),
            VmError::NotReserved { addr } => write!(f, "{addr:#x} is not inside one reservation"),
            VmError::NotCommitted { addr } => write!(f, "{addr:#x} is not committed"),
            VmError::AccessDenied { addr } => write!(f, "access to {addr:#x} denied by its protection"),
            VmError::NotAtBase { addr } => write!(f, "{addr:#x} is not the base of a reservation"),
            VmError::InvalidProtection(p) => write!(f, "unsupported page protection {p:#x}"),
            VmError::Host(e) => write!(f, "host memory operation failed: {e}"),
        }
    }
}

impl std::error::Error for VmError {}

/// A host operation's failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostError {
    /// `MAP_FIXED_NOREPLACE` found a mapping there (`EEXIST`).
    Occupied,
    /// The host refused the protection for this backing (`EACCES`,
    /// `EPERM`: a `noexec` mount, a read-only descriptor).
    Denied,
    Other(String),
}

impl From<HostError> for VmError {
    fn from(e: HostError) -> Self {
        match e {
            HostError::Occupied => VmError::Host("address already mapped".into()),
            HostError::Denied => VmError::Host("the host refused the mapping".into()),
            HostError::Other(s) => VmError::Host(s),
        }
    }
}

/// The raw memory operations the VA manager needs. Addresses and lengths
/// are page aligned and inside the guest range.
pub trait Host: Send + 'static {
    /// What a view maps: `Arc<sys::mm::Backing>` in production, a test
    /// double in the mock (D170).
    type Source: Clone + Send + fmt::Debug + 'static;

    /// The source for a section's backing.
    fn source(backing: std::sync::Arc<sys::mm::Backing>) -> Self::Source;

    /// Whether this source is pagefile-backed, without host I/O (D173).
    fn source_is_anonymous(source: &Self::Source) -> bool;

    /// The host path of the file a source is, for a file still there
    /// (D1118).
    fn source_path(_source: &Self::Source) -> Option<Vec<u8>> {
        None
    }

    /// The states of the `out.len()` pages from `addr` on (D1118).
    fn page_states(&self, _addr: u64, _out: &mut [PageState]) -> Result<(), HostError> {
        Err(HostError::Other("no page states on this host".into()))
    }

    /// From now on every readable page runs, whatever its protection says
    /// (D1199).
    fn run_data(&mut self) {}

    /// Reserve `len` bytes at exactly `addr`, inaccessible, without
    /// replacing anything (`MAP_FIXED_NOREPLACE`).
    fn reserve(&mut self, addr: u64, len: u64) -> Result<(), HostError>;

    /// Highest end address of any host mapping intersecting
    /// `addr..addr + len`, if known. A placement search asks at each
    /// [`HostError::Occupied`], and every search meets the host mappings low
    /// in the range again, so it must be cheap.
    fn conflict_end(&self, _addr: u64, _len: u64) -> Option<u64> {
        None
    }

    /// Map `len` bytes of `source` from `offset` at exactly `addr` with
    /// `prot`, shared or copy-on-write, without replacing anything
    /// (`MAP_FIXED_NOREPLACE`). Released with [`Host::release`].
    fn map_view(
        &mut self,
        addr: u64,
        len: u64,
        prot: Protect,
        source: &Self::Source,
        offset: u64,
        shared: bool,
    ) -> Result<(), HostError>;

    /// Lay parts of `source`, copy-on-write, over pages reserved before
    /// (address, length, offset in the source, protection): a DLL's sections
    /// (D1064). [`HostError::Denied`] when the host cannot, with the pages
    /// still usable.
    fn map_over(&mut self, _source: &Self::Source, _pieces: &[(u64, u64, u64, Protect)]) -> Result<(), HostError> {
        Err(HostError::Denied)
    }

    /// Write `len` bytes of `source` from `offset` back to its file and wait
    /// for that. Called without any lock (D170).
    fn sync_view(source: &Self::Source, offset: u64, len: u64) -> Result<(), HostError>;
    fn protect(&mut self, addr: u64, len: u64, prot: Protect) -> Result<(), HostError>;
    /// Reserve `len` bytes at exactly `addr` and commit them with `prot`, as
    /// [`Host::reserve`] then [`Host::protect`] do; a host that can maps them
    /// accessible at once (one `mmap` instead of `mmap` and `mprotect`).
    fn reserve_committed(&mut self, addr: u64, len: u64, prot: Protect) -> Result<(), HostError> {
        self.reserve(addr, len)?;
        if let Err(e) = self.protect(addr, len, prot) {
            let _ = self.release(addr, len);
            return Err(e);
        }
        Ok(())
    }
    /// Make the pages inaccessible and drop their contents.
    fn decommit(&mut self, addr: u64, len: u64) -> Result<(), HostError>;
    fn release(&mut self, addr: u64, len: u64) -> Result<(), HostError>;
    /// Write guest memory. Fails on pages the host cannot write.
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), HostError>;
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), HostError>;

    /// Whether write watches work on this host (D730), opening what they
    /// need the first time; `Err` says why not.
    fn write_watch_ready(&mut self) -> Result<(), String>;
    /// Watch the reserved pages `addr..addr + len`: from now on a page
    /// reads as written once anything writes it (guest code, the kernel,
    /// the runtime). Called on a new reservation, before anything can
    /// write it.
    fn watch(&mut self, addr: u64, len: u64) -> Result<(), HostError>;
    /// Make the watched pages `addr..addr + len`, just decommitted, read as
    /// unwritten again.
    fn rewatch(&mut self, addr: u64, len: u64) -> Result<(), HostError>;
    /// Stop watching `addr..addr + len`, about to be released.
    fn unwatch(&mut self, addr: u64, len: u64) -> Result<(), HostError>;
    /// Append to `pages` the written pages of the watched range
    /// `addr..addr + len`, ascending, at most `max` of them (0: no limit);
    /// with `reset`, exactly the pages appended read as unwritten again,
    /// and a write racing the call is never lost.
    fn written(&mut self, addr: u64, len: u64, max: u64, reset: bool, pages: &mut Vec<u64>) -> Result<(), HostError>;

    /// Keep committed, accessible pages in memory (D1111); `watched` when
    /// some of them are write-watched, which must not read as written for
    /// it. On failure some of them may be locked.
    fn lock(&mut self, _addr: u64, _len: u64, _watched: bool) -> Result<(), HostError> {
        Err(HostError::Denied)
    }
    /// Undo [`Host::lock`].
    fn unlock(&mut self, _addr: u64, _len: u64) -> Result<(), HostError> {
        Ok(())
    }
    /// Drop the contents of private committed pages, none of them locked:
    /// they read as zero (D1111).
    fn discard(&mut self, _addr: u64, _len: u64) -> Result<(), HostError> {
        Err(HostError::Denied)
    }
    /// Advice: these pages are the first to reclaim.
    fn cold(&mut self, _addr: u64, _len: u64) -> Result<(), HostError> {
        Ok(())
    }
    /// Advice: these pages will be read soon.
    fn will_need(&mut self, _addr: u64, _len: u64) -> Result<(), HostError> {
        Ok(())
    }
}

fn align_down(v: u64, a: u64) -> u64 {
    v & !(a - 1)
}

fn align_up(v: u64, a: u64) -> Option<u64> {
    v.checked_next_multiple_of(a)
}

/// A view of a section (D170): what a [`MemType::Mapped`] region maps.
#[derive(Clone, Debug)]
pub struct View<S> {
    /// Unique for the process, so a rollback removes exactly its own view.
    pub id: u64,
    pub source: S,
    /// Where in the section the view starts.
    pub offset: u64,
    /// `MAP_SHARED`; false for a copy-on-write view.
    pub shared: bool,
    /// The map-time protection, the most `NtProtectVirtualMemory` may
    /// grant.
    pub max: Protect,
}

/// One reservation.
#[derive(Clone, Debug)]
struct Region<S> {
    base: u64,
    /// Page multiple.
    size: u64,
    kind: MemType,
    alloc_protect: u32,
    /// The state of every page: `None` reserved, `Some` committed.
    pages: Pages,
    /// The view a mapped region is.
    view: Option<View<S>>,
    /// Allocated with `MEM_WRITE_WATCH` (D730): the host watches all of it.
    watched: bool,
}

impl<S> Region<S> {
    fn end(&self) -> u64 {
        self.base + self.size
    }

    /// The end of the last 64 KiB granule the region touches: the rest of
    /// that granule cannot be reserved by anything else, as on Windows.
    fn granule_end(&self) -> u64 {
        self.end().next_multiple_of(ALLOCATION_GRANULARITY)
    }

    fn page_index(&self, addr: u64) -> u64 {
        (addr - self.base) / PAGE_SIZE
    }
}

/// A reservation's page states as runs: `runs[k]` is the first page of
/// run `k` and the state of its pages (`None` reserved, `Some` committed).
/// The first run starts at page 0, starts ascend, and adjacent runs always
/// differ in state, so a run ends exactly where the state changes. A query
/// is a binary search, and the memory is proportional to the runs, not to
/// the pages.
#[derive(Clone, Debug)]
struct Pages {
    runs: Vec<(u64, Option<Protect>)>,
    /// The number of pages.
    len: u64,
}

impl Pages {
    /// `len` (at least 1) pages, all in `state`.
    fn new(len: u64, state: Option<Protect>) -> Self {
        Pages { runs: vec![(0, state)], len }
    }

    /// One page per state, in order (at least one).
    fn from_states(states: impl IntoIterator<Item = Option<Protect>>) -> Self {
        let mut runs: Vec<(u64, Option<Protect>)> = Vec::new();
        let mut len = 0;
        for s in states {
            if runs.last().is_none_or(|&(_, last)| last != s) {
                runs.push((len, s));
            }
            len += 1;
        }
        Pages { runs, len }
    }

    /// The index of the run holding page `i` (below `len`).
    fn run_of(&self, i: u64) -> usize {
        self.runs.partition_point(|&(first, _)| first <= i) - 1
    }

    /// The page after the last of run `k`.
    fn run_end(&self, k: usize) -> u64 {
        self.runs.get(k + 1).map_or(self.len, |&(first, _)| first)
    }

    /// Page `i`'s state, and how many pages from `i` on share it.
    fn run_from(&self, i: u64) -> (Option<Protect>, u64) {
        let k = self.run_of(i);
        (self.runs[k].1, self.run_end(k) - i)
    }

    /// The runs over pages `a..b` (`a < b <= len`), clipped to it, in order:
    /// first page, end page and state.
    fn runs_in(&self, a: u64, b: u64) -> impl Iterator<Item = (u64, u64, Option<Protect>)> + '_ {
        (self.run_of(a)..self.runs.len())
            .map(|k| (self.runs[k].0, self.run_end(k), self.runs[k].1))
            .take_while(move |&(first, _, _)| first < b)
            .map(move |(first, end, s)| (first.max(a), end.min(b), s))
    }

    /// The number of committed pages.
    fn committed(&self) -> u64 {
        (0..self.runs.len()).filter(|&k| self.runs[k].1.is_some()).map(|k| self.run_end(k) - self.runs[k].0).sum()
    }

    /// Put pages `a..b` (`a < b <= len`) in `state`, merging equal runs.
    fn fill(&mut self, a: u64, b: u64, state: Option<Protect>) {
        let (ka, kb) = (self.run_of(a), self.run_of(b - 1));
        // Rewrite the runs `ka..=kb` with their neighbours, so a run equal
        // to the new state on either side merges with it.
        let (lo, hi) = (ka.saturating_sub(1), (kb + 2).min(self.runs.len()));
        let mut new = Vec::with_capacity(hi - lo + 2);
        new.extend_from_slice(&self.runs[lo..ka]);
        if self.runs[ka].0 < a {
            new.push(self.runs[ka]);
        }
        new.push((a, state));
        if b < self.run_end(kb) {
            new.push((b, self.runs[kb].1));
        }
        new.extend_from_slice(&self.runs[kb + 1..hi]);
        new.dedup_by(|cur, prev| cur.1 == prev.1);
        self.runs.splice(lo..hi, new);
    }

    /// Pages `a..b` (`a < b <= len`) as pages of their own.
    fn slice(&self, a: u64, b: u64) -> Pages {
        Pages { runs: self.runs_in(a, b).map(|(first, _, s)| (first - a, s)).collect(), len: b - a }
    }
}

/// The VA manager.
#[derive(Debug)]
pub struct Vm<H: Host> {
    host: H,
    start: u64,
    end: u64,
    regions: BTreeMap<u64, Region<H::Source>>,
    next_view: u64,
    /// In a process whose exe is i386 (D1124): the end (exclusive) of what
    /// 32-bit code can address. Placement without an address stays below
    /// it.
    limit32: Option<u64>,
    /// The page ranges the program locked (D1111), start to end, disjoint.
    locked: BTreeMap<u64, u64>,
    /// The page ranges the program offered and has not reclaimed (D1156),
    /// as `locked`.
    offered: BTreeMap<u64, u64>,
}

mod residency;

/// How many occupied candidates a placement search skips before giving up.
const MAX_PLACEMENT_RETRIES: usize = 1024;

impl<H: Host> Vm<H> {
    /// A manager for the guest range `start..end` (64 KiB aligned).
    pub fn new(host: H, start: u64, end: u64) -> Self {
        assert!(start.is_multiple_of(ALLOCATION_GRANULARITY) && end.is_multiple_of(ALLOCATION_GRANULARITY));
        assert!(start < end);
        Vm {
            host,
            start,
            end,
            regions: BTreeMap::new(),
            next_view: 1,
            limit32: None,
            locked: BTreeMap::new(),
            offered: BTreeMap::new(),
        }
    }

    pub fn host(&self) -> &H {
        &self.host
    }

    #[cfg(test)]
    pub(crate) fn host_mut_for_tests(&mut self) -> &mut H {
        &mut self.host
    }

    /// Every reservation, as address ranges.
    pub fn regions(&self) -> impl Iterator<Item = Range<u64>> + '_ {
        self.regions.values().map(|r| r.base..r.end())
    }

    /// Does `addr..end` lie in reservations, crossing only adjacent ones?
    pub fn contains_range(&self, addr: u64, end: u64) -> bool {
        let mut at = addr;
        while at < end {
            match self.regions.range(..=at).next_back().map(|(_, r)| r).filter(|r| at < r.end()) {
                Some(r) => at = r.end(),
                None => return false,
            }
        }
        true
    }

    /// The reservation holding `addr`: its base, size and type.
    pub fn region_at(&self, addr: u64) -> Option<(u64, u64, MemType)> {
        self.regions
            .range(..=addr)
            .next_back()
            .map(|(_, r)| r)
            .filter(|r| addr < r.end())
            .map(|r| (r.base, r.size, r.kind))
    }

    /// The whole reservation holding `addr`, as
    /// `NtQueryVirtualMemory(MemoryRegionInformation)` reports it (D997).
    pub fn region_info(&self, addr: u64) -> Option<RegionInfo> {
        let r = self.regions.range(..=addr).next_back().map(|(_, r)| r).filter(|r| addr < r.end())?;
        Some(RegionInfo {
            base: r.base,
            size: r.size,
            kind: r.kind,
            allocation_protect: r.alloc_protect,
            committed: r.pages.committed() * PAGE_SIZE,
            pagefile_view: r.view.as_ref().map(|v| H::source_is_anonymous(&v.source)),
        })
    }

    /// Call `f` with each page of `range` that is in memory and committed
    /// with an access, ascending: its address, protection and state (D1118).
    pub fn residents(&self, range: Range<u64>, mut f: impl FnMut(u64, Protect, PageState)) -> Result<(), VmError> {
        /// Pages asked of the host at once.
        const CHUNK: u64 = 4096;
        let mut states = Vec::new();
        let first = self.region_at(range.start).map_or(range.start, |(base, _, _)| base);
        for r in self.regions.range(first..range.end.max(first)).map(|(_, r)| r) {
            let (start, end) = (align_down(range.start, PAGE_SIZE).max(r.base), range.end.min(r.end()));
            if start >= end {
                continue;
            }
            for (a, b, state) in r.pages.runs_in(r.page_index(start), (end - r.base).div_ceil(PAGE_SIZE)) {
                let Some(protect) = state.filter(|p| *p != Protect::NoAccess) else { continue };
                let mut at = a;
                while at < b {
                    let n = (b - at).min(CHUNK);
                    states.clear();
                    states.resize(n as usize, PageState::default());
                    self.host.page_states(r.base + at * PAGE_SIZE, &mut states)?;
                    for (i, s) in states.iter().enumerate().filter(|(_, s)| s.present) {
                        f(r.base + (at + i as u64) * PAGE_SIZE, protect, *s);
                    }
                    at += n;
                }
            }
        }
        Ok(())
    }

    /// Page-aligned `[addr, addr + size)`, rounded outwards.
    fn page_range(&self, addr: u64, size: u64) -> Result<(u64, u64), VmError> {
        if size == 0 {
            return Err(VmError::InvalidParameter);
        }
        let start = align_down(addr, PAGE_SIZE);
        let end = addr.checked_add(size).and_then(|e| align_up(e, PAGE_SIZE)).ok_or(VmError::InvalidParameter)?;
        if start < self.start || end > self.end {
            return Err(VmError::OutOfRange { addr });
        }
        Ok((start, end))
    }

    /// Is `[base, granule end of base + size)` free of reservations?
    fn is_free(&self, base: u64, end: u64) -> bool {
        let span_end = end.next_multiple_of(ALLOCATION_GRANULARITY);
        // The last region starting before `span_end` is the only one that
        // can reach into the span from below or inside.
        self.regions.range(..span_end).next_back().is_none_or(|(_, r)| r.granule_end() <= base)
    }

    /// The lowest free, granule-aligned base at or above `from` with room
    /// for `size` bytes.
    fn find_free(&self, from: u64, size: u64) -> Option<u64> {
        let end = self.limit32.map_or(self.end, |l| l.min(self.end));
        let mut cursor = from.max(self.start).checked_next_multiple_of(ALLOCATION_GRANULARITY)?;
        for r in self.regions.values() {
            if r.granule_end() <= cursor {
                continue;
            }
            if cursor.checked_add(size)? <= r.base {
                break;
            }
            cursor = r.granule_end();
        }
        (cursor.checked_add(size)? <= end).then_some(cursor)
    }

    /// An i386 process (D1124): placement without an address stays below
    /// `limit` (the highest user address plus one, `0x7FFF_0000` or
    /// `0xFFFF_0000`).
    pub fn set_limit32(&mut self, limit: u64) {
        self.limit32 = Some(limit);
    }

    /// Data execution prevention is off: pages mapped or protected from now
    /// on run when they can be read. What a query answers stays (D1199).
    pub fn run_data(&mut self) {
        self.host.run_data();
    }

    /// The end (exclusive) of what 32-bit code can address, in an i386
    /// process.
    pub fn limit32(&self) -> Option<u64> {
        self.limit32
    }

    /// The next search start after `base..base + size` failed with
    /// [`HostError::Occupied`]: at least `step` further, and past the end of
    /// every host mapping in `base..base + size`. No `size`-byte placement
    /// can begin before that end without still intersecting the same
    /// mapping.
    fn next_after_conflict(&self, base: u64, size: u64, step: u64) -> Option<u64> {
        let min_next = base.checked_add(step)?;
        let len = base.saturating_add(size) - base;
        let conflict = self.host.conflict_end(base, len).unwrap_or(min_next);
        Some(conflict.max(min_next))
    }

    /// Reserve `size` bytes, at `addr` (rounded down to 64 KiB, as
    /// `NtAllocateVirtualMemory` does) or, with `None`, at the lowest free
    /// address. `protect` is reported as the allocation protection; image
    /// regions report `PAGE_EXECUTE_WRITECOPY` as on Windows. Returns the
    /// base.
    pub fn reserve(&mut self, addr: Option<u64>, size: u64, kind: MemType, protect: Protect) -> Result<u64, VmError> {
        self.place(addr, size, kind, protect, None, false)
    }

    /// [`Vm::reserve`] with every page of the reservation committed with
    /// `protect` (`MEM_RESERVE | MEM_COMMIT`), in one host operation: the
    /// same state as a reserve followed by a commit of the whole region.
    pub fn reserve_committed(
        &mut self,
        addr: Option<u64>,
        size: u64,
        kind: MemType,
        protect: Protect,
    ) -> Result<u64, VmError> {
        self.place(addr, size, kind, protect, Some(protect), false)
    }

    /// A private reservation with `MEM_WRITE_WATCH` (D730): [`Vm::reserve`],
    /// or [`Vm::reserve_committed`] with `commit`, watched for its lifetime.
    /// Check [`Vm::write_watch_ready`] first.
    pub fn reserve_watched(
        &mut self,
        addr: Option<u64>,
        size: u64,
        protect: Protect,
        commit: bool,
    ) -> Result<u64, VmError> {
        self.place(addr, size, MemType::Private, protect, commit.then_some(protect), true)
    }

    /// Whether the host gives write watches; `Err` says why not (D730).
    pub fn write_watch_ready(&mut self) -> Result<(), String> {
        self.host.write_watch_ready()
    }

    /// Reserve (and commit) at `base`, then watch the range when asked;
    /// nothing stays mapped if the watch fails.
    fn host_reserve(&mut self, base: u64, len: u64, commit: Option<Protect>, watch: bool) -> Result<(), HostError> {
        match commit {
            None => self.host.reserve(base, len),
            Some(p) => self.host.reserve_committed(base, len, p),
        }?;
        if watch && let Err(e) = self.host.watch(base, len) {
            let _ = self.host.release(base, len);
            return Err(match e {
                // Only a placement conflict may be retried elsewhere.
                HostError::Occupied => HostError::Other("the write watch found the range occupied".into()),
                e => e,
            });
        }
        Ok(())
    }

    fn place(
        &mut self,
        addr: Option<u64>,
        size: u64,
        kind: MemType,
        protect: Protect,
        commit: Option<Protect>,
        watch: bool,
    ) -> Result<u64, VmError> {
        let alloc_protect = if kind == MemType::Image { PAGE_EXECUTE_WRITECOPY } else { protect.to_win32() };
        match addr {
            Some(addr) => {
                let base = align_down(addr, ALLOCATION_GRANULARITY);
                let (_, end) = self.page_range(addr, size)?;
                if base < self.start {
                    return Err(VmError::OutOfRange { addr });
                }
                if !self.is_free(base, end) {
                    return Err(VmError::Conflict { addr });
                }
                match self.host_reserve(base, end - base, commit, watch) {
                    Ok(()) => {}
                    Err(HostError::Occupied) => return Err(VmError::Conflict { addr }),
                    Err(e) => return Err(e.into()),
                }
                self.insert(base, end - base, kind, alloc_protect, commit, watch);
                Ok(base)
            }
            None => {
                let size = align_up(size, PAGE_SIZE).filter(|&s| s > 0).ok_or(VmError::InvalidParameter)?;
                let mut from = self.start;
                for _ in 0..MAX_PLACEMENT_RETRIES {
                    let base = self.find_free(from, size).ok_or(VmError::NoMemory { size })?;
                    match self.host_reserve(base, size, commit, watch) {
                        Ok(()) => {
                            self.insert(base, size, kind, alloc_protect, commit, watch);
                            return Ok(base);
                        }
                        // Something of the host's is there: go past it.
                        Err(HostError::Occupied) => {
                            from = self
                                .next_after_conflict(base, size, ALLOCATION_GRANULARITY)
                                .ok_or(VmError::NoMemory { size })?;
                        }
                        Err(e) => return Err(e.into()),
                    }
                }
                Err(VmError::NoMemory { size })
            }
        }
    }

    /// The lowest free base at or above `from`, a multiple of `align` (a
    /// power of two, at least the granularity), whose `size` bytes end at
    /// or below `end`.
    fn find_free_aligned(&self, from: u64, end: u64, size: u64, align: u64) -> Option<u64> {
        let end = end.min(self.end);
        let mut cursor = from.max(self.start).checked_next_multiple_of(align)?;
        for r in self.regions.values() {
            if r.granule_end() <= cursor {
                continue;
            }
            if cursor.checked_add(size)? <= r.base {
                break;
            }
            cursor = r.granule_end().checked_next_multiple_of(align)?;
        }
        (cursor.checked_add(size)? <= end).then_some(cursor)
    }

    /// A private reservation of `size` bytes (and its commit with `commit`)
    /// at the lowest free base in `low..end` that is a multiple of `align`
    /// (`NtAllocateVirtualMemoryEx`'s `MEM_ADDRESS_REQUIREMENTS`, D838).
    pub fn reserve_in(
        &mut self,
        (low, end, align): (u64, u64, u64),
        size: u64,
        protect: Protect,
        commit: Option<Protect>,
    ) -> Result<u64, VmError> {
        let size = align_up(size, PAGE_SIZE).filter(|&s| s > 0).ok_or(VmError::InvalidParameter)?;
        if !align.is_power_of_two() || align < ALLOCATION_GRANULARITY {
            return Err(VmError::InvalidParameter);
        }
        let mut from = low;
        for _ in 0..MAX_PLACEMENT_RETRIES {
            let base = self.find_free_aligned(from, end, size, align).ok_or(VmError::NoMemory { size })?;
            match self.host_reserve(base, size, commit, false) {
                Ok(()) => {
                    self.insert(base, size, MemType::Private, protect.to_win32(), commit, false);
                    return Ok(base);
                }
                Err(HostError::Occupied) => {
                    from = self.next_after_conflict(base, size, align).ok_or(VmError::NoMemory { size })?;
                }
                Err(e) => return Err(e.into()),
            }
        }
        Err(VmError::NoMemory { size })
    }

    fn insert(
        &mut self,
        base: u64,
        size: u64,
        kind: MemType,
        alloc_protect: u32,
        commit: Option<Protect>,
        watched: bool,
    ) {
        let pages = Pages::new(size / PAGE_SIZE, commit);
        self.regions.insert(base, Region { base, size, kind, alloc_protect, pages, view: None, watched });
    }

    /// Map a view of `size` bytes (a page multiple) of `source` from
    /// `offset`, at `addr` (64 KiB aligned) or, with `None`, at the lowest
    /// free granule. Every page is committed with `protect`, which is also
    /// the allocation protection and the view's maximum. Returns the base
    /// and the view's id. Nothing changes on failure.
    pub fn map_view(
        &mut self,
        addr: Option<u64>,
        size: u64,
        protect: Protect,
        source: H::Source,
        offset: u64,
        shared: bool,
    ) -> Result<(u64, u64), VmError> {
        if size == 0 || !size.is_multiple_of(PAGE_SIZE) {
            return Err(VmError::InvalidParameter);
        }
        let base = self.place_mapping(addr, None, size, |vm, base| {
            vm.host.map_view(base, size, protect, &source, offset, shared)
        })?;
        let id = self.next_view;
        self.next_view += 1;
        let pages = Pages::new(size / PAGE_SIZE, Some(protect));
        let view = View { id, source, offset, shared, max: protect };
        let region = Region {
            base,
            size,
            kind: MemType::Mapped,
            alloc_protect: protect.to_win32(),
            pages,
            view: Some(view),
            watched: false,
        };
        self.regions.insert(base, region);
        Ok((base, id))
    }

    /// Place a mapping of `size` bytes with `map`: at `addr` (64 KiB
    /// aligned) exactly; else at `preferred` if that range is free and maps,
    /// then (`preferred` being `Some((base, false))` forbids it) at the
    /// lowest free granule that maps. Returns the base.
    fn place_mapping(
        &mut self,
        addr: Option<u64>,
        preferred: Option<(u64, bool)>,
        size: u64,
        mut map: impl FnMut(&mut Self, u64) -> Result<(), HostError>,
    ) -> Result<u64, VmError> {
        let exact = |vm: &mut Self, addr: u64, map: &mut dyn FnMut(&mut Self, u64) -> Result<(), HostError>| {
            let (start, end) = vm.page_range(addr, size)?;
            if start != addr || !addr.is_multiple_of(ALLOCATION_GRANULARITY) {
                return Err(VmError::InvalidParameter);
            }
            if !vm.is_free(addr, end) {
                return Err(VmError::Conflict { addr });
            }
            match map(vm, addr) {
                Ok(()) => Ok(addr),
                Err(HostError::Occupied) => Err(VmError::Conflict { addr }),
                Err(HostError::Denied) => Err(VmError::AccessDenied { addr }),
                Err(e) => Err(e.into()),
            }
        };
        if let Some(addr) = addr {
            return exact(self, addr, &mut map);
        }
        if let Some((want, elsewhere)) = preferred {
            match exact(self, want, &mut map) {
                Ok(b) => return Ok(b),
                Err(VmError::Conflict { .. } | VmError::OutOfRange { .. } | VmError::InvalidParameter) if elsewhere => {
                }
                Err(e) => return Err(e),
            }
        }
        let mut from = self.start;
        for _ in 0..MAX_PLACEMENT_RETRIES {
            let base = self.find_free(from, size).ok_or(VmError::NoMemory { size })?;
            match map(self, base) {
                Ok(()) => return Ok(base),
                Err(HostError::Occupied) => {
                    from = self
                        .next_after_conflict(base, size, ALLOCATION_GRANULARITY)
                        .ok_or(VmError::NoMemory { size })?;
                }
                Err(HostError::Denied) => return Err(VmError::AccessDenied { addr: base }),
                Err(e) => return Err(e.into()),
            }
        }
        Err(VmError::NoMemory { size })
    }

    /// Map a view of an image section (D445): `pages.len()` pages of
    /// `source` from offset 0, copy-on-write, each page with its
    /// protection; at `addr` exactly, else at `preferred` (an image's base)
    /// if free, else, when `elsewhere`, at the lowest free granule. The
    /// region is `MEM_IMAGE` with allocation protection
    /// `PAGE_EXECUTE_WRITECOPY`. Returns the base and the view's id.
    /// Nothing changes on failure.
    pub fn map_image_view(
        &mut self,
        addr: Option<u64>,
        preferred: Option<u64>,
        elsewhere: bool,
        pages: &[Protect],
        source: H::Source,
    ) -> Result<(u64, u64), VmError> {
        let size = pages.len() as u64 * PAGE_SIZE;
        if size == 0 {
            return Err(VmError::InvalidParameter);
        }
        let base = self.place_mapping(addr, preferred.map(|p| (p, elsewhere)), size, |vm, base| {
            vm.host.map_view(base, size, Protect::ReadOnly, &source, 0, false)?;
            let mut i = 0;
            while i < pages.len() {
                let run = pages[i..].iter().take_while(|&&p| p == pages[i]).count();
                if pages[i] != Protect::ReadOnly
                    && let Err(e) = vm.host.protect(base + i as u64 * PAGE_SIZE, run as u64 * PAGE_SIZE, pages[i])
                {
                    let _ = vm.host.release(base, size);
                    return Err(e);
                }
                i += run;
            }
            Ok(())
        })?;
        let id = self.next_view;
        self.next_view += 1;
        let view = View { id, source, offset: 0, shared: false, max: Protect::ExecuteWriteCopy };
        let region = Region {
            base,
            size,
            kind: MemType::Image,
            alloc_protect: PAGE_EXECUTE_WRITECOPY,
            pages: Pages::from_states(pages.iter().map(|&p| Some(p))),
            view: Some(view),
            watched: false,
        };
        self.regions.insert(base, region);
        Ok((base, id))
    }

    /// Commit the whole image reservation at `base` with `pages[i]` as page
    /// `i`'s protection. Its contents are the `pieces` of `source` (offset in
    /// the image, offset in the source, length: page multiples, ascending,
    /// not overlapping), laid over it copy-on-write, then the `patches`
    /// (offset in the image, bytes); every other byte is zero (D1064). The
    /// guest sees what committing the image and writing those bytes gives,
    /// but a page no patch touches stays the source's until it is written.
    ///
    /// [`VmError::AccessDenied`] when the host refuses the file (a `noexec`
    /// mount) or a patch lies in an executable page: the image can still be
    /// committed and written.
    pub fn map_image_file(
        &mut self,
        base: u64,
        pages: &[Protect],
        pieces: &[(u64, u64, u64)],
        patches: &[(u64, Vec<u8>)],
        source: &H::Source,
    ) -> Result<(), VmError> {
        let size = pages.len() as u64 * PAGE_SIZE;
        let r = self.regions.get(&base).ok_or(VmError::NotAtBase { addr: base })?;
        if r.size != size || r.kind != MemType::Image || r.view.is_some() {
            return Err(VmError::InvalidParameter);
        }
        let span = |at: u64, len: u64| -> Result<Range<usize>, VmError> {
            let end = at.checked_add(len).filter(|&e| len != 0 && e <= size).ok_or(VmError::InvalidParameter)?;
            Ok((at / PAGE_SIZE) as usize..end.div_ceil(PAGE_SIZE) as usize)
        };
        let mut patched = vec![false; pages.len()];
        for (at, bytes) in patches {
            patched[span(*at, bytes.len() as u64)?].fill(true);
        }
        if patched.iter().zip(pages).any(|(&patched, p)| patched && p.executable()) {
            return Err(VmError::AccessDenied { addr: base });
        }
        // What the host gives each page before the last step.
        let mut now = vec![Protect::NoAccess; pages.len()];
        let mut maps: Vec<(u64, u64, u64, Protect)> = Vec::with_capacity(pieces.len());
        for &(at, offset, len) in pieces {
            if ![at, offset, len].iter().all(|v| v.is_multiple_of(PAGE_SIZE)) {
                return Err(VmError::InvalidParameter);
            }
            let range = span(at, len)?;
            let first = pages[range.start];
            // Writable until it is patched, in one map: splitting it would
            // cost a call for each part.
            let write = !first.writable() && !first.executable() && patched[range.clone()].contains(&true);
            let prot = if write { Protect::ReadWrite } else { first };
            now[range].fill(prot);
            match maps.last_mut() {
                Some(m) if m.0 + m.1 == base + at && m.2 + m.1 == offset && m.3 == prot => m.1 += len,
                _ => maps.push((base + at, len, offset, prot)),
            }
        }
        // Executable parts first: a host that refuses them has replaced
        // nothing yet.
        maps.sort_by_key(|m| !m.3.executable());
        match self.host.map_over(source, &maps) {
            Ok(()) => {}
            Err(HostError::Denied) => return Err(VmError::AccessDenied { addr: base }),
            Err(e) => return Err(e.into()),
        }
        let ready: Vec<Protect> =
            now.iter().zip(&patched).map(|(&p, &w)| if w && !p.writable() { Protect::ReadWrite } else { p }).collect();
        self.protect_changed(base, &now, &ready)?;
        for (at, bytes) in patches {
            self.host.write(base + at, bytes)?;
        }
        self.protect_changed(base, &ready, pages)?;
        self.region_mut(base).pages = Pages::from_states(pages.iter().map(|&p| Some(p)));
        Ok(())
    }

    /// Give each run of the pages from `base` whose host protection changes
    /// its new one.
    fn protect_changed(&mut self, base: u64, old: &[Protect], new: &[Protect]) -> Result<(), HostError> {
        let mut i = 0;
        while i < new.len() {
            let run =
                (i..new.len()).take_while(|&k| new[k] == new[i] && (old[k] == new[k]) == (old[i] == new[i])).count();
            if old[i] != new[i] {
                self.host.protect(base + i as u64 * PAGE_SIZE, run as u64 * PAGE_SIZE, new[i])?;
            }
            i += run;
        }
        Ok(())
    }

    /// The view holding `addr`: its base, its size and the view.
    pub fn view_at(&self, addr: u64) -> Option<(u64, u64, &View<H::Source>)> {
        let r = self.regions.range(..=addr).next_back().map(|(_, r)| r).filter(|r| addr < r.end())?;
        r.view.as_ref().map(|v| (r.base, r.size, v))
    }

    /// Unmap the whole view at `base`, if it is a view (and the view `id`,
    /// when given). The host mapping goes first; if that fails, the region
    /// stays, so its range is never reused, and the ledger has forgotten it,
    /// so guarded copies refuse it (D92). Returns the removed view, for the
    /// caller to drop after releasing the lock.
    pub fn unmap_view(&mut self, base: u64, id: Option<u64>) -> Result<View<H::Source>, VmError> {
        let r = self.regions.get(&base).ok_or(VmError::NotAtBase { addr: base })?;
        match &r.view {
            Some(v) if id.is_none_or(|id| id == v.id) => {}
            _ => return Err(VmError::NotAtBase { addr: base }),
        }
        let size = r.size;
        self.drop_locks(base, base + size);
        self.host.release(base, size)?;
        self.forget_offer(base, base + size);
        let r = self.regions.remove(&base).expect("checked above");
        Ok(r.view.expect("checked above"))
    }

    /// The region holding all of `[start, end)`.
    fn region_of(&self, start: u64, end: u64) -> Result<&Region<H::Source>, VmError> {
        self.regions
            .range(..=start)
            .next_back()
            .map(|(_, r)| r)
            .filter(|r| end <= r.end())
            .ok_or(VmError::NotReserved { addr: start })
    }

    fn region_mut(&mut self, start: u64) -> &mut Region<H::Source> {
        self.regions.range_mut(..=start).next_back().map(|(_, r)| r).expect("checked by region_of")
    }

    fn set_pages(&mut self, start: u64, end: u64, state: Option<Protect>) {
        self.forget_offer(start, end);
        let r = self.region_mut(start);
        let (a, b) = (r.page_index(start), r.page_index(end));
        r.pages.fill(a, b, state);
    }

    /// Commit the pages of `[addr, addr + size)` with `protect`. The range
    /// must lie in one reservation. Pages that are already committed get
    /// the new protection too.
    pub fn commit(&mut self, addr: u64, size: u64, protect: Protect) -> Result<(), VmError> {
        let (start, end) = self.page_range(addr, size)?;
        self.region_of(start, end)?;
        self.host.protect(start, end - start, protect)?;
        self.set_pages(start, end, Some(protect));
        Ok(())
    }

    /// Change the protection of committed pages; returns the old protection
    /// of the first page.
    pub fn protect(&mut self, addr: u64, size: u64, protect: Protect) -> Result<Protect, VmError> {
        let (start, end) = self.page_range(addr, size)?;
        let r = self.region_of(start, end)?;
        let (a, b) = (r.page_index(start), r.page_index(end));
        if let Some((first, _, _)) = r.pages.runs_in(a, b).find(|&(_, _, s)| s.is_none()) {
            return Err(VmError::NotCommitted { addr: r.base + first * PAGE_SIZE });
        }
        let old = r.pages.run_from(a).0.expect("all committed");
        self.host.protect(start, end - start, protect)?;
        self.set_pages(start, end, Some(protect));
        Ok(old)
    }

    /// Decommit pages: they become reserved and read as zero when committed
    /// again.
    pub fn decommit(&mut self, addr: u64, size: u64) -> Result<(), VmError> {
        let (start, end) = self.page_range(addr, size)?;
        let watched = self.region_of(start, end)?.watched;
        self.drop_locks(start, end);
        self.host.decommit(start, end - start)?;
        self.set_pages(start, end, None);
        // Decommitted pages are unwritten on Windows (r1
        // `after-decommit-3`); the host's decommit made them read as
        // written (D730).
        if watched {
            self.host.rewatch(start, end - start)?;
        }
        Ok(())
    }

    /// Release a whole reservation, given its base.
    pub fn release(&mut self, base: u64) -> Result<(), VmError> {
        let r = self.regions.get(&base).ok_or(VmError::NotAtBase { addr: base })?;
        let (size, watched) = (r.size, r.watched);
        if watched {
            // The release ends the registration anyway; this one only
            // makes it explicit, so its failure changes nothing.
            let _ = self.host.unwatch(base, size);
        }
        self.drop_locks(base, base + size);
        self.host.release(base, size)?;
        self.forget_offer(base, base + size);
        self.regions.remove(&base);
        Ok(())
    }

    /// Release the pages of `[addr, addr + size)`, which must lie in one
    /// reservation. What remains of it on either side becomes a reservation
    /// of its own, whose allocation base is its first page, as Windows
    /// splits the region.
    pub fn release_range(&mut self, addr: u64, size: u64) -> Result<(), VmError> {
        let (start, end) = self.page_range(addr, size)?;
        let r = self.region_of(start, end)?;
        let (base, watched) = (r.base, r.watched);
        if watched {
            // As in `release`: the pages left on either side stay watched.
            let _ = self.host.unwatch(start, end - start);
        }
        self.drop_locks(start, end);
        self.host.release(start, end - start)?;
        self.forget_offer(start, end);
        let r = self.regions.remove(&base).expect("checked by region_of");
        let (a, b, r_end) = (r.page_index(start), r.page_index(end), r.end());
        if start > r.base {
            let pages = r.pages.slice(0, a);
            let lower = Region { size: start - r.base, pages, view: r.view.clone(), ..r };
            self.regions.insert(lower.base, lower);
        }
        if end < r_end {
            let pages = r.pages.slice(b, r.pages.len);
            let upper = Region { base: end, size: r_end - end, pages, ..r };
            self.regions.insert(upper.base, upper);
        }
        Ok(())
    }

    /// The watched reservation holding all of `[start, end)` (page
    /// aligned): its base and size (D730).
    pub fn watched_region(&self, start: u64, end: u64) -> Option<(u64, u64)> {
        self.region_of(start, end).ok().filter(|r| r.watched && start < end).map(|r| (r.base, r.size))
    }

    /// Append to `pages` the written pages of `[start, end)`, which must lie
    /// in one watched reservation, ascending, at most `max` (0: all); with
    /// `reset` exactly those read as unwritten again. Reserved and
    /// decommitted pages are never written (D730).
    pub fn written_pages(
        &mut self,
        start: u64,
        end: u64,
        max: u64,
        reset: bool,
        pages: &mut Vec<u64>,
    ) -> Result<(), VmError> {
        if self.watched_region(start, end).is_none() {
            return Err(VmError::NotReserved { addr: start });
        }
        Ok(self.host.written(start, end - start, max, reset, pages)?)
    }

    /// Reset the watch of the watched pages in `[start, end)`, which may
    /// cross reservations; unwatched pages are left alone (`MEM_RESET`, r1
    /// `after-mem-reset-5`, D730).
    pub fn reset_written(&mut self, start: u64, end: u64) -> Result<(), VmError> {
        let watched: Vec<(u64, u64)> = self
            .regions
            .range(..end)
            .map(|(_, r)| r)
            .filter(|r| r.watched && r.end() > start)
            .map(|r| (r.base.max(start), r.end().min(end)))
            .collect();
        for (a, b) in watched {
            self.host.written(a, b - a, 0, true, &mut Vec::new())?;
        }
        Ok(())
    }

    /// `NtQueryVirtualMemory(MemoryBasicInformation)` for `addr`.
    pub fn query(&self, addr: u64) -> Result<MemoryInfo, VmError> {
        if addr < self.start || addr >= self.end {
            return Err(VmError::OutOfRange { addr });
        }
        let page = align_down(addr, PAGE_SIZE);
        match self.regions.range(..=page).next_back().map(|(_, r)| r).filter(|r| page < r.end()) {
            Some(r) => {
                let (state, run) = r.pages.run_from(r.page_index(page));
                Ok(MemoryInfo {
                    base: page,
                    allocation_base: r.base,
                    allocation_protect: r.alloc_protect,
                    region_size: run * PAGE_SIZE,
                    state: state.map_or(State::Reserved, State::Committed),
                    kind: Some(r.kind),
                })
            }
            None => {
                let next = self.regions.range(page..).next().map_or(self.end, |(&b, _)| b);
                Ok(MemoryInfo {
                    base: page,
                    allocation_base: 0,
                    allocation_protect: 0,
                    region_size: next - page,
                    state: State::Free,
                    kind: None,
                })
            }
        }
    }

    /// Check that `[addr, addr + len)` lies in one reservation, committed,
    /// with every page passing `ok`.
    fn check_access(&self, addr: u64, len: usize, ok: fn(Protect) -> bool) -> Result<(), VmError> {
        let (start, end) = self.page_range(addr, len as u64)?;
        let r = self.region_of(start, end)?;
        for (first, _, p) in r.pages.runs_in(r.page_index(start), r.page_index(end)) {
            let at = r.base + first * PAGE_SIZE;
            match p {
                None => return Err(VmError::NotCommitted { addr: at }),
                Some(p) if !ok(p) => return Err(VmError::AccessDenied { addr: at }),
                Some(_) => {}
            }
        }
        Ok(())
    }

    /// Write guest memory that this manager has committed writable.
    pub fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), VmError> {
        if data.is_empty() {
            return Ok(());
        }
        self.check_access(addr, data.len(), Protect::writable)?;
        Ok(self.host.write(addr, data)?)
    }

    /// Read guest memory that this manager has committed readable.
    pub fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), VmError> {
        if buf.is_empty() {
            return Ok(());
        }
        self.check_access(addr, buf.len(), Protect::readable)?;
        Ok(self.host.read(addr, buf)?)
    }
}

#[cfg(test)]
mod tests;
