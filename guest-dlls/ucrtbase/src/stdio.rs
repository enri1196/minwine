//! Streams (D105): the table of `FILE`s. What the functions do is
//! [`crt_text::stdio`].
//!
//! UCRT's `FILE` is opaque, and programs reach the standard streams only through
//! `__acrt_iob_func`. Both CRT states share the table; each `_o_` twin reports its
//! errors in the OS state (D154, D887).

use core::sync::atomic::{AtomicI32, AtomicUsize, Ordering};

use crt_text::invalid;
use crt_text::lock::hold;
use crt_text::names::tmpnam_s_at;
use crt_text::stdio::*;
use guest_common::atomic::{Atomic, variable};
use guest_common::handle::Handle;
use guest_common::ptr::GuestPtr;
use guest_common::sync::CriticalSectionStorage;
use nt_types::abi::RtlCriticalSection;

use crate::errno::{self, EINVAL, ENOMEM, State};
use crate::imports::RtlInitializeCriticalSection;

/// Most streams the table holds. Windows' holds 8,192 (partial: `_setmaxstdio`
/// beyond this is `ENOMEM`).
const MAX_STREAMS: usize = 512;

/// A `char *` that `_get_stream_buffer_pointers` tells of.
type Shown = GuestPtr<GuestPtr<u8>>;

/// What goes with a `FILE` of the table.
struct Slot {
    lock: CriticalSectionStorage,
    /// [`Owner`]
    owner: Atomic<Handle>,
    /// What `_get_stream_buffer_pointers` hands out: a base, a next pointer and a
    /// count that describe an empty buffer (D178).
    base: Atomic<GuestPtr<u8>>,
    next: Atomic<GuestPtr<u8>>,
    count: AtomicI32,
}

static FILES: [FileStorage; MAX_STREAMS] = [const { FileStorage::new() }; MAX_STREAMS];
static SLOTS: [Slot; MAX_STREAMS] = [const {
    Slot {
        lock: CriticalSectionStorage::new(),
        owner: Atomic::zero(),
        base: Atomic::zero(),
        next: Atomic::zero(),
        count: AtomicI32::new(0),
    }
}; MAX_STREAMS];
/// The `FILE`s given out so far, whose locks are initialized; the others are not yet
/// part of the table.
static MADE: AtomicUsize = AtomicUsize::new(STANDARD);
/// Held to give a `FILE` out.
static TABLE: CriticalSectionStorage = CriticalSectionStorage::new();
/// `_setmaxstdio`
static MAX_OPEN: AtomicUsize = AtomicUsize::new(MAX_STREAMS);
/// `_set_printf_count_output`
pub static COUNT_OUTPUT: AtomicI32 = AtomicI32::new(0);

/// The index of `file` in the table, and what goes with it.
fn slot(file: FilePtr) -> Option<(usize, &'static Slot)> {
    let i = FileStorage::index_in(&FILES, file).filter(|&i| i < MADE.load(Ordering::Acquire))?;
    Some((i, &SLOTS[i]))
}

impl Streams for State {
    fn file(self, i: usize) -> Option<FilePtr> {
        FILES.get(..MADE.load(Ordering::Acquire))?.get(i).map(FileStorage::ptr)
    }

    fn grow(self) -> Option<FilePtr> {
        let i = MADE.load(Ordering::Acquire);
        let Some((file, slot)) = FILES.get(i).zip(SLOTS.get(i)) else {
            errno::set_in(self, ENOMEM);
            return None;
        };
        RtlInitializeCriticalSection(slot.lock.ptr());
        MADE.store(i + 1, Ordering::Release);
        Some(file.ptr())
    }

    fn section(self, file: FilePtr) -> Option<GuestPtr<RtlCriticalSection>> {
        slot(file).map(|(_, slot)| slot.lock.ptr())
    }

    fn owner(self, file: FilePtr) -> Option<GuestPtr<Handle>> {
        slot(file).filter(|&(i, _)| i >= STANDARD).map(|(_, slot)| slot.owner.ptr())
    }

    fn table(self) -> &'static CriticalSectionStorage {
        &TABLE
    }

    fn max_streams(self) -> usize {
        MAX_OPEN.load(Ordering::Relaxed)
    }

    fn commode(self) -> i32 {
        crate::startup::commode()
    }
}

