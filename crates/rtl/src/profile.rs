//! Initialization files as the profile functions read and write them (D740
//! item 2, D798): `[section]` lines and `key=value` lines, over UTF-16
//! text. Writes ([`write_key`], [`write_section`]) emit the new text and
//! keep every line they do not change as it was.
//!
//! - A line is trimmed of spaces and tabs. A line starting with `[` names a
//!   section, up to the next `]` (or the end of the line), trimmed.
//! - A `key=value` line belongs to the section above it; the key and the
//!   value are trimmed. Lines before the first section and lines without
//!   `=` are not keys.
//! - Names compare without regard to ASCII case (doc); the first section and
//!   the first key of a name win (inferred).

/// The file's text as UTF-16 units from its bytes: UTF-16 LE after its
/// byte-order mark, UTF-8 after its mark (inferred), else the bytes as
/// the ANSI code page gives them (the caller's `ansi`).
pub fn decode<'b>(bytes: &'b [u8]) -> Encoding<'b> {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        Encoding::Utf16(rest)
    } else if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Encoding::Utf8(rest)
    } else {
        Encoding::Ansi(bytes)
    }
}

/// How a file's bytes are text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding<'b> {
    Utf16(&'b [u8]),
    Utf8(&'b [u8]),
    Ansi(&'b [u8]),
}

fn is_blank(c: u16) -> bool {
    c == u16::from(b' ') || c == u16::from(b'\t')
}

fn trim(mut s: &[u16]) -> &[u16] {
    while let [first, rest @ ..] = s
        && is_blank(*first)
    {
        s = rest;
    }
    while let [rest @ .., last] = s
        && is_blank(*last)
    {
        s = rest;
    }
    s
}

fn fold(c: u16) -> u16 {
    if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c }
}

/// Whether `a` and `b` are the same name without regard to ASCII case.
pub fn same(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| fold(x) == fold(y))
}

/// One line of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line<'t> {
    Section(&'t [u16]),
    Key(&'t [u16], &'t [u16]),
    Other,
}

/// A line's content: without its line break, trimmed.
fn content(l: &[u16]) -> &[u16] {
    let l = l.strip_suffix(&[u16::from(b'\n')]).unwrap_or(l);
    trim(l.strip_suffix(&[u16::from(b'\r')]).unwrap_or(l))
}

/// What one line (its content) is.
fn line_of(l: &[u16]) -> Line<'_> {
    let l = content(l);
    if let Some(rest) = l.strip_prefix(&[u16::from(b'[')]) {
        let end = rest.iter().position(|&c| c == u16::from(b']')).unwrap_or(rest.len());
        Line::Section(trim(&rest[..end]))
    } else if let Some(eq) = l.iter().position(|&c| c == u16::from(b'=')) {
        Line::Key(trim(&l[..eq]), trim(&l[eq + 1..]))
    } else {
        Line::Other
    }
}

/// The lines of `text`.
pub fn lines(text: &[u16]) -> impl Iterator<Item = Line<'_>> {
    text.split(|&c| c == u16::from(b'\n')).map(line_of)
}

/// The lines of `text` with their line breaks, so that they join back into
/// it.
fn raw_lines(text: &[u16]) -> impl Iterator<Item = &[u16]> {
    text.split_inclusive(|&c| c == u16::from(b'\n'))
}

/// The section names, in file order.
pub fn section_names(text: &[u16]) -> impl Iterator<Item = &[u16]> {
    lines(text).filter_map(|l| if let Line::Section(s) = l { Some(s) } else { None })
}

/// The value of `key` in `section`, if the file has it.
pub fn value<'t>(text: &'t [u16], section: &[u16], key: &[u16]) -> Option<&'t [u16]> {
    let mut inside = false;
    let mut seen = false;
    for l in lines(text) {
        match l {
            Line::Section(s) => {
                if inside {
                    // The first section of the name only.
                    return None;
                }
                inside = !seen && same(s, section);
                seen |= inside;
            }
            Line::Key(k, v) if inside && same(k, trim(key)) => return Some(v),
            _ => {}
        }
    }
    None
}

