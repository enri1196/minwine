//! Memory helpers, integer conversions, and error and status values.

use nt_types::NtStatus;
use nt_types::layout::teb;
use rtl::number;

use crate::ptr::{self, read_u8, read_u32, write_u8, write_u16, write_u32};
use crate::strings::{get, set, units};

// ------------------------------------------------------------ memory

/// `SIZE_T RtlCompareMemory(const VOID *Source1, const VOID *Source2, SIZE_T Length)`:
/// the number of leading bytes that match.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareMemory(a: u64, b: u64, len: u64) -> u64 {
    (0..len).find(|&i| read_u8(a + i) != read_u8(b + i)).unwrap_or(len)
}

/// `SIZE_T RtlCompareMemoryUlong(PVOID Source, SIZE_T Length, ULONG Pattern)`: the
/// number of leading bytes, in whole `ULONG`s, that match the pattern.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareMemoryUlong(src: u64, len: u64, pattern: u32) -> u64 {
    let n = len / 4;
    4 * (0..n).find(|&i| read_u32(src + 4 * i) != pattern).unwrap_or(n)
}

/// `VOID RtlCopyMemory(VOID *Destination, const VOID *Source, SIZE_T Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyMemory(dst: u64, src: u64, len: u64) {
    ptr::copy(dst, src, len)
}

/// `VOID RtlMoveMemory(VOID *Destination, const VOID *Source, SIZE_T Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlMoveMemory(dst: u64, src: u64, len: u64) {
    ptr::copy(dst, src, len)
}

/// `VOID RtlFillMemory(VOID *Destination, SIZE_T Length, UCHAR Fill)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFillMemory(dst: u64, len: u64, fill: u8) {
    ptr::fill(dst, len, fill)
}

/// `VOID RtlZeroMemory(VOID *Destination, SIZE_T Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlZeroMemory(dst: u64, len: u64) {
    ptr::fill(dst, len, 0)
}

/// `BOOLEAN RtlIsZeroMemory(PVOID Buffer, SIZE_T Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsZeroMemory(buf: u64, len: u64) -> u8 {
    (0..len).all(|i| read_u8(buf + i) == 0) as u8
}

// ------------------------------------------------------------ integers

/// `NTSTATUS RtlCharToInteger(PCSZ String, ULONG Base, PULONG Value)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCharToInteger(s: u64, base: u32, value: u64) -> u32 {
    let bytes = ptr::bytes(s, ptr::strlen(s));
    match number::parse(bytes.iter().map(|&b| b as u16), base) {
        Ok(_) if value == 0 => NtStatus::ACCESS_VIOLATION.to_raw(),
        Ok(v) => {
            write_u32(value, v);
            NtStatus::SUCCESS.to_raw()
        }
        Err(e) => e.to_raw(),
    }
}

/// `NTSTATUS RtlUnicodeStringToInteger(PCUNICODE_STRING String, ULONG Base, PULONG Value)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeStringToInteger(s: u64, base: u32, value: u64) -> u32 {
    let st = get(s);
    match number::parse(units(st.buf, st.len as usize / 2), base) {
        Ok(_) if value == 0 => NtStatus::ACCESS_VIOLATION.to_raw(),
        Ok(v) => {
            write_u32(value, v);
            NtStatus::SUCCESS.to_raw()
        }
        Err(e) => e.to_raw(),
    }
}

/// Write the digits of `value` to a `CHAR` buffer of `length` bytes, with a
/// terminator if there is room.
fn to_chars(value: u64, base: u32, length: i32, out: u64) -> u32 {
    let mut buf = [0u8; 64];
    let digits = match number::format(value, base, &mut buf) {
        Ok(d) => d,
        Err(e) => return e.to_raw(),
    };
    let n = digits.len() as i64;
    if n > length as i64 {
        return NtStatus::BUFFER_OVERFLOW.to_raw();
    }
    if out == 0 {
        return NtStatus::ACCESS_VIOLATION.to_raw();
    }
    for (i, &d) in digits.iter().enumerate() {
        write_u8(out + i as u64, d);
    }
    if n < length as i64 {
        write_u8(out + n as u64, 0);
    }
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlIntegerToChar(ULONG Value, ULONG Base, LONG OutputLength, PCHAR String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIntegerToChar(value: u32, base: u32, length: i32, out: u64) -> u32 {
    to_chars(value as u64, base, length, out)
}

/// `NTSTATUS RtlLargeIntegerToChar(const LARGE_INTEGER *Value, ULONG Base,
/// LONG OutputLength, PCHAR String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLargeIntegerToChar(value: u64, base: u32, length: i32, out: u64) -> u32 {
    to_chars(ptr::read_u64(value), base, length, out)
}

/// Write the digits of `value` into a `UNICODE_STRING`.
fn to_unicode_string(value: u64, base: u32, s: u64) -> u32 {
    let mut buf = [0u8; 64];
    let digits = match number::format(value, base, &mut buf) {
        Ok(d) => d,
        Err(e) => return e.to_raw(),
    };
    let mut st = get(s);
    st.len = 2 * digits.len() as u16;
    if st.len >= st.max {
        set(s, st);
        return NtStatus::BUFFER_OVERFLOW.to_raw();
    }
    for (i, &d) in digits.iter().enumerate() {
        write_u16(st.buf + 2 * i as u64, d as u16);
    }
    write_u16(st.buf + st.len as u64, 0);
    set(s, st);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlIntegerToUnicodeString(ULONG Value, ULONG Base, PUNICODE_STRING String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIntegerToUnicodeString(value: u32, base: u32, s: u64) -> u32 {
    to_unicode_string(value as u64, base, s)
}

/// `NTSTATUS RtlInt64ToUnicodeString(ULONGLONG Value, ULONG Base, PUNICODE_STRING String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInt64ToUnicodeString(value: u64, base: u32, s: u64) -> u32 {
    to_unicode_string(value, base, s)
}

// ------------------------------------------------------------ errors

fn teb_field(offset: usize) -> u64 {
    ptr::teb() + offset as u64
}

/// `ULONG RtlNtStatusToDosError(NTSTATUS Status)`: also records the status
/// as the thread's last status.
#[unsafe(no_mangle)]
pub extern "system" fn RtlNtStatusToDosError(status: u32) -> u32 {
    write_u32(teb_field(teb::LAST_STATUS_VALUE), status);
    rtl::error::dos_error(status)
}

/// `ULONG RtlNtStatusToDosErrorNoTeb(NTSTATUS StatusCode)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlNtStatusToDosErrorNoTeb(status: u32) -> u32 {
    rtl::error::dos_error(status)
}

/// `DWORD RtlGetLastWin32Error(void)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetLastWin32Error() -> u32 {
    read_u32(teb_field(teb::LAST_ERROR_VALUE))
}

/// `VOID RtlSetLastWin32Error(DWORD Error)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetLastWin32Error(error: u32) {
    write_u32(teb_field(teb::LAST_ERROR_VALUE), error)
}

/// `VOID RtlRestoreLastWin32Error(DWORD Error)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRestoreLastWin32Error(error: u32) {
    RtlSetLastWin32Error(error)
}

/// `NTSTATUS RtlGetLastNtStatus(void)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetLastNtStatus() -> u32 {
    read_u32(teb_field(teb::LAST_STATUS_VALUE))
}

/// `VOID RtlSetLastWin32ErrorAndNtStatusFromNtStatus(NTSTATUS Status)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetLastWin32ErrorAndNtStatusFromNtStatus(status: u32) {
    RtlSetLastWin32Error(RtlNtStatusToDosError(status))
}