/// Called from `DLL_PROCESS_ATTACH`, after the descriptors.
pub fn init() {
    RtlInitializeCriticalSection(TABLE.ptr());
    for slot in &SLOTS[..STANDARD] {
        RtlInitializeCriticalSection(slot.lock.ptr());
    }
    crt_text::stdio::init(State::App);
}

/// `FILE *__acrt_iob_func(unsigned index)`
#[unsafe(no_mangle)]
pub extern "C" fn __acrt_iob_func(index: u32) -> FilePtr {
    FILES[(index as usize).min(MAX_STREAMS - 1)].ptr()
}

// The calls on the `FILE` passed in below have `_o_` twins over one core
// each, which report in the OS CRT state (D154, D887).

twin! {
    /// `size_t fwrite(const void *buffer, size_t size, size_t count, FILE *stream)`
    fwrite, _o_fwrite => fwrite_in(buffer: GuestPtr<u8>, size: usize, count: usize, file: FilePtr) -> usize
}

twin! {
    /// `size_t fread(void *buffer, size_t size, size_t count, FILE *stream)`
    fread, _o_fread => fread_in(buffer: GuestPtr<u8>, size: usize, count: usize, file: FilePtr) -> usize
}

twin! {
    /// `int fputs(const char *str, FILE *stream)`
    fputs, _o_fputs => fputs_in(text: GuestPtr<u8>, file: FilePtr) -> i32
}

twin! {
    /// `int puts(const char *str)`
    puts, _o_puts => puts_in(text: GuestPtr<u8>) -> i32
}

twin! {
    /// `int fputc(int c, FILE *stream)`
    fputc, _o_fputc => fputc_in(c: i32, file: FilePtr) -> i32
}

twin! {
    /// `int putc(int c, FILE *stream)`
    putc, _o_putc => fputc_in(c: i32, file: FilePtr) -> i32
}

twin! {
    /// `int _fputc_nolock(int c, FILE *stream)`
    _fputc_nolock, _o__fputc_nolock => fputc_nolock_in(c: i32, file: FilePtr) -> i32
}

twin! {
    /// `int putchar(int c)`
    putchar, _o_putchar => putchar_in(c: i32) -> i32
}

twin! {
    /// `int fgetc(FILE *stream)`
    fgetc, _o_fgetc => fgetc_in(file: FilePtr) -> i32
}

twin! {
    /// `int getc(FILE *stream)`
    getc, _o_getc => fgetc_in(file: FilePtr) -> i32
}

twin! {
    /// `int _fgetc_nolock(FILE *stream)`
    _fgetc_nolock, _o__fgetc_nolock => fgetc_nolock_in(file: FilePtr) -> i32
}

twin! {
    /// `int getchar(void)`
    getchar, _o_getchar => getchar_in() -> i32
}

twin! {
    /// `char *fgets(char *buffer, int n, FILE *stream)`: up to `n - 1` bytes,
    /// through the first newline; NULL if nothing was read. An `n` of 1 stores
    /// an empty string and reads nothing, one of 0 gives NULL without an error,
    /// and a negative one is an invalid parameter (native run r1, 51923981536).
    fgets, _o_fgets => fgets_in(buffer: GuestPtr<u8>, n: i32, file: FilePtr) -> GuestPtr<u8>
}

twin! {
    /// `int ungetc(int c, FILE *stream)`
    ungetc, _o_ungetc => ungetc_in(c: i32, file: FilePtr) -> i32
}

twin! {
    /// `wint_t fputwc(wchar_t c, FILE *stream)`. A stream in binary mode takes
    /// the `wchar_t`'s two bytes, little-endian, unconverted (D767, native run
    /// 48496565596). A stream in ANSI text mode (minwine has no Unicode stream
    /// modes, D105) takes the character in the locale's code page, as `wctomb`
    /// converts it; one that does not map is `EILSEQ` and `WEOF` (D764).
    fputwc, _o_fputwc => fputwc_in(c: u16, file: FilePtr) -> u16
}

twin! {
    /// `int fputws(const wchar_t *str, FILE *stream)` (D865, Learn "fputs,
    /// fputws"): each unit as `fputwc` writes it, under one lock; 0, or `EOF`
    /// at the first unit that fails. A NULL string or stream is an invalid
    /// parameter (`EINVAL`, `EOF`).
    fputws, _o_fputws => fputws_in(text: GuestPtr<u16>, file: FilePtr) -> i32
}

