//! Our msvcp140.dll (plan M8b Task 14, D166, D169): the part of
//! Microsoft's C++ standard library that glslang.exe 16.6.0 imports,
//! written in Rust with the object layouts of Microsoft's STL at the
//! msvcp140 ABI (`docs/abi.md`).
//!
//! - [`ios`], [`streambuf`], [`ostream`], [`istream`]: the stream classes;
//!   [`stdstream`]: `cin`, `cout` and `cerr`;
//! - [`locale`]: the classic locale and `codecvt<char, char, _Mbstatet>`;
//!   [`locinfo`]: `_Locinfo`'s `_Getcvt` and wide names, `_Mbrtowc`;
//!   [`random`]: `<random>`'s `_MP_*` helpers (D796); [`timeput`]:
//!   `time_put<char>` (D881);
//! - [`except`]: the exceptions we throw and their categories;
//! - [`lock`]: `_Lockit`; [`thread`]: the `xthreads.h` helpers;
//!   [`fiopen`]: `_Fiopen`;
//! - [`wstream`]: the `wchar_t` streambuf, ios and ostream, and
//!   [`wcodecvt`]: `codecvt<wchar_t, char, _Mbstatet>` (D906);
//! - [`exptr`]: `exception_ptr` (D906);
//! - [`ppl`]: the Concurrency runtime's chores and task helpers, and
//!   [`xmath`]: the `ymath.h` helpers (D911);
//! - [`ptr`]: the vftables and ThrowInfo graphs in `global_asm!`, and calls
//!   through a vftable; [`alloc`]: the blocks the program frees.
//!
//! A member function takes `this` as an [`Obj`](layout::Obj) of its class,
//! and what the class can do is a method of that (D1349). The functions have
//! the x64 signatures: `this` first, a class passed by value as the address
//! of the callee's copy. The 32-bit DLL has the same functions behind entries
//! written at build time (D1175).
//!
//! A C++ exception that leaves through our frames runs no `Drop`: a function
//! that can throw drops its guards before it does.
//!
//! Number conversion is `crt::iostream`, the error texts `crt::syserr`.

#![no_std]
// `no_mangle` exempts the C names from the lint; on x86 the entries have it.
#![cfg_attr(target_arch = "x86", allow(non_snake_case))]

mod alloc;
pub mod except;
pub mod exptr;
pub mod fiopen;
#[allow(non_snake_case)]
mod imports;
pub mod ios;
pub mod istream;
pub mod layout;
pub mod locale;
pub mod locinfo;
pub mod lock;
pub mod ostream;
pub mod ppl;
mod ptr;
pub mod random;
pub mod stdstream;
#[allow(non_snake_case)]
pub mod streambuf;
pub mod thread;
pub mod timeput;
pub mod wcodecvt;
#[allow(non_snake_case)]
pub mod wstream;
pub mod xmath;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

/// The x86 entries (D1175): each function above under its x86 name, calling
/// convention and argument sizes, written by guest-build from
/// `exports.x86.tsv` and `signatures.x86.def`.
#[cfg(all(windows, target_arch = "x86"))]
#[allow(non_snake_case, unused_imports, unused_mut, unused_variables, clippy::all)]
mod x86 {
    include!(concat!(env!("OUT_DIR"), "/cxx_x86.rs"));
}

/// `DllMain`: at process attach, the locks, the classic locale, the
/// category objects and the standard streams, in that order.
extern "system" fn dll_main(_instance: nt_types::Ptr, reason: u32, _reserved: nt_types::Ptr) -> u32 {
    const DLL_PROCESS_ATTACH: u32 = 1;
    if reason == DLL_PROCESS_ATTACH {
        lock::attach();
        locale::attach();
        except::attach();
        exptr::attach();
        stdstream::attach();
    }
    1
}

guest_common::dll_entry!(dll_main);
