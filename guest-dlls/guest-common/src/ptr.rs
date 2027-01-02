//! Raw guest-state access: the gate call, TEB fields, and guest memory.
//!
//! Guest-pointer contract (D14): guest DLLs run inside the guest process
//! and are not part of the security boundary. Functions here behave like
//! the Windows code they replace: a bad pointer from the guest faults in the
//! guest (an access violation), exactly as it would on Windows. They are
//! therefore exposed as safe functions with that documented contract.
//! Unaligned addresses are allowed: every access is
//! `read_unaligned`/`write_unaligned`. The memory helpers were ntdll's in
//! M3; every guest DLL shares them from M4.

use core::ffi::c_void;
use core::fmt;
use core::marker::PhantomData;
use core::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize, Ordering};

use core::mem::offset_of;

use nt_types::abi::{KuserSharedData, KuserSharedDataPage, MinwineQpc, Peb, RtlUserProcessParameters, Teb};
use nt_types::layout::{GATE_PAGE, KUSER_SHARED_DATA};
use nt_types::{NtStatus, Ptr, RawCall, narrow};

/// The runtime's gate entry (`extern "win64"`, which `"system"` is on the
/// guest target).
#[cfg(not(target_arch = "x86"))]
type GateFn = extern "system" fn(*const RawCall) -> u32;

/// Call through the gate page (plan §4.2). The first 8 bytes of
/// [`GATE_PAGE`] hold the address of the runtime's gate entry.
#[cfg(not(target_arch = "x86"))]
pub fn gate_call(call: &RawCall) -> NtStatus {
    // SAFETY: the guest runtime maps the gate page (read-only) before any
    // guest code runs and stores a valid `extern "win64"` entry address in
    // its first word. If it is absent, the read faults in the guest, which
    // is the documented contract of this module.
    let entry = unsafe { core::ptr::read_volatile(GATE_PAGE as *const u64) };
    // The word is the address of a function with the `GateFn` signature,
    // installed by the runtime.
    NtStatus(GuestFn::<GateFn>::new(entry).call((call as *const RawCall,)))
}

/// Call through the transition page (D1125, D1128): in a 32-bit process the first
/// 4 bytes of [`GATE_PAGE`] hold the address of the runtime's 32-bit entry,
/// which takes the `RawCall`'s address in ECX and returns the status in EAX.
#[cfg(target_arch = "x86")]
pub fn gate_call(call: &RawCall) -> NtStatus {
    // SAFETY: the runtime maps the transition page (read-only) before any
    // 32-bit code runs and stores the entry's address in its first word.
    let entry = unsafe { core::ptr::read_volatile(GATE_PAGE as *const u32) };
    let status: u32;
    // SAFETY: the entry follows D1125's convention: ECX holds the address of
    // a live `RawCall`, EAX returns the status, EBX/ESI/EDI/EBP/ESP are
    // preserved and the rest of the C ABI's caller-saved state is not.
    unsafe {
        core::arch::asm!(
            "call eax",
            inlateout("eax") entry => status,
            in("ecx") call as *const RawCall,
            clobber_abi("C"),
        );
    }
    NtStatus(status)
}

/// The segment register based at this thread's TEB: GS on x64, FS (the
/// TEB32's LDT entry, D1125) on x86.
#[cfg(target_arch = "x86_64")]
macro_rules! teb_seg {
    () => {
        "gs"
    };
}
#[cfg(target_arch = "x86")]
macro_rules! teb_seg {
    () => {
        "fs"
    };
}

/// Read a 32-bit TEB field at `offset` (`gs:[offset]`, `fs:[offset]` on x86).
pub fn teb_read_u32(offset: usize) -> u32 {
    let v: u32;
    // SAFETY: GS (FS on x86) points at this thread's TEB (set by the runtime
    // before entry); `offset` is a field offset inside the TEB.
    unsafe {
        core::arch::asm!(concat!("mov {v:e}, dword ptr ", teb_seg!(), ":[{o}]"), v = out(reg) v, o = in(reg) offset, options(nostack, readonly, preserves_flags))
    };
    v
}

/// Write a 32-bit TEB field at `offset`.
pub fn teb_write_u32(offset: usize, value: u32) {
    // SAFETY: as for `teb_read_u32`; the TEB is writable by its own thread.
    unsafe {
        core::arch::asm!(concat!("mov dword ptr ", teb_seg!(), ":[{o}], {v:e}"), v = in(reg) value, o = in(reg) offset, options(nostack, preserves_flags))
    };
}

/// `TEB.LastErrorValue`.
pub fn last_error() -> u32 {
    teb_read_u32(offset_of!(Teb, last_error_value))
}

pub fn set_last_error(e: u32) {
    teb_write_u32(offset_of!(Teb, last_error_value), e)
}

// ------------------------------------------------------------ memory

pub fn read_u8(addr: u64) -> u8 {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::read_volatile(addr as *const u8) }
}

pub fn read_u16(addr: u64) -> u16 {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::read_unaligned(addr as *const u16) }
}

pub fn read_u32(addr: u64) -> u32 {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::read_unaligned(addr as *const u32) }
}

pub fn read_u64(addr: u64) -> u64 {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::read_unaligned(addr as *const u64) }
}

pub fn write_u8(addr: u64, v: u8) {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::write_volatile(addr as *mut u8, v) }
}

pub fn write_u16(addr: u64, v: u16) {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::write_unaligned(addr as *mut u16, v) }
}

pub fn write_u32(addr: u64, v: u32) {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::write_unaligned(addr as *mut u32, v) }
}

pub fn write_u64(addr: u64, v: u64) {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::write_unaligned(addr as *mut u64, v) }
}

/// A pointer-sized word (`PVOID`, `HANDLE`, `SIZE_T`, `ULONG_PTR`): 8 bytes
/// on x64, 4 on x86, where it is zero-extended (D1127, D1131). Every guest slot
/// of one of these types is read and written through these, so that a 32-bit
/// process's 4-byte slot is never written past.
pub fn read_ptr(addr: u64) -> u64 {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::read_unaligned(addr as *const usize) as u64 }
}

/// See [`read_ptr`]; a value wider than the word is truncated, as a
/// 32-bit store of it would be.
pub fn write_ptr(addr: u64, v: u64) {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::write_unaligned(addr as *mut usize, v as usize) }
}

unsafe extern "C" {
    // `intrinsics.rs`. Called by name: a debug build's `core::ptr::copy` and
    // `write_bytes` panic on a NULL pointer, which has to fault (D1327).
    fn memmove(dst: *mut c_void, src: *const c_void, len: usize) -> *mut c_void;
    fn memset(dst: *mut c_void, byte: i32, len: usize) -> *mut c_void;
}

/// `memmove`: the ranges may overlap.
pub fn copy(dst: u64, src: u64, len: u64) {
    if len == 0 {
        return;
    }
    // SAFETY: guest-pointer contract above; `memmove` allows overlap.
    unsafe { memmove(dst as *mut c_void, src as *const c_void, len as usize) };
}

pub fn fill(dst: u64, len: u64, byte: u8) {
    if len == 0 {
        return;
    }
    // SAFETY: guest-pointer contract above.
    unsafe { memset(dst as *mut c_void, byte.into(), len as usize) };
}

/// A debug build panics on a slice at NULL, which has to fault (D1327).
#[inline(always)]
fn fault_on_null(addr: u64) {
    if cfg!(debug_assertions) && addr == 0 {
        read_u8(0);
    }
}

/// Whether `len` bytes are all 0. Memory that nobody wrote yet stays as it is:
/// reading it takes none.
pub fn is_zero(addr: u64, len: u64) -> bool {
    let words = len / 8;
    (0..words).all(|i| read_u64(addr + 8 * i) == 0) && (8 * words..len).all(|i| read_u8(addr + i) == 0)
}

/// The bytes at `addr`. The caller must not write them while the slice is
/// alive (ntdll runs on one thread until M6, and no function here keeps a
/// slice across a write to the same buffer).
pub fn bytes<'a>(addr: u64, len: usize) -> &'a [u8] {
    if len == 0 {
        return &[];
    }
    fault_on_null(addr);
    // SAFETY: guest-pointer contract above; bytes have no alignment
    // requirement.
    unsafe { core::slice::from_raw_parts(addr as *const u8, len) }
}

/// The UTF-16 units at `addr`, which is 2-aligned (a block of the DLL's
/// own; a program's string may not be: read that through a
/// [`GuestSlice`]). As for [`bytes`], the caller must not write them while
/// the slice is alive.
pub fn units<'a>(addr: u64, len: usize) -> &'a [u16] {
    if len == 0 {
        return &[];
    }
    debug_assert!(addr.is_multiple_of(2));
    fault_on_null(addr);
    // SAFETY: guest-pointer contract above; the caller's address is
    // aligned.
    unsafe { core::slice::from_raw_parts(addr as *const u16, len) }
}

/// Length of the NUL-terminated byte string at `addr`.
pub fn strlen(addr: u64) -> usize {
    let mut n = 0;
    while read_u8(addr + n as u64) != 0 {
        n += 1;
    }
    n
}

/// Length in units of the NUL-terminated UTF-16 string at `addr`.
pub fn wcslen(addr: u64) -> usize {
    let mut n = 0;
    while read_u16(addr + 2 * n as u64) != 0 {
        n += 1;
    }
    n
}

/// `InterlockedExchangeAdd` on an `i32`; returns the new value.
pub fn atomic_add_i32(addr: u64, delta: i32) -> i32 {
    // SAFETY: guest-pointer contract above; the field is a naturally
    // aligned LONG of a structure the caller owns.
    let a = unsafe { AtomicI32::from_ptr(addr as *mut i32) };
    a.fetch_add(delta, Ordering::AcqRel).wrapping_add(delta)
}

/// `InterlockedCompareExchange` on an `i32`; true if it was `old`.
#[inline]
pub fn compare_exchange_i32(addr: u64, old: i32, new: i32) -> bool {
    // SAFETY: as for `atomic_add_i32`.
    let a = unsafe { AtomicI32::from_ptr(addr as *mut i32) };
    a.compare_exchange(old, new, Ordering::AcqRel, Ordering::Acquire).is_ok()
}

/// `InterlockedCompareExchange` on an `i32`; returns the previous value.
#[inline]
pub fn compare_swap_i32(addr: u64, old: i32, new: i32) -> i32 {
    // SAFETY: as for `atomic_add_i32`.
    let a = unsafe { AtomicI32::from_ptr(addr as *mut i32) };
    match a.compare_exchange(old, new, Ordering::AcqRel, Ordering::Acquire) {
        Ok(v) | Err(v) => v,
    }
}

/// The TEB (`gs:[0x30]`).
#[cfg(target_arch = "x86_64")]
pub fn teb() -> u64 {
    let v: u64;
    // SAFETY: GS points at this thread's TEB (set by the runtime before
    // entry), and `NtTib.Self` is at 0x30.
    unsafe {
        core::arch::asm!("mov {v}, qword ptr gs:[0x30]", v = out(reg) v, options(nostack, readonly, preserves_flags))
    };
    v
}

/// The 32-bit TEB (`fs:[0x18]`) of a WoW64 thread (D1125).
#[cfg(target_arch = "x86")]
pub fn teb() -> u64 {
    let v: u32;
    // SAFETY: FS selects this thread's LDT entry, whose base is its TEB32
    // (set by the runtime before entry), and `NtTib.Self` is at 0x18.
    unsafe {
        core::arch::asm!("mov {v}, dword ptr fs:[0x18]", v = out(reg) v, options(nostack, readonly, preserves_flags))
    };
    u64::from(v)
}

/// This thread's TEB ([`teb`]), typed.
pub fn this_teb() -> GuestPtr<Teb> {
    GuestPtr::new(teb())
}

/// The process's PEB (`TEB.ProcessEnvironmentBlock`).
pub fn peb() -> GuestPtr<Peb> {
    GuestPtr::new(nt_types::wide(crate::field!(this_teb(), Teb.process_environment_block).read()))
}

/// The process's `RTL_USER_PROCESS_PARAMETERS` (`PEB.ProcessParameters`).
pub fn process_parameters() -> GuestPtr<RtlUserProcessParameters> {
    GuestPtr::new(nt_types::wide(crate::field!(peb(), Peb.process_parameters).read()))
}

/// `KUSER_SHARED_DATA` (read-only; the host keeps its clocks live).
pub fn kuser_shared_data() -> GuestPtr<KuserSharedData> {
    crate::field!(GuestPtr::<KuserSharedDataPage>::new(KUSER_SHARED_DATA), KuserSharedDataPage.data)
}

/// minwine's performance counter mapping in the `KUSER_SHARED_DATA` page
/// (D109, D697).
pub fn minwine_qpc() -> GuestPtr<MinwineQpc> {
    crate::field!(GuestPtr::<KuserSharedDataPage>::new(KUSER_SHARED_DATA), KuserSharedDataPage.minwine_qpc)
}

/// The guest address of a function of the DLL (see [`fn_addr!`](crate::fn_addr!)).
pub fn fn_addr(f: *const ()) -> u64 {
    f as u64
}

/// The address of a local, as the guest pointer a syscall stub passes.
pub fn addr_of<T>(v: &mut T) -> u64 {
    v as *mut T as u64
}

/// `InterlockedCompareExchange64` on a naturally aligned `u64`; returns the
/// previous value.
pub fn compare_exchange_u64(addr: u64, old: u64, new: u64) -> u64 {
    // SAFETY: as for `atomic_add_i32`.
    let a = unsafe { AtomicU64::from_ptr(addr as *mut u64) };
    match a.compare_exchange(old, new, Ordering::AcqRel, Ordering::Acquire) {
        Ok(v) | Err(v) => v,
    }
}

/// [`compare_exchange_u64`] of a pointer-size field.
pub fn compare_exchange_ptr(addr: u64, old: u64, new: u64) -> u64 {
    // SAFETY: as for `atomic_add_i32`.
    let a = unsafe { AtomicUsize::from_ptr(addr as *mut usize) };
    match a.compare_exchange(old as usize, new as usize, Ordering::AcqRel, Ordering::Acquire) {
        Ok(v) | Err(v) => v as u64,
    }
}

/// Read a `u64` of `KUSER_SHARED_DATA` or another page another agent
/// writes: one atomic load.
#[inline]
pub fn read_u64_atomic(addr: u64) -> u64 {
    // SAFETY: as for `atomic_add_i32`; `addr` is 8-byte aligned.
    let a = unsafe { AtomicU64::from_ptr(addr as *mut u64) };
    a.load(Ordering::Acquire)
}

/// Read a `u32` another agent writes: one atomic load.
#[inline]
pub fn read_u32_volatile(addr: u64) -> u32 {
    // SAFETY: guest-pointer contract above; the field is a naturally
    // aligned ULONG.
    unsafe { core::ptr::read_volatile(addr as *const u32) }
}

/// The time-stamp counter, read after every earlier instruction has
/// completed (`lfence; rdtsc`), for the performance counter (D109).
#[inline]
pub fn rdtsc_ordered() -> u64 {
    let (lo, hi): (u32, u32);
    // SAFETY: `lfence` and `rdtsc` write only EAX and EDX, the declared
    // outputs, and touch no memory or stack. Without `nomem` the compiler
    // keeps memory accesses on either side of it, which the KUSER_SHARED_DATA
    // sequence check relies on.
    unsafe { core::arch::asm!("lfence", "rdtsc", out("eax") lo, out("edx") hi, options(nostack, preserves_flags)) };
    (hi as u64) << 32 | lo as u64
}

// ------------------------------------------------------------ typed pointers (D682 item 5)

/// A type any bit pattern of its size is a value of: what [`GuestPtr`]
/// reads out of guest memory, which holds whatever the guest wrote.
///
/// # Safety
///
/// Every bit pattern of `size_of::<Self>()` bytes must be a valid `Self`:
/// no `bool`, `char`, enum, reference or `NonNull` inside. Padding between
/// fields is allowed: an unaligned read fills it with the guest's bytes,
/// which no field reads, and a write stores unspecified bytes there (a
/// whole-struct write, such as ntdll's `UNICODE_STRING` results, covers
/// the 4-byte hole after `MaximumLength` too; nothing reads it).
pub unsafe trait Pod: Copy {}

macro_rules! pod {
    ($($t:ty),* $(,)?) => { $(
        // SAFETY: a primitive integer or float, or an `nt_types::abi`,
        // `nt_types::console`, `nt_types::create_process`,
        // `nt_types::window`, `crt::abi` or `pe_core::image` `#[repr(C)]` struct whose fields are integers, floats,
        // `BuffPtr`s (a `u64`), structs of this list, or arrays of these:
        // every bit pattern of each field is valid, and its padding is part
        // of no field.
        unsafe impl Pod for $t {}
    )* };
}

