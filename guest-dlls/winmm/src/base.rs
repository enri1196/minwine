//! The shared helpers: the heap, the locks, the clock and the log.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use nt_types::{RawCall, Sysno};

use crate::imports as k;
use crate::ptr;

/// A zeroed block of the process heap; 0 on failure.
pub fn alloc(n: u64) -> u64 {
    k::RtlAllocateHeap(k::GetProcessHeap(), 0x8, n)
}

/// Free a block [`alloc`] made (0: nothing).
pub fn free(p: u64) {
    if p != 0 {
        k::RtlFreeHeap(k::GetProcessHeap(), 0, p);
    }
}

/// Make a `T` in a heap block and publish its address in `at`; false
/// without memory.
pub fn make<T>(at: &AtomicU64, v: T) -> bool {
    let p = alloc(core::mem::size_of::<T>() as u64);
    if p == 0 {
        return false;
    }
    ptr::init(p, v);
    at.store(p, Ordering::Release);
    true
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

/// One `MinwineLog` line (D66).
pub fn log(parts: &[&[u8]]) {
    let mut buf = [0u8; 256];
    let mut n = 0;
    for &b in parts.iter().flat_map(|p| p.iter()) {
        if n < buf.len() {
            buf[n] = b;
            n += 1;
        }
    }
    let _ = ptr::gate_call(&RawCall::new(Sysno::MinwineLog, &[buf.as_ptr() as u64, n as u64]));
}

/// Lines already written: 1 a full timer table, 2 too many period values,
/// 4 the timer thread's failure; waveOut's (D513): 8 the worker's failure,
/// 16 no COM, 32 ACM, 64 a format beyond the audio service, 128 too many
/// streams, 256 the playback rate, 512 too many endpoints; PlaySound's
/// (D518): 1024 ACM, 2048 a format beyond the audio service, 4096
/// `SND_SYSTEM`, 8192 its thread's failure.
static NOTED: AtomicU32 = AtomicU32::new(0);

/// Log `parts` once per process under `bit`.
pub fn once(bit: u32, parts: &[&[u8]]) {
    if NOTED.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        log(parts);
    }
}

/// The address of a function of the DLL, for `CreateThread` and the pin.
#[macro_export]
macro_rules! f {
    ($f:expr) => {
        $crate::ptr::fn_addr($f as *const ())
    };
}
