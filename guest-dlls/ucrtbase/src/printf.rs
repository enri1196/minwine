//! `__stdio_common_v*printf`: `crt::printf` over guest memory (D106).
//!
//! The `va_list` is a pointer to 8-byte slots (Win64). Streams are locked
//! for the whole call. The buffer functions follow the options word:
//! with `STANDARD_SNPRINTF_BEHAVIOR` they are C's `vsnprintf` (always
//! terminated, the full length returned); without it they are
//! `_vsnprintf` as Microsoft documents it (terminated only if there is
//! room, -1 when the output did not fit). Each entry point has an `_o_`
//! twin over the same core (D154, D888, D890).

use core::sync::atomic::Ordering;
use guest_common::ptr::{PTR_BYTES, VaList};
use nt_types::Ptr;

use crt::printf::{self, Config, Env, Error, Out, STANDARD_SNPRINTF_BEHAVIOR, Unit};
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, EILSEQ, ERANGE, State};
use crate::stdio::{self, COUNT_OUTPUT, Stream};
use crate::{invalid, locale};

pub(crate) struct GuestEnv {
    args: VaList,
    /// The `va_list`'s first slot, for positional parameters (D182).
    base: u64,
    /// The CRT state whose locale converts `%ls`, `%S` and `%C` (D888, D890).
    st: State,
}

impl GuestEnv {
    pub(crate) fn new(va: u64) -> GuestEnv {
        GuestEnv::new_in(State::App, va)
    }

    /// The arguments at `va`, converted in CRT state `st`'s locale.
    pub(crate) fn new_in(st: State, va: u64) -> GuestEnv {
        GuestEnv { args: VaList::new(va), base: va, st }
    }
}

impl Env for GuestEnv {
    fn seek(&mut self, slot: usize) {
        self.args = VaList::new(self.base + PTR_BYTES * slot as u64);
    }
    // A `va_list` slot is a pointer's size (D1150).
    const X86: bool = cfg!(target_arch = "x86");

    fn arg(&mut self) -> u64 {
        self.args.arg()
    }
    fn arg64(&mut self) -> u64 {
        self.args.arg64()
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
        locale::mb_to_wide_in(self.st, bytes)
    }
    fn wide_to_mb(&self, c: u32) -> Option<([u8; 4], usize)> {
        locale::wide_to_mb_in(self.st, c)
    }
}

/// The configuration of the call: `_set_printf_count_output`'s one setting
/// serves both CRT states (r1 `printf-twin-app-count-on`, D888).
pub(crate) fn config(options: u64) -> Config {
    Config {
        options,
        mxcsr: crate::ptr::mxcsr(),
        count_output: COUNT_OUTPUT.load(Ordering::Relaxed) != 0,
        msvcrt_sizes: false,
        positional: false,
        t_size: true,
    }
}

/// The `_p` functions' configuration: positions allowed (D182).
pub(crate) fn config_p(options: u64) -> Config {
    Config { positional: true, ..config(options) }
}

/// Narrow output to a locked stream, its errors in `st`.
struct StreamOut<'a> {
    s: &'a Stream,
    st: State,
}

impl Out<u8> for StreamOut<'_> {
    fn put(&mut self, s: &[u8]) {
        self.s.write_in(self.st, s.as_ptr() as u64, s.len() as u64);
    }
}

/// Wide output to a locked stream: each character in the code page of
/// `st`'s locale, as UCRT does for a stream in ANSI text mode.
struct WideStreamOut<'a> {
    s: &'a Stream,
    st: State,
    unmappable: bool,
}

