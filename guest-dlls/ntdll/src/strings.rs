//! `STRING`/`ANSI_STRING`/`UTF8_STRING` and `UNICODE_STRING` helpers.
//!
//! The counted strings share one layout: `{ USHORT Length; USHORT
//! MaximumLength; PVOID Buffer; }`, lengths in bytes. Allocating functions
//! use the process heap, and the matching `RtlFree*String` frees there. The program's
//! memory can fault anywhere: a new buffer is the call's until the string has it
//! ([`in_new_buffer`], D1430).

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{AnsiString, BuffPtr, Peb, UnicodeString};
use rtl::{case, compare};

use crate::convert::ansi_to_unicode;
use crate::heap::HeapBlock;
use crate::ptr::{self, GuestPtr, GuestSlice, Pod};
use crate::secdesc::code;
use crate::text;

/// The counted strings: `UNICODE_STRING`, and `ANSI_STRING` (`STRING`,
/// `UTF8_STRING`), one layout over 16-bit or 8-bit units.
pub(crate) trait Counted: Pod + Default {
    /// What `Buffer` has.
    type Unit: Pod;
    /// `Length` and `MaximumLength`.
    fn lengths(self) -> (u16, u16);
    fn buffer(self) -> GuestPtr<Self::Unit>;
    fn of(length: u16, maximum_length: u16, buffer: GuestPtr<Self::Unit>) -> Self;
    /// Store `s` at `p` as three field stores, in field order: the 4-byte
    /// hole after `MaximumLength` is the caller's, and nothing writes it
    /// (D688 rule 10).
    fn store(p: GuestPtr<Self>, s: Self);
}

macro_rules! counted {
    ($($s:ident: $unit:ty),*) => { $(
        impl Counted for $s {
            type Unit = $unit;

            fn lengths(self) -> (u16, u16) {
                (self.length, self.maximum_length)
            }

            fn buffer(self) -> GuestPtr<$unit> {
                self.buffer.into()
            }

            fn of(length: u16, maximum_length: u16, buffer: GuestPtr<$unit>) -> $s {
                $s { length, maximum_length, buffer: BuffPtr::new(buffer.addr()) } // raw-address: `BuffPtr` is made of a number
            }

            fn store(p: GuestPtr<$s>, s: $s) {
                field!(p, $s.length).write(s.length);
                field!(p, $s.maximum_length).write(s.maximum_length);
                field!(p, $s.buffer).write(s.buffer);
            }
        }
    )* };
}

counted!(UnicodeString: u16, AnsiString: u8);

/// Store a counted string's three fields (see [`Counted::store`]).
pub(crate) fn set<S: Counted>(p: GuestPtr<S>, s: S) {
    S::store(p, s)
}

/// The units of a `UNICODE_STRING`.
pub(crate) fn us_units(s: UnicodeString) -> impl Iterator<Item = u16> + Clone {
    text::counted(s).iter()
}

fn boolean(b: bool) -> u8 {
    b as u8
}

/// What the string that a new buffer is for has while its text is made, and keeps if the
/// source faults (native run A46).
#[derive(Clone, Copy)]
pub(crate) enum Meanwhile {
    /// What it had.
    Same,
    /// Nothing: no lengths and no buffer.
    Nothing,
    /// Its `Length`, without room or a buffer.
    Length,
}

/// Answer a text in a new buffer of `room` bytes, `max` of which the string at `dst` counts, and
/// which the program frees with `RtlFreeUnicodeString` or `RtlFreeAnsiString`. `write` puts
/// the text there and says its bytes. If the program's memory faults, the buffer is freed.
pub(crate) fn in_new_buffer<S: Counted>(
    dst: GuestPtr<S>,
    room: u32,
    max: u16,
    meanwhile: Meanwhile,
    write: impl FnOnce(GuestPtr<S::Unit>) -> u16,
) -> Result<(), NtStatus> {
    let block = HeapBlock::new(room.into()).ok_or(NtStatus::NO_MEMORY)?;
    let (block, ()) = ptr::keeping(block, |block| {
        match meanwhile {
            Meanwhile::Same => {}
            Meanwhile::Nothing => set(dst, S::default()),
            Meanwhile::Length => set(dst, S::of(dst.read().lengths().0, 0, GuestPtr::null())),
        }
        let buffer = block.start();
        set(dst, S::of(write(buffer), max, buffer));
    });
    let _ = block.into_raw();
    Ok(())
}

