//! Byte copies for NT argument decoding and runtime access (plan §4.3).
//!
//! Handlers copy through [`GuestMemory`], so bad pointers become errors rather
//! than host faults. No Rust references to guest storage are exposed.
//!
//! - [`VecMemory`]: mock used by NT unit tests (no native code).
//! - [`DirectMemory`]: guarded local access via `sys` (D92).
//! - [`ProcessVmMemory`]: transitional remote adapter for the legacy ring.

use std::marker::PhantomData;
use std::ops::Range;
use std::sync::{Arc, Mutex};

use nt_types::NtStatus;

/// A failed guest-memory access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemError {
    /// Some byte in `addr..addr+len` is unmapped, inaccessible, or outside
    /// the guest regions.
    Fault { addr: u64, len: u64 },
    /// `addr + len` overflows the address space.
    Overflow,
}

impl From<MemError> for NtStatus {
    fn from(_: MemError) -> Self {
        NtStatus::ACCESS_VIOLATION
    }
}

/// Byte-level access to the address space of one guest process.
///
/// Implementations must be all-or-nothing from the caller's point of view: a
/// partial read or write is reported as [`MemError::Fault`]. This does not
/// promise rollback: a failed copy may already have changed a prefix.
pub trait GuestMemory: Send + Sync {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), MemError>;
    fn write(&self, addr: u64, data: &[u8]) -> Result<(), MemError>;
}

/// Convenience readers. Implemented for every [`GuestMemory`].
pub trait GuestMemoryExt: GuestMemory {
    fn read_u16(&self, addr: u64) -> Result<u16, MemError> {
        let mut b = [0; 2];
        self.read(addr, &mut b)?;
        Ok(u16::from_le_bytes(b))
    }
    fn read_u32(&self, addr: u64) -> Result<u32, MemError> {
        let mut b = [0; 4];
        self.read(addr, &mut b)?;
        Ok(u32::from_le_bytes(b))
    }
    fn read_u64(&self, addr: u64) -> Result<u64, MemError> {
        let mut b = [0; 8];
        self.read(addr, &mut b)?;
        Ok(u64::from_le_bytes(b))
    }
    /// Copy `len` bytes into a new buffer. Callers bound `len` first; this
    /// function does not impose a policy limit.
    fn read_vec(&self, addr: u64, len: usize) -> Result<Vec<u8>, MemError> {
        let mut v = vec![0; len];
        self.read(addr, &mut v)?;
        Ok(v)
    }
    fn write_u32(&self, addr: u64, v: u32) -> Result<(), MemError> {
        self.write(addr, &v.to_le_bytes())
    }
    fn write_u64(&self, addr: u64, v: u64) -> Result<(), MemError> {
        self.write(addr, &v.to_le_bytes())
    }
}

impl<M: GuestMemory + ?Sized> GuestMemoryExt for M {}

/// A typed guest address. Never dereferenced on the host; it is a number
/// that is resolved through [`GuestMemory`].
pub struct GuestPtr<T> {
    addr: u64,
    _ty: PhantomData<fn() -> T>,
}

impl<T> GuestPtr<T> {
    pub const fn new(addr: u64) -> Self {
        Self { addr, _ty: PhantomData }
    }
    pub const fn null() -> Self {
        Self::new(0)
    }
    pub const fn addr(self) -> u64 {
        self.addr
    }
    pub const fn is_null(self) -> bool {
        self.addr == 0
    }
}

impl<T> Clone for GuestPtr<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for GuestPtr<T> {}
impl<T> PartialEq for GuestPtr<T> {
    fn eq(&self, o: &Self) -> bool {
        self.addr == o.addr
    }
}
impl<T> Eq for GuestPtr<T> {}
impl<T> std::fmt::Debug for GuestPtr<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GuestPtr({:#x})", self.addr)
    }
}

fn end_of(addr: u64, len: usize) -> Result<u64, MemError> {
    addr.checked_add(len as u64).ok_or(MemError::Overflow)
}

/// Mock guest memory: a set of non-overlapping mapped regions. Accesses that
/// touch any unmapped byte fault.
#[derive(Debug, Default)]
pub struct VecMemory {
    regions: Mutex<Vec<(u64, Vec<u8>)>>,
}

