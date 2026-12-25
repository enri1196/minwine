//! What msvcrt does below Rust: the processor state the CRT reads, and the
//! entry thunks of its variadic exports (D103, D119). Guest memory itself
//! goes through `guest_common::ptr`.

/// MXCSR, for the printf engine's configuration.
pub fn mxcsr() -> u32 {
    let mut v: u32 = 0;
    // SAFETY: `stmxcsr` stores the 32-bit MXCSR to the local; it has no
    // other effect.
    unsafe { core::arch::asm!("stmxcsr [{}]", in(reg) &mut v as *mut u32, options(nostack, preserves_flags)) };
    v
}

#[cfg(windows)]
unsafe extern "C" {
    static minwine_exception_vftable: u8;
}

/// `exception::vftable` (`exception.rs`).
pub fn exception_vftable() -> u64 {
    #[cfg(windows)]
    {
        &raw const minwine_exception_vftable as u64
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// A variadic export with two or three fixed arguments, `int name(a, b, ...)`
/// (`variadic!(3, ...)` has one more, and `target` too).
/// Stable Rust cannot define a C-variadic function, so the export is this
/// thunk (D103): it spills RCX, RDX, R8 and R9 to the caller's home area,
/// which makes every argument from the third on one contiguous run of
/// 8-byte slots (the caller already put the fifth and later ones after the
/// home area, and Win64 passes variadic doubles in the integer registers
/// too), and calls `target(a, b, va)` with `va` the address of the third
/// slot: a `va_list`. The stack stays 16-byte aligned at the call, and no
/// callee-saved register is touched. rustc exports only Rust items, so the
/// `.drectve` section exports the thunk (D12).
macro_rules! variadic {
    (2, $name:literal, $target:path) => {
        variadic!(@ $name, $target, "    lea eax, [esp + 12]\n",
            "    push dword ptr [esp + 12]\n    push dword ptr [esp + 12]\n",
            "    add esp, 12\n", "    lea r8, [rsp + 64]\n");
    };
    (3, $name:literal, $target:path) => {
        variadic!(@ $name, $target, "    lea eax, [esp + 16]\n",
            "    push dword ptr [esp + 16]\n    push dword ptr [esp + 16]\n    push dword ptr [esp + 16]\n",
            "    add esp, 16\n", "    lea r9, [rsp + 72]\n");
    };
    (@ $name:literal, $target:path, $list:literal, $fixed:literal, $clean:literal, $slot:literal) => {
        // cdecl: the arguments are on the stack already, so the first
        // variadic one's address is the `va_list` (D1150).
        #[cfg(all(windows, target_arch = "x86"))]
        core::arch::global_asm!(
            concat!(
                "    .text\n",
                "    .globl _", $name, "\n",
                "    .def _", $name, "; .scl 2; .type 32; .endef\n",
                "    .p2align 4\n",
                "_", $name, ":\n",
                $list,
                "    push eax\n",
                $fixed,
                "    call {target}\n",
                $clean,
                "    ret\n",
                "    .section .drectve,\"yni\"\n",
                "    .ascii \" -export:", $name, "\"\n",
                "    .text\n",
            ),
            target = sym $target,
        );
        #[cfg(all(windows, target_arch = "x86_64"))]
        core::arch::global_asm!(
            concat!(
                "    .text\n",
                "    .globl ", $name, "\n",
                "    .def ", $name, "; .scl 2; .type 32; .endef\n",
                "    .p2align 4\n",
                $name, ":\n",
                "    .seh_proc ", $name, "\n",
                "    mov [rsp + 8], rcx\n",
                "    mov [rsp + 16], rdx\n",
                "    mov [rsp + 24], r8\n",
                "    mov [rsp + 32], r9\n",
                "    sub rsp, 40\n",
                "    .seh_stackalloc 40\n",
                "    .seh_endprologue\n",
                // The caller's first variadic slot: 40 bytes of ours, the
                // return address, then a home slot per fixed argument.
                $slot,
                "    call {target}\n",
                "    add rsp, 40\n",
                "    ret\n",
                "    .seh_endproc\n",
                "    .section .drectve,\"yni\"\n",
                "    .ascii \" -export:", $name, "\"\n",
            ),
            target = sym $target,
        );
    };
}

variadic!(2, "fprintf", crate::printf::fprintf_va);
variadic!(2, "sprintf", crate::printf::sprintf_va);
variadic!(2, "sscanf", crate::printf::sscanf_va);
variadic!(3, "_snprintf", crate::printf::_vsnprintf);
