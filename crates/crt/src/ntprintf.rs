//! The printf engine of ntdll's C runtime (M11, D1271), the one behind
//! `_snprintf`, `swprintf` and the rest of ntdll's family.
//!
//! It is older and smaller than UCRT's ([`crate::printf`], whose
//! [`Env`], [`Out`] and [`Unit`] it shares):
//!
//! - there are no floating-point conversions (WDK "DbgPrint": `%f`, `%e`,
//!   `%E`, `%g`, `%G`, `%a` and `%A` are not supported) and no `%n`; such a
//!   letter is written as it is and takes no argument (D187), except by the
//!   `_s` functions, for which it is an error (run r1, D1400);
//! - `l` and `w` make text wide, `h` makes it narrow and an integer a
//!   `short`; `ll`, `I64` and `j` make an integer 64 bits wide; `I`, `z` and
//!   `t` give it a pointer's size; `I32` changes nothing (Learn's sizes).
//!
//! Known from Wine's behaviour first (D1272); run r1 has the size prefixes and
//! the letters it asked for so:
//!
//! - any character that is no conversion is written like those letters, and
//!   a specification the string ends in is dropped: nothing is an error;
//! - size prefixes add up in any order and number: a pair `ll`, `I64` or `j`
//!   decides whatever else is there, `hh` is `h` (Learn, for the UCRT: a
//!   `char`), and `L`, `F` and `N` change nothing (`%N%d` is `%d`, run r1);
//! - a character the ANSI code page lacks is `?`.
//!
//! `%Z` takes an `ANSI_STRING` and `%wZ` a `UNICODE_STRING` (WDK
//! "DbgPrint"). `w` alone makes the string wide: `l` and `h` say nothing
//! there. A `%wZ` whose `Length` is odd ends the output (runs E2 and E3,
//! D1436).
//!
//! Each unit goes out by itself, so that what comes before a pointer that
//! cannot be read is in the buffer, and the output ends at the first unit that
//! does not fit: no argument is taken and no text read after it (run E3).

use crate::printf::{Env, Unit};

/// Where the units go.
pub trait Room<C: Unit> {
    /// Take `c` as unit `at`, or say that there is no room for it.
    fn put(&mut self, at: usize, c: C) -> bool;
}

/// Why the output ended before its format did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// A unit had no room.
    Full,
    /// A string of a wrong `Length`, a text with a character that is none, or
    /// for the `_s` functions a letter that is no conversion, behind so many
    /// units.
    Wrong(usize),
}

struct Wrong;

/// Gives a [`Room`] its units, up to the one that it has no room for.
struct Sink<'a, C: Unit, R: Room<C>> {
    room: &'a mut R,
    count: usize,
    full: bool,
    unit: core::marker::PhantomData<C>,
}

impl<C: Unit, R: Room<C>> Sink<'_, C, R> {
    #[inline(always)]
    fn put(&mut self, c: C) {
        self.full = self.full || !self.room.put(self.count, c);
        self.count += usize::from(!self.full);
    }

    fn ascii(&mut self, s: &[u8]) {
        s.iter().for_each(|&b| self.put(C::from_u32(u32::from(b))));
    }

    fn repeat(&mut self, b: u8, n: usize) {
        for _ in 0..n {
            if self.full {
                return;
            }
            self.put(C::from_u32(u32::from(b)));
        }
    }
}

/// One specification's flags, width, precision and prefixes.
#[derive(Clone, Copy, Default)]
struct Spec {
    left: bool,
    zero: bool,
    alternate: bool,
    /// `+` or a space, or 0.
    sign: u8,
    width: usize,
    precision: Option<usize>,
    /// `h`.
    short: bool,
    /// `l` or `w`.
    wide: bool,
    /// `w`, which alone makes the string of a `Z` wide.
    string: bool,
    /// `ll`, `I64`, `j`.
    double: bool,
    /// `I`, `z`, `t`.
    pointer: bool,
}

/// Where a text argument's characters are.
#[derive(Clone, Copy)]
struct Text {
    at: At,
    wide: bool,
    /// Units at most; a NUL ends it earlier unless `counted`.
    limit: usize,
    counted: bool,
}

#[derive(Clone, Copy)]
enum At {
    Address(u64),
    /// The one unit of `%c`.
    Value(u16),
}

impl Text {
    fn unit<E: Env>(&self, env: &E, i: usize) -> Option<u32> {
        if i >= self.limit {
            return None;
        }
        let c = match self.at {
            At::Value(v) if self.wide => u32::from(v),
            At::Value(v) => u32::from(v & 0xff),
            At::Address(a) if self.wide => u32::from(env.unit(a + 2 * i as u64)),
            At::Address(a) => u32::from(env.byte(a + i as u64)),
        };
        (c != 0 || self.counted).then_some(c)
    }

