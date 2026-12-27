//! The wide, secure and older stream functions (D1328) over the streams of
//! [`crate::stdio`].
//!
//! A wide function on a text stream moves characters of the locale's code
//! page, on a binary stream UTF-16 units (Learn, "Unicode stream I/O in text
//! and binary modes"); there are no Unicode streams (`ccs=`), as in ucrtbase
//! (D183). A character without a form in the code page is `EILSEQ`.
//!
//! `fopen_s` and `_wfopen_s` open files that others may not share (Learn,
//! "fopen_s": "aren't sharable"): `_SH_SECURE`, which lets a stream that only
//! reads share the file for reading.

use core::sync::atomic::Ordering;

use crt::fileinfo::share;
use guest_common::ptr::{self, GuestPtr, GuestSlice, Pod};
use nt_types::{Ptr, narrow, wide};

use crate::errno::{self, EBADF, EINVAL};
use crate::lowio;
use crate::stdio::{self, EOF, MAX_STREAMS, Stream, Text, stdin, stdout};
use crate::text::Vc;

/// `WEOF`.
const WEOF: u16 = 0xFFFF;

/// The units of the wide string at `s`.
fn units(s: u64) -> impl Iterator<Item = u16> {
    GuestSlice::new(GuestPtr::<u16>::new(s), ptr::wcslen(s)).iter()
}

// ------------------------------------------------------------- characters

/// `wint_t fgetwc(FILE *stream)`: `WEOF` at the end or after an error.
#[unsafe(no_mangle)]
pub extern "C" fn fgetwc(file: Ptr) -> u16 {
    stdio::with(wide(file), WEOF, |s| s.get_wide(Vc).map_or(WEOF, |r| r.unit as u16))
}

/// `wint_t getwc(FILE *stream)`
#[unsafe(no_mangle)]
pub extern "C" fn getwc(file: Ptr) -> u16 {
    fgetwc(file)
}

/// `wint_t getwchar(void)`
#[unsafe(no_mangle)]
pub extern "C" fn getwchar() -> u16 {
    fgetwc(narrow(stdin()))
}

/// `wint_t _fgetwchar(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _fgetwchar() -> u16 {
    getwchar()
}

/// `int _fgetchar(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _fgetchar() -> i32 {
    stdio::getchar()
}

/// `wint_t fputwc(wchar_t c, FILE *stream)`
#[unsafe(no_mangle)]
pub extern "C" fn fputwc(c: u16, file: Ptr) -> u16 {
    stdio::with(wide(file), WEOF, |s| if s.put_wide(Vc, [c].into_iter()).is_ok() { c } else { WEOF })
}

/// `wint_t putwc(wchar_t c, FILE *stream)`
#[unsafe(no_mangle)]
pub extern "C" fn putwc(c: u16, file: Ptr) -> u16 {
    fputwc(c, file)
}

/// `wint_t putwchar(wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn putwchar(c: u16) -> u16 {
    fputwc(c, narrow(stdout()))
}

/// `wint_t _fputwchar(wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn _fputwchar(c: u16) -> u16 {
    putwchar(c)
}

/// `int _fputchar(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn _fputchar(c: i32) -> i32 {
    stdio::putchar(c)
}

/// `wint_t ungetwc(wint_t c, FILE *stream)`: `c`, or `WEOF`.
#[unsafe(no_mangle)]
pub extern "C" fn ungetwc(c: u16, file: Ptr) -> u16 {
    if c == WEOF {
        return WEOF;
    }
    stdio::with(wide(file), WEOF, |s| {
        let Some((bytes, n)) = s.bytes_of(Vc, c) else {
            errno::set(errno::EILSEQ);
            return WEOF;
        };
        if s.unread(&bytes[..n]) { c } else { WEOF }
    })
}

/// `int _ungetc_nolock(int c, FILE *stream)`: `ungetc` for a caller that
/// holds the stream's lock.
#[unsafe(no_mangle)]
pub extern "C" fn _ungetc_nolock(c: i32, file: Ptr) -> i32 {
    stdio::ungetc(c, file)
}

