//! Threads with a start-up callback, and references that keep a thread alive (M11,
//! D1324, D1466): Learn's "CTF Flags" and "Managing Thread References", and what runs
//! C37 to C39 say.

use alloc::boxed::Box;
use core::sync::atomic::{AtomicU32, Ordering};

use com::hr;
use guest_common::com::{Com, Guid, IUnknown, Identified};
use guest_common::hwnd::Hwnd;
use guest_common::message::{LParam, WParam};
use guest_common::{field, try_box};
use nt_types::Ptr;
use nt_types::abi::Msg;

use crate::handle::{HModule, Handle, Hkl, Owned, Win32};
use crate::imports::{self as k, HeapBlock, ProcessHeap};
use crate::late;
use crate::ptr::{self, FnPtr, GuestFn, GuestPtr, VTable, start_of, start_of_mut};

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

/// What the program passes on to its own functions.
pub struct Data;
type Procedure = extern "system" fn(GuestPtr<Data>) -> u32;

// ------------------------------------------------------ the thread's references

/// A TLS index that is asked for when something is put there, and given back when
/// the DLL goes: a process has 1088 of them.
struct Slot(AtomicU32);

/// What `SHSetThreadRef` set, or the thread's own reference (`CTF_REF_COUNTED`). It
/// does not count.
static CURRENT: Slot = Slot(AtomicU32::new(0));
/// The reference of the creating thread's object that this thread holds
/// (`CTF_THREAD_REF`): the only one that `SHReleaseThreadRef` gives back (run C38).
static CREATOR: Slot = Slot(AtomicU32::new(0));

impl Slot {
    /// The index, plus one in the static; `None` when there are no more.
    fn index(&self) -> Option<u32> {
        let known = self.0.load(Ordering::Acquire);
        if known != 0 {
            return Some(known - 1);
        }
        let new = k::TlsAlloc();
        if new == u32::MAX {
            return None;
        }
        match self.0.compare_exchange(0, new + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => Some(new),
            Err(other) => {
                k::TlsFree(new);
                Some(other - 1)
            }
        }
    }

    fn get(&self) -> GuestPtr<IUnknown> {
        match self.0.load(Ordering::Acquire) {
            0 => GuestPtr::null(),
            known => k::TlsGetValue(known - 1),
        }
    }

    fn set(&self, object: GuestPtr<IUnknown>) -> bool {
        self.index().is_some_and(|i| k::TlsSetValue(i, object) != 0)
    }

    fn free(&self) {
        let known = self.0.swap(0, Ordering::AcqRel);
        if known != 0 {
            k::TlsFree(known - 1);
        }
    }
}

/// The DLL goes, and the process stays.
pub fn unloaded() {
    CURRENT.free();
    CREATOR.free();
}

/// The object that [`SHCreateThreadRef`] makes, in a block of the process heap. Its
/// count can be the program's, which is why it is no `class!`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ThreadRef {
    /// [`METHODS`]' address.
    methods: Ptr,
    /// Where the program has the count; NULL for `own`.
    count: GuestPtr<u32>,
    own: u32,
    /// The thread that is kept.
    thread: u32,
    /// Set when the count is 0, for `own`.
    event: Handle,
}

type This = GuestPtr<ThreadRef>;

static METHODS: VTable<3> = VTable([query_interface as *const (), add_ref as *const (), release as *const ()]);

fn count_of(this: This) -> GuestPtr<u32> {
    let count = field!(this, ThreadRef.count).read();
    if count.is_null() { field!(this, ThreadRef.own) } else { count }
}

extern "system" fn query_interface(this: This, iid: GuestPtr<Guid>, out: GuestPtr<This>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let known = iid.read() == IUnknown::IID;
    out.write(if known { this } else { GuestPtr::null() });
    if !known {
        return hr::E_NOINTERFACE;
    }
    add_ref(this);
    hr::S_OK
}

extern "system" fn add_ref(this: This) -> u32 {
    count_of(this).fetch_add(1).wrapping_add(1)
}

/// The last one wakes the thread, so that a message loop that runs while the count is
/// above 0 sees it (run C38). The count may be gone with the thread after it is 0, so
/// it is not touched again.
extern "system" fn release(this: This) -> u32 {
    const WM_NULL: u32 = 0;
    let (thread, event) = (field!(this, ThreadRef.thread).read(), field!(this, ThreadRef.event).read());
    let n = count_of(this).fetch_add(u32::MAX).wrapping_sub(1);
    if n == 0 {
        drop(HeapBlock::from_ptr(this));
        if !event.is_null() {
            k::SetEvent(event);
        } else if has_windows() {
            late::PostThreadMessageW(thread, WM_NULL, WParam::ZERO, LParam::ZERO);
        }
    }
    n
}

