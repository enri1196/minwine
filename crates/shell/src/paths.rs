//! shlwapi's other path helpers (M11, D1324), from Learn's page of each:
//! what paths share, relative and shortened paths, the arguments and the
//! icon index after a path, and the tests of a path's form. As in
//! [`crate::legacy`] the A forms are the same rules on bytes; which letters
//! are one is the caller's closure. "Inferred" marks what Learn leaves open.

use crate::legacy;
use crate::text::{BACKSLASH, COLON, DOT, NUL, QUOTE, SLASH, SPACE, Text, TextMut};

const COMMA: u16 = b',' as u16;

fn is_digit(c: u16) -> bool {
    (u16::from(b'0')..=u16::from(b'9')).contains(&c)
}

/// `MAX_PATH`, which the functions without a size count on.
pub const MAX_PATH: usize = 260;

/// The end of a component: a backslash or the terminator.
fn ends(c: u16) -> bool {
    c == BACKSLASH || c == NUL
}

/// Does `t` begin with two backslashes?
fn double(t: &(impl Text + ?Sized)) -> bool {
    t.at(0) == BACKSLASH && t.at(1) == BACKSLASH
}

/// `PathCommonPrefix`: the units of the longest run of whole components that
/// both paths begin with, without the backslash after it but for a drive's
/// root ("C:\"), which "C:" counts for as well (run B39). `\\` alone is none (Learn,
/// `PathRelativePathTo`).
pub fn common_prefix(a: &(impl Text + ?Sized), b: &(impl Text + ?Sized), same: impl Fn(u16, u16) -> bool) -> usize {
    if double(a) != double(b) {
        return 0;
    }
    let mut i = if double(a) { 2 } else { 0 };
    let start = i;
    let mut n = 0;
    loop {
        let (x, y) = (a.at(i), b.at(i));
        if ends(x) && ends(y) && i > start {
            n = i;
            if a.at(i - 1) == COLON && (i == 2 || (x == BACKSLASH && y == BACKSLASH)) {
                n += 1;
            }
        }
        if x == NUL || y == NUL || !same(x, y) {
            return n;
        }
        i += 1;
    }
}

/// `PathIsPrefix`: is every component of `prefix` one of the path's first? A
/// backslash at the prefix's end makes it none but for a root, whose own it
/// is (run 52106714478). An empty prefix is one of every path (runs B38 and B39).
pub fn is_prefix(prefix: &(impl Text + ?Sized), path: &(impl Text + ?Sized), same: impl Fn(u16, u16) -> bool) -> bool {
    common_prefix(prefix, path, same) == prefix.len()
}

/// `PathIsSameRoot`: the first path's root is the second's. A server and its
/// share have one, with a path after it or without (run 52106714478): the separator at
/// the root's end need not be the second's, so `\` is the root of every path (runs B38 and
/// B39).
pub fn is_same_root(
    a: &(impl Text + ?Sized),
    b: &(impl Text + ?Sized),
    ext: bool,
    same: impl Fn(u16, u16) -> bool,
) -> bool {
    let Some(root) = legacy::skip_root(a, ext).filter(|&r| r > 0) else { return false };
    common_prefix(a, b, same) + 1 >= root
}

