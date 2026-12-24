//! Conversions between UTF-16 and the ANSI code page (1252, D48, or UTF-8
//! when the process manifest's `activeCodePage` selects it, D314) or UTF-8,
//! and from the OEM code page (437, as kernelbase's GetOEMCP; M9 Task 40,
//! D664 item 4).

use nt_types::NtStatus;
use nt_types::abi::{AnsiString, BuffPtr, UnicodeString};
use rtl::{case, console, cp437, cp1252, utf8};

use crate::ptr::{self, GuestPtr, GuestSlice, read_u8, write_u32};
use crate::strings::{self, set, units, us_units};
use nt_types::Ptr;

/// `STATUS_INVALID_PARAMETER_2` and `_4`.
const INVALID_PARAMETER_2: u32 = 0xC000_00F0;
const INVALID_PARAMETER_4: u32 = 0xC000_00F2;

/// The `n` bytes at the program's `src`, each read when it is reached: no
/// Rust reference covers the source while the destination, which may
/// overlap it, is written (D683). A bad pointer faults in the caller at the
/// byte read, as before (D14).
fn source(src: u64, n: usize) -> impl ExactSizeIterator<Item = u8> + Clone {
    GuestSlice::new(GuestPtr::new(src), n).iter()
}

fn opt_write_u32(p: u64, v: u32) {
    if p != 0 {
        write_u32(p, v);
    }
}

