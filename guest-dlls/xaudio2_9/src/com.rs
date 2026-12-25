//! The engine thread's COM client of our mmdevapi.dll (D550 item 2, D500's
//! layering): its MTA, the device enumerator and the three ways a
//! mastering voice gets its IAudioClient. Everything here runs on an
//! engine's own thread; combase and mmdevapi are loaded at its first call.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use guest_common::heap::{Block, Family};
use nt_types::abi::{
    IActivateAudioInterfaceAsyncOperationVtbl, IActivateAudioInterfaceCompletionHandlerVtbl, IMMDeviceEnumeratorVtbl,
    IMMDeviceVtbl,
};
use wasapi::guid::{self as g, Guid};
use wasapi::hr;

use crate::base::{self, read_guid, release};
use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestPtr, call1, call2, call3, call4, call5, vtbl, write_ptr};

nt_types::abi_struct! {
    // Before: the vtable at the block's address and the event at `+ 8`.
    #[layout(size = 16, no_padding)]
    /// The completion handler [`activate_following`] gives
    /// ActivateAudioInterfaceAsync: a zeroed 16-byte process-heap block,
    /// its IActivateAudioInterfaceCompletionHandler vtable and the event
    /// its ActivateCompleted sets. mmdevapi's completion thread calls it
    /// through the vtable, so it is reached only through `GuestPtr`
    /// projections, and it is never freed (16 bytes per following client:
    /// that thread may still be returning from it).
    #[repr(C)]
    pub struct CompletionHandler {
        pub vtbl: u64 = 0,
        /// The event, a handle of this call's.
        pub event: u64 = 8,
    }
}

const COINIT_MULTITHREADED: u64 = 0;
const CLSCTX_ALL: u64 = 0x17;
const E_RENDER: u64 = 0;
const E_CONSOLE: u64 = 0;

static CO_INIT: AtomicU64 = AtomicU64::new(0);
static CO_UNINIT: AtomicU64 = AtomicU64::new(0);
static CO_CREATE: AtomicU64 = AtomicU64::new(0);
static CO_TASK_MEM_FREE: AtomicU64 = AtomicU64::new(0);
static CO_TASK_MEM_ALLOC: AtomicU64 = AtomicU64::new(0);
static CO_GET_APARTMENT_TYPE: AtomicU64 = AtomicU64::new(0);
static PROGRAM_MTA: AtomicU64 = AtomicU64::new(0);
static ACTIVATE_ASYNC: AtomicU64 = AtomicU64::new(0);
/// The completion handler's vtable (built once).
static HANDLER_VT: AtomicU64 = AtomicU64::new(0);

fn wide<const N: usize>(name: &str) -> [u16; N] {
    let mut w = [0u16; N];
    for (d, s) in w.iter_mut().zip(name.bytes()) {
        *d = u16::from(s);
    }
    w
}

/// Export `name` of `dll`, loading it (0 when either is missing).
fn proc(dll: &str, name: &core::ffi::CStr) -> u64 {
    let w: [u16; 24] = wide(dll);
    let module = k::LoadLibraryW(w.as_ptr() as u64);
    if module == 0 { 0 } else { k::GetProcAddress(module, name.as_ptr() as u64) }
}

fn guid_at(g: &Guid) -> u64 {
    g.as_ptr() as u64
}

/// This thread's MTA and a device enumerator.
pub fn init() -> Result<u64, u32> {
    if CO_INIT.load(Ordering::Acquire) == 0 {
        CO_UNINIT.store(proc("combase.dll", c"CoUninitialize"), Ordering::Release);
        CO_CREATE.store(proc("combase.dll", c"CoCreateInstance"), Ordering::Release);
        CO_TASK_MEM_FREE.store(proc("combase.dll", c"CoTaskMemFree"), Ordering::Release);
        ACTIVATE_ASYNC.store(proc("mmdevapi.dll", c"ActivateAudioInterfaceAsync"), Ordering::Release);
        let vt = base::vtable_of(IActivateAudioInterfaceCompletionHandlerVtbl {
            unknown: base::unknown(crate::f!(h_qi), crate::f!(h_add_ref), crate::f!(h_release)),
            activate_completed: nt_types::narrow(crate::f!(h_completed)),
        });
        HANDLER_VT.store(vt, Ordering::Release);
        CO_INIT.store(proc("combase.dll", c"CoInitializeEx"), Ordering::Release);
    }
    let (co_init, co_create) = (CO_INIT.load(Ordering::Acquire), CO_CREATE.load(Ordering::Acquire));
    if co_init == 0 || co_create == 0 {
        return Err(hr::E_FAIL);
    }
    // minwine's own thread: its MTA is not the program's (D561).
    let internal = proc("combase.dll", c"minwine_com_internal_thread");
    if internal != 0 {
        ptr::call0(internal);
    }
    call2(co_init, 0, COINIT_MULTITHREADED);
    let mut e = 0u64;
    let h = call5(
        co_create,
        guid_at(&g::CLSID_MMDEVICEENUMERATOR),
        0,
        CLSCTX_ALL,
        guid_at(&g::IID_IMMDEVICEENUMERATOR),
        ptr::addr_of(&mut e),
    ) as u32;
    if h != hr::S_OK || e == 0 {
        return Err(if h == hr::S_OK { hr::E_FAIL } else { h });
    }
    Ok(e)
}

