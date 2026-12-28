//! The version as a program sees it, and the system.
//!
//! `GetVersion`, `GetVersionEx` and `VerifyVersionInfo` report 6.2.9200,
//! as Windows (and the oracle) does for a program without a compatibility
//! manifest naming Windows 10 (D59), and whose image header does not name
//! Windows 10 as its operating system version (D799, native run
//! 48656215886). `RtlGetVersion` and the PEB keep the real 10.0.26100
//! (D595).

use core::mem::{offset_of, size_of};

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{
    OsVersionInfoExA, OsVersionInfoExW, SystemBasicInformation, SystemInfo, SystemProcessorInformation,
};
use rtl::version::Version;

use crate::answer::*;
use crate::nt::imports as ntdll;
use crate::ptr::{self, GuestPtr, GuestSlice};

/// What a program without a manifest is told: Windows 8, 6.2.9200.
const WIN8: Version =
    Version { major: 6, minor: 2, build: 9200, platform: 2, sp_major: 0, sp_minor: 0, suite: 0x100, product_type: 1 };

/// The executable's `MajorOperatingSystemVersion` and
/// `MinorOperatingSystemVersion`, (0, 0) without a readable header.
fn image_os_version() -> (u16, u16) {
    use nt_types::abi::Peb;
    use pe_core::image::{ImageDosHeader, ImageNtHeaders64};
    let image = field!(ptr::peb(), Peb.image_base_address).read();
    if image == 0 {
        return (0, 0);
    }
    let dos = GuestPtr::<ImageDosHeader>::new(nt_types::wide(image)).read();
    if dos.e_magic != 0x5A4D {
        return (0, 0);
    }
    let nt =
        GuestPtr::<ImageNtHeaders64>::new(nt_types::wide(image + nt_types::narrow(u64::from(dos.e_lfanew)))).read();
    (nt.optional_header.major_operating_system_version, nt.optional_header.minor_operating_system_version)
}

/// The version a program is told (D799), worked out once: the higher of
/// what the process manifest's `supportedOS` selects (D314, run r1) and
/// what the executable's operating system version in its optional header
/// names. Native run 48656215886 observed both: OS version 10.0 without a
/// manifest gets 10.0, 6.0 gets 6.2, and the subsystem version plays no
/// part. That an OS version of 6.3 gets 6.3 is inferred (not observed).
fn compat() -> Version {
    use core::sync::atomic::{AtomicU8, Ordering};
    static OS: AtomicU8 = AtomicU8::new(0);
    let os = match OS.load(Ordering::Relaxed) {
        0 => {
            let manifest = match manifest::policy::os(crate::actctx::process_blob().as_ref()) {
                manifest::policy::Os::Win8 => 1,
                manifest::policy::Os::Win81 => 2,
                manifest::policy::Os::Win10 => 3,
            };
            let image = match image_os_version() {
                (major, _) if major >= 10 => 3,
                (6, minor) if minor >= 3 => 2,
                _ => 1,
            };
            let v = manifest.max(image);
            OS.store(v, Ordering::Relaxed);
            v
        }
        v => v,
    };
    use nt_types::layout::{OS_BUILD, OS_MAJOR, OS_MINOR};
    match os {
        3 => Version { major: OS_MAJOR, minor: OS_MINOR, build: OS_BUILD, ..WIN8 },
        2 => Version { major: 6, minor: 3, build: 9600, ..WIN8 },
        _ => WIN8,
    }
}

/// `DWORD GetVersion(void)`: build << 16 | minor << 8 | major.
#[unsafe(no_mangle)]
pub extern "system" fn GetVersion() -> u32 {
    let c = compat();
    c.build << 16 | c.minor << 8 | c.major
}

/// `sizeof(OSVERSIONINFOW)` (276): the EX form up to `wServicePackMajor`.
const OSVERSIONINFOW_SIZE: u32 = offset_of!(OsVersionInfoExW, service_pack_major) as u32;
/// `sizeof(OSVERSIONINFOEXW)` (284).
const OSVERSIONINFOEXW_SIZE: u32 = size_of::<OsVersionInfoExW>() as u32;
/// `sizeof(OSVERSIONINFOA)` (148).
const OSVERSIONINFOA_SIZE: u32 = offset_of!(OsVersionInfoExA, service_pack_major) as u32;
/// `sizeof(OSVERSIONINFOEXA)` (156).
const OSVERSIONINFOEXA_SIZE: u32 = size_of::<OsVersionInfoExA>() as u32;