/// `NTSTATUS RtlMultiByteToUnicodeN(PWCH UnicodeString, ULONG MaxBytesInUnicodeString,
/// PULONG BytesInUnicodeString, const CHAR *MultiByteString, ULONG BytesInMultiByteString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlMultiByteToUnicodeN(dst: Ptr, dst_bytes: u32, written: Ptr, src: Ptr, src_bytes: u32) -> u32 {
    let dst = nt_types::wide(dst);
    let written = nt_types::wide(written);
    let src = nt_types::wide(src);
    let out = GuestPtr::<u16>::new(dst);
    if crate::actctx::utf8_ansi() {
        let r =
            utf8::to_utf16(source(src, src_bytes as usize), Some(dst_bytes as usize / 2), |i, u| out.add(i).write(u));
        opt_write_u32(written, (2 * r.units) as u32);
        return NtStatus::SUCCESS.to_raw();
    }
    let n = (src_bytes as usize).min(dst_bytes as usize / 2);
    let from = GuestPtr::<u8>::new(src);
    for i in 0..n {
        out.add(i).write(cp1252::to_unicode(from.add(i).read()));
    }
    opt_write_u32(written, (2 * n) as u32);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlConsoleMultiByteToUnicodeN(PWCH UnicodeString, ULONG UnicodeSize,
/// PULONG ResultSize, PCSTR MbString, ULONG MbSize, PULONG Unknown)` (D664):
/// the ANSI code page as `RtlMultiByteToUnicodeN`, whole units, always
/// `STATUS_SUCCESS`; the sixth argument (required) says whether a converted
/// byte is below 0x20. The caller's pointers are touched directly, so a bad
/// one faults in the caller, as on Windows.
#[unsafe(no_mangle)]
pub extern "system" fn RtlConsoleMultiByteToUnicodeN(
    dst: Ptr,
    dst_bytes: u32,
    written: Ptr,
    src: Ptr,
    src_bytes: u32,
    control: Ptr,
) -> u32 {
    let dst = nt_types::wide(dst);
    let written = nt_types::wide(written);
    let src = nt_types::wide(src);
    let control = nt_types::wide(control);
    struct Guest {
        dst: GuestPtr<u16>,
        written: u64,
        control: u64,
    }
    impl console::Out for Guest {
        fn flag(&mut self, v: u32) {
            write_u32(self.control, v);
        }
        fn result(&mut self, bytes: u32) {
            write_u32(self.written, bytes);
        }
        fn unit(&mut self, i: usize, u: u16) {
            self.dst.add(i).write(u);
        }
    }
    let mut out = Guest { dst: GuestPtr::new(dst), written, control };
    console::multi_byte_to_unicode(
        source(src, src_bytes as usize),
        dst_bytes,
        written != 0,
        crate::actctx::utf8_ansi(),
        &mut out,
    );
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlOemToUnicodeN(PWCH UnicodeString, ULONG MaxBytesInUnicodeString,
/// PULONG BytesInUnicodeString, PCCH OemString, ULONG BytesInOemString)`:
/// code page 437; what fits in whole units, and `STATUS_BUFFER_OVERFLOW`
/// when not all of it does (native run 46888626043's `oem` lines, D664
/// item 4).
#[unsafe(no_mangle)]
pub extern "system" fn RtlOemToUnicodeN(dst: Ptr, dst_bytes: u32, written: Ptr, src: Ptr, src_bytes: u32) -> u32 {
    let dst = nt_types::wide(dst);
    let written = nt_types::wide(written);
    let src = nt_types::wide(src);
    let n = (src_bytes as usize).min(dst_bytes as usize / 2);
    let (from, out) = (GuestPtr::<u8>::new(src), GuestPtr::<u16>::new(dst));
    for i in 0..n {
        out.add(i).write(cp437::to_unicode(from.add(i).read()));
    }
    opt_write_u32(written, (2 * n) as u32);
    if n < src_bytes as usize { NtStatus::BUFFER_OVERFLOW.to_raw() } else { NtStatus::SUCCESS.to_raw() }
}

/// `NTSTATUS RtlMultiByteToUnicodeSize(PULONG BytesInUnicodeString,
/// const CHAR *MultiByteString, ULONG BytesInMultiByteString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlMultiByteToUnicodeSize(size: Ptr, src: Ptr, src_bytes: u32) -> u32 {
    let size = nt_types::wide(size);
    let src = nt_types::wide(src);
    if crate::actctx::utf8_ansi() {
        write_u32(size, (2 * utf8_units(src, src_bytes as usize)) as u32);
        return NtStatus::SUCCESS.to_raw();
    }
    write_u32(size, src_bytes.wrapping_mul(2));
    NtStatus::SUCCESS.to_raw()
}

/// UTF-16 units the UTF-8 bytes at `src` decode to.
fn utf8_units(src: u64, n: usize) -> usize {
    utf8::to_utf16(source(src, n), None, |_, _| {}).units
}

/// UTF-8 bytes the UTF-16 units at `src` encode to.
fn utf8_bytes(src: u64, n: usize) -> usize {
    utf8::to_utf8(units(src, n), None, |_, _| {}).units
}

fn to_ansi(dst: u64, dst_bytes: u32, written: u64, src: u64, src_bytes: u32, f: fn(u16) -> u16) -> u32 {
    let out = GuestPtr::<u8>::new(dst);
    if crate::actctx::utf8_ansi() {
        let chars = units(src, src_bytes as usize / 2).map(f);
        let r = utf8::to_utf8(chars, Some(dst_bytes as usize), |i, b| out.add(i).write(b));
        opt_write_u32(written, r.units as u32);
        return NtStatus::SUCCESS.to_raw();
    }
    let n = (src_bytes as usize / 2).min(dst_bytes as usize);
    let from = GuestPtr::<u16>::new(src);
    for i in 0..n {
        let c = f(from.add(i).read());
        out.add(i).write(cp1252::from_unicode(c).unwrap_or(cp1252::DEFAULT_CHAR));
    }
    opt_write_u32(written, n as u32);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlUnicodeToMultiByteN(PCHAR MultiByteString, ULONG MaxBytesInMultiByteString,
/// PULONG BytesInMultiByteString, PCWCH UnicodeString, ULONG BytesInUnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeToMultiByteN(dst: Ptr, dst_bytes: u32, written: Ptr, src: Ptr, src_bytes: u32) -> u32 {
    let dst = nt_types::wide(dst);
    let written = nt_types::wide(written);
    let src = nt_types::wide(src);
    to_ansi(dst, dst_bytes, written, src, src_bytes, |c| c)
}

/// `NTSTATUS RtlUpcaseUnicodeToMultiByteN(PCHAR MultiByteString, ULONG MaxBytesInMultiByteString,
/// PULONG BytesInMultiByteString, PCWCH UnicodeString, ULONG BytesInUnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpcaseUnicodeToMultiByteN(
    dst: Ptr,
    dst_bytes: u32,
    written: Ptr,
    src: Ptr,
    src_bytes: u32,
) -> u32 {
    let dst = nt_types::wide(dst);
    let written = nt_types::wide(written);
    let src = nt_types::wide(src);
    to_ansi(dst, dst_bytes, written, src, src_bytes, case::upcase)
}

/// `NTSTATUS RtlUnicodeToMultiByteSize(PULONG BytesInMultiByteString, PCWCH UnicodeString,
/// ULONG BytesInUnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeToMultiByteSize(size: Ptr, src: Ptr, src_bytes: u32) -> u32 {
    let size = nt_types::wide(size);
    let src = nt_types::wide(src);
    if crate::actctx::utf8_ansi() {
        write_u32(size, utf8_bytes(src, src_bytes as usize / 2) as u32);
        return NtStatus::SUCCESS.to_raw();
    }
    write_u32(size, src_bytes / 2);
    NtStatus::SUCCESS.to_raw()
}

/// `ULONG RtlAnsiStringToUnicodeSize(PCANSI_STRING AnsiString)`: bytes
/// including the terminator.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAnsiStringToUnicodeSize(s: Ptr) -> u32 {
    let s = GuestPtr::<AnsiString>::new(nt_types::wide(s));
    let a = s.read();
    if crate::actctx::utf8_ansi() {
        return (utf8_units(a.buffer.addr(), a.length as usize) as u32 + 1) * 2;
    }
    (a.length as u32 + 1) * 2
}