    /// Give each output unit to `put` for as long as it says so; returns how
    /// many there were, or [`Wrong`] at a NUL in a counted ANSI string
    /// that is to be made wide.
    fn each<C: Unit, E: Env>(&self, env: &E, mut put: impl FnMut(C) -> bool) -> Result<usize, Wrong> {
        let mut n = 0;
        let mut i = 0;
        if self.wide == C::WIDE {
            while let Some(c) = self.unit(env, i) {
                i += 1;
                if !put(C::from_u32(c)) {
                    break;
                }
            }
            return Ok(i);
        }
        // Between the widths, a text is read on when there is no more room (run
        // E3 for an ANSI one).
        let mut one = |c: u32| {
            put(C::from_u32(c));
            n += 1;
        };
        while let Some(c) = self.unit(env, i) {
            i += 1;
            if self.wide {
                let low = if (0xd800..0xdc00).contains(&c) { self.unit(env, i) } else { None };
                let pair = low
                    .filter(|l| (0xdc00..0xe000).contains(l))
                    .and_then(|l| env.wide_to_mb(0x10000 + ((c - 0xd800) << 10) + (l - 0xdc00)));
                if pair.is_some() {
                    i += 1;
                }
                match pair.or_else(|| env.wide_to_mb(c)) {
                    Some((b, len)) => b[..len].iter().for_each(|&b| one(u32::from(b))),
                    None => one(u32::from(b'?')),
                }
            } else {
                if c == 0 && matches!(self.at, At::Address(_)) {
                    return Err(Wrong);
                }
                // One byte in every ANSI code page: what is behind it may not be
                // there (native run E4).
                if c < 0x80 {
                    one(c);
                    continue;
                }
                let mut bytes = [c as u8, 0, 0, 0];
                let mut m = 1;
                while m < 4
                    && let Some(b) = self.unit(env, i - 1 + m)
                {
                    bytes[m] = b as u8;
                    m += 1;
                }
                match env.mb_to_wide(&bytes[..m]) {
                    Some((w, len, used)) => {
                        w[..len].iter().for_each(|&u| one(u32::from(u)));
                        i += used.max(1) - 1;
                    }
                    None => one(0xfffd),
                }
            }
        }
        Ok(n)
    }
}

/// Format the string at `format` into `room`; returns the units written, or
/// why there are not more. A letter that is no conversion ends a `strict`
/// format.
pub fn format<C: Unit, E: Env, R: Room<C>>(
    format: u64,
    env: &mut E,
    room: &mut R,
    strict: bool,
) -> Result<usize, Stop> {
    let mut w = Sink { room, count: 0, full: false, unit: core::marker::PhantomData };
    let mut f = Reader { at: format, wide: C::WIDE };
    let percent = Some(u32::from(b'%'));
    while !w.full {
        // What stands before the next `%`, counted here: `w` and `f` are in memory.
        let (mut here, mut count) = (f, w.count);
        let mut next = here.next(env);
        while let Some(c) = next.filter(|_| next != percent) {
            w.full = !w.room.put(count, C::from_u32(c));
            if w.full {
                break;
            }
            count += 1;
            next = here.next(env);
        }
        (f, w.count) = (here, count);
        if w.full {
            break;
        }
        if next.is_none() {
            return Ok(w.count);
        }
        let spec = f.spec(env);
        let Some(conversion) = f.next(env) else { return Ok(w.count) };
        if convert(&mut w, env, spec, conversion, strict).is_err() {
            return Err(Stop::Wrong(w.count));
        }
    }
    // The unit behind the last one is read all the same (run E3), though nobody
    // uses it: the compiler must not leave that out.
    core::hint::black_box(f.next(env));
    Err(Stop::Full)
}

/// The format string, read no further than its NUL.
#[derive(Clone, Copy)]
struct Reader {
    at: u64,
    wide: bool,
}

impl Reader {
    /// Unit `k` from here, an ASCII one as a byte.
    fn peek<E: Env>(&self, env: &E, k: u64) -> u32 {
        if self.wide { u32::from(env.unit(self.at + 2 * k)) } else { u32::from(env.byte(self.at + k)) }
    }

    fn ascii<E: Env>(&self, env: &E, k: u64) -> u8 {
        u8::try_from(self.peek(env, k)).unwrap_or(0xff)
    }

    fn skip(&mut self, k: u64) {
        self.at += if self.wide { 2 * k } else { k };
    }

    fn next<E: Env>(&mut self, env: &E) -> Option<u32> {
        let c = self.peek(env, 0);
        if c == 0 {
            return None;
        }
        self.skip(1);
        Some(c)
    }

    fn number<E: Env>(&mut self, env: &E) -> usize {
        let mut n = 0usize;
        while let c @ b'0'..=b'9' = self.ascii(env, 0) {
            n = n.saturating_mul(10).saturating_add(usize::from(c - b'0'));
            self.skip(1);
        }
        n
    }

    /// What stands between the `%` and the conversion.
    fn spec<E: Env>(&mut self, env: &mut E) -> Spec {
        let mut s = Spec::default();
        loop {
            match self.ascii(env, 0) {
                b'+' => s.sign = b'+',
                b' ' if s.sign == 0 => s.sign = b' ',
                b' ' => {}
                b'-' => s.left = true,
                b'0' => s.zero = true,
                b'#' => s.alternate = true,
                _ => break,
            }
            self.skip(1);
        }
        if self.ascii(env, 0) == b'*' {
            self.skip(1);
            let v = env.arg() as i32;
            s.left |= v < 0;
            s.width = v.unsigned_abs() as usize;
        } else {
            s.width = self.number(env);
        }
        if self.ascii(env, 0) == b'.' {
            self.skip(1);
            s.precision = if self.ascii(env, 0) == b'*' {
                self.skip(1);
                usize::try_from(env.arg() as i32).ok()
            } else {
                Some(self.number(env))
            };
        }
        self.prefixes(env, &mut s);
        s
    }

