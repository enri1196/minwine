//! The shared helpers: the clock, the address waits, the functions found at
//! run time and the log.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use guest_common::log::Once;
pub use guest_common::log::log;

use crate::handle::HModule;
use crate::imports as k;
use crate::ptr::{self, GuestFn, GuestPtr, Signature};

/// The interrupt time: 100 ns units from process start (D53, D109).
pub fn now() -> u64 {
    k::RtlGetInterruptTimePrecise(GuestPtr::null())
}

/// Wait while `word` holds `seen`, or until a wake that came for nothing:
/// the caller looks again.
pub fn wait_on(word: &AtomicU32, mut seen: u32) {
    let word = GuestPtr::new(word.as_ptr() as u64);
    k::RtlWaitOnAddress(word, GuestPtr::of(&mut seen), 4, GuestPtr::null());
}

/// Wake every thread that [`wait_on`] has waiting for `word`.
pub fn wake_all(word: &AtomicU32) {
    k::RtlWakeAddressAll(GuestPtr::new(word.as_ptr() as u64));
}

/// The address of `dll`'s export `name`, loading the DLL (0 when either is
/// missing).
pub fn proc(dll: &str, name: &core::ffi::CStr) -> u64 {
    let mut wide = [0u16; 24];
    for (d, s) in wide.iter_mut().zip(dll.bytes()) {
        *d = u16::from(s);
    }
    let module = HModule::from_wide(k::LoadLibraryW(ptr::units(&wide)));
    if module.is_null() { 0 } else { k::GetProcAddress(module, GuestPtr::new(name.as_ptr() as u64)) }
}

/// The function whose address `at` keeps, once [`proc`] found it.
pub fn found<F: Signature>(at: &AtomicU64) -> Option<GuestFn<F>> {
    match at.load(Ordering::Acquire) {
        0 => None,
        addr => Some(GuestFn::new(addr)),
    }
}

/// `GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS`.
const PIN_FROM_ADDRESS: u32 = 0x1 | 0x4;

/// Keep winmm loaded for the rest of the process: code at `code`, a function
/// of its own, may run on a thread (D505 item 3).
pub fn pin(code: u64) {
    let mut module = HModule::NULL;
    k::GetModuleHandleExW(PIN_FROM_ADDRESS, code, GuestPtr::of(&mut module));
}

/// Lines already written: 1 a full timer table, 2 too many period values,
/// 4 the timer thread's failure; waveOut's (D513): 8 the worker's failure,
/// 16 no COM, 32 ACM, 64 a format beyond the audio service, 128 too many
/// streams, 256 the playback rate, 512 too many endpoints; PlaySound's
/// (D518): 1024 ACM, 2048 a format beyond the audio service, 4096
/// `SND_SYSTEM`, 8192 its thread's failure; 16384 waveIn, 32768 MCI
/// (D1189).
static NOTED: Once = Once::new();

/// Log `parts` once per process under `bit`.
pub fn once(bit: u32, parts: &[&[u8]]) {
    NOTED.log(bit.into(), parts);
}
