//! The shared helpers: the process-lifetime state, the locks, the clock
//! and the log.

use core::sync::atomic::{AtomicU64, Ordering};

use alloc::boxed::Box;

use crate::imports::{self as k, ProcessHeap};
use crate::ptr;

/// Make a `T` on the heap for the rest of the process and publish its
/// address in `at`; false without memory.
pub fn make<T>(at: &AtomicU64, v: T) -> bool {
    match guest_common::try_box!(v, ProcessHeap::new()) {
        Ok(b) => {
            at.store(core::ptr::from_mut(Box::leak(b)) as u64, Ordering::Release);
            true
        }
        Err(_) => false,
    }
}

/// The address of a static word, for the SRW lock and address-wait calls.
pub fn addr<T>(a: &T) -> u64 {
    core::ptr::from_ref(a) as u64
}

/// Run `f` on the `T` published in `at`, under the SRW lock `lock`.
pub fn with<T, R>(lock: &AtomicU64, at: &AtomicU64, f: impl FnOnce(&mut T) -> R) -> R {
    k::RtlAcquireSRWLockExclusive(addr(lock));
    let r = f(ptr::obj::<T>(at.load(Ordering::Acquire)));
    k::RtlReleaseSRWLockExclusive(addr(lock));
    r
}

/// The interrupt time: 100 ns units from process start (D53, D109).
pub fn now() -> u64 {
    k::RtlGetInterruptTimePrecise(0)
}

use guest_common::log::Once;
pub use guest_common::log::log;

/// Lines already written: 1 a full timer table, 2 too many period values,
/// 4 the timer thread's failure; waveOut's (D513): 8 the worker's failure,
/// 16 no COM, 32 ACM, 64 a format beyond the audio service, 128 too many
/// streams, 256 the playback rate, 512 too many endpoints; PlaySound's
/// (D518): 1024 ACM, 2048 a format beyond the audio service, 4096
/// `SND_SYSTEM`, 8192 its thread's failure.
static NOTED: Once = Once::new();

/// Log `parts` once per process under `bit`.
pub fn once(bit: u32, parts: &[&[u8]]) {
    NOTED.log(bit.into(), parts);
}