pod!(u8, u16, u32, u64, u128, usize, i8, i16, i32, i64, i128, isize, f32, f64);
// What kernelbase asks and tells about threads and processors (D1445).
pod!(nt_types::abi::GroupAffinity, nt_types::abi::KernelUserTimes, nt_types::abi::ProcessorNumber);
// And about processes and handles.
pod!(
    nt_types::abi::ObjectBasicInformation,
    nt_types::abi::ObjectHandleFlagInformation,
    nt_types::abi::ProcessBasicInformation,
    nt_types::abi::SystemBasicInformation,
    nt_types::procinfo::ProcessorPerformance,
    nt_types::procinfo::QuotaLimitsEx,
);
// The debugger's events (D1326).
pod!(nt_types::debug::DebugEvent, nt_types::debug::Kept, nt_types::debug::WaitStateChange);
pod!(
    nt_types::debug::query::AuxModuleExtendedInfo,
    nt_types::debug::query::RtlDebugInformation,
    nt_types::debug::query::RtlHeapEntry,
    nt_types::debug::query::RtlHeapInformation,
    nt_types::debug::query::RtlProcessModuleInformation,
    nt_types::debug::query::RtlProcessModuleInformationEx,
    nt_types::debug::snapshot::PssAllocator,
    nt_types::debug::snapshot::PssHandleEntry,
    nt_types::debug::snapshot::PssList,
    nt_types::debug::snapshot::PssPerformanceCounters,
    nt_types::debug::snapshot::PssProcessInformation,
    nt_types::debug::snapshot::PssProcessObject,
    nt_types::debug::snapshot::PssSectionObject,
    nt_types::debug::snapshot::PssSnapshot,
    nt_types::debug::snapshot::PssThreadEntry,
    nt_types::debug::snapshot::PssThreadObject,
    nt_types::debug::snapshot::PssVaSpaceEntry,
    nt_types::debug::snapshot::PssWalkMarker,
);
// user32's WinEvents between processes (D1316): 32-bit integers only.
pod!(nt_types::winevent::Event);
// Calendar dates and NLS versions (D1279).
pod!(nt_types::abi::CalDateTime, nt_types::abi::NlsVersionInfoEx);
// cabinet.dll's decompression interface (D1627).
pod!(nt_types::abi::CabErf, nt_types::abi::FdiCabinetInfo, nt_types::abi::FdiContext, nt_types::abi::FdiNotification,);
// setupapi.dll's INF files (D1629).
pod!(
    nt_types::abi::CabinetInfo,
    nt_types::abi::FileInCabinet,
    nt_types::abi::FilePaths,
    nt_types::abi::InfContext,
    nt_types::abi::VsFixedFileInfo,
);
// An access control list's head, and an entry's before its SID (D1445).
pod!(nt_types::abi::AccessAllowedAce, nt_types::abi::AceHeader, nt_types::abi::Acl);
// An error code, in a list of the program's (D1445).
pod!(crate::win32::Win32);
// `LoadModule`'s parameter block (D1305).
pod!(nt_types::NtStatus, nt_types::procinfo::IoCounters, nt_types::procinfo::LoadParms);
// Serial ports (D1305).
pod!(
    nt_types::serial::CommConfig,
    nt_types::serial::CommProp,
    nt_types::serial::ComStat,
    nt_types::serial::Dcb,
    nt_types::serial::SerialChars,
    nt_types::serial::SerialHandflow,
    nt_types::serial::SerialLineControl,
    nt_types::serial::SerialQueueSize,
    nt_types::serial::SerialStatus,
    nt_types::serial::SerialTimeouts,
);
// The CryptoAPI, services, credentials and event tracing (D1308, D1309).
pod!(
    nt_types::abi::HmacInfo,
    nt_types::abi::ServiceFailureActions,
    nt_types::abi::ServiceNotify,
    nt_types::abi::ServiceControlStatusReasonParams,
    nt_types::abi::Credential,
    nt_types::abi::CredentialAttribute,
    nt_types::abi::CredentialTargetInformation,
    nt_types::abi::EventTraceProperties,
    nt_types::abi::EventTraceLogfileStart,
);

