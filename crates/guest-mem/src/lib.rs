//! Byte copies for NT argument decoding and runtime access (plan §4.3).
//!
//! Handlers copy through [`GuestMemory`], so bad pointers become errors rather
//! than host faults. No Rust references to guest storage are exposed.
//!
//! - [`VecMemory`]: mock used by NT unit tests (no native code).
//! - [`DirectMemory`]: guarded local access via `sys` (D92).
//!
//! Typed access (D688 rule 9) mirrors guest-common's: a [`GuestPtr<T>`]
//! reaches a field with [`field!`], and [`GuestMemoryExt::read_pod`] and
//! [`GuestMemoryExt::write_pod`] copy a whole [`Plain`] value, encoded field
//! by field by `nt_types::abi::Plain`. [`to_bytes`] and [`Plain::read_from`]
//! are the same codec over a host byte buffer.

use std::marker::PhantomData;
use std::sync::Mutex;

use nt_types::NtStatus;
pub use nt_types::abi::Plain;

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

    /// [`GuestMemory::write`] of each part in order, stopping at the first
    /// failure. An implementation may batch them (one ownership lease).
    fn write_parts(&self, parts: &[(u64, &[u8])]) -> Result<(), MemError> {
        parts.iter().try_for_each(|&(addr, data)| self.write(addr, data))
    }

    /// [`GuestMemory::read`] of each part in order, stopping at the first
    /// failure.
    fn read_parts(&self, parts: &mut [(u64, &mut [u8])]) -> Result<(), MemError> {
        parts.iter_mut().try_for_each(|(addr, buf)| self.read(*addr, buf))
    }
    /// Copy `runs` from guest memory to guest memory in order, without a
    /// buffer between, where that gives what reading `source` (address and
    /// length, holding every run's source) whole first and then writing the
    /// runs gives (D1063). `None`: nothing was written, and the caller reads,
    /// then writes. An error is a destination's: what was written before it
    /// stays.
    fn copy_direct(&self, source: (u64, u64), runs: &[CopyRun]) -> Option<Result<(), MemError>> {
        let _ = (source, runs);
        None
    }
    /// Read up to `len` bytes of the file `fd` at `offset` straight into
    /// guest memory at `addr` when the host's page cache holds them (D827).
    /// Memory that cannot do so answers [`ReadInto::WouldBlock`], and the
    /// caller stages the read.
    fn read_fd_cached(&self, fd: std::os::fd::BorrowedFd<'_>, addr: u64, len: usize, offset: u64) -> ReadInto {
        let _ = (fd, addr, len, offset);
        ReadInto::WouldBlock
    }
}

pub use sys::guest_copy::{ReadInto, Run as CopyRun};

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
    /// Copy the `T` at `p` out: one [`GuestMemory::read`] of its
    /// [`Plain::SIZE`] bytes, so all of it or an error.
    fn read_pod<T: Plain>(&self, p: GuestPtr<T>) -> Result<T, MemError> {
        let b = self.read_vec(p.addr(), T::SIZE)?;
        Ok(T::read_from(&b).expect("SIZE bytes were read"))
    }
    /// Copy `v` to `p`: one [`GuestMemory::write`] of its [`Plain::SIZE`]
    /// bytes, padding written as zero.
    fn write_pod<T: Plain>(&self, p: GuestPtr<T>, v: &T) -> Result<(), MemError> {
        self.write(p.addr(), &to_bytes(v))
    }
}

impl<M: GuestMemory + ?Sized> GuestMemoryExt for M {}

/// The [`Plain::SIZE`] bytes of `v`, as [`GuestMemoryExt::write_pod`]
/// writes them: each field little-endian at its offset, padding zero. The
/// byte-buffer view of D688 rule 9 (`as_bytes`); [`Plain::read_from`] is the
/// other direction.
pub fn to_bytes<T: Plain>(v: &T) -> Vec<u8> {
    let mut b = vec![0; T::SIZE];
    v.write_to(&mut b);
    b
}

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
    /// The `n`th `T` after this one (`p + n` in C).
    pub const fn add(self, n: usize) -> Self {
        Self::new(self.addr.wrapping_add((n * size_of::<T>()) as u64))
    }
    /// The same address, as a pointer to a `U`.
    pub const fn cast<U>(self) -> GuestPtr<U> {
        GuestPtr::new(self.addr)
    }
    /// The field `offset` bytes in; `_field` only names its type (it is
    /// never called). Use [`field!`], which computes both from the
    /// definition.
    #[doc(hidden)]
    pub const fn project<F>(self, offset: usize, _field: fn(T) -> F) -> GuestPtr<F> {
        GuestPtr::new(self.addr.wrapping_add(offset as u64))
    }
}

