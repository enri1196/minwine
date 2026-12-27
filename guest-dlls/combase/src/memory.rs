//! CoTaskMem and IMalloc over the process heap (D318, run r2). The blocks are
//! the program's, so the functions deal in addresses; combase's own are
//! [`CoTaskBlock`]s.

use com::hr;
use guest_common::com::{Guid, IMalloc, IMallocVtbl, IUnknown, Identified};

use crate::base::table;
use crate::imports as k;
use crate::ptr::{GuestPtr, VTable};

fn allocate(len: u64) -> u64 {
    k::RtlAllocateHeap(k::GetProcessHeap(), 0, len)
}

fn reallocate(block: u64, len: u64) -> u64 {
    k::RtlReAllocateHeap(k::GetProcessHeap(), 0, block, len)
}

fn free(block: u64) {
    k::RtlFreeHeap(k::GetProcessHeap(), 0, block);
}

guest_common::co_task_mem!(allocate, reallocate, free);

/// `LPVOID CoTaskMemAlloc(SIZE_T cb)`. The address is returned in 64 bits, as
/// minwine's other DLLs import it.
#[unsafe(no_mangle)]
pub extern "system" fn CoTaskMemAlloc(len: usize) -> u64 {
    allocate(len as u64)
}

/// `void CoTaskMemFree(LPVOID pv)`
#[unsafe(no_mangle)]
pub extern "system" fn CoTaskMemFree(block: GuestPtr<u8>) {
    drop(CoTaskBlock::from_raw(block.addr()));
}

/// `LPVOID CoTaskMemRealloc(LPVOID pv, SIZE_T cb)`: NULL allocates, 0
/// frees and returns NULL. As [`CoTaskMemAlloc`].
#[unsafe(no_mangle)]
pub extern "system" fn CoTaskMemRealloc(block: GuestPtr<u8>, len: usize) -> u64 {
    match (block.is_null(), len) {
        (true, _) => CoTaskMemAlloc(len),
        (false, 0) => {
            CoTaskMemFree(block);
            0
        }
        (false, _) => reallocate(block.addr(), len as u64),
    }
}

// ------------------------------------------------------------ IMalloc

table!(VTABLE: IMalloc [malloc::query_interface, malloc::count, malloc::count] {
    IMallocVtbl::alloc(malloc::alloc),
    IMallocVtbl::realloc(malloc::realloc),
    IMallocVtbl::free(malloc::free),
    IMallocVtbl::get_size(malloc::get_size),
    IMallocVtbl::did_alloc(malloc::did_alloc),
    IMallocVtbl::heap_minimize(malloc::heap_minimize),
});

/// The one `IMalloc`, which is there as long as combase: its only word is its
/// vtable's address.
static MALLOC: VTable<1> = VTable([(&raw const VTABLE).cast()]);

mod malloc {
    use super::*;

    pub extern "system" fn query_interface(
        this: GuestPtr<IUnknown>,
        iid: GuestPtr<Guid>,
        out: GuestPtr<GuestPtr<IUnknown>>,
    ) -> u32 {
        if out.is_null() {
            return hr::E_POINTER;
        }
        let known = [IUnknown::IID, IMalloc::IID].contains(&iid.read());
        out.write(if known { this } else { GuestPtr::null() });
        if known { hr::S_OK } else { hr::E_NOINTERFACE }
    }

    /// `AddRef` and `Release`: it is not counted.
    pub extern "system" fn count(_this: GuestPtr<IUnknown>) -> u32 {
        1
    }

    pub extern "system" fn alloc(_this: GuestPtr<IMalloc>, len: usize) -> GuestPtr<u8> {
        GuestPtr::new(CoTaskMemAlloc(len))
    }

    pub extern "system" fn realloc(_this: GuestPtr<IMalloc>, block: GuestPtr<u8>, len: usize) -> GuestPtr<u8> {
        GuestPtr::new(CoTaskMemRealloc(block, len))
    }

    pub extern "system" fn free(_this: GuestPtr<IMalloc>, block: GuestPtr<u8>) {
        CoTaskMemFree(block);
    }

    pub extern "system" fn get_size(_this: GuestPtr<IMalloc>, block: GuestPtr<u8>) -> usize {
        if block.is_null() { usize::MAX } else { k::RtlSizeHeap(k::GetProcessHeap(), 0, block.addr()) as usize }
    }

    pub extern "system" fn did_alloc(_this: GuestPtr<IMalloc>, block: GuestPtr<u8>) -> i32 {
        if block.is_null() {
            return -1;
        }
        i32::from(k::RtlValidateHeap(k::GetProcessHeap(), 0, block.addr()) != 0)
    }

    pub extern "system" fn heap_minimize(_this: GuestPtr<IMalloc>) {}
}

/// `HRESULT CoGetMalloc(DWORD dwMemContext, LPMALLOC *ppMalloc)`: context 1
/// only; a NULL out-pointer faults, as on Windows.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetMalloc(context: u32, out: GuestPtr<GuestPtr<IMalloc>>) -> u32 {
    if context != 1 {
        out.write(GuestPtr::null());
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::new(nt_types::wide(MALLOC.addr())));
    hr::S_OK
}