// Structured storage, monikers and OLE documents (D1318).
pod!(
    nt_types::abi::BindOpts,
    nt_types::abi::IAdviseSinkVtbl,
    nt_types::abi::IBindCtxVtbl,
    nt_types::abi::IClassActivatorVtbl,
    nt_types::abi::IDataAdviseHolderVtbl,
    nt_types::abi::IEnumVtbl,
    nt_types::abi::IExternalConnectionVtbl,
    nt_types::abi::ILockBytesVtbl,
    nt_types::abi::IMonikerVtbl,
    nt_types::abi::IOleAdviseHolderVtbl,
    nt_types::abi::IOleCache2Vtbl,
    nt_types::abi::IOleCacheControlVtbl,
    nt_types::abi::IOleClientSiteVtbl,
    nt_types::abi::IOleContainerVtbl,
    nt_types::abi::IOleInPlaceActiveObjectVtbl,
    nt_types::abi::IOleInPlaceFrameVtbl,
    nt_types::abi::IOleItemContainerVtbl,
    nt_types::abi::IOleLinkVtbl,
    nt_types::abi::IOleObjectVtbl,
    nt_types::abi::IParseDisplayNameVtbl,
    nt_types::abi::IPersistStorageVtbl,
    nt_types::abi::IPersistStreamVtbl,
    nt_types::abi::IPersistVtbl,
    nt_types::abi::IPropertySetStorageVtbl,
    nt_types::abi::IPropertyStorageVtbl,
    nt_types::abi::IRootStorageVtbl,
    nt_types::abi::IRotDataVtbl,
    nt_types::abi::IRunningObjectTableVtbl,
    nt_types::abi::IStorageVtbl,
    nt_types::abi::IViewObject2Vtbl,
    nt_types::abi::ObjectDescriptor,
    nt_types::abi::OleVerb,
    nt_types::abi::MetafilePict,
    nt_types::abi::IComThreadingInfoVtbl,
    nt_types::abi::IContextCallbackVtbl,
    nt_types::abi::IServerSecurityVtbl,
    nt_types::abi::ICancelMethodCallsVtbl,
    nt_types::abi::IForegroundTransferVtbl,
    nt_types::abi::IMessageFilterVtbl,
    nt_types::abi::IMarshalVtbl,
    nt_types::abi::ServerInformation,
    nt_types::abi::SoleAuthenticationService,
    nt_types::abi::CallInterfaceInfo,
    nt_types::abi::OleInPlaceFrameInfo,
    nt_types::abi::PropSpec,
    nt_types::abi::FormatEtc,
    nt_types::abi::StatData,
    nt_types::abi::StatPropSetStg,
    nt_types::abi::StatPropStg,
    nt_types::abi::StgOptions,
);
// gdi32's ANSI and character placement functions (D1200).
pod!(
    nt_types::abi::CharsetInfo,
    nt_types::abi::GcpResults,
    nt_types::abi::OutlineTextMetricA,
    nt_types::abi::OutlineTextMetricW,
    nt_types::abi::TextMetricA,
);
// dbghelp's records and OpenFile's (D1202).
pod!(nt_types::abi::ImagehlpModule64, nt_types::abi::ImagehlpSymbol64, nt_types::abi::OfStruct);
// The shell folder's (D1204).
pod!(nt_types::abi::IEnumIdListVtbl, nt_types::abi::IShellFolderVtbl, nt_types::abi::StrRetWstr);
// Automation (D1320).
pod!(
    nt_types::abi::ArrayDesc,
    nt_types::abi::ConnectData,
    nt_types::abi::CustData,
    nt_types::abi::CustDataItem,
    nt_types::abi::Decimal,
    nt_types::abi::DispParams,
    nt_types::abi::ElemDesc,
    nt_types::abi::ExcepInfo,
    nt_types::abi::FontDesc,
    nt_types::abi::FuncDesc,
    nt_types::abi::IConnectionPointContainerVtbl,
    nt_types::abi::IConnectionPointVtbl,
    nt_types::abi::ICreateTypeInfo2Vtbl,
    nt_types::abi::ICreateTypeLib2Vtbl,
    nt_types::abi::IDispatchVtbl,
    nt_types::abi::IErrorInfoVtbl,
    nt_types::abi::IFontVtbl,
    nt_types::abi::IPerPropertyBrowsingVtbl,
    nt_types::abi::IPictureVtbl,
    nt_types::abi::IPropertyNotifySinkVtbl,
    nt_types::abi::IPropertyPage2Vtbl,
    nt_types::abi::IPropertyPageSiteVtbl,
    nt_types::abi::OcpfiParams,
    nt_types::abi::PropPageInfo,
    nt_types::abi::IRecordInfoVtbl,
    nt_types::abi::ITypeCompVtbl,
    nt_types::abi::ITypeInfo2Vtbl,
    nt_types::abi::ITypeLib2Vtbl,
    nt_types::abi::InterfaceData,
    nt_types::abi::MethodData,
    nt_types::abi::NumParse,
    nt_types::abi::Udate,
    nt_types::abi::ParamData,
    nt_types::abi::ParamDesc,
    nt_types::abi::ParamDescEx,
    nt_types::abi::PictDesc,
    nt_types::abi::TlibAttr,
    nt_types::abi::TypeAttr,
    nt_types::abi::TypeDesc,
    nt_types::abi::VarDesc,
);
// RichEdit (D1144).
pod!(
    nt_types::abi::CharFormat,
    nt_types::abi::CharRange,
    nt_types::abi::EditStream,
    nt_types::abi::FindTextEx,
    nt_types::abi::GetTextEx,
    nt_types::abi::MsgFilter,
    nt_types::abi::ParaFormat,
    nt_types::abi::ReqResize,
    nt_types::abi::SelChange,
    nt_types::abi::TextEx,
    nt_types::abi::TextRange,
);
// The list, tree and progress controls (D1142).
pod!(
    nt_types::abi::PbRange,
    nt_types::abi::LvItemW,
    nt_types::abi::LvColumnW,
    nt_types::abi::LvHitTestInfo,
    nt_types::abi::LvFindInfoW,
    nt_types::abi::NmListView,
    nt_types::abi::NmItemActivate,
    nt_types::abi::NmLvDispInfoW,
    nt_types::abi::NmLvKeyDown,
    nt_types::abi::NmLvCustomDraw,
    nt_types::abi::NmLvCacheHint,
    nt_types::abi::NmLvFindItemW,
    nt_types::abi::HdItemW,
    nt_types::abi::HdLayout,
    nt_types::abi::HdHitTestInfo,
    nt_types::abi::NmHeaderW,
    nt_types::abi::TvItemExW,
    nt_types::abi::TvItemW,
    nt_types::abi::TvInsertStructW,
    nt_types::abi::TvHitTestInfo,
    nt_types::abi::TvSortCb,
    nt_types::abi::NmTreeViewW,
    nt_types::abi::NmTvDispInfoW,
    nt_types::abi::NmTvCustomDraw,
);
// The other blocks of the console calls, which kernelbase makes and reads (D1451).
pod!(
    nt_types::abi::ConsoleCursorInfo,
    nt_types::abi::InputRecord,
    nt_types::console::AllocReply,
    nt_types::console::AllocRequest,
    nt_types::console::AttachRequest,
    nt_types::console::ClosePseudoRequest,
    nt_types::console::CreatePseudoRequest,
    nt_types::console::CreateScreenBufferRequest,
    nt_types::console::FillRequest,
    nt_types::console::GenerateRequest,
    nt_types::console::InputHeader,
    nt_types::console::ReadAttrsRequest,
    nt_types::console::ReadCharsRequest,
    nt_types::console::ResizePseudoRequest,
    nt_types::console::ScrollRequest,
    nt_types::console::SetCpRequest,
    nt_types::console::WindowInfoRequest,
);
// The up-down control and ComboBoxEx (D1223, D1224).
pod!(
    nt_types::abi::UdAccel,
    nt_types::abi::NmUpDown,
    nt_types::abi::ComboBoxExItemW,
    nt_types::abi::NmComboBoxExW,
    nt_types::abi::NmCbeEndEditA,
    nt_types::abi::NmCbeEndEditW,
    nt_types::abi::NmCbeDragBeginA,
    nt_types::abi::NmCbeDragBeginW,
);
#[cfg(target_pointer_width = "64")]
pod!(
    nt_types::abi::UnicodeString,
    // D807: d3dcompiler_47's reflection descriptions.
    nt_types::abi::D3d11ShaderDesc,
    nt_types::abi::D3d11ShaderBufferDesc,
    nt_types::abi::D3d11ShaderVariableDesc,
    nt_types::abi::D3d11ShaderTypeDesc,
    nt_types::abi::D3d11ShaderInputBindDesc,
    nt_types::abi::D3d11SignatureParameterDesc,
    // D794: BuildSecurityDescriptorW's arguments and the old descriptor.
    nt_types::abi::Trustee,
    nt_types::abi::ExplicitAccess,
    // D1281: object trustees and inheritance sources.
    nt_types::abi::ObjectsAndSid,
    nt_types::abi::ObjectsAndName,
    nt_types::abi::InheritedFrom,
    nt_types::abi::SecurityDescriptor,
    nt_types::abi::SecurityDescriptorRelative,
    nt_types::abi::UrlComponents,
    nt_types::abi::CertContext,
    nt_types::abi::CertInfo,
    nt_types::abi::CryptBlob,
    nt_types::abi::WintrustData,
    nt_types::abi::WintrustFileInfo,
    nt_types::abi::AnsiString,
    nt_types::abi::ObjectAttributes,
    nt_types::abi::IoStatusBlock,
    nt_types::abi::TimeFields,
    // D688 rule 5's shared Win32 structures.
    nt_types::abi::Point,
    // D797: GetSystemFirmwareTable's head.
    nt_types::abi::SystemFirmwareTableInformation,
    // D798: GetCursorInfo and GetLastInputInfo.
    nt_types::abi::CursorInfo,
    nt_types::abi::LastInputInfo,
    nt_types::abi::Rect,
    nt_types::abi::Size,
    nt_types::abi::Msg,
    nt_types::abi::NmHdr,
    nt_types::abi::CreateStructW,
    nt_types::abi::DrawItemStruct,
    nt_types::abi::LogFontW,
    nt_types::abi::Guid,
    nt_types::abi::FileTime,
    nt_types::abi::Luid,
    nt_types::abi::ClientId,
    nt_types::abi::TpCallbackEnvironV3,
    nt_types::abi::TpPoolStackInformation,
    nt_types::abi::SecurityAttributes,
    nt_types::abi::Overlapped,
    nt_types::abi::StartupInfoW,
    nt_types::abi::StartupInfoExW,
    nt_types::abi::ProcessInformation,
    nt_types::abi::ExceptionPointers,
    nt_types::abi::ExceptionRecord,
    nt_types::abi::MemoryBasicInformation,
    pe_core::clr::ImageCor20Header,
    pe_core::clr::VtFixup,
    pe_core::image::ImageDosHeader,
    pe_core::image::ImageNtHeaders64,
    pe_core::image::ImageNtHeaders32,
    nt_types::abi::Win32FindDataW,
    nt_types::abi::ModuleEntry32W,
    nt_types::abi::ModuleInfo,
    nt_types::abi::Address64,
    nt_types::abi::StackFrame64,
    nt_types::abi::SymbolInfo,
    nt_types::abi::ProcessMemoryCountersEx,
    // D832: GetLogicalProcessorInformation, GetPerformanceInfo, Toolhelp
    // and the process list.
    nt_types::abi::SystemLogicalProcessorInformation,
    nt_types::abi::LogicalProcessorCoreInformation,
    nt_types::abi::LogicalProcessorNumaInformation,
    nt_types::abi::LogicalProcessorCacheInformation,
    nt_types::abi::ProcessorRelationship,
    nt_types::abi::NumaNodeRelationship,
    nt_types::abi::CacheRelationship,
    nt_types::abi::PerformanceInformation,
    nt_types::abi::ProcessEntry32W,
    nt_types::abi::ProcessEntry32A,
    nt_types::abi::ThreadEntry32,
    nt_types::abi::ModuleEntry32A,
    nt_types::abi::HeapList32,
    nt_types::abi::HeapEntry32,
    nt_types::abi::SystemProcessInformation,
    nt_types::abi::SystemThreadInformation,
    nt_types::abi::Win32FindStreamData,
    nt_types::abi::ByHandleFileInformation,
    nt_types::abi::Win32FileAttributeData,
    nt_types::abi::ThreadBasicInformation,
    nt_types::abi::LdrResourceInfo,
    nt_types::abi::LdrEnumResourceEntry,
    // The D3DKMT and display-configuration packets (D764).
    nt_types::abi::D3dkmtOpenAdapterFromLuid,
    nt_types::abi::D3dkmtCreateDevice,
    // D1661: gdi32's shared resources.
    nt_types::abi::D3dkmtAcquireKeyedMutex,
    nt_types::abi::D3dkmtCreateKeyedMutex2,
    nt_types::abi::D3dkmtDestroyAllocation,
    nt_types::abi::D3dkmtEscape,
    nt_types::abi::D3dkmtOpenByGlobal,
    nt_types::abi::D3dkmtOpenResource,
    nt_types::abi::D3dkmtOpenResourceFromNtHandle,
    nt_types::abi::D3dkmtOpenSyncObjectFromNtHandle,
    nt_types::abi::D3dkmtQueryResourceInfo,
    nt_types::abi::D3dkmtQueryResourceInfoFromNtHandle,
    nt_types::abi::D3dkmtReleaseKeyedMutex,
    // D849: gdi32's adapter enumeration and queries.
    nt_types::abi::D3dkmtAdapterInfo,
    nt_types::abi::D3dkmtEnumAdapters2,
    nt_types::abi::D3dkmtQueryAdapterInfo,
    nt_types::window::AdapterRecord,
    // D1312: gdi32 reads back what goes through its metafile recorder.
    nt_types::window::PatternHead,
    nt_types::window::StretchDibits,
    nt_types::abi::DisplayConfigDeviceInfoHeader,
    // The named-pipe control buffers (the step 7 audit's §C unit 2).
    nt_types::abi::FilePipePeekBuffer,
    nt_types::abi::FilePipeWaitForBuffer,
    nt_types::abi::FilePipeInformation,
    nt_types::abi::FilePipeLocalInformation,
    // The symbolic link reparse data CreateSymbolicLinkW builds (D833).
    nt_types::abi::SymlinkReparseHeader,
    // File information and CopyFile2 (the step 7 audit's §C unit 4).
    nt_types::abi::FileRenameInformation,
    // The directory and stream entries `find.rs` reads (part 2's §H unit 7).
    nt_types::abi::FileDirectoryInformation,
    nt_types::abi::FileStreamInformation,
    nt_types::abi::Createfile2ExtendedParameters,
    nt_types::abi::Copyfile2ExtendedParameters,
    nt_types::abi::Copyfile2Message,
    nt_types::abi::Copyfile2ChunkStarted,
    nt_types::abi::Copyfile2ChunkFinished,
    nt_types::abi::Copyfile2StreamStarted,
    nt_types::abi::Copyfile2StreamFinished,
    // Version and system information (the step 7 audit's §C unit 6).
    nt_types::abi::OsVersionInfoExA,
    nt_types::abi::SystemInfo,
    nt_types::abi::SystemPowerStatus,
    nt_types::abi::SystemProcessorInformation,
    // Code pages and time (the step 7 audit's §C unit 7).
    nt_types::abi::CpInfo,
    nt_types::abi::CpInfoExW,
    nt_types::abi::CpInfoExA,
    nt_types::abi::NumberFmtW,
    nt_types::abi::CurrencyFmtW,
    nt_types::abi::SystemTime,
    nt_types::abi::TimeZoneInformation,
    nt_types::abi::DynamicTimeZoneInformation,
    // Activation contexts and thread creation (D689).
    nt_types::abi::ActivationContextStack,
    nt_types::abi::RtlActivationContextStackFrame,
    nt_types::abi::ActivationContextBasicInformation,
    nt_types::abi::ActivationContextDetailedInformation,
    nt_types::abi::ActivationContextAssemblyDetailedInformation,
    nt_types::abi::ActivationContextRunLevelInformation,
    nt_types::abi::ActivationContextCompatibilityInformation,
    nt_types::abi::ActCtxSectionKeyedDataAssemblyMetadata,
    nt_types::abi::ActCtxSectionKeyedData,
    nt_types::abi::ActCtxW,
    nt_types::abi::ActCtxA,
    nt_types::abi::PsAttribute,
    // ntdll's small ABI (the step 7 audit's §D unit 5).
    nt_types::abi::RtlBitmap,
    nt_types::abi::ContextChunk,
    // RtlWalkHeap's and HeapWalk's entries.
    nt_types::abi::RtlHeapUsage,
    nt_types::abi::RtlHeapWalkEntry,
    nt_types::abi::ProcessHeapEntry,
    // The registry's information classes and multiple-value entries (the
    // step 7 audit's §C unit 8 with part 2's §H unit 9).
    nt_types::abi::KeyBasicInformation,
    nt_types::abi::KeyNodeInformation,
    nt_types::abi::KeyFullInformation,
    nt_types::abi::KeyValueBasicInformation,
    nt_types::abi::KeyValueFullInformation,
    nt_types::abi::KeyValuePartialInformation,
    nt_types::abi::KeyValueEntry,
    nt_types::abi::ValentW,
    // The console structures and the console call's blocks (the step 7
    // audit's §C unit 9 with part 2's §H unit 2, D692).
    nt_types::abi::Coord,
    nt_types::abi::SmallRect,
    nt_types::abi::CharInfo,
    nt_types::abi::ConsoleReadConsoleControl,
    nt_types::abi::ConsoleScreenBufferInfo,
    nt_types::abi::ConsoleScreenBufferInfoEx,
    nt_types::console::ReadHeader,
    nt_types::console::WriteInputHeader,
    nt_types::console::WriteCharsHeader,
    nt_types::console::RectRequest,
    // Exceptions (the step 7 audit's §D unit 7).
    nt_types::abi::M128A,
    nt_types::abi::XmmSaveArea32,
    nt_types::abi::Context,
    nt_types::abi::DispatcherContext,
    nt_types::abi::JumpBuffer,
    nt_types::abi::RuntimeFunction,
    nt_types::abi::SetjmpFloat128,
    // OLE Automation (the step 7 audit's §B unit 1, D693).
    nt_types::abi::SafeArray,
    nt_types::abi::SafeArrayBound,
    nt_types::abi::SafeArrayPrefix,
    nt_types::abi::SafeArrayRecordPrefix,
    nt_types::abi::Variant,
    nt_types::abi::IUnknownVtbl,
    // OLE's drag and drop and STGMEDIUM (the step 7 audit's §B unit 2).
    nt_types::abi::StgMedium,
    nt_types::abi::IDropSourceVtbl,
    nt_types::abi::IDropTargetVtbl,
    nt_types::abi::IDataObjectVtbl,
    nt_types::abi::IRunnableObjectVtbl,
    // combase's OLE structures (the step 7 audit's §B unit 3).
    nt_types::abi::PropVariant,
    nt_types::abi::ClipData,
    nt_types::abi::VersionedStream,
    nt_types::abi::MultiQi,
    nt_types::abi::StatStg,
    nt_types::abi::IClassFactoryVtbl,
    // combase's COM methods by name (the step 7 audit's §B unit 5).
    nt_types::abi::ISequentialStreamVtbl,
    nt_types::abi::IStreamVtbl,
    nt_types::abi::IClientSecurityVtbl,
    // secur32's SSPI dispatch table (D779).
    nt_types::abi::SecurityFunctionTable,
    // The common controls' shared structures (the step 7 audit's §B unit 6).
    nt_types::abi::NmMouse,
    nt_types::abi::NmCustomDraw,
    nt_types::abi::TtToolInfoW,
    // The tooltip's (the step 7 audit's §B unit 8).
    nt_types::abi::NmTtDispInfoW,
    nt_types::abi::NmTtDispInfoA,
    nt_types::abi::TtHitTestInfoW,
    nt_types::abi::TtGetTitle,
    // The tab control's (the step 7 audit's §B unit 10).
    nt_types::abi::TcItemW,
    nt_types::abi::TcHitTestInfo,
    nt_types::abi::NmTcKeyDown,
    // The toolbar's (the step 7 audit's §B unit 11).
    nt_types::abi::TbButton,
    nt_types::abi::TbButtonInfoW,
    nt_types::abi::TbAddBitmap,
    nt_types::abi::NmToolbarW,
    nt_types::abi::NmTbCustomDraw,
    nt_types::abi::NmTbDispInfoW,
    nt_types::abi::NmTbHotItem,
    nt_types::abi::NmTbGetInfoTipW,
    nt_types::abi::NmToolTipsCreated,
    nt_types::abi::TbInsertMark,
    nt_types::abi::TbMetrics,
    // The rebar's (the step 7 audit's §B unit 12).
    nt_types::abi::RebarInfo,
    nt_types::abi::RebarBandInfoW,
    nt_types::abi::NmRebar,
    nt_types::abi::NmRebarChevron,
    nt_types::abi::RbHitTestInfo,
    // The trackbar's (D743).
    nt_types::abi::NmTrbThumbPosChanging,
    // The task dialog's, packed (the step 7 audit's §B unit 13).
    nt_types::abi::TaskDialogConfig,
    nt_types::abi::TaskDialogButton,
    // `IMAGEINFO`, written whole (the step 7 audit's §B unit 14; that
    // unit's size-bounded structures are reached only by field).
    nt_types::abi::ImageInfo,
    // user32's window structures (the step 7 audit's §A unit 2).
    nt_types::abi::WndClassExW,
    nt_types::abi::WndClassW,
    nt_types::abi::XInputBatteryInformation,
    nt_types::abi::XInputCapabilities,
    nt_types::abi::XInputCapabilitiesEx,
    nt_types::abi::XInputKeystroke,
    nt_types::abi::XInputState,
    nt_types::abi::XInputVibration,
    nt_types::abi::WindowPos,
    nt_types::abi::NcCalcSizeParams,
    nt_types::abi::MinMaxInfo,
    nt_types::abi::WindowPlacement,
    nt_types::abi::WindowInfo,
    nt_types::abi::FlashWInfo,
    nt_types::abi::GuiThreadInfo,
    nt_types::abi::TitleBarInfo,
    nt_types::abi::PaintStruct,
    nt_types::abi::TrackMouseEvent,
    nt_types::abi::CwpStruct,
    nt_types::abi::CwpRetStruct,
    nt_types::abi::MouseHookStruct,
    nt_types::abi::InputMouse,
    nt_types::abi::InputKeyboard,
    nt_types::abi::CbtCreateWnd,
    nt_types::abi::CbtActivateStruct,
    // user32's control structures (the step 7 audit's §A unit 3).
    nt_types::abi::MeasureItemStruct,
    nt_types::abi::DeleteItemStruct,
    nt_types::abi::CompareItemStruct,
    nt_types::abi::ScrollInfo,
    nt_types::abi::ScrollBarInfo,
    nt_types::abi::ComboBoxInfo,
    nt_types::abi::DrawTextParams,
    nt_types::abi::Accel,
    nt_types::abi::MsgBoxParamsW,
    nt_types::abi::HelpInfo,
    nt_types::abi::TextMetricW,
    // gdi32's pens, glyph transforms and font enumeration (the step 7
    // audit's §A unit 10).
    nt_types::abi::LogBrush,
    nt_types::abi::LogPen,
    nt_types::abi::Fixed,
    nt_types::abi::Mat2,
    nt_types::abi::FontSignature,
    nt_types::abi::NewTextMetricW,
    nt_types::abi::NewTextMetricExW,
    // The message box's font (the step 7 audit's §A unit 6).
    nt_types::abi::NonClientMetricsW,
    // An icon resource's DIB header (comctl32 `image_of`).
    nt_types::abi::BitmapCoreHeader,
    nt_types::abi::BitmapInfoHeader,
    // uxtheme's buffered painting (the step 7 audit's §A units 1 and 13).
    nt_types::abi::BpPaintParams,
    nt_types::abi::BpAnimationParams,
    // imm32's ANSI composition font (the step 7 audit's §A unit 11, D696).
    nt_types::abi::LogFontA,
    // comdlg32's font dialog reads EnumFontFamiliesExW's answers (D753).
    nt_types::abi::EnumLogFontExW,
    // shell32's shell item vtable (the step 7 audit's §A unit 12).
    nt_types::abi::IShellItemVtbl,
    nt_types::abi::IShellLinkVtbl,
    nt_types::abi::IPersistFileVtbl,
    // comdlg32's structures and the file dialog's vtables (D753).
    nt_types::abi::OpenFileNameW,
    nt_types::abi::OfNotifyW,
    nt_types::abi::BrowseInfoW,
    nt_types::abi::ChooseColorW,
    nt_types::abi::ChooseFontW,
    nt_types::abi::PrintDlgW,
    nt_types::abi::PrintDlgExW,
    nt_types::abi::ComdlgFilterSpec,
    nt_types::abi::IFileOpenDialogVtbl,
    nt_types::abi::IFileSaveDialogVtbl,
    nt_types::abi::IFileDialogCustomizeVtbl,
    nt_types::abi::IFileDialogEventsVtbl,
    nt_types::abi::IFileDialogControlEventsVtbl,
    nt_types::abi::IOleWindowVtbl,
    nt_types::abi::IShellItemArrayVtbl,
    nt_types::abi::IEnumShellItemsVtbl,
    // The CRT's public structures.
    crt::abi::Iobuf,
    crt::abi::Stat64,
    crt::abi::Stat64i32,
    crt::abi::Finddata64i32,
    crt::abi::MbState,
    crt::abi::FEnv,
    crt::abi::Utimbuf64,
    // D892: _stat32i64, _ftime64 and the _locale_t block.
    crt::abi::Stat32i64,
    crt::abi::Timeb64,
    crt::abi::LocaleObject,
    crt::abi::Lconv,
    crt::abi::Tm,
    // D893: the 32-bit-time and wide layouts of slice 3 group 2.
    crt::abi::Stat32,
    crt::abi::Timeb32,
    crt::abi::Utimbuf32,
    crt::abi::Timespec64,
    crt::abi::Timespec32,
    crt::abi::Diskfree,
    crt::abi::Finddata32,
    crt::abi::Finddata32i64,
    crt::abi::Finddata64,
    crt::abi::Wfinddata32,
    crt::abi::Wfinddata32i64,
    crt::abi::Wfinddata64,
    crt::abi::Wfinddata64i32,
    // C++ EH (the step 7 audit's §D unit 9, D690).
    crt::abi::StdExceptionData,
    crt::abi::ThreadExceptionBlock,
    crt::abi::ConsolidationParams,
    crt::abi::CatchRecord,
    // The window bridge's shared layouts (D694).
    nt_types::window::PropEntry,
    // gdiplus.dll (D744): the flat API's structures, the GDI bridge's
    // drawing blocks and GDI's BITMAP.
    nt_types::abi::GdiplusStartupInput,
    nt_types::abi::GdiplusStartupOutput,
    nt_types::abi::RectF,
    nt_types::abi::ImageCodecInfo,
    nt_types::abi::BitmapData,
    nt_types::abi::ColorPaletteHead,
    nt_types::abi::GpRect,
    nt_types::abi::PointF,
    nt_types::abi::Bitmap,
    nt_types::window::GpTarget,
    nt_types::window::GpString,
    // The process start structures (the step 7 audit's part 2 §I unit 6).
    nt_types::abi::Teb,
    nt_types::abi::TebBlock,
    nt_types::abi::Peb,
    nt_types::abi::Curdir,
    nt_types::abi::RtlUserProcessParameters,
    nt_types::abi::KSystemTime,
    nt_types::abi::KuserSharedData,
    // The CreateProcess request (the step 7 audit's part 2 §I unit 11, D701).
    nt_types::create_process::CreateProcessRequest,
    // winmm's multimedia structures, packed (the step 7 audit's part 2 §J
    // unit 9).
    nt_types::abi::WaveHdr,
    nt_types::abi::MidiHdr,
    nt_types::abi::MmTime,
    nt_types::abi::TimeCaps,
    // The completion handler's vtable winmm builds (the step 7 audit's §F
    // unit 4).
    nt_types::abi::IActivateAudioInterfaceCompletionHandlerVtbl,
    // mmdevapi's own vtables and the property key its store reads and
    // writes (the step 7 audit's §F unit 5).
    nt_types::abi::IMMDeviceEnumeratorVtbl,
    nt_types::abi::IMMDeviceCollectionVtbl,
    nt_types::abi::IMMDeviceVtbl,
    nt_types::abi::IPropertyStoreVtbl,
    nt_types::abi::PropertyKey,
    // The render client's vtable mmdevapi builds (the step 7 audit's §F
    // unit 6).
    nt_types::abi::IAudioRenderClientVtbl,
    // The operation's and the session volumes' vtables mmdevapi builds
    // (the step 7 audit's §F unit 7).
    nt_types::abi::IActivateAudioInterfaceAsyncOperationVtbl,
    nt_types::abi::ISimpleAudioVolumeVtbl,
    nt_types::abi::IChannelAudioVolumeVtbl,
    // XAudio2's voice structures, packed, which xaudio2_9 reads and writes
    // in the program's memory (the step 7 audit's part 2 §J unit 10).
    nt_types::abi::VoiceSends,
    nt_types::abi::SendDescriptor,
    nt_types::abi::EffectChain,
    nt_types::abi::EffectDescriptor,
    nt_types::abi::VoiceDetails,
    nt_types::abi::PerformanceData,
    // X3DAudio's handle, which xaudio2_9 writes to the program whole (D717).
    nt_types::abi::X3dAudioHandle,
    // Winsock's structures, which ws2_32 reads and writes in the program's
    // memory (D749).
    nt_types::abi::WsaData,
    nt_types::abi::HostEnt,
    nt_types::abi::ProtoEnt,
    nt_types::abi::ServEnt,
    nt_types::abi::AddrInfo,
    nt_types::abi::SockAddrIn,
    nt_types::abi::SockAddrIn6,
    nt_types::abi::TransmitFileBuffers,
    nt_types::abi::WsaBuf,
    nt_types::abi::WsaPollFd,
    nt_types::abi::TimeVal,
    nt_types::abi::WsaNetworkEvents,
    nt_types::abi::InterfaceInfo,
    nt_types::abi::FdSet,
    nt_types::abi::WsaProtocolInfoW,
    // P17 (D1325).
    nt_types::abi::AddrInfoEx,
    nt_types::abi::CsAddrInfo,
    nt_types::abi::SocketAddress,
    nt_types::abi::SocketAddressList,
    nt_types::abi::WsaMsg,
    nt_types::abi::WsaNamespaceInfo,
    nt_types::abi::WsaNamespaceInfoEx,
    nt_types::abi::WsaQuerySet,
);
// What gdi32's D3DKMT thunks and d3dcompiler_47 use, ported to i686 (D1171).
#[cfg(target_pointer_width = "32")]
pod!(
    nt_types::abi::D3d11ShaderBufferDesc,
    nt_types::abi::D3d11ShaderDesc,
    nt_types::abi::D3d11ShaderInputBindDesc,
    nt_types::abi::D3d11ShaderTypeDesc,
    nt_types::abi::D3d11ShaderVariableDesc,
    nt_types::abi::D3d11SignatureParameterDesc,
    nt_types::abi::D3dkmtAdapterInfo,
    nt_types::abi::D3dkmtCreateDevice,
    nt_types::abi::D3dkmtEnumAdapters2,
    nt_types::abi::D3dkmtOpenAdapterFromLuid,
    nt_types::abi::D3dkmtQueryAdapterInfo,
    nt_types::abi::D3dkmtAcquireKeyedMutex,
    nt_types::abi::D3dkmtCreateKeyedMutex2,
    nt_types::abi::D3dkmtDestroyAllocation,
    nt_types::abi::D3dkmtEscape,
    nt_types::abi::D3dkmtOpenByGlobal,
    nt_types::abi::D3dkmtOpenResource,
    nt_types::abi::D3dkmtOpenResourceFromNtHandle,
    nt_types::abi::D3dkmtOpenSyncObjectFromNtHandle,
    nt_types::abi::D3dkmtQueryResourceInfo,
    nt_types::abi::D3dkmtQueryResourceInfoFromNtHandle,
    nt_types::abi::D3dkmtReleaseKeyedMutex,
);
// The structures ported to i686 (D1127); the rest are not re-exported there.
#[cfg(target_pointer_width = "32")]
pod!(
    nt_types::abi::WaveHdr,
    nt_types::abi::MidiHdr,
    nt_types::abi::MmTime,
    nt_types::abi::TimeCaps,
    nt_types::abi::IActivateAudioInterfaceCompletionHandlerVtbl,
    nt_types::abi::IMMDeviceEnumeratorVtbl,
    nt_types::abi::IMMDeviceCollectionVtbl,
    nt_types::abi::IMMDeviceVtbl,
    nt_types::abi::IAudioRenderClientVtbl,
    nt_types::abi::IActivateAudioInterfaceAsyncOperationVtbl,
    nt_types::abi::ISimpleAudioVolumeVtbl,
    nt_types::abi::IChannelAudioVolumeVtbl,
    nt_types::abi::WsaData,
    nt_types::abi::HostEnt,
    nt_types::abi::ProtoEnt,
    nt_types::abi::ServEnt,
    nt_types::abi::AddrInfo,
    nt_types::abi::SockAddrIn,
    nt_types::abi::SockAddrIn6,
    nt_types::abi::TransmitFileBuffers,
    nt_types::abi::WsaBuf,
    nt_types::abi::WsaPollFd,
    nt_types::abi::TimeVal,
    nt_types::abi::WsaNetworkEvents,
    nt_types::abi::InterfaceInfo,
    nt_types::abi::FdSet,
    nt_types::abi::WsaProtocolInfoW,
    // P17 (D1325).
    nt_types::abi::AddrInfoEx,
    nt_types::abi::CsAddrInfo,
    nt_types::abi::SocketAddress,
    nt_types::abi::SocketAddressList,
    nt_types::abi::WsaMsg,
    nt_types::abi::WsaNamespaceInfo,
    nt_types::abi::WsaNamespaceInfoEx,
    nt_types::abi::WsaQuerySet,
    nt_types::abi::ActCtxA,
    nt_types::abi::ActCtxSectionKeyedData,
    nt_types::abi::ActCtxSectionKeyedDataAssemblyMetadata,
    nt_types::abi::ActCtxW,
    nt_types::abi::ActivationContextAssemblyDetailedInformation,
    nt_types::abi::ActivationContextBasicInformation,
    nt_types::abi::ActivationContextCompatibilityInformation,
    nt_types::abi::ActivationContextDetailedInformation,
    nt_types::abi::ActivationContextRunLevelInformation,
    nt_types::abi::ActivationContextStack,
    nt_types::abi::Address64,
    nt_types::abi::AnsiString,
    nt_types::abi::ByHandleFileInformation,
    nt_types::abi::CacheRelationship,
    nt_types::abi::CertContext,
    nt_types::abi::CertInfo,
    nt_types::abi::CharInfo,
    nt_types::abi::ClientId,
    nt_types::abi::ConsoleReadConsoleControl,
    nt_types::abi::ConsoleScreenBufferInfo,
    nt_types::abi::ConsoleScreenBufferInfoEx,
    nt_types::abi::Context32,
    nt_types::abi::ContextChunk,
    nt_types::abi::Coord,
    nt_types::abi::Copyfile2ChunkFinished,
    nt_types::abi::Copyfile2ChunkStarted,
    nt_types::abi::Copyfile2ExtendedParameters,
    nt_types::abi::Copyfile2Message,
    nt_types::abi::Copyfile2StreamFinished,
    nt_types::abi::Copyfile2StreamStarted,
    nt_types::abi::CpInfo,
    nt_types::abi::CpInfoExA,
    nt_types::abi::CpInfoExW,
    nt_types::abi::Createfile2ExtendedParameters,
    nt_types::abi::CryptBlob,
    nt_types::abi::Curdir,
    nt_types::abi::CurrencyFmtW,
    nt_types::abi::DynamicTimeZoneInformation,
    nt_types::abi::ExceptionRecord,
    nt_types::abi::ExceptionRecord32,
    nt_types::abi::FileDirectoryInformation,
    nt_types::abi::FilePipeInformation,
    nt_types::abi::FilePipeLocalInformation,
    nt_types::abi::FilePipePeekBuffer,
    nt_types::abi::FilePipeWaitForBuffer,
    nt_types::abi::FileRenameInformation,
    nt_types::abi::FileStreamInformation,
    nt_types::abi::FileTime,
    nt_types::abi::FloatingSaveArea,
    nt_types::abi::GdiplusStartupInput,
    nt_types::abi::GdiplusStartupOutput,
    nt_types::abi::Guid,
    nt_types::abi::ImageCodecInfo,
    // GDI+'s (D1623).
    nt_types::abi::BitmapData,
    nt_types::abi::ColorPaletteHead,
    nt_types::abi::GpRect,
    nt_types::abi::PointF,
    nt_types::abi::XForm,
    nt_types::abi::IoStatusBlock,
    nt_types::abi::KSystemTime,
    nt_types::abi::KeyBasicInformation,
    nt_types::abi::KeyFullInformation,
    nt_types::abi::KeyNodeInformation,
    nt_types::abi::KeyValueBasicInformation,
    nt_types::abi::KeyValueEntry,
    nt_types::abi::KeyValueFullInformation,
    nt_types::abi::KeyValuePartialInformation,
    nt_types::abi::KuserSharedData,
    nt_types::abi::LdrEnumResourceEntry,
    nt_types::abi::LdrResourceInfo,
    nt_types::abi::LogicalProcessorCacheInformation,
    nt_types::abi::LogicalProcessorCoreInformation,
    nt_types::abi::LogicalProcessorNumaInformation,
    nt_types::abi::Luid,
    nt_types::abi::MemoryBasicInformation,
    nt_types::abi::HeapEntry32,
    nt_types::abi::HeapList32,
    nt_types::abi::ModuleEntry32A,
    nt_types::abi::ModuleEntry32W,
    nt_types::abi::ModuleInfo,
    nt_types::abi::NumaNodeRelationship,
    nt_types::abi::NumberFmtW,
    nt_types::abi::ObjectAttributes,
    nt_types::abi::OsVersionInfoExA,
    nt_types::abi::Overlapped,
    nt_types::abi::Peb,
    nt_types::abi::PerformanceInformation,
    nt_types::abi::ProcessEntry32A,
    nt_types::abi::ProcessEntry32W,
    nt_types::abi::ProcessInformation,
    nt_types::abi::ProcessMemoryCountersEx,
    nt_types::abi::ProcessorRelationship,
    nt_types::abi::PsAttribute,
    nt_types::abi::RectF,
    nt_types::abi::RtlActivationContextStackFrame,
    nt_types::abi::RtlBitmap,
    nt_types::abi::RtlHeapUsage,
    nt_types::abi::RtlHeapWalkEntry,
    nt_types::abi::ProcessHeapEntry,
    nt_types::abi::RtlUserProcessParameters,
    nt_types::abi::SecurityAttributes,
    nt_types::abi::SecurityDescriptor,
    nt_types::abi::SecurityFunctionTable,
    nt_types::abi::SmallRect,
    nt_types::abi::StackFrame64,
    nt_types::abi::StartupInfoExW,
    nt_types::abi::StartupInfoW,
    nt_types::abi::SymbolInfo,
    nt_types::abi::SymlinkReparseHeader,
    nt_types::abi::SystemFirmwareTableInformation,
    nt_types::abi::SystemInfo,
    nt_types::abi::SystemLogicalProcessorInformation,
    nt_types::abi::SystemPowerStatus,
    nt_types::abi::SystemProcessInformation,
    nt_types::abi::SystemProcessorInformation,
    nt_types::abi::SystemThreadInformation,
    nt_types::abi::SystemTime,
    nt_types::abi::Teb,
    nt_types::abi::TebBlock,
    nt_types::abi::ThreadBasicInformation,
    nt_types::abi::ThreadEntry32,
    nt_types::abi::TimeFields,
    nt_types::abi::TimeZoneInformation,
    nt_types::abi::TpCallbackEnvironV3,
    nt_types::abi::TpPoolStackInformation,
    nt_types::abi::UnicodeString,
    nt_types::abi::UrlComponents,
    nt_types::abi::ValentW,
    nt_types::abi::Win32FileAttributeData,
    nt_types::abi::Win32FindDataW,
    nt_types::abi::Win32FindStreamData,
    nt_types::abi::WintrustData,
    nt_types::abi::WintrustFileInfo,
    nt_types::abi::XmmSaveArea32,
    crt::abi::CatchRecord,
    crt::abi::ConsolidationParams,
    crt::abi::Diskfree,
    crt::abi::FEnv,
    crt::abi::Finddata32,
    crt::abi::Finddata32i64,
    crt::abi::Finddata64,
    crt::abi::Finddata64i32,
    crt::abi::Iobuf,
    crt::abi::Lconv,
    crt::abi::LocaleObject,
    crt::abi::MbState,
    crt::abi::Stat32,
    crt::abi::Stat32i64,
    crt::abi::Stat64,
    crt::abi::Stat64i32,
    crt::abi::StdExceptionData,
    crt::abi::ThreadExceptionBlock,
    crt::abi::Timeb32,
    crt::abi::Timeb64,
    crt::abi::Timespec32,
    crt::abi::Timespec64,
    crt::abi::Tm,
    crt::abi::Utimbuf32,
    crt::abi::Utimbuf64,
    crt::abi::Wfinddata32,
    crt::abi::Wfinddata32i64,
    crt::abi::Wfinddata64,
    crt::abi::Wfinddata64i32,
    nt_types::console::ReadHeader,
    nt_types::console::RectRequest,
    nt_types::console::WriteCharsHeader,
    nt_types::console::WriteInputHeader,
    nt_types::create_process::CreateProcessRequest,
    nt_types::window::AdapterRecord,
    nt_types::window::GpString,
    nt_types::window::GpTarget,
    nt_types::window::PatternHead,
    nt_types::window::PropEntry,
    nt_types::window::StretchDibits,
    pe_core::clr::ImageCor20Header,
    pe_core::clr::VtFixup,
    pe_core::image::ImageDosHeader,
    pe_core::image::ImageNtHeaders32,
    pe_core::image::ImageNtHeaders64,
    // D1133: the 64-bit list structures that are ported to i686 too.
    nt_types::abi::Accel,
    nt_types::abi::Bitmap,
    nt_types::abi::BitmapCoreHeader,
    nt_types::abi::BitmapInfoHeader,
    nt_types::abi::BpAnimationParams,
    nt_types::abi::BpPaintParams,
    nt_types::abi::BrowseInfoW,
    nt_types::abi::CbtActivateStruct,
    nt_types::abi::CbtCreateWnd,
    nt_types::abi::ChooseColorW,
    nt_types::abi::ChooseFontW,
    nt_types::abi::ClipData,
    nt_types::abi::ComboBoxInfo,
    nt_types::abi::ComdlgFilterSpec,
    nt_types::abi::CompareItemStruct,
    nt_types::abi::CreateStructW,
    nt_types::abi::CursorInfo,
    nt_types::abi::CwpRetStruct,
    nt_types::abi::CwpStruct,
    nt_types::abi::DeleteItemStruct,
    nt_types::abi::DisplayConfigDeviceInfoHeader,
    nt_types::abi::DrawItemStruct,
    nt_types::abi::DrawTextParams,
    nt_types::abi::EnumLogFontExW,
    nt_types::abi::ExplicitAccess,
    nt_types::abi::ObjectsAndSid,
    nt_types::abi::ObjectsAndName,
    nt_types::abi::InheritedFrom,
    nt_types::abi::FlashWInfo,
    nt_types::abi::GuiThreadInfo,
    nt_types::abi::TitleBarInfo,
    nt_types::abi::HelpInfo,
    nt_types::abi::IClassFactoryVtbl,
    nt_types::abi::IClientSecurityVtbl,
    nt_types::abi::IDataObjectVtbl,
    nt_types::abi::IDropSourceVtbl,
    nt_types::abi::IDropTargetVtbl,
    nt_types::abi::IEnumShellItemsVtbl,
    nt_types::abi::IFileDialogControlEventsVtbl,
    nt_types::abi::IFileDialogCustomizeVtbl,
    nt_types::abi::IFileDialogEventsVtbl,
    nt_types::abi::IFileOpenDialogVtbl,
    nt_types::abi::IFileSaveDialogVtbl,
    nt_types::abi::IOleWindowVtbl,
    nt_types::abi::IRunnableObjectVtbl,
    nt_types::abi::ISequentialStreamVtbl,
    nt_types::abi::IShellItemArrayVtbl,
    nt_types::abi::IShellItemVtbl,
    nt_types::abi::IPropertyStoreVtbl,
    nt_types::abi::PropertyKey,
    nt_types::abi::IShellLinkVtbl,
    nt_types::abi::IPersistFileVtbl,
    nt_types::abi::IStreamVtbl,
    nt_types::abi::IUnknownVtbl,
    nt_types::abi::ImageInfo,
    nt_types::abi::LastInputInfo,
    nt_types::abi::LogFontA,
    nt_types::abi::LogFontW,
    nt_types::abi::MeasureItemStruct,
    nt_types::abi::MinMaxInfo,
    nt_types::abi::MouseHookStruct,
    nt_types::abi::InputMouse,
    nt_types::abi::InputKeyboard,
    nt_types::abi::Msg,
    nt_types::abi::MsgBoxParamsW,
    nt_types::abi::MultiQi,
    nt_types::abi::NcCalcSizeParams,
    nt_types::abi::NmCustomDraw,
    nt_types::abi::NmHdr,
    nt_types::abi::NmMouse,
    nt_types::abi::NmRebar,
    nt_types::abi::NmRebarChevron,
    nt_types::abi::NmTbCustomDraw,
    nt_types::abi::NmTbDispInfoW,
    nt_types::abi::NmTbGetInfoTipW,
    nt_types::abi::NmTbHotItem,
    nt_types::abi::NmTcKeyDown,
    nt_types::abi::NmToolTipsCreated,
    nt_types::abi::NmToolbarW,
    nt_types::abi::NmTrbThumbPosChanging,
    nt_types::abi::NmTtDispInfoA,
    nt_types::abi::NmTtDispInfoW,
    nt_types::abi::NonClientMetricsW,
    nt_types::abi::OfNotifyW,
    nt_types::abi::OpenFileNameW,
    nt_types::abi::PaintStruct,
    nt_types::abi::Point,
    nt_types::abi::PrintDlgExW,
    nt_types::abi::PrintDlgW,
    nt_types::abi::PropVariant,
    nt_types::abi::RbHitTestInfo,
    nt_types::abi::RebarBandInfoW,
    nt_types::abi::RebarInfo,
    nt_types::abi::Rect,
    nt_types::abi::SafeArray,
    nt_types::abi::SafeArrayBound,
    nt_types::abi::SafeArrayPrefix,
    nt_types::abi::SafeArrayRecordPrefix,
    nt_types::abi::ScrollBarInfo,
    nt_types::abi::ScrollInfo,
    nt_types::abi::SecurityDescriptorRelative,
    nt_types::abi::Size,
    nt_types::abi::StatStg,
    nt_types::abi::StgMedium,
    nt_types::abi::TaskDialogButton,
    nt_types::abi::TaskDialogConfig,
    nt_types::abi::TbAddBitmap,
    nt_types::abi::TbButton,
    nt_types::abi::TbButtonInfoW,
    nt_types::abi::TbInsertMark,
    nt_types::abi::TbMetrics,
    nt_types::abi::TcHitTestInfo,
    nt_types::abi::TcItemW,
    nt_types::abi::TextMetricW,
    nt_types::abi::TrackMouseEvent,
    nt_types::abi::Trustee,
    nt_types::abi::TtGetTitle,
    nt_types::abi::TtHitTestInfoW,
    nt_types::abi::TtToolInfoW,
    nt_types::abi::Variant,
    nt_types::abi::VersionedStream,
    nt_types::abi::WindowInfo,
    nt_types::abi::WindowPlacement,
    nt_types::abi::WindowPos,
    nt_types::abi::WndClassExW,
    nt_types::abi::WndClassW,
    nt_types::abi::XInputBatteryInformation,
    nt_types::abi::XInputCapabilities,
    nt_types::abi::XInputCapabilitiesEx,
    nt_types::abi::XInputKeystroke,
    nt_types::abi::XInputState,
    nt_types::abi::XInputVibration,
    nt_types::abi::LogBrush,
    nt_types::abi::LogPen,
    nt_types::abi::Mat2,
    nt_types::abi::NewTextMetricExW,
);