/// `ULONG RtlxAnsiStringToUnicodeSize(PCANSI_STRING AnsiString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlxAnsiStringToUnicodeSize(s: Ptr) -> u32 {
    let s = GuestPtr::<AnsiString>::new(nt_types::wide(s));
    RtlAnsiStringToUnicodeSize(nt_types::narrow(s.addr()))
}

/// `ULONG RtlUnicodeStringToAnsiSize(PCUNICODE_STRING UnicodeString)`: bytes
/// including the terminator.
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeStringToAnsiSize(s: Ptr) -> u32 {
    let s = GuestPtr::<UnicodeString>::new(nt_types::wide(s));
    let u = s.read();
    if crate::actctx::utf8_ansi() {
        return utf8_bytes(u.buffer.addr(), u.length as usize / 2) as u32 + 1;
    }
    u.length as u32 / 2 + 1
}

/// `ULONG RtlxUnicodeStringToAnsiSize(PCUNICODE_STRING UnicodeString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlxUnicodeStringToAnsiSize(s: Ptr) -> u32 {
    let s = GuestPtr::<UnicodeString>::new(nt_types::wide(s));
    RtlUnicodeStringToAnsiSize(s.arg())
}

/// `NTSTATUS RtlAnsiStringToUnicodeString(PUNICODE_STRING DestinationString,
/// PCANSI_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAnsiStringToUnicodeString(dst: Ptr, src: Ptr, alloc: u8) -> u32 {
    let dst = GuestPtr::<UnicodeString>::new(nt_types::wide(dst));
    let src = GuestPtr::<AnsiString>::new(nt_types::wide(src));
    let s = src.read();
    let total = RtlAnsiStringToUnicodeSize(nt_types::narrow(src.addr()));
    if total > 0xFFFF {
        return INVALID_PARAMETER_2;
    }
    let mut d = dst.read();
    d.length = (total - 2) as u16;
    if alloc != 0 {
        d.maximum_length = total as u16;
        let Some(b) = strings::caller_buffer(total as u64) else { return NtStatus::NO_MEMORY.to_raw() };
        d.buffer = BuffPtr::new(b);
    } else if total > d.maximum_length as u32 {
        set(dst, d);
        return NtStatus::BUFFER_OVERFLOW.to_raw();
    }
    RtlMultiByteToUnicodeN(
        nt_types::narrow(d.buffer.addr()),
        d.length as u32,
        0,
        nt_types::narrow(s.buffer.addr()),
        s.length as u32,
    );
    // `total` is even, so `Length` counts whole units.
    GuestPtr::from(d.buffer.add(d.length as usize / 2)).write(0);
    set(dst, d);
    NtStatus::SUCCESS.to_raw()
}