/// Whether the process has user32, without which no thread has a queue.
fn has_windows() -> bool {
    static USER32: [u16; 11] = shell::text::utf16("user32.dll");
    !k::GetModuleHandleW(start_of(&USER32)).is_null()
}

/// A reference to the calling thread, counted at `count`, or in itself with `event`
/// set at the end.
fn new_ref(count: GuestPtr<u32>, event: Handle) -> Option<GuestPtr<IUnknown>> {
    let block = HeapBlock::new(size_of::<ThreadRef>() as u64)?;
    let this = block.into_ptr::<ThreadRef>();
    this.write(ThreadRef { methods: METHODS.addr(), count, own: 1, thread: k::GetCurrentThreadId(), event });
    Some(this.cast())
}

/// `HRESULT SHCreateThreadRef(LONG *pcRef, IUnknown **ppunk)`: the count starts at 1.
/// Without one of the two the other stays as it is (run C37).
#[unsafe(no_mangle)]
pub extern "system" fn SHCreateThreadRef(count: GuestPtr<u32>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if count.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    count.probe_write();
    let Some(object) = new_ref(count, Handle::NULL) else { return hr::E_OUTOFMEMORY };
    ptr::give_by(
        || {
            count.write(1);
            out.write(object);
        },
        || drop(HeapBlock::from_ptr(object)),
    );
    hr::S_OK
}

/// `HRESULT SHSetThreadRef(IUnknown *punk)`: this does not count; the reference stays
/// the caller's (run C37).
#[unsafe(no_mangle)]
pub extern "system" fn SHSetThreadRef(object: GuestPtr<IUnknown>) -> u32 {
    if CURRENT.set(object) { hr::S_OK } else { hr::E_OUTOFMEMORY }
}

/// `HRESULT SHGetThreadRef(IUnknown **ppunk)`: a bad address leaves the count (run
/// C37).
#[unsafe(no_mangle)]
pub extern "system" fn SHGetThreadRef(out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    out.write(GuestPtr::null());
    let Some(object) = Com::of(CURRENT.get()) else { return hr::E_NOINTERFACE };
    object.give(out);
    hr::S_OK
}

/// `HRESULT SHReleaseThreadRef(void)`: the reference that the creating thread gave this
/// one, once; nothing to give back is `S_FALSE` (run C38). Without arguments the
/// conventions are one, and the SDK's 32-bit import library has the undecorated name.
#[unsafe(no_mangle)]
pub extern "C" fn SHReleaseThreadRef() -> u32 {
    let object = CREATOR.get();
    if object.is_null() {
        return hr::S_FALSE;
    }
    CREATOR.set(GuestPtr::null());
    drop(Com::from_raw(object));
    hr::S_OK
}

// ----------------------------------------------------------------- new threads

/// What the new thread is told, and what it has to give back.
pub struct Start {
    start: FnPtr<Procedure>,
    data: GuestPtr<Data>,
    callback: Option<GuestFn<Procedure>>,
    /// Set after the callback; the creator's, which waits for it. NULL without one.
    ready: Handle,
    /// A reference of the creating thread's object.
    creator: Option<Com<IUnknown>>,
    /// The module of `start`, kept loaded.
    module: Option<Owned<HModule>>,
    layout: Hkl,
    flags: u32,
}

pub type Main = extern "system" fn(GuestPtr<Start>) -> u32;

/// The module that has `code`, loaded once more.
fn module_of(code: FnPtr<Procedure>) -> Option<Owned<HModule>> {
    const FROM_ADDRESS: u32 = 4;
    let mut module = HModule::NULL;
    let code = GuestPtr::new(code.addr()); // raw-address: a function's, where a name is asked for
    k::GetModuleHandleExW(FROM_ADDRESS, code, GuestPtr::of(&mut module));
    Owned::new(module)
}

fn call(f: FnPtr<Procedure>, data: GuestPtr<Data>) -> u32 {
    GuestFn::<Procedure>::new(f.addr()).call((data,)) // raw-address: NULL is called too, and faults
}

