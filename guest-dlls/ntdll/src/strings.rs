//! `STRING`/`ANSI_STRING`/`UTF8_STRING` and `UNICODE_STRING` helpers.
//!
//! The counted strings share one layout: `{ USHORT Length; USHORT
//! MaximumLength; PVOID Buffer; }`, lengths in bytes. Allocating functions
//! use the process heap, and the matching `RtlFree*String` frees there.

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{AnsiString, BuffPtr, UnicodeString};
use rtl::{case, compare};

use crate::heap::HeapBlock;
use crate::ptr::{self, GuestPtr, GuestSlice, Pod, write_u16};
use nt_types::Ptr;

/// The counted strings: `UNICODE_STRING`, and `ANSI_STRING` (`STRING`,
/// `UTF8_STRING`), one layout over 16-bit or 8-bit units.
pub(crate) trait Counted: Pod {
    /// `(Length, MaximumLength, Buffer)`.
    fn parts(self) -> (u16, u16, u64);
    fn from_parts(length: u16, maximum_length: u16, buffer: u64) -> Self;
    /// Store `s` at `p` as three field stores, in field order: the 4-byte
    /// hole after `MaximumLength` is the caller's, and nothing writes it
    /// (D688 rule 10).
    fn store(p: GuestPtr<Self>, s: Self);
}

macro_rules! counted {
    ($($s:ident),*) => { $(
        impl Counted for $s {
            fn parts(self) -> (u16, u16, u64) {
                (self.length, self.maximum_length, self.buffer.addr())
            }

            fn from_parts(length: u16, maximum_length: u16, buffer: u64) -> $s {
                $s { length, maximum_length, buffer: BuffPtr::new(buffer) }
            }

            fn store(p: GuestPtr<$s>, s: $s) {
                field!(p, $s.length).write(s.length);
                field!(p, $s.maximum_length).write(s.maximum_length);
                field!(p, $s.buffer).write(s.buffer);
            }
        }
    )* };
}

counted!(UnicodeString, AnsiString);

/// Store a counted string's three fields (see [`Counted::store`]).
pub(crate) fn set<S: Counted>(p: GuestPtr<S>, s: S) {
    S::store(p, s)
}

/// The counted string of the NUL-terminated text at `at`; empty for null.
pub(crate) fn counted(at: u64) -> UnicodeString {
    let n = if at == 0 { 0 } else { ptr::wcslen(at) };
    UnicodeString::counted(BuffPtr::new(at), n)
}

/// `n` UTF-16 units at `addr`, read one at a time (the buffer may be
/// unaligned).
pub(crate) fn units(addr: u64, n: usize) -> impl Iterator<Item = u16> + Clone {
    GuestSlice::new(GuestPtr::new(addr), n).iter()
}

/// The units of a `UNICODE_STRING`.
pub(crate) fn us_units(s: UnicodeString) -> impl Iterator<Item = u16> + Clone {
    units(s.buffer.addr(), s.length as usize / 2)
}

fn boolean(b: bool) -> u8 {
    b as u8
}

/// A new buffer of `size` bytes for a string the caller owns and frees
/// with `RtlFreeUnicodeString` or `RtlFreeAnsiString` ([`free_string`]
/// takes it back); `None` without memory.
pub(crate) fn caller_buffer(size: u64) -> Option<u64> {
    HeapBlock::new(size).map(HeapBlock::into_raw)
}

/// Largest `Length` of an initialized `UNICODE_STRING` (`MAXUSHORT & ~1`
/// minus the terminator).
const MAX_UNICODE: usize = 0xFFFC;
/// Largest `Length` of an initialized `STRING`.
const MAX_ANSI: usize = 0xFFFE;

fn init_ansi(dst: GuestPtr<AnsiString>, src: u64) -> NtStatus {
    if src == 0 {
        set(dst, AnsiString::default());
        return NtStatus::SUCCESS;
    }
    let n = ptr::strlen(src);
    let len = n.min(MAX_ANSI);
    set(dst, AnsiString { length: len as u16, maximum_length: len as u16 + 1, buffer: BuffPtr::new(src) });
    if n > MAX_ANSI { NtStatus::NAME_TOO_LONG } else { NtStatus::SUCCESS }
}

