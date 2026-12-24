//! CoTaskMem and IMalloc over the process heap (D318, run r2).

use core::sync::atomic::{AtomicU64, Ordering};

use com::guid::{IID_IMALLOC, IID_IUNKNOWN};
use com::hr;

use crate::base::{self, read_guid};
use crate::f;
use crate::imports::{self as k, HeapBlock};
use crate::ptr::write_ptr;
use nt_types::Ptr;

/// `LPVOID CoTaskMemAlloc(SIZE_T cb)`
#[unsafe(no_mangle)]
pub extern "system" fn CoTaskMemAlloc(n: Ptr) -> u64 {
    let n = nt_types::wide(n);
    k::RtlAllocateHeap(k::GetProcessHeap(), 0, n)
}

guest_common::co_task_mem!(CoTaskMemAlloc, CoTaskMemRealloc, CoTaskMemFree);

/// `void CoTaskMemFree(LPVOID pv)`
#[unsafe(no_mangle)]
pub extern "system" fn CoTaskMemFree(p: Ptr) {
    let p = nt_types::wide(p);
    if p != 0 {
        k::RtlFreeHeap(k::GetProcessHeap(), 0, p);
    }
}

/// `LPVOID CoTaskMemRealloc(LPVOID pv, SIZE_T cb)`: NULL allocates, 0
/// frees and returns NULL.
#[unsafe(no_mangle)]
pub extern "system" fn CoTaskMemRealloc(p: Ptr, n: Ptr) -> u64 {
    let p = nt_types::wide(p);
    let n = nt_types::wide(n);
    if p == 0 {
        return CoTaskMemAlloc(nt_types::narrow(n));
    }
    if n == 0 {
        CoTaskMemFree(nt_types::narrow(p));
        return 0;
    }
    k::RtlReAllocateHeap(k::GetProcessHeap(), 0, p, n)
}

/// The one IMalloc: a heap block holding its vtable.
static MALLOC: AtomicU64 = AtomicU64::new(0);

extern "system" fn m_qi(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    let g = read_guid(iid);
    if g == IID_IUNKNOWN || g == IID_IMALLOC {
        write_ptr(out, this);
        return hr::S_OK;
    }
    write_ptr(out, 0);
    hr::E_NOINTERFACE
}
extern "system" fn m_addref(_this: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    1
}
extern "system" fn m_release(_this: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    1
}
extern "system" fn m_alloc(_this: Ptr, n: Ptr) -> u64 {
    let _this = nt_types::wide(_this);
    let n = nt_types::wide(n);
    CoTaskMemAlloc(nt_types::narrow(n))
}
extern "system" fn m_realloc(_this: Ptr, p: Ptr, n: Ptr) -> u64 {
    let _this = nt_types::wide(_this);
    let p = nt_types::wide(p);
    let n = nt_types::wide(n);
    CoTaskMemRealloc(nt_types::narrow(p), nt_types::narrow(n))
}
extern "system" fn m_free(_this: Ptr, p: Ptr) {
    let _this = nt_types::wide(_this);
    let p = nt_types::wide(p);
    CoTaskMemFree(nt_types::narrow(p))
}
extern "system" fn m_getsize(_this: Ptr, p: Ptr) -> u64 {
    let _this = nt_types::wide(_this);
    let p = nt_types::wide(p);
    if p == 0 { u64::MAX } else { k::RtlSizeHeap(k::GetProcessHeap(), 0, p) }
}
extern "system" fn m_didalloc(_this: Ptr, p: Ptr) -> i32 {
    let _this = nt_types::wide(_this);
    let p = nt_types::wide(p);
    if p == 0 { -1 } else { i32::from(k::RtlValidateHeap(k::GetProcessHeap(), 0, p) != 0) }
}
extern "system" fn m_minimize(_this: Ptr) {
    let _this = nt_types::wide(_this);
}

pub fn init() -> bool {
    let vt = base::vtable(&[
        f!(m_qi),
        f!(m_addref),
        f!(m_release),
        f!(m_alloc),
        f!(m_realloc),
        f!(m_free),
        f!(m_getsize),
        f!(m_didalloc),
        f!(m_minimize),
    ]);
    let Some(o) = HeapBlock::new_zeroed(8).filter(|_| vt != 0) else {
        return false;
    };
    write_ptr(o.addr(), vt);
    // The one IMalloc, for the rest of the process.
    MALLOC.store(o.into_raw(), Ordering::Release);
    true
}

/// `HRESULT CoGetMalloc(DWORD dwMemContext, LPMALLOC *ppMalloc)`: context 1
/// only; a NULL out-pointer faults, as on Windows.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetMalloc(context: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if context != 1 {
        write_ptr(out, 0);
        return hr::E_INVALIDARG;
    }
    write_ptr(out, MALLOC.load(Ordering::Acquire));
    hr::S_OK
}