impl Out<u16> for WideStreamOut<'_> {
    fn put(&mut self, units: &[u16]) {
        let mut buf = [0u8; 512];
        let mut n = 0;
        for &u in units {
            match locale::wide_to_mb_in(self.st, u32::from(u)) {
                Some((b, k)) => {
                    buf[n..n + k].copy_from_slice(&b[..k]);
                    n += k;
                }
                None => self.unmappable = true,
            }
            if n > buf.len() - 4 {
                self.s.write_in(self.st, buf.as_ptr() as u64, n as u64);
                n = 0;
            }
        }
        self.s.write_in(self.st, buf.as_ptr() as u64, n as u64);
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

/// The result of a format in `st`: a refused `%n` or bad format reaches
/// `st`'s invalid-parameter handler (r1 `printf-plain-count-off
/// app-handler=1`, `printf-twin-count-off os-handler=1`, D888).
fn to_result(st: State, r: Result<usize, Error>) -> i32 {
    match r {
        Ok(n) => n.min(i32::MAX as usize) as i32,
        Err(Error::Invalid) => invalid::fail_in(st, -1),
        Err(Error::Encoding) => {
            errno::set_in(st, EILSEQ);
            -1
        }
    }
}

// Each entry point below and its OS-mode twin run one core with the CRT
// state first (D154, D888, D890): the twin converts in the OS locale and
// reports through the OS `errno` and handler; the stream table and
// `_set_printf_count_output` are the ones both states share (D888).

twin! {
    /// `int __stdio_common_vfprintf(unsigned __int64 options, FILE *stream,
    /// const char *format, _locale_t locale, va_list args)`
    __stdio_common_vfprintf, _o___stdio_common_vfprintf =>
        vfprintf_in(options: u64, file: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vfprintf_in(st: State, options: u64, file: u64, format: u64, _locale: u64, va: u64) -> i32 {
    vfprintf_with(st, file, format, va, &config(options))
}

fn vfprintf_with(st: State, file: u64, format: u64, va: u64, cfg: &Config) -> i32 {
    if file == 0 || format == 0 {
        return invalid::fail_in(st, -1);
    }
    stdio::with_in(st, file, -1, |s| {
        let failed = s.failed();
        let r = printf::format::<u8, _, _>(format, &mut GuestEnv::new_in(st, va), &mut StreamOut { s, st }, cfg);
        let n = to_result(st, r);
        if n >= 0 && s.failed() && !failed { -1 } else { n }
    })
}

twin! {
    /// `int __stdio_common_vfwprintf(unsigned __int64 options, FILE *stream,
    /// const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vfwprintf, _o___stdio_common_vfwprintf =>
        vfwprintf_in(options: u64, file: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vfwprintf_in(st: State, options: u64, file: u64, format: u64, _locale: u64, va: u64) -> i32 {
    vfwprintf_with(st, file, format, va, &config(options))
}

fn vfwprintf_with(st: State, file: u64, format: u64, va: u64, cfg: &Config) -> i32 {
    if file == 0 || format == 0 {
        return invalid::fail_in(st, -1);
    }
    stdio::with_in(st, file, -1, |s| {
        let failed = s.failed();
        let mut out = WideStreamOut { s, st, unmappable: false };
        let r = printf::format::<u16, _, _>(format, &mut GuestEnv::new_in(st, va), &mut out, cfg);
        if out.unmappable {
            errno::set_in(st, EILSEQ);
            return -1;
        }
        let n = to_result(st, r);
        if n >= 0 && s.failed() && !failed { -1 } else { n }
    })
}

fn common_vsprintf_with<C: Unit>(st: State, cfg: &Config, buf: u64, count: u64, format: u64, va: u64) -> i32 {
    let options = cfg.options;
    if format == 0 || (buf == 0 && count != 0) {
        return invalid::fail_in(st, -1);
    }
    let unit = if C::WIDE { 2 } else { 1 };
    let terminate = |at: u64| {
        if C::WIDE {
            GuestPtr::<u16>::new(buf).add(at as usize).write(0)
        } else {
            GuestPtr::<u8>::new(buf).add(at as usize).write(0)
        }
    };
    let mut out = BufOut { buf, cap: count, n: 0, unit };
    let r = printf::format::<C, _, _>(format, &mut GuestEnv::new_in(st, va), &mut out, cfg);
    let len = match r {
        Ok(n) => n as u64,
        Err(e) => {
            if count > 0 {
                terminate(0);
            }
            return to_result(st, Err(e));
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

fn vsprintf_in(st: State, options: u64, buf: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsprintf_with::<u8>(st, &config(options), buf, count, format, va)
}

twin! {
    /// `int __stdio_common_vsprintf(unsigned __int64 options, char *buffer,
    /// size_t count, const char *format, _locale_t locale, va_list args)`
    __stdio_common_vsprintf, _o___stdio_common_vsprintf =>
        vsprintf_in(options: u64, buf: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vswprintf_in(st: State, options: u64, buf: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsprintf_with::<u16>(st, &config(options), buf, count, format, va)
}

twin! {
    /// `int __stdio_common_vswprintf(unsigned __int64 options, wchar_t *buffer,
    /// size_t count, const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vswprintf, _o___stdio_common_vswprintf =>
        vswprintf_in(options: u64, buf: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

/// The `_s` buffer functions: the buffer and format must be given and the
/// count non-zero; output that does not fit with its terminator leaves an
/// empty string, reports an invalid parameter and gives -1 with `ERANGE`
/// ("sprintf_s", Microsoft Learn).
fn common_vsprintf_s<C: Unit>(st: State, options: u64, buf: u64, count: u64, format: u64, va: u64) -> i32 {
    if format == 0 || buf == 0 || count == 0 {
        if buf != 0 && count != 0 {
            ptr::write_u8(buf, 0);
        }
        return invalid::fail_in(st, -1);
    }
    let unit = if C::WIDE { 2 } else { 1 };
    let terminate = |at: u64| {
        if C::WIDE {
            GuestPtr::<u16>::new(buf).add(at as usize).write(0)
        } else {
            GuestPtr::<u8>::new(buf).add(at as usize).write(0)
        }
    };
    let mut out = BufOut { buf, cap: count, n: 0, unit };
    let r = printf::format::<C, _, _>(format, &mut GuestEnv::new_in(st, va), &mut out, &config(options));
    match r {
        Ok(n) if (n as u64) < count => {
            terminate(n as u64);
            n as i32
        }
        Ok(_) => {
            terminate(0);
            invalid::parameter_for(st);
            errno::set_in(st, ERANGE);
            -1
        }
        Err(e) => {
            terminate(0);
            to_result(st, Err(e))
        }
    }
}

fn vsprintf_s_in(st: State, options: u64, buf: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsprintf_s::<u8>(st, options, buf, count, format, va)
}

twin! {
    /// `int __stdio_common_vsprintf_s(unsigned __int64 options, char *buffer,
    /// size_t count, const char *format, _locale_t locale, va_list args)`
    __stdio_common_vsprintf_s, _o___stdio_common_vsprintf_s =>
        vsprintf_s_in(options: u64, buf: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vswprintf_s_in(st: State, options: u64, buf: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsprintf_s::<u16>(st, options, buf, count, format, va)
}

twin! {
    /// `int __stdio_common_vswprintf_s(unsigned __int64 options, wchar_t *buffer,
    /// size_t count, const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vswprintf_s, _o___stdio_common_vswprintf_s =>
        vswprintf_s_in(options: u64, buf: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

// ------------------------------------------------ positional and secure forms (D182)

fn vfprintf_p_in(st: State, options: u64, file: u64, format: u64, _locale: u64, va: u64) -> i32 {
    vfprintf_with(st, file, format, va, &config_p(options))
}

twin! {
    /// `int __stdio_common_vfprintf_p(options, FILE *stream, const char *format,
    /// _locale_t locale, va_list args)`: `%n$` and `*n$` positions.
    __stdio_common_vfprintf_p, _o___stdio_common_vfprintf_p =>
        vfprintf_p_in(options: u64, file: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vfwprintf_p_in(st: State, options: u64, file: u64, format: u64, _locale: u64, va: u64) -> i32 {
    vfwprintf_with(st, file, format, va, &config_p(options))
}

twin! {
    /// `int __stdio_common_vfwprintf_p(options, FILE *stream, const wchar_t *format,
    /// _locale_t locale, va_list args)`
    __stdio_common_vfwprintf_p, _o___stdio_common_vfwprintf_p =>
        vfwprintf_p_in(options: u64, file: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vsprintf_p_in(st: State, options: u64, buf: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsprintf_with::<u8>(st, &config_p(options), buf, count, format, va)
}

twin! {
    /// `int __stdio_common_vsprintf_p(options, char *buffer, size_t count,
    /// const char *format, _locale_t locale, va_list args)`: the buffer rules
    /// of `__stdio_common_vsprintf`, with positions.
    __stdio_common_vsprintf_p, _o___stdio_common_vsprintf_p =>
        vsprintf_p_in(options: u64, buf: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vswprintf_p_in(st: State, options: u64, buf: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsprintf_with::<u16>(st, &config_p(options), buf, count, format, va)
}

twin! {
    /// `int __stdio_common_vswprintf_p(options, wchar_t *buffer, size_t count,
    /// const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vswprintf_p, _o___stdio_common_vswprintf_p =>
        vswprintf_p_in(options: u64, buf: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

twin! {
    /// `int __stdio_common_vfprintf_s(options, FILE *stream, const char *format,
    /// _locale_t locale, va_list args)`: Learn's `fprintf_s` checks the format
    /// for valid specifications (handler, -1, `EINVAL`), which the engine
    /// already does for every UCRT printf; positions are not accepted.
    __stdio_common_vfprintf_s, _o___stdio_common_vfprintf_s =>
        vfprintf_in(options: u64, file: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

twin! {
    /// `int __stdio_common_vfwprintf_s(options, FILE *stream, const wchar_t *format,
    /// _locale_t locale, va_list args)`
    __stdio_common_vfwprintf_s, _o___stdio_common_vfwprintf_s =>
        vfwprintf_in(options: u64, file: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

/// Learn's `_vsnprintf_s` behaviour summary: `count` limits the
/// characters written, `_TRUNCATE` writes what fits; output that does not
/// fit the buffer without `_TRUNCATE` empties it, runs the handler and is
/// -1 with `ERANGE`.
fn common_vsnprintf_s<C: Unit>(st: State, options: u64, buf: u64, size: u64, count: u64, format: u64, va: u64) -> i32 {
    if format == 0 {
        return invalid::fail_in(st, -1);
    }
    if buf == 0 {
        return if size == 0 && count == 0 { 0 } else { invalid::fail_in(st, -1) };
    }
    if size == 0 {
        return invalid::fail_in(st, -1);
    }
    let unit = if C::WIDE { 2 } else { 1 };
    let terminate = |at: u64| {
        if C::WIDE {
            GuestPtr::<u16>::new(buf).add(at as usize).write(0)
        } else {
            GuestPtr::<u8>::new(buf).add(at as usize).write(0)
        }
    };
    if count == 0 {
        terminate(0);
        return -1;
    }
    let truncate = count == crt::secure::TRUNCATE;
    // What may be stored before the terminator.
    let cap = if truncate || count >= size { size - 1 } else { count };
    let mut out = BufOut { buf, cap, n: 0, unit };
    let len = match printf::format::<C, _, _>(format, &mut GuestEnv::new_in(st, va), &mut out, &config(options)) {
        Ok(n) => n as u64,
        Err(e) => {
            terminate(out.n.min(cap));
            return to_result(st, Err(e));
        }
    };
    if len <= cap {
        terminate(len);
        return len.min(i32::MAX as u64) as i32;
    }
    if truncate || count < size {
        terminate(cap);
        return -1;
    }
    terminate(0);
    invalid::parameter_for(st);
    errno::set_in(st, ERANGE);
    -1
}

#[allow(clippy::too_many_arguments)]
fn vsnprintf_s_in(st: State, options: u64, buf: u64, size: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsnprintf_s::<u8>(st, options, buf, size, count, format, va)
}

twin! {
    /// `int __stdio_common_vsnprintf_s(options, char *buffer, size_t size,
    /// size_t count, const char *format, _locale_t locale, va_list args)`
    __stdio_common_vsnprintf_s, _o___stdio_common_vsnprintf_s =>
        vsnprintf_s_in(options: u64, buf: Ptr, size: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

#[allow(clippy::too_many_arguments)]
fn vsnwprintf_s_in(
    st: State,
    options: u64,
    buf: u64,
    size: u64,
    count: u64,
    format: u64,
    _locale: u64,
    va: u64,
) -> i32 {
    common_vsnprintf_s::<u16>(st, options, buf, size, count, format, va)
}

twin! {
    /// `int __stdio_common_vsnwprintf_s(options, wchar_t *buffer, size_t size,
    /// size_t count, const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vsnwprintf_s, _o___stdio_common_vsnwprintf_s =>
        vsnwprintf_s_in(options: u64, buf: Ptr, size: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}