// gdi32's PolyTextOut and GetKerningPairsA (P10, D1310).
pod!(nt_types::abi::PolyText);
pod!(nt_types::abi::KerningPair);

// XAudio2's and X3DAudio's packed structures that xaudio2_9.dll reads and
// writes whole (D1601).
pod!(
    nt_types::abi::FilterParameters,
    nt_types::abi::VoiceState,
    nt_types::abi::VolumeMeterLevels,
    nt_types::abi::WaveFormatExtensible,
    nt_types::abi::X3dAudioDistanceCurve,
    nt_types::abi::X3dAudioDspSettings,
    nt_types::abi::X3dAudioEmitter,
    nt_types::abi::XapoProcessBuffer,
    nt_types::abi::XapoRegistrationProperties,
    nt_types::abi::Xaudio2Buffer,
    nt_types::abi::Xaudio2BufferWma,
);
// XAudio2's and X3DAudio's packed structures, ported to i686 (D1185).
#[cfg(target_pointer_width = "32")]
pod!(
    nt_types::abi::EffectChain,
    nt_types::abi::EffectDescriptor,
    nt_types::abi::PerformanceData,
    nt_types::abi::SendDescriptor,
    nt_types::abi::VoiceDetails,
    nt_types::abi::VoiceSends,
    nt_types::abi::X3dAudioHandle,
);
// dbghelp's x86 minidump (D1193).
#[cfg(target_arch = "x86")]
pod!(nt_types::abi::ExceptionPointers);

