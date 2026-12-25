//! The stateless string and memory functions of the subset (Task 07's
//! "stateless strings/memory"), in the "C" locale. `memcpy`, `memmove`,
//! `memset` and `strlen` are guest-common's single assembly copy, exported
//! by `exports.def` aliases, as ucrtbase does (D103); the rest are thin
//! wrappers over guest memory, which compare bytes as `unsigned char`.

use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;

use crate::text::Vc;
use crt_text::string::{narrow, strdup_in, stricmp_in, strnicmp_in, strtok_in, tolower_in, toupper_in, wcsnicmp_in};

/// The NUL-terminated string at `addr`, without its terminator.
fn cstr<'a>(addr: u64) -> &'a [u8] {
    ptr::bytes(addr, ptr::strlen(addr))
}

/// `int strcmp(const char *a, const char *b)`: -1, 0 or 1.
#[unsafe(no_mangle)]
pub extern "C" fn strcmp(a: Ptr, b: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    cstr(a).cmp(cstr(b)) as i32
}

/// The string at `addr`, at most `n` bytes of it.
fn bounded<'a>(addr: u64, n: u64) -> &'a [u8] {
    let s = GuestPtr::<u8>::new(addr);
    let mut len = 0u64;
    while len < n && s.add(len as usize).read() != 0 {
        len += 1;
    }
    ptr::bytes(addr, len as usize)
}

/// `int strncmp(const char *a, const char *b, size_t n)`: -1, 0 or 1.
#[unsafe(no_mangle)]
pub extern "C" fn strncmp(a: Ptr, b: Ptr, n: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    let n = nt_types::wide(n);
    bounded(a, n).cmp(bounded(b, n)) as i32
}

/// `char *strchr(const char *s, int c)`: `c` converted to `char`; the
/// terminator counts.
#[unsafe(no_mangle)]
pub extern "C" fn strchr(s: Ptr, c: i32) -> u64 {
    let s = nt_types::wide(s);
    let c = c as u8;
    let t = cstr(s);
    if c == 0 {
        return s + t.len() as u64;
    }
    t.iter().position(|&b| b == c).map_or(0, |i| s + i as u64)
}

/// `char *strrchr(const char *s, int c)`: as `strchr`, the last one.
#[unsafe(no_mangle)]
pub extern "C" fn strrchr(s: Ptr, c: i32) -> u64 {
    let s = nt_types::wide(s);
    let c = c as u8;
    let t = cstr(s);
    if c == 0 {
        return s + t.len() as u64;
    }
    t.iter().rposition(|&b| b == c).map_or(0, |i| s + i as u64)
}

// ---------------------------------------------------- reached by the corpus (D178)

/// `void *memchr(const void *s, int c, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn memchr(s: Ptr, c: i32, n: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let n = nt_types::wide(n);
    if n == 0 {
        return 0;
    }
    ptr::bytes(s, n as usize).iter().position(|&b| b == c as u8).map_or(0, |i| s + i as u64)
}

/// `char *strcpy(char *dst, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcpy(dst: Ptr, src: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    ptr::copy(dst, src, ptr::strlen(src) as u64 + 1);
    dst
}

/// `char *strcat(char *dst, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcat(dst: Ptr, src: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    strcpy(nt_types::narrow(dst + ptr::strlen(dst) as u64), nt_types::narrow(src));
    dst
}

/// `char *strncpy(char *dst, const char *src, size_t n)`: pads with NULs.
#[unsafe(no_mangle)]
pub extern "C" fn strncpy(dst: Ptr, src: Ptr, n: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    let n = nt_types::wide(n);
    let k = bounded(src, n).len() as u64;
    ptr::copy(dst, src, k);
    ptr::fill(dst + k, n - k, 0);
    dst
}

/// `char *strstr(const char *s, const char *sub)`
#[unsafe(no_mangle)]
pub extern "C" fn strstr(s: Ptr, sub: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let sub = nt_types::wide(sub);
    let (h, n) = (cstr(s), cstr(sub));
    if n.is_empty() {
        return s;
    }
    h.windows(n.len()).position(|w| w == n).map_or(0, |i| s + i as u64)
}

fn set_of(chars: u64) -> [bool; 256] {
    let mut set = [false; 256];
    for &b in cstr(chars) {
        set[usize::from(b)] = true;
    }
    set
}

/// `size_t strspn(const char *s, const char *accept)`
#[unsafe(no_mangle)]
pub extern "C" fn strspn(s: Ptr, accept: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let accept = nt_types::wide(accept);
    let set = set_of(accept);
    cstr(s).iter().take_while(|&&b| set[usize::from(b)]).count() as u64
}

/// `size_t strcspn(const char *s, const char *reject)`
#[unsafe(no_mangle)]
pub extern "C" fn strcspn(s: Ptr, reject: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let reject = nt_types::wide(reject);
    let set = set_of(reject);
    cstr(s).iter().take_while(|&&b| !set[usize::from(b)]).count() as u64
}

/// `char *strpbrk(const char *s, const char *accept)`
#[unsafe(no_mangle)]
pub extern "C" fn strpbrk(s: Ptr, accept: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let accept = nt_types::wide(accept);
    let set = set_of(accept);
    cstr(s).iter().position(|&b| set[usize::from(b)]).map_or(0, |i| s + i as u64)
}