/// The key names of `section` (its first section of the name, as
/// [`value`] reads), in file order (doc: `GetPrivateProfileString` with a
/// NULL key lists them; every key line's name, duplicates included,
/// inferred).
pub fn key_names<'t>(text: &'t [u16], section: &'t [u16]) -> impl Iterator<Item = &'t [u16]> {
    body(text, section).filter_map(|l| if let Line::Key(k, _) = line_of(l) { Some(k) } else { None })
}

/// The lines of `section` `GetPrivateProfileSection` returns: each
/// non-blank line of its first section of the name, trimmed and as the
/// file has it (inferred), except comments, lines that start with `;`
/// (doc).
pub fn section_lines<'t>(text: &'t [u16], section: &'t [u16]) -> impl Iterator<Item = &'t [u16]> {
    body(text, section).map(content).filter(|l| !l.is_empty() && l[0] != u16::from(b';'))
}

/// The raw lines inside the first section named `section` (after its
/// header, up to the next header).
fn body<'t>(text: &'t [u16], section: &'t [u16]) -> impl Iterator<Item = &'t [u16]> {
    let at = find(text, section, &[]);
    raw_lines(text)
        .enumerate()
        .filter(move |(i, _)| at.header.is_some_and(|h| *i > h && at.end.is_none_or(|e| *i < e)))
        .map(|(_, l)| l)
}

/// Where a section and one of its keys are, as raw line indices.
#[derive(Clone, Copy, Debug, Default)]
struct Place {
    /// The first header of the name.
    header: Option<usize>,
    /// The next header after it.
    end: Option<usize>,
    /// The section's last non-blank line (its header when it has none).
    last: Option<usize>,
    /// The first line of the key.
    key: Option<usize>,
}

fn find(text: &[u16], section: &[u16], key: &[u16]) -> Place {
    let mut p = Place::default();
    for (i, l) in raw_lines(text).enumerate() {
        let inside = p.header.is_some() && p.end.is_none();
        match line_of(l) {
            Line::Section(s) => {
                if inside {
                    p.end = Some(i);
                } else if p.header.is_none() && same(s, section) {
                    p.header = Some(i);
                    p.last = Some(i);
                }
            }
            Line::Key(k, _) if inside => {
                if p.key.is_none() && !key.is_empty() && same(k, trim(key)) {
                    p.key = Some(i);
                }
                p.last = Some(i);
            }
            Line::Other if inside && !content(l).is_empty() => p.last = Some(i),
            _ => {}
        }
    }
    p
}

/// The line break minwine writes (inferred: Windows' CR LF).
const CRLF: [u16; 2] = [b'\r' as u16, b'\n' as u16];

/// Emit `l`, then a line break if it has none.
fn line_end(l: &[u16], emit: &mut impl FnMut(&[u16])) {
    emit(l);
    if !l.ends_with(&[u16::from(b'\n')]) {
        emit(&CRLF);
    }
}

/// `text` with `key` of `section` set to `value`, or deleted with `None`,
/// through `emit` (`WritePrivateProfileString`, doc: a missing section or
/// key is created). Returns false, emitting nothing, when nothing changes
/// (deleting what the file does not have).
///
/// Inferred: a changed key's line becomes `key=value` as given, keeping
/// its line break; a new key goes after the section's last non-blank line;
/// a new section goes at the end of the file; new lines end in CR LF.
pub fn write_key(
    text: &[u16],
    section: &[u16],
    key: &[u16],
    value: Option<&[u16]>,
    emit: &mut impl FnMut(&[u16]),
) -> bool {
    let p = find(text, section, key);
    let pair = |emit: &mut dyn FnMut(&[u16]), v: &[u16]| {
        emit(key);
        emit(&[u16::from(b'=')]);
        emit(v);
    };
    match (p.header, p.key, value) {
        (None, _, None) | (Some(_), None, None) => false,
        (None, _, Some(v)) => {
            if let Some(last) = raw_lines(text).last() {
                emit(text);
                if !last.ends_with(&[u16::from(b'\n')]) {
                    emit(&CRLF);
                }
            }
            emit(&[u16::from(b'[')]);
            emit(section);
            emit(&[u16::from(b']')]);
            emit(&CRLF);
            pair(emit, v);
            emit(&CRLF);
            true
        }
        (Some(_), Some(k), v) => {
            for (i, l) in raw_lines(text).enumerate() {
                if i != k {
                    emit(l);
                } else if let Some(v) = v {
                    pair(emit, v);
                    let body = l.strip_suffix(&[u16::from(b'\n')]);
                    match body {
                        Some(b) if b.ends_with(&[u16::from(b'\r')]) => emit(&CRLF),
                        Some(_) => emit(&[u16::from(b'\n')]),
                        None => {}
                    }
                }
            }
            true
        }
        (Some(_), None, Some(v)) => {
            for (i, l) in raw_lines(text).enumerate() {
                if Some(i) == p.last {
                    line_end(l, emit);
                    pair(emit, v);
                    emit(&CRLF);
                } else {
                    emit(l);
                }
            }
            true
        }
    }
}

