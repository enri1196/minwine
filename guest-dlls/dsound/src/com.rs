//! A mixing thread's COM client of our mmdevapi.dll (D818, D500's
//! layering): its MTA, the device enumerator and the default render
//! endpoint's IAudioClient. Everything here runs on a device's mixing
//! thread; combase and mmdevapi are loaded at its first call, and nothing
//! is imported statically.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use guest_common::heap::{Block, Family};
use nt_types::abi::{IMMDeviceEnumeratorVtbl, IMMDeviceVtbl, IUnknownVtbl};
use wasapi::guid::{self as g, Guid};
use wasapi::hr;

use crate::imports as k;
use crate::ptr::{self, call1, call2, call4, call5, vtbl};

const COINIT_MULTITHREADED: u64 = 0;
const CLSCTX_ALL: u64 = 0x17;
const E_RENDER: u64 = 0;
const E_CONSOLE: u64 = 0;

static CO_INIT: AtomicU64 = AtomicU64::new(0);
static CO_UNINIT: AtomicU64 = AtomicU64::new(0);
static CO_CREATE: AtomicU64 = AtomicU64::new(0);
static CO_TASK_MEM_FREE: AtomicU64 = AtomicU64::new(0);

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

/// `IUnknown::Release` on `o` (0: nothing).
pub fn release(o: u64) {
    if o != 0 {
        call1(nt_types::wide(field!(vtbl::<IUnknownVtbl>(o), IUnknownVtbl.release).read()), o);
    }
}

/// This thread's MTA and a device enumerator.
pub fn init() -> Result<u64, u32> {
    if CO_INIT.load(Ordering::Acquire) == 0 {
        CO_UNINIT.store(proc("combase.dll", c"CoUninitialize"), Ordering::Release);
        CO_CREATE.store(proc("combase.dll", c"CoCreateInstance"), Ordering::Release);
        CO_TASK_MEM_FREE.store(proc("combase.dll", c"CoTaskMemFree"), Ordering::Release);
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
        uninit(0);
        return Err(if h == hr::S_OK { hr::E_FAIL } else { h });
    }
    Ok(e)
}

/// Release the enumerator and leave the MTA.
pub fn uninit(enumerator: u64) {
    release(enumerator);
    let f = CO_UNINIT.load(Ordering::Acquire);
    if f != 0 {
        ptr::call0(f);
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
        let f = CO_TASK_MEM_FREE.load(Ordering::Acquire);
        if f != 0 {
            call1(f, block);
        }
    }
}

pub type CoTaskBlock = Block<CoTaskMem>;

/// A client on the default render endpoint (eConsole; minwine has one
/// default for every role, D480): GetDefaultAudioEndpoint, then Activate.
/// The client stays on that endpoint (inferred: Windows' DirectSound
/// device object does not follow a later default change).
pub fn activate_default(enumerator: u64) -> Result<u64, u32> {
    let mut dev = 0u64;
    let get_default =
        field!(vtbl::<IMMDeviceEnumeratorVtbl>(enumerator), IMMDeviceEnumeratorVtbl.get_default_audio_endpoint).read();
    let h = call4(nt_types::wide(get_default), enumerator, E_RENDER, E_CONSOLE, ptr::addr_of(&mut dev)) as u32;
    if h != hr::S_OK || dev == 0 {
        return Err(if h == hr::S_OK { hr::E_FAIL } else { h });
    }
    let mut c = 0u64;
    let activate = field!(vtbl::<IMMDeviceVtbl>(dev), IMMDeviceVtbl.activate).read();
    let h =
        call5(nt_types::wide(activate), dev, guid_at(&g::IID_IAUDIOCLIENT), CLSCTX_ALL, 0, ptr::addr_of(&mut c)) as u32;
    release(dev);
    if h == hr::S_OK && c != 0 { Ok(c) } else { Err(if h == hr::S_OK { hr::E_FAIL } else { h }) }
}
