//! ntdll's formatted output and input (M11, D1271): the `printf` and
//! `scanf` families over `crt::ntprintf` and `crt::scanf`. The variadic
//! exports are thunks in `ptr.rs` that pass the address of their first
//! variable argument, a `va_list`, to the functions here (D103, D984).
//! `%s` in a wide function is wide.

use core::cell::Cell;

use crt::cstring::{Char, Mem};
use crt::ntprintf::{self, End};
use crt::printf::{self, Out};
use crt::scanf::{self, Config, EOF, Scan};
use crt::secure::TRUNCATE;
use nt_types::{Ptr, wide};

use crate::crtmem::Guest;
use crate::message::Slots;
use crate::ptr;

/// A caller's buffer of `room` units, or one of none that only counts.
struct Capped<C> {
    buffer: u64,
    room: u64,
    n: usize,
    unit: core::marker::PhantomData<C>,
}

impl<C: Char> Out<C> for Capped<C> {
    fn put(&mut self, s: &[C]) {
        for &c in s {
            if (self.n as u64) < self.room {
                Guest.put(self.buffer, self.n, c);
            }
            self.n += 1;
        }
    }
}

fn print<C: Char>(buffer: u64, room: u64, format: u64, args: u64) -> usize {
    let mut out = Capped::<C> { buffer, room, n: 0, unit: core::marker::PhantomData };
    ntprintf::format::<C, _, _>(format, &mut Slots::new(args), &mut out)
}

fn finish<C: Char>(buffer: u64, end: End) -> i32 {
    if let Some(at) = end.terminate {
        Guest.put(buffer, at as usize, C::from_u32(0));
    }
    end.result
}

/// `_vsnprintf`: at most `count` units, a terminator only when there is
/// room for it, and -1 when there is more. With no buffer and a `count` of
/// 0, the length alone. A NULL format, or a NULL buffer that should hold
/// something, is -1.
fn bounded<C: Char>(buffer: Ptr, count: u64, format: Ptr, args: Ptr) -> i32 {
    if format == 0 || (buffer == 0 && count != 0) {
        return -1;
    }
    let buffer = wide(buffer);
    let n = print::<C>(buffer, count, wide(format), wide(args));
    finish::<C>(buffer, ntprintf::end(count, n))
}

/// `_vscprintf`: the length alone.
fn length<C: Char>(format: Ptr, args: Ptr) -> i32 {
    bounded::<C>(0, 0, format, args)
}

/// `_vsnprintf_s` (Learn, D984): see `crt::ntprintf::secure_end`. A NULL
/// format, a NULL buffer with a size or a count, and a size of 0 are -1; a
/// NULL buffer with neither is 0.
fn bounded_s<C: Char>(buffer: Ptr, size: Ptr, count: Ptr, format: Ptr, args: Ptr) -> i32 {
    secure::<C>(buffer, size, count, format, |out| {
        Ok(ntprintf::format::<C, _, _>(wide(format), &mut Slots::new(wide(args)), out))
    })
}

/// [`bounded_s`] around `print`, which writes the text and returns its
/// length. An error of `print` leaves what it wrote, terminated, and is -1
/// (D984).
fn secure<C: Char>(
    buffer: Ptr,
    size: Ptr,
    count: Ptr,
    format: Ptr,
    print: impl FnOnce(&mut Capped<C>) -> Result<usize, printf::Error>,
) -> i32 {
    if buffer == 0 && size == 0 && count == 0 && format != 0 {
        return 0;
    }
    if format == 0 || buffer == 0 || size == 0 {
        return -1;
    }
    let (buffer, size, count) = (wide(buffer), wide(size), wide(count));
    let room = ntprintf::secure_room(size, count);
    let mut out = Capped::<C> { buffer, room, n: 0, unit: core::marker::PhantomData };
    let end = match print(&mut out) {
        Ok(n) => ntprintf::secure_end(size, count, n),
        Err(_) => End { terminate: Some(room.min(out.n as u64)), result: -1 },
    };
    finish::<C>(buffer, end)
}

