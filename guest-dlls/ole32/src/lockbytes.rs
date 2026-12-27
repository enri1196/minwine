//! `CreateILockBytesOnHGlobal`: a byte array in a movable global block
//! (D1318, D1482).
//!
//! Several threads may use one array. The program's buffers are read and
//! written with no lock held: one that faults stops nobody else.

use com::hr;
use guest_common::com::ILockBytes;
use guest_common::object::{self, Answer, OK, Shared, create};
use guest_common::{class, implement};
use nt_types::abi::StatStg;

use crate::base::{give, parts, touch};
use crate::handle::HGlobal;
use crate::imports::{self as k, GlobalBlock, ProcessHeap, RwLock};
use crate::ptr::{self, GuestPtr, GuestSlice, start_of, start_of_mut, write_bytes};

const GMEM_MOVEABLE: u32 = 2;
const STGTY_LOCKBYTES: u32 = 3;

/// An HGLOBAL and how many of its bytes are the array's.
struct Memory {
    /// `None` only while it drops.
    block: Option<GlobalBlock>,
    size: u64,
    /// Is the HGLOBAL freed with the array? If not it is the program's.
    delete: bool,
}

impl Memory {
    fn handle(&self) -> HGlobal {
        HGlobal::from_wide(self.block.as_ref().map_or(0, GlobalBlock::addr))
    }

    fn lock(&self) -> Result<Bytes, u32> {
        let hglobal = self.handle();
        let start = k::GlobalLock(hglobal);
        if start.is_null() { Err(hr::STG_E_INVALIDHANDLE) } else { Ok(Bytes { hglobal, start }) }
    }

    /// The bytes from `at` on into `to`; how many there were. The program can
    /// have made the HGLOBAL smaller itself.
    fn read(&self, at: u64, to: &mut [u8]) -> Result<usize, u32> {
        let end = self.size.min(k::GlobalSize(self.handle()));
        let n = end.saturating_sub(at).min(to.len() as u64) as usize;
        if n != 0 {
            let bytes = self.lock()?;
            ptr::copy(start_of_mut(to).addr(), bytes.start.add(at as usize).addr(), n as u64);
        }
        Ok(n)
    }

    /// `from` over the bytes from `at` on, which are the array's after it.
    fn write(&mut self, at: u64, from: &[u8]) -> Result<(), u32> {
        let end = at + from.len() as u64;
        // The call has made it that long, unless another one cut it since.
        if end > self.size {
            self.grow(end)?;
        }
        let bytes = self.lock()?;
        ptr::copy(bytes.start.add(at as usize).addr(), start_of(from).addr(), from.len() as u64);
        Ok(())
    }

    /// Make the array at least `size` bytes long; the new ones are zeros.
    fn grow(&mut self, size: u64) -> Result<(), u32> {
        let room = k::GlobalSize(self.handle());
        if size > room {
            if usize::try_from(size).is_err() {
                return Err(hr::STG_E_MEDIUMFULL);
            }
            if !self.block.as_mut().is_some_and(|b| b.reallocate(GMEM_MOVEABLE, size)) {
                return Err(hr::STG_E_INSUFFICIENTMEMORY);
            }
        }
        let old = self.size.min(room);
        if size > old {
            let bytes = self.lock()?;
            ptr::fill(bytes.start.add(old as usize).addr(), size - old, 0);
        }
        self.size = self.size.max(size);
        Ok(())
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        if !self.delete {
            core::mem::forget(self.block.take());
        }
    }
}

/// The memory of an HGLOBAL, locked until this drops.
struct Bytes {
    hglobal: HGlobal,
    start: GuestPtr<u8>,
}

impl Drop for Bytes {
    fn drop(&mut self) {
        k::GlobalUnlock(self.hglobal);
    }
}

struct LockBytes {
    memory: RwLock<Memory>,
}

class! { LockBytes in ProcessHeap { ILockBytes } }