fn unicode_to_ansi_string(
    dst: GuestPtr<AnsiString>,
    src: GuestPtr<UnicodeString>,
    alloc: u8,
    f: fn(u16) -> u16,
) -> u32 {
    let s = src.read();
    let total = RtlUnicodeStringToAnsiSize(src.arg());
    if total > 0xFFFF {
        return INVALID_PARAMETER_2;
    }
    let mut d = dst.read();
    let mut status = NtStatus::SUCCESS;
    d.length = (total - 1) as u16;
    if alloc != 0 {
        d.maximum_length = total as u16;
        let Some(b) = strings::caller_buffer(total as u64) else { return NtStatus::NO_MEMORY.to_raw() };
        d.buffer = BuffPtr::new(b);
    } else if (d.maximum_length as u32) < total {
        if d.maximum_length == 0 {
            return NtStatus::BUFFER_OVERFLOW.to_raw();
        }
        d.length = d.maximum_length - 1;
        status = NtStatus::BUFFER_OVERFLOW;
    }
    to_ansi(d.buffer.addr(), d.length as u32, 0, s.buffer.addr(), s.length as u32, f);
    GuestPtr::from(d.buffer.add(d.length as usize)).write(0);
    set(dst, d);
    status.to_raw()
}

/// `NTSTATUS RtlUnicodeStringToAnsiString(PANSI_STRING DestinationString,
/// PCUNICODE_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeStringToAnsiString(dst: Ptr, src: Ptr, alloc: u8) -> u32 {
    let dst = GuestPtr::<AnsiString>::new(nt_types::wide(dst));
    let src = GuestPtr::<UnicodeString>::new(nt_types::wide(src));
    unicode_to_ansi_string(dst, src, alloc, |c| c)
}

/// `NTSTATUS RtlUpcaseUnicodeStringToAnsiString(PANSI_STRING DestinationString,
/// PCUNICODE_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpcaseUnicodeStringToAnsiString(dst: Ptr, src: Ptr, alloc: u8) -> u32 {
    let dst = GuestPtr::<AnsiString>::new(nt_types::wide(dst));
    let src = GuestPtr::<UnicodeString>::new(nt_types::wide(src));
    unicode_to_ansi_string(dst, src, alloc, case::upcase)
}

/// `WCHAR RtlAnsiCharToUnicodeChar(PUCHAR *SourceCharacter)`: converts one
/// character and advances the pointer (1252 is single-byte).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAnsiCharToUnicodeChar(src: Ptr) -> u16 {
    let src = nt_types::wide(src);
    let p = ptr::read_ptr(src);
    ptr::write_ptr(src, p + 1);
    cp1252::to_unicode(read_u8(p))
}

/// `NTSTATUS RtlUTF8ToUnicodeN(PWSTR UnicodeStringDestination, ULONG UnicodeStringMaxByteCount,
/// PULONG UnicodeStringActualByteCount, PCCH UTF8StringSource, ULONG UTF8StringByteCount)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUTF8ToUnicodeN(dst: Ptr, dst_bytes: u32, actual: Ptr, src: Ptr, src_bytes: u32) -> u32 {
    let dst = nt_types::wide(dst);
    let actual = nt_types::wide(actual);
    let src = nt_types::wide(src);
    if src == 0 {
        return INVALID_PARAMETER_4;
    }
    if actual == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let input = source(src, src_bytes as usize);
    let c = if dst == 0 {
        utf8::to_utf16(input, None, |_, _| {})
    } else {
        let out = GuestPtr::<u16>::new(dst);
        utf8::to_utf16(input, Some(dst_bytes as usize / 2), |i, u| out.add(i).write(u))
    };
    write_u32(actual, (2 * c.units) as u32);
    c.status.to_raw()
}

