//! `timeBeginPeriod` and `timeEndPeriod`: a count per period value, and
//! the one timer resolution request the smallest held value keeps (D502
//! item 2, D505 item 5). Every value from 1 is accepted, past
//! `wPeriodMax` too, as Windows answers (D509 item 3).

use crate::code::TIMERR_NOCANDO;
use crate::time::TICKS_PER_MS;

/// Distinct period values held at once.
pub const MAX_VALUES: usize = 64;

/// Why a begin or an end answers `TIMERR_NOCANDO`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The value 0: Windows accepts every other one, past `wPeriodMax`
    /// too, although the pages document a refusal "out of range" (native
    /// runs r1 to r3 `period-*-max+1`, `period-*-ffffffff`; D509 item 3).
    OutOfRange,
    /// An end with no begin of that value left (r1 to r3
    /// `period-end-1-unmatched`, `period-end-7-never`; D509 item 1).
    NotBegun,
    /// A 65th distinct value, or a count at `u32::MAX` (logged once).
    TooMany,
}

impl Refused {
    /// The `MMRESULT`: always `TIMERR_NOCANDO`.
    pub fn code(self) -> u32 {
        TIMERR_NOCANDO
    }
}

/// What the call must do with `NtSetTimerResolution` afterwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// The smallest held value did not change.
    Keep,
    /// Ask for this resolution (100 ns units), replacing any earlier
    /// request (D345: one per process).
    Set(u32),
    /// The last count went: release the request.
    Release,
}

/// The resolution `NtSetTimerResolution` is asked for while `period` ms is
/// the smallest held value: `period × 10,000`, saturated to 32 bits.
pub fn resolution(period: u32) -> u32 {
    (u64::from(period) * TICKS_PER_MS).min(u64::from(u32::MAX)) as u32
}

/// The counts of the process.
#[derive(Clone, Debug)]
pub struct Periods {
    /// (value, count); a count of 0 is a free entry.
    held: [(u32, u32); MAX_VALUES],
}

impl Default for Periods {
    fn default() -> Self {
        Self::new()
    }
}

impl Periods {
    pub const fn new() -> Periods {
        Periods { held: [(0, 0); MAX_VALUES] }
    }

    /// The count of `period`.
    pub fn count(&self, period: u32) -> u32 {
        self.held.iter().find(|&&(v, c)| c != 0 && v == period).map_or(0, |&(_, c)| c)
    }

    /// The smallest held value.
    pub fn smallest(&self) -> Option<u32> {
        self.held.iter().filter(|&&(_, c)| c != 0).map(|&(v, _)| v).min()
    }

    fn request(before: Option<u32>, after: Option<u32>) -> Request {
        match after {
            _ if after == before => Request::Keep,
            Some(p) => Request::Set(resolution(p)),
            None => Request::Release,
        }
    }

    /// `timeBeginPeriod(period)`.
    pub fn begin(&mut self, period: u32) -> Result<Request, Refused> {
        if period == 0 {
            return Err(Refused::OutOfRange);
        }
        let before = self.smallest();
        if let Some(e) = self.held.iter_mut().find(|e| e.1 != 0 && e.0 == period) {
            e.1 = e.1.checked_add(1).ok_or(Refused::TooMany)?;
        } else {
            let free = self.held.iter_mut().find(|e| e.1 == 0).ok_or(Refused::TooMany)?;
            *free = (period, 1);
        }
        Ok(Self::request(before, self.smallest()))
    }

    /// `timeEndPeriod(period)`.
    pub fn end(&mut self, period: u32) -> Result<Request, Refused> {
        if period == 0 {
            return Err(Refused::OutOfRange);
        }
        let before = self.smallest();
        let e = self.held.iter_mut().find(|e| e.1 != 0 && e.0 == period).ok_or(Refused::NotBegun)?;
        e.1 -= 1;
        Ok(Self::request(before, self.smallest()))
    }
}