fn init_unicode(dst: GuestPtr<UnicodeString>, src: u64) -> NtStatus {
    if src == 0 {
        set(dst, UnicodeString::default());
        return NtStatus::SUCCESS;
    }
    let bytes = 2 * ptr::wcslen(src);
    let len = bytes.min(MAX_UNICODE);
    set(dst, UnicodeString { length: len as u16, maximum_length: len as u16 + 2, buffer: BuffPtr::new(src) });
    if bytes > MAX_UNICODE { NtStatus::NAME_TOO_LONG } else { NtStatus::SUCCESS }
}

/// `VOID RtlInitString(PSTRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitString(dst: Ptr, src: Ptr) {
    let dst = GuestPtr::<AnsiString>::new(nt_types::wide(dst));
    let src = nt_types::wide(src);
    init_ansi(dst, src);
}

/// `VOID RtlInitAnsiString(PANSI_STRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitAnsiString(dst: Ptr, src: Ptr) {
    let dst = GuestPtr::<AnsiString>::new(nt_types::wide(dst));
    let src = nt_types::wide(src);
    init_ansi(dst, src);
}

/// `VOID RtlInitUTF8String(PUTF8_STRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitUTF8String(dst: Ptr, src: Ptr) {
    let dst = GuestPtr::<AnsiString>::new(nt_types::wide(dst));
    let src = nt_types::wide(src);
    init_ansi(dst, src);
}

/// `NTSTATUS RtlInitStringEx(PSTRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitStringEx(dst: Ptr, src: Ptr) -> u32 {
    let dst = GuestPtr::<AnsiString>::new(nt_types::wide(dst));
    let src = nt_types::wide(src);
    init_ansi(dst, src).to_raw()
}

/// `NTSTATUS RtlInitAnsiStringEx(PANSI_STRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitAnsiStringEx(dst: Ptr, src: Ptr) -> u32 {
    let dst = GuestPtr::<AnsiString>::new(nt_types::wide(dst));
    let src = nt_types::wide(src);
    init_ansi(dst, src).to_raw()
}

/// `NTSTATUS RtlInitUTF8StringEx(PUTF8_STRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitUTF8StringEx(dst: Ptr, src: Ptr) -> u32 {
    let dst = GuestPtr::<AnsiString>::new(nt_types::wide(dst));
    let src = nt_types::wide(src);
    init_ansi(dst, src).to_raw()
}

/// `VOID RtlInitUnicodeString(PUNICODE_STRING DestinationString, PCWSTR SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitUnicodeString(dst: Ptr, src: Ptr) {
    let dst = GuestPtr::<UnicodeString>::new(nt_types::wide(dst));
    let src = nt_types::wide(src);
    init_unicode(dst, src);
}

/// `NTSTATUS RtlInitUnicodeStringEx(PUNICODE_STRING DestinationString, PCWSTR SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitUnicodeStringEx(dst: Ptr, src: Ptr) -> u32 {
    let dst = GuestPtr::<UnicodeString>::new(nt_types::wide(dst));
    let src = nt_types::wide(src);
    init_unicode(dst, src).to_raw()
}

/// `VOID RtlCopyString(PSTRING DestinationString, const STRING *SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyString(dst: Ptr, src: Ptr) {
    let dst = GuestPtr::<AnsiString>::new(nt_types::wide(dst));
    let src = GuestPtr::<AnsiString>::new(nt_types::wide(src));
    let mut d = dst.read();
    if src.is_null() {
        d.length = 0;
    } else {
        let s = src.read();
        let n = s.length.min(d.maximum_length);
        ptr::copy(d.buffer.addr(), s.buffer.addr(), n as u64);
        d.length = n;
    }
    set(dst, d);
}