impl VecMemory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Map `len` zeroed bytes at `base`. Panics on overlap (test misuse).
    pub fn map(&self, base: u64, len: usize) -> &Self {
        let end = end_of(base, len).expect("region wraps");
        let mut r = self.regions.lock().unwrap();
        for (b, d) in r.iter() {
            let e = *b + d.len() as u64;
            assert!(end <= *b || base >= e, "overlapping test regions");
        }
        r.push((base, vec![0; len]));
        self
    }

    /// Map a region initialised with `data`.
    pub fn map_bytes(&self, base: u64, data: &[u8]) -> &Self {
        self.map(base, data.len());
        self.write(base, data).expect("just mapped");
        self
    }

    fn with_range<R>(&self, addr: u64, len: usize, f: impl FnOnce(&mut [u8]) -> R) -> Result<R, MemError> {
        let end = end_of(addr, len)?;
        let mut r = self.regions.lock().unwrap();
        for (b, d) in r.iter_mut() {
            let e = *b + d.len() as u64;
            if addr >= *b && end <= e {
                let s = (addr - *b) as usize;
                return Ok(f(&mut d[s..s + len]));
            }
        }
        Err(MemError::Fault { addr, len: len as u64 })
    }
}

impl GuestMemory for VecMemory {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), MemError> {
        if buf.is_empty() {
            return Ok(());
        }
        self.with_range(addr, buf.len(), |s| buf.copy_from_slice(s))
    }
    fn write(&self, addr: u64, data: &[u8]) -> Result<(), MemError> {
        if data.is_empty() {
            return Ok(());
        }
        self.with_range(addr, data.len(), |s| s.copy_from_slice(data))
    }
}

/// The guest regions a legacy [`ProcessVmMemory`] may touch. The VA
/// manager's reservations change while the guest runs, so the set is
/// consulted on every access (plan §4.3).
pub trait GuestRegions: Send + Sync + std::fmt::Debug {
    /// Does `addr..end` lie in guest regions? Adjacent regions may be
    /// crossed, as real memory allows.
    fn contains(&self, addr: u64, end: u64) -> bool;
}

/// A fixed list of ranges.
impl GuestRegions for Vec<Range<u64>> {
    fn contains(&self, addr: u64, end: u64) -> bool {
        let mut at = addr;
        // Each step moves `at` to the end of a range that holds it, so this
        // ends after at most `self.len()` steps.
        for _ in 0..=self.len() {
            if at >= end {
                return true;
            }
            match self.iter().find(|r| r.start <= at && at < r.end) {
                Some(r) => at = r.end,
                None => return false,
            }
        }
        at >= end
    }
}

/// Transitional remote guest memory: `process_vm_readv`/`process_vm_writev` against a
/// pid. In phase 1 the pid is our own and `regions` restricts access to the
/// guest ranges recorded by the VA manager, so a guest pointer into host
/// memory fails exactly as an unmapped pointer will after the split.
#[derive(Debug)]
pub struct ProcessVmMemory {
    pid: u32,
    regions: Option<Arc<dyn GuestRegions>>,
}

/// Production local memory (D92). Construction requires the `sys::mm` guest
/// claim. Each accessing thread must keep a `sys::signals::AltStack` guard
/// alive; nonempty copies without that setup fail instead of touching memory.
#[derive(Clone, Copy, Debug)]
pub struct DirectMemory(sys::guest_copy::GuestAccess);

impl DirectMemory {
    pub fn new() -> Result<Self, sys::guest_copy::CopyError> {
        sys::guest_copy::GuestAccess::new().map(Self)
    }

    fn error(addr: u64, len: usize, e: sys::guest_copy::CopyError) -> MemError {
        match e {
            sys::guest_copy::CopyError::Overflow => MemError::Overflow,
            _ => MemError::Fault { addr, len: len as u64 },
        }
    }
}

impl GuestMemory for DirectMemory {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), MemError> {
        self.0.read(addr, buf).map_err(|e| Self::error(addr, buf.len(), e))
    }

    fn write(&self, addr: u64, data: &[u8]) -> Result<(), MemError> {
        self.0.write(addr, data).map_err(|e| Self::error(addr, data.len(), e))
    }
}

impl ProcessVmMemory {
    /// Access the whole address space of `pid` (phase 2: the guest child).
    pub fn new(pid: u32) -> Self {
        Self { pid, regions: None }
    }

