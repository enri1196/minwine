//! `wnsprintf`'s formats (D1467), as runs 52348517945, 52354630882 and 52358195642 show them: the
//! flags `-`, `+`, a space, `0` and `#`, a width and a precision with their `*`, the
//! sizes `h`, `l`, `ll`, `w`, `I`, `I32`, `I64`, `j`, `t` and `z`, and the types c, C, d,
//! i, o, p, s, S, u, x, X and Z. The caller fetches the arguments, reads the texts and
//! keeps the output's limit. user32's `wsprintf` knows fewer: [`crate::printf`].

use core::ops::ControlFlow;

use crate::text::{NUL, Text};

const fn ch(c: u8) -> u16 {
    c as u16
}

/// [`ControlFlow::Break`] when the output has no room left, which ends the call.
pub type Room = ControlFlow<()>;

/// What the caller supplies.
pub trait Call {
    /// A text among the arguments.
    type Source;
    /// The next argument: the 32 bits of an `int`, or 64 when `big`.
    fn number(&mut self, big: bool) -> u64;
    /// The next argument as an address.
    fn pointer(&mut self) -> u64;
    /// The next argument as a text of UTF-16 or of bytes, `None` for NULL.
    fn text(&mut self, wide: bool) -> Option<Self::Source>;
    /// The next argument as the text of an `ANSI_STRING` or a `UNICODE_STRING`, with its
    /// count of units; `None` for no structure or no text in it.
    fn counted(&mut self, wide: bool) -> Option<(Self::Source, usize)>;
    fn unit(&self, text: &Self::Source, i: usize) -> u16;
    /// Write a character, a UTF-16 unit or a byte of the ANSI code page.
    fn push(&mut self, c: u16, wide: bool) -> Room;
}

/// Of which form the call is, and its program.
#[derive(Clone, Copy, Debug)]
pub struct Form {
    /// The W form: `%s` and `%c` are wide.
    pub wide: bool,
    /// Pointers of 64 bits.
    pub wide_pointers: bool,
}

