//! `timeGetTime`, `timeGetSystemTime`, `timeGetDevCaps`, the period
//! requests and `mmsystemGetVersion` (D502 items 2 to 4, D505 items 5 and
//! 6). The answers are `crates/winmm`'s.

use guest_common::field;
use mm::code::TIMERR_NOERROR;
use mm::period::{Periods, Refused, Request};
use mm::time as t;
use nt_types::abi::{MmTime, TimeCaps};

use crate::base;
use crate::imports as k;
use crate::ptr::{self, GuestPtr, Locked};

/// The period counts (made at attach), under their SRW lock.
static PERIODS: Locked<Periods> = Locked::new();

/// Make the period table (at attach); false without memory.
pub fn init() -> bool {
    PERIODS.init(Periods::new())
}

/// `timeGetTime`: interrupt time in ms, a DWORD (D502 item 3).
pub fn get_time() -> u32 {
    t::milliseconds(base::now())
}

/// `timeGetSystemTime(LPMMTIME pmmt, UINT cbmmt)`: `wType`, then `u.ms`,
/// each on its own; the union's last 4 bytes stay as they were.
pub fn get_system_time(mmt: u64, size: u32) -> u32 {
    match t::system_time(mmt == 0, size) {
        Ok(()) => {
            let p = GuestPtr::<MmTime>::new(mmt);
            field!(p, MmTime.kind).write(t::TIME_MS);
            field!(p, MmTime.value).write(get_time());
            t::SYSTEM_TIME_OK
        }
        Err(e) => e,
    }
}

/// `timeGetDevCaps(LPTIMECAPS ptc, UINT cbtc)`: `wPeriodMin`, then
/// `wPeriodMax`.
pub fn get_dev_caps(caps: u64, size: u32) -> u32 {
    match t::dev_caps(caps == 0, size) {
        Ok((min, max)) => {
            let p = GuestPtr::<TimeCaps>::new(caps);
            field!(p, TimeCaps.period_min).write(min);
            field!(p, TimeCaps.period_max).write(max);
            t::DEV_CAPS_OK
        }
        Err(e) => e,
    }
}

/// `timeBeginPeriod` (`begin`) or `timeEndPeriod`: the count changes and
/// the resolution request follows the smallest held value, both under the
/// period lock, so concurrent calls reach `NtSetTimerResolution` in order.
pub fn period(begin: bool, value: u32) -> u32 {
    PERIODS.with(|p| {
        let r = if begin { p.begin(value) } else { p.end(value) };
        match r {
            Ok(req) => {
                let mut current = 0u32;
                match req {
                    Request::Keep => {}
                    Request::Set(v) => {
                        k::NtSetTimerResolution(v, 1, ptr::addr_of(&mut current));
                    }
                    Request::Release => {
                        k::NtSetTimerResolution(0, 0, ptr::addr_of(&mut current));
                    }
                }
                TIMERR_NOERROR
            }
            Err(e) => {
                if e == Refused::TooMany {
                    base::once(2, &[b"winmm: 64 period values are held; timeBeginPeriod refused (D505)"]);
                }
                e.code()
            }
        }
    })
}

/// `mmsystemGetVersion` (D505 item 6).
pub fn version() -> u32 {
    t::MMSYSTEM_VERSION
}
