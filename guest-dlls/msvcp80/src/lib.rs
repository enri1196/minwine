//! Our msvcp80.dll (M11, D1637): the C++ library of Visual C++ 2005, for 32-bit
//! programs only, in the built-in assembly `Microsoft.VC80.CRT`. It has the
//! functions of `std::string` that its target programs import and no others.
//!
//! The object is not the one of today's msvcp140.dll: it has 28 bytes, with the
//! allocator's word first. nvtt.dll of Batman: Arkham City, compiled by Visual
//! C++ 2005, shows it: its inlined `c_str()` of a string at offset 12 reads the
//! capacity at 0x24, compares it with 16, and takes the text at 0x10 or the
//! pointer there. The size is the word between them.

#![no_std]
#![cfg(target_arch = "x86")]

mod imports;

use guest_common::field;
use guest_common::ptr::{GuestPtr, copy as copy_bytes, strlen};
use nt_types::NtStatus;

use imports::{free, malloc};

core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

/// The characters the object itself has room for, with the terminator.
const INSIDE: usize = 16;

nt_types::abi_struct! {
    #[layout(size = 40, x86 = 28)]
    /// `std::string` of Visual C++ 2005.
    #[repr(C)]
    pub struct StdString {
        /// `_Alval`: an object without members; nothing reads or writes it.
        allocator: GuestPtr<u8> = 0 | 0,
        /// `_Bx`: the text, or a pointer to it.
        text: [u8; INSIDE] = 8 | 4,
        /// `_Mysize`.
        size: usize = 24 | 20,
        /// `_Myres`: the characters there is room for without the terminator.
        capacity: usize = 32 | 24,
    }
}

/// Where the text of `s` is.
fn text_of(s: GuestPtr<StdString>) -> GuestPtr<u8> {
    let inside = field!(s, StdString.text);
    if field!(s, StdString.capacity).read() < INSIDE { inside.cast() } else { inside.cast::<GuestPtr<u8>>().read() }
}

/// The string at `this` with the `size` characters at `from`. The process ends
/// when there is no memory: `std::bad_alloc` cannot be thrown from here yet.
fn construct(this: GuestPtr<StdString>, from: GuestPtr<u8>, size: usize) -> GuestPtr<StdString> {
    let inside = field!(this, StdString.text);
    let capacity = size | (INSIDE - 1);
    let text = if capacity < INSIDE {
        inside.cast()
    } else {
        let block = malloc(capacity.saturating_add(1));
        if block.is_null() {
            guest_common::rt::fail_fast(NtStatus::NO_MEMORY);
        }
        inside.cast::<GuestPtr<u8>>().write(block);
        block
    };
    copy_bytes(text.addr(), from.addr(), size as u64);
    text.add(size).write(0);
    field!(this, StdString.size).write(size);
    field!(this, StdString.capacity).write(capacity);
    this
}

/// `string()`.
extern "C" fn default(this: GuestPtr<StdString>) -> GuestPtr<StdString> {
    construct(this, GuestPtr::null(), 0)
}

/// `string(const char *text)`.
extern "C" fn from_text(this: GuestPtr<StdString>, text: GuestPtr<u8>) -> GuestPtr<StdString> {
    construct(this, text, strlen(text.addr()) as usize)
}

/// `string(const string &from)`.
extern "C" fn copy(this: GuestPtr<StdString>, from: GuestPtr<StdString>) -> GuestPtr<StdString> {
    construct(this, text_of(from), field!(from, StdString.size).read())
}

/// `~string()`: the object is an empty string afterwards.
extern "C" fn destroy(this: GuestPtr<StdString>) {
    if field!(this, StdString.capacity).read() >= INSIDE {
        free(text_of(this));
    }
    default(this);
}

/// The entry of a member function (`__thiscall`: `this` in ECX, the callee takes
/// the arguments off the stack) that calls the C function `$to`.
macro_rules! member {
    ($name:literal, $args:literal, $to:path) => {
        core::arch::global_asm!(
            concat!(".globl _", $name),
            concat!(".def _", $name, "; .scl 2; .type 32; .endef"),
            concat!("_", $name, ":"),
            ".rept {args}",
            "push dword ptr [esp + 4 * {args}]",
            ".endr",
            "push ecx",
            "call {to}",
            "add esp, 4 * {args} + 4",
            "ret 4 * {args}",
            args = const $args,
            to = sym $to,
        );
    };
}

member!("minwine_string_default", 0, default);
member!("minwine_string_from_text", 1, from_text);
member!("minwine_string_copy", 1, copy);
member!("minwine_string_dtor", 0, destroy);
