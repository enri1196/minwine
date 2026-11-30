//! The version as a program sees it, and the system and computer.
//!
//! `GetVersion`, `GetVersionEx` and `VerifyVersionInfo` report 6.2.9200,
//! as Windows (and the oracle) does for a program without a compatibility
//! manifest naming Windows 10 (D59); manifests are not read. `RtlGetVersion`
//! and the PEB keep the real 10.0.26100 (D595).

use guest_common::ptr::{self, addr_of, read_u32, read_u64, write_u16, write_u32, write_u64};
use nt_types::layout::system_basic_information as sbi;
use rtl::version::Version;

use crate::base::{FALSE, TRUE, err, fail, set_error};
use crate::imports;

/// What a program without a manifest is told: Windows 8, 6.2.9200.
const WIN8: Version =
    Version { major: 6, minor: 2, build: 9200, platform: 2, sp_major: 0, sp_minor: 0, suite: 0x100, product_type: 1 };

/// The version the process manifest's `supportedOS` selects (D314, run
/// r1), worked out once.
fn compat() -> Version {
    use core::sync::atomic::{AtomicU8, Ordering};
    static OS: AtomicU8 = AtomicU8::new(0);
    let os = match OS.load(Ordering::Relaxed) {
        0 => {
            let v = match manifest::policy::os(crate::actctx::process_blob().as_ref()) {
                manifest::policy::Os::Win8 => 1,
                manifest::policy::Os::Win81 => 2,
                manifest::policy::Os::Win10 => 3,
            };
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

/// `BOOL GetVersionExW(LPOSVERSIONINFOW lpVersionInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn GetVersionExW(info: u64) -> u32 {
    let size = read_u32(info);
    if size != 276 && size != 284 {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    let c = compat();
    write_u32(info + 4, c.major);
    write_u32(info + 8, c.minor);
    write_u32(info + 12, c.build);
    write_u32(info + 16, c.platform);
    ptr::fill(info + 20, 256, 0);
    if size == 284 {
        write_u16(info + 276, 0);
        write_u16(info + 278, 0);
        write_u16(info + 280, c.suite);
        ptr::write_u8(info + 282, c.product_type);
        ptr::write_u8(info + 283, 0);
    }
    TRUE
}

/// `BOOL GetVersionExA(LPOSVERSIONINFOA lpVersionInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn GetVersionExA(info: u64) -> u32 {
    let size = read_u32(info);
    if size != 148 && size != 156 {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    let c = compat();
    write_u32(info + 4, c.major);
    write_u32(info + 8, c.minor);
    write_u32(info + 12, c.build);
    write_u32(info + 16, c.platform);
    ptr::fill(info + 20, 128, 0);
    if size == 156 {
        write_u16(info + 148, 0);
        write_u16(info + 150, 0);
        write_u16(info + 152, c.suite);
        ptr::write_u8(info + 154, c.product_type);
        ptr::write_u8(info + 155, 0);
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
pub extern "system" fn VerifyVersionInfoW(info: u64, type_mask: u32, conditions: u64) -> u32 {
    let g16 = |o: u64| ptr::read_u16(info + o);
    let wanted = Version {
        major: read_u32(info + 4),
        minor: read_u32(info + 8),
        build: read_u32(info + 12),
        platform: read_u32(info + 16),
        sp_major: g16(276),
        sp_minor: g16(278),
        suite: g16(280),
        product_type: ptr::read_u8(info + 282),
    };
    verify(wanted, type_mask, conditions)
}

/// `BOOL VerifyVersionInfoA(LPOSVERSIONINFOEXA lpVersionInformation, ...)`
#[unsafe(no_mangle)]
pub extern "system" fn VerifyVersionInfoA(info: u64, type_mask: u32, conditions: u64) -> u32 {
    let g16 = |o: u64| ptr::read_u16(info + o);
    let wanted = Version {
        major: read_u32(info + 4),
        minor: read_u32(info + 8),
        build: read_u32(info + 12),
        platform: read_u32(info + 16),
        sp_major: g16(148),
        sp_minor: g16(150),
        suite: g16(152),
        product_type: ptr::read_u8(info + 154),
    };
    verify(wanted, type_mask, conditions)
}

/// `PROCESSOR_AMD_X8664`.
const PROCESSOR_AMD_X8664: u32 = 8664;

/// `void GetSystemInfo(LPSYSTEM_INFO lpSystemInfo)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemInfo(si: u64) {
    let mut b = [0u64; 8];
    let mut p = [0u32; 3];
    imports::NtQuerySystemInformation(0, addr_of(&mut b), sbi::SIZE as u32, 0);
    imports::NtQuerySystemInformation(1, addr_of(&mut p), 12, 0);
    let a = addr_of(&mut b);
    let pa = addr_of(&mut p);
    ptr::fill(si, 48, 0);
    write_u16(si, ptr::read_u16(pa));
    write_u32(si + 4, read_u32(a + sbi::PAGE_SIZE as u64));
    write_u64(si + 8, read_u64(a + sbi::MINIMUM_USER_MODE_ADDRESS as u64));
    write_u64(si + 16, read_u64(a + sbi::MAXIMUM_USER_MODE_ADDRESS as u64));
    write_u64(si + 24, read_u64(a + sbi::ACTIVE_PROCESSORS_AFFINITY_MASK as u64));
    write_u32(si + 32, ptr::read_u8(a + sbi::NUMBER_OF_PROCESSORS as u64) as u32);
    write_u32(si + 36, PROCESSOR_AMD_X8664);
    write_u32(si + 40, read_u32(a + sbi::ALLOCATION_GRANULARITY as u64));
    write_u16(si + 44, ptr::read_u16(pa + 2));
    write_u16(si + 46, ptr::read_u16(pa + 4));
}

/// `void GetNativeSystemInfo(LPSYSTEM_INFO lpSystemInfo)`: x64 is native.
#[unsafe(no_mangle)]
pub extern "system" fn GetNativeSystemInfo(si: u64) {
    GetSystemInfo(si)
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
pub extern "system" fn GetProductInfo(_major: u32, _minor: u32, _sp_major: u32, _sp_minor: u32, out: u64) -> u32 {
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
        write_u16(out + 2 * i as u64, c);
    }
    write_u16(out + 2 * n as u64, 0);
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
        ptr::write_u8(out + i as u64, c);
    }
    ptr::write_u8(out + n as u64, 0);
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
pub extern "system" fn GetComputerNameW(out: u64, size: u64) -> u32 {
    name_w(COMPUTER_NAME, out, size)
}

/// `BOOL GetComputerNameA(LPSTR lpBuffer, LPDWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerNameA(out: u64, size: u64) -> u32 {
    name_a(COMPUTER_NAME, out, size)
}

/// `BOOL GetComputerNameExW(COMPUTER_NAME_FORMAT NameType, LPWSTR lpBuffer, LPDWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerNameExW(format: u32, out: u64, size: u64) -> u32 {
    match name_for(format) {
        Some(n) => name_w(n, out, size),
        None => fail(err::INVALID_PARAMETER),
    }
}

/// `BOOL GetComputerNameExA(COMPUTER_NAME_FORMAT NameType, LPSTR lpBuffer, LPDWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetComputerNameExA(format: u32, out: u64, size: u64) -> u32 {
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
    let mut b = [0u64; 8];
    imports::NtQuerySystemInformation(0, addr_of(&mut b), sbi::SIZE as u32, 0);
    ptr::read_u8(addr_of(&mut b) + sbi::NUMBER_OF_PROCESSORS as u64) as u32
}
