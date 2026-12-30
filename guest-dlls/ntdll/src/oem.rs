//! OEM strings and code page tables (D1277): `convert.rs`'s twins for the
//! OEM code page, whose `RtlOemToUnicodeN` is there, and `rtl::codepage`.
//!
//! The upper-case functions write code page 437; the others write the ANSI
//! code page's bytes, although their names say OEM: native run 51923981536
//! has 'é' as E9 and as 90 (D1400).
//!
//! Learn (ntifs.h) gives the statuses: a buffer that takes only part of the
//! text is `STATUS_BUFFER_OVERFLOW`, and a character without an OEM form
//! fails a counted or an upper-case string with
//! `STATUS_UNMAPPABLE_CHARACTER`; elsewhere it is `?`. Windows also has best fits for some, which cp437 lacks.

use core::ffi::c_void;

use nt_types::abi::{AnsiString, UnicodeString};
use nt_types::{NtStatus, Ptr};
use rtl::codepage::{self, CpTableInfo, Done};
use rtl::{case, cp437, cp1252};

use crate::convert::{RtlOemToUnicodeN, RtlUTF8ToUnicodeN, RtlUnicodeToUTF8N, answer, units};
use crate::heap::HeapBlock;
use crate::mem::Guest;
use crate::ptr::GuestPtr;
use crate::secdesc::code;
use crate::strings::{Counted, Meanwhile, in_new_buffer, set, us_units};

/// `PCPTABLEINFO`.
type TablePtr = GuestPtr<CpTableInfo<Ptr>>; // raw-address: this width's layout

/// The character a code page has for one it does not.
const DEFAULT: u8 = b'?';

/// Report the bytes written, and whether they are all.
fn finish(done: Done, written: GuestPtr<u32>) -> NtStatus {
    answer(written, done.bytes as usize);
    if done.whole { NtStatus::SUCCESS } else { NtStatus::BUFFER_OVERFLOW }
}

/// The byte of `c` in code page 1252.
fn plain(c: u16) -> Option<u8> {
    cp1252::from_unicode(c)
}

/// The byte of `c`'s upper case in code page 437.
fn upper(c: u16) -> Option<u8> {
    cp437::from_unicode(case::upcase(c))
}

/// The OEM bytes of the `len` units of `text`, as many as `room` takes, to `out`.
fn to_oem(
    out: GuestPtr<u8>,
    room: u32,
    text: impl Iterator<Item = u16>,
    len: u32,
    byte: fn(u16) -> Option<u8>,
) -> Done {
    let n = len.min(room);
    for (i, c) in text.take(n as usize).enumerate() {
        out.add(i).write(byte(c).unwrap_or(DEFAULT));
    }
    Done { bytes: n, whole: n == len }
}

/// `NTSTATUS RtlUnicodeToOemN(PCHAR OemString, ULONG MaxBytesInOemString,
/// PULONG BytesInOemString, PCWCH UnicodeString, ULONG BytesInUnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeToOemN(
    dst: GuestPtr<u8>,
    room: u32,
    written: GuestPtr<u32>,
    src: GuestPtr<u16>,
    len: u32,
) -> NtStatus {
    finish(to_oem(dst, room, units(src, len), len / 2, plain), written)
}

/// `NTSTATUS RtlUpcaseUnicodeToOemN(PCHAR OemString, ULONG
/// MaxBytesInOemString, PULONG BytesInOemString, PCWCH UnicodeString, ULONG
/// BytesInUnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpcaseUnicodeToOemN(
    dst: GuestPtr<u8>,
    room: u32,
    written: GuestPtr<u32>,
    src: GuestPtr<u16>,
    len: u32,
) -> NtStatus {
    finish(to_oem(dst, room, units(src, len), len / 2, upper), written)
}

/// `ULONG RtlUnicodeStringToOemSize(PCUNICODE_STRING UnicodeString)`: the
/// bytes with the terminator.
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeStringToOemSize(s: GuestPtr<UnicodeString>) -> u32 {
    u32::from(s.read().length) / 2 + 1
}

/// `ULONG RtlxUnicodeStringToOemSize(PCUNICODE_STRING UnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlxUnicodeStringToOemSize(s: GuestPtr<UnicodeString>) -> u32 {
    RtlUnicodeStringToOemSize(s)
}

/// `ULONG RtlOemStringToUnicodeSize(POEM_STRING OemString)`: the bytes with
/// the terminator.
#[unsafe(no_mangle)]
pub extern "system" fn RtlOemStringToUnicodeSize(s: GuestPtr<AnsiString>) -> u32 {
    (u32::from(s.read().length) + 1) * 2
}

/// `ULONG RtlxOemStringToUnicodeSize(POEM_STRING OemString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlxOemStringToUnicodeSize(s: GuestPtr<AnsiString>) -> u32 {
    RtlOemStringToUnicodeSize(s)
}