/// Two kinds of COM cannot be: there is no such thread (run C39).
fn both_apartments(flags: u32) -> bool {
    flags & COINIT_STA != 0 && flags & COINIT_MTA != 0
}

/// The new thread, whose callback has run.
fn begin(
    start: FnPtr<Procedure>,
    data: GuestPtr<Data>,
    flags: u32,
    callback: FnPtr<Procedure>,
) -> Result<Owned<Handle>, Win32> {
    if both_apartments(flags) {
        return Err(Win32::INVALID_PARAMETER);
    }
    // First: it is the program's code.
    let creator = if flags & THREAD_REF != 0 { Com::of(CURRENT.get()) } else { None };
    let none = GuestPtr::null();
    let ready = match callback.get() {
        Some(_) => Some(Owned::new(k::CreateEventW(none, 1, 0, none.cast())).ok_or_else(k::GetLastError)?),
        None => None,
    };
    let info = Start {
        start,
        data,
        callback: callback.get(),
        ready: ready.as_ref().map_or(Handle::NULL, Owned::get),
        creator,
        module: if flags & NOADDREFLIB == 0 { module_of(start) } else { None },
        layout: if flags & KEYBOARD_LOCALE != 0 && has_windows() { late::GetKeyboardLayout(0) } else { Hkl::NULL },
        flags,
    };
    let info = ptr::leak(try_box!(info, ProcessHeap::new()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?);
    let Some(thread) = Owned::new(k::CreateThread(none, 0, FnPtr::of(main as Main), info, 0, none.cast())) else {
        let e = k::GetLastError();
        drop(ptr::unleak(info));
        return Err(e);
    };
    if let Some(ready) = &ready {
        wait(ready.get(), thread.get(), flags);
    }
    Ok(thread)
}

/// The error is the last one, and `out` is as it was. With `CTF_INSIST` and no
/// callback the caller's thread runs `start` instead (run C39).
fn create(
    start: FnPtr<Procedure>,
    data: GuestPtr<Data>,
    flags: u32,
    callback: FnPtr<Procedure>,
    out: GuestPtr<Handle>,
) -> u32 {
    if !out.is_null() {
        out.probe_write();
    }
    match begin(start, data, flags, callback) {
        Ok(thread) if !out.is_null() => {
            let thread = thread.into_handle();
            ptr::give(out, thread, || drop(Owned::new(thread)));
        }
        Ok(_) => {}
        Err(_) if flags & INSIST != 0 && callback.is_null() => {
            call(start, data);
        }
        Err(e) => {
            k::SetLastError(e);
            return 0;
        }
    }
    1
}

/// `BOOL SHCreateThread(LPTHREAD_START_ROUTINE pfnThreadProc, void *pData, SHCT_FLAGS
/// flags, LPTHREAD_START_ROUTINE pfnCallback)`
#[unsafe(no_mangle)]
pub extern "system" fn SHCreateThread(
    start: FnPtr<Procedure>,
    data: GuestPtr<Data>,
    flags: u32,
    callback: FnPtr<Procedure>,
) -> u32 {
    create(start, data, flags, callback, GuestPtr::null())
}

/// `BOOL SHCreateThreadWithHandle(LPTHREAD_START_ROUTINE pfnThreadProc, void *pData,
/// SHCT_FLAGS flags, LPTHREAD_START_ROUTINE pfnCallback, HANDLE *pHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn SHCreateThreadWithHandle(
    start: FnPtr<Procedure>,
    data: GuestPtr<Data>,
    flags: u32,
    callback: FnPtr<Procedure>,
    out: GuestPtr<Handle>,
) -> u32 {
    create(start, data, flags, callback, out)
}

/// Wait until the callback has run or the thread has ended, answering what the flags
/// say meanwhile.
fn wait(ready: Handle, thread: Handle, flags: u32) {
    let mut handles = [ready, thread];
    let (count, handles) = (handles.len() as u32, start_of_mut(&mut handles));
    if flags & WAIT_NO_REENTRANCY == 0 && has_windows() {
        let mut index = 0u32;
        // Without COM on this thread there are only its windows.
        let waited = flags & WAIT_ALLOWCOM != 0
            && late::CoWaitForMultipleHandles(0, INFINITE, count, handles, GuestPtr::of(&mut index)) == hr::S_OK;
        if !waited {
            pump(count, handles, QS_SENDMESSAGE);
        }
    }
    // Also after a wait that failed: the caller closes the event now, and the thread
    // must not have it to set any more.
    k::WaitForMultipleObjects(count, handles, 0, INFINITE);
}

