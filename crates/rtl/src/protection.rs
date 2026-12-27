//! Protected processes' levels (D1273), for `RtlTestProtectedAccess`: a
//! `PS_PROTECTION` is a byte of a type (bits 0 to 2), an audit bit and a
//! signer (bits 4 to 7, `PS_PROTECTED_SIGNER`; phnt).

/// `PS_PROTECTED_SIGNER`: antimalware, LSA, Windows' own (Windows, WinTcb,
/// WinSystem) and the last, that of store apps.
const ANTIMALWARE: u8 = 3;
const WINDOWS: u8 = 5;
const WIN_SYSTEM: u8 = 7;
const APP: u8 = 8;

/// Does the signer `a` dominate `b`? One of Windows' own dominates itself and
/// every signer listed before it, any other only itself; antimalware, LSA and
/// Windows' own also apps', which dominates none, not even itself (run
/// 51923981536, D1331).
fn dominates(a: u8, b: u8) -> bool {
    let apps = b == APP && (ANTIMALWARE..=WIN_SYSTEM).contains(&a);
    (1..APP).contains(&a) && b != 0 && (a == b || apps || a >= WINDOWS && b < a)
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
        // The targets each signer opens, a bit each, as Windows answered.
        for (signer, want) in [0, 0x2, 0x4, 0x108, 0x110, 0x13E, 0x17E, 0x1FE, 0].into_iter().enumerate() {
            let open = (0..=8).filter(|&t| allows(full(signer as u8), full(t))).fold(0, |m, t| m | 1 << t);
            assert_eq!(open, want, "signer {signer}");
        }
        assert!(!allows(0xF1, 0xF1), "a signer that is not defined");
    }
}