/// An OEM string of `src` in `dst`'s buffer, or in a new one the caller
/// frees with `RtlFreeOemString`. A counted one has no terminator, and an
/// empty one no buffer. With `strict` every character needs a byte: without
/// one the status says so, a buffer of the caller's holds a `?` in its place
/// (run 52106714478, D1416, for the counted string), and the descriptor a new
/// buffer was meant for has lost its own (run 51923981536; the lengths it then
/// has are inferred).
fn oem_string(
    dst: GuestPtr<AnsiString>,
    src: GuestPtr<UnicodeString>,
    allocate: u8,
    byte: fn(u16) -> Option<u8>,
    strict: bool,
    counted: bool,
) -> NtStatus {
    let s = src.read();
    // At most 0x8000, with the terminator.
    let len = s.length / 2;
    let total = len + u16::from(!counted);
    if total == 0 {
        set(dst, AnsiString::default());
        return NtStatus::SUCCESS;
    }
    let write = |out: GuestPtr<u8>| {
        to_oem(out, len.into(), us_units(s), len.into(), byte);
        if !counted {
            out.add(len.into()).write(0);
        }
        len
    };
    let is_lost = || strict && us_units(s).any(|c| byte(c).is_none());
    if allocate != 0 {
        if strict {
            // The text is read for this first, and may be bad.
            set(dst, AnsiString::of(dst.read().length, 0, GuestPtr::null()));
        }
        if is_lost() {
            set(dst, AnsiString::of(len, total, GuestPtr::null()));
            return NtStatus::UNMAPPABLE_CHARACTER;
        }
        return code(in_new_buffer(dst, total.into(), total, Meanwhile::Length, write));
    }
    let (is_lost, d) = (is_lost(), dst.read());
    if d.maximum_length < total {
        return NtStatus::BUFFER_OVERFLOW;
    }
    set(dst, AnsiString { length: write(d.buffer()), ..d });
    if is_lost { NtStatus::UNMAPPABLE_CHARACTER } else { NtStatus::SUCCESS }
}

/// `NTSTATUS RtlUnicodeStringToOemString(POEM_STRING DestinationString,
/// PCUNICODE_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeStringToOemString(
    dst: GuestPtr<AnsiString>,
    src: GuestPtr<UnicodeString>,
    allocate: u8,
) -> NtStatus {
    oem_string(dst, src, allocate, plain, false, false)
}

/// `NTSTATUS RtlUpcaseUnicodeStringToOemString(POEM_STRING
/// DestinationString, PCUNICODE_STRING SourceString, BOOLEAN
/// AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpcaseUnicodeStringToOemString(
    dst: GuestPtr<AnsiString>,
    src: GuestPtr<UnicodeString>,
    allocate: u8,
) -> NtStatus {
    oem_string(dst, src, allocate, upper, true, false)
}

/// `NTSTATUS RtlUnicodeStringToCountedOemString(POEM_STRING
/// DestinationString, PCUNICODE_STRING SourceString, BOOLEAN
/// AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeStringToCountedOemString(
    dst: GuestPtr<AnsiString>,
    src: GuestPtr<UnicodeString>,
    allocate: u8,
) -> NtStatus {
    oem_string(dst, src, allocate, plain, true, true)
}

/// `NTSTATUS RtlUpcaseUnicodeStringToCountedOemString(POEM_STRING
/// DestinationString, PCUNICODE_STRING SourceString, BOOLEAN
/// AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpcaseUnicodeStringToCountedOemString(
    dst: GuestPtr<AnsiString>,
    src: GuestPtr<UnicodeString>,
    allocate: u8,
) -> NtStatus {
    oem_string(dst, src, allocate, upper, true, true)
}

/// `NTSTATUS RtlOemStringToUnicodeString(PUNICODE_STRING DestinationString,
/// PCOEM_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlOemStringToUnicodeString(
    dst: GuestPtr<UnicodeString>,
    src: GuestPtr<AnsiString>,
    allocate: u8,
) -> NtStatus {
    let s = src.read();
    // A string too long for a counted one.
    let Ok(total) = u16::try_from((u32::from(s.length) + 1) * 2) else { return NtStatus::INVALID_PARAMETER_2 };
    let write = |out: GuestPtr<u16>| {
        let length = total - 2;
        RtlOemToUnicodeN(out, length.into(), GuestPtr::null(), s.buffer(), s.length.into());
        out.add(s.length.into()).write(0);
        length
    };
    if allocate != 0 {
        return code(in_new_buffer(dst, total.into(), total, Meanwhile::Length, write));
    }
    let d = dst.read();
    if d.maximum_length < total {
        return NtStatus::BUFFER_OVERFLOW;
    }
    set(dst, UnicodeString { length: write(d.buffer()), ..d });
    NtStatus::SUCCESS
}

