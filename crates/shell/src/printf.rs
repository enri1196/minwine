//! `wsprintf`'s formats, which `wnsprintf` has too (user32, D1324): the
//! flags `-`, `0` and `#`, a width, a precision, the sizes `h`, `l`, `w` and
//! `I64`, and the types c, C, d, i, u, x, X, p, s and S. The caller fetches
//! the arguments, reads the strings and keeps the output's limit.

use crate::text::{NUL, Text};

const fn ch(c: u8) -> u16 {
    c as u16
}

/// What the caller supplies.
pub trait Call {
    /// The next argument: a machine word, or 64 bits when `big`.
    fn next(&mut self, big: bool) -> u64;
    /// Character `i` of the string at `at`, bytes when `ansi`.
    fn unit(&self, at: u64, ansi: bool, i: usize) -> u16;
    /// Write a character, a byte of the ANSI code page when `ansi`.
    fn push(&mut self, c: u16, ansi: bool);
}

/// The kind of call: `ansi` for the A form, whose `%s` and `%c` are ANSI;
/// `pointer` the digits of a `%p`, 0 where it is no type.
#[derive(Clone, Copy, Debug)]
pub struct Form {
    pub ansi: bool,
    pub pointer: usize,
}

/// A conversion between `%` and its type.
#[derive(Clone, Copy, Debug, Default)]
struct Spec {
    left: bool,
    zero: bool,
    hash: bool,
    width: usize,
    precision: Option<usize>,
    narrow: bool,
    wide: bool,
    big: bool,
}

fn number(fmt: &(impl Text + ?Sized), f: &mut usize) -> usize {
    let mut n = 0usize;
    while (ch(b'0')..=ch(b'9')).contains(&fmt.at(*f)) {
        n = n.saturating_mul(10).saturating_add(usize::from(fmt.at(*f) - ch(b'0')));
        *f += 1;
    }
    n
}

/// Read a conversion's flags, sizes and widths at `f`.
fn spec(fmt: &(impl Text + ?Sized), f: &mut usize) -> Spec {
    let mut s = Spec::default();
    loop {
        match fmt.at(*f) {
            0x2D => s.left = true,
            0x30 => s.zero = true,
            0x23 => s.hash = true,
            _ => break,
        }
        *f += 1;
    }
    s.width = number(fmt, f);
    if fmt.at(*f) == ch(b'.') {
        *f += 1;
        s.precision = Some(number(fmt, f));
    }
    loop {
        match fmt.at(*f) {
            0x68 => s.narrow = true,
            0x6C | 0x77 => s.wide = true,
            0x49 if fmt.at(*f + 1) == ch(b'6') && fmt.at(*f + 2) == ch(b'4') => {
                s.big = true;
                *f += 2;
            }
            _ => break,
        }
        *f += 1;
    }
    s
}

fn pad(call: &mut impl Call, form: Form, c: u8, n: usize) {
    for _ in 0..n {
        call.push(ch(c), form.ansi);
    }
}

/// Write `fmt` with its arguments. A `%` with an unknown type writes that
/// type alone; one at the end of the format ends the output.
pub fn format(fmt: &(impl Text + ?Sized), form: Form, call: &mut impl Call) {
    let mut f = 0;
    loop {
        let c = fmt.at(f);
        if c == NUL {
            return;
        }
        f += 1;
        if c != ch(b'%') {
            call.push(c, form.ansi);
            continue;
        }
        let s = spec(fmt, &mut f);
        let t = fmt.at(f);
        if t == NUL {
            return;
        }
        f += 1;
        match char::from_u32(u32::from(t)).unwrap_or('\0') {
            // A character of the call's width, or with `C` of the other.
            'c' | 'C' => {
                let v = call.next(false) as u16;
                let ansi = s.narrow || (!s.wide && form.ansi == (t == ch(b'c')));
                let fill = s.width.saturating_sub(1);
                if !s.left {
                    pad(call, form, if s.zero { b'0' } else { b' ' }, fill);
                }
                call.push(if ansi { v & 0xFF } else { v }, ansi);
                if s.left {
                    pad(call, form, b' ', fill);
                }
            }
            's' | 'S' => {
                let at = call.next(false);
                let ansi = s.narrow || (!s.wide && form.ansi == (t == ch(b's')));
                string(at, ansi, &s, form, call);
            }
            'd' | 'i' | 'u' | 'x' | 'X' => integer(t, &s, form, call),
            'p' if form.pointer != 0 => integer(t, &s, form, call),
            _ => call.push(t, form.ansi),
        }
    }
}

fn string(at: u64, ansi: bool, s: &Spec, form: Form, call: &mut impl Call) {
    let null = b"(null)";
    let unit =
        |call: &dyn Fn(usize) -> u16, i: usize| if at == 0 { null.get(i).map_or(0, |&b| ch(b)) } else { call(i) };
    // The characters up to the precision, and none after it: the string
    // need not be terminated then.
    let mut n = 0;
    while s.precision.is_none_or(|p| at == 0 || n < p) && unit(&|i| call.unit(at, ansi, i), n) != NUL {
        n += 1;
    }
    let fill = s.width.saturating_sub(n);
    if !s.left {
        pad(call, form, b' ', fill);
    }
    for i in 0..n {
        let c = unit(&|i| call.unit(at, ansi, i), i);
        call.push(c, if at == 0 { form.ansi } else { ansi });
    }
    if s.left {
        pad(call, form, b' ', fill);
    }
}