// The multimedia file, chunk, ACM and MCI blocks, packed on both
// architectures (D1189).
pod!(
    nt_types::abi::AcmStreamHeader,
    nt_types::abi::MciOpenParms,
    nt_types::abi::MciSysinfoParms,
    nt_types::abi::MmCkInfo,
    nt_types::abi::MmioInfo,
);

// SAFETY: an array of `Pod` values is `Pod`.
unsafe impl<T: Pod, const N: usize> Pod for [T; N] {}

// SAFETY: `#[repr(C)]`: a `Ptr` and an array of `PsAttribute`s, which are
// `Pod` (four `Ptr`s each, `Ptr`-aligned): 8 + 32 * N bytes on x64, 4 +
// 16 * N on x86 (D1127), and no padding, for any `N`.
unsafe impl<const N: usize> Pod for nt_types::abi::PsAttributeList<N> {}

// SAFETY: a `#[repr(transparent)]` `u64` (and a zero-sized marker): any
// address is a value, NULL and bad ones included, as nothing dereferences
// it.
unsafe impl<T> Pod for nt_types::abi::BuffPtr<T> {}

// SAFETY: a `#[repr(transparent)]` `Ptr` (and a zero-sized marker), as
// `BuffPtr` is.
unsafe impl<T> Pod for GuestPtr<T> {}

// SAFETY: a `#[repr(transparent)]` `SPtr`.
unsafe impl Pod for crate::handle::Handle {}

// SAFETY: a `#[repr(transparent)]` `SPtr`.
unsafe impl Pod for crate::handle::HKey {}

// SAFETY: a `#[repr(transparent)]` `SPtr`.
unsafe impl Pod for crate::hwnd::Hwnd {}

// SAFETY: a `#[repr(transparent)]` `Ptr`.
unsafe impl Pod for crate::handle::HModule {}

// SAFETY: a `#[repr(transparent)]` `Ptr`: no padding, and any bits are a value.
unsafe impl Pod for crate::com::HDc {}

// SAFETY: a `#[repr(transparent)]` `Ptr`: no padding, and any bits are a value.
unsafe impl Pod for crate::com::HFont {}

/// The address of a `T` in guest memory, with the type it points to. It is
/// pointer-sized, 8 bytes or 4, so an export or a method takes it as an
/// argument directly (D1332); [`addr`](Self::addr) gives the `u64` that the
/// DLLs compute with. It neither owns nor borrows the memory, and
/// no Rust reference is ever formed over it: [`read`](Self::read) and
/// [`write`](Self::write) copy the value out and in, unaligned, under the
/// guest-pointer contract above (a bad address faults in the guest, as on
/// Windows).
///
/// A field is reached with [`field!`](crate::field), whose offset
/// `offset_of!` computes from `T`'s `#[repr(C)]` definition.
#[repr(transparent)]
pub struct GuestPtr<T> {
    addr: nt_types::Ptr,
    // `fn() -> T`: neither owns a `T` nor borrows one, and is `Send`/`Sync`
    // as the integer it is.
    _t: PhantomData<fn() -> T>,
}

const _: () = assert!(size_of::<GuestPtr<u8>>() == size_of::<*const u8>());

impl<T> Clone for GuestPtr<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for GuestPtr<T> {}

impl<T> PartialEq for GuestPtr<T> {
    fn eq(&self, other: &Self) -> bool {
        self.addr == other.addr
    }
}

impl<T> Eq for GuestPtr<T> {}

impl<T> fmt::Debug for GuestPtr<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GuestPtr({:#x})", self.addr)
    }
}

impl<T> GuestPtr<T> {
    /// The `T` at `addr`.
    pub const fn new(addr: u64) -> GuestPtr<T> {
        GuestPtr { addr: nt_types::narrow(addr), _t: PhantomData }
    }

    /// The address of a local, to pass to a function that fills it in
    /// (as [`addr_of`] does for a bare `u64`).
    pub fn of(v: &mut T) -> GuestPtr<T> {
        GuestPtr::new(v as *mut T as u64)
    }

    /// NULL.
    pub const fn null() -> GuestPtr<T> {
        GuestPtr::new(0)
    }

    pub const fn addr(self) -> u64 {
        nt_types::wide(self.addr)
    }

    pub const fn is_null(self) -> bool {
        self.addr == 0
    }

    /// The address as a pointer-sized argument of an export (D1127): what
    /// one export passes when it calls another.
    pub const fn arg(self) -> nt_types::Ptr {
        self.addr
    }

    /// The `n`th `T` after this one (`p + n` in C).
    pub const fn add(self, n: usize) -> GuestPtr<T> {
        GuestPtr::new(self.addr().wrapping_add((n * size_of::<T>()) as u64))
    }

    /// The `n`th `T` before this one (`p - n` in C, D1463).
    pub const fn sub(self, n: usize) -> GuestPtr<T> {
        GuestPtr::new(self.addr().wrapping_sub((n * size_of::<T>()) as u64))
    }

    /// How many `T`s there are from `start` to this one (`p - start` in C,
    /// D1463); 0 when this is not after `start`.
    pub const fn count_from(self, start: GuestPtr<T>) -> usize {
        self.addr().saturating_sub(start.addr()) as usize / size_of::<T>()
    }

    /// The same address, as a pointer to a `U`.
    pub const fn cast<U>(self) -> GuestPtr<U> {
        GuestPtr::new(self.addr())
    }

    /// The field `offset` bytes in; `_field` only names its type (it is
    /// never called). Use [`field!`](crate::field), which computes both
    /// from the definition.
    #[doc(hidden)]
    pub const fn project<F>(self, offset: usize, _field: fn(T) -> F) -> GuestPtr<F> {
        GuestPtr::new(self.addr().wrapping_add(offset as u64))
    }
}

impl<T: Pod> GuestPtr<T> {
    /// Copy the `T` out of guest memory.
    #[must_use = "a release build drops a read nobody uses: `read_once`, or `probe_write` for a place to write (D1409)"]
    pub fn read(self) -> T {
        // SAFETY: guest-pointer contract above; any bit pattern is a `T`
        // (`Pod`), and the read is unaligned.
        unsafe { core::ptr::read_unaligned(self.addr as *const T) }
    }

    /// Copy the `T` out of guest memory, each byte once: for a header that says
    /// how much follows, which another thread may change. The compiler may do a
    /// [`GuestPtr::read`] again where the value is used a second time.
    pub fn read_once(self) -> T {
        #[repr(C, packed)]
        struct Anywhere<T>(T);
        // SAFETY: guest-pointer contract above; any bit pattern is a `T`
        // (`Pod`), and `Anywhere` needs no alignment.
        let Anywhere(t) = unsafe { core::ptr::read_volatile(self.addr as *const Anywhere<T>) };
        t
    }

    /// Copy `v` into guest memory.
    pub fn write(self, v: T) {
        // SAFETY: guest-pointer contract above; the write is unaligned.
        unsafe { core::ptr::write_unaligned(self.addr as *mut T, v) }
    }
}

/// A buffer's first element.
impl<T> From<nt_types::abi::BuffPtr<T>> for GuestPtr<T> {
    fn from(b: nt_types::abi::BuffPtr<T>) -> GuestPtr<T> {
        GuestPtr::new(b.addr())
    }
}

impl<T> From<GuestPtr<T>> for u64 {
    fn from(p: GuestPtr<T>) -> u64 {
        p.addr()
    }
}

/// `field!(p, Struct.member)`: the [`GuestPtr`] to `member` of the `Struct`
/// that `p` (a `GuestPtr<Struct>`) points to, its offset taken from the
/// `#[repr(C)]` definition with `offset_of!` (`&p->member` in C). It works
/// for `#[repr(C, packed)]` structs too (D688 rule 6): the type witness
/// takes the struct by value, so no reference to a field is formed. A struct
/// with one type argument is written with it: `field!(p, Struct<T>.member)`
/// (D1349).
#[macro_export]
macro_rules! field {
    ($p:expr, $s:ident . $f:ident) => {{
        let p: $crate::ptr::GuestPtr<$s> = $p;
        p.project(core::mem::offset_of!($s, $f), |s: $s| s.$f)
    }};
    ($p:expr, $s:ident < $t:ident > . $f:ident) => {{
        let p: $crate::ptr::GuestPtr<$s<$t>> = $p;
        p.project(core::mem::offset_of!($s<$t>, $f), |s: $s<$t>| s.$f)
    }};
}

// ------------------------------------------------------------ guest slices (D688 rule 7)

/// `len` consecutive `T`s in guest memory from `ptr`: a [`GuestPtr`] with a
/// length. Like a guest pointer it neither owns nor borrows the memory,
/// and no Rust reference is formed over it: elements are copied out and
/// in, unaligned, under the guest-pointer contract above. A length beyond
/// the buffer is the caller's to avoid, as any bad pointer is (it faults
/// in the guest, D14). An index at or past `len` panics, as a slice's does.
///
/// Copying into a `Vec` of a DLL's allocator is [`to_vec_in!`](crate::to_vec_in),
/// a macro as [`try_box!`](crate::try_box) is, since guest-common does not
/// link `alloc` (D682 item 3).
pub struct GuestSlice<T> {
    ptr: GuestPtr<T>,
    len: usize,
}

impl<T> Clone for GuestSlice<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for GuestSlice<T> {}

impl<T> PartialEq for GuestSlice<T> {
    fn eq(&self, other: &Self) -> bool {
        self.ptr == other.ptr && self.len == other.len
    }
}

impl<T> Eq for GuestSlice<T> {}

impl<T> fmt::Debug for GuestSlice<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GuestSlice({:#x}, {})", self.ptr.addr(), self.len)
    }
}

impl<T> GuestSlice<T> {
    /// The `len` `T`s from `ptr`.
    pub const fn new(ptr: GuestPtr<T>, len: usize) -> GuestSlice<T> {
        GuestSlice { ptr, len }
    }

    /// The first element's address.
    pub const fn ptr(self) -> GuestPtr<T> {
        self.ptr
    }

    pub const fn len(self) -> usize {
        self.len
    }

    pub const fn is_empty(self) -> bool {
        self.len == 0
    }

    /// A buffer the program gave as a NULL pointer, whatever its length
    /// (D1341).
    pub const fn is_null(self) -> bool {
        self.ptr.is_null()
    }

    /// Slices of `n` elements from the start on, the last one shorter if they
    /// do not come out even (D1341).
    pub fn chunks(self, n: usize) -> impl Iterator<Item = GuestSlice<T>> {
        (0..self.len).step_by(n).map(move |at| GuestSlice::new(self.ptr.add(at), n.min(self.len - at)))
    }

    /// The bytes the elements cover.
    pub const fn byte_len(self) -> usize {
        self.len * size_of::<T>()
    }

    /// Zero every byte, for secrets (D586, D623): volatile byte writes, as
    /// `heap`'s wipe of a block about to be freed, so the compiler cannot
    /// drop them as dead stores.
    pub fn wipe(self) {
        let start = self.ptr.addr();
        for a in start..start + self.byte_len() as u64 {
            write_u8(a, 0);
        }
    }
}

/// An array field's elements (a `T[N]` member reached with
/// [`field!`](crate::field)): its length is the array type's.
impl<T, const N: usize> From<GuestPtr<[T; N]>> for GuestSlice<T> {
    fn from(p: GuestPtr<[T; N]>) -> GuestSlice<T> {
        GuestSlice::new(p.cast(), N)
    }
}

impl<T: Pod> GuestSlice<T> {
    /// Element `i`, copied out.
    #[must_use = "a release build drops a read nobody uses: `read_once`, or `probe_write` for a place to write (D1409)"]
    pub fn get(self, i: usize) -> T {
        assert!(i < self.len, "GuestSlice index out of range");
        self.ptr.add(i).read()
    }

    /// Store `v` as element `i`.
    pub fn set(self, i: usize, v: T) {
        assert!(i < self.len, "GuestSlice index out of range");
        self.ptr.add(i).write(v)
    }

    /// The elements in order, each copied out when it is reached.
    pub fn iter(self) -> Iter<T> {
        Iter { next: self.ptr, left: self.len }
    }

    /// Copy every element into `dst`, which must be as long (as
    /// `copy_from_slice`). A `memmove`, so `dst` may itself be guest memory.
    pub fn read_into(self, dst: &mut [T]) {
        assert!(dst.len() == self.len, "GuestSlice::read_into: lengths differ");
        copy(dst.as_mut_ptr() as u64, self.ptr.addr(), self.byte_len() as u64);
    }

    /// Copy `src`, which must be as long, over the elements (copy-out). A
    /// `memmove`, so `src` may itself be guest memory.
    pub fn copy_from(self, src: &[T]) {
        assert!(src.len() == self.len, "GuestSlice::copy_from: lengths differ");
        copy(self.ptr.addr(), src.as_ptr() as u64, self.byte_len() as u64);
    }

    /// Store `v` in every element.
    pub fn fill(self, v: T) {
        for i in 0..self.len {
            self.ptr.add(i).write(v);
        }
    }

    /// The elements as a Rust slice, for D688 rule 7's named hot paths
    /// only (a new one is added by its area's D entry):
    /// - bcrypt's five bulk cipher and AEAD paths;
    /// - ucrtbase `read_raw`'s in-place text translation;
    /// - mmdevapi `read_packet`;
    /// - the edit control's text in the program's LOCAL block;
    /// - the PEB's compiled activation contexts, which live for the process;
    /// - a held activation context's blob, while its reference is held.
    ///
    /// # Safety
    ///
    /// For all of `'a`: the memory is mapped and readable, `ptr` is aligned
    /// for `T`, and nothing writes the elements (no other thread, no call
    /// out of the DLL, no write through a [`GuestPtr`]). The caller
    /// documents why that holds at the call.
    pub unsafe fn as_slice_unchecked<'a>(self) -> &'a [T] {
        if self.len == 0 {
            return &[];
        }
        // SAFETY: the caller's contract above; any bit pattern is a `T`
        // (`Pod`).
        unsafe { core::slice::from_raw_parts(self.ptr.addr() as *const T, self.len) }
    }

