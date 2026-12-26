//! A mixing thread's COM client of our mmdevapi.dll (D818, D500's
//! layering): its MTA, the device enumerator and the default render
//! endpoint's IAudioClient. Everything here runs on a device's mixing
//! thread; combase and mmdevapi are loaded at its first call, and nothing
//! is imported statically.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::com::{Guid, IAudioClient, IMMDeviceEnumerator, IUnknown};
use guest_common::heap::{Block, Family};
use wasapi::guid as g;
use wasapi::hr;

use crate::imports as k;
use crate::ptr::{GuestFn, GuestPtr, Signature};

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
type CoTaskMemFree = extern "system" fn(block: GuestPtr<u8>);
/// `CoUninitialize` and `minwine_com_internal_thread`.
type NoArguments = extern "system" fn();

/// The addresses of combase's exports, 0 until [`init`] finds them.
static CO_INIT: AtomicU64 = AtomicU64::new(0);
static CO_UNINIT: AtomicU64 = AtomicU64::new(0);
static CO_CREATE: AtomicU64 = AtomicU64::new(0);
static CO_TASK_MEM_FREE: AtomicU64 = AtomicU64::new(0);

/// The function whose address `at` keeps, once it is found.
fn found<F: Signature>(at: &AtomicU64) -> Option<GuestFn<F>> {
    match at.load(Ordering::Acquire) {
        0 => None,
        addr => Some(GuestFn::new(addr)),
    }
}

fn wide<const N: usize>(name: &str) -> [u16; N] {
    let mut w = [0u16; N];
    for (d, s) in w.iter_mut().zip(name.bytes()) {
        *d = u16::from(s);
    }
    w
}

/// The address of combase's export `name`, loading the DLL (0 when either
/// is missing).
fn combase(name: &core::ffi::CStr) -> u64 {
    let mut dll: [u16; 24] = wide("combase.dll");
    let module = k::LoadLibraryW(GuestPtr::of(&mut dll).cast());
    if module == 0 { 0 } else { k::GetProcAddress(module, GuestPtr::new(name.as_ptr() as u64)) }
}

/// The address of a constant GUID, for a method that only reads it.
pub fn guid_at(g: &'static Guid) -> GuestPtr<Guid> {
    GuestPtr::new(g.as_ptr() as u64)
}

/// `o` when the call that gave it answered `h`, a success, and gave one.
fn given<T>(h: u32, o: GuestPtr<T>) -> Result<GuestPtr<T>, u32> {
    if h != hr::S_OK {
        Err(h)
    } else if o.is_null() {
        Err(hr::E_FAIL)
    } else {
        Ok(o)
    }
}

/// This thread's MTA and a device enumerator.
pub fn init() -> Result<GuestPtr<IMMDeviceEnumerator>, u32> {
    if CO_INIT.load(Ordering::Acquire) == 0 {
        CO_UNINIT.store(combase(c"CoUninitialize"), Ordering::Release);
        CO_CREATE.store(combase(c"CoCreateInstance"), Ordering::Release);
        CO_TASK_MEM_FREE.store(combase(c"CoTaskMemFree"), Ordering::Release);
        CO_INIT.store(combase(c"CoInitializeEx"), Ordering::Release);
    }
    let (Some(co_init), Some(co_create)) = (found::<CoInitializeEx>(&CO_INIT), found::<CoCreateInstance>(&CO_CREATE))
    else {
        return Err(hr::E_FAIL);
    };
    // minwine's own thread: its MTA is not the program's (D561).
    let internal = combase(c"minwine_com_internal_thread");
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
    given(h, e).inspect_err(|_| uninit(GuestPtr::null()))
}

/// Release the enumerator and leave the MTA.
pub fn uninit(enumerator: GuestPtr<IMMDeviceEnumerator>) {
    enumerator.release();
    if let Some(f) = found::<NoArguments>(&CO_UNINIT) {
        f.call(());
    }
}

/// CoTaskMem through combase's export, resolved at run time (dsound does
/// not import combase): the mix format the audio client returns.
#[derive(Clone, Copy, Debug)]
pub struct CoTaskMem;

impl Family for CoTaskMem {
    const NAME: &'static str = "CoTaskBlock";
    const ZEROED: u32 = 0;
    fn allocate(_flags: u32, _len: u64) -> u64 {
        0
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

/// A client on the default render endpoint (eConsole; minwine has one
/// default for every role, D480): GetDefaultAudioEndpoint, then Activate.
/// The client stays on that endpoint (inferred: Windows' DirectSound
/// device object does not follow a later default change).
pub fn activate_default(enumerator: GuestPtr<IMMDeviceEnumerator>) -> Result<GuestPtr<IAudioClient>, u32> {
    let mut device = GuestPtr::null();
    let h = enumerator.get_default_audio_endpoint(E_RENDER, E_CONSOLE, GuestPtr::of(&mut device));
    let device = given(h, device)?;
    let mut client = GuestPtr::<IAudioClient>::null();
    let iid = guid_at(&g::IID_IAUDIOCLIENT);
    let h = device.activate(iid, CLSCTX_ALL, GuestPtr::null(), GuestPtr::of(&mut client).cast());
    device.release();
    given(h, client)
}
