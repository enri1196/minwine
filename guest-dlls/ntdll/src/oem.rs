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

use nt_types::abi::{AnsiString, BuffPtr, UnicodeString};
use nt_types::{NtStatus, Ptr, narrow, wide};
use rtl::codepage::{self, Done};
use rtl::{case, cp437, cp1252};

use crate::convert::{RtlOemToUnicodeN, RtlUTF8ToUnicodeN, RtlUnicodeToUTF8N};
use crate::mem::{Guest, release};
use crate::ptr::{GuestPtr, addr_of, write_u32};
use crate::strings::{self, set, units, us_units};

/// `STATUS_INVALID_PARAMETER_2`: a string too long for a counted one.
const TOO_LONG: NtStatus = NtStatus::INVALID_PARAMETER_2;
/// The character a code page has for one it does not.
const DEFAULT: u8 = b'?';

/// Report the bytes written, and whether they are all.
fn finish(done: Done, written: Ptr) -> u32 {
    if written != 0 {
        write_u32(wide(written), done.bytes);
    }
    if done.whole { NtStatus::SUCCESS.to_raw() } else { NtStatus::BUFFER_OVERFLOW.to_raw() }
}

/// The byte of `c` in code page 1252.
fn plain(c: u16) -> Option<u8> {
    cp1252::from_unicode(c)
}

/// The byte of `c`'s upper case in code page 437.
fn upper(c: u16) -> Option<u8> {
    cp437::from_unicode(case::upcase(c))
}

/// The OEM bytes of `text`, as many as `room` takes, to `dst`.
fn to_oem(dst: u64, room: u32, text: impl Iterator<Item = u16>, len: u32, byte: fn(u16) -> Option<u8>) -> Done {
    let out = GuestPtr::<u8>::new(dst);
    let n = len.min(room);
    for (i, c) in text.take(n as usize).enumerate() {
        out.add(i).write(byte(c).unwrap_or(DEFAULT));
    }
    Done { bytes: n, whole: n == len }
}

/// `NTSTATUS RtlUnicodeToOemN(PCHAR OemString, ULONG MaxBytesInOemString,
/// PULONG BytesInOemString, PCWCH UnicodeString, ULONG BytesInUnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeToOemN(dst: Ptr, room: u32, written: Ptr, src: Ptr, len: u32) -> u32 {
    finish(to_oem(wide(dst), room, units(wide(src), len as usize / 2), len / 2, plain), written)
}

/// `NTSTATUS RtlUpcaseUnicodeToOemN(PCHAR OemString, ULONG
/// MaxBytesInOemString, PULONG BytesInOemString, PCWCH UnicodeString, ULONG
/// BytesInUnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpcaseUnicodeToOemN(dst: Ptr, room: u32, written: Ptr, src: Ptr, len: u32) -> u32 {
    finish(to_oem(wide(dst), room, units(wide(src), len as usize / 2), len / 2, upper), written)
}

/// `ULONG RtlUnicodeStringToOemSize(PCUNICODE_STRING UnicodeString)`: the
/// bytes with the terminator.
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeStringToOemSize(s: Ptr) -> u32 {
    u32::from(GuestPtr::<UnicodeString>::new(wide(s)).read().length) / 2 + 1
}

/// `ULONG RtlxUnicodeStringToOemSize(PCUNICODE_STRING UnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlxUnicodeStringToOemSize(s: Ptr) -> u32 {
    RtlUnicodeStringToOemSize(s)
}

/// `ULONG RtlOemStringToUnicodeSize(POEM_STRING OemString)`: the bytes with
/// the terminator.
#[unsafe(no_mangle)]
pub extern "system" fn RtlOemStringToUnicodeSize(s: Ptr) -> u32 {
    (u32::from(GuestPtr::<AnsiString>::new(wide(s)).read().length) + 1) * 2
}

/// `ULONG RtlxOemStringToUnicodeSize(POEM_STRING OemString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlxOemStringToUnicodeSize(s: Ptr) -> u32 {
    RtlOemStringToUnicodeSize(s)
}