twin! {
    /// `wint_t putwc(wchar_t c, FILE *stream)`: `fputwc`.
    putwc, _o_putwc => fputwc_in(c: u16, file: FilePtr) -> u16
}

twin! {
    /// `wint_t getwc(FILE *stream)`. A stream in binary mode gives the next two
    /// bytes as one `wchar_t`, little-endian; `WEOF` at the end, a lone last
    /// byte included (D767, native run 48496565596). A stream in ANSI text
    /// mode gives one character of the locale's code page (a UTF-8 locale's
    /// whole sequence), converted as `mbtowc` does; `WEOF` at the end, and a
    /// sequence that does not convert is `EILSEQ` and `WEOF` (D764).
    getwc, _o_getwc => fgetwc_in(file: FilePtr) -> u16
}

twin! {
    /// `wchar_t *fgetws(wchar_t *str, int numChars, FILE *stream)` (D865, Learn
    /// "fgets, fgetws"): up to `numChars - 1` characters as `getwc` reads them,
    /// through the first newline, under one lock; NULL when nothing was read.
    /// A NULL string or stream, or a negative `numChars`, is an invalid
    /// parameter (`EINVAL`, NULL); 0 and 1 are as for `fgets`.
    fgetws, _o_fgetws => fgetws_in(buffer: GuestPtr<u16>, n: i32, file: FilePtr) -> GuestPtr<u16>
}

twin! {
    /// `wint_t fgetwc(FILE *stream)`: `getwc` (mingw's `getwc` is this call).
    fgetwc, _o_fgetwc => fgetwc_in(file: FilePtr) -> u16
}

twin! {
    /// `wint_t ungetwc(wint_t c, FILE *stream)`. On a stream in binary mode
    /// the whole `wchar_t` goes back, so the next `getwc` returns it (D767,
    /// native run 48496565596; [`Stream::unread`]). On a stream in
    /// ANSI text mode the character's bytes in the locale's code page go back,
    /// `WEOF` when they do not all fit (D764).
    ungetwc, _o_ungetwc => ungetwc_in(c: u16, file: FilePtr) -> u16
}

twin! {
    /// `int fflush(FILE *stream)`: NULL flushes every stream of the one
    /// table (D888).
    fflush, _o_fflush => fflush_in(file: FilePtr) -> i32
}

twin! {
    /// `int _flushall(void)`: the number of open streams.
    _flushall, _o__flushall => flushall_in() -> i32
}

twin! {
    /// `int setvbuf(FILE *stream, char *buffer, int mode, size_t size)`
    setvbuf, _o_setvbuf => setvbuf_in(file: FilePtr, buffer: GuestPtr<u8>, mode: i32, size: usize) -> i32
}

twin! {
    /// `void setbuf(FILE *stream, char *buffer)`
    setbuf, _o_setbuf => setbuf_in(file: FilePtr, buffer: GuestPtr<u8>)
}

twin! {
    /// `int fclose(FILE *stream)`: either state's stream (D888).
    fclose, _o_fclose => fclose_in(file: FilePtr) -> i32
}

twin! {
    /// `int _fcloseall(void)`: closes every stream of the one table but
    /// the standard ones (D888).
    _fcloseall, _o__fcloseall => fcloseall_in() -> i32
}

twin! {
    /// `int _fileno(FILE *stream)`
    _fileno, _o__fileno => fileno_in(file: FilePtr) -> i32
}

twin! {
    /// `int feof(FILE *stream)`
    feof, _o_feof => feof_in(file: FilePtr) -> i32
}

twin! {
    /// `int ferror(FILE *stream)`
    ferror, _o_ferror => ferror_in(file: FilePtr) -> i32
}

twin! {
    /// `void clearerr(FILE *stream)`
    clearerr, _o_clearerr => clearerr_in(file: FilePtr)
}

twin! {
    /// `errno_t clearerr_s(FILE *stream)` (D865, Learn "clearerr_s"):
    /// `clearerr`, 0; a NULL stream is an invalid parameter (`EINVAL`).
    clearerr_s, _o_clearerr_s => clearerr_s_in(file: FilePtr) -> i32
}