/// `text` with `section`'s lines replaced by `entries`, each a line, or the
/// section deleted with `None` (`WritePrivateProfileSection`, doc: a
/// missing section is created at the end of the file;
/// `WritePrivateProfileString` with a NULL key deletes the section, its
/// lines included), through `emit`. Returns false, emitting nothing, when
/// nothing changes. Only the first section of the name is changed
/// (inferred).
pub fn write_section<'e>(
    text: &[u16],
    section: &[u16],
    entries: Option<impl Iterator<Item = &'e [u16]>>,
    emit: &mut impl FnMut(&[u16]),
) -> bool {
    let p = find(text, section, &[]);
    match (p.header, entries) {
        (None, None) => false,
        (None, Some(entries)) => {
            if let Some(last) = raw_lines(text).last() {
                emit(text);
                if !last.ends_with(&[u16::from(b'\n')]) {
                    emit(&CRLF);
                }
            }
            emit(&[u16::from(b'[')]);
            emit(section);
            emit(&[u16::from(b']')]);
            emit(&CRLF);
            for e in entries {
                emit(e);
                emit(&CRLF);
            }
            true
        }
        (Some(h), entries) => {
            let keep = entries.is_some();
            let mut entries = entries;
            for (i, l) in raw_lines(text).enumerate() {
                let inside = i > h && p.end.is_none_or(|e| i < e);
                if i == h {
                    if keep {
                        line_end(l, emit);
                        for e in entries.take().into_iter().flatten() {
                            emit(e);
                            emit(&CRLF);
                        }
                    }
                } else if !inside {
                    emit(l);
                }
            }
            true
        }
    }
}

/// Copy `s` into a buffer of `size` elements as `GetPrivateProfileString`
/// returns one string (doc): the count copied without the NUL; when it
/// does not fit, `size - 1` elements and a NUL, returning `size - 1`. A
/// zero size copies nothing (inferred).
pub fn copy_string<T: Copy + Default>(s: &[T], size: usize, mut put: impl FnMut(usize, T)) -> u32 {
    if size == 0 {
        return 0;
    }
    let n = s.len().min(size - 1);
    for (i, &c) in s[..n].iter().enumerate() {
        put(i, c);
    }
    put(n, T::default());
    n as u32
}

/// The default string with its trailing blanks removed (doc: the function
/// strips them).
pub fn default_string(s: &[u16]) -> &[u16] {
    let mut s = s;
    while let [rest @ .., last] = s
        && is_blank(*last)
    {
        s = rest;
    }
    s
}

/// The value with one pair of matching outer quotes removed (doc:
/// `GetPrivateProfileString` discards them).
pub fn unquote(v: &[u16]) -> &[u16] {
    match v {
        [q, inner @ .., e] if q == e && (*q == u16::from(b'"') || *q == u16::from(b'\'')) => inner,
        _ => v,
    }
}

/// `GetPrivateProfileInt`'s integer (inferred: an optional sign, then
/// decimal digits, or hexadecimal ones after `0x`, up to the first other
/// character; none gives 0; the result wraps to 32 bits).
pub fn int(v: &[u16]) -> u32 {
    let v = unquote(v);
    let (neg, digits) = match v {
        [s, rest @ ..] if *s == u16::from(b'-') => (true, rest),
        [s, rest @ ..] if *s == u16::from(b'+') => (false, rest),
        _ => (false, v),
    };
    let (base, digits) = match digits {
        [z, x, rest @ ..] if *z == u16::from(b'0') && (*x == u16::from(b'x') || *x == u16::from(b'X')) => (16, rest),
        _ => (10, digits),
    };
    let mut n: u32 = 0;
    for &c in digits {
        let Some(d) = char::from_u32(u32::from(c)).and_then(|c| c.to_digit(base)) else { break };
        n = n.wrapping_mul(base).wrapping_add(d);
    }
    if neg { n.wrapping_neg() } else { n }
}