implement! {
    ILockBytes for LockBytes {
        fn read_at(s: Uncounted, at: u64, data: GuestPtr<u8>, len: u32, read: GuestPtr<u32>) {
            if !read.is_null() {
                read.write(0);
            }
            if data.is_null() {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            let done = parts(len.into(), |done, piece| {
                let n = {
                    let memory = s.memory.read();
                    memory.read(at.saturating_add(done), piece)?
                };
                write_bytes(data.add(done as usize), &piece[..n]);
                Ok(n)
            })?;
            if !read.is_null() {
                read.write(done as u32);
            }
            OK
        }
        fn write_at(s: Uncounted, at: u64, data: GuestPtr<u8>, len: u32, written: GuestPtr<u32>) {
            if !written.is_null() {
                written.write(0);
            }
            if data.is_null() {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            if len != 0 {
                let end = at.checked_add(len.into()).ok_or(hr::STG_E_MEDIUMFULL)?;
                // A bad buffer and too little memory come before any change.
                touch(GuestSlice::new(data, len as usize));
                {
                    let mut memory = s.memory.write();
                    memory.grow(end)?;
                }
                parts(len.into(), |done, piece| {
                    ptr::read_bytes_into(data.add(done as usize), piece);
                    let mut memory = s.memory.write();
                    memory.write(at + done, piece)?;
                    Ok(piece.len())
                })?;
            }
            if !written.is_null() {
                written.write(len);
            }
            OK
        }
        fn flush(s: Uncounted) {
            OK
        }
        fn set_size(s: Uncounted, size: u64) {
            let mut memory = s.memory.write();
            memory.grow(size)?;
            memory.size = size;
            OK
        }
        /// Nobody else has the bytes, and Windows takes the lock too (native
        /// run r2; that it lets go of one is inferred).
        fn lock_region(s: Uncounted, _at: u64, _len: u64, _kind: u32) {
            OK
        }
        fn unlock_region(s: Uncounted, _at: u64, _len: u64, _kind: u32) {
            OK
        }
        fn stat(s: Uncounted, out: GuestPtr<StatStg>, flag: u32) {
            if out.is_null() {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            if flag > 1 {
                return Err(hr::STG_E_INVALIDFLAG);
            }
            let size = {
                let memory = s.memory.read();
                memory.size
            };
            out.write(StatStg { kind: STGTY_LOCKBYTES, size, ..Default::default() });
            OK
        }
    }
}

/// A byte array over `hglobal`, or over an HGLOBAL made here for NULL, which a
/// failure frees again. One of the program's it leaves alone then.
fn on_hglobal(hglobal: HGlobal, delete: bool) -> Result<Shared<LockBytes>, u32> {
    let made = hglobal.is_null();
    let block = if made { GlobalBlock::with_flags(GMEM_MOVEABLE, 0) } else { GlobalBlock::from_raw(hglobal.wide()) };
    let size = if made { 0 } else { k::GlobalSize(hglobal) };
    let memory = Memory { block: Some(block.ok_or(hr::E_OUTOFMEMORY)?), size, delete: made };
    let array = create(LockBytes { memory: RwLock::new(memory) })?;
    // The program has it now, and says who frees the HGLOBAL.
    let mut memory = array.memory.write();
    memory.delete = delete;
    drop(memory);
    Ok(array)
}

/// `HRESULT CreateILockBytesOnHGlobal(HGLOBAL hGlobal, BOOL
/// fDeleteOnRelease, LPLOCKBYTES *pplkbyt)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateILockBytesOnHGlobal(
    hglobal: HGlobal,
    delete: u32,
    out: GuestPtr<GuestPtr<ILockBytes>>,
) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    object::code(give(on_hglobal(hglobal, delete != 0).map(Shared::into_com), out))
}

/// `HRESULT GetHGlobalFromILockBytes(LPLOCKBYTES plkbyt, HGLOBAL *phglobal)`:
/// of the function's own byte arrays only.
#[unsafe(no_mangle)]
pub extern "system" fn GetHGlobalFromILockBytes(bytes: GuestPtr<ILockBytes>, out: GuestPtr<HGlobal>) -> u32 {
    let answer = || -> Answer {
        if out.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        out.write(HGlobal::NULL);
        let array = Shared::<LockBytes>::of_ptr(bytes).ok_or(hr::E_INVALIDARG)?;
        let hglobal = {
            let memory = array.memory.read();
            memory.handle()
        };
        out.write(hglobal);
        OK
    };
    object::code(answer())
}
