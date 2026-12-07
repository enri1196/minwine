//! minwine's `eScript` numbers (D752 §3, inferred): 0 is
//! `SCRIPT_UNDEFINED`; script *n* is the *n*-th ISO 15924 code below, the
//! 178 scripts of unicode-script 0.5.9 in ASCII order. A script a later
//! unicode-script adds goes after the last entry, so a number never moves.

use unicode_script::Script;

/// The table: entry *i* is script number *i* + 1.
pub const SCRIPTS: [&[u8; 4]; 178] = [
    b"Adlm", b"Aghb", b"Ahom", b"Arab", b"Armi", b"Armn", b"Avst", b"Bali", b"Bamu", b"Bass", b"Batk", b"Beng",
    b"Berf", b"Bhks", b"Bopo", b"Brah", b"Brai", b"Bugi", b"Buhd", b"Cakm", b"Cans", b"Cari", b"Cham", b"Cher",
    b"Chrs", b"Copt", b"Cpmn", b"Cprt", b"Cyrl", b"Deva", b"Diak", b"Dogr", b"Dsrt", b"Dupl", b"Egyp", b"Elba",
    b"Elym", b"Ethi", b"Gara", b"Geor", b"Glag", b"Gong", b"Gonm", b"Goth", b"Gran", b"Grek", b"Gujr", b"Gukh",
    b"Guru", b"Hang", b"Hani", b"Hano", b"Hatr", b"Hebr", b"Hira", b"Hluw", b"Hmng", b"Hmnp", b"Hung", b"Ital",
    b"Java", b"Jurc", b"Kali", b"Kana", b"Kawi", b"Khar", b"Khmr", b"Khoj", b"Kits", b"Knda", b"Krai", b"Kthi",
    b"Lana", b"Laoo", b"Latn", b"Lepc", b"Limb", b"Lina", b"Linb", b"Lisu", b"Lyci", b"Lydi", b"Mahj", b"Maka",
    b"Mand", b"Mani", b"Marc", b"Medf", b"Mend", b"Merc", b"Mero", b"Mlym", b"Modi", b"Mong", b"Mroo", b"Mtei",
    b"Mult", b"Mymr", b"Nagm", b"Nand", b"Narb", b"Nbat", b"Newa", b"Nkoo", b"Nshu", b"Ogam", b"Olck", b"Onao",
    b"Orkh", b"Orya", b"Osge", b"Osma", b"Ougr", b"Palm", b"Pauc", b"Pcun", b"Perm", b"Phag", b"Phli", b"Phlp",
    b"Phnx", b"Plrd", b"Prti", b"Rjng", b"Rohg", b"Runr", b"Samr", b"Sarb", b"Saur", b"Seal", b"Sgnw", b"Shaw",
    b"Shrd", b"Sidd", b"Sidt", b"Sind", b"Sinh", b"Sogd", b"Sogo", b"Sora", b"Soyo", b"Sund", b"Sunu", b"Sylo",
    b"Syrc", b"Tagb", b"Takr", b"Tale", b"Talu", b"Taml", b"Tang", b"Tavt", b"Tayo", b"Telu", b"Tfng", b"Tglg",
    b"Thaa", b"Thai", b"Tibt", b"Tirh", b"Tnsa", b"Todr", b"Tols", b"Toto", b"Tutg", b"Ugar", b"Vaii", b"Vith",
    b"Wara", b"Wcho", b"Xpeo", b"Xsux", b"Yezi", b"Yiii", b"Zanb", b"Zinh", b"Zyyy", b"Zzzz",
];

/// `SCRIPT_UNDEFINED` (doc).
pub const UNDEFINED: u16 = 0;
/// Common's number (`Zyyy`).
pub const COMMON: u16 = 177;

/// The number of `s`; Common's for a script the table lacks.
#[must_use]
pub fn id_of(s: Script) -> u16 {
    let tag = s.short_name().as_bytes();
    SCRIPTS.iter().position(|t| t[..] == *tag).map_or(COMMON, |i| i as u16 + 1)
}

/// The ISO 15924 code of number `id`; `None` for `SCRIPT_UNDEFINED` and
/// numbers past the table.
#[must_use]
pub fn tag_of(id: u16) -> Option<[u8; 4]> {
    SCRIPTS.get(usize::from(id).checked_sub(1)?).map(|t| **t)
}

/// Whether `c`'s own script (unicode-script's, before any resolution) is
/// number `id`.
#[must_use]
pub fn is_of(c: char, id: u16) -> bool {
    use unicode_script::UnicodeScript;
    id_of(c.script()) == id
}

/// Whether number `id` is a script a font can lack: not Common, Inherited
/// or Unknown, which only borrow their neighbours' scripts.
#[must_use]
pub fn is_real(id: u16) -> bool {
    tag_of(id).is_some_and(|t| !matches!(&t, b"Zyyy" | b"Zinh" | b"Zzzz"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_is_a_unicode_script_code_and_the_numbers_are_fixed() {
        for (i, t) in SCRIPTS.iter().enumerate() {
            let code = core::str::from_utf8(&t[..]).unwrap();
            let s = Script::from_short_name(code).unwrap_or_else(|| panic!("{code}"));
            assert_eq!(id_of(s), i as u16 + 1, "{code}");
        }
        assert!(SCRIPTS.windows(2).all(|w| w[0] < w[1]), "ASCII order");
        assert_eq!(id_of(Script::Latin), 75);
        assert_eq!(id_of(Script::Hebrew), 54);
        assert_eq!(id_of(Script::Arabic), 4);
        assert_eq!(id_of(Script::Common), COMMON);
        assert_eq!(tag_of(75), Some(*b"Latn"));
        assert_eq!(tag_of(UNDEFINED), None);
        assert_eq!(tag_of(179), None);
        assert!(is_of('a', 75) && is_of('\u{5D0}', 54) && !is_of('1', 75));
        assert!(is_real(75) && !is_real(COMMON) && !is_real(176) && !is_real(178) && !is_real(UNDEFINED));
    }
}