fn integer(t: u16, s: &Spec, form: Form, call: &mut impl Call) {
    let raw = call.next(s.big);
    let pointer = t == ch(b'p');
    let signed = t == ch(b'd') || t == ch(b'i');
    let value = match (s.big || pointer, signed) {
        (true, _) => raw,
        (false, true) => i64::from(raw as i32) as u64,
        (false, false) => u64::from(raw as u32),
    };
    let minus = signed && (value as i64) < 0;
    let mut rest = if minus { (value as i64).unsigned_abs() } else { value };
    let hex = pointer || t == ch(b'x') || t == ch(b'X');
    let base = if hex { 16 } else { 10 };
    let digits: &[u8; 16] = if t == ch(b'x') { b"0123456789abcdef" } else { b"0123456789ABCDEF" };
    // The digits, last first: 64 at most, as wsprintf's precision is.
    let mut text = [b'0'; 64];
    let mut n = 0;
    while rest != 0 || n == 0 {
        text[n] = digits[(rest % base) as usize];
        rest /= base;
        n += 1;
    }
    let least = if pointer { form.pointer } else { s.precision.unwrap_or(0) };
    n = n.max(least.min(text.len()));
    let prefix = s.hash && hex && value != 0 && !pointer;
    // The width does not count the prefix (D1613): `%#04x` of 0x409 is
    // "0x0409".
    let fill = s.width.saturating_sub(n + usize::from(minus));
    if !s.left && !s.zero {
        pad(call, form, b' ', fill);
    }
    if minus {
        call.push(ch(b'-'), form.ansi);
    }
    if prefix {
        call.push(ch(b'0'), form.ansi);
        call.push(t, form.ansi);
    }
    if !s.left && s.zero {
        pad(call, form, b'0', fill);
    }
    for &d in text[..n].iter().rev() {
        call.push(ch(d), form.ansi);
    }
    if s.left {
        pad(call, form, b' ', fill);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::string::String;
    use std::vec::Vec;

    /// Arguments, and strings by their index plus one.
    struct Fake<'a> {
        args: &'a [u64],
        strings: &'a [&'a str],
        out: String,
    }

    impl Call for Fake<'_> {
        fn next(&mut self, _big: bool) -> u64 {
            let (first, rest) = self.args.split_first().expect("no argument left");
            self.args = rest;
            *first
        }
        fn unit(&self, at: u64, _ansi: bool, i: usize) -> u16 {
            let s = self.strings[at as usize - 1].as_bytes();
            assert!(i <= s.len(), "read past the end");
            s.get(i).map_or(0, |&b| u16::from(b))
        }
        fn push(&mut self, c: u16, ansi: bool) {
            // A wide character is marked in the A form's output.
            if !ansi && c >= 0x80 {
                self.out.push('w');
            }
            self.out.push(char::from_u32(u32::from(c)).unwrap());
        }
    }

    fn run(fmt: &str, args: &[u64], strings: &[&str]) -> String {
        let f: Vec<u16> = fmt.encode_utf16().collect();
        let mut call = Fake { args, strings, out: String::new() };
        format(&f[..], Form { ansi: true, pointer: 8 }, &mut call);
        assert!(call.args.is_empty(), "arguments left");
        call.out
    }

    #[test]
    fn integers() {
        assert_eq!(run("[%d|%i|%u]", &[u64::MAX, 40, u64::MAX], &[]), "[-1|40|4294967295]");
        assert_eq!(run("[%5d|%-5d|%05d]", &[u64::from(-42i32 as u32); 3], &[]), "[  -42|-42  |-0042]");
        assert_eq!(run("%.3d %6.3d", &[7, 7], &[]), "007    007");
        assert_eq!(run("%x %X %#x %#X %#x", &[0xBEEF, 0xBEEF, 0xBEEF, 0xBEEF, 0], &[]), "beef BEEF 0xbeef 0XBEEF 0");
        assert_eq!(run("%#04x|%#2x|%#8X|%-#6x|%#.4x", &[0x409; 5], &[]), "0x0409|0x409|     0X409|0x409   |0x0409");
        assert_eq!(run("%I64d %I64x", &[1 << 40, 1 << 40], &[]), "1099511627776 10000000000");
        assert_eq!(run("%ld %hu", &[5, 6], &[]), "5 6");
        assert_eq!(run("%p", &[0x1A2B], &[]), "00001A2B");
    }

    #[test]
    fn text() {
        assert_eq!(run("%s=%s;", &[1, 2], &["key", "value"]), "key=value;");
        assert_eq!(run("[%8s|%-8s|%.2s|%4.2s]", &[1; 4], &["left"]), "[    left|left    |le|  le]");
        assert_eq!(run("[%s]", &[0], &[]), "[(null)]");
        assert_eq!(run("%c%3c%-3c|", &[65, 66, 67], &[]), "A  BC  |");
        assert_eq!(run("%C%lc%hc", &[0xE9; 3], &[]), "w\u{E9}w\u{E9}\u{E9}");
        assert_eq!(run("100%% %q", &[], &[]), "100% q");
        assert_eq!(run("end%", &[], &[]), "end");
        assert_eq!(run("", &[], &[]), "");
    }
}
