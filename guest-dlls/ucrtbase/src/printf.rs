//! `__stdio_common_v*printf`: `crt::printf` over guest memory (D106).
//!
//! The `va_list` is a pointer to 8-byte slots (Win64). Streams are locked
//! for the whole call. The buffer functions follow the options word:
//! with `STANDARD_SNPRINTF_BEHAVIOR` they are C's `vsnprintf` (always
//! terminated, the full length returned); without it they are
//! `_vsnprintf` as Microsoft documents it (terminated only if there is
//! room, -1 when the output did not fit).

use core::sync::atomic::Ordering;

use crt::printf::{self, Config, Env, Error, Out, STANDARD_SNPRINTF_BEHAVIOR, Unit};
use guest_common::ptr;

use crate::errno::{self, EILSEQ, ERANGE};
use crate::stdio::{self, COUNT_OUTPUT, Stream};
use crate::{invalid, locale};

struct GuestEnv {
    va: u64,
}

impl Env for GuestEnv {
    fn arg(&mut self) -> u64 {
        let v = ptr::read_u64(self.va);
        self.va += 8;
        v
    }
    fn byte(&self, addr: u64) -> u8 {
        ptr::read_u8(addr)
    }
    fn unit(&self, addr: u64) -> u16 {
        ptr::read_u16(addr)
    }
    fn store(&mut self, addr: u64, value: u64, size: usize) {
        match size {
            1 => ptr::write_u8(addr, value as u8),
            2 => ptr::write_u16(addr, value as u16),
            4 => ptr::write_u32(addr, value as u32),
            _ => ptr::write_u64(addr, value),
        }
    }
    fn mb_to_wide(&self, bytes: &[u8]) -> Option<([u16; 2], usize, usize)> {
        locale::mb_to_wide(bytes)
    }
    fn wide_to_mb(&self, c: u32) -> Option<([u8; 4], usize)> {
        locale::wide_to_mb(c)
    }
}

fn config(options: u64) -> Config {
    Config {
        options,
        mxcsr: crate::ptr::mxcsr(),
        count_output: COUNT_OUTPUT.load(Ordering::Relaxed) != 0,
        msvcrt_sizes: false,
    }
}

/// Narrow output to a locked stream.
struct StreamOut<'a> {
    s: &'a Stream,
}

impl Out<u8> for StreamOut<'_> {
    fn put(&mut self, s: &[u8]) {
        self.s.write(s.as_ptr() as u64, s.len() as u64);
    }
}

/// Wide output to a locked stream: each character in the locale's code
/// page, as UCRT does for a stream in ANSI text mode.
struct WideStreamOut<'a> {
    s: &'a Stream,
    unmappable: bool,
}

impl Out<u16> for WideStreamOut<'_> {
    fn put(&mut self, units: &[u16]) {
        let mut buf = [0u8; 512];
        let mut n = 0;
        for &u in units {
            match locale::wide_to_mb(u32::from(u)) {
                Some((b, k)) => {
                    buf[n..n + k].copy_from_slice(&b[..k]);
                    n += k;
                }
                None => self.unmappable = true,
            }
            if n > buf.len() - 4 {
                self.s.write(buf.as_ptr() as u64, n as u64);
                n = 0;
            }
        }
        self.s.write(buf.as_ptr() as u64, n as u64);
    }
}

/// Output to a caller's buffer of `cap` units, counting everything.
struct BufOut {
    buf: u64,
    cap: u64,
    n: u64,
    unit: u64,
}

impl<C: Unit> Out<C> for BufOut {
    fn put(&mut self, s: &[C]) {
        let room = self.cap.saturating_sub(self.n);
        let k = (s.len() as u64).min(room);
        if k > 0 {
            ptr::copy(self.buf + self.unit * self.n, s.as_ptr() as u64, k * self.unit);
        }
        self.n += s.len() as u64;
    }
}

fn to_result(r: Result<usize, Error>) -> i32 {
    match r {
        Ok(n) => n.min(i32::MAX as usize) as i32,
        Err(Error::Invalid) => invalid::fail(-1),
        Err(Error::Encoding) => {
            errno::set(EILSEQ);
            -1
        }
    }
}

/// `int __stdio_common_vfprintf(unsigned __int64 options, FILE *stream,
/// const char *format, _locale_t locale, va_list args)`
#[unsafe(no_mangle)]
pub extern "C" fn __stdio_common_vfprintf(options: u64, file: u64, format: u64, _locale: u64, va: u64) -> i32 {
    if file == 0 || format == 0 {
        return invalid::fail(-1);
    }
    stdio::with(file, -1, |s| {
        let failed = s.failed();
        let r = printf::format::<u8, _, _>(format, &mut GuestEnv { va }, &mut StreamOut { s }, &config(options));
        let n = to_result(r);
        if n >= 0 && s.failed() && !failed { -1 } else { n }
    })
}