/// `VOID RtlCopyUnicodeString(PUNICODE_STRING DestinationString, PCUNICODE_STRING SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyUnicodeString(dst: Ptr, src: Ptr) {
    let dst = GuestPtr::<UnicodeString>::new(nt_types::wide(dst));
    let src = GuestPtr::<UnicodeString>::new(nt_types::wide(src));
    let mut d = dst.read();
    if src.is_null() {
        d.length = 0;
    } else {
        let s = src.read();
        let n = s.length.min(d.maximum_length) & !1;
        ptr::copy(d.buffer.addr(), s.buffer.addr(), n as u64);
        d.length = n;
        if d.length + 2 <= d.maximum_length {
            GuestPtr::from(d.buffer.add(d.length as usize / 2)).write(0);
        }
    }
    set(dst, d);
}

fn ansi_bytes<'a>(s: AnsiString) -> &'a [u8] {
    ptr::bytes(s.buffer.addr(), s.length as usize)
}

fn compare_ansi(a: GuestPtr<AnsiString>, b: GuestPtr<AnsiString>, ci: u8) -> i32 {
    let (a, b) = (ansi_bytes(a.read()), ansi_bytes(b.read()));
    let fold = |c: u8| if ci != 0 { case::upper_char(c) } else { c };
    compare(a.iter().copied(), b.iter().copied(), fold)
}

pub(crate) fn compare_unicode(a: impl Iterator<Item = u16>, b: impl Iterator<Item = u16>, ci: u8) -> i32 {
    let fold = |c: u16| if ci != 0 { case::upcase(c) } else { c };
    compare(a, b, fold)
}

/// `LONG RtlCompareString(const STRING *String1, const STRING *String2, BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareString(a: Ptr, b: Ptr, ci: u8) -> i32 {
    let a = GuestPtr::<AnsiString>::new(nt_types::wide(a));
    let b = GuestPtr::<AnsiString>::new(nt_types::wide(b));
    compare_ansi(a, b, ci)
}

/// `BOOLEAN RtlEqualString(const STRING *String1, const STRING *String2, BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEqualString(a: Ptr, b: Ptr, ci: u8) -> u8 {
    let a = GuestPtr::<AnsiString>::new(nt_types::wide(a));
    let b = GuestPtr::<AnsiString>::new(nt_types::wide(b));
    boolean(a.read().length == b.read().length && compare_ansi(a, b, ci) == 0)
}

/// `LONG RtlCompareUnicodeString(PCUNICODE_STRING String1, PCUNICODE_STRING String2,
/// BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareUnicodeString(a: Ptr, b: Ptr, ci: u8) -> i32 {
    let a = GuestPtr::<UnicodeString>::new(nt_types::wide(a));
    let b = GuestPtr::<UnicodeString>::new(nt_types::wide(b));
    compare_unicode(us_units(a.read()), us_units(b.read()), ci)
}

/// `LONG RtlCompareUnicodeStrings(PCWCH String1, SIZE_T String1Length, PCWCH String2,
/// SIZE_T String2Length, BOOLEAN CaseInSensitive)` (lengths in characters)
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareUnicodeStrings(a: Ptr, la: Ptr, b: Ptr, lb: Ptr, ci: u8) -> i32 {
    let a = nt_types::wide(a);
    let la = nt_types::wide(la);
    let b = nt_types::wide(b);
    let lb = nt_types::wide(lb);
    compare_unicode(units(a, la as usize), units(b, lb as usize), ci)
}

/// `BOOLEAN RtlEqualUnicodeString(PCUNICODE_STRING String1, PCUNICODE_STRING String2,
/// BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEqualUnicodeString(a: Ptr, b: Ptr, ci: u8) -> u8 {
    let a = GuestPtr::<UnicodeString>::new(nt_types::wide(a));
    let b = GuestPtr::<UnicodeString>::new(nt_types::wide(b));
    let (x, y) = (a.read(), b.read());
    boolean(x.length == y.length && compare_unicode(us_units(x), us_units(y), ci) == 0)
}

