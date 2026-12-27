//! `rand`, `srand`, `rand_s`, `qsort` and `bsearch` (D178), over
//! `crt::sort`. `rand`'s state is per thread, as in UCRT (D104).

use core::ffi::c_void;

use crt::sort;
use crt_text::search::{
    Compare, CompareWith, bsearch_in, bsearch_s_in, lfind_in, lfind_s_in, lsearch_in, lsearch_s_in, qsort_in,
    qsort_s_in,
};
use guest_common::ptr::{self, FnPtr, GuestPtr};

use crate::errno::{self, ENOMEM, State};
use crate::invalid;

fn rand_in(st: State) -> i32 {
    let slot = st.rand();
    let (next, r) = sort::rand_step(slot.read());
    slot.write(next);
    r
}

twin! {
    /// `int rand(void)`: 0 to `RAND_MAX` (0x7FFF). The twin steps the OS
    /// state's own sequence, seeded 1 (D888, r1 `rand-*`).
    rand, _o_rand => rand_in() -> i32
}

fn srand_in(st: State, seed: u32) {
    st.rand().write(seed);
}

twin! {
    /// `void srand(unsigned seed)`: the twin seeds the OS state's sequence
    /// only (D888).
    srand, _o_srand => srand_in(seed: u32)
}

twin! {
    /// `errno_t rand_s(unsigned *value)`: 32 random bits from the processor's
    /// DRBG, independent of `srand` (Microsoft Learn: "uses the operating
    /// system to generate cryptographically secure random numbers"). A NULL
    /// pointer is an invalid parameter; when no random bits are available,
    /// `*value` is 0 and the result `ENOMEM` (D178).
    rand_s, _o_rand_s => rand_s_in(value: GuestPtr<u32>) -> i32
}

fn rand_s_in(st: State, value: GuestPtr<u32>) -> i32 {
    if value.is_null() {
        return invalid::fail_in(st, errno::EINVAL);
    }
    let random = crate::ptr::rdrand32();
    value.write(random.unwrap_or(0));
    if random.is_none() {
        errno::set_in(st, ENOMEM);
        return ENOMEM;
    }
    0
}

twin! {
    /// `void qsort(void *base, size_t number, size_t width, int (__cdecl
    /// *compare)(const void *, const void *))`: a NULL base with elements, a
    /// zero width or a NULL comparison is an invalid parameter.
    qsort, _o_qsort => qsort_in(base: GuestPtr<c_void>, number: usize, width: usize, cmp: FnPtr<Compare>)
}

twin! {
    /// `void qsort_s(void *base, size_t number, size_t width, int (__cdecl
    /// *compare)(void *, const void *, const void *), void *context)` (D796),
    /// Learn "qsort_s": `qsort`'s sort, `compare(context, a, b)`. Learn's
    /// table: a NULL base with elements, a zero width and a NULL comparison
    /// are invalid parameters (`EINVAL`), whatever the count for the last two.
    qsort_s, _o_qsort_s => qsort_s_in(base: GuestPtr<c_void>, number: usize, width: usize, cmp: FnPtr<CompareWith>, context: GuestPtr<c_void>)
}

twin! {
    /// `void *bsearch(const void *key, const void *base, size_t number, size_t
    /// width, int (__cdecl *compare)(const void *key, const void *datum))`
    bsearch, _o_bsearch => bsearch_in(key: GuestPtr<c_void>, base: GuestPtr<c_void>, number: usize, width: usize, cmp: FnPtr<Compare>) -> GuestPtr<c_void>
}

twin! {
    /// `void *bsearch_s(const void *key, const void *base, size_t number,
    /// size_t width, int (__cdecl *compare)(void *, const void *key, const
    /// void *datum), void *context)` (D894, Learn "bsearch_s"'s table): a
    /// NULL key, a NULL base with elements, a zero width or a NULL
    /// comparison is an invalid parameter (NULL, `EINVAL`), whatever the
    /// count for the first and the last two.
    bsearch_s, _o_bsearch_s => bsearch_s_in(key: GuestPtr<c_void>, base: GuestPtr<c_void>, number: usize, width: usize, cmp: FnPtr<CompareWith>, context: GuestPtr<c_void>) -> GuestPtr<c_void>
}

