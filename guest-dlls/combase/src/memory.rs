//! CoTaskMem and IMalloc over the process heap (D318, run r2).

use core::sync::atomic::{AtomicU64, Ordering};

use com::guid::{IID_IMALLOC, IID_IUNKNOWN};
use com::hr;

use crate::base::{self, read_guid};
use crate::f;
use crate::imports::{self as k, HeapBlock};
use crate::ptr::write_u64;

/// `LPVOID CoTaskMemAlloc(SIZE_T cb)`
#[unsafe(no_mangle)]
pub extern "system" fn CoTaskMemAlloc(n: u64) -> u64 {
    k::RtlAllocateHeap(k::GetProcessHeap(), 0, n)
}

guest_common::co_task_mem!(CoTaskMemAlloc, CoTaskMemRealloc, CoTaskMemFree);

/// `void CoTaskMemFree(LPVOID pv)`
#[unsafe(no_mangle)]
pub extern "system" fn CoTaskMemFree(p: u64) {
    if p != 0 {
        k::RtlFreeHeap(k::GetProcessHeap(), 0, p);
    }
}

/// `LPVOID CoTaskMemRealloc(LPVOID pv, SIZE_T cb)`: NULL allocates, 0
/// frees and returns NULL.
#[unsafe(no_mangle)]
pub extern "system" fn CoTaskMemRealloc(p: u64, n: u64) -> u64 {
    if p == 0 {
        return CoTaskMemAlloc(n);
    }
    if n == 0 {
        CoTaskMemFree(p);
        return 0;
    }
    k::RtlReAllocateHeap(k::GetProcessHeap(), 0, p, n)
}

/// The one IMalloc: a heap block holding its vtable.
static MALLOC: AtomicU64 = AtomicU64::new(0);

extern "system" fn m_qi(this: u64, iid: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    let g = read_guid(iid);
    if g == IID_IUNKNOWN || g == IID_IMALLOC {
        write_u64(out, this);
        return hr::S_OK;
    }
    write_u64(out, 0);
    hr::E_NOINTERFACE
}
extern "system" fn m_addref(_this: u64) -> u32 {
    1
}
extern "system" fn m_release(_this: u64) -> u32 {
    1
}
extern "system" fn m_alloc(_this: u64, n: u64) -> u64 {
    CoTaskMemAlloc(n)
}
extern "system" fn m_realloc(_this: u64, p: u64, n: u64) -> u64 {
    CoTaskMemRealloc(p, n)
}
extern "system" fn m_free(_this: u64, p: u64) {
    CoTaskMemFree(p)
}
extern "system" fn m_getsize(_this: u64, p: u64) -> u64 {
    if p == 0 { u64::MAX } else { k::RtlSizeHeap(k::GetProcessHeap(), 0, p) }
}
extern "system" fn m_didalloc(_this: u64, p: u64) -> i32 {
    if p == 0 { -1 } else { i32::from(k::RtlValidateHeap(k::GetProcessHeap(), 0, p) != 0) }
}
extern "system" fn m_minimize(_this: u64) {}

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
    write_u64(o.addr(), vt);
    // The one IMalloc, for the rest of the process.
    MALLOC.store(o.into_raw(), Ordering::Release);
    true
}

/// `HRESULT CoGetMalloc(DWORD dwMemContext, LPMALLOC *ppMalloc)`: context 1
/// only; a NULL out-pointer faults, as on Windows.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetMalloc(context: u32, out: u64) -> u32 {
    if context != 1 {
        write_u64(out, 0);
        return hr::E_INVALIDARG;
    }
    write_u64(out, MALLOC.load(Ordering::Acquire));
    hr::S_OK
}
