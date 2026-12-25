//! The shared helpers: the locks' addresses, the clock and the log. The
//! process-lifetime state is `ptr::Locked`.

use crate::imports as k;

/// The address of a static word, for the SRW lock and address-wait calls.
pub fn addr<T>(a: &T) -> u64 {
    core::ptr::from_ref(a) as u64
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
/// `SND_SYSTEM`, 8192 its thread's failure; 16384 waveIn, 32768 MCI
/// (D1189).
static NOTED: Once = Once::new();

/// Log `parts` once per process under `bit`.
pub fn once(bit: u32, parts: &[&[u8]]) {
    NOTED.log(bit.into(), parts);
}