/// Largest `Length` of an initialized `UNICODE_STRING` (`MAXUSHORT & ~1`
/// minus the terminator).
const MAX_UNICODE: usize = 0xFFFC;
/// Largest `Length` of an initialized `STRING`.
const MAX_ANSI: usize = 0xFFFE;

/// The bytes of the NUL-terminated text at `at`.
fn terminated(at: GuestPtr<u8>) -> GuestSlice<u8> {
    GuestSlice::new(at, ptr::strlen(at.addr())) // raw-address: `ptr::strlen` has numbers
}

fn init_ansi(dst: GuestPtr<AnsiString>, src: GuestPtr<u8>) -> NtStatus {
    if src.is_null() {
        set(dst, AnsiString::default());
        return NtStatus::SUCCESS;
    }
    let n = terminated(src).len();
    let len = n.min(MAX_ANSI);
    set(dst, AnsiString::of(len as u16, len as u16 + 1, src));
    if n > MAX_ANSI { NtStatus::NAME_TOO_LONG } else { NtStatus::SUCCESS }
}

fn init_unicode(dst: GuestPtr<UnicodeString>, src: GuestPtr<u16>) -> NtStatus {
    if src.is_null() {
        set(dst, UnicodeString::default());
        return NtStatus::SUCCESS;
    }
    let bytes = ptr::wide_str(src).byte_len();
    let len = bytes.min(MAX_UNICODE);
    set(dst, UnicodeString::of(len as u16, len as u16 + 2, src));
    if bytes > MAX_UNICODE { NtStatus::NAME_TOO_LONG } else { NtStatus::SUCCESS }
}

/// `VOID RtlInitString(PSTRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitString(dst: GuestPtr<AnsiString>, src: GuestPtr<u8>) {
    init_ansi(dst, src);
}

/// `VOID RtlInitAnsiString(PANSI_STRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitAnsiString(dst: GuestPtr<AnsiString>, src: GuestPtr<u8>) {
    init_ansi(dst, src);
}

/// `VOID RtlInitUTF8String(PUTF8_STRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitUTF8String(dst: GuestPtr<AnsiString>, src: GuestPtr<u8>) {
    init_ansi(dst, src);
}

/// `NTSTATUS RtlInitStringEx(PSTRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitStringEx(dst: GuestPtr<AnsiString>, src: GuestPtr<u8>) -> NtStatus {
    init_ansi(dst, src)
}

/// `NTSTATUS RtlInitAnsiStringEx(PANSI_STRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitAnsiStringEx(dst: GuestPtr<AnsiString>, src: GuestPtr<u8>) -> NtStatus {
    init_ansi(dst, src)
}

/// `NTSTATUS RtlInitUTF8StringEx(PUTF8_STRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitUTF8StringEx(dst: GuestPtr<AnsiString>, src: GuestPtr<u8>) -> NtStatus {
    init_ansi(dst, src)
}

/// `VOID RtlInitUnicodeString(PUNICODE_STRING DestinationString, PCWSTR SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitUnicodeString(dst: GuestPtr<UnicodeString>, src: GuestPtr<u16>) {
    init_unicode(dst, src);
}

/// `NTSTATUS RtlInitUnicodeStringEx(PUNICODE_STRING DestinationString, PCWSTR SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitUnicodeStringEx(dst: GuestPtr<UnicodeString>, src: GuestPtr<u16>) -> NtStatus {
    init_unicode(dst, src)
}

/// `VOID RtlCopyString(PSTRING DestinationString, const STRING *SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyString(dst: GuestPtr<AnsiString>, src: GuestPtr<AnsiString>) {
    let mut d = dst.read();
    if src.is_null() {
        d.length = 0;
    } else {
        let s = src.read();
        let n = s.length.min(d.maximum_length);
        move_bytes(d.buffer(), s.buffer(), n.into());
        d.length = n;
    }
    set(dst, d);
}

