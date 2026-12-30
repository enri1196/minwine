//! Memory helpers, integer conversions, and error and status values.

use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{ClientId, Luid, Teb, UnicodeString};
use nt_types::layout::PAGE_SIZE;
use rtl::number;

use crate::ntbase::{code, put, put_bytes};
use crate::ptr::{self, GuestPtr, GuestSlice, write_bytes};
use crate::strings::us_units;

// ------------------------------------------------------------ memory

/// What is compared at once, by SSE instructions where the compiler sees `==`.
const STEP: usize = size_of::<u128>();

fn step_at(p: GuestPtr<u8>) -> u128 {
    u128::from_ne_bytes(p.cast::<[u8; STEP]>().read())
}

/// How many of `len` bytes pass, by the first unit of `U` that does not: `step` tests a
/// [`Step`] at an offset and `unit` a `U`. `places` are where the bytes are. No read goes
/// past a page before all that is in it has passed, for the next one may be no memory.
#[inline(always)]
fn passing<U>(
    len: usize,
    places: &[GuestPtr<u8>],
    step: impl Fn(usize) -> bool,
    unit: impl Fn(usize) -> bool,
) -> usize {
    const PAGE: usize = PAGE_SIZE as usize;
    let mut at = 0;
    while at < len {
        let in_page = |p: &GuestPtr<u8>| PAGE - p.add(at).addr() as usize % PAGE; // raw-address: a place in a page
        let end = at + places.iter().map(in_page).fold(len - at, usize::min);
        while end - at >= STEP && step(at) {
            at += STEP;
        }
        let end = end.min(at + STEP);
        while at < end {
            if !unit(at) {
                return at;
            }
            at += size_of::<U>();
        }
    }
    len
}

/// `SIZE_T RtlCompareMemory(const VOID *Source1, const VOID *Source2, SIZE_T Length)`:
/// the number of leading bytes that match.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareMemory(a: GuestPtr<u8>, b: GuestPtr<u8>, len: usize) -> usize {
    let step = |at| step_at(a.add(at)) == step_at(b.add(at));
    passing::<u8>(len, &[a, b], step, |at| a.add(at).read() == b.add(at).read())
}

/// `SIZE_T RtlCompareMemoryUlong(PVOID Source, SIZE_T Length, ULONG Pattern)`: the
/// number of leading bytes, in whole `ULONG`s, that match the pattern.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCompareMemoryUlong(from: GuestPtr<u8>, len: usize, pattern: u32) -> usize {
    let patterns = u128::from(pattern) * 0x1_0000_0001_0000_0001_0000_0001;
    let step = |at| step_at(from.add(at)) == patterns;
    passing::<u32>(len / 4 * 4, &[from], step, |at| from.add(at).cast::<u32>().read() == pattern)
}

/// `VOID RtlCopyMemory(VOID *Destination, const VOID *Source, SIZE_T Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyMemory(to: GuestPtr<c_void>, from: GuestPtr<c_void>, len: usize) {
    ptr::copy(to.addr(), from.addr(), len as u64) // raw-address: guest-common's copy has numbers
}

/// `VOID RtlMoveMemory(VOID *Destination, const VOID *Source, SIZE_T Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlMoveMemory(to: GuestPtr<c_void>, from: GuestPtr<c_void>, len: usize) {
    RtlCopyMemory(to, from, len)
}

/// `VOID RtlFillMemory(VOID *Destination, SIZE_T Length, UCHAR Fill)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFillMemory(to: GuestPtr<u8>, len: usize, fill: u8) {
    ptr::fill(to.addr(), len as u64, fill) // raw-address: as above
}

/// `VOID RtlZeroMemory(VOID *Destination, SIZE_T Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlZeroMemory(to: GuestPtr<u8>, len: usize) {
    RtlFillMemory(to, len, 0)
}

/// `BOOLEAN RtlIsZeroMemory(PVOID Buffer, SIZE_T Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsZeroMemory(from: GuestPtr<u8>, len: usize) -> u8 {
    let step = |at| step_at(from.add(at)) == 0;
    (passing::<u8>(len, &[from], step, |at| from.add(at).read() == 0) == len).into()
}

