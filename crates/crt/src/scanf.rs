//! The scanf engine behind msvcrt's `sscanf` (D106).
//!
//! [`scan`] reads the format and the input through a [`Scan`] (guest
//! memory in the DLLs, vectors in the tests) and stores each converted
//! value through it. Numbers are parsed by [`crate::strto`]. Format
//! specifications are Windows': `*` to suppress the assignment, a width,
//! the sizes `h`, `hh`, `l`, `ll`, `L`, `w`, `I`, `I32`, `I64`, `j`, `z`
//! and `t` (`l` is 32 bits for integers, as `long` is on Windows, and
//! selects `double` for floats; `L` is `double` too), and the conversions
//! `d i u o x X p n c s [ e E f F g G a A %`. A `%c`, `%s` or `%[` with `l`
//! or `w` stores 16-bit characters.
//!
//! The result is the number of assignments, or `EOF` (-1) when the input
//! ends before the first conversion completes, as C says.

use crate::strto;

pub const EOF: i32 = -1;

/// What the engine needs from its caller.
pub trait Scan {
    /// The format byte at index `i`; 0 ends the format.
    fn fmt(&self, i: usize) -> u8;
    /// The input byte at index `i`, or `None` at the end of the input.
    fn input(&self, i: usize) -> Option<u8>;
    /// The next 8-byte slot of the `va_list`: a pointer to store through.
    fn arg(&mut self) -> u64;
    /// Store the low `size` bytes of `value` at `addr`.
    fn store(&mut self, addr: u64, value: u64, size: usize);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Size {
    Default,
    Char,
    Short,
    Long,
    LongLong,
    /// `I`, `j`, `z`, `t`: pointer-sized.
    Ptr,
    /// `L`.
    LongDouble,
    /// `w`.
    Wide,
}

fn space(b: u8) -> bool {
    strto::is_space(u32::from(b))
}

/// Why a directive stopped the scan.
enum Stop {
    /// The input ended.
    Input,
    /// The input did not match, or the format is bad.
    Matching,
}

struct State<'a, S: Scan> {
    s: &'a mut S,
    /// Next format byte.
    f: usize,
    /// Next input byte.
    i: usize,
    assigned: i32,
    /// A conversion has completed (assigned or suppressed).
    converted: bool,
}

