//! `FormatMessage`: messages from a string, with inserts. Message tables
//! (`FORMAT_MESSAGE_FROM_SYSTEM`, `FROM_HMODULE`) are resources, which do
//! not exist yet (M6), so those fail with `ERROR_MR_MID_NOT_FOUND`.
//!
//! Inserts: `%1`..`%99`, optionally `!fmt!` with one printf conversion
//! (`s`, `S`, `c`, `C`, `d`, `i`, `u`, `x`, `X`, `o`, `p`, with the flags
//! `-+ #0`, a width, a precision and the `l`, `h`, `I64` prefixes; `*`
//! widths are not supported); `%0` ends the message without a newline,
//! `%n` is CR LF, and `%%`, `%.`, `%!`, `%\ ` and `%t` stand for
//! themselves.

use guest_common::ptr::{self, GuestPtr, read_ptr, write_ptr};

use crate::base::{self, err};
use crate::imports::HeapBlock;
use nt_types::Ptr;

const ALLOCATE_BUFFER: u32 = 0x100;
const IGNORE_INSERTS: u32 = 0x200;
const FROM_STRING: u32 = 0x400;
const FROM_HMODULE: u32 = 0x800;
const FROM_SYSTEM: u32 = 0x1000;
const ARGUMENT_ARRAY: u32 = 0x2000;
const MAX_WIDTH_MASK: u32 = 0xFF;

/// Most units a message produces.
const MAX_MESSAGE: usize = 32 * 1024;

/// An output buffer of UTF-16 units.
struct Out {
    buf: HeapBlock,
    len: usize,
}

impl Out {
    fn push(&mut self, c: u16) {
        if self.len < MAX_MESSAGE {
            GuestPtr::<u16>::new(self.buf.addr()).add(self.len).write(c);
            self.len += 1;
        }
    }

    fn push_str(&mut self, s: &str) {
        for c in s.encode_utf16() {
            self.push(c);
        }
    }
}

impl rtl::message::Out for Out {
    fn unit(&mut self, u: u16) {
        self.push(u);
    }
}

/// D188: use the native-tested NT text engine for public wide messages.
/// The existing insert formatter remains this adapter's bounded subset.
fn format_wide(src: u64, flags: u32, slots: u64, out: &mut Out) -> bool {
    let opts = rtl::message::Options {
        width: flags & MAX_WIDTH_MASK,
        ignore_inserts: flags & IGNORE_INSERTS != 0,
        array: flags & ARGUMENT_ARRAY != 0,
        has_args: slots != 0,
    };
    rtl::message::format(
        |i| GuestPtr::<u16>::new(src).add(i).read(),
        opts,
        out,
        |ins, put| {
            let Some(buf) = HeapBlock::new(2 * MAX_MESSAGE as u64) else { return Err(rtl::message::Error::Invalid) };
            let mut text = Out { buf, len: 0 };
            insert(
                &mut text,
                &ins.spec[..ins.len],
                nt_types::wide(GuestPtr::<nt_types::Ptr>::new(slots).add(ins.slot).read()),
                true,
            );
            for i in 0..text.len {
                put(GuestPtr::<u16>::new(text.buf.addr()).add(i).read());
            }
            Ok(())
        },
    )
    .is_ok()
}

/// How one insert is laid out: printf flags, width and precision.
#[derive(Clone, Copy, Default)]
struct Layout {
    left: bool,
    zero: bool,
    plus: bool,
    space: bool,
    alt: bool,
    width: usize,
    precision: Option<usize>,
}

impl Layout {
    fn pad(&self, out: &mut Out, len: usize) {
        for _ in len..self.width {
            out.push(b' ' as u16);
        }
    }
}

/// A number in `base`, laid out by `l`.
fn number(out: &mut Out, v: i128, base: u32, upper: bool, l: &Layout) {
    let mut digits = [0u16; 48];
    let mut n = 0;
    let neg = v < 0;
    let mut x = v.unsigned_abs();
    while x != 0 || (n == 0 && l.precision != Some(0)) {
        let d = (x % base as u128) as u8;
        digits[n] = match d {
            0..=9 => (b'0' + d) as u16,
            _ => (if upper { b'A' } else { b'a' } + d - 10) as u16,
        };
        n += 1;
        x /= base as u128;
    }
    let sign: &[u8] = if neg {
        b"-"
    } else if l.plus && base == 10 {
        b"+"
    } else if l.space && base == 10 {
        b" "
    } else if l.alt && v != 0 && base == 16 {
        if upper { b"0X" } else { b"0x" }
    } else if l.alt && v != 0 && base == 8 {
        b"0"
    } else {
        b""
    };
    let zeros = l.precision.map_or(0, |p| p.saturating_sub(n));
    // Zero padding fills the width unless a precision is given.
    let fill = if l.zero && !l.left && l.precision.is_none() { l.width.saturating_sub(sign.len() + n) } else { 0 };
    let total = sign.len() + zeros + fill + n;
    if !l.left {
        l.pad(out, total);
    }
    for &c in sign {
        out.push(c as u16);
    }
    for _ in 0..zeros + fill {
        out.push(b'0' as u16);
    }
    for i in (0..n).rev() {
        out.push(digits[i]);
    }
    if l.left {
        l.pad(out, total);
    }
}

