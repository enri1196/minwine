//! winmm's pure logic (M9 Task 33, D502, D505).
//!
//! `no_std`, no allocator, no dependency, no `unsafe`: `guest-dlls/winmm`
//! reads the clock, copies values in and out of guest memory and runs the
//! callbacks, and asks this crate what to answer. The pieces:
//!
//! - [`code`]: the `MMRESULT` values the time functions return;
//! - [`time`]: `timeGetTime`'s milliseconds and DWORD arithmetic,
//!   `timeGetDevCaps`', `timeGetSystemTime`'s and `mmsystemGetVersion`'s
//!   answers (D502 item 3 and 4, D505 item 6);
//! - [`period`]: `timeBeginPeriod`/`timeEndPeriod`'s counts per value and
//!   the timer resolution request they hold (D502 item 2, D505 item 5);
//! - [`timer`]: `timeSetEvent`'s argument checks and the timer table:
//!   64-bit deadlines in interrupt time, periods on a grid that does not
//!   drift, D253's overdue rule, one-shot lifetime, kills and their waits,
//!   IDs (D502 item 1, D505 items 3 and 4).
//!
//! What Microsoft's documentation leaves open is marked "to check" in D502
//! and D505, with the probe line (D503) that settles it.

#![no_std]

pub mod code;
pub mod period;
pub mod time;
pub mod timer;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod timer_tests;