twin! {
    /// `void _lock_file(FILE *stream)`
    _lock_file, _o__lock_file => lock_file_in(file: FilePtr)
}

twin! {
    /// `void _unlock_file(FILE *stream)`
    _unlock_file, _o__unlock_file => unlock_file_in(file: FilePtr)
}

twin! {
    /// `int _fseeki64(FILE *stream, __int64 offset, int origin)`
    _fseeki64, _o__fseeki64 => fseeki64_in(file: FilePtr, offset: i64, origin: i32) -> i32
}

twin! {
    /// `int fseek(FILE *stream, long offset, int origin)`
    fseek, _o_fseek => fseek_in(file: FilePtr, offset: i32, origin: i32) -> i32
}

twin! {
    /// `__int64 _ftelli64(FILE *stream)`
    _ftelli64, _o__ftelli64 => ftelli64_in(file: FilePtr) -> i64
}

twin! {
    /// `long ftell(FILE *stream)`
    ftell, _o_ftell => ftell_in(file: FilePtr) -> i32
}

twin! {
    /// `int fgetpos(FILE *stream, fpos_t *pos)`: `fpos_t` is a 64-bit file
    /// position, as `_ftelli64` gives it.
    fgetpos, _o_fgetpos => fgetpos_in(file: FilePtr, pos: GuestPtr<i64>) -> i32
}

twin! {
    /// `int fsetpos(FILE *stream, const fpos_t *pos)`
    fsetpos, _o_fsetpos => fsetpos_in(file: FilePtr, pos: GuestPtr<i64>) -> i32
}

twin! {
    /// `void rewind(FILE *stream)`
    rewind, _o_rewind => rewind_in(file: FilePtr)
}

twin! {
    /// `size_t _fwrite_nolock(const void *buffer, size_t size, size_t count,
    /// FILE *stream)` (D894)
    _fwrite_nolock, _o__fwrite_nolock => fwrite_nolock_in(buffer: GuestPtr<u8>, size: usize, count: usize, file: FilePtr) -> usize
}

twin! {
    /// `size_t _fread_nolock(void *buffer, size_t size, size_t count, FILE
    /// *stream)` (D894)
    _fread_nolock, _o__fread_nolock => fread_nolock_in(buffer: GuestPtr<u8>, size: usize, count: usize, file: FilePtr) -> usize
}

twin! {
    /// `size_t fread_s(void *buffer, size_t bufferSize, size_t elementSize,
    /// size_t count, FILE *stream)` (D894)
    fread_s, _o_fread_s => fread_s_in(buffer: GuestPtr<u8>, room: usize, size: usize, count: usize, file: FilePtr) -> usize
}

twin! {
    /// `size_t _fread_nolock_s(void *buffer, size_t bufferSize, size_t
    /// elementSize, size_t count, FILE *stream)` (D894)
    _fread_nolock_s, _o__fread_nolock_s => fread_nolock_s_in(buffer: GuestPtr<u8>, room: usize, size: usize, count: usize, file: FilePtr) -> usize
}

twin! {
    /// `int _fclose_nolock(FILE *stream)` (D894)
    _fclose_nolock, _o__fclose_nolock => fclose_nolock_in(file: FilePtr) -> i32
}

twin! {
    /// `int _fflush_nolock(FILE *stream)` (D894)
    _fflush_nolock, _o__fflush_nolock => fflush_nolock_in(file: FilePtr) -> i32
}

twin! {
    /// `int _fseek_nolock(FILE *stream, long offset, int origin)` (D894)
    _fseek_nolock, _o__fseek_nolock => fseek_nolock_in(file: FilePtr, offset: i32, origin: i32) -> i32
}

twin! {
    /// `int _fseeki64_nolock(FILE *stream, __int64 offset, int origin)` (D894)
    _fseeki64_nolock, _o__fseeki64_nolock => fseeki64_nolock_in(file: FilePtr, offset: i64, origin: i32) -> i32
}

twin! {
    /// `long _ftell_nolock(FILE *stream)` (D894)
    _ftell_nolock, _o__ftell_nolock => ftell_nolock_in(file: FilePtr) -> i32
}

twin! {
    /// `__int64 _ftelli64_nolock(FILE *stream)` (D894)
    _ftelli64_nolock, _o__ftelli64_nolock => ftelli64_nolock_in(file: FilePtr) -> i64
}