    /// The elements as a mutable Rust slice, for the hot paths
    /// [`as_slice_unchecked`](Self::as_slice_unchecked) lists only.
    ///
    /// # Safety
    ///
    /// As for [`as_slice_unchecked`](Self::as_slice_unchecked), and the
    /// memory is writable and nothing else reads or writes it for all of
    /// `'a`.
    pub unsafe fn as_mut_unchecked<'a>(self) -> &'a mut [T] {
        if self.len == 0 {
            return &mut [];
        }
        // SAFETY: the caller's contract above; any bit pattern is a `T`
        // (`Pod`).
        unsafe { core::slice::from_raw_parts_mut(self.ptr.addr() as *mut T, self.len) }
    }
}

/// The elements of a [`GuestSlice`], each read (unaligned) when it is
/// reached.
pub struct Iter<T> {
    next: GuestPtr<T>,
    left: usize,
}

/// A copy starts where this one is, and reads the elements again when it
/// reaches them.
impl<T> Clone for Iter<T> {
    fn clone(&self) -> Self {
        Iter { next: self.next, left: self.left }
    }
}

impl<T> fmt::Debug for Iter<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Iter({:#x}, {})", self.next.addr(), self.left)
    }
}

impl<T: Pod> Iterator for Iter<T> {
    type Item = T;

    fn next(&mut self) -> Option<T> {
        if self.left == 0 {
            return None;
        }
        let v = self.next.read();
        self.next = self.next.add(1);
        self.left -= 1;
        Some(v)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left, Some(self.left))
    }
}

impl<T: Pod> ExactSizeIterator for Iter<T> {}

/// The compiled activation context at `addr`, `len` bytes, that the PEB
/// names (`PEB.ActivationContextData`, `PEB.SystemDefaultActivationContextData`),
/// for the life of the process (D689's third `unsafe` site, D688 rule 7's
/// list): ntdll's and kernelbase's lookups read it in place. Only for those
/// blobs.
pub fn peb_activation_context(addr: u64, len: usize) -> &'static [u8] {
    // SAFETY: the runtime, or kernelbase's `CreateActCtx` with
    // `ACTCTX_FLAG_SET_PROCESS_DEFAULT`, writes such a blob once before it
    // publishes its address, and nothing frees or changes it while the
    // process runs (D314, D683 item 4); bytes need no alignment.
    unsafe { GuestSlice::new(GuestPtr::<u8>::new(addr), len).as_slice_unchecked() }
}

/// The size of the compiled activation context at `addr`: its header's
/// total, the third `u32` (D313). The one place guest DLLs read it
/// (ntdll, kernelbase and comctl32).
pub fn activation_context_total(addr: u64) -> u64 {
    u64::from(GuestPtr::<u32>::new(addr).add(2).read())
}

/// The address of `s`, for a function that only reads it.
pub fn start_of<T>(s: &[T]) -> GuestPtr<T> {
    GuestPtr::new(s.as_ptr() as u64)
}

/// The address of `s`, for a function that fills it in.
pub fn start_of_mut<T>(s: &mut [T]) -> GuestPtr<T> {
    GuestPtr::new(s.as_mut_ptr() as u64)
}

/// Copy `dst.len()` bytes from `src` into `dst` (copy-in).
pub fn read_bytes_into(src: GuestPtr<u8>, dst: &mut [u8]) {
    GuestSlice::new(src, dst.len()).read_into(dst)
}

/// Copy `src` to `dst` (copy-out).
pub fn write_bytes(dst: GuestPtr<u8>, src: &[u8]) {
    GuestSlice::new(dst, src.len()).copy_from(src)
}

/// Guest memory as `pe_core::image` reads a loaded image's headers (D688
/// rule 5): each field copied out through [`GuestPtr`], unaligned. A bad
/// address faults in the guest, as any guest pointer does, so a read never
/// returns an error.
#[derive(Clone, Copy, Debug)]
pub struct GuestImage;

impl pe_core::image::Reader for GuestImage {
    type Error = core::convert::Infallible;

    fn read_u16(&self, at: u64) -> Result<u16, Self::Error> {
        Ok(GuestPtr::<u16>::new(at).read())
    }

    fn read_u32(&self, at: u64) -> Result<u32, Self::Error> {
        Ok(GuestPtr::<u32>::new(at).read())
    }
}

/// The NUL-terminated UTF-16 string at `p`, the NUL not included: its
/// length is [`wcslen`]'s, and its units are read unaligned by
/// [`GuestSlice::iter`] or copied by [`to_vec_in!`](crate::to_vec_in).
pub fn wide_str(p: GuestPtr<u16>) -> GuestSlice<u16> {
    GuestSlice::new(p, wcslen(p.addr()))
}

/// `to_vec_in!(slice, alloc)`: the elements of a [`GuestSlice`] copied into
/// a `Vec` of `alloc` (`ProcessHeap`, `SecretHeap`), or `None` when the
/// allocator has no memory, so the failure stays an error the caller
/// reports (D682 item 8). A macro, as [`try_box!`](crate::try_box) is: for a
/// DLL that links `alloc`.
#[macro_export]
macro_rules! to_vec_in {
    ($slice:expr, $alloc:expr) => {{
        let slice: $crate::ptr::GuestSlice<_> = $slice;
        let mut v = ::alloc::vec::Vec::new_in($alloc);
        match v.try_reserve_exact(slice.len()) {
            Ok(()) => {
                v.extend(slice.iter());
                Some(v)
            }
            Err(_) => None,
        }
    }};
}

// ------------------------------------------------------------ atomics (M6)
//
// The synchronization objects of the guest DLLs (critical sections, SRW
// locks, condition variables, the address waits) are words in guest
// memory. These are the interlocked operations on them, sequentially
// consistent as the `Interlocked*` functions are. Each address must be
// naturally aligned (a misaligned one faults, as `lock` prefixes do not on
// x86 but Windows documents the requirement).

fn atomic_u64<'a>(addr: u64) -> &'a AtomicU64 {
    // SAFETY: guest-pointer contract above; the word is naturally aligned
    // and only accessed atomically while it is used for synchronization.
    unsafe { AtomicU64::from_ptr(addr as *mut u64) }
}

fn atomic_u32<'a>(addr: u64) -> &'a core::sync::atomic::AtomicU32 {
    // SAFETY: as for `atomic_u64`, for a naturally aligned 32-bit word.
    unsafe { core::sync::atomic::AtomicU32::from_ptr(addr as *mut u32) }
}

pub fn load_u64(addr: u64) -> u64 {
    atomic_u64(addr).load(Ordering::SeqCst)
}

pub fn store_u64(addr: u64, v: u64) {
    atomic_u64(addr).store(v, Ordering::SeqCst)
}

/// A release store, for a word only its lock's owner touches: a plain
/// `mov` on x86, where a sequentially consistent store is an `xchg`.
pub fn store_u64_release(addr: u64, v: u64) {
    atomic_u64(addr).store(v, Ordering::Release)
}

/// Returns the previous value.
pub fn swap_u64(addr: u64, v: u64) -> u64 {
    atomic_u64(addr).swap(v, Ordering::SeqCst)
}

/// Returns the previous value.
pub fn fetch_add_u64(addr: u64, v: u64) -> u64 {
    atomic_u64(addr).fetch_add(v, Ordering::SeqCst)
}

/// Returns the previous value.
pub fn fetch_or_u64(addr: u64, v: u64) -> u64 {
    atomic_u64(addr).fetch_or(v, Ordering::SeqCst)
}

/// Returns the previous value.
pub fn fetch_and_u64(addr: u64, v: u64) -> u64 {
    atomic_u64(addr).fetch_and(v, Ordering::SeqCst)
}

/// True if the word held `old` and now holds `new`.
pub fn cas_u64(addr: u64, old: u64, new: u64) -> bool {
    atomic_u64(addr).compare_exchange(old, new, Ordering::SeqCst, Ordering::SeqCst).is_ok()
}

/// Compare-and-swap, sequentially consistent: `Err` with what the word held
/// when it did not hold `old`.
#[inline]
pub fn cas_u64_seen(addr: u64, old: u64, new: u64) -> Result<(), u64> {
    atomic_u64(addr).compare_exchange(old, new, Ordering::SeqCst, Ordering::SeqCst).map(drop)
}

#[inline]
pub fn load_u32(addr: u64) -> u32 {
    atomic_u32(addr).load(Ordering::SeqCst)
}

pub fn store_u32(addr: u64, v: u32) {
    atomic_u32(addr).store(v, Ordering::SeqCst)
}

#[inline]
pub fn load_u32_relaxed(addr: u64) -> u32 {
    atomic_u32(addr).load(Ordering::Relaxed)
}

#[inline]
pub fn store_u32_relaxed(addr: u64, v: u32) {
    atomic_u32(addr).store(v, Ordering::Relaxed)
}

#[inline]
pub fn load_u64_relaxed(addr: u64) -> u64 {
    atomic_u64(addr).load(Ordering::Relaxed)
}

#[inline]
pub fn store_u64_relaxed(addr: u64, v: u64) {
    atomic_u64(addr).store(v, Ordering::Relaxed)
}

/// Returns the previous value.
pub fn swap_u32(addr: u64, v: u32) -> u32 {
    atomic_u32(addr).swap(v, Ordering::SeqCst)
}

/// Returns the previous value.
pub fn fetch_add_u32(addr: u64, v: u32) -> u32 {
    atomic_u32(addr).fetch_add(v, Ordering::SeqCst)
}

/// True if the word held `old` and now holds `new`.
pub fn cas_u32(addr: u64, old: u32, new: u32) -> bool {
    atomic_u32(addr).compare_exchange(old, new, Ordering::SeqCst, Ordering::SeqCst).is_ok()
}

// Pointer-sized words, atomically: the `u64` forms on x64, 4-byte words on
// x86 (D1131). Values are zero-extended; wider ones are truncated.

fn atomic_ptr<'a>(addr: u64) -> &'a core::sync::atomic::AtomicUsize {
    // SAFETY: as for `atomic_u64`, for a naturally aligned pointer-sized word.
    unsafe { core::sync::atomic::AtomicUsize::from_ptr(addr as *mut usize) }
}

#[inline]
pub fn load_ptr(addr: u64) -> u64 {
    atomic_ptr(addr).load(Ordering::SeqCst) as u64
}

pub fn store_ptr(addr: u64, v: u64) {
    atomic_ptr(addr).store(v as usize, Ordering::SeqCst)
}

/// As [`store_u64_release`].
pub fn store_ptr_release(addr: u64, v: u64) {
    atomic_ptr(addr).store(v as usize, Ordering::Release)
}

/// Returns the previous value.
pub fn swap_ptr(addr: u64, v: u64) -> u64 {
    atomic_ptr(addr).swap(v as usize, Ordering::SeqCst) as u64
}

/// Returns the previous value.
pub fn fetch_add_ptr(addr: u64, v: u64) -> u64 {
    atomic_ptr(addr).fetch_add(v as usize, Ordering::SeqCst) as u64
}

/// Returns the previous value.
pub fn fetch_or_ptr(addr: u64, v: u64) -> u64 {
    atomic_ptr(addr).fetch_or(v as usize, Ordering::SeqCst) as u64
}

/// Returns the previous value.
pub fn fetch_and_ptr(addr: u64, v: u64) -> u64 {
    atomic_ptr(addr).fetch_and(v as usize, Ordering::SeqCst) as u64
}

/// True if the word held `old` and now holds `new`.
pub fn cas_ptr(addr: u64, old: u64, new: u64) -> bool {
    atomic_ptr(addr).compare_exchange(old as usize, new as usize, Ordering::SeqCst, Ordering::SeqCst).is_ok()
}

/// As [`cas_u64_seen`].
#[inline]
pub fn cas_ptr_seen(addr: u64, old: u64, new: u64) -> Result<(), u64> {
    atomic_ptr(addr)
        .compare_exchange(old as usize, new as usize, Ordering::SeqCst, Ordering::SeqCst)
        .map(drop)
        .map_err(|v| v as u64)
}

/// The width of a pointer-sized word, in bytes (8 on x64, 4 on x86).
pub const PTR_BYTES: u64 = core::mem::size_of::<usize>() as u64;

/// `cmpxchg16b` on the 16-byte aligned pair at `addr` (low word first):
/// if it holds `old`, store `new`. Returns whether it did and the value it
/// held.
#[cfg(target_arch = "x86_64")]
pub fn cas_u128(addr: u64, old: (u64, u64), new: (u64, u64)) -> (bool, (u64, u64)) {
    let (mut lo, mut hi) = old;
    let ok: u64;
    // SAFETY: guest-pointer contract above; `cmpxchg16b` needs a 16-byte
    // aligned operand, which callers (SList headers) guarantee as Windows
    // requires. RBX cannot be an operand, so the new low word goes through
    // R8 and RBX is restored after. Every operand is a fixed register:
    // with `in(reg)` the compiler may pick RBX itself for one of them.
    unsafe {
        core::arch::asm!(
            "xor r9d, r9d",
            "xchg rbx, r8",
            "lock cmpxchg16b xmmword ptr [rdi]",
            "setz r9b",
            "mov rbx, r8",
            in("rdi") addr,
            inout("r8") new.0 => _,
            out("r9") ok,
            inout("rax") lo,
            inout("rdx") hi,
            in("rcx") new.1,
            options(nostack),
        )
    };
    (ok != 0, (lo, hi))
}

/// A full memory barrier (`MemoryBarrier`).
pub fn fence() {
    core::sync::atomic::fence(Ordering::SeqCst);
}

// ------------------------------------------------------------ guest calls

/// An `extern "system" fn` or `extern "C" fn` pointer type, of up to ten
/// arguments, that code at a guest address can have (D682 item 9). The two are
/// one convention on x64, and `stdcall` and `cdecl` on x86 (D1150).
pub trait Signature: Copy {
    /// The arguments, as a tuple.
    type Args;
    /// The result.
    type Output;
    /// Call the code at `addr` with `args`; see [`GuestFn::call`].
    fn call_at(addr: u64, args: Self::Args) -> Self::Output;
    /// Where the function is; see [`FnPtr::of`].
    fn address(self) -> u64;
}

/// An argument type a callback may take (D1127). On x64 every type; on
/// i686 only those with a 32-bit meaning, so a callback still typed with a
/// `u64` pointer fails to compile there instead of passing 8 bytes. A
/// genuinely 64-bit argument goes through [`Arg64`].
pub trait Arg32 {}

#[cfg(not(target_arch = "x86"))]
impl<T> Arg32 for T {}

#[cfg(target_arch = "x86")]
impl Arg32 for u32 {}
#[cfg(target_arch = "x86")]
impl Arg32 for i32 {}
#[cfg(target_arch = "x86")]
impl Arg32 for usize {}
#[cfg(target_arch = "x86")]
impl Arg32 for u16 {}
#[cfg(target_arch = "x86")]
impl Arg32 for i16 {}
#[cfg(target_arch = "x86")]
impl Arg32 for u8 {}
#[cfg(target_arch = "x86")]
impl Arg32 for i8 {}
#[cfg(target_arch = "x86")]
impl Arg32 for f32 {}
#[cfg(target_arch = "x86")]
impl Arg32 for f64 {}
#[cfg(target_arch = "x86")]
impl Arg32 for Arg64 {}
#[cfg(target_arch = "x86")]
impl Arg32 for () {}
#[cfg(target_arch = "x86")]
impl<T> Arg32 for GuestPtr<T> {}
/// The answer of a function that returns its status.
#[cfg(target_arch = "x86")]
impl Arg32 for nt_types::NtStatus {}
#[cfg(target_arch = "x86")]
impl Arg32 for crate::win32::Win32 {}
/// By value, its 20 bytes on the stack.
#[cfg(target_arch = "x86")]
impl Arg32 for nt_types::abi::PropertyKey {}
/// By value, its 8 bytes on the stack.
#[cfg(target_arch = "x86")]
impl Arg32 for nt_types::abi::Point {}

/// A genuinely 64-bit callback argument (`ULONGLONG`, `LARGE_INTEGER` by
/// value): 8 bytes on both targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Arg64(pub u64);

