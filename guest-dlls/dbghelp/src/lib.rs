//! Our dbghelp.dll (D445): the image-header helpers a program can use on
//! an image it mapped itself (an image section's view, or a file mapped as
//! data), which are ntdll's Rtl functions, so its exports are forwarders.
//! `ImageNtHeader` is what Notepad++ 8.9.9 imports to read a plugin's
//! machine type; `ImageRvaToVa` and `ImageDirectoryEntryToData` are
//! `RtlImageRvaToVa` and `RtlImageDirectoryEntryToData`. The symbol
//! handler's crash-reporting part The target program imports is in [`sym`]
//! (D774); minidumps and the rest are not provided (D444 tier 3: only when
//! a target needs it).

//!
//! What the program gives is of a type that says what it is (D1358): an
//! [`Address`](address::Address) of 64 bits in both widths, a session's
//! [`Handle`](guest_common::handle::Handle), a pointer to a structure.

#![no_std]

pub mod address;
pub mod answer;
#[allow(non_snake_case)]
mod imports;
pub mod minidump;
mod modules;
mod ptr;
mod sessions;
pub mod sym;
#[cfg_attr(target_arch = "x86", path = "walk32.rs")]
mod walk;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

// Nothing to initialise.
guest_common::dll_entry!();
