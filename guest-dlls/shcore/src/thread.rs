//! Threads with a start-up callback, and references that keep a thread alive
//! (M11, D1324): Learn's "CTF Flags" and "Managing Thread References".

use core::sync::atomic::{AtomicU32, Ordering};

use com::guid::IID_IUNKNOWN;
use com::hr;
use guest_common::field;
use guest_common::ptr::{self, GuestFn, GuestPtr, addr_of};
use nt_types::abi::Msg;
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

use crate::imports::{self as k, LocalBlock};
use crate::late;
use crate::stream::{hold, let_go};

const INSIST: u32 = 0x1;
const THREAD_REF: u32 = 0x2;
const COINIT_STA: u32 = 0x8;
const REF_COUNTED: u32 = 0x20;
const WAIT_ALLOWCOM: u32 = 0x40;
const WAIT_NO_REENTRANCY: u32 = 0x200;
const KEYBOARD_LOCALE: u32 = 0x400;
const OLEINITIALIZE: u32 = 0x800;
const COINIT_MTA: u32 = 0x1000;
const NOADDREFLIB: u32 = 0x2000;

const INFINITE: u32 = u32::MAX;
const PM_REMOVE: u32 = 1;
const QS_SENDMESSAGE: u32 = 0x40;
const QS_ALLINPUT: u32 = 0x4FF;

type Procedure = extern "system" fn(Ptr) -> u32;

fn call(f: u64, data: u64) -> u32 {
    GuestFn::<Procedure>::new(f).call((narrow(data),))
}

// ------------------------------------------------------ the thread's reference

/// The TLS index plus one; 0 before the first use.
static SLOT: AtomicU32 = AtomicU32::new(0);

fn slot() -> Option<u32> {
    let known = SLOT.load(Ordering::Acquire);
    if known != 0 {
        return Some(known - 1);
    }
    let new = k::TlsAlloc();
    if new == u32::MAX {
        return None;
    }
    match SLOT.compare_exchange(0, new + 1, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => Some(new),
        Err(other) => {
            k::TlsFree(new);
            Some(other - 1)
        }
    }
}

/// The object that [`SHCreateThreadRef`] makes: zeroed local memory.
#[repr(C)]
struct ThreadRef {
    /// The vtable, pointer-sized.
    vt: u64,
    /// Where the count is: the caller's, or `own`.
    count: u64,
    own: u32,
    /// The thread that is kept.
    thread: u32,
    /// Set when the count is 0; 0 for none.
    event: u64,
}

#[repr(C)]
struct Methods {
    query_interface: extern "system" fn(Ptr, Ptr, Ptr) -> u32,
    add_ref: extern "system" fn(Ptr) -> u32,
    release: extern "system" fn(Ptr) -> u32,
}

static VTBL: Methods = Methods { query_interface, add_ref, release };

fn object(this: Ptr) -> GuestPtr<ThreadRef> {
    GuestPtr::new(wide(this))
}

extern "system" fn query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    let known = GuestPtr::<[u8; 16]>::new(wide(iid)).read() == IID_IUNKNOWN;
    ptr::write_ptr(wide(out), if known { wide(this) } else { 0 });
    if !known {
        return hr::E_NOINTERFACE;
    }
    add_ref(this);
    hr::S_OK
}

extern "system" fn add_ref(this: Ptr) -> u32 {
    ptr::fetch_add_u32(field!(object(this), ThreadRef.count).read(), 1) + 1
}

/// The last one wakes the thread, so that a message loop that runs while the
/// count is above 0 sees it (inferred). The count may be gone with the thread
/// after it is 0, so it is not touched again.
extern "system" fn release(this: Ptr) -> u32 {
    const WM_NULL: u32 = 0;
    let o = object(this);
    let (thread, event) = (field!(o, ThreadRef.thread).read(), field!(o, ThreadRef.event).read());
    let n = ptr::fetch_add_u32(field!(o, ThreadRef.count).read(), u32::MAX).wrapping_sub(1);
    if n == 0 {
        drop(LocalBlock::from_raw(wide(this)));
        if event != 0 {
            k::SetEvent(event);
        } else if windows() {
            late::PostThreadMessageW(thread, WM_NULL, 0, 0);
        }
    }
    n
}

