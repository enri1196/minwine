//! XAudio2 2.9's pure logic (M9 Task 34, D549 to D558).
//!
//! `no_std`, no `unsafe`, and no dependency but `nt-types`
//! (the Windows structures, D688 rule 5: `xaudio2.h`'s packed structures
//! are `nt_types::abi`'s `Xaudio2Buffer`, `VoiceSends`, `EffectChain`,
//! `VoiceDetails`, `VoiceState`, `FilterParameters`, `PerformanceData` and
//! their kin): `guest-dlls/xaudio2_9`
//! checks the program's structures here before FAudio, which is linked into
//! it (D1601), sees them. The pieces:
//!
//! - [`hr`]: the HRESULTs XAudio2 answers;
//! - [`guid`]: the interface identifiers the facade answers (D554 item 3);
//! - [`flags`] and [`limits`]: `xaudio2.h`'s constants (D549 item 7);
//! - [`format`]: the source formats XAudio2 accepts (D554 item 7, MS-ADPCM
//!   D556);
//! - [`buffer`]: SubmitSourceBuffer's checks (D554 item 8, D556);
//! - [`voice`]: XAudio2Create's, CreateMasteringVoice's,
//!   CreateSourceVoice's and CreateSubmixVoice's checks, the mastering
//!   rate's rounding and the channel masks (D554 items 2, 5 and 7, D557);
//!   the voice graph's send rules, the level, ratio, rate and filter limits
//!   (D558);
//! - [`effect`]: the DLL's effects, their parameter layouts and limits,
//!   their registration properties and format answers, and the effect
//!   chain's channel rules (D560);
//! - [`x3d`]: X3DAudio's structures and the bounds checked before F3DAudio
//!   computes (D560 item 6);
//! - [`mix`]: the pass's frames and the mix format FAudio's platform layer
//!   answers;
//! - [`table`]: the slot and generation table of the engines, voices and
//!   effects, over the caller's allocator;
//! - [`slots`]: the vtable slot tables of every interface, in Microsoft's
//!   `xaudio2.h` order (D549 item 1), that the guest vtables are checked
//!   against.
//!
//! Every answer here is Windows' as native runs r1 and r2 observed it (D554,
//! D557) or as Microsoft's documentation states it (D556, D558), unless the
//! item names a recorded difference or a point still to check.

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod buffer;
pub mod effect;
pub mod flags;
pub mod format;
pub mod guid;
pub mod hr;
pub mod limits;
pub mod mix;
pub mod slots;
pub mod table;
pub mod voice;
pub mod x3d;

#[cfg(test)]
mod tests;
