//! Character, OEM, wsprintf and string-table helpers (M9 Task 26, D365's
//! cheap helpers, D371, D387): run r3's `help-*` lines.

use crate::imports as k;
use crate::ptr::{self, GuestPtr};
use nt_types::Ptr;

const CP_ACP: u32 = 0;
const CP_OEMCP: u32 = 1;
const ERROR_PRIVILEGE_NOT_HELD: u32 = 1314;
const ERROR_INVALID_ADDRESS: u32 = 487;

/// A character's case mapping as Windows' CharUpper and CharLower give it:
/// the Unicode simple mapping when it is one character, else the character
/// unchanged (run r3 help-char-0xdf: ß stays; help-char-0x130: İ stays).
fn map_case(c: u16, upper: bool) -> u16 {
    let Some(ch) = char::from_u32(u32::from(c)) else { return c };
    let mut it_u;
    let mut it_l;
    let it: &mut dyn Iterator<Item = char> = if upper {
        it_u = ch.to_uppercase();
        &mut it_u
    } else {
        it_l = ch.to_lowercase();
        &mut it_l
    };
    match (it.next(), it.next()) {
        (Some(m), None) if (m as u32) <= 0xFFFF => m as u32 as u16,
        _ => c,
    }
}

fn props(c: u16) -> (bool, bool, bool, bool) {
    match char::from_u32(u32::from(c)) {
        Some(ch) => (ch.is_alphabetic(), ch.is_alphanumeric(), ch.is_uppercase(), ch.is_lowercase()),
        None => (false, false, false, false),
    }
}

/// `LPWSTR CharNextW(LPCWSTR lpsz)`: the next unit, the end's own address
/// at the end (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CharNextW(p: Ptr) -> u64 {
    let p = GuestPtr::<u16>::new(nt_types::wide(p));
    if p.read() == 0 { p.addr() } else { p.add(1).addr() }
}

/// `LPWSTR CharPrevW(LPCWSTR lpszStart, LPCWSTR lpszCurrent)`: the unit
/// before, `lpszCurrent` itself at the start.
#[unsafe(no_mangle)]
pub extern "system" fn CharPrevW(start: Ptr, p: Ptr) -> u64 {
    let (start, p) = (nt_types::wide(start), nt_types::wide(p));
    if p > start { p - size_of::<u16>() as u64 } else { p }
}

/// `LPSTR CharNextA(LPCSTR lpsz)`: the process code page is 1252 or UTF-8
/// (D314), and neither has lead bytes: a character is a byte, as
/// IsDBCSLeadByte says.
#[unsafe(no_mangle)]
pub extern "system" fn CharNextA(p: Ptr) -> u64 {
    let p = GuestPtr::<u8>::new(nt_types::wide(p));
    if p.read() == 0 { p.addr() } else { p.add(1).addr() }
}

/// `LPSTR CharPrevA(LPCSTR lpszStart, LPCSTR lpszCurrent)`.
#[unsafe(no_mangle)]
pub extern "system" fn CharPrevA(start: Ptr, p: Ptr) -> u64 {
    let (start, p) = (nt_types::wide(start), nt_types::wide(p));
    if p > start { p - 1 } else { p }
}

/// `LPSTR CharNextExA(WORD CodePage, LPCSTR lpCurrentChar, DWORD dwFlags)`:
/// as CharNextA; no code page here has lead bytes.
#[unsafe(no_mangle)]
pub extern "system" fn CharNextExA(_cp: u16, p: Ptr, _flags: u32) -> u64 {
    CharNextA(p)
}

/// `LPSTR CharPrevExA(WORD CodePage, LPCSTR lpStart, LPCSTR lpCurrentChar,
/// DWORD dwFlags)`.
#[unsafe(no_mangle)]
pub extern "system" fn CharPrevExA(_cp: u16, start: Ptr, p: Ptr, _flags: u32) -> u64 {
    CharPrevA(start, p)
}

