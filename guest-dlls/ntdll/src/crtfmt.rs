//! ntdll's formatted output and input (M11, D1271): the `printf` and
//! `scanf` families over `crt::ntprintf` and `crt::scanf`. The variadic
//! exports are thunks in `ptr.rs` that pass the address of their first
//! variable argument, a `va_list`, to the functions here (D103, D984).
//! `%s` in a wide function is wide.

use core::cell::Cell;
use core::ffi::c_void;

use crt::ntprintf::{self, End};
use crt::printf::{Env, Out};
use crt::scanf::{self, Config, EOF, Scan};
use nt_types::Ptr;

use crate::crtmem::{ALL, nul};
use crate::message::Slots;
use crate::ptr::{GuestPtr, GuestSlice, Text};

/// A `va_list`: where the first variable argument is.
type Arguments = GuestPtr<c_void>;

/// The arguments one by one, for the engines.
fn slots(args: Arguments) -> Slots {
    Slots::new(args.addr()) // raw-address: message.rs reads the arguments by number
}

/// A caller's buffer of `room` units, or one of none that only counts.
struct Capped<C> {
    buffer: GuestPtr<C>,
    room: usize,
    n: usize,
}

impl<C: Text> Out<C> for Capped<C> {
    fn put(&mut self, s: &[C]) {
        let fits = s.len().min(self.room.saturating_sub(self.n));
        GuestSlice::new(self.buffer.add(self.n), fits).copy_from(&s[..fits]);
        self.n += s.len();
    }
}

impl<C: Text> Capped<C> {
    /// The text of `format` into the buffer: how many units it has, or `None`
    /// where a character that is no conversion ends a `strict` format.
    fn print(&mut self, format: GuestPtr<C>, args: Arguments, strict: bool) -> Option<usize> {
        let format = format.addr(); // raw-address: the engine reads through `Slots`, by number
        ntprintf::format::<C, _, _>(format, &mut slots(args), self, strict)
    }

    fn finish(&self, end: End) -> i32 {
        if let Some(at) = end.terminate {
            self.buffer.add(at as usize).write(nul());
        }
        end.result
    }
}

/// `_vsnprintf`: at most `count` units, a terminator only when there is
/// room for it, and -1 when there is more. With no buffer and a `count` of
/// 0, the length alone. A NULL format, or a NULL buffer that should hold
/// something, is -1.
fn bounded<C: Text>(buffer: GuestPtr<C>, count: usize, format: GuestPtr<C>, args: Arguments) -> i32 {
    if format.is_null() || (buffer.is_null() && count != 0) {
        return -1;
    }
    let mut out = Capped { buffer, room: count, n: 0 };
    let n = out.print(format, args, false).unwrap_or(0);
    if count == 0 && n > 0 && !buffer.is_null() {
        // More than a buffer takes, if there is one (native run E2).
        return -1;
    }
    out.finish(ntprintf::end(count as u64, n))
}

/// `_vscprintf`: the length alone.
fn length<C: Text>(format: GuestPtr<C>, args: Arguments) -> i32 {
    bounded(GuestPtr::null(), 0, format, args)
}

/// `_vsnprintf_s` (Learn, D984): see `crt::ntprintf::secure_end`. A NULL
/// format, a NULL buffer with a size or a count, and a size of 0 are -1; a
/// NULL buffer with neither is 0. A character that is no conversion, those of
/// floating point and `n` among them, leaves an empty string and is -1; text
/// that does not fit stays behind the emptied first unit, cut and terminated
/// (run r1, D1400). With `ends`, the last unit that the text may have is a NUL
/// even when the text is shorter (native run E2).
fn bounded_s<C: Text>(
    buffer: GuestPtr<C>,
    size: usize,
    count: usize,
    format: GuestPtr<C>,
    args: Arguments,
    ends: bool,
) -> i32 {
    if buffer.is_null() && size == 0 && count == 0 && !format.is_null() {
        return 0;
    }
    if format.is_null() || buffer.is_null() || size == 0 {
        return -1;
    }
    let room = ntprintf::secure_room(size as u64, count as u64) as usize;
    let mut out = Capped { buffer, room, n: 0 };
    let end = match out.print(format, args, true) {
        Some(n) => ntprintf::secure_end(size as u64, count as u64, n),
        None => End { terminate: Some(0), result: -1 },
    };
    if ends || out.n > room {
        buffer.add(room).write(nul());
    }
    out.finish(end)
}

/// `int _vsnprintf(char *buffer, size_t count, const char *format, va_list
/// args)`.
#[unsafe(export_name = "_vsnprintf")]
pub extern "C" fn vsnprintf(buffer: GuestPtr<u8>, count: usize, format: GuestPtr<u8>, args: Arguments) -> i32 {
    bounded(buffer, count, format, args)
}

