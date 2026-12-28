//! Process-wide state (M4): the PEB lock, process exit, pointer encoding,
//! the version, processor features, global flags and error modes.

use core::mem::{offset_of, size_of};
use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use nt_types::abi::PebLdrData;
use nt_types::abi::{KuserSharedData, OsVersionInfoExW, Peb, RtlBitmap, RtlCriticalSection, Teb};
use nt_types::layout::KUSER_SHARED_DATA;
use nt_types::{Handle, NtStatus};
use rtl::version::{self, Version};

use crate::critsec;
use crate::heap::HeapBlock;
use crate::ptr::{self, GuestPtr, GuestSlice, addr_of, peb, write_u32};
use crate::stubs;
use nt_types::Ptr;

/// Set up what the process-wide functions need, once the heap exists:
/// `PEB.FastPebLock`, `PEB.LoaderLock` (D791) and the TLS bitmaps
/// `PEB.TlsBitmap` and `PEB.TlsExpansionBitmap` (kernelbase's `TlsAlloc`
/// uses them).
pub(crate) fn init() -> bool {
    let peb = peb();
    let lock = HeapBlock::new_zeroed(size_of::<RtlCriticalSection>() as u64);
    let bitmaps = HeapBlock::new_zeroed(size_of::<TlsBitmaps>() as u64);
    let loader = HeapBlock::new_zeroed(size_of::<RtlCriticalSection>() as u64);
    let (Some(lock), Some(bitmaps), Some(loader)) = (lock, bitmaps, loader) else { return false };
    // The loader lock the guest sees (D791): the runtime's lock stays the
    // real one and writes its owner here at each change; nothing in
    // minwine enters this section.
    let loader = loader.into_raw();
    critsec::RtlInitializeCriticalSection(GuestPtr::new(loader));
    field!(peb, Peb.loader_lock).write(nt_types::narrow(loader));
    // The PEB's for the rest of the process.
    let (lock, bitmaps) = (lock.into_raw(), GuestPtr::<RtlBitmap>::new(bitmaps.into_raw()));
    critsec::RtlInitializeCriticalSection(GuestPtr::new(lock));
    field!(peb, Peb.fast_peb_lock).write(nt_types::narrow(lock));
    let (tls, expansion) = (bitmaps, bitmaps.add(1));
    let (tls_bits, expansion_bits) = (field!(peb, Peb.tls_bitmap_bits), field!(peb, Peb.tls_expansion_bitmap_bits));
    tls.write(RtlBitmap { size_of_bitmap: 64, _pad0: Default::default(), buffer: nt_types::narrow(tls_bits.addr()) });
    expansion.write(RtlBitmap {
        size_of_bitmap: 1024,
        _pad0: Default::default(),
        buffer: nt_types::narrow(expansion_bits.addr()),
    });
    field!(peb, Peb.tls_bitmap).write(nt_types::narrow(tls.addr()));
    field!(peb, Peb.tls_expansion_bitmap).write(nt_types::narrow(expansion.addr()));
    true
}

/// The block of the PEB's two `RTL_BITMAP`s, `TlsBitmap` then
/// `TlsExpansionBitmap`: 32 bytes of the process heap, a size a program
/// can see in a heap walk (D688 rule 3).
type TlsBitmaps = [RtlBitmap; 2];
const _: () = assert!(size_of::<TlsBitmaps>() == nt_types::pick(32, 16));

/// The PEB lock, `None` before [`init`].
pub(crate) fn peb_lock() -> Option<GuestPtr<RtlCriticalSection>> {
    let lock = GuestPtr::new(nt_types::wide(field!(peb(), Peb.fast_peb_lock).read()));
    (!lock.is_null()).then_some(lock)
}

/// `VOID RtlAcquirePebLock(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAcquirePebLock() {
    if let Some(lock) = peb_lock() {
        critsec::RtlEnterCriticalSection(lock);
    }
}

/// `VOID RtlReleasePebLock(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlReleasePebLock() {
    if let Some(lock) = peb_lock() {
        critsec::RtlLeaveCriticalSection(lock);
    }
}

/// `LOGICAL RtlTryAcquirePebLock(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTryAcquirePebLock() -> u32 {
    peb_lock().map_or(1, |lock| critsec::RtlTryEnterCriticalSection(lock))
}