/// `BOOLEAN RtlPrefixString(const STRING *String1, const STRING *String2, BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlPrefixString(prefix: Ptr, s: Ptr, ci: u8) -> u8 {
    let prefix = GuestPtr::<AnsiString>::new(nt_types::wide(prefix));
    let s = GuestPtr::<AnsiString>::new(nt_types::wide(s));
    let (p, s) = (prefix.read(), s.read());
    if p.length > s.length {
        return 0;
    }
    let fold = |c: u8| if ci != 0 { case::upper_char(c) } else { c };
    let (a, b) = (ansi_bytes(p), &ansi_bytes(s)[..p.length as usize]);
    boolean(compare(a.iter().copied(), b.iter().copied(), fold) == 0)
}

/// `BOOLEAN RtlPrefixUnicodeString(PCUNICODE_STRING String1, PCUNICODE_STRING String2,
/// BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlPrefixUnicodeString(prefix: Ptr, s: Ptr, ci: u8) -> u8 {
    let prefix = GuestPtr::<UnicodeString>::new(nt_types::wide(prefix));
    let s = GuestPtr::<UnicodeString>::new(nt_types::wide(s));
    let (p, s) = (prefix.read(), s.read());
    if p.length / 2 > s.length / 2 {
        return 0;
    }
    boolean(compare_unicode(us_units(p), units(s.buffer.addr(), p.length as usize / 2), ci) == 0)
}

/// `CHAR RtlUpperChar(CHAR Character)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpperChar(c: u8) -> u8 {
    case::upper_char(c)
}

/// `VOID RtlUpperString(PSTRING DestinationString, const STRING *SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpperString(dst: Ptr, src: Ptr) {
    let dst = GuestPtr::<AnsiString>::new(nt_types::wide(dst));
    let src = GuestPtr::<AnsiString>::new(nt_types::wide(src));
    let (mut d, s) = (dst.read(), src.read());
    let n = s.length.min(d.maximum_length);
    // Each byte read just before its own is written, as the buffers may be
    // one.
    let (from, to) = (GuestPtr::from(s.buffer), GuestPtr::from(d.buffer));
    for i in 0..n as usize {
        to.add(i).write(case::upper_char(from.add(i).read()));
    }
    d.length = n;
    set(dst, d);
}

/// `WCHAR RtlUpcaseUnicodeChar(WCHAR SourceCharacter)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpcaseUnicodeChar(c: u16) -> u16 {
    case::upcase(c)
}

/// `WCHAR RtlDowncaseUnicodeChar(WCHAR SourceCharacter)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDowncaseUnicodeChar(c: u16) -> u16 {
    case::downcase(c)
}

/// The destination of a conversion that may allocate: with `alloc`, a new
/// buffer of `max` bytes from the process heap; otherwise the existing
/// buffer, which must hold `need` bytes.
fn destination(dst: GuestPtr<UnicodeString>, alloc: u8, need: u16, max: u16) -> Result<UnicodeString, NtStatus> {
    let mut d = dst.read();
    if alloc != 0 {
        let b = caller_buffer(max as u64).ok_or(NtStatus::NO_MEMORY)?;
        d = UnicodeString { length: 0, maximum_length: max, buffer: BuffPtr::new(b) };
    } else if d.maximum_length < need {
        return Err(NtStatus::BUFFER_OVERFLOW);
    }
    Ok(d)
}