/// Copy `names` into a buffer of `size` units as the double-NUL list
/// `GetPrivateProfileSectionNames` writes (doc): each name and a NUL, then
/// a NUL. The units go to `put(index, unit)`; the return value is the count
/// without the final NUL, or `size - 2` when they do not fit, the list then
/// cut and still ending in two NULs (inferred for the cut).
pub fn double_nul_list<'n, T: Copy + Default + 'n>(
    names: impl Iterator<Item = &'n [T]>,
    size: usize,
    mut put: impl FnMut(usize, T),
) -> u32 {
    if size == 0 {
        return 0;
    }
    if size == 1 {
        put(0, T::default());
        return 0;
    }
    let mut at = 0usize;
    for n in names {
        if at + n.len() + 1 > size - 1 {
            // What fits of this name, its NUL, and the final NUL.
            let room = size - 2 - at.min(size - 2);
            for (i, &c) in n.iter().take(room).enumerate() {
                put(at + i, c);
            }
            put(size - 2, T::default());
            put(size - 1, T::default());
            return (size - 2) as u32;
        }
        for (i, &c) in n.iter().enumerate() {
            put(at + i, c);
        }
        put(at + n.len(), T::default());
        at += n.len() + 1;
    }
    put(at, T::default());
    if at == 0 && size > 1 {
        put(1, T::default());
    }
    at as u32
}

/// Why a value is no [`struct_data`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructError {
    /// It holds another number of bytes than asked for.
    Size,
    /// A character that is no hexadecimal digit, or a wrong checksum.
    Data,
}

/// `WritePrivateProfileStruct`'s value for `data`, through `emit`: each byte
/// as two upper-case hexadecimal digits, then the checksum's two (doc: "a
/// checksum ... appended to the end of the data"). The checksum is the sum
/// of the bytes modulo 256 (inferred).
pub fn struct_value(data: impl Iterator<Item = u8>, mut emit: impl FnMut(u16)) {
    let mut put = |b: u8| {
        for d in [b >> 4, b & 0xF] {
            emit(u16::from(b"0123456789ABCDEF"[usize::from(d)]));
        }
    };
    let mut sum = 0u8;
    for b in data {
        put(b);
        sum = sum.wrapping_add(b);
    }
    put(sum);
}

