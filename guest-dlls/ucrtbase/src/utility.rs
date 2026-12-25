//! `rand`, `srand`, `rand_s`, `qsort` and `bsearch` (D178), over
//! `crt::sort`. `rand`'s state is per thread, as in UCRT (D104).

use core::cmp::Ordering;
use nt_types::Ptr;

use crt::sort;
use guest_common::ptr;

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

/// `errno_t rand_s(unsigned *value)`: 32 random bits from the processor's
/// DRBG, independent of `srand` (Microsoft Learn: "uses the operating
/// system to generate cryptographically secure random numbers"). A NULL
/// pointer is an invalid parameter; when no random bits are available,
/// `*value` is 0 and the result `ENOMEM` (D178).
#[unsafe(no_mangle)]
pub extern "C" fn rand_s(value: Ptr) -> i32 {
    let value = nt_types::wide(value);
    rand_s_in(State::App, value)
}

/// `rand_s`'s OS-mode twin (D154, D887).
#[unsafe(no_mangle)]
pub extern "C" fn _o_rand_s(value: Ptr) -> i32 {
    let value = nt_types::wide(value);
    rand_s_in(State::Os, value)
}

fn rand_s_in(st: State, value: u64) -> i32 {
    if value == 0 {
        return invalid::fail_in(st, errno::EINVAL);
    }
    match crate::ptr::rdrand32() {
        Some(v) => {
            ptr::write_u32(value, v);
            0
        }
        None => {
            ptr::write_u32(value, 0);
            errno::set_in(st, ENOMEM);
            ENOMEM
        }
    }
}

/// Exchange the `width`-byte elements at `a` and `b`.
fn swap(a: u64, b: u64, width: u64) {
    let mut tmp = [0u8; 256];
    let mut done = 0;
    while done < width {
        let k = (width - done).min(tmp.len() as u64);
        let t = ptr::addr_of(&mut tmp);
        ptr::copy(t, a + done, k);
        ptr::copy(a + done, b + done, k);
        ptr::copy(b + done, t, k);
        done += k;
    }
}

/// `int (__cdecl *)(const void *, const void *)`'s result as an ordering.
fn compare(f: u64, a: u64, b: u64) -> Ordering {
    (ptr::cdecl::call2(f, a, b) as i32).cmp(&0)
}

/// `void qsort(void *base, size_t number, size_t width, int (__cdecl
/// *compare)(const void *, const void *))`: a NULL base with elements, a
/// zero width or a NULL comparison is an invalid parameter.
#[unsafe(no_mangle)]
pub extern "C" fn qsort(base: Ptr, number: Ptr, width: Ptr, cmp: Ptr) {
    let base = nt_types::wide(base);
    let number = nt_types::wide(number);
    let width = nt_types::wide(width);
    let cmp = nt_types::wide(cmp);
    qsort_in(State::App, base, number, width, cmp);
}

/// `qsort`'s OS-mode twin (D154, D887).
#[unsafe(no_mangle)]
pub extern "C" fn _o_qsort(base: Ptr, number: Ptr, width: Ptr, cmp: Ptr) {
    let base = nt_types::wide(base);
    let number = nt_types::wide(number);
    let width = nt_types::wide(width);
    let cmp = nt_types::wide(cmp);
    qsort_in(State::Os, base, number, width, cmp);
}

fn qsort_in(st: State, base: u64, number: u64, width: u64, cmp: u64) {
    if number == 0 {
        return;
    }
    if base == 0 || width == 0 || cmp == 0 || number.checked_mul(width).is_none() {
        invalid::fail_in(st, ());
        return;
    }
    let at = |i: usize| base + i as u64 * width;
    sort::heapsort(
        number as usize,
        |i, j| compare(cmp, at(i), at(j)) == Ordering::Less,
        |i, j| swap(at(i), at(j), width),
    );
}

/// `void qsort_s(void *base, size_t number, size_t width, int (__cdecl
/// *compare)(void *, const void *, const void *), void *context)` (D796),
/// Learn "qsort_s": `qsort`'s sort, `compare(context, a, b)`. Learn's
/// table: a NULL base with elements, a zero width and a NULL comparison
/// are invalid parameters (`EINVAL`), whatever the count for the last two.
#[unsafe(no_mangle)]
pub extern "C" fn qsort_s(base: Ptr, number: Ptr, width: Ptr, cmp: Ptr, context: Ptr) {
    let base = nt_types::wide(base);
    let number = nt_types::wide(number);
    let width = nt_types::wide(width);
    let cmp = nt_types::wide(cmp);
    let context = nt_types::wide(context);
    qsort_s_in(State::App, base, number, width, cmp, context);
}