twin! {
    /// `int _getc_nolock(FILE *stream)` (D894): `_fgetc_nolock`.
    _getc_nolock, _o__getc_nolock => fgetc_nolock_in(file: FilePtr) -> i32
}

twin! {
    /// `int _putc_nolock(int c, FILE *stream)` (D894): `_fputc_nolock`.
    _putc_nolock, _o__putc_nolock => fputc_nolock_in(c: i32, file: FilePtr) -> i32
}

twin! {
    /// `int _ungetc_nolock(int c, FILE *stream)` (D894)
    _ungetc_nolock, _o__ungetc_nolock => ungetc_nolock_in(c: i32, file: FilePtr) -> i32
}

twin! {
    /// `wint_t _ungetwc_nolock(wint_t c, FILE *stream)` (D894)
    _ungetwc_nolock, _o__ungetwc_nolock => ungetwc_nolock_in(c: u16, file: FilePtr) -> u16
}

twin! {
    /// `wint_t _fgetwc_nolock(FILE *stream)` (D894): `getwc`'s read.
    _fgetwc_nolock, _o__fgetwc_nolock => fgetwc_nolock_in(file: FilePtr) -> u16
}

twin! {
    /// `wint_t _getwc_nolock(FILE *stream)` (D894)
    _getwc_nolock, _o__getwc_nolock => fgetwc_nolock_in(file: FilePtr) -> u16
}

twin! {
    /// `wint_t _fputwc_nolock(wchar_t c, FILE *stream)` (D894): `fputwc`'s
    /// write.
    _fputwc_nolock, _o__fputwc_nolock => fputwc_nolock_in(c: u16, file: FilePtr) -> u16
}

twin! {
    /// `wint_t _putwc_nolock(wchar_t c, FILE *stream)` (D894)
    _putwc_nolock, _o__putwc_nolock => fputwc_nolock_in(c: u16, file: FilePtr) -> u16
}

twin! {
    /// `int _fgetchar(void)` (D894): `getchar`.
    _fgetchar, _o__fgetchar => getchar_in() -> i32
}

twin! {
    /// `int _fputchar(int c)` (D894): `putchar`.
    _fputchar, _o__fputchar => putchar_in(c: i32) -> i32
}

twin! {
    /// `wint_t getwchar(void)` (D894): `getwc(stdin)`.
    getwchar, _o_getwchar => getwchar_in() -> u16
}

twin! {
    /// `wint_t _fgetwchar(void)` (D894): `getwchar`.
    _fgetwchar, _o__fgetwchar => getwchar_in() -> u16
}

twin! {
    /// `wint_t putwchar(wchar_t c)` (D894): `fputwc(c, stdout)`.
    putwchar, _o_putwchar => putwchar_in(c: u16) -> u16
}

twin! {
    /// `wint_t _fputwchar(wchar_t c)` (D894): `putwchar`.
    _fputwchar, _o__fputwchar => putwchar_in(c: u16) -> u16
}

twin! {
    /// `int _getw(FILE *stream)` (D894, Learn "_getw"): the next `int`'s four
    /// bytes, unconverted; `EOF` at the end or after an error (`feof` and
    /// `ferror` tell them from a stored -1).
    _getw, _o__getw => getw_in(file: FilePtr) -> i32
}

twin! {
    /// `int _putw(int binint, FILE *stream)` (D894, Learn "_putw"): its four
    /// bytes, unconverted; `binint`, or `EOF` after an error.
    _putw, _o__putw => putw_in(value: i32, file: FilePtr) -> i32
}

twin! {
    /// `int _putws(const wchar_t *str)` (D894, Learn "puts, _putws"): the
    /// string and a newline on `stdout`, each unit as `fputwc` writes it;
    /// 0, or `WEOF` after an error. A NULL string is an invalid parameter
    /// (`EINVAL`, `WEOF`).
    _putws, _o__putws => putws_in(text: GuestPtr<u16>) -> i32
}

twin! {
    /// `char *gets(char *buffer)` (D894)
    gets, _o_gets => gets_in(buffer: GuestPtr<u8>) -> GuestPtr<u8>
}

twin! {
    /// `wchar_t *_getws(wchar_t *buffer)` (D894)
    _getws, _o__getws => getws_in(buffer: GuestPtr<u16>) -> GuestPtr<u16>
}