    fn prefixes<E: Env>(&mut self, env: &E, s: &mut Spec) {
        let integer = |c: u8| matches!(c, b'd' | b'i' | b'o' | b'u' | b'x' | b'X');
        loop {
            let after = if self.ascii(env, 0) == 0 { 0 } else { self.ascii(env, 1) };
            let n = match self.ascii(env, 0) {
                b'l' if after == b'l' => {
                    s.double = true;
                    2
                }
                c @ (b'l' | b'w') => {
                    s.wide = true;
                    s.string |= c == b'w';
                    1
                }
                b'h' => {
                    s.short = true;
                    1
                }
                b'j' => {
                    s.double = true;
                    1
                }
                b'L' | b'F' | b'N' => 1,
                b'z' | b't' if integer(after) => {
                    s.pointer = true;
                    1
                }
                b'I' if after == b'6' && self.ascii(env, 2) == b'4' => {
                    s.double = true;
                    3
                }
                b'I' if after == b'3' && self.ascii(env, 2) == b'2' => 3,
                // No size before a `STRING` either (run E2).
                b'I' if after == 0 || after == b'Z' || after.is_ascii_digit() => return,
                b'I' => {
                    s.pointer |= integer(after);
                    1
                }
                _ => return,
            };
            self.skip(n);
        }
    }
}

/// Write one conversion.
fn convert<C: Unit, E: Env, R: Room<C>>(
    w: &mut Sink<'_, C, R>,
    env: &mut E,
    s: Spec,
    conversion: u32,
    strict: bool,
) -> Result<(), Wrong> {
    // `h` and `w` beat the capital's "other width"; in a narrow function a
    // wide prefix beats `h`, in a wide one `h` beats it.
    let wide = |capital: bool| {
        if C::WIDE { !(s.short || (capital && !s.wide)) } else { s.wide || (capital && !s.short) }
    };
    match u8::try_from(conversion).unwrap_or(0) {
        c @ (b's' | b'S') => {
            let at = env.arg();
            let limit = s.precision.unwrap_or(usize::MAX);
            text(w, env, &s, Text { at: At::Address(at), wide: wide(c == b'S'), limit, counted: false })?;
        }
        c @ (b'c' | b'C') => {
            let v = env.arg() as u16;
            text(w, env, &s, Text { at: At::Value(v), wide: wide(c == b'C'), limit: 1, counted: true })?;
        }
        b'Z' => {
            let string = env.arg();
            let (at, bytes) = if string == 0 { (0, 0) } else { counted_string(env, string) };
            if s.string && at != 0 && bytes % 2 != 0 {
                return Err(Wrong);
            }
            let limit = if s.string { bytes / 2 } else { bytes };
            text(w, env, &s, Text { at: At::Address(at), wide: s.string, limit, counted: true })?;
        }
        c @ (b'd' | b'i' | b'u' | b'o' | b'x' | b'X' | b'p') => integer(w, env, s, c),
        // `%%`, and whatever is no conversion.
        _ if strict && conversion != u32::from(b'%') => return Err(Wrong),
        _ => w.put(C::from_u32(conversion)),
    }
    Ok(())
}

/// The buffer and `Length` of the `STRING` at `at`.
fn counted_string<E: Env>(env: &E, at: u64) -> (u64, usize) {
    let pointer = if E::X86 { 4 } else { 8 };
    let buffer = (0..pointer).fold(0u64, |v, k| v | u64::from(env.byte(at + pointer + k)) << (8 * k));
    (buffer, usize::from(env.unit(at)))
}

/// A text whose end is not known is measured before any of it is written, its
/// padding included: one that cannot be read leaves nothing (run E3).
fn text<C: Unit, E: Env, R: Room<C>>(w: &mut Sink<'_, C, R>, env: &E, s: &Spec, t: Text) -> Result<(), Wrong> {
    let null = b"(null)";
    // A precision does not shorten what stands for the text of a `STRING` (run E2).
    let most = s.precision.filter(|_| !t.counted).unwrap_or(usize::MAX);
    let null = matches!(t.at, At::Address(0)).then(|| &null[..null.len().min(most)]);
    let len = match null {
        Some(n) => n.len(),
        // The units of the string, not of what they become (run E3 for an ANSI one).
        None if t.counted => t.limit,
        None => t.each::<C, E>(env, |_| true)?,
    };
    let pad = s.width.saturating_sub(len);
    if !s.left {
        w.repeat(if s.zero { b'0' } else { b' ' }, pad);
    }
    match null {
        Some(n) => w.ascii(n),
        None => {
            t.each::<C, E>(env, |c| {
                w.put(c);
                !w.full
            })?;
        }
    }
    if s.left {
        w.repeat(b' ', pad);
    }
    Ok(())
}