/// `VOID RtlExitUserProcess(NTSTATUS ExitStatus)`: the other threads end,
/// the DLLs get `DLL_PROCESS_DETACH`, then the process ends. The loader
/// lock, the PEB lock and the process heap's lock are taken first, so no
/// other thread is stopped while it holds one (D72, D75); the loader lock
/// stays held through the detach calls. If one of them will never be free,
/// its owner ended or suspended by another thread, the process ends without
/// the detach calls (D1106, [`crate::exit`]).
#[unsafe(no_mangle)]
pub extern "system" fn RtlExitUserProcess(status: u32) -> ! {
    // Before anything is locked or detached, so the stack is the caller's
    // (D853).
    if crate::except::exit_stack_wanted(status) {
        crate::except::log_exit_stack(status);
    }
    if !crate::exit::take_locks() {
        stubs::NtTerminateProcess(nt_types::narrow(Handle::NULL.0), status);
        stubs::NtTerminateProcess(nt_types::narrow(Handle::CURRENT_PROCESS.0), status);
        guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
    }
    stubs::NtTerminateProcess(nt_types::narrow(Handle::NULL.0), status);
    crate::exit::others_ended(status);
    crate::sync::discard_terminated_waiters();
    crate::heap::RtlUnlockHeap(nt_types::narrow(crate::heap::process_heap()));
    RtlReleasePebLock();
    // Before the DLLs' detach notifications, whose destructors may free a
    // block twice (D1079).
    crate::heap::begin_exit();
    stubs::LdrShutdownProcess();
    stubs::NtTerminateProcess(nt_types::narrow(Handle::CURRENT_PROCESS.0), status);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `BOOLEAN RtlDllShutdownInProgress(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDllShutdownInProgress() -> u8 {
    let ldr = GuestPtr::<PebLdrData>::new(nt_types::wide(field!(peb(), Peb.ldr).read()));
    if ldr.is_null() { 0 } else { (field!(ldr, PebLdrData.shutdown_in_progress).read() != 0) as u8 }
}

// ------------------------------------------------------------ pointers

/// `KUSER_SHARED_DATA`.
fn kusd() -> GuestPtr<KuserSharedData> {
    GuestPtr::new(KUSER_SHARED_DATA)
}

static COOKIE: AtomicU64 = AtomicU64::new(0);

/// The process cookie (`ProcessCookie`), fetched once; bit 32 marks it
/// fetched.
pub(crate) fn cookie() -> u32 {
    let c = COOKIE.load(Ordering::Relaxed);
    if c != 0 {
        return c as u32;
    }
    let mut v = 0u32;
    let s = stubs::NtQueryInformationProcess(
        nt_types::narrow(Handle::CURRENT_PROCESS.0),
        nt_types::memory::PROCESS_COOKIE,
        nt_types::narrow(addr_of(&mut v)),
        4,
        0,
    );
    if s != 0 {
        v = 0;
    }
    COOKIE.store(v as u64 | 1 << 32, Ordering::Relaxed);
    v
}

/// `PVOID RtlEncodePointer(PVOID Ptr)`: rotated by the cookie's low six
/// bits after an XOR with it, as Windows encodes.
#[unsafe(no_mangle)]
pub extern "system" fn RtlEncodePointer(ptr: Ptr) -> u64 {
    // In the pointer's width: 32-bit code's pointers rotate within 32 bits
    // (D1131).
    let c = cookie() as Ptr;
    nt_types::wide((ptr ^ c).rotate_right(c as u32 & (Ptr::BITS - 1)))
}

/// `PVOID RtlDecodePointer(PVOID Ptr)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDecodePointer(ptr: Ptr) -> u64 {
    let c = cookie() as Ptr;
    nt_types::wide(ptr.rotate_left(c as u32 & (Ptr::BITS - 1)) ^ c)
}

/// `PVOID RtlEncodeSystemPointer(PVOID Ptr)`: XOR with
/// `KUSER_SHARED_DATA.Cookie`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlEncodeSystemPointer(ptr: Ptr) -> u64 {
    let ptr = nt_types::wide(ptr);
    ptr ^ field!(kusd(), KuserSharedData.cookie).read() as u64
}

