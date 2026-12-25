//! `CreateStreamOnHGlobal`'s stream (D321, run r5's stream family).

use core::mem;
use core::sync::atomic::{AtomicU64, Ordering};

use com::guid::{IID_ISEQUENTIALSTREAM, IID_ISTREAM, IID_IUNKNOWN};
use com::hr;
use guest_common::field;
use nt_types::abi::{ISequentialStreamVtbl, IStreamVtbl, StatStg};

use crate::base::{self, read_guid};
use crate::f;
use crate::imports::{self as k, GlobalBlock, HeapBlock};
use crate::ptr::{self, Arg64, GuestFn, GuestPtr, vtbl, write_ptr, write_u32, write_u64};
use nt_types::Ptr;

nt_types::abi_struct! {
    // Before: `store::HGLOBAL` 0, `SIZE` 8, `REFS` 16, `DELETE` 20, `BYTES` 24.
    #[layout(size = 24, no_padding)]
    /// The data a stream and its clones share: a zeroed 24-byte process-heap
    /// block, freed by the last stream's `Release`. Streams on other threads
    /// reach it, so only through `GuestPtr` projections; `refs` changes only
    /// atomically, through its field's address.
    #[repr(C)]
    struct HGlobalStore {
        hglobal: u64 = 0,
        size: u64 = 8,
        refs: u32 = 16,
        /// fDeleteOnRelease: 1 when the last stream frees the HGLOBAL.
        delete: u32 = 20,
    }
}

nt_types::abi_struct! {
    // Before: `st::VT` 0, `REFS` 8, `STORE` 16, `POS` 24, `BYTES` 32.
    #[layout(size = 32, no_padding)]
    /// A stream: a zeroed 32-byte process-heap block whose address the
    /// program holds as its `IStream`, the vtable first. It is reached only
    /// through `GuestPtr` projections; `refs` changes only atomically,
    /// through its field's address.
    #[repr(C)]
    struct HGlobalStream {
        vt: u64 = 0,
        refs: u32 = 8,
        _pad0: u32 = 12,
        /// Its [`HGlobalStore`].
        store: u64 = 16,
        pos: u64 = 24,
    }
}

fn stream(s: u64) -> GuestPtr<HGlobalStream> {
    GuestPtr::new(s)
}

fn store(sto: u64) -> GuestPtr<HGlobalStore> {
    GuestPtr::new(sto)
}

fn pos(s: u64) -> u64 {
    field!(stream(s), HGlobalStream.pos).read()
}

fn set_pos(s: u64, p: u64) {
    field!(stream(s), HGlobalStream.pos).write(p)
}

fn hglobal(sto: u64) -> u64 {
    field!(store(sto), HGlobalStore.hglobal).read()
}

fn set_hglobal(sto: u64, h: u64) {
    field!(store(sto), HGlobalStore.hglobal).write(h)
}

fn store_refs(sto: u64) -> u64 {
    field!(store(sto), HGlobalStore.refs).addr()
}

const GMEM_MOVEABLE: u32 = 2;
const STGTY_STREAM: u32 = 2;

static VT: AtomicU64 = AtomicU64::new(0);

/// A new stream over `store`, the caller's until its last `Release`; 0
/// without memory.
fn new_stream(store: u64, pos: u64) -> u64 {
    HeapBlock::new_zeroed(mem::size_of::<HGlobalStream>() as u64).map_or(0, |b| {
        let s = stream(b.addr());
        field!(s, HGlobalStream.vt).write(VT.load(Ordering::Acquire));
        field!(s, HGlobalStream.refs).write(1);
        field!(s, HGlobalStream.store).write(store);
        field!(s, HGlobalStream.pos).write(pos);
        b.into_raw()
    })
}

fn store_of(s: u64) -> u64 {
    field!(stream(s), HGlobalStream.store).read()
}

fn size_of(s: u64) -> u64 {
    field!(store(store_of(s)), HGlobalStore.size).read()
}

/// Make the HGLOBAL hold at least `n` bytes.
fn reserve(s: u64, n: u64) -> Result<(), u32> {
    let sto = store_of(s);
    let h = hglobal(sto);
    if k::GlobalSize(h) >= n {
        return Ok(());
    }
    let old = k::GlobalSize(h);
    // The HGLOBAL is the program's unless the stream deletes it; either
    // way the stream resizes it.
    let Some((h2, true)) = GlobalBlock::borrowed(h, |b| b.reallocate(GMEM_MOVEABLE, n)) else {
        return Err(hr::E_OUTOFMEMORY);
    };
    // New bytes read as zeros (run r5's garbage case: nothing old comes back).
    let p = k::GlobalLock(h2);
    ptr::fill(p + old, n - old, 0);
    k::GlobalUnlock(h2);
    set_hglobal(sto, h2);
    Ok(())
}

