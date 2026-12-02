//! `STRING`/`ANSI_STRING`/`UTF8_STRING` and `UNICODE_STRING` helpers.
//!
//! The counted strings share one layout: `{ USHORT Length; USHORT
//! MaximumLength; PVOID Buffer; }`, lengths in bytes. Allocating functions
//! use the process heap, and the matching `RtlFree*String` frees there.

use nt_types::NtStatus;
use rtl::{case, compare};

use crate::heap::HeapBlock;
use crate::ptr::{self, read_u16, read_u64, write_u16, write_u64};

/// A counted string's header.
#[derive(Clone, Copy)]
pub(crate) struct Str {
    pub len: u16,
    pub max: u16,
    pub buf: u64,
}

pub(crate) fn get(p: u64) -> Str {
    Str { len: read_u16(p), max: read_u16(p + 2), buf: read_u64(p + 8) }
}

pub(crate) fn set(p: u64, s: Str) {
    write_u16(p, s.len);
    write_u16(p + 2, s.max);
    write_u64(p + 8, s.buf);
}

/// `n` UTF-16 units at `addr`, read one at a time (the buffer may be
/// unaligned).
pub(crate) fn units(addr: u64, n: usize) -> impl Iterator<Item = u16> + Clone {
    (0..n as u64).map(move |i| read_u16(addr + 2 * i))
}

/// The units of a `UNICODE_STRING`.
pub(crate) fn us_units(s: Str) -> impl Iterator<Item = u16> + Clone {
    units(s.buf, s.len as usize / 2)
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

fn init_ansi(dst: u64, src: u64) -> NtStatus {
    if src == 0 {
        set(dst, Str { len: 0, max: 0, buf: 0 });
        return NtStatus::SUCCESS;
    }
    let n = ptr::strlen(src);
    let len = n.min(MAX_ANSI);
    set(dst, Str { len: len as u16, max: len as u16 + 1, buf: src });
    if n > MAX_ANSI { NtStatus::NAME_TOO_LONG } else { NtStatus::SUCCESS }
}

fn init_unicode(dst: u64, src: u64) -> NtStatus {
    if src == 0 {
        set(dst, Str { len: 0, max: 0, buf: 0 });
        return NtStatus::SUCCESS;
    }
    let bytes = 2 * ptr::wcslen(src);
    let len = bytes.min(MAX_UNICODE);
    set(dst, Str { len: len as u16, max: len as u16 + 2, buf: src });
    if bytes > MAX_UNICODE { NtStatus::NAME_TOO_LONG } else { NtStatus::SUCCESS }
}

/// `VOID RtlInitString(PSTRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitString(dst: u64, src: u64) {
    init_ansi(dst, src);
}

/// `VOID RtlInitAnsiString(PANSI_STRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitAnsiString(dst: u64, src: u64) {
    init_ansi(dst, src);
}

/// `VOID RtlInitUTF8String(PUTF8_STRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitUTF8String(dst: u64, src: u64) {
    init_ansi(dst, src);
}

/// `NTSTATUS RtlInitStringEx(PSTRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitStringEx(dst: u64, src: u64) -> u32 {
    init_ansi(dst, src).to_raw()
}

/// `NTSTATUS RtlInitAnsiStringEx(PANSI_STRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitAnsiStringEx(dst: u64, src: u64) -> u32 {
    init_ansi(dst, src).to_raw()
}

/// `NTSTATUS RtlInitUTF8StringEx(PUTF8_STRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitUTF8StringEx(dst: u64, src: u64) -> u32 {
    init_ansi(dst, src).to_raw()
}

/// `VOID RtlInitUnicodeString(PUNICODE_STRING DestinationString, PCWSTR SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitUnicodeString(dst: u64, src: u64) {
    init_unicode(dst, src);
}

/// `NTSTATUS RtlInitUnicodeStringEx(PUNICODE_STRING DestinationString, PCWSTR SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitUnicodeStringEx(dst: u64, src: u64) -> u32 {
    init_unicode(dst, src).to_raw()
}

/// `VOID RtlCopyString(PSTRING DestinationString, const STRING *SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyString(dst: u64, src: u64) {
    let mut d = get(dst);
    if src == 0 {
        d.len = 0;
    } else {
        let s = get(src);
        let n = s.len.min(d.max);
        ptr::copy(d.buf, s.buf, n as u64);
        d.len = n;
    }
    set(dst, d);
}