/// The `size` bytes [`struct_value`] wrote as `value`, once its length and
/// checksum are right.
pub fn struct_data(value: &[u16], size: usize) -> Result<impl Iterator<Item = u8> + '_, StructError> {
    let digit = |c: u16| char::from_u32(u32::from(c)).and_then(|c| c.to_digit(16)).map(|d| d as u8);
    if size.checked_add(1).and_then(|n| n.checked_mul(2)) != Some(value.len()) {
        return Err(StructError::Size);
    }
    let bytes = value.as_chunks::<2>().0;
    let mut sum = 0u8;
    for (i, [hi, lo]) in bytes.iter().enumerate() {
        let (Some(hi), Some(lo)) = (digit(*hi), digit(*lo)) else { return Err(StructError::Data) };
        let b = hi << 4 | lo;
        if i < size {
            sum = sum.wrapping_add(b);
        } else if b != sum {
            return Err(StructError::Data);
        }
    }
    Ok(bytes[..size].iter().map(move |[hi, lo]| digit(*hi).unwrap_or(0) << 4 | digit(*lo).unwrap_or(0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn sections_keys_and_values() {
        let t = w("x=1\r\n[ Main ]\r\n Font = Consolas \r\nsize=0x10\n;c=2\n[Other\n[main]\nfont=late\n[Empty]\n");
        let names: Vec<Vec<u16>> = section_names(&t).map(|s| s.to_vec()).collect();
        assert_eq!(names, [w("Main"), w("Other"), w("main"), w("Empty")]);
        assert_eq!(value(&t, &w("MAIN"), &w("font")), Some(&w("Consolas")[..]));
        assert_eq!(value(&t, &w("main"), &w(";c")), Some(&w("2")[..]));
        assert_eq!(value(&t, &w("main"), &w("x")), None);
        assert_eq!(int(value(&t, &w("main"), &w("size")).unwrap()), 16);
        assert_eq!(int(&w("-42abc")), (-42i32) as u32);
        assert_eq!(int(&w("\"7\"")), 7);
        assert_eq!(int(&w("x")), 0);
        assert_eq!(unquote(&w("'a b'")), &w("a b")[..]);
    }

    #[test]
    fn the_double_nul_list() {
        let names = [w("ab"), w("cde")];
        let run = |size: usize| {
            let mut b = std::vec![0xFFFFu16; size];
            let n = double_nul_list(names.iter().map(|v| &v[..]), size, |i, c| b[i] = c);
            (n, b)
        };
        assert_eq!(run(10), (7, w("ab\0cde\0\0\u{FFFF}\u{FFFF}")));
        assert_eq!(run(8), (7, w("ab\0cde\0\0")));
        assert_eq!(run(6).0, 4);
        assert_eq!(&run(6).1[4..], &[0, 0]);
        let mut b = [9u16; 2];
        assert_eq!(double_nul_list(core::iter::empty(), 2, |i, c| b[i] = c), 0);
        assert_eq!(b, [0, 0]);
    }

    fn edit(f: impl FnOnce(&mut dyn FnMut(&[u16])) -> bool) -> Option<std::string::String> {
        let mut out = Vec::new();
        let changed = f(&mut |s: &[u16]| out.extend_from_slice(s));
        changed.then(|| std::string::String::from_utf16(&out).unwrap())
    }

    #[test]
    fn keys_and_section_lines() {
        let t = w("[a]\r\n k1 = v1\r\n;c=1\r\nk2=v2\r\nloose\r\n\r\n[b]\r\nk3=v3\r\n[A]\r\nk4=x\r\n");
        let keys: Vec<Vec<u16>> = key_names(&t, &w("A")).map(|s| s.to_vec()).collect();
        assert_eq!(keys, [w("k1"), w(";c"), w("k2")]);
        let lines: Vec<Vec<u16>> = section_lines(&t, &w("a")).map(|s| s.to_vec()).collect();
        assert_eq!(lines, [w("k1 = v1"), w("k2=v2"), w("loose")]);
        assert_eq!(key_names(&t, &w("none")).count(), 0);
        let mut b = [9u8; 4];
        assert_eq!(copy_string(b"abcdef", 4, |i, c| b[i] = c), 3);
        assert_eq!(&b, b"abc\0");
        assert_eq!(copy_string(b"ab", 4, |i, c| b[i] = c), 2);
        assert_eq!(copy_string(b"ab", 0, |_, _| panic!()), 0);
        assert_eq!(default_string(&w("x y \t")), &w("x y")[..]);
    }

    #[test]
    fn writing_keys() {
        let t = w("; top\r\n[a]\r\nk=1\r\n\r\n[b]\nx=2\n");
        // A changed key keeps its place and line break.
        let r = edit(|e| write_key(&t, &w("A"), &w("K"), Some(&w("9")), &mut |s| e(s)));
        assert_eq!(r.as_deref(), Some("; top\r\n[a]\r\nK=9\r\n\r\n[b]\nx=2\n"));
        let r = edit(|e| write_key(&t, &w("b"), &w("x"), Some(&w("3")), &mut |s| e(s)));
        assert_eq!(r.as_deref(), Some("; top\r\n[a]\r\nk=1\r\n\r\n[b]\nx=3\n"));
        // A new key goes after the section's last non-blank line.
        let r = edit(|e| write_key(&t, &w("a"), &w("n"), Some(&w("v")), &mut |s| e(s)));
        assert_eq!(r.as_deref(), Some("; top\r\n[a]\r\nk=1\r\nn=v\r\n\r\n[b]\nx=2\n"));
        // A new section goes at the end; a missing final break is added.
        let r = edit(|e| write_key(&w("[a]\r\nk=1"), &w("c"), &w("n"), Some(&w("v")), &mut |s| e(s)));
        assert_eq!(r.as_deref(), Some("[a]\r\nk=1\r\n[c]\r\nn=v\r\n"));
        let r = edit(|e| write_key(&[], &w("c"), &w("n"), Some(&w("")), &mut |s| e(s)));
        assert_eq!(r.as_deref(), Some("[c]\r\nn=\r\n"));
        // A deleted key's line goes; deleting what is not there changes nothing.
        let r = edit(|e| write_key(&t, &w("a"), &w("k"), None, &mut |s| e(s)));
        assert_eq!(r.as_deref(), Some("; top\r\n[a]\r\n\r\n[b]\nx=2\n"));
        assert_eq!(edit(|e| write_key(&t, &w("a"), &w("zz"), None, &mut |s| e(s))), None);
        assert_eq!(edit(|e| write_key(&t, &w("zz"), &w("k"), None, &mut |s| e(s))), None);
        // The key after the section's end is not the section's.
        let r = edit(|e| write_key(&w("[a]\n[b]\nk=1\n"), &w("a"), &w("k"), Some(&w("2")), &mut |s| e(s)));
        assert_eq!(r.as_deref(), Some("[a]\nk=2\r\n[b]\nk=1\n"));
    }

    #[test]
    fn writing_sections() {
        let t = w("[a]\r\nk=1\r\n;c\r\n[b]\r\nx=2\r\n");
        let entries = [w("p=1"), w("q=2")];
        let r = edit(|e| write_section(&t, &w("A"), Some(entries.iter().map(|v| &v[..])), &mut |s| e(s)));
        assert_eq!(r.as_deref(), Some("[a]\r\np=1\r\nq=2\r\n[b]\r\nx=2\r\n"));
        let r = edit(|e| write_section(&t, &w("c"), Some(entries.iter().map(|v| &v[..])), &mut |s| e(s)));
        assert_eq!(r.as_deref(), Some("[a]\r\nk=1\r\n;c\r\n[b]\r\nx=2\r\n[c]\r\np=1\r\nq=2\r\n"));
        let none: Option<core::iter::Empty<&[u16]>> = None;
        let r = edit(|e| write_section(&t, &w("a"), none, &mut |s| e(s)));
        assert_eq!(r.as_deref(), Some("[b]\r\nx=2\r\n"));
        let none: Option<core::iter::Empty<&[u16]>> = None;
        assert_eq!(edit(|e| write_section(&t, &w("zz"), none, &mut |s| e(s))), None);
        let r = edit(|e| write_section(&t, &w("b"), Some(core::iter::empty()), &mut |s| e(s)));
        assert_eq!(r.as_deref(), Some("[a]\r\nk=1\r\n;c\r\n[b]\r\n"));
    }

    #[test]
    fn structs() {
        let data = [0x01u8, 0xAB, 0xFF, 0x00];
        let mut v = Vec::new();
        struct_value(data.iter().copied(), |c| v.push(c));
        assert_eq!(v, w("01ABFF00AB"));
        assert_eq!(struct_data(&v, 4).unwrap().collect::<Vec<u8>>(), data);
        assert_eq!(struct_data(&w("01abff00ab"), 4).unwrap().collect::<Vec<u8>>(), data);
        assert_eq!(struct_data(&v, 3).err(), Some(StructError::Size));
        assert_eq!(struct_data(&v, usize::MAX).err(), Some(StructError::Size));
        assert_eq!(struct_data(&w("01ABFF00AC"), 4).err(), Some(StructError::Data));
        assert_eq!(struct_data(&w("01ABFG00AB"), 4).err(), Some(StructError::Data));
        assert_eq!(struct_data(&w("00"), 0).unwrap().count(), 0);
    }

    #[test]
    fn encodings() {
        assert_eq!(decode(&[0xFF, 0xFE, b'a', 0]), Encoding::Utf16(&[b'a', 0]));
        assert_eq!(decode(&[0xEF, 0xBB, 0xBF, b'a']), Encoding::Utf8(b"a"));
        assert_eq!(decode(b"a"), Encoding::Ansi(b"a"));
    }
}