/// `int _getw(FILE *stream)`: the next `int`, or `EOF`, which may also be the
/// `int` read (Learn).
#[unsafe(no_mangle)]
pub extern "C" fn _getw(file: Ptr) -> i32 {
    stdio::with(wide(file), EOF, |s| {
        let mut word = 0i32;
        if s.read(ptr::addr_of(&mut word), 4) == 4 { word } else { EOF }
    })
}

/// `int _putw(int binint, FILE *stream)`: the value written, or `EOF`.
#[unsafe(no_mangle)]
pub extern "C" fn _putw(value: i32, file: Ptr) -> i32 {
    stdio::with(wide(file), EOF, |s| {
        let mut word = value;
        if s.write(ptr::addr_of(&mut word), 4) == 4 { value } else { EOF }
    })
}

// ------------------------------------------------------------------ lines

/// `wchar_t *fgetws(wchar_t *str, int n, FILE *stream)`: up to `n - 1`
/// characters, through the first newline; NULL if the stream had nothing. An
/// `n` of 0 or 1 is as for `fgets`.
#[unsafe(no_mangle)]
pub extern "C" fn fgetws(str: Ptr, n: i32, file: Ptr) -> u64 {
    let str = wide(str);
    if n == 0 {
        return 0;
    }
    if str == 0 || n < 0 {
        errno::set(EINVAL);
        return 0;
    }
    let out = GuestPtr::<u16>::new(str);
    stdio::with(wide(file), 0, |s| {
        let mut i = 0;
        while i + 1 < n as usize {
            let Ok(r) = s.get_wide(Vc) else { break };
            out.add(i).write(r.unit as u16);
            i += 1;
            if r.unit == u32::from(b'\n') {
                break;
            }
        }
        if i == 0 && n > 1 {
            return 0;
        }
        out.add(i).write(0);
        str
    })
}

/// `int fputws(const wchar_t *str, FILE *stream)`: 0, or `EOF`; `WEOF`, 65535, for
/// no string (native run 52106714478, D1418).
#[unsafe(no_mangle)]
pub extern "C" fn fputws(str: Ptr, file: Ptr) -> i32 {
    let str = wide(str);
    if str == 0 {
        errno::set(EINVAL);
        return i32::from(u16::MAX);
    }
    stdio::with(wide(file), EOF, |s| if s.put_wide(Vc, units(str)).is_ok() { 0 } else { EOF })
}

/// `gets` and `_getws`: a line of stdin into the unbounded `buffer`, its
/// newline left out; 0 if there was nothing.
fn line<T: Default + Pod>(buffer: u64, next: impl Fn(Stream) -> Option<(u32, T)>) -> u64 {
    if buffer == 0 {
        errno::set(EINVAL);
        return 0;
    }
    let out = GuestPtr::<T>::new(buffer);
    stdio::with(stdin(), 0, |s| {
        let mut i = 0;
        loop {
            match next(s) {
                Some((u, _)) if u == u32::from(b'\n') => break,
                Some((_, c)) => {
                    out.add(i).write(c);
                    i += 1;
                }
                None if i == 0 => return 0,
                None => break,
            }
        }
        out.add(i).write(T::default());
        buffer
    })
}

/// `char *gets(char *buffer)`
#[unsafe(no_mangle)]
pub extern "C" fn gets(buffer: Ptr) -> u64 {
    line(wide(buffer), |s| s.read_byte().map(|b| (u32::from(b), b)))
}

/// `wchar_t *_getws(wchar_t *buffer)`
#[unsafe(no_mangle)]
pub extern "C" fn _getws(buffer: Ptr) -> u64 {
    line(wide(buffer), |s| s.get_wide(Vc).ok().map(|r| (r.unit, r.unit as u16)))
}

