//! What msvcrt does below Rust: the processor state the CRT reads, and the
//! entry thunks of its variadic exports (D103, D119). Guest memory itself
//! goes through `guest_common::ptr`.

pub use crt_text::ptr::mxcsr;
use guest_common::ptr::GuestPtr;

use crate::exception::Vftable;

#[cfg(windows)]
unsafe extern "C" {
    static minwine_exception_vftable: Vftable;
}

/// `exception::vftable` (`exception.rs`).
pub fn exception_vftable() -> GuestPtr<Vftable> {
    #[cfg(windows)]
    {
        GuestPtr::new(&raw const minwine_exception_vftable as u64) // raw-address: an object that the assembler makes
    }
    #[cfg(not(windows))]
    {
        GuestPtr::null()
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
/// The number of fixed arguments n is in the last parameters: x86's `va_list`
/// offset and the size of its arguments, both 4 * (n + 1); the pushes of the
/// fixed arguments, the last one first; the Win64 frame, 40 bytes, or 56 when
/// two arguments of the target are on the stack; and the Win64 instructions
/// that pass `va`, at 8 + frame + 8 * n: our frame, the return address, then
/// the fixed arguments' slots. [`variadic1`] to [`variadic5`] give them.
macro_rules! variadic {
    ($name:literal, $target:path, $size:literal, $pushes:literal, $frame:literal, $va:literal) => {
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
                "    sub rsp, ", $frame, "\n",
                "    .seh_stackalloc ", $frame, "\n",
                "    .seh_endprologue\n",
                $va,
                "    call {target}\n",
                "    add rsp, ", $frame, "\n",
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
        variadic!($name, $target, "8", "    push dword ptr [esp + 8]\n", "40", "    lea rdx, [rsp + 56]\n");
    };
}

macro_rules! variadic2 {
    ($name:literal, $target:path) => {
        variadic!(
            $name,
            $target,
            "12",
            "    push dword ptr [esp + 12]\n    push dword ptr [esp + 12]\n",
            "40",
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
            "40",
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
            "40",
            "    lea rax, [rsp + 80]\n    mov [rsp + 32], rax\n"
        );
    };
}

// The fifth fixed argument, on the stack too, and the `va_list` after it.
macro_rules! variadic5 {
    ($name:literal, $target:path) => {
        variadic!(
            $name,
            $target,
            "24",
            "    push dword ptr [esp + 24]\n    push dword ptr [esp + 24]\n    push dword ptr [esp + 24]\n    push dword ptr [esp + 24]\n    push dword ptr [esp + 24]\n",
            "56",
            "    mov rax, [rsp + 96]\n    mov [rsp + 32], rax\n    lea rax, [rsp + 104]\n    mov [rsp + 40], rax\n"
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
// D1328: the printf family.
variadic1!("_cprintf", crate::printf::_vcprintf);
variadic2!("_cprintf_l", crate::printf::_vcprintf_l);
variadic1!("_cprintf_p", crate::printf::_vcprintf_p);
variadic2!("_cprintf_p_l", crate::printf::_vcprintf_p_l);
variadic1!("_cwprintf", crate::printf::_vcwprintf);
variadic2!("_cwprintf_l", crate::printf::_vcwprintf_l);
variadic1!("_cwprintf_p", crate::printf::_vcwprintf_p);
variadic2!("_cwprintf_p_l", crate::printf::_vcwprintf_p_l);
variadic3!("_fprintf_l", crate::printf::_vfprintf_l);
variadic2!("_fprintf_p", crate::printf::_vfprintf_p);
variadic3!("_fprintf_p_l", crate::printf::_vfprintf_p_l);
variadic3!("_fprintf_s_l", crate::printf::_vfprintf_s_l);
variadic3!("_fwprintf_l", crate::printf::_vfwprintf_l);
variadic2!("_fwprintf_p", crate::printf::_vfwprintf_p);
variadic3!("_fwprintf_p_l", crate::printf::_vfwprintf_p_l);
variadic3!("_fwprintf_s_l", crate::printf::_vfwprintf_s_l);
variadic2!("_printf_l", crate::printf::_vprintf_l);
variadic1!("_printf_p", crate::printf::_vprintf_p);
variadic2!("_printf_p_l", crate::printf::_vprintf_p_l);
variadic2!("_printf_s_l", crate::printf::_vprintf_s_l);
variadic1!("_scprintf", crate::printf::_vscprintf);
variadic2!("_scprintf_l", crate::printf::_vscprintf_l);
variadic2!("_scprintf_p_l", crate::printf::_vscprintf_p_l);
variadic1!("_scwprintf", crate::printf::_vscwprintf);
variadic2!("_scwprintf_l", crate::printf::_vscwprintf_l);
variadic2!("_scwprintf_p_l", crate::printf::_vscwprintf_p_l);
variadic3!("_snprintf_c", crate::printf::_vsnprintf_c);
variadic4!("_snprintf_c_l", crate::printf::_vsnprintf_c_l);
variadic4!("_snprintf_l", crate::printf::_vsnprintf_l);
variadic4!("_snprintf_s", crate::printf::_vsnprintf_s);
variadic5!("_snprintf_s_l", crate::printf::_vsnprintf_s_l);
variadic3!("_snwprintf", crate::printf::_vsnwprintf);
variadic4!("_snwprintf_l", crate::printf::_vsnwprintf_l);
variadic4!("_snwprintf_s", crate::printf::_vsnwprintf_s);
variadic5!("_snwprintf_s_l", crate::printf::_vsnwprintf_s_l);
variadic3!("_sprintf_l", crate::printf::_vsprintf_l);
variadic4!("_sprintf_p_l", crate::printf::_vsprintf_p_l);
variadic4!("_sprintf_s_l", crate::printf::_vsprintf_s_l);
variadic3!("sprintf_s", crate::printf::sprintf_s_va);
variadic2!("_wprintf_l", crate::printf::_vwprintf_l);
variadic1!("_wprintf_p", crate::printf::_vwprintf_p);
variadic2!("_wprintf_p_l", crate::printf::_vwprintf_p_l);
variadic2!("_wprintf_s_l", crate::printf::_vwprintf_s_l);
variadic2!("fprintf_s", crate::printf::vfprintf_s);
variadic2!("fwprintf", crate::printf::vfwprintf);
variadic2!("fwprintf_s", crate::printf::vfwprintf_s);
variadic1!("printf", crate::printf::vprintf);
variadic1!("printf_s", crate::printf::vprintf_s);
variadic1!("wprintf", crate::printf::vwprintf);
variadic1!("wprintf_s", crate::printf::vwprintf_s);

// D1328: the scanf family.
variadic1!("_cscanf", crate::scanf::cscanf);
variadic2!("_cscanf_l", crate::scanf::cscanf_l);
variadic1!("_cscanf_s", crate::scanf::cscanf_s);
variadic2!("_cscanf_s_l", crate::scanf::cscanf_s_l);
variadic1!("_cwscanf", crate::scanf::cwscanf);
variadic2!("_cwscanf_l", crate::scanf::cwscanf_l);
variadic1!("_cwscanf_s", crate::scanf::cwscanf_s);
variadic2!("_cwscanf_s_l", crate::scanf::cwscanf_s_l);
variadic3!("_fscanf_l", crate::scanf::fscanf_l);
variadic3!("_fscanf_s_l", crate::scanf::fscanf_s_l);
variadic3!("_fwscanf_l", crate::scanf::fwscanf_l);
variadic3!("_fwscanf_s_l", crate::scanf::fwscanf_s_l);
variadic2!("_scanf_l", crate::scanf::scanf_l);
variadic2!("_scanf_s_l", crate::scanf::scanf_s_l);
variadic3!("_snscanf", crate::scanf::snscanf);
variadic4!("_snscanf_l", crate::scanf::snscanf_l);
variadic3!("_snscanf_s", crate::scanf::snscanf_s);
variadic4!("_snscanf_s_l", crate::scanf::snscanf_s_l);
variadic3!("_snwscanf", crate::scanf::snwscanf);
variadic4!("_snwscanf_l", crate::scanf::snwscanf_l);
variadic3!("_snwscanf_s", crate::scanf::snwscanf_s);
variadic4!("_snwscanf_s_l", crate::scanf::snwscanf_s_l);
variadic3!("_sscanf_l", crate::scanf::sscanf_l);
variadic3!("_sscanf_s_l", crate::scanf::sscanf_s_l);
variadic2!("_wscanf_l", crate::scanf::wscanf_l);
variadic2!("_wscanf_s_l", crate::scanf::wscanf_s_l);
variadic2!("fscanf", crate::scanf::fscanf);
variadic2!("fscanf_s", crate::scanf::fscanf_s);
variadic2!("fwscanf", crate::scanf::fwscanf);
variadic2!("fwscanf_s", crate::scanf::fwscanf_s);
variadic1!("scanf", crate::scanf::scanf);
variadic1!("scanf_s", crate::scanf::scanf_s);
variadic2!("sscanf_s", crate::scanf::sscanf_s);
variadic1!("wscanf", crate::scanf::wscanf);
variadic1!("wscanf_s", crate::scanf::wscanf_s);
