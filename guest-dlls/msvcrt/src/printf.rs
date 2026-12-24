//! msvcrt's printf and scanf family over `crt::printf` and `crt::scanf`
//! (D103, D106, D119).
//!
//! The legacy options: three-digit exponents (`1.000000e+000`),
//! infinities and NaNs spelled `1.#INF`, `1.#QNAN`, `1.#IND` and `1.#SNAN`
//! (rounded as digits, so `%.2f` of infinity is `1.#J`), exact ties
//! rounded away from zero, `hh` read as `h`, and `%n` allowed. A `va_list` is a pointer to
//! 8-byte slots on Win64, 4-byte ones on x86. `fprintf`, `sprintf` and `sscanf` are variadic:
//! their exports are the thunks in [`crate::ptr`], which call the `*_va`
//! functions here with the address of the first variadic slot. A stream
//! is locked for the whole call.
//!
//! Not as on Windows: digits past the 17th significant one are exact
//! here (`%.20f` of 0.1 is `0.10000000000000000555`), as the pinned Wine
//! prints them; Windows' msvcrt was not observed. A bad format
//! specification makes the call return -1 with `EINVAL`.

use crt::printf::{
    self, Config, Env, Error, LEGACY_MSVCRT_COMPATIBILITY, LEGACY_THREE_DIGIT_EXPONENTS, LEGACY_WIDE_SPECIFIERS, Out,
};
use crt::scanf::{self, Scan};
use guest_common::ptr::{self, GuestPtr, VaList};
use nt_types::Ptr;

use crate::errno::{self, EILSEQ, EINVAL};
use crate::stdio::{self, Stream};

/// The options word of msvcrt's printf.
const OPTIONS: u64 = LEGACY_MSVCRT_COMPATIBILITY | LEGACY_THREE_DIGIT_EXPONENTS | LEGACY_WIDE_SPECIFIERS;

fn config() -> Config {
    Config {
        options: OPTIONS,
        mxcsr: crate::ptr::mxcsr(),
        count_output: true,
        msvcrt_sizes: true,
        positional: false,
        t_size: false,
    }
}

struct GuestEnv {
    va: VaList,
}