/// `PVOID RtlDecodeSystemPointer(PVOID Ptr)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDecodeSystemPointer(ptr: Ptr) -> u64 {
    let ptr = nt_types::wide(ptr);
    RtlEncodeSystemPointer(nt_types::narrow(ptr))
}

// ------------------------------------------------------------ version

/// The real version (D587, D595): 10.0.26100, a workstation. The suite
/// mask and product type are the client's, as its run of `m9_version_probe`
/// shows them (`rtl-get-version-exw ... suite=0x100 product=1`, D604);
/// Server 2025 answers 0x190 and 3.
pub(crate) const VERSION: Version = Version {
    major: nt_types::layout::OS_MAJOR,
    minor: nt_types::layout::OS_MINOR,
    build: nt_types::layout::OS_BUILD,
    platform: 2,
    sp_major: 0,
    sp_minor: 0,
    // VER_SUITE_SINGLEUSERTS, the client's (D604; its KUSER_SHARED_DATA
    // mask also has VER_SUITE_TERMINAL); the oracle's Wine reports 0 (D602).
    suite: 0x100,
    product_type: 1,
};

/// `sizeof(OSVERSIONINFOW)`: the EX form up to `wServicePackMajor`.
const OSVERSIONINFOW_SIZE: u32 = offset_of!(OsVersionInfoExW, service_pack_major) as u32;
/// `sizeof(OSVERSIONINFOEXW)`.
const OSVERSIONINFOEXW_SIZE: u32 = size_of::<OsVersionInfoExW>() as u32;

/// Fill an `OSVERSIONINFO(EX)W` at `info` (its size field says which) with
/// `v`. False for any other size. Field by field, up to the size the
/// caller gave (D688 rule 10).
pub(crate) fn fill_version(info: u64, v: &Version) -> bool {
    let i = GuestPtr::<OsVersionInfoExW>::new(info);
    let size = field!(i, OsVersionInfoExW.os_version_info_size).read();
    if size != OSVERSIONINFOW_SIZE && size != OSVERSIONINFOEXW_SIZE {
        return false;
    }
    field!(i, OsVersionInfoExW.major_version).write(v.major);
    field!(i, OsVersionInfoExW.minor_version).write(v.minor);
    field!(i, OsVersionInfoExW.build_number).write(v.build);
    field!(i, OsVersionInfoExW.platform_id).write(v.platform);
    GuestSlice::from(field!(i, OsVersionInfoExW.csd_version)).fill(0);
    if size == OSVERSIONINFOEXW_SIZE {
        field!(i, OsVersionInfoExW.service_pack_major).write(v.sp_major);
        field!(i, OsVersionInfoExW.service_pack_minor).write(v.sp_minor);
        field!(i, OsVersionInfoExW.suite_mask).write(v.suite);
        field!(i, OsVersionInfoExW.product_type).write(v.product_type);
        field!(i, OsVersionInfoExW.reserved).write(0);
    }
    true
}

/// Read the fields of an `OSVERSIONINFOEXW` for comparison: these only,
/// not the string or the reserved byte.
pub(crate) fn read_version(info: u64) -> Version {
    let i = GuestPtr::<OsVersionInfoExW>::new(info);
    Version {
        major: field!(i, OsVersionInfoExW.major_version).read(),
        minor: field!(i, OsVersionInfoExW.minor_version).read(),
        build: field!(i, OsVersionInfoExW.build_number).read(),
        platform: field!(i, OsVersionInfoExW.platform_id).read(),
        sp_major: field!(i, OsVersionInfoExW.service_pack_major).read(),
        sp_minor: field!(i, OsVersionInfoExW.service_pack_minor).read(),
        suite: field!(i, OsVersionInfoExW.suite_mask).read(),
        product_type: field!(i, OsVersionInfoExW.product_type).read(),
    }
}

/// `NTSTATUS RtlGetVersion(PRTL_OSVERSIONINFOW lpVersionInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetVersion(info: Ptr) -> u32 {
    let info = nt_types::wide(info);
    if fill_version(info, &VERSION) { NtStatus::SUCCESS.to_raw() } else { NtStatus::INVALID_PARAMETER.to_raw() }
}

