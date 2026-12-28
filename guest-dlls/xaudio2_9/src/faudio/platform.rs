//! What FAudio asks of its platform (D550 item 4, D1421): its functions for
//! mutexes, the output device, the log, and C's for memory.
//!
//! No device is opened and no thread is made: the engine's own thread runs the
//! passes into its WASAPI client ([`crate::engine`]), and [`init`] only
//! answers the format and the length of a pass.

use nt_types::Ptr;
use nt_types::abi::WaveFormatExtensible;
use xaudio2::hr::XAUDIO2_E_INVALID_CALL;
use xaudio2::mix;

use super::{Audio, imports};
use crate::base;
use crate::imports::{self as k, HeapBlock, SpinLock};
use crate::ptr::{GuestPtr, fill, read_u8};

/// Has [`add_ref`] chosen FAudio's functions?
static CHOSEN: SpinLock<bool> = SpinLock::new(false);

/// An engine is made: FAudio's functions for this processor, chosen once in
/// the process and from what this DLL is compiled for (D755), before any
/// engine has a voice.
pub extern "C" fn add_ref() {
    let mut chosen = CHOSEN.lock();
    if !*chosen {
        imports::FAudio_INTERNAL_InitSIMDFunctions(1, 0);
        *chosen = true;
    }
}

/// An engine is gone.
pub extern "C" fn release() {}

/// The mastering voice's output: the 32-bit float format of its channels and
/// rate, the frames of a pass, and a device that is not NULL, which is only a
/// mark (the engine itself).
pub extern "C" fn init(
    audio: GuestPtr<Audio>,
    flags: u32,
    _device_index: u32,
    format: GuestPtr<WaveFormatExtensible>,
    update_size: GuestPtr<u32>,
    device: GuestPtr<GuestPtr<Audio>>,
) {
    let asked = format.read().format;
    let (channels, rate) = (asked.channels, asked.samples_per_sec);
    format.write(mix::float_format(channels, rate));
    update_size.write(mix::quantum(rate, flags));
    device.write(audio);
}

/// The mastering voice is gone.
pub extern "C" fn quit(_device: GuestPtr<Audio>) {}

/// Never called: the mastering voice is made with its channels, its rate and
/// device 0, and FAudio asks for the devices only without them.
pub extern "C" fn device_count() -> u32 {
    base::log(&[b"xaudio2: FAudio asked for the number of devices (a minwine bug: D550 item 2)"]);
    0
}

/// Never called, as [`device_count`].
pub extern "C" fn device_details(_index: u32, _details: GuestPtr<u8>) -> u32 {
    base::log(&[b"xaudio2: FAudio asked for a device's details (a minwine bug: D550 item 2)"]);
    XAUDIO2_E_INVALID_CALL
}

const SECTION: u64 = size_of::<guest_common::nt_types::abi::RtlCriticalSection>() as u64;

/// A critical section, which its owner may take again, as FAudio needs; NULL
/// without memory.
pub extern "C" fn create_mutex() -> GuestPtr<u8> {
    let Some(section) = HeapBlock::new_zeroed(SECTION) else { return GuestPtr::null() };
    k::RtlInitializeCriticalSection(section.addr());
    GuestPtr::new(section.into_raw())
}

pub extern "C" fn destroy_mutex(mutex: GuestPtr<u8>) {
    if let Some(section) = HeapBlock::from_raw(mutex.addr()) {
        k::RtlDeleteCriticalSection(section.addr());
    }
}

pub extern "C" fn lock_mutex(mutex: GuestPtr<u8>) {
    if !mutex.is_null() {
        k::RtlEnterCriticalSection(mutex.addr());
    }
}

pub extern "C" fn unlock_mutex(mutex: GuestPtr<u8>) {
    if !mutex.is_null() {
        k::RtlLeaveCriticalSection(mutex.addr());
    }
}

/// The most characters of a message that are written.
const MAX_MESSAGE: usize = 256;

/// A message of FAudio's (a failed assertion's).
pub extern "C" fn log(message: GuestPtr<u8>) {
    let mut text = [0u8; MAX_MESSAGE];
    let mut n = 0;
    while n < text.len() {
        let c = read_u8(message.addr() + n as u64);
        if c == 0 {
            break;
        }
        text[n] = c;
        n += 1;
    }
    base::log(&[b"xaudio2: FAudio: ", &text[..n]]);
}

// ------------------------------------------------------------ memory

pub extern "C" fn malloc(bytes: Ptr) -> GuestPtr<u8> {
    HeapBlock::new(nt_types::wide(bytes)).map_or(GuestPtr::null(), |b| GuestPtr::new(b.into_raw()))
}

pub extern "C" fn calloc(count: Ptr, size: Ptr) -> GuestPtr<u8> {
    let Some(bytes) = count.checked_mul(size) else { return GuestPtr::null() };
    let block = malloc(bytes);
    if !block.is_null() {
        fill(block.addr(), nt_types::wide(bytes), 0);
    }
    block
}

pub extern "C" fn realloc(block: GuestPtr<u8>, bytes: Ptr) -> GuestPtr<u8> {
    let Some(mut old) = HeapBlock::from_raw(block.addr()) else { return malloc(bytes) };
    let moved = old.reallocate(0, nt_types::wide(bytes));
    // Without memory the block stays, and stays FAudio's.
    let raw = old.into_raw();
    if moved { GuestPtr::new(raw) } else { GuestPtr::null() }
}

pub extern "C" fn free(block: GuestPtr<u8>) {
    drop(HeapBlock::from_raw(block.addr()));
}
