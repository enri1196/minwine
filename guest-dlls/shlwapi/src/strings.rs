//! shlwapi's own string functions (M11, D1324, D1467): sizes and times as text,
//! `wnsprintf`, `STRRET` and the few copies kernelbase has no name for. The
//! rest forwards to kernelbase (`exports.def`). What each does at its limits is what
//! runs C41 to C45 of the typing work show (`docs/m11-evidence/typed`).

use com::bstr::{HEADER, Header, block_size};
use guest_common::com::BStr;
use guest_common::field;
use nt_types::abi::{AnsiString, UnicodeString};
use shell::nprintf::{self, Room};
use shell::{hr, sizes, strs};

use crate::handle::Win32;
use crate::imports::{self as k, CoTaskBlock, HeapBlock};
use crate::ptr::{self, GuestPtr, GuestSlice, VaList, give, keeping, start_of_mut, wide_str};
use crate::text::{self, InPlace, NoMemory, Put, Text, Unit, narrow_char, put, put_last, task_text};
use crate::widths;

const LOCALE_USER_DEFAULT: u32 = 0x400;
const LOCALE_SDECIMAL: u32 = 0xE;
const LOCALE_STHOUSAND: u32 = 0xF;

/// The user's separator, at most three characters (Learn), and its length.
fn separator(which: u32) -> ([u16; 4], usize) {
    let mut s = [0u16; 4];
    let n = k::GetLocaleInfoW(LOCALE_USER_DEFAULT, which, start_of_mut(&mut s), 4);
    (s, (n.max(1) - 1) as usize)
}

/// A size or a time: numbers of at most 20 digits with separators, and a unit.
struct Short {
    units: [u16; 64],
    len: usize,
}

impl Short {
    fn new(make: impl FnOnce(&mut dyn FnMut(u16))) -> Short {
        let mut short = Short { units: [0; 64], len: 0 };
        make(&mut |u| {
            if let Some(unit) = short.units.get_mut(short.len) {
                *unit = u;
                short.len += 1;
            }
        });
        short
    }

    fn units(&self) -> &[u16] {
        &self.units[..self.len]
    }
}

/// `text` for the program, cut to its room: `buf`, or NULL without one. Of an ANSI text
/// the last error says that it is cut (run C41).
fn shown<T: Unit>(text: &Short, buf: GuestPtr<T>, cch: u32) -> GuestPtr<T> {
    if buf.is_null() || cch == 0 {
        return buf;
    }
    match put(text.units(), buf, cch as usize) {
        Ok(put) => {
            if !put.is_whole() && !T::WIDE {
                k::SetLastError(Win32::INSUFFICIENT_BUFFER);
            }
            buf
        }
        Err(NoMemory) => GuestPtr::null(),
    }
}

/// Three digits, those beyond them dropped (Learn's table).
fn byte_size<T: Unit>(value: u64, buf: GuestPtr<T>, cch: u32) -> GuestPtr<T> {
    let (point, n) = separator(LOCALE_SDECIMAL);
    shown(&Short::new(|push| sizes::signed_byte_size(value as i64, &point[..n], push)), buf, cch)
}

/// `PWSTR StrFormatByteSizeW(LONGLONG qdw, PWSTR pszBuf, UINT cchBuf)`
#[unsafe(no_mangle)]
pub extern "system" fn StrFormatByteSizeW(value: u64, buf: GuestPtr<u16>, cch: u32) -> GuestPtr<u16> {
    byte_size(value, buf, cch)
}

/// `PSTR StrFormatByteSizeA(DWORD dw, PSTR pszBuf, UINT cchBuf)`
#[unsafe(no_mangle)]
pub extern "system" fn StrFormatByteSizeA(value: u32, buf: GuestPtr<u8>, cch: u32) -> GuestPtr<u8> {
    byte_size(value.into(), buf, cch)
}

/// `PSTR StrFormatByteSize64A(LONGLONG qdw, PSTR pszBuf, UINT cchBuf)`
#[unsafe(no_mangle)]
pub extern "system" fn StrFormatByteSize64A(value: u64, buf: GuestPtr<u8>, cch: u32) -> GuestPtr<u8> {
    byte_size(value, buf, cch)
}