/// `BOOL ExitWindowsEx(UINT uFlags, DWORD dwReason)`: minwine has no
/// session to end and never touches the host's, so it answers as Windows
/// does a caller without the shutdown privilege: FALSE and
/// ERROR_PRIVILEGE_NOT_HELD (D1136).
#[unsafe(no_mangle)]
pub extern "system" fn ExitWindowsEx(_flags: u32, _reason: u32) -> u32 {
    ptr::set_last_error(ERROR_PRIVILEGE_NOT_HELD);
    0
}

/// CharUpperW and CharLowerW: a value whose high word is 0 is one
/// character, converted and returned; otherwise a string converted in
/// place, the same pointer returned (run r3 help-charupper-string-same-pointer).
fn case_w(p: u64, upper: bool) -> u64 {
    if p >> 16 == 0 {
        return u64::from(map_case(p as u16, upper));
    }
    let mut a = GuestPtr::<u16>::new(p);
    loop {
        let c = a.read();
        if c == 0 {
            break;
        }
        a.write(map_case(c, upper));
        a = a.add(1);
    }
    p
}

fn case_buff_w(p: u64, n: u32, upper: bool) -> u32 {
    if p == 0 {
        return 0;
    }
    for i in 0..n as usize {
        let a = GuestPtr::<u16>::new(p).add(i);
        a.write(map_case(a.read(), upper));
    }
    n
}