/// The version to the structure at `$info`, field by field, up to the size the caller
/// gave: `dwOSVersionInfoSize` is not written, nor the EX fields of the short form.
macro_rules! version_ex {
    ($info:expr, $S:ident, $short:expr, $long:expr) => {{
        let i = $info;
        let size = field!(i, $S.os_version_info_size).read();
        if size != $short && size != $long {
            return boolean(Err(Win32::INSUFFICIENT_BUFFER));
        }
        let c = compat();
        field!(i, $S.major_version).write(c.major);
        field!(i, $S.minor_version).write(c.minor);
        field!(i, $S.build_number).write(c.build);
        field!(i, $S.platform_id).write(c.platform);
        GuestSlice::from(field!(i, $S.csd_version)).fill(0);
        if size == $long {
            field!(i, $S.service_pack_major).write(0);
            field!(i, $S.service_pack_minor).write(0);
            field!(i, $S.suite_mask).write(c.suite);
            field!(i, $S.product_type).write(c.product_type);
            field!(i, $S.reserved).write(0);
        }
        1
    }};
}

/// `BOOL GetVersionExW(LPOSVERSIONINFOW lpVersionInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn GetVersionExW(info: GuestPtr<OsVersionInfoExW>) -> u32 {
    version_ex!(info, OsVersionInfoExW, OSVERSIONINFOW_SIZE, OSVERSIONINFOEXW_SIZE)
}

/// `BOOL GetVersionExA(LPOSVERSIONINFOA lpVersionInformation)`: as
/// [`GetVersionExW`], over the ANSI layout.
#[unsafe(no_mangle)]
pub extern "system" fn GetVersionExA(info: GuestPtr<OsVersionInfoExA>) -> u32 {
    version_ex!(info, OsVersionInfoExA, OSVERSIONINFOA_SIZE, OSVERSIONINFOEXA_SIZE)
}

/// `ERROR_OLD_WIN_VERSION`: what a failed `VerifyVersionInfo` sets.
const OLD_WIN_VERSION: Win32 = Win32(1150);

fn verify(wanted: &Version, type_mask: u32, conditions: u64) -> u32 {
    boolean(rtl::version::verify(&compat(), wanted, type_mask, conditions).map_err(|status| match status {
        // Also a type without a condition (run B29).
        NtStatus::REVISION_MISMATCH => OLD_WIN_VERSION,
        _ if type_mask != 0 => OLD_WIN_VERSION,
        _ => BAD_ARGUMENTS,
    }))
}

/// The version in the structure at `$info`.
macro_rules! wanted {
    ($info:expr, $S:ident) => {{
        let i = $info;
        Version {
            major: field!(i, $S.major_version).read(),
            minor: field!(i, $S.minor_version).read(),
            build: field!(i, $S.build_number).read(),
            platform: field!(i, $S.platform_id).read(),
            sp_major: field!(i, $S.service_pack_major).read(),
            sp_minor: field!(i, $S.service_pack_minor).read(),
            suite: field!(i, $S.suite_mask).read(),
            product_type: field!(i, $S.product_type).read(),
        }
    }};
}

/// `BOOL VerifyVersionInfoW(LPOSVERSIONINFOEXW lpVersionInformation, DWORD dwTypeMask,
/// DWORDLONG dwlConditionMask)`
#[unsafe(no_mangle)]
pub extern "system" fn VerifyVersionInfoW(info: GuestPtr<OsVersionInfoExW>, type_mask: u32, conditions: u64) -> u32 {
    verify(&wanted!(info, OsVersionInfoExW), type_mask, conditions)
}

/// `BOOL VerifyVersionInfoA(LPOSVERSIONINFOEXA lpVersionInformation, ...)`
#[unsafe(no_mangle)]
pub extern "system" fn VerifyVersionInfoA(info: GuestPtr<OsVersionInfoExA>, type_mask: u32, conditions: u64) -> u32 {
    verify(&wanted!(info, OsVersionInfoExA), type_mask, conditions)
}

/// `PROCESSOR_AMD_X8664`.
const PROCESSOR_AMD_X8664: u32 = 8664;