/// `PathRelativePathTo`: the units of the path from `from` to `to`, `None`
/// when they share no prefix. A file's place is its folder's. A target below
/// the start begins with ".\", the start itself is "." (inferred).
pub fn relative<'a>(
    from: &(impl Text + ?Sized),
    from_is_dir: bool,
    to: &'a (impl Text + ?Sized),
    same: impl Fn(u16, u16) -> bool,
) -> Option<impl Iterator<Item = u16> + 'a> {
    struct Cut<'t, T: ?Sized>(&'t T, usize);
    impl<T: Text + ?Sized> Text for Cut<'_, T> {
        fn at(&self, i: usize) -> u16 {
            if i < self.1 { self.0.at(i) } else { NUL }
        }
    }
    let mut end = from.len();
    if !from_is_dir {
        while end > 0 && from.at(end - 1) != BACKSLASH {
            end -= 1;
        }
    }
    // The backslash after a folder is no component; a drive's root keeps it.
    while end > 0 && from.at(end - 1) == BACKSLASH && !(end == 3 && from.at(1) == COLON) {
        end -= 1;
    }
    let from = Cut(from, end);
    let common = common_prefix(&from, to, same);
    if common == 0 {
        return None;
    }
    let ups =
        (common..end).filter(|&i| from.at(i) != BACKSLASH && (i == common || from.at(i - 1) == BACKSLASH)).count();
    let rest = common + usize::from(to.at(common) == BACKSLASH);
    let n = to.len();
    let dots = (0..ups.max(1)).flat_map(move |i| {
        let sep = if i > 0 { &[BACKSLASH][..] } else { &[] };
        let dots = if ups == 0 { &[DOT][..] } else { &[DOT, DOT] };
        sep.iter().chain(dots).copied()
    });
    let sep = (rest < n).then_some(BACKSLASH);
    Some(dots.chain(sep).chain((rest..n).map(|i| to.at(i))))
}

/// `PathFindNextComponent`: where the text after the first backslash starts, or after the
/// second when they are two (runs B38 and B39), or the terminator; `None` for an empty path.
pub fn next_component(t: &(impl Text + ?Sized)) -> Option<usize> {
    if t.is_empty() {
        return None;
    }
    let mut i = 0;
    while !ends(t.at(i)) {
        i += 1;
    }
    Some((i..i + 2).find(|&i| t.at(i) != BACKSLASH).unwrap_or(i + 2))
}

/// `PathFindSuffixArray`: where the suffix `s` starts when `t` ends with it,
/// case included.
pub fn suffix(t: &(impl Text + ?Sized), s: &(impl Text + ?Sized)) -> Option<usize> {
    let (n, m) = (t.len(), s.len());
    let at = n.checked_sub(m)?;
    (0..m).all(|i| t.at(at + i) == s.at(i)).then_some(at)
}

/// The first space outside quotation marks, or the terminator.
fn command_end(t: &(impl Text + ?Sized)) -> usize {
    let (mut i, mut quoted) = (0, false);
    loop {
        match t.at(i) {
            NUL => return i,
            SPACE if !quoted => return i,
            QUOTE => quoted = !quoted,
            _ => {}
        }
        i += 1;
    }
}

/// `PathGetArgs`: where the arguments start, after the spaces that separate
/// them (inferred for more than one), or the terminator. Quotation marks
/// hold spaces together (inferred).
pub fn args(t: &(impl Text + ?Sized)) -> usize {
    let mut i = command_end(t);
    while t.at(i) == SPACE {
        i += 1;
    }
    i
}

/// `PathRemoveArgs`: the path without its arguments and the spaces before
/// them. The last of these becomes a terminator too, so that the arguments
/// stand after one (run 52348517945).
pub fn remove_args(t: &mut (impl TextMut + ?Sized)) {
    let (end, args) = (command_end(t), args(t));
    if args > end {
        t.put(end, NUL);
        if t.at(args) != NUL {
            t.put(args - 1, NUL);
        }
    }
}

pub const GCT_INVALID: u32 = 0;
pub const GCT_LFNCHAR: u32 = 1;
pub const GCT_SHORTCHAR: u32 = 2;
pub const GCT_WILD: u32 = 4;
pub const GCT_SEPARATOR: u32 = 8;