/// [`vsnprintf`] with the arguments as `dbgprint.rs` and `ptr.rs` (for
/// `_snprintf`) pass them; not an export.
pub extern "C" fn _vsnprintf(buffer: Ptr, count: Ptr, format: Ptr, args: Ptr) -> i32 {
    let [buffer, format] = [buffer, format].map(|p| GuestPtr::new(nt_types::wide(p))); // raw-address: `DbgPrint` and `_snprintf` pass numbers
    vsnprintf(buffer, count as usize, format, GuestPtr::new(nt_types::wide(args))) // raw-address: `DbgPrint` and `_snprintf` pass numbers
}

/// `int _vsnwprintf(wchar_t *buffer, size_t count, const wchar_t *format,
/// va_list args)`, and `_snwprintf`'s body.
#[unsafe(no_mangle)]
pub extern "C" fn _vsnwprintf(buffer: GuestPtr<u16>, count: usize, format: GuestPtr<u16>, args: Arguments) -> i32 {
    bounded(buffer, count, format, args)
}

/// `int _vsnprintf_s(char *buffer, size_t size, size_t count, const char
/// *format, va_list args)`, and `_snprintf_s`'s body.
#[unsafe(no_mangle)]
pub extern "C" fn _vsnprintf_s(
    buffer: GuestPtr<u8>,
    size: usize,
    count: usize,
    format: GuestPtr<u8>,
    args: Arguments,
) -> i32 {
    bounded_s(buffer, size, count, format, args, true)
}

/// `int _vsnwprintf_s(wchar_t *buffer, size_t size, size_t count, const
/// wchar_t *format, va_list args)`, and `_snwprintf_s`'s body.
#[unsafe(no_mangle)]
pub extern "C" fn _vsnwprintf_s(
    buffer: GuestPtr<u16>,
    size: usize,
    count: usize,
    format: GuestPtr<u16>,
    args: Arguments,
) -> i32 {
    bounded_s(buffer, size, count, format, args, true)
}

/// `int _vscprintf(const char *format, va_list args)`
#[unsafe(no_mangle)]
pub extern "C" fn _vscprintf(format: GuestPtr<u8>, args: Arguments) -> i32 {
    length(format, args)
}

/// `int _vscwprintf(const wchar_t *format, va_list args)`
#[unsafe(no_mangle)]
pub extern "C" fn _vscwprintf(format: GuestPtr<u16>, args: Arguments) -> i32 {
    length(format, args)
}

/// `int vsprintf(char *buffer, const char *format, va_list args)`, and
/// `sprintf`'s body.
#[unsafe(no_mangle)]
pub extern "C" fn vsprintf(buffer: GuestPtr<u8>, format: GuestPtr<u8>, args: Arguments) -> i32 {
    bounded(buffer, ALL, format, args)
}

/// `int _vswprintf(wchar_t *buffer, const wchar_t *format, va_list args)`,
/// and the body of `swprintf` and `_swprintf`, which take no size in ntdll.
#[unsafe(no_mangle)]
pub extern "C" fn _vswprintf(buffer: GuestPtr<u16>, format: GuestPtr<u16>, args: Arguments) -> i32 {
    bounded(buffer, ALL, format, args)
}

/// `vsprintf_s`: text that does not fit empties the buffer and is -1; a
/// NULL or empty buffer is -1.
fn whole_s<C: Text>(buffer: GuestPtr<C>, size: usize, format: GuestPtr<C>, args: Arguments) -> i32 {
    if buffer.is_null() { -1 } else { bounded_s(buffer, size, size, format, args, false) }
}

/// `int vsprintf_s(char *buffer, size_t size, const char *format, va_list
/// args)`, and `sprintf_s`'s body.
#[unsafe(no_mangle)]
pub extern "C" fn vsprintf_s(buffer: GuestPtr<u8>, size: usize, format: GuestPtr<u8>, args: Arguments) -> i32 {
    whole_s(buffer, size, format, args)
}

/// `int vswprintf_s(wchar_t *buffer, size_t size, const wchar_t *format,
/// va_list args)`, and `swprintf_s`'s body.
#[unsafe(no_mangle)]
pub extern "C" fn vswprintf_s(buffer: GuestPtr<u16>, size: usize, format: GuestPtr<u16>, args: Arguments) -> i32 {
    whole_s(buffer, size, format, args)
}

/// The input string, the format and the arguments of a `sscanf`.
struct Input<C> {
    format: GuestPtr<C>,
    /// Where the format's NUL is, once found: nothing past it is read.
    format_end: Cell<usize>,
    text: GuestPtr<C>,
    /// Units of `text` at most; a NUL ends it earlier.
    len: usize,
    args: Slots,
    secure: bool,
    /// The last two arguments: a secure field's place and its size.
    last: [u64; 2],
    /// A secure field grew past its size between the engine's look at it and the
    /// copy, because another thread changed the text: the scan is over (D1436).
    outgrown: bool,
}

