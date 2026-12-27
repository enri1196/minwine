//! Our hid.dll (M10 target program, D770; M11 HID passthrough, D942): the
//! `HidD_` functions over a HID collection's `IOCTL_HID_*` codes, and the
//! `HidP_` functions over the preparsed data those codes hand out
//! (`hid-descriptor`'s blob, D941).
//!
//! - `HidD_GetHidGuid` writes the HID interface class GUID (Learn,
//!   `hidclass.h`).
//! - The `HidD_` functions send the codes `hidsdi.h`'s functions stand for
//!   (Learn); a failing status becomes the thread's last error. A handle
//!   that is not a HID collection keeps D778's answer for
//!   `HidD_GetAttributes` and `HidD_GetPreparsedData`
//!   (`ERROR_INVALID_PARAMETER` for a file, observed); the other functions
//!   now answer what the NT layer answers such a handle (inferred).
//! - `HidD_GetPreparsedData` allocates the blob on the process heap;
//!   `HidD_FreePreparsedData` frees a blob and refuses anything else
//!   (FALSE, inferred).
//! - The `HidP_` functions answer `HIDP_STATUS_INVALID_PREPARSED_DATA` for
//!   data that is not a blob (Learn's status), and otherwise follow Learn's
//!   descriptions; where Learn is silent the choice is marked inferred.
//!
//! [`device`] has the `HidD_` functions and [`report`] the `HidP_` ones. The DLL
//! has no state of its own.

#![no_std]
#![allow(non_snake_case)]
#![allow(clippy::too_many_arguments)]

mod device;
mod imports;
mod ptr;
mod report;

use guest_common::handle::Handle;
use guest_common::ptr::{GuestPtr, GuestSlice};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();
