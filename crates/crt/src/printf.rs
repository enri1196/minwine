//! The printf engine behind `__stdio_common_v*printf` (D106).
//!
//! [`format`] reads the format string and the `va_list` through an
//! [`Env`] (guest memory in the DLLs, vectors in the tests) and writes
//! units to an [`Out`]. It is generic over the unit type: `u8` for the
//! narrow functions, `u16` for the wide ones. Format specifications are
//! Windows': the `h`, `hh`, `l`, `ll`, `L`, `w`, `I`, `I32`, `I64`, `j`,
//! `z` and `t` sizes, UCRT's `T` with `s` and `c` (D864), `%Z`, `%p` as 16
//! uppercase digits (8 for 32-bit code), `%n` only when enabled, and `long double` as `double`.
//!
//! Padding follows UCRT: spaces before the prefix unless `-` or `0`, the
//! prefix (sign, `0x`), zeros if `0` and not `-`, the text, then spaces if
//! `-`. `0` applies to every conversion; integers drop it when a precision
//! is given.

use crate::float::{self, Body, Rounding, Style};

pub const LEGACY_VSPRINTF_NULL_TERMINATION: u64 = 0x1;
pub const STANDARD_SNPRINTF_BEHAVIOR: u64 = 0x2;
pub const LEGACY_WIDE_SPECIFIERS: u64 = 0x4;
pub const LEGACY_MSVCRT_COMPATIBILITY: u64 = 0x8;
pub const LEGACY_THREE_DIGIT_EXPONENTS: u64 = 0x10;
pub const STANDARD_ROUNDING: u64 = 0x20;

/// A unit of format strings and output: `u8` or `u16`.
pub trait Unit: Copy + Default + 'static {
    const WIDE: bool;
    fn from_u32(c: u32) -> Self;
}

impl Unit for u8 {
    const WIDE: bool = false;
    fn from_u32(c: u32) -> u8 {
        c as u8
    }
}

impl Unit for u16 {
    const WIDE: bool = true;
    fn from_u32(c: u32) -> u16 {
        c as u16
    }
}

/// What the engine needs from its caller.
///
/// A `va_list` is a run of slots: 8 bytes each on Win64, where every argument
/// takes one, and 4 bytes on x86, where a `long long` or a `double` takes two
/// (D1150).
pub trait Env {
    /// The caller is 32-bit code: 4-byte slots, pointers and `size_t`.
    const X86: bool = false;
    /// In narrow output the width and the precision of a wide string count its UTF-16
    /// units and not the bytes they become, and it is written up to a character that the
    /// code page has not: both C runtimes (native run C16).
    const COUNTS_UNITS: bool = false;
    /// The next slot of the `va_list`, zero-extended.
    fn arg(&mut self) -> u64;
    /// The next 8-byte argument: two slots on x86.
    fn arg64(&mut self) -> u64 {
        self.arg()
    }
    fn byte(&self, addr: u64) -> u8;
    /// The UTF-16 unit at `addr`, which may be unaligned.
    fn unit(&self, addr: u64) -> u16;
    /// Store the low `size` bytes of `value` at `addr` (`%n`).
    fn store(&mut self, addr: u64, value: u64, size: usize);
    /// The multibyte character at the start of `bytes`, in the locale's
    /// code page: its UTF-16 units, how many, and how many bytes it took.
    /// `None` if it is invalid.
    fn mb_to_wide(&self, bytes: &[u8]) -> Option<([u16; 2], usize, usize)>;
    /// Code point `c` in the locale's code page, or `None`.
    fn wide_to_mb(&self, c: u32) -> Option<([u8; 4], usize)>;
    /// The code page has none for the character of a `%lc`: whether the conversion is
    /// only left out, as in the C runtimes, which set `EILSEQ` and go on (native runs
    /// r1, C15 and C16), or [`Error::Encoding`].
    fn left_out(&self) -> bool {
        false
    }
    /// The format of one of msvcrt's `_p` functions converts something, whether it is
    /// found to be good or not.
    fn converts(&self) {}
    /// Make slot `slot` (from 0) of the `va_list` the next [`Env::arg`]
    /// (the positional `_p` functions, D182).
    fn seek(&mut self, _slot: usize) {}
}

/// Where the units go.
pub trait Out<C: Unit> {
    fn put(&mut self, s: &[C]);
    /// What is written for `c`, a unit of an argument and not of the format: nothing for
    /// `None`, which still counts.
    fn converted(&mut self, c: C) -> Option<C> {
        Some(c)
    }
    /// Whether what stands before a text is written before the text is read, and what is in one
    /// page of the format before the next page is: the C runtimes write unit by unit, so a
    /// program that handles the fault has it (native runs E4 and E5, D1646).
    fn at_once(&self) -> bool {
        false
    }
    /// How many units it has room for. No conversion begins once there are more: the CRTs'
    /// functions stop there, and find no fault behind it (native run C24).
    fn room(&self) -> usize {
        usize::MAX
    }
}

/// The options word and the rounding resolved from it.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub options: u64,
    /// MXCSR, for the rounding mode under `STANDARD_ROUNDING`.
    pub mxcsr: u32,
    /// `%n` is allowed (`_set_printf_count_output`).
    pub count_output: bool,
    /// msvcrt.dll's format language, the one before Visual Studio 2015
    /// ([`msvcrt_size`], D1328): any number of size prefixes, `F` and `N`
    /// among them, so `hh` is `h` and `%F` converts nothing; at most
    /// [`float::OLD_DIGITS`] significant digits; six digits for `%a`, which
    /// `%.0a` cuts instead of rounding; and `0X` for `%#p`. A wide string is
    /// written up to a character the code page lacks (native run r1, 51923981536).
    pub msvcrt: bool,
    /// A character that has no meaning as a conversion is copied, and a
    /// format that ends inside a specification ends the output, instead of
    /// [`Error::Invalid`]: msvcrt.dll's functions without `_s` or `_p`
    /// (D1328), and ucrtbase's, where sizes that do not go together or with the
    /// conversion are an error all the same (native run C18).
    pub lenient: bool,
    /// `%n$` and `*n$` are accepted (`__stdio_common_v*printf_p`, D182).
    pub positional: bool,
    /// ucrtbase's own size prefixes. `T` is accepted: `%Ts` and `%Tc` take an
    /// argument as wide as the format string (D864). An `I` that no integer
    /// conversion follows is none, a second prefix is an error, and so are `w`, `T` and
    /// `L` before an integer conversion (native run C18).
    pub t_size: bool,
}

impl Config {
    fn rounding(&self) -> Rounding {
        if self.options & STANDARD_ROUNDING != 0 { Rounding::from_mxcsr(self.mxcsr) } else { Rounding::NearestAway }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A bad format specification, or `%n` while disabled: the caller
    /// reports an invalid parameter.
    Invalid,
    /// A character the conversion cannot represent (`EILSEQ`).
    Encoding,
}

/// Buffered writer that counts what it writes.
struct W<'a, C: Unit, O: Out<C>> {
    out: &'a mut O,
    buf: [C; 128],
    n: usize,
    count: usize,
}

impl<C: Unit, O: Out<C>> W<'_, C, O> {
    #[inline(always)]
    fn unit(&mut self, c: C) {
        if self.n == self.buf.len() {
            self.flush();
        }
        self.buf[self.n] = c;
        self.n += 1;
        self.count += 1;
    }

    /// The units of an argument.
    fn text(&mut self, units: &[C]) {
        for &c in units {
            match self.out.converted(c) {
                Some(c) => self.unit(c),
                None => self.count += 1,
            }
        }
    }

    fn ascii(&mut self, s: &[u8]) {
        for &b in s {
            self.unit(C::from_u32(u32::from(b)));
        }
    }

    fn repeat(&mut self, b: u8, n: usize) {
        for _ in 0..n {
            self.unit(C::from_u32(u32::from(b)));
        }
    }

    /// Before memory of the program's is read that may not be there.
    fn settle(&mut self) {
        if self.n > 0 && self.out.at_once() {
            self.flush();
        }
    }

    #[inline(never)]
    fn flush(&mut self) {
        if self.n > 0 {
            self.out.put(&self.buf[..self.n]);
            self.n = 0;
        }
    }
}