impl Env for GuestEnv {
    const X86: bool = cfg!(target_arch = "x86");
    fn arg(&mut self) -> u64 {
        self.va.arg()
    }
    fn arg64(&mut self) -> u64 {
        self.va.arg64()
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
    // D177: use msvcrt-owned C/1252/UTF8 state.
    fn mb_to_wide(&self, bytes: &[u8]) -> Option<([u16; 2], usize, usize)> {
        crate::locale::mb_to_wide(bytes)
    }
    fn wide_to_mb(&self, c: u32) -> Option<([u8; 4], usize)> {
        crate::locale::wide_to_mb(c)
    }
}

/// Output to a locked stream.
struct StreamOut {
    s: Stream,
}

impl Out<u8> for StreamOut {
    fn put(&mut self, s: &[u8]) {
        self.s.write(s.as_ptr() as u64, s.len() as u64);
    }
}

/// Output to a caller's buffer of `cap` bytes, counting everything.
struct BufOut {
    buf: u64,
    cap: u64,
    n: u64,
}

impl Out<u8> for BufOut {
    fn put(&mut self, s: &[u8]) {
        let k = (s.len() as u64).min(self.cap.saturating_sub(self.n));
        if k > 0 {
            ptr::copy(self.buf + self.n, s.as_ptr() as u64, k);
        }
        self.n += s.len() as u64;
    }
}

fn to_result(r: Result<usize, Error>) -> i32 {
    match r {
        Ok(n) => n.min(i32::MAX as usize) as i32,
        Err(Error::Invalid) => {
            errno::set(EINVAL);
            -1
        }
        Err(Error::Encoding) => {
            errno::set(EILSEQ);
            -1
        }
    }
}

/// `int vfprintf(FILE *stream, const char *format, va_list args)`
#[unsafe(no_mangle)]
pub extern "C" fn vfprintf(file: Ptr, format: Ptr, va: Ptr) -> i32 {
    let file = nt_types::wide(file);
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    if format == 0 {
        errno::set(EINVAL);
        return -1;
    }
    stdio::with(file, -1, |s| {
        let failed = s.failed();
        let r =
            printf::format::<u8, _, _>(format, &mut GuestEnv { va: VaList::new(va) }, &mut StreamOut { s }, &config());
        let n = to_result(r);
        if n >= 0 && s.failed() && !failed { -1 } else { n }
    })
}

/// `fprintf`'s body: `int fprintf(FILE *stream, const char *format, ...)`.
pub extern "C" fn fprintf_va(file: Ptr, format: Ptr, va: Ptr) -> i32 {
    let file = nt_types::wide(file);
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    vfprintf(nt_types::narrow(file), nt_types::narrow(format), nt_types::narrow(va))
}

/// Format into `count` bytes at `buf`: the length of the whole output, or
/// the error's -1.
fn format_into(buf: u64, count: u64, format: u64, va: u64) -> Result<u64, i32> {
    let mut out = BufOut { buf, cap: count, n: 0 };
    match printf::format::<u8, _, _>(format, &mut GuestEnv { va: VaList::new(va) }, &mut out, &config()) {
        Ok(n) => Ok(n as u64),
        Err(e) => Err(to_result(Err(e))),
    }
}

/// `int _vsnprintf(char *buffer, size_t count, const char *format, va_list
/// args)`, as Microsoft documents it: the output is terminated only if
/// there is room; the result is its length, or -1 if it did not fit. A
/// NULL buffer with `count` 0 gives the length the output needs.
#[unsafe(no_mangle)]
pub extern "C" fn _vsnprintf(buf: Ptr, count: Ptr, format: Ptr, va: Ptr) -> i32 {
    let buf = nt_types::wide(buf);
    let count = nt_types::wide(count);
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    if format == 0 || (buf == 0 && count != 0) {
        errno::set(EINVAL);
        return -1;
    }
    let len = match format_into(buf, count, format, va) {
        Ok(n) => n,
        Err(e) => return e,
    };
    if buf == 0 || len == count {
        len.min(i32::MAX as u64) as i32
    } else if len < count {
        GuestPtr::<u8>::new(buf).add(len as usize).write(0);
        len as i32
    } else {
        -1
    }
}

/// [`BufOut`] in UTF-16 units.
#[cfg(target_arch = "x86")]
struct WideOut {
    buf: u64,
    cap: u64,
    n: u64,
}

#[cfg(target_arch = "x86")]
impl Out<u16> for WideOut {
    fn put(&mut self, s: &[u16]) {
        let k = (s.len() as u64).min(self.cap.saturating_sub(self.n));
        if k > 0 {
            ptr::copy(self.buf + 2 * self.n, s.as_ptr() as u64, 2 * k);
        }
        self.n += s.len() as u64;
    }
}

/// `int _vsnwprintf(wchar_t *buffer, size_t count, const wchar_t *format,
/// va_list args)`: [`_vsnprintf`]'s rules in UTF-16 units. Only the 32-bit
/// DLL exports it: Microsoft's XAudio2_7.dll imports it (D1187).
#[cfg(target_arch = "x86")]
#[unsafe(no_mangle)]
pub extern "C" fn _vsnwprintf(buf: Ptr, count: Ptr, format: Ptr, va: Ptr) -> i32 {
    let buf = nt_types::wide(buf);
    let count = nt_types::wide(count);
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    if format == 0 || (buf == 0 && count != 0) {
        errno::set(EINVAL);
        return -1;
    }
    let mut out = WideOut { buf, cap: count, n: 0 };
    let r = printf::format::<u16, _, _>(format, &mut GuestEnv { va: VaList::new(va) }, &mut out, &config());
    let len = match r {
        Ok(n) => n as u64,
        Err(e) => return to_result(Err(e)),
    };
    if buf == 0 || len == count {
        len.min(i32::MAX as u64) as i32
    } else if len < count {
        GuestPtr::<u16>::new(buf).add(len as usize).write(0);
        len as i32
    } else {
        -1
    }
}

/// `int _vscprintf(const char *format, va_list args)`: the length of the
/// output, without the terminating NUL.
#[unsafe(no_mangle)]
pub extern "C" fn _vscprintf(format: Ptr, va: Ptr) -> i32 {
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    if format == 0 {
        errno::set(EINVAL);
        return -1;
    }
    match format_into(0, 0, format, va) {
        Ok(n) => n.min(i32::MAX as u64) as i32,
        Err(e) => e,
    }
}

/// `sprintf`'s body: `int sprintf(char *buffer, const char *format, ...)`,
/// with no bound on the buffer.
pub extern "C" fn sprintf_va(buf: Ptr, format: Ptr, va: Ptr) -> i32 {
    let buf = nt_types::wide(buf);
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    if buf == 0 || format == 0 {
        errno::set(EINVAL);
        return -1;
    }
    match format_into(buf, u64::MAX, format, va) {
        Ok(n) => {
            GuestPtr::<u8>::new(buf).add(n as usize).write(0);
            n.min(i32::MAX as u64) as i32
        }
        Err(e) => e,
    }
}

/// `int vsprintf(char *buffer, const char *format, va_list args)`:
/// `sprintf` with a `va_list`.
#[unsafe(no_mangle)]
pub extern "C" fn vsprintf(buf: Ptr, format: Ptr, va: Ptr) -> i32 {
    let buf = nt_types::wide(buf);
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    sprintf_va(nt_types::narrow(buf), nt_types::narrow(format), nt_types::narrow(va))
}

/// The input string and format of `sscanf` in guest memory, read no
/// further than their NULs, and its `va_list`.
struct GuestScan {
    input: u64,
    input_len: usize,
    format: u64,
    format_len: usize,
    va: VaList,
}

impl Scan for GuestScan {
    const X86: bool = cfg!(target_arch = "x86");
    fn fmt(&self, i: usize) -> u32 {
        if i < self.format_len { u32::from(GuestPtr::<u8>::new(self.format).add(i).read()) } else { 0 }
    }
    fn input(&self, i: usize) -> Option<u32> {
        (i < self.input_len).then(|| u32::from(GuestPtr::<u8>::new(self.input).add(i).read()))
    }
    fn arg(&mut self) -> u64 {
        self.va.arg()
    }
    fn store(&mut self, addr: u64, value: u64, size: usize) {
        match size {
            1 => ptr::write_u8(addr, value as u8),
            2 => ptr::write_u16(addr, value as u16),
            4 => ptr::write_u32(addr, value as u32),
            _ => ptr::write_u64(addr, value),
        }
    }
}

/// `sscanf`'s body: `int sscanf(const char *input, const char *format,
/// ...)`: the number of fields assigned, or `EOF` if the input ended
/// before the first conversion.
pub extern "C" fn sscanf_va(input: Ptr, format: Ptr, va: Ptr) -> i32 {
    let input = nt_types::wide(input);
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    if input == 0 || format == 0 {
        errno::set(EINVAL);
        return scanf::EOF;
    }
    let mut s = GuestScan {
        input,
        input_len: ptr::strlen(input),
        format,
        format_len: ptr::strlen(format),
        va: VaList::new(va),
    };
    scanf::scan(&mut s)
}