/// `int _vsnprintf(char *buffer, size_t count, const char *format, va_list
/// args)`, and `_snprintf`'s body.
#[unsafe(no_mangle)]
pub extern "C" fn _vsnprintf(buffer: Ptr, count: Ptr, format: Ptr, args: Ptr) -> i32 {
    bounded::<u8>(buffer, wide(count), format, args)
}

/// `int _vsnwprintf(wchar_t *buffer, size_t count, const wchar_t *format,
/// va_list args)`, and `_snwprintf`'s body.
#[unsafe(no_mangle)]
pub extern "C" fn _vsnwprintf(buffer: Ptr, count: Ptr, format: Ptr, args: Ptr) -> i32 {
    bounded::<u16>(buffer, wide(count), format, args)
}

/// `int _vsnprintf_s(char *buffer, size_t size, size_t count, const char
/// *format, va_list args)`, and `_snprintf_s`'s body.
#[unsafe(no_mangle)]
pub extern "C" fn _vsnprintf_s(buffer: Ptr, size: Ptr, count: Ptr, format: Ptr, args: Ptr) -> i32 {
    bounded_s::<u8>(buffer, size, count, format, args)
}

/// `int _vsnwprintf_s(wchar_t *buffer, size_t size, size_t count, const
/// wchar_t *format, va_list args)`, and `_snwprintf_s`'s body. Unlike the
/// rest of the family it formats with [`crt::printf`], ucrtbase's engine, as
/// `_snwprintf_s` has since D984: floating-point conversions work, and a
/// specification that is not one, or `%n`, ends the text with -1 (D1272).
#[unsafe(no_mangle)]
pub extern "C" fn _vsnwprintf_s(buffer: Ptr, size: Ptr, count: Ptr, format: Ptr, args: Ptr) -> i32 {
    let config = printf::Config {
        options: printf::LEGACY_WIDE_SPECIFIERS,
        mxcsr: 0,
        count_output: false,
        msvcrt: false,
        lenient: false,
        positional: false,
        t_size: false,
    };
    secure::<u16>(buffer, size, count, format, |out| {
        printf::format::<u16, _, _>(wide(format), &mut Slots::new(wide(args)), out, &config)
    })
}

/// `int _vscprintf(const char *format, va_list args)`
#[unsafe(no_mangle)]
pub extern "C" fn _vscprintf(format: Ptr, args: Ptr) -> i32 {
    length::<u8>(format, args)
}

/// `int _vscwprintf(const wchar_t *format, va_list args)`
#[unsafe(no_mangle)]
pub extern "C" fn _vscwprintf(format: Ptr, args: Ptr) -> i32 {
    length::<u16>(format, args)
}

/// `int vsprintf(char *buffer, const char *format, va_list args)`, and
/// `sprintf`'s body.
#[unsafe(no_mangle)]
pub extern "C" fn vsprintf(buffer: Ptr, format: Ptr, args: Ptr) -> i32 {
    bounded::<u8>(buffer, TRUNCATE, format, args)
}

/// `int _vswprintf(wchar_t *buffer, const wchar_t *format, va_list args)`,
/// and the body of `swprintf` and `_swprintf`, which take no size in ntdll.
#[unsafe(no_mangle)]
pub extern "C" fn _vswprintf(buffer: Ptr, format: Ptr, args: Ptr) -> i32 {
    bounded::<u16>(buffer, TRUNCATE, format, args)
}

/// `vsprintf_s`: text that does not fit empties the buffer and is -1; a
/// NULL or empty buffer is -1.
fn whole_s<C: Char>(buffer: Ptr, size: Ptr, format: Ptr, args: Ptr) -> i32 {
    if buffer == 0 { -1 } else { bounded_s::<C>(buffer, size, size, format, args) }
}

/// `int vsprintf_s(char *buffer, size_t size, const char *format, va_list
/// args)`, and `sprintf_s`'s body.
#[unsafe(no_mangle)]
pub extern "C" fn vsprintf_s(buffer: Ptr, size: Ptr, format: Ptr, args: Ptr) -> i32 {
    whole_s::<u8>(buffer, size, format, args)
}

