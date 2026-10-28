//! msvcrt's lock table (D118): `_lock(n)` and `_unlock(n)` enter and leave
//! the `n`th of [`COUNT`] critical sections, which are recursive, as
//! Windows' are. Startup code uses them around its own tables (mingw's
//! `_onexit` takes [`EXIT_LOCK1`]). A number outside the table is a
//! runtime error R6017 ("unexpected multithread lock error"), never an
//! access past the table.

use core::sync::atomic::AtomicU64;

use crate::imports::{
    RtlDeleteCriticalSection, RtlEnterCriticalSection, RtlInitializeCriticalSection, RtlLeaveCriticalSection,
};

/// Entries in the table: msvcrt's 28 named locks and its 20 stream locks.
pub const COUNT: usize = 48;
/// `_EXIT_LOCK1`, which guards the onexit tables.
pub const EXIT_LOCK1: i32 = 8;
/// `_RT_LOCK`: R6017.
const RT_LOCK: i32 = 17;

/// `RTL_CRITICAL_SECTION` is 40 bytes on x64.
const CS_WORDS: usize = 5;

static TABLE: [[AtomicU64; CS_WORDS]; COUNT] = [const { [const { AtomicU64::new(0) }; CS_WORDS] }; COUNT];

fn section(n: usize) -> u64 {
    TABLE[n].as_ptr() as u64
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
