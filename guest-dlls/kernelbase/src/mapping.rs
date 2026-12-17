//! File mappings (D170, D173) and image sections (D445). All backing and VA
//! operations go through ntdll.

use guest_common::ptr::addr_of;
use nt_types::NtStatus;
use nt_types::abi::ObjectBasicInformation;
use nt_types::file::access::STANDARD_RIGHTS_REQUIRED;
use nt_types::memory::{
    MEM_LARGE_PAGES, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_NOACCESS, PAGE_READONLY,
    PAGE_READWRITE, PAGE_WRITECOPY,
};
use nt_types::section::{self, file_map, sec};

use crate::base::{self, CURRENT_PROCESS, IoStatusBlock, TRUE, bool_of, err};
use crate::{imports, sync};
use nt_types::{Ptr, SPtr};

/// `HANDLE CreateFileMappingW(HANDLE, SECURITY_ATTRIBUTES*, DWORD, DWORD, DWORD, LPCWSTR)`.
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileMappingW(file: SPtr, sa: Ptr, protect: u32, hi: u32, lo: u32, name: Ptr) -> u64 {
    let file = nt_types::wide_s(file);
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    let protection = protect & !sec::KNOWN;
    let mut attributes = protect & sec::KNOWN;
    if attributes == 0 {
        attributes = sec::COMMIT;
    }
    if !matches!(
        protection,
        PAGE_READONLY
            | PAGE_READWRITE
            | PAGE_WRITECOPY
            | PAGE_EXECUTE_READ
            | PAGE_EXECUTE_READWRITE
            | PAGE_EXECUTE_WRITECOPY
    ) {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    // D173 27: even an existing name cannot bypass a bogus file handle.
    // Native named-create ordering remains D170's unobserved rule.
    if file != 0 && file != u64::MAX {
        let mut info = ObjectBasicInformation::default();
        let size = size_of::<ObjectBasicInformation>() as u32;
        let s = imports::NtQueryObject(file, 0, addr_of(&mut info), size, 0);
        if s != 0 {
            base::nt_error(s);
            return 0;
        }
    }
    let mut access = STANDARD_RIGHTS_REQUIRED | section::QUERY | section::MAP_READ;
    if matches!(protection, PAGE_READWRITE | PAGE_EXECUTE_READWRITE) {
        access |= section::MAP_WRITE;
    }
    if matches!(protection, PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY) {
        access |= section::MAP_EXECUTE;
    }
    let mut size = ((hi as u64) << 32) | lo as u64;
    let maximum = if size == 0 { 0 } else { addr_of(&mut size) };
    let file = if file == u64::MAX { 0 } else { file };
    sync::create_named(name, base::inherit(sa), |h, oa| {
        imports::NtCreateSection(h, access, oa, maximum, protection, attributes, file)
    })
}

/// ANSI name conversion uses the same code page as other A wrappers.
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileMappingA(file: SPtr, sa: Ptr, protect: u32, hi: u32, lo: u32, name: Ptr) -> u64 {
    let file = nt_types::wide_s(file);
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    sync::with_wide(name, |w| {
        CreateFileMappingW(nt_types::narrow(file), nt_types::narrow(sa), protect, hi, lo, nt_types::narrow(w))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn OpenFileMappingW(access: u32, inherit: u32, name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    let access = if access == file_map::COPY { section::MAP_READ } else { access };
    let access =
        if access & file_map::EXECUTE != 0 { (access & !file_map::EXECUTE) | section::MAP_EXECUTE } else { access };
    sync::open_named(name, inherit, |h, oa| imports::NtOpenSection(h, access, oa))
}

#[unsafe(no_mangle)]
pub extern "system" fn OpenFileMappingA(access: u32, inherit: u32, name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    if name == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    sync::with_wide(name, |w| OpenFileMappingW(access, inherit, nt_types::narrow(w)))
}

/// D173: WRITE wins over COPY; no data bits select a NOACCESS view.
#[unsafe(no_mangle)]
pub extern "system" fn MapViewOfFileEx(section: SPtr, access: u32, hi: u32, lo: u32, size: Ptr, address: Ptr) -> u64 {
    let section = nt_types::wide_s(section);
    let size = nt_types::wide(size);
    let address = nt_types::wide(address);
    let protection = if access & file_map::WRITE != 0 {
        PAGE_READWRITE
    } else if access & file_map::COPY != 0 {
        PAGE_WRITECOPY
    } else if access & file_map::READ != 0 {
        PAGE_READONLY
    } else {
        PAGE_NOACCESS
    };
    let protection =
        if protection != PAGE_NOACCESS && access & file_map::EXECUTE != 0 { protection << 4 } else { protection };
    let allocation = if access & file_map::LARGE_PAGES != 0 { MEM_LARGE_PAGES } else { 0 };
    // TARGETS_INVALID is accepted and ignored: minwine has no CFG (D170).
    let (mut base, mut offset, mut length) = (address, ((hi as u64) << 32) | lo as u64, size);
    let s = imports::NtMapViewOfSection(
        section,
        CURRENT_PROCESS,
        addr_of(&mut base),
        0,
        0,
        addr_of(&mut offset),
        addr_of(&mut length),
        section::VIEW_SHARE,
        allocation,
        protection,
    );
    // An image view's informational statuses (STATUS_IMAGE_NOT_AT_BASE,
    // STATUS_IMAGE_MACHINE_TYPE_MISMATCH) are successes: the view is mapped
    // (D445).
    if (s as i32) < 0 {
        base::nt_error(s);
        return 0;
    }
    base
}

#[unsafe(no_mangle)]
pub extern "system" fn MapViewOfFile(section: SPtr, access: u32, hi: u32, lo: u32, size: Ptr) -> u64 {
    let section = nt_types::wide_s(section);
    let size = nt_types::wide(size);
    MapViewOfFileEx(nt_types::narrow(section), access, hi, lo, nt_types::narrow(size), 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn UnmapViewOfFile(address: Ptr) -> u32 {
    let address = nt_types::wide(address);
    bool_of(imports::NtUnmapViewOfSection(CURRENT_PROCESS, address))
}

#[unsafe(no_mangle)]
pub extern "system" fn FlushViewOfFile(address: Ptr, size: Ptr) -> u32 {
    let address = nt_types::wide(address);
    let size = nt_types::wide(size);
    let (mut base, mut length, mut io) = (address, size, IoStatusBlock::default());
    let s = imports::NtFlushVirtualMemory(CURRENT_PROCESS, addr_of(&mut base), addr_of(&mut length), addr_of(&mut io));
    if s == NtStatus::NOT_MAPPED_DATA.to_raw() { TRUE } else { bool_of(s) }
}
