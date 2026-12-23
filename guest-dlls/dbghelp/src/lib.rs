//! Our dbghelp.dll (D445): the image-header helpers a program can use on
//! an image it mapped itself (an image section's view, or a file mapped as
//! data), which are ntdll's Rtl functions, so its exports are forwarders.
//! `ImageNtHeader` is what Notepad++ 8.9.9 imports to read a plugin's
//! machine type; `ImageRvaToVa` and `ImageDirectoryEntryToData` are
//! `RtlImageRvaToVa` and `RtlImageDirectoryEntryToData`. The symbol
//! handler's crash-reporting part The target program imports is in [`sym`]
//! (D774); minidumps and the rest are not provided (D444 tier 3: only when
//! a target needs it).

#![no_std]

#[allow(non_snake_case)]
mod imports;
#[cfg_attr(target_arch = "x86", path = "minidump32.rs")]
pub mod minidump;
pub mod sym;
#[cfg_attr(target_arch = "x86", path = "walk32.rs")]
mod walk;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

// Nothing to initialise.
guest_common::dll_entry!();
