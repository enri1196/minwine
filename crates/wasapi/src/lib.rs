//! mmdevapi's and WASAPI's pure logic (M9 Task 32, D479 to D482).
//!
//! `no_std`, no allocator, no dependency, no `unsafe`: `guest-dlls/mmdevapi`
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
//! - [`status`]: the HRESULT of each operation 114 status (D482).
//!
//! What Microsoft's documentation leaves open is marked "to check" in the
//! decisions and here, with the native probe line that settles it.

#![no_std]

pub mod device;
pub mod guid;
pub mod hr;
pub mod id;
pub mod notify;
pub mod props;
pub mod status;
pub mod table;

#[cfg(test)]
mod tests;