#[derive(Clone, Copy, Default, Debug)]
struct Flags {
    left: bool,
    plus: bool,
    space: bool,
    hash: bool,
    zero: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Size {
    Default,
    Char,
    Short,
    Long,
    LongLong,
    /// `I`, `z`, `t`: pointer-sized.
    Ptr,
    /// `L`.
    LongDouble,
    /// `w`.
    Wide,
    /// `T`: as wide as the format string (with `s` and `c` only).
    Same,
}

/// The padded output of one conversion: `prefix` and the text, with
/// `width` units at least.
fn padded<C: Unit, O: Out<C>>(
    w: &mut W<'_, C, O>,
    flags: Flags,
    width: usize,
    prefix: &[u8],
    len: usize,
    text: impl FnOnce(&mut W<'_, C, O>) -> Result<(), Error>,
) -> Result<(), Error> {
    let pad = width.saturating_sub(prefix.len() + len);
    if !flags.left && !flags.zero {
        w.repeat(b' ', pad);
    }
    w.ascii(prefix);
    if !flags.left && flags.zero {
        w.repeat(b'0', pad);
    }
    text(w)?;
    if flags.left {
        w.repeat(b' ', pad);
    }
    Ok(())
}

/// A string argument: where it is, its width, and its length bound.
#[derive(Clone, Copy)]
struct Src {
    addr: u64,
    wide: bool,
    /// A counted string (`%Z`): this many units, NULs included.
    counted: Option<usize>,
}

/// Walk the output units of `src`, at most `limit` of them, calling `f`
/// with each character's units. Returns how many units it produced.
fn walk<C: Unit, E: Env>(env: &E, src: Src, limit: usize, mut f: impl FnMut(&[C])) -> Result<usize, Error> {
    let mut n = 0;
    let mut i = 0usize;
    let end = src.counted.unwrap_or(usize::MAX);
    let at = |i: usize| -> u32 {
        if i >= end {
            return 0;
        }
        if src.wide { u32::from(env.unit(src.addr + 2 * i as u64)) } else { u32::from(env.byte(src.addr + i as u64)) }
    };
    let counted = src.counted.is_some();
    loop {
        if i >= end {
            break;
        }
        let c = at(i);
        if c == 0 && !counted {
            break;
        }
        let mut units = [C::default(); 4];
        let k;
        match (src.wide, C::WIDE) {
            (false, false) | (true, true) => {
                units[0] = C::from_u32(c);
                k = 1;
                i += 1;
            }
            (true, false) => {
                let mut cp = c;
                i += 1;
                if (0xd800..0xdc00).contains(&c) {
                    let lo = at(i);
                    if (0xdc00..0xe000).contains(&lo) {
                        cp = 0x10000 + ((c - 0xd800) << 10) + (lo - 0xdc00);
                        i += 1;
                    }
                }
                let (bytes, len) = env.wide_to_mb(cp).ok_or(Error::Encoding)?;
                for (u, b) in units.iter_mut().zip(&bytes[..len]) {
                    *u = C::from_u32(u32::from(*b));
                }
                k = len;
            }
            (false, true) => {
                let mut bytes = [0u8; 4];
                let mut m = 0;
                while m < 4 {
                    let b = at(i + m);
                    if i + m >= end || (b == 0 && !counted) {
                        break;
                    }
                    bytes[m] = b as u8;
                    m += 1;
                }
                let (wide, len, used) = env.mb_to_wide(&bytes[..m]).ok_or(Error::Encoding)?;
                for (u, c) in units.iter_mut().zip(&wide[..len]) {
                    *u = C::from_u32(u32::from(*c));
                }
                k = len;
                i += used.max(1);
            }
        }
        if n + k > limit {
            break;
        }
        f(&units[..k]);
        n += k;
    }
    Ok(n)
}

fn digits_of(v: u64, base: u64, upper: bool, buf: &mut [u8; 24]) -> usize {
    // A division by a constant for each base.
    match base {
        16 => digits_in::<16>(v, upper, buf),
        8 => digits_in::<8>(v, upper, buf),
        _ => digits_in::<10>(v, upper, buf),
    }
}

fn digits_in<const BASE: u64>(mut v: u64, upper: bool, buf: &mut [u8; 24]) -> usize {
    let set = if upper { b"0123456789ABCDEF" } else { b"0123456789abcdef" };
    let mut n = 0;
    while v > 0 {
        buf[23 - n] = set[(v % BASE) as usize];
        v /= BASE;
        n += 1;
    }
    n
}

/// Format into `out`. Returns the number of units written.
pub fn format<C: Unit, E: Env, O: Out<C>>(fmt: u64, env: &mut E, out: &mut O, cfg: &Config) -> Result<usize, Error> {
    // Only the `_p` functions pay for the table: `run` gets its address.
    let slots;
    let positional = if cfg.positional {
        slots = plan::<C, E>(fmt, env, cfg)?;
        slots.as_ref()
    } else {
        None
    };
    let mut w = W { out, buf: [C::default(); 128], n: 0, count: 0 };
    let r = run(fmt, env, &mut w, cfg, positional);
    w.flush();
    r.map(|()| w.count)
}

/// `_ARGMAX`, the most positional parameters a format may use.
pub const ARGMAX: usize = 100;

/// Read `n$` at `*p` if it is there: the position (from 1), with `*p`
/// moved past it.
fn position<C: Unit, E: Env>(env: &E, p: &mut u64) -> Option<usize> {
    let step = if C::WIDE { 2 } else { 1 };
    let at = |a: u64| if C::WIDE { u32::from(env.unit(a)) } else { u32::from(env.byte(a)) };
    let mut q = *p;
    let mut n = 0usize;
    let mut digits = false;
    while (u32::from(b'0')..=u32::from(b'9')).contains(&at(q)) {
        n = n.saturating_mul(10).saturating_add((at(q) - u32::from(b'0')) as usize);
        q += step;
        digits = true;
    }
    if digits && at(q) == u32::from(b'$') {
        *p = q + step;
        Some(n)
    } else {
        None
    }
}

/// What a specification takes its argument for: two that take the same one must agree
/// (native run C33).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Unused,
    Byte,
    Short,
    Int,
    LongLong,
    /// msvcrt's `I64`, which is not its `ll`.
    Int64,
    /// `I`, `z` and `t`.
    Size,
    Pointer,
    /// A character, wide or not.
    Char(bool),
    /// A text, wide or not.
    Text(bool),
    Real,
    /// A width or a precision in msvcrt; ucrtbase's is an `int`.
    Star,
    /// Any other conversion.
    Other(u8),
}

impl Kind {
    /// That of the conversion `conv` behind the units `size`.
    fn of<C: Unit>(size: [u8; 3], conv: u8, cfg: &Config) -> Kind {
        let wide = || {
            let size = match size[0] {
                b'h' => Size::Short,
                b'l' | b'w' => Size::Long,
                b'T' => Size::Same,
                _ => Size::Default,
            };
            is_wide::<C>(conv.is_ascii_uppercase(), size, cfg)
        };
        match conv {
            b'd' | b'i' | b'u' | b'o' | b'x' | b'X' => match size {
                [b'h', b'h', _] if !cfg.msvcrt => Kind::Byte,
                [b'h', ..] => Kind::Short,
                [b'I', b'6', b'4'] if cfg.msvcrt => Kind::Int64,
                [b'j', ..] | [b'l', b'l', _] | [b'I', b'6', b'4'] => Kind::LongLong,
                [b'I', b'3', b'2'] => Kind::Int,
                [b'I' | b'z' | b't', ..] => Kind::Size,
                _ => Kind::Int,
            },
            b'c' | b'C' => Kind::Char(wide()),
            b's' | b'S' => Kind::Text(wide()),
            b'e' | b'E' | b'f' | b'F' | b'g' | b'G' | b'a' | b'A' => Kind::Real,
            b'p' => Kind::Pointer,
            _ => Kind::Other(conv),
        }
    }

    /// Whether one argument may be both. msvcrt's widths go with a character and not with an
    /// integer.
    fn agrees(self, other: Kind) -> bool {
        self == other || matches!((self, other), (Kind::Star, Kind::Char(false)) | (Kind::Char(false), Kind::Star))
    }