/// `VOID RtlGetNtVersionNumbers(PULONG Major, PULONG Minor, PULONG Build)`:
/// the build has the free-build marker 0xF in its top nibble.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetNtVersionNumbers(major: Ptr, minor: Ptr, build: Ptr) {
    let major = nt_types::wide(major);
    let minor = nt_types::wide(minor);
    let build = nt_types::wide(build);
    if major != 0 {
        write_u32(major, VERSION.major);
    }
    if minor != 0 {
        write_u32(minor, VERSION.minor);
    }
    if build != 0 {
        write_u32(build, VERSION.build | 0xF000_0000);
    }
}

/// `NTSTATUS RtlVerifyVersionInfo(PRTL_OSVERSIONINFOEXW VersionInfo, ULONG TypeMask,
/// ULONGLONG ConditionMask)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlVerifyVersionInfo(info: Ptr, type_mask: u32, conditions: u64) -> u32 {
    let info = nt_types::wide(info);
    match version::verify(&VERSION, &read_version(info), type_mask, conditions) {
        Ok(()) => NtStatus::SUCCESS.to_raw(),
        Err(s) => s.to_raw(),
    }
}

/// `ULONGLONG VerSetConditionMask(ULONGLONG ConditionMask, ULONG TypeMask, UCHAR Condition)`
#[unsafe(no_mangle)]
pub extern "system" fn VerSetConditionMask(mask: u64, type_mask: u32, condition: u8) -> u64 {
    version::set_condition(mask, type_mask, condition)
}

/// `BOOLEAN RtlGetNtProductType(PNT_PRODUCT_TYPE NtProductType)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetNtProductType(product: Ptr) -> u8 {
    let product = nt_types::wide(product);
    if product != 0 {
        write_u32(product, VERSION.product_type as u32);
    }
    1
}

// ------------------------------------------------------------ system

/// `BOOLEAN RtlIsProcessorFeaturePresent(ULONG ProcessorFeature)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsProcessorFeaturePresent(feature: u32) -> u8 {
    let features = GuestSlice::from(field!(kusd(), KuserSharedData.processor_features));
    if feature as usize >= features.len() {
        return 0;
    }
    (features.get(feature as usize) != 0) as u8
}

/// `ULONG RtlGetCurrentProcessorNumber(VOID)`: the guest is not told where
/// it runs; one processor answers.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetCurrentProcessorNumber() -> u32 {
    0
}

/// `VOID RtlGetCurrentProcessorNumberEx(PPROCESSOR_NUMBER ProcessorNumber)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetCurrentProcessorNumberEx(number: Ptr) {
    let number = nt_types::wide(number);
    if number != 0 {
        write_u32(number, 0);
    }
}

/// `ULONG RtlGetNtGlobalFlags(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetNtGlobalFlags() -> u32 {
    field!(peb(), Peb.nt_global_flag).read()
}

/// `ULONG RtlGetThreadErrorMode(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetThreadErrorMode() -> u32 {
    field!(ptr::this_teb(), Teb.hard_error_mode).read()
}

/// `NTSTATUS RtlSetThreadErrorMode(ULONG NewMode, PULONG OldMode)`: the
/// `RTL_ERRORMODE_*` bits (`FAILCRITICALERRORS` 0x10, `NOGPFAULTERRORBOX`
/// 0x20, `NOOPENFILEERRORBOX` 0x40); kernelbase converts the `SEM_*` ones.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetThreadErrorMode(mode: u32, old: Ptr) -> u32 {
    let old = nt_types::wide(old);
    if mode & !0x70 != 0 {
        return NtStatus::INVALID_PARAMETER_1.to_raw();
    }
    let at = field!(ptr::this_teb(), Teb.hard_error_mode);
    if old != 0 {
        write_u32(old, at.read());
    }
    at.write(mode);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlGetNativeSystemInformation(...)`: x64 is native, so the
/// same as `NtQuerySystemInformation`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetNativeSystemInformation(class: u32, info: Ptr, length: u32, ret: Ptr) -> u32 {
    let info = nt_types::wide(info);
    let ret = nt_types::wide(ret);
    stubs::NtQuerySystemInformation(class, nt_types::narrow(info), length, nt_types::narrow(ret))
}
