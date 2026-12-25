//! Memory helpers, integer conversions, and error and status values.

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{ClientId, Luid, Teb, UnicodeString};
use rtl::number;

use crate::ptr::{self, GuestPtr, GuestSlice, write_bytes, write_u32};
use crate::strings::{set, us_units};
use nt_types::Ptr;

// ------------------------------------------------------------ memory

/// `SIZE_T RtlCompareMemory(const VOID *Source1, const VOID *Source2, SIZE_T Length)`:
/// the number of leading bytes that match.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareMemory(a: Ptr, b: Ptr, len: Ptr) -> u64 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    let len = nt_types::wide(len);
    let (a, b) =
        (GuestSlice::<u8>::new(GuestPtr::new(a), len as usize), GuestSlice::new(GuestPtr::new(b), len as usize));
    a.iter().zip(b.iter()).position(|(x, y)| x != y).map_or(len, |i| i as u64)
}

/// `SIZE_T RtlCompareMemoryUlong(PVOID Source, SIZE_T Length, ULONG Pattern)`: the
/// number of leading bytes, in whole `ULONG`s, that match the pattern.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareMemoryUlong(src: Ptr, len: Ptr, pattern: u32) -> u64 {
    let src = nt_types::wide(src);
    let len = nt_types::wide(len);
    let n = len / 4;
    let ulongs = GuestSlice::<u32>::new(GuestPtr::new(src), n as usize);
    4 * ulongs.iter().position(|v| v != pattern).map_or(n, |i| i as u64)
}

/// `VOID RtlCopyMemory(VOID *Destination, const VOID *Source, SIZE_T Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyMemory(dst: Ptr, src: Ptr, len: Ptr) {
    ptr::copy(nt_types::wide(dst), nt_types::wide(src), nt_types::wide(len))
}

/// `VOID RtlMoveMemory(VOID *Destination, const VOID *Source, SIZE_T Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlMoveMemory(dst: Ptr, src: Ptr, len: Ptr) {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    let len = nt_types::wide(len);
    ptr::copy(dst, src, len)
}

/// `VOID RtlFillMemory(VOID *Destination, SIZE_T Length, UCHAR Fill)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFillMemory(dst: Ptr, len: Ptr, fill: u8) {
    let dst = nt_types::wide(dst);
    let len = nt_types::wide(len);
    ptr::fill(dst, len, fill)
}

/// `VOID RtlZeroMemory(VOID *Destination, SIZE_T Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlZeroMemory(dst: Ptr, len: Ptr) {
    let dst = nt_types::wide(dst);
    let len = nt_types::wide(len);
    ptr::fill(dst, len, 0)
}

/// `BOOLEAN RtlIsZeroMemory(PVOID Buffer, SIZE_T Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsZeroMemory(buf: Ptr, len: Ptr) -> u8 {
    let buf = nt_types::wide(buf);
    let len = nt_types::wide(len);
    GuestSlice::<u8>::new(GuestPtr::new(buf), len as usize).iter().all(|b| b == 0) as u8
}

// ------------------------------------------------------------ integers