/// `APTTYPE_MTA` and `APTTYPEQUALIFIER_IMPLICIT_MTA`.
const APTTYPE_MTA: u32 = 1;
const APTTYPEQUALIFIER_IMPLICIT_MTA: u32 = 1;

/// Is the calling thread in an apartment for CreateMasteringVoice (D557,
/// D561, D563)? combase's CoGetApartmentType on this thread: an STA or an
/// MTA it joined; the implicit MTA only while a program thread holds the
/// MTA (native run r3 `com-master-implicit-mta 0x0`), which combase's
/// private `minwine_com_program_mta` tells apart from minwine's own threads
/// (the engine threads, mmdevapi's and winmm's workers), whose MTA exists
/// in every process that uses audio, or while an engine has a mastering
/// voice (r5 `nocom internal-mta-only 0`: Windows' own threads then hold
/// the MTA).
pub fn caller_in_apartment() -> bool {
    let mut f = CO_GET_APARTMENT_TYPE.load(Ordering::Acquire);
    if f == 0 {
        f = proc("combase.dll", c"CoGetApartmentType");
        if f == 0 {
            base::log(&[b"xaudio2: combase's CoGetApartmentType is missing; the caller's COM state is not checked"]);
            return true;
        }
        CO_GET_APARTMENT_TYPE.store(f, Ordering::Release);
    }
    let (mut kind, mut qualifier) = (0u32, 0u32);
    let h = call2(f, ptr::addr_of(&mut kind), ptr::addr_of(&mut qualifier)) as u32;
    if h != hr::S_OK {
        return false;
    }
    if !(kind == APTTYPE_MTA && qualifier == APTTYPEQUALIFIER_IMPLICIT_MTA) {
        return true;
    }
    if crate::engine::any_master() {
        return true;
    }
    let mut q = PROGRAM_MTA.load(Ordering::Acquire);
    if q == 0 {
        q = proc("combase.dll", c"minwine_com_program_mta");
        if q == 0 {
            // Without the query, D557's reading: the implicit MTA is "no".
            return false;
        }
        PROGRAM_MTA.store(q, Ordering::Release);
    }
    ptr::call0(q) as u32 != 0
}

/// Release the enumerator and leave the MTA.
pub fn uninit(enumerator: u64) {
    release(enumerator);
    let f = CO_UNINIT.load(Ordering::Acquire);
    if f != 0 {
        ptr::call0(f);
    }
}

/// CoTaskMem through combase's exports, resolved at run time (xaudio2_9
/// does not import combase): XAPO's `XAPOAlloc` blocks, which the program
/// frees (D560 item 3), and the mix formats the audio client returns.
#[derive(Clone, Copy, Debug)]
pub struct CoTaskMem;

impl Family for CoTaskMem {
    const NAME: &'static str = "CoTaskBlock";
    const ZEROED: u32 = 0;
    fn allocate(_flags: u32, len: u64) -> u64 {
        let mut f = CO_TASK_MEM_ALLOC.load(Ordering::Acquire);
        if f == 0 {
            f = proc("combase.dll", c"CoTaskMemAlloc");
            if f == 0 {
                return 0;
            }
            CO_TASK_MEM_ALLOC.store(f, Ordering::Release);
        }
        call1(f, len)
    }
    fn reallocate(_block: u64, _flags: u32, _len: u64) -> u64 {
        0
    }
    fn free(block: u64) {
        let f = CO_TASK_MEM_FREE.load(Ordering::Acquire);
        if f != 0 {
            call1(f, block);
        }
    }
}

pub type CoTaskBlock = Block<CoTaskMem>;

fn activate(dev: u64) -> Result<u64, u32> {
    let mut c = 0u64;
    let activate = nt_types::wide(field!(vtbl::<IMMDeviceVtbl>(dev), IMMDeviceVtbl.activate).read());
    let h = call5(activate, dev, guid_at(&g::IID_IAUDIOCLIENT), CLSCTX_ALL, 0, ptr::addr_of(&mut c)) as u32;
    release(dev);
    if h == hr::S_OK && c != 0 { Ok(c) } else { Err(if h == hr::S_OK { hr::E_FAIL } else { h }) }
}

