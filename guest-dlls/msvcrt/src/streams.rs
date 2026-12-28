//! The stream functions (D105, D1328, D1464): [`crt_text::stdio`]'s over msvcrt's
//! streams.
//!
//! A wide function on a text stream moves characters of the locale's code
//! page, on a binary stream UTF-16 units (Learn, "Unicode stream I/O in text
//! and binary modes"); there are no Unicode streams (`ccs=`), as in ucrtbase
//! (D183).

use core::sync::atomic::Ordering;

use crt_text::names::narrow_text;
use crt_text::ptr::cstr;
use crt_text::stdio::*;
use guest_common::ptr::GuestPtr;

use crate::errno::{self, EINVAL};
use crate::lowio::MAX_DESCRIPTORS;
use crate::stdio::MAX_STREAMS;
use crate::text::Vc;

// Bytes and characters.
text! {
    /// `size_t fwrite(const void *buffer, size_t size, size_t count, FILE *stream)`
    fwrite => fwrite_in(buffer: GuestPtr<u8>, size: usize, count: usize, file: FilePtr) -> usize;
    /// `size_t fread(void *buffer, size_t size, size_t count, FILE *stream)`
    fread => fread_in(buffer: GuestPtr<u8>, size: usize, count: usize, file: FilePtr) -> usize;
    /// `int fputc(int c, FILE *stream)`
    fputc => fputc_in(c: i32, file: FilePtr) -> i32;
    /// `int putc(int c, FILE *stream)`
    putc => fputc_in(c: i32, file: FilePtr) -> i32;
    /// `int _flsbuf(int c, FILE *stream)`: what the `putc` macro calls when
    /// `_cnt`, which it has taken below zero, runs out: `c` is written with what
    /// the full buffer holds.
    _flsbuf => fputc_in(c: i32, file: FilePtr) -> i32;
    /// `int putchar(int c)`
    putchar => putchar_in(c: i32) -> i32;
    /// `int _fputchar(int c)`
    _fputchar => putchar_in(c: i32) -> i32;
    /// `int fgetc(FILE *stream)`
    fgetc => fgetc_in(file: FilePtr) -> i32;
    /// `int getc(FILE *stream)`
    getc => fgetc_in(file: FilePtr) -> i32;
    /// `int _filbuf(FILE *stream)`: what the `getc` macro calls when `_cnt`
    /// runs out: the buffer is filled again, and its first byte taken.
    _filbuf => filbuf_in(file: FilePtr) -> i32;
    /// `int getchar(void)`
    getchar => getchar_in() -> i32;
    /// `int _fgetchar(void)`
    _fgetchar => getchar_in() -> i32;
    /// `int ungetc(int c, FILE *stream)`: the next read, or the `getc` macro, finds `c`.
    ungetc => ungetc_in(c: i32, file: FilePtr) -> i32;
    /// `int _ungetc_nolock(int c, FILE *stream)`: `ungetc` for a caller that
    /// holds the stream's lock.
    _ungetc_nolock => ungetc_nolock_in(c: i32, file: FilePtr) -> i32;
    /// `int _getw(FILE *stream)`: the next `int`, or `EOF`, which may also be the
    /// `int` read (Learn).
    _getw => getw_in(file: FilePtr) -> i32;
    /// `int _putw(int binint, FILE *stream)`: the value written, or `EOF`.
    _putw => putw_in(value: i32, file: FilePtr) -> i32;
    /// `wint_t fgetwc(FILE *stream)`: `WEOF` at the end or after an error.
    fgetwc => fgetwc_in(file: FilePtr) -> u16;
    /// `wint_t getwc(FILE *stream)`
    getwc => fgetwc_in(file: FilePtr) -> u16;
    /// `wint_t getwchar(void)`
    getwchar => getwchar_in() -> u16;
    /// `wint_t _fgetwchar(void)`
    _fgetwchar => getwchar_in() -> u16;
    /// `wint_t fputwc(wchar_t c, FILE *stream)`
    fputwc => fputwc_in(c: u16, file: FilePtr) -> u16;
    /// `wint_t putwc(wchar_t c, FILE *stream)`
    putwc => fputwc_in(c: u16, file: FilePtr) -> u16;
    /// `wint_t putwchar(wchar_t c)`
    putwchar => putwchar_in(c: u16) -> u16;
    /// `wint_t _fputwchar(wchar_t c)`
    _fputwchar => putwchar_in(c: u16) -> u16;
    /// `wint_t ungetwc(wint_t c, FILE *stream)`: `c`, or `WEOF`.
    ungetwc => ungetwc_in(c: u16, file: FilePtr) -> u16;
}