/// `PathGetCharType`, from Learn's "Naming Files, Paths, and Namespaces":
/// the characters it reserves, and those FAT's short names have. A slash is
/// not a separator but reserved. Of what FAT does not have, `,` and `;` count for long
/// names alone; `+ = [ ]` and what is past ASCII do for short ones too (run B38, of every
/// unit).
pub fn char_type(c: u16) -> u32 {
    let Some(b) = u8::try_from(c).ok().filter(u8::is_ascii) else { return GCT_LFNCHAR | GCT_SHORTCHAR };
    match b {
        0..0x20 | b'"' | b'<' | b'>' | b'|' | b'/' => GCT_INVALID,
        b'*' | b'?' => GCT_WILD,
        b'\\' | b':' => GCT_SEPARATOR,
        b' ' | b',' | b';' => GCT_LFNCHAR,
        _ => GCT_LFNCHAR | GCT_SHORTCHAR,
    }
}

/// `PathIsFileSpec`: no `:` and no `\`.
pub fn is_file_spec(t: &(impl Text + ?Sized)) -> bool {
    (0..t.len()).all(|i| !matches!(t.at(i), BACKSLASH | COLON))
}

/// `PathIsLFNFileSpec`: more than eight characters, a dot and three more. A
/// second dot or a space, which 8.3 has no place for, makes the name long
/// too (inferred).
pub fn is_long_name(t: &(impl Text + ?Sized)) -> bool {
    let (mut i, mut part, mut dot) = (0, 0, false);
    loop {
        match t.at(i) {
            NUL => return false,
            SPACE => return true,
            DOT if dot => return true,
            DOT => (dot, part) = (true, 0),
            _ => part += 1,
        }
        if part > if dot { 3 } else { 8 } {
            return true;
        }
        i += 1;
    }
}

/// The parts of `\\server\share`, empty ones among them (run B39): `Some(1)` for a server
/// alone, `Some(2)` with a share, `None` for any other text and for `\\?\`.
pub fn unc_parts(t: &(impl Text + ?Sized)) -> Option<usize> {
    if !double(t) || crate::cch::is_extended(t) {
        return None;
    }
    Some(1 + (2..t.len()).filter(|&i| t.at(i) == BACKSLASH).count())
}

/// `PathMakePretty`: a path without a lower-case letter gets them all but
/// for its first character, which the output of Learn's program keeps ("C:\test\file"; the remarks show
/// "c:\windows").
pub fn make_pretty(t: &mut (impl TextMut + ?Sized), up: impl Fn(u16) -> u16, down: impl Fn(u16) -> u16) -> bool {
    let n = t.len();
    if (0..n).any(|i| up(t.at(i)) != t.at(i)) {
        return false;
    }
    for i in 1..n {
        let c = down(t.at(i));
        t.put(i, c);
    }
    true
}

/// `PathParseIconLocation`: the index after the last comma, 0 without one;
/// the path loses it, and its spaces and quotation marks (inferred). A comma
/// that no number follows belongs to the path, and what is behind a number is lost
/// with it (runs B38 and B39).
pub fn icon_location(t: &mut (impl TextMut + ?Sized)) -> i32 {
    let n = t.len();
    let mut index = 0;
    if let Some(at) = (0..n).rev().find(|&i| t.at(i) == COMMA) {
        let mut i = at + 1;
        while t.at(i) == SPACE {
            i += 1;
        }
        let minus = t.at(i) == u16::from(b'-');
        i += usize::from(minus);
        let (first, mut value) = (i, 0i32);
        while let c = t.at(i)
            && is_digit(c)
        {
            value = value.wrapping_mul(10).wrapping_add(i32::from(c - u16::from(b'0')));
            i += 1;
        }
        if i > first {
            index = if minus { value.wrapping_neg() } else { value };
            t.put(at, NUL);
        }
    }
    crate::strs::trim(t, &[SPACE][..]);
    legacy::unquote_spaces(t);
    index
}

