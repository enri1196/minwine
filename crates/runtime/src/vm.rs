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

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;

use nt_types::layout::{ALLOCATION_GRANULARITY, PAGE_SIZE};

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
    Other(String),
}

impl From<HostError> for VmError {
    fn from(e: HostError) -> Self {
        match e {
            HostError::Occupied => VmError::Host("address already mapped".into()),
            HostError::Other(s) => VmError::Host(s),
        }
    }
}

/// The raw memory operations the VA manager needs. Addresses and lengths
/// are page aligned and inside the guest range.
pub trait Host: Send + 'static {
    /// Reserve `len` bytes at exactly `addr`, inaccessible, without
    /// replacing anything (`MAP_FIXED_NOREPLACE`).
    fn reserve(&mut self, addr: u64, len: u64) -> Result<(), HostError>;
    fn protect(&mut self, addr: u64, len: u64, prot: Protect) -> Result<(), HostError>;
    /// Make the pages inaccessible and drop their contents.
    fn decommit(&mut self, addr: u64, len: u64) -> Result<(), HostError>;
    fn release(&mut self, addr: u64, len: u64) -> Result<(), HostError>;
    /// Write guest memory. Fails on pages the host cannot write.
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), HostError>;
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), HostError>;
}

fn align_down(v: u64, a: u64) -> u64 {
    v & !(a - 1)
}

fn align_up(v: u64, a: u64) -> Option<u64> {
    v.checked_next_multiple_of(a)
}

/// One reservation.
#[derive(Clone, Debug)]
struct Region {
    base: u64,
    /// Page multiple.
    size: u64,
    kind: MemType,
    alloc_protect: u32,
    /// Per page: `None` reserved, `Some` committed.
    pages: Vec<Option<Protect>>,
}

impl Region {
    fn end(&self) -> u64 {
        self.base + self.size
    }

    /// The end of the last 64 KiB granule the region touches: the rest of
    /// that granule cannot be reserved by anything else, as on Windows.
    fn granule_end(&self) -> u64 {
        self.end().next_multiple_of(ALLOCATION_GRANULARITY)
    }

    fn page_index(&self, addr: u64) -> usize {
        ((addr - self.base) / PAGE_SIZE) as usize
    }
}

/// The VA manager.
#[derive(Debug)]
pub struct Vm<H> {
    host: H,
    start: u64,
    end: u64,
    regions: BTreeMap<u64, Region>,
}

/// How many occupied candidates a placement search skips before giving up.
const MAX_PLACEMENT_RETRIES: usize = 1024;

impl<H: Host> Vm<H> {
    /// A manager for the guest range `start..end` (64 KiB aligned).
    pub fn new(host: H, start: u64, end: u64) -> Self {
        assert!(start.is_multiple_of(ALLOCATION_GRANULARITY) && end.is_multiple_of(ALLOCATION_GRANULARITY));
        assert!(start < end);
        Vm { host, start, end, regions: BTreeMap::new() }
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
        let mut cursor = from.max(self.start).next_multiple_of(ALLOCATION_GRANULARITY);
        for r in self.regions.values() {
            if r.granule_end() <= cursor {
                continue;
            }
            if cursor.checked_add(size)? <= r.base {
                return Some(cursor);
            }
            cursor = r.granule_end();
        }
        (cursor.checked_add(size)? <= self.end).then_some(cursor)
    }