/// `int strcoll(const char *a, const char *b)`: byte order, as in the "C"
/// collation; D107's other locales get no linguistic collation (D177).
#[unsafe(no_mangle)]
pub extern "C" fn strcoll(a: Ptr, b: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    strcmp(nt_types::narrow(a), nt_types::narrow(b))
}

/// `char *_strdup(const char *s)`: NULL gives NULL.
#[unsafe(no_mangle)]
pub extern "C" fn _strdup(s: Ptr) -> u64 {
    strdup_in(Vc, nt_types::wide(s))
}

/// `size_t wcslen(const wchar_t *s)`
#[unsafe(no_mangle)]
pub extern "C" fn wcslen(s: Ptr) -> u64 {
    let s = nt_types::wide(s);
    ptr::wcslen(s) as u64
}

fn wide_at(s: u64, i: u64) -> u16 {
    GuestPtr::<u16>::new(s).add(i as usize).read()
}

/// `int wcscmp(const wchar_t *a, const wchar_t *b)`: -1, 0 or 1.
#[unsafe(no_mangle)]
pub extern "C" fn wcscmp(a: Ptr, b: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    wcsncmp(nt_types::narrow(a), nt_types::narrow(b), nt_types::narrow(u64::MAX))
}

/// `int wcsncmp(const wchar_t *a, const wchar_t *b, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsncmp(a: Ptr, b: Ptr, n: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    let n = nt_types::wide(n);
    let mut i = 0;
    while i < n {
        let (x, y) = (wide_at(a, i), wide_at(b, i));
        if x != y || x == 0 {
            return x.cmp(&y) as i32;
        }
        i += 1;
    }
    0
}

/// `wchar_t *wcscpy(wchar_t *dst, const wchar_t *src)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscpy(dst: Ptr, src: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    ptr::copy(dst, src, 2 * (ptr::wcslen(src) as u64 + 1));
    dst
}

/// `wchar_t *wcsstr(const wchar_t *s, const wchar_t *sub)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsstr(s: Ptr, sub: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let sub = nt_types::wide(sub);
    let (h, n) = (ptr::wcslen(s) as u64, ptr::wcslen(sub) as u64);
    if n == 0 {
        return s;
    }
    (0..=h.saturating_sub(n))
        .take_while(|_| h >= n)
        .find(|&i| (0..n).all(|j| wide_at(s, i + j) == wide_at(sub, j)))
        .map_or(0, |i| s + 2 * i)
}

/// `char *strerror(int errnum)`: msvcrt's texts (`crt::errtext`).
#[unsafe(no_mangle)]
pub extern "C" fn strerror(errnum: i32) -> u64 {
    crt::errtext::message(errnum).as_ptr() as u64
}

/// `void perror(const char *prefix)`: "prefix: message\n" on stderr.
#[unsafe(no_mangle)]
pub extern "C" fn perror(prefix: Ptr) {
    let prefix = nt_types::wide(prefix);
    let m = crt::errtext::message(crate::errno::get());
    let err = crate::stdio::stderr();
    crate::stdio::with(err, (), |s| {
        if prefix != 0 && ptr::read_u8(prefix) != 0 {
            s.write(prefix, ptr::strlen(prefix) as u64);
            s.write(b": ".as_ptr() as u64, 2);
        }
        s.write(m.as_ptr() as u64, m.len() as u64 - 1);
        s.write_byte(b'\n');
        s.flush();
    });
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
// `strtok`, in the "C" locale (ASCII folding), as ucrtbase's. A NULL string
// sets `EINVAL` and returns `_NLSCMPERROR` (D177: no handler ABI here).

/// `int _stricmp(const char *a, const char *b)`: -1, 0 or 1.
#[unsafe(no_mangle)]
pub extern "C" fn _stricmp(a: Ptr, b: Ptr) -> i32 {
    stricmp_in(Vc, nt_types::wide(a), nt_types::wide(b))
}

/// `int _strnicmp(const char *a, const char *b, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn _strnicmp(a: Ptr, b: Ptr, n: Ptr) -> i32 {
    strnicmp_in(Vc, nt_types::wide(a), nt_types::wide(b), nt_types::wide(n))
}

/// `int _wcsnicmp(const wchar_t *a, const wchar_t *b, size_t n)`: A to Z
/// folded.
#[unsafe(no_mangle)]
pub extern "C" fn _wcsnicmp(a: Ptr, b: Ptr, n: Ptr) -> i32 {
    wcsnicmp_in(Vc, nt_types::wide(a), nt_types::wide(b), nt_types::wide(n))
}

/// `char *strtok(char *s, const char *delim)`: the position is kept per
/// thread (`Ptd.strtok`). A NULL `delim` sets `EINVAL` and returns NULL.
#[unsafe(no_mangle)]
pub extern "C" fn strtok(s: Ptr, delim: Ptr) -> u64 {
    strtok_in(Vc, nt_types::wide(s), nt_types::wide(delim))
}

/// `int wctomb(char *dst, wchar_t c)`: the bytes of `c` in msvcrt's own
/// `LC_CTYPE`; 0 for a NULL `dst` (no shift states); -1 and `EILSEQ` for a
/// character the locale has not (D1196).
#[unsafe(no_mangle)]
pub extern "C" fn wctomb(dst: Ptr, c: u16) -> i32 {
    crt_text::locale::wctomb_in(Vc, nt_types::wide(dst), c)
}
