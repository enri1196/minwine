//! The engine thread's COM client of our mmdevapi.dll (D550 item 2, D500's
//! layering): its MTA, the device enumerator and the three ways a
//! mastering voice gets its IAudioClient. Everything here runs on an
//! engine's own thread; combase and mmdevapi are loaded at its first call.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::com::{
    Guid, IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler, IAudioClient, IMMDevice,
    IMMDeviceEnumerator, IUnknown, given, guid_at,
};
use guest_common::field;
use guest_common::heap::{Block, Family};
use nt_types::abi::{IActivateAudioInterfaceCompletionHandlerVtbl, PropVariant};
use wasapi::guid as g;
use wasapi::hr;

use crate::Handle;
use crate::base;
use crate::imports::{self as k, HeapBlock};
use crate::ptr::{GuestFn, GuestPtr, Signature};

/// The completion handler [`activate_following`] gives
/// ActivateAudioInterfaceAsync: a zeroed 16-byte process-heap block, whose
/// address mmdevapi holds as its IActivateAudioInterfaceCompletionHandler.
/// mmdevapi's completion thread calls it through the vtable, so it is reached
/// only through `GuestPtr` projections, and it is never freed (16 bytes per
/// following client: that thread may still be returning from it). Both fields
/// are set before mmdevapi has it.
#[repr(C)]
pub struct CompletionHandler {
    pub vtbl: u64,
    /// The event that ActivateCompleted sets.
    pub event: Handle,
    /// Keeps the block's size, from when the handle took 8 bytes.
    #[cfg(target_arch = "x86")]
    pub _pad: u32,
}

/// The program can see the block's size (D688 rule 3).
const _: () = assert!(size_of::<CompletionHandler>() == 16);

const COINIT_MULTITHREADED: u32 = 0;
const CLSCTX_ALL: u32 = 0x17;
const E_RENDER: u32 = 0;
const E_CONSOLE: u32 = 0;

