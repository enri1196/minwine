//! `CreateILockBytesOnHGlobal`: a byte array in a movable global block
//! (D1318).

use com::guid::IID_ILOCKBYTES;
use com::hr;
use guest_common::interface;
use guest_common::object::{self, Class, OK, create};
use nt_types::Ptr;
use nt_types::abi::{ILockBytesVtbl, StatStg};

use crate::base::is_ours;
use crate::imports::{self as k, GlobalBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, Monitor};

const GMEM_MOVEABLE: u32 = 2;
const STGTY_LOCKBYTES: u32 = 3;

#[derive(Debug)]
struct Global {
    h: u64,
    size: u64,
    /// The last release frees the block.
    delete: bool,
}

impl Drop for Global {
    fn drop(&mut self) {
        if self.delete {
            drop(GlobalBlock::from_raw(self.h));
        }
    }
}

impl Global {
    /// Run `f` with the address of the block's bytes.
    fn locked<R>(&self, f: impl FnOnce(u64) -> R) -> Result<R, u32> {
        let p = k::GlobalLock(self.h);
        if p == 0 {
            return Err(hr::STG_E_INVALIDHANDLE);
        }
        let r = f(p);
        k::GlobalUnlock(self.h);
        Ok(r)
    }

    fn resize(&mut self, size: u64) -> Result<(), u32> {
        let old = k::GlobalSize(self.h);
        if size > old {
            if usize::try_from(size).is_err() {
                return Err(hr::STG_E_MEDIUMFULL);
            }
            match GlobalBlock::borrowed(self.h, |b| b.reallocate(GMEM_MOVEABLE, size)) {
                Some((h, true)) => self.h = h,
                _ => return Err(hr::STG_E_INSUFFICIENTMEMORY),
            }
        }
        if size > self.size {
            let (from, n) = (self.size, size - self.size);
            self.locked(|p| ptr::fill(p + from, n, 0))?;
        }
        self.size = size;
        Ok(())
    }
}

#[derive(Debug)]
struct LockBytes(Monitor<Global>);

impl Class for LockBytes {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [Vt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_ILOCKBYTES).then_some(0)
    }
}

impl LockBytes {
    fn with<R>(&self, f: impl FnOnce(&mut Global) -> Result<R, u32>) -> Result<R, u32> {
        self.0.with(f).unwrap_or(Err(hr::STG_E_ACCESSDENIED))
    }
}

interface! {
    Vt: ILockBytesVtbl for LockBytes[0] {
        fn read_at(s, at: u64, buf: P, n: u32, got: P) {
            if got != 0 {
                ptr::write_u32(got, 0);
            }
            if buf == 0 {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            let read = s.with(|g| {
                let n = g.size.saturating_sub(at).min(u64::from(n));
                if n != 0 {
                    g.locked(|p| ptr::copy(buf, p + at, n))?;
                }
                Ok(n as u32)
            })?;
            if got != 0 {
                ptr::write_u32(got, read);
            }
            OK
        }
        fn write_at(s, at: u64, buf: P, n: u32, put: P) {
            if put != 0 {
                ptr::write_u32(put, 0);
            }
            if buf == 0 {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            if n != 0 {
                s.with(|g| {
                    let end = at.checked_add(u64::from(n)).ok_or(hr::STG_E_MEDIUMFULL)?;
                    if end > g.size {
                        g.resize(end)?;
                    }
                    g.locked(|p| ptr::copy(p + at, buf, u64::from(n)))
                })?;
            }
            if put != 0 {
                ptr::write_u32(put, n);
            }
            OK
        }
        fn flush(s) {
            OK
        }
        fn set_size(s, size: u64) {
            s.with(|g| g.resize(size))?;
            OK
        }
        // Nobody else has the bytes, and Windows takes the lock too (native
        // run r2; that it lets go of one is inferred).
        fn lock_region(s, _at: u64, _n: u64, _kind: u32) {
            OK
        }
        fn unlock_region(s, _at: u64, _n: u64, _kind: u32) {
            OK
        }
        fn stat(s, out: P, flag: u32) {
            if out == 0 {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            if flag > 1 {
                return Err(hr::STG_E_INVALIDFLAG);
            }
            let size = s.with(|g| Ok(g.size))?;
            let st = StatStg { kind: STGTY_LOCKBYTES, size, ..Default::default() };
            GuestPtr::<StatStg>::new(out).write(st);
            OK
        }
    }
}

/// `HRESULT CreateILockBytesOnHGlobal(HGLOBAL hGlobal, BOOL
/// fDeleteOnRelease, LPLOCKBYTES *pplkbyt)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateILockBytesOnHGlobal(h: Ptr, delete: u32, out: Ptr) -> u32 {
    let (h, out) = (nt_types::wide(h), nt_types::wide(out));
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    ptr::write_ptr(out, 0);
    let made = || {
        let g = if h == 0 {
            let b = GlobalBlock::with_flags(GMEM_MOVEABLE, 0).ok_or(hr::E_OUTOFMEMORY)?;
            Global { h: b.into_raw(), size: 0, delete: delete != 0 }
        } else {
            Global { h, size: k::GlobalSize(h), delete: delete != 0 }
        };
        Ok(create(LockBytes(Monitor::new(g)))?.into_interface(0))
    };
    object::code(crate::base::give(made(), out))
}

/// `HRESULT GetHGlobalFromILockBytes(LPLOCKBYTES plkbyt, HGLOBAL *phglobal)`:
/// of the function's own byte arrays only.
#[unsafe(no_mangle)]
pub extern "system" fn GetHGlobalFromILockBytes(this: Ptr, out: Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out != 0 {
        ptr::write_ptr(out, 0);
    }
    if this == 0 || out == 0 || !is_ours(this, Vt::vtable()) {
        return hr::E_INVALIDARG;
    }
    match object::at::<LockBytes, 0>(nt_types::narrow(this)).with(|g| Ok(g.h)) {
        Ok(h) => {
            ptr::write_ptr(out, h);
            hr::S_OK
        }
        Err(e) => e,
    }
}