/// `HRESULT StrFormatByteSizeEx(ULONGLONG ull, SFBS_FLAGS flags, PWSTR pszBuf, UINT
/// cchBuf)`: one of the two flags (Learn). The value has no sign, as its type says. After
/// a failure the text is empty, also in a buffer that is said to have no room (run C41).
#[unsafe(no_mangle)]
pub extern "system" fn StrFormatByteSizeEx(value: u64, flags: u32, buf: GuestPtr<u16>, cch: u32) -> u32 {
    /// `SFBS_FLAGS`.
    const ROUND_TO_NEAREST_DISPLAYED_DIGIT: u32 = 1;
    const TRUNCATE_UNDISPLAYED_DECIMAL_DIGITS: u32 = 2;
    let round = match flags {
        ROUND_TO_NEAREST_DISPLAYED_DIGIT => Some(true),
        TRUNCATE_UNDISPLAYED_DECIMAL_DIGITS => Some(false),
        _ => None,
    };
    let Some(round) = round.filter(|_| cch != 0) else {
        buf.write(0);
        return hr::E_INVALIDARG;
    };
    let (point, n) = separator(LOCALE_SDECIMAL);
    let text = Short::new(|push| sizes::byte_size(value, round, &point[..n], push));
    match put(text.units(), buf, cch as usize) {
        Ok(put) if put.is_whole() => hr::S_OK,
        _ => {
            buf.write(0);
            hr::INSUFFICIENT_BUFFER
        }
    }
}

widths! {
    /// `PTSTR StrFormatKBSize(LONGLONG qdw, PTSTR pszBuf, UINT cchBuf)`
    fn StrFormatKBSizeA/StrFormatKBSizeW(value: u64, buf: GuestPtr<T>, cch: u32) -> GuestPtr<T> {
        let (comma, n) = separator(LOCALE_STHOUSAND);
        shown(&Short::new(|push| sizes::kb_size(value as i64, &comma[..n], push)), buf, cch)
    }
    /// `int StrFromTimeInterval(PTSTR pszOut, UINT cchMax, DWORD dwTimeMS, int
    /// digits)`: what was written, cut to fit; without a buffer the length of the text
    /// (run C41), and so without room, where Windows gives a number that it never set (run
    /// C43).
    fn StrFromTimeIntervalA/StrFromTimeIntervalW(out: GuestPtr<T>, cch: u32, ms: u32, digits: i32) -> i32 {
        let text = Short::new(|push| sizes::time_interval(ms, digits, push));
        if out.is_null() || cch == 0 {
            return text.len as i32;
        }
        put(text.units(), out, cch as usize).map_or(0, |put| put.len as i32)
    }
}

// --------------------------------------------------------------- wnsprintf

/// A text among `wnsprintf`'s arguments.
enum Source {
    Wide(GuestPtr<u16>),
    Ansi(GuestPtr<u8>),
}

/// `wnsprintf`'s arguments, and its output, which goes to the program's buffer as it is
/// made: a bad argument faults with what precedes it there (run C44).
struct Call<T> {
    args: VaList,
    out: GuestPtr<T>,
    /// The units that the buffer has.
    room: usize,
    n: usize,
    /// The bytes or units of a character of the other width that is not whole yet.
    begun: [u16; 4],
    begun_len: usize,
}

impl<T: Unit> Call<T> {
    fn unit_out(&mut self, c: u16) -> Room {
        if self.n + 1 >= self.room {
            return Room::Break(());
        }
        self.out.add(self.n).write(T::of(c));
        self.n += 1;
        Room::Continue(())
    }

    /// What is there of the character that is not whole, in the buffer's width.
    fn flush(&mut self) -> Room {
        let (begun, n) = (self.begun, core::mem::take(&mut self.begun_len));
        if n == 0 {
            return Room::Continue(());
        }
        if T::WIDE {
            let (units, made) = text::widened(&begun.map(|b| b as u8)[..n]);
            units[..made].iter().try_for_each(|&u| self.unit_out(u))
        } else {
            let (bytes, made) = narrow_char(&begun[..n]);
            bytes[..made].iter().try_for_each(|&b| self.unit_out(b.into()))
        }
    }

