//! The stateless string and memory functions of the subset (Task 07's
//! "stateless strings/memory"), in the "C" locale. `memcpy`, `memmove`,
//! `memset` and `strlen` are guest-common's single assembly copy, exported
//! by `exports.def` aliases, as ucrtbase does (D103); the rest are thin
//! wrappers over guest memory, which compare bytes as `unsigned char`.

use crt::errtext::message;
use crt_text::ptr::{cstr, span, strlen};
use crt_text::stdio::{self, Usage};
use crt_text::string::*;
use crt_text::unit::{clear_units, copy_units};
use guest_common::ptr::{self, GuestPtr};

use crate::text::Vc;

/// `int strcmp(const char *a, const char *b)`: -1, 0 or 1.
#[unsafe(no_mangle)]
pub extern "C" fn strcmp(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32 {
    sign(cstr(a).cmp(cstr(b)))
}

/// `int strncmp(const char *a, const char *b, size_t n)`: -1, 0 or 1; the 32-bit
/// one's answer is the difference of the bytes.
#[unsafe(no_mangle)]
pub extern "C" fn strncmp(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32 {
    byte_order(Vc, bounded(a, n), bounded(b, n), true)
}

/// `char *strchr(const char *s, int c)`: `c` converted to `char`; the
/// terminator counts.
#[unsafe(no_mangle)]
pub extern "C" fn strchr(s: GuestPtr<u8>, c: i32) -> GuestPtr<u8> {
    let c = c as u8;
    let t = cstr(s);
    if c == 0 {
        return s.add(t.len());
    }
    t.iter().position(|&b| b == c).map_or(GuestPtr::null(), |i| s.add(i))
}

/// `char *strrchr(const char *s, int c)`: as `strchr`, the last one.
#[unsafe(no_mangle)]
pub extern "C" fn strrchr(s: GuestPtr<u8>, c: i32) -> GuestPtr<u8> {
    let c = c as u8;
    let t = cstr(s);
    if c == 0 {
        return s.add(t.len());
    }
    t.iter().rposition(|&b| b == c).map_or(GuestPtr::null(), |i| s.add(i))
}

// ---------------------------------------------------- reached by the corpus (D178)

/// `void *memchr(const void *s, int c, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn memchr(s: GuestPtr<u8>, c: i32, n: usize) -> GuestPtr<u8> {
    if n == 0 {
        return GuestPtr::null();
    }
    span(s, n).iter().position(|&b| b == c as u8).map_or(GuestPtr::null(), |i| s.add(i))
}

/// `char *strcpy(char *dst, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcpy(dst: GuestPtr<u8>, src: GuestPtr<u8>) -> GuestPtr<u8> {
    copy_units(dst, src, strlen(src) + 1);
    dst
}

/// `char *strcat(char *dst, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcat(dst: GuestPtr<u8>, src: GuestPtr<u8>) -> GuestPtr<u8> {
    strcpy(dst.add(strlen(dst)), src);
    dst
}

/// `char *strncpy(char *dst, const char *src, size_t n)`: pads with NULs.
#[unsafe(no_mangle)]
pub extern "C" fn strncpy(dst: GuestPtr<u8>, src: GuestPtr<u8>, n: usize) -> GuestPtr<u8> {
    let k = bounded(src, n).len();
    copy_units(dst, src, k);
    clear_units(dst.add(k), n - k);
    dst
}

/// `char *strstr(const char *s, const char *sub)`
#[unsafe(no_mangle)]
pub extern "C" fn strstr(s: GuestPtr<u8>, sub: GuestPtr<u8>) -> GuestPtr<u8> {
    let (h, n) = (cstr(s), cstr(sub));
    if n.is_empty() {
        return s;
    }
    h.windows(n.len()).position(|w| w == n).map_or(GuestPtr::null(), |i| s.add(i))
}

/// `size_t strspn(const char *s, const char *accept)`
#[unsafe(no_mangle)]
pub extern "C" fn strspn(s: GuestPtr<u8>, accept: GuestPtr<u8>) -> usize {
    let set = set_of(accept);
    cstr(s).iter().take_while(|&&b| set[usize::from(b)]).count()
}

/// `size_t strcspn(const char *s, const char *reject)`
#[unsafe(no_mangle)]
pub extern "C" fn strcspn(s: GuestPtr<u8>, reject: GuestPtr<u8>) -> usize {
    let set = set_of(reject);
    cstr(s).iter().take_while(|&&b| !set[usize::from(b)]).count()
}

/// `char *strpbrk(const char *s, const char *accept)`
#[unsafe(no_mangle)]
pub extern "C" fn strpbrk(s: GuestPtr<u8>, accept: GuestPtr<u8>) -> GuestPtr<u8> {
    let set = set_of(accept);
    cstr(s).iter().position(|&b| set[usize::from(b)]).map_or(GuestPtr::null(), |i| s.add(i))
}