#[unsafe(no_mangle)]
pub extern "system" fn CharUpperW(p: Ptr) -> u64 {
    let p = nt_types::wide(p);
    case_w(p, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn CharLowerW(p: Ptr) -> u64 {
    let p = nt_types::wide(p);
    case_w(p, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn CharUpperBuffW(p: Ptr, n: u32) -> u32 {
    let p = nt_types::wide(p);
    case_buff_w(p, n, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn CharLowerBuffW(p: Ptr, n: u32) -> u32 {
    let p = nt_types::wide(p);
    case_buff_w(p, n, false)
}

/// `c`'s case mapping for a string of the process code page: `c` itself when
/// the mapped character is not in that page or takes another number of bytes
/// there, since the A functions convert in place (inferred: no Windows run
/// asked; D1187).
fn map_case_a(c: u16, upper: bool) -> u16 {
    let m = map_case(c, upper);
    if m == c || (c < 0x80 && m < 0x80) {
        return m;
    }
    let units = [c, m];
    let mut bytes = [[0u8; 4]; 2];
    let mut len = [0i32; 2];
    for i in 0..2 {
        let to = bytes[i].as_mut_ptr() as u64;
        len[i] = k::WideCharToMultiByte(CP_ACP, 0, units.as_ptr() as u64 + 2 * i as u64, 1, to, 4, 0, 0);
    }
    let mut back = 0u16;
    let from = bytes[1].as_ptr() as u64;
    let n = k::MultiByteToWideChar(CP_ACP, 0, from, len[1], &raw mut back as u64, 1);
    if len[0] == len[1] && n == 1 && back == m { m } else { c }
}

/// The `n` bytes at `p` converted in place. A string that is not valid in the
/// code page has only its ASCII letters converted.
fn case_a(p: u64, n: usize, upper: bool) {
    if n == 0 {
        return;
    }
    if let (Some(w), Some(o)) = (crate::proc::buf(2 * n as u64), crate::proc::buf(n as u64)) {
        let units = k::MultiByteToWideChar(CP_ACP, 0, p, n as i32, w.addr(), n as i32);
        for i in 0..units.max(0) as usize {
            let a = GuestPtr::<u16>::new(w.addr()).add(i);
            a.write(map_case_a(a.read(), upper));
        }
        if units > 0 && k::WideCharToMultiByte(CP_ACP, 0, w.addr(), units, o.addr(), n as i32, 0, 0) == n as i32 {
            ptr::copy(p, o.addr(), n as u64);
            return;
        }
    }
    for i in 0..n {
        let a = GuestPtr::<u8>::new(p).add(i);
        let c = a.read();
        a.write(if upper { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() });
    }
}

/// As [`case_w`], with one byte as the character.
fn case_str_a(p: u64, upper: bool) -> u64 {
    if p >> 16 == 0 {
        let mut c = p as u8;
        case_a(&raw mut c as u64, 1, upper);
        return u64::from(c);
    }
    case_a(p, ptr::strlen(p), upper);
    p
}

/// `LPSTR CharUpperA(LPSTR lpsz)`.
#[unsafe(no_mangle)]
pub extern "system" fn CharUpperA(p: Ptr) -> u64 {
    case_str_a(nt_types::wide(p), true)
}

/// `LPSTR CharLowerA(LPSTR lpsz)`.
#[unsafe(no_mangle)]
pub extern "system" fn CharLowerA(p: Ptr) -> u64 {
    case_str_a(nt_types::wide(p), false)
}

/// `DWORD CharUpperBuffA(LPSTR lpsz, DWORD cchLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn CharUpperBuffA(p: Ptr, n: u32) -> u32 {
    let p = nt_types::wide(p);
    if p == 0 {
        return 0;
    }
    case_a(p, n as usize, true);
    n
}

/// `DWORD CharLowerBuffA(LPSTR lpsz, DWORD cchLength)`.
#[unsafe(no_mangle)]
pub extern "system" fn CharLowerBuffA(p: Ptr, n: u32) -> u32 {
    let p = nt_types::wide(p);
    if p == 0 {
        return 0;
    }
    case_a(p, n as usize, false);
    n
}

#[unsafe(no_mangle)]
pub extern "system" fn IsCharAlphaW(c: u32) -> u32 {
    u32::from(props(c as u16).0)
}

#[unsafe(no_mangle)]
pub extern "system" fn IsCharAlphaNumericW(c: u32) -> u32 {
    u32::from(props(c as u16).1)
}

#[unsafe(no_mangle)]
pub extern "system" fn IsCharUpperW(c: u32) -> u32 {
    u32::from(props(c as u16).2)
}

#[unsafe(no_mangle)]
pub extern "system" fn IsCharLowerW(c: u32) -> u32 {
    u32::from(props(c as u16).3)
}

/// A byte's character in the ANSI code page: the IsChar*A forms are the W
/// ones' answers for it (D1314).
fn props_a(c: i8) -> (bool, bool, bool, bool) {
    props(crate::proc::byte_to_w(c as u8))
}

#[unsafe(no_mangle)]
pub extern "system" fn IsCharAlphaA(c: i8) -> u32 {
    u32::from(props_a(c).0)
}

#[unsafe(no_mangle)]
pub extern "system" fn IsCharAlphaNumericA(c: i8) -> u32 {
    u32::from(props_a(c).1)
}

#[unsafe(no_mangle)]
pub extern "system" fn IsCharUpperA(c: i8) -> u32 {
    u32::from(props_a(c).2)
}

#[unsafe(no_mangle)]
pub extern "system" fn IsCharLowerA(c: i8) -> u32 {
    u32::from(props_a(c).3)
}

/// `n` bytes of code page `from` re-encoded in code page `to` at `dst`
/// (the same buffer allowed): through UTF-16, unmappable characters as the
/// code page's default.
fn recode(src: u64, n: usize, dst: u64, from: u32, to: u32) -> bool {
    if n == 0 {
        return true;
    }
    let Some(w) = crate::proc::buf(2 * n as u64) else { return false };
    let units = k::MultiByteToWideChar(from, 0, src, n as i32, w.addr(), n as i32);
    if units <= 0 {
        return false;
    }
    let Some(o) = crate::proc::buf(n as u64) else { return false };
    let bytes = k::WideCharToMultiByte(to, 0, w.addr(), units, o.addr(), n as i32, 0, 0);
    if bytes <= 0 {
        return false;
    }
    ptr::copy(dst, o.addr(), bytes as u64);
    true
}

#[unsafe(no_mangle)]
pub extern "system" fn CharToOemA(src: Ptr, dst: Ptr) -> u32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    if src == 0 || dst == 0 {
        return 0;
    }
    let n = ptr::strlen(src) + 1;
    u32::from(recode(src, n, dst, CP_ACP, CP_OEMCP))
}

#[unsafe(no_mangle)]
pub extern "system" fn CharToOemBuffA(src: Ptr, dst: Ptr, n: u32) -> u32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    if src == 0 || dst == 0 {
        return 0;
    }
    u32::from(recode(src, n as usize, dst, CP_ACP, CP_OEMCP))
}

#[unsafe(no_mangle)]
pub extern "system" fn CharToOemBuffW(src: Ptr, dst: Ptr, n: u32) -> u32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    if src == 0 || dst == 0 {
        return 0;
    }
    if n == 0 {
        return 1;
    }
    u32::from(k::WideCharToMultiByte(CP_OEMCP, 0, src, n as i32, dst, n as i32, 0, 0) > 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn CharToOemW(src: Ptr, dst: Ptr) -> u32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    if src == 0 || dst == 0 {
        return 0;
    }
    let n = ptr::wcslen(src) + 1;
    u32::from(k::WideCharToMultiByte(CP_OEMCP, 0, src, n as i32, dst, n as i32, 0, 0) > 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn OemToCharA(src: Ptr, dst: Ptr) -> u32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    if src == 0 || dst == 0 {
        return 0;
    }
    let n = ptr::strlen(src) + 1;
    u32::from(recode(src, n, dst, CP_OEMCP, CP_ACP))
}

#[unsafe(no_mangle)]
pub extern "system" fn OemToCharBuffA(src: Ptr, dst: Ptr, n: u32) -> u32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    if src == 0 || dst == 0 {
        return 0;
    }
    u32::from(recode(src, n as usize, dst, CP_OEMCP, CP_ACP))
}

#[unsafe(no_mangle)]
pub extern "system" fn OemToCharW(src: Ptr, dst: Ptr) -> u32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    if src == 0 || dst == 0 {
        return 0;
    }
    let n = ptr::strlen(src) + 1;
    u32::from(k::MultiByteToWideChar(CP_OEMCP, 0, src, n as i32, dst, n as i32) > 0)
}

/// `BOOL OemToCharBuffW(LPCSTR lpszSrc, LPWSTR lpszDst, DWORD
/// cchDstLength)`: that many characters, NULs among them. It is FALSE only
/// for one address for both buffers, with ERROR_INVALID_ADDRESS (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn OemToCharBuffW(src: Ptr, dst: Ptr, n: u32) -> u32 {
    let (src, dst) = (nt_types::wide(src), nt_types::wide(dst));
    if src == dst {
        ptr::set_last_error(ERROR_INVALID_ADDRESS);
        return 0;
    }
    if n == 0 {
        return 1;
    }
    u32::from(k::MultiByteToWideChar(CP_OEMCP, 0, src, n as i32, dst, n as i32) > 0)
}

// ------------------------------------------------------------ wsprintf

/// wsprintf's output limit, the terminating NUL included (Windows
/// documentation).
const WSPRINTF_MAX: usize = 1024;

/// The output: UTF-16, or with `ansi` bytes (`c` is then a byte).
struct Out {
    buf: u64,
    n: usize,
    ansi: bool,
}

impl Out {
    fn put(&self, c: u16) {
        if self.ansi {
            GuestPtr::<u8>::new(self.buf).add(self.n).write(c as u8);
        } else {
            GuestPtr::<u16>::new(self.buf).add(self.n).write(c);
        }
    }
    fn push(&mut self, c: u16) {
        if self.n + 1 < WSPRINTF_MAX {
            self.put(c);
            self.n += 1;
        }
    }
    /// `c`, a byte of an ANSI string or a unit of a UTF-16 one, in the
    /// output's width.
    fn push_converted(&mut self, c: u16, from_ansi: bool) {
        if from_ansi == self.ansi {
            self.push(c);
        } else if from_ansi {
            let (mut b, mut w) = ([c as u8], [0u16; 2]);
            k::MultiByteToWideChar(CP_ACP, 0, ptr::addr_of(&mut b), 1, ptr::addr_of(&mut w), 2);
            self.push(w[0]);
        } else {
            let (mut w, mut b) = ([c], [0u8; 4]);
            let n = k::WideCharToMultiByte(CP_ACP, 0, ptr::addr_of(&mut w), 1, ptr::addr_of(&mut b), 4, 0, 0);
            for b in b.iter().take(n.max(0) as usize) {
                self.push(u16::from(*b));
            }
        }
    }
    fn pad(&mut self, c: u16, k: usize) {
        for _ in 0..k {
            self.push(c);
        }
    }
}

/// wvsprintfW: Windows' wsprintf formats (no floating point): flags `-`,
/// `0` and `#`, a width, a precision, the `h`, `l`, `w` and `I64` sizes and
/// the types c, C, d, i, u, x, X, p, s and S; `%s` is UTF-16 and `%S` or
/// `%hs` ANSI (run r3 help-wsprintf*). The output is at most 1023
/// characters and a NUL; the value is its length.
#[unsafe(no_mangle)]
pub extern "system" fn wvsprintfW(buf: Ptr, fmt: Ptr, args: Ptr) -> i32 {
    format(nt_types::wide(buf), nt_types::wide(fmt), nt_types::wide(args), false)
}

/// wvsprintfA: as [`wvsprintfW`] in ANSI; `%s` and `%c` are ANSI, `%S`,
/// `%ls` and `%lc` UTF-16 (Learn, wsprintf).
#[unsafe(no_mangle)]
pub extern "system" fn wvsprintfA(buf: Ptr, fmt: Ptr, args: Ptr) -> i32 {
    format(nt_types::wide(buf), nt_types::wide(fmt), nt_types::wide(args), true)
}

fn format(buf: u64, fmt: u64, args: u64, ansi: bool) -> i32 {
    if buf == 0 || fmt == 0 {
        return 0;
    }
    let mut out = Out { buf, n: 0, ansi };
    let mut arg = GuestPtr::<Ptr>::new(args);
    // A pointer-sized argument, or a 64-bit one (`I64`): two words on x86.
    let mut next = |big: bool| {
        let v = nt_types::wide(arg.read());
        arg = arg.add(1);
        if big && ptr::PTR_BYTES == 4 {
            let high = nt_types::wide(arg.read());
            arg = arg.add(1);
            return v | high << 32;
        }
        v
    };
    // The format's units, by index.
    let mut f = 0usize;
    let rd = |i: usize| {
        if ansi { u16::from(GuestPtr::<u8>::new(fmt).add(i).read()) } else { GuestPtr::<u16>::new(fmt).add(i).read() }
    };
    loop {
        let c = rd(f);
        if c == 0 {
            break;
        }
        f += 1;
        if c != u16::from(b'%') {
            out.push(c);
            continue;
        }
        let (mut left, mut zero, mut hash) = (false, false, false);
        loop {
            match rd(f) {
                0x2D => left = true,
                0x30 => zero = true,
                0x23 => hash = true,
                _ => break,
            }
            f += 1;
        }
        let mut width = 0usize;
        while (0x30..=0x39).contains(&rd(f)) {
            width = width * 10 + usize::from(rd(f) - 0x30);
            f += 1;
        }
        let mut precision: Option<usize> = None;
        if rd(f) == u16::from(b'.') {
            f += 1;
            let mut p = 0usize;
            while (0x30..=0x39).contains(&rd(f)) {
                p = p * 10 + usize::from(rd(f) - 0x30);
                f += 1;
            }
            precision = Some(p);
        }
        // Sizes: h (narrow), l or w (wide), I64.
        let (mut narrow, mut wide, mut big) = (false, false, false);
        loop {
            match rd(f) {
                0x68 => narrow = true,
                0x6C | 0x77 => wide = true,
                0x49 if rd(f + 1) == u16::from(b'6') && rd(f + 2) == u16::from(b'4') => {
                    big = true;
                    f += 2;
                }
                _ => break,
            }
            f += 1;
        }
        let t = rd(f);
        if t == 0 {
            break;
        }
        f += 1;
        let mut text = [0u16; 66];
        let mut len = 0usize;
        let mut ansi_str = 0u64;
        let mut wide_str = 0u64;
        let mut neg = false;
        // The width of `text`: the output's but for a character argument.
        let mut char_ansi = ansi;
        match t {
            0x25 => {
                out.push(t);
                continue;
            }
            // c and C: a character of the call's or the other width.
            0x63 | 0x43 => {
                let v = next(false);
                char_ansi = narrow || (!wide && ansi == (t == 0x63));
                text[0] = if char_ansi { v as u16 & 0xFF } else { v as u16 };
                len = 1;
            }
            0x73 | 0x53 => {
                let v = next(false);
                if narrow || (!wide && ansi == (t == 0x73)) {
                    ansi_str = v;
                } else {
                    wide_str = v;
                }
            }
            0x64 | 0x69 | 0x75 | 0x78 | 0x58 | 0x70 => {
                let raw = next(big);
                let pointer = t == 0x70;
                let v: u64 = if big || pointer {
                    raw
                } else if t == 0x64 || t == 0x69 {
                    i64::from(raw as u32 as i32) as u64
                } else {
                    u64::from(raw as u32)
                };
                let signed = t == 0x64 || t == 0x69;
                let mut mag = if signed && (v as i64) < 0 {
                    neg = true;
                    (v as i64).unsigned_abs()
                } else {
                    v
                };
                let base = if t == 0x64 || t == 0x69 || t == 0x75 { 10 } else { 16 };
                let digits: &[u8] = if t == 0x78 { b"0123456789abcdef" } else { b"0123456789ABCDEF" };
                let mut tmp = [0u16; 64];
                let mut k2 = 0;
                loop {
                    tmp[k2] = u16::from(digits[(mag % base) as usize]);
                    mag /= base;
                    k2 += 1;
                    if mag == 0 {
                        break;
                    }
                }
                // %p: the pointer's 16 digits (run r3: 0000000000001234), 8
                // in 32-bit code.
                let min = if pointer { 2 * ptr::PTR_BYTES as usize } else { precision.unwrap_or(0) };
                while k2 < min && k2 < 64 {
                    tmp[k2] = u16::from(b'0');
                    k2 += 1;
                }
                if hash && base == 16 && v != 0 && !pointer {
                    text[len] = u16::from(b'0');
                    text[len + 1] = if t == 0x58 { u16::from(b'X') } else { u16::from(b'x') };
                    len += 2;
                }
                for i in (0..k2).rev() {
                    text[len] = tmp[i];
                    len += 1;
                }
            }
            _ => {
                // An unknown type is copied as it is.
                out.push(t);
                continue;
            }
        }
        // Strings: their characters up to the precision.
        let mut src_len = 0usize;
        let null = (ansi_str == 0 && wide_str == 0) && matches!(t, 0x73 | 0x53);
        if null {
            for (i, b) in b"(null)".iter().enumerate() {
                text[i] = u16::from(*b);
            }
            len = 6;
        } else if wide_str != 0 {
            src_len = ptr::wcslen(wide_str);
        } else if ansi_str != 0 {
            src_len = ptr::strlen(ansi_str);
        }
        let is_str = !null && (wide_str != 0 || ansi_str != 0);
        let body = if is_str { precision.map_or(src_len, |p| p.min(src_len)) } else { len + usize::from(neg) };
        let fill = width.saturating_sub(body);
        if !left {
            if zero && !is_str {
                if neg {
                    out.push(u16::from(b'-'));
                    neg = false;
                }
                out.pad(u16::from(b'0'), fill);
            } else {
                out.pad(u16::from(b' '), fill);
            }
        }
        if neg {
            out.push(u16::from(b'-'));
        }
        if is_str {
            for i in 0..body {
                if wide_str != 0 {
                    out.push_converted(GuestPtr::<u16>::new(wide_str).add(i).read(), false);
                } else {
                    out.push_converted(u16::from(GuestPtr::<u8>::new(ansi_str).add(i).read()), true);
                }
            }
        } else {
            for &c in &text[..len] {
                out.push_converted(c, char_ansi);
            }
        }
        if left {
            out.pad(u16::from(b' '), fill);
        }
    }
    out.put(0);
    out.n as i32
}

// ------------------------------------------------------------ string tables

const RT_STRING: u64 = 6;

/// String `id` of `module`'s RT_STRING blocks (16 strings a block, each a
/// length and its units): its address and length.
fn find_string(module: u64, id: u32) -> Option<(u64, u32)> {
    let res = k::FindResourceW(module, u64::from((id >> 4) + 1), RT_STRING);
    if res == 0 {
        return None;
    }
    let size = u64::from(k::SizeofResource(module, res));
    let mut p = k::LockResource(k::LoadResource(module, res));
    let end = p + size;
    if p == 0 {
        return None;
    }
    for _ in 0..(id & 15) {
        if p + 2 > end {
            return None;
        }
        p += 2 + 2 * u64::from(ptr::read_u16(p));
    }
    if p + 2 > end {
        return None;
    }
    let n = u32::from(ptr::read_u16(p));
    Some((p + 2, n))
}

// kernelbase exports both names too, and the linker would take its import
// for the 32-bit export (D1143).
guest_common::own_entry! { own_LoadStringA => LoadStringA, own_LoadStringW => LoadStringW }

/// LoadStringW: a NULL buffer is ERROR_INVALID_PARAMETER (run r3
/// help-loadstring-null-buffer); a missing block 0 with FindResource's
/// error (1814, or the MUI errors 15100 and 15105); an empty string 0 with
/// the last error untouched (M9 Task 41, native run r2 of `m9_mui_probe`,
/// `fallback-*-lsw-user32`: `2:0!0`); a zero size gives the string's
/// read-only address and its length (Windows documentation). The block is
/// found in the thread's UI-language order, satellites included (D668
/// item 3).
pub extern "system" fn LoadStringW(module: Ptr, id: u32, buf: Ptr, max: i32) -> i32 {
    let module = nt_types::wide(module);
    let buf = nt_types::wide(buf);
    if buf == 0 {
        ptr::set_last_error(87);
        return 0;
    }
    let Some((s, n)) = find_string(module, id) else { return 0 };
    if max == 0 {
        ptr::write_ptr(buf, s);
        return n as i32;
    }
    let k2 = (n as i32).min(max - 1).max(0);
    ptr::copy(buf, s, 2 * k2 as u64);
    GuestPtr::<u16>::new(buf).add(k2 as usize).write(0);
    k2
}

pub extern "system" fn LoadStringA(module: Ptr, id: u32, buf: Ptr, max: i32) -> i32 {
    let module = nt_types::wide(module);
    let buf = nt_types::wide(buf);
    if buf == 0 || max <= 0 {
        ptr::set_last_error(87);
        return 0;
    }
    let Some((s, n)) = find_string(module, id) else { return 0 };
    if n == 0 {
        ptr::write_u8(buf, 0);
        return 0;
    }
    // Converted whole, then cut to the buffer.
    let Some(t) = crate::proc::buf(2 * u64::from(n)) else {
        ptr::set_last_error(8);
        return 0;
    };
    let all = k::WideCharToMultiByte(CP_ACP, 0, s, n as i32, t.addr(), 2 * n as i32, 0, 0).max(0);
    let bytes = all.min(max - 1);
    ptr::copy(buf, t.addr(), bytes as u64);
    GuestPtr::<u8>::new(buf).add(bytes as usize).write(0);
    bytes
}