impl<S: Scan> State<'_, S> {
    fn skip_space(&mut self) {
        while self.s.input(self.i).is_some_and(space) {
            self.i += 1;
        }
    }

    /// The input byte `k` places on, within `width`, as `strto` reads it.
    fn at(&self, width: usize, k: usize) -> u32 {
        if k >= width { 0 } else { self.s.input(self.i + k).map_or(0, u32::from) }
    }

    fn directive(&mut self) -> Result<(), Stop> {
        let c = self.s.fmt(self.f);
        if space(c) {
            while space(self.s.fmt(self.f)) {
                self.f += 1;
            }
            self.skip_space();
            return Ok(());
        }
        if c != b'%' {
            self.f += 1;
            return match self.s.input(self.i) {
                None => Err(Stop::Input),
                Some(b) if b == c => {
                    self.i += 1;
                    Ok(())
                }
                Some(_) => Err(Stop::Matching),
            };
        }
        self.f += 1;
        let suppress = self.s.fmt(self.f) == b'*';
        if suppress {
            self.f += 1;
        }
        let mut width = 0usize;
        let mut has_width = false;
        while self.s.fmt(self.f).is_ascii_digit() {
            width = width.saturating_mul(10).saturating_add(usize::from(self.s.fmt(self.f) - b'0'));
            has_width = true;
            self.f += 1;
        }
        if has_width && width == 0 {
            return Err(Stop::Matching);
        }
        let size = self.size();
        let conv = self.s.fmt(self.f);
        if conv == 0 {
            return Err(Stop::Matching);
        }
        self.f += 1;
        let width = if has_width { width } else { usize::MAX };
        match conv {
            b'%' => {
                self.skip_space();
                match self.s.input(self.i) {
                    None => Err(Stop::Input),
                    Some(b'%') => {
                        self.i += 1;
                        Ok(())
                    }
                    Some(_) => Err(Stop::Matching),
                }
            }
            b'n' => {
                if !suppress {
                    let addr = self.s.arg();
                    self.s.store(addr, self.i as u64, int_size(size));
                }
                Ok(())
            }
            b'c' | b's' | b'[' => self.text(
                conv,
                suppress,
                if has_width {
                    width
                } else if conv == b'c' {
                    1
                } else {
                    width
                },
                size,
            ),
            b'd' | b'i' | b'u' | b'o' | b'x' | b'X' | b'p' => self.integer(conv, suppress, width, size),
            b'e' | b'E' | b'f' | b'F' | b'g' | b'G' | b'a' | b'A' => self.floating(suppress, width, size),
            _ => Err(Stop::Matching),
        }
    }

    fn size(&mut self) -> Size {
        let c = self.s.fmt(self.f);
        let (size, n) = match c {
            b'h' if self.s.fmt(self.f + 1) == b'h' => (Size::Char, 2),
            b'h' => (Size::Short, 1),
            b'l' if self.s.fmt(self.f + 1) == b'l' => (Size::LongLong, 2),
            b'l' => (Size::Long, 1),
            b'L' => (Size::LongDouble, 1),
            b'w' => (Size::Wide, 1),
            b'j' | b'z' | b't' => (Size::Ptr, 1),
            // The format is read no further than its NUL.
            b'I' => match self.s.fmt(self.f + 1) {
                b'6' if self.s.fmt(self.f + 2) == b'4' => (Size::LongLong, 3),
                b'3' if self.s.fmt(self.f + 2) == b'2' => (Size::Long, 3),
                _ => (Size::Ptr, 1),
            },
            _ => (Size::Default, 0),
        };
        self.f += n;
        size
    }

    fn done(&mut self, suppress: bool) {
        self.converted = true;
        if !suppress {
            self.assigned += 1;
        }
    }

    fn integer(&mut self, conv: u8, suppress: bool, width: usize, size: Size) -> Result<(), Stop> {
        self.skip_space();
        if self.s.input(self.i).is_none() {
            return Err(Stop::Input);
        }
        let (base, signed) = match conv {
            b'd' => (10, true),
            b'i' => (0, true),
            b'u' => (10, false),
            b'o' => (8, false),
            _ => (16, false),
        };
        // 64-bit parsing: a narrower target keeps the low bits, as the
        // conversion's arithmetic does on Windows.
        let r = strto::int(|k| self.at(width, k), base, signed, 64);
        if r.end == 0 {
            return Err(Stop::Matching);
        }
        self.i += r.end;
        if !suppress {
            let addr = self.s.arg();
            let n = if conv == b'p' { 8 } else { int_size(size) };
            self.s.store(addr, r.value, n);
        }
        self.done(suppress);
        Ok(())
    }

    fn floating(&mut self, suppress: bool, width: usize, size: Size) -> Result<(), Stop> {
        self.skip_space();
        if self.s.input(self.i).is_none() {
            return Err(Stop::Input);
        }
        let r = strto::float(|k| self.at(width, k));
        if r.end == 0 {
            return Err(Stop::Matching);
        }
        self.i += r.end;
        if !suppress {
            let addr = self.s.arg();
            match size {
                Size::Long | Size::LongLong | Size::LongDouble => self.s.store(addr, r.value.to_bits(), 8),
                _ => self.s.store(addr, u64::from((r.value as f32).to_bits()), 4),
            }
        }
        self.done(suppress);
        Ok(())
    }

    /// `%c`, `%s` and `%[`: copy matching bytes, up to `width`.
    fn text(&mut self, conv: u8, suppress: bool, width: usize, size: Size) -> Result<(), Stop> {
        let set = if conv == b'[' { Some(self.scanset()?) } else { None };
        if conv == b's' {
            self.skip_space();
        }
        if self.s.input(self.i).is_none() {
            return Err(Stop::Input);
        }
        let wide = matches!(size, Size::Long | Size::Wide);
        let unit = if wide { 2 } else { 1 };
        let dst = if suppress { 0 } else { self.s.arg() };
        let mut n = 0usize;
        while n < width {
            let Some(b) = self.s.input(self.i) else { break };
            let take = match conv {
                b'c' => true,
                b's' => !space(b),
                _ => set.as_ref().is_some_and(|s| s.contains(b)),
            };
            if !take {
                break;
            }
            if !suppress {
                self.s.store(dst + (unit * n) as u64, u64::from(b), unit);
            }
            self.i += 1;
            n += 1;
        }
        if n == 0 {
            return Err(Stop::Matching);
        }
        if !suppress && conv != b'c' {
            self.s.store(dst + (unit * n) as u64, 0, unit);
        }
        self.done(suppress);
        Ok(())
    }

    /// The set of a `%[` after its `[`: `^` negates, a leading `]` is a
    /// member, and `a-z` is a range, as Microsoft documents.
    fn scanset(&mut self) -> Result<Set, Stop> {
        let mut set = Set { bits: [0; 4] };
        let negate = self.s.fmt(self.f) == b'^';
        if negate {
            self.f += 1;
        }
        let mut first = true;
        loop {
            let c = self.s.fmt(self.f);
            if c == 0 {
                return Err(Stop::Matching);
            }
            if c == b']' && !first {
                self.f += 1;
                break;
            }
            first = false;
            let next = self.s.fmt(self.f + 1);
            let after = if next == 0 { 0 } else { self.s.fmt(self.f + 2) };
            if next == b'-' && after != b']' && after != 0 {
                let (lo, hi) = if c <= after { (c, after) } else { (after, c) };
                (lo..=hi).for_each(|b| set.add(b));
                self.f += 3;
            } else {
                set.add(c);
                self.f += 1;
            }
        }
        if negate {
            set.bits.iter_mut().for_each(|w| *w = !*w);
        }
        Ok(set)
    }
}

