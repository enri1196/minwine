//! Functions imported from our kernelbase.dll and advapi32.dll, through
//! the import libraries guest-build generates from their `exports.def`.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetCommandLineW() -> Ptr as wide;
    fn GetStdHandle(which: u32) -> SPtr as wide_s;
    fn WriteFile(file: u64, buffer: u64, len: u32, written: u64, overlapped: u64) -> u32;
    fn ReadFile(file: u64, buffer: u64, len: u32, read: u64, overlapped: u64) -> u32;
    fn CreateFileW(name: u64, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> SPtr as wide_s;
    fn GetFileSizeEx(file: u64, size: u64) -> u32;
    fn CloseHandle(h: u64) -> u32;
    fn GetFileAttributesW(name: u64) -> u32;
    fn FindFirstFileW(pattern: u64, data: u64) -> SPtr as wide_s;
    fn FindNextFileW(h: u64, data: u64) -> u32;
    fn FindClose(h: u64) -> u32;
    fn LocalAlloc(flags: u32, size: u64) -> Ptr as wide;
    fn LocalFree(p: u64) -> Ptr as wide;
    fn GetLastError() -> u32;
    fn ExitProcess(exit_code: u32) -> ();
}

guest_common::imports! { "minwine_advapi32", raw_advapi32;
    fn GetNamedSecurityInfoW(name: u64, ty: u32, info: u32, owner: u64, group: u64, dacl: u64, sacl: u64, sd: u64) -> u32;
    fn SetNamedSecurityInfoW(name: u64, ty: u32, info: u32, owner: u64, group: u64, dacl: u64, sacl: u64) -> u32;
    fn LookupAccountNameW(system: u64, name: u64, sid: u64, cb_sid: u64, domain: u64, cch_domain: u64, use_: u64) -> u32;
    fn LookupAccountSidW(system: u64, sid: u64, name: u64, cch_name: u64, domain: u64, cch_domain: u64, use_: u64) -> u32;
    fn ConvertStringSidToSidW(s: u64, sid: u64) -> u32;
    fn GetUserNameW(buffer: u64, size: u64) -> u32;
}

// icacls.exe's LocalBlock: the blocks advapi32 hands it and the files it
// reads (D682 item 1).
guest_common::local_mem!(LocalAlloc, LocalFree);
