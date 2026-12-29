//! Conversions between UTF-16 and the ANSI code page (1252, D48, or UTF-8
//! when the process manifest's `activeCodePage` selects it, D314) or UTF-8,
//! and from the OEM code page (437, as kernelbase's GetOEMCP; M9 Task 40,
//! D664 item 4).

use nt_types::NtStatus;
use nt_types::abi::{AnsiString, UnicodeString};
use rtl::{case, console, cp437, cp1252, utf8};

use crate::actctx::utf8_ansi;
use crate::ptr::{GuestPtr, GuestSlice};
use crate::secdesc::code;
use crate::strings::{Counted, Meanwhile, ansi, in_new_buffer, set, us_units};

/// `STATUS_INVALID_PARAMETER_4`.
const INVALID_PARAMETER_4: NtStatus = NtStatus(0xC000_00F2);

/// The `n` bytes at the program's `src`, each read when it is reached: no
/// Rust reference covers the source while the destination, which may
/// overlap it, is written (D683). A bad pointer faults in the caller at the
/// byte read, as before (D14).
fn source(src: GuestPtr<u8>, n: u32) -> impl ExactSizeIterator<Item = u8> + Clone {
    GuestSlice::new(src, n as usize).iter()
}

/// The units in `bytes` bytes at the program's `src`.
pub(crate) fn units(src: GuestPtr<u16>, bytes: u32) -> impl Iterator<Item = u16> + Clone {
    GuestSlice::new(src, bytes as usize / 2).iter()
}

/// Store a size, unless the program does not ask for it.
pub(crate) fn answer(out: GuestPtr<u32>, size: usize) {
    if !out.is_null() {
        out.write(size as u32);
    }
}

/// The units of the ANSI bytes at `src`, as many as `room` takes, to `out`: how many.
fn from_ansi(out: GuestPtr<u16>, room: usize, src: GuestPtr<u8>, n: u32) -> usize {
    if utf8_ansi() {
        return utf8::to_utf16(source(src, n), Some(room), |i, u| out.add(i).write(u)).units;
    }
    let n = room.min(n as usize);
    for i in 0..n {
        out.add(i).write(cp1252::to_unicode(src.add(i).read()));
    }
    n
}

