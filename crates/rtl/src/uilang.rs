//! UI languages (M9 Task 41, D666 item 2, D667 items 2 and 3): the
//! language table, the two list forms, and the rules by which 26100
//! resolves the thread's preferred UI languages, as native run r1 of
//! `m9_uilang_probe` shows them
//! (`docs/m9-evidence/task41-uilang-r1-windows/`). ntdll keeps the state
//! (the TEB fields and the process list) and calls these on guest memory.
//!
//! - **The table** maps a LANGID to its name and its neutral parent. Its
//!   values are Microsoft's open specification [MS-LCID] (documented
//!   provenance, D666 item 1): a name outside it is not accepted.
//! - **The forms.** `MUI_LANGUAGE_NAME` writes names ("en-US");
//!   `MUI_LANGUAGE_ID` writes the LANGID as four hex digits ("0409").
//! - **Resolution** ([`resolve`]). The thread's list, then the process's,
//!   then the user's, each language once. In the plain list an installed
//!   language is followed by its neutral parent ("en-US", "en"); in the
//!   merged list (`MUI_MERGE_*` flags) every language is.
//! - **Sets** ([`parse_list`]) keep at most [`MAX_SET`] languages, each
//!   once, in the order given (r1 `set-six`: num=5; `set-duplicate`:
//!   num=1).

/// One language of the table: its LANGID, its name and the LANGID of its
/// neutral parent (0 for a neutral language).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lang {
    pub id: u16,
    pub name: &'static str,
    pub parent: u16,
}

const fn l(id: u16, name: &'static str, parent: u16) -> Lang {
    Lang { id, name, parent }
}