    /// Does a character of the other width go on after its first unit `c`?
    fn units_of(c: u16) -> usize {
        match c {
            _ if T::WIDE => text::char_len(c as u8),
            0xD800..0xDC00 => 2,
            _ => 1,
        }
    }
}

impl<T: Unit> nprintf::Call for Call<T> {
    type Source = Source;

    fn number(&mut self, big: bool) -> u64 {
        if big { self.args.arg64() } else { self.args.arg() }
    }

    fn pointer(&mut self) -> u64 {
        self.args.arg()
    }

    fn text(&mut self, wide: bool) -> Option<Source> {
        if wide {
            Some(ptr::argument(&mut self.args)).filter(|p| !p.is_null()).map(Source::Wide)
        } else {
            Some(ptr::argument(&mut self.args)).filter(|p| !p.is_null()).map(Source::Ansi)
        }
    }

    fn counted(&mut self, wide: bool) -> Option<(Source, usize)> {
        if wide {
            let p = Some(ptr::argument::<UnicodeString>(&mut self.args)).filter(|p| !p.is_null())?;
            let s = p.read();
            let at = GuestPtr::from(s.buffer);
            (!at.is_null()).then_some((Source::Wide(at), usize::from(s.length) / 2))
        } else {
            let p = Some(ptr::argument::<AnsiString>(&mut self.args)).filter(|p| !p.is_null())?;
            let s = p.read();
            let at = GuestPtr::from(s.buffer);
            (!at.is_null()).then_some((Source::Ansi(at), usize::from(s.length)))
        }
    }

    fn unit(&self, text: &Source, i: usize) -> u16 {
        match text {
            Source::Wide(p) => p.add(i).read(),
            Source::Ansi(p) => p.add(i).read().into(),
        }
    }

    fn push(&mut self, c: u16, wide: bool) -> Room {
        if wide == T::WIDE || (c < 0x80 && self.begun_len == 0) {
            self.flush()?;
            return self.unit_out(c);
        }
        self.begun[self.begun_len] = c;
        self.begun_len += 1;
        if self.begun_len >= Self::units_of(self.begun[0]).min(self.begun.len()) {
            self.flush()
        } else {
            Room::Continue(())
        }
    }
}

/// `int wvnsprintf(PTSTR pszDest, int cchDest, PCTSTR pszFmt, va_list arglist)`:
/// [`shell::nprintf`]'s formats in a buffer of `cchDest` characters. A text that does not
/// fit is cut, terminated, and the answer is -1; less than no room leaves an empty text
/// (runs C41 and C45).
fn wvnsprintf<T: Unit>(out: GuestPtr<T>, cch: i32, fmt: GuestPtr<T>, args: GuestPtr<u8>) -> i32 {
    const FAILED: i32 = -1;
    if cch == 0 || fmt.is_null() {
        return FAILED;
    }
    let Ok(room) = usize::try_from(cch) else {
        out.write(T::NUL);
        return FAILED;
    };
    let mut call = Call { args: ptr::va_list(args), out, room, n: 0, begun: [0; 4], begun_len: 0 };
    let form = nprintf::Form { wide: T::WIDE, wide_pointers: cfg!(target_pointer_width = "64") };
    let room = nprintf::format(&InPlace(fmt), form, &mut call).is_continue() && call.flush().is_continue();
    out.add(call.n).write(T::NUL);
    if room { call.n as i32 } else { FAILED }
}

/// The A form of [`wvnsprintf`], whose `va_list` is a `char *`.
#[unsafe(no_mangle)]
pub extern "system" fn wvnsprintfA(out: GuestPtr<u8>, cch: i32, fmt: GuestPtr<u8>, args: GuestPtr<u8>) -> i32 {
    wvnsprintf(out, cch, fmt, args)
}