/// `VOID RtlCopyUnicodeString(PUNICODE_STRING DestinationString, PCUNICODE_STRING SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyUnicodeString(dst: u64, src: u64) {
    let mut d = get(dst);
    if src == 0 {
        d.len = 0;
    } else {
        let s = get(src);
        let n = s.len.min(d.max) & !1;
        ptr::copy(d.buf, s.buf, n as u64);
        d.len = n;
        if d.len + 2 <= d.max {
            write_u16(d.buf + d.len as u64, 0);
        }
    }
    set(dst, d);
}

fn ansi_bytes<'a>(s: Str) -> &'a [u8] {
    ptr::bytes(s.buf, s.len as usize)
}

fn compare_ansi(a: u64, b: u64, ci: u8) -> i32 {
    let (a, b) = (ansi_bytes(get(a)), ansi_bytes(get(b)));
    let fold = |c: u8| if ci != 0 { case::upper_char(c) } else { c };
    compare(a.iter().copied(), b.iter().copied(), fold)
}

fn compare_unicode(a: impl Iterator<Item = u16>, b: impl Iterator<Item = u16>, ci: u8) -> i32 {
    let fold = |c: u16| if ci != 0 { case::upcase(c) } else { c };
    compare(a, b, fold)
}

/// `LONG RtlCompareString(const STRING *String1, const STRING *String2, BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareString(a: u64, b: u64, ci: u8) -> i32 {
    compare_ansi(a, b, ci)
}

/// `BOOLEAN RtlEqualString(const STRING *String1, const STRING *String2, BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEqualString(a: u64, b: u64, ci: u8) -> u8 {
    boolean(get(a).len == get(b).len && compare_ansi(a, b, ci) == 0)
}

/// `LONG RtlCompareUnicodeString(PCUNICODE_STRING String1, PCUNICODE_STRING String2,
/// BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareUnicodeString(a: u64, b: u64, ci: u8) -> i32 {
    compare_unicode(us_units(get(a)), us_units(get(b)), ci)
}

/// `LONG RtlCompareUnicodeStrings(PCWCH String1, SIZE_T String1Length, PCWCH String2,
/// SIZE_T String2Length, BOOLEAN CaseInSensitive)` (lengths in characters)
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareUnicodeStrings(a: u64, la: u64, b: u64, lb: u64, ci: u8) -> i32 {
    compare_unicode(units(a, la as usize), units(b, lb as usize), ci)
}

/// `BOOLEAN RtlEqualUnicodeString(PCUNICODE_STRING String1, PCUNICODE_STRING String2,
/// BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEqualUnicodeString(a: u64, b: u64, ci: u8) -> u8 {
    let (x, y) = (get(a), get(b));
    boolean(x.len == y.len && compare_unicode(us_units(x), us_units(y), ci) == 0)
}

/// `BOOLEAN RtlPrefixString(const STRING *String1, const STRING *String2, BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlPrefixString(prefix: u64, s: u64, ci: u8) -> u8 {
    let (p, s) = (get(prefix), get(s));
    if p.len > s.len {
        return 0;
    }
    let fold = |c: u8| if ci != 0 { case::upper_char(c) } else { c };
    let (a, b) = (ansi_bytes(p), &ansi_bytes(s)[..p.len as usize]);
    boolean(compare(a.iter().copied(), b.iter().copied(), fold) == 0)
}

/// `BOOLEAN RtlPrefixUnicodeString(PCUNICODE_STRING String1, PCUNICODE_STRING String2,
/// BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlPrefixUnicodeString(prefix: u64, s: u64, ci: u8) -> u8 {
    let (p, s) = (get(prefix), get(s));
    if p.len / 2 > s.len / 2 {
        return 0;
    }
    boolean(compare_unicode(us_units(p), units(s.buf, p.len as usize / 2), ci) == 0)
}

/// `CHAR RtlUpperChar(CHAR Character)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpperChar(c: u8) -> u8 {
    case::upper_char(c)
}

/// `VOID RtlUpperString(PSTRING DestinationString, const STRING *SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpperString(dst: u64, src: u64) {
    let (mut d, s) = (get(dst), get(src));
    let n = s.len.min(d.max);
    for i in 0..n as u64 {
        ptr::write_u8(d.buf + i, case::upper_char(ptr::read_u8(s.buf + i)));
    }
    d.len = n;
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
fn destination(dst: u64, alloc: u8, need: u16, max: u16) -> Result<Str, NtStatus> {
    let mut d = get(dst);
    if alloc != 0 {
        let b = caller_buffer(max as u64).ok_or(NtStatus::NO_MEMORY)?;
        d = Str { len: 0, max, buf: b };
    } else if d.max < need {
        return Err(NtStatus::BUFFER_OVERFLOW);
    }
    Ok(d)
}

