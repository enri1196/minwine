//! shlwapi's own string functions (M11, D1324): sizes and times as text,
//! `wnsprintf`, `STRRET` and the few copies kernelbase has no name for. The
//! rest forwards to kernelbase (`exports.def`).

use com::bstr::{HEADER, Header, block_size};
use guest_common::ptr::{self, GuestPtr, VaList};
use guest_common::{exports, exports_aw, field};
use shell::text::{Text, TextMut};
use shell::{hr, printf, sizes, strs};

use crate::base::{self, Wide, g};
use crate::imports::{self as k, CoTaskBlock};

const LOCALE_USER_DEFAULT: u32 = 0x400;
const LOCALE_SDECIMAL: u32 = 0xE;
const LOCALE_STHOUSAND: u32 = 0xF;

/// The user's separator, at most three characters (Learn), and its length.
fn separator(which: u32) -> ([u16; 4], usize) {
    let mut s = [0u16; 4];
    let n = k::GetLocaleInfoW(LOCALE_USER_DEFAULT, which, base::addr_of(&mut s), 4);
    (s, (n.max(1) - 1) as usize)
}

/// The text `make` writes, whole in the buffer or not at all (inferred): is
/// it there?
fn whole(buf: u64, cch: u32, wide: bool, make: impl FnOnce(&mut dyn FnMut(u16))) -> bool {
    let mut text = base::empty();
    let mut ok = true;
    make(&mut |u| ok &= base::push(&mut text, [u]).is_some());
    ok && base::width(&text, wide).is_some_and(|n| n < cch as usize)
        && base::put(&text, buf, cch as usize, wide).is_some()
}

fn byte_size(value: u64, buf: u64, cch: u32, wide: bool) -> u64 {
    let (point, n) = separator(LOCALE_SDECIMAL);
    or_null(whole(buf, cch, wide, |push| sizes::signed_byte_size(value as i64, &point[..n], push)), buf)
}

/// `buf` when it was written, else NULL (Learn).
fn or_null(ok: bool, buf: u64) -> u64 {
    if ok { buf } else { 0 }
}

/// `SFBS_FLAGS`.
const ROUND_TO_NEAREST_DISPLAYED_DIGIT: u32 = 1;
const TRUNCATE_UNDISPLAYED_DECIMAL_DIGITS: u32 = 2;

/// `STRRET::uType`.
const STRRET_WSTR: u32 = 0;
const STRRET_OFFSET: u32 = 1;
const STRRET_CSTR: u32 = 2;

/// The text of the `STRRET` at `p` for the item `pidl`: a string of its own
/// (freed here, as Learn says), an offset into the item, or characters in
/// place. The other results are errors (inferred).
fn strret(p: u64, pidl: u64) -> Result<Wide, u32> {
    if p == 0 {
        return Err(hr::E_INVALIDARG);
    }
    // The union after `uType` is aligned for its pointer.
    let member = p + ptr::PTR_BYTES;
    let text = match ptr::read_u32(p) {
        STRRET_WSTR => {
            let owned = CoTaskBlock::from_raw(ptr::read_ptr(member)).ok_or(hr::E_FAIL)?;
            // The structure is no longer valid; a second use finds no string.
            ptr::write_ptr(member, 0);
            base::text_of(owned.addr(), true)
        }
        STRRET_OFFSET if pidl != 0 => base::text_of(pidl + u64::from(ptr::read_u32(member)), false),
        STRRET_CSTR => base::text_of(member, false),
        _ => return Err(hr::E_INVALIDARG),
    };
    text.ok_or(hr::E_OUTOFMEMORY)
}

/// `text` in COM task memory, of the wanted width.
pub fn task_string(text: &[u16], wide: bool) -> Option<u64> {
    let cch = base::width(text, wide)? + 1;
    let block = CoTaskBlock::new((cch as u64) << u32::from(wide))?;
    base::put(text, block.addr(), cch, wide)?;
    Some(block.into_raw())
}

/// `text` as a BSTR: a process-heap block in oleaut32's layout, as combase
/// makes its error objects' strings, so oleaut32 need not load.
fn bstr(text: &[u16]) -> Option<u64> {
    let bytes = 2 * text.len() as u64;
    let block = k::HeapBlock::new(block_size(bytes)?)?;
    let head = GuestPtr::<Header>::new(block.addr());
    field!(head, Header.byte_len).write(bytes as u32);
    let p = block.into_raw() + HEADER;
    let units = GuestPtr::<u16>::new(p);
    text.iter().enumerate().for_each(|(i, &u)| units.add(i).write(u));
    units.add(text.len()).write(0);
    Some(p)
}

/// `wnsprintf`'s arguments and output around `shell::printf`.
struct Call {
    args: VaList,
    out: u64,
    cch: usize,
    n: usize,
    cut: bool,
    wide: bool,
}

impl Call {
    fn unit_out(&mut self, c: u16) {
        if self.n + 1 < self.cch {
            g(self.out, self.wide).put(self.n, c);
            self.n += 1;
        } else {
            self.cut = true;
        }
    }
}