/// The W form of [`wvnsprintf`].
#[unsafe(no_mangle)]
pub extern "system" fn wvnsprintfW(out: GuestPtr<u16>, cch: i32, fmt: GuestPtr<u16>, args: GuestPtr<u8>) -> i32 {
    wvnsprintf(out, cch, fmt, args)
}

// ------------------------------------------------------------------ STRRET

/// `STRRET`: its kind, and a union that is aligned for the pointer in it.
#[repr(C)]
pub(crate) struct StrRet {
    kind: u32,
    /// `pOleStr`, a text in COM task memory; or `uOffset`, 32 bits; or `cStr`, characters
    /// in place.
    text: GuestPtr<u16>,
}

/// `STRRET::uType`.
const STRRET_WSTR: u32 = 0;
const STRRET_OFFSET: u32 = 1;
const STRRET_CSTR: u32 = 2;

/// An item of an `ITEMIDLIST`, as its bytes.
type Item = GuestPtr<u8>;

/// What a `STRRET` holds.
enum Held {
    /// A text of its own, which is the caller's now and no longer the structure's: a
    /// second use finds none.
    Own(CoTaskBlock),
    /// Characters of the program's.
    Ansi(GuestPtr<u8>),
}

/// The text of the `STRRET` at `p`, whose kind is read already, for `item`. Two threads
/// with one structure do not get its text both.
fn held(kind: u32, p: GuestPtr<StrRet>, item: Item) -> Option<Held> {
    let text = field!(p, StrRet.text);
    match kind {
        STRRET_WSTR => CoTaskBlock::from_ptr(text.swap(GuestPtr::null())).map(Held::Own),
        STRRET_OFFSET if !item.is_null() => Some(Held::Ansi(item.add(text.cast::<u32>().read() as usize))),
        STRRET_CSTR => Some(Held::Ansi(text.cast())),
        _ => None,
    }
}

/// The text at `from` in the program's buffer. Of the buffer's own width it is refused
/// where it does not fit, with an empty text; of the other it is cut, which the last
/// error says, and no room is no failure (run C41).
fn to_buffer<S: Unit, T: Unit>(from: GuestPtr<S>, to: GuestPtr<T>, room: usize) -> u32 {
    if S::WIDE != T::WIDE {
        if to.is_null() || room == 0 {
            return hr::S_OK;
        }
        return match S::copied(S::measure(from)).and_then(|text| put_last(text, to, room)) {
            Ok(put) => {
                if !put.is_whole() {
                    k::SetLastError(Win32::INSUFFICIENT_BUFFER);
                }
                hr::S_OK
            }
            Err(e) => e.into(),
        };
    }
    if room == 0 {
        return hr::E_INVALIDARG;
    }
    let (from, to) = (S::measure(from), to.cast::<S>());
    let put = Put { len: from.len().min(room - 1), all: from.len() };
    ptr::put(to, GuestSlice::new(from.ptr(), put.len));
    to.add(put.len).write(S::NUL);
    if put.is_whole() {
        return hr::S_OK;
    }
    to.write(S::NUL);
    hr::INSUFFICIENT_BUFFER
}

/// The text of a `STRRET` in UTF-16.
fn units_of(held: Held) -> Result<Text, NoMemory> {
    match held {
        Held::Own(own) => keeping(own, |own| u16::copied(wide_str(own.ptr()))).1,
        Held::Ansi(p) => u8::copied(u8::measure(p)),
    }
}

/// `text` as a BSTR: a process-heap block in oleaut32's layout, as combase makes its
/// error objects' strings, so oleaut32 need not load.
fn bstr(text: &[u16]) -> Option<HeapBlock> {
    let bytes = 2 * text.len() as u64;
    let block = HeapBlock::new(block_size(bytes)?)?;
    field!(block.ptr::<Header>(), Header.byte_len).write(bytes as u32);
    let units = in_bstr(&block);
    GuestSlice::new(units, text.len()).copy_from(text);
    units.add(text.len()).write(0);
    Some(block)
}

/// The string of a BSTR's block.
fn in_bstr(block: &HeapBlock) -> GuestPtr<u16> {
    block.ptr::<u8>().add(HEADER as usize).cast()
}