/// `int puts(const char *str)`: the string and a newline to stdout; 0, or
/// `EOF`.
#[unsafe(no_mangle)]
pub extern "C" fn puts(str: Ptr) -> i32 {
    let str = wide(str);
    if str == 0 {
        errno::set(EINVAL);
        return EOF;
    }
    let n = ptr::strlen(str) as u64;
    stdio::with(stdout(), EOF, |s| if s.write(str, n) == n && s.write_byte(b'\n') { 0 } else { EOF })
}

/// `int _putws(const wchar_t *str)`: 0, or `WEOF`.
#[unsafe(no_mangle)]
pub extern "C" fn _putws(str: Ptr) -> i32 {
    let str = wide(str);
    if str == 0 {
        errno::set(EINVAL);
        return i32::from(WEOF);
    }
    let line = units(str).chain([u16::from(b'\n')]);
    stdio::with(stdout(), i32::from(WEOF), |s| if s.put_wide(Vc, line).is_ok() { 0 } else { i32::from(WEOF) })
}

/// `void _wperror(const wchar_t *prefix)`: `prefix`, a colon and the message
/// of `errno` to stderr.
#[unsafe(no_mangle)]
pub extern "C" fn _wperror(prefix: Ptr) {
    let prefix = wide(prefix);
    let m = crt::errtext::message(errno::get());
    stdio::with(stdio::stderr(), (), |s| {
        if prefix != 0 && ptr::read_u16(prefix) != 0 {
            let _ = s.put_wide(Vc, units(prefix).chain(": ".encode_utf16()));
        }
        let _ = s.put_wide(Vc, m[..m.len() - 1].iter().chain(b"\n").map(|&b| u16::from(b)));
        s.flush();
    });
}

// ---------------------------------------------------------------- opening

/// `FILE *_fsopen(const char *path, const char *mode, int shflag)`
#[unsafe(no_mangle)]
pub extern "C" fn _fsopen(path: Ptr, mode: Ptr, shflag: i32) -> u64 {
    stdio::open_into(Text::narrow(wide(path)), Text::narrow(wide(mode)), shflag, 0)
}

/// `FILE *_wfsopen(const wchar_t *path, const wchar_t *mode, int shflag)`
#[unsafe(no_mangle)]
pub extern "C" fn _wfsopen(path: Ptr, mode: Ptr, shflag: i32) -> u64 {
    stdio::open_into(Text::wide(wide(path)), Text::wide(wide(mode)), shflag, 0)
}

/// `FILE *_wfopen(const wchar_t *path, const wchar_t *mode)`
#[unsafe(no_mangle)]
pub extern "C" fn _wfopen(path: Ptr, mode: Ptr) -> u64 {
    _wfsopen(path, mode, share::DENYNO)
}

/// `FILE *_wfdopen(int fd, const wchar_t *mode)`
#[unsafe(no_mangle)]
pub extern "C" fn _wfdopen(fd: i32, mode: Ptr) -> u64 {
    stdio::open_descriptor(fd, Text::wide(wide(mode)))
}

/// `FILE *_wfreopen(const wchar_t *path, const wchar_t *mode, FILE *stream)`
#[unsafe(no_mangle)]
pub extern "C" fn _wfreopen(path: Ptr, mode: Ptr, file: Ptr) -> u64 {
    stdio::reopen(Text::wide(wide(path)), Text::wide(wide(mode)), share::DENYNO, wide(file))
}

/// The `errno_t` of an `_s` form that stores its stream in `*out`.
fn stored(out: Ptr, open: impl FnOnce() -> u64) -> i32 {
    let out = wide(out);
    if out == 0 {
        errno::set(EINVAL);
        return EINVAL;
    }
    ptr::write_ptr(out, 0);
    let file = open();
    ptr::write_ptr(out, file);
    if file == 0 { errno::get() } else { 0 }
}

/// `errno_t fopen_s(FILE **pFile, const char *path, const char *mode)`
#[unsafe(no_mangle)]
pub extern "C" fn fopen_s(out: Ptr, path: Ptr, mode: Ptr) -> i32 {
    stored(out, || _fsopen(path, mode, share::SECURE))
}