/// `PROCESSOR_INTEL_PENTIUM` and `PROCESSOR_ARCHITECTURE_INTEL`: what
/// 32-bit code is told (D1128).
#[cfg(target_arch = "x86")]
const PROCESSOR_INTEL_PENTIUM: u32 = 586;
#[cfg(target_arch = "x86")]
const PROCESSOR_ARCHITECTURE_INTEL: u16 = 0;

/// `void GetSystemInfo(LPSYSTEM_INFO lpSystemInfo)`: every byte of the
/// 48 is written (`wReserved` zero), as one store. 32-bit code sees an x86
/// processor (D1128).
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemInfo(si: GuestPtr<SystemInfo>) {
    system_info(si, false);
}

/// `SystemBasicInformation` and `SystemProcessorInformation`.
const BASIC: u32 = 0;
const PROCESSOR: u32 = 1;

/// What `NtQuerySystemInformation` says of `class`, whose answer is a `T`.
fn system<T: ptr::Pod + Default>(class: u32) -> T {
    let mut answer = T::default();
    let at = GuestPtr::of(&mut answer).cast();
    ntdll::NtQuerySystemInformation(class, at, size_of::<T>() as u32, GuestPtr::null());
    answer
}

/// The `SYSTEM_INFO` at `si`: the native machine's, or the one the calling
/// code's architecture sees.
fn system_info(si: GuestPtr<SystemInfo>, native: bool) {
    let (b, p) = (system::<SystemBasicInformation>(BASIC), system::<SystemProcessorInformation>(PROCESSOR));
    let (mut architecture, mut processor_type) = (p.processor_architecture, PROCESSOR_AMD_X8664);
    #[cfg(target_arch = "x86")]
    if !native {
        (architecture, processor_type) = (PROCESSOR_ARCHITECTURE_INTEL, PROCESSOR_INTEL_PENTIUM);
    }
    let _ = (&mut architecture, &mut processor_type, native);
    si.write(SystemInfo {
        processor_architecture: architecture,
        reserved: 0,
        page_size: b.page_size,
        minimum_application_address: b.minimum_user_mode_address,
        maximum_application_address: b.maximum_user_mode_address,
        active_processor_mask: b.active_processors_affinity_mask,
        number_of_processors: b.number_of_processors as u32,
        processor_type,
        allocation_granularity: b.allocation_granularity,
        processor_level: p.processor_level,
        processor_revision: p.processor_revision,
    });
}

/// `void GetNativeSystemInfo(LPSYSTEM_INFO lpSystemInfo)`: x64 is native,
/// for 32-bit code too.
#[unsafe(no_mangle)]
pub extern "system" fn GetNativeSystemInfo(si: GuestPtr<SystemInfo>) {
    system_info(si, true);
}

/// `BOOL IsProcessorFeaturePresent(DWORD ProcessorFeature)`
#[unsafe(no_mangle)]
pub extern "system" fn IsProcessorFeaturePresent(feature: u32) -> u32 {
    ntdll::RtlIsProcessorFeaturePresent(feature).into()
}

/// `BOOL GetProductInfo(DWORD dwOSMajorVersion, DWORD dwOSMinorVersion,
/// DWORD dwSpMajorVersion, DWORD dwSpMinorVersion, PDWORD pdwReturnedProductType)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProductInfo(major: u32, minor: u32, sp_major: u32, sp_minor: u32, out: GuestPtr<u32>) -> u32 {
    ntdll::RtlGetProductInfo(major, minor, sp_major, sp_minor, out).into()
}

/// `DWORD GetActiveProcessorCount(WORD GroupNumber)`. Minwine has one
/// processor group, so `ALL_PROCESSOR_GROUPS` (0xffff) and group 0 report the
/// host's active processors. Another group fails with `ERROR_INVALID_PARAMETER`;
/// the documentation does not say which error a bad group gives (D179).
#[unsafe(no_mangle)]
pub extern "system" fn GetActiveProcessorCount(group: u32) -> u32 {
    const ALL_PROCESSOR_GROUPS: u32 = 0xffff;
    let group = group & 0xffff;
    if group != ALL_PROCESSOR_GROUPS && group != 0 {
        return or_zero(Err(Win32::INVALID_PARAMETER));
    }
    system::<SystemBasicInformation>(BASIC).number_of_processors as u32
}
