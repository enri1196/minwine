//! Our winmm.dll (M9 Task 33, D499 to D505): the time functions and
//! `mmsystemGetVersion`. waveOut, the MIDI answers and PlaySound come in
//! later slices (D499, D500, D504).
//!
//! - [`time`]: `timeGetTime`, `timeGetSystemTime`, `timeGetDevCaps`, the
//!   period requests and `mmsystemGetVersion` (D502 items 2 to 4, D505
//!   items 5 and 6);
//! - [`timer`]: `timeSetEvent`, `timeKillEvent` and the timer thread (D502
//!   item 1, D505 items 3 and 4);
//! - [`base`]: the heap, the locks, the clock and the log.
//!
//! The logic that can be tested on the host is in `crates/winmm`.

#![no_std]
#![allow(non_snake_case)]

pub mod base;
mod imports;
pub mod ptr;
pub mod time;
pub mod timer;

const DLL_PROCESS_ATTACH: u32 = 1;

/// The tables, made once at process attach; FALSE without memory.
extern "system" fn dll_main(_instance: u64, reason: u32, _reserved: u64) -> u32 {
    if reason != DLL_PROCESS_ATTACH {
        return 1;
    }
    u32::from(time::init() && timer::init())
}

guest_common::dll_entry!(dll_main);

/// `DWORD timeGetTime(void)`.
#[unsafe(no_mangle)]
pub extern "system" fn timeGetTime() -> u32 {
    time::get_time()
}

/// `MMRESULT timeGetSystemTime(LPMMTIME pmmt, UINT cbmmt)`.
#[unsafe(no_mangle)]
pub extern "system" fn timeGetSystemTime(mmt: u64, size: u32) -> u32 {
    time::get_system_time(mmt, size)
}

/// `MMRESULT timeGetDevCaps(LPTIMECAPS ptc, UINT cbtc)`.
#[unsafe(no_mangle)]
pub extern "system" fn timeGetDevCaps(caps: u64, size: u32) -> u32 {
    time::get_dev_caps(caps, size)
}

/// `MMRESULT timeBeginPeriod(UINT uPeriod)`.
#[unsafe(no_mangle)]
pub extern "system" fn timeBeginPeriod(period: u32) -> u32 {
    time::period(true, period)
}

/// `MMRESULT timeEndPeriod(UINT uPeriod)`.
#[unsafe(no_mangle)]
pub extern "system" fn timeEndPeriod(period: u32) -> u32 {
    time::period(false, period)
}

/// `MMRESULT timeSetEvent(UINT uDelay, UINT uResolution, LPTIMECALLBACK
/// lpTimeProc, DWORD_PTR dwUser, UINT fuEvent)`: the event's ID or NULL.
#[unsafe(no_mangle)]
pub extern "system" fn timeSetEvent(delay: u32, resolution: u32, proc: u64, user: u64, flags: u32) -> u32 {
    timer::set_event(delay, resolution, proc, user, flags)
}

/// `MMRESULT timeKillEvent(UINT uTimerID)`.
#[unsafe(no_mangle)]
pub extern "system" fn timeKillEvent(id: u32) -> u32 {
    timer::kill_event(id)
}

/// `UINT mmsystemGetVersion(void)`.
#[unsafe(no_mangle)]
pub extern "system" fn mmsystemGetVersion() -> u32 {
    time::version()
}