// ------------------------------------------------------------ integers

/// `NTSTATUS RtlCharToInteger(PCSZ String, ULONG Base, PULONG Value)`: read as far as the
/// number goes. Before it Windows skips the bytes from 0x80 on too, whose `char` is
/// negative (native run A51).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCharToInteger(text: GuestPtr<u8>, base: u32, value: GuestPtr<u32>) -> NtStatus {
    const SKIPPED: u16 = 1;
    let unit = |i| match text.add(i).read() {
        c @ 0..0x80 => c.into(),
        _ => SKIPPED,
    };
    code(number::parse((0..).map(unit), base).and_then(|v| put(value, v)))
}

/// `NTSTATUS RtlUnicodeStringToInteger(PCUNICODE_STRING String, ULONG Base, PULONG Value)`:
/// a base or a length that is refused makes the value 0, and so does an empty string (native
/// run A51).
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnicodeStringToInteger(
    string: GuestPtr<UnicodeString>,
    base: u32,
    value: GuestPtr<u32>,
) -> NtStatus {
    let s = string.read();
    let parsed = match s.length {
        0 => Err(NtStatus::INVALID_PARAMETER),
        odd if odd % 2 != 0 => Err(NtStatus::INVALID_PARAMETER),
        _ => number::parse(us_units(s), base),
    };
    match put(value, parsed.unwrap_or(0)) {
        Ok(()) => code(parsed.map(drop)),
        Err(status) => status,
    }
}

/// Write the digits of `value` to a `CHAR` buffer of `length` bytes, with a NUL if
/// there is room. A negative length is that many places, which leading zeros fill, without
/// a NUL. A bad buffer is a status (native run A51).
fn to_chars(value: u64, base: u32, length: i32, out: GuestPtr<u8>) -> Result<(), NtStatus> {
    // The digits go to the end of the 64 bytes, before the NUL.
    let mut buf = [0u8; 65];
    let Some(room) = buf.first_chunk_mut() else { return Err(NtStatus::INTERNAL_ERROR) };
    let start = room.len() - number::format(value, base, room)?.len();
    let (with_nul, digits) = (&buf[start..], &buf[start..64]);
    let left = (length.unsigned_abs() as usize).checked_sub(digits.len()).ok_or(NtStatus::BUFFER_OVERFLOW)?;
    if length < 0 {
        ptr::attempt(|| GuestSlice::new(out, left).fill(b'0')).ok_or(NtStatus::ACCESS_VIOLATION)?;
        return put_bytes(out.add(left), digits);
    }
    put_bytes(out, if left != 0 { with_nul } else { digits })
}

/// `NTSTATUS RtlIntegerToChar(ULONG Value, ULONG Base, LONG OutputLength, PCHAR String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIntegerToChar(value: u32, base: u32, length: i32, out: GuestPtr<u8>) -> NtStatus {
    code(to_chars(value.into(), base, length, out))
}

/// `NTSTATUS RtlLargeIntegerToChar(const LARGE_INTEGER *Value, ULONG Base,
/// LONG OutputLength, PCHAR String)`: the base is looked at first (native run A51).
#[unsafe(no_mangle)]
pub extern "system" fn RtlLargeIntegerToChar(
    value: GuestPtr<u64>,
    base: u32,
    length: i32,
    out: GuestPtr<u8>,
) -> NtStatus {
    if !matches!(base, 0 | 2 | 8 | 10 | 16) {
        return NtStatus::INVALID_PARAMETER;
    }
    code(to_chars(value.read(), base, length, out))
}

/// Write the digits of `value` into a `UNICODE_STRING`, which stays as it is if they and a
/// NUL do not fit. It has its length before the NUL is written (native run A51).
fn to_unicode_string(value: u64, base: u32, string: GuestPtr<UnicodeString>) -> Result<(), NtStatus> {
    let mut buf = [0u8; 64];
    let digits = number::format(value, base, &mut buf)?;
    let s = string.read();
    let length = 2 * digits.len() as u16;
    if length + 2 > s.maximum_length || s.buffer.is_null() {
        return Err(NtStatus::BUFFER_OVERFLOW);
    }
    let out = GuestPtr::<u16>::from(s.buffer);
    for (i, &d) in digits.iter().enumerate() {
        out.add(i).write(d.into());
    }
    field!(string, UnicodeString.length).write(length);
    out.add(digits.len()).write(0);
    Ok(())
}

