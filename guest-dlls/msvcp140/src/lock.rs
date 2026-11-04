//! `std::_Lockit` (`yvals.h`): the library's nested locks (D169). Eight
//! recursive locks, one per kind, initialized at process attach.

use core::sync::atomic::AtomicU64;

use guest_common::ptr::{read_u32, write_u32};
use nt_types::NtStatus;

use crate::imports;

const KINDS: usize = 8;
/// `RTL_CRITICAL_SECTION` is 40 bytes.
const CS_QWORDS: usize = 5;

static LOCKS: [AtomicU64; KINDS * CS_QWORDS] = [const { AtomicU64::new(0) }; KINDS * CS_QWORDS];

fn lock_addr(kind: u32) -> u64 {
    if kind as usize >= KINDS {
        // D169: a kind outside 0 to 7 is not implemented.
        guest_common::rt::fail_fast(NtStatus::NOT_IMPLEMENTED);
    }
    LOCKS.as_ptr() as u64 + (kind as u64) * (CS_QWORDS as u64 * 8)
}

/// Initialize the locks (process attach).
pub fn attach() {
    for k in 0..KINDS as u32 {
        imports::RtlInitializeCriticalSection(lock_addr(k));
    }
}

/// Enter lock `kind`.
pub fn enter(kind: u32) {
    imports::RtlEnterCriticalSection(lock_addr(kind));
}

/// Leave lock `kind`.
pub fn leave(kind: u32) {
    imports::RtlLeaveCriticalSection(lock_addr(kind));
}

/// `_Lockit::_Lockit(int kind)`: lock `kind` and remember it.
#[unsafe(export_name = "??0_Lockit@std@@QEAA@H@Z")]
pub extern "C" fn lockit_ctor(this: u64, kind: u32) -> u64 {
    enter(kind);
    write_u32(this, kind);
    this
}

/// `_Lockit::~_Lockit()`: unlock the remembered kind.
#[unsafe(export_name = "??1_Lockit@std@@QEAA@XZ")]
pub extern "C" fn lockit_dtor(this: u64) {
    leave(read_u32(this));
}