/// `NTSTATUS RtlCharToInteger(PCSZ String, ULONG Base, PULONG Value)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCharToInteger(s: Ptr, base: u32, value: Ptr) -> u32 {
    let s = nt_types::wide(s);
    let value = nt_types::wide(value);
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
pub extern "system" fn RtlUnicodeStringToInteger(s: Ptr, base: u32, value: Ptr) -> u32 {
    let s = GuestPtr::<UnicodeString>::new(nt_types::wide(s));
    let value = nt_types::wide(value);
    match number::parse(us_units(s.read()), base) {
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
    let out = GuestPtr::<u8>::new(out);
    write_bytes(out, digits);
    if n < length as i64 {
        out.add(digits.len()).write(0);
    }
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlIntegerToChar(ULONG Value, ULONG Base, LONG OutputLength, PCHAR String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIntegerToChar(value: u32, base: u32, length: i32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    to_chars(value as u64, base, length, out)
}

/// `NTSTATUS RtlLargeIntegerToChar(const LARGE_INTEGER *Value, ULONG Base,
/// LONG OutputLength, PCHAR String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLargeIntegerToChar(value: Ptr, base: u32, length: i32, out: Ptr) -> u32 {
    let value = nt_types::wide(value);
    let out = nt_types::wide(out);
    to_chars(ptr::read_u64(value), base, length, out)
}

/// Write the digits of `value` into a `UNICODE_STRING`.
fn to_unicode_string(value: u64, base: u32, s: GuestPtr<UnicodeString>) -> u32 {
    let mut buf = [0u8; 64];
    let digits = match number::format(value, base, &mut buf) {
        Ok(d) => d,
        Err(e) => return e.to_raw(),
    };
    let mut st = s.read();
    st.length = 2 * digits.len() as u16;
    if st.length >= st.maximum_length {
        set(s, st);
        return NtStatus::BUFFER_OVERFLOW.to_raw();
    }
    let out = GuestPtr::from(st.buffer);
    for (i, &d) in digits.iter().enumerate() {
        out.add(i).write(d as u16);
    }
    out.add(digits.len()).write(0);
    set(s, st);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlIntegerToUnicodeString(ULONG Value, ULONG Base, PUNICODE_STRING String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIntegerToUnicodeString(value: u32, base: u32, s: Ptr) -> u32 {
    let s = GuestPtr::<UnicodeString>::new(nt_types::wide(s));
    to_unicode_string(value as u64, base, s)
}

/// `NTSTATUS RtlInt64ToUnicodeString(ULONGLONG Value, ULONG Base, PUNICODE_STRING String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInt64ToUnicodeString(value: u64, base: u32, s: Ptr) -> u32 {
    let s = GuestPtr::<UnicodeString>::new(nt_types::wide(s));
    to_unicode_string(value, base, s)
}

// ------------------------------------------------------------ errors

/// `TEB.LastErrorValue`.
fn last_error() -> GuestPtr<u32> {
    field!(ptr::this_teb(), Teb.last_error_value)
}

/// `TEB.LastStatusValue`.
fn last_status() -> GuestPtr<u32> {
    field!(ptr::this_teb(), Teb.last_status_value)
}

/// `ULONG RtlNtStatusToDosError(NTSTATUS Status)`: also records the status
/// as the thread's last status.
#[unsafe(no_mangle)]
pub extern "system" fn RtlNtStatusToDosError(status: u32) -> u32 {
    last_status().write(status);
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
    last_error().read()
}

/// `VOID RtlSetLastWin32Error(DWORD Error)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetLastWin32Error(error: u32) {
    last_error().write(error)
}

/// `VOID RtlRestoreLastWin32Error(DWORD Error)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRestoreLastWin32Error(error: u32) {
    RtlSetLastWin32Error(error)
}

/// `NTSTATUS RtlGetLastNtStatus(void)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetLastNtStatus() -> u32 {
    last_status().read()
}

/// `VOID RtlSetLastWin32ErrorAndNtStatusFromNtStatus(NTSTATUS Status)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetLastWin32ErrorAndNtStatusFromNtStatus(status: u32) {
    RtlSetLastWin32Error(RtlNtStatusToDosError(status))
}

// ------------------------------------------------------------ LUIDs

/// The low halves of this process's LUIDs, from 1.
static NEXT_LUID: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(1);

/// `NTSTATUS NtAllocateLocallyUniqueId(PLUID Luid)` (D764), handled in
/// ntdll: `HighPart` is this process's id and `LowPart` counts from 1, so
/// two live processes never hand out the same LUID. Windows' counter is
/// the kernel's (not observed); minwine has no system-wide one. A NULL
/// pointer is `STATUS_ACCESS_VIOLATION`, as a probe of a bad pointer is
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn NtAllocateLocallyUniqueId(luid: Ptr) -> u32 {
    let luid = nt_types::wide(luid);
    body_NtAllocateLocallyUniqueId(luid)
}

/// `NtAllocateLocallyUniqueId` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtAllocateLocallyUniqueId(luid: u64) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtAllocateLocallyUniqueId(luid)
}

/// The body `NtAllocateLocallyUniqueId` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtAllocateLocallyUniqueId(luid: u64) -> u32 {
    if luid == 0 {
        return NtStatus::ACCESS_VIOLATION.0;
    }
    let low = NEXT_LUID.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    let pid = field!(field!(ptr::this_teb(), Teb.client_id), ClientId.unique_process).read();
    GuestPtr::<Luid>::new(luid).write(Luid { low_part: low, high_part: pid as u32 as i32 });
    NtStatus::SUCCESS.0
}

// ------------------------------------------------------------ MD5 (D971)

/// The `i`, `buf` and `in` fields of the `MD5_CTX` at `ctx`.
fn md5_state(ctx: u64) -> GuestSlice<u8> {
    GuestSlice::new(GuestPtr::new(ctx), rtl::md5::STATE_LEN)
}

fn md5_load(ctx: u64) -> rtl::md5::Md5 {
    let mut b = [0u8; rtl::md5::STATE_LEN];
    md5_state(ctx).read_into(&mut b);
    rtl::md5::Md5::from_bytes(&b)
}