/// Wait for one of `count` handles and answer sent messages, and with `QS_ALLINPUT`
/// posted ones too. A wait that fails ends it.
fn pump(count: u32, handles: GuestPtr<Handle>, wake: u32) {
    const MWMO_INPUTAVAILABLE: u32 = 4;
    let peek = if wake == QS_ALLINPUT { PM_REMOVE } else { wake << 16 };
    while late::MsgWaitForMultipleObjectsEx(count, handles, INFINITE, wake, MWMO_INPUTAVAILABLE) == count {
        let mut message = Msg::default();
        let message = GuestPtr::of(&mut message);
        while late::PeekMessageW(message, Hwnd::NULL, 0, 0, peek) != 0 && peek == PM_REMOVE {
            late::TranslateMessage(message);
            late::DispatchMessageW(message);
        }
    }
}

/// The new thread.
extern "system" fn main(info: GuestPtr<Start>) -> u32 {
    let Start { start, data, callback, ready, creator, module, layout, flags } = *ptr::unleak(info);

    if !layout.is_null() {
        late::ActivateKeyboardLayout(layout, 0);
    }
    // Where `SHReleaseThreadRef` finds it, or here without a place for it.
    let mut creator = creator;
    if let Some(object) = &creator
        && CREATOR.set(object.ptr())
    {
        core::mem::forget(creator.take());
    }
    let com = Apartment::enter(flags);
    let own = if flags & REF_COUNTED != 0 { OwnRef::new() } else { None };
    if let Some(callback) = callback {
        callback.call((data,));
        k::SetEvent(ready);
    }
    let code = call(start, data);
    if let Some(own) = own {
        own.finish();
    }
    drop(com);
    SHReleaseThreadRef();
    drop(creator);
    if let Some(module) = module {
        k::FreeLibraryAndExitThread(module.into_handle(), code);
    }
    code
}

/// The COM that a thread asked for, until it ends.
enum Apartment {
    Com,
    Ole,
    None,
}

impl Apartment {
    fn enter(flags: u32) -> Apartment {
        const COINIT_MULTITHREADED: u32 = 0;
        const COINIT_APARTMENTTHREADED: u32 = 2;
        let (answer, entered) = if flags & OLEINITIALIZE != 0 {
            (late::OleInitialize(GuestPtr::null()), Apartment::Ole)
        } else if flags & COINIT_MTA != 0 {
            (late::CoInitializeEx(GuestPtr::null(), COINIT_MULTITHREADED), Apartment::Com)
        } else if flags & COINIT_STA != 0 {
            (late::CoInitializeEx(GuestPtr::null(), COINIT_APARTMENTTHREADED), Apartment::Com)
        } else {
            return Apartment::None;
        };
        if answer & 0x8000_0000 == 0 {
            return entered;
        }
        core::mem::forget(entered);
        guest_common::log::log(&[b"shcore: SHCreateThread runs a thread without the COM it asked for"]);
        Apartment::None
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        match self {
            Apartment::Com => late::CoUninitialize(),
            Apartment::Ole => late::OleUninitialize(),
            Apartment::None => {}
        }
    }
}

/// The reference to this thread that `CTF_REF_COUNTED` makes (run C38).
struct OwnRef {
    object: Com<IUnknown>,
    /// Set when nobody has the object any more.
    over: Owned<Handle>,
}

impl OwnRef {
    fn new() -> Option<OwnRef> {
        let none = GuestPtr::null();
        let over = Owned::new(k::CreateEventW(none, 1, 0, none.cast()))?;
        let object = Com::from_raw(new_ref(GuestPtr::null(), over.get())?)?;
        CURRENT.set(object.ptr()).then_some(OwnRef { object, over })
    }

    /// Give it up, and dispatch messages until everyone else has.
    fn finish(self) {
        if CURRENT.get() == self.object.ptr() {
            CURRENT.set(GuestPtr::null());
        }
        drop(self.object);
        let mut over = self.over.get();
        let handles = GuestPtr::of(&mut over);
        if has_windows() {
            pump(1, handles, QS_ALLINPUT);
        }
        k::WaitForMultipleObjects(1, handles, 0, INFINITE);
    }
}

const _: () = assert!(size_of::<Box<Start, ProcessHeap>>() == size_of::<GuestPtr<Start>>());