extern "system" fn qi(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    let g = read_guid(iid);
    if g == IID_IUNKNOWN || g == IID_ISEQUENTIALSTREAM || g == IID_ISTREAM {
        addref(nt_types::narrow(this));
        write_ptr(out, this);
        return hr::S_OK;
    }
    write_ptr(out, 0);
    hr::E_NOINTERFACE
}

fn refs(s: u64) -> u64 {
    field!(stream(s), HGlobalStream.refs).addr()
}

extern "system" fn addref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    ptr::fetch_add_u32(refs(this), 1) + 1
}

extern "system" fn release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let n = ptr::fetch_add_u32(refs(this), u32::MAX).wrapping_sub(1);
    if n == 0 {
        let sto = store_of(this);
        drop(HeapBlock::from_raw(this));
        if ptr::fetch_add_u32(store_refs(sto), u32::MAX) == 1 {
            if field!(store(sto), HGlobalStore.delete).read() != 0 {
                drop(GlobalBlock::from_raw(hglobal(sto)));
            }
            drop(HeapBlock::from_raw(sto));
        }
    }
    n
}

extern "system" fn read(this: Ptr, pv: Ptr, cb: u32, got: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let pv = nt_types::wide(pv);
    let got = nt_types::wide(got);
    let pos = pos(this);
    let size = size_of(this);
    let n = if pos >= size { 0 } else { (size - pos).min(u64::from(cb)) };
    if n > 0 {
        let h = hglobal(store_of(this));
        let p = k::GlobalLock(h);
        ptr::copy(pv, p + pos, n);
        k::GlobalUnlock(h);
    }
    set_pos(this, pos + n);
    if got != 0 {
        write_u32(got, n as u32);
    }
    hr::S_OK
}

extern "system" fn write(this: Ptr, pv: Ptr, cb: u32, done: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let pv = nt_types::wide(pv);
    let done = nt_types::wide(done);
    let pos = pos(this);
    let end = pos + u64::from(cb);
    if let Err(e) = reserve(this, end) {
        return e;
    }
    let sto = store_of(this);
    let size = field!(store(sto), HGlobalStore.size);
    if end > size.read() {
        size.write(end);
    }
    if cb > 0 {
        let h = hglobal(sto);
        let p = k::GlobalLock(h);
        ptr::copy(p + pos, pv, u64::from(cb));
        k::GlobalUnlock(h);
    }
    set_pos(this, end);
    if done != 0 {
        write_u32(done, cb);
    }
    hr::S_OK
}

extern "system" fn seek(this: Ptr, mv: u64, origin: u32, newpos: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let newpos = nt_types::wide(newpos);
    let pos = pos(this);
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
    set_pos(this, to as u64);
    if newpos != 0 {
        write_u64(newpos, to as u64);
    }
    hr::S_OK
}

extern "system" fn set_size(this: Ptr, size: u64) -> u32 {
    let this = nt_types::wide(this);
    let sto = store_of(this);
    let h = hglobal(sto);
    // The HGLOBAL follows the size (run r5: GlobalSize 4 after SetSize(4)).
    if size > k::GlobalSize(h) {
        if let Err(e) = reserve(this, size) {
            return e;
        }
    } else if size < k::GlobalSize(h)
        && let Some((h2, true)) = GlobalBlock::borrowed(h, |b| b.reallocate(GMEM_MOVEABLE, size))
    {
        set_hglobal(sto, h2);
    }
    field!(store(sto), HGlobalStore.size).write(size);
    hr::S_OK
}

extern "system" fn copy_to(this: Ptr, dst: Ptr, cb: u64, read_out: Ptr, written_out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let dst = nt_types::wide(dst);
    let read_out = nt_types::wide(read_out);
    let written_out = nt_types::wide(written_out);
    let pos = pos(this);
    let size = size_of(this);
    let n = if pos >= size { 0 } else { (size - pos).min(cb) };
    let mut put = 0u32;
    let mut r = hr::S_OK;
    if n > 0 {
        let h = hglobal(store_of(this));
        let p = k::GlobalLock(h);
        let write = field!(vtbl::<ISequentialStreamVtbl>(dst), ISequentialStreamVtbl.write).read();
        r = ptr::call4(nt_types::wide(write), dst, p + pos, n, ptr::addr_of(&mut put)) as u32;
        k::GlobalUnlock(h);
    }
    set_pos(this, pos + n);
    if read_out != 0 {
        write_u64(read_out, n);
    }
    if written_out != 0 {
        write_u64(written_out, u64::from(put));
    }
    r
}

