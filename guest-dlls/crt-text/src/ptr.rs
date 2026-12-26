//! What the cores do below Rust: MXCSR and the assembly `strlen`. Guest
//! memory itself goes through `guest_common::ptr`.

/// MXCSR, whose rounding field `printf` honours under
/// `STANDARD_ROUNDING` (D106).
pub fn mxcsr() -> u32 {
    let mut v: u32 = 0;
    // SAFETY: `stmxcsr` stores the 32-bit MXCSR to the local; it has no
    // other effect.
    unsafe { core::arch::asm!("stmxcsr [{}]", in(reg) &mut v as *mut u32, options(nostack, preserves_flags)) };
    v
}

#[cfg(windows)]
unsafe extern "C" {
    /// guest-common's assembly `strlen` (D11), linked into each DLL.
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
