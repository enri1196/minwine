//! The processor state the CRT reads directly. Guest memory itself goes
//! through `guest_common::ptr`.

/// MXCSR, whose rounding field `printf` honours under
/// `STANDARD_ROUNDING` (D106).
pub fn mxcsr() -> u32 {
    let mut v: u32 = 0;
    // SAFETY: `stmxcsr` stores the 32-bit MXCSR to the local; it has no
    // other effect.
    unsafe { core::arch::asm!("stmxcsr [{}]", in(reg) &mut v as *mut u32, options(nostack, preserves_flags)) };
    v
}

/// `__fastfail(code)`: `int 0x29` with the code in ECX ends the process
/// with `STATUS_STACK_BUFFER_OVERRUN`, as on Windows 8 and later.
pub fn fastfail(code: u32) -> ! {
    // SAFETY: `int 0x29` raises the fast-fail exception, which the runtime
    // turns into process termination; it never returns.
    unsafe { core::arch::asm!("int 0x29", in("ecx") code, options(noreturn, nostack)) }
}

#[cfg(windows)]
unsafe extern "C" {
    /// guest-common's assembly `strlen` (D11), linked into this DLL.
    #[link_name = "strlen"]
    fn asm_strlen(s: *const core::ffi::c_char) -> usize;
}

/// Length of the NUL-terminated string at `addr`, with guest-common's
/// assembly `strlen` (the guest-pointer contract of `guest_common::ptr`).
pub fn strlen(addr: u64) -> usize {
    #[cfg(windows)]
    {
        // SAFETY: a guest pointer passed through; a bad one faults in the
        // guest, as `strlen` does on Windows.
        unsafe { asm_strlen(addr as *const core::ffi::c_char) }
    }
    #[cfg(not(windows))]
    {
        guest_common::ptr::strlen(addr)
    }
}

/// The NUL-terminated string at `addr`, without the NUL.
pub fn cstr<'a>(addr: u64) -> &'a [u8] {
    guest_common::ptr::bytes(addr, strlen(addr))
}

/// 32 random bits from the processor's DRBG (`rdrand`), for `rand_s`
/// (D178). `None` when the processor has no `rdrand`
/// (`CPUID.01H:ECX[30]`) or it gave nothing in ten tries, as Intel advises
/// for a transient underflow.
pub fn rdrand32() -> Option<u32> {
    let ecx: u32;
    // SAFETY: `cpuid` leaf 1 writes only EAX, EBX, ECX and EDX; RBX is
    // saved and restored around it because LLVM reserves it.
    unsafe {
        core::arch::asm!(
            #[cfg(not(target_arch = "x86"))]
            "mov {save}, rbx",
            #[cfg(target_arch = "x86")]
            "mov {save}, ebx",
            "cpuid",
            #[cfg(not(target_arch = "x86"))]
            "mov rbx, {save}",
            #[cfg(target_arch = "x86")]
            "mov ebx, {save}",
            save = out(reg) _,
            inout("eax") 1u32 => _,
            out("ecx") ecx,
            out("edx") _,
            options(nostack, preserves_flags),
        )
    };
    if ecx & (1 << 30) == 0 {
        return None;
    }
    for _ in 0..10 {
        let v: u32;
        let ok: u8;
        // SAFETY: `rdrand` writes its destination and the flags only.
        unsafe {
            core::arch::asm!("rdrand {v:e}", "setc {ok}", v = out(reg) v, ok = out(reg_byte) ok, options(nostack))
        };
        if ok != 0 {
            return Some(v);
        }
    }
    None
}

/// A variadic export `intptr_t name(a, ...)` or `intptr_t name(a, b, ...)`
/// whose list starts at argument `FIRST` (2 or 3): the spawn and exec `l`
/// forms (D103, D674 item 3). Stable Rust cannot define a C-variadic
/// function, so the export is this thunk: it spills RCX, RDX, R8 and R9 to
/// the caller's home area, which makes every argument one contiguous run
/// of 8-byte slots (the caller put the fifth and later ones after the home
/// area), and calls `target` with the fixed arguments and `va`, the address
/// of slot `FIRST`: the NULL-terminated list itself (`arg0, arg1, ...,
/// NULL[, envp]`). The stack stays 16-byte aligned at the call, and no
/// callee-saved register is touched. rustc exports only Rust items, so the
/// `.drectve` section exports the thunk (D12). On x86 the arguments are one
/// run of 4-byte slots already, and the thunk only passes them on with the
/// list's address (D1132).
macro_rules! variadic_list {
    ($name:literal, $va_reg:tt, $slot:literal, $target:path) => {
        #[cfg(all(windows, target_arch = "x86"))]
        variadic_list!(@x86 $va_reg, $name, $target);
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
                // Slot n (1-based) of the caller: 40 bytes of ours and the
                // return address, then 8 bytes a slot.
                "    lea ", $va_reg, ", [rsp + ", $slot, "]\n",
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
    (@x86 "r8", $name:literal, $target:path) => {
        variadic_list!(
            @x86 $name, $target,
            "    lea eax, [esp + 12]\n    push eax\n    push dword ptr [esp + 12]\n    push dword ptr [esp + 12]\n",
            "12"
        );
    };
    (@x86 "rdx", $name:literal, $target:path) => {
        variadic_list!(
            @x86 $name, $target,
            "    lea eax, [esp + 8]\n    push eax\n    push dword ptr [esp + 8]\n",
            "8"
        );
    };
    (@x86 $name:literal, $target:path, $push:literal, $pop:literal) => {
        core::arch::global_asm!(
            concat!(
                "    .text\n",
                "    .globl _", $name, "\n",
                "    .def _", $name, "; .scl 2; .type 32; .endef\n",
                "    .p2align 4\n",
                "_", $name, ":\n",
                $push,
                "    call {target}\n",
                "    add esp, ", $pop, "\n",
                "    ret\n",
                "    .section .drectve,\"yni\"\n",
                "    .ascii \" -export:", $name, "\"\n",
                "    .text\n",
            ),
            target = sym $target,
        );
    };
}

// `(mode, name, arg0, ...)`: the list is slot 3, the third argument (R8).
variadic_list!("_spawnl", "r8", "64", crate::process::spawnl_va);
variadic_list!("_spawnle", "r8", "64", crate::process::spawnle_va);
variadic_list!("_spawnlp", "r8", "64", crate::process::spawnlp_va);
variadic_list!("_spawnlpe", "r8", "64", crate::process::spawnlpe_va);
variadic_list!("_wspawnl", "r8", "64", crate::process::wspawnl_va);
variadic_list!("_wspawnle", "r8", "64", crate::process::wspawnle_va);
variadic_list!("_wspawnlp", "r8", "64", crate::process::wspawnlp_va);
variadic_list!("_wspawnlpe", "r8", "64", crate::process::wspawnlpe_va);
// `(name, arg0, ...)`: the list is slot 2, the second argument (RDX).
variadic_list!("_execl", "rdx", "56", crate::process::execl_va);
variadic_list!("_execle", "rdx", "56", crate::process::execle_va);
variadic_list!("_execlp", "rdx", "56", crate::process::execlp_va);
variadic_list!("_execlpe", "rdx", "56", crate::process::execlpe_va);
variadic_list!("_wexecl", "rdx", "56", crate::process::wexecl_va);
variadic_list!("_wexecle", "rdx", "56", crate::process::wexecle_va);
variadic_list!("_wexeclp", "rdx", "56", crate::process::wexeclp_va);
variadic_list!("_wexeclpe", "rdx", "56", crate::process::wexeclpe_va);