twin! {
    /// `char *gets_s(char *buffer, size_t sizeInCharacters)` (D894)
    gets_s, _o_gets_s => gets_s_in(buffer: GuestPtr<u8>, size: usize) -> GuestPtr<u8>
}

twin! {
    /// `wchar_t *_getws_s(wchar_t *buffer, size_t sizeInCharacters)` (D894)
    _getws_s, _o__getws_s => getws_s_in(buffer: GuestPtr<u16>, size: usize) -> GuestPtr<u16>
}

twin! {
    /// `FILE *_wfopen(const wchar_t *path, const wchar_t *mode)`: the twin
    /// opens in the OS state's `_fmode` (D888) into the one stream table.
    _wfopen, _o__wfopen => fopen_in(path: GuestPtr<u16>, mode: GuestPtr<u16>) -> FilePtr
}

twin! {
    /// `FILE *fopen(const char *path, const char *mode)`
    fopen, _o_fopen => fopen_in(path: GuestPtr<u8>, mode: GuestPtr<u8>) -> FilePtr
}

twin! {
    /// `errno_t fopen_s(FILE **result, const char *path, const char *mode)`
    fopen_s, _o_fopen_s => fopen_s_in(out: GuestPtr<FilePtr>, path: GuestPtr<u8>, mode: GuestPtr<u8>) -> i32
}

twin! {
    /// `errno_t _wfopen_s(FILE **result, const wchar_t *path, const wchar_t
    /// *mode)` (D764): `_wfopen`, the stream in `*result`. The twin was an
    /// alias; it is `_o__wfopen`'s now (D888).
    _wfopen_s, _o__wfopen_s => fopen_s_in(out: GuestPtr<FilePtr>, path: GuestPtr<u16>, mode: GuestPtr<u16>) -> i32
}

twin! {
    /// `FILE *_fsopen(const char *path, const char *mode, int shflag)`: `fopen`
    /// with the sharing `shflag` asks for (D182).
    _fsopen, _o__fsopen => fsopen_in(path: GuestPtr<u8>, mode: GuestPtr<u8>, shflag: i32) -> FilePtr
}

twin! {
    /// `FILE *_wfsopen(const wchar_t *filename, const wchar_t *mode, int
    /// shflag)` (D772): `_fsopen` with a wide name and mode. The twin was an
    /// alias; it opens in the OS state's `_fmode` now (D888).
    _wfsopen, _o__wfsopen => fsopen_in(path: GuestPtr<u16>, mode: GuestPtr<u16>, shflag: i32) -> FilePtr
}

twin! {
    /// `errno_t freopen_s(FILE **result, const char *path, const char *mode,
    /// FILE *stream)`: see [`freopen_s_in`].
    freopen_s, _o_freopen_s => freopen_s_in(out: GuestPtr<FilePtr>, path: GuestPtr<u8>, mode: GuestPtr<u8>, file: FilePtr) -> i32
}

twin! {
    /// `FILE *freopen(const char *path, const char *mode, FILE *stream)`: the
    /// twin reopens in the OS state's `_fmode` and file code page (D888, D890).
    freopen, _o_freopen => freopen_in(path: GuestPtr<u8>, mode: GuestPtr<u8>, file: FilePtr) -> FilePtr
}

twin! {
    /// `FILE *_wfreopen(const wchar_t *path, const wchar_t *mode, FILE
    /// *stream)`: the twin reopens in the OS state's `_fmode` (D888).
    _wfreopen, _o__wfreopen => freopen_in(path: GuestPtr<u16>, mode: GuestPtr<u16>, file: FilePtr) -> FilePtr
}

twin! {
    /// `FILE *_fdopen(int fd, const char *mode)`: a stream over `fd`, in the
    /// one stream table (D888); the twin reports in the OS state.
    _fdopen, _o__fdopen => fdopen_in(fd: i32, mode: GuestPtr<u8>) -> FilePtr
}

twin! {
    /// `FILE *_wfdopen(int fd, const wchar_t *mode)`: see `_fdopen`; the
    /// twin parses the mode with the OS state's `_fmode` (D888).
    _wfdopen, _o__wfdopen => fdopen_in(fd: i32, mode: GuestPtr<u16>) -> FilePtr
}