/// `qsort_s`'s OS-mode twin (D154, D887).
#[unsafe(no_mangle)]
pub extern "C" fn _o_qsort_s(base: Ptr, number: Ptr, width: Ptr, cmp: Ptr, context: Ptr) {
    let base = nt_types::wide(base);
    let number = nt_types::wide(number);
    let width = nt_types::wide(width);
    let cmp = nt_types::wide(cmp);
    let context = nt_types::wide(context);
    qsort_s_in(State::Os, base, number, width, cmp, context);
}

fn qsort_s_in(st: State, base: u64, number: u64, width: u64, cmp: u64, context: u64) {
    if cmp == 0 || width == 0 || (base == 0 && number != 0) || number.checked_mul(width).is_none() {
        invalid::fail_in(st, ());
        return;
    }
    let at = |i: usize| base + i as u64 * width;
    sort::heapsort(
        number as usize,
        |i, j| (ptr::cdecl::call3(cmp, context, at(i), at(j)) as i32) < 0,
        |i, j| swap(at(i), at(j), width),
    );
}

/// `void *bsearch(const void *key, const void *base, size_t number, size_t
/// width, int (__cdecl *compare)(const void *key, const void *datum))`
#[unsafe(no_mangle)]
pub extern "C" fn bsearch(key: Ptr, base: Ptr, number: Ptr, width: Ptr, cmp: Ptr) -> u64 {
    let key = nt_types::wide(key);
    let base = nt_types::wide(base);
    let number = nt_types::wide(number);
    let width = nt_types::wide(width);
    let cmp = nt_types::wide(cmp);
    bsearch_in(State::App, key, base, number, width, cmp)
}

/// `bsearch`'s OS-mode twin (D154, D887).
#[unsafe(no_mangle)]
pub extern "C" fn _o_bsearch(key: Ptr, base: Ptr, number: Ptr, width: Ptr, cmp: Ptr) -> u64 {
    let key = nt_types::wide(key);
    let base = nt_types::wide(base);
    let number = nt_types::wide(number);
    let width = nt_types::wide(width);
    let cmp = nt_types::wide(cmp);
    bsearch_in(State::Os, key, base, number, width, cmp)
}

fn bsearch_in(st: State, key: u64, base: u64, number: u64, width: u64, cmp: u64) -> u64 {
    if number == 0 {
        return 0;
    }
    if key == 0 || base == 0 || width == 0 || cmp == 0 || number.checked_mul(width).is_none() {
        return invalid::fail_in(st, 0);
    }
    let at = |i: usize| base + i as u64 * width;
    sort::bsearch(number as usize, |i| compare(cmp, key, at(i))).map_or(0, at)
}

fn bsearch_s_in(st: State, key: u64, base: u64, number: u64, width: u64, cmp: u64, context: u64) -> u64 {
    if key == 0 || (base == 0 && number != 0) || width == 0 || cmp == 0 || number.checked_mul(width).is_none() {
        return invalid::fail_in(st, 0);
    }
    let at = |i: usize| base + i as u64 * width;
    sort::bsearch(number as usize, |i| (ptr::cdecl::call3(cmp, context, key, at(i)) as i32).cmp(&0)).map_or(0, at)
}

twin! {
    /// `void *bsearch_s(const void *key, const void *base, size_t number,
    /// size_t width, int (__cdecl *compare)(void *, const void *key, const
    /// void *datum), void *context)` (D894, Learn "bsearch_s"'s table): a
    /// NULL key, a NULL base with elements, a zero width or a NULL
    /// comparison is an invalid parameter (NULL, `EINVAL`), whatever the
    /// count for the first and the last two.
    bsearch_s, _o_bsearch_s => bsearch_s_in(key: Ptr, base: Ptr, number: Ptr, width: Ptr, cmp: Ptr, context: Ptr) -> u64
}

