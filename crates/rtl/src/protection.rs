//! Protected processes' levels (D1163), for `RtlTestProtectedAccess`: a
//! `PS_PROTECTION` is a byte of a type (bits 0 to 2), an audit bit and a
//! signer (bits 4 to 7, `PS_PROTECTED_SIGNER`; phnt).

/// `PS_PROTECTED_SIGNER`'s Windows' own signers (Windows, WinTcb, WinSystem)
/// and the last, that of store apps.
const WINDOWS: u8 = 5;
const WIN_SYSTEM: u8 = 7;
const APP: u8 = 8;

/// Does the signer `a` dominate `b`? Which do is documented nowhere; this is
/// minwine's reading of phnt's enumeration (D1164): a signer dominates
/// itself, and one of Windows' own also every signer listed before it, and
/// apps'.
fn dominates(a: u8, b: u8) -> bool {
    let signs = |s: u8| (1..=APP).contains(&s);
    signs(a) && signs(b) && (a == b || (WINDOWS..=WIN_SYSTEM).contains(&a) && (b < a || b == APP))
}

/// May a process at the level `source` get full access to one at `target`?
/// An unprotected target is open to all; a protected one to a source of at
/// least its type (light 1, full 2) whose signer dominates its signer.
pub fn allows(source: u8, target: u8) -> bool {
    let (ty, signer) = (|p: u8| p & 7, |p: u8| p >> 4);
    if ty(target) == 0 {
        return true;
    }
    ty(source) >= ty(target) && dominates(signer(source), signer(target))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels() {
        let (light, full) = (|s: u8| s << 4 | 1, |s: u8| s << 4 | 2);
        assert!(allows(0, 0) && allows(light(3), 0));
        assert!(!allows(0, light(3)));
        assert!(allows(light(3), light(3)) && !allows(light(3), light(4)));
        assert!(allows(light(6), light(4)) && !allows(light(6), full(4)) && allows(full(6), light(6)));
        assert!(!allows(light(5), light(6)) && allows(full(6), full(5)));
        assert!(allows(full(5), light(8)) && allows(light(8), light(8)) && !allows(full(8), light(3)));
        assert!(!allows(0xF1, 0xF1), "a signer that is not defined");
    }
}