twin! {
    /// `void *_lfind(const void *key, const void *base, unsigned int *num,
    /// unsigned int width, int (__cdecl *compare)(const void *, const void
    /// *))` (D894): the first element the comparison finds equal, or NULL.
    _lfind, _o__lfind => lfind_in(key: GuestPtr<c_void>, base: GuestPtr<c_void>, num: GuestPtr<u32>, width: u32, cmp: FnPtr<Compare>) -> GuestPtr<c_void>
}

twin! {
    /// `void *_lsearch(const void *key, void *base, unsigned int *num,
    /// unsigned int width, int (__cdecl *compare)(const void *, const void
    /// *))` (D894): `_lfind`, appending the key when it is not found.
    _lsearch, _o__lsearch => lsearch_in(key: GuestPtr<c_void>, base: GuestPtr<c_void>, num: GuestPtr<u32>, width: u32, cmp: FnPtr<Compare>) -> GuestPtr<c_void>
}

twin! {
    /// `void *_lfind_s(const void *key, const void *base, unsigned int *num,
    /// size_t size, int (__cdecl *compare)(void *, const void *, const void
    /// *), void *context)` (D894)
    _lfind_s, _o__lfind_s => lfind_s_in(key: GuestPtr<c_void>, base: GuestPtr<c_void>, num: GuestPtr<u32>, width: usize, cmp: FnPtr<CompareWith>, context: GuestPtr<c_void>) -> GuestPtr<c_void>
}

twin! {
    /// `void *_lsearch_s(const void *key, void *base, unsigned int *num,
    /// size_t size, int (__cdecl *compare)(void *, const void *, const void
    /// *), void *context)` (D894)
    _lsearch_s, _o__lsearch_s => lsearch_s_in(key: GuestPtr<c_void>, base: GuestPtr<c_void>, num: GuestPtr<u32>, width: usize, cmp: FnPtr<CompareWith>, context: GuestPtr<c_void>) -> GuestPtr<c_void>
}

// ------------------------------------------------ small runtime exports (D182)

/// The performance counter when ucrtbase attached, for `clock`.
static CLOCK_START: core::sync::atomic::AtomicI64 = core::sync::atomic::AtomicI64::new(0);

/// Called from `DLL_PROCESS_ATTACH`.
pub fn init() {
    let mut now = 0i64;
    crate::imports::QueryPerformanceCounter(ptr::addr_of(&mut now));
    CLOCK_START.store(now, core::sync::atomic::Ordering::Relaxed);
}

/// `clock_t clock(void)`: wall time since the CRT attached, in
/// `CLOCKS_PER_SEC` (1000) units; -1 when it is unavailable or does not fit.
#[unsafe(no_mangle)]
pub extern "C" fn clock() -> i32 {
    let (mut now, mut freq) = (0i64, 0i64);
    if crate::imports::QueryPerformanceCounter(ptr::addr_of(&mut now)) == 0
        || crate::imports::QueryPerformanceFrequency(ptr::addr_of(&mut freq)) == 0
    {
        return -1;
    }
    crt::secure::clock_value(now, CLOCK_START.load(core::sync::atomic::Ordering::Relaxed), freq)
}

/// `void _sleep(unsigned long duration)` (D894): `Sleep(duration)`. No CRT
/// state, so its twin is an alias.
#[unsafe(no_mangle)]
pub extern "C" fn _sleep(duration: u32) {
    crate::imports::Sleep(duration);
}

/// `void _seterrormode(int mode)` (D894): `SetErrorMode(mode)`. No CRT
/// state, so its twin is an alias.
#[unsafe(no_mangle)]
pub extern "C" fn _seterrormode(mode: i32) {
    crate::imports::SetErrorMode(mode as u32);
}

/// `int _getpid(void)`: the process identifier.
#[unsafe(no_mangle)]
pub extern "C" fn _getpid() -> i32 {
    crate::imports::GetCurrentProcessId() as i32
}

/// `unsigned short _byteswap_ushort(unsigned short)`
#[unsafe(no_mangle)]
pub extern "C" fn _byteswap_ushort(v: u16) -> u16 {
    v.swap_bytes()
}

/// `unsigned long _byteswap_ulong(unsigned long)`
#[unsafe(no_mangle)]
pub extern "C" fn _byteswap_ulong(v: u32) -> u32 {
    v.swap_bytes()
}

/// `unsigned __int64 _byteswap_uint64(unsigned __int64)` (D1271)
#[unsafe(no_mangle)]
pub extern "C" fn _byteswap_uint64(v: u64) -> u64 {
    v.swap_bytes()
}

