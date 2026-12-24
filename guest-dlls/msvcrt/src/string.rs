//! The stateless string and memory functions of the subset (Task 07's
//! "stateless strings/memory"), in the "C" locale. `memcpy`, `memmove`,
//! `memset` and `strlen` are guest-common's single assembly copy, exported
//! by `exports.def` aliases, as ucrtbase does (D103); the rest are thin
//! wrappers over guest memory, which compare bytes as `unsigned char`.

use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;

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
    let s = nt_types::wide(s);
    if s == 0 {
        return 0;
    }
    let n = ptr::strlen(s) as u64 + 1;
    let p = crate::heap::alloc(n, false);
    if p != 0 {
        ptr::copy(p, s, n);
    } else {
        crate::errno::set(crate::errno::ENOMEM);
    }
    p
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

/// The `_ctype` bits of byte `c` (`_UPPER` 0x1, `_LOWER` 0x2, `_DIGIT` 0x4,
/// `_SPACE` 0x8, `_PUNCT` 0x10, `_CONTROL` 0x20, `_BLANK` 0x40, `_HEX` 0x80,
/// alphabetic 0x100): ASCII in every locale; bytes above 0x7F only in a
/// code-page 1252 `LC_CTYPE`, through Unicode's retained CTYPE1 table
/// (D177, D178).
fn class(c: i32) -> u32 {
    match c {
        0x09..=0x0d => 0x28,
        0x00..=0x1f | 0x7f => 0x20,
        0x20 => 0x48,
        0x30..=0x39 => 0x84,
        0x41..=0x46 => 0x181,
        0x47..=0x5a => 0x101,
        0x61..=0x66 => 0x182,
        0x67..=0x7a => 0x102,
        0x21..=0x7e => 0x10,
        0x80..=0xff if crate::locale::___lc_codepage_func() == 1252 => {
            let mut wide = 0u16;
            let mut b = c as u8;
            if crate::imports::MultiByteToWideChar(1252, 0, ptr::addr_of(&mut b), 1, ptr::addr_of(&mut wide), 1) != 1 {
                return 0;
            }
            u32::from(crt::classification::ctype1(wide).unwrap_or(0) & 0x1ff)
        }
        _ => 0,
    }
}