/// The languages minwine knows by name and LANGID ([MS-LCID] 2.2,
/// "LCID Structure", and its language tag table): the neutral languages,
/// then the specific ones with their neutral parent.
pub const TABLE: &[Lang] = &[
    l(0x0001, "ar", 0),
    l(0x0002, "bg", 0),
    l(0x0003, "ca", 0),
    l(0x0004, "zh-Hans", 0),
    l(0x0005, "cs", 0),
    l(0x0006, "da", 0),
    l(0x0007, "de", 0),
    l(0x0008, "el", 0),
    l(0x0009, "en", 0),
    l(0x000A, "es", 0),
    l(0x000B, "fi", 0),
    l(0x000C, "fr", 0),
    l(0x000D, "he", 0),
    l(0x000E, "hu", 0),
    l(0x000F, "is", 0),
    l(0x0010, "it", 0),
    l(0x0011, "ja", 0),
    l(0x0012, "ko", 0),
    l(0x0013, "nl", 0),
    l(0x0015, "pl", 0),
    l(0x0016, "pt", 0),
    l(0x0018, "ro", 0),
    l(0x0019, "ru", 0),
    l(0x001A, "hr", 0),
    l(0x001B, "sk", 0),
    l(0x001D, "sv", 0),
    l(0x001E, "th", 0),
    l(0x001F, "tr", 0),
    l(0x0021, "id", 0),
    l(0x0022, "uk", 0),
    l(0x0024, "sl", 0),
    l(0x0025, "et", 0),
    l(0x0026, "lv", 0),
    l(0x0027, "lt", 0),
    l(0x002A, "vi", 0),
    l(0x7C04, "zh-Hant", 0),
    l(0x0401, "ar-SA", 0x0001),
    l(0x0402, "bg-BG", 0x0002),
    l(0x0403, "ca-ES", 0x0003),
    l(0x0404, "zh-TW", 0x7C04),
    l(0x0405, "cs-CZ", 0x0005),
    l(0x0406, "da-DK", 0x0006),
    l(0x0407, "de-DE", 0x0007),
    l(0x0408, "el-GR", 0x0008),
    l(0x0409, "en-US", 0x0009),
    l(0x040B, "fi-FI", 0x000B),
    l(0x040C, "fr-FR", 0x000C),
    l(0x040D, "he-IL", 0x000D),
    l(0x040E, "hu-HU", 0x000E),
    l(0x040F, "is-IS", 0x000F),
    l(0x0410, "it-IT", 0x0010),
    l(0x0411, "ja-JP", 0x0011),
    l(0x0412, "ko-KR", 0x0012),
    l(0x0413, "nl-NL", 0x0013),
    l(0x0415, "pl-PL", 0x0015),
    l(0x0416, "pt-BR", 0x0016),
    l(0x0418, "ro-RO", 0x0018),
    l(0x0419, "ru-RU", 0x0019),
    l(0x041A, "hr-HR", 0x001A),
    l(0x041B, "sk-SK", 0x001B),
    l(0x041D, "sv-SE", 0x001D),
    l(0x041E, "th-TH", 0x001E),
    l(0x041F, "tr-TR", 0x001F),
    l(0x0421, "id-ID", 0x0021),
    l(0x0422, "uk-UA", 0x0022),
    l(0x0424, "sl-SI", 0x0024),
    l(0x0425, "et-EE", 0x0025),
    l(0x0426, "lv-LV", 0x0026),
    l(0x0427, "lt-LT", 0x0027),
    l(0x042A, "vi-VN", 0x002A),
    l(0x0804, "zh-CN", 0x0004),
    l(0x0807, "de-CH", 0x0007),
    l(0x0809, "en-GB", 0x0009),
    l(0x080A, "es-MX", 0x000A),
    l(0x080C, "fr-BE", 0x000C),
    l(0x0810, "it-CH", 0x0010),
    l(0x0813, "nl-BE", 0x0013),
    l(0x0816, "pt-PT", 0x0016),
    l(0x081D, "sv-FI", 0x001D),
    l(0x0C04, "zh-HK", 0x7C04),
    l(0x0C07, "de-AT", 0x0007),
    l(0x0C09, "en-AU", 0x0009),
    l(0x0C0A, "es-ES", 0x000A),
    l(0x0C0C, "fr-CA", 0x000C),
    l(0x1004, "zh-SG", 0x0004),
    l(0x1007, "de-LU", 0x0007),
    l(0x1009, "en-CA", 0x0009),
    l(0x100C, "fr-CH", 0x000C),
    l(0x1409, "en-NZ", 0x0009),
    l(0x1809, "en-IE", 0x0009),
    l(0x1C09, "en-ZA", 0x0009),
    l(0x4009, "en-IN", 0x0009),
];

/// The language with LANGID `id`.
pub fn by_id(id: u16) -> Option<&'static Lang> {
    TABLE.iter().find(|x| x.id == id)
}

/// The language named `units` (compared without regard to ASCII case).
pub fn by_name(units: &[u16]) -> Option<&'static Lang> {
    TABLE.iter().find(|x| {
        x.name.len() == units.len()
            && x.name.bytes().zip(units).all(|(a, &b)| b < 0x80 && (b as u8).eq_ignore_ascii_case(&a))
    })
}

/// The neutral parent of `id`, if it has one.
pub fn parent(id: u16) -> Option<u16> {
    by_id(id).map(|x| x.parent).filter(|&p| p != 0)
}

/// How a list is written: names or four-digit LANGIDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Id,
    Name,
}

/// `MUI_LANGUAGE_ID`, `MUI_LANGUAGE_NAME`.
pub const MUI_LANGUAGE_ID: u32 = 0x4;
pub const MUI_LANGUAGE_NAME: u32 = 0x8;

/// The form `flags` names: ID with `MUI_LANGUAGE_ID` alone, else names
/// (flags 0 means names, r1 `set-flags0`). Both together are the caller's
/// error to reject.
pub fn form(flags: u32) -> Form {
    if flags & MUI_LANGUAGE_ID != 0 && flags & MUI_LANGUAGE_NAME == 0 { Form::Id } else { Form::Name }
}