/// `VOID RtlCopyUnicodeString(PUNICODE_STRING DestinationString, PCUNICODE_STRING SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyUnicodeString(dst: GuestPtr<UnicodeString>, src: GuestPtr<UnicodeString>) {
    let mut d = dst.read();
    if src.is_null() {
        d.length = 0;
    } else {
        let s = src.read();
        // An odd length stays (run A46).
        let n = s.length.min(d.maximum_length);
        move_bytes(d.buffer(), s.buffer(), n.into());
        d.length = n;
        if d.maximum_length - n >= 2 {
            d.buffer().add(usize::from(n) / 2).write(0);
        }
    }
    set(dst, d);
}

/// Move `n` bytes of the program's, whatever they overlap.
fn move_bytes<T>(to: GuestPtr<T>, from: GuestPtr<T>, n: usize) {
    ptr::copy(to.addr(), from.addr(), n as u64); // raw-address: `ptr::copy` has numbers
}

/// The bytes a `STRING` counts.
pub(crate) fn ansi(s: AnsiString) -> GuestSlice<u8> {
    GuestSlice::new(s.buffer(), s.length.into())
}

fn compare_ansi(a: GuestSlice<u8>, b: GuestSlice<u8>, ci: u8) -> i32 {
    let fold = |c: u8| if ci != 0 { case::upper_char(c) } else { c };
    compare(a.iter(), b.iter(), fold)
}

pub(crate) fn compare_unicode(a: impl Iterator<Item = u16>, b: impl Iterator<Item = u16>, ci: u8) -> i32 {
    let fold = |c: u16| if ci != 0 { case::upcase(c) } else { c };
    compare(a, b, fold)
}

/// `LONG RtlCompareString(const STRING *String1, const STRING *String2, BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareString(a: GuestPtr<AnsiString>, b: GuestPtr<AnsiString>, ci: u8) -> i32 {
    compare_ansi(ansi(a.read()), ansi(b.read()), ci)
}

/// `BOOLEAN RtlEqualString(const STRING *String1, const STRING *String2, BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEqualString(a: GuestPtr<AnsiString>, b: GuestPtr<AnsiString>, ci: u8) -> u8 {
    let (a, b) = (a.read(), b.read());
    boolean(a.length == b.length && compare_ansi(ansi(a), ansi(b), ci) == 0)
}

/// `LONG RtlCompareUnicodeString(PCUNICODE_STRING String1, PCUNICODE_STRING String2,
/// BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareUnicodeString(a: GuestPtr<UnicodeString>, b: GuestPtr<UnicodeString>, ci: u8) -> i32 {
    compare_unicode(us_units(a.read()), us_units(b.read()), ci)
}

/// `LONG RtlCompareUnicodeStrings(PCWCH String1, SIZE_T String1Length, PCWCH String2,
/// SIZE_T String2Length, BOOLEAN CaseInSensitive)` (lengths in characters)
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareUnicodeStrings(
    a: GuestPtr<u16>,
    la: usize,
    b: GuestPtr<u16>,
    lb: usize,
    ci: u8,
) -> i32 {
    compare_unicode(GuestSlice::new(a, la).iter(), GuestSlice::new(b, lb).iter(), ci)
}

/// `BOOLEAN RtlEqualUnicodeString(PCUNICODE_STRING String1, PCUNICODE_STRING String2,
/// BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEqualUnicodeString(a: GuestPtr<UnicodeString>, b: GuestPtr<UnicodeString>, ci: u8) -> u8 {
    let (x, y) = (a.read(), b.read());
    boolean(x.length == y.length && compare_unicode(us_units(x), us_units(y), ci) == 0)
}

/// `BOOLEAN RtlPrefixString(const STRING *String1, const STRING *String2, BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlPrefixString(prefix: GuestPtr<AnsiString>, s: GuestPtr<AnsiString>, ci: u8) -> u8 {
    let (p, s) = (prefix.read(), s.read());
    if p.length > s.length {
        return 0;
    }
    boolean(compare_ansi(ansi(p), GuestSlice::new(s.buffer(), p.length.into()), ci) == 0)
}