/// One insert: argument `arg` formatted by the printf conversion `fmt`.
fn insert(out: &mut Out, fmt: &[u16], arg: u64, wide: bool) {
    let at = |i: usize| fmt.get(i).map_or(0, |&c| c as u8);
    let mut i = 0;
    let mut l = Layout::default();
    loop {
        match at(i) {
            b'-' => l.left = true,
            b'0' => l.zero = true,
            b'+' => l.plus = true,
            b' ' => l.space = true,
            b'#' => l.alt = true,
            _ => break,
        }
        i += 1;
    }
    while at(i).is_ascii_digit() {
        l.width = (l.width * 10 + (at(i) - b'0') as usize).min(MAX_MESSAGE);
        i += 1;
    }
    if at(i) == b'.' {
        i += 1;
        let mut p = 0usize;
        while at(i).is_ascii_digit() {
            p = (p * 10 + (at(i) - b'0') as usize).min(MAX_MESSAGE);
            i += 1;
        }
        l.precision = Some(p);
    }
    let mut size = 32;
    loop {
        match at(i) {
            b'l' => {
                size = 32;
                i += 1;
            }
            b'h' => {
                size = 16;
                i += 1;
            }
            b'I' if at(i + 1) == b'6' && at(i + 2) == b'4' => {
                size = 64;
                i += 3;
            }
            _ => break,
        }
    }
    let signed = |v: u64| -> i128 {
        match size {
            16 => v as i16 as i128,
            64 => v as i64 as i128,
            _ => v as i32 as i128,
        }
    };
    let unsigned = |v: u64| -> i128 {
        match size {
            16 => v as u16 as i128,
            64 => v as i128,
            _ => v as u32 as i128,
        }
    };
    match at(i) {
        b'd' | b'i' => number(out, signed(arg), 10, false, &l),
        b'u' => number(out, unsigned(arg), 10, false, &l),
        b'x' => number(out, unsigned(arg), 16, false, &l),
        b'X' => number(out, unsigned(arg), 16, true, &l),
        b'o' => number(out, unsigned(arg), 8, false, &l),
        b'p' => number(out, arg as i128, 16, true, &Layout { width: 16, zero: true, ..l }),
        b'c' | b'C' => {
            if !l.left {
                l.pad(out, 1);
            }
            out.push(arg as u16);
            if l.left {
                l.pad(out, 1);
            }
        }
        b'S' => string(out, arg, !wide, &l),
        b's' => string(out, arg, wide, &l),
        // Anything else is not a conversion that takes a string pointer:
        // print nothing rather than guess.
        _ => {}
    }
}

/// A NUL-terminated string argument, wide or ANSI.
fn string(out: &mut Out, p: u64, wide: bool, l: &Layout) {
    if p == 0 {
        out.push_str("(null)");
        return;
    }
    let mut n = if wide { ptr::wcslen(p) } else { ptr::strlen(p) };
    if let Some(max) = l.precision {
        n = n.min(max);
    }
    if !l.left {
        l.pad(out, n);
    }
    for i in 0..n {
        out.push(if wide {
            GuestPtr::<u16>::new(p).add(i).read()
        } else {
            rtl::cp1252::to_unicode(GuestPtr::<u8>::new(p).add(i).read())
        });
    }
    if l.left {
        l.pad(out, n);
    }
}

