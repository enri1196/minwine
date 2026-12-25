//! winmm's pure logic (M9 Task 33, D502, D505, D509, D510, D513, D514, D518,
//! D1189).
//!
//! `no_std`, no allocator, no `unsafe`, and no dependency but `nt-types`
//! (the Windows structures, D688 rule 5): `guest-dlls/winmm`
//! reads the clock, copies values in and out of guest memory and runs the
//! callbacks, and asks this crate what to answer. The pieces:
//!
//! - [`code`]: the `MMRESULT` values winmm returns;
//! - [`time`]: `timeGetTime`'s milliseconds and DWORD arithmetic,
//!   `timeGetDevCaps`', `timeGetSystemTime`'s and `mmsystemGetVersion`'s
//!   answers (D502 item 3 and 4, D505 item 6);
//! - [`period`]: `timeBeginPeriod`/`timeEndPeriod`'s counts per value and
//!   the timer resolution request they hold (D502 item 2, D505 item 5);
//! - [`timer`]: `timeSetEvent`'s argument checks and the timer table:
//!   64-bit deadlines in interrupt time, periods on a grid that does not
//!   drift, one run per missed deadline, one-shot lifetime, kills and
//!   their waits, IDs (D502 item 1, D505 items 3 and 4, D509);
//! - [`mme`]: the midiOut, midiStream and waveOut answers that need no
//!   device: device IDs, headers, the opens' checks (D510);
//! - [`text`]: the error texts and their answers (D510 item 4);
//! - [`wave`]: waveOut with devices: the open's checks and formats,
//!   callbacks, the header state machine, the stream's queue, loops and
//!   position, the volume words, capabilities and messages (D513, D514);
//! - [`sound`]: PlaySound's flags and sources, the alias IDs and registry
//!   keys, the RIFF/WAVE parser and the one-sound slot (D518);
//! - [`mmio`]: the multimedia files: buffered reads, writes and seeks,
//!   memory files and RIFF chunks (D1189);
//! - [`mci`]: `mciSendCommand` with no MCI device (D1189).
//!
//! What Microsoft's documentation leaves open was marked "to check" in D502
//! and D505; native runs r1 to r3 settled most of it (D509, D510), and what
//! they did not is still marked so.

#![no_std]

pub mod code;
pub mod mci;
pub mod mme;
pub mod mmio;
pub mod period;
pub mod sound;
pub mod text;
pub mod time;
pub mod timer;
pub mod wave;

#[cfg(test)]
mod mme_tests;
#[cfg(test)]
mod mmio_tests;
#[cfg(test)]
mod sound_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod timer_tests;
#[cfg(test)]
mod wave_tests;