/// `NTSTATUS RtlMultiByteToUnicodeN(PWCH UnicodeString, ULONG MaxBytesInUnicodeString,
/// PULONG BytesInUnicodeString, const CHAR *MultiByteString, ULONG BytesInMultiByteString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlMultiByteToUnicodeN(
    dst: GuestPtr<u16>,
    dst_bytes: u32,
    written: GuestPtr<u32>,
    src: GuestPtr<u8>,
    src_bytes: u32,
) -> NtStatus {
    answer(written, 2 * from_ansi(dst, dst_bytes as usize / 2, src, src_bytes));
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlConsoleMultiByteToUnicodeN(PWCH UnicodeString, ULONG UnicodeSize,
/// PULONG ResultSize, PCSTR MbString, ULONG MbSize, PULONG Unknown)` (D664):
/// the ANSI code page as `RtlMultiByteToUnicodeN`, whole units, always
/// `STATUS_SUCCESS`; the sixth argument (required) says whether a converted
/// byte is below 0x20. The caller's pointers are touched directly, so a bad
/// one faults in the caller, as on Windows.
#[unsafe(no_mangle)]
pub extern "system" fn RtlConsoleMultiByteToUnicodeN(
    dst: GuestPtr<u16>,
    dst_bytes: u32,
    written: GuestPtr<u32>,
    src: GuestPtr<u8>,
    src_bytes: u32,
    control: GuestPtr<u32>,
) -> NtStatus {
    struct Guest {
        dst: GuestPtr<u16>,
        written: GuestPtr<u32>,
        control: GuestPtr<u32>,
    }
    impl console::Out for Guest {
        fn flag(&mut self, v: u32) {
            self.control.write(v);
        }
        fn result(&mut self, bytes: u32) {
            self.written.write(bytes);
        }
        fn unit(&mut self, i: usize, u: u16) {
            self.dst.add(i).write(u);
        }
    }
    let mut out = Guest { dst, written, control };
    console::multi_byte_to_unicode(source(src, src_bytes), dst_bytes, !written.is_null(), utf8_ansi(), &mut out);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlOemToUnicodeN(PWCH UnicodeString, ULONG MaxBytesInUnicodeString,
/// PULONG BytesInUnicodeString, PCCH OemString, ULONG BytesInOemString)`:
/// code page 437; what fits in whole units, and `STATUS_BUFFER_OVERFLOW`
/// when not all of it does (native run 46888626043's `oem` lines, D664
/// item 4).
#[unsafe(no_mangle)]
pub extern "system" fn RtlOemToUnicodeN(
    dst: GuestPtr<u16>,
    dst_bytes: u32,
    written: GuestPtr<u32>,
    src: GuestPtr<u8>,
    src_bytes: u32,
) -> NtStatus {
    let n = (src_bytes as usize).min(dst_bytes as usize / 2);
    for i in 0..n {
        dst.add(i).write(cp437::to_unicode(src.add(i).read()));
    }
    answer(written, 2 * n);
    if n < src_bytes as usize { NtStatus::BUFFER_OVERFLOW } else { NtStatus::SUCCESS }
}

/// `NTSTATUS RtlMultiByteToUnicodeSize(PULONG BytesInUnicodeString,
/// const CHAR *MultiByteString, ULONG BytesInMultiByteString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlMultiByteToUnicodeSize(size: GuestPtr<u32>, src: GuestPtr<u8>, src_bytes: u32) -> NtStatus {
    size.write(if utf8_ansi() { (2 * utf8_units(source(src, src_bytes))) as u32 } else { src_bytes.wrapping_mul(2) });
    NtStatus::SUCCESS
}

/// UTF-16 units the UTF-8 bytes `src` decode to.
fn utf8_units(src: impl Iterator<Item = u8>) -> usize {
    utf8::to_utf16(src, None, |_, _| {}).units
}

/// UTF-8 bytes the UTF-16 units `src` encode to.
fn utf8_bytes(src: impl Iterator<Item = u16>) -> usize {
    utf8::to_utf8(src, None, |_, _| {}).units
}

/// The ANSI bytes of the units in `src_bytes` bytes at `src`, each through `f`, as many as
/// `room` takes, to `out`: how many.
fn to_ansi(out: GuestPtr<u8>, room: usize, src: GuestPtr<u16>, src_bytes: u32, f: fn(u16) -> u16) -> usize {
    if utf8_ansi() {
        return utf8::to_utf8(units(src, src_bytes).map(f), Some(room), |i, b| out.add(i).write(b)).units;
    }
    let n = room.min(src_bytes as usize / 2);
    for i in 0..n {
        out.add(i).write(cp1252::from_unicode(f(src.add(i).read())).unwrap_or(cp1252::DEFAULT_CHAR));
    }
    n
}

/// `NTSTATUS RtlUnicodeToMultiByteN(PCHAR MultiByteString, ULONG MaxBytesInMultiByteString,
/// PULONG BytesInMultiByteString, PCWCH UnicodeString, ULONG BytesInUnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeToMultiByteN(
    dst: GuestPtr<u8>,
    dst_bytes: u32,
    written: GuestPtr<u32>,
    src: GuestPtr<u16>,
    src_bytes: u32,
) -> NtStatus {
    answer(written, to_ansi(dst, dst_bytes as usize, src, src_bytes, |c| c));
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlUpcaseUnicodeToMultiByteN(PCHAR MultiByteString, ULONG MaxBytesInMultiByteString,
/// PULONG BytesInMultiByteString, PCWCH UnicodeString, ULONG BytesInUnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpcaseUnicodeToMultiByteN(
    dst: GuestPtr<u8>,
    dst_bytes: u32,
    written: GuestPtr<u32>,
    src: GuestPtr<u16>,
    src_bytes: u32,
) -> NtStatus {
    answer(written, to_ansi(dst, dst_bytes as usize, src, src_bytes, case::upcase));
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlUnicodeToMultiByteSize(PULONG BytesInMultiByteString, PCWCH UnicodeString,
/// ULONG BytesInUnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeToMultiByteSize(size: GuestPtr<u32>, src: GuestPtr<u16>, src_bytes: u32) -> NtStatus {
    size.write(if utf8_ansi() { utf8_bytes(units(src, src_bytes)) as u32 } else { src_bytes / 2 });
    NtStatus::SUCCESS
}

/// The bytes of the units of `s` and a terminator.
fn ansi_to_unicode_size(s: AnsiString) -> u32 {
    let units = if utf8_ansi() { utf8_units(ansi(s).iter()) } else { s.length.into() };
    (units as u32 + 1) * 2
}

/// The ANSI bytes of `s` and a terminator.
fn unicode_to_ansi_size(s: UnicodeString) -> u32 {
    let bytes = if utf8_ansi() { utf8_bytes(us_units(s)) } else { usize::from(s.length) / 2 };
    bytes as u32 + 1
}

/// `ULONG RtlAnsiStringToUnicodeSize(PCANSI_STRING AnsiString)`: bytes
/// including the terminator.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAnsiStringToUnicodeSize(s: GuestPtr<AnsiString>) -> u32 {
    ansi_to_unicode_size(s.read())
}

/// `ULONG RtlxAnsiStringToUnicodeSize(PCANSI_STRING AnsiString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlxAnsiStringToUnicodeSize(s: GuestPtr<AnsiString>) -> u32 {
    RtlAnsiStringToUnicodeSize(s)
}

/// `ULONG RtlUnicodeStringToAnsiSize(PCUNICODE_STRING UnicodeString)`: bytes
/// including the terminator.
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeStringToAnsiSize(s: GuestPtr<UnicodeString>) -> u32 {
    unicode_to_ansi_size(s.read())
}

/// `ULONG RtlxUnicodeStringToAnsiSize(PCUNICODE_STRING UnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlxUnicodeStringToAnsiSize(s: GuestPtr<UnicodeString>) -> u32 {
    RtlUnicodeStringToAnsiSize(s)
}

/// `NTSTATUS RtlAnsiStringToUnicodeString(PUNICODE_STRING DestinationString,
/// PCANSI_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAnsiStringToUnicodeString(
    dst: GuestPtr<UnicodeString>,
    src: GuestPtr<AnsiString>,
    alloc: u8,
) -> NtStatus {
    ansi_to_unicode(dst, src.read(), alloc != 0)
}