/// `field!(p, Struct.member)`: the [`GuestPtr`] to `member` of the `Struct`
/// that `p` (a `GuestPtr<Struct>`) points to, its offset taken from the
/// definition with `offset_of!` (`&p->member` in C), as guest-common's
/// `field!`. It works for packed structs too: the type witness takes the
/// struct by value, so no reference to a field is formed.
#[macro_export]
macro_rules! field {
    ($p:expr, $s:ident . $f:ident) => {{
        let p: $crate::GuestPtr<$s> = $p;
        p.project(::core::mem::offset_of!($s, $f), |s: $s| s.$f)
    }};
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
    /// Whatever the size: a source in one region and no run onto it. No two
    /// addresses share a byte here.
    fn copy_direct(&self, (from, len): (u64, u64), runs: &[CopyRun]) -> Option<Result<(), MemError>> {
        let to = from.checked_add(len)?;
        self.with_range(from, usize::try_from(len).ok()?, |_| ()).ok()?;
        for r in runs {
            let (src_end, dst_end) = (end_of(r.src, r.len).ok()?, end_of(r.dst, r.len).ok()?);
            if r.src < from || src_end > to || (r.dst < to && dst_end > from) {
                return None;
            }
        }
        Some(runs.iter().try_for_each(|r| self.write(r.dst, &self.read_vec(r.src, r.len)?)))
    }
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

    fn write_parts(&self, parts: &[(u64, &[u8])]) -> Result<(), MemError> {
        let len = parts.iter().map(|p| p.1.len()).sum();
        let addr = parts.first().map_or(0, |p| p.0);
        self.0.write_parts(parts).map_err(|e| Self::error(addr, len, e))
    }

    fn read_parts(&self, parts: &mut [(u64, &mut [u8])]) -> Result<(), MemError> {
        let len = parts.iter().map(|p| p.1.len()).sum();
        let addr = parts.first().map_or(0, |p| p.0);
        self.0.read_parts(parts).map_err(|e| Self::error(addr, len, e))
    }
    fn copy_direct(&self, source: (u64, u64), runs: &[CopyRun]) -> Option<Result<(), MemError>> {
        let len = runs.iter().map(|r| r.len).sum();
        let addr = runs.first().map_or(0, |r| r.dst);
        Some(self.0.copy_direct(source, runs)?.map_err(|e| Self::error(addr, len, e)))
    }
    fn read_fd_cached(&self, fd: std::os::fd::BorrowedFd<'_>, addr: u64, len: usize, offset: u64) -> ReadInto {
        self.0.read_fd_cached(fd, addr, len, offset)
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

    nt_types::abi_struct! {
        #[layout(size = 18, no_padding, plain)]
        /// `WAVEFORMATEX`'s shape (pack 1): `cbSize` at 16.
        #[repr(C, packed)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        struct Packed {
            format_tag: u16 = 0,
            channels: u16 = 2,
            samples_per_sec: u32 = 4,
            avg_bytes_per_sec: u32 = 8,
            block_align: u16 = 12,
            bits_per_sample: u16 = 14,
            cb_size: u16 = 16,
        }
    }

    const PCM: Packed = Packed {
        format_tag: 1,
        channels: 2,
        samples_per_sec: 44_100,
        avg_bytes_per_sec: 176_400,
        block_align: 4,
        bits_per_sample: 16,
        cb_size: 0,
    };

    #[test]
    fn pods_round_trip_and_fault_whole() {
        use nt_types::abi::IoStatusBlock;
        let m = VecMemory::new();
        m.map(0x1000, 0x20);
        let p = GuestPtr::<IoStatusBlock>::new(0x1001);
        let v = IoStatusBlock { status: 0x103, information: 0x1122_3344_5566_7788 };
        m.write_pod(p, &v).unwrap();
        assert_eq!(m.read_pod(p).unwrap(), v);
        assert_eq!(m.read_vec(0x1001, 16).unwrap(), to_bytes(&v));
        assert_eq!(m.read_pod(field!(p, IoStatusBlock.information)).unwrap(), 0x1122_3344_5566_7788);
        // The second element ends at 0x1021, one byte past the mapping:
        // an error, and nothing of it is read or written.
        let last = p.add(1);
        assert_eq!(last.addr(), 0x1011);
        assert!(matches!(m.read_pod(last), Err(MemError::Fault { addr: 0x1011, len: 16 })));
        assert!(m.write_pod(last, &v).is_err());
        assert_eq!(m.read_vec(0x1011, 15).unwrap(), vec![0; 15]);
    }

    #[test]
    fn packed_fields_project_to_their_sdk_offsets() {
        let m = VecMemory::new();
        m.map(0x2000, 0x40);
        let p = GuestPtr::<Packed>::new(0x2010);
        m.write_pod(p, &PCM).unwrap();
        let cb = field!(p, Packed.cb_size);
        assert_eq!(cb.addr(), 0x2020);
        m.write_pod(cb, &0x16).unwrap();
        assert_eq!(field!(p, Packed.samples_per_sec).addr(), 0x2014);
        assert_eq!(m.read_pod(field!(p, Packed.samples_per_sec)).unwrap(), 44_100);
        assert_eq!(m.read_pod(p).unwrap(), Packed { cb_size: 0x16, ..PCM });
        assert_eq!(m.read_u16(0x2020).unwrap(), 0x16);
        assert_eq!(p.add(1).addr(), 0x2022, "18-byte stride");
        assert_eq!(p.cast::<u8>().addr(), 0x2010);
    }

    #[test]
    fn regions_do_not_merge() {
        let m = VecMemory::new();
        m.map(0x1000, 0x10).map(0x1010, 0x10);
        // Adjacent regions are separate mappings; a read spanning both faults.
        // This is stricter than real memory, which keeps tests conservative.
        assert!(m.read_vec(0x1008, 0x10).is_err());
    }
}
