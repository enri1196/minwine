//! `_except1`'s decision, the D184 candidate. No Microsoft contract exists:
//! the flag encoding and the MXCSR image are oracle observations and every
//! choice beyond D187's directed overflow and error categories remains a
//! candidate. Combined flags and raised records still have native mismatches.

/// `_except1` flag bits (oracle-observed; other bits are ignored).
pub const FLAG_OVERFLOW: u32 = 0x01;
pub const FLAG_UNDERFLOW: u32 = 0x02;
pub const FLAG_DIVZERO: u32 = 0x04;
pub const FLAG_INVALID: u32 = 0x08;
pub const FLAG_INEXACT: u32 = 0x10;

const STATUS_FLOAT_DIVIDE_BY_ZERO: u32 = 0xC000_008E;
const STATUS_FLOAT_INEXACT_RESULT: u32 = 0xC000_008F;
const STATUS_FLOAT_INVALID_OPERATION: u32 = 0xC000_0090;
const STATUS_FLOAT_OVERFLOW: u32 = 0xC000_0091;
const STATUS_FLOAT_UNDERFLOW: u32 = 0xC000_0093;

/// MXCSR's control bits: DAZ, the six masks, RC and FTZ.
const MXCSR_CONTROL: u32 = 0xffc0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Raise the STATUS_FLOAT_* `code`: the exception is unmasked in `cw`.
    /// `bit` is its MXCSR flag bit, `flagged` the MXCSR flag bits of every
    /// exception in `flags`.
    Raise { code: u32, bit: u32, flagged: u32 },
    /// Return `bits` with MXCSR set to `mxcsr`.
    Return { bits: u64, mxcsr: u32 },
}

/// The checking order (invalid, divide by zero, overflow, underflow,
/// inexact) with each flag's MXCSR status bit and exception code.
const ORDER: [(u32, u32, u32); 5] = [
    (FLAG_INVALID, 0x01, STATUS_FLOAT_INVALID_OPERATION),
    (FLAG_DIVZERO, 0x04, STATUS_FLOAT_DIVIDE_BY_ZERO),
    (FLAG_OVERFLOW, 0x08, STATUS_FLOAT_OVERFLOW),
    (FLAG_UNDERFLOW, 0x10, STATUS_FLOAT_UNDERFLOW),
    (FLAG_INEXACT, 0x20, STATUS_FLOAT_INEXACT_RESULT),
];

/// `_except1(flags, op, arg, result, cw, unknown)` on binary64 `result`
/// bits, given the caller's MXCSR image `cw` and the current MXCSR. The
/// first flagged exception that `cw` leaves unmasked raises. Otherwise a
/// masked overflow gives infinity and a masked underflow zero, with the
/// sign of `result`; other results are unchanged. MXCSR takes `cw`'s
/// control bits and keeps its own sticky flags plus the raised ones.
/// After a raised exception is continued the caller returns `result` and
/// takes `cw`'s control bits only (the oracle's behaviour).
pub fn except1(flags: u32, result: u64, cw: u32, mxcsr: u32) -> Action {
    let flagged = ORDER.into_iter().filter(|(flag, _, _)| flags & flag != 0).fold(0, |acc, (_, bit, _)| acc | bit);
    // D188: only these combined flag/mask inputs are settled by native
    // probe_math-stdout.txt:919-942 and their OS twins. Other combinations
    // retain the candidate path pending the complete flag/mask probe.
    let observed_combined = matches!(
        (flags, cw),
        (0x1f, 0x1f80 | 0x1d80 | 0x1700 | 0x0780) | (0x0f | 0x06, 0x1f80) | (0x0e, 0x3f80) | (0x13, 0x0b80)
    );
    if observed_combined {
        let (_, bit, code) = ORDER.into_iter().find(|(flag, _, _)| flags & flag != 0).unwrap();
        return Action::Raise { code, bit, flagged };
    }
    let mut status = 0;
    for (flag, bit, code) in ORDER {
        if flags & flag == 0 {
            continue;
        }
        if cw & (bit << 7) == 0 {
            return Action::Raise { code, bit, flagged };
        }
        status |= bit;
    }
    // Captured +zero overflow returns negative infinity, not positive:
    // probe_math-stdout.txt:768/769/771 and962-964. Other zero/rounding
    // combinations remain unverified and are included in the next probe.
    let sign = if flags == 1 && result == 0 && cw == 0x1f80 { 1 << 63 } else { result & (1 << 63) };
    let bits = if flags & FLAG_OVERFLOW != 0 {
        let rounding = (cw >> 13) & 3;
        let finite = rounding == 3 || rounding == 1 && sign == 0 || rounding == 2 && sign != 0;
        sign | if finite { 0x7fef_ffff_ffff_ffff } else { 0x7ff0_0000_0000_0000 }
    } else if flags & FLAG_UNDERFLOW != 0 {
        sign
    } else {
        result
    };
    Action::Return { bits, mxcsr: (cw & MXCSR_CONTROL) | (mxcsr & 0x3f) | status }
}

