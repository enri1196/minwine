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
mod gdi;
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

use com::hr;
use guest_common::com::{Com, Guid, IDropTarget, IRunnableObject, IUnknown};
use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::StgMedium;

use crate::base::taken;
use crate::handle::{HPicture, Handle, Hwnd, Owned};
use crate::imports::{self as k, RwLock};
use crate::medium::On;
use crate::ptr::GuestPtr;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

const COINIT_APARTMENTTHREADED: u32 = 2;

/// `BOOL IsEqualGUID(REFGUID, REFGUID)`
#[unsafe(no_mangle)]
pub extern "system" fn IsEqualGUID(a: GuestPtr<Guid>, b: GuestPtr<Guid>) -> u32 {
    (a.read() == b.read()).into()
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
pub extern "system" fn CoInitialize(reserved: GuestPtr<u8>) -> u32 {
    if !reserved.is_null() {
        return hr::E_INVALIDARG;
    }
    k::CoInitializeEx(GuestPtr::null(), COINIT_APARTMENTTHREADED)
}

/// `HRESULT OleInitialize(LPVOID pvReserved)`: the thread's first
/// OleInitialize answers S_OK even when COM was initialized before it
/// (run r3 dd-oleinitialize 0x0 after CoInitializeEx), a later one S_FALSE
/// (Task 21 run r3 ole-initialize-again 0x1).
#[unsafe(no_mangle)]
pub extern "system" fn OleInitialize(reserved: GuestPtr<u8>) -> u32 {
    if !reserved.is_null() {
        return hr::E_INVALIDARG;
    }
    let r = k::CoInitializeEx(GuestPtr::null(), COINIT_APARTMENTTHREADED);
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

/// `HRESULT OleRun(LPUNKNOWN pUnknown)`: `IRunnableObject::Run` when the
/// object has it, else `S_OK`.
#[unsafe(no_mangle)]
pub extern "system" fn OleRun(object: GuestPtr<IUnknown>) -> u32 {
    if object.is_null() {
        return hr::E_INVALIDARG;
    }
    match object.query::<IRunnableObject>() {
        Ok(object) => object.ptr().run(GuestPtr::null()),
        Err(_) => hr::S_OK,
    }
}

/// `void ReleaseStgMedium(LPSTGMEDIUM pmedium)`: by its type, or through
/// `pUnkForRelease`; `tymed` becomes `TYMED_NULL`, the handle field stays
/// (run r5). `pUnkForRelease` is NULL afterwards too; both are still there
/// while it is released (native run 52162518846).
#[unsafe(no_mangle)]
pub extern "system" fn ReleaseStgMedium(medium: GuestPtr<StgMedium>) {
    if medium.is_null() {
        return;
    }
    let m = medium.read();
    let owner = field!(medium, StgMedium.unk_for_release);
    if let Some(object) = Com::<IUnknown>::from_raw(GuestPtr::new(nt_types::wide(m.unk_for_release))) {
        drop(object);
        owner.write(0);
    } else {
        match On::medium(&m) {
            On::Nothing => {}
            On::Global(h) => drop(Owned::new(h)),
            On::File(name) => {
                k::DeleteFileW(name);
                drop(taken(name));
            }
            On::Stream(stream) => drop(Com::from_raw(stream)),
            On::Storage(storage) => drop(Com::from_raw(storage)),
            On::Object(h) => drop(Owned::new(h)),
            On::Picture(h) => drop(Owned::<HPicture>::new(h)),
            On::Enhanced(h) => drop(Owned::new(h)),
        }
    }
    field!(medium, StgMedium.tymed).write(0);
}

// ------------------------------------------------------------ drag and drop

/// `s` in UTF-16.
const fn ascii16<const N: usize>(s: &[u8; N]) -> [u16; N] {
    let mut o = [0u16; N];
    let mut i = 0;
    while i < N {
        o[i] = s[i] as u16;
        i += 1;
    }
    o
}

/// The window property holding a window's drop target, as on Windows
/// (M9 Task 26, D373; run r3 dd-prop-droptarget).
static DROP_TARGET_PROP: [u16; 23] = ascii16(b"OleDropTargetInterface\0");

/// Those who register or revoke a drop target take turns. The target is the
/// program's, and is not called meanwhile.
static DROP_TARGETS: RwLock<()> = RwLock::new(());

/// The drop target of window `w`, or NULL; the last error stays as it was.
fn registered(w: Hwnd) -> GuestPtr<IDropTarget> {
    let e = k::GetLastError();
    let target = k::GetPropW(w, ptr::start_of(&DROP_TARGET_PROP));
    k::SetLastError(e);
    GuestPtr::new(target.wide())
}

/// How many OleInitialize calls of the process's threads are in effect:
/// RegisterDragDrop needs one somewhere in the process (D378).
static OLE_PROCESS: AtomicU64 = AtomicU64::new(0);

/// A window of user32's (its window procedure is never NULL).
fn is_window(w: Hwnd) -> bool {
    const GWLP_WNDPROC: i32 = -4;
    !w.is_null() && !k::GetWindowLongPtrW(w, GWLP_WNDPROC).is_null()
}

fn has_apartment() -> bool {
    let (mut kind, mut qualifier) = (0, 0);
    k::CoGetApartmentType(GuestPtr::of(&mut kind), GuestPtr::of(&mut qualifier)) == hr::S_OK
}

/// `HRESULT RegisterDragDrop(HWND hwnd, LPDROPTARGET pDropTarget)`: the
/// target is kept (one reference), asked nothing (run r5), and stored as
/// the window's `OleDropTargetInterface` property (D373). OLE must be
/// initialized in the process: E_OUTOFMEMORY otherwise (D378).
#[unsafe(no_mangle)]
pub extern "system" fn RegisterDragDrop(hwnd: Hwnd, target: GuestPtr<IDropTarget>) -> u32 {
    if !is_window(hwnd) {
        return hr::DRAGDROP_E_INVALIDHWND;
    }
    if target.is_null() {
        return hr::E_INVALIDARG;
    }
    if !has_apartment() {
        return hr::CO_E_NOTINITIALIZED;
    }
    if OLE_PROCESS.load(Ordering::Acquire) == 0 {
        return hr::E_OUTOFMEMORY;
    }
    if !registered(hwnd).is_null() {
        return hr::DRAGDROP_E_ALREADYREGISTERED;
    }
    let target = Com::of(target).expect("not NULL, as was seen above");
    let answer = {
        let _turn = DROP_TARGETS.write();
        store_target(hwnd, target.ptr())
    };
    if answer == hr::S_OK {
        // The property has the reference.
        let _property = target.into_raw();
    }
    answer
}

/// Make `target` the window's, which has none yet; the last error stays as it
/// was.
fn store_target(hwnd: Hwnd, target: GuestPtr<IDropTarget>) -> u32 {
    if !registered(hwnd).is_null() {
        // Another thread was first.
        return hr::DRAGDROP_E_ALREADYREGISTERED;
    }
    let e = k::GetLastError();
    let stored = k::SetPropW(hwnd, ptr::start_of(&DROP_TARGET_PROP), Handle::from_wide(target.addr()));
    k::SetLastError(e);
    if stored == 0 { hr::E_OUTOFMEMORY } else { hr::S_OK }
}

/// `HRESULT RevokeDragDrop(HWND hwnd)`: a target only on the window's own thread
/// (native run 52162518846); without one it says so on any (52174655094).
#[unsafe(no_mangle)]
pub extern "system" fn RevokeDragDrop(hwnd: Hwnd) -> u32 {
    if !is_window(hwnd) {
        return hr::DRAGDROP_E_INVALIDHWND;
    }
    if registered(hwnd).is_null() {
        return hr::DRAGDROP_E_NOTREGISTERED;
    }
    if k::GetWindowThreadProcessId(hwnd, GuestPtr::null()) != k::GetCurrentThreadId() {
        return hr::RPC_E_WRONG_THREAD;
    }
    let target = {
        let _turn = DROP_TARGETS.write();
        let e = k::GetLastError();
        let target = k::RemovePropW(hwnd, ptr::start_of(&DROP_TARGET_PROP));
        k::SetLastError(e);
        target
    };
    match Com::<IDropTarget>::from_raw(GuestPtr::new(target.wide())) {
        Some(target) => {
            drop(target);
            hr::S_OK
        }
        None => hr::DRAGDROP_E_NOTREGISTERED,
    }
}