/// `RtlAnsiStringToUnicodeString` for a source that was read.
pub(crate) fn ansi_to_unicode(dst: GuestPtr<UnicodeString>, s: AnsiString, alloc: bool) -> NtStatus {
    let Ok(total) = u16::try_from(ansi_to_unicode_size(s)) else { return NtStatus::INVALID_PARAMETER_2 };
    // `total` is even, so the length counts whole units. The text may be another one by now.
    let write = |out: GuestPtr<u16>| {
        let n = from_ansi(out, usize::from(total) / 2 - 1, s.buffer(), s.length.into());
        out.add(n).write(0);
        2 * n as u16
    };
    into_string(dst, total, alloc, write)
}

/// Answer the text that `write` makes, whose bytes it says and which has at most `total` with its
/// terminator, in a new buffer or in the string's own.
fn into_string(
    dst: GuestPtr<UnicodeString>,
    total: u16,
    alloc: bool,
    write: impl FnOnce(GuestPtr<u16>) -> u16,
) -> NtStatus {
    if alloc {
        return code(in_new_buffer(dst, total.into(), total, Meanwhile::Length, write));
    }
    let d = dst.read();
    if total > d.maximum_length {
        set(dst, UnicodeString { length: total - 2, ..d });
        return NtStatus::BUFFER_OVERFLOW;
    }
    set(dst, UnicodeString { length: write(d.buffer()), ..d });
    NtStatus::SUCCESS
}

fn unicode_to_ansi_string(dst: GuestPtr<AnsiString>, s: UnicodeString, alloc: u8, f: fn(u16) -> u16) -> NtStatus {
    let Ok(total) = u16::try_from(unicode_to_ansi_size(s)) else { return NtStatus::INVALID_PARAMETER_2 };
    let write = |out: GuestPtr<u8>, room: u16| {
        let n = to_ansi(out, room.into(), s.buffer(), s.length.into(), f);
        out.add(n).write(0);
        n as u16
    };
    if alloc != 0 {
        return code(in_new_buffer(dst, total.into(), total, Meanwhile::Length, |out| write(out, total - 1)));
    }
    let d = dst.read();
    let Some(room) = d.maximum_length.checked_sub(1) else { return NtStatus::BUFFER_OVERFLOW };
    let length = write(d.buffer(), room.min(total - 1));
    set(dst, AnsiString { length, ..d });
    if d.maximum_length < total { NtStatus::BUFFER_OVERFLOW } else { NtStatus::SUCCESS }
}

/// `NTSTATUS RtlUnicodeStringToAnsiString(PANSI_STRING DestinationString,
/// PCUNICODE_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeStringToAnsiString(
    dst: GuestPtr<AnsiString>,
    src: GuestPtr<UnicodeString>,
    alloc: u8,
) -> NtStatus {
    unicode_to_ansi_string(dst, src.read(), alloc, |c| c)
}

/// `NTSTATUS RtlUpcaseUnicodeStringToAnsiString(PANSI_STRING DestinationString,
/// PCUNICODE_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpcaseUnicodeStringToAnsiString(
    dst: GuestPtr<AnsiString>,
    src: GuestPtr<UnicodeString>,
    alloc: u8,
) -> NtStatus {
    unicode_to_ansi_string(dst, src.read(), alloc, case::upcase)
}

