//! Our msvcr80.dll (M11, D1637): the C runtime of Visual C++ 2005, for 32-bit
//! programs only, in the built-in assembly `Microsoft.VC80.CRT`. Its state is
//! msvcrt.dll's: streams, heap, `errno`, locks and exit functions all forward
//! there (`exports.def`), so that a function of one family finds what another
//! made. Here is what Visual C++ 2005 has and msvcrt has not: the class
//! `std::exception`, the names of `type_info` and the encoded pointers.
//!
//! A function whose Visual C++ 2005 form differs from msvcrt's, or is not known
//! to be the same, is not exported: a program that needs it fails at the import.

#![no_std]
#![allow(non_snake_case)]
#![cfg(target_arch = "x86")]

mod exception;
mod imports;
mod members;
mod ptr;
mod typeinfo;

use core::ffi::c_void;

use guest_common::ptr::GuestPtr;

core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

/// `void *_encode_pointer(void *)`: `RtlEncodePointer`, `__cdecl`.
#[unsafe(no_mangle)]
pub extern "C" fn _encode_pointer(pointer: GuestPtr<c_void>) -> GuestPtr<c_void> {
    imports::RtlEncodePointer(pointer)
}

/// `void *_decode_pointer(void *)`: `RtlDecodePointer`, `__cdecl`.
#[unsafe(no_mangle)]
pub extern "C" fn _decode_pointer(pointer: GuestPtr<c_void>) -> GuestPtr<c_void> {
    imports::RtlDecodePointer(pointer)
}

/// `void *_encoded_null(void)`: NULL encoded.
#[unsafe(no_mangle)]
pub extern "C" fn _encoded_null() -> GuestPtr<c_void> {
    imports::RtlEncodePointer(GuestPtr::null())
}

/// `void _crt_debugger_hook(int)`: what the runtime calls before it reports a
/// failure, for a debugger to stop at. It has no other effect.
#[unsafe(no_mangle)]
pub extern "C" fn _crt_debugger_hook(_reserved: i32) {}