/// Whether the process has user32, without which no thread has a queue.
fn windows() -> bool {
    k::GetModuleHandleW(shell::utf16z!("user32.dll")) != 0
}

/// A reference to the calling thread, counted at `count` or in itself.
fn new_ref(count: u64, event: u64) -> Option<u64> {
    let b = LocalBlock::new_zeroed(size_of::<ThreadRef>() as u64)?;
    let o = GuestPtr::<ThreadRef>::new(b.addr());
    let count = if count == 0 { field!(o, ThreadRef.own).addr() } else { count };
    ptr::write_u32(count, 1);
    field!(o, ThreadRef.vt).write(&VTBL as *const Methods as u64);
    field!(o, ThreadRef.count).write(count);
    field!(o, ThreadRef.thread).write(k::GetCurrentThreadId());
    field!(o, ThreadRef.event).write(event);
    Some(b.into_raw())
}

/// The thread's reference, taken out of its slot.
fn take_ref() -> u64 {
    let Some(i) = slot() else { return 0 };
    let object = k::TlsGetValue(i);
    if object != 0 {
        k::TlsSetValue(i, 0);
    }
    object
}

guest_common::exports! {
    /// `HRESULT SHCreateThreadRef(LONG *pcRef, IUnknown **ppunk)`: the count
    /// starts at 1.
    fn SHCreateThreadRef(count: Ptr, out: Ptr) -> u32 {
        if out == 0 {
            return hr::E_INVALIDARG;
        }
        ptr::write_ptr(out, 0);
        if count == 0 {
            return hr::E_INVALIDARG;
        }
        let new = new_ref(count, 0);
        ptr::write_ptr(out, new.unwrap_or(0));
        if new.is_some() { hr::S_OK } else { hr::E_OUTOFMEMORY }
    }
    /// `HRESULT SHSetThreadRef(IUnknown *punk)`: the slot does not count; the
    /// reference stays the caller's (inferred from Learn's steps, which count one
    /// from `SHCreateThreadRef` alone).
    fn SHSetThreadRef(object: Ptr) -> u32 {
        match slot() {
            Some(i) if k::TlsSetValue(i, object) != 0 => hr::S_OK,
            _ => hr::E_OUTOFMEMORY,
        }
    }
    /// `HRESULT SHGetThreadRef(IUnknown **ppunk)`
    fn SHGetThreadRef(out: Ptr) -> u32 {
        let object = slot().map_or(0, k::TlsGetValue);
        if object != 0 {
            hold(object);
        }
        ptr::write_ptr(out, object);
        if object != 0 { hr::S_OK } else { hr::E_NOINTERFACE }
    }
    /// `BOOL SHCreateThread(LPTHREAD_START_ROUTINE pfnThreadProc, void *pData,
    /// SHCT_FLAGS flags, LPTHREAD_START_ROUTINE pfnCallback)`
    fn SHCreateThread(start: Ptr, data: Ptr, flags: u32, callback: Ptr) -> u32 {
        create(start, data, flags, callback, 0)
    }
    /// `BOOL SHCreateThreadWithHandle(LPTHREAD_START_ROUTINE pfnThreadProc, void
    /// *pData, SHCT_FLAGS flags, LPTHREAD_START_ROUTINE pfnCallback, HANDLE
    /// *pHandle)`
    fn SHCreateThreadWithHandle(start: Ptr, data: Ptr, flags: u32, callback: Ptr, out: Ptr) -> u32 {
        create(start, data, flags, callback, out)
    }
}

/// `HRESULT SHReleaseThreadRef(void)`: the slot is empty afterwards; nothing in
/// it is `S_FALSE` (inferred). Without arguments the conventions are one, and
/// the SDK's 32-bit import library has the undecorated name.
#[unsafe(no_mangle)]
pub extern "C" fn SHReleaseThreadRef() -> u32 {
    match take_ref() {
        0 => hr::S_FALSE,
        object => {
            let_go(object);
            hr::S_OK
        }
    }
}