/// The linear searches `_lfind` and `_lsearch` and their `_s` forms (D894,
/// Learn "_lfind", "_lsearch", "_lfind_s", "_lsearch_s"): `test(element)`
/// is the comparison's result for the key against an element, 0 for a
/// match. A NULL key or count pointer, a NULL base with elements, a zero
/// width or a NULL comparison is an invalid parameter: NULL and `EINVAL`.
/// `_lsearch` appends the key when no element matches and counts it.
fn linear(st: State, array: (u64, u64, u64), width: u64, cmp: u64, append: bool, test: impl Fn(u64) -> u64) -> u64 {
    let (key, base, num) = array;
    if key == 0 || num == 0 || cmp == 0 || width == 0 {
        return invalid::fail_in(st, 0);
    }
    let count = u64::from(ptr::read_u32(num));
    if base == 0 && count != 0 {
        return invalid::fail_in(st, 0);
    }
    for i in 0..count {
        let e = base + i * width;
        if test(e) as i32 == 0 {
            return e;
        }
    }
    if !append {
        return 0;
    }
    let e = base + count * width;
    ptr::copy(e, key, width);
    ptr::write_u32(num, count as u32 + 1);
    e
}

fn lfind_in(st: State, key: u64, base: u64, num: u64, width: u32, cmp: u64) -> u64 {
    linear(st, (key, base, num), u64::from(width), cmp, false, |e| ptr::cdecl::call2(cmp, key, e))
}

twin! {
    /// `void *_lfind(const void *key, const void *base, unsigned int *num,
    /// unsigned int width, int (__cdecl *compare)(const void *, const void
    /// *))` (D894): the first element the comparison finds equal, or NULL.
    _lfind, _o__lfind => lfind_in(key: Ptr, base: Ptr, num: Ptr, width: u32, cmp: Ptr) -> u64
}

fn lsearch_in(st: State, key: u64, base: u64, num: u64, width: u32, cmp: u64) -> u64 {
    linear(st, (key, base, num), u64::from(width), cmp, true, |e| ptr::cdecl::call2(cmp, key, e))
}

twin! {
    /// `void *_lsearch(const void *key, void *base, unsigned int *num,
    /// unsigned int width, int (__cdecl *compare)(const void *, const void
    /// *))` (D894): `_lfind`, appending the key when it is not found.
    _lsearch, _o__lsearch => lsearch_in(key: Ptr, base: Ptr, num: Ptr, width: u32, cmp: Ptr) -> u64
}

fn lfind_s_in(st: State, key: u64, base: u64, num: u64, width: u64, cmp: u64, context: u64) -> u64 {
    linear(st, (key, base, num), width, cmp, false, |e| ptr::cdecl::call3(cmp, context, key, e))
}

twin! {
    /// `void *_lfind_s(const void *key, const void *base, unsigned int *num,
    /// size_t size, int (__cdecl *compare)(void *, const void *, const void
    /// *), void *context)` (D894)
    _lfind_s, _o__lfind_s => lfind_s_in(key: Ptr, base: Ptr, num: Ptr, width: Ptr, cmp: Ptr, context: Ptr) -> u64
}

fn lsearch_s_in(st: State, key: u64, base: u64, num: u64, width: u64, cmp: u64, context: u64) -> u64 {
    linear(st, (key, base, num), width, cmp, true, |e| ptr::cdecl::call3(cmp, context, key, e))
}

twin! {
    /// `void *_lsearch_s(const void *key, void *base, unsigned int *num,
    /// size_t size, int (__cdecl *compare)(void *, const void *, const void
    /// *), void *context)` (D894)
    _lsearch_s, _o__lsearch_s => lsearch_s_in(key: Ptr, base: Ptr, num: Ptr, width: Ptr, cmp: Ptr, context: Ptr) -> u64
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
pub extern "C" fn _assert(message: Ptr, file: Ptr, line: u32) -> ! {
    let message = nt_types::wide(message);
    let file = nt_types::wide(file);
    assert_report(line, |put, is_file| {
        let p = if is_file { file } else { message };
        if p != 0 {
            put(ptr::bytes(p, ptr::strlen(p)));
        }
    })
}

/// `void _wassert(const wchar_t *message, const wchar_t *file, unsigned line)`:
/// "Assertion failed: message, file file, line line" on stderr in the
/// locale's code page ('?' for a unit it lacks), then `abort`. The message
/// box of a Windows-subsystem program is not implemented.
#[unsafe(no_mangle)]
pub extern "C" fn _wassert(message: Ptr, file: Ptr, line: u32) -> ! {
    let message = nt_types::wide(message);
    let file = nt_types::wide(file);
    assert_report(line, |put, is_file| {
        let mut p = if is_file { file } else { message };
        if p == 0 {
            return;
        }
        loop {
            let u = ptr::read_u16(p);
            if u == 0 {
                break;
            }
            match crate::locale::wide_to_mb(u32::from(u)) {
                Some((b, n)) => put(&b[..n]),
                None => put(b"?"),
            }
            p += 2;
        }
    })
}