extern "system" fn commit(_this: Ptr, _flags: u32) -> u32 {
    let _this = nt_types::wide(_this);
    hr::S_OK
}

extern "system" fn revert(_this: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    hr::S_OK
}

extern "system" fn lock_region(_this: Ptr, _off: u64, _cb: u64, _ty: u32) -> u32 {
    let _this = nt_types::wide(_this);
    hr::STG_E_INVALIDFUNCTION
}

/// `STATSTG`: no name, type `STGTY_STREAM`, the size; whatever the flag.
extern "system" fn stat(this: Ptr, out: Ptr, _flag: u32) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    // All 80 bytes, the hole at 12 zero, as before.
    let stat = StatStg { kind: STGTY_STREAM, size: size_of(this), ..Default::default() };
    ptr::GuestPtr::<StatStg>::new(out).write(stat);
    hr::S_OK
}

extern "system" fn clone(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    let sto = store_of(this);
    ptr::fetch_add_u32(store_refs(sto), 1);
    let c = new_stream(sto, pos(this));
    if c == 0 {
        ptr::fetch_add_u32(store_refs(sto), u32::MAX);
        write_ptr(out, 0);
        return hr::E_OUTOFMEMORY;
    }
    write_ptr(out, c);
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

/// Whether the program's interface pointer `s` is one of our streams:
/// its first qword (an abi read of any object's vtable pointer) is our
/// vtable.
fn ours(s: u64) -> bool {
    vtbl::<IStreamVtbl>(s).addr() == VT.load(Ordering::Acquire)
}

/// `IStream::Seek(this, dlibMove, dwOrigin, plibNewPosition)`: the
/// `LARGE_INTEGER` is by value, two stack slots in 32-bit code.
type Seek = extern "system" fn(Ptr, Arg64, u32, Ptr) -> u32;

/// Back to the start (`CoMarshalInterThreadInterfaceInStream`).
pub fn rewind(s: u64) {
    if ours(s) {
        set_pos(s, 0);
    } else {
        let seek = nt_types::wide(field!(vtbl::<IStreamVtbl>(s), IStreamVtbl.seek).read());
        GuestFn::<Seek>::new(seek).call((nt_types::narrow(s), Arg64(0), 0, 0));
    }
}

/// `HRESULT CreateStreamOnHGlobal(HGLOBAL hGlobal, BOOL fDeleteOnRelease, LPSTREAM *ppstm)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateStreamOnHGlobal(h: Ptr, delete: u32, out: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    // An HGLOBAL of the stream's own when the program gives none.
    let own = if h == 0 {
        let Some(n) = GlobalBlock::with_flags(GMEM_MOVEABLE, 0) else {
            write_ptr(out, 0);
            return hr::E_OUTOFMEMORY;
        };
        Some(n)
    } else {
        None
    };
    let size = if h == 0 { 0 } else { k::GlobalSize(h) };
    let Some(block) = HeapBlock::new_zeroed(mem::size_of::<HGlobalStore>() as u64) else {
        write_ptr(out, 0);
        return hr::E_OUTOFMEMORY;
    };
    let sto = block.addr();
    let s = new_stream(sto, 0);
    if s == 0 {
        write_ptr(out, 0);
        return hr::E_OUTOFMEMORY;
    }
    // The store is its streams' from here (the last one's `Release` frees
    // it). An HGLOBAL made here is theirs to free only with
    // fDeleteOnRelease; otherwise it is the program's, as on Windows.
    let _ = block.into_raw();
    let h = own.map_or(h, GlobalBlock::into_raw);
    let st = store(sto);
    field!(st, HGlobalStore.hglobal).write(h);
    field!(st, HGlobalStore.size).write(size);
    field!(st, HGlobalStore.refs).write(1);
    field!(st, HGlobalStore.delete).write(u32::from(delete != 0));
    write_ptr(out, s);
    hr::S_OK
}

/// `HRESULT GetHGlobalFromStream(LPSTREAM pstm, HGLOBAL *phglobal)`: our
/// streams only (run r5: another object is `E_INVALIDARG`).
#[unsafe(no_mangle)]
pub extern "system" fn GetHGlobalFromStream(s: Ptr, out: Ptr) -> u32 {
    let s = nt_types::wide(s);
    let out = nt_types::wide(out);
    if s == 0 || out == 0 || !ours(s) {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, hglobal(store_of(s)));
    hr::S_OK
}