/// Format the message at `src` (`wide` units, else ANSI) into `out`.
/// Arguments are 8-byte slots from `args` (the `va_list` contents, or the
/// argument array). Returns false for a bad insert.
fn format(src: u64, wide: bool, flags: u32, args: u64, out: &mut Out) -> bool {
    let get = |i: u64| {
        if wide {
            GuestPtr::<u16>::new(src).add(i as usize).read()
        } else {
            rtl::cp1252::to_unicode(GuestPtr::<u8>::new(src).add(i as usize).read())
        }
    };
    let n = if wide { ptr::wcslen(src) } else { ptr::strlen(src) } as u64;
    let mut i = 0u64;
    let ignore_breaks = flags & MAX_WIDTH_MASK == MAX_WIDTH_MASK;
    while i < n {
        let c = get(i);
        i += 1;
        if c != b'%' as u16 {
            if ignore_breaks && (c == b'\r' as u16 || c == b'\n' as u16) {
                if c == b'\r' as u16 && i < n && get(i) == b'\n' as u16 {
                    i += 1;
                }
                out.push(b' ' as u16);
            } else {
                out.push(c);
            }
            continue;
        }
        if i >= n {
            break;
        }
        let d = get(i);
        i += 1;
        match d as u8 {
            b'0' => return true,
            b'n' => {
                out.push(b'\r' as u16);
                out.push(b'\n' as u16);
            }
            b't' => out.push(b'\t' as u16),
            b'r' => out.push(b'\r' as u16),
            b'1'..=b'9' => {
                let mut index = (d - b'0' as u16) as u64;
                if i < n && (b'0' as u16..=b'9' as u16).contains(&get(i)) {
                    index = index * 10 + (get(i) - b'0' as u16) as u64;
                    i += 1;
                }
                let start = i - 1 - (index >= 10) as u64;
                let mut fmt = [0u16; 16];
                let mut flen = 0;
                if i < n && get(i) == b'!' as u16 {
                    let mut j = i + 1;
                    while j < n && get(j) != b'!' as u16 {
                        if flen < fmt.len() {
                            fmt[flen] = get(j);
                            flen += 1;
                        }
                        j += 1;
                    }
                    if j >= n {
                        return false;
                    }
                    i = j + 1;
                }
                if flags & IGNORE_INSERTS != 0 {
                    // Copied as written.
                    for k in start - 1..i {
                        out.push(get(k));
                    }
                    continue;
                }
                if args == 0 {
                    return false;
                }
                let arg = nt_types::wide(GuestPtr::<nt_types::Ptr>::new(args).add(index as usize - 1).read());
                let f: &[u16] = if flen == 0 { &[b's' as u16] } else { &fmt[..flen] };
                insert(out, f, arg, wide);
            }
            _ => out.push(d),
        }
    }
    true
}

/// The shared body: returns the units written without the NUL, or 0.
#[allow(clippy::too_many_arguments)]
fn format_message(flags: u32, source: u64, _id: u32, _lang: u32, buffer: u64, size: u32, args: u64, wide: bool) -> u32 {
    if flags & (FROM_SYSTEM | FROM_HMODULE) != 0 && flags & FROM_STRING == 0 {
        base::set_error(err::MR_MID_NOT_FOUND);
        return 0;
    }
    if flags & FROM_STRING == 0 || source == 0 || buffer == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let Some(buf) = HeapBlock::new(2 * MAX_MESSAGE as u64) else {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return 0;
    };
    let mut out = Out { buf, len: 0 };
    // A va_list is a pointer to the arguments; an argument array is the
    // arguments.
    let slots = if args == 0 {
        0
    } else if flags & ARGUMENT_ARRAY != 0 {
        args
    } else {
        read_ptr(args)
    };
    let ok =
        if wide { format_wide(source, flags, slots, &mut out) } else { format(source, false, flags, slots, &mut out) };
    if !ok {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let n = out.len;
    let unit = if wide { 2 } else { 1 };
    let (dst, room) = if flags & ALLOCATE_BUFFER != 0 {
        let Some(p) = HeapBlock::new(unit * (n as u64 + 1).max(size as u64)) else {
            base::set_error(err::NOT_ENOUGH_MEMORY);
            return 0;
        };
        // The program's, for `LocalFree`.
        let p = p.into_raw();
        write_ptr(buffer, p);
        (p, n + 1)
    } else {
        (buffer, size as usize)
    };
    if n + 1 > room {
        base::set_error(err::INSUFFICIENT_BUFFER);
        return 0;
    }
    if wide {
        ptr::copy(dst, out.buf.addr(), 2 * n as u64);
        GuestPtr::<u16>::new(dst).add(n).write(0);
    } else {
        base::to_ansi(out.buf.addr(), n, dst, room);
    }
    n as u32
}

/// `DWORD FormatMessageW(DWORD dwFlags, LPCVOID lpSource, DWORD dwMessageId,
/// DWORD dwLanguageId, LPWSTR lpBuffer, DWORD nSize, va_list *Arguments)`
#[unsafe(no_mangle)]
pub extern "system" fn FormatMessageW(
    flags: u32,
    source: Ptr,
    id: u32,
    lang: u32,
    buffer: Ptr,
    size: u32,
    args: Ptr,
) -> u32 {
    let source = nt_types::wide(source);
    let buffer = nt_types::wide(buffer);
    let args = nt_types::wide(args);
    format_message(flags, source, id, lang, buffer, size, args, true)
}

/// `DWORD FormatMessageA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn FormatMessageA(
    flags: u32,
    source: Ptr,
    id: u32,
    lang: u32,
    buffer: Ptr,
    size: u32,
    args: Ptr,
) -> u32 {
    let source = nt_types::wide(source);
    let buffer = nt_types::wide(buffer);
    let args = nt_types::wide(args);
    format_message(flags, source, id, lang, buffer, size, args, false)
}