impl<C: Text> Input<C> {
    /// Whether a value for `addr` is a secure field's unit past its size, which is
    /// what the engine asks for only when the text has changed since it measured
    /// the field. An integer goes to the last argument itself.
    fn is_past(&self, addr: u64, size: usize) -> bool {
        let [place, room] = self.last;
        self.secure && addr != room && addr.wrapping_sub(place) / size as u64 >= u64::from(room as u32)
    }
}

impl<C: Text> Scan for Input<C> {
    const X86: bool = cfg!(target_arch = "x86");
    const FLOATS: bool = false;
    const NTDLL: bool = true;

    fn fmt(&self, i: usize) -> u32 {
        if i >= self.format_end.get() {
            return 0;
        }
        let c: u32 = self.format.add(i).read_once().into();
        if c == 0 {
            self.format_end.set(i);
        }
        c
    }
    fn input(&self, i: usize) -> Option<u32> {
        if i >= self.len || self.outgrown {
            return None;
        }
        Some(self.text.add(i).read_once().into()).filter(|&c| c != 0)
    }
    fn arg(&mut self) -> u64 {
        let arg = self.args.arg();
        self.last = [self.last[1], arg];
        arg
    }
    fn store(&mut self, addr: u64, value: u64, size: usize) {
        if self.outgrown {
            return;
        }
        let (addr, value) = if self.is_past(addr, size) {
            self.outgrown = true;
            (self.last[0], 0)
        } else {
            (addr, value)
        };
        match size {
            1 => GuestPtr::new(addr).write(value as u8), // raw-address: an argument, as the engine has it
            2 => GuestPtr::new(addr).write(value as u16), // raw-address: as above
            4 => GuestPtr::new(addr).write(value as u32), // raw-address: as above
            _ => GuestPtr::new(addr).write(value),       // raw-address: as above
        }
    }
    fn mb_to_wide(&self, bytes: &[u8]) -> Option<(u16, usize)> {
        match self.args.mb_to_wide(bytes)? {
            (u, 1, used) => Some((u[0], used)),
            _ => None,
        }
    }
    fn wide_to_mb(&self, c: u16) -> Option<([u8; 4], usize)> {
        self.args.wide_to_mb(u32::from(c))
    }
}

/// A `sscanf` over at most `len` units of `text`; `EOF` for a NULL format. A
/// NULL text faults as any bad pointer does (native run E2 has it of `sscanf_s`
/// and `swscanf_s`; that the others do it is inferred).
fn read<C: Text>(text: GuestPtr<C>, len: usize, format: GuestPtr<C>, args: Arguments, secure: bool) -> i32 {
    if format.is_null() {
        return EOF;
    }
    let mut input = Input {
        format,
        format_end: Cell::new(ALL),
        text,
        len,
        args: slots(args),
        secure,
        last: [0; 2],
        outgrown: false,
    };
    let result = scanf::scan_with(&mut input, Config { wide: C::WIDE, secure, legacy_wide: true }).result;
    // As a field that did not fit from the start, which counts for nothing.
    if input.outgrown { result - 1 } else { result }
}

/// `_snscanf_s` and `_snwscanf_s`: a length that is no `int` is one of 0
/// (native run E2 has it of `(size_t)-1`; the limit is inferred), and a text of
/// no length is `EOF` to the narrow function alone.
fn read_n<C: Text>(text: GuestPtr<C>, len: usize, format: GuestPtr<C>, args: Arguments) -> i32 {
    let len = if i32::try_from(len).is_ok() { len } else { 0 };
    match read(text, len, format, args, true) {
        EOF if C::WIDE && len == 0 && !format.is_null() => 0,
        result => result,
    }
}

/// `int sscanf(const char *buffer, const char *format, ...)`
pub extern "C" fn sscanf_va(text: GuestPtr<u8>, format: GuestPtr<u8>, args: Arguments) -> i32 {
    read(text, ALL, format, args, false)
}

/// `int sscanf_s(const char *buffer, const char *format, ...)`
pub extern "C" fn sscanf_s_va(text: GuestPtr<u8>, format: GuestPtr<u8>, args: Arguments) -> i32 {
    read(text, ALL, format, args, true)
}

/// `int swscanf_s(const wchar_t *buffer, const wchar_t *format, ...)`
pub extern "C" fn swscanf_s_va(text: GuestPtr<u16>, format: GuestPtr<u16>, args: Arguments) -> i32 {
    read(text, ALL, format, args, true)
}

/// `int _snscanf_s(const char *input, size_t length, const char *format,
/// ...)`
pub extern "C" fn snscanf_s_va(text: GuestPtr<u8>, len: usize, format: GuestPtr<u8>, args: Arguments) -> i32 {
    read_n(text, len, format, args)
}

/// `int _snwscanf_s(const wchar_t *input, size_t length, const wchar_t
/// *format, ...)`
pub extern "C" fn snwscanf_s_va(text: GuestPtr<u16>, len: usize, format: GuestPtr<u16>, args: Arguments) -> i32 {
    read_n(text, len, format, args)
}
