//! shfolder.dll (D1136): the redistributable that gave old Windows
//! `SHGetFolderPath`. Installers still load it by name: an NSIS stub takes
//! `SHGetFolderPathW` from it and calls what it gets without a check. Both
//! functions are shell32's (`exports.def`).

#![no_std]
#![allow(non_snake_case)]

#[allow(dead_code)]
mod imports;

use guest_common::{handle, hwnd, ptr};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

// The entries `sf_Name` (`guest_build::import_entries`).
#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/entries.s")));

guest_common::dll_entry!();