macro_rules! ctype {
    ($($name:ident = $mask:expr;)*) => {$(
        #[doc = concat!("`int ", stringify!($name), "(int c)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(c: i32) -> i32 {
            (class(c) & $mask) as i32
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

/// `int tolower(int c)`: ASCII letters only. A byte above 0x7F comes back
/// unchanged, also in a code-page 1252 `LC_CTYPE`, where Windows maps it
/// (partial, D178).
#[unsafe(no_mangle)]
pub extern "C" fn tolower(c: i32) -> i32 {
    if (0x41..=0x5a).contains(&c) { c + 0x20 } else { c }
}

/// `int toupper(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn toupper(c: i32) -> i32 {
    if (0x61..=0x7a).contains(&c) { c - 0x20 } else { c }
}

// M9 Task 46 step 2 (D738): busybox's case-insensitive compares and
// `strtok`, in the "C" locale (ASCII folding), as ucrtbase's. A NULL string
// sets `EINVAL` and returns `_NLSCMPERROR` (D177: no handler ABI here).

/// `_NLSCMPERROR`.
const NLSCMPERROR: i32 = i32::MAX;

fn fold(a: &[u8], b: &[u8]) -> i32 {
    let l = |c: &u8| c.to_ascii_lowercase();
    a.iter().map(l).cmp(b.iter().map(l)) as i32
}

fn nls_invalid() -> i32 {
    crate::errno::set(crate::errno::EINVAL);
    NLSCMPERROR
}

/// `int _stricmp(const char *a, const char *b)`: -1, 0 or 1.
#[unsafe(no_mangle)]
pub extern "C" fn _stricmp(a: Ptr, b: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    if a == 0 || b == 0 {
        return nls_invalid();
    }
    fold(cstr(a), cstr(b))
}

/// `int _strnicmp(const char *a, const char *b, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn _strnicmp(a: Ptr, b: Ptr, n: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    let n = nt_types::wide(n);
    if n == 0 {
        return 0;
    }
    if a == 0 || b == 0 {
        return nls_invalid();
    }
    fold(bounded(a, n), bounded(b, n))
}

/// `int _wcsnicmp(const wchar_t *a, const wchar_t *b, size_t n)`: A to Z
/// folded.
#[unsafe(no_mangle)]
pub extern "C" fn _wcsnicmp(a: Ptr, b: Ptr, n: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    let n = nt_types::wide(n);
    if n == 0 {
        return 0;
    }
    if a == 0 || b == 0 {
        return nls_invalid();
    }
    let f = |c: u16| if (0x41..=0x5a).contains(&c) { c + 0x20 } else { c };
    let (a, b) = (GuestPtr::<u16>::new(a), GuestPtr::<u16>::new(b));
    for i in 0..n as usize {
        let (x, y) = (f(a.add(i).read()), f(b.add(i).read()));
        if x != y {
            return if x < y { -1 } else { 1 };
        }
        if x == 0 {
            return 0;
        }
    }
    0
}

/// `char *strtok(char *s, const char *delim)`: the position is kept per
/// thread (`Ptd.strtok`). A NULL `delim` sets `EINVAL` and returns NULL.
#[unsafe(no_mangle)]
pub extern "C" fn strtok(s: Ptr, delim: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let delim = nt_types::wide(delim);
    if delim == 0 {
        crate::errno::set(crate::errno::EINVAL);
        return 0;
    }
    let mut set = [false; 256];
    for &b in cstr(delim) {
        set[usize::from(b)] = true;
    }
    use crate::errno::Ptd;
    let ctx = guest_common::field!(crate::errno::ptd(), Ptd.strtok);
    let mut p = if s != 0 { s } else { nt_types::wide(ctx.read()) };
    if p == 0 {
        return 0;
    }
    let at = |p: u64| GuestPtr::<u8>::new(p).read();
    while at(p) != 0 && set[usize::from(at(p))] {
        p += 1;
    }
    if at(p) == 0 {
        ctx.write(0);
        return 0;
    }
    let start = p;
    while at(p) != 0 && !set[usize::from(at(p))] {
        p += 1;
    }
    if at(p) != 0 {
        GuestPtr::<u8>::new(p).write(0);
        p += 1;
    }
    ctx.write(nt_types::narrow(p));
    start
}

// M11 (D1196): the conversions of msvcrt's own LC_CTYPE.

/// `size_t _mbstrlen(const char *s)`: the characters, or -1 for a byte that
/// is none in the locale.
#[unsafe(no_mangle)]
pub extern "C" fn _mbstrlen(s: Ptr) -> u64 {
    let s = cstr(nt_types::wide(s));
    let (mut i, mut n) = (0, 0u64);
    while i < s.len() {
        let Some((_, _, used)) = crate::locale::mb_to_wide(&s[i..]) else { return u64::MAX };
        i += used;
        n += 1;
    }
    n
}

/// The character at unit `i` of the UTF-16 string at `s`, and its units.
fn char_at(s: u64, i: u64) -> (u32, u64) {
    let c = wide_at(s, i);
    if (0xd800..0xdc00).contains(&c) {
        let low = wide_at(s, i + 1);
        if (0xdc00..0xe000).contains(&low) {
            return (0x10000 + ((u32::from(c) - 0xd800) << 10) + (u32::from(low) - 0xdc00), 2);
        }
    }
    (u32::from(c), 1)
}

/// `size_t wcstombs(char *dst, const wchar_t *src, size_t n)`: the bytes
/// written, without the NUL, which is written only if there is room; with a
/// NULL `dst` the bytes needed; -1 and `EILSEQ` for a character the locale
/// has not.
#[unsafe(no_mangle)]
pub extern "C" fn wcstombs(dst: Ptr, src: Ptr, n: Ptr) -> u64 {
    let (dst, src, n) = (nt_types::wide(dst), nt_types::wide(src), nt_types::wide(n));
    if src == 0 {
        crate::errno::set(crate::errno::EINVAL);
        return u64::MAX;
    }
    let (mut i, mut out) = (0, 0u64);
    loop {
        let (c, units) = char_at(src, i);
        if c == 0 {
            if dst != 0 && out < n {
                ptr::copy(dst + out, [0u8].as_ptr() as u64, 1);
            }
            return out;
        }
        let Some((bytes, k)) = crate::locale::wide_to_mb(c) else {
            crate::errno::set(crate::errno::EILSEQ);
            return u64::MAX;
        };
        if dst != 0 {
            if out + k as u64 > n {
                return out;
            }
            ptr::copy(dst + out, bytes.as_ptr() as u64, k as u64);
        }
        out += k as u64;
        i += units;
    }
}

/// `int wctomb(char *dst, wchar_t c)`: the bytes of `c`; 0 for a NULL
/// `dst` (no shift states); -1 and `EILSEQ` for a character the locale has
/// not.
#[unsafe(no_mangle)]
pub extern "C" fn wctomb(dst: Ptr, c: u16) -> i32 {
    if dst == 0 {
        return 0;
    }
    let Some((bytes, k)) = crate::locale::wide_to_mb(u32::from(c)) else {
        crate::errno::set(crate::errno::EILSEQ);
        return -1;
    };
    ptr::copy(nt_types::wide(dst), bytes.as_ptr() as u64, k as u64);
    k as i32
}
