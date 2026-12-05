//! mmdevapi's and WASAPI's pure logic (M9 Task 32, D479 to D490).
//!
//! `no_std`, no allocator, no `unsafe`, and no dependency but `nt-types`
//! (the Windows structures, D688 rule 5): `guest-dlls/mmdevapi`
//! copies values out of guest memory and out of window-bridge operation
//! 114's records (`docs/abi.md`, "M9 audio service") and asks this crate
//! what to answer. The pieces:
//!
//! - [`hr`]: the HRESULTs the device half returns;
//! - [`guid`]: the class and interface identifiers it serves;
//! - [`id`]: endpoint ID strings, out and in (D480 item 1);
//! - [`device`]: flows, roles, states and the methods' argument checks
//!   (D480 items 2 to 6);
//! - [`props`]: the property keys and the store's answers (D480 item 7);
//! - [`table`]: operation 114's ENDPOINTS and NOTIFICATIONS records;
//! - [`notify`]: the notification clients and the callbacks a record gives
//!   (D481);
//! - [`status`]: the HRESULT of each operation 114 status (D482);
//! - [`format`]: WAVEFORMATEX(TENSIBLE) in and out, the mix format and the
//!   formats shared mode supports (D484);
//! - [`client`]: the audio client's checks, periods, states, render
//!   buffer, services, clock and stream volume (D483, D485, D486);
//! - [`stream`]: operation 114's OPEN and STATUS records;
//! - [`session`]: the session table, the session volumes and how they
//!   combine with a stream's, the session events and registrations, and
//!   the session identifiers (D489);
//! - capture packets and sample scaling are [`client`]'s (D488);
//! - [`activate`]: ActivateAudioInterfaceAsync's paths, parameters,
//!   results and operation (D493, D494).
//!
//! What Microsoft's documentation leaves open is marked "to check" in the
//! decisions and here, with the native probe line that settles it.

#![no_std]

pub mod activate;
pub mod client;
pub mod device;
pub mod format;
pub mod guid;
pub mod hr;
pub mod id;
pub mod notify;
pub mod props;
pub mod session;
pub mod status;
pub mod stream;
pub mod table;

#[cfg(test)]
mod activate_tests;
#[cfg(test)]
mod client_tests;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod tests;