/// The rotations (D1271, Learn "_rotl, _rotl64, _rotr, _rotr64" and "_lrotl,
/// _lrotr"): `shift` counts modulo the width, so a negative one rotates the
/// other way.
macro_rules! rotations {
    ($($name:ident: $t:ty, $rotate:ident;)*) => {$(
        #[doc = concat!("`", stringify!($name), "(value, int shift)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(value: $t, shift: i32) -> $t {
            value.$rotate(shift as u32 % <$t>::BITS)
        }
    )*};
}

rotations! {
    _rotl: u32, rotate_left;
    _rotr: u32, rotate_right;
    _lrotl: u32, rotate_left;
    _lrotr: u32, rotate_right;
    _rotl64: u64, rotate_left;
    _rotr64: u64, rotate_right;
}

/// `_set_error_mode`'s mode; 0, `_OUT_TO_DEFAULT`, at first.
static ERROR_MODE: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(0);
/// `_OUT_TO_MSGBOX`, the last mode, and `_REPORT_ERRMODE`.
const OUT_TO_MSGBOX: i32 = 2;
const REPORT_ERRMODE: i32 = 3;

/// `int _set_error_mode(int mode)` (D1271, Learn "_set_error_mode"): where
/// the CRT reports a fatal error; the previous mode, or the current one,
/// unchanged, for `_REPORT_ERRMODE`. Any other mode is an invalid parameter
/// (-1, `EINVAL`). An assertion is reported on stderr in every mode:
/// `_OUT_TO_MSGBOX`'s message box is not implemented (`_wassert`).
#[unsafe(no_mangle)]
pub extern "C" fn _set_error_mode(mode: i32) -> i32 {
    match mode {
        0..=OUT_TO_MSGBOX => ERROR_MODE.swap(mode, core::sync::atomic::Ordering::Relaxed),
        REPORT_ERRMODE => ERROR_MODE.load(core::sync::atomic::Ordering::Relaxed),
        _ => crate::invalid::fail_in(State::App, -1),
    }
}

/// The assertion report on stderr, then `abort`: "Assertion failed:
/// message, file file, line line" and a blank line. `text(put, file)`
/// writes the message (`file` false) or the file name (true) through `put`.
fn assert_report(line: u32, text: impl Fn(&dyn Fn(&[u8]), bool)) -> ! {
    let err = crate::stdio::__acrt_iob_func(2);
    crate::stdio::with(err, (), |s| {
        let put = |t: &[u8]| {
            s.write(t.as_ptr() as u64, t.len() as u64);
        };
        put(b"Assertion failed: ");
        text(&put, false);
        put(b", file ");
        text(&put, true);
        put(b", line ");
        let mut digits = [0u8; 10];
        let mut i = digits.len();
        let mut v = line;
        loop {
            i -= 1;
            digits[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        put(&digits[i..]);
        // A blank line follows: Learn does not give the line ending; this
        // is the oracle's output (unverified on Windows).
        put(b"\n\n");
        s.flush();
    });
    crate::exit::abort()
}

/// `void _assert(const char *message, const char *file, unsigned line)`
/// (D435): `_wassert`'s report with the narrow strings written as their
/// bytes, then `abort`. The message box of a Windows-subsystem program is
/// not implemented.
#[unsafe(no_mangle)]
pub extern "C" fn _assert(message: GuestPtr<u8>, file: GuestPtr<u8>, line: u32) -> ! {
    assert_report(line, |put, is_file| {
        let p = if is_file { file } else { message };
        if !p.is_null() {
            put(crate::ptr::cstr(p));
        }
    })
}

/// `void _wassert(const wchar_t *message, const wchar_t *file, unsigned line)`:
/// "Assertion failed: message, file file, line line" on stderr in the
/// locale's code page ('?' for a unit it lacks), then `abort`. The message
/// box of a Windows-subsystem program is not implemented.
#[unsafe(no_mangle)]
pub extern "C" fn _wassert(message: GuestPtr<u16>, file: GuestPtr<u16>, line: u32) -> ! {
    assert_report(line, |put, is_file| {
        let mut p = if is_file { file } else { message };
        if p.is_null() {
            return;
        }
        loop {
            let u = p.read();
            if u == 0 {
                break;
            }
            match crate::locale::wide_to_mb(u32::from(u)) {
                Some((b, n)) => put(&b[..n]),
                None => put(b"?"),
            }
            p = p.add(1);
        }
    })
}
