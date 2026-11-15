//! `CreateStreamOnHGlobal`'s stream (D321, run r5's stream family).

use core::sync::atomic::{AtomicU64, Ordering};

use com::guid::{IID_ISEQUENTIALSTREAM, IID_ISTREAM, IID_IUNKNOWN};
use com::hr;

use crate::base::{self, read_guid};
use crate::f;
use crate::imports as k;
use crate::ptr::{self, read_u32, read_u64, write_u32, write_u64};

/// The data clones share (heap).
mod store {
    pub const HGLOBAL: u64 = 0;
    pub const SIZE: u64 = 8;
    pub const REFS: u64 = 16;
    pub const DELETE: u64 = 20;
    pub const BYTES: u64 = 24;
}

/// A stream (heap): its vtable, references, store and position.
mod st {
    pub const VT: u64 = 0;
    pub const REFS: u64 = 8;
    pub const STORE: u64 = 16;
    pub const POS: u64 = 24;
    pub const BYTES: u64 = 32;
}

const GMEM_MOVEABLE: u32 = 2;

static VT: AtomicU64 = AtomicU64::new(0);

fn new_stream(store: u64, pos: u64) -> u64 {
    let s = base::alloc(st::BYTES);
    if s != 0 {
        write_u64(s + st::VT, VT.load(Ordering::Acquire));
        write_u32(s + st::REFS, 1);
        write_u64(s + st::STORE, store);
        write_u64(s + st::POS, pos);
    }
    s
}

fn store_of(s: u64) -> u64 {
    read_u64(s + st::STORE)
}

fn size_of(s: u64) -> u64 {
    read_u64(store_of(s) + store::SIZE)
}

/// Make the HGLOBAL hold at least `n` bytes.
fn reserve(s: u64, n: u64) -> Result<(), u32> {
    let sto = store_of(s);
    let h = read_u64(sto + store::HGLOBAL);
    if k::GlobalSize(h) >= n {
        return Ok(());
    }
    let old = k::GlobalSize(h);
    let h2 = k::GlobalReAlloc(h, n, GMEM_MOVEABLE);
    if h2 == 0 {
        return Err(hr::E_OUTOFMEMORY);
    }
    // New bytes read as zeros (run r5's garbage case: nothing old comes back).
    let p = k::GlobalLock(h2);
    ptr::fill(p + old, n - old, 0);
    k::GlobalUnlock(h2);
    write_u64(sto + store::HGLOBAL, h2);
    Ok(())
}

extern "system" fn qi(this: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    let g = read_guid(iid);
    if g == IID_IUNKNOWN || g == IID_ISEQUENTIALSTREAM || g == IID_ISTREAM {
        addref(this);
        write_u64(out, this);
        return hr::S_OK;
    }
    write_u64(out, 0);
    hr::E_NOINTERFACE
}

extern "system" fn addref(this: u64) -> u32 {
    ptr::fetch_add_u32(this + st::REFS, 1) + 1
}

extern "system" fn release(this: u64) -> u32 {
    let n = ptr::fetch_add_u32(this + st::REFS, u32::MAX).wrapping_sub(1);
    if n == 0 {
        let sto = store_of(this);
        base::free(this);
        if ptr::fetch_add_u32(sto + store::REFS, u32::MAX) == 1 {
            if read_u32(sto + store::DELETE) != 0 {
                k::GlobalFree(read_u64(sto + store::HGLOBAL));
            }
            base::free(sto);
        }
    }
    n
}

extern "system" fn read(this: u64, pv: u64, cb: u32, got: u64) -> u32 {
    let pos = read_u64(this + st::POS);
    let size = size_of(this);
    let n = if pos >= size { 0 } else { (size - pos).min(u64::from(cb)) };
    if n > 0 {
        let h = read_u64(store_of(this) + store::HGLOBAL);
        let p = k::GlobalLock(h);
        ptr::copy(pv, p + pos, n);
        k::GlobalUnlock(h);
    }
    write_u64(this + st::POS, pos + n);
    if got != 0 {
        write_u32(got, n as u32);
    }
    hr::S_OK
}

extern "system" fn write(this: u64, pv: u64, cb: u32, done: u64) -> u32 {
    let pos = read_u64(this + st::POS);
    let end = pos + u64::from(cb);
    if let Err(e) = reserve(this, end) {
        return e;
    }
    let sto = store_of(this);
    if end > read_u64(sto + store::SIZE) {
        write_u64(sto + store::SIZE, end);
    }
    if cb > 0 {
        let h = read_u64(sto + store::HGLOBAL);
        let p = k::GlobalLock(h);
        ptr::copy(p + pos, pv, u64::from(cb));
        k::GlobalUnlock(h);
    }
    write_u64(this + st::POS, end);
    if done != 0 {
        write_u32(done, cb);
    }
    hr::S_OK
}

extern "system" fn seek(this: u64, mv: u64, origin: u32, newpos: u64) -> u32 {
    let pos = read_u64(this + st::POS);
    let from = match origin {
        0 => 0,
        1 => pos,
        2 => size_of(this),
        _ => {
            if newpos != 0 {
                write_u64(newpos, pos);
            }
            return hr::STG_E_SEEKERROR;
        }
    };
    let to = from as i64 + mv as i64;
    if to < 0 {
        // Run r5: the position stays and is reported.
        if newpos != 0 {
            write_u64(newpos, pos);
        }
        return hr::STG_E_SEEKERROR;
    }
    write_u64(this + st::POS, to as u64);
    if newpos != 0 {
        write_u64(newpos, to as u64);
    }
    hr::S_OK
}