/// An OEM string of `src` in `dst`'s buffer, or in a new one the caller
/// frees with `RtlFreeOemString`. A counted one has no terminator, and an
/// empty one no buffer. With `strict` every character needs a byte: without
/// one the status says so, a buffer of the caller's holds a `?` in its place
/// (run 52106714478, D1416, for the counted string), and the descriptor a new
/// buffer was meant for has lost its own (run 51923981536; the lengths it then
/// has are inferred).
fn oem_string(dst: Ptr, src: Ptr, allocate: u8, byte: fn(u16) -> Option<u8>, strict: bool, counted: bool) -> u32 {
    let dst = GuestPtr::<AnsiString>::new(wide(dst));
    let s = GuestPtr::<UnicodeString>::new(wide(src)).read();
    let len = u32::from(s.length) / 2;
    let total = len + u32::from(!counted);
    if total == 0 {
        set(dst, AnsiString { length: 0, maximum_length: 0, buffer: BuffPtr::new(0) });
        return NtStatus::SUCCESS.to_raw();
    }
    let lost = strict && us_units(s).any(|c| byte(c).is_none());
    if lost && allocate != 0 {
        set(dst, AnsiString { length: len as u16, maximum_length: total as u16, buffer: BuffPtr::new(0) });
        return NtStatus::UNMAPPABLE_CHARACTER.to_raw();
    }
    let mut d = dst.read();
    d.length = len as u16;
    if allocate != 0 {
        let Some(b) = strings::caller_buffer(total.into()) else { return NtStatus::NO_MEMORY.to_raw() };
        d = AnsiString { length: d.length, maximum_length: total as u16, buffer: BuffPtr::new(b) };
    } else if u32::from(d.maximum_length) < total {
        return NtStatus::BUFFER_OVERFLOW.to_raw();
    }
    to_oem(d.buffer.addr(), len, us_units(s), len, byte);
    if !counted {
        GuestPtr::from(d.buffer.add(len as usize)).write(0);
    }
    set(dst, d);
    if lost { NtStatus::UNMAPPABLE_CHARACTER.to_raw() } else { NtStatus::SUCCESS.to_raw() }
}

/// `NTSTATUS RtlUnicodeStringToOemString(POEM_STRING DestinationString,
/// PCUNICODE_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeStringToOemString(dst: Ptr, src: Ptr, allocate: u8) -> u32 {
    oem_string(dst, src, allocate, plain, false, false)
}

/// `NTSTATUS RtlUpcaseUnicodeStringToOemString(POEM_STRING
/// DestinationString, PCUNICODE_STRING SourceString, BOOLEAN
/// AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpcaseUnicodeStringToOemString(dst: Ptr, src: Ptr, allocate: u8) -> u32 {
    oem_string(dst, src, allocate, upper, true, false)
}

/// `NTSTATUS RtlUnicodeStringToCountedOemString(POEM_STRING
/// DestinationString, PCUNICODE_STRING SourceString, BOOLEAN
/// AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeStringToCountedOemString(dst: Ptr, src: Ptr, allocate: u8) -> u32 {
    oem_string(dst, src, allocate, plain, true, true)
}

/// `NTSTATUS RtlUpcaseUnicodeStringToCountedOemString(POEM_STRING
/// DestinationString, PCUNICODE_STRING SourceString, BOOLEAN
/// AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpcaseUnicodeStringToCountedOemString(dst: Ptr, src: Ptr, allocate: u8) -> u32 {
    oem_string(dst, src, allocate, upper, true, true)
}

/// `NTSTATUS RtlOemStringToUnicodeString(PUNICODE_STRING DestinationString,
/// PCOEM_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlOemStringToUnicodeString(dst: Ptr, src: Ptr, allocate: u8) -> u32 {
    let dst = GuestPtr::<UnicodeString>::new(wide(dst));
    let s = GuestPtr::<AnsiString>::new(wide(src)).read();
    let total = (u32::from(s.length) + 1) * 2;
    let Ok(max) = u16::try_from(total) else { return TOO_LONG.to_raw() };
    let mut d = dst.read();
    d.length = max - 2;
    if allocate != 0 {
        let Some(b) = strings::caller_buffer(total.into()) else { return NtStatus::NO_MEMORY.to_raw() };
        d = UnicodeString { length: d.length, maximum_length: max, buffer: BuffPtr::new(b) };
    } else if d.maximum_length < max {
        return NtStatus::BUFFER_OVERFLOW.to_raw();
    }
    RtlOemToUnicodeN(narrow(d.buffer.addr()), d.length.into(), 0, narrow(s.buffer.addr()), s.length.into());
    GuestPtr::from(d.buffer.add(usize::from(s.length))).write(0);
    set(dst, d);
    NtStatus::SUCCESS.to_raw()
}