/// Implements [`Signature`] for `extern "system" fn` and `extern "C" fn` of
/// each argument count. The one place a guest address becomes a function
/// pointer.
macro_rules! signature {
    ($($t:ident $v:ident),*) => {
        signature!(@abi "system" $($t $v),*);
        signature!(@abi "C" $($t $v),*);
    };
    (@abi $abi:literal $($t:ident $v:ident),*) => {
        impl<R: Arg32, $($t: Arg32),*> Signature for extern $abi fn($($t),*) -> R {
            type Args = ($($t,)*);
            type Output = R;
            fn call_at(addr: u64, ($($v,)*): ($($t,)*)) -> R {
                // SAFETY: `addr` is code the program (or the runtime, or an
                // image the DLL loaded) gave for this signature, and calling
                // it with its convention is what Windows does, under
                // the guest-pointer contract: a bad address faults in the
                // guest, as it would on Windows. A function pointer is an
                // address whatever its signature, so the sizes match.
                let f = unsafe { core::mem::transmute::<usize, Self>(addr as usize) };
                f($($v),*)
            }
            fn address(self) -> u64 {
                self as usize as u64
            }
        }
    };
}

signature!();
signature!(A a);
signature!(A a, B b);
signature!(A a, B b, C c);
signature!(A a, B b, C c, D d);
signature!(A a, B b, C c, D d, E e);
signature!(A a, B b, C c, D d, E e, F f);
signature!(A a, B b, C c, D d, E e, F f, G g);
signature!(A a, B b, C c, D d, E e, F f, G g, H h);
signature!(A a, B b, C c, D d, E e, F f, G g, H h, I i);
signature!(A a, B b, C c, D d, E e, F f, G g, H h, I i, J j);
signature!(A a, B b, C c, D d, E e, F f, G g, H h, I i, J j, K k);
signature!(A a, B b, C c, D d, E e, F f, G g, H h, I i, J j, K k, L l);
signature!(A a, B b, C c, D d, E e, F f, G g, H h, I i, J j, K k, L l, M m);

/// Guest code at an address, of signature `F` (an `extern "system" fn`
/// type): a callback the program registered, a provider's table entry, a
/// virtual function of an object the program gave (D682 item 9).
#[repr(transparent)]
pub struct GuestFn<F> {
    addr: u64,
    _sig: PhantomData<F>,
}

impl<F> Clone for GuestFn<F> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<F> Copy for GuestFn<F> {}

impl<F> fmt::Debug for GuestFn<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GuestFn({:#x})", self.addr)
    }
}

impl<F: Signature> GuestFn<F> {
    /// The code at `addr`, which the API contract says has signature `F`.
    pub const fn new(addr: u64) -> Self {
        GuestFn { addr, _sig: PhantomData }
    }

    /// The code's address.
    pub const fn addr(self) -> u64 {
        self.addr
    }

    /// Call it. The guest-pointer contract: a bad address faults in the
    /// guest, as it would on Windows.
    pub fn call(self, args: F::Args) -> F::Output {
        F::call_at(self.addr, args)
    }
}

/// A pointer to a function of signature `F`, or NULL, as a program passes one,
/// keeps one in a structure and gets one back (D1460): pointer-sized, so that an
/// export, an import and a `#[repr(C)]` struct take it as it is. It cannot be
/// called: [`get`](Self::get) gives the [`GuestFn`] to call, unless it is NULL.
#[repr(transparent)]
pub struct FnPtr<F> {
    addr: Ptr,
    // `fn() -> F`: `Send` and `Sync`, as the integer it is.
    _sig: PhantomData<fn() -> F>,
}

const _: () = assert!(size_of::<FnPtr<fn()>>() == size_of::<fn()>());

impl<F> Clone for FnPtr<F> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<F> Copy for FnPtr<F> {}

impl<F> PartialEq for FnPtr<F> {
    fn eq(&self, other: &Self) -> bool {
        self.addr == other.addr
    }
}

impl<F> Eq for FnPtr<F> {}

impl<F> fmt::Debug for FnPtr<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FnPtr({:#x})", self.addr)
    }
}

// SAFETY: a `#[repr(transparent)]` `Ptr`: any address is a value.
unsafe impl<F> Pod for FnPtr<F> {}

#[cfg(target_arch = "x86")]
impl<F> Arg32 for FnPtr<F> {}

impl<F> FnPtr<F> {
    /// The function at `addr`, which the API contract says has signature `F`.
    pub const fn new(addr: u64) -> Self {
        FnPtr { addr: narrow(addr), _sig: PhantomData }
    }

    /// NULL.
    pub const fn null() -> Self {
        FnPtr::new(0)
    }

    pub const fn addr(self) -> u64 {
        nt_types::wide(self.addr)
    }

    pub const fn is_null(self) -> bool {
        self.addr == 0
    }
}

impl<F: Signature> FnPtr<F> {
    /// The pointer to `f`, a function of the DLL's own that other code calls.
    pub fn of(f: F) -> Self {
        FnPtr::new(f.address())
    }

    /// The function to call; `None` for NULL.
    pub const fn get(self) -> Option<GuestFn<F>> {
        if self.is_null() { None } else { Some(GuestFn::new(self.addr())) }
    }
}

/// The vtable of the COM interface pointer `obj`: the address its first
/// pointer-sized word holds, as a `V`, one of `nt_types::abi`'s vtable structs
/// (`IUnknownVtbl`, ...). A method's address is then read by its name with
/// [`field!`](crate::field), never by a slot number.
pub fn vtbl<V>(obj: u64) -> GuestPtr<V> {
    GuestPtr::new(read_ptr(obj))
}

/// A vtable of the DLL's own: the addresses of `N` functions, the program's
/// to call. [`interface!`](crate::interface) makes one and checks its slots.
#[repr(transparent)]
#[derive(Debug)]
pub struct VTable<const N: usize>(pub [*const (); N]);

// SAFETY: the addresses of functions, which nothing writes or reads through.
unsafe impl<const N: usize> Sync for VTable<N> {}

impl<const N: usize> VTable<N> {
    /// Its address, as an object's block holds it.
    pub fn addr(&'static self) -> Ptr {
        narrow(self as *const Self as u64)
    }
}

/// The words of a COM object's block that belong to the program: its
/// interface pointers point at them, and nothing keeps it from writing
/// there. Rust writes them once, before the program knows the address, and
/// never reads them; a method is called through what the program has there.
#[repr(transparent)]
pub struct Heads<T>(core::cell::UnsafeCell<T>);

// SAFETY: there is no way to the value from Rust, so threads that share a
// `Heads` share nothing. The cell says that the words may change under a `&`.
unsafe impl<T> Sync for Heads<T> {}

impl<T> Heads<T> {
    pub const fn new(v: T) -> Heads<T> {
        Heads(core::cell::UnsafeCell::new(v))
    }
}

impl<T> fmt::Debug for Heads<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Heads")
    }
}

/// A `T` in the DLL's own data, zero at first, whose address the program gets:
/// what Windows has in a variable of the DLL, where a program may look for the
/// DLL itself below the address (D1643). Rust reaches it as it does the
/// program's own memory, through [`OwnData::at`].
#[repr(transparent)]
pub struct OwnData<T>(core::cell::UnsafeCell<core::mem::MaybeUninit<T>>);

// SAFETY: there is no reference to the value, only its address, whose reads and
// writes are those of the program's memory.
unsafe impl<T> Sync for OwnData<T> {}

impl<T> OwnData<T> {
    pub const fn zeroed() -> OwnData<T> {
        OwnData(core::cell::UnsafeCell::new(core::mem::MaybeUninit::zeroed()))
    }

    pub fn at(&'static self) -> GuestPtr<T> {
        GuestPtr::new(self.0.get() as u64)
    }
}

impl<T> fmt::Debug for OwnData<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OwnData")
    }
}

/// The `T` whose address is `*addr`, a block [`object_new`] made (D1319, an
/// exception to D688's rule 1). The contract:
///
/// - the block lives as long as the word `addr` is borrowed, because who
///   holds the word holds a counted reference to the block, or is a method's
///   caller's, who does;
/// - what others may write while the reference lives is in a cell or an
///   atomic: the program's words in [`Heads`], the rest in what makes `T`
///   `Sync`;
/// - there is no `&mut T` before [`object_free`].
pub fn object_at<T: Sync>(addr: &u64) -> &T {
    // SAFETY: `*addr` is a live block of a `T` for as long as the borrow
    // lasts (above), aligned for it by its allocation, and nobody has a
    // `&mut` of it.
    unsafe { &*(*addr as *const T) }
}

/// `v` in a new block of `heap`: its address, or `v` again without memory.
pub fn object_new<T, A: core::alloc::Allocator>(v: T, heap: &A) -> Result<u64, T> {
    let Ok(p) = heap.allocate(core::alloc::Layout::new::<T>()) else { return Err(v) };
    let p = p.cast::<T>();
    // SAFETY: `p` is a fresh block with `T`'s layout.
    unsafe { p.write(v) };
    Ok(p.as_ptr() as u64)
}

/// Drop the `T` at `addr` and free its block, which [`object_new`] made in
/// `heap`: at the last release, when nobody holds a reference.
pub fn object_free<T, A: core::alloc::Allocator>(addr: u64, heap: &A) {
    let Some(p) = core::ptr::NonNull::new(addr as *mut T) else { return };
    // SAFETY: the value `object_new` wrote, dropped once: the caller is the
    // last to know the address.
    unsafe { p.drop_in_place() };
    // SAFETY: the block and the layout `object_new` got from the allocator.
    unsafe { heap.deallocate(p.cast(), core::alloc::Layout::new::<T>()) };
}

/// Call guest code at `f` as `ULONG_PTR (WINAPI *)(ULONG_PTR)`: thread
/// start routines, callbacks.
pub fn call1(f: u64, a: u64) -> u64 {
    nt_types::wide(GuestFn::<extern "system" fn(Ptr) -> Ptr>::new(f).call((narrow(a),)))
}

/// As [`call1`], with no argument.
pub fn call0(f: u64) -> u64 {
    nt_types::wide(GuestFn::<extern "system" fn() -> Ptr>::new(f).call(()))
}

/// As [`call1`], with five arguments.
pub fn call5(f: u64, a: u64, b: u64, c: u64, d: u64, e: u64) -> u64 {
    nt_types::wide(GuestFn::<extern "system" fn(Ptr, Ptr, Ptr, Ptr, Ptr) -> Ptr>::new(f).call((
        narrow(a),
        narrow(b),
        narrow(c),
        narrow(d),
        narrow(e),
    )))
}

/// As [`call1`], with six arguments: a Win32 thread-pool I/O callback
/// (D268).
pub fn call6(f: u64, a: u64, b: u64, c: u64, d: u64, e: u64, g6: u64) -> u64 {
    nt_types::wide(GuestFn::<extern "system" fn(Ptr, Ptr, Ptr, Ptr, Ptr, Ptr) -> Ptr>::new(f).call((
        narrow(a),
        narrow(b),
        narrow(c),
        narrow(d),
        narrow(e),
        narrow(g6),
    )))
}

/// As [`call1`], with nine arguments: `CopyFileEx`'s `LPPROGRESS_ROUTINE`
/// (D302).
pub fn call9(f: u64, a: [u64; 9]) -> u64 {
    type Nine = extern "system" fn(Ptr, Ptr, Ptr, Ptr, Ptr, Ptr, Ptr, Ptr, Ptr) -> Ptr;
    let a = a.map(narrow);
    nt_types::wide(GuestFn::<Nine>::new(f).call((a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8])))
}

/// As [`call1`], with two arguments.
pub fn call2(f: u64, a: u64, b: u64) -> u64 {
    nt_types::wide(GuestFn::<extern "system" fn(Ptr, Ptr) -> Ptr>::new(f).call((narrow(a), narrow(b))))
}

/// As [`call1`], with three arguments.
pub fn call3(f: u64, a: u64, b: u64, c: u64) -> u64 {
    nt_types::wide(GuestFn::<extern "system" fn(Ptr, Ptr, Ptr) -> Ptr>::new(f).call((narrow(a), narrow(b), narrow(c))))
}

/// As [`call1`], with four arguments.
pub fn call4(f: u64, a: u64, b: u64, c: u64, d: u64) -> u64 {
    nt_types::wide(GuestFn::<extern "system" fn(Ptr, Ptr, Ptr, Ptr) -> Ptr>::new(f).call((
        narrow(a),
        narrow(b),
        narrow(c),
        narrow(d),
    )))
}

/// The calls above for `__cdecl` callbacks, the C runtime's (D1150): one
/// convention with them on x64, not on x86.
pub mod cdecl {
    use super::{GuestFn, Ptr, narrow};
    use nt_types::wide;

    /// `_initterm`'s `void (*)(void)` and `int (*)(void)` entries (the result
    /// is RAX or EAX).
    pub fn call0(f: u64) -> u64 {
        wide(GuestFn::<extern "C" fn() -> Ptr>::new(f).call(()))
    }

    /// With one argument.
    pub fn call1(f: u64, a: u64) -> u64 {
        wide(GuestFn::<extern "C" fn(Ptr) -> Ptr>::new(f).call((narrow(a),)))
    }

    /// With two arguments: `qsort`'s comparison.
    pub fn call2(f: u64, a: u64, b: u64) -> u64 {
        wide(GuestFn::<extern "C" fn(Ptr, Ptr) -> Ptr>::new(f).call((narrow(a), narrow(b))))
    }

    /// With three arguments.
    pub fn call3(f: u64, a: u64, b: u64, c: u64) -> u64 {
        wide(GuestFn::<extern "C" fn(Ptr, Ptr, Ptr) -> Ptr>::new(f).call((narrow(a), narrow(b), narrow(c))))
    }

    /// With five arguments: the invalid-parameter handler.
    pub fn call5(f: u64, a: u64, b: u64, c: u64, d: u64, e: u64) -> u64 {
        type Five = extern "C" fn(Ptr, Ptr, Ptr, Ptr, Ptr) -> Ptr;
        wide(GuestFn::<Five>::new(f).call((narrow(a), narrow(b), narrow(c), narrow(d), narrow(e))))
    }
}

/// A `va_list`: the slots of a variadic call's arguments, 8 bytes each on
/// Win64 and 4 on x86, where a `long long` or a `double` takes two (D1150).
#[derive(Clone, Copy, Debug)]
pub struct VaList {
    /// The next slot.
    pub at: u64,
}

impl VaList {
    /// The slots from the address `at` on.
    pub const fn new(at: u64) -> VaList {
        VaList { at }
    }

    /// The next slot, zero-extended.
    pub fn arg(&mut self) -> u64 {
        let v = read_ptr(self.at);
        self.at += PTR_BYTES;
        v
    }

    /// The next 8-byte argument.
    pub fn arg64(&mut self) -> u64 {
        let v = read_u64(self.at);
        self.at += 8;
        v
    }

    /// The list `slot` slots on.
    pub const fn skip(self, slot: usize) -> VaList {
        VaList { at: self.at + PTR_BYTES * slot as u64 }
    }
}

// ------------------------------------------------------------ guarded calls (x86)

// `u32 minwine_guarded_call32(u32 *args, u32 count, u32 handler, u32 *caught)`
// (cdecl): `args[0](args[1], ..., args[count - 1])` under a registration of
// its own (x86 SEH is a chain at `fs:[0]`, D1131) whose handler is `handler`.
// ESP comes back from EBP, so a cdecl or a stdcall callee both return here.
//
// `minwine_guarded_caught32(u32 frame, u32 code)` (cdecl): where `handler`
// goes once it has unwound to `frame`, that registration: `*caught` becomes 1
// and the guarded call returns `code`. The registration is 20 bytes below the
// guarded call's EBP, after EBX, ESI and EDI.
#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    r#"
    .text
    .globl _minwine_guarded_call32
    .p2align 4
_minwine_guarded_call32:
    push ebp
    mov ebp, esp
    push ebx
    push esi
    push edi
    push dword ptr [ebp + 16]
    push dword ptr fs:[0]
    mov fs:[0], esp
    mov ebx, [ebp + 8]
    mov ecx, [ebp + 12]
1:
    dec ecx
    jle 2f
    push dword ptr [ebx + 4 * ecx]
    jmp 1b
2:
    call dword ptr [ebx]
minwine_guarded_done32:
    mov ecx, [ebp - 20]
    mov fs:[0], ecx
    lea esp, [ebp - 12]
    pop edi
    pop esi
    pop ebx
    pop ebp
    ret

    .globl _minwine_guarded_caught32
    .p2align 4
_minwine_guarded_caught32:
    mov eax, [esp + 8]
    mov ebp, [esp + 4]
    add ebp, 20
    mov ecx, [ebp + 20]
    mov dword ptr [ecx], 1
    jmp minwine_guarded_done32
"#
);

#[cfg(all(windows, target_arch = "x86"))]
mod guarded32 {
    unsafe extern "C" {
        pub fn minwine_guarded_call32(args: *const u32, count: u32, handler: u32, caught: *mut u32) -> u32;
        pub fn minwine_guarded_caught32(frame: u32, code: u32) -> !;
    }
}

/// An x86 exception handler of a registration:
/// `handler(record, frame, context, dispatcher context)`.
#[cfg(target_arch = "x86")]
pub type Handler32 = extern "system" fn(Ptr, Ptr, Ptr, Ptr) -> u32;