fn map_unicode(dst: GuestPtr<UnicodeString>, src: GuestPtr<UnicodeString>, alloc: u8, f: fn(u16) -> u16) -> NtStatus {
    let s = src.read();
    let mut d = match destination(dst, alloc, s.length, s.length) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let out = GuestPtr::from(d.buffer);
    for (i, c) in us_units(s).enumerate() {
        out.add(i).write(f(c));
    }
    d.length = s.length & !1;
    set(dst, d);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlUpcaseUnicodeString(PUNICODE_STRING DestinationString,
/// PCUNICODE_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpcaseUnicodeString(dst: Ptr, src: Ptr, alloc: u8) -> u32 {
    let dst = GuestPtr::<UnicodeString>::new(nt_types::wide(dst));
    let src = GuestPtr::<UnicodeString>::new(nt_types::wide(src));
    map_unicode(dst, src, alloc, case::upcase).to_raw()
}

/// `NTSTATUS RtlDowncaseUnicodeString(PUNICODE_STRING DestinationString,
/// PCUNICODE_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDowncaseUnicodeString(dst: Ptr, src: Ptr, alloc: u8) -> u32 {
    let dst = GuestPtr::<UnicodeString>::new(nt_types::wide(dst));
    let src = GuestPtr::<UnicodeString>::new(nt_types::wide(src));
    map_unicode(dst, src, alloc, case::downcase).to_raw()
}

/// Append `n` bytes at `from` to the counted string at `dst`, then a
/// UTF-16 terminator if `terminate` and there is room.
fn append<S: Counted>(dst: GuestPtr<S>, from: u64, n: usize, terminate: bool) -> NtStatus {
    let (len, max, buf) = dst.read().parts();
    let total = len as usize + n;
    if total > max as usize {
        return NtStatus::BUFFER_TOO_SMALL;
    }
    // Byte offsets: a malformed `UNICODE_STRING` may count an odd length.
    let bytes = GuestPtr::<u8>::new(buf);
    ptr::copy(bytes.add(len as usize).addr(), from, n as u64);
    if terminate && total + 2 <= max as usize {
        bytes.add(total).cast::<u16>().write(0);
    }
    set(dst, S::from_parts(total as u16, max, buf));
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlAppendStringToString(PSTRING Destination, const STRING *Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAppendStringToString(dst: Ptr, src: Ptr) -> u32 {
    let dst = GuestPtr::<AnsiString>::new(nt_types::wide(dst));
    let src = GuestPtr::<AnsiString>::new(nt_types::wide(src));
    let s = src.read();
    if s.length == 0 {
        return NtStatus::SUCCESS.to_raw();
    }
    append(dst, s.buffer.addr(), s.length as usize, false).to_raw()
}

/// `NTSTATUS RtlAppendAsciizToString(PSTRING Destination, PCSZ Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAppendAsciizToString(dst: Ptr, src: Ptr) -> u32 {
    let dst = GuestPtr::<AnsiString>::new(nt_types::wide(dst));
    let src = nt_types::wide(src);
    if src == 0 {
        return NtStatus::SUCCESS.to_raw();
    }
    append(dst, src, ptr::strlen(src), false).to_raw()
}

/// `NTSTATUS RtlAppendUnicodeStringToString(PUNICODE_STRING Destination, PCUNICODE_STRING Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAppendUnicodeStringToString(dst: Ptr, src: Ptr) -> u32 {
    let dst = GuestPtr::<UnicodeString>::new(nt_types::wide(dst));
    let src = GuestPtr::<UnicodeString>::new(nt_types::wide(src));
    let s = src.read();
    if s.length == 0 {
        return NtStatus::SUCCESS.to_raw();
    }
    append(dst, s.buffer.addr(), s.length as usize, true).to_raw()
}

/// `NTSTATUS RtlAppendUnicodeToString(PUNICODE_STRING Destination, PCWSTR Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAppendUnicodeToString(dst: Ptr, src: Ptr) -> u32 {
    let dst = GuestPtr::<UnicodeString>::new(nt_types::wide(dst));
    let src = nt_types::wide(src);
    if src == 0 {
        return NtStatus::SUCCESS.to_raw();
    }
    append(dst, src, 2 * ptr::wcslen(src), true).to_raw()
}