// ----------------------------------------------------------------- new threads

/// What the new thread is told: zeroed local memory, which it frees.
#[repr(C)]
struct Start {
    start: u64,
    data: u64,
    callback: u64,
    /// Set after the callback; the creator's to close.
    ready: u64,
    /// A reference of the creating thread's object, or 0.
    creator: u64,
    /// The module of `start`, kept loaded, or 0.
    module: u64,
    layout: u64,
    flags: u32,
    _pad: u32,
}

/// The module that has `code`, loaded once more.
fn module_of(code: u64) -> u64 {
    const FROM_ADDRESS: u32 = 4;
    let mut module: SPtr = 0;
    if k::GetModuleHandleExW(FROM_ADDRESS, code, addr_of(&mut module)) == 0 { 0 } else { wide_s(module) }
}

fn create(start: u64, data: u64, flags: u32, callback: u64, out: u64) -> u32 {
    if out != 0 {
        ptr::write_ptr(out, 0);
    }
    let Some(b) = LocalBlock::new_zeroed(size_of::<Start>() as u64) else { return 0 };
    let ready = if callback == 0 { 0 } else { k::CreateEventW(0, 1, 0, 0) };
    if callback != 0 && ready == 0 {
        return 0;
    }
    let creator = match slot() {
        Some(i) if flags & THREAD_REF != 0 => k::TlsGetValue(i),
        _ => 0,
    };
    if creator != 0 {
        hold(creator);
    }
    let module = if flags & NOADDREFLIB == 0 { module_of(start) } else { 0 };
    let layout = if flags & KEYBOARD_LOCALE != 0 && windows() { late::GetKeyboardLayout(0) } else { 0 };
    let info = Start { start, data, callback, ready, creator, module, layout, flags, _pad: 0 };
    let p = GuestPtr::<Start>::new(b.addr());
    write_start(p, &info);
    let run: Procedure = main;
    let thread = k::CreateThread(0, 0, ptr::fn_addr(run as *const ()), b.addr(), 0, 0);
    if thread == 0 {
        let e = ptr::last_error();
        if creator != 0 {
            let_go(creator);
        }
        if module != 0 {
            k::FreeLibrary(module);
        }
        if ready != 0 {
            k::CloseHandle(ready);
        }
        if flags & INSIST != 0 && callback == 0 {
            call(start, data);
            return 1;
        }
        ptr::set_last_error(e);
        return 0;
    }
    // The new thread's from here.
    let _ = b.into_raw();
    if ready != 0 {
        // The thread's end ends the wait as well.
        wait(&[narrow(ready), narrow(thread)], flags);
        k::CloseHandle(ready);
    }
    if out != 0 {
        ptr::write_ptr(out, thread);
    } else {
        k::CloseHandle(thread);
    }
    1
}

fn write_start(p: GuestPtr<Start>, s: &Start) {
    field!(p, Start.start).write(s.start);
    field!(p, Start.data).write(s.data);
    field!(p, Start.callback).write(s.callback);
    field!(p, Start.ready).write(s.ready);
    field!(p, Start.creator).write(s.creator);
    field!(p, Start.module).write(s.module);
    field!(p, Start.layout).write(s.layout);
    field!(p, Start.flags).write(s.flags);
}

/// Wait for one of `handles`, answering what the flags say meanwhile.
fn wait(handles: &[SPtr; 2], flags: u32) {
    let (count, mut held) = (handles.len() as u32, *handles);
    let at = held.as_mut_ptr() as u64;
    if flags & WAIT_NO_REENTRANCY != 0 || !windows() {
        k::WaitForMultipleObjects(count, at, 0, INFINITE);
        return;
    }
    if flags & WAIT_ALLOWCOM != 0 {
        let mut index = 0u32;
        // Without COM on this thread there are only its windows.
        if late::CoWaitForMultipleHandles(0, INFINITE, count, at, addr_of(&mut index)) == hr::S_OK {
            return;
        }
    }
    pump(count, at, QS_SENDMESSAGE);
}