/// One language of a list in `form` ("0409" for a LANGID: four hex digits,
/// as r1's `0x4` queries print them, upper case for A to F).
pub fn parse_one(units: &[u16], form: Form) -> Option<u16> {
    match form {
        Form::Name => by_name(units).map(|x| x.id),
        Form::Id => {
            if units.is_empty() || units.len() > 4 {
                return None;
            }
            let mut v = 0u16;
            for &u in units {
                let d = char::from_u32(u32::from(u))?.to_digit(16)?;
                v = (v << 4) | d as u16;
            }
            by_id(v).map(|x| x.id)
        }
    }
}

/// The most languages a thread or process list keeps (r1 `set-six`: six
/// given, five kept).
pub const MAX_SET: usize = 5;

/// The most languages a resolved list can hold: a thread and a process
/// list with a parent each, and the user's.
pub const MAX_LIST: usize = 4 * MAX_SET + 4;

/// A list of LANGIDs, each once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ids {
    ids: [u16; MAX_LIST],
    len: usize,
}

impl Default for Ids {
    fn default() -> Self {
        Self::new()
    }
}

impl Ids {
    pub const fn new() -> Self {
        Self { ids: [0; MAX_LIST], len: 0 }
    }

    pub fn as_slice(&self) -> &[u16] {
        &self.ids[..self.len]
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn contains(&self, id: u16) -> bool {
        self.as_slice().contains(&id)
    }

    /// Add `id` at the end unless it is there already (or the list is full).
    pub fn push(&mut self, id: u16) {
        if !self.contains(id) && self.len < MAX_LIST {
            self.ids[self.len] = id;
            self.len += 1;
        }
    }

    pub fn from_slice(ids: &[u16]) -> Self {
        let mut out = Self::new();
        for &id in ids {
            out.push(id);
        }
        out
    }
}

/// Why a list to set was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invalid {
    /// A language the table does not know (`STATUS_UNSUCCESSFUL`, Win32
    /// 31: r1 `set-invalid`).
    Language,
}

/// The languages of the multi-string `units` (each terminated by a NUL,
/// the list by an empty string; `units` may stop at the list's end) in
/// `form`: each once, at most [`MAX_SET`], in order.
pub fn parse_list(units: &[u16], form: Form) -> Result<Ids, Invalid> {
    let mut out = Ids::new();
    let mut kept = 0;
    for item in units.split(|&u| u == 0) {
        if item.is_empty() {
            break;
        }
        let id = parse_one(item, form).ok_or(Invalid::Language)?;
        if !out.contains(id) && kept < MAX_SET {
            out.push(id);
            kept += 1;
        }
    }
    Ok(out)
}

/// The thread's resolved list: `thread`, then `process`, then `user`, each
/// language once. A language is followed by its neutral parent when
/// `merged`, or when it is `installed` (r1 `set-two-thread`: en-US, en,
/// en-GB; `set-six-merged`: de-DE, de; `set2-nosnap`: en-GB, en-US, en
/// plain, en-GB, en, en-US merged).
pub fn resolve(thread: &[u16], process: &[u16], user: &[u16], installed: &[u16], merged: bool) -> Ids {
    let mut out = Ids::new();
    for &id in thread.iter().chain(process).chain(user) {
        out.push(id);
        if (merged || installed.contains(&id))
            && let Some(p) = parent(id)
        {
            out.push(p);
        }
    }
    out
}

/// The units of `id` in `form` into `out`; how many.
pub fn write_one(id: u16, form: Form, out: &mut [u16; 16]) -> usize {
    match form {
        Form::Name => {
            let name = by_id(id).map_or("", |x| x.name);
            for (i, b) in name.bytes().enumerate() {
                out[i] = u16::from(b);
            }
            name.len()
        }
        Form::Id => {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            for (i, slot) in out.iter_mut().take(4).enumerate() {
                *slot = u16::from(HEX[usize::from(id >> (12 - 4 * i)) & 15]);
            }
            4
        }
    }
}

/// The longest multi-string [`multi`] writes: [`MAX_LIST`] items of up to
/// 15 units and their NULs, and the final NUL.
pub const MULTI_MAX: usize = MAX_LIST * 16 + 1;