struct Set {
    bits: [u64; 4],
}

impl Set {
    fn add(&mut self, b: u8) {
        self.bits[usize::from(b >> 6)] |= 1 << (b & 63);
    }
    fn contains(&self, b: u8) -> bool {
        self.bits[usize::from(b >> 6)] & (1 << (b & 63)) != 0
    }
}

fn int_size(size: Size) -> usize {
    match size {
        Size::Char => 1,
        Size::Short => 2,
        Size::LongLong | Size::Ptr => 8,
        _ => 4,
    }
}

/// Scan the input. Returns the number of assignments, or [`EOF`].
pub fn scan<S: Scan>(s: &mut S) -> i32 {
    let mut st = State { s, f: 0, i: 0, assigned: 0, converted: false };
    while st.s.fmt(st.f) != 0 {
        match st.directive() {
            Ok(()) => {}
            Err(Stop::Input) if !st.converted => return EOF,
            Err(_) => break,
        }
    }
    st.assigned
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    /// The input and format as byte strings; results stored into `mem`
    /// at the addresses `0x1000 + 16 * k` of argument `k`.
    struct T {
        fmt: Vec<u8>,
        input: Vec<u8>,
        mem: Vec<u8>,
        next: u64,
    }

    impl Scan for T {
        fn fmt(&self, i: usize) -> u8 {
            self.fmt.get(i).copied().unwrap_or(0)
        }
        fn input(&self, i: usize) -> Option<u8> {
            self.input.get(i).copied()
        }
        fn arg(&mut self) -> u64 {
            self.next += 1;
            0x1000 + 16 * (self.next - 1)
        }
        fn store(&mut self, addr: u64, value: u64, size: usize) {
            let off = (addr - 0x1000) as usize;
            self.mem[off..off + size].copy_from_slice(&value.to_le_bytes()[..size]);
        }
    }

    fn run(input: &str, fmt: &str) -> (i32, T) {
        let mut t =
            T { fmt: fmt.as_bytes().to_vec(), input: input.as_bytes().to_vec(), mem: [0xee; 256].to_vec(), next: 0 };
        let r = scan(&mut t);
        (r, t)
    }

    impl T {
        fn int(&self, k: usize, size: usize) -> i64 {
            let mut b = [0u8; 8];
            b[..size].copy_from_slice(&self.mem[16 * k..16 * k + size]);
            let v = u64::from_le_bytes(b);
            let shift = 64 - 8 * size as u32;
            ((v << shift) as i64) >> shift
        }
        fn str(&self, k: usize) -> &[u8] {
            let s = &self.mem[16 * k..];
            &s[..s.iter().position(|&b| b == 0).unwrap()]
        }
        fn f64(&self, k: usize) -> f64 {
            f64::from_bits(self.int(k, 8) as u64)
        }
        fn f32(&self, k: usize) -> f32 {
            f32::from_bits(self.int(k, 4) as u32)
        }
    }

    #[test]
    fn integers_strings_and_floats() {
        let (r, t) = run("  42 -7 hello 3.25 1.5e2 ff Z rest", "%d %i %15s %lf %f %x %c%n");
        assert_eq!(r, 7);
        assert_eq!((t.int(0, 4), t.int(1, 4)), (42, -7));
        assert_eq!(t.str(2), b"hello");
        assert_eq!((t.f64(3), t.f32(4)), (3.25, 150.0));
        assert_eq!(t.int(5, 4), 0xff);
        assert_eq!(t.int(6, 1), i64::from(b'Z'));
        assert_eq!(t.int(7, 4), 29);
    }

    #[test]
    fn bases_sets_widths_and_suppression() {
        let (r, t) = run("0x1A 012 [ab]c 99", "%i %i %[^]]]%*c %3d");
        assert_eq!(r, 4);
        assert_eq!((t.int(0, 4), t.int(1, 4)), (26, 10));
        assert_eq!(t.str(2), b"[ab");
        assert_eq!(t.int(3, 4), 99);
        let (r, t) = run("123456", "%2d%3d%d");
        assert_eq!((r, t.int(0, 4), t.int(1, 4), t.int(2, 4)), (3, 12, 345, 6));
        let (r, t) = run("abc-def", "%[a-c]%*[-]%[d-z]");
        assert_eq!((r, t.str(0), t.str(1)), (2, &b"abc"[..], &b"def"[..]));
        let (r, t) = run("-1 9 8000000000", "%hhd %hd %lld");
        assert_eq!((r, t.int(0, 1), t.int(1, 2), t.int(2, 8)), (3, -1, 9, 8_000_000_000));
        let (r, t) = run("1234 x", "%I64d %p");
        assert_eq!((r, t.int(0, 8)), (1, 1234));
    }

    #[test]
    fn literals_failures_and_eof() {
        assert_eq!(run("", "%d").0, EOF);
        assert_eq!(run("   ", "%d").0, EOF);
        assert_eq!(run("abc", "%d").0, 0);
        assert_eq!(run("5,6", "%d,%d").0, 2);
        assert_eq!(run("5;6", "%d,%d").0, 1);
        assert_eq!(run("5", "%d,%d").0, 1);
        assert_eq!(run("x", "x%d").0, EOF);
        assert_eq!(run("100%", "%d%%").0, 1);
        let (r, t) = run("ab", "%c%c%c");
        assert_eq!((r, t.int(0, 1), t.int(1, 1)), (2, i64::from(b'a'), i64::from(b'b')));
        let (r, t) = run("abcdef", "%3c");
        assert_eq!((r, &t.mem[..4]), (1, &b"abc\xee"[..]));
    }

    #[test]
    fn wide_targets() {
        let (r, t) = run("hi", "%ls");
        assert_eq!((r, &t.mem[..6]), (1, &b"h\0i\0\0\0"[..]));
    }
}
