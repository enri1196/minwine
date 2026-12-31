//! shlwapi's string functions (M11, D1324): searches, copies with a buffer
//! size, numbers and trimming, from Learn's page of each function. The A and
//! W forms are the same rules on units ([`crate::text`]); how two units
//! compare is the caller's closure, so that the case folding stays with the
//! code page tables. Where Learn is silent the rule here says "inferred".

use crate::text::{NUL, Text, TextMut};

/// `StrChr`, `StrChrN`: the first unit `eq` accepts, among the first `max`
/// units when given, never past the terminator. The terminator itself is
/// never found (inferred from Learn's "or until a NULL character is
/// encountered").
pub fn find_unit(t: &(impl Text + ?Sized), max: Option<usize>, eq: impl Fn(u16) -> bool) -> Option<usize> {
    let mut i = 0;
    while max.is_none_or(|m| i < m) {
        match t.at(i) {
            NUL => return None,
            c if eq(c) => return Some(i),
            _ => i += 1,
        }
    }
    None
}

/// `StrRChr`: the last unit `eq` accepts among the first `n`.
pub fn rfind_unit(t: &(impl Text + ?Sized), n: usize, eq: impl Fn(u16) -> bool) -> Option<usize> {
    (0..n).rev().find(|&i| eq(t.at(i)))
}

/// Does `t` hold the `n` units of `s` at `at`? Never reads past `t`'s
/// terminator: no unit of `s` equals it.
fn holds(
    t: &(impl Text + ?Sized),
    at: usize,
    s: &(impl Text + ?Sized),
    n: usize,
    eq: &impl Fn(u16, u16) -> bool,
) -> bool {
    (0..n).all(|i| {
        let c = t.at(at + i);
        c != NUL && eq(c, s.at(i))
    })
}

