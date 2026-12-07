//! The legacy CryptoAPI's random-number part, as advapi32 exports it
//! (M9 Task 46 step 2, D738 item 6): `CryptAcquireContext`'s argument
//! rules and the process's context table. The bytes come from
//! bcryptprimitives' `ProcessPrng`; nothing here generates any.

use crate::names::{self, Matched};

/// `PROV_RSA_FULL`.
pub const PROV_RSA_FULL: u32 = 1;
/// `PROV_RSA_AES`.
pub const PROV_RSA_AES: u32 = 24;

pub const CRYPT_VERIFYCONTEXT: u32 = 0xF000_0000;
pub const CRYPT_NEWKEYSET: u32 = 0x8;
pub const CRYPT_DELETEKEYSET: u32 = 0x10;
pub const CRYPT_MACHINE_KEYSET: u32 = 0x20;
pub const CRYPT_SILENT: u32 = 0x40;
pub const CRYPT_DEFAULT_CONTAINER_OPTIONAL: u32 = 0x80;

pub const NTE_BAD_UID: u32 = 0x8009_0001;
pub const NTE_BAD_FLAGS: u32 = 0x8009_0009;
pub const NTE_NO_MEMORY: u32 = 0x8009_000E;
pub const NTE_BAD_KEYSET: u32 = 0x8009_0016;
pub const NTE_PROV_TYPE_NOT_DEF: u32 = 0x8009_0017;
pub const NTE_KEYSET_NOT_DEF: u32 = 0x8009_0019;
pub const NTE_PROV_TYPE_NO_MATCH: u32 = 0x8009_001B;
pub const NTE_BAD_KEYSET_PARAM: u32 = 0x8009_001F;
pub const ERROR_INVALID_PARAMETER: u32 = 87;
pub const ERROR_NOT_SUPPORTED: u32 = 50;

/// The Microsoft providers minwine answers for, with their types (Learn,
/// "Microsoft Cryptographic Service Providers").
const PROVIDERS: [(&str, u32); 4] = [
    ("Microsoft Base Cryptographic Provider v1.0", PROV_RSA_FULL),
    ("Microsoft Enhanced Cryptographic Provider v1.0", PROV_RSA_FULL),
    ("Microsoft Strong Cryptographic Provider", PROV_RSA_FULL),
    ("Microsoft Enhanced RSA and AES Cryptographic Provider", PROV_RSA_AES),
];

const VALID_FLAGS: u32 = CRYPT_VERIFYCONTEXT
    | CRYPT_NEWKEYSET
    | CRYPT_DELETEKEYSET
    | CRYPT_MACHINE_KEYSET
    | CRYPT_SILENT
    | CRYPT_DEFAULT_CONTAINER_OPTIONAL;

/// `CryptAcquireContext`'s answer for its arguments: `Ok(type)` for a
/// verification context of that provider type, or the error. `provider`
/// reads the provider name's unit `i` (`None`: NULL), `container` says
/// whether a container name was given.
pub fn acquire(
    provider: Option<&mut dyn FnMut(usize) -> u16>,
    container: bool,
    ptype: u32,
    flags: u32,
) -> Result<u32, u32> {
    if flags & !VALID_FLAGS != 0 {
        return Err(NTE_BAD_FLAGS);
    }
    let verify = flags & CRYPT_VERIFYCONTEXT == CRYPT_VERIFYCONTEXT;
    if flags & CRYPT_VERIFYCONTEXT != 0 && !verify {
        // Part of the 0xF0000000 mask is not the flag.
        return Err(NTE_BAD_FLAGS);
    }
    if verify && flags & (CRYPT_NEWKEYSET | CRYPT_DELETEKEYSET) != 0 {
        return Err(NTE_BAD_FLAGS);
    }
    if flags & CRYPT_NEWKEYSET != 0 && flags & CRYPT_DELETEKEYSET != 0 {
        return Err(NTE_BAD_FLAGS);
    }
    if !matches!(ptype, PROV_RSA_FULL | PROV_RSA_AES) {
        return Err(NTE_PROV_TYPE_NOT_DEF);
    }
    if let Some(read) = provider {
        let list: [&str; 4] = PROVIDERS.map(|(n, _)| n);
        match names::compare(&list, read) {
            Matched::Exact(i) | Matched::OtherCase(i, _) => {
                if PROVIDERS[i].1 != ptype {
                    return Err(NTE_PROV_TYPE_NO_MATCH);
                }
            }
            Matched::Empty | Matched::None => return Err(NTE_KEYSET_NOT_DEF),
        }
    }
    if verify {
        return if container { Err(NTE_BAD_KEYSET_PARAM) } else { Ok(ptype) };
    }
    // minwine keeps no key containers (D738: `limit crypt-keysets`).
    if flags & CRYPT_NEWKEYSET != 0 { Err(ERROR_NOT_SUPPORTED) } else { Err(NTE_BAD_KEYSET) }
}

/// How many contexts a process may hold at once.
pub const SLOTS: usize = 1024;
/// The first handle; each slot's is 16 more than the last.
pub const HANDLE_BASE: u64 = 0x4341_0000;

