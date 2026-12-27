//! The entries of shlwapi's variadic functions (M11, D1324), which are
//! `__cdecl` in the SDK: each hands the list of its variable arguments to
//! the function of a fixed count that does the work.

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