/// `StrStr`, `StrStrN`: the first occurrence of `s` that starts among the
/// first `max` units of `t` when given; it may go on past them (run B39). An
/// empty `s` is not found.
pub fn find_str(
    t: &(impl Text + ?Sized),
    max: Option<usize>,
    s: &(impl Text + ?Sized),
    eq: impl Fn(u16, u16) -> bool,
) -> Option<usize> {
    let n = s.len();
    if n == 0 {
        return None;
    }
    let mut i = 0;
    while max.is_none_or(|m| i < m) && t.at(i) != NUL {
        if holds(t, i, s, n, &eq) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// `StrRStrI`: the last occurrence of `s` in `t` that starts among the first
/// `n` units; it may go on past them (run 51923981536). An empty `s` is not
/// found (inferred).
pub fn rfind_str(
    t: &(impl Text + ?Sized),
    n: usize,
    s: &(impl Text + ?Sized),
    eq: impl Fn(u16, u16) -> bool,
) -> Option<usize> {
    let k = s.len();
    if k == 0 {
        return None;
    }
    (0..n).rev().find(|&i| holds(t, i, s, k, &eq))
}

/// Is `c` one of `set`'s units?
fn in_set(set: &(impl Text + ?Sized), c: u16, eq: &impl Fn(u16, u16) -> bool) -> bool {
    find_unit(set, None, |s| eq(c, s)).is_some()
}

/// `StrSpn`: how many units from the start are all in `set`.
pub fn span(t: &(impl Text + ?Sized), set: &(impl Text + ?Sized)) -> usize {
    let same = |a, b| a == b;
    let mut i = 0;
    while t.at(i) != NUL && in_set(set, t.at(i), &same) {
        i += 1;
    }
    i
}

/// `StrCSpn`: how many units from the start are none of them in `set`: the
/// length of `t` when it has none.
pub fn cspan(t: &(impl Text + ?Sized), set: &(impl Text + ?Sized), eq: impl Fn(u16, u16) -> bool) -> usize {
    let mut i = 0;
    while t.at(i) != NUL && !in_set(set, t.at(i), &eq) {
        i += 1;
    }
    i
}

/// `StrPBrk`: the first unit that is in `set`.
pub fn pbrk(t: &(impl Text + ?Sized), set: &(impl Text + ?Sized)) -> Option<usize> {
    let i = cspan(t, set, |a, b| a == b);
    (t.at(i) != NUL).then_some(i)
}

/// Copy `src` to `dst` at `at`, at most `room` units with the terminator,
/// which is always written; where it is. Nothing is written without room.
fn copy_at(dst: &mut (impl TextMut + ?Sized), at: usize, src: &(impl Text + ?Sized), room: usize) -> usize {
    if room == 0 {
        return at;
    }
    let mut i = 0;
    while i + 1 < room {
        let c = src.at(i);
        if c == NUL {
            break;
        }
        dst.put(at + i, c);
        i += 1;
    }
    dst.put(at + i, NUL);
    at + i
}

/// `StrCpyN`: `src` cut to `cch` units with its terminator, which is always
/// there and the last unit written (run 51923981536).
pub fn copy_n(dst: &mut (impl TextMut + ?Sized), src: &(impl Text + ?Sized), cch: usize) {
    copy_at(dst, 0, src, cch);
}

/// `StrNCat`: `src` after `dst`, at most `n` units with the terminator, the
/// last one written (run 51923981536; Learn has `n` be the characters to
/// append, which reads as one more).
pub fn cat_n(dst: &mut (impl TextMut + ?Sized), src: &(impl Text + ?Sized), n: usize) {
    let at = dst.len();
    copy_at(dst, at, src, n);
}

/// `StrCatBuff`: `src` after `dst` in a buffer of `cch` units, cut to fit.
/// A `dst` that already fills the buffer stays as it is (run 51923981536).
pub fn cat_buff(dst: &mut (impl TextMut + ?Sized), src: &(impl Text + ?Sized), cch: usize) {
    let at = dst.len();
    if at < cch {
        copy_at(dst, at, src, cch - at);
    }
}

/// `StrCatChainW`: `src` at unit `at` of a buffer of `cch` units, `None` for
/// the end of what it holds; the terminator's offset. An offset just past the
/// buffer ends the text in its last unit, and one further on writes nothing and
/// comes back as it is (run 51923981536). The end is that of the whole text,
/// however long (run B39).
pub fn cat_chain(
    dst: &mut (impl TextMut + ?Sized),
    cch: usize,
    at: Option<usize>,
    src: &(impl Text + ?Sized),
) -> usize {
    let at = at.unwrap_or_else(|| dst.len());
    match cch.checked_sub(at) {
        Some(0) if cch > 0 => {
            dst.put(cch - 1, NUL);
            cch - 1
        }
        Some(room) => copy_at(dst, at, src, room),
        None => at,
    }
}

/// Learn's "white space" before a number: the C locale's `isspace`
/// (inferred).
fn is_blank(c: u16) -> bool {
    c == u16::from(b' ') || (0x09..=0x0D).contains(&c)
}

fn digit(c: u16, base: u64) -> Option<u64> {
    char::from_u32(u32::from(c)).and_then(|c| c.to_digit(base as u32)).map(u64::from)
}

/// `StrToInt`: decimal digits after at most a `-`. Learn's grammar has blanks
/// and a `+` before them too; Windows answers 0 to both (run 51923981536).
pub fn to_int_plain(t: &(impl Text + ?Sized)) -> Option<i64> {
    let first = t.at(usize::from(t.at(0) == u16::from(b'-')));
    digit(first, 10).and_then(|_| to_int(t, false))
}

/// `StrToIntEx`, `StrToInt64Ex`: the number at the start of `t`, `None` when
/// there is no digit. With `hex` a `0x` makes the number hexadecimal, its sign
/// is ignored, and without a hexadecimal digit after it there is no number. A
/// larger value wraps to its low 32 or 64 bits (all in run 51923981536).
pub fn to_int(t: &(impl Text + ?Sized), hex: bool) -> Option<i64> {
    let mut i = 0;
    while is_blank(t.at(i)) {
        i += 1;
    }
    let minus = t.at(i) == u16::from(b'-');
    if minus || t.at(i) == u16::from(b'+') {
        i += 1;
    }
    let prefix = t.at(i) == u16::from(b'0') && (t.at(i + 1) | 0x20) == u16::from(b'x');
    let base = if hex && prefix { 16 } else { 10 };
    if base == 16 {
        i += 2;
    }
    let mut value = digit(t.at(i), base)?;
    i += 1;
    while let Some(d) = digit(t.at(i), base) {
        value = value.wrapping_mul(base).wrapping_add(d);
        i += 1;
    }
    let value = value as i64;
    Some(if minus && base == 10 { value.wrapping_neg() } else { value })
}

/// `StrTrim`: drop the units of `set` from both ends, in place; true if
/// there were any.
pub fn trim(t: &mut (impl TextMut + ?Sized), set: &(impl Text + ?Sized)) -> bool {
    let n = t.len();
    // Another thread may have made the text longer since.
    let start = span(t, set).min(n);
    let mut end = n;
    while end > start && in_set(set, t.at(end - 1), &|a, b| a == b) {
        end -= 1;
    }
    if start == 0 && end == n {
        return false;
    }
    // The end first, as Windows does: what is left behind the text shows it (run B39).
    if end < n {
        t.put(end, NUL);
    }
    if start > 0 {
        for i in start..end {
            let c = t.at(i);
            t.put(i - start, c);
        }
        t.put(end - start, NUL);
    }
    true
}

/// The lower case of an ASCII letter, as `StrCmpIC` compares.
pub fn lower(c: u16) -> u16 {
    if (0x41..=0x5A).contains(&c) { c + 32 } else { c }
}

/// `StrCmpC`, `StrCmpIC` and their counted forms: the difference between the
/// first two units that differ among the first `max`, by the `value` of each
/// (Learn: ASCII collation, and "returns z - d").
pub fn compare_c(
    a: &(impl Text + ?Sized),
    b: &(impl Text + ?Sized),
    max: Option<usize>,
    value: impl Fn(u16) -> i32,
) -> i32 {
    let mut i = 0;
    while max.is_none_or(|m| i < m) {
        let c = a.at(i);
        let (x, y) = (value(c), value(b.at(i)));
        if x != y {
            return x - y;
        }
        if c == NUL {
            break;
        }
        i += 1;
    }
    0
}

/// The units a counted comparison looks at: up to `n`, or the terminator.
pub fn bounded(t: &(impl Text + ?Sized), n: usize) -> usize {
    (0..n).find(|&i| t.at(i) == NUL).unwrap_or(n)
}

/// `GUIDFromString`: the bytes of the GUID in braces that `text` begins with, and how many
/// of them Windows writes, 16 for a whole one. What follows the closing brace is not looked
/// at, and of a wrong text the parts before the fault count: the first number without its
/// hyphen, the others with what must follow them (run 52348517945).
pub fn guid(text: &(impl Text + ?Sized)) -> ([u8; 16], usize) {
    const DASH: u16 = b'-' as u16;
    const END: u16 = b'}' as u16;
    /// Each number: its place and its bytes, and what follows it.
    const PARTS: [(usize, usize, Option<u16>); 11] = [
        (0, 4, Some(DASH)),
        (4, 2, Some(DASH)),
        (6, 2, Some(DASH)),
        (8, 1, None),
        (9, 1, Some(DASH)),
        (10, 1, None),
        (11, 1, None),
        (12, 1, None),
        (13, 1, None),
        (14, 1, None),
        (15, 1, Some(END)),
    ];
    let mut id = [0; 16];
    if text.at(0) != u16::from(b'{') {
        return (id, 0);
    }
    let mut i = 1;
    for (at, n, after) in PARTS {
        let mut value = 0u32;
        for _ in 0..2 * n {
            let digit = u8::try_from(text.at(i)).ok().and_then(|c| char::from(c).to_digit(16));
            let Some(digit) = digit else { return (id, at) };
            value = value << 4 | digit;
            i += 1;
        }
        id[at..at + n].copy_from_slice(&value.to_le_bytes()[..n]);
        if let Some(after) = after {
            if text.at(i) != after {
                return (id, if at == 0 { n } else { at });
            }
            i += 1;
        }
    }
    (id, 16)
}

/// `SHStripMneumonic`: the character marked with `&` in a menu text, the first
/// one of the text for none, and the text without its markers (Learn's table).
/// With `suffix` (the W form) a whole `(&S)` goes too, with the spaces before
/// it, or after it where the text starts with it. `&&` becomes the `&` it stands
/// for, the last marker counts, and an `&` at the very end stays (runs
/// 52348517945 and 52351796023).
pub fn strip_mnemonic(t: &mut (impl TextMut + ?Sized), suffix: bool) -> u16 {
    const AMP: u16 = b'&' as u16;
    const BLANK: u16 = b' ' as u16;
    let mut key = t.at(0);
    let (mut from, mut to) = (0, 0);
    loop {
        let mut c = t.at(from);
        let next = if c == AMP { t.at(from + 1) } else { NUL };
        if next != NUL {
            from += 1;
            c = next;
        }
        if next != NUL && next != AMP {
            key = next;
            let enclosed = to > 0 && t.at(to - 1) == u16::from(b'(') && t.at(from + 1) == u16::from(b')');
            if suffix && enclosed {
                // The text before the parenthesis, then what follows it.
                from += 2;
                to -= 1;
                if to == 0 {
                    while t.at(from) == BLANK {
                        from += 1;
                    }
                }
                while to > 0 && t.at(to - 1) == BLANK {
                    to -= 1;
                }
                c = t.at(from);
            }
        }
        t.put(to, c);
        if c == NUL {
            return key;
        }
        from += 1;
        to += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::string::String;
    use std::vec::Vec;

    /// A buffer that fails the test when it is read or written outside.
    struct Buf(Vec<u16>);

    impl Text for Buf {
        fn at(&self, i: usize) -> u16 {
            self.0[i]
        }
    }
    impl TextMut for Buf {
        fn put(&mut self, i: usize, c: u16) {
            self.0[i] = c;
        }
    }

    fn w(s: &str) -> Buf {
        Buf(s.encode_utf16().chain([0]).collect())
    }
    /// `s` in a buffer of `cch` units, the rest filled with `~`.
    fn room(s: &str, cch: usize) -> Buf {
        let mut v = w(s).0;
        v.resize(cch, u16::from(b'~'));
        Buf(v)
    }
    fn text(b: &Buf) -> String {
        String::from_utf16_lossy(&b.0[..b.len()])
    }
    fn same(a: u16, b: u16) -> bool {
        a == b
    }
    fn ascii(a: u16, b: u16) -> bool {
        crate::text::upper(a) == crate::text::upper(b)
    }
    fn is(c: char) -> impl Fn(u16) -> bool {
        move |u| u == c as u16
    }

    #[test]
    fn units() {
        let t = w("minwine");
        assert_eq!(find_unit(&t, None, is('n')), Some(2));
        assert_eq!(find_unit(&t, Some(2), is('n')), None);
        assert_eq!(find_unit(&t, Some(3), is('n')), Some(2));
        assert_eq!(find_unit(&t, Some(100), is('q')), None);
        assert_eq!(find_unit(&t, None, |c| c == 0), None);
        assert_eq!(rfind_unit(&t, 7, is('n')), Some(5));
        assert_eq!(rfind_unit(&t, 5, is('n')), Some(2));
        assert_eq!(rfind_unit(&t, 0, is('m')), None);
    }

    #[test]
    fn strings() {
        let t = w("tick Tock tick");
        assert_eq!(find_str(&t, None, &w("ck"), same), Some(2));
        assert_eq!(find_str(&t, None, &w("tock"), same), None);
        assert_eq!(find_str(&t, None, &w("tock"), ascii), Some(5));
        assert_eq!(find_str(&t, Some(5), &w("Tock"), same), None);
        assert_eq!(find_str(&t, Some(6), &w("Tock"), same), Some(5));
        assert_eq!(find_str(&t, None, &w("ticker"), same), None);
        assert_eq!(find_str(&t, None, &w(""), same), None);
        assert_eq!(find_str(&w(""), None, &w("a"), same), None);
        assert_eq!(rfind_str(&t, 14, &w("TICK"), ascii), Some(10));
        // An occurrence counts by where it starts.
        assert_eq!(rfind_str(&t, 11, &w("TICK"), ascii), Some(10));
        assert_eq!(rfind_str(&t, 10, &w("TICK"), ascii), Some(0));
        assert_eq!(rfind_str(&t, 1, &w("TICK"), ascii), Some(0));
        assert_eq!(rfind_str(&t, 0, &w("TICK"), ascii), None);
        assert_eq!(rfind_str(&t, 14, &w("ticks"), ascii), None);
        assert_eq!(rfind_str(&t, 14, &w(""), ascii), None);
    }

    #[test]
    fn sets() {
        let t = w("2026-12-25");
        assert_eq!(span(&t, &w("0123456789")), 4);
        assert_eq!(span(&t, &w("0123456789-")), 10);
        assert_eq!(span(&t, &w("")), 0);
        assert_eq!(cspan(&t, &w("/-"), same), 4);
        assert_eq!(cspan(&t, &w("/"), same), 10);
        assert_eq!(cspan(&w("path"), &w("T"), same), 4);
        assert_eq!(cspan(&w("path"), &w("T"), ascii), 2);
        assert_eq!(pbrk(&t, &w("51")), Some(5));
        assert_eq!(pbrk(&t, &w("xyz")), None);
    }

    #[test]
    fn copies_stay_in_their_buffer() {
        let mut b = room("", 4);
        copy_n(&mut b, &w("wine"), 4);
        assert_eq!(text(&b), "win");
        copy_n(&mut b, &w("o"), 4);
        assert_eq!(text(&b), "o");
        copy_n(&mut b, &w("xx"), 0);
        assert_eq!(text(&b), "o");

        let mut b = room("ab", 6);
        cat_n(&mut b, &w("cdefgh"), 4);
        assert_eq!(text(&b), "abcde");
        cat_n(&mut b, &w("f"), 1);
        assert_eq!(text(&b), "abcde");
        cat_n(&mut b, &w("f"), 0);
        assert_eq!(text(&b), "abcde");
        let mut b = room("ab", 4);
        cat_n(&mut b, &w("cdefgh"), 2);
        assert_eq!(text(&b), "abc");
        // The room left as the count.
        let mut b = room("ab", 5);
        cat_n(&mut b, &w("cdefgh"), 3);
        assert_eq!(text(&b), "abcd");
        let mut b = room("ab", 5);
        cat_buff(&mut b, &w("cdefgh"), 5);
        assert_eq!(text(&b), "abcd");
        cat_buff(&mut b, &w("z"), 5);
        assert_eq!(text(&b), "abcd");
        cat_buff(&mut b, &w("z"), 3);
        assert_eq!(text(&b), "abcd");
    }

    #[test]
    fn chains() {
        let mut b = room("one", 10);
        let at = cat_chain(&mut b, 10, None, &w("two"));
        assert_eq!((at, text(&b).as_str()), (6, "onetwo"));
        let at = cat_chain(&mut b, 10, Some(at), &w("three"));
        assert_eq!((at, text(&b).as_str()), (9, "onetwothr"));
        assert_eq!(cat_chain(&mut b, 10, Some(at), &w("x")), 9);
        assert_eq!(cat_chain(&mut b, 10, Some(11), &w("x")), 11);
        assert_eq!(cat_chain(&mut b, 0, Some(0), &w("x")), 0);
        assert_eq!(text(&b), "onetwothr");
        // Just past the size: the text ends there.
        for at in [Some(3), None] {
            let mut full = w("aaa");
            assert_eq!(cat_chain(&mut full, 3, at, &w("b")), 2);
            assert_eq!(text(&full), "aa");
        }
        // Longer than the size says (run B39).
        let mut b = w("x+");
        assert_eq!(cat_chain(&mut b, 0, None, &w("9")), 2);
        assert_eq!(cat_chain(&mut b, 1, None, &w("9")), 2);
        assert_eq!(text(&b), "x+");
    }

    #[test]
    fn numbers_by_learns_grammar() {
        let dec = |s: &str| to_int(&w(s), false);
        let hex = |s: &str| to_int(&w(s), true);
        // The page's own examples.
        assert_eq!(dec("123"), Some(123));
        assert_eq!(dec("12b34"), Some(12));
        assert_eq!(hex("-0x1"), Some(1));
        assert_eq!(hex("0x00am123"), Some(10));
        // Each optional part, alone and together.
        assert_eq!(dec("\t \n+7"), Some(7));
        assert_eq!(dec(" -45 "), Some(-45));
        assert_eq!(hex("  +0XfE"), Some(0xFE));
        assert_eq!(hex("-31"), Some(-31));
        // What is no number.
        for s in ["", " ", "+", "-", "--1", "+ 1", "x10", "/", ":"] {
            assert_eq!((dec(s), hex(s)), (None, None), "{s:?}");
        }
        assert_eq!(dec("0x1f"), Some(0));
        assert_eq!((hex("0xg"), hex("0x"), dec("0x")), (None, None, Some(0)));
        // Digits of other scripts are not Learn's "decimal digits".
        assert_eq!(dec("\u{0663}"), None);
        // The low bits of what is too large.
        assert_eq!(dec("4294967297").map(|v| v as i32), Some(1));
        assert_eq!(hex("0x10000000000000002"), Some(2));
        assert_eq!(dec("-9223372036854775808"), Some(i64::MIN));
    }

    #[test]
    fn numbers_without_blanks() {
        let n = |s: &str| to_int_plain(&w(s));
        assert_eq!([n("73"), n("-8 left"), n("0x1f")], [Some(73), Some(-8), Some(0)]);
        for s in ["", "-", " 73", "\t73", "+73", "- 8", "--8", "-+8", "x"] {
            assert_eq!(n(s), None, "{s:?}");
        }
    }

    #[test]
    fn trims() {
        let t = |s: &str, set: &str| {
            let mut b = w(s);
            let r = trim(&mut b, &w(set));
            (r, text(&b))
        };
        assert_eq!(t("__name_", "_"), (true, "name".into()));
        assert_eq!(t("name", "_"), (false, "name".into()));
        assert_eq!(t("a_b", "_"), (false, "a_b".into()));
        assert_eq!(t("<>", "><"), (true, String::new()));
        assert_eq!(t("", "x"), (false, String::new()));
        assert_eq!(t("right..", "."), (true, "right".into()));
        assert_eq!(t("x", ""), (false, "x".into()));
    }

    #[test]
    fn c_order() {
        let compare_c = |a: &Buf, b: &Buf, max, fold: bool| {
            super::compare_c(a, b, max, |c| i32::from(if fold { lower(c) } else { c }))
        };
        // The pages' example, whole and by its first four characters.
        assert_eq!(compare_c(&w("abczb"), &w("abcdefg"), None, true), i32::from(b'z') - i32::from(b'd'));
        assert!(compare_c(&w("abczb"), &w("abcdefg"), Some(4), false) > 0);
        assert_eq!(compare_c(&w("abczb"), &w("abcdefg"), Some(3), false), 0);
        assert_eq!(compare_c(&w("Key"), &w("kEY"), None, true), 0);
        assert!(compare_c(&w("Key"), &w("key"), None, false) < 0);
        // `_` is between the cases: folding is to lower case.
        assert!(compare_c(&w("_"), &w("A"), None, true) < 0);
        assert!(compare_c(&w("ab"), &w("abc"), Some(9), false) < 0);
        assert_eq!(compare_c(&w("a"), &w("b"), Some(0), false), 0);
        // Only ASCII is folded.
        assert!(compare_c(&w("\u{C9}"), &w("\u{E9}"), None, true) < 0);
    }

    #[test]
    fn counted_lengths() {
        assert_eq!(bounded(&w("abc"), 2), 2);
        assert_eq!(bounded(&w("abc"), 3), 3);
        assert_eq!(bounded(&w("abc"), 9), 3);
        assert_eq!(bounded(&w("abc"), 0), 0);
    }

    #[test]
    fn mnemonics() {
        let strip = |s: &str, suffix: bool| {
            let mut b = w(s);
            let r = strip_mnemonic(&mut b, suffix);
            (char::from_u32(u32::from(r)).unwrap(), text(&b))
        };
        // Learn's table, whose second line is the W form's alone.
        assert_eq!(strip("Str&ing", false), ('i', "String".into()));
        assert_eq!(strip("String (&S)", true), ('S', "String".into()));
        assert_eq!(strip("String (&S)", false), ('S', "String (S)".into()));
        // Without a marker it is the first character.
        assert_eq!(strip("Quit", true), ('Q', "Quit".into()));
        assert_eq!(strip("Cut && &paste", true), ('p', "Cut & paste".into()));
        assert_eq!(strip("End&", true), ('E', "End&".into()));
        assert_eq!(strip("(&F)...", true), ('F', "...".into()));
        assert_eq!(strip("", true), ('\0', String::new()));
    }
}