fn integer<C: Unit, E: Env, R: Room<C>>(w: &mut Sink<'_, C, R>, env: &mut E, s: Spec, conversion: u8) {
    let pointer = conversion == b'p';
    let eight = if pointer || !s.double { !E::X86 && (pointer || s.pointer) } else { true };
    let raw = if s.double && !pointer { env.arg64() } else { env.arg() };
    let signed = matches!(conversion, b'd' | b'i');
    let short = s.short && !eight && !s.pointer && !pointer;
    let (negative, magnitude) = if signed {
        let v = if eight {
            raw as i64
        } else if short {
            i64::from(raw as i16)
        } else {
            i64::from(raw as i32)
        };
        (v < 0, v.unsigned_abs())
    } else if eight {
        (false, raw)
    } else if short {
        (false, u64::from(raw as u16))
    } else {
        (false, u64::from(raw as u32))
    };
    let (base, letters) = match conversion {
        b'o' => (8, 0),
        b'x' => (16, b'a'),
        b'X' | b'p' => (16, b'A'),
        _ => (10, 0),
    };
    let mut text = [0u8; 24];
    let mut first = text.len();
    let mut v = magnitude;
    while v != 0 {
        first -= 1;
        let d = (v % base) as u8;
        text[first] = if d < 10 { b'0' + d } else { letters + d - 10 };
        v /= base;
    }
    let digits = &text[first..];
    let precision = if pointer { Some(if E::X86 { 8 } else { 16 }) } else { s.precision };
    let mut zeros = precision.unwrap_or(1).saturating_sub(digits.len());
    if base == 8 && s.alternate && zeros == 0 {
        zeros = 1;
    }
    let mut prefix = [0u8; 2];
    let mut len = 0;
    if negative || (signed && s.sign != 0) {
        prefix[0] = if negative { b'-' } else { s.sign };
        len = 1;
    } else if base == 16 && s.alternate && magnitude != 0 {
        prefix = [b'0', if letters == b'a' { b'x' } else { b'X' }];
        len = 2;
    }
    let pad = s.width.saturating_sub(len + zeros + digits.len());
    // A precision turns `0` off (Learn "Flag directives"); `%p` has one.
    let zero = s.zero && !s.left && precision.is_none();
    if !s.left && !zero {
        w.repeat(b' ', pad);
    }
    w.ascii(&prefix[..len]);
    w.repeat(b'0', if zero { pad + zeros } else { zeros });
    w.ascii(digits);
    if s.left {
        w.repeat(b' ', pad);
    }
}

/// What a bounded function does once its text is out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End {
    /// Where a terminator goes.
    pub terminate: Option<usize>,
    /// The function's result.
    pub result: i32,
}

fn length(units: usize) -> i32 {
    i32::try_from(units).unwrap_or(-1)
}

/// `_snprintf` and `_snwprintf` with a buffer of `count` units: text that
/// fills it is not terminated, and more is -1. So is what ended early, but
/// terminated (run E3).
pub fn end(count: usize, how: Result<usize, Stop>) -> End {
    let written = match how {
        Ok(n) | Err(Stop::Wrong(n)) => Some(n),
        Err(Stop::Full) => None,
    };
    End { terminate: written.filter(|&n| n < count), result: how.map_or(-1, length) }
}

/// The units an `_s` function may write in a buffer of `size` (not 0): one
/// more than `count`, whose place its terminator takes afterwards (run E3).
pub fn secure_room(size: usize, count: usize) -> usize {
    size.min(count.saturating_add(1))
}

