//! Our mscoree.dll (M11, D1621): what Windows starts a .NET Framework
//! program with. The loader enters a managed program at [`_CorExeMain`],
//! which runs it in the Wine Mono that ships with minwine (D1620), found at
//! `C:\Windows\mono` (D1622). Nothing of Mono loads before that.
//!
//! - [`detect`]: what setup programs ask of the installed runtimes;
//! - [`program`]: the run of a program;
//! - [`mixed`]: managed images with native code;
//! - [`mono`]: Mono's embedding API;
//! - [`text`]: strings in UTF-16 and UTF-8.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod detect;
mod imports;
mod mixed;
mod mono;
mod program;
mod text;

use guest_common::handle::{HModule, Handle};
use guest_common::ptr::GuestPtr;

guest_common::explicit_allocators_only!();
guest_common::dll_entry!();

/// `__int32 STDMETHODCALLTYPE _CorExeMain()`: where the loader starts every
/// managed program. It ends the process with the program's exit code.
#[unsafe(no_mangle)]
pub extern "system" fn _CorExeMain() -> i32 {
    program::main()
}

/// `BOOL STDMETHODCALLTYPE _CorDllMain(HINSTANCE, DWORD, LPVOID)`: what the
/// entry point of a managed DLL with native code jumps to. The loader calls
/// none in an IL-only DLL.
#[unsafe(no_mangle)]
pub extern "system" fn _CorDllMain(module: HModule, reason: u32, reserved: GuestPtr<u8>) -> u32 {
    mixed::dll_main(module, reason, reserved)
}

/// `void STDMETHODCALLTYPE CorExitProcess(int exitCode)`.
#[unsafe(no_mangle)]
pub extern "system" fn CorExitProcess(code: i32) {
    program::exit(code as u32)
}