/// `BOOLEAN RtlPrefixUnicodeString(PCUNICODE_STRING String1, PCUNICODE_STRING String2,
/// BOOLEAN CaseInSensitive)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlPrefixUnicodeString(
    prefix: GuestPtr<UnicodeString>,
    s: GuestPtr<UnicodeString>,
    ci: u8,
) -> u8 {
    let (p, s) = (prefix.read(), s.read());
    if p.length / 2 > s.length / 2 {
        return 0;
    }
    boolean(compare_unicode(us_units(p), GuestSlice::new(s.buffer(), usize::from(p.length) / 2).iter(), ci) == 0)
}

/// `CHAR RtlUpperChar(CHAR Character)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpperChar(c: u8) -> u8 {
    case::upper_char(c)
}

/// `VOID RtlUpperString(PSTRING DestinationString, const STRING *SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpperString(dst: GuestPtr<AnsiString>, src: GuestPtr<AnsiString>) {
    let (mut d, s) = (dst.read(), src.read());
    let n = s.length.min(d.maximum_length);
    // Each byte read just before its own is written, as the buffers may be
    // one.
    let (from, to) = (s.buffer(), d.buffer());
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

fn map_unicode(dst: GuestPtr<UnicodeString>, src: GuestPtr<UnicodeString>, alloc: u8, f: fn(u16) -> u16) -> NtStatus {
    let (s, d) = (src.read(), dst.read());
    let write = |out: GuestPtr<u16>| {
        for (i, c) in us_units(s).enumerate() {
            out.add(i).write(f(c));
        }
        s.length & !1
    };
    if alloc != 0 {
        return code(in_new_buffer(dst, s.length.into(), s.length, Meanwhile::Nothing, write));
    }
    if d.maximum_length < s.length {
        return NtStatus::BUFFER_OVERFLOW;
    }
    set(dst, UnicodeString { length: write(d.buffer()), ..d });
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlUpcaseUnicodeString(PUNICODE_STRING DestinationString,
/// PCUNICODE_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpcaseUnicodeString(
    dst: GuestPtr<UnicodeString>,
    src: GuestPtr<UnicodeString>,
    alloc: u8,
) -> NtStatus {
    map_unicode(dst, src, alloc, case::upcase)
}

/// `NTSTATUS RtlDowncaseUnicodeString(PUNICODE_STRING DestinationString,
/// PCUNICODE_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDowncaseUnicodeString(
    dst: GuestPtr<UnicodeString>,
    src: GuestPtr<UnicodeString>,
    alloc: u8,
) -> NtStatus {
    map_unicode(dst, src, alloc, case::downcase)
}

/// Append `n` bytes at `from` to the counted string at `dst`, then a
/// UTF-16 terminator if `terminate` and there is room.
fn append<S: Counted>(dst: GuestPtr<S>, from: GuestPtr<S::Unit>, n: usize, terminate: bool) -> NtStatus {
    let d = dst.read();
    let (len, max) = d.lengths();
    let total = usize::from(len) + n;
    if total > max.into() {
        return NtStatus::BUFFER_TOO_SMALL;
    }
    // Byte offsets: a malformed `UNICODE_STRING` may count an odd length.
    let bytes = d.buffer().cast::<u8>();
    move_bytes(bytes.add(len.into()), from.cast(), n);
    if terminate && total + 2 <= max.into() {
        bytes.add(total).cast::<u16>().write(0);
    }
    set(dst, S::of(total as u16, max, d.buffer()));
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlAppendStringToString(PSTRING Destination, const STRING *Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAppendStringToString(dst: GuestPtr<AnsiString>, src: GuestPtr<AnsiString>) -> NtStatus {
    let s = src.read();
    if s.length == 0 {
        return NtStatus::SUCCESS;
    }
    append(dst, s.buffer(), s.length.into(), false)
}

/// `NTSTATUS RtlAppendAsciizToString(PSTRING Destination, PCSZ Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAppendAsciizToString(dst: GuestPtr<AnsiString>, src: GuestPtr<u8>) -> NtStatus {
    if src.is_null() {
        return NtStatus::SUCCESS;
    }
    append(dst, src, terminated(src).len(), false)
}

/// `NTSTATUS RtlAppendUnicodeStringToString(PUNICODE_STRING Destination, PCUNICODE_STRING Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAppendUnicodeStringToString(
    dst: GuestPtr<UnicodeString>,
    src: GuestPtr<UnicodeString>,
) -> NtStatus {
    let s = src.read();
    if s.length == 0 {
        return NtStatus::SUCCESS;
    }
    append(dst, s.buffer(), s.length.into(), true)
}

