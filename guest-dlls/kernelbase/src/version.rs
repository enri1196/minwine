//! The version as a program sees it, and the system and computer.
//!
//! `GetVersion`, `GetVersionEx` and `VerifyVersionInfo` report 6.2.9200,
//! as Windows (and the oracle) does for a program without a compatibility
//! manifest naming Windows 10 (D59), and whose image header does not name
//! Windows 10 as its operating system version (D799, native run
//! 48656215886). `RtlGetVersion` and the PEB keep the real 10.0.26100
//! (D595).

use core::mem::{offset_of, size_of};

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice, addr_of, write_u32};
use nt_types::abi::{
    OsVersionInfoExA, OsVersionInfoExW, SystemBasicInformation, SystemInfo, SystemProcessorInformation,
};
use rtl::version::Version;

use crate::base::{FALSE, TRUE, err, fail, set_error};
use crate::imports;
use nt_types::Ptr;

/// What a program without a manifest is told: Windows 8, 6.2.9200.
const WIN8: Version =
    Version { major: 6, minor: 2, build: 9200, platform: 2, sp_major: 0, sp_minor: 0, suite: 0x100, product_type: 1 };

/// The executable's `MajorOperatingSystemVersion` and
/// `MinorOperatingSystemVersion`, (0, 0) without a readable header.
fn image_os_version() -> (u16, u16) {
    use guest_common::field;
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
    {
        let c = compat();
        c.build << 16 | c.minor << 8 | c.major
    }
}

/// `sizeof(OSVERSIONINFOW)` (276): the EX form up to `wServicePackMajor`.
const OSVERSIONINFOW_SIZE: u32 = offset_of!(OsVersionInfoExW, service_pack_major) as u32;
/// `sizeof(OSVERSIONINFOEXW)` (284).
const OSVERSIONINFOEXW_SIZE: u32 = size_of::<OsVersionInfoExW>() as u32;
/// `sizeof(OSVERSIONINFOA)` (148).
const OSVERSIONINFOA_SIZE: u32 = offset_of!(OsVersionInfoExA, service_pack_major) as u32;
/// `sizeof(OSVERSIONINFOEXA)` (156).
const OSVERSIONINFOEXA_SIZE: u32 = size_of::<OsVersionInfoExA>() as u32;