    /// Whether it takes two slots of a 32-bit caller's `va_list`.
    fn is_long(self) -> bool {
        matches!(self, Kind::LongLong | Kind::Int64 | Kind::Real)
    }
}

/// Check a `_p` format before anything is written ("printf_p Positional
/// Parameters", Learn): the slots of its positions if it uses them. Positional
/// and ordinary specifications may not be mixed, every parameter from 1 to the highest
/// used must be used, for one kind of argument, and positions run from 1 to [`ARGMAX`].
/// msvcrt finds a position behind an ordinary specification only when it gets there (native
/// run C32).
fn plan<C: Unit, E: Env>(fmt: u64, env: &E, cfg: &Config) -> Result<Option<Slots>, Error> {
    let step = if C::WIDE { 2 } else { 1 };
    let at = |a: u64| if C::WIDE { u32::from(env.unit(a)) } else { u32::from(env.byte(a)) };
    let mut kinds = [Kind::Unused; ARGMAX];
    let (mut positional, mut ordinary, mut highest) = (false, false, 0usize);
    let mut mark = |n: usize, kind: Kind, kinds: &mut [Kind; ARGMAX]| -> Result<(), Error> {
        let known = n.checked_sub(1).and_then(|i| kinds.get_mut(i)).ok_or(Error::Invalid)?;
        if *known != Kind::Unused && !known.agrees(kind) {
            return Err(Error::Invalid);
        }
        *known = kind;
        highest = highest.max(n);
        Ok(())
    };
    let mut p = fmt;
    loop {
        let c = at(p);
        p += step;
        if c == 0 {
            break;
        }
        if c != u32::from(b'%') {
            continue;
        }
        if at(p) == u32::from(b'%') {
            p += step;
            continue;
        }
        let index = position::<C, E>(env, &mut p);
        if cfg.msvcrt {
            env.converts();
            if !positional && index.is_none() {
                return Ok(None);
            }
        }
        while matches!(at(p), 0x2d | 0x2b | 0x20 | 0x23 | 0x30) {
            p += step;
        }
        for part in 0..2 {
            if part == 1 {
                if at(p) != u32::from(b'.') {
                    break;
                }
                p += step;
            }
            if at(p) == u32::from(b'*') {
                p += step;
                match position::<C, E>(env, &mut p) {
                    Some(k) => {
                        positional = true;
                        mark(k, if cfg.msvcrt { Kind::Star } else { Kind::Int }, &mut kinds)?;
                    }
                    None => ordinary = true,
                }
            } else {
                while (u32::from(b'0')..=u32::from(b'9')).contains(&at(p)) {
                    p += step;
                }
            }
        }
        // The size's units, read no further than the conversion.
        let (mut size, mut k) = ([0u8; 3], 0);
        while matches!(at(p), 0x68 | 0x6c | 0x4c | 0x77 | 0x6a | 0x7a | 0x74 | 0x54 | 0x49 | 0x33 | 0x32 | 0x36 | 0x34)
        {
            if k < size.len() {
                size[k] = at(p) as u8;
            }
            k += 1;
            p += step;
        }
        let conv = at(p);
        if conv == 0 {
            // `run` finds it, behind the text (native run C19).
            break;
        }
        p += step;
        if conv == u32::from(b'%') {
            continue;
        }
        match index {
            Some(n) => {
                positional = true;
                mark(n, Kind::of::<C>(size, u8::try_from(conv).unwrap_or(0), cfg), &mut kinds)?;
            }
            None => ordinary = true,
        }
    }
    if positional && (ordinary || kinds[..highest].contains(&Kind::Unused)) {
        return Err(Error::Invalid);
    }
    // The slot of a position: on x86, past the two slots of each earlier
    // 8-byte argument.
    let mut slots = [0u8; ARGMAX];
    for n in 1..ARGMAX {
        slots[n] = slots[n - 1] + 1 + u8::from(E::X86 && kinds[n - 1].is_long());
    }
    Ok(positional.then_some(slots))
}

/// The `va_list` slot of each position, from 0; two slots a position at most.
type Slots = [u8; ARGMAX];

fn run<C: Unit, E: Env, O: Out<C>>(
    fmt: u64,
    env: &mut E,
    w: &mut W<'_, C, O>,
    cfg: &Config,
    positional: Option<&Slots>,
) -> Result<(), Error> {
    let step = if C::WIDE { 2 } else { 1 };
    let mut p = fmt;
    let next = |env: &E, p: &mut u64| -> u32 {
        let c = if C::WIDE { u32::from(env.unit(*p)) } else { u32::from(env.byte(*p)) };
        *p += step;
        c
    };
    loop {
        // The next unit is the first with a byte in its page.
        if (p + step - 1) & 0xfff < step {
            w.settle();
        }
        let c = next(env, &mut p);
        if c == 0 {
            return Ok(());
        }
        if c != u32::from(b'%') {
            w.unit(C::from_u32(c));
            continue;
        }
        if w.count > w.out.room() {
            return Ok(());
        }
        let start = p;
        // The position of a `_p` specification.
        let index = if positional.is_some() { position::<C, E>(env, &mut p) } else { None };
        // Flags.
        let mut flags = Flags::default();
        let mut c = next(env, &mut p);
        loop {
            match c as u8 {
                b'-' if c < 0x80 => flags.left = true,
                b'+' if c < 0x80 => flags.plus = true,
                b' ' if c < 0x80 => flags.space = true,
                b'#' if c < 0x80 => flags.hash = true,
                b'0' if c < 0x80 => flags.zero = true,
                _ => break,
            }
            c = next(env, &mut p);
        }
        // Width.
        let mut width = 0usize;
        if c == u32::from(b'*') {
            if let Some(slots) = positional
                && let Some(k) = position::<C, E>(env, &mut p)
            {
                env.seek(slots[k - 1].into());
            }
            let v = env.arg() as i32;
            if v < 0 {
                flags.left = true;
            }
            width = v.unsigned_abs() as usize;
            c = next(env, &mut p);
        } else {
            while (u32::from(b'0')..=u32::from(b'9')).contains(&c) {
                width = width.saturating_mul(10).saturating_add((c - u32::from(b'0')) as usize);
                c = next(env, &mut p);
            }
            if c == u32::from(b'$') && !cfg.lenient {
                // Positional parameters are for the `_p` functions only.
                return Err(Error::Invalid);
            }
        }
        // Precision.
        let mut prec: Option<usize> = None;
        if c == u32::from(b'.') {
            c = next(env, &mut p);
            if c == u32::from(b'*') {
                if let Some(slots) = positional
                    && let Some(k) = position::<C, E>(env, &mut p)
                {
                    env.seek(slots[k - 1].into());
                }
                let v = env.arg() as i32;
                prec = if v < 0 { None } else { Some(v as usize) };
                c = next(env, &mut p);
            } else {
                let mut v = 0usize;
                while (u32::from(b'0')..=u32::from(b'9')).contains(&c) {
                    v = v.saturating_mul(10).saturating_add((c - u32::from(b'0')) as usize);
                    c = next(env, &mut p);
                }
                prec = Some(v);
            }
        }
        // Size.
        let mut size = Size::Default;
        let peek = |env: &E, p: u64, k: u64| -> u32 {
            let a = p + k * step;
            if C::WIDE { u32::from(env.unit(a)) } else { u32::from(env.byte(a)) }
        };
        if cfg.msvcrt && c > u32::from(b'9') && !matches!(u8::try_from(c), Ok(b'd' | b's' | b'u' | b'x' | b'c')) {
            // Not for the usual conversions, which it would give back.
            (size, c) =
                msvcrt_size(c, step, &mut p, |a| if C::WIDE { u32::from(env.unit(a)) } else { u32::from(env.byte(a)) });
        } else {
            let integer = |c: u32| matches!(u8::try_from(c), Ok(b'd' | b'i' | b'o' | b'u' | b'x' | b'X'));
            if cfg.t_size && c == u32::from(b'I') {
                // No further than the format's end.
                let sized = match u8::try_from(peek(env, p, 0)) {
                    Ok(b'6') => peek(env, p, 1) == u32::from(b'4'),
                    Ok(b'3') => peek(env, p, 1) == u32::from(b'2'),
                    _ => integer(peek(env, p, 0)),
                };
                if !sized {
                    c = next(env, &mut p);
                }
            }
            match u8::try_from(c).unwrap_or(0) {
                b'h' => {
                    size = Size::Short;
                    c = next(env, &mut p);
                    if c == u32::from(b'h') {
                        size = Size::Char;
                        c = next(env, &mut p);
                    }
                }
                b'l' => {
                    size = Size::Long;
                    c = next(env, &mut p);
                    if c == u32::from(b'l') {
                        size = Size::LongLong;
                        c = next(env, &mut p);
                    }
                }
                b'L' => {
                    size = Size::LongDouble;
                    c = next(env, &mut p);
                }
                b'w' => {
                    size = Size::Wide;
                    c = next(env, &mut p);
                }
                b'j' | b'z' | b't' => {
                    // `intmax_t` has 64 bits on x86 too.
                    size = if c == u32::from(b'j') { Size::LongLong } else { Size::Ptr };
                    c = next(env, &mut p);
                }
                b'T' if cfg.t_size => {
                    size = Size::Same;
                    c = next(env, &mut p);
                }
                b'I' => {
                    let (a, b) = (peek(env, p, 0), peek(env, p, 1));
                    if a == u32::from(b'6') && b == u32::from(b'4') {
                        size = Size::LongLong;
                        p += 2 * step;
                    } else if a == u32::from(b'3') && b == u32::from(b'2') {
                        size = Size::Long;
                        p += 2 * step;
                    } else {
                        size = Size::Ptr;
                    }
                    c = next(env, &mut p);
                }
                _ => {}
            }
            if cfg.t_size {
                let prefix =
                    matches!(u8::try_from(c), Ok(b'h' | b'l' | b'L' | b'w' | b'j' | b'z' | b't' | b'T' | b'I'));
                let text = matches!(size, Size::LongDouble | Size::Wide | Size::Same);
                if size != Size::Default && prefix || text && integer(c) || c == u32::from(b'N') {
                    return Err(Error::Invalid);
                }
            }
        }
        if c == 0 || c >= 0x80 {
            if !cfg.lenient {
                return Err(Error::Invalid);
            }
            if c == 0 {
                return Ok(());
            }
            w.unit(C::from_u32(c));
            continue;
        }
        let conv = c as u8;
        // `T` goes with `s` and `c` only (D864).
        if size == Size::Same && !matches!(conv, b's' | b'c') {
            return Err(Error::Invalid);
        }
        if let (Some(n), Some(slots)) = (index, positional) {
            env.seek(slots[n - 1].into());
        }
        match conv {
            // Nothing may stand between the two for the CRTs' `_s` and `_p` functions (native
            // runs C18 and C19).
            b'%' if (cfg.t_size || cfg.msvcrt) && !cfg.lenient && p != start + step => return Err(Error::Invalid),
            b'%' => w.unit(C::from_u32(u32::from(b'%'))),
            b'd' | b'i' | b'u' | b'o' | b'x' | b'X' | b'p' => {
                // `0X` before a pointer is msvcrt's alone.
                flags.hash &= conv != b'p' || cfg.msvcrt;
                integer(w, env, conv, flags, width, prec, size)?;
            }
            b'c' | b'C' => {
                let v = env.arg();
                let wide = is_wide::<C>(conv == b'C', size, cfg);
                // A character is a string of one, read from a local copy.
                let one = CharEnv { inner: env, value: v };
                let src = Src { addr: 0, wide, counted: Some(1) };
                let len = match walk::<C, _>(&one, src, usize::MAX, |_| {}) {
                    Err(Error::Encoding) if env.left_out() => continue,
                    len => len?,
                };
                padded(w, flags, width, &[], len, |w| walk::<C, _>(&one, src, usize::MAX, |u| w.text(u)).map(|_| ()))?;
            }
            b's' | b'S' | b'Z' => {
                w.settle();
                let addr = env.arg();
                let wide = is_wide::<C>(conv == b'S', size, cfg);
                let limit = prec.unwrap_or(usize::MAX);
                let mut src = Src { addr, wide, counted: None };
                if conv == b'Z' && addr != 0 {
                    // ANSI_STRING / UNICODE_STRING: Length in bytes, then the buffer.
                    let bytes = usize::from(u16::from(env.byte(addr)) | (u16::from(env.byte(addr + 1)) << 8));
                    let mut buf = 0u64;
                    let ptr = pointer_size::<E>() as u64;
                    for k in 0..ptr {
                        buf |= u64::from(env.byte(addr + ptr + k)) << (8 * k);
                    }
                    src = Src { addr: buf, wide, counted: Some(if wide { bytes / 2 } else { bytes }) };
                }
                if src.addr == 0 {
                    let null = b"(null)";
                    let n = null.len().min(limit);
                    padded(w, flags, width, &[], n, |w| {
                        w.ascii(&null[..n]);
                        Ok(())
                    })?;
                } else if E::COUNTS_UNITS && wide && !C::WIDE {
                    let ends = |i: usize| match src.counted {
                        Some(end) => i >= end,
                        None => env.unit(src.addr + 2 * i as u64) == 0,
                    };
                    let len = (0..limit).find(|&i| ends(i)).unwrap_or(limit);
                    let src = Src { counted: Some(len), ..src };
                    padded(w, flags, width, &[], len, |w| {
                        walk::<C, _>(env, src, usize::MAX, |u| w.text(u)).map(|_| ())
                    })?;
                } else {
                    let len = match walk::<C, _>(env, src, limit, |_| {}) {
                        Err(Error::Encoding) if cfg.msvcrt => {
                            // What comes before the character is written.
                            return walk::<C, _>(env, src, limit, |u| w.text(u)).map(|_| ());
                        }
                        len => len?,
                    };
                    padded(w, flags, width, &[], len, |w| walk::<C, _>(env, src, limit, |u| w.text(u)).map(|_| ()))?;
                }
            }
            b'e' | b'E' | b'f' | b'F' | b'g' | b'G' | b'a' | b'A' => {
                floating(w, env.arg64(), conv, flags, width, prec, cfg)?;
            }
            b'n' => {
                if !cfg.count_output {
                    return Err(Error::Invalid);
                }
                let addr = env.arg();
                let n = match size {
                    Size::Char => 1,
                    Size::Short => 2,
                    Size::LongLong => 8,
                    Size::Ptr => pointer_size::<E>(),
                    _ => 4,
                };
                env.store(addr, w.count as u64, n);
            }
            // Learn, "Format specification syntax": such a character is copied.
            _ if cfg.lenient => w.unit(C::from_u32(c)),
            // So are the ones that would have been a size, by msvcrt's `_s` functions too (native
            // run C18).
            b'I' | b'z' | b't' if cfg.msvcrt => w.unit(C::from_u32(c)),
            _ => return Err(Error::Invalid),
        }
    }
}

/// msvcrt.dll's size prefixes from the unit `c`, with `*p` at the one after
/// it, which `at` reads: the size, and the unit they end at.
///
/// Learn's "Visual C++ change history 2003 - 2015" describes the C runtimes
/// before 2015: prefixes repeat and the last one counts (but its `%hlhlhld` is
/// `%hd`, not `%d`: native run 52106714478), and `F` and `N` are prefixes (far and near), without an effect
/// now. Native run r1 (51923981536) has the rest: `j` is a prefix before
/// anything, `z` and `t` are characters without a meaning unless an integer
/// conversion follows, and `hh` is `h`. That `I` is like `z` is inferred.
fn msvcrt_size(mut c: u32, step: u64, p: &mut u64, at: impl Fn(u64) -> u32) -> (Size, u32) {
    let integer = |c: u32| matches!(u8::try_from(c), Ok(b'd' | b'i' | b'o' | b'u' | b'x' | b'X'));
    let mut size = Size::Default;
    // An `h` anywhere makes an integer short, whatever `l` follows (`%hlhlhld`:
    // native run 52106714478, D1418).
    let mut short = false;
    loop {
        // Nothing is read past a format's end.
        let next = if c == 0 { 0 } else { at(*p) };
        match u8::try_from(c).unwrap_or(0) {
            b'h' => (size, short) = (Size::Short, true),
            b'l' if next == u32::from(b'l') => {
                size = Size::LongLong;
                *p += step;
            }
            b'l' => size = Size::Long,
            b'L' => size = Size::LongDouble,
            b'w' => size = Size::Wide,
            b'F' | b'N' => {}
            b'I' if next == u32::from(b'6') && at(*p + step) == u32::from(b'4') => {
                size = Size::LongLong;
                *p += 2 * step;
            }
            b'I' if next == u32::from(b'3') && at(*p + step) == u32::from(b'2') => {
                size = Size::Long;
                *p += 2 * step;
            }
            // `intmax_t` has 64 bits on x86 too.
            b'j' => size = Size::LongLong,
            b'I' | b'z' | b't' if integer(next) => size = Size::Ptr,
            _ if short && size == Size::Long && integer(c) => return (Size::Short, c),
            _ => return (size, c),
        }
        c = at(*p);
        *p += step;
    }
}

/// The size of the caller's pointers and `size_t`.
const fn pointer_size<E: Env>() -> usize {
    if E::X86 { 4 } else { 8 }
}

/// Whether a `%c`/`%s` argument is wide. `upper` is `%C`/`%S`, which
/// mean the other width; `T` is the format string's width whatever the
/// options (D864).
fn is_wide<C: Unit>(upper: bool, size: Size, cfg: &Config) -> bool {
    match size {
        Size::Short => false,
        Size::Long | Size::Wide => true,
        Size::Same => C::WIDE,
        _ => {
            let natural = C::WIDE && cfg.options & LEGACY_WIDE_SPECIFIERS != 0;
            natural != upper
        }
    }
}

/// An [`Env`] whose memory is one character, `value`, at address 0.
struct CharEnv<'a, E: Env> {
    inner: &'a E,
    value: u64,
}