/// `int strcoll(const char *a, const char *b)`: byte order in the "C"
/// locale, the language's in an English one (D1402).
#[unsafe(no_mangle)]
pub extern "C" fn strcoll(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32 {
    strcoll_in(Vc, a, b)
}

/// `char *_strdup(const char *s)`: NULL gives NULL.
#[unsafe(no_mangle)]
pub extern "C" fn _strdup(s: GuestPtr<u8>) -> GuestPtr<u8> {
    strdup_in(Vc, s)
}

/// `size_t wcslen(const wchar_t *s)`
#[unsafe(no_mangle)]
pub extern "C" fn wcslen(s: GuestPtr<u16>) -> usize {
    wlen(s)
}

/// `int wcscmp(const wchar_t *a, const wchar_t *b)`: -1, 0 or 1.
#[unsafe(no_mangle)]
pub extern "C" fn wcscmp(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    wcmp(a, b)
}

/// `int wcsncmp(const wchar_t *a, const wchar_t *b, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsncmp(a: GuestPtr<u16>, b: GuestPtr<u16>, n: usize) -> i32 {
    wncmp(a, b, n)
}

/// `wchar_t *wcscpy(wchar_t *dst, const wchar_t *src)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscpy(dst: GuestPtr<u16>, src: GuestPtr<u16>) -> GuestPtr<u16> {
    copy_units(dst, src, wlen(src) + 1);
    dst
}

/// `wchar_t *wcsstr(const wchar_t *s, const wchar_t *sub)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsstr(s: GuestPtr<u16>, sub: GuestPtr<u16>) -> GuestPtr<u16> {
    let (n, m) = (wlen(s), wlen(sub));
    if m == 0 {
        return s;
    }
    (0..=n.saturating_sub(m))
        .take_while(|_| m <= n)
        .map(|i| s.add(i))
        .find(|p| (0..m).all(|k| p.add(k).read() == sub.add(k).read()))
        .unwrap_or(GuestPtr::null())
}

/// `char *strerror(int errnum)`: msvcrt's texts (`crt::errtext`).
#[unsafe(no_mangle)]
pub extern "C" fn strerror(errnum: i32) -> GuestPtr<u8> {
    ptr::start_of(message(errnum))
}

/// `errno`'s message on stderr, after `prefix` and a colon if there is one.
pub fn report(prefix: &[u8]) {
    let m = message(crate::errno::get());
    stdio::with(Vc, stdio::stderr(Vc), Usage::WRITE, (), |s| {
        if !prefix.is_empty() {
            s.put(prefix);
            s.put(b": ");
        }
        s.put(&m[..m.len() - 1]);
        s.put(b"\n");
        s.flush();
    });
}

/// `void perror(const char *prefix)`: "prefix: message\n" on stderr.
#[unsafe(no_mangle)]
pub extern "C" fn perror(prefix: GuestPtr<u8>) {
    report(if prefix.is_null() { &[] } else { cstr(prefix) });
}

// ------------------------------------------------------------ character classes

// The `_ctype` bits of a byte: ASCII in every locale; bytes above 0x7F only in
// a code-page 1252 `LC_CTYPE`, through the classes of [`crt_text::string`],
// which the `_l` forms use too (D1322).
macro_rules! ctype {
    ($($name:ident = $mask:expr;)*) => {$(
        #[doc = concat!("`int ", stringify!($name), "(int c)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(c: i32) -> i32 {
            narrow(Vc, c, $mask)
        }
    )*};
}

ctype! {
    isalpha = 0x103;
    isupper = 0x1;
    islower = 0x2;
    isdigit = 0x4;
    isxdigit = 0x80;
    isspace = 0x8;
    ispunct = 0x10;
    isalnum = 0x107;
    isprint = 0x157;
    isgraph = 0x117;
    iscntrl = 0x20;
}

/// `int tolower(int c)`: the ASCII letters, and those above 0x7F in a
/// code-page 1252 `LC_CTYPE` (D1322).
#[unsafe(no_mangle)]
pub extern "C" fn tolower(c: i32) -> i32 {
    tolower_in(Vc, c)
}

/// `int toupper(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn toupper(c: i32) -> i32 {
    toupper_in(Vc, c)
}

// M9 Task 46 step 2 (D738): busybox's case-insensitive compares and
// `strtok`. A NULL string sets `EINVAL` and returns `_NLSCMPERROR` (D177: no
// handler ABI here).

/// `int _stricmp(const char *a, const char *b)`: the difference of the first
/// two bytes that differ in the locale's lowercase (D1402).
#[unsafe(no_mangle)]
pub extern "C" fn _stricmp(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32 {
    stricmp_in(Vc, a, b)
}

/// `int _strnicmp(const char *a, const char *b, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn _strnicmp(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32 {
    strnicmp_in(Vc, a, b, n)
}

/// `int _wcsnicmp(const wchar_t *a, const wchar_t *b, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn _wcsnicmp(a: GuestPtr<u16>, b: GuestPtr<u16>, n: usize) -> i32 {
    wcsnicmp_in(Vc, a, b, n)
}

/// `char *strtok(char *s, const char *delim)`: the position is kept per
/// thread (`Ptd.strtok`). A NULL `delim` sets `EINVAL` and returns NULL.
#[unsafe(no_mangle)]
pub extern "C" fn strtok(s: GuestPtr<u8>, delim: GuestPtr<u8>) -> GuestPtr<u8> {
    strtok_in(Vc, s, delim)
}

/// `int wctomb(char *dst, wchar_t c)`: the bytes of `c` in msvcrt's own
/// `LC_CTYPE`; 0 for a NULL `dst` (no shift states); -1 and `EILSEQ` for a
/// character the locale has not (D1196).
#[unsafe(no_mangle)]
pub extern "C" fn wctomb(dst: GuestPtr<u8>, c: u16) -> i32 {
    crt_text::locale::wctomb_in(Vc, dst, c)
}
