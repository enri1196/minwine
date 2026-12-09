//! Memory the engine reads and writes: the guest's, and its own scratch
//! buffers that it hands to the host driver.
//!
//! The guest's memory is the runtime's (`guest-mem`), behind [`Memory`].
//! Scratch buffers are real host memory ([`HostScratch`]) whose addresses
//! the driver gets; tests put both in one fake address space.

/// A guest address could not be read or written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault;

/// Byte access to an address space.
pub trait Memory {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), Fault>;
    fn write(&self, addr: u64, data: &[u8]) -> Result<(), Fault>;

    fn read_u32(&self, addr: u64) -> Result<u32, Fault> {
        let mut b = [0; 4];
        self.read(addr, &mut b)?;
        Ok(u32::from_le_bytes(b))
    }

    fn read_u64(&self, addr: u64) -> Result<u64, Fault> {
        let mut b = [0; 8];
        self.read(addr, &mut b)?;
        Ok(u64::from_le_bytes(b))
    }

    fn write_u32(&self, addr: u64, v: u32) -> Result<(), Fault> {
        self.write(addr, &v.to_le_bytes())
    }

    fn write_u64(&self, addr: u64, v: u64) -> Result<(), Fault> {
        self.write(addr, &v.to_le_bytes())
    }

    /// A NUL-terminated string of at most `max` bytes before the NUL.
    fn read_cstr(&self, addr: u64, max: usize) -> Result<Vec<u8>, Fault> {
        if addr == 0 {
            return Err(Fault);
        }
        let mut out = Vec::new();
        for i in 0..=max as u64 {
            let mut b = [0u8];
            self.read(addr + i, &mut b)?;
            if b[0] == 0 {
                return Ok(out);
            }
            out.push(b[0]);
        }
        Err(Fault)
    }
}

/// Buffers the engine allocates for one call and passes to the driver.
pub trait Scratch: Memory {
    /// A zeroed, 8-byte aligned buffer of `len` bytes; its address.
    fn alloc(&mut self, len: usize) -> u64;

    /// A buffer holding `data`; its address.
    fn put(&mut self, data: &[u8]) -> u64 {
        let addr = self.alloc(data.len().max(1));
        // A buffer just allocated is always writable.
        let _ = self.write(addr, data);
        addr
    }
}

/// Scratch buffers in host memory, freed with the value.
#[derive(Debug, Default)]
pub struct HostScratch {
    buffers: Vec<Box<[u64]>>,
}

impl HostScratch {
    pub fn new() -> HostScratch {
        HostScratch::default()
    }

    fn find(&self, addr: u64, len: usize) -> Option<(usize, usize)> {
        self.buffers.iter().enumerate().find_map(|(i, b)| {
            let base = b.as_ptr() as u64;
            let end = base + 8 * b.len() as u64;
            (addr >= base && addr.checked_add(len as u64)? <= end).then(|| (i, (addr - base) as usize))
        })
    }
}

impl Memory for HostScratch {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), Fault> {
        let (i, off) = self.find(addr, buf.len()).ok_or(Fault)?;
        for (k, out) in buf.iter_mut().enumerate() {
            let at = off + k;
            *out = self.buffers[i][at / 8].to_le_bytes()[at % 8];
        }
        Ok(())
    }

    fn write(&self, addr: u64, data: &[u8]) -> Result<(), Fault> {
        // Writes go through `put`, which owns the buffer mutably; a shared
        // write is only refused here.
        let _ = (addr, data);
        Err(Fault)
    }
}

impl Scratch for HostScratch {
    fn alloc(&mut self, len: usize) -> u64 {
        let words = len.div_ceil(8).max(1);
        let mut b: Box<[u64]> = vec![0u64; words].into_boxed_slice();
        // The driver writes through it: a mutable pointer, as `put`'s.
        let addr = b.as_mut_ptr() as u64;
        self.buffers.push(b);
        addr
    }