/// Observed masked/continued error categories on Windows 26100.33674.
/// Other flag combinations still require an independent contract (D187).
pub fn error_report(flags: u32) -> Option<(i32, Option<i32>)> {
    match flags {
        1 | 0x11 => Some((3, Some(34))),
        2 | 0x12 => Some((4, None)),
        4 => Some((2, Some(34))),
        8 => Some((1, Some(33))),
        0x20 => Some((5, None)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEVEN: u64 = 0x401c_0000_0000_0000;

    #[test]
    fn masked_flags_adjust_the_result_and_status() {
        assert_eq!(
            except1(FLAG_OVERFLOW, SEVEN, 0x1f80, 0x1f80),
            Action::Return { bits: 0x7ff0_0000_0000_0000, mxcsr: 0x1f88 }
        );
        assert_eq!(
            except1(FLAG_OVERFLOW, SEVEN | 1 << 63, 0x1f80, 0x1f80),
            Action::Return { bits: 0xfff0_0000_0000_0000, mxcsr: 0x1f88 }
        );
        assert_eq!(except1(FLAG_UNDERFLOW, SEVEN, 0x1f80, 0x1f80), Action::Return { bits: 0, mxcsr: 0x1f90 });
        assert_eq!(except1(FLAG_DIVZERO, SEVEN, 0x1f80, 0x1f80), Action::Return { bits: SEVEN, mxcsr: 0x1f84 });
        assert_eq!(except1(FLAG_INVALID, SEVEN, 0x1f80, 0x1f80), Action::Return { bits: SEVEN, mxcsr: 0x1f81 });
        assert_eq!(except1(FLAG_INEXACT, SEVEN, 0x1f80, 0x1f80), Action::Return { bits: SEVEN, mxcsr: 0x1fa0 });
        assert_eq!(except1(0x20 | 0x8000_0000, SEVEN, 0x1f80, 0x1f80), Action::Return { bits: SEVEN, mxcsr: 0x1f80 });
        // The former cw=0xffc0, flags=0x11, before=0x1f82 assertion
        // expected (+infinity,0xffea). It has no exact native observation;
        // preserve that historical claim and probe NEXT_old_host_cw rather
        // than replace its expected value by inference. The captured directed
        // overflow tuple below is probe_math-stdout.txt:915 (App),1081 (OS).
        assert_eq!(
            except1(FLAG_OVERFLOW, SEVEN, 0x7f80, 0x1f80),
            Action::Return { bits: 0x7fef_ffff_ffff_ffff, mxcsr: 0x7f88 }
        );
    }

    #[test]
    fn unmasked_flags_raise_in_order() {
        assert_eq!(
            except1(FLAG_OVERFLOW, SEVEN, 0x1b80, 0x1f80),
            Action::Raise { code: 0xC000_0091, bit: 0x08, flagged: 0x08 }
        );
        assert_eq!(except1(FLAG_UNDERFLOW, SEVEN, 0x1b80, 0x1f80), Action::Return { bits: 0, mxcsr: 0x1b90 });
        // Artifact line 931: invalid wins even though only divide by zero is unmasked.
        assert_eq!(except1(0x1f, SEVEN, 0x1d80, 0x1f80), Action::Raise { code: 0xC000_0090, bit: 0x01, flagged: 0x3d });
        assert_eq!(except1(0x1f, SEVEN, 0x1f00, 0x1f80), Action::Raise { code: 0xC000_0090, bit: 0x01, flagged: 0x3d });
        assert_eq!(
            except1(FLAG_INEXACT, SEVEN, 0x0f80, 0x1f80),
            Action::Raise { code: 0xC000_008F, bit: 0x20, flagged: 0x20 }
        );
        assert_eq!(
            except1(FLAG_UNDERFLOW, SEVEN, 0x1780, 0x1f80),
            Action::Raise { code: 0xC000_0093, bit: 0x10, flagged: 0x10 }
        );
    }
}