/// What stands between a `%` and its type.
#[derive(Clone, Copy, Debug, Default)]
struct Spec {
    left: bool,
    plus: bool,
    space: bool,
    zero: bool,
    hash: bool,
    width: usize,
    precision: Option<usize>,
    /// `h`, and the others of 16 bits.
    short: bool,
    /// `l` and `w`.
    long: bool,
    /// `w`, which alone makes a counted text wide.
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

/// Does `t` hold the ASCII text `s` at `at`? Reads nothing after a difference.
fn holds(t: &(impl Text + ?Sized), at: usize, s: &str) -> bool {
    s.bytes().enumerate().all(|(i, b)| t.at(at + i) == ch(b))
}

/// Read a conversion up to its type.
fn spec(fmt: &(impl Text + ?Sized), f: &mut usize, form: Form, call: &mut impl Call) -> Spec {
    const STAR: u16 = ch(b'*');
    let mut s = Spec::default();
    loop {
        match u8::try_from(fmt.at(*f)) {
            Ok(b'-') => s.left = true,
            Ok(b'+') => s.plus = true,
            Ok(b' ') => s.space = true,
            Ok(b'0') => s.zero = true,
            Ok(b'#') => s.hash = true,
            _ => break,
        }
        *f += 1;
    }
    // Below 0 it is a width to the left.
    if fmt.at(*f) == STAR {
        *f += 1;
        let width = call.number(false) as i32;
        s.left |= width < 0;
        s.width = width.unsigned_abs() as usize;
    } else {
        s.width = number(fmt, f);
    }
    if fmt.at(*f) == ch(b'.') {
        *f += 1;
        s.precision = if fmt.at(*f) == STAR {
            *f += 1;
            usize::try_from(call.number(false) as i32).ok()
        } else {
            Some(number(fmt, f))
        };
    }
    loop {
        match u8::try_from(fmt.at(*f)) {
            Ok(b'h') => s.short = true,
            Ok(b'l') if fmt.at(*f + 1) == ch(b'l') => {
                s.big = true;
                *f += 1;
            }
            Ok(b'l') => s.long = true,
            Ok(b'w') => (s.long, s.wide) = (true, true),
            Ok(b'j') => s.big = true,
            Ok(b't' | b'z') => s.big |= form.wide_pointers,
            // Modifiers without a meaning here.
            Ok(b'L' | b'F' | b'N') => {}
            Ok(b'I') if holds(fmt, *f + 1, "64") => {
                s.big = true;
                *f += 2;
            }
            Ok(b'I') if holds(fmt, *f + 1, "32") => *f += 2,
            // Any other `I` is a type that is not known.
            Ok(b'I') if matches!(u8::try_from(fmt.at(*f + 1)), Ok(b'd' | b'i' | b'o' | b'u' | b'x' | b'X')) => {
                s.big |= form.wide_pointers;
            }
            _ => return s,
        }
        *f += 1;
    }
}

fn pad(call: &mut impl Call, form: Form, c: u8, n: usize) -> Room {
    (0..n).try_for_each(|_| call.push(ch(c), form.wide))
}

/// Write `fmt` with its arguments. A `%` with an unknown type writes that type alone and
/// takes no argument; one at the end of the format ends the output.
pub fn format(fmt: &(impl Text + ?Sized), form: Form, call: &mut impl Call) -> Room {
    let mut f = 0;
    loop {
        let c = fmt.at(f);
        if c == NUL {
            return Room::Continue(());
        }
        f += 1;
        if c != ch(b'%') {
            call.push(c, form.wide)?;
            continue;
        }
        let s = spec(fmt, &mut f, form, call);
        let kind = fmt.at(f);
        if kind == NUL {
            return Room::Continue(());
        }
        f += 1;
        // A character or a text of the call's width, or with a capital of the other.
        let wide = |capital: u8| !s.short && (s.long || form.wide != (kind == ch(capital)));
        match u8::try_from(kind) {
            Ok(b'c' | b'C') => character(wide(b'C'), &s, form, call)?,
            Ok(b's' | b'S') => string(wide(b'S'), &s, form, call)?,
            Ok(b'Z') => counted(&s, form, call)?,
            Ok(kind @ (b'd' | b'i' | b'o' | b'u' | b'x' | b'X' | b'p')) => integer(kind, &s, form, call)?,
            _ => call.push(kind, form.wide)?,
        }
    }
}

/// The blanks before or after `n` characters; zeros before them count for texts too.
fn fill(before: bool, n: usize, s: &Spec, form: Form, call: &mut impl Call) -> Room {
    if s.left == before {
        return Room::Continue(());
    }
    pad(call, form, if s.zero && before { b'0' } else { b' ' }, s.width.saturating_sub(n))
}

fn character(wide: bool, s: &Spec, form: Form, call: &mut impl Call) -> Room {
    let v = call.number(false) as u16;
    fill(true, 1, s, form, call)?;
    call.push(if wide { v } else { v & 0xFF }, wide)?;
    fill(false, 1, s, form, call)
}

/// What stands for a text that is not there, `most` characters of it.
fn no_text(most: usize, s: &Spec, form: Form, call: &mut impl Call) -> Room {
    let null = "(null)".as_bytes();
    let null = &null[..most.min(null.len())];
    fill(true, null.len(), s, form, call)?;
    null.iter().try_for_each(|&b| call.push(ch(b), form.wide))?;
    fill(false, null.len(), s, form, call)
}

/// A text with a count: the precision is not looked at, and a NUL is a character like
/// others, but ends the call where a byte becomes a UTF-16 unit.
fn counted(s: &Spec, form: Form, call: &mut impl Call) -> Room {
    let Some((text, n)) = call.counted(s.wide) else { return no_text(usize::MAX, s, form, call) };
    fill(true, n, s, form, call)?;
    for i in 0..n {
        match call.unit(&text, i) {
            NUL if form.wide && !s.wide => return Room::Break(()),
            c => call.push(c, s.wide)?,
        }
    }
    fill(false, n, s, form, call)
}

fn string(wide: bool, s: &Spec, form: Form, call: &mut impl Call) -> Room {
    let most = s.precision.unwrap_or(usize::MAX);
    let Some(text) = call.text(wide) else { return no_text(most, s, form, call) };
    // The characters up to the precision, and none after it: the text need not
    // be terminated then. They are counted first only where blanks precede them.
    if s.width > 0 && !s.left {
        let n = (0..most).find(|&i| call.unit(&text, i) == NUL).unwrap_or(most);
        fill(true, n, s, form, call)?;
    }
    let mut n = 0;
    while n < most {
        let c = call.unit(&text, n);
        if c == NUL {
            break;
        }
        call.push(c, wide)?;
        n += 1;
    }
    fill(false, n, s, form, call)
}

fn integer(kind: u8, s: &Spec, form: Form, call: &mut impl Call) -> Room {
    let signed = matches!(kind, b'd' | b'i');
    let raw = if kind == b'p' { call.pointer() } else { call.number(s.big) };
    let value = match (kind, signed) {
        (b'p', _) => raw,
        (_, true) if s.short => i64::from(raw as i16) as u64,
        (_, false) if s.short => u64::from(raw as u16),
        _ if s.big => raw,
        (_, true) => i64::from(raw as i32) as u64,
        (_, false) => u64::from(raw as u32),
    };
    let minus = signed && (value as i64) < 0;
    let mut rest = if minus { (value as i64).unsigned_abs() } else { value };
    let base = match kind {
        b'x' | b'X' | b'p' => 16,
        b'o' => 8,
        _ => 10,
    };
    let digits: &[u8; 16] = if kind == b'x' { b"0123456789abcdef" } else { b"0123456789ABCDEF" };
    // The digits, last first: 22 at most, in base 8.
    let mut text = [0u8; 22];
    let mut n = 0;
    while rest != 0 {
        text[n] = digits[(rest % base) as usize];
        rest /= base;
        n += 1;
    }
    // A pointer has all its digits, whatever the precision.
    let precision = if kind == b'p' { Some(if form.wide_pointers { 16 } else { 8 }) } else { s.precision };
    let mut zeros = precision.unwrap_or(1).saturating_sub(n);
    let mut prefix: &[u8] = &[];
    if minus {
        prefix = b"-";
    } else if signed && s.plus {
        prefix = b"+";
    } else if signed && s.space {
        prefix = b" ";
    } else if s.hash && value != 0 && base == 16 {
        prefix = if kind == b'x' { b"0x" } else { b"0X" };
    } else if s.hash && base == 8 && zeros == 0 {
        zeros = 1;
    }
    let len = prefix.len() + zeros + n;
    // A width of zeros is more digits, and only without a precision.
    let all_zeros = s.zero && !s.left && precision.is_none();
    if all_zeros {
        zeros += s.width.saturating_sub(len);
    } else if !s.left {
        pad(call, form, b' ', s.width.saturating_sub(len))?;
    }
    prefix.iter().try_for_each(|&b| call.push(ch(b), form.wide))?;
    pad(call, form, b'0', zeros)?;
    text[..n].iter().rev().try_for_each(|&d| call.push(ch(d), form.wide))?;
    if s.left { pad(call, form, b' ', s.width.saturating_sub(len)) } else { Room::Continue(()) }
}