/// `_snprintf_s` (Learn): text longer than `count` is cut there and is -1;
/// text that does not fit the buffer empties it and is -1, unless `count`
/// is `_TRUNCATE`, which cuts it at the buffer's end. A `count` of 0 leaves
/// an empty string and is -1, whatever the text (D984); what is wrong empties
/// the buffer too. The last unit of [`secure_room`] is a NUL in any case.
pub fn secure_end(size: usize, count: usize, how: Result<usize, Stop>) -> End {
    let empty = End { terminate: Some(0), result: -1 };
    match how {
        _ if count == 0 => empty,
        Err(Stop::Wrong(_)) => empty,
        Ok(n) if n < secure_room(size, count) => End { terminate: Some(n), result: length(n) },
        _ if count == usize::MAX || count < size => End { terminate: None, result: -1 },
        _ => empty,
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::format;
    use std::string::{String, ToString};
    use std::vec::Vec;

    /// Memory from address 0x100 on, and the argument slots. The code page
    /// is Latin-1.
    struct T<const X86: bool> {
        mem: Vec<u8>,
        args: Vec<u64>,
        next: usize,
    }

    impl<const X: bool> Env for T<X> {
        const X86: bool = X;
        fn arg(&mut self) -> u64 {
            self.next += 1;
            let v = self.args[self.next - 1];
            if X { v & 0xffff_ffff } else { v }
        }
        fn arg64(&mut self) -> u64 {
            if X {
                let low = self.arg();
                low | self.arg() << 32
            } else {
                self.arg()
            }
        }
        fn byte(&self, addr: u64) -> u8 {
            self.mem[addr as usize - 0x100]
        }
        fn unit(&self, addr: u64) -> u16 {
            u16::from_le_bytes([self.byte(addr), self.byte(addr + 1)])
        }
        fn store(&mut self, _: u64, _: u64, _: usize) {
            panic!("ntdll's printf stores nothing");
        }
        fn mb_to_wide(&self, bytes: &[u8]) -> Option<([u16; 2], usize, usize)> {
            Some(([u16::from(bytes[0]), 0], 1, 1))
        }
        fn wide_to_mb(&self, c: u32) -> Option<([u8; 4], usize)> {
            u8::try_from(c).ok().map(|b| ([b, 0, 0, 0], 1))
        }
    }

    /// What was written, at most `.1` units.
    struct Collect(Vec<u32>, usize);
    impl Collect {
        fn new() -> Collect {
            Collect(Vec::new(), usize::MAX)
        }
        fn take(&mut self, c: u32) -> bool {
            let fits = self.0.len() < self.1;
            if fits {
                self.0.push(c);
            }
            fits
        }
    }
    impl Room<u8> for Collect {
        fn put(&mut self, at: usize, c: u8) -> bool {
            assert_eq!(at, self.0.len());
            self.take(c.into())
        }
    }
    impl Room<u16> for Collect {
        fn put(&mut self, at: usize, c: u16) -> bool {
            assert_eq!(at, self.0.len());
            self.take(c.into())
        }
    }

    enum A {
        N(u64),
        S(&'static str),
        W(&'static str),
    }
    use A::{N, S, W};

    fn wide_bytes(s: &str) -> Vec<u8> {
        s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
    }

    fn run<C: Unit, const X: bool>(f: &str, args: &[A]) -> String
    where
        Collect: Room<C>,
    {
        let mut t = T::<X> { mem: Vec::new(), args: Vec::new(), next: 0 };
        for a in args {
            let bytes = match a {
                N(v) => {
                    t.args.push(*v);
                    continue;
                }
                S(s) => s.chars().map(|c| c as u8).chain([0]).collect(),
                W(s) => wide_bytes(s),
            };
            t.args.push(0x100 + t.mem.len() as u64);
            t.mem.extend(bytes);
        }
        let at = 0x100 + t.mem.len() as u64;
        t.mem.extend(if C::WIDE { wide_bytes(f) } else { f.bytes().chain([0]).collect() });
        let mut out = Collect::new();
        let n = format::<C, _, _>(at, &mut t, &mut out, false).unwrap();
        assert_eq!(n, out.0.len());
        assert_eq!(t.next, t.args.len(), "{f}: arguments taken");
        out.0.iter().map(|&c| char::from_u32(c).unwrap()).collect()
    }

    fn both(f: &str, args: &[A], want: &str) {
        assert_eq!(run::<u8, false>(f, args), want, "{f}");
        assert_eq!(run::<u16, false>(f, args), want, "{f} wide");
    }

    /// Learn's size prefixes for an integer, and the bits each selects in
    /// 64-bit and in 32-bit code. `hh` is a `short` here (D1271).
    const SIZES: [(&str, u32, u32); 11] = [
        ("", 32, 32),
        ("hh", 16, 16),
        ("h", 16, 16),
        ("l", 32, 32),
        ("I32", 32, 32),
        ("ll", 64, 64),
        ("I64", 64, 64),
        ("j", 64, 64),
        ("I", 64, 32),
        ("z", 64, 32),
        ("t", 64, 32),
    ];

    /// `v`'s low `bits` as the conversion `c` shows them.
    fn shown(v: u64, bits: u32, c: char) -> String {
        let low = v << (64 - bits) >> (64 - bits);
        let signed = (v << (64 - bits)) as i64 >> (64 - bits);
        match c {
            'd' | 'i' => signed.to_string(),
            'u' => low.to_string(),
            'o' => format!("{low:o}"),
            'x' => format!("{low:x}"),
            _ => format!("{low:X}"),
        }
    }

    #[test]
    fn each_size_with_each_integer_conversion() {
        // The top bit of every half, of every quarter, and neither.
        for v in [0xfedc_ba98_f654_b210u64, 0x0123_4567_7654_1357, 0, u64::MAX, 1 << 63, 1 << 31, 1 << 15] {
            for (size, bits, bits32) in SIZES {
                for c in ['d', 'i', 'u', 'o', 'x', 'X'] {
                    let f = format!("%{size}{c}");
                    both(&f, &[N(v)], &shown(v, bits, c));
                    // In 32-bit code a 64-bit value is two slots.
                    let slots: &[A] = if bits32 == 64 { &[N(v), N(v >> 32)] } else { &[N(v)] };
                    assert_eq!(run::<u8, true>(&f, slots), shown(v, bits32, c), "{f} 32-bit");
                }
            }
        }
    }

    /// What Learn's flag, width and precision rules make of `v` in a `%d` or
    /// a `%x`.
    fn field(flags: &str, width: usize, precision: Option<usize>, v: i32, hex: bool) -> String {
        let has = |c: char| flags.contains(c);
        let mut digits = if hex { format!("{v:x}") } else { v.unsigned_abs().to_string() };
        if precision == Some(0) && v == 0 {
            digits.clear();
        }
        let digits = "0".repeat(precision.unwrap_or(1).saturating_sub(digits.len())) + &digits;
        let prefix = match (hex, v) {
            (true, 0) => "",
            (true, _) => {
                if has('#') {
                    "0x"
                } else {
                    ""
                }
            }
            (false, i32::MIN..=-1) => "-",
            (false, _) => {
                if has('+') {
                    "+"
                } else if has(' ') {
                    " "
                } else {
                    ""
                }
            }
        };
        let pad = width.saturating_sub(prefix.len() + digits.len());
        if has('-') {
            format!("{prefix}{digits}{}", " ".repeat(pad))
        } else if has('0') && precision.is_none() {
            format!("{prefix}{}{digits}", "0".repeat(pad))
        } else {
            format!("{}{prefix}{digits}", " ".repeat(pad))
        }
    }

    #[test]
    fn every_set_of_flags_with_width_and_precision() {
        for set in 0..32 {
            let flags: String = ['-', '+', ' ', '0', '#']
                .iter()
                .enumerate()
                .filter(|(i, _)| set >> i & 1 != 0)
                .map(|(_, c)| c)
                .collect();
            for width in [0usize, 9] {
                for precision in [None, Some(0), Some(6)] {
                    let mut f = flags.clone();
                    if width != 0 {
                        f += &width.to_string();
                    }
                    if let Some(p) = precision {
                        f += &format!(".{p}");
                    }
                    for v in [0, 739, -739] {
                        let arg = [N(u64::from(v as u32))];
                        both(&format!("%{f}d"), &arg, &field(&flags, width, precision, v, false));
                        both(&format!("%{f}x"), &arg, &field(&flags, width, precision, v, true));
                    }
                }
            }
        }
        // `#` with `o` gives a nonzero value one leading zero, at least.
        both("%#o %#.2o %#.5o %o", &[N(0o62), N(0o62), N(0o62), N(0o62)], "062 062 00062 62");
    }

    #[test]
    fn width_and_precision_from_arguments() {
        for n in [-7i32, -1, 0, 1, 7] {
            let arg = || N(u64::from(n as u32));
            // A negative width is the `-` flag and a width; a negative
            // precision is none (C).
            let width = n.unsigned_abs() as usize;
            both("%*d", &[arg(), N(64)], &field(if n < 0 { "-" } else { "" }, width, None, 64, false));
            both("%.*d", &[arg(), N(64)], &field("", 0, usize::try_from(n).ok(), 64, false));
        }
        both("%*.*d", &[N(6), N(3), N(9)], "   009");
    }

    #[test]
    fn a_character_that_is_no_conversion_is_written() {
        // Flags, digits, `.`, `*`, the size prefixes and the conversions.
        for c in ('!'..='~').filter(|&c| !"-+ 0#123456789.*hlLwjztIFNdiuoxXpcCsSZ".contains(c)) {
            both(&format!("%{c}%d"), &[N(3)], &format!("{c}3"));
            both(&format!("[%-4.2{c}]"), &[], &format!("[{c}]"));
        }
        // `N` is a prefix, so the second `%` is the conversion (run r1).
        both("[%N%d]", &[], "[%d]");
        // A specification the string ends in is dropped.
        for f in ["", "-", "8", ".8", "l", "ll", "h", "w", "j", "I64", "+08.3l"] {
            both(&format!("a%{f}"), &[], "a");
        }
        // `I`, `z` and `t` are prefixes of an integer conversion only.
        for c in ["I", "z", "t"] {
            both(&format!("%{c}"), &[], c);
        }
    }

    #[test]
    fn pointers_have_all_their_digits() {
        for v in [0u64, 0x5a, 0x9ab_cdef] {
            both("%p|%19p|%-19p", &[N(v), N(v), N(v)], &format!("{v:016X}|   {v:016X}|{v:016X}   "));
            assert_eq!(run::<u8, true>("%p|%-10p|", &[N(v), N(v)]), format!("{v:08X}|{v:08X}  |"));
        }
        both("%p", &[N(u64::MAX - 1)], "FFFFFFFFFFFFFFFE");
    }

    /// Learn's table of `c`, `C`, `s` and `S` with their prefixes: whether
    /// the argument is wide, in a narrow and in a wide function.
    const TEXTS: [(&str, bool, bool); 16] = [
        ("s", false, true),
        ("S", true, false),
        ("hs", false, false),
        ("hS", false, false),
        ("ls", true, true),
        ("lS", true, true),
        ("ws", true, true),
        ("wS", true, true),
        ("c", false, true),
        ("C", true, false),
        ("hc", false, false),
        ("hC", false, false),
        ("lc", true, true),
        ("lC", true, true),
        ("wc", true, true),
        ("wC", true, true),
    ];

    #[test]
    fn each_text_conversion_reads_its_width() {
        for (f, narrow, wide) in TEXTS {
            let string = f.ends_with(['s', 'S']);
            let f = format!("<%{f}>");
            if string {
                let arg = |wide: bool| if wide { W("p\u{e9}q") } else { S("p\u{e9}q") };
                assert_eq!(run::<u8, false>(&f, &[arg(narrow)]), "<p\u{e9}q>", "{f}");
                assert_eq!(run::<u16, false>(&f, &[arg(wide)]), "<p\u{e9}q>", "{f}");
            } else {
                // U+0416's low byte is 0x16; the code page lacks the letter.
                let want = |wide: bool, absent| if wide { absent } else { "<\u{16}>" };
                assert_eq!(run::<u8, false>(&f, &[N(0x416)]), want(narrow, "<?>"), "{f}");
                assert_eq!(run::<u16, false>(&f, &[N(0x416)]), want(wide, "<\u{416}>"), "{f}");
            }
        }
        // A surrogate pair is one character, which the code page lacks: `?`
        // for each unit of it (inferred).
        assert_eq!(run::<u8, false>("%ls", &[W("[\u{10437}]")]), "[??]");
    }

    #[test]
    fn text_fields() {
        for (f, want) in [
            ("%6s", "   key"),
            ("%-6s", "key   "),
            ("%06s", "000key"),
            ("%.0s", ""),
            ("%.2s", "ke"),
            ("%.9s", "key"),
            ("%6.1s", "     k"),
            ("%-6.1s", "k     "),
        ] {
            assert_eq!(run::<u8, false>(f, &[S("key")]), want, "{f}");
            assert_eq!(run::<u16, false>(f, &[W("key")]), want, "{f}");
        }
        for (f, want) in [("%s", "(null)"), ("%8s", "  (null)"), ("%.3s", "(nu")] {
            both(f, &[N(0)], want);
        }
        both("%c%4c%-4c|", &[N(0), N(0x6b), N(0x6b)], "\0   kk   |");
        // The precision bounds what is read: the text has no terminator.
        let mut t = T::<false> { mem: b"%.4s\0wxyz".to_vec(), args: Vec::from([0x105]), next: 0 };
        let mut out = Collect::new();
        assert_eq!(format::<u8, _, _>(0x100, &mut t, &mut out, true), Ok(4));
    }

    #[test]
    fn what_is_no_conversion_ends_a_strict_format() {
        for f in ["%f", "ab%y", "%n!", "%Lf", "%.3e|%g", "%a"] {
            let mem = f.bytes().chain([0]).collect();
            let mut t = T::<false> { mem, args: Vec::new(), next: 0 };
            assert!(matches!(format::<u8, _, _>(0x100, &mut t, &mut Collect::new(), true), Err(Stop::Wrong(_))), "{f}");
        }
        let mut t = T::<false> { mem: b"%%%hhd\0".to_vec(), args: Vec::from([300]), next: 0 };
        let mut out = Collect::new();
        assert_eq!(format::<u8, _, _>(0x100, &mut t, &mut out, true), Ok(4));
        assert_eq!(out.0, b"%300".map(u32::from));
    }

    #[test]
    fn counted_strings() {
        // "%Z|%wZ", an ANSI_STRING at 0x110 and a UNICODE_STRING at 0x120.
        let mut mem = b"%Z|%wZ|%Z\0".to_vec();
        mem.resize(0x30, 0);
        mem[0x10..0x12].copy_from_slice(&3u16.to_le_bytes());
        mem[0x18..0x20].copy_from_slice(&0x130u64.to_le_bytes());
        mem[0x20..0x22].copy_from_slice(&4u16.to_le_bytes());
        mem[0x28..0x30].copy_from_slice(&0x133u64.to_le_bytes());
        mem.extend(b"xyzh\0i\0");
        let mut t = T::<false> { mem, args: Vec::from([0x110, 0x120, 0]), next: 0 };
        let mut out = Collect::new();
        format::<u8, _, _>(0x100, &mut t, &mut out, false).unwrap();
        let s: String = out.0.iter().map(|&c| char::from_u32(c).unwrap()).collect();
        assert_eq!(s, "xyz|hi|(null)");
    }

    /// Run `mem`'s format, which is at its start, into `room` units.
    fn into<C: Unit>(room: usize, mem: &[u8], args: &[u64]) -> (Result<usize, Stop>, String)
    where
        Collect: Room<C>,
    {
        let mut t = T::<false> { mem: mem.to_vec(), args: args.to_vec(), next: 0 };
        let mut out = Collect(Vec::new(), room);
        let how = format::<C, _, _>(0x100, &mut t, &mut out, false);
        (how, out.0.iter().map(|&c| char::from_u32(c).unwrap()).collect())
    }

    /// Reading at address 0 panics in `T`, and so does taking an argument that
    /// is not there.
    #[test]
    fn nothing_is_read_once_the_output_is_full() {
        for f in ["12345%s", "1234%y%s", "1234%%%s", "12345%d", "%%%%%%%%%%%s"] {
            for room in 0..5 {
                let want = &f.replace("%%", "%")[..room];
                let mem: Vec<u8> = f.bytes().chain([0]).collect();
                assert_eq!(into::<u8>(room, &mem, &[]), (Err(Stop::Full), want.to_string()), "{f} {room}");
                assert_eq!(into::<u16>(room, &wide_bytes(f), &[]).0, Err(Stop::Full), "{f} {room} wide");
            }
        }
        // A number, a text and their padding that do not fit, before a bad text.
        for (f, arg, want) in
            [("%d%s", 12345, "1234"), ("%5d%s", 1, "    "), ("%-5d%s", 1, "1   "), ("%.5d%s", 1, "0000")]
        {
            let mem: Vec<u8> = f.bytes().chain([0]).collect();
            assert_eq!(into::<u8>(4, &mem, &[arg]), (Err(Stop::Full), want.into()), "{f}");
        }
        // A counted string is read no further either, and one unit of the format is.
        let mut mem = b"%Z\0".to_vec();
        mem.resize(0x20, 0);
        mem[0x10..0x12].copy_from_slice(&9u16.to_le_bytes());
        mem[0x18..0x20].copy_from_slice(&0x120u64.to_le_bytes());
        mem.extend(b"abcde");
        assert_eq!(into::<u8>(4, &mem, &[0x110]), (Err(Stop::Full), "abcd".into()));
        assert_eq!(into::<u8>(4, b"123456", &[]), (Err(Stop::Full), "1234".into()));
        // Exactly full is not too full.
        assert_eq!(into::<u8>(4, b"%d\0", &[1234]), (Ok(4), "1234".into()));
    }

    #[test]
    fn a_byte_is_written_before_the_next_is_read() {
        let mut mem = wide_bytes("%Z");
        mem.resize(0x20, 0);
        mem[0x10..0x12].copy_from_slice(&9u16.to_le_bytes());
        mem[0x18..0x20].copy_from_slice(&0x120u64.to_le_bytes());
        mem.extend(b"abcde");
        let mut t = T::<false> { mem, args: [0x110].to_vec(), next: 0 };
        let mut out = Collect::new();
        // The sixth byte is not there, for which `T` panics.
        let read = std::panic::AssertUnwindSafe(|| format::<u16, _, _>(0x100, &mut t, &mut out, false));
        assert!(std::panic::catch_unwind(read).is_err());
        assert_eq!(out.0, "abcde".chars().map(u32::from).collect::<Vec<_>>());
    }

    #[test]
    fn strings_of_a_wrong_length() {
        // The format, a STRING at 0x120 and its text.
        let mem = |f: &str, wide: bool, length: u16, text: &[u8]| {
            let mut mem = if wide { wide_bytes(f) } else { f.bytes().chain([0]).collect() };
            mem.resize(0x30, 0);
            mem[0x20..0x22].copy_from_slice(&length.to_le_bytes());
            if !text.is_empty() {
                mem[0x28..0x30].copy_from_slice(&0x130u64.to_le_bytes());
            }
            mem.extend(text);
            mem
        };
        let wide = wide_bytes("abcde");
        for (f, length, narrow, wider) in [
            // `w` alone makes it wide, and an odd length ends the output before the padding.
            ("1%wZ2", 10, (Ok(7), "1abcde2"), (Ok(7), "1abcde2")),
            ("1%8wZ2", 5, (Err(Stop::Wrong(1)), "1"), (Err(Stop::Wrong(1)), "1")),
            ("1%lwZ2", 10, (Ok(7), "1abcde2"), (Ok(7), "1abcde2")),
            // Taken for ANSI, whose NUL ends a wide output.
            ("1%lZ|", 10, (Ok(12), "1a\0b\0c\0d\0e\0|"), (Err(Stop::Wrong(2)), "1a")),
            ("%llZ", 5, (Ok(5), "a\0b\0c"), (Err(Stop::Wrong(1)), "a")),
            ("%11Z", 10, (Ok(11), " a\0b\0c\0d\0e\0"), (Err(Stop::Wrong(2)), " a")),
        ] {
            let got = into::<u8>(40, &mem(f, false, length, &wide), &[0x120]);
            assert_eq!((got.0, got.1.as_str()), narrow, "{f}");
            let got = into::<u16>(40, &mem(f, true, length, &wide), &[0x120]);
            assert_eq!((got.0, got.1.as_str()), wider, "{f} wide");
        }
        assert_eq!(into::<u8>(40, &mem("%wZ", false, 5, b""), &[0x120]), (Ok(6), "(null)".into()));
        assert_eq!(into::<u8>(40, &mem("%.3Z|", false, 5, b""), &[0x120]), (Ok(7), "(null)|".into()));
        assert_eq!(into::<u8>(40, &mem("%IZ|", false, 5, b""), &[0x120]), (Ok(3), "IZ|".into()));
    }

    #[test]
    fn long_output_is_whole() {
        for width in [63usize, 64, 65, 200] {
            both(&format!("%{width}d"), &[N(1)], &format!("{:>width$}", 1));
        }
    }

    #[test]
    fn ends_of_bounded_output() {
        for needed in 0..6usize {
            for count in 0..8 {
                let how = if needed > count { Err(Stop::Full) } else { Ok(needed) };
                let want = End {
                    terminate: (needed < count).then_some(needed),
                    result: if needed > count { -1 } else { needed as i32 },
                };
                assert_eq!(end(count, how), want, "{count} {needed}");
            }
            for size in 1..8 {
                for count in (0..9).chain([usize::MAX]) {
                    let room = secure_room(size, count);
                    let end = secure_end(size, count, if needed > room { Err(Stop::Full) } else { Ok(needed) });
                    let want = if count == 0 {
                        End { terminate: Some(0), result: -1 }
                    } else if needed < size && needed <= count {
                        End { terminate: Some(needed), result: needed as i32 }
                    } else if count == usize::MAX || count < size {
                        // The NUL that every call writes last in the room.
                        End { terminate: None, result: -1 }
                    } else {
                        End { terminate: Some(0), result: -1 }
                    };
                    assert_eq!(end, want, "{size} {count} {needed}");
                    let wrong = secure_end(size, count, Err(Stop::Wrong(0)));
                    assert_eq!(wrong, End { terminate: Some(0), result: -1 });
                }
            }
        }
        assert_eq!(end(4, Err(Stop::Wrong(2))), End { terminate: Some(2), result: -1 });
        assert_eq!(length(usize::MAX), -1);
    }
}