/// `BOOLEAN RtlCreateUnicodeString(PUNICODE_STRING DestinationString, PCWSTR SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateUnicodeString(dst: Ptr, src: Ptr) -> u8 {
    let dst = GuestPtr::<UnicodeString>::new(nt_types::wide(dst));
    let src = nt_types::wide(src);
    let bytes = 2 * ptr::wcslen(src);
    if bytes > MAX_UNICODE {
        return 0;
    }
    let Some(b) = caller_buffer(bytes as u64 + 2) else { return 0 };
    ptr::copy(b, src, bytes as u64 + 2);
    set(dst, UnicodeString { length: bytes as u16, maximum_length: bytes as u16 + 2, buffer: BuffPtr::new(b) });
    1
}

/// `BOOLEAN RtlCreateUnicodeStringFromAsciiz(PUNICODE_STRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateUnicodeStringFromAsciiz(dst: Ptr, src: Ptr) -> u8 {
    let dst = GuestPtr::<UnicodeString>::new(nt_types::wide(dst));
    let src = nt_types::wide(src);
    let mut ansi = AnsiString::default();
    let a = GuestPtr::of(&mut ansi);
    init_ansi(a, src);
    boolean(crate::convert::RtlAnsiStringToUnicodeString(dst.arg(), a.arg(), 1) == NtStatus::SUCCESS.to_raw())
}

/// `RTL_DUPLICATE_UNICODE_STRING_NULL_TERMINATE` and
/// `RTL_DUPLICATE_UNICODE_STRING_ALLOCATE_NULL_STRING`.
const DUP_NULL_TERMINATE: u32 = 1;
const DUP_ALLOCATE_NULL_STRING: u32 = 2;

/// `NTSTATUS RtlDuplicateUnicodeString(ULONG Flags, PCUNICODE_STRING StringIn,
/// PUNICODE_STRING StringOut)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDuplicateUnicodeString(flags: u32, src: Ptr, dst: Ptr) -> u32 {
    let src = GuestPtr::<UnicodeString>::new(nt_types::wide(src));
    let dst = GuestPtr::<UnicodeString>::new(nt_types::wide(dst));
    if src.is_null() || dst.is_null() || flags > (DUP_NULL_TERMINATE | DUP_ALLOCATE_NULL_STRING) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let s = src.read();
    if !s.length.is_multiple_of(2) || s.length > s.maximum_length {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    if s.length == 0 && flags & DUP_ALLOCATE_NULL_STRING == 0 {
        set(dst, UnicodeString::default());
        return NtStatus::SUCCESS.to_raw();
    }
    let terminator = if flags & DUP_NULL_TERMINATE != 0 { 2 } else { 0 };
    let max = s.length as u32 + terminator;
    if max > 0xFFFF {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let Some(b) = caller_buffer(max.max(2) as u64) else { return NtStatus::NO_MEMORY.to_raw() };
    ptr::copy(b, s.buffer.addr(), s.length as u64);
    let buffer = BuffPtr::<u16>::new(b);
    if terminator != 0 {
        GuestPtr::from(buffer.add(s.length as usize / 2)).write(0);
    }
    set(dst, UnicodeString { length: s.length, maximum_length: max as u16, buffer });
    NtStatus::SUCCESS.to_raw()
}

pub(crate) fn free_string<S: Counted>(s: GuestPtr<S>) {
    // A `caller_buffer`, or a buffer the program allocated on the process
    // heap as the API contract asks.
    drop(HeapBlock::from_raw(s.read().parts().2));
    set(s, S::from_parts(0, 0, 0));
}

/// `VOID RtlFreeUnicodeString(PUNICODE_STRING UnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeUnicodeString(s: Ptr) {
    let s = GuestPtr::<UnicodeString>::new(nt_types::wide(s));
    free_string(s)
}

/// `VOID RtlFreeAnsiString(PANSI_STRING AnsiString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeAnsiString(s: Ptr) {
    let s = GuestPtr::<AnsiString>::new(nt_types::wide(s));
    free_string(s)
}

/// `VOID RtlFreeUTF8String(PUTF8_STRING Utf8String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeUTF8String(s: Ptr) {
    let s = GuestPtr::<AnsiString>::new(nt_types::wide(s));
    free_string(s)
}