    /// Reserve `size` bytes, at `addr` (rounded down to 64 KiB, as
    /// `NtAllocateVirtualMemory` does) or, with `None`, at the lowest free
    /// address. `protect` is reported as the allocation protection; image
    /// regions report `PAGE_EXECUTE_WRITECOPY` as on Windows. Returns the
    /// base.
    pub fn reserve(&mut self, addr: Option<u64>, size: u64, kind: MemType, protect: Protect) -> Result<u64, VmError> {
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
                match self.host.reserve(base, end - base) {
                    Ok(()) => {}
                    Err(HostError::Occupied) => return Err(VmError::Conflict { addr }),
                    Err(e) => return Err(e.into()),
                }
                self.insert(base, end - base, kind, alloc_protect);
                Ok(base)
            }
            None => {
                let size = align_up(size, PAGE_SIZE).filter(|&s| s > 0).ok_or(VmError::InvalidParameter)?;
                let mut from = self.start;
                for _ in 0..MAX_PLACEMENT_RETRIES {
                    let base = self.find_free(from, size).ok_or(VmError::NoMemory { size })?;
                    match self.host.reserve(base, size) {
                        Ok(()) => {
                            self.insert(base, size, kind, alloc_protect);
                            return Ok(base);
                        }
                        // Something of the host's is there: try the next
                        // granule.
                        Err(HostError::Occupied) => from = base + ALLOCATION_GRANULARITY,
                        Err(e) => return Err(e.into()),
                    }
                }
                Err(VmError::NoMemory { size })
            }
        }
    }

    fn insert(&mut self, base: u64, size: u64, kind: MemType, alloc_protect: u32) {
        let pages = vec![None; (size / PAGE_SIZE) as usize];
        self.regions.insert(base, Region { base, size, kind, alloc_protect, pages });
    }

    /// The region holding all of `[start, end)`.
    fn region_of(&self, start: u64, end: u64) -> Result<&Region, VmError> {
        self.regions
            .range(..=start)
            .next_back()
            .map(|(_, r)| r)
            .filter(|r| end <= r.end())
            .ok_or(VmError::NotReserved { addr: start })
    }

    fn region_mut(&mut self, start: u64) -> &mut Region {
        self.regions.range_mut(..=start).next_back().map(|(_, r)| r).expect("checked by region_of")
    }

    fn set_pages(&mut self, start: u64, end: u64, state: Option<Protect>) {
        let r = self.region_mut(start);
        let (a, b) = (r.page_index(start), r.page_index(end));
        r.pages[a..b].fill(state);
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
        let pages = &r.pages[r.page_index(start)..r.page_index(end)];
        if let Some(i) = pages.iter().position(Option::is_none) {
            return Err(VmError::NotCommitted { addr: start + i as u64 * PAGE_SIZE });
        }
        let old = pages[0].expect("all committed");
        self.host.protect(start, end - start, protect)?;
        self.set_pages(start, end, Some(protect));
        Ok(old)
    }

    /// Decommit pages: they become reserved and read as zero when committed
    /// again.
    pub fn decommit(&mut self, addr: u64, size: u64) -> Result<(), VmError> {
        let (start, end) = self.page_range(addr, size)?;
        self.region_of(start, end)?;
        self.host.decommit(start, end - start)?;
        self.set_pages(start, end, None);
        Ok(())
    }

    /// Release a whole reservation, given its base.
    pub fn release(&mut self, base: u64) -> Result<(), VmError> {
        let r = self.regions.get(&base).ok_or(VmError::NotAtBase { addr: base })?;
        self.host.release(r.base, r.size)?;
        self.regions.remove(&base);
        Ok(())
    }

    /// Release the pages of `[addr, addr + size)`, which must lie in one
    /// reservation. What remains of it on either side becomes a reservation
    /// of its own, whose allocation base is its first page, as Windows
    /// splits the region.
    pub fn release_range(&mut self, addr: u64, size: u64) -> Result<(), VmError> {
        let (start, end) = self.page_range(addr, size)?;
        let r = self.region_of(start, end)?.clone();
        self.host.release(start, end - start)?;
        self.regions.remove(&r.base);
        let (a, b) = (r.page_index(start), r.page_index(end));
        if start > r.base {
            let lower = Region { size: start - r.base, pages: r.pages[..a].to_vec(), ..r.clone() };
            self.regions.insert(lower.base, lower);
        }
        if end < r.end() {
            let upper = Region { base: end, size: r.end() - end, pages: r.pages[b..].to_vec(), ..r };
            self.regions.insert(upper.base, upper);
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
                let i = r.page_index(page);
                let run = r.pages[i..].iter().take_while(|&&p| p == r.pages[i]).count() as u64;
                Ok(MemoryInfo {
                    base: page,
                    allocation_base: r.base,
                    allocation_protect: r.alloc_protect,
                    region_size: run * PAGE_SIZE,
                    state: r.pages[i].map_or(State::Reserved, State::Committed),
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
        for (i, p) in r.pages[r.page_index(start)..r.page_index(end)].iter().enumerate() {
            let at = start + i as u64 * PAGE_SIZE;
            match p {
                None => return Err(VmError::NotCommitted { addr: at }),
                Some(p) if !ok(*p) => return Err(VmError::AccessDenied { addr: at }),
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
