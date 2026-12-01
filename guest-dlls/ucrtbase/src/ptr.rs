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
            "mov {save}, rbx",
            "cpuid",
            "mov rbx, {save}",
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