/// `VOID RtlFreeOemString(POEM_STRING OemString)`: frees the buffer and,
/// unlike `RtlFreeAnsiString`, leaves the descriptor as it is (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeOemString(s: Ptr) {
    let s = GuestPtr::<AnsiString>::new(wide(s));
    if !s.is_null() {
        release(s.read().buffer.addr());
    }
}

/// `VOID RtlInitCodePageTable(PUSHORT TableBase, PCPTABLEINFO
/// CodePageTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitCodePageTable(base: Ptr, table: Ptr) {
    codepage::init(&mut Guest, wide(base), wide(table));
}

/// `VOID RtlInitNlsTables(PUSHORT AnsiNlsBase, PUSHORT OemNlsBase, PUSHORT
/// LanguageNlsBase, PNLSTABLEINFO TableInfo)`: does nothing, as on Windows
/// 11 (phnt: "no-op compatibility stubs").
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitNlsTables(_ansi: Ptr, _oem: Ptr, _language: Ptr, _table: Ptr) {}

/// `VOID RtlResetRtlTranslations(PNLSTABLEINFO TableInfo)`: does nothing, as
/// on Windows 11 (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlResetRtlTranslations(_table: Ptr) {}

/// The status of a UTF-8 conversion through a code page function: phnt has
/// a full buffer be `STATUS_BUFFER_OVERFLOW`.
fn utf8_status(status: u32) -> u32 {
    if status == NtStatus::BUFFER_TOO_SMALL.to_raw() { NtStatus::BUFFER_OVERFLOW.to_raw() } else { status }
}

/// Does the table at `table` select UTF-8, as no table does (phnt)?
fn utf8(table: Ptr) -> bool {
    table == 0 || codepage::is_utf8(&Guest, wide(table))
}

/// `NTSTATUS RtlCustomCPToUnicodeN(PCPTABLEINFO CustomCP, PWCH
/// UnicodeString, ULONG MaxBytesInUnicodeString, PULONG BytesInUnicodeString,
/// PCH CustomCPString, ULONG BytesInCustomCPString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCustomCPToUnicodeN(table: Ptr, dst: Ptr, room: u32, written: Ptr, src: Ptr, len: u32) -> u32 {
    if utf8(table) {
        let mut n = 0u32;
        let n = if written != 0 { written } else { narrow(addr_of(&mut n)) };
        return utf8_status(RtlUTF8ToUnicodeN(dst, room, n, src, len));
    }
    finish(codepage::to_unicode(&mut Guest, wide(table), wide(dst), room, wide(src), len), written)
}

/// `NTSTATUS RtlUnicodeToCustomCPN(PCPTABLEINFO CustomCP, PCH
/// CustomCPString, ULONG MaxBytesInCustomCPString, PULONG
/// BytesInCustomCPString, PWCH UnicodeString, ULONG BytesInUnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeToCustomCPN(table: Ptr, dst: Ptr, room: u32, written: Ptr, src: Ptr, len: u32) -> u32 {
    if utf8(table) {
        let mut n = 0u32;
        let n = if written != 0 { written } else { narrow(addr_of(&mut n)) };
        return utf8_status(RtlUnicodeToUTF8N(dst, room, n, src, len));
    }
    finish(codepage::from_unicode(&mut Guest, wide(table), wide(dst), room, wide(src), len, false), written)
}

/// `NTSTATUS RtlUpcaseUnicodeToCustomCPN(PCPTABLEINFO CustomCP, PCH
/// CustomCPString, ULONG MaxBytesInCustomCPString, PULONG
/// BytesInCustomCPString, PWCH UnicodeString, ULONG BytesInUnicodeString)`:
/// needs a table with tables (phnt has no UTF-8 for it).
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpcaseUnicodeToCustomCPN(
    table: Ptr,
    dst: Ptr,
    room: u32,
    written: Ptr,
    src: Ptr,
    len: u32,
) -> u32 {
    finish(codepage::from_unicode(&mut Guest, wide(table), wide(dst), room, wide(src), len, true), written)
}