type CoInitializeEx = extern "system" fn(reserved: GuestPtr<u8>, coinit: u32) -> u32;
type CoCreateInstance = extern "system" fn(
    clsid: GuestPtr<Guid>,
    outer: GuestPtr<IUnknown>,
    context: u32,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32;
type CoGetApartmentType = extern "system" fn(kind: GuestPtr<u32>, qualifier: GuestPtr<u32>) -> u32;
type CoTaskMemAlloc = extern "system" fn(len: nt_types::Ptr) -> GuestPtr<u8>;
type CoTaskMemFree = extern "system" fn(block: GuestPtr<u8>);
/// `CoUninitialize` and `minwine_com_internal_thread`.
type NoArguments = extern "system" fn();
/// `minwine_com_program_mta`: does a thread of the program hold the MTA?
type ProgramMta = extern "system" fn() -> u32;
type ActivateAudioInterfaceAsync = extern "system" fn(
    path: GuestPtr<u16>,
    iid: GuestPtr<Guid>,
    params: GuestPtr<PropVariant>,
    handler: GuestPtr<IActivateAudioInterfaceCompletionHandler>,
    operation: GuestPtr<GuestPtr<IActivateAudioInterfaceAsyncOperation>>,
) -> u32;

/// The addresses of combase's and mmdevapi's exports, 0 until [`init`] or
/// the first use finds them.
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

/// The function whose address `at` keeps, once it is found.
fn found<F: Signature>(at: &AtomicU64) -> Option<GuestFn<F>> {
    match at.load(Ordering::Acquire) {
        0 => None,
        addr => Some(GuestFn::new(addr)),
    }
}

/// [`found`], looking for combase's export `name` first when `at` has none.
fn combase<F: Signature>(at: &AtomicU64, name: &core::ffi::CStr) -> Option<GuestFn<F>> {
    if at.load(Ordering::Acquire) == 0 {
        at.store(proc("combase.dll", name), Ordering::Release);
    }
    found(at)
}

fn wide<const N: usize>(name: &str) -> [u16; N] {
    let mut w = [0u16; N];
    for (d, s) in w.iter_mut().zip(name.bytes()) {
        *d = u16::from(s);
    }
    w
}

/// The address of `dll`'s export `name`, loading the DLL (0 when either is
/// missing).
pub fn proc(dll: &str, name: &core::ffi::CStr) -> u64 {
    let mut dll: [u16; 24] = wide(dll);
    let module = k::LoadLibraryW(GuestPtr::of(&mut dll).cast());
    if module == 0 { 0 } else { k::GetProcAddress(module, GuestPtr::new(name.as_ptr() as u64)) }
}

/// This thread's MTA and a device enumerator.
pub fn init() -> Result<GuestPtr<IMMDeviceEnumerator>, u32> {
    if CO_INIT.load(Ordering::Acquire) == 0 {
        CO_UNINIT.store(proc("combase.dll", c"CoUninitialize"), Ordering::Release);
        CO_CREATE.store(proc("combase.dll", c"CoCreateInstance"), Ordering::Release);
        CO_TASK_MEM_FREE.store(proc("combase.dll", c"CoTaskMemFree"), Ordering::Release);
        ACTIVATE_ASYNC.store(proc("mmdevapi.dll", c"ActivateAudioInterfaceAsync"), Ordering::Release);
        let vt = base::vtable_of(IActivateAudioInterfaceCompletionHandlerVtbl {
            unknown: base::unknown(crate::f!(h_query_interface), crate::f!(h_add_ref), crate::f!(h_release)),
            activate_completed: nt_types::narrow(crate::f!(h_activate_completed)),
        });
        HANDLER_VT.store(vt, Ordering::Release);
        CO_INIT.store(proc("combase.dll", c"CoInitializeEx"), Ordering::Release);
    }
    let (Some(co_init), Some(co_create)) = (found::<CoInitializeEx>(&CO_INIT), found::<CoCreateInstance>(&CO_CREATE))
    else {
        return Err(hr::E_FAIL);
    };
    // minwine's own thread: its MTA is not the program's (D561).
    let internal = proc("combase.dll", c"minwine_com_internal_thread");
    if internal != 0 {
        GuestFn::<NoArguments>::new(internal).call(());
    }
    co_init.call((GuestPtr::null(), COINIT_MULTITHREADED));
    let mut e = GuestPtr::<IMMDeviceEnumerator>::null();
    let h = co_create.call((
        guid_at(&g::CLSID_MMDEVICEENUMERATOR),
        GuestPtr::null(),
        CLSCTX_ALL,
        guid_at(&g::IID_IMMDEVICEENUMERATOR),
        GuestPtr::of(&mut e).cast(),
    ));
    given(h, e)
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
    let Some(f) = combase::<CoGetApartmentType>(&CO_GET_APARTMENT_TYPE, c"CoGetApartmentType") else {
        base::log(&[b"xaudio2: combase's CoGetApartmentType is missing; the caller's COM state is not checked"]);
        return true;
    };
    let (mut kind, mut qualifier) = (0u32, 0u32);
    if f.call((GuestPtr::of(&mut kind), GuestPtr::of(&mut qualifier))) != hr::S_OK {
        return false;
    }
    if !(kind == APTTYPE_MTA && qualifier == APTTYPEQUALIFIER_IMPLICIT_MTA) {
        return true;
    }
    if crate::engine::any_master() {
        return true;
    }
    // Without the query, D557's reading: the implicit MTA is "no".
    combase::<ProgramMta>(&PROGRAM_MTA, c"minwine_com_program_mta").is_some_and(|f| f.call(()) != 0)
}

/// Release the enumerator and leave the MTA.
pub fn uninit(enumerator: GuestPtr<IMMDeviceEnumerator>) {
    enumerator.release();
    if let Some(f) = found::<NoArguments>(&CO_UNINIT) {
        f.call(());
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
        combase::<CoTaskMemAlloc>(&CO_TASK_MEM_ALLOC, c"CoTaskMemAlloc")
            .map_or(0, |f| f.call((nt_types::narrow(len),)).addr())
    }
    fn reallocate(_block: u64, _flags: u32, _len: u64) -> u64 {
        0
    }
    fn free(block: u64) {
        if let Some(f) = found::<CoTaskMemFree>(&CO_TASK_MEM_FREE) {
            f.call((GuestPtr::new(block),));
        }
    }
}

pub type CoTaskBlock = Block<CoTaskMem>;

/// The audio client of `device`, whose reference goes here.
fn activate(device: GuestPtr<IMMDevice>) -> Result<GuestPtr<IAudioClient>, u32> {
    let mut client = GuestPtr::<IAudioClient>::null();
    let iid = guid_at(&g::IID_IAUDIOCLIENT);
    let h = device.activate(iid, CLSCTX_ALL, GuestPtr::null(), GuestPtr::of(&mut client).cast());
    device.release();
    given(h, client)
}

/// A fixed client on the render endpoint `id` (a NUL-terminated ID the
/// caller checked is a render endpoint's shape): GetDevice, then Activate.
pub fn activate_fixed(
    enumerator: GuestPtr<IMMDeviceEnumerator>,
    id: GuestPtr<u16>,
) -> Result<GuestPtr<IAudioClient>, u32> {
    let mut device = GuestPtr::null();
    let h = enumerator.get_device(id, GuestPtr::of(&mut device));
    activate(given(h, device)?)
}

/// A fixed client on the default render endpoint (eConsole).
pub fn activate_default(enumerator: GuestPtr<IMMDeviceEnumerator>) -> Result<GuestPtr<IAudioClient>, u32> {
    let mut device = GuestPtr::null();
    let h = enumerator.get_default_audio_endpoint(E_RENDER, E_CONSOLE, GuestPtr::of(&mut device));
    activate(given(h, device)?)
}

/// A client that follows the render default: ActivateAudioInterfaceAsync
/// on `DEVINTERFACE_AUDIO_RENDER` (D494, D550 item 2), awaited here with a
/// completion handler of this call's own.
pub fn activate_following() -> Result<GuestPtr<IAudioClient>, u32> {
    let vt = HANDLER_VT.load(Ordering::Acquire);
    let f = found::<ActivateAudioInterfaceAsync>(&ACTIVATE_ASYNC).filter(|_| vt != 0).ok_or(hr::E_FAIL)?;
    let event = Handle::from_wide(k::CreateEventW(0, 1, 0, 0));
    if event.is_null() {
        return Err(hr::E_OUTOFMEMORY);
    }
    let result = activate_with(f, vt, event);
    // The event was set before mmdevapi's thread returned from the handler,
    // so it can close.
    k::CloseHandle(event);
    result
}

/// [`activate_following`]'s call, with the vtable of its handler and the
/// event that the handler sets.
fn activate_with(
    f: GuestFn<ActivateAudioInterfaceAsync>,
    vt: u64,
    event: Handle,
) -> Result<GuestPtr<IAudioClient>, u32> {
    let handler = HeapBlock::new_zeroed(size_of::<CompletionHandler>() as u64).ok_or(hr::E_OUTOFMEMORY)?;
    // Deliberately leaked: mmdevapi's completion thread may still be
    // returning from it after the wait (16 bytes per following client made).
    let handler = GuestPtr::<CompletionHandler>::new(handler.into_raw());
    field!(handler, CompletionHandler.vtbl).write(vt);
    field!(handler, CompletionHandler.event).write(event);
    let mut path = [0u16; wasapi::id::GUID_TEXT + 1];
    path[..wasapi::id::GUID_TEXT].copy_from_slice(&wasapi::id::guid_text(&g::DEVINTERFACE_AUDIO_RENDER));
    let mut operation = GuestPtr::null();
    let h = f.call((
        GuestPtr::of(&mut path).cast(),
        guid_at(&g::IID_IAUDIOCLIENT),
        GuestPtr::null(),
        handler.cast(),
        GuestPtr::of(&mut operation),
    ));
    let operation = given(h, operation)?;
    k::WaitForSingleObject(event, u32::MAX);
    let mut result = 0u32;
    let mut client = GuestPtr::<IAudioClient>::null();
    operation.get_activate_result(GuestPtr::of(&mut result), GuestPtr::of(&mut client).cast());
    operation.release();
    given(result, client).inspect_err(|_| client.release())
}

// ------------------------------------------------------------ the completion handler

extern "system" fn h_query_interface(
    this: GuestPtr<CompletionHandler>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let known = [g::IID_IUNKNOWN, g::IID_IACTIVATEAUDIOINTERFACECOMPLETIONHANDLER, g::IID_IAGILEOBJECT];
    if known.contains(&iid.read()) {
        out.write(this.cast());
        hr::S_OK
    } else {
        out.write(GuestPtr::null());
        hr::E_NOINTERFACE
    }
}

extern "system" fn h_add_ref(_this: GuestPtr<CompletionHandler>) -> u32 {
    1
}

extern "system" fn h_release(_this: GuestPtr<CompletionHandler>) -> u32 {
    1
}

extern "system" fn h_activate_completed(
    this: GuestPtr<CompletionHandler>,
    _operation: GuestPtr<IActivateAudioInterfaceAsyncOperation>,
) -> u32 {
    k::SetEvent(field!(this, CompletionHandler.event).read());
    hr::S_OK
}
