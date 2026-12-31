//! The scanf engine behind msvcrt's `sscanf` and UCRT's
//! `__stdio_common_v*scanf` (D106, D183).
//!
//! [`scan`] reads the format and the input through a [`Scan`] (guest
//! memory or a stream in the DLLs, vectors in the tests) and stores each
//! converted value through it. Format and input are read as units: bytes
//! for the narrow functions, UTF-16 units for the wide ones ([`Config::wide`]).
//! Numbers are parsed by [`crate::strto`]. Format specifications are
//! Windows': `*` to suppress the assignment, a width, the sizes `h`, `hh`,
//! `l`, `ll`, `L`, `w`, `I`, `I32`, `I64`, `j`, `z` and `t` (`l` is 32
//! bits for integers, as `long` is on Windows, and selects `double` for
//! floats; `L` is `double` too), and the conversions `d i u o x X p n c C
//! s S [ e E f F g G a A %`.
//!
//! Character widths follow Learn's "scanf Type Field Characters": `c`,
//! `s` and `[` take the function's width, `C` and `S` the other one, `h`
//! is narrow and `l`/`w` wide. In the wide functions the natural width is
//! wide only under `LEGACY_WIDE_SPECIFIERS`, as for printf (D106). A
//! narrow input character stored wide, or a wide one stored narrow, goes
//! through [`Scan::mb_to_wide`] / [`Scan::wide_to_mb`].
//!
//! The secure functions ([`Config::secure`]) take an `unsigned` size slot
//! after each assigned `c`, `C`, `s`, `S` and `[` destination, in
//! elements. A field that does not fit (with its terminator, except for
//! `c`) writes nothing and ends the scan (Learn's `scanf_s`).
//!
//! The result is the number of assignments, or `EOF` (-1) when the input
//! ends before the first conversion completes, as C and Learn say; to ucrtbase
//! one without an assignment is none (native run C28).

use crate::strto;

pub const EOF: i32 = -1;

/// `_CRT_INTERNAL_SCANF_SECURECRT`.
pub const SECURECRT: u64 = 0x1;
/// `_CRT_INTERNAL_SCANF_LEGACY_WIDE_SPECIFIERS`.
pub const LEGACY_WIDE_SPECIFIERS: u64 = 0x2;
/// `_CRT_INTERNAL_SCANF_LEGACY_MSVCRT_COMPATIBILITY` (accepted, no effect).
pub const LEGACY_MSVCRT_COMPATIBILITY: u64 = 0x4;

/// What the engine needs from its caller.
pub trait Scan {
    /// The caller is 32-bit code, whose pointers and `size_t` have 4 bytes
    /// (D1150).
    const X86: bool = false;
    /// The floating-point conversions exist. ntdll's scanf has none (D1271):
    /// their letters mean nothing there.
    const FLOATS: bool = true;
    /// The floating-point conversions take decimal numbers only, as the C
    /// runtimes before Visual Studio 2015 do (D1322); `%F`, `%a` and `%A` are
    /// none, and a sign or a point that ends the input is the end of the input
    /// (native run r1, 51923981536: `"."` by `%lf` is -1).
    const OLD_FLOATS: bool = false;
    /// msvcrt.dll's own rules (D1328): `%hhd` stores a whole `int`, and a
    /// `%p` field has hexadecimal digits but no `0x`. A `0x` without a digit
    /// after it is no number. All from native run r1 (51923981536).
    const MSVCRT: bool = false;
    /// ntdll's scanf (run r1, D1400): `%hhd` stores an `int`, a `0x` alone is
    /// no number, and of secure text that does not fit nothing is written but an
    /// empty string. The C runtimes write the text as they read it: what does not fit
    /// leaves an empty string over the first characters, and the one that found no
    /// room is gone from the input. With a size of 0 ucrtbase reads and writes nothing,
    /// msvcrt does as with 1 (native runs C13 and C14).
    const NTDLL: bool = false;
    /// The format unit at index `i`; 0 ends the format.
    fn fmt(&self, i: usize) -> u32;
    /// The input unit at index `i`, or `None` at the end of the input.
    fn input(&self, i: usize) -> Option<u32>;
    /// The next slot of the `va_list`, a pointer to store through or a size.
    fn arg(&mut self) -> u64;
    /// Store the low `size` bytes of `value` at `addr`.
    fn store(&mut self, addr: u64, value: u64, size: usize);
    /// Units before `i` are consumed for good (a stream may drop them).
    fn commit(&mut self, _i: usize) {}
    /// The multibyte character at the start of `bytes` as one UTF-16
    /// unit, and how many bytes it took; `None` if invalid. The default
    /// widens one byte, as msvcrt's subset does.
    fn mb_to_wide(&self, bytes: &[u8]) -> Option<(u16, usize)> {
        bytes.first().map(|&b| (u16::from(b), 1))
    }
    /// The code page has none for a character of a narrow field: the byte that stays at
    /// its place, where the next character goes, as in the C runtimes, which set `EILSEQ`
    /// and go on (native run C16). `None` ends the field before it.
    fn substitute(&self) -> Option<u8> {
        None
    }
    /// A secure buffer was too small, which the C runtimes report.
    fn no_room(&mut self) {}
    /// An integer was too large for 64 bits, which ucrtbase reports, one without a place
    /// too (native run C26).
    fn out_of_range(&mut self) {}
    /// UTF-16 unit `c` in the code page, or `None`.
    fn wide_to_mb(&self, c: u16) -> Option<([u8; 4], usize)> {
        Some(([c as u8, 0, 0, 0], 1))
    }
}

/// How the format is read.
#[derive(Clone, Copy, Debug, Default)]
pub struct Config {
    /// Format and input are UTF-16 units (the `w` functions).
    pub wide: bool,
    /// The `_s` functions: buffer sizes follow string destinations.
    pub secure: bool,
    /// `LEGACY_WIDE_SPECIFIERS`: `%s` and `%c` are wide in the wide functions.
    pub legacy_wide: bool,
}