/// `VOID RtlFreeOemString(POEM_STRING OemString)`: frees the buffer and,
/// unlike `RtlFreeAnsiString`, leaves the descriptor as it is (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeOemString(s: GuestPtr<AnsiString>) {
    if !s.is_null() {
        drop(HeapBlock::from_ptr(s.read().buffer()));
    }
}

/// `VOID RtlInitCodePageTable(PUSHORT TableBase, PCPTABLEINFO
/// CodePageTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitCodePageTable(base: GuestPtr<u16>, table: TablePtr) {
    codepage::init(&mut Guest, base.addr(), table.addr()); // raw-address: `rtl`'s tables have numbers
}

/// `VOID RtlInitNlsTables(PUSHORT AnsiNlsBase, PUSHORT OemNlsBase, PUSHORT
/// LanguageNlsBase, PNLSTABLEINFO TableInfo)`: does nothing, as on Windows
/// 11 (phnt: "no-op compatibility stubs").
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitNlsTables(
    _ansi: GuestPtr<u16>,
    _oem: GuestPtr<u16>,
    _language: GuestPtr<u16>,
    _table: GuestPtr<c_void>,
) {
}

/// `VOID RtlResetRtlTranslations(PNLSTABLEINFO TableInfo)`: does nothing, as
/// on Windows 11 (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlResetRtlTranslations(_table: GuestPtr<c_void>) {}

/// The status of a UTF-8 conversion through a code page function: phnt has
/// a full buffer be `STATUS_BUFFER_OVERFLOW`.
fn utf8_status(status: NtStatus) -> NtStatus {
    if status == NtStatus::BUFFER_TOO_SMALL { NtStatus::BUFFER_OVERFLOW } else { status }
}

/// Does the table at `table` select UTF-8, as no table does (phnt)?
fn utf8(table: TablePtr) -> bool {
    table.is_null() || codepage::is_utf8(&Guest, table.addr()) // raw-address: as above
}

/// `NTSTATUS RtlCustomCPToUnicodeN(PCPTABLEINFO CustomCP, PWCH
/// UnicodeString, ULONG MaxBytesInUnicodeString, PULONG BytesInUnicodeString,
/// PCH CustomCPString, ULONG BytesInCustomCPString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCustomCPToUnicodeN(
    table: TablePtr,
    dst: GuestPtr<u16>,
    room: u32,
    written: GuestPtr<u32>,
    src: GuestPtr<u8>,
    len: u32,
) -> NtStatus {
    if utf8(table) {
        let mut n = 0u32;
        let n = if written.is_null() { GuestPtr::of(&mut n) } else { written };
        return utf8_status(RtlUTF8ToUnicodeN(dst, room, n, src, len));
    }
    finish(codepage::to_unicode(&mut Guest, table.addr(), dst.addr(), room, src.addr(), len), written) // raw-address: `rtl`'s code pages have numbers
}

/// `NTSTATUS RtlUnicodeToCustomCPN(PCPTABLEINFO CustomCP, PCH
/// CustomCPString, ULONG MaxBytesInCustomCPString, PULONG
/// BytesInCustomCPString, PWCH UnicodeString, ULONG BytesInUnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeToCustomCPN(
    table: TablePtr,
    dst: GuestPtr<u8>,
    room: u32,
    written: GuestPtr<u32>,
    src: GuestPtr<u16>,
    len: u32,
) -> NtStatus {
    if utf8(table) {
        let mut n = 0u32;
        let n = if written.is_null() { GuestPtr::of(&mut n) } else { written };
        return utf8_status(RtlUnicodeToUTF8N(dst, room, n, src, len));
    }
    finish(codepage::from_unicode(&mut Guest, table.addr(), dst.addr(), room, src.addr(), len, false), written) // raw-address: `rtl`'s code pages have numbers
}

/// `NTSTATUS RtlUpcaseUnicodeToCustomCPN(PCPTABLEINFO CustomCP, PCH
/// CustomCPString, ULONG MaxBytesInCustomCPString, PULONG
/// BytesInCustomCPString, PWCH UnicodeString, ULONG BytesInUnicodeString)`:
/// needs a table with tables (phnt has no UTF-8 for it).
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpcaseUnicodeToCustomCPN(
    table: TablePtr,
    dst: GuestPtr<u8>,
    room: u32,
    written: GuestPtr<u32>,
    src: GuestPtr<u16>,
    len: u32,
) -> NtStatus {
    finish(codepage::from_unicode(&mut Guest, table.addr(), dst.addr(), room, src.addr(), len, true), written) // raw-address: `rtl`'s code pages have numbers
}