impl printf::Call for Call {
    fn next(&mut self, big: bool) -> u64 {
        if big { self.args.arg64() } else { self.args.arg() }
    }
    fn unit(&self, at: u64, ansi: bool, i: usize) -> u16 {
        g(at, !ansi).at(i)
    }
    fn push(&mut self, c: u16, ansi: bool) {
        if ansi != self.wide {
            return self.unit_out(c);
        }
        if ansi {
            let (mut b, mut w) = ([c as u8], [0u16; 2]);
            k::MultiByteToWideChar(0, 0, base::addr_of(&mut b), 1, base::addr_of(&mut w), 2);
            return self.unit_out(w[0]);
        }
        let (mut w, mut b) = ([c], [0u8; 4]);
        let n = k::WideCharToMultiByte(0, 0, base::addr_of(&mut w), 1, base::addr_of(&mut b), 4, 0, 0);
        b.iter().take(n.max(0) as usize).for_each(|&b| self.unit_out(u16::from(b)));
    }
}

exports_aw! {
    /// `int wvnsprintf(PTSTR pszDest, int cchDest, PCTSTR pszFmt, va_list
    /// arglist)`: `wsprintf`'s formats without `%p` (Learn), in a buffer of
    /// `cchDest` characters. A text that does not fit is cut, terminated,
    /// and the answer is -1 (inferred from Learn's "a negative value is
    /// returned if an error occurs"). Learn also says that only the left
    /// alignment flag works; the flags `0` and `#` do here, as in `wsprintf`
    /// (inferred: harmless to who does not use them).
    fn wvnsprintfA/wvnsprintfW(out: Ptr, cch: i32, fmt: Ptr, args: Ptr; wide) -> i32 {
        if out == 0 || cch <= 0 || fmt == 0 {
            return -1;
        }
        let mut call = Call { args: VaList::new(args), out, cch: cch as usize, n: 0, cut: false, wide };
        printf::format(&g(fmt, wide), printf::Form { ansi: !wide, pointer: 0 }, &mut call);
        g(out, wide).put(call.n, 0);
        if call.cut { -1 } else { call.n as i32 }
    }
    /// `PTSTR StrFormatKBSize(LONGLONG qdw, PTSTR pszBuf, UINT cchBuf)`
    fn StrFormatKBSizeA/StrFormatKBSizeW(value: u64, buf: Ptr, cch: u32; wide) -> u64 {
        let (comma, n) = separator(LOCALE_STHOUSAND);
        or_null(whole(buf, cch, wide, |push| sizes::kb_size(value as i64, &comma[..n], push)), buf)
    }
    /// `int StrFromTimeInterval(PTSTR pszOut, UINT cchMax, DWORD dwTimeMS,
    /// int digits)`: with no room, the size of the buffer it needs (Learn);
    /// else what was written, cut to fit (inferred).
    fn StrFromTimeIntervalA/StrFromTimeIntervalW(out: Ptr, cch: u32, ms: u32, digits: i32; wide) -> i32 {
        let mut n = 0;
        // ASCII, so one character each in both widths.
        sizes::time_interval(ms, digits, |u| {
            if out != 0 && n + 1 < cch as usize {
                g(out, wide).put(n, u);
            }
            n += 1;
        });
        if out == 0 || cch == 0 {
            return n as i32 + 1;
        }
        let n = n.min(cch as usize - 1);
        g(out, wide).put(n, 0);
        n as i32
    }
    /// `HRESULT StrRetToBuf(STRRET *pstr, PCUITEMID_CHILD pidl, LPTSTR
    /// pszBuf, UINT cchBuf)`: cut to fit (Learn).
    fn StrRetToBufA/StrRetToBufW(p: Ptr, pidl: Ptr, buf: Ptr, cch: u32; wide) -> u32 {
        let text = match strret(p, pidl) {
            Ok(t) => t,
            Err(e) => return e,
        };
        match base::put(&text, buf, cch as usize, wide) {
            Some(_) => hr::S_OK,
            None => hr::E_INVALIDARG,
        }
    }
    /// `HRESULT StrRetToStr(STRRET *pstr, PCUITEMID_CHILD pidl, LPTSTR
    /// *ppsz)`: the string is the caller's to free with `CoTaskMemFree`.
    fn StrRetToStrA/StrRetToStrW(p: Ptr, pidl: Ptr, out: Ptr; wide) -> u32 {
        if out == 0 {
            return hr::E_INVALIDARG;
        }
        ptr::write_ptr(out, 0);
        match strret(p, pidl).and_then(|t| task_string(&t, wide).ok_or(hr::E_OUTOFMEMORY)) {
            Ok(s) => {
                ptr::write_ptr(out, s);
                hr::S_OK
            }
            Err(e) => e,
        }
    }
    /// `PTSTR StrNCat(PTSTR psz1, PCTSTR psz2, int cchMax)`: the terminator
    /// counts in `cchMax` ([`strs::cat_n`]).
    fn StrNCatA/StrNCatW(dst: Ptr, src: Ptr, n: i32; wide) -> u64 {
        if dst != 0 && src != 0 && n > 0 {
            strs::cat_n(&mut g(dst, wide), &g(src, wide), n as usize);
        }
        dst
    }
    /// `BOOL ChrCmpI(WORD|WCHAR w1, WORD|WCHAR w2)`: 0 when they are the
    /// same but for their case (Learn).
    fn ChrCmpIA/ChrCmpIW(a: u16, b: u16; wide) -> u32 {
        if a == b {
            return 0;
        }
        let mut text = [a, 0];
        let mut bytes = [a as u8, 0];
        let found = if wide {
            k::StrChrIW(base::addr_of(&mut text), b)
        } else {
            k::StrChrIA(base::addr_of(&mut bytes), b)
        };
        u32::from(found == 0)
    }
    /// `BOOL IntlStrEqWorker(BOOL fCaseSens, PCTSTR lpString1, PCTSTR
    /// lpString2, int nChar)`: `StrIsIntlEqual`'s answer, which Learn
    /// describes with the same words.
    fn IntlStrEqWorkerA/IntlStrEqWorkerW(case: u32, a: Ptr, b: Ptr, n: i32; wide) -> u32 {
        if wide { k::StrIsIntlEqualW(case, a, b, n) } else { k::StrIsIntlEqualA(case, a, b, n) }
    }
}