/// `int __stdio_common_vfwprintf(unsigned __int64 options, FILE *stream,
/// const wchar_t *format, _locale_t locale, va_list args)`
#[unsafe(no_mangle)]
pub extern "C" fn __stdio_common_vfwprintf(options: u64, file: u64, format: u64, _locale: u64, va: u64) -> i32 {
    if file == 0 || format == 0 {
        return invalid::fail(-1);
    }
    stdio::with(file, -1, |s| {
        let failed = s.failed();
        let mut out = WideStreamOut { s, unmappable: false };
        let r = printf::format::<u16, _, _>(format, &mut GuestEnv { va }, &mut out, &config(options));
        if out.unmappable {
            errno::set(EILSEQ);
            return -1;
        }
        let n = to_result(r);
        if n >= 0 && s.failed() && !failed { -1 } else { n }
    })
}

fn common_vsprintf<C: Unit>(options: u64, buf: u64, count: u64, format: u64, va: u64) -> i32 {
    if format == 0 || (buf == 0 && count != 0) {
        return invalid::fail(-1);
    }
    let unit = if C::WIDE { 2 } else { 1 };
    let terminate = |at: u64| {
        if C::WIDE { ptr::write_u16(buf + 2 * at, 0) } else { ptr::write_u8(buf + at, 0) }
    };
    let mut out = BufOut { buf, cap: count, n: 0, unit };
    let r = printf::format::<C, _, _>(format, &mut GuestEnv { va }, &mut out, &config(options));
    let len = match r {
        Ok(n) => n as u64,
        Err(e) => {
            if count > 0 {
                terminate(0);
            }
            return to_result(Err(e));
        }
    };
    if options & STANDARD_SNPRINTF_BEHAVIOR != 0 {
        if count > 0 {
            terminate(len.min(count - 1));
        }
        return len.min(i32::MAX as u64) as i32;
    }
    if len < count {
        terminate(len);
        len as i32
    } else if len == count {
        len as i32
    } else {
        -1
    }
}

/// `int __stdio_common_vsprintf(unsigned __int64 options, char *buffer,
/// size_t count, const char *format, _locale_t locale, va_list args)`
#[unsafe(no_mangle)]
pub extern "C" fn __stdio_common_vsprintf(
    options: u64,
    buf: u64,
    count: u64,
    format: u64,
    _locale: u64,
    va: u64,
) -> i32 {
    common_vsprintf::<u8>(options, buf, count, format, va)
}

/// `int __stdio_common_vswprintf(unsigned __int64 options, wchar_t *buffer,
/// size_t count, const wchar_t *format, _locale_t locale, va_list args)`
#[unsafe(no_mangle)]
pub extern "C" fn __stdio_common_vswprintf(
    options: u64,
    buf: u64,
    count: u64,
    format: u64,
    _locale: u64,
    va: u64,
) -> i32 {
    common_vsprintf::<u16>(options, buf, count, format, va)
}

/// The `_s` buffer functions: the buffer and format must be given and the
/// count non-zero; output that does not fit with its terminator leaves an
/// empty string, reports an invalid parameter and gives -1 with `ERANGE`
/// ("sprintf_s", Microsoft Learn).
fn common_vsprintf_s<C: Unit>(options: u64, buf: u64, count: u64, format: u64, va: u64) -> i32 {
    if format == 0 || buf == 0 || count == 0 {
        if buf != 0 && count != 0 {
            ptr::write_u8(buf, 0);
        }
        return invalid::fail(-1);
    }
    let unit = if C::WIDE { 2 } else { 1 };
    let terminate = |at: u64| {
        if C::WIDE { ptr::write_u16(buf + 2 * at, 0) } else { ptr::write_u8(buf + at, 0) }
    };
    let mut out = BufOut { buf, cap: count, n: 0, unit };
    let r = printf::format::<C, _, _>(format, &mut GuestEnv { va }, &mut out, &config(options));
    match r {
        Ok(n) if (n as u64) < count => {
            terminate(n as u64);
            n as i32
        }
        Ok(_) => {
            terminate(0);
            invalid::parameter();
            errno::set(ERANGE);
            -1
        }
        Err(e) => {
            terminate(0);
            to_result(Err(e))
        }
    }
}

/// `int __stdio_common_vsprintf_s(unsigned __int64 options, char *buffer,
/// size_t count, const char *format, _locale_t locale, va_list args)`
#[unsafe(no_mangle)]
pub extern "C" fn __stdio_common_vsprintf_s(
    options: u64,
    buf: u64,
    count: u64,
    format: u64,
    _locale: u64,
    va: u64,
) -> i32 {
    common_vsprintf_s::<u8>(options, buf, count, format, va)
}

/// `int __stdio_common_vswprintf_s(unsigned __int64 options, wchar_t *buffer,
/// size_t count, const wchar_t *format, _locale_t locale, va_list args)`
#[unsafe(no_mangle)]
pub extern "C" fn __stdio_common_vswprintf_s(
    options: u64,
    buf: u64,
    count: u64,
    format: u64,
    _locale: u64,
    va: u64,
) -> i32 {
    common_vsprintf_s::<u16>(options, buf, count, format, va)
}