// Lines.
text! {
    /// `char *fgets(char *buffer, int n, FILE *stream)`: up to `n - 1` bytes,
    /// through the first newline; NULL if the stream had nothing. An `n` of 0 is
    /// NULL without an error, one of 1 an empty string (native run r1,
    /// 51923981536).
    fgets => fgets_in(buffer: GuestPtr<u8>, n: i32, file: FilePtr) -> GuestPtr<u8>;
    /// `wchar_t *fgetws(wchar_t *str, int n, FILE *stream)`: as `fgets`, in characters.
    fgetws => fgetws_in(buffer: GuestPtr<u16>, n: i32, file: FilePtr) -> GuestPtr<u16>;
    /// `int fputs(const char *str, FILE *stream)`: 0, or `EOF`.
    fputs => fputs_in(text: GuestPtr<u8>, file: FilePtr) -> i32;
    /// `int fputws(const wchar_t *str, FILE *stream)`: 0, or `EOF`; `WEOF`, 65535, for
    /// no string (native run 52106714478, D1418).
    fputws => fputws_in(text: GuestPtr<u16>, file: FilePtr) -> i32;
    /// `int puts(const char *str)`: the string and a newline to stdout; 0, or
    /// `EOF`.
    puts => puts_in(text: GuestPtr<u8>) -> i32;
    /// `int _putws(const wchar_t *str)`: 0, or `WEOF`.
    _putws => putws_in(text: GuestPtr<u16>) -> i32;
    /// `char *gets(char *buffer)`: a line of stdin without its newline; the
    /// buffer has no bound.
    gets => gets_in(buffer: GuestPtr<u8>) -> GuestPtr<u8>;
    /// `wchar_t *_getws(wchar_t *buffer)`
    _getws => getws_in(buffer: GuestPtr<u16>) -> GuestPtr<u16>;
}

/// `void _wperror(const wchar_t *prefix)`: `prefix`, a colon and the message
/// of `errno` to stderr.
#[unsafe(no_mangle)]
pub extern "C" fn _wperror(prefix: GuestPtr<u16>) {
    let error = errno::get();
    let narrow = if prefix.is_null() { None } else { narrow_text(Vc, crate::locale::file_codepage(), prefix) };
    // A prefix that does not convert is none, not the error to tell of.
    errno::set(error);
    crate::string::report(narrow.as_ref().map_or(&[], |text| cstr(text.ptr())));
}

// Opening and closing.
text! {
    /// `FILE *fopen(const char *path, const char *mode)`
    fopen => fopen_in(path: GuestPtr<u8>, mode: GuestPtr<u8>) -> FilePtr;
    /// `FILE *_wfopen(const wchar_t *path, const wchar_t *mode)`
    _wfopen => fopen_in(path: GuestPtr<u16>, mode: GuestPtr<u16>) -> FilePtr;
    /// `FILE *_fsopen(const char *path, const char *mode, int shflag)`
    _fsopen => fsopen_in(path: GuestPtr<u8>, mode: GuestPtr<u8>, shflag: i32) -> FilePtr;
    /// `FILE *_wfsopen(const wchar_t *path, const wchar_t *mode, int shflag)`
    _wfsopen => fsopen_in(path: GuestPtr<u16>, mode: GuestPtr<u16>, shflag: i32) -> FilePtr;
    /// `errno_t fopen_s(FILE **pFile, const char *path, const char *mode)`: the file is not
    /// shared (Learn, "fopen_s": "aren't sharable"), but for reading by a stream that
    /// only reads.
    fopen_s => fopen_s_in(out: GuestPtr<FilePtr>, path: GuestPtr<u8>, mode: GuestPtr<u8>) -> i32;
    /// `errno_t _wfopen_s(FILE **pFile, const wchar_t *path, const wchar_t *mode)`
    _wfopen_s => fopen_s_in(out: GuestPtr<FilePtr>, path: GuestPtr<u16>, mode: GuestPtr<u16>) -> i32;
    /// `FILE *freopen(const char *path, const char *mode, FILE *stream)`:
    /// `stream` is closed (errors ignored) and opened again on `path`; NULL
    /// leaves it closed.
    freopen => freopen_in(path: GuestPtr<u8>, mode: GuestPtr<u8>, file: FilePtr) -> FilePtr;
    /// `FILE *_wfreopen(const wchar_t *path, const wchar_t *mode, FILE *stream)`
    _wfreopen => freopen_in(path: GuestPtr<u16>, mode: GuestPtr<u16>, file: FilePtr) -> FilePtr;
    /// `errno_t freopen_s(FILE **stream, const char *path, const char *mode, FILE *old)`
    freopen_s => freopen_s_in(out: GuestPtr<FilePtr>, path: GuestPtr<u8>, mode: GuestPtr<u8>, file: FilePtr) -> i32;
    /// `errno_t _wfreopen_s(FILE **stream, const wchar_t *path, const wchar_t *mode, FILE *old)`
    _wfreopen_s => freopen_s_in(out: GuestPtr<FilePtr>, path: GuestPtr<u16>, mode: GuestPtr<u16>, file: FilePtr) -> i32;
    /// `FILE *_fdopen(int fd, const char *mode)`: a stream over an open
    /// descriptor, whose translation mode stays as it is.
    _fdopen => fdopen_in(fd: i32, mode: GuestPtr<u8>) -> FilePtr;
    /// `FILE *_wfdopen(int fd, const wchar_t *mode)`
    _wfdopen => fdopen_in(fd: i32, mode: GuestPtr<u16>) -> FilePtr;
    /// `FILE *tmpfile(void)`: a new file, with a unique name, in the root
    /// directory of the current drive (Learn, "tmpfile"), `w+b` and deleted when the
    /// stream is closed or the process ends.
    tmpfile => tmpfile_in() -> FilePtr;
    /// `errno_t tmpfile_s(FILE **pFilePtr)`
    tmpfile_s => tmpfile_s_in(out: GuestPtr<FilePtr>) -> i32;
    /// `int fclose(FILE *stream)`
    fclose => fclose_in(file: FilePtr) -> i32;
    /// `int _fcloseall(void)`: how many streams were closed, the standard ones not
    /// among them.
    _fcloseall => fcloseall_in() -> i32;
    /// `int _rmtmp(void)`: how many of `tmpfile`'s files were closed and so
    /// deleted. Learn counts those "in the current directory"; here all of them,
    /// which `tmpfile` made in one directory, the root.
    _rmtmp => rmtmp_in() -> i32;
}

