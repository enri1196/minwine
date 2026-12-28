//! msvcrt's lock table (D118): `_lock(n)` and `_unlock(n)` enter and leave
//! the `n`th of [`COUNT`] critical sections, which are recursive, as
//! Windows' are. Startup code uses them around its own tables (mingw's
//! `_onexit` takes [`EXIT_LOCK1`]). A number outside the table is a
//! runtime error R6017 ("unexpected multithread lock error"), never an
//! access past the table.

use crt_text::lock::Held;
use guest_common::ptr::GuestPtr;
use guest_common::sync::CriticalSectionStorage;
use nt_types::abi::RtlCriticalSection;

use crate::imports::{
    RtlDeleteCriticalSection, RtlEnterCriticalSection, RtlInitializeCriticalSection, RtlLeaveCriticalSection,
};

/// Entries in the table: msvcrt's 28 named locks and its 20 stream locks.
pub const COUNT: usize = 48;
/// `_EXIT_LOCK1`, which guards the onexit tables.
pub const EXIT_LOCK1: usize = 8;
/// `_ENV_LOCK`, around the environment.
pub const ENV_LOCK: usize = 7;
/// `_TIME_LOCK`, around the time zone (the number is from memory of the C
/// runtime's sources, inferred).
pub const TIME_LOCK: usize = 6;
/// `_IOB_SCAN_LOCK`, for making a stream, `_OSFHND_LOCK`, for giving a
/// descriptor out, and `_SETLOCALE_LOCK`, for changing the locale (the numbers
/// inferred as [`TIME_LOCK`]'s).
pub const IOB_SCAN_LOCK: usize = 1;
pub const OSFHND_LOCK: usize = 11;
pub const SETLOCALE_LOCK: usize = 12;
/// `_RT_LOCK`: R6017.
const RT_LOCK: i32 = 17;

static TABLE: [CriticalSectionStorage; COUNT] = [const { CriticalSectionStorage::new() }; COUNT];

/// The `n`th section, for a guard on it.
pub fn entry(n: usize) -> &'static CriticalSectionStorage {
    &TABLE[n]
}

/// Wait for the `n`th section and hold it.
pub fn hold(n: usize) -> Held {
    crt_text::lock::hold(entry(n))
}

/// What `f` answers, with the `n`th section held: [`crt_text::lock::holding`].
pub fn holding<R>(n: usize, f: impl FnOnce() -> R) -> R {
    crt_text::lock::holding(entry(n), f)
}

fn section(n: usize) -> GuestPtr<RtlCriticalSection> {
    entry(n).ptr()
}

/// Called from `DLL_PROCESS_ATTACH`: every section, or none (the ones
/// already made are deleted again).
pub fn init() -> bool {
    for n in 0..COUNT {
        if RtlInitializeCriticalSection(section(n)) != 0 {
            (0..n).for_each(|k| {
                RtlDeleteCriticalSection(section(k));
            });
            return false;
        }
    }
    true
}

/// Undo [`init`] when a later part of the attach fails.
pub fn rollback() {
    for n in 0..COUNT {
        RtlDeleteCriticalSection(section(n));
    }
}

fn index(n: i32) -> usize {
    match usize::try_from(n) {
        Ok(i) if i < COUNT => i,
        _ => crate::exit::_amsg_exit(RT_LOCK),
    }
}

/// `void _lock(int locknum)`
#[unsafe(no_mangle)]
pub extern "C" fn _lock(locknum: i32) {
    RtlEnterCriticalSection(section(index(locknum)));
}

/// `void _unlock(int locknum)`
#[unsafe(no_mangle)]
pub extern "C" fn _unlock(locknum: i32) {
    RtlLeaveCriticalSection(section(index(locknum)));
}