/// `VOID MD5Init(MD5_CTX *Context)`: the count and the state, written
/// into the caller's structure. A bad pointer faults here, in ntdll, as
/// Windows' does: preloader.dll calls `MD5Init(4)` and finds ntdll from
/// the faulting address (D971).
#[unsafe(no_mangle)]
pub extern "system" fn MD5Init(ctx: Ptr) {
    let ctx = nt_types::wide(ctx);
    let m = rtl::md5::Md5::new();
    let p = GuestPtr::<u32>::new(ctx);
    for (i, w) in m.count.iter().chain(m.state.iter()).enumerate() {
        p.add(i).write(*w);
    }
}

/// `VOID MD5Update(MD5_CTX *Context, const unsigned char *Input, unsigned int InputLen)`
#[unsafe(no_mangle)]
pub extern "system" fn MD5Update(ctx: Ptr, input: Ptr, len: u32) {
    let ctx = nt_types::wide(ctx);
    let input = nt_types::wide(input);
    let mut m = md5_load(ctx);
    m.update(GuestSlice::<u8>::new(GuestPtr::new(input), len as usize).iter());
    md5_state(ctx).copy_from(&m.to_bytes());
}

/// `VOID MD5Final(MD5_CTX *Context)`: the digest in `Context->digest`.
#[unsafe(no_mangle)]
pub extern "system" fn MD5Final(ctx: Ptr) {
    let ctx = nt_types::wide(ctx);
    let mut m = md5_load(ctx);
    let digest = m.finish();
    md5_state(ctx).copy_from(&m.to_bytes());
    write_bytes(GuestPtr::new(ctx.wrapping_add(rtl::md5::STATE_LEN as u64)), &digest);
}

/// `2^31 - 1`, the modulus of [`RtlRandomEx`]'s generator.
const RANDOM_MODULUS: u64 = 0x7FFF_FFFF;

/// `ULONG RtlRandomEx(PULONG Seed)` (D1010): the next value of the
/// sequence `*Seed` names, in `0..MAXLONG`, and `*Seed` advanced. The
/// sequence is the multiplicative generator modulo `2^31 - 1` with
/// multiplier 16807; Windows' own sequence is not observed (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlRandomEx(seed: Ptr) -> u32 {
    let seed = nt_types::wide(seed);
    let s = u64::from(ptr::read_u32(seed)) % RANDOM_MODULUS;
    let next = (s.max(1) * 16807) % RANDOM_MODULUS;
    write_u32(seed, next as u32);
    (next - 1) as u32
}

/// `const char *wine_get_version(void)`: Wine's version string. GoWR's PS PC
/// SDK takes its Wine/Proton path when this export exists (user's call,
/// 2026-12-20; D1016).
#[unsafe(no_mangle)]
pub extern "C" fn wine_get_version() -> u64 {
    static VERSION: [u8; 5] = *b"11.0\0";
    VERSION.as_ptr() as u64
}

/// `int __wine_dbg_output(const char *str)`: Wine's debug-channel writer;
/// the string goes to the runtime log, the result is its length.
#[unsafe(no_mangle)]
pub extern "C" fn __wine_dbg_output(s: Ptr) -> i32 {
    let s = nt_types::wide(s);
    if s == 0 {
        return 0;
    }
    let mut n = 0u64;
    while GuestPtr::<u8>::new(s).add(n as usize).read() != 0 && n < 4096 {
        n += 1;
    }
    let mut buf = [0u8; 512];
    let k = (n as usize).min(buf.len());
    for (i, b) in buf[..k].iter_mut().enumerate() {
        *b = GuestPtr::<u8>::new(s).add(i).read();
    }
    crate::stubs::minwine_log(&buf[..k]);
    n as i32
}

/// `VOID RtlCopyMemoryNonTemporal(VOID *Destination, CONST VOID *Source, SIZE_T
/// Length)`: a plain copy: the caches keep what was written, which only its
/// speed tells. The x86 DLL has neither function (phnt).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyMemoryNonTemporal(dst: Ptr, src: Ptr, len: Ptr) {
    RtlCopyMemory(dst, src, len)
}

/// `VOID RtlFillMemoryNonTemporal(VOID *Destination, SIZE_T Length, CONST UCHAR
/// Value)`: a plain fill, as [`RtlCopyMemoryNonTemporal`].
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlFillMemoryNonTemporal(dst: Ptr, len: Ptr, value: u8) {
    RtlFillMemory(dst, len, value)
}