/// Call guest code `f(args...)`, the arguments as the stack words they are
/// (a 64-bit one is two), under a registration of `handler`; `Err(code)` if
/// the handler ended the call with [`guarded_caught32`]. The result is
/// sign-extended, as an `LRESULT` or an `HRESULT` is.
#[cfg(target_arch = "x86")]
pub fn guarded_call32<const N: usize>(handler: Handler32, f: u64, args: [u32; N]) -> Result<u64, u32> {
    #[repr(C)]
    struct Call<const N: usize> {
        f: u32,
        args: [u32; N],
    }
    let call = Call { f: narrow(f), args };
    let mut caught = 0u32;
    #[cfg(windows)]
    {
        // SAFETY: the stub reads the `N + 1` words of `call` (one C layout,
        // no padding: all `u32`), calls `f` under the guest-pointer contract
        // and restores the registers cdecl keeps, ESP and `fs:[0]`, whether it
        // returns or `guarded_caught32` ends it; `caught` outlives the call.
        let r = unsafe {
            guarded32::minwine_guarded_call32(
                core::ptr::from_ref(&call).cast(),
                N as u32 + 1,
                handler as usize as u32,
                &mut caught,
            )
        };
        if caught != 0 { Err(r) } else { Ok(nt_types::wide_s(r)) }
    }
    #[cfg(not(windows))]
    {
        let _ = (&call, &mut caught, handler);
        crate::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
    }
}

/// End the guarded call whose registration is at `frame` with `Err(code)`:
/// for its handler, after `RtlUnwind(frame, ...)`.
#[cfg(target_arch = "x86")]
pub fn guarded_caught32(frame: u64, code: u32) -> ! {
    #[cfg(windows)]
    {
        // SAFETY: `frame` is the registration `minwine_guarded_call32` made,
        // which its handler was given; the frames below it were unwound, and
        // its own is live, so its EBP is 20 bytes above.
        unsafe { guarded32::minwine_guarded_caught32(narrow(frame), code) }
    }
    #[cfg(not(windows))]
    {
        let _ = (frame, code);
        crate::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
    }
}

/// Argument `i` of the guarded call whose registration is at `frame`, for its
/// handler: the call's words are where the stub's first argument points, 28
/// bytes above the registration.
#[cfg(target_arch = "x86")]
pub fn guarded_arg32(frame: u64, i: usize) -> u32 {
    let words = GuestPtr::<GuestPtr<u32>>::new(frame + 28).read();
    words.add(1 + i).read()
}

// ------------------------------------------------------------ frames (x86)

/// Code that runs in another function's frame: the filters, handlers and
/// funclets the x86 compilers emit, which take that function's EBP and no
/// argument (D1150).
#[cfg(target_arch = "x86")]
pub mod frame32 {
    #[cfg(windows)]
    core::arch::global_asm!(
        r#"
    .text
    // u32 minwine_call_frame32(code, ebp) (cdecl): the code's EAX.
    .globl _minwine_call_frame32
    .p2align 4
_minwine_call_frame32:
    push ebp
    push ebx
    push esi
    push edi
    mov eax, [esp + 20]
    mov ebp, [esp + 24]
    call eax
    pop edi
    pop esi
    pop ebx
    pop ebp
    ret

    // minwine_enter_frame32(code, ebp, esp) (cdecl): go to the code, which
    // does not return; ESP stays below this call when `esp` is 0, for code
    // that reloads its own.
    .globl _minwine_enter_frame32
    .p2align 4
_minwine_enter_frame32:
    mov eax, [esp + 4]
    mov ebp, [esp + 8]
    mov ecx, [esp + 12]
    test ecx, ecx
    je 1f
    mov esp, ecx
1:
    xor ebx, ebx
    xor ecx, ecx
    xor edx, edx
    xor esi, esi
    xor edi, edi
    jmp eax

    // u32 minwine_call_this32(method, this, count, args) (cdecl): a thiscall
    // method, `this` in ECX; ESP comes back from EBP.
    .globl _minwine_call_this32
    .p2align 4
_minwine_call_this32:
    push ebp
    mov ebp, esp
    mov ecx, [ebp + 16]
    mov edx, [ebp + 20]
1:
    dec ecx
    js 2f
    push dword ptr [edx + 4 * ecx]
    jmp 1b
2:
    mov ecx, [ebp + 12]
    call dword ptr [ebp + 8]
    mov esp, ebp
    pop ebp
    ret
"#
    );

    #[cfg(windows)]
    unsafe extern "C" {
        fn minwine_call_frame32(code: u32, ebp: u32) -> u32;
        fn minwine_enter_frame32(code: u32, ebp: u32, esp: u32) -> !;
        fn minwine_call_this32(method: u32, this: u32, count: u32, args: *const u32) -> u32;
    }

    /// Call the code at `code` with `ebp`: a filter's or a `__finally`
    /// block's, which returns; its EAX.
    pub fn call(code: u32, ebp: u32) -> u32 {
        #[cfg(windows)]
        {
            // SAFETY: the stub keeps the registers cdecl keeps, EBP among
            // them; the code is guest code its function's tables name, called
            // under the guest-pointer contract with that function's EBP.
            unsafe { minwine_call_frame32(code, ebp) }
        }
        #[cfg(not(windows))]
        {
            let _ = (code, ebp);
            crate::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
        }
    }

    /// Go on at `code` with `ebp`, and `esp` unless that is 0 (the code
    /// reloads its own): an `__except` block's, or the code after a `catch`.
    pub fn enter(code: u32, ebp: u32, esp: u32) -> ! {
        #[cfg(windows)]
        {
            // SAFETY: the stack below the function's frame is unwound (the
            // caller's part), and the code is guest code its tables name,
            // entered as the compiler expects.
            unsafe { minwine_enter_frame32(code, ebp, esp) }
        }
        #[cfg(not(windows))]
        {
            let _ = (code, ebp, esp);
            crate::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
        }
    }

    /// Call the `__thiscall` method at `method` on `this`.
    pub fn call_this(method: u32, this: u32, args: &[u32]) -> u32 {
        #[cfg(windows)]
        {
            // SAFETY: the stub reads `args.len()` words of `args` and takes
            // ESP back from EBP; the method is guest code, called under the
            // guest-pointer contract.
            unsafe { minwine_call_this32(method, this, args.len() as u32, args.as_ptr()) }
        }
        #[cfg(not(windows))]
        {
            let _ = (method, this, args);
            crate::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
        }
    }
}

/// NULL.
impl<T> Default for GuestPtr<T> {
    fn default() -> GuestPtr<T> {
        GuestPtr::null()
    }
}

// ------------------------------------------------------------ small DLLs (D1440)

// SAFETY: a `#[repr(transparent)]` `Handle`.
unsafe impl Pod for crate::handle::FileHandle {}
// SAFETY: as above.
unsafe impl Pod for crate::handle::HHeap {}

// SAFETY: a `#[repr(transparent)]` `SPtr`.
unsafe impl Pod for crate::handle::Socket {}

impl<T: Pod> GuestPtr<T> {
    /// Fault here if the `T` cannot be written, and leave it as it is: for an
    /// out parameter, before the function makes what a fault in the
    /// [`write`](Self::write) at its end would leave behind. (Writing back what
    /// [`read`](Self::read) gave is no such test: the compiler drops it.)
    pub fn probe_write(self) {
        let first = self.addr();
        for byte in [first, first.wrapping_add(size_of::<T>().saturating_sub(1) as u64)] {
            // SAFETY: guest-pointer contract above; a locked OR with 0 changes
            // no bit, and loses no other thread's write.
            unsafe { core::arch::asm!("lock or byte ptr [{p}], 0", p = in(reg) byte as usize, options(nostack)) }
        }
    }
}

/// The calling thread's id (`GetCurrentThreadId`), for a DLL that imports
/// nothing else.
pub fn thread_id() -> u32 {
    use nt_types::abi::ClientId;
    let id = crate::field!(crate::field!(this_teb(), Teb.client_id), ClientId.unique_thread).read();
    nt_types::wide(id) as u32
}

// ------------------------------------------------ what a call owns when it faults

pub use keep::{Building, building, give, give_by, keeping};

/// [`keeping`], as bcrypt has it since D1435, and [`building`] and [`give`] over it.
mod keep {
    use core::ops::Deref;

    #[cfg(any(windows, target_arch = "x86"))]
    use nt_types::abi::{ExceptionRecord, disposition};
    #[cfg(target_arch = "x86")]
    use nt_types::{Ptr, wide};

    use super::{GuestPtr, Pod};

    /// The functions of a [`Kept`], its first field: what the stub calls, and what
    /// the handler of the stub's frame does.
    #[repr(C)]
    struct Frame {
        run: extern "system" fn(GuestPtr<Frame>),
        give_up: extern "system" fn(GuestPtr<Frame>),
    }

    /// A call of [`keeping`]'s: a local of its own.
    #[repr(C)]
    struct Kept<S, R, F> {
        frame: Frame,
        owned: Option<S>,
        body: Option<F>,
        result: Option<R>,
    }

    impl<S, R, F: FnOnce(&mut S) -> R> Kept<S, R, F> {
        fn view(at: GuestPtr<Frame>) -> *mut Self {
            at.addr() as *mut Self
        }

        extern "system" fn run(at: GuestPtr<Frame>) {
            // SAFETY: `at` is the `kept` of the `keeping` that made this function's
            // address, which nothing else uses until this returns.
            let kept = unsafe { &mut *Self::view(at) };
            if let (Some(owned), Some(body)) = (&mut kept.owned, kept.body.take()) {
                kept.result = Some(body(owned));
            }
        }

        /// Drop what the abandoned call owned.
        extern "system" fn give_up(at: GuestPtr<Frame>) {
            // SAFETY: as above, and `keeping`'s frame is above the stub's and not
            // unwound yet; `run`, which had a reference to `owned`, is gone.
            drop(unsafe { (*Self::view(at)).owned.take() });
        }
    }

    /// `body`, during which the call owns `owned`: a guard of a lock that others wait
    /// for, a block of the heap. Then both are the caller's again.
    ///
    /// If `body` faults at the program's memory, the exception is the program's to
    /// handle, as on Windows. A program that repairs the memory and goes on is not
    /// disturbed. One that does not abandons the frames of the call, whose owners
    /// Rust does not drop then; `owned` is dropped, as by C's `__finally`.
    ///
    /// `body` may change what `owned` has, not which memory it has: the compiler
    /// does not know that a fault ends `body`, and may store that later. A `body` that
    /// makes or ends some of it is [`building`]'s.
    pub fn keeping<S, R, F: FnOnce(&mut S) -> R>(owned: S, body: F) -> (S, R) {
        let frame = Frame { run: Kept::<S, R, F>::run, give_up: Kept::<S, R, F>::give_up };
        let mut kept = Kept { frame, owned: Some(owned), body: Some(body), result: None };
        let at = GuestPtr::of(&mut kept).cast::<Frame>();
        #[cfg(all(windows, not(target_arch = "x86")))]
        // SAFETY: the stub calls `run` with `at`, which outlives the call, and returns
        // normally or is unwound with this function's frame.
        unsafe {
            minwine_keeping(at);
        }
        #[cfg(all(windows, target_arch = "x86"))]
        {
            // `unwound` never ends the call, so there is no `Err`.
            let run = Kept::<S, R, F>::run as *const () as u64;
            let _ = super::guarded_call32(unwound, run, [super::narrow(at.addr())]);
        }
        #[cfg(not(windows))]
        (kept.frame.run)(at);
        match (kept.owned, kept.result) {
            (Some(owned), Some(result)) => (owned, result),
            _ => crate::rt::fail_fast(nt_types::NtStatus::INTERNAL_ERROR),
        }
    }

    /// [`keeping`] for a `body` that takes more memory, handles or locks into `owned`, or
    /// lets some go, between its accesses to the program's memory and its calls of
    /// the program's functions: each such [`change`](Building::change) is done when the
    /// next access faults (D1429).
    pub fn building<S, R>(owned: S, body: impl FnOnce(&mut Building<S>) -> R) -> (S, R) {
        keeping(owned, |owned| body(&mut Building(owned)))
    }

    /// What a call of [`building`]'s owns: to be read as it is, and changed by
    /// [`change`](Self::change) alone.
    #[derive(Debug)]
    pub struct Building<'a, S>(&'a mut S);

    impl<S> Building<'_, S> {
        /// `change` what the call owns. It does not touch the program's memory: what comes
        /// from there is read before, and what goes is ended or given away after.
        pub fn change<R>(&mut self, change: impl FnOnce(&mut S) -> R) -> R {
            stored(self.0);
            let result = change(self.0);
            stored(self.0);
            result
        }
    }

    impl<S> Deref for Building<'_, S> {
        type Target = S;

        fn deref(&self) -> &S {
            self.0
        }
    }

    /// Have the compiler store here what it has not stored yet of `owned` and of what
    /// that points to, and store nothing of it here that comes later: this is assembly
    /// that may read and write all of it, for all that the compiler knows. The processor
    /// needs nothing: its exceptions are precise.
    #[inline(always)]
    fn stored<S>(owned: &mut S) {
        // SAFETY: no instruction, only a comment.
        unsafe {
            core::arch::asm!("/* {} */", in(reg) core::ptr::from_mut(owned), options(nostack, preserves_flags));
        }
    }

    /// Give the program the new thing `v` at `out`. `end` ends it, if the
    /// program does not get it because `out` is bad.
    pub fn give<T: Pod>(out: GuestPtr<T>, v: T, end: impl FnOnce()) {
        give_by(|| out.write(v), end);
    }

    /// [`give`] of a thing that takes more than one write: the last one gives
    /// it.
    pub fn give_by(write: impl FnOnce(), end: impl FnOnce()) {
        /// What the program does not have yet.
        struct Unclaimed<F: FnOnce()>(Option<F>);
        impl<F: FnOnce()> Drop for Unclaimed<F> {
            fn drop(&mut self) {
                if let Some(end) = self.0.take() {
                    end();
                }
            }
        }
        let (mut unclaimed, ()) = keeping(Unclaimed(Some(end)), |_| write());
        unclaimed.0 = None;
    }

    // In a section of its own, which a DLL that does not call it does not get; its
    // handler too, which would stay if it were a function of Rust's.
    #[cfg(all(windows, not(target_arch = "x86")))]
    core::arch::global_asm!(
        r#"
    .section .text$minwine_keeping,"xr",one_only,minwine_keeping

    // void minwine_keeping(Frame *at): at->run(at), with `at` in the home space above
    // the callee's, where the handler finds it.
    .globl minwine_keeping
    .def minwine_keeping; .scl 2; .type 32; .endef
    .p2align 4
minwine_keeping:
    .seh_proc minwine_keeping
    .seh_handler minwine_keeping_unwound, @unwind
    sub rsp, 0x38
    .seh_stackalloc 0x38
    .seh_endprologue
    mov [rsp + 0x20], rcx
    call [rcx + {run}]
    nop
    add rsp, 0x38
    ret
    .seh_endproc

    // u32 minwine_keeping_unwound(ExceptionRecord *, u64 frame, ..): once the frame is
    // given up, at->give_up(at), as what its call owned is too.
    .def minwine_keeping_unwound; .scl 3; .type 32; .endef
    .p2align 4
minwine_keeping_unwound:
    .seh_proc minwine_keeping_unwound
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    test dword ptr [rcx + {flags}], {unwind}
    jz 1f
    mov rcx, [rdx + 0x20]
    call [rcx + {give_up}]
1:
    mov eax, {search}
    add rsp, 0x28
    ret
    .seh_endproc
    .text
"#,
        run = const core::mem::offset_of!(Frame, run),
        give_up = const core::mem::offset_of!(Frame, give_up),
        flags = const core::mem::offset_of!(ExceptionRecord, exception_flags),
        unwind = const ExceptionRecord::UNWIND,
        search = const disposition::CONTINUE_SEARCH,
    );

    #[cfg(all(windows, not(target_arch = "x86")))]
    unsafe extern "system" {
        fn minwine_keeping(at: GuestPtr<Frame>);
    }

    /// The exception handler of [`keeping`]'s frame, as `Handler32` has it: once the frame
    /// is given up, what its call owned is too.
    #[cfg(target_arch = "x86")]
    #[cfg_attr(not(windows), allow(dead_code))]
    extern "system" fn unwound(record: Ptr, frame: Ptr, _context: Ptr, _dispatcher: Ptr) -> u32 {
        let record = GuestPtr::<ExceptionRecord>::new(wide(record));
        if field!(record, ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND != 0 {
            let at = GuestPtr::<Frame>::new(wide(super::guarded_arg32(wide(frame), 0)));
            // SAFETY: the stub's argument is the address of `keeping`'s `kept`, whose
            // frame is above it and not unwound yet, and which begins with a `Frame`.
            let give_up = unsafe { (*(at.addr() as *const Frame)).give_up };
            give_up(at);
        }
        disposition::CONTINUE_SEARCH
    }
}