/// `HRESULT StrRetToBSTR(STRRET *pstr, PCUITEMID_CHILD pidl, BSTR *pbstr)`: a text that
/// the structure owns is freed here.
#[unsafe(no_mangle)]
pub extern "system" fn StrRetToBSTR(p: GuestPtr<StrRet>, item: Item, out: GuestPtr<GuestPtr<BStr>>) -> u32 {
    let kind = field!(p, StrRet.kind).read();
    out.write(GuestPtr::null());
    let Some(held) = held(kind, p, item) else { return hr::E_FAIL };
    let block = match units_of(held).and_then(|text| bstr(text.units()).ok_or(NoMemory)) {
        Ok(block) => block,
        Err(e) => return e.into(),
    };
    keeping(block, |block| out.write(in_bstr(block).cast())).0.into_ptr::<u8>();
    hr::S_OK
}

widths! {
    /// `HRESULT StrRetToBuf(STRRET *pstr, PCUITEMID_CHILD pidl, LPTSTR pszBuf, UINT
    /// cchBuf)`: the structure's own text is freed, and it holds an empty one of
    /// characters then.
    fn StrRetToBufA/StrRetToBufW(p: GuestPtr<StrRet>, item: Item, buf: GuestPtr<T>, cch: u32) -> u32 {
        let (kind, room) = (field!(p, StrRet.kind).read(), cch as usize);
        match held(kind, p, item) {
            Some(Held::Own(own)) => keeping(own, |own| {
                field!(p, StrRet.kind).write(STRRET_CSTR);
                to_buffer(own.ptr::<u16>(), buf, room)
            }).1,
            Some(Held::Ansi(text)) => to_buffer(text, buf, room),
            None => {
                if !buf.is_null() && room > 0 {
                    buf.write(T::NUL);
                }
                hr::E_FAIL
            }
        }
    }
    /// `HRESULT StrRetToStr(STRRET *pstr, PCUITEMID_CHILD pidl, LPTSTR *ppsz)`: the
    /// string is the caller's to free with `CoTaskMemFree`; the structure's own text of
    /// the wanted width is handed on. The A form makes an empty text of none (run C41).
    fn StrRetToStrA/StrRetToStrW(p: GuestPtr<StrRet>, item: Item, out: GuestPtr<GuestPtr<T>>) -> u32 {
        let kind = field!(p, StrRet.kind).read();
        if kind == STRRET_OFFSET && item.is_null() {
            return hr::E_INVALIDARG;
        }
        out.write(GuestPtr::null());
        let text = match held(kind, p, item) {
            Some(Held::Own(own)) if T::WIDE => Ok(own),
            Some(held) => units_of(held).and_then(|text| task_text::<T>(text.units())),
            None if !T::WIDE && kind == STRRET_WSTR => task_text::<T>(&[]),
            None => return hr::E_FAIL,
        };
        match text {
            Ok(text) => {
                let p = text.into_ptr();
                give(out, p, || drop(CoTaskBlock::from_ptr(p)));
                hr::S_OK
            }
            Err(e) => e.into(),
        }
    }

    // ---------------------------------------------- copies and comparisons

    /// `PTSTR StrNCat(PTSTR psz1, PCTSTR psz2, int cchMax)`: the terminator
    /// counts in `cchMax` ([`strs::cat_n`]).
    fn StrNCatA/StrNCatW(dst: GuestPtr<T>, src: GuestPtr<T>, n: i32) -> GuestPtr<T> {
        if !dst.is_null() && !src.is_null() && n > 0 {
            strs::cat_n(&mut InPlace(dst), &InPlace(src), n as usize);
        }
        dst
    }
}

/// `src` with its NUL at `dst`.
fn copy_text(dst: GuestPtr<u16>, src: GuestPtr<u16>) {
    let src = wide_str(src);
    ptr::put(dst, src);
    dst.add(src.len()).write(0);
}

/// `PWSTR StrCpyW(PWSTR psz1, PCWSTR psz2)`
#[unsafe(no_mangle)]
pub extern "system" fn StrCpyW(dst: GuestPtr<u16>, src: GuestPtr<u16>) -> GuestPtr<u16> {
    if !dst.is_null() && !src.is_null() {
        copy_text(dst, src);
    }
    dst
}