impl<E: Env> Env for CharEnv<'_, E> {
    fn arg(&mut self) -> u64 {
        0
    }
    fn byte(&self, _addr: u64) -> u8 {
        self.value as u8
    }
    fn unit(&self, _addr: u64) -> u16 {
        self.value as u16
    }
    fn store(&mut self, _addr: u64, _value: u64, _size: usize) {}
    fn mb_to_wide(&self, bytes: &[u8]) -> Option<([u16; 2], usize, usize)> {
        self.inner.mb_to_wide(bytes)
    }
    fn wide_to_mb(&self, c: u32) -> Option<([u8; 4], usize)> {
        self.inner.wide_to_mb(c)
    }
}

fn integer<C: Unit, E: Env, O: Out<C>>(
    w: &mut W<'_, C, O>,
    env: &mut E,
    conv: u8,
    mut flags: Flags,
    width: usize,
    prec: Option<usize>,
    size: Size,
) -> Result<(), Error> {
    let raw = if size == Size::LongLong && conv != b'p' { env.arg64() } else { env.arg() };
    // `size_t` has 32 bits on x86.
    let size = if E::X86 && size == Size::Ptr { Size::Long } else { size };
    let signed = matches!(conv, b'd' | b'i');
    let (neg, mag) = if conv == b'p' {
        (false, raw)
    } else if signed {
        let v: i64 = match size {
            Size::Char => i64::from(raw as i8),
            Size::Short => i64::from(raw as i16),
            Size::LongLong | Size::Ptr => raw as i64,
            _ => i64::from(raw as i32),
        };
        (v < 0, v.unsigned_abs())
    } else {
        let v: u64 = match size {
            Size::Char => u64::from(raw as u8),
            Size::Short => u64::from(raw as u16),
            Size::LongLong | Size::Ptr => raw,
            _ => u64::from(raw as u32),
        };
        (false, v)
    };
    let (base, upper) = match conv {
        b'o' => (8, false),
        b'x' => (16, false),
        b'X' | b'p' => (16, true),
        _ => (10, false),
    };
    let mut buf = [0u8; 24];
    let n = digits_of(mag, base, upper, &mut buf);
    let mut min_digits = if conv == b'p' { 2 * pointer_size::<E>() } else { prec.unwrap_or(1) };
    if prec.is_some() && conv != b'p' {
        flags.zero = false;
    }
    if conv == b'o' && flags.hash && min_digits <= n {
        min_digits = n + 1;
    }
    let mut prefix = [0u8; 3];
    let mut plen = 0;
    if signed {
        if neg {
            prefix[0] = b'-';
            plen = 1;
        } else if flags.plus {
            prefix[0] = b'+';
            plen = 1;
        } else if flags.space {
            prefix[0] = b' ';
            plen = 1;
        }
    }
    if flags.hash && ((mag != 0 && (conv == b'x' || conv == b'X')) || conv == b'p') {
        prefix[plen] = b'0';
        prefix[plen + 1] = if conv == b'p' { b'X' } else { conv };
        plen += 2;
    }
    let zeros = min_digits.saturating_sub(n);
    padded(w, flags, width, &prefix[..plen], zeros + n, |w| {
        w.repeat(b'0', zeros);
        w.ascii(&buf[24 - n..]);
        Ok(())
    })
}