// The buffer, the position and the marks.
text! {
    /// `int fflush(FILE *stream)`: NULL flushes every stream.
    fflush => fflush_in(file: FilePtr) -> i32;
    /// `int _flushall(void)`: how many streams are open.
    _flushall => flushall_in() -> i32;
    /// `int setvbuf(FILE *stream, char *buffer, int mode, size_t size)`: line
    /// buffering is full buffering on Windows (Learn).
    setvbuf => setvbuf_in(file: FilePtr, buffer: GuestPtr<u8>, mode: i32, size: usize) -> i32;
    /// `void setbuf(FILE *stream, char *buffer)`
    setbuf => setbuf_in(file: FilePtr, buffer: GuestPtr<u8>);
    /// `int fseek(FILE *stream, long offset, int origin)`
    fseek => fseek_in(file: FilePtr, offset: i32, origin: i32) -> i32;
    /// `long ftell(FILE *stream)`: -1 with `EINVAL` past `LONG_MAX`.
    ftell => ftell_in(file: FilePtr) -> i32;
    /// `int fgetpos(FILE *stream, fpos_t *pos)`: `fpos_t` is a 64-bit offset.
    fgetpos => fgetpos_in(file: FilePtr, pos: GuestPtr<i64>) -> i32;
    /// `int fsetpos(FILE *stream, const fpos_t *pos)`
    fsetpos => fsetpos_in(file: FilePtr, pos: GuestPtr<i64>) -> i32;
    /// `void rewind(FILE *stream)`: to the beginning, the marks cleared.
    rewind => rewind_in(file: FilePtr);
    /// `int _fileno(FILE *stream)`
    _fileno => fileno_in(file: FilePtr) -> i32;
    /// `int feof(FILE *stream)`: `_IOEOF` of `_flag`, as the macro reads it.
    feof => feof_in(file: FilePtr) -> i32;
    /// `int ferror(FILE *stream)`: `_IOERR` of `_flag`.
    ferror => ferror_in(file: FilePtr) -> i32;
    /// `void clearerr(FILE *stream)`
    clearerr => clearerr_in(file: FilePtr);
    /// `errno_t clearerr_s(FILE *stream)`
    clearerr_s => clearerr_s_in(file: FilePtr) -> i32;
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
    match usize::try_from(newmax) {
        Ok(most) if (20..=MAX_DESCRIPTORS).contains(&most) => MAX_STREAMS.store(most, Ordering::Relaxed),
        _ => {
            errno::set(EINVAL);
            return -1;
        }
    }
    newmax
}
