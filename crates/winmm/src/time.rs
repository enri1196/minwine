//! `timeGetTime` and the answers of `timeGetDevCaps`,
//! `timeGetSystemTime` and `mmsystemGetVersion` (D502 items 3 and 4,
//! D505 item 6).

use crate::code::{MMSYSERR_NOERROR, TIMERR_NOCANDO, TIMERR_NOERROR, TIMERR_STRUCT};

/// Interrupt time counts 100 ns units (D53).
pub const TICKS_PER_MS: u64 = 10_000;

/// `TIMECAPS.wPeriodMin`: the smallest period and delay, in ms.
pub const PERIOD_MIN: u32 = 1;
/// `TIMECAPS.wPeriodMax`: the largest period and delay, in ms.
pub const PERIOD_MAX: u32 = 1_000_000;

/// `sizeof(TIMECAPS)`: two `UINT`s.
pub const TIMECAPS_SIZE: u32 = 8;
/// `sizeof(MMTIME)`: a `UINT` and an 8-byte union (`mmsyscom.h` packs it
/// to 1).
pub const MMTIME_SIZE: u32 = 12;
/// `MMTIME.wType` for milliseconds.
pub const TIME_MS: u32 = 1;

/// `mmsystemGetVersion`: 3.10, the Windows 3.1 multimedia extensions'
/// version (undocumented; to check, `mmsystem-version`).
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

/// Is `ms` within `timeGetDevCaps`' range (a period or an event delay)?
pub fn in_range(ms: u32) -> bool {
    (PERIOD_MIN..=PERIOD_MAX).contains(&ms)
}

/// `timeGetDevCaps`: the two values to write into the first 8 bytes, or
/// the error. `TIMERR_NOCANDO` for a NULL pointer (documented) or a size
/// below `TIMECAPS` (documented as "invalid"; what counts as invalid is to
/// check, `timecaps-<size>`).
pub fn dev_caps(null: bool, size: u32) -> Result<(u32, u32), u32> {
    if null || size < TIMECAPS_SIZE {
        return Err(TIMERR_NOCANDO);
    }
    Ok((PERIOD_MIN, PERIOD_MAX))
}

/// What `timeGetDevCaps` returns when [`dev_caps`] gave values.
pub const DEV_CAPS_OK: u32 = MMSYSERR_NOERROR;

/// `timeGetSystemTime`: `Ok` to write `TIME_MS` and the milliseconds, or
/// the error. A size below `MMTIME` is `TIMERR_STRUCT`, then a NULL
/// pointer `TIMERR_NOCANDO` (both to check, `systime-*`).
pub fn system_time(null: bool, size: u32) -> Result<(), u32> {
    if size < MMTIME_SIZE {
        return Err(TIMERR_STRUCT);
    }
    if null {
        return Err(TIMERR_NOCANDO);
    }
    Ok(())
}

/// What `timeGetSystemTime` returns when [`system_time`] allowed the write.
pub const SYSTEM_TIME_OK: u32 = TIMERR_NOERROR;
