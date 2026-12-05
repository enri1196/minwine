//! `timeGetTime` and the answers of `timeGetDevCaps`,
//! `timeGetSystemTime` and `mmsystemGetVersion` (D502 items 3 and 4,
//! D505 item 6).

use core::mem::size_of;

use nt_types::abi::{MmTime, TimeCaps};

use crate::code::{MMSYSERR_NOERROR, TIMERR_NOCANDO, TIMERR_NOERROR, TIMERR_STRUCT};

/// Interrupt time counts 100 ns units (D53).
pub const TICKS_PER_MS: u64 = 10_000;

/// `TIMECAPS.wPeriodMin`: the smallest period and delay, in ms.
pub const PERIOD_MIN: u32 = 1;
/// `TIMECAPS.wPeriodMax`: the largest period and delay, in ms.
pub const PERIOD_MAX: u32 = 1_000_000;

/// `sizeof(TIMECAPS)`: two `UINT`s ([`TimeCaps`]).
pub const TIMECAPS_SIZE: u32 = size_of::<TimeCaps>() as u32;
/// `sizeof(MMTIME)`: a `UINT` and an 8-byte union, packed to 1
/// ([`MmTime`], 12); `timeGetSystemTime` and `waveOutGetPosition` check it.
pub const MMTIME_SIZE: u32 = size_of::<MmTime>() as u32;
/// `MMTIME.wType` for milliseconds.
pub const TIME_MS: u32 = 1;

/// `mmsystemGetVersion`: 3.10, the Windows 3.1 multimedia extensions'
/// version (undocumented; Windows' answer in native runs r1 to r3,
/// `mmsystem-version`, D509 item 1).
pub const MMSYSTEM_VERSION: u32 = 0x030A;

/// `timeGetTime` from the interrupt time: milliseconds from process start,
/// truncated, in DWORD arithmetic (it wraps every 2^32 ms).
pub fn milliseconds(interrupt_time: u64) -> u32 {
    (interrupt_time / TICKS_PER_MS) as u32
}

/// The milliseconds from `earlier` to `later`, two `timeGetTime` values, as
/// Microsoft advises computing them: their DWORD difference, right across
/// the wrap.
pub fn elapsed(earlier: u32, later: u32) -> u32 {
    later.wrapping_sub(earlier)
}

/// Is `ms` within `timeGetDevCaps`' range? An event delay must be
/// (documented); a period request need only be non-zero (`period`, D509
/// item 3).
pub fn in_range(ms: u32) -> bool {
    (PERIOD_MIN..=PERIOD_MAX).contains(&ms)
}

/// `timeGetDevCaps`: the two values to write into the first 8 bytes, or
/// the error. `TIMERR_NOCANDO` for a NULL pointer (documented) or a size
/// below `TIMECAPS` (native runs r1 to r3 `timecaps-<size>`, D509 item 1).
pub fn dev_caps(null: bool, size: u32) -> Result<(u32, u32), u32> {
    if null || size < TIMECAPS_SIZE {
        return Err(TIMERR_NOCANDO);
    }
    Ok((PERIOD_MIN, PERIOD_MAX))
}

/// What `timeGetDevCaps` returns when [`dev_caps`] gave values.
pub const DEV_CAPS_OK: u32 = MMSYSERR_NOERROR;

/// `timeGetSystemTime`: `Ok` to write `TIME_MS` and the milliseconds, or
/// the error: a size below `MMTIME` or a NULL pointer is `TIMERR_STRUCT`,
/// as Windows answers both (native runs r1 to r3 `systime-*`, D509 items 1
/// and 2).
pub fn system_time(null: bool, size: u32) -> Result<(), u32> {
    if size < MMTIME_SIZE || null {
        return Err(TIMERR_STRUCT);
    }
    Ok(())
}

/// What `timeGetSystemTime` returns when [`system_time`] allowed the write.
pub const SYSTEM_TIME_OK: u32 = TIMERR_NOERROR;