impl Config {
    /// The configuration of a UCRT entry point.
    pub fn ucrt(options: u64, wide: bool) -> Config {
        Config { wide, secure: options & SECURECRT != 0, legacy_wide: options & LEGACY_WIDE_SPECIFIERS != 0 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Size {
    Default,
    Char,
    Short,
    Long,
    LongLong,
    /// `I`, `z`, `t`: pointer-sized.
    Ptr,
    /// `I32`.
    Int32,
    /// `I64`, `j`.
    Int64,
    /// `L`.
    LongDouble,
    /// `w`.
    Wide,
    /// ucrtbase's `T`: as wide as the function.
    Same,
}

/// ucrtbase's rules, which are neither those of msvcrt nor of ntdll.
const fn ucrt<S: Scan>() -> bool {
    !S::MSVCRT && !S::NTDLL
}

fn space(c: u32) -> bool {
    strto::is_space(c)
}

/// Why a directive stopped the scan.
enum Stop {
    /// The input ended.
    Input,
    /// The input did not match, the format is bad, or a secure buffer
    /// was too small.
    Matching,
}

/// The set of a `%[`: format indexes of its members, read again for each
/// test so wide sets need no table.
struct Set {
    start: usize,
    end: usize,
    negate: bool,
}

struct State<'a, S: Scan> {
    s: &'a mut S,
    cfg: Config,
    /// Next format unit.
    f: usize,
    /// Next input unit.
    i: usize,
    assigned: i32,
    /// A conversion has completed (assigned or suppressed).
    converted: bool,
    /// The places in the format and in the input behind the last conversion, unless its
    /// field was full.
    behind: Option<(usize, usize)>,
}

impl<S: Scan> State<'_, S> {
    fn skip_space(&mut self) {
        while self.s.input(self.i).is_some_and(space) {
            self.i += 1;
            self.s.commit(self.i);
        }
    }

    /// The input unit `k` places on, within `width`, as `strto` reads it.
    fn at(&self, width: usize, k: usize) -> u32 {
        if k >= width { 0 } else { self.s.input(self.i + k).unwrap_or(0) }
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
        if c != u32::from(b'%') {
            self.f += 1;
            return self.literal(c);
        }
        self.f += 1;
        let suppress = self.s.fmt(self.f) == u32::from(b'*');
        if suppress {
            self.f += 1;
        }
        let mut width = 0usize;
        let mut has_width = false;
        while let Some(d) = char::from_u32(self.s.fmt(self.f)).and_then(|c| c.to_digit(10)) {
            width = width.saturating_mul(10).saturating_add(d as usize);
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
        let Ok(conv) = u8::try_from(conv) else {
            // Learn: a character with no meaning after `%` is matched as
            // an ordinary character.
            return self.literal(conv);
        };
        match conv {
            // No space is skipped before it (native run E5).
            b'%' => self.literal(u32::from(b'%')),
            b'n' => {
                if S::MSVCRT && self.is_over() {
                    return Err(Stop::Matching);
                }
                if !suppress {
                    let addr = self.s.arg();
                    let size = int_size::<S>(size);
                    // msvcrt has no count for a 64-bit variable, and clears it (native run C24).
                    let count = if S::MSVCRT && size == 8 { 0 } else { self.i as u64 };
                    self.s.store(addr, count, size);
                }
                Ok(())
            }
            b'c' | b'C' | b's' | b'S' | b'[' => {
                let wide = self.is_wide(conv, self.text_size(conv, size)?);
                let width = if has_width {
                    width
                } else if conv == b'c' || conv == b'C' {
                    1
                } else {
                    width
                };
                self.text(conv.to_ascii_lowercase(), suppress, width, wide)
            }
            _ if size == Size::Same => Err(Stop::Matching),
            b'd' | b'i' | b'u' | b'o' | b'x' | b'X' if size == Size::LongDouble && ucrt::<S>() => Err(Stop::Matching),
            b'd' | b'i' | b'u' | b'o' | b'x' | b'X' | b'p' => self.integer(conv, suppress, width, size),
            // An `I` that is no size is `%i` (native run C19).
            b'I' if ucrt::<S>() => self.integer(b'i', suppress, width, Size::Default),
            b'I' if S::MSVCRT => self.integer(b'i', suppress, width, Size::Ptr),
            b'F' | b'a' | b'A' if S::OLD_FLOATS => self.literal(u32::from(conv)),
            b'e' | b'E' | b'f' | b'F' | b'g' | b'G' | b'a' | b'A' if S::FLOATS => self.floating(suppress, width, size),
            // Same rule; the sizes and width before it are dropped.
            _ => self.literal(u32::from(conv)),
        }
    }

    /// Whether msvcrt has ended its scan before the `%n` that was just read: it does where a
    /// conversion used up the input, unless the very next units are `%n` (native runs C24, C33
    /// and C34) or the field was full (C34 and C35), which a floating one never is.
    fn is_over(&self) -> bool {
        self.behind.is_some_and(|(f, i)| f + 2 != self.f && i == self.i) && self.s.input(self.i).is_none()
    }

    /// An ordinary format character: the next input unit must equal it.
    fn literal(&mut self, c: u32) -> Result<(), Stop> {
        match self.s.input(self.i) {
            None => Err(Stop::Input),
            Some(b) if b == c => {
                self.i += 1;
                self.s.commit(self.i);
                Ok(())
            }
            Some(_) => Err(Stop::Matching),
        }
    }

    /// The size before `conv`, which stores text: the C runtimes end the scan at one that
    /// does not go with it, and for msvcrt some mean nothing (native run C18).
    fn text_size(&self, conv: u8, size: Size) -> Result<Size, Stop> {
        match size {
            Size::Int32 | Size::Int64 | Size::LongLong if S::MSVCRT => Ok(Size::Default),
            Size::Char | Size::Ptr | Size::Int32 | Size::Int64 if ucrt::<S>() => Err(Stop::Matching),
            Size::Short | Size::LongLong | Size::LongDouble if ucrt::<S>() && conv == b'[' => Err(Stop::Matching),
            _ => Ok(size),
        }
    }

    /// Whether a `c`/`C`/`s`/`S`/`[` destination holds wide characters. In the wide
    /// functions `%C` and `%S` never do, whatever the options are (native run C18).
    fn is_wide(&self, conv: u8, size: Size) -> bool {
        match size {
            Size::Short | Size::Char => false,
            Size::Long | Size::Wide | Size::LongLong | Size::Int32 | Size::Int64 => true,
            Size::LongDouble if ucrt::<S>() => true,
            Size::Same => self.cfg.wide,
            _ => {
                let upper = conv == b'C' || conv == b'S';
                if self.cfg.wide { !upper && self.cfg.legacy_wide } else { upper }
            }
        }
    }

    fn size(&mut self) -> Size {
        if S::MSVCRT {
            return self.old_size();
        }
        let c = |k: usize| self.s.fmt(self.f + k);
        let (size, n) = match u8::try_from(c(0)).unwrap_or(0) {
            b'h' if c(1) == u32::from(b'h') => (Size::Char, 2),
            b'h' => (Size::Short, 1),
            b'l' if c(1) == u32::from(b'l') => (Size::LongLong, 2),
            b'l' => (Size::Long, 1),
            b'L' => (Size::LongDouble, 1),
            b'w' => (Size::Wide, 1),
            b'j' => (Size::Int64, 1),
            b'z' | b't' => (Size::Ptr, 1),
            b'T' if ucrt::<S>() => (Size::Same, 1),
            // The format is read no further than its NUL.
            b'I' if ucrt::<S>() && !self.sizes(1) => (Size::Default, 0),
            b'I' => {
                if c(1) == u32::from(b'6') && c(2) == u32::from(b'4') {
                    (Size::Int64, 3)
                } else if c(1) == u32::from(b'3') && c(2) == u32::from(b'2') {
                    (Size::Int32, 3)
                } else {
                    (Size::Ptr, 1)
                }
            }
            _ => (Size::Default, 0),
        };
        self.f += n;
        size
    }

    /// Whether the format goes on after the `I` before index `k` as a size does: `64`, `32`
    /// or an integer conversion.
    fn sizes(&self, k: usize) -> bool {
        let c = |k: usize| u8::try_from(self.s.fmt(self.f + k)).unwrap_or(0);
        match c(k) {
            b'6' => c(k + 1) == b'4',
            b'3' => c(k + 1) == b'2',
            c => matches!(c, b'd' | b'i' | b'o' | b'u' | b'x' | b'X'),
        }
    }

    /// msvcrt's size prefixes, any number of them: an `h` and an `l` make up for each other,
    /// and `F` and `N` mean nothing (native run C19).
    fn old_size(&mut self) -> Size {
        let (mut long, mut size) = (0, Size::Default);
        loop {
            let c = |k: usize| u8::try_from(self.s.fmt(self.f + k)).unwrap_or(0);
            let n = match c(0) {
                b'h' => {
                    long -= 1;
                    1
                }
                b'l' if c(1) == b'l' => {
                    size = Size::LongLong;
                    2
                }
                b'l' => {
                    long += 1;
                    1
                }
                b'L' => {
                    size = Size::LongDouble;
                    1
                }
                b'w' => {
                    size = Size::Wide;
                    1
                }
                b'F' | b'N' => 1,
                b'j' => {
                    size = Size::Int64;
                    1
                }
                b'I' if c(1) == b'6' && self.sizes(1) => {
                    size = Size::Int64;
                    3
                }
                b'I' if c(1) == b'3' && self.sizes(1) => 3,
                b'I' | b'z' | b't' if !matches!(c(1), b'6' | b'3') && self.sizes(1) => {
                    size = Size::Ptr;
                    1
                }
                _ if size != Size::Default => return size,
                _ => {
                    return match long {
                        0 => Size::Default,
                        1.. => Size::Long,
                        -1 => Size::Short,
                        _ => Size::Char,
                    };
                }
            };
            self.f += n;
        }
    }

    /// A conversion is complete; `full` if its field has the width it was given.
    fn done(&mut self, suppress: bool, full: bool) {
        self.converted = true;
        self.behind = (!full).then_some((self.f, self.i));
        if !suppress {
            self.assigned += 1;
        }
        self.s.commit(self.i);
    }

    /// The input unit `k` places on, lower case.
    fn lower(&self, width: usize, k: usize) -> u32 {
        self.at(width, k) | 0x20
    }

    /// Why there is no number in a field of a runtime before Visual Studio
    /// 2015 whose first `k` units could have begun one: the input ended there,
    /// or it did not match.
    fn no_number(&self, width: usize, k: usize) -> Stop {
        if k < width && self.s.input(self.i + k).is_none() { Stop::Input } else { Stop::Matching }
    }

    /// 1 if the field begins with a sign.
    fn sign(&self, width: usize) -> usize {
        usize::from(matches!(u8::try_from(self.at(width, 0)), Ok(b'-' | b'+')))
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
        if S::MSVCRT {
            let k = self.sign(width);
            let digit = |k| char::from_u32(self.at(width, k)).is_some_and(|c| c.is_ascii_hexdigit());
            let prefix = matches!(conv, b'i' | b'x' | b'X')
                && self.at(width, k) == u32::from(b'0')
                && self.lower(width, k + 1) == u32::from(b'x');
            if prefix && !digit(k + 2) {
                return Err(self.no_number(width, k + 2));
            }
            if k == 1 && self.at(width, 1) == 0 {
                return Err(self.no_number(width, 1));
            }
        }
        // 64-bit parsing: a narrower target keeps the low bits, as the
        // conversion's arithmetic does on Windows.
        if S::NTDLL && crate::ntcrt::prefix_alone(|k| self.at(width, k), base) {
            // The narrow functions have reached the input's end behind it.
            let ended = self.s.input(self.i + 2).is_none() && !self.cfg.wide;
            return Err(if ended { Stop::Input } else { Stop::Matching });
        }
        let at = |k| self.at(width, k);
        let r = if S::MSVCRT {
            let digit = |k| match at(k) {
                c if conv == b'p' && c | 0x20 == u32::from(b'x') => 0,
                c => c,
            };
            let r = strto::int(digit, base, signed, 64);
            if r.overflow { strto::Int { value: strto::wrapped(digit, base), ..r } } else { r }
        } else {
            strto::int(at, base, signed, 64)
        };
        if r.end == 0 {
            // A sign alone: the input has ended behind it (native run E5). What ntdll's wide
            // functions say is not known.
            let sign = self.sign(width) == 1;
            let ended = if ucrt::<S>() {
                self.s.input(self.i + 1).is_none()
            } else {
                !self.cfg.wide && matches!(self.no_number(width, 1), Stop::Input)
            };
            return Err(if sign && ended { Stop::Input } else { Stop::Matching });
        }
        self.i += r.end;
        if ucrt::<S>() && r.overflow {
            self.s.out_of_range();
        }
        if !suppress {
            let addr = self.s.arg();
            let n = int_size::<S>(if conv == b'p' { Size::Ptr } else { size });
            self.s.store(addr, r.value, n);
        }
        self.done(suppress, r.end >= width);
        Ok(())
    }

    /// The units behind a number of `end` units that begin an exponent, or hexadecimal digits,
    /// that are not there. The scan has read them: msvcrt drops them, and to ucrtbase the whole
    /// is no number (native run C28).
    fn begun(&self, width: usize, end: usize) -> usize {
        let first = self.sign(width);
        let is = |k, c: u8| self.lower(width, k) == u32::from(c);
        let hex = !S::OLD_FLOATS && self.at(width, first) == u32::from(b'0') && is(first + 1, b'x');
        if hex && end == first + 1 {
            return 1;
        }
        if !matches!(u8::try_from(self.at(width, first)), Ok(b'0'..=b'9' | b'.'))
            || !is(end, if hex { b'p' } else { b'e' })
        {
            return 0;
        }
        1 + usize::from(matches!(u8::try_from(self.at(width, end + 1)), Ok(b'-' | b'+')))
    }

    /// ucrtbase takes no size but `l`, `L` and `w`. msvcrt stores a `double` for `%hf` and
    /// a `float` for `%llf` and `%I64f` (native runs C18 and C19).
    fn floating(&mut self, suppress: bool, width: usize, size: Size) -> Result<(), Stop> {
        let double = matches!(size, Size::Long | Size::LongDouble | Size::Short | Size::Char);
        if ucrt::<S>() && !matches!(size, Size::Default | Size::Long | Size::LongDouble | Size::Wide) {
            return Err(Stop::Matching);
        }
        self.skip_space();
        if self.s.input(self.i).is_none() {
            return Err(Stop::Input);
        }
        let syntax = if S::OLD_FLOATS { strto::Syntax::Old { d_exponent: false } } else { strto::Syntax::Ucrt };
        if S::OLD_FLOATS {
            let sign = self.sign(width);
            let k = sign + usize::from(self.at(width, sign) == u32::from(b'.'));
            if k > 0 && self.at(width, k) == 0 {
                return Err(self.no_number(width, k));
            }
        }
        let at = |k| self.at(width, k);
        let (bits, bytes, end) = if double {
            let r = strto::float_in::<f64>(at, syntax);
            (r.value.to_bits(), 8, r.end)
        } else {
            let r = strto::float_in::<f32>(at, syntax);
            (u64::from(r.value.to_bits()), 4, r.end)
        };
        if end == 0 {
            return Err(Stop::Matching);
        }
        let begun = self.begun(width, end);
        self.i += end + begun;
        if begun > 0 && !S::OLD_FLOATS {
            self.s.commit(self.i);
            return Err(if self.s.input(self.i).is_none() { Stop::Input } else { Stop::Matching });
        }
        if !suppress {
            let addr = self.s.arg();
            self.s.store(addr, bits, bytes);
        }
        // A number that fills its field asks for the unit behind it (native run C35).
        self.done(suppress, false);
        Ok(())
    }

    /// The character at input index `at`: its stored units (`wide`
    /// destination: one UTF-16 unit; narrow: up to four bytes) and how
    /// many input units it takes. `None` if it cannot be converted.
    fn char_at(&self, at: usize, wide: bool) -> Option<([u16; 4], usize, usize)> {
        let u = self.s.input(at)?;
        if self.cfg.wide {
            if wide {
                return Some(([u as u16, 0, 0, 0], 1, 1));
            }
            let (b, n) = self.s.wide_to_mb(u as u16)?;
            let mut out = [0u16; 4];
            for k in 0..n {
                out[k] = u16::from(b[k]);
            }
            return Some((out, n, 1));
        }
        if !wide {
            return Some(([u as u16, 0, 0, 0], 1, 1));
        }
        let mut bytes = [0u8; 4];
        let mut n = 0;
        while n < 4 {
            match self.s.input(at + n) {
                Some(b) => bytes[n] = b as u8,
                None => break,
            }
            n += 1;
        }
        let (w, used) = self.s.mb_to_wide(&bytes[..n])?;
        Some(([w, 0, 0, 0], 1, used.max(1)))
    }

    fn takes(&self, conv: u8, set: &Option<Set>, u: u32) -> bool {
        match conv {
            b'c' => true,
            b's' => !space(u),
            _ => set.as_ref().is_some_and(|s| self.contains(s, u)),
        }
    }

    /// `%c`, `%s` and `%[`: copy matching characters, up to `width`. Without a place for
    /// them the C runtimes take unit after unit and convert none, and in ucrtbase an input
    /// that ends inside the `width` of a `%c` ends the scan, with what was read stored
    /// (native run C18).
    fn text(&mut self, conv: u8, suppress: bool, width: usize, wide: bool) -> Result<(), Stop> {
        let set = if conv == b'[' { Some(self.scanset()?) } else { None };
        if conv == b's' {
            self.skip_space();
        }
        if self.s.input(self.i).is_none() {
            return Err(Stop::Input);
        }
        let unit = if wide { 2u64 } else { 1 };
        let terminated = conv != b'c';
        let (dst, cap) = if suppress {
            (0, usize::MAX)
        } else {
            let dst = self.s.arg();
            let cap = if self.cfg.secure { self.s.arg() as u32 as usize } else { usize::MAX };
            (dst, cap)
        };
        let cut = |chars: usize| ucrt::<S>() && conv == b'c' && chars < width;
        let mut chars = 0usize;
        if suppress && !S::NTDLL {
            while chars < width && self.s.input(self.i).is_some_and(|u| self.takes(conv, &set, u)) {
                self.i += 1;
                chars += 1;
                self.s.commit(self.i);
            }
            if chars == 0 || cut(chars) {
                return Err(if chars == 0 { Stop::Matching } else { Stop::Input });
            }
            self.done(true, chars == width);
            return Ok(());
        }
        let mut stored = 0u64;
        while chars < width {
            let Some(u) = self.s.input(self.i) else { break };
            if !self.takes(conv, &set, u) {
                break;
            }
            let Some((units, n, used)) = self.char_at(self.i, wide) else {
                if cap == 0 && !S::MSVCRT {
                    // As for a character that the locale has (inferred).
                    self.s.no_room();
                    return Err(Stop::Matching);
                }
                let byte = self.s.substitute().filter(|_| !wide).ok_or(Stop::Matching)?;
                if !suppress && (stored as usize) < cap {
                    self.s.store(dst + stored, byte.into(), 1);
                }
                self.i += 1;
                chars += 1;
                self.s.commit(self.i);
                continue;
            };
            // Each unit as it is stored: another thread may change the text at any time (D1646).
            if cap - (stored as usize) < n + usize::from(terminated) {
                if cap != 0 || S::MSVCRT {
                    self.i += used;
                    self.s.commit(self.i);
                    self.s.store(dst, 0, unit as usize);
                }
                self.s.no_room();
                return Err(Stop::Matching);
            }
            if !suppress {
                for &x in &units[..n] {
                    self.s.store(dst + unit * stored, u64::from(x), unit as usize);
                    stored += 1;
                }
            }
            self.i += used;
            chars += 1;
            self.s.commit(self.i);
        }
        if cut(chars) {
            return Err(Stop::Input);
        }
        // msvcrt goes by what is stored (native run C16).
        if chars == 0 || S::MSVCRT && !suppress && stored == 0 {
            return Err(Stop::Matching);
        }
        if !suppress && terminated {
            self.s.store(dst + unit * stored, 0, unit as usize);
        }
        self.done(suppress, chars == width);
        Ok(())
    }

    /// The set of a `%[` after its `[`: `^` negates, a leading `]` is a
    /// member, and `a-z` (or `z-a`) is a range, as Microsoft documents. One without its `]`
    /// ends the scan in ucrtbase. msvcrt and ntdll read on behind the format's end, and take
    /// what is before it (native runs C18 and E5): here the set ends there. With a `^` what
    /// they do depends on the memory behind it, and here the scan ends.
    fn scanset(&mut self) -> Result<Set, Stop> {
        let negate = self.s.fmt(self.f) == u32::from(b'^');
        if negate {
            self.f += 1;
        }
        let start = self.f;
        let mut first = true;
        loop {
            let c = self.s.fmt(self.f);
            if c == 0 && !first && !negate && !ucrt::<S>() {
                return Ok(Set { start, end: self.f, negate });
            }
            if c == 0 {
                return Err(Stop::Matching);
            }
            if c == u32::from(b']') && !first {
                break;
            }
            first = false;
            self.f += 1;
        }
        let end = self.f;
        self.f += 1;
        Ok(Set { start, end, negate })
    }

    fn contains(&self, set: &Set, u: u32) -> bool {
        let mut k = set.start;
        let mut found = false;
        while k < set.end {
            let c = self.s.fmt(k);
            let next = if k + 1 < set.end { self.s.fmt(k + 1) } else { 0 };
            if next == u32::from(b'-') && k + 2 < set.end {
                let after = self.s.fmt(k + 2);
                let (lo, hi) = if c <= after { (c, after) } else { (after, c) };
                found |= (lo..=hi).contains(&u);
                k += 3;
            } else {
                found |= c == u;
                k += 1;
            }
        }
        found != set.negate
    }
}

fn int_size<S: Scan>(size: Size) -> usize {
    match size {
        Size::Char if S::MSVCRT || S::NTDLL => 4,
        Size::Char => 1,
        Size::Short => 2,
        Size::Ptr if S::X86 => 4,
        Size::LongLong | Size::Int64 | Size::Ptr => 8,
        _ => 4,
    }
}

/// The result of [`scan_with`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scanned {
    /// The number of assignments, or [`EOF`].
    pub result: i32,
    /// Input units consumed: a stream gets back what follows.
    pub consumed: usize,
}

/// Scan the input under `cfg`.
pub fn scan_with<S: Scan>(s: &mut S, cfg: Config) -> Scanned {
    let mut st = State { s, cfg, f: 0, i: 0, assigned: 0, converted: false, behind: None };
    while st.s.fmt(st.f) != 0 {
        match st.directive() {
            Ok(()) => {}
            Err(Stop::Input) if !st.converted || ucrt::<S>() && st.assigned == 0 => {
                return Scanned { result: EOF, consumed: st.i };
            }
            // Also at a bad specification (native run C35).
            Err(_) if ucrt::<S>() && st.assigned == 0 && st.s.input(st.i).is_none() => {
                return Scanned { result: EOF, consumed: st.i };
            }
            Err(_) => break,
        }
    }
    Scanned { result: st.assigned, consumed: st.i }
}

/// Scan narrow input with narrow, non-secure rules (msvcrt's `sscanf`).
/// Returns the number of assignments, or [`EOF`].
pub fn scan<S: Scan>(s: &mut S) -> i32 {
    scan_with(s, Config::default()).result
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    /// The input and format as units. `args` are the `va_list` slots;
    /// when it is empty, argument `k` is the address `0x1000 + 16 * k`.
    /// Stores go to `mem`, which starts at 0x1000.
    struct T {
        fmt: Vec<u32>,
        input: Vec<u32>,
        mem: Vec<u8>,
        next: u64,
        args: Vec<u64>,
        committed: usize,
    }

    impl Scan for T {
        fn fmt(&self, i: usize) -> u32 {
            self.fmt.get(i).copied().unwrap_or(0)
        }
        fn input(&self, i: usize) -> Option<u32> {
            assert!(i >= self.committed, "read before a commit");
            self.input.get(i).copied()
        }
        fn arg(&mut self) -> u64 {
            if !self.args.is_empty() {
                return self.args.remove(0);
            }
            self.next += 1;
            0x1000 + 16 * (self.next - 1)
        }
        fn store(&mut self, addr: u64, value: u64, size: usize) {
            let off = (addr - 0x1000) as usize;
            self.mem[off..off + size].copy_from_slice(&value.to_le_bytes()[..size]);
        }
        fn commit(&mut self, i: usize) {
            assert!(i >= self.committed, "commit went back");
            self.committed = i;
        }
    }

    /// [`T`] as a C runtime before Visual Studio 2015 (D1322).
    struct OldT(T);

    impl Scan for OldT {
        const OLD_FLOATS: bool = true;
        const MSVCRT: bool = true;
        fn fmt(&self, i: usize) -> u32 {
            self.0.fmt(i)
        }
        fn input(&self, i: usize) -> Option<u32> {
            self.0.input(i)
        }
        fn arg(&mut self) -> u64 {
            self.0.arg()
        }
        fn store(&mut self, addr: u64, value: u64, size: usize) {
            self.0.store(addr, value, size);
        }
    }

    #[test]
    fn old_floats_are_decimal() {
        let old = |input: &str, fmt: &str| {
            let mut t = OldT(T {
                fmt: units(fmt),
                input: units(input),
                mem: [0xee; 512].to_vec(),
                next: 0,
                args: Vec::new(),
                committed: 0,
            });
            (scan(&mut t), t.0)
        };
        let (r, t) = old("6.5e1 9", "%lf %d");
        assert_eq!((r, t.f64(0), t.int(1, 4)), (2, 65.0, 9));
        // The "0" of a hexadecimal number is all there is to read.
        let (r, t) = old("0x1p3", "%lfx%d");
        assert_eq!((r, t.f64(0), t.int(1, 4)), (2, 0.0, 1));
        assert_eq!(old("inf", "%lf").0, 0);
        assert_eq!(old("nan", "%f").0, 0);
        // `d` starts no exponent here, unlike `strtod`'s.
        let (r, t) = old("7d2", "%lfd%d");
        assert_eq!((r, t.f64(0), t.int(1, 4)), (2, 7.0, 2));
    }

    #[test]
    fn msvcrt_s_integers() {
        let old = |input: &str, fmt: &str| {
            let mut t = OldT(T {
                fmt: units(fmt),
                input: units(input),
                mem: [0xee; 512].to_vec(),
                next: 0,
                args: Vec::new(),
                committed: 0,
            });
            (scan(&mut t), t.0)
        };
        let (r, t) = old("300 0x1f", "%hhd %x");
        assert_eq!((r, t.int(0, 4), t.int(1, 4)), (2, 300, 31));
        // A pointer is only digits: the "0", then the rest.
        let (r, t) = old("0x1f", "%px%d");
        assert_eq!((r, t.int(0, 8), t.int(1, 4)), (2, 0, 1));
        let (r, t) = old("001F", "%p");
        assert_eq!((r, t.int(0, 8)), (1, 31));
        // Native run r1 (51923981536), section `scanf`.
        assert_eq!(old("0x", "%i").0, EOF);
        let (r, t) = old("0xg", "%x");
        assert_eq!((r, t.mem[0]), (0, 0xee));
        assert_eq!(old("089", "%i").0, 1);
        assert_eq!(old("x", "%d").0, 0);
        assert_eq!((old(".", "%lf").0, old("1.5", "%F").0, old("1.5", "%a").0), (EOF, 0, 0));
        // As the point: a sign alone, and one that a width ends.
        assert_eq!((old("-", "%d").0, old("-", "%f").0, old("-x", "%d").0, old("-", "%1d").0), (EOF, EOF, 0, 0));
        assert_eq!(old("0x1f 2", "%4i%d").0, 2);
        // A `%n` behind the input's end, by native runs C24 and C33 to C35.
        let counts = |input: &str, fmt: &str| old(input, fmt).1.mem[0] != 0xee;
        for (input, fmt) in [
            ("1", "%*d%n"),
            ("1x", "%*d%hn"),
            ("1 ", "%*d %n"),
            ("1", "%*c%hn"),
            ("", " %hn"),
            ("x", "x%hn"),
            ("12", "%*2d%hn"),
            ("123", "%*2f%hn"),
        ] {
            assert!(counts(input, fmt), "{fmt} of {input:?}");
        }
        for (input, fmt) in [
            ("1", "%*d%hn"),
            ("1", "%*d %n"),
            ("1", "%*d%*n%n"),
            ("1", "%*2d%hn"),
            ("ab", "%*3c%hn"),
            ("12", "%*2f%hn"),
        ] {
            assert!(!counts(input, fmt), "{fmt} of {input:?}");
        }
    }

    fn units(s: &str) -> Vec<u32> {
        s.encode_utf16().map(u32::from).collect()
    }

    fn run_cfg(input: &str, fmt: &str, cfg: Config, args: &[u64]) -> (Scanned, T) {
        let mut t = T {
            fmt: units(fmt),
            input: if cfg.wide { units(input) } else { input.bytes().map(u32::from).collect() },
            mem: [0xee; 512].to_vec(),
            next: 0,
            args: args.to_vec(),
            committed: 0,
        };
        let r = scan_with(&mut t, cfg);
        (r, t)
    }

    fn run(input: &str, fmt: &str) -> (i32, T) {
        let (r, t) = run_cfg(input, fmt, Config::default(), &[]);
        (r.result, t)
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
        fn wstr(&self, k: usize) -> std::string::String {
            let s = &self.mem[16 * k..];
            let u: Vec<u16> = s.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
            std::string::String::from_utf16(&u).unwrap()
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
        let (r, t) = run("-0x1.8p1 0x1p3", "%la %lA");
        assert_eq!((r, t.f64(0), t.f64(1)), (2, -3.0, 8.0));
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
        let (r, t) = run("zyx", "%[z-x]");
        assert_eq!((r, t.str(0)), (1, &b"zyx"[..]));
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
        // Native run E5: in all three no space is skipped before a `%%`; a sign alone; a set
        // without its end.
        for (input, format, ucrt, ntdll) in [
            (" %5", "%%%d", 0, 0),
            ("%5", "%%%d", 1, 1),
            ("-", "%d", -1, -1),
            ("+", "%u", -1, -1),
            ("-", "%1d", -1, 0),
            ("- 1", "%d", 0, 0),
            ("-x", "%d", 0, 0),
            ("a-", "%*c%d", -1, 0),
            ("abc", "%[abc", 0, 1),
            ("abc", "%[^c", 0, 0),
        ] {
            assert_eq!(run(input, format).0, ucrt, "{format} of {input}");
            assert_eq!(nt(input, format, &[0x1000, 9]).0, ntdll, "ntdll's {format} of {input}");
        }
        assert_eq!(run("a", "%*c%d").0, EOF);
        // Learn: an unknown conversion character is an ordinary one.
        assert_eq!(run("1q2", "%d%q%d").0, 2);
        let (r, t) = run("ab", "%c%c%c");
        assert_eq!((r, t.int(0, 1), t.int(1, 1)), (2, i64::from(b'a'), i64::from(b'b')));
        let (r, t) = run("abcdef", "%3c");
        assert_eq!((r, &t.mem[..4]), (1, &b"abc\xee"[..]));
    }

    /// Native run C28.
    #[test]
    fn numbers_that_end_early() {
        for (text, format, want) in [
            ("-1", "%*3s,", -1),
            ("4.9e-324", "%*3s,", 0),
            ("4.9e-324", "%*4g%3s", 0),
            ("90E\n 0.1", "%e", 0),
            ("0e", "%g", -1),
            ("0e+", "%4le", -1),
            ("0x", "%g", -1),
            ("0x1p", "%g", -1),
            ("1.e5x", "%g", 1),
            (".e5", "%g", 0),
            ("0Z", "%g", 1),
            ("1e+7", "%*lf%3s", -1),
        ] {
            assert_eq!(run(text, format).0, want, "{text} {format}");
        }
    }

    #[test]
    fn character_widths() {
        // Narrow functions: %ls, %lc, %S and %C store wide characters.
        let (r, t) = run("hi x yz", "%ls %lc %S");
        assert_eq!((r, t.wstr(0).as_str(), t.int(1, 2), t.wstr(2).as_str()), (3, "hi", 0x78, "yz"));
        // Wide functions under LEGACY_WIDE_SPECIFIERS: %s wide, %hs and %S narrow.
        let cfg = Config::ucrt(LEGACY_WIDE_SPECIFIERS, true);
        let (r, t) = run_cfg("w\u{e9} n s", "%s %hs %S", cfg, &[]);
        assert_eq!(r.result, 3);
        assert_eq!((t.wstr(0).as_str(), t.str(1), t.str(2)), ("w\u{e9}", &b"n"[..], &b"s"[..]));
        // Without it (ISO): %s is narrow and %ls wide.
        let (r, t) = run_cfg("a b", "%s %ls", Config::ucrt(0, true), &[]);
        assert_eq!((r.result, t.str(0), t.wstr(1).as_str()), (2, &b"a"[..], "b"));
        // A wide set.
        let (r, t) = run_cfg("\u{e9}\u{e8}z", "%[\u{e8}-\u{e9}]", cfg, &[]);
        assert_eq!((r.result, t.wstr(0).as_str()), (1, "\u{e9}\u{e8}"));
    }

    #[test]
    fn secure_sizes() {
        let sec = Config::ucrt(SECURECRT, false);
        let (r, t) = run_cfg("abc de", "%s %s", sec, &[0x1000, 4, 0x1010, 3]);
        assert_eq!((r.result, t.str(0), t.str(1)), (2, &b"abc"[..], &b"de"[..]));
        // Too small: an empty string over what was written, the scan ends, not counted.
        let (r, t) = run_cfg("toolong 5", "%s %d", sec, &[0x1000, 4, 0x1010]);
        assert_eq!((r.result, &t.mem[..4]), (0, &b"\0oo\xee"[..]));
        let (r, t) = run_cfg("abcd", "%s", sec, &[0x1000, 0]);
        assert_eq!((r, t.mem[0]), (Scanned { result: 0, consumed: 0 }, 0xee));
        // A width that keeps the field small enough fits.
        let (r, t) = run_cfg("abcdef", "%3s", sec, &[0x1000, 4]);
        assert_eq!((r.result, t.str(0)), (1, &b"abc"[..]));
        // %Nc needs N elements, no terminator.
        let (r, t) = run_cfg("abcd", "%4c", sec, &[0x1000, 4]);
        assert_eq!((r.result, &t.mem[..5]), (1, &b"abcd\xee"[..]));
        let (r, t) = run_cfg("abcd", "%3c", sec, &[0x1000, 2]);
        assert_eq!((r.result, &t.mem[..3]), (0, &b"\0b\xee"[..]));
        // Suppressed fields take no size.
        let (r, t) = run_cfg("1 abc 2", "%d %*s %d", sec, &[0x1000, 0x1010]);
        assert_eq!((r.result, t.int(0, 4), t.int(1, 4)), (2, 1, 2));
    }

    /// msvcrt's (native run 52106714478): the text as far as it fits, then an
    /// empty string, and one character past the room is gone.
    #[test]
    fn msvcrt_secure_sizes() {
        let old = |input: &str, fmt: &str, args: &[u64]| {
            let mut t = OldT(T {
                fmt: units(fmt),
                input: units(input),
                mem: [0xee; 512].to_vec(),
                next: 0,
                args: args.to_vec(),
                committed: 0,
            });
            (scan_with(&mut t, Config::ucrt(SECURECRT, false)), t.0)
        };
        let (r, t) = old("abcdefgh", "%s %d", &[0x1000, 4, 0x1010]);
        assert_eq!((r, &t.mem[..4]), (Scanned { result: 0, consumed: 4 }, &b"\0bc\xee"[..]));
        let (r, t) = old("ab cd", "%s %s", &[0x1000, 3, 0x1010, 3]);
        assert_eq!((r.result, t.str(0), t.str(1)), (2, &b"ab"[..], &b"cd"[..]));
        // A size of 0 is as one of 1 (native run C14).
        let (r, t) = old("ab", "%s", &[0x1000, 0]);
        assert_eq!((r, &t.mem[..2]), (Scanned { result: 0, consumed: 1 }, &b"\0\xee"[..]));
    }

    /// ntdll's scan of a text to which another thread adds once its end has been read.
    struct Nt(T, core::cell::Cell<bool>);

    impl Scan for Nt {
        const NTDLL: bool = true;
        fn fmt(&self, i: usize) -> u32 {
            self.0.fmt(i)
        }
        fn input(&self, i: usize) -> Option<u32> {
            let c = self.0.input.get(i).copied().filter(|&c| self.1.get() || c != 0);
            self.1.set(self.1.get() || c.is_none());
            c
        }
        fn arg(&mut self) -> u64 {
            self.0.arg()
        }
        fn store(&mut self, addr: u64, value: u64, size: usize) {
            self.0.store(addr, value, size);
        }
    }

    fn nt(input: &str, format: &str, args: &[u64]) -> (i32, T) {
        let t = run_cfg("", "", Config::default(), &[]).1;
        let t = T { fmt: units(format), input: units(input), args: args.to_vec(), next: 0, ..t };
        let mut nt = Nt(t, core::cell::Cell::new(false));
        (scan_with(&mut nt, Config::ucrt(SECURECRT, false)).result, nt.0)
    }

    /// Nothing is stored past the size, whatever the text does meanwhile (D1646), and a field that
    /// does not fit is there but for its first unit (native runs E2 and E4).
    #[test]
    fn ntdll_secure_sizes() {
        for format in ["%s", "%[^b]", "%9c"] {
            let (r, t) = nt("aa\0aaaaaaaa", format, &[0x1000, 4]);
            assert!(r <= 1 && t.mem[4..].iter().all(|&b| b == 0xee), "{format}");
        }
        for (format, size, want) in
            [("%s", 3, &b"\0b\xee"[..]), ("%3c", 2, b"\0b\xee"), ("%[a-b]", 2, b"\0\xee"), ("%s", 0, b"\xee")]
        {
            let (r, t) = nt("abc", format, &[0x1000, size]);
            assert_eq!((r, &t.mem[..want.len()]), (0, want), "{format} {size}");
        }
        let (r, t) = nt("abc", "%s", &[0x1000, 4]);
        assert_eq!((r, &t.mem[..5]), (1, &b"abc\0\xee"[..]));
    }

    /// [`T`] in a locale that has no character: 0 stays of each.
    struct Lacking(T, bool);

    impl Scan for Lacking {
        fn fmt(&self, i: usize) -> u32 {
            self.0.fmt(i)
        }
        fn input(&self, i: usize) -> Option<u32> {
            self.0.input(i)
        }
        fn arg(&mut self) -> u64 {
            self.0.arg()
        }
        fn store(&mut self, addr: u64, value: u64, size: usize) {
            self.0.store(addr, value, size)
        }
        fn no_room(&mut self) {
            self.1 = true;
        }
        fn wide_to_mb(&self, _: u16) -> Option<([u8; 4], usize)> {
            None
        }
        fn substitute(&self) -> Option<u8> {
            Some(0)
        }
    }

    /// Nothing is written into no room, neither what stays of a character that the locale
    /// has not nor the end of the text (D1463; the result is inferred).
    #[test]
    fn a_missing_character_and_no_room() {
        for (format, size, want) in [
            ("%hs", 0, (0, true, 0xee)),
            ("%[^a]", 0, (0, true, 0xee)),
            ("%hc", 0, (0, true, 0xee)),
            ("%hs", 1, (1, false, 0)),
        ] {
            let t = run_cfg("\u{436}", format, Config::ucrt(SECURECRT, true), &[0x1000, size]).1;
            let mut s =
                Lacking(T { mem: [0xee; 16].to_vec(), args: [0x1000, size].to_vec(), committed: 0, ..t }, false);
            let r = scan_with(&mut s, Config::ucrt(SECURECRT, true)).result;
            assert_eq!((r, s.1, s.0.mem[0]), want, "{format} {size}");
        }
    }

    #[test]
    fn consumed_input() {
        let (r, _) = run_cfg("12abc", "%d", Config::default(), &[]);
        assert_eq!(r, Scanned { result: 1, consumed: 2 });
        let (r, _) = run_cfg("  word rest", "%s", Config::default(), &[]);
        assert_eq!(r, Scanned { result: 1, consumed: 6 });
    }

    /// A 32-bit program's scan: its pointers and `size_t` have 4 bytes.
    struct X86(T);

    impl Scan for X86 {
        const X86: bool = true;
        fn fmt(&self, i: usize) -> u32 {
            self.0.fmt(i)
        }
        fn input(&self, i: usize) -> Option<u32> {
            self.0.input(i)
        }
        fn arg(&mut self) -> u64 {
            self.0.arg()
        }
        fn store(&mut self, addr: u64, value: u64, size: usize) {
            self.0.store(addr, value, size)
        }
        fn commit(&mut self, i: usize) {
            self.0.commit(i)
        }
    }

    #[test]
    fn pointer_sized_values_of_a_32_bit_program() {
        let (_, t) = run_cfg("", "", Config::default(), &[]);
        let mut s = X86(T { fmt: units("%p %zd %Id %I64d %td"), input: units("00001234 -2 -3 -4 -5"), ..t });
        assert_eq!(scan(&mut s), 5);
        let t = s.0;
        assert_eq!((t.int(0, 4), t.int(1, 4), t.int(2, 4)), (0x1234, -2, -3));
        assert_eq!((t.int(3, 8), t.int(4, 4)), (-4, -5));
        for k in [0, 1, 2, 4] {
            assert_eq!(t.mem[16 * k + 4], 0xee, "4 bytes are written");
        }
        assert_eq!(t.mem[16 * 3 + 8], 0xee);
    }

    /// Native run C18, both widths.
    #[test]
    fn sizes_before_text_and_floats() {
        for bad in ["%hhs", "%js", "%zs", "%ts", "%I64s", "%I32c", "%Ic", "%h[a]", "%ll[a]", "%L[a]", "%Td", "%hf"] {
            assert_eq!(run("a1", bad).0, 0, "{bad}");
        }
        for (wide, text) in
            [("%ls", 2), ("%lls", 2), ("%Ls", 2), ("%ws", 2), ("%S", 2), ("%s", 1), ("%hs", 1), ("%Ts", 1)]
        {
            let (r, t) = run("a", wide);
            assert_eq!((r, t.mem[0], t.mem[1], t.mem[2]), (1, 0x61, 0, if text == 2 { 0 } else { 0xee }), "{wide}");
        }
        // `%S` is narrow in the wide functions, whatever the options are.
        for legacy_wide in [false, true] {
            let (r, t) = run_cfg("a", "%S", Config { wide: true, secure: false, legacy_wide }, &[]);
            assert_eq!((r.result, &t.mem[..3]), (1, &[0x61, 0, 0xee][..]));
        }
    }

    /// Native run C18: an input that ends inside the width of a `%c`.
    #[test]
    fn a_cut_field_of_characters() {
        let (r, t) = run("ab", "%3c");
        assert_eq!((r, &t.mem[..3]), (EOF, &[0x61, 0x62, 0xee][..]));
        assert_eq!(run("ab", "%*3c").0, EOF);
        assert_eq!(run("1ab", "%1d%3c").0, 1);
        assert_eq!(run("abc", "%3c").0, 1);
    }

    /// Native run C19: the sizes before numbers, and an `I` that is none.
    #[test]
    fn sizes_before_numbers() {
        for bad in ["%Ld", "%llf", "%I64f", "%I32f", "%jf", "%zf", "%tf", "%Tf", "%lhd", "%hld"] {
            assert_eq!(run("1.5", bad).0, 0, "{bad}");
        }
        for (format, value) in [("%wf", 0x3fc0_0000u64), ("%If", 1), ("%I6d", 1), ("%wd", 1)] {
            let (r, t) = run("1.5", format);
            assert_eq!((r, t.int(0, 4), t.mem[4]), (1, value as i64, 0xee), "{format}");
        }
        assert_eq!(run("a1", "%T[a]").0, 1);
        let old = |input: &str, format: &str| {
            let mut t = OldT(run_cfg(input, "", Config::default(), &[]).1);
            t.0.fmt = units(format);
            let r = scan(&mut t);
            (r, t.0.mem[..9].iter().take_while(|&&b| b != 0xee).count())
        };
        for (format, bytes) in [
            ("%llf", 4),
            ("%I64f", 4),
            ("%I32f", 4),
            ("%jf", 4),
            ("%hf", 8),
            ("%If", 8),
            ("%I6d", 8),
            ("%lhd", 4),
            ("%hld", 4),
            ("%hd", 2),
            ("%Fd", 4),
            ("%Ns", 4),
        ] {
            assert_eq!(old("1.5", format), (1, bytes), "{format}");
        }
        assert_eq!((old("1.5", "%zf").0, old("1.5", "%tf").0), (0, 0));
    }
}