fn floating<C: Unit, O: Out<C>>(
    w: &mut W<'_, C, O>,
    bits: u64,
    conv: u8,
    flags: Flags,
    width: usize,
    prec: Option<usize>,
    cfg: &Config,
) -> Result<(), Error> {
    let neg = bits >> 63 != 0;
    let upper = conv.is_ascii_uppercase();
    let mut prefix = [0u8; 3];
    let mut plen = 0;
    if neg {
        prefix[0] = b'-';
        plen = 1;
    } else if flags.plus {
        prefix[0] = b'+';
        plen = 1;
    } else if flags.space {
        prefix[0] = b' ';
        plen = 1;
    }
    // msvcrt fills with zeros in front of the `0x` too (native run C24).
    let sign = if cfg.msvcrt { plen } else { prefix.len() };
    let x = f64::from_bits(bits & !(1u64 << 63));
    let style = Style {
        hash: flags.hash,
        upper,
        three_digit_exponent: cfg.options & LEGACY_THREE_DIGIT_EXPONENTS != 0,
        rounding: cfg.rounding(),
        digits: if cfg.msvcrt { float::OLD_DIGITS } else { usize::MAX },
    };
    let prec = if cfg.msvcrt && conv.eq_ignore_ascii_case(&b'a') { Some(prec.unwrap_or(6)) } else { prec };
    if !x.is_finite() && cfg.options & LEGACY_MSVCRT_COMPATIBILITY != 0 {
        let lower = conv.to_ascii_lowercase();
        if lower == b'a' {
            prefix[plen] = b'0';
            prefix[plen + 1] = if upper { b'X' } else { b'x' };
            plen += 2;
        }
        let body = float::legacy_nonfinite(bits, lower, prec, style);
        let (sign, base) = prefix[..plen].split_at(sign.min(plen));
        return padded(w, flags, width, sign, base.len() + body.len(), |w| {
            w.ascii(base);
            w.ascii(body.head());
            w.repeat(b'0', body.zeros);
            w.ascii(body.tail());
            Ok(())
        });
    }
    if !x.is_finite() {
        // Spaces only (native run C26).
        let flags = Flags { zero: false, ..flags };
        let s = float::nonfinite(bits, upper);
        return padded(w, flags, width, &prefix[..plen], s.len(), |w| {
            w.ascii(s.as_bytes());
            Ok(())
        });
    }
    let body: Body = match conv.to_ascii_lowercase() {
        b'f' => float::fixed(x, neg, prec.unwrap_or(6), style),
        b'e' => float::exp(x, neg, prec.unwrap_or(6), style),
        b'g' => float::general(x, neg, prec.unwrap_or(6), style),
        _ => {
            prefix[plen] = b'0';
            prefix[plen + 1] = if upper { b'X' } else { b'x' };
            plen += 2;
            if cfg.msvcrt { float::old_hex(bits, prec, style) } else { float::hex(bits, prec, style) }
        }
    };
    let (sign, base) = prefix[..plen].split_at(sign.min(plen));
    padded(w, flags, width, sign, base.len() + body.len(), |w| {
        w.ascii(base);
        w.ascii(body.head());
        w.repeat(b'0', body.zeros);
        w.ascii(body.tail());
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;
    use std::vec;
    use std::vec::Vec;

    /// Guest memory at address 0x1000 onwards, arguments as slots.
    struct Mem {
        mem: Vec<u8>,
        args: Vec<u64>,
        next: usize,
        left_out: core::cell::Cell<usize>,
    }

    const BASE: u64 = 0x1000;

    impl Mem {
        fn new() -> Mem {
            Mem { mem: Vec::new(), args: Vec::new(), next: 0, left_out: Default::default() }
        }
        fn str8(&mut self, s: &str) -> u64 {
            let a = BASE + self.mem.len() as u64;
            self.mem.extend_from_slice(s.as_bytes());
            self.mem.push(0);
            a
        }
        fn str16(&mut self, s: &str) -> u64 {
            // Odd address: guest buffers may be unaligned.
            self.mem.push(0xee);
            let a = BASE + self.mem.len() as u64;
            for u in s.encode_utf16().chain([0]) {
                self.mem.extend_from_slice(&u.to_le_bytes());
            }
            a
        }
    }

    impl Env for Mem {
        const COUNTS_UNITS: bool = true;
        fn arg(&mut self) -> u64 {
            self.next += 1;
            self.args[self.next - 1]
        }
        fn byte(&self, addr: u64) -> u8 {
            self.mem[(addr - BASE) as usize]
        }
        fn unit(&self, addr: u64) -> u16 {
            u16::from(self.byte(addr)) | (u16::from(self.byte(addr + 1)) << 8)
        }
        fn store(&mut self, addr: u64, value: u64, size: usize) {
            let off = (addr - BASE) as usize;
            self.mem[off..off + size].copy_from_slice(&value.to_le_bytes()[..size]);
        }
        // The "C" locale of these tests: Latin-1.
        fn mb_to_wide(&self, bytes: &[u8]) -> Option<([u16; 2], usize, usize)> {
            Some(([u16::from(bytes[0]), 0], 1, 1))
        }
        fn wide_to_mb(&self, c: u32) -> Option<([u8; 4], usize)> {
            if c < 0x100 { Some(([c as u8, 0, 0, 0], 1)) } else { None }
        }
        fn left_out(&self) -> bool {
            self.left_out.set(self.left_out.get() + 1);
            true
        }
        fn seek(&mut self, slot: usize) {
            self.next = slot;
        }
    }

    impl<C: Unit> Out<C> for Vec<C> {
        fn put(&mut self, s: &[C]) {
            self.extend_from_slice(s);
        }
    }

    const CFG: Config = Config {
        options: 0x24,
        mxcsr: 0x1f80,
        count_output: false,
        msvcrt: false,
        lenient: false,
        positional: false,
        t_size: true,
    };

    enum A<'a> {
        I(i64),
        F(f64),
        S(&'a str),
        W(&'a str),
    }

    fn run8(fmt: &str, args: &[A<'_>], cfg: Config) -> Result<String, Error> {
        let mut m = Mem::new();
        let f = m.str8(fmt);
        for a in args {
            let v = match a {
                A::I(v) => *v as u64,
                A::F(v) => v.to_bits(),
                A::S(s) => m.str8(s),
                A::W(s) => m.str16(s),
            };
            m.args.push(v);
        }
        let mut out: Vec<u8> = Vec::new();
        let n = format(f, &mut m, &mut out, &cfg)?;
        assert_eq!(n, out.len());
        Ok(String::from_utf8(out).unwrap())
    }

    fn p(fmt: &str, args: &[A<'_>]) -> String {
        run8(fmt, args, CFG).unwrap()
    }

    fn wp(fmt: &str, args: &[A<'_>], options: u64) -> String {
        let mut m = Mem::new();
        let f = m.str16(fmt);
        for a in args {
            let v = match a {
                A::I(v) => *v as u64,
                A::F(v) => v.to_bits(),
                A::S(s) => m.str8(s),
                A::W(s) => m.str16(s),
            };
            m.args.push(v);
        }
        let mut out: Vec<u16> = Vec::new();
        format(f, &mut m, &mut out, &Config { options, ..CFG }).unwrap();
        String::from_utf16(&out).unwrap()
    }

    /// Output that has what is written to it at once, and memory that ends.
    struct AtOnce(std::rc::Rc<core::cell::RefCell<Vec<u8>>>);

    impl Out<u8> for AtOnce {
        fn put(&mut self, s: &[u8]) {
            self.0.borrow_mut().extend_from_slice(s);
        }
        fn at_once(&self) -> bool {
            true
        }
    }

    /// Native runs E4 and E5.
    #[test]
    fn what_comes_before_a_fault_is_written() {
        for (format, want) in [("ab%s", "ab"), ("ab%5d%12s", "ab    7"), ("%5d%-12ls", "    7")] {
            let mut m = Mem::new();
            let f = m.str8(format);
            m.args = vec![7; 2];
            m.args[format.matches('d').count()] = 0x9_0000;
            let out = AtOnce(Default::default());
            let (seen, mut out) = (out.0.clone(), out);
            let run = std::panic::AssertUnwindSafe(|| format_of(f, &mut m, &mut out));
            assert!(std::panic::catch_unwind(run).is_err());
            assert_eq!(seen.borrow().as_slice(), want.as_bytes(), "{format}");
        }
        // The format itself ends with the memory, and its last page has nothing.
        let mut m = Mem::new();
        m.mem = vec![b'x'; 0x1000];
        let out = AtOnce(Default::default());
        let (seen, mut out) = (out.0.clone(), out);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| format_of(BASE + 0xffa, &mut m, &mut out)))
                .is_err()
        );
        assert_eq!(seen.borrow().as_slice(), b"xxxxxx");
    }

    fn format_of(f: u64, m: &mut Mem, out: &mut AtOnce) -> Result<usize, Error> {
        format(f, m, out, &CFG)
    }

    #[test]
    fn integers() {
        use A::I;
        assert_eq!(
            p("%d|%5d|%-5d|%05d|%+d|% d", &[I(42), I(42), I(42), I(-42), I(42), I(42)]),
            "42|   42|42   |-0042|+42| 42"
        );
        assert_eq!(p("%.3d|%8.3d|%08.3d|%.0d|", &[I(7), I(-7), I(7), I(0)]), "007|    -007|     007||");
        assert_eq!(p("%x|%X|%#x|%#o|%o|%#x", &[I(255), I(255), I(255), I(8), I(8), I(0)]), "ff|FF|0xff|010|10|0");
        assert_eq!(p("%u|%ld|%lu", &[I(-1), I(0x1_0000_0005), I(-1)]), "4294967295|5|4294967295");
        assert_eq!(
            p("%lld|%I64d|%I32d|%Id|%zu|%hd|%hhd", &[I(-1), I(i64::MIN), I(-1), I(-2), I(3), I(65537), I(255)]),
            "-1|-9223372036854775808|-1|-2|3|1|-1"
        );
        assert_eq!(p("%p", &[I(0xabcdef)]), "0000000000ABCDEF");
        assert_eq!(p("%*d|%-*d|%.*d", &[I(4), I(1), I(-4), I(2), I(3), I(5)]), "   1|2   |005");
        assert_eq!(p("100%%", &[]), "100%");
    }

    #[test]
    fn strings_and_characters() {
        use A::{I, S, W};
        assert_eq!(
            p("[%s][%6s][%-6s][%.2s][%05s]", &[S("abc"), S("abc"), S("abc"), S("abc"), S("ab")]),
            "[abc][   abc][abc   ][ab][000ab]"
        );
        assert_eq!(p("[%s]", &[I(0)]), "[(null)]");
        assert_eq!(p("[%ls][%S][%hs][%ws]", &[W("wide"), W("w2"), S("n"), W("x")]), "[wide][w2][n][x]");
        assert_eq!(
            p("%c%c%3c%lc", &[I(b'a' as i64), I(0x100 + b'b' as i64), I(b'c' as i64), I(b'd' as i64)]),
            "ab  cd"
        );
        assert_eq!(run8("%ls", &[W("\u{263a}")], CFG), Err(Error::Encoding));
    }

    #[test]
    fn wide_output_and_legacy_specifiers() {
        use A::{S, W};
        // mingw's default options include LEGACY_WIDE_SPECIFIERS: %s is wide.
        assert_eq!(wp("<%s|%S|%hs|%ls>", &[W("a"), S("b"), S("c"), W("d")], 0x24), "<a|b|c|d>");
        // Standard behaviour: %s is narrow in the wide functions too.
        assert_eq!(wp("<%s|%S>", &[S("a"), W("b")], 0x20), "<a|b>");
        assert_eq!(wp("%d \u{263a}", &[A::I(5)], 0x24), "5 \u{263a}");
    }

    #[test]
    fn floats() {
        use A::F;
        assert_eq!(
            p("%f|%.2f|%10.3f|%-10.1f|%+.0f|%010.2f", &[F(1.5), F(0.125), F(2.34567), F(2.5), F(2.5), F(-2.34567)]),
            "1.500000|0.12|     2.346|2.5       |+2|-000002.35"
        );
        assert_eq!(
            p("%e|%E|%g|%G|%#g", &[F(12345.678), F(0.000123), F(1e-5), F(1e20), F(1.0)]),
            "1.234568e+04|1.230000E-04|1e-05|1E+20|1.00000"
        );
        assert_eq!(p("%a|%A|%.1a", &[F(1.0), F(-0.5), F(1.0)]), "0x1.0000000000000p+0|-0X1.0000000000000P-1|0x1.0p+0");
        assert_eq!(
            p("%f|%f|%F|%5.1f|%e", &[F(f64::INFINITY), F(-f64::INFINITY), F(f64::NAN), F(f64::INFINITY), F(-0.0)]),
            "inf|-inf|NAN|  inf|-0.000000e+00"
        );
        assert_eq!(p("%f", &[F(f64::from_bits(0xfff8_0000_0000_0000))]), "-nan(ind)");
        assert_eq!(p("%Lf", &[F(0.5)]), "0.500000");
    }

    #[test]
    fn rounding_follows_the_options() {
        use A::F;
        let legacy = Config { options: 0, ..CFG };
        assert_eq!(run8("%.0f %.0f %.2f", &[F(0.5), F(2.5), F(0.125)], legacy).unwrap(), "1 3 0.13");
        assert_eq!(p("%.0f %.0f %.2f", &[F(0.5), F(2.5), F(0.125)]), "0 2 0.12");
        // MXCSR round-up mode under STANDARD_ROUNDING.
        let up = Config { mxcsr: 0x1f80 | (2 << 13), ..CFG };
        assert_eq!(run8("%.1f %.1f", &[F(0.11), F(-0.11)], up).unwrap(), "0.2 -0.1");
        let three = Config { options: 0x24 | LEGACY_THREE_DIGIT_EXPONENTS, ..CFG };
        assert_eq!(run8("%e", &[F(1.0)], three).unwrap(), "1.000000e+000");
    }

    #[test]
    fn msvcrt_spells_infinity_and_nan_as_numbers() {
        use A::F;
        let msvcrt = Config { options: LEGACY_MSVCRT_COMPATIBILITY | LEGACY_THREE_DIGIT_EXPONENTS, ..CFG };
        let ind = f64::from_bits(0xfff8_0000_0000_0000);
        let inf = f64::INFINITY;
        let args = [F(inf), F(-inf), F(inf), F(ind), F(inf), F(inf), F(inf), F(inf), F(inf), F(f64::NAN)];
        assert_eq!(
            run8("%f|%f|%e|%g|%.2f|%10f|%-9f|%+f|%010f|%E", &args, msvcrt).unwrap(),
            "1.#INF00|-1.#INF00|1.#INF00e+000|-1.#IND|1.#J|  1.#INF00|1.#INF00 |+1.#INF00|001.#INF00|1.#QNAN0E+000"
        );
        assert_eq!(run8("%a", &[F(inf)], msvcrt).unwrap(), "0x1.#INF000000000p+0");
        // Finite values are unchanged, and the bit is ignored without it.
        assert_eq!(run8("%f|%e", &[F(1.5), F(1.0)], msvcrt).unwrap(), "1.500000|1.000000e+000");
        assert_eq!(p("%f", &[F(inf)]), "inf");
    }

    #[test]
    fn msvcrt_s_format_language() {
        use A::{F, I, S};
        let cfg = Config {
            options: LEGACY_MSVCRT_COMPATIBILITY | LEGACY_THREE_DIGIT_EXPONENTS,
            msvcrt: true,
            lenient: true,
            t_size: false,
            ..CFG
        };
        let r = |fmt: &str, args: &[A<'_>]| run8(fmt, args, cfg).unwrap();
        // `hh` is `h`, and prefixes repeat, but an `h` stays (run 52106714478).
        assert_eq!(r("%hhx|%hhd|%hlhlhld", &[I(0x1ff), I(70000), I(70000)]), "1ff|4464|4464");
        assert_eq!(p("%hhx", &[I(0x1ff)]), "ff");
        assert_eq!(r("%I64d|%I32d|%Id|%jd|%zu|%lld", &[I(1 << 40), I(1 << 40), I(-2), I(-3), I(4), I(-5)]), {
            "1099511627776|0|-2|-3|4|-5"
        });
        // Far and near: `%Fp` and `%Ns` in Learn's words, and `%F` alone.
        assert_eq!(r("%Fp|%Ns|%F|%N|%d", &[I(1), S("a"), I(7)]), "0000000000000001|a|||7");
        // No meaning: the character is copied, its flags and sizes are not,
        // and no argument is taken.
        assert_eq!(r("%k|%5k|%-05y|%hq|%d", &[I(7)]), "k|k|y|q|7");
        assert_eq!(r("%I0d|%Iq|%I|%z|%jq|%1$d|%b", &[]), "I0d|Iq|I|z|q|$d|b");
        assert_eq!(r("[%j] %d %d", &[I(41), I(42)]), "[] 41 42");
        assert_eq!(r("%.2a|%.0a|%.0a", &[F(1.999), F(1.5), F(-1.999)]), "0x2.00p+0|0x1p+0|-0x2p+0");
        // A dropped 8 does not round, zeros come before the `0x`, and the 17 digits there are
        // round once more (run C24).
        assert_eq!(r("%.1a|%012.0A", &[F(1.03125 + 1.0 / 64.0), F(-1.0)]), "0x1.1p+0|-000000X1P+0");
        assert_eq!(r("%.1a", &[F(1.0 + 143.0 / 4096.0)]), "0x1.0p+0");
        assert_eq!(r("%.15E", &[F(f64::from_bits(0x1162_06ea_7837_420b))]), "6.087753697439500E-225");
        assert_eq!(r("%Ts|%P", &[]), "Ts|P");
        // The end of the format ends the output.
        for f in ["ab%", "ab%5", "ab%h", "ab%I64", "ab%w"] {
            assert_eq!(r(f, &[]), "ab", "{f}");
        }
        assert_eq!(r("%#p|%#5p", &[I(0x39), I(0)]), "0X0000000000000039|0X0000000000000000");
        assert_eq!(p("%#p", &[I(0x39)]), "0000000000000039");
        assert_eq!(
            r("%.20f|%a|%.8a", &[F(0.1), F(1.0), F(1.0)]),
            "0.10000000000000001000|0x1.000000p+0|0x1.00000000p+0"
        );
        // The functions that check the format.
        let strict = Config { lenient: false, ..cfg };
        for f in ["%k", "%F", "%", "%h", "%1$d", "%\u{e9}", "%5%", "%-%", "%.3%", "%h%"] {
            assert_eq!(run8(f, &[I(1)], strict), Err(Error::Invalid), "{f}");
        }
        // Sizes that nothing follows are text there too (run C18).
        assert_eq!(run8("%I6 %I3 %Ild %zs %ts %I", &[], strict).unwrap(), "I6 I3 Ild zs ts I");
    }

    /// Native run r1 (51923981536), section `printf-text`.
    #[test]
    fn msvcrt_and_characters_the_code_page_lacks() {
        let cfg = Config { options: LEGACY_MSVCRT_COMPATIBILITY, msvcrt: true, lenient: true, t_size: false, ..CFG };
        let mut m = Mem::new();
        let f = m.str8("%ls!");
        let s = m.str16("a\u{436}b");
        m.args.push(s);
        let mut out: Vec<u8> = Vec::new();
        assert_eq!(format(f, &mut m, &mut out, &cfg), Err(Error::Encoding));
        assert_eq!(out, b"a");
        let mut m = Mem::new();
        let f = m.str8("%lc!");
        m.args.push(0x436);
        let mut out: Vec<u8> = Vec::new();
        assert_eq!(format(f, &mut m, &mut out, &cfg), Ok(1));
        assert_eq!((&out[..], m.left_out.get()), (&b"!"[..], 1));
        // Native run C15: UCRT's too; its `%ls` ends the call (D106).
        assert_eq!(run8("%lc!", &[A::I(0x436)], CFG), Ok("!".into()));
        assert_eq!(run8("%ls!", &[A::W("\u{436}")], CFG), Err(Error::Encoding));
        // Native run C16: no padding of a character that is left out, a string's before
        // what comes before the character, and nothing past the precision is looked at.
        for cfg in [cfg, CFG] {
            assert_eq!(run8("<%5lc>", &[A::I(0x436)], cfg), Ok("<>".into()));
            assert_eq!(run8("<%-5lc>", &[A::I(0x436)], cfg), Ok("<>".into()));
            assert_eq!(run8("<%.1ls>", &[A::W("x\u{436}y")], cfg), Ok("<x>".into()));
            let mut m = Mem::new();
            let f = m.str8("<%5ls>");
            let s = m.str16("x\u{436}y");
            m.args.push(s);
            let mut out: Vec<u8> = Vec::new();
            assert_eq!(format(f, &mut m, &mut out, &cfg), Err(Error::Encoding));
            assert_eq!(out, b"<  x");
        }
    }

    #[test]
    fn count_output_and_invalid_specifications() {
        use A::I;
        assert_eq!(run8("%y", &[], CFG), Err(Error::Invalid));
        assert_eq!(run8("%", &[], CFG), Err(Error::Invalid));
        assert_eq!(run8("%1$d", &[I(1)], CFG), Err(Error::Invalid));
        assert_eq!(run8("ab%n", &[I(0)], CFG), Err(Error::Invalid));
        let mut m = Mem::new();
        let target = m.str8("xxxx");
        let f = m.str8("abc%n");
        m.args.push(target);
        let mut out: Vec<u8> = Vec::new();
        format(f, &mut m, &mut out, &Config { count_output: true, ..CFG }).unwrap();
        assert_eq!(m.mem[..4], 3u32.to_le_bytes());
    }

    #[test]
    fn positional_parameters_follow_learn() {
        use A::{F, I, S};
        let pos = Config { positional: true, ..CFG };
        let r = |fmt: &str, args: &[A<'_>]| run8(fmt, args, pos);
        // Learn's "printf_p Positional Parameters" examples.
        assert_eq!(r("%1$s %2$s", &[S("November"), S("10")]).unwrap(), "November 10");
        assert_eq!(r("%2$s %1$s", &[S("November"), S("10")]).unwrap(), "10 November");
        assert_eq!(r("%1$d times %1$d is %2$d", &[I(10), I(100)]).unwrap(), "10 times 10 is 100");
        assert_eq!(r("%1$*2$s|", &[S("Hello"), I(10)]).unwrap(), "     Hello|");
        assert_eq!(r("%2$*1$s|", &[I(10), S("Hello")]).unwrap(), "     Hello|");
        let xs = [F(0.1), F(2.22), F(333.3333), I(2), I(3)];
        assert_eq!(r("%3$*5$f %2$.*4$f %1$*4$.*5$f", &xs).unwrap(), "333.333300 2.22 0.100");
        assert_eq!(r("%d %d %d", &[I(1), I(2), I(3)]).unwrap(), "1 2 3");
        assert_eq!(r("%3$d %1$d %2$d 100%%", &[I(1), I(2), I(3)]).unwrap(), "3 1 2 100%");
        assert_eq!(r("%1$-4d|%1$04x", &[I(26)]).unwrap(), "26  |001a");
        // Mixing, a gap, position 0 and a position past _ARGMAX are invalid.
        assert_eq!(r("%1$d %d", &[I(1), I(2)]), Err(Error::Invalid));
        assert_eq!(r("%1$*d", &[I(1), I(2)]), Err(Error::Invalid));
        assert_eq!(r("%2$d", &[I(1), I(2)]), Err(Error::Invalid));
        assert_eq!(r("%1$d %3$d", &[I(1), I(2), I(3)]), Err(Error::Invalid));
        assert_eq!(r("%0$d", &[I(1)]), Err(Error::Invalid));
        assert_eq!(r("%101$d", &[I(1)]), Err(Error::Invalid));
        assert_eq!(r("%1$", &[I(1)]), Err(Error::Invalid));
        // One argument is of one kind (native run C33).
        for (one, other) in
            [("d", "x"), ("d", "I32u"), ("c", "hc"), ("lc", "C"), ("s", "hs"), ("lld", "I64x"), ("f", "a")]
        {
            assert!(r(&std::format!("%1$.0{one}%1$.0{other}"), &[I(0)]).is_ok(), "{one} {other}");
        }
        for (one, other) in [
            ("d", "hd"),
            ("d", "c"),
            ("d", "s"),
            ("lld", "d"),
            ("Id", "lld"),
            ("p", "x"),
            ("s", "S"),
            ("c", "C"),
            ("f", "d"),
        ] {
            assert_eq!(r(&std::format!("%1$.0{one}%1$.0{other}"), &[I(0)]), Err(Error::Invalid), "{one} {other}");
        }
        assert_eq!(r("%2$*1$s%1$x", &[I(3), S("a")]).unwrap(), "  a3");
        assert_eq!(r("%2$*1$s%1$c", &[I(3), S("a")]), Err(Error::Invalid));
        let old = Config { msvcrt: true, ..pos };
        assert_eq!(run8("%2$*1$s%1$x", &[I(3), S("a")], old), Err(Error::Invalid));
        assert_eq!(run8("%2$*1$s%1$c", &[I(33), S("a")], old).unwrap().trim(), "a!");
        assert_eq!(run8("%1$lld%1$I64d", &[I(3)], old), Err(Error::Invalid));
        // Without the option, a position is invalid as before.
        assert_eq!(run8("%1$d", &[I(1)], CFG), Err(Error::Invalid));
    }

    #[test]
    fn counted_strings() {
        let mut m = Mem::new();
        let text = m.str8("hello");
        let s = BASE + m.mem.len() as u64;
        m.mem.extend_from_slice(&[4, 0, 6, 0, 0, 0, 0, 0]);
        m.mem.extend_from_slice(&text.to_le_bytes());
        let f = m.str8("[%Z]");
        m.args.push(s);
        let mut out: Vec<u8> = Vec::new();
        format(f, &mut m, &mut out, &CFG).unwrap();
        assert_eq!(out, b"[hell]");
    }

    #[test]
    fn t_takes_the_format_string_s_width() {
        use A::{I, S, W};
        // Narrow: `%Ts` and `%Tc` are narrow, with width, precision and `-`.
        assert_eq!(
            p(
                "[%Ts][%6Ts][%-6Ts|][%.2Ts][%Tc][%3Tc][%-3Tc|]",
                &[S("abc"), S("abc"), S("abc"), S("abc"), I(b'x' as i64), I(b'y' as i64), I(b'z' as i64)]
            ),
            "[abc][   abc][abc   |][ab][x][  y][z  |]"
        );
        assert_eq!(p("[%Ts]", &[I(0)]), "[(null)]");
        // Wide: wide whatever LEGACY_WIDE_SPECIFIERS says. MFC's own call
        // (options 4, D864).
        assert_eq!(wp("%TsMFC140%Ts.DLL", &[W(""), W("u")], 4), "MFC140u.DLL");
        assert_eq!(wp("[%6Ts][%-4.2Ts|][%Tc]", &[W("ab"), W("xyz"), I(0x263a)], 0x24), "[    ab][xy  |][\u{263a}]");
        assert_eq!(wp("[%Ts][%3Tc]", &[W("w"), I(b'q' as i64)], 0x20), "[w][  q]");
        // With positions too.
        let pos = Config { positional: true, ..CFG };
        assert_eq!(run8("%2$Ts %1$Ts", &[S("b"), S("a")], pos).unwrap(), "a b");
        // Only `s` and `c` take `T`; `S`, `C` and the rest are invalid.
        for f in ["%TS", "%TC", "%Td", "%TZ", "%Tn", "%T"] {
            assert_eq!(run8(f, &[S("a")], CFG), Err(Error::Invalid), "{f}");
        }
        // Without the option (msvcrt, ntdll) `T` is not a size.
        let off = Config { t_size: false, ..CFG };
        assert_eq!(run8("%Ts", &[S("a")], off), Err(Error::Invalid));
    }

    /// 32-bit code's `va_list`: 4-byte slots.
    struct Mem86 {
        m: Mem,
    }

    impl Env for Mem86 {
        const X86: bool = true;
        fn arg(&mut self) -> u64 {
            self.m.arg() & 0xffff_ffff
        }
        fn arg64(&mut self) -> u64 {
            self.arg() | self.arg() << 32
        }
        fn byte(&self, addr: u64) -> u8 {
            self.m.byte(addr)
        }
        fn unit(&self, addr: u64) -> u16 {
            self.m.unit(addr)
        }
        fn store(&mut self, addr: u64, value: u64, size: usize) {
            self.m.store(addr, value, size)
        }
        fn mb_to_wide(&self, bytes: &[u8]) -> Option<([u16; 2], usize, usize)> {
            self.m.mb_to_wide(bytes)
        }
        fn wide_to_mb(&self, c: u32) -> Option<([u8; 4], usize)> {
            self.m.wide_to_mb(c)
        }
        fn seek(&mut self, slot: usize) {
            self.m.seek(slot)
        }
    }

    fn p86(fmt: &str, slots: &[u32], cfg: Config) -> Result<String, Error> {
        let mut m = Mem::new();
        let f = m.str8(fmt);
        m.args = slots.iter().map(|&s| s.into()).collect();
        let mut out: Vec<u8> = Vec::new();
        format(f, &mut Mem86 { m }, &mut out, &cfg)?;
        Ok(String::from_utf8(out).unwrap())
    }

    /// D1150: on x86 a `long long` and a `double` take two slots, `size_t`
    /// and pointers one, by position too.
    #[test]
    fn a_32_bit_caller_s_arguments() {
        let (lo, hi) = ((-5i64) as u32, u32::MAX);
        let d = 1.5f64.to_bits();
        let half = [d as u32, (d >> 32) as u32];
        assert_eq!(p86("%lld %d", &[lo, hi, 7], CFG).unwrap(), "-5 7");
        assert_eq!(p86("%I64u|%jd|%d", &[1, 1, lo, hi, 9], CFG).unwrap(), "4294967297|-5|9");
        assert_eq!(p86("%zd %Id %zu %Ix", &[lo, lo, lo, 0x10], CFG).unwrap(), "-5 -5 4294967291 10");
        assert_eq!(p86("%p %p", &[0x12ab, 0], CFG).unwrap(), "000012AB 00000000");
        assert_eq!(p86("%.1f %d", &[half[0], half[1], 3], CFG).unwrap(), "1.5 3");
        assert_eq!(p86("%*d|%.*f", &[4, 1, 2, half[0], half[1]], CFG).unwrap(), "   1|1.50");
        let cfg = Config { positional: true, ..CFG };
        assert_eq!(p86("%3$d %1$.1f %2$lld", &[half[0], half[1], lo, hi, 8], cfg).unwrap(), "8 1.5 -5");
        assert_eq!(p86("%2$*1$d", &[4, 6], cfg).unwrap(), "   6");
    }

    /// `ANSI_STRING`'s buffer is at offset 4 in 32-bit code.
    #[test]
    fn a_32_bit_counted_string() {
        let mut m = Mem::new();
        let text = m.str8("counted");
        let at = BASE + m.mem.len() as u64;
        m.mem.extend_from_slice(&[5, 0, 8, 0]);
        m.mem.extend_from_slice(&(text as u32).to_le_bytes());
        let f = m.str8("[%Z]");
        m.args = vec![at];
        let mut out: Vec<u8> = Vec::new();
        format(f, &mut Mem86 { m }, &mut out, &CFG).unwrap();
        assert_eq!(out, b"[count]");
    }

    /// Native run C18, both widths.
    #[test]
    fn ucrtbase_s_format_language() {
        let plain = Config { lenient: true, ..CFG };
        let run = |f: &str, cfg: &Config| run8(f, &[A::I(7), A::I(7), A::I(7)], *cfg);
        let ok = |s: &str| Ok(std::string::String::from(s));
        for (f, text) in [
            ("a%", "a"),
            ("a%5", "a"),
            ("a%-", "a"),
            ("a%l", "a"),
            ("%y", "y"),
            ("%5-d", "-d"),
            ("%.3.4d", ".4d"),
            ("%5$d", "$d"),
            ("%5%", "%"),
            ("%Ild", "7"),
            ("%I6", "6"),
            ("%Id", "7"),
            ("%jd %zd %td", "7 7 7"),
        ] {
            assert_eq!(run(f, &plain), ok(text), "{f}");
        }
        for f in ["%hld", "%lhd", "%llld", "%hhhd", "%lId", "%I32hd", "%hI64d", "%hTs", "%Nd", "%wd", "%Td", "%Ld"] {
            assert_eq!(run(f, &plain), Err(Error::Invalid), "{f}");
        }
        for f in ["a%", "a%5", "%y", "%5-d", "%5$d", "%5%", "%-%", "%h%", "% %", "%hld", "%Nd", "%wd"] {
            assert_eq!(run(f, &CFG), Err(Error::Invalid), "{f}");
        }
        assert_eq!(run("%%", &CFG), ok("%"));
    }
}