/// `NTSTATUS RtlIntegerToUnicodeString(ULONG Value, ULONG Base, PUNICODE_STRING String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIntegerToUnicodeString(value: u32, base: u32, string: GuestPtr<UnicodeString>) -> NtStatus {
    code(to_unicode_string(value.into(), base, string))
}

/// `NTSTATUS RtlInt64ToUnicodeString(ULONGLONG Value, ULONG Base, PUNICODE_STRING String)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInt64ToUnicodeString(value: u64, base: u32, string: GuestPtr<UnicodeString>) -> NtStatus {
    code(to_unicode_string(value, base, string))
}

// ------------------------------------------------------------ errors

/// `TEB.LastErrorValue`.
fn last_error() -> GuestPtr<u32> {
    field!(ptr::this_teb(), Teb.last_error_value)
}

/// `TEB.LastStatusValue`.
fn last_status() -> GuestPtr<NtStatus> {
    field!(ptr::this_teb(), Teb.last_status_value).cast()
}

/// `ULONG RtlNtStatusToDosError(NTSTATUS Status)`: also records the status
/// as the thread's last status.
#[unsafe(no_mangle)]
pub extern "system" fn RtlNtStatusToDosError(status: NtStatus) -> u32 {
    last_status().write(status);
    rtl::error::dos_error(status.to_raw())
}

/// `ULONG RtlNtStatusToDosErrorNoTeb(NTSTATUS StatusCode)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlNtStatusToDosErrorNoTeb(status: NtStatus) -> u32 {
    rtl::error::dos_error(status.to_raw())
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
pub extern "system" fn RtlGetLastNtStatus() -> NtStatus {
    last_status().read()
}

/// `VOID RtlSetLastWin32ErrorAndNtStatusFromNtStatus(NTSTATUS Status)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetLastWin32ErrorAndNtStatusFromNtStatus(status: NtStatus) {
    RtlSetLastWin32Error(RtlNtStatusToDosError(status))
}

// ------------------------------------------------------------ LUIDs

/// The low halves of this process's LUIDs, from 1.
static NEXT_LUID: AtomicU32 = AtomicU32::new(1);

/// `NTSTATUS NtAllocateLocallyUniqueId(PLUID Luid)` (D764), handled in
/// ntdll: `HighPart` is this process's id and `LowPart` counts from 1, so
/// two live processes never hand out the same LUID. Windows' counter is
/// the kernel's (not observed); minwine has no system-wide one. A bad
/// place is a status, as the kernel's probe of it is (native run A51).
#[unsafe(no_mangle)]
pub extern "system" fn NtAllocateLocallyUniqueId(luid: GuestPtr<Luid>) -> NtStatus {
    body_NtAllocateLocallyUniqueId(luid)
}

/// `NtAllocateLocallyUniqueId` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtAllocateLocallyUniqueId(luid: GuestPtr<Luid>) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtAllocateLocallyUniqueId(luid)
}

/// The body `NtAllocateLocallyUniqueId` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtAllocateLocallyUniqueId(luid: GuestPtr<Luid>) -> NtStatus {
    let at = luid.addr(); // raw-address: the kernel's probe of the place
    if !at.is_multiple_of(4) {
        return NtStatus::DATATYPE_MISALIGNMENT;
    }
    let low = NEXT_LUID.fetch_add(1, Ordering::Relaxed);
    let pid = field!(field!(ptr::this_teb(), Teb.client_id), ClientId.unique_process).read();
    code(put(luid.cast(), u64::from(low) | u64::from(pid as u32) << 32))
}

// ------------------------------------------------------------ MD5 (D971)