/// `ids` as a multi-string in `form`: each item and its NUL, then one more
/// NUL (two NULs for an empty list). The units and their count.
pub fn multi(ids: &[u16], form: Form) -> ([u16; MULTI_MAX], usize) {
    let mut out = [0u16; MULTI_MAX];
    let mut n = 0;
    let mut one = [0u16; 16];
    for &id in ids {
        let k = write_one(id, form, &mut one);
        out[n..n + k].copy_from_slice(&one[..k]);
        n += k + 1;
    }
    if ids.is_empty() {
        n += 1;
    }
    (out, n + 1)
}

/// How many leading units of the multi-string `m` a buffer of `cap` units
/// takes when it is too small for all of it: the whole items that fit with
/// room left for the final NUL (r1 `query-GetThreadPreferredUILanguages-0x0-short`:
/// "en-US" of "en-US", "en" in 9 units).
pub fn fitting_prefix(m: &[u16], cap: usize) -> usize {
    let mut pos = 0;
    while pos < m.len() && m[pos] != 0 {
        let end = pos + m[pos..].iter().position(|&u| u == 0).unwrap_or(m.len() - pos) + 1;
        if end + 1 > cap {
            break;
        }
        pos = end;
    }
    pos
}

/// `VerLanguageName`'s text for `id` (D667 item 3): English (United
/// States) for 0x0409, else "Language Neutral", the name 26100 gives a
/// LANGID it does not know (r1 `0x0`, `0x1234`, `0xffff`). Other
/// languages' display names are a named limit: minwine has none with
/// documented provenance.
pub fn display_name(id: u16) -> &'static str {
    if id == 0x0409 { "English (United States)" } else { "Language Neutral" }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::string::String;

    fn w(s: &str) -> [u16; 64] {
        let mut out = [0u16; 64];
        for (i, u) in s.encode_utf16().enumerate() {
            out[i] = u;
        }
        out
    }

    /// A multi-string from `|`-separated items ("" for an empty list).
    fn ms(items: &str) -> ([u16; 64], usize) {
        let mut out = [0u16; 64];
        let mut n = 0;
        for item in items.split('|').filter(|s| !s.is_empty()) {
            for u in item.encode_utf16() {
                out[n] = u;
                n += 1;
            }
            n += 1;
        }
        (out, n + 1)
    }

    fn text(ids: &[u16], form: Form) -> String {
        let (m, n) = multi(ids, form);
        String::from_utf16(&m[..n]).unwrap().replace('\0', "|")
    }

    #[test]
    fn the_table_is_consistent() {
        for (i, x) in TABLE.iter().enumerate() {
            assert!(TABLE[..i].iter().all(|y| y.id != x.id && y.name != x.name), "{} once", x.name);
            if x.parent != 0 {
                let p = by_id(x.parent).expect("parent in the table");
                assert_eq!(p.parent, 0, "{}'s parent is neutral", x.name);
                assert!(x.name.starts_with(p.name.split('-').next().unwrap()), "{} under {}", x.name, p.name);
            }
        }
    }

    #[test]
    fn names_and_ids_parse() {
        let (en, n) = (w("EN-us"), 5);
        assert_eq!(parse_one(&en[..n], Form::Name), Some(0x409));
        assert_eq!(parse_one(&w("0409")[..4], Form::Id), Some(0x409));
        assert_eq!(parse_one(&w("040c")[..4], Form::Id), Some(0x40C));
        assert_eq!(parse_one(&w("0409")[..4], Form::Name), None);
        assert_eq!(parse_one(&w("en-US")[..5], Form::Id), None);
        assert_eq!(parse_one(&w("xx-INVALID")[..10], Form::Name), None);
        assert_eq!(parse_one(&w("1234")[..4], Form::Id), None);
        assert_eq!(form(0), Form::Name);
        assert_eq!(form(4), Form::Id);
        assert_eq!(form(8), Form::Name);
    }

    #[test]
    fn sets_keep_five_languages_once() {
        // r1 set-six: num=5 and ja-JP dropped; set-duplicate: num=1.
        let (six, n) = ms("en-US|en-GB|de-DE|fr-FR|it-IT|ja-JP");
        let got = parse_list(&six[..n], Form::Name).unwrap();
        assert_eq!(got.as_slice(), &[0x409, 0x809, 0x407, 0x40C, 0x410]);
        let (dup, n) = ms("en-US|en-US");
        assert_eq!(parse_list(&dup[..n], Form::Name).unwrap().as_slice(), &[0x409]);
        let (id, n) = ms("0409|0410");
        assert_eq!(parse_list(&id[..n], Form::Id).unwrap().as_slice(), &[0x409, 0x410]);
        let (bad, n) = ms("xx-INVALID");
        assert_eq!(parse_list(&bad[..n], Form::Name), Err(Invalid::Language));
        let (empty, n) = ms("");
        assert!(parse_list(&empty[..n], Form::Name).unwrap().is_empty());
    }

    #[test]
    fn resolution_matches_r1() {
        let user = [0x409];
        let inst = [0x409];
        let r = |t: &[u16], p: &[u16], merged| {
            let ids = resolve(t, p, &user, &inst, merged);
            text(ids.as_slice(), Form::Name)
        };
        // set-initial, set-two, set-six, set-notinstalled, set2-nosnap, proc-de.
        assert_eq!(r(&[], &[], false), "en-US|en||");
        assert_eq!(r(&[0x409, 0x809], &[], false), "en-US|en|en-GB||");
        assert_eq!(r(&[0x409, 0x809, 0x407, 0x40C, 0x410], &[], false), "en-US|en|en-GB|de-DE|fr-FR|it-IT||");
        assert_eq!(r(&[0x409, 0x809, 0x407, 0x40C, 0x410], &[], true), "en-US|en|en-GB|de-DE|de|fr-FR|fr|it-IT|it||");
        assert_eq!(r(&[0x410], &[], false), "it-IT|en-US|en||");
        assert_eq!(r(&[0x410], &[], true), "it-IT|it|en-US|en||");
        assert_eq!(r(&[0x809], &[], false), "en-GB|en-US|en||");
        assert_eq!(r(&[0x809], &[], true), "en-GB|en|en-US||");
        assert_eq!(r(&[0x410], &[0x407], false), "it-IT|de-DE|en-US|en||");
        assert_eq!(r(&[0x410], &[0x407], true), "it-IT|it|de-DE|de|en-US|en||");
        assert_eq!(r(&[], &[0x40C, 0x409], true), "fr-FR|fr|en-US|en||");
        let ids = resolve(&[], &[], &user, &inst, false);
        assert_eq!(text(ids.as_slice(), Form::Id), "0409|0009||");
    }

    #[test]
    fn sizes_and_prefixes_match_r1() {
        // en-US, en: 10 units; IDs 11; the empty list 2.
        assert_eq!(multi(&[0x409, 0x9], Form::Name).1, 10);
        assert_eq!(multi(&[0x409, 0x9], Form::Id).1, 11);
        assert_eq!(multi(&[], Form::Name).1, 2);
        assert_eq!(multi(&[0x409], Form::Name).1, 7);
        let (m, n) = multi(&[0x409, 0x9], Form::Name);
        assert_eq!(fitting_prefix(&m[..n], 9), 6);
        let (m, n) = multi(&[0x409, 0x9], Form::Id);
        assert_eq!(fitting_prefix(&m[..n], 10), 5);
        let (m, n) = multi(&[0x409], Form::Name);
        assert_eq!(fitting_prefix(&m[..n], 6), 0);
        assert_eq!(fitting_prefix(&m[..n], 7), 6);
    }

    #[test]
    fn display_names() {
        assert_eq!(display_name(0x409), "English (United States)");
        assert_eq!(display_name(0), "Language Neutral");
        assert_eq!(display_name(0x1234), "Language Neutral");
    }
}