fn map_unicode(dst: u64, src: u64, alloc: u8, f: fn(u16) -> u16) -> NtStatus {
    let s = get(src);
    let mut d = match destination(dst, alloc, s.len, s.len) {
        Ok(d) => d,
        Err(e) => return e,
    };
    for (i, c) in us_units(s).enumerate() {
        write_u16(d.buf + 2 * i as u64, f(c));
    }
    d.len = s.len & !1;
    set(dst, d);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlUpcaseUnicodeString(PUNICODE_STRING DestinationString,
/// PCUNICODE_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpcaseUnicodeString(dst: u64, src: u64, alloc: u8) -> u32 {
    map_unicode(dst, src, alloc, case::upcase).to_raw()
}

/// `NTSTATUS RtlDowncaseUnicodeString(PUNICODE_STRING DestinationString,
/// PCUNICODE_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDowncaseUnicodeString(dst: u64, src: u64, alloc: u8) -> u32 {
    map_unicode(dst, src, alloc, case::downcase).to_raw()
}

/// Append `n` bytes at `from` to the counted string at `dst`, then a
/// UTF-16 terminator if `terminate` and there is room.
fn append(dst: u64, from: u64, n: usize, terminate: bool) -> NtStatus {
    let mut d = get(dst);
    let total = d.len as usize + n;
    if total > d.max as usize {
        return NtStatus::BUFFER_TOO_SMALL;
    }
    ptr::copy(d.buf + d.len as u64, from, n as u64);
    d.len = total as u16;
    if terminate && total + 2 <= d.max as usize {
        write_u16(d.buf + total as u64, 0);
    }
    set(dst, d);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlAppendStringToString(PSTRING Destination, const STRING *Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAppendStringToString(dst: u64, src: u64) -> u32 {
    let s = get(src);
    if s.len == 0 {
        return NtStatus::SUCCESS.to_raw();
    }
    append(dst, s.buf, s.len as usize, false).to_raw()
}

/// `NTSTATUS RtlAppendAsciizToString(PSTRING Destination, PCSZ Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAppendAsciizToString(dst: u64, src: u64) -> u32 {
    if src == 0 {
        return NtStatus::SUCCESS.to_raw();
    }
    append(dst, src, ptr::strlen(src), false).to_raw()
}

/// `NTSTATUS RtlAppendUnicodeStringToString(PUNICODE_STRING Destination, PCUNICODE_STRING Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAppendUnicodeStringToString(dst: u64, src: u64) -> u32 {
    let s = get(src);
    if s.len == 0 {
        return NtStatus::SUCCESS.to_raw();
    }
    append(dst, s.buf, s.len as usize, true).to_raw()
}

/// `NTSTATUS RtlAppendUnicodeToString(PUNICODE_STRING Destination, PCWSTR Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAppendUnicodeToString(dst: u64, src: u64) -> u32 {
    if src == 0 {
        return NtStatus::SUCCESS.to_raw();
    }
    append(dst, src, 2 * ptr::wcslen(src), true).to_raw()
}

/// `BOOLEAN RtlCreateUnicodeString(PUNICODE_STRING DestinationString, PCWSTR SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateUnicodeString(dst: u64, src: u64) -> u8 {
    let bytes = 2 * ptr::wcslen(src);
    if bytes > MAX_UNICODE {
        return 0;
    }
    let Some(b) = caller_buffer(bytes as u64 + 2) else { return 0 };
    ptr::copy(b, src, bytes as u64 + 2);
    set(dst, Str { len: bytes as u16, max: bytes as u16 + 2, buf: b });
    1
}

/// `BOOLEAN RtlCreateUnicodeStringFromAsciiz(PUNICODE_STRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateUnicodeStringFromAsciiz(dst: u64, src: u64) -> u8 {
    let mut ansi = [0u8; 16];
    let a = ptr::addr_of(&mut ansi);
    init_ansi(a, src);
    boolean(crate::convert::RtlAnsiStringToUnicodeString(dst, a, 1) == NtStatus::SUCCESS.to_raw())
}

/// `RTL_DUPLICATE_UNICODE_STRING_NULL_TERMINATE` and
/// `RTL_DUPLICATE_UNICODE_STRING_ALLOCATE_NULL_STRING`.
const DUP_NULL_TERMINATE: u32 = 1;
const DUP_ALLOCATE_NULL_STRING: u32 = 2;