/// `NTSTATUS RtlAppendUnicodeToString(PUNICODE_STRING Destination, PCWSTR Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAppendUnicodeToString(dst: GuestPtr<UnicodeString>, src: GuestPtr<u16>) -> NtStatus {
    if src.is_null() {
        return NtStatus::SUCCESS;
    }
    append(dst, src, ptr::wide_str(src).byte_len(), true)
}

/// `text` and a terminator at `out`: its bytes.
fn terminated_copy(out: GuestPtr<u16>, text: GuestSlice<u16>) -> u16 {
    move_bytes(out, text.ptr(), text.byte_len());
    out.add(text.len()).write(0);
    text.byte_len() as u16
}

/// `BOOLEAN RtlCreateUnicodeString(PUNICODE_STRING DestinationString, PCWSTR SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateUnicodeString(dst: GuestPtr<UnicodeString>, src: GuestPtr<u16>) -> u8 {
    let text = ptr::wide_str(src);
    let bytes = text.byte_len();
    if bytes > MAX_UNICODE {
        return 0;
    }
    let max = bytes as u16 + 2;
    // With a terminator of its own, whatever becomes of the text's.
    let write = |out: GuestPtr<u16>| terminated_copy(out, text);
    boolean(in_new_buffer(dst, max.into(), max, Meanwhile::Same, write).is_ok())
}

/// `BOOLEAN RtlCreateUnicodeStringFromAsciiz(PUNICODE_STRING DestinationString, PCSZ SourceString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateUnicodeStringFromAsciiz(dst: GuestPtr<UnicodeString>, src: GuestPtr<u8>) -> u8 {
    let mut ansi = AnsiString::default();
    init_ansi(GuestPtr::of(&mut ansi), src);
    boolean(ansi_to_unicode(dst, ansi, true) == NtStatus::SUCCESS)
}

/// `RTL_DUPLICATE_UNICODE_STRING_NULL_TERMINATE` and
/// `RTL_DUPLICATE_UNICODE_STRING_ALLOCATE_NULL_STRING`.
const DUP_NULL_TERMINATE: u32 = 1;
const DUP_ALLOCATE_NULL_STRING: u32 = 2;

/// `NTSTATUS RtlDuplicateUnicodeString(ULONG Flags, PCUNICODE_STRING StringIn,
/// PUNICODE_STRING StringOut)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDuplicateUnicodeString(
    flags: u32,
    src: GuestPtr<UnicodeString>,
    dst: GuestPtr<UnicodeString>,
) -> NtStatus {
    if src.is_null() || dst.is_null() || flags > (DUP_NULL_TERMINATE | DUP_ALLOCATE_NULL_STRING) {
        return NtStatus::INVALID_PARAMETER;
    }
    let s = src.read();
    if !s.length.is_multiple_of(2) || s.length > s.maximum_length {
        return NtStatus::INVALID_PARAMETER;
    }
    if s.length == 0 && flags & DUP_ALLOCATE_NULL_STRING == 0 {
        set(dst, UnicodeString::default());
        return NtStatus::SUCCESS;
    }
    let terminator = if flags & DUP_NULL_TERMINATE != 0 { 2 } else { 0 };
    let Some(max) = s.length.checked_add(terminator) else { return NtStatus::INVALID_PARAMETER };
    let text = text::counted(s);
    let write = |out: GuestPtr<u16>| {
        if terminator != 0 {
            return terminated_copy(out, text);
        }
        move_bytes(out, text.ptr(), text.byte_len());
        s.length
    };
    code(in_new_buffer(dst, u32::from(max).max(2), max, Meanwhile::Same, write))
}