/// `PWSTR StrCatW(PWSTR psz1, PCWSTR psz2)`
#[unsafe(no_mangle)]
pub extern "system" fn StrCatW(dst: GuestPtr<u16>, src: GuestPtr<u16>) -> GuestPtr<u16> {
    if !dst.is_null() && !src.is_null() {
        copy_text(dst.add(wide_str(dst).len()), src);
    }
    dst
}

/// `CHAR SHStripMneumonicA(LPSTR pszMenu)`: NULL faults (run C41).
#[unsafe(no_mangle)]
pub extern "system" fn SHStripMneumonicA(text: GuestPtr<u8>) -> u8 {
    strs::strip_mnemonic(&mut InPlace(text), false) as u8
}

/// `WCHAR SHStripMneumonicW(LPWSTR pszMenu)`
#[unsafe(no_mangle)]
pub extern "system" fn SHStripMneumonicW(text: GuestPtr<u16>) -> u16 {
    strs::strip_mnemonic(&mut InPlace(text), true)
}

const NORM_IGNORECASE: u32 = 1;
/// `CSTR_EQUAL`, from which a comparison's answer counts.
const EQUAL: i32 = 2;

/// `BOOL ChrCmpIW(WCHAR w1, WCHAR w2)`: `CompareString`'s order without case, 0 for the
/// same (run C44).
#[unsafe(no_mangle)]
pub extern "system" fn ChrCmpIW(a: u16, b: u16) -> i32 {
    let (mut a, mut b) = ([a], [b]);
    k::CompareStringW(LOCALE_USER_DEFAULT, NORM_IGNORECASE, start_of_mut(&mut a), 1, start_of_mut(&mut b), 1) - EQUAL
}

/// `BOOL ChrCmpIA(WORD w1, WORD w2)`: the second byte counts where the first one begins a
/// character.
#[unsafe(no_mangle)]
pub extern "system" fn ChrCmpIA(a: u16, b: u16) -> i32 {
    let len = |c: u16| 1 + i32::from(k::IsDBCSLeadByte(c as u8) != 0);
    let (a_len, b_len) = (len(a), len(b));
    let (mut a, mut b) = (a.to_le_bytes(), b.to_le_bytes());
    let (a, b) = (start_of_mut(&mut a), start_of_mut(&mut b));
    k::CompareStringA(LOCALE_USER_DEFAULT, NORM_IGNORECASE, a, a_len, b, b_len) - EQUAL
}

/// `StrIsIntlEqual`'s answer, which Learn describes with the same words, but that a count
/// below 0 compares the whole texts, and none is not equal to none (run C44).
fn intl_equal<T: Unit>(
    case: u32,
    a: GuestPtr<T>,
    b: GuestPtr<T>,
    n: i32,
    equal: fn(u32, GuestPtr<T>, GuestPtr<T>, i32) -> u32,
) -> u32 {
    if a.is_null() || b.is_null() {
        k::SetLastError(Win32::INVALID_PARAMETER);
        return 0;
    }
    equal(case, a, b, if n < 0 { i32::MAX } else { n })
}

/// `BOOL IntlStrEqWorkerA(BOOL fCaseSens, PCSTR lpString1, PCSTR lpString2, int nChar)`
#[unsafe(no_mangle)]
pub extern "system" fn IntlStrEqWorkerA(case: u32, a: GuestPtr<u8>, b: GuestPtr<u8>, n: i32) -> u32 {
    intl_equal(case, a, b, n, k::StrIsIntlEqualA)
}

/// `BOOL IntlStrEqWorkerW(BOOL fCaseSens, PCWSTR lpString1, PCWSTR lpString2, int nChar)`
#[unsafe(no_mangle)]
pub extern "system" fn IntlStrEqWorkerW(case: u32, a: GuestPtr<u16>, b: GuestPtr<u16>, n: i32) -> u32 {
    intl_equal(case, a, b, n, k::StrIsIntlEqualW)
}