/// `NTSTATUS RtlUnicodeToUTF8N(PCHAR UTF8StringDestination, ULONG UTF8StringMaxByteCount,
/// PULONG UTF8StringActualByteCount, PCWCH UnicodeStringSource, ULONG UnicodeStringByteCount)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeToUTF8N(dst: Ptr, dst_bytes: u32, actual: Ptr, src: Ptr, src_bytes: u32) -> u32 {
    let dst = nt_types::wide(dst);
    let actual = nt_types::wide(actual);
    let src = nt_types::wide(src);
    if src == 0 {
        return INVALID_PARAMETER_4;
    }
    if actual == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let input = units(src, src_bytes as usize / 2);
    let c = if dst == 0 {
        utf8::to_utf8(input, None, |_, _| {})
    } else {
        let out = GuestPtr::<u8>::new(dst);
        utf8::to_utf8(input, Some(dst_bytes as usize), |i, b| out.add(i).write(b))
    };
    write_u32(actual, c.units as u32);
    c.status.to_raw()
}

/// `NTSTATUS RtlUTF8StringToUnicodeString(PUNICODE_STRING DestinationString,
/// PCUTF8_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUTF8StringToUnicodeString(dst: Ptr, src: Ptr, alloc: u8) -> u32 {
    let dst = GuestPtr::<UnicodeString>::new(nt_types::wide(dst));
    let src = GuestPtr::<AnsiString>::new(nt_types::wide(src));
    let s = src.read();
    let input = source(s.buffer.addr(), s.length as usize);
    let total = 2 * utf8::to_utf16(input.clone(), None, |_, _| {}).units + 2;
    if total > 0xFFFF {
        return INVALID_PARAMETER_2;
    }
    let mut d = dst.read();
    if alloc != 0 {
        let Some(b) = strings::caller_buffer(total as u64) else { return NtStatus::NO_MEMORY.to_raw() };
        d = UnicodeString { length: 0, maximum_length: total as u16, buffer: BuffPtr::new(b) };
    } else if (d.maximum_length as usize) < total {
        return NtStatus::BUFFER_OVERFLOW.to_raw();
    }
    let out = GuestPtr::from(d.buffer);
    let c = utf8::to_utf16(input, None, |i, u| out.add(i).write(u));
    d.length = (2 * c.units) as u16;
    out.add(d.length as usize / 2).write(0);
    set(dst, d);
    c.status.to_raw()
}

/// `NTSTATUS RtlUnicodeStringToUTF8String(PUTF8_STRING DestinationString,
/// PCUNICODE_STRING SourceString, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeStringToUTF8String(dst: Ptr, src: Ptr, alloc: u8) -> u32 {
    let dst = GuestPtr::<AnsiString>::new(nt_types::wide(dst));
    let src = GuestPtr::<UnicodeString>::new(nt_types::wide(src));
    let s = src.read();
    let total = utf8::to_utf8(us_units(s), None, |_, _| {}).units + 1;
    if total > 0xFFFF {
        return INVALID_PARAMETER_2;
    }
    let mut d = dst.read();
    if alloc != 0 {
        let Some(b) = strings::caller_buffer(total as u64) else { return NtStatus::NO_MEMORY.to_raw() };
        d = AnsiString { length: 0, maximum_length: total as u16, buffer: BuffPtr::new(b) };
    } else if (d.maximum_length as usize) < total {
        return NtStatus::BUFFER_OVERFLOW.to_raw();
    }
    let out = GuestPtr::from(d.buffer);
    let c = utf8::to_utf8(us_units(s), None, |i, b| out.add(i).write(b));
    d.length = c.units as u16;
    out.add(d.length as usize).write(0);
    set(dst, d);
    c.status.to_raw()
}