/// `NTSTATUS RtlDuplicateUnicodeString(ULONG Flags, PCUNICODE_STRING StringIn,
/// PUNICODE_STRING StringOut)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDuplicateUnicodeString(flags: u32, src: u64, dst: u64) -> u32 {
    if src == 0 || dst == 0 || flags > (DUP_NULL_TERMINATE | DUP_ALLOCATE_NULL_STRING) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let s = get(src);
    if !s.len.is_multiple_of(2) || s.len > s.max {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    if s.len == 0 && flags & DUP_ALLOCATE_NULL_STRING == 0 {
        set(dst, Str { len: 0, max: 0, buf: 0 });
        return NtStatus::SUCCESS.to_raw();
    }
    let terminator = if flags & DUP_NULL_TERMINATE != 0 { 2 } else { 0 };
    let max = s.len as u32 + terminator;
    if max > 0xFFFF {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let Some(b) = caller_buffer(max.max(2) as u64) else { return NtStatus::NO_MEMORY.to_raw() };
    ptr::copy(b, s.buf, s.len as u64);
    if terminator != 0 {
        write_u16(b + s.len as u64, 0);
    }
    set(dst, Str { len: s.len, max: max as u16, buf: b });
    NtStatus::SUCCESS.to_raw()
}

pub(crate) fn free_string(s: u64) {
    // A `caller_buffer`, or a buffer the program allocated on the process
    // heap as the API contract asks.
    drop(HeapBlock::from_raw(get(s).buf));
    set(s, Str { len: 0, max: 0, buf: 0 });
}

/// `VOID RtlFreeUnicodeString(PUNICODE_STRING UnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeUnicodeString(s: u64) {
    free_string(s)
}

/// `VOID RtlFreeAnsiString(PANSI_STRING AnsiString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeAnsiString(s: u64) {
    free_string(s)
}

/// `VOID RtlFreeUTF8String(PUTF8_STRING Utf8String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeUTF8String(s: u64) {
    free_string(s)
}

/// `VOID RtlEraseUnicodeString(PUNICODE_STRING String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEraseUnicodeString(s: u64) {
    let mut st = get(s);
    if st.buf != 0 {
        ptr::fill(st.buf, st.max as u64, 0);
    }
    st.len = 0;
    set(s, st);
}

const FIND_FROM_END: u32 = 1;
const FIND_COMPLEMENT: u32 = 2;
const FIND_CASE_INSENSITIVE: u32 = 4;

/// `NTSTATUS RtlFindCharInUnicodeString(ULONG Flags, PCUNICODE_STRING StringToSearch,
/// PCUNICODE_STRING CharSet, PUSHORT NonInclusivePrefixLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindCharInUnicodeString(flags: u32, search: u64, set_: u64, position: u64) -> u32 {
    if flags > (FIND_FROM_END | FIND_COMPLEMENT | FIND_CASE_INSENSITIVE) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let (s, cs) = (get(search), get(set_));
    let fold = |c: u16| if flags & FIND_CASE_INSENSITIVE != 0 { case::upcase(c) } else { c };
    let in_set = |c: u16| {
        let f = fold(c);
        let found = us_units(cs).any(|m| fold(m) == f);
        found != (flags & FIND_COMPLEMENT != 0)
    };
    let n = s.len as usize / 2;
    let hit = if flags & FIND_FROM_END != 0 {
        (0..n).rev().find(|&i| in_set(read_u16(s.buf + 2 * i as u64))).map(|i| i * 2)
    } else {
        (0..n).find(|&i| in_set(read_u16(s.buf + 2 * i as u64))).map(|i| (i + 1) * 2)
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
pub extern "system" fn RtlHashUnicodeString(s: u64, ci: u8, algorithm: u32, out: u64) -> u32 {
    if s == 0 || out == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    match rtl::hash::hash(us_units(get(s)), ci != 0, algorithm) {
        Ok(h) => {
            ptr::write_u32(out, h);
            NtStatus::SUCCESS.to_raw()
        }
        Err(e) => e.to_raw(),
    }
}

/// `NTSTATUS RtlValidateUnicodeString(ULONG Flags, PCUNICODE_STRING String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlValidateUnicodeString(flags: u32, s: u64) -> u32 {
    if flags != 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    if s == 0 {
        return NtStatus::SUCCESS.to_raw();
    }
    let st = get(s);
    let bad = !st.len.is_multiple_of(2)
        || !st.max.is_multiple_of(2)
        || st.len > st.max
        || (st.buf == 0 && (st.len != 0 || st.max != 0));
    if bad { NtStatus::INVALID_PARAMETER.to_raw() } else { NtStatus::SUCCESS.to_raw() }
}

/// `PPEB RtlGetCurrentPeb(void)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetCurrentPeb() -> u64 {
    crate::peb()
}
