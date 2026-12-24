//! Protected processes' levels (D1163), for `RtlTestProtectedAccess`: a
//! `PS_PROTECTION` is a byte of a type (bits 0 to 2), an audit bit and a
//! signer (bits 4 to 7, `PS_PROTECTED_SIGNER`; phnt).

/// The signers each signer dominates, a bit each: none, Authenticode, code
/// generation, antimalware, LSA, Windows, WinTcb, WinSystem and apps, from
/// the published descriptions of Windows' table (inferred, not observed).
const DOMINATES: [u16; 9] = [0x000, 0x002, 0x004, 0x008, 0x010, 0x13E, 0x17E, 0x1FE, 0x000];

/// May a process at the level `source` get full access to one at `target`?
/// An unprotected target is open to all; a protected one to a source of at
/// least its type (light 1, full 2) whose signer dominates its signer.
pub fn allows(source: u8, target: u8) -> bool {
    let (ty, signer) = (|p: u8| p & 7, |p: u8| usize::from(p >> 4));
    if ty(target) == 0 {
        return true;
    }
    ty(source) >= ty(target) && DOMINATES.get(signer(source)).is_some_and(|m| m >> signer(target) & 1 != 0)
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
        assert!(!allows(0xF1, 0x11), "a signer that is not defined");
    }
}