/// `PathUndecorate`: drop a number in brackets from the end of the base name,
/// if there is more to the name (Learn's table). Empty brackets go too (run
/// 52106714478), against Learn's "one or more digits".
pub fn undecorate(t: &mut (impl TextMut + ?Sized)) {
    let (name, ext) = (legacy::find_file_name(t), legacy::find_extension(t));
    if ext <= name || t.at(ext - 1) != u16::from(b']') {
        return;
    }
    let mut open = ext - 1;
    while open > name && is_digit(t.at(open - 1)) {
        open -= 1;
    }
    if open <= name + 1 || t.at(open - 1) != u16::from(b'[') {
        return;
    }
    let mut to = open - 1;
    let mut from = ext;
    loop {
        let c = t.at(from);
        t.put(to, c);
        if c == NUL {
            return;
        }
        (from, to) = (from + 1, to + 1);
    }
}

const ELLIPSIS: usize = 3;

/// The separator an ellipsis gets, and where the file name starts: 0 when
/// there is no path before it.
fn split_name(t: &(impl Text + ?Sized)) -> (u16, usize) {
    let name = legacy::find_file_name(t);
    let sep = if name > 0 && t.at(name - 1) == SLASH { SLASH } else { BACKSLASH };
    (sep, name)
}

/// `PathCompactPathEx`: `t` in at most `room` characters, written by `push`:
/// as much of its start as fits before "...\" and the file name, then the
/// file name cut with an ellipsis of its own (Learn). Below that only dots
/// are left, with the separator as the fourth character, and a room of up to
/// five has nothing else even when a name of one letter would fit (run
/// 52351796023). A path that has just the room is shortened as well (run
/// 52106714478).
pub fn compact(t: &(impl Text + ?Sized), room: usize, mut push: impl FnMut(u16)) {
    let n = t.len();
    if n < room {
        return (0..n).for_each(|i| push(t.at(i)));
    }
    let (sep, name) = split_name(t);
    let mut left = room;
    if name > 0 {
        let whole = ELLIPSIS + 1 + (n - name);
        let fits = whole <= room && room > ELLIPSIS + 2;
        if fits {
            (0..room - whole).for_each(|i| push(t.at(i)));
        }
        if room > ELLIPSIS {
            (0..ELLIPSIS).for_each(|_| push(DOT));
            push(sep);
            left -= ELLIPSIS + 1;
        }
        if fits {
            return (name..n).for_each(|i| push(t.at(i)));
        }
    }
    let kept = left.saturating_sub(ELLIPSIS);
    (name..name + kept).for_each(|i| push(t.at(i)));
    (0..left.min(ELLIPSIS)).for_each(|_| push(DOT));
}

/// How `PathCompactPath` writes a path for a width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Whole,
    /// This many of its first characters, then "...\" and the file name.
    Start(usize),
    /// "...\" when there is a path before the file name, and this many of the
    /// name's characters with an ellipsis after them.
    Name(usize),
}

/// The shape with the most characters of `t` that `fits` accepts. Where nothing
/// does it is the whole name with its ellipsis (run 52351796023, which also has
/// a backslash for the separator of any path).
pub fn compact_width(t: &(impl Text + ?Sized), mut fits: impl FnMut(Fit) -> bool) -> Fit {
    if fits(Fit::Whole) {
        return Fit::Whole;
    }
    // The width grows with the characters: halve the range.
    let mut most = |all: usize, shape: fn(usize) -> Fit| {
        if !fits(shape(0)) {
            return None;
        }
        let (mut good, mut bad) = (0, all);
        while bad - good > 1 {
            let mid = (good + bad) / 2;
            if fits(shape(mid)) { good = mid } else { bad = mid }
        }
        Some(shape(good))
    };
    let (n, name) = (t.len(), legacy::find_file_name(t));
    let start = if name > 0 { most(name, Fit::Start) } else { None };
    start.or_else(|| most(n - name + 1, Fit::Name)).unwrap_or(Fit::Name(n - name))
}

