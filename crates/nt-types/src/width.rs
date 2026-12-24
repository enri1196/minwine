//! Pointer-width integers for the 32-bit guest ABI (D1127).
//!
//! On 64-bit targets (the host and the x64 guest DLLs) [`Ptr`] and [`SPtr`]
//! are `u64` and the conversions are identities, so x64 code is unchanged.
//! On i686 (the WoW64 guest DLLs) they are `u32`: an export's pointer-sized
//! parameters then take 4 stack bytes, as the SDK declares them.

/// A zero-extended pointer-sized value: pointers, `SIZE_T`, `ULONG_PTR`,
/// `WPARAM`, `HMODULE`, `HGLOBAL`.
#[cfg(target_pointer_width = "64")]
pub type Ptr = u64;
/// A zero-extended pointer-sized value: pointers, `SIZE_T`, `ULONG_PTR`,
/// `WPARAM`, `HMODULE`, `HGLOBAL`.
#[cfg(target_pointer_width = "32")]
pub type Ptr = u32;

/// A sign-extended pointer-sized value: `HANDLE`, `HKEY` and the other
/// `DECLARE_HANDLE` kinds, `LONG_PTR`, `LPARAM`, `LRESULT`, `SSIZE_T`. The
/// same storage as [`Ptr`]; the name says how it widens.
pub type SPtr = Ptr;

/// A [`Ptr`] as the `u64` shared code computes with (zero-extended).
#[inline(always)]
pub const fn wide(p: Ptr) -> u64 {
    #[cfg(target_pointer_width = "64")]
    {
        p
    }
    #[cfg(target_pointer_width = "32")]
    {
        p as u64
    }
}

/// An [`SPtr`] as the `u64` shared code computes with (sign-extended, so
/// `(HANDLE)-1` is `u64::MAX` on both targets).
#[inline(always)]
pub const fn wide_s(p: SPtr) -> u64 {
    #[cfg(target_pointer_width = "64")]
    {
        p
    }
    #[cfg(target_pointer_width = "32")]
    {
        p as i32 as i64 as u64
    }
}

/// A `u64` as a [`Ptr`] (truncated on 32-bit targets).
#[inline(always)]
pub const fn narrow(x: u64) -> Ptr {
    #[cfg(target_pointer_width = "64")]
    {
        x
    }
    #[cfg(target_pointer_width = "32")]
    {
        x as u32
    }
}

/// `x64` on 64-bit targets, `x86` on 32-bit ones: a layout length or offset
/// that differs between the two (D1127).
pub const fn pick(x64: usize, x86: usize) -> usize {
    if cfg!(target_pointer_width = "64") { x64 } else { x86 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identities_on_the_host() {
        assert_eq!(wide(u64::MAX), u64::MAX);
        assert_eq!(wide_s(5), 5);
        assert_eq!(narrow(0x1_2345_6789), 0x1_2345_6789);
        assert_eq!(pick(8, 4), 8);
    }
}