exports! {
    /// `PWSTR StrFormatByteSizeW(LONGLONG qdw, PWSTR pszBuf, UINT cchBuf)`:
    /// three digits, those beyond them dropped (Learn's table).
    fn StrFormatByteSizeW(value: u64, buf: Ptr, cch: u32) -> u64 {
        byte_size(value, buf, cch, true)
    }
    /// `PSTR StrFormatByteSizeA(DWORD dw, PSTR pszBuf, UINT cchBuf)`
    fn StrFormatByteSizeA(value: u32, buf: Ptr, cch: u32) -> u64 {
        byte_size(u64::from(value), buf, cch, false)
    }
    /// `PSTR StrFormatByteSize64A(LONGLONG qdw, PSTR pszBuf, UINT cchBuf)`
    fn StrFormatByteSize64A(value: u64, buf: Ptr, cch: u32) -> u64 {
        byte_size(value, buf, cch, false)
    }
    /// `HRESULT StrFormatByteSizeEx(ULONGLONG ull, SFBS_FLAGS flags, PWSTR
    /// pszBuf, UINT cchBuf)`: one of the two flags (Learn). The value has no
    /// sign, as its type says (Wine writes -1 for the largest).
    fn StrFormatByteSizeEx(value: u64, flags: u32, buf: Ptr, cch: u32) -> u32 {
        let round = match flags {
            ROUND_TO_NEAREST_DISPLAYED_DIGIT => true,
            TRUNCATE_UNDISPLAYED_DECIMAL_DIGITS => false,
            _ => return hr::E_INVALIDARG,
        };
        if buf == 0 {
            return hr::E_INVALIDARG;
        }
        let (point, n) = separator(LOCALE_SDECIMAL);
        let ok = whole(buf, cch, true, |push| sizes::byte_size(value, round, &point[..n], push));
        if ok { hr::S_OK } else { hr::INSUFFICIENT_BUFFER }
    }
    /// `HRESULT StrRetToBSTR(STRRET *pstr, PCUITEMID_CHILD pidl, BSTR
    /// *pbstr)`
    fn StrRetToBSTR(p: Ptr, pidl: Ptr, out: Ptr) -> u32 {
        if out == 0 {
            return hr::E_INVALIDARG;
        }
        ptr::write_ptr(out, 0);
        let text = match strret(p, pidl) {
            Ok(t) => t,
            Err(e) => return e,
        };
        let Some(b) = bstr(&text) else { return hr::E_OUTOFMEMORY };
        ptr::write_ptr(out, b);
        hr::S_OK
    }
    /// `PWSTR StrCpyW(PWSTR psz1, PCWSTR psz2)`
    fn StrCpyW(dst: Ptr, src: Ptr) -> u64 {
        if dst != 0 && src != 0 {
            strs::copy_n(&mut g(dst, true), &g(src, true), usize::MAX);
        }
        dst
    }
    /// `PWSTR StrCatW(PWSTR psz1, PCWSTR psz2)`
    fn StrCatW(dst: Ptr, src: Ptr) -> u64 {
        if dst != 0 && src != 0 {
            strs::cat_n(&mut g(dst, true), &g(src, true), usize::MAX);
        }
        dst
    }
    /// `CHAR SHStripMneumonicA(LPSTR pszMenu)`
    fn SHStripMneumonicA(text: Ptr) -> u8 {
        if text == 0 { 0 } else { strs::strip_mnemonic(&mut g(text, false), false) as u8 }
    }
    /// `WCHAR SHStripMneumonicW(LPWSTR pszMenu)`
    fn SHStripMneumonicW(text: Ptr) -> u16 {
        if text == 0 { 0 } else { strs::strip_mnemonic(&mut g(text, true), true) }
    }
}
