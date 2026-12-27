//! Our ole32.dll (M9 Task 21, D318, D321): forwarders to combase for the
//! COM runtime (`exports.def`, as Windows 10's, native run r2), and
//! ole32's own functions: `CoInitialize`, `OleInitialize`/`OleUninitialize`,
//! `OleRun`, `ReleaseStgMedium`, `RegisterDragDrop`/`RevokeDragDrop`.
//! `DoDragDrop` is Task 26's (D373, D399, `dragdrop.rs`).

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

guest_common::explicit_allocators_only!();

mod advise;
mod base;
mod bind;
mod cache;
mod classes;
mod clipboard;
mod create;
mod dragdrop;
mod embed;
mod enums;
mod handle;
mod iconic;
mod imports;
mod keep;
mod link;
mod lockbytes;
mod medium;
mod menu;
mod metafile;
mod moniker;
mod old;
mod parse;
mod propset;
mod ptr;
mod reg;
mod small;
mod source;
mod stamps;
mod storage;
mod variant;

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::ptr::{GuestPtr, addr_of, vtbl};
use com::guid::IID_IRUNNABLEOBJECT;
use com::hr;
use guest_common::field;
use nt_types::abi::{IRunnableObjectVtbl, IUnknownVtbl, StgMedium};

use imports as k;
use nt_types::{Ptr, SPtr};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

const COINIT_APARTMENTTHREADED: u32 = 2;

/// `BOOL IsEqualGUID(REFGUID, REFGUID)`
#[unsafe(no_mangle)]
pub extern "system" fn IsEqualGUID(a: Ptr, b: Ptr) -> u32 {
    let read = |p: Ptr| GuestPtr::<[u8; 16]>::new(nt_types::wide(p)).read();
    u32::from(read(a) == read(b))
}

// ------------------------------------------------------------ initialization

/// The thread's `OleInitialize` count, in a TLS slot.
static OLE_SLOT: AtomicU32 = AtomicU32::new(u32::MAX);

pub(crate) fn ole_count() -> u64 {
    let s = OLE_SLOT.load(Ordering::Relaxed);
    if s == u32::MAX {
        return 0;
    }
    let e = k::GetLastError();
    let v = k::TlsGetValue(s);
    k::SetLastError(e);
    v
}

fn set_ole_count(v: u64) {
    let s = OLE_SLOT.load(Ordering::Relaxed);
    if s != u32::MAX {
        k::TlsSetValue(s, v);
    }
}

extern "system" fn dll_main(_instance: Ptr, reason: u32, _reserved: Ptr) -> u32 {
    let _instance = nt_types::wide(_instance);
    let _reserved = nt_types::wide(_reserved);
    if reason == 1 {
        let s = k::TlsAlloc();
        OLE_SLOT.store(s, Ordering::Relaxed);
        return u32::from(s != u32::MAX && clipboard::attach());
    }
    1
}

guest_common::dll_entry!(dll_main);

/// `HRESULT CoInitialize(LPVOID pvReserved)`: the STA form of
/// `CoInitializeEx`; a non-NULL argument is `E_INVALIDARG` (run r1).
#[unsafe(no_mangle)]
pub extern "system" fn CoInitialize(reserved: Ptr) -> u32 {
    let reserved = nt_types::wide(reserved);
    if reserved != 0 {
        return hr::E_INVALIDARG;
    }
    k::CoInitializeEx(0, COINIT_APARTMENTTHREADED)
}

/// `HRESULT OleInitialize(LPVOID pvReserved)`: the thread's first
/// OleInitialize answers S_OK even when COM was initialized before it
/// (run r3 dd-oleinitialize 0x0 after CoInitializeEx), a later one S_FALSE
/// (Task 21 run r3 ole-initialize-again 0x1).
#[unsafe(no_mangle)]
pub extern "system" fn OleInitialize(reserved: Ptr) -> u32 {
    let reserved = nt_types::wide(reserved);
    if reserved != 0 {
        return hr::E_INVALIDARG;
    }
    let r = k::CoInitializeEx(0, COINIT_APARTMENTTHREADED);
    if r & 0x8000_0000 != 0 {
        return r;
    }
    let n = ole_count();
    set_ole_count(n + 1);
    OLE_PROCESS.fetch_add(1, Ordering::AcqRel);
    if n == 0 { hr::S_OK } else { hr::S_FALSE }
}

/// `void OleUninitialize(void)`
#[unsafe(no_mangle)]
pub extern "system" fn OleUninitialize() {
    let n = ole_count();
    if n == 0 {
        return;
    }
    if n == 1 {
        clipboard::end_thread();
    }
    set_ole_count(n - 1);
    OLE_PROCESS.fetch_sub(1, Ordering::AcqRel);
    k::CoUninitialize();
}

// ------------------------------------------------------------ OleRun, ReleaseStgMedium

pub(crate) fn add_ref(obj: u64) {
    ptr::call1(nt_types::wide(field!(vtbl::<IUnknownVtbl>(obj), IUnknownVtbl.add_ref).read()), obj);
}

pub(crate) fn release(obj: u64) {
    ptr::call1(nt_types::wide(field!(vtbl::<IUnknownVtbl>(obj), IUnknownVtbl.release).read()), obj);
}