/// `MD5_CTX`.
#[repr(C)]
pub struct Md5Ctx {
    /// `i`, `buf` and `in`.
    state: [u8; rtl::md5::STATE_LEN],
    digest: [u8; rtl::md5::CTX_LEN - rtl::md5::STATE_LEN],
}

fn md5_state(ctx: GuestPtr<Md5Ctx>) -> GuestSlice<u8> {
    field!(ctx, Md5Ctx.state).into()
}

fn md5_load(ctx: GuestPtr<Md5Ctx>) -> rtl::md5::Md5 {
    rtl::md5::Md5::from_bytes(&field!(ctx, Md5Ctx.state).read())
}

/// `VOID MD5Init(MD5_CTX *Context)`: the count and the state, written
/// into the caller's structure. A bad pointer faults here, in ntdll, as
/// Windows' does: preloader.dll calls `MD5Init(4)` and finds ntdll from
/// the faulting address (D971).
#[unsafe(no_mangle)]
pub extern "system" fn MD5Init(ctx: GuestPtr<Md5Ctx>) {
    let m = rtl::md5::Md5::new();
    let words = ctx.cast::<u32>();
    for (i, w) in m.count.iter().chain(m.state.iter()).enumerate() {
        words.add(i).write(*w);
    }
}

/// `VOID MD5Update(MD5_CTX *Context, const unsigned char *Input, unsigned int InputLen)`
#[unsafe(no_mangle)]
pub extern "system" fn MD5Update(ctx: GuestPtr<Md5Ctx>, input: GuestPtr<u8>, len: u32) {
    let mut m = md5_load(ctx);
    m.update(GuestSlice::new(input, len as usize).iter());
    md5_state(ctx).copy_from(&m.to_bytes());
}

/// `VOID MD5Final(MD5_CTX *Context)`: the digest in `Context->digest`.
#[unsafe(no_mangle)]
pub extern "system" fn MD5Final(ctx: GuestPtr<Md5Ctx>) {
    let mut m = md5_load(ctx);
    let digest = m.finish();
    md5_state(ctx).copy_from(&m.to_bytes());
    write_bytes(field!(ctx, Md5Ctx.digest).cast(), &digest);
}

/// `const char *wine_get_version(void)`: Wine's version string. GoWR's PS PC
/// SDK takes its Wine/Proton path when this export exists (user's call,
/// 2026-12-20; D1016).
#[unsafe(no_mangle)]
pub extern "C" fn wine_get_version() -> GuestPtr<u8> {
    static VERSION: [u8; 5] = *b"11.0\0";
    ptr::start_of(&VERSION)
}

/// `int __wine_dbg_output(const char *str)`: Wine's debug-channel writer;
/// the string goes to the runtime log, the result is its length.
#[unsafe(no_mangle)]
pub extern "C" fn __wine_dbg_output(text: GuestPtr<u8>) -> i32 {
    const LONGEST: usize = 4096;
    if text.is_null() {
        return 0;
    }
    let mut buf = [0u8; 512];
    let mut n = 0;
    for c in GuestSlice::new(text, LONGEST).iter().take_while(|&c| c != 0) {
        if let Some(b) = buf.get_mut(n) {
            *b = c;
        }
        n += 1;
    }
    crate::stubs::minwine_log(&buf[..n.min(buf.len())]);
    n as i32
}

/// `VOID RtlCopyMemoryNonTemporal(VOID *Destination, CONST VOID *Source, SIZE_T
/// Length)`: a plain copy: the caches keep what was written, which only its
/// speed tells. The x86 DLL has neither function (phnt).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyMemoryNonTemporal(to: GuestPtr<c_void>, from: GuestPtr<c_void>, len: usize) {
    RtlCopyMemory(to, from, len)
}

/// `VOID RtlFillMemoryNonTemporal(VOID *Destination, SIZE_T Length, CONST UCHAR
/// Value)`: a plain fill, as [`RtlCopyMemoryNonTemporal`].
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlFillMemoryNonTemporal(to: GuestPtr<u8>, len: usize, value: u8) {
    RtlFillMemory(to, len, value)
}