/// The process's live contexts: each slot holds the provider type, 0 when
/// free. A handle is a number derived from its slot, never a pointer.
#[derive(Debug)]
pub struct Contexts {
    slots: [u8; SLOTS],
}

impl Default for Contexts {
    fn default() -> Self {
        Self::new()
    }
}

impl Contexts {
    pub const fn new() -> Contexts {
        Contexts { slots: [0; SLOTS] }
    }

    /// A new context of type `ptype`, or `NTE_NO_MEMORY` when all are taken.
    pub fn open(&mut self, ptype: u32) -> Result<u64, u32> {
        let i = self.slots.iter().position(|&t| t == 0).ok_or(NTE_NO_MEMORY)?;
        self.slots[i] = ptype as u8;
        Ok(HANDLE_BASE + 16 * i as u64)
    }

    fn slot(h: u64) -> Option<usize> {
        let off = h.checked_sub(HANDLE_BASE)?;
        (off % 16 == 0 && off / 16 < SLOTS as u64).then_some((off / 16) as usize)
    }

    /// Is `h` a live context?
    pub fn live(&self, h: u64) -> bool {
        Self::slot(h).is_some_and(|i| self.slots[i] != 0)
    }

    /// Release `h`; false when it is not a live context.
    pub fn close(&mut self, h: u64) -> bool {
        match Self::slot(h) {
            Some(i) if self.slots[i] != 0 => {
                self.slots[i] = 0;
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(s: &str) -> impl FnMut(usize) -> u16 + '_ {
        move |i| s.encode_utf16().nth(i).unwrap_or(0)
    }

    fn acq(p: Option<&str>, container: bool, ptype: u32, flags: u32) -> Result<u32, u32> {
        match p {
            Some(s) => {
                let mut r = name(s);
                acquire(Some(&mut r), container, ptype, flags)
            }
            None => acquire(None, container, ptype, flags),
        }
    }

    #[test]
    fn verification_contexts() {
        assert_eq!(acq(None, false, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT), Ok(1));
        assert_eq!(acq(None, false, PROV_RSA_AES, CRYPT_VERIFYCONTEXT | CRYPT_SILENT), Ok(24));
        assert_eq!(acq(Some("microsoft strong cryptographic provider"), false, 1, CRYPT_VERIFYCONTEXT), Ok(1));
        assert_eq!(
            acq(Some("Microsoft Enhanced RSA and AES Cryptographic Provider"), false, 24, CRYPT_VERIFYCONTEXT),
            Ok(24)
        );
        assert_eq!(acq(None, true, 1, CRYPT_VERIFYCONTEXT), Err(NTE_BAD_KEYSET_PARAM));
    }

    #[test]
    fn errors() {
        assert_eq!(acq(None, false, 1, 0x100), Err(NTE_BAD_FLAGS));
        assert_eq!(acq(None, false, 1, 0x1000_0000), Err(NTE_BAD_FLAGS));
        assert_eq!(acq(None, false, 1, CRYPT_VERIFYCONTEXT | CRYPT_NEWKEYSET), Err(NTE_BAD_FLAGS));
        assert_eq!(acq(None, false, 1, CRYPT_NEWKEYSET | CRYPT_DELETEKEYSET), Err(NTE_BAD_FLAGS));
        assert_eq!(acq(None, false, 3, CRYPT_VERIFYCONTEXT), Err(NTE_PROV_TYPE_NOT_DEF));
        assert_eq!(
            acq(Some("Microsoft Base Cryptographic Provider v1.0"), false, 24, CRYPT_VERIFYCONTEXT),
            Err(NTE_PROV_TYPE_NO_MATCH)
        );
        assert_eq!(acq(Some("No Such Provider"), false, 1, CRYPT_VERIFYCONTEXT), Err(NTE_KEYSET_NOT_DEF));
        assert_eq!(acq(Some(""), false, 1, CRYPT_VERIFYCONTEXT), Err(NTE_KEYSET_NOT_DEF));
        // Key containers.
        assert_eq!(acq(None, true, 1, 0), Err(NTE_BAD_KEYSET));
        assert_eq!(acq(None, false, 1, CRYPT_DELETEKEYSET), Err(NTE_BAD_KEYSET));
        assert_eq!(acq(None, true, 1, CRYPT_NEWKEYSET), Err(ERROR_NOT_SUPPORTED));
    }

    #[test]
    fn the_context_table() {
        let mut t = Contexts::new();
        let a = t.open(1).unwrap();
        let b = t.open(24).unwrap();
        assert_ne!(a, b);
        assert!(t.live(a) && t.live(b));
        assert!(!t.live(0) && !t.live(a + 1) && !t.live(HANDLE_BASE + 16 * SLOTS as u64));
        assert!(t.close(a));
        assert!(!t.close(a) && !t.live(a));
        for _ in 0..SLOTS - 1 {
            t.open(1).unwrap();
        }
        assert_eq!(t.open(1), Err(NTE_NO_MEMORY));
    }
}