extern "system" fn set_size(this: u64, size: u64) -> u32 {
    let sto = store_of(this);
    let h = read_u64(sto + store::HGLOBAL);
    // The HGLOBAL follows the size (run r5: GlobalSize 4 after SetSize(4)).
    if size > k::GlobalSize(h) {
        if let Err(e) = reserve(this, size) {
            return e;
        }
    } else if size < k::GlobalSize(h) {
        let h2 = k::GlobalReAlloc(h, size, GMEM_MOVEABLE);
        if h2 != 0 {
            write_u64(sto + store::HGLOBAL, h2);
        }
    }
    write_u64(sto + store::SIZE, size);
    hr::S_OK
}

extern "system" fn copy_to(this: u64, dst: u64, cb: u64, read_out: u64, written_out: u64) -> u32 {
    let pos = read_u64(this + st::POS);
    let size = size_of(this);
    let n = if pos >= size { 0 } else { (size - pos).min(cb) };
    let mut put = 0u32;
    let mut r = hr::S_OK;
    if n > 0 {
        let h = read_u64(store_of(this) + store::HGLOBAL);
        let p = k::GlobalLock(h);
        r = ptr::call4(base::method(dst, 4), dst, p + pos, n, ptr::addr_of(&mut put)) as u32;
        k::GlobalUnlock(h);
    }
    write_u64(this + st::POS, pos + n);
    if read_out != 0 {
        write_u64(read_out, n);
    }
    if written_out != 0 {
        write_u64(written_out, u64::from(put));
    }
    r
}

extern "system" fn commit(_this: u64, _flags: u32) -> u32 {
    hr::S_OK
}

extern "system" fn revert(_this: u64) -> u32 {
    hr::S_OK
}

extern "system" fn lock_region(_this: u64, _off: u64, _cb: u64, _ty: u32) -> u32 {
    hr::STG_E_INVALIDFUNCTION
}

/// `STATSTG`: no name, type `STGTY_STREAM`, the size; whatever the flag.
extern "system" fn stat(this: u64, out: u64, _flag: u32) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    ptr::fill(out, 80, 0);
    write_u32(out + 8, 2);
    write_u64(out + 16, size_of(this));
    hr::S_OK
}

extern "system" fn clone(this: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    let sto = store_of(this);
    ptr::fetch_add_u32(sto + store::REFS, 1);
    let c = new_stream(sto, read_u64(this + st::POS));
    if c == 0 {
        ptr::fetch_add_u32(sto + store::REFS, u32::MAX);
        write_u64(out, 0);
        return hr::E_OUTOFMEMORY;
    }
    write_u64(out, c);
    hr::S_OK
}

pub fn init() -> bool {
    let vt = base::vtable(&[
        f!(qi),
        f!(addref),
        f!(release),
        f!(read),
        f!(write),
        f!(seek),
        f!(set_size),
        f!(copy_to),
        f!(commit),
        f!(revert),
        f!(lock_region),
        f!(lock_region),
        f!(stat),
        f!(clone),
    ]);
    VT.store(vt, Ordering::Release);
    vt != 0
}

/// Back to the start (`CoMarshalInterThreadInterfaceInStream`).
pub fn rewind(s: u64) {
    if read_u64(s) == VT.load(Ordering::Acquire) {
        write_u64(s + st::POS, 0);
    } else {
        ptr::call4(base::method(s, 5), s, 0, 0, 0);
    }
}

/// `HRESULT CreateStreamOnHGlobal(HGLOBAL hGlobal, BOOL fDeleteOnRelease, LPSTREAM *ppstm)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateStreamOnHGlobal(h: u64, delete: u32, out: u64) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    let (h, size) = if h == 0 {
        let n = k::GlobalAlloc(GMEM_MOVEABLE, 0);
        if n == 0 {
            write_u64(out, 0);
            return hr::E_OUTOFMEMORY;
        }
        (n, 0)
    } else {
        (h, k::GlobalSize(h))
    };
    let sto = base::alloc(store::BYTES);
    let s = if sto != 0 { new_stream(sto, 0) } else { 0 };
    if s == 0 {
        base::free(sto);
        write_u64(out, 0);
        return hr::E_OUTOFMEMORY;
    }
    write_u64(sto + store::HGLOBAL, h);
    write_u64(sto + store::SIZE, size);
    write_u32(sto + store::REFS, 1);
    write_u32(sto + store::DELETE, u32::from(delete != 0));
    write_u64(out, s);
    hr::S_OK
}

/// `HRESULT GetHGlobalFromStream(LPSTREAM pstm, HGLOBAL *phglobal)`: our
/// streams only (run r5: another object is `E_INVALIDARG`).
#[unsafe(no_mangle)]
pub extern "system" fn GetHGlobalFromStream(s: u64, out: u64) -> u32 {
    if s == 0 || out == 0 || read_u64(s) != VT.load(Ordering::Acquire) {
        return hr::E_INVALIDARG;
    }
    write_u64(out, read_u64(store_of(s) + store::HGLOBAL));
    hr::S_OK
}