    /// Access only the fixed `regions` of `pid`.
    pub fn restricted(pid: u32, regions: impl IntoIterator<Item = Range<u64>>) -> Self {
        Self::with_regions(pid, Arc::new(regions.into_iter().collect::<Vec<_>>()))
    }

    /// Access only what `regions` contains at the time of each access
    /// (phase 1: our own pid, restricted to the VA manager's regions).
    pub fn with_regions(pid: u32, regions: Arc<dyn GuestRegions>) -> Self {
        Self { pid, regions: Some(regions) }
    }

    fn check(&self, addr: u64, len: usize) -> Result<(), MemError> {
        let end = end_of(addr, len)?;
        match &self.regions {
            None => Ok(()),
            Some(rs) if rs.contains(addr, end) => Ok(()),
            Some(_) => Err(MemError::Fault { addr, len: len as u64 }),
        }
    }
}

impl GuestMemory for ProcessVmMemory {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), MemError> {
        if buf.is_empty() {
            return Ok(());
        }
        self.check(addr, buf.len())?;
        match sys::process_vm::read(self.pid, addr, buf) {
            Ok(n) if n == buf.len() => Ok(()),
            _ => Err(MemError::Fault { addr, len: buf.len() as u64 }),
        }
    }
    fn write(&self, addr: u64, data: &[u8]) -> Result<(), MemError> {
        if data.is_empty() {
            return Ok(());
        }
        self.check(addr, data.len())?;
        match sys::process_vm::write(self.pid, addr, data) {
            Ok(n) if n == data.len() => Ok(()),
            _ => Err(MemError::Fault { addr, len: data.len() as u64 }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vec_memory_reads_writes_and_faults() {
        let m = VecMemory::new();
        m.map(0x1000, 0x100);
        m.write_u32(0x1010, 0xdead_beef).unwrap();
        assert_eq!(m.read_u32(0x1010).unwrap(), 0xdead_beef);
        // Crossing the end of the region faults.
        assert!(matches!(m.read_vec(0x10f0, 0x20), Err(MemError::Fault { .. })));
        // Unmapped.
        assert!(m.read_u64(0).is_err());
        // Overflow.
        assert_eq!(m.read_vec(u64::MAX, 2), Err(MemError::Overflow));
        // Empty accesses always succeed, even at null.
        assert!(m.read(0, &mut []).is_ok());
    }

    #[test]
    fn regions_do_not_merge() {
        let m = VecMemory::new();
        m.map(0x1000, 0x10).map(0x1010, 0x10);
        // Adjacent regions are separate mappings; a read spanning both faults.
        // This is stricter than real memory, which keeps tests conservative.
        assert!(m.read_vec(0x1008, 0x10).is_err());
    }

    #[test]
    fn process_vm_memory_own_pid() {
        let data = [0x11u8; 64];
        let base = data.as_ptr() as u64;
        let m = ProcessVmMemory::new(std::process::id());
        assert_eq!(m.read_vec(base, 64).unwrap(), data);
        assert!(m.read_u64(0x10).is_err(), "unmapped read must fail, not crash");
    }

    #[test]
    fn process_vm_memory_restriction() {
        let data = [0x22u8; 64];
        let base = data.as_ptr() as u64;
        let m = ProcessVmMemory::restricted(std::process::id(), std::iter::once(base..base + 32));
        assert!(m.read_vec(base, 32).is_ok());
        assert!(m.read_vec(base, 33).is_err(), "outside the guest region");
        assert!(m.read_vec(base + 32, 1).is_err());
    }

    #[test]
    fn region_lists_allow_adjacent_ranges_only() {
        let r: Vec<Range<u64>> = vec![0x3000..0x4000, 0x1000..0x2000, 0x2000..0x3000, 0x5000..0x6000];
        assert!(r.contains(0x1800, 0x3800), "three adjacent ranges");
        assert!(!r.contains(0x3800, 0x5800), "a hole between them");
        assert!(!r.contains(0x0, 0x10));
        assert!(r.contains(0x5000, 0x6000));
        assert!(!r.contains(0x5000, 0x6001));
    }

    #[test]
    fn mem_error_maps_to_access_violation() {
        let s: NtStatus = MemError::Overflow.into();
        assert_eq!(s, NtStatus::ACCESS_VIOLATION);
    }
}