/// `int vswprintf_s(wchar_t *buffer, size_t size, const wchar_t *format,
/// va_list args)`, and `swprintf_s`'s body.
#[unsafe(no_mangle)]
pub extern "C" fn vswprintf_s(buffer: Ptr, size: Ptr, format: Ptr, args: Ptr) -> i32 {
    whole_s::<u16>(buffer, size, format, args)
}

/// The input string, the format and the arguments of a `sscanf`.
struct Input<C> {
    format: u64,
    /// Where the format's NUL is, once found: nothing past it is read.
    format_end: Cell<usize>,
    text: u64,
    /// Units of `text` at most; a NUL ends it earlier.
    len: u64,
    args: Slots,
    unit: core::marker::PhantomData<C>,
}

impl<C: Char> Scan for Input<C> {
    const X86: bool = cfg!(target_arch = "x86");
    const FLOATS: bool = false;

    fn fmt(&self, i: usize) -> u32 {
        if i >= self.format_end.get() {
            return 0;
        }
        let c: u32 = Guest.get::<C>(self.format, i).into();
        if c == 0 {
            self.format_end.set(i);
        }
        c
    }
    fn input(&self, i: usize) -> Option<u32> {
        if i as u64 >= self.len {
            return None;
        }
        Some(Guest.get::<C>(self.text, i).into()).filter(|&c| c != 0)
    }
    fn arg(&mut self) -> u64 {
        crt::printf::Env::arg(&mut self.args)
    }
    fn store(&mut self, addr: u64, value: u64, size: usize) {
        match size {
            1 => ptr::write_u8(addr, value as u8),
            2 => ptr::write_u16(addr, value as u16),
            4 => ptr::write_u32(addr, value as u32),
            _ => ptr::write_u64(addr, value),
        }
    }
    fn mb_to_wide(&self, bytes: &[u8]) -> Option<(u16, usize)> {
        match crt::printf::Env::mb_to_wide(&self.args, bytes)? {
            (u, 1, used) => Some((u[0], used)),
            _ => None,
        }
    }
    fn wide_to_mb(&self, c: u16) -> Option<([u8; 4], usize)> {
        crt::printf::Env::wide_to_mb(&self.args, u32::from(c))
    }
}

/// A `sscanf` over at most `len` units of `text`; `EOF` for a NULL string
/// or format.
fn read<C: Char>(text: Ptr, len: u64, format: Ptr, args: Ptr, secure: bool) -> i32 {
    if text == 0 || format == 0 {
        return EOF;
    }
    let mut input = Input::<C> {
        format: wide(format),
        format_end: Cell::new(usize::MAX),
        text: wide(text),
        len,
        args: Slots::new(wide(args)),
        unit: core::marker::PhantomData,
    };
    scanf::scan_with(&mut input, Config { wide: C::WIDE, secure, legacy_wide: true }).result
}

/// `int sscanf(const char *buffer, const char *format, ...)`
pub extern "C" fn sscanf_va(text: Ptr, format: Ptr, args: Ptr) -> i32 {
    read::<u8>(text, TRUNCATE, format, args, false)
}

/// `int sscanf_s(const char *buffer, const char *format, ...)`
pub extern "C" fn sscanf_s_va(text: Ptr, format: Ptr, args: Ptr) -> i32 {
    read::<u8>(text, TRUNCATE, format, args, true)
}

/// `int swscanf_s(const wchar_t *buffer, const wchar_t *format, ...)`
pub extern "C" fn swscanf_s_va(text: Ptr, format: Ptr, args: Ptr) -> i32 {
    read::<u16>(text, TRUNCATE, format, args, true)
}

/// `int _snscanf_s(const char *input, size_t length, const char *format,
/// ...)`
pub extern "C" fn snscanf_s_va(text: Ptr, len: Ptr, format: Ptr, args: Ptr) -> i32 {
    read::<u8>(text, wide(len), format, args, true)
}

/// `int _snwscanf_s(const wchar_t *input, size_t length, const wchar_t
/// *format, ...)`
pub extern "C" fn snwscanf_s_va(text: Ptr, len: Ptr, format: Ptr, args: Ptr) -> i32 {
    read::<u16>(text, wide(len), format, args, true)
}
