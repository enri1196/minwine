//! ntdll's locale names (`RtlLocaleNameToLcid`, `RtlLcidToLocaleName` and
//! their kin, D1277) over [`uilang`]'s table of [MS-LCID].
//!
//! phnt gives the flags: each function takes `0x2`, which allows neutral
//! names ("en"), and `RtlLocaleNameToLcid` also `0x1`. As Wine answers, a
//! neutral name without it, an unknown name and an LCID without a name are
//! the first argument's fault. *Inferred*: other flags are the flag
//! argument's fault. "en_US" is "en-US", as run 48995863837 has it in the
//! formatting functions (D838).

use crate::uilang::{self, Lang};

/// Neutral names too.
pub const NEUTRAL: u32 = 0x2;
/// What `RtlLocaleNameToLcid` takes besides; it changes nothing here.
pub const NAME_FLAGS: u32 = NEUTRAL | 0x1;

/// `LOCALE_NAME_MAX_LENGTH`, with the terminator.
pub const MAX_NAME: usize = 85;

const EN_US: u16 = 0x0409;
/// `LOCALE_INVARIANT`.
pub const INVARIANT: u32 = 0x7F;
/// `LOCALE_USER_DEFAULT`, `LOCALE_SYSTEM_DEFAULT`, `LOCALE_CUSTOM_DEFAULT`.
const DEFAULTS: [u32; 3] = [0x400, 0x800, 0xC00];

/// The invariant locale: no name.
const NO_NAME: Lang = Lang { id: INVARIANT as u16, name: "", parent: 0 };

fn allowed(l: Lang, flags: u32) -> Option<Lang> {
    (l.parent != 0 || l.id == NO_NAME.id || flags & NEUTRAL != 0).then_some(l)
}

/// The locale named `name`.
pub fn by_name(name: impl Iterator<Item = u16>, flags: u32) -> Option<Lang> {
    let mut units = [0; MAX_NAME];
    let mut n = 0;
    for u in name {
        *units.get_mut(n)? = if u == u16::from(b'_') { b'-'.into() } else { u };
        n += 1;
    }
    let l = if n == 0 { NO_NAME } else { *uilang::by_name(&units[..n])? };
    allowed(l, flags)
}

/// The locale of `lcid`: a default sort's, or one of the defaults.
pub fn by_lcid(lcid: u32, flags: u32) -> Option<Lang> {
    let l = match lcid {
        INVARIANT => NO_NAME,
        d if DEFAULTS.contains(&d) => *uilang::by_id(EN_US)?,
        id => *uilang::by_id(id.try_into().ok()?)?,
    };
    allowed(l, flags)
}

/// The parent's name: a neutral locale's is the invariant locale.
pub fn parent(l: Lang) -> &'static str {
    uilang::by_id(l.parent).map_or("", |p| p.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(s: &str, flags: u32) -> Option<u16> {
        by_name(s.encode_utf16(), flags).map(|l| l.id)
    }

    #[test]
    fn names() {
        assert_eq!(name("en-US", 0), Some(0x409));
        assert_eq!(name("EN_us", 0), Some(0x409));
        assert_eq!(name("fr-CA", 0), Some(0xC0C));
        assert_eq!(name("", 0), Some(0x7F));
        assert_eq!((name("en", 0), name("en", NEUTRAL)), (None, Some(9)));
        assert_eq!(name("qq-QQ", 3), None);
        assert_eq!(by_name(core::iter::repeat_n(b'a'.into(), 100), 0), None);
    }

    #[test]
    fn lcids_and_parents() {
        let of = |id, flags| by_lcid(id, flags).map(|l| l.name);
        assert_eq!(of(0x409, 0), Some("en-US"));
        assert_eq!(of(0x400, 0), Some("en-US"));
        assert_eq!(of(0x7F, 0), Some(""));
        assert_eq!((of(7, 0), of(7, NEUTRAL)), (None, Some("de")));
        assert_eq!((of(0, 2), of(0x10407, 2), of(u32::MAX, 2)), (None, None, None));
        assert_eq!(by_lcid(0x409, 0).map(parent), Some("en"));
        assert_eq!(by_lcid(9, NEUTRAL).map(parent), Some(""));
        assert_eq!(by_lcid(0x7F, 0).map(parent), Some(""));
    }
}
