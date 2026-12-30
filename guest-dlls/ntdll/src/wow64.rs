//! WoW64 file-system redirection's per-thread switch (D1128): the flag
//! lives where Windows keeps it, the TEB64's
//! `TlsSlots[WOW64_TLS_FILESYSREDIR]`, nonzero while the redirection is
//! off. The host's call thunks read it for each file name (D1132). A 64-bit
//! process has no redirection, and the calls fail with
//! `STATUS_NOT_IMPLEMENTED` there.

use nt_types::NtStatus;

use crate::process::Word;

/// `RtlWow64EnableFsRedirectionEx`'s slot: the TEB64's `TlsSlots[8]`.
#[cfg(target_arch = "x86")]
fn redirection_slot() -> u64 {
    /// The TEB64 is `0x2000` below the TEB32 (D1124, D1128).
    const TEB64_BELOW_TEB32: u64 = 0x2000;
    /// The TEB64's `TlsSlots`: the x64 layout, which this i686 build's
    /// `Teb` does not describe.
    const TEB64_TLS_SLOTS: u64 = 0x1480;
    const WOW64_TLS_FILESYSREDIR: u64 = 8;
    let teb64 = crate::ptr::teb() - TEB64_BELOW_TEB32;
    teb64 + TEB64_TLS_SLOTS + WOW64_TLS_FILESYSREDIR * 8
}

/// `NTSTATUS RtlWow64EnableFsRedirectionEx(PVOID Wow64FsEnableRedirection,
/// PVOID *OldFsRedirectionLevel)`: the first argument becomes the thread's
/// flag (nonzero turns the redirection off); the old one goes to the second.
#[unsafe(no_mangle)]
pub extern "system" fn RtlWow64EnableFsRedirectionEx(disable: Word, old: Word) -> u32 {
    let (disable, old) = (nt_types::wide(disable), nt_types::wide(old)); // raw-address: any value of the program's
    #[cfg(target_arch = "x86")]
    {
        if old == 0 {
            return NtStatus::ACCESS_VIOLATION.0;
        }
        let slot = redirection_slot();
        crate::ptr::write_ptr(old, crate::ptr::read_u64(slot));
        crate::ptr::write_u64(slot, disable);
        NtStatus::SUCCESS.0
    }
    #[cfg(not(target_arch = "x86"))]
    {
        let _ = (disable, old);
        NtStatus::NOT_IMPLEMENTED.0
    }
}

/// `NTSTATUS RtlWow64EnableFsRedirection(BOOLEAN Wow64FsEnableRedirection)`:
/// the redirection on (TRUE) or off.
#[unsafe(no_mangle)]
pub extern "system" fn RtlWow64EnableFsRedirection(enable: u8) -> u32 {
    #[cfg(target_arch = "x86")]
    {
        crate::ptr::write_u64(redirection_slot(), u64::from(enable == 0));
        NtStatus::SUCCESS.0
    }
    #[cfg(not(target_arch = "x86"))]
    {
        let _ = enable;
        NtStatus::NOT_IMPLEMENTED.0
    }
}