    fn put(&mut self, data: &[u8]) -> u64 {
        let words = data.len().div_ceil(8).max(1);
        let mut b: Box<[u64]> = vec![0u64; words].into_boxed_slice();
        for (k, chunk) in data.chunks(8).enumerate() {
            let mut w = [0u8; 8];
            w[..chunk.len()].copy_from_slice(chunk);
            b[k] = u64::from_le_bytes(w);
        }
        let addr = b.as_mut_ptr() as u64;
        self.buffers.push(b);
        addr
    }
}

#[cfg(test)]
pub(crate) mod fake {
    //! One fake address space for the guest and the scratch buffers.

    use super::{Fault, Memory, Scratch};
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    #[derive(Debug, Default)]
    pub struct FakeMemory {
        /// Mapped regions: base -> bytes.
        regions: RefCell<BTreeMap<u64, Vec<u8>>>,
        next: RefCell<u64>,
    }

    impl FakeMemory {
        pub fn new() -> FakeMemory {
            FakeMemory { regions: RefCell::new(BTreeMap::new()), next: RefCell::new(0x7000_0000) }
        }

        /// Maps `data` at a fresh address.
        pub fn map(&self, data: &[u8]) -> u64 {
            let mut next = self.next.borrow_mut();
            let addr = *next;
            *next += (data.len() as u64).div_ceil(0x100).max(1) * 0x100 + 0x100;
            self.regions.borrow_mut().insert(addr, data.to_vec());
            addr
        }

        pub fn zeroed(&self, len: usize) -> u64 {
            self.map(&vec![0; len])
        }

        pub fn cstr(&self, s: &str) -> u64 {
            let mut v = s.as_bytes().to_vec();
            v.push(0);
            self.map(&v)
        }

        fn with<R>(&self, addr: u64, len: usize, f: impl FnOnce(&mut [u8]) -> R) -> Result<R, Fault> {
            let mut regions = self.regions.borrow_mut();
            let (&base, bytes) = regions.range_mut(..=addr).next_back().ok_or(Fault)?;
            let off = (addr - base) as usize;
            let end = off.checked_add(len).ok_or(Fault)?;
            if end > bytes.len() {
                return Err(Fault);
            }
            Ok(f(&mut bytes[off..end]))
        }
    }

    impl Memory for FakeMemory {
        fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), Fault> {
            self.with(addr, buf.len(), |b| buf.copy_from_slice(b))
        }

        fn write(&self, addr: u64, data: &[u8]) -> Result<(), Fault> {
            self.with(addr, data.len(), |b| b.copy_from_slice(data))
        }
    }

    /// Scratch in the same fake space.
    impl Scratch for &FakeMemory {
        fn alloc(&mut self, len: usize) -> u64 {
            self.zeroed(len)
        }
    }

    impl Memory for &FakeMemory {
        fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), Fault> {
            (**self).read(addr, buf)
        }

        fn write(&self, addr: u64, data: &[u8]) -> Result<(), Fault> {
            (**self).write(addr, data)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_scratch_round_trip() {
        let mut s = HostScratch::new();
        let a = s.put(b"hello, scratch!");
        let mut b = [0u8; 15];
        s.read(a, &mut b).unwrap();
        assert_eq!(&b, b"hello, scratch!");
        assert_eq!(s.read(a + 10, &mut [0; 8]), Err(Fault), "past the end");
        let z = s.alloc(12);
        assert_eq!(z % 8, 0);
        assert_eq!(s.read_u64(z), Ok(0));
        assert_eq!(s.read_cstr(a, 64).unwrap(), b"hello, scratch!", "the padding ends it");
        let full = s.put(b"0123456789abcdef");
        assert_eq!(s.read_cstr(full, 64), Err(Fault), "no NUL inside the buffer");
    }

    #[test]
    fn fake_memory() {
        let m = fake::FakeMemory::new();
        let a = m.cstr("VK_KHR_surface");
        assert_eq!(m.read_cstr(a, 256).unwrap(), b"VK_KHR_surface");
        assert_eq!(m.read_cstr(a, 4), Err(Fault));
        let z = m.zeroed(8);
        m.write_u64(z, 7).unwrap();
        assert_eq!(m.read_u64(z), Ok(7));
        let short = m.zeroed(2);
        assert_eq!(m.read_u32(short), Err(Fault), "past the region's end");
    }
}
