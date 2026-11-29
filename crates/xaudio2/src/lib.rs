//! XAudio2 2.9's pure logic (M9 Task 34, D549 to D554).
//!
//! `no_std`, no allocator, no dependency, no `unsafe`: `guest-dlls/xaudio2_9`
//! copies the program's structures out of guest memory and the runtime
//! (`crates/runtime/src/xaudio2.rs`, window-bridge operation 115) checks
//! them here before FAudio sees them. The pieces:
//!
//! - [`hr`]: the HRESULTs XAudio2 answers;
//! - [`guid`]: the interface identifiers the facade answers (D554 item 3);
//! - [`flags`] and [`limits`]: `xaudio2.h`'s constants (D549 item 7);
//! - [`layout`]: the packed structures' sizes and offsets, and readers
//!   for the ones copied in (XAUDIO2_BUFFER, XAUDIO2_VOICE_SENDS and its
//!   descriptors, XAUDIO2_EFFECT_CHAIN, XAUDIO2_VOICE_DETAILS,
//!   XAUDIO2_VOICE_STATE);
//! - [`format`]: the source formats XAudio2 accepts (D554 item 7);
//! - [`buffer`]: SubmitSourceBuffer's checks (D554 item 8);
//! - [`voice`]: XAudio2Create's, CreateMasteringVoice's and
//!   CreateSourceVoice's checks, the mastering rate's rounding and the
//!   channel masks (D554 items 2, 5 and 7);
//! - [`slots`]: the vtable slot tables of every interface, in Microsoft's
//!   `xaudio2.h` order (D549 item 1), that the guest vtables are checked
//!   against.
//!
//! Every answer here is Windows' as native run r1 of `m9_xaudio2_probe`
//! observed it (D554), unless the item names a recorded difference.

#![no_std]

pub mod buffer;
pub mod flags;
pub mod format;
pub mod guid;
pub mod hr;
pub mod layout;
pub mod limits;
pub mod slots;
pub mod voice;

#[cfg(test)]
mod tests;
