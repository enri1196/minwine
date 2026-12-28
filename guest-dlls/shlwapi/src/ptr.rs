//! shlwapi's guest-pointer boundary: guest_common's helpers, texts that are measured
//! before they are copied, and the entries of the variadic functions (M11, D1324, D1467),
//! which are `__cdecl` in the SDK: each hands the list of its variable arguments to the
//! function of a fixed count that does the work.

use guest_common::com::{Com, Interface};
pub use guest_common::ptr::*;

/// The bytes of the ANSI text at `p`, without its NUL.
pub fn ansi_str(p: GuestPtr<u8>) -> GuestSlice<u8> {
    GuestSlice::new(p, strlen(p.addr())) // raw-address: guest_common measures by number
}

/// `from` over what is at `to`, which has room for it.
pub fn put<T>(to: GuestPtr<T>, from: GuestSlice<T>) {
    copy(to.addr(), from.ptr().addr(), from.byte_len() as u64); // raw-address: guest_common copies by number
}

/// The arguments at `p`, a `va_list`.
pub fn va_list(p: GuestPtr<u8>) -> VaList {
    VaList::new(p.addr()) // raw-address: the list reads slots of each width
}

/// The next of `args` as an address.
pub fn argument<T>(args: &mut VaList) -> GuestPtr<T> {
    GuestPtr::new(args.arg()) // raw-address: the program's argument
}

/// Give the program `object`; a bad `out` faults, and the reference is not lost.
pub fn give_object<I: Interface>(object: Com<I>, out: GuestPtr<GuestPtr<I>>) {
    let object = object.into_raw();
    give(out, object, || drop(Com::from_raw(object)));
}

/// The number that `p` is in place of an address (`MAKEINTRESOURCE`).
pub fn resource_id<T>(p: GuestPtr<T>) -> Option<u16> {
    u16::try_from(p.addr()).ok() // raw-address: a number, not an address
}

// SAFETY: an address, or a number: any bit pattern is one.
unsafe impl Pod for crate::handle::HUsKey {}
// SAFETY: a number, a handle and an address: any bit pattern is one.
unsafe impl Pod for crate::ui::Asked {}

/// `$name`, exported, whose `$fixed` arguments go on to `$target` with the
/// address of the first variable one: on x64 from the slots that the four
/// register arguments are first stored to, on x86 from the stack, where the
/// caller takes them back.
macro_rules! variadic {
    ($name:literal, $target:path, 3) => {
        #[cfg(all(windows, target_arch = "x86_64"))]
        core::arch::global_asm!(
            "    .text",
            concat!("    .globl ", $name),
            concat!("    .def ", $name, "; .scl 2; .type 32; .endef"),
            "    .p2align 4",
            concat!($name, ":"),
            "    mov [rsp + 32], r9",
            "    lea r9, [rsp + 32]",
            "    jmp {target}",
            "    .section .drectve,\"yni\"",
            concat!("    .ascii \" -export:", $name, "\""),
            "    .text",
            target = sym $target,
        );
        #[cfg(all(windows, target_arch = "x86"))]
        core::arch::global_asm!(
            "    .text",
            concat!("    .globl _", $name),
            concat!("    .def _", $name, "; .scl 2; .type 32; .endef"),
            "    .p2align 4",
            concat!("_", $name, ":"),
            "    lea eax, [esp + 16]",
            "    push eax",
            "    push dword ptr [esp + 16]",
            "    push dword ptr [esp + 16]",
            "    push dword ptr [esp + 16]",
            "    call {target}",
            "    ret",
            "    .section .drectve,\"yni\"",
            concat!("    .ascii \" -export:", $name, "\""),
            "    .text",
            target = sym $target,
        );
    };
}

variadic!("wnsprintfA", crate::strings::wvnsprintfA, 3);
variadic!("wnsprintfW", crate::strings::wvnsprintfW, 3);
// Its title and style count as variable here and are read from the list.
variadic!("ShellMessageBoxA", crate::ui::shell_message_box_a, 3);
variadic!("ShellMessageBoxW", crate::ui::shell_message_box_w, 3);