/// `VOID RtlEraseUnicodeString(PUNICODE_STRING String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEraseUnicodeString(s: Ptr) {
    let s = GuestPtr::<UnicodeString>::new(nt_types::wide(s));
    let mut st = s.read();
    if !st.buffer.is_null() {
        ptr::fill(st.buffer.addr(), st.maximum_length as u64, 0);
    }
    st.length = 0;
    set(s, st);
}

const FIND_FROM_END: u32 = 1;
const FIND_COMPLEMENT: u32 = 2;
const FIND_CASE_INSENSITIVE: u32 = 4;

/// `NTSTATUS RtlFindCharInUnicodeString(ULONG Flags, PCUNICODE_STRING StringToSearch,
/// PCUNICODE_STRING CharSet, PUSHORT NonInclusivePrefixLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindCharInUnicodeString(flags: u32, search: Ptr, set_: Ptr, position: Ptr) -> u32 {
    let search = GuestPtr::<UnicodeString>::new(nt_types::wide(search));
    let set_ = GuestPtr::<UnicodeString>::new(nt_types::wide(set_));
    let position = nt_types::wide(position);
    if flags > (FIND_FROM_END | FIND_COMPLEMENT | FIND_CASE_INSENSITIVE) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let (s, cs) = (search.read(), set_.read());
    let fold = |c: u16| if flags & FIND_CASE_INSENSITIVE != 0 { case::upcase(c) } else { c };
    let in_set = |c: u16| {
        let f = fold(c);
        let found = us_units(cs).any(|m| fold(m) == f);
        found != (flags & FIND_COMPLEMENT != 0)
    };
    let n = s.length as usize / 2;
    let chars = GuestSlice::new(GuestPtr::from(s.buffer), n);
    let hit = if flags & FIND_FROM_END != 0 {
        (0..n).rev().find(|&i| in_set(chars.get(i))).map(|i| i * 2)
    } else {
        (0..n).find(|&i| in_set(chars.get(i))).map(|i| (i + 1) * 2)
    };
    match hit {
        Some(p) => {
            write_u16(position, p as u16);
            NtStatus::SUCCESS.to_raw()
        }
        None => {
            write_u16(position, 0);
            STATUS_NOT_FOUND
        }
    }
}

/// `STATUS_NOT_FOUND`.
const STATUS_NOT_FOUND: u32 = 0xC000_0225;

/// `NTSTATUS RtlHashUnicodeString(PCUNICODE_STRING String, BOOLEAN CaseInSensitive,
/// ULONG HashAlgorithm, PULONG HashValue)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlHashUnicodeString(s: Ptr, ci: u8, algorithm: u32, out: Ptr) -> u32 {
    let s = GuestPtr::<UnicodeString>::new(nt_types::wide(s));
    let out = nt_types::wide(out);
    if s.is_null() || out == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    match rtl::hash::hash(us_units(s.read()), ci != 0, algorithm) {
        Ok(h) => {
            ptr::write_u32(out, h);
            NtStatus::SUCCESS.to_raw()
        }
        Err(e) => e.to_raw(),
    }
}

/// `NTSTATUS RtlValidateUnicodeString(ULONG Flags, PCUNICODE_STRING String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlValidateUnicodeString(flags: u32, s: Ptr) -> u32 {
    let s = GuestPtr::<UnicodeString>::new(nt_types::wide(s));
    if flags != 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    if s.is_null() {
        return NtStatus::SUCCESS.to_raw();
    }
    let st = s.read();
    let bad = !st.length.is_multiple_of(2)
        || !st.maximum_length.is_multiple_of(2)
        || st.length > st.maximum_length
        || (st.buffer.is_null() && (st.length != 0 || st.maximum_length != 0));
    if bad { NtStatus::INVALID_PARAMETER.to_raw() } else { NtStatus::SUCCESS.to_raw() }
}

/// `PPEB RtlGetCurrentPeb(void)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetCurrentPeb() -> u64 {
    crate::ptr::peb().addr()
}