/// The text of a [`Fit`].
pub fn compacted<'a>(t: &'a (impl Text + ?Sized), fit: Fit) -> impl Iterator<Item = u16> + 'a {
    let (n, name) = (t.len(), legacy::find_file_name(t));
    let dots = [DOT; ELLIPSIS];
    let (start, middle, part, end) = match fit {
        Fit::Whole => (n, false, n..n, false),
        Fit::Start(keep) => (keep, true, name..n, false),
        Fit::Name(keep) => (0, name > 0, name..name + keep, true),
    };
    let middle = middle.then(|| dots.into_iter().chain([BACKSLASH])).into_iter().flatten();
    let end = end.then_some(dots).into_iter().flatten();
    (0..start).map(|i| t.at(i)).chain(middle).chain(part.map(|i| t.at(i))).chain(end)
}

/// `PathUnExpandEnvStrings`: the units of `value` when `t` begins with them. They are text and
/// no path: `C:\Windows` begins `C:\Windows.old`, and nothing begins everything (run B38).
pub fn env_prefix(t: &(impl Text + ?Sized), value: &(impl Text + ?Sized), fold: impl Fn(u16) -> u16) -> Option<usize> {
    let n = value.len();
    (0..n).all(|i| t.at(i) != NUL && fold(t.at(i)) == fold(value.at(i))).then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::upper;
    extern crate std;
    use std::string::String;
    use std::vec::Vec;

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
    fn s(units: impl Iterator<Item = u16>) -> String {
        String::from_utf16(&units.collect::<Vec<_>>()).unwrap()
    }
    fn text(b: &Buf) -> String {
        s((0..b.len()).map(|i| b.at(i)))
    }
    fn same(a: u16, b: u16) -> bool {
        upper(a) == upper(b)
    }
    fn lower(c: u16) -> u16 {
        if (0x41..=0x5A).contains(&c) { c + 32 } else { c }
    }

    #[test]
    fn prefixes() {
        let n = |a, b| common_prefix(&w(a), &w(b), same);
        assert_eq!(n("C:\\music\\jazz", "c:\\Music\\folk"), 8);
        assert_eq!(n("C:\\music", "C:\\musical"), 3);
        assert_eq!(n("C:\\", "C:\\x"), 3);
        assert_eq!(n("C:\\x", "D:\\x"), 0);
        assert_eq!(n("..\\one", "..\\two"), 2);
        assert_eq!(n("\\\\host\\one", "\\\\host\\two"), 6);
        assert_eq!(n("\\\\left\\a", "\\\\right\\a"), 0);
        assert_eq!(n("\\\\host\\a", "\\host\\a"), 0);
        assert_eq!(n("same", "same"), 4);
        assert_eq!(n("", ""), 0);
        assert_eq!([n("c:", "C:"), n("C:", "c:\\x"), n("C:\\x", "c:")], [3; 3]);
        let p = |a, b| is_prefix(&w(a), &w(b), same);
        assert!(p("C:\\", "c:\\boot") && p("C:\\usr", "C:\\usr\\bin"));
        assert!(!p("C:\\us", "C:\\usr") && p("", "C:\\") && !p("C:\\usr\\", "C:\\usr"));
        assert!(!p("C:\\usr\\", "C:\\usr\\bin"));
        let r = |a, b| is_same_root(&w(a), &w(b), true, same);
        assert!(r("C:\\one", "c:\\two") && r("\\\\h\\s\\one", "\\\\H\\S\\two") && r("C:\\", "C:\\a"));
        assert!(!r("C:\\one", "D:\\one") && !r("one", "one"));
        assert!(!r("\\\\h\\s\\a", "\\\\h\\t\\a"));
    }

    #[test]
    fn relative_paths() {
        let r = |f, dir, t| relative(&w(f), dir, &w(t), same).map(s);
        // Learn's examples.
        assert_eq!(r("c:\\a\\b\\path", true, "c:\\a\\x\\y\\file").unwrap(), "..\\..\\x\\y\\file");
        assert_eq!(
            r("\\FolderA\\FolderB\\FolderC", true, "\\FolderA\\FolderD\\FolderE").unwrap(),
            "..\\..\\FolderD\\FolderE"
        );
        assert_eq!(r("c:\\FolderA\\FolderB", true, "a:\\FolderA\\FolderD"), None);
        assert_eq!(r("\\\\FolderA\\FolderB", true, "\\\\FolderC\\FolderD"), None);
        assert_eq!(r("c:\\src\\main.c", false, "c:\\doc\\main.txt").unwrap(), "..\\doc\\main.txt");
        assert_eq!(r("c:\\src\\main.c", false, "c:\\src\\util.c").unwrap(), ".\\util.c");
        assert_eq!(r("c:\\src\\main.c", false, "c:\\src\\main.c").unwrap(), ".\\main.c");
        assert_eq!(r("c:\\src\\", true, "c:\\src").unwrap(), ".");
        assert_eq!(r("c:\\src\\lib", true, "c:\\src").unwrap(), "..");
        assert_eq!(r("c:\\", true, "c:\\src").unwrap(), ".\\src");
        assert_eq!(r("c:\\src\\x", true, "c:\\").unwrap(), "..\\..");
    }

    #[test]
    fn components_and_arguments() {
        let next = |t| next_component(&w(t));
        assert_eq!([next("c:\\one\\two"), next("one"), next(""), next("\\one")], [Some(3), Some(3), None, Some(1)]);
        assert_eq!(suffix(&w("photo.JPG"), &w(".JPG")), Some(5));
        assert_eq!((suffix(&w("photo.JPG"), &w(".jpg")), suffix(&w("a"), &w("ba"))), (None, None));
        let a = |t| args(&w(t));
        assert_eq!([a("tool.exe in  out"), a("tool.exe"), a("\"my tool\"   -x")], [9, 8, 12]);
        let cut = |t| {
            let mut b = w(t);
            remove_args(&mut b);
            text(&b)
        };
        assert_eq!(cut("c:\\a\\b\\FileA Arg1 Arg2"), "c:\\a\\b\\FileA");
        assert_eq!(cut("\"c:\\my tool\" x"), "\"c:\\my tool\"");
        assert_eq!(cut("plain"), "plain");
    }

    #[test]
    fn names() {
        assert!(is_file_spec(&w("a/b")) && !is_file_spec(&w("a\\b")) && !is_file_spec(&w("c:")));
        let long = |t| is_long_name(&w(t));
        assert!(!long("ABCDEFGH.TXT") && !long("a") && !long("") && !long(".abc"));
        assert!(long("ABCDEFGHI.TXT") && long("a.html") && long("a.b.c") && long("a b"));
        let unc = |t| unc_parts(&w(t));
        assert_eq!([unc("\\\\h"), unc("\\\\h\\s"), unc("\\\\h\\s\\f")], [Some(1), Some(2), Some(3)]);
        assert_eq!([unc("\\\\"), unc("\\\\h\\"), unc("\\\\\\s")], [Some(1), Some(2), Some(2)]);
        assert_eq!([unc("c:\\h"), unc("\\h"), unc("\\\\?\\h")], [None; 3]);
        assert_eq!(char_type(u16::from(b'k')), GCT_LFNCHAR | GCT_SHORTCHAR);
        assert_eq!([char_type(0x5C), char_type(0x3F), char_type(0x3C), char_type(0x2B)], [8, 4, 0, 3]);
        assert_eq!([char_type(0xE9), char_type(0x7F), char_type(0x3D)], [3; 3]);
        assert_eq!([char_type(0x20), char_type(0x2C), char_type(0x3B)], [1; 3]);
    }

    #[test]
    fn in_place() {
        let pretty = |t| {
            let mut b = w(t);
            (make_pretty(&mut b, upper, lower), text(&b))
        };
        assert_eq!(pretty("C:\\TEST\\FILE"), (true, "C:\\test\\file".into()));
        assert_eq!(pretty("C:\\Test"), (false, "C:\\Test".into()));
        let icon = |t| {
            let mut b = w(t);
            (icon_location(&mut b), text(&b))
        };
        assert_eq!(icon("C:\\TEST\\sample.txt,3"), (3, "C:\\TEST\\sample.txt".into()));
        assert_eq!(icon("\"C:\\my app.exe\", -101 "), (-101, "C:\\my app.exe".into()));
        assert_eq!(icon("C:\\c.ico,1:-7"), (1, "C:\\c.ico".into()));
        assert_eq!(icon("C:\\a,b\\c.ico"), (0, "C:\\a,b\\c.ico".into()));
        assert_eq!(icon("C:\\c.ico ,"), (0, "C:\\c.ico ,".into()));
        assert_eq!(icon("C:\\c.ico"), (0, "C:\\c.ico".into()));
        let plain = |t| {
            let mut b = w(t);
            undecorate(&mut b);
            text(&b)
        };
        // Learn's table, and what is no decoration.
        assert_eq!(plain("C:\\Path\\File[5].txt"), "C:\\Path\\File.txt");
        assert_eq!(plain("C:\\Path\\File[12]"), "C:\\Path\\File");
        assert_eq!(plain("C:\\Path\\File.txt"), "C:\\Path\\File.txt");
        assert_eq!(plain("C:\\Path\\[3].txt"), "C:\\Path\\[3].txt");
        assert_eq!(plain("song[].mp3"), "song.mp3");
        assert_eq!(plain("song[a1].mp3"), "song[a1].mp3");
        assert_eq!(plain("x]"), "x]");
    }

    #[test]
    fn shortened() {
        let c = |t, room| {
            let mut out = Vec::new();
            compact(&w(t), room, |u| out.push(u));
            s(out.into_iter())
        };
        assert_eq!(c("My Filename", 9), "My Fil...");
        assert_eq!(c("C:\\games\\saves\\slot1.dat", 23), "C:\\games\\s...\\slot1.dat");
        assert_eq!(c("C:\\games\\saves\\slot1.dat", 13), "...\\slot1.dat");
        assert_eq!(c("/usr/share/doc/readme", 13), "/us.../readme");
        assert_eq!(c("C:\\games\\slot1.dat", 10), "...\\slo...");
        assert_eq!(c("C:\\games\\slot1.dat", 6), "...\\..");
        assert_eq!(c("C:\\games\\slot1.dat", 2), "..");
        assert_eq!((c("short", 6), c("short", 5)), ("short".into(), "sh...".into()));
        assert_eq!(c("short", 0), "");
    }

    #[test]
    fn widths() {
        // One pixel a character.
        let t = w("C:\\path1\\path2\\sample.txt");
        let run = |dx: usize| s(compacted(&t, compact_width(&t, |fit| compacted(&t, fit).count() <= dx)));
        assert_eq!(run(25), "C:\\path1\\path2\\sample.txt");
        assert_eq!(run(23), "C:\\path1\\...\\sample.txt");
        assert_eq!(run(20), "C:\\pat...\\sample.txt");
        assert_eq!(run(14), "...\\sample.txt");
        assert_eq!(run(13), "...\\sample...");
    }

    #[test]
    fn environment() {
        let e = |t, v| env_prefix(&w(t), &w(v), upper);
        assert_eq!(e("c:\\windows\\media", "C:\\Windows"), Some(10));
        assert_eq!(e("c:\\windows", "C:\\Windows\\"), None);
        assert_eq!(e("c:\\windows\\x", "C:\\Windows\\"), Some(11));
        assert_eq!(e("c:\\windows.old", "C:\\Windows"), Some(10));
        assert_eq!(e("c:\\windows", ""), Some(0));
        assert_eq!(e("c:", "C:\\Windows"), None);
    }
}