/// A fixed client on the render endpoint `id` (a NUL-terminated ID the
/// caller checked is a render endpoint's shape): GetDevice, then Activate.
pub fn activate_fixed(enumerator: u64, id: u64) -> Result<u64, u32> {
    let mut dev = 0u64;
    let get_device =
        nt_types::wide(field!(vtbl::<IMMDeviceEnumeratorVtbl>(enumerator), IMMDeviceEnumeratorVtbl.get_device).read());
    let h = call3(get_device, enumerator, id, ptr::addr_of(&mut dev)) as u32;
    if h != hr::S_OK || dev == 0 {
        return Err(if h == hr::S_OK { hr::E_FAIL } else { h });
    }
    activate(dev)
}

/// A fixed client on the default render endpoint (eConsole).
pub fn activate_default(enumerator: u64) -> Result<u64, u32> {
    let mut dev = 0u64;
    let get_default = nt_types::wide(
        field!(vtbl::<IMMDeviceEnumeratorVtbl>(enumerator), IMMDeviceEnumeratorVtbl.get_default_audio_endpoint).read(),
    );
    let h = call4(get_default, enumerator, E_RENDER, E_CONSOLE, ptr::addr_of(&mut dev)) as u32;
    if h != hr::S_OK || dev == 0 {
        return Err(if h == hr::S_OK { hr::E_FAIL } else { h });
    }
    activate(dev)
}

/// A client that follows the render default: ActivateAudioInterfaceAsync
/// on `DEVINTERFACE_AUDIO_RENDER` (D494, D550 item 2), awaited here with a
/// completion handler of this call's own.
pub fn activate_following() -> Result<u64, u32> {
    let f = ACTIVATE_ASYNC.load(Ordering::Acquire);
    let vt = HANDLER_VT.load(Ordering::Acquire);
    if f == 0 || vt == 0 {
        return Err(hr::E_FAIL);
    }
    let ev = k::CreateEventW(0, 1, 0, 0);
    let Some(handler) = HeapBlock::new_zeroed(size_of::<CompletionHandler>() as u64).filter(|_| ev != 0) else {
        if ev != 0 {
            k::CloseHandle(ev);
        }
        return Err(hr::E_OUTOFMEMORY);
    };
    let fields = GuestPtr::<CompletionHandler>::new(handler.addr());
    field!(fields, CompletionHandler.vtbl).write(vt);
    field!(fields, CompletionHandler.event).write(ev);
    let mut path = [0u16; wasapi::id::GUID_TEXT + 1];
    path[..wasapi::id::GUID_TEXT].copy_from_slice(&wasapi::id::guid_text(&g::DEVINTERFACE_AUDIO_RENDER));
    let mut op = 0u64;
    let h =
        call5(f, path.as_ptr() as u64, guid_at(&g::IID_IAUDIOCLIENT), 0, handler.addr(), ptr::addr_of(&mut op)) as u32;
    let result = if h != hr::S_OK || op == 0 {
        Err(if h == hr::S_OK { hr::E_FAIL } else { h })
    } else {
        k::WaitForSingleObject(ev, u32::MAX);
        let mut result = 0u32;
        let mut c = 0u64;
        let get_result = nt_types::wide(
            field!(
                vtbl::<IActivateAudioInterfaceAsyncOperationVtbl>(op),
                IActivateAudioInterfaceAsyncOperationVtbl.get_activate_result
            )
            .read(),
        );
        call3(get_result, op, ptr::addr_of(&mut result), ptr::addr_of(&mut c));
        release(op);
        if result == hr::S_OK && c != 0 {
            Ok(c)
        } else {
            release(c);
            Err(if result == hr::S_OK { hr::E_FAIL } else { result })
        }
    };
    // The handler stays, deliberately leaked: mmdevapi's completion thread
    // may still be returning from it (16 bytes per following client made).
    // Its event was set before that thread returned, so it can close.
    let _ = handler.into_raw();
    k::CloseHandle(ev);
    result
}

// ------------------------------------------------------------ the completion handler

extern "system" fn h_qi(this: nt_types::Ptr, iid: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, iid, out) = (nt_types::wide(this), nt_types::wide(iid), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    let want = read_guid(iid);
    let known = [g::IID_IUNKNOWN, g::IID_IACTIVATEAUDIOINTERFACECOMPLETIONHANDLER, g::IID_IAGILEOBJECT];
    if known.contains(&want) {
        write_ptr(out, this);
        hr::S_OK
    } else {
        write_ptr(out, 0);
        hr::E_NOINTERFACE
    }
}

extern "system" fn h_add_ref(_this: nt_types::Ptr) -> u32 {
    1
}

extern "system" fn h_release(_this: nt_types::Ptr) -> u32 {
    1
}

extern "system" fn h_completed(this: nt_types::Ptr, _op: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    k::SetEvent(field!(GuestPtr::<CompletionHandler>::new(this), CompletionHandler.event).read());
    hr::S_OK
}
