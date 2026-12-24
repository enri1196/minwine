//! Our avrt.dll (M10 target program, D770): a thread's association with a
//! Multimedia Class Scheduler Service task, as `xaudio2_9redist.dll`
//! makes one for its audio thread.
//!
//! minwine has no MMCSS: an association is recorded and answered, but the
//! thread's scheduling does not change (a limit of minwine's). The task
//! names are the subkeys of Windows' `SystemProfile\Tasks` key (observed,
//! native run 48516471360; minwine's registry seeds the same keys, D778);
//! another name is `ERROR_INVALID_TASK_NAME` (Learn).

#![no_std]
#![allow(non_snake_case)]

use guest_common::ptr::{self, GuestPtr};
use guest_common::sync::SpinLock;
use nt_types::{Ptr, SPtr};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

// Export each function at its `exports.def` ordinal: rustc would export a
// `#[no_mangle]` function at an ordinal of its own choosing, so each export
// is an assembly label that jumps to the Rust function (as xinput1_4's,
// D453).
guest_common::own_entry! {
    AvRevertMmThreadCharacteristics,
    AvSetMmThreadCharacteristicsA,
    AvSetMmThreadCharacteristicsW,
    AvSetMmThreadPriority,
}

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INVALID_TASK_NAME: u32 = 1550;

/// `AVRT_PRIORITY_VERYLOW` (-2) to `AVRT_PRIORITY_CRITICAL` (2).
const PRIORITIES: core::ops::RangeInclusive<i32> = -2..=2;

/// The default task names, compared without case.
const TASKS: [&[u8]; 8] = [
    b"Audio",
    b"Capture",
    b"DisplayPostProcessing",
    b"Distribution",
    b"Games",
    b"Playback",
    b"Pro Audio",
    b"Window Manager",
];

const SLOTS: usize = 256;

/// The live associations: a handle is the address of its marker.
static MARKERS: [u64; SLOTS] = [0; SLOTS];
static LIVE: SpinLock<[bool; SLOTS]> = SpinLock::new([false; SLOTS]);

fn fail<T>(error: u32, value: T) -> T {
    ptr::set_last_error(error);
    value
}

fn slot_of(h: u64) -> Option<usize> {
    let base = MARKERS.as_ptr() as u64;
    if h < base || !(h - base).is_multiple_of(8) || (h - base) / 8 >= SLOTS as u64 {
        return None;
    }
    let i = ((h - base) / 8) as usize;
    LIVE.lock()[i].then_some(i)
}

/// The task the NUL-terminated name at `name` (units of `unit` bytes)
/// names: its index in [`TASKS`].
fn task(name: u64, unit: u64) -> Option<usize> {
    if name == 0 {
        return None;
    }
    let ch = |i: u64| {
        if unit == 1 {
            u32::from(GuestPtr::<u8>::new(name).add(i as usize).read())
        } else {
            u32::from(GuestPtr::<u16>::new(name).add(i as usize).read())
        }
    };
    TASKS.iter().position(|t| {
        t.iter().enumerate().all(|(i, &b)| {
            let c = ch(i as u64);
            c < 0x80 && (c as u8).eq_ignore_ascii_case(&b)
        }) && ch(t.len() as u64) == 0
    })
}

fn set(name: u64, unit: u64, index: u64) -> u64 {
    if index == 0 {
        return fail(ERROR_INVALID_PARAMETER, 0);
    }
    let Some(t) = task(name, unit) else { return fail(ERROR_INVALID_TASK_NAME, 0) };
    let mut live = LIVE.lock();
    let Some(i) = live.iter().position(|&l| !l) else {
        return fail(ERROR_NOT_ENOUGH_MEMORY, 0);
    };
    live[i] = true;
    // Learn: zero on the first call; the task's index after.
    ptr::write_u32(index, t as u32 + 1);
    (&raw const MARKERS[i]) as u64
}

/// `HANDLE AvSetMmThreadCharacteristicsA(LPCSTR TaskName, LPDWORD
/// TaskIndex)`: an association handle; NULL on failure.
pub extern "system" fn AvSetMmThreadCharacteristicsA(name: Ptr, index: Ptr) -> u64 {
    let name = nt_types::wide(name);
    let index = nt_types::wide(index);
    set(name, 1, index)
}

/// `HANDLE AvSetMmThreadCharacteristicsW(LPCWSTR TaskName, LPDWORD
/// TaskIndex)`.
pub extern "system" fn AvSetMmThreadCharacteristicsW(name: Ptr, index: Ptr) -> u64 {
    let name = nt_types::wide(name);
    let index = nt_types::wide(index);
    set(name, 2, index)
}

/// `BOOL AvSetMmThreadPriority(HANDLE AvrtHandle, AVRT_PRIORITY
/// Priority)`: a priority outside the enumeration is
/// `ERROR_INVALID_PARAMETER`.
pub extern "system" fn AvSetMmThreadPriority(h: SPtr, priority: i32) -> u32 {
    let h = nt_types::wide_s(h);
    if slot_of(h).is_none() {
        return fail(ERROR_INVALID_HANDLE, 0);
    }
    if !PRIORITIES.contains(&priority) {
        return fail(ERROR_INVALID_PARAMETER, 0);
    }
    1
}

/// `BOOL AvRevertMmThreadCharacteristics(HANDLE AvrtHandle)`: the
/// association ends.
pub extern "system" fn AvRevertMmThreadCharacteristics(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    let Some(i) = slot_of(h) else { return fail(ERROR_INVALID_HANDLE, 0) };
    LIVE.lock()[i] = false;
    1
}
