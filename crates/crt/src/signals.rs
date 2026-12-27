//! The signal of a structured exception and a `SIGFPE` handler's second argument
//! (D1329; Learn, "signal" and "_XcptFilter").

pub const SIGILL: i32 = 4;
pub const SIGFPE: i32 = 8;
pub const SIGSEGV: i32 = 11;

/// The signal that the exception `code` raises, `None` for one that raises none:
/// an access violation, an illegal or privileged instruction, a floating-point
/// exception.
pub fn signal_of(code: u32) -> Option<i32> {
    match code {
        0xc000_0005 => Some(SIGSEGV),
        0xc000_001d | 0xc000_0096 => Some(SIGILL),
        _ => fpe_code(code).map(|_| SIGFPE),
    }
}

/// The `_FPE_*` code (`float.h`) of a floating-point exception.
pub fn fpe_code(code: u32) -> Option<i32> {
    Some(match code {
        0xc000_008d => 0x82, // _FPE_DENORMAL
        0xc000_008e => 0x83, // _FPE_ZERODIVIDE
        0xc000_008f => 0x86, // _FPE_INEXACT
        0xc000_0090 => 0x81, // _FPE_INVALID
        0xc000_0091 => 0x84, // _FPE_OVERFLOW
        0xc000_0092 => 0x8a, // _FPE_STACKOVERFLOW
        0xc000_0093 => 0x85, // _FPE_UNDERFLOW
        0xc000_02b4 => 0x8e, // _FPE_MULTIPLE_FAULTS
        0xc000_02b5 => 0x8d, // _FPE_MULTIPLE_TRAPS
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exceptions_and_their_signals() {
        assert_eq!(signal_of(0xc000_0005), Some(SIGSEGV));
        assert_eq!(signal_of(0xc000_0096), Some(SIGILL));
        assert_eq!((0xc000_008d..=0xc000_0093).filter(|&c| signal_of(c) == Some(SIGFPE)).count(), 7);
        // An integer division by zero, a breakpoint, a C++ exception.
        for code in [0xc000_0094, 0x8000_0003, 0xe06d_7363, 0] {
            assert_eq!((signal_of(code), fpe_code(code)), (None, None));
        }
        assert_eq!(fpe_code(0xc000_008e), Some(0x83));
        assert_eq!(fpe_code(0xc000_0005), None);
    }
}