twin! {
    /// `errno_t _wfreopen_s(FILE **result, const wchar_t *path, const wchar_t
    /// *mode, FILE *stream)`: see `freopen_s`; the twin reopens in the
    /// OS state's `_fmode` (D888).
    _wfreopen_s, _o__wfreopen_s => freopen_s_in(out: GuestPtr<FilePtr>, path: GuestPtr<u16>, mode: GuestPtr<u16>, file: FilePtr) -> i32
}

twin! {
    /// `errno_t tmpfile_s(FILE **pFilePtr)`: see [`tmpfile_s_in`]; the twin's
    /// stream is in the one stream table (D888), its errors in the OS state.
    tmpfile_s, _o_tmpfile_s => tmpfile_s_in(out: GuestPtr<FilePtr>) -> i32
}

twin! {
    /// `int _rmtmp(void)`: see [`rmtmp_in`].
    _rmtmp, _o__rmtmp => rmtmp_in() -> i32
}

twin! {
    /// `errno_t tmpnam_s(char *str, size_t sizeInChars)`: see
    /// [`tmpnam_s_at`].
    tmpnam_s, _o_tmpnam_s => tmpnam_s_at(str: GuestPtr<u8>, size: usize) -> i32
}

twin! {
    /// `errno_t _wtmpnam_s(wchar_t *str, size_t sizeInChars)`: see
    /// [`tmpnam_s_at`].
    _wtmpnam_s, _o__wtmpnam_s => tmpnam_s_at(str: GuestPtr<u16>, size: usize) -> i32
}

/// `errno_t _get_stream_buffer_pointers(FILE *stream, char ***base,
/// char ***ptr, int **count)`: the C++ library's `basic_filebuf` reads and
/// writes through these. They name per-stream storage that always
/// describes an empty buffer, so the library falls back to the stream
/// functions, which hold the real buffer (D178). Any of the three outputs
/// may be NULL.
fn stream_buffer_pointers_in(
    st: State,
    file: FilePtr,
    base: GuestPtr<Shown>,
    next: GuestPtr<Shown>,
    count: GuestPtr<GuestPtr<i32>>,
) -> i32 {
    let Some((_, slot)) = slot(file) else { return invalid::fail_in(st, EINVAL) };
    if !base.is_null() {
        base.write(slot.base.ptr());
    }
    if !next.is_null() {
        next.write(slot.next.ptr());
    }
    if !count.is_null() {
        count.write(variable(&slot.count));
    }
    0
}

twin! {
    /// `errno_t _get_stream_buffer_pointers(FILE *stream, char ***base,
    /// char ***ptr, int **count)`: see [`stream_buffer_pointers_in`].
    _get_stream_buffer_pointers, _o__get_stream_buffer_pointers => stream_buffer_pointers_in(file: FilePtr, base: GuestPtr<Shown>, next: GuestPtr<Shown>, count: GuestPtr<GuestPtr<i32>>) -> i32
}

/// `FILE *tmpfile(void)` (D913, Learn "tmpfile")
#[unsafe(no_mangle)]
pub extern "C" fn tmpfile() -> FilePtr {
    tmpfile_in(State::App)
}

/// `int _set_printf_count_output(int enable)`: returns the old setting.
#[unsafe(no_mangle)]
pub extern "C" fn _set_printf_count_output(enable: i32) -> i32 {
    COUNT_OUTPUT.swap(i32::from(enable != 0), Ordering::Relaxed)
}

/// `int _get_printf_count_output(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_printf_count_output() -> i32 {
    COUNT_OUTPUT.load(Ordering::Relaxed)
}

/// `int _getmaxstdio(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getmaxstdio() -> i32 {
    State::App.max_streams() as i32
}

/// `int _setmaxstdio(int newmax)`: `newmax`, or -1.
#[unsafe(no_mangle)]
pub extern "C" fn _setmaxstdio(n: i32) -> i32 {
    let st = State::App;
    if !(20..=8192).contains(&n) {
        return invalid::fail_in(st, -1);
    }
    if n as usize > MAX_STREAMS {
        errno::set_in(st, ENOMEM);
        return -1;
    }
    let _table = hold(&TABLE);
    MAX_OPEN.store(n as usize, Ordering::Relaxed);
    n
}