/// `errno_t _wfopen_s(FILE **pFile, const wchar_t *path, const wchar_t *mode)`
#[unsafe(no_mangle)]
pub extern "C" fn _wfopen_s(out: Ptr, path: Ptr, mode: Ptr) -> i32 {
    stored(out, || _wfsopen(path, mode, share::SECURE))
}

/// `freopen_s` and `_wfreopen_s`, which leave the stream alone when an
/// argument is missing: a NULL path is `EBADF`, as in ucrtbase (D204).
/// Learn does not say how the file is shared; like `freopen` (inferred).
fn reopen_s(out: Ptr, path: Text, mode: Text, file: Ptr) -> i32 {
    stored(out, || {
        let e = match (path.addr, mode.addr, wide(file)) {
            (_, 0, _) | (_, _, 0) => EINVAL,
            (0, _, _) => EBADF,
            _ => return stdio::reopen(path, mode, share::DENYNO, wide(file)),
        };
        errno::set(e);
        0
    })
}

/// `errno_t freopen_s(FILE **stream, const char *path, const char *mode, FILE
/// *old)`
#[unsafe(no_mangle)]
pub extern "C" fn freopen_s(out: Ptr, path: Ptr, mode: Ptr, file: Ptr) -> i32 {
    reopen_s(out, Text::narrow(wide(path)), Text::narrow(wide(mode)), file)
}

/// `errno_t _wfreopen_s(FILE **stream, const wchar_t *path, const wchar_t
/// *mode, FILE *old)`
#[unsafe(no_mangle)]
pub extern "C" fn _wfreopen_s(out: Ptr, path: Ptr, mode: Ptr, file: Ptr) -> i32 {
    reopen_s(out, Text::wide(wide(path)), Text::wide(wide(mode)), file)
}

/// `errno_t tmpfile_s(FILE **pFilePtr)`: see [`stdio::tmpfile`].
#[unsafe(no_mangle)]
pub extern "C" fn tmpfile_s(out: Ptr) -> i32 {
    stored(out, || stdio::tmpfile())
}

// ------------------------------------------------------------ the streams

/// `errno_t clearerr_s(FILE *stream)`
#[unsafe(no_mangle)]
pub extern "C" fn clearerr_s(file: Ptr) -> i32 {
    if file == 0 {
        errno::set(EINVAL);
        return EINVAL;
    }
    stdio::clearerr(file);
    0
}

/// `void rewind(FILE *stream)`: to the beginning, the error and end-of-file
/// marks cleared.
#[unsafe(no_mangle)]
pub extern "C" fn rewind(file: Ptr) {
    stdio::with(wide(file), (), |s| {
        s.seek(0, 0);
        s.clear_marks();
        lowio::clear_eof(s.fd());
    });
}

/// `int _fcloseall(void)`: how many streams were closed, the standard ones not
/// among them.
#[unsafe(no_mangle)]
pub extern "C" fn _fcloseall() -> i32 {
    stdio::close_all()
}

/// `int _flushall(void)`: how many streams are open.
#[unsafe(no_mangle)]
pub extern "C" fn _flushall() -> i32 {
    stdio::flush_and_count()
}

/// `int _rmtmp(void)`: how many of `tmpfile`'s files were closed and so
/// deleted. Learn counts those "in the current directory"; here all of them,
/// which `tmpfile` made in one directory, the root.
#[unsafe(no_mangle)]
pub extern "C" fn _rmtmp() -> i32 {
    stdio::close_temporary()
}

/// `int _getmaxstdio(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getmaxstdio() -> i32 {
    MAX_STREAMS.load(Ordering::Relaxed) as i32
}

/// `int _setmaxstdio(int newmax)`: the new limit, from 20 streams to the 2,048
/// the descriptor table holds; else -1.
#[unsafe(no_mangle)]
pub extern "C" fn _setmaxstdio(newmax: i32) -> i32 {
    if !(20..=lowio::MAX_DESCRIPTORS as i32).contains(&newmax) {
        errno::set(EINVAL);
        return -1;
    }
    MAX_STREAMS.store(newmax as u32, Ordering::Relaxed);
    newmax
}