/// Wait for one of `count` handles and answer sent messages, and with
/// `QS_ALLINPUT` posted ones too. A wait that fails ends it.
fn pump(count: u32, handles: u64, wake: u32) {
    const MWMO_INPUTAVAILABLE: u32 = 4;
    let peek = if wake == QS_ALLINPUT { PM_REMOVE } else { wake << 16 };
    loop {
        let r = late::MsgWaitForMultipleObjectsEx(count, handles, INFINITE, wake, MWMO_INPUTAVAILABLE);
        if r != count {
            return;
        }
        let mut message = Msg::default();
        while late::PeekMessageW(addr_of(&mut message), 0, 0, 0, peek) != 0 && peek == PM_REMOVE {
            late::TranslateMessage(addr_of(&mut message));
            late::DispatchMessageW(addr_of(&mut message));
        }
    }
}

/// The new thread.
extern "system" fn main(info: Ptr) -> u32 {
    let p = GuestPtr::<Start>::new(wide(info));
    let (start, data) = (field!(p, Start.start).read(), field!(p, Start.data).read());
    let (callback, ready) = (field!(p, Start.callback).read(), field!(p, Start.ready).read());
    let (creator, module) = (field!(p, Start.creator).read(), field!(p, Start.module).read());
    let (layout, flags) = (field!(p, Start.layout).read(), field!(p, Start.flags).read());
    drop(LocalBlock::from_raw(wide(info)));

    if layout != 0 {
        late::ActivateKeyboardLayout(layout, 0);
    }
    let ole = flags & OLEINITIALIZE != 0;
    let started = if ole { late::OleInitialize(0) } else { com_start(flags) };
    if started & 0x8000_0000 != 0 {
        guest_common::log::log(&[b"shcore: SHCreateThread runs a thread without the COM it asked for"]);
    }
    let own = if flags & REF_COUNTED != 0 { counted() } else { None };
    if callback != 0 {
        call(callback, data);
        k::SetEvent(ready);
    }
    let code = call(start, data);
    if let Some(own) = own {
        finish(own);
    }
    match started {
        NO_COM | 0x8000_0000.. => {}
        _ if ole => late::OleUninitialize(),
        _ => late::CoUninitialize(),
    }
    if creator != 0 {
        let_go(creator);
    }
    if module != 0 {
        k::FreeLibraryAndExitThread(module, code);
    }
    code
}

/// No HRESULT of `CoInitializeEx`: it was not asked for.
const NO_COM: u32 = 0x7FFF_FFFF;

fn com_start(flags: u32) -> u32 {
    const COINIT_APARTMENTTHREADED: u32 = 2;
    if flags & COINIT_MTA != 0 {
        late::CoInitializeEx(0, 0)
    } else if flags & COINIT_STA != 0 {
        late::CoInitializeEx(0, COINIT_APARTMENTTHREADED)
    } else {
        NO_COM
    }
}

/// A reference to this new thread, in its slot, and the event of its end.
fn counted() -> Option<(u64, u64)> {
    let event = k::CreateEventW(0, 1, 0, 0);
    if event == 0 {
        return None;
    }
    let made = slot().and_then(|i| {
        let object = new_ref(0, event)?;
        k::TlsSetValue(i, object);
        Some((object, event))
    });
    if made.is_none() {
        k::CloseHandle(event);
    }
    made
}

/// Give up the thread's reference, unless the thread procedure did, and
/// dispatch messages until everyone else has. When the procedure put another
/// object into the slot, no one is left to give this one up: it stays, with its
/// event, and is not waited for.
fn finish((own, event): (u64, u64)) {
    match take_ref() {
        0 => {}
        object => {
            let_go(object);
            if object != own {
                return;
            }
        }
    }
    let mut handle: SPtr = narrow(event);
    let at = addr_of(&mut handle);
    if windows() {
        pump(1, at, QS_ALLINPUT);
    } else {
        k::WaitForMultipleObjects(1, at, 0, INFINITE);
    }
    k::CloseHandle(event);
}