/// `BOOL GetVersionExW(LPOSVERSIONINFOW lpVersionInformation)`. Field by
/// field, up to the size the caller gave: `dwOSVersionInfoSize` is not
/// written, nor the EX fields of the short form.
#[unsafe(no_mangle)]
pub extern "system" fn GetVersionExW(info: Ptr) -> u32 {
    let info = nt_types::wide(info);
    let i = GuestPtr::<OsVersionInfoExW>::new(info);
    let size = field!(i, OsVersionInfoExW.os_version_info_size).read();
    if size != OSVERSIONINFOW_SIZE && size != OSVERSIONINFOEXW_SIZE {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    let c = compat();
    field!(i, OsVersionInfoExW.major_version).write(c.major);
    field!(i, OsVersionInfoExW.minor_version).write(c.minor);
    field!(i, OsVersionInfoExW.build_number).write(c.build);
    field!(i, OsVersionInfoExW.platform_id).write(c.platform);
    GuestSlice::from(field!(i, OsVersionInfoExW.csd_version)).fill(0);
    if size == OSVERSIONINFOEXW_SIZE {
        field!(i, OsVersionInfoExW.service_pack_major).write(0);
        field!(i, OsVersionInfoExW.service_pack_minor).write(0);
        field!(i, OsVersionInfoExW.suite_mask).write(c.suite);
        field!(i, OsVersionInfoExW.product_type).write(c.product_type);
        field!(i, OsVersionInfoExW.reserved).write(0);
    }
    TRUE
}

/// `BOOL GetVersionExA(LPOSVERSIONINFOA lpVersionInformation)`: as
/// [`GetVersionExW`], over the ANSI layout.
#[unsafe(no_mangle)]
pub extern "system" fn GetVersionExA(info: Ptr) -> u32 {
    let info = nt_types::wide(info);
    let i = GuestPtr::<OsVersionInfoExA>::new(info);
    let size = field!(i, OsVersionInfoExA.os_version_info_size).read();
    if size != OSVERSIONINFOA_SIZE && size != OSVERSIONINFOEXA_SIZE {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    let c = compat();
    field!(i, OsVersionInfoExA.major_version).write(c.major);
    field!(i, OsVersionInfoExA.minor_version).write(c.minor);
    field!(i, OsVersionInfoExA.build_number).write(c.build);
    field!(i, OsVersionInfoExA.platform_id).write(c.platform);
    GuestSlice::from(field!(i, OsVersionInfoExA.csd_version)).fill(0);
    if size == OSVERSIONINFOEXA_SIZE {
        field!(i, OsVersionInfoExA.service_pack_major).write(0);
        field!(i, OsVersionInfoExA.service_pack_minor).write(0);
        field!(i, OsVersionInfoExA.suite_mask).write(c.suite);
        field!(i, OsVersionInfoExA.product_type).write(c.product_type);
        field!(i, OsVersionInfoExA.reserved).write(0);
    }
    TRUE
}

/// `ERROR_OLD_WIN_VERSION`: what a failed `VerifyVersionInfo` sets.
const ERROR_OLD_WIN_VERSION: u32 = 1150;
const ERROR_BAD_ARGUMENTS: u32 = 160;

fn verify(wanted: Version, type_mask: u32, conditions: u64) -> u32 {
    match rtl::version::verify(&compat(), &wanted, type_mask, conditions) {
        Ok(()) => TRUE,
        Err(nt_types::NtStatus::REVISION_MISMATCH) => fail(ERROR_OLD_WIN_VERSION),
        // An empty type mask or condition.
        Err(_) => fail(ERROR_BAD_ARGUMENTS),
    }
}

/// `BOOL VerifyVersionInfoW(LPOSVERSIONINFOEXW lpVersionInformation, DWORD dwTypeMask,
/// DWORDLONG dwlConditionMask)`
#[unsafe(no_mangle)]
pub extern "system" fn VerifyVersionInfoW(info: Ptr, type_mask: u32, conditions: u64) -> u32 {
    let info = nt_types::wide(info);
    let i = GuestPtr::<OsVersionInfoExW>::new(info);
    let wanted = Version {
        major: field!(i, OsVersionInfoExW.major_version).read(),
        minor: field!(i, OsVersionInfoExW.minor_version).read(),
        build: field!(i, OsVersionInfoExW.build_number).read(),
        platform: field!(i, OsVersionInfoExW.platform_id).read(),
        sp_major: field!(i, OsVersionInfoExW.service_pack_major).read(),
        sp_minor: field!(i, OsVersionInfoExW.service_pack_minor).read(),
        suite: field!(i, OsVersionInfoExW.suite_mask).read(),
        product_type: field!(i, OsVersionInfoExW.product_type).read(),
    };
    verify(wanted, type_mask, conditions)
}

/// `BOOL VerifyVersionInfoA(LPOSVERSIONINFOEXA lpVersionInformation, ...)`
#[unsafe(no_mangle)]
pub extern "system" fn VerifyVersionInfoA(info: Ptr, type_mask: u32, conditions: u64) -> u32 {
    let info = nt_types::wide(info);
    let i = GuestPtr::<OsVersionInfoExA>::new(info);
    let wanted = Version {
        major: field!(i, OsVersionInfoExA.major_version).read(),
        minor: field!(i, OsVersionInfoExA.minor_version).read(),
        build: field!(i, OsVersionInfoExA.build_number).read(),
        platform: field!(i, OsVersionInfoExA.platform_id).read(),
        sp_major: field!(i, OsVersionInfoExA.service_pack_major).read(),
        sp_minor: field!(i, OsVersionInfoExA.service_pack_minor).read(),
        suite: field!(i, OsVersionInfoExA.suite_mask).read(),
        product_type: field!(i, OsVersionInfoExA.product_type).read(),
    };
    verify(wanted, type_mask, conditions)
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
pub extern "system" fn GetSystemInfo(si: Ptr) {
    let si = nt_types::wide(si);
    system_info(si, false);
}

/// The `SYSTEM_INFO` at `si`: the native machine's, or the one the calling
/// code's architecture sees.
fn system_info(si: u64, native: bool) {
    let mut b = SystemBasicInformation::default();
    let mut p = SystemProcessorInformation::default();
    imports::NtQuerySystemInformation(0, addr_of(&mut b), size_of::<SystemBasicInformation>() as u32, 0);
    imports::NtQuerySystemInformation(1, addr_of(&mut p), size_of::<SystemProcessorInformation>() as u32, 0);
    let (mut architecture, mut processor_type) = (p.processor_architecture, PROCESSOR_AMD_X8664);
    #[cfg(target_arch = "x86")]
    if !native {
        (architecture, processor_type) = (PROCESSOR_ARCHITECTURE_INTEL, PROCESSOR_INTEL_PENTIUM);
    }
    let _ = (&mut architecture, &mut processor_type, native);
    GuestPtr::<SystemInfo>::new(si).write(SystemInfo {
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
pub extern "system" fn GetNativeSystemInfo(si: Ptr) {
    let si = nt_types::wide(si);
    system_info(si, true);
}

/// `BOOL IsProcessorFeaturePresent(DWORD ProcessorFeature)`
#[unsafe(no_mangle)]
pub extern "system" fn IsProcessorFeaturePresent(feature: u32) -> u32 {
    imports::RtlIsProcessorFeaturePresent(feature) as u32
}

/// `PRODUCT_PROFESSIONAL`, the client's (`win32-product-info result=1
/// error=0 type=0x30`, D604; Server 2025 answers 8).
const PRODUCT_PROFESSIONAL: u32 = 0x30;

/// `BOOL GetProductInfo(DWORD dwOSMajorVersion, DWORD dwOSMinorVersion,
/// DWORD dwSpMajorVersion, DWORD dwSpMinorVersion, PDWORD pdwReturnedProductType)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProductInfo(_major: u32, _minor: u32, _sp_major: u32, _sp_minor: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return FALSE;
    }
    write_u32(out, PRODUCT_PROFESSIONAL);
    TRUE
}

/// The computer's name: the environment's `COMPUTERNAME` (D37), never the
/// host's.
const COMPUTER_NAME: &str = "MINWINE";

fn name_w(name: &str, out: u64, size: u64) -> u32 {
    let n = name.len() as u32;
    let have = ptr::read_u32(size);
    if have <= n || out == 0 {
        write_u32(size, n + 1);
        return fail(err::BUFFER_OVERFLOW);
    }
    for (i, c) in name.encode_utf16().enumerate() {
        GuestPtr::<u16>::new(out).add(i).write(c);
    }
    GuestPtr::<u16>::new(out).add(n as usize).write(0);
    write_u32(size, n);
    TRUE
}

fn name_a(name: &str, out: u64, size: u64) -> u32 {
    let n = name.len() as u32;
    let have = ptr::read_u32(size);
    if have <= n || out == 0 {
        write_u32(size, n + 1);
        return fail(err::BUFFER_OVERFLOW);
    }
    for (i, c) in name.bytes().enumerate() {
        GuestPtr::<u8>::new(out).add(i).write(c);
    }
    GuestPtr::<u8>::new(out).add(n as usize).write(0);
    write_u32(size, n);
    TRUE
}

/// The name for a `COMPUTER_NAME_FORMAT`: the DNS domain parts are empty.
fn name_for(format: u32) -> Option<&'static str> {
    match format {
        0 | 1 | 3 | 4 | 5 | 7 => Some(COMPUTER_NAME), // NetBIOS, DNS host, fully qualified, physical forms
        2 | 6 => Some(""),                            // DNS domain, physical DNS domain
        _ => None,
    }
}

/// `BOOL GetComputerNameW(LPWSTR lpBuffer, LPDWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerNameW(out: Ptr, size: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let size = nt_types::wide(size);
    name_w(COMPUTER_NAME, out, size)
}

/// `BOOL GetComputerNameA(LPSTR lpBuffer, LPDWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerNameA(out: Ptr, size: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let size = nt_types::wide(size);
    name_a(COMPUTER_NAME, out, size)
}

/// `BOOL GetComputerNameExW(COMPUTER_NAME_FORMAT NameType, LPWSTR lpBuffer, LPDWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerNameExW(format: u32, out: Ptr, size: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let size = nt_types::wide(size);
    match name_for(format) {
        Some(n) => name_w(n, out, size),
        None => fail(err::INVALID_PARAMETER),
    }
}

/// `BOOL GetComputerNameExA(COMPUTER_NAME_FORMAT NameType, LPSTR lpBuffer, LPDWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerNameExA(format: u32, out: Ptr, size: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let size = nt_types::wide(size);
    match name_for(format) {
        Some(n) => name_a(n, out, size),
        None => fail(err::INVALID_PARAMETER),
    }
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
        set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let mut b = SystemBasicInformation::default();
    imports::NtQuerySystemInformation(0, addr_of(&mut b), size_of::<SystemBasicInformation>() as u32, 0);
    b.number_of_processors as u32
}