/// `WCHAR RtlAnsiCharToUnicodeChar(PUCHAR *SourceCharacter)`: converts one
/// character and advances the pointer (1252 is single-byte), which stays at one
/// that cannot be read (run A46).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAnsiCharToUnicodeChar(src: GuestPtr<GuestPtr<u8>>) -> u16 {
    let at = src.read();
    let byte = at.read_once();
    src.write(at.add(1));
    cp1252::to_unicode(byte)
}

/// `NTSTATUS RtlUTF8ToUnicodeN(PWSTR UnicodeStringDestination, ULONG UnicodeStringMaxByteCount,
/// PULONG UnicodeStringActualByteCount, PCCH UTF8StringSource, ULONG UTF8StringByteCount)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUTF8ToUnicodeN(
    dst: GuestPtr<u16>,
    dst_bytes: u32,
    actual: GuestPtr<u32>,
    src: GuestPtr<u8>,
    src_bytes: u32,
) -> NtStatus {
    if src.is_null() {
        return INVALID_PARAMETER_4;
    }
    if actual.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    let input = source(src, src_bytes);
    let c = if dst.is_null() {
        utf8::to_utf16(input, None, |_, _| {})
    } else {
        utf8::to_utf16(input, Some(dst_bytes as usize / 2), |i, u| dst.add(i).write(u))
    };
    actual.write((2 * c.units) as u32);
    c.status
}

/// `NTSTATUS RtlUnicodeToUTF8N(PCHAR UTF8StringDestination, ULONG UTF8StringMaxByteCount,
/// PULONG UTF8StringActualByteCount, PCWCH UnicodeStringSource, ULONG UnicodeStringByteCount)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeToUTF8N(
    dst: GuestPtr<u8>,
    dst_bytes: u32,
    actual: GuestPtr<u32>,
    src: GuestPtr<u16>,
    src_bytes: u32,
) -> NtStatus {
    if src.is_null() {
        return INVALID_PARAMETER_4;
    }
    if actual.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    let input = units(src, src_bytes);
    let c = if dst.is_null() {
        utf8::to_utf8(input, None, |_, _| {})
    } else {
        utf8::to_utf8(input, Some(dst_bytes as usize), |i, b| dst.add(i).write(b))
    };
    actual.write(c.units as u32);
    c.status
}

/// `NTSTATUS RtlUTF8StringToUnicodeString(PUNICODE_STRING DestinationString,
/// PCUTF8_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUTF8StringToUnicodeString(
    dst: GuestPtr<UnicodeString>,
    src: GuestPtr<AnsiString>,
    alloc: u8,
) -> NtStatus {
    let input = ansi(src.read()).iter();
    let room = utf8_units(input.clone());
    let Ok(total) = u16::try_from(2 * room + 2) else { return NtStatus::INVALID_PARAMETER_2 };
    let mut status = NtStatus::SUCCESS;
    let write = |out: GuestPtr<u16>| {
        // No more than were counted, should the text have grown.
        let c = utf8::to_utf16(input, Some(room), |i, u| out.add(i).write(u));
        out.add(c.units).write(0);
        status = c.status;
        2 * c.units as u16
    };
    counted_string(dst, total, alloc, write).err().unwrap_or(status)
}

/// `NTSTATUS RtlUnicodeStringToUTF8String(PUTF8_STRING DestinationString,
/// PCUNICODE_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeStringToUTF8String(
    dst: GuestPtr<AnsiString>,
    src: GuestPtr<UnicodeString>,
    alloc: u8,
) -> NtStatus {
    let input = us_units(src.read());
    let room = utf8_bytes(input.clone());
    let Ok(total) = u16::try_from(room + 1) else { return NtStatus::INVALID_PARAMETER_2 };
    let mut status = NtStatus::SUCCESS;
    let write = |out: GuestPtr<u8>| {
        // As above.
        let c = utf8::to_utf8(input, Some(room), |i, b| out.add(i).write(b));
        out.add(c.units).write(0);
        status = c.status;
        c.units as u16
    };
    counted_string(dst, total, alloc, write).err().unwrap_or(status)
}

/// Answer the text that `write` makes, of at most `total` bytes with its terminator, in a new
/// buffer, or in the string's own if that has room for them.
fn counted_string<S: Counted>(
    dst: GuestPtr<S>,
    total: u16,
    alloc: u8,
    write: impl FnOnce(GuestPtr<S::Unit>) -> u16,
) -> Result<(), NtStatus> {
    if alloc != 0 {
        return in_new_buffer(dst, total.into(), total, Meanwhile::Same, write);
    }
    let d = dst.read();
    let (_, max) = d.lengths();
    if max < total {
        return Err(NtStatus::BUFFER_OVERFLOW);
    }
    set(dst, S::of(write(d.buffer()), max, d.buffer()));
    Ok(())
}