/// Free the buffer of the string at `s`, if it has one: one of [`in_new_buffer`], or one that the
/// program allocated on the process heap as the API contract asks. The string is
/// cleared first, so one that cannot be written keeps its buffer. Windows does that for a
/// `UNICODE_STRING` only, and frees what the others go on to name (run A46).
fn free_string<S: Counted>(s: GuestPtr<S>) {
    let buffer = s.read().buffer();
    if !buffer.is_null() {
        set(s, S::default());
        drop(HeapBlock::from_ptr(buffer));
    }
}

/// `VOID RtlFreeUnicodeString(PUNICODE_STRING UnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeUnicodeString(s: GuestPtr<UnicodeString>) {
    free_string(s)
}

/// `VOID RtlFreeAnsiString(PANSI_STRING AnsiString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeAnsiString(s: GuestPtr<AnsiString>) {
    free_string(s)
}

/// `VOID RtlFreeUTF8String(PUTF8_STRING Utf8String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeUTF8String(s: GuestPtr<AnsiString>) {
    free_string(s)
}

/// `VOID RtlEraseUnicodeString(PUNICODE_STRING String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEraseUnicodeString(s: GuestPtr<UnicodeString>) {
    let mut st = s.read();
    if !st.buffer.is_null() {
        GuestSlice::new(st.buffer().cast::<u8>(), st.maximum_length.into()).fill(0);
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
pub extern "system" fn RtlFindCharInUnicodeString(
    flags: u32,
    search: GuestPtr<UnicodeString>,
    set_: GuestPtr<UnicodeString>,
    position: GuestPtr<u16>,
) -> NtStatus {
    if flags > (FIND_FROM_END | FIND_COMPLEMENT | FIND_CASE_INSENSITIVE) {
        return NtStatus::INVALID_PARAMETER;
    }
    let (s, cs) = (search.read(), set_.read());
    let fold = |c: u16| if flags & FIND_CASE_INSENSITIVE != 0 { case::upcase(c) } else { c };
    let in_set = |c: u16| {
        let f = fold(c);
        let found = us_units(cs).any(|m| fold(m) == f);
        found != (flags & FIND_COMPLEMENT != 0)
    };
    let n = s.length as usize / 2;
    let chars = text::counted(s);
    let hit = if flags & FIND_FROM_END != 0 {
        (0..n).rev().find(|&i| in_set(chars.get(i))).map(|i| i * 2)
    } else {
        (0..n).find(|&i| in_set(chars.get(i))).map(|i| (i + 1) * 2)
    };
    match hit {
        Some(p) => {
            position.write(p as u16);
            NtStatus::SUCCESS
        }
        None => {
            position.write(0);
            NtStatus::NOT_FOUND
        }
    }
}

/// `NTSTATUS RtlHashUnicodeString(PCUNICODE_STRING String, BOOLEAN CaseInSensitive,
/// ULONG HashAlgorithm, PULONG HashValue)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlHashUnicodeString(
    s: GuestPtr<UnicodeString>,
    ci: u8,
    algorithm: u32,
    out: GuestPtr<u32>,
) -> NtStatus {
    if s.is_null() || out.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    match rtl::hash::hash(us_units(s.read()), ci != 0, algorithm) {
        Ok(h) => {
            out.write(h);
            NtStatus::SUCCESS
        }
        Err(status) => status,
    }
}

/// `NTSTATUS RtlValidateUnicodeString(ULONG Flags, PCUNICODE_STRING String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlValidateUnicodeString(flags: u32, s: GuestPtr<UnicodeString>) -> NtStatus {
    if flags != 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    if s.is_null() {
        return NtStatus::SUCCESS;
    }
    let st = s.read();
    let bad = !st.length.is_multiple_of(2)
        || !st.maximum_length.is_multiple_of(2)
        || st.length > st.maximum_length
        || (st.buffer.is_null() && (st.length != 0 || st.maximum_length != 0));
    if bad { NtStatus::INVALID_PARAMETER } else { NtStatus::SUCCESS }
}

/// `PPEB RtlGetCurrentPeb(void)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetCurrentPeb() -> GuestPtr<Peb> {
    ptr::peb()
}
