//! What msvcrt does below Rust: the processor state the CRT reads, and the
//! entry thunks of its variadic exports (D103, D119). Guest memory itself
//! goes through `guest_common::ptr`.

pub use crt_text::ptr::mxcsr;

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

/// A variadic export with some fixed arguments, `int name(a, b, ...)`.
/// Stable Rust cannot define a C-variadic function, so the export is this
/// thunk (D103): it spills RCX, RDX, R8 and R9 to the caller's home area,
/// which makes all the arguments one contiguous run of 8-byte slots (the
/// caller already put the fifth and later ones after the home area, and Win64
/// passes variadic doubles in the integer registers too), and calls
/// `target(a, b, va)` with `va` the address of the first slot after the fixed
/// ones: a `va_list`. The stack stays 16-byte aligned at the call, and no
/// callee-saved register is touched. rustc exports only Rust items, so the
/// `.drectve` section exports the thunk (D12).
///
/// The number of fixed arguments n is in the last four parameters: x86's
/// `va_list` offset and the size of its arguments, both 4 * (n + 1); the
/// pushes of the fixed arguments, the last one first; and the Win64
/// instructions that pass `va`, at 48 + 8 * n: 40 bytes of ours, the return
/// address, then the fixed arguments' slots. [`variadic1`] to [`variadic4`]
/// give them.
macro_rules! variadic {
    ($name:literal, $target:path, $size:literal, $pushes:literal, $va:literal) => {
        // cdecl: the arguments are on the stack already, so the address of the
        // first variadic one is the `va_list` (D1150).
        #[cfg(all(windows, target_arch = "x86"))]
        core::arch::global_asm!(
            concat!(
                "    .text\n",
                "    .globl _", $name, "\n",
                "    .def _", $name, "; .scl 2; .type 32; .endef\n",
                "    .p2align 4\n",
                "_", $name, ":\n",
                "    lea eax, [esp + ", $size, "]\n",
                "    push eax\n",
                $pushes,
                "    call {target}\n",
                "    add esp, ", $size, "\n",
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
                $va,
                "    call {target}\n",
                "    add rsp, 40\n",
                "    ret\n",
                "    .seh_endproc\n",
                "    .section .drectve,\"yni\"\n",
                "    .ascii \" -export:", $name, "\"\n",
                "    .text\n",
            ),
            target = sym $target,
        );
    };
}

macro_rules! variadic1 {
    ($name:literal, $target:path) => {
        variadic!($name, $target, "8", "    push dword ptr [esp + 8]\n", "    lea rdx, [rsp + 56]\n");
    };
}

macro_rules! variadic2 {
    ($name:literal, $target:path) => {
        variadic!(
            $name,
            $target,
            "12",
            "    push dword ptr [esp + 12]\n    push dword ptr [esp + 12]\n",
            "    lea r8, [rsp + 64]\n"
        );
    };
}

macro_rules! variadic3 {
    ($name:literal, $target:path) => {
        variadic!(
            $name,
            $target,
            "16",
            "    push dword ptr [esp + 16]\n    push dword ptr [esp + 16]\n    push dword ptr [esp + 16]\n",
            "    lea r9, [rsp + 72]\n"
        );
    };
}

// The `va_list` is the fifth argument, on the stack above the home area.
macro_rules! variadic4 {
    ($name:literal, $target:path) => {
        variadic!(
            $name,
            $target,
            "20",
            "    push dword ptr [esp + 20]\n    push dword ptr [esp + 20]\n    push dword ptr [esp + 20]\n    push dword ptr [esp + 20]\n",
            "    lea rax, [rsp + 80]\n    mov [rsp + 32], rax\n"
        );
    };
}

variadic2!("fprintf", crate::printf::fprintf_va);
variadic2!("sprintf", crate::printf::sprintf_va);
variadic2!("sscanf", crate::printf::sscanf_va);
variadic3!("_snprintf", crate::printf::_vsnprintf);

// D1322.
variadic2!("swprintf", crate::text::format::swprintf_va);
variadic3!("swprintf_s", crate::text::format::swprintf_s_va);
variadic4!("_swprintf_s_l", crate::text::format::swprintf_s_l_va);
variadic3!("_swprintf_c", crate::text::format::swprintf_c_va);
variadic4!("_swprintf_c_l", crate::text::format::swprintf_c_l_va);
variadic4!("_swprintf_p_l", crate::text::format::swprintf_p_l_va);
variadic2!("swscanf", crate::text::format::swscanf_va);
variadic3!("_swscanf_l", crate::text::format::swscanf_l_va);
variadic2!("swscanf_s", crate::text::format::swscanf_s_va);
variadic3!("_swscanf_s_l", crate::text::format::swscanf_s_l_va);

// D1329: `(name, arg0, ...)` and `(mode, name, arg0, ...)`.
variadic1!("_execl", crate::process::execl_va);
variadic2!("_spawnl", crate::process::spawnl_va);
variadic1!("_execle", crate::process::execle_va);
variadic2!("_spawnle", crate::process::spawnle_va);
variadic1!("_execlp", crate::process::execlp_va);
variadic2!("_spawnlp", crate::process::spawnlp_va);
variadic1!("_execlpe", crate::process::execlpe_va);
variadic2!("_spawnlpe", crate::process::spawnlpe_va);
variadic1!("_wexecl", crate::process::wexecl_va);
variadic2!("_wspawnl", crate::process::wspawnl_va);
variadic1!("_wexecle", crate::process::wexecle_va);
variadic2!("_wspawnle", crate::process::wspawnle_va);
variadic1!("_wexeclp", crate::process::wexeclp_va);
variadic2!("_wspawnlp", crate::process::wspawnlp_va);
variadic1!("_wexeclpe", crate::process::wexeclpe_va);
variadic2!("_wspawnlpe", crate::process::wspawnlpe_va);