/// `HRESULT OleRun(LPUNKNOWN pUnknown)`: `IRunnableObject::Run` when the
/// object has it, else `S_OK`.
#[unsafe(no_mangle)]
pub extern "system" fn OleRun(unk: Ptr) -> u32 {
    let unk = nt_types::wide(unk);
    if unk == 0 {
        return hr::E_INVALIDARG;
    }
    let mut iid = IID_IRUNNABLEOBJECT;
    let mut r = 0u64;
    let qi = field!(vtbl::<IUnknownVtbl>(unk), IUnknownVtbl.query_interface).read();
    let q = ptr::call3(nt_types::wide(qi), unk, addr_of(&mut iid), addr_of(&mut r)) as u32;
    if q & 0x8000_0000 != 0 || r == 0 {
        return hr::S_OK;
    }
    let res =
        ptr::call2(nt_types::wide(field!(vtbl::<IRunnableObjectVtbl>(r), IRunnableObjectVtbl.run).read()), r, 0) as u32;
    release(r);
    res
}

const TYMED_HGLOBAL: u32 = 1;
const TYMED_FILE: u32 = 2;
const TYMED_ISTREAM: u32 = 4;
const TYMED_ISTORAGE: u32 = 8;

/// `void ReleaseStgMedium(LPSTGMEDIUM pmedium)`: by its type, or through
/// `pUnkForRelease`; `tymed` becomes `TYMED_NULL`, the handle field stays
/// (run r5).
#[unsafe(no_mangle)]
pub extern "system" fn ReleaseStgMedium(m: Ptr) {
    let m = nt_types::wide(m);
    if m == 0 {
        return;
    }
    let medium = GuestPtr::<StgMedium>::new(m);
    let ty = field!(medium, StgMedium.tymed).read();
    let h = field!(medium, StgMedium.handle).read();
    let unk = field!(medium, StgMedium.unk_for_release).read();
    if unk != 0 {
        release(nt_types::wide(unk));
    } else if h != 0 {
        match ty {
            TYMED_HGLOBAL => drop(k::GlobalBlock::from_raw(nt_types::wide(h))),
            TYMED_FILE => {
                k::DeleteFileW(GuestPtr::new(nt_types::wide(h)));
                drop(k::CoTaskBlock::from_raw(nt_types::wide(h)));
            }
            TYMED_ISTREAM | TYMED_ISTORAGE => release(nt_types::wide(h)),
            _ => medium::delete_gdi(ty, nt_types::wide(h)),
        }
    }
    field!(medium, StgMedium.tymed).write(0);
}

// ------------------------------------------------------------ drag and drop

/// The window property holding a window's drop target, as on Windows
/// (M9 Task 26, D373; run r3 dd-prop-droptarget).
const fn ascii16<const N: usize>(s: &[u8; N]) -> [u16; N] {
    let mut o = [0u16; N];
    let mut i = 0;
    while i < N {
        o[i] = s[i] as u16;
        i += 1;
    }
    o
}
static DROP_TARGET_PROP: [u16; 23] = ascii16(b"OleDropTargetInterface\0");

pub(crate) fn prop_name() -> u64 {
    DROP_TARGET_PROP.as_ptr() as u64
}

/// How many OleInitialize calls of the process's threads are in effect:
/// RegisterDragDrop needs one somewhere in the process (D378).
static OLE_PROCESS: AtomicU64 = AtomicU64::new(0);

static LOCK: AtomicU64 = AtomicU64::new(0);

struct Guard;
fn lock() -> Guard {
    k::RtlAcquireSRWLockExclusive(LOCK.as_ptr() as u64);
    Guard
}
impl Drop for Guard {
    fn drop(&mut self) {
        k::RtlReleaseSRWLockExclusive(LOCK.as_ptr() as u64);
    }
}

/// A window of user32's (its window procedure is never NULL).
fn is_window(h: u64) -> bool {
    h != 0 && k::GetWindowLongPtrW(h, -4) != 0
}

fn has_apartment() -> bool {
    let (mut t, mut q) = (0u32, 0u32);
    k::CoGetApartmentType(addr_of(&mut t), addr_of(&mut q)) == hr::S_OK
}

/// `HRESULT RegisterDragDrop(HWND hwnd, LPDROPTARGET pDropTarget)`: the
/// target is kept (one reference), asked nothing (run r5), and stored as
/// the window's `OleDropTargetInterface` property (D373). OLE must be
/// initialized in the process: E_OUTOFMEMORY otherwise (D378).
#[unsafe(no_mangle)]
pub extern "system" fn RegisterDragDrop(hwnd: SPtr, target: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let target = nt_types::wide(target);
    if !is_window(hwnd) {
        return hr::DRAGDROP_E_INVALIDHWND;
    }
    if target == 0 {
        return hr::E_INVALIDARG;
    }
    if !has_apartment() {
        return hr::CO_E_NOTINITIALIZED;
    }
    if OLE_PROCESS.load(Ordering::Acquire) == 0 {
        return hr::E_OUTOFMEMORY;
    }
    let _g = lock();
    let e = k::GetLastError();
    let held = k::GetPropW(hwnd, prop_name());
    if held != 0 {
        k::SetLastError(e);
        return hr::DRAGDROP_E_ALREADYREGISTERED;
    }
    add_ref(target);
    if k::SetPropW(hwnd, prop_name(), target) == 0 {
        k::SetLastError(e);
        release(target);
        return hr::E_OUTOFMEMORY;
    }
    k::SetLastError(e);
    hr::S_OK
}

/// `HRESULT RevokeDragDrop(HWND hwnd)`
#[unsafe(no_mangle)]
pub extern "system" fn RevokeDragDrop(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    if !is_window(hwnd) {
        return hr::DRAGDROP_E_INVALIDHWND;
    }
    let obj = {
        let _g = lock();
        let e = k::GetLastError();
        let obj = k::RemovePropW(hwnd, prop_name());
        k::SetLastError(e);
        if obj == 0 {
            return hr::DRAGDROP_E_NOTREGISTERED;
        }
        obj
    };
    release(obj);
    hr::S_OK
}
